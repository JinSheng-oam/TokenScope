use super::jobs::{receive, spawn, Job};
use chrono::{DateTime, Local};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::rc::Rc;
use tokenscope_local_store::{ModelPriceEntry as Entry, PricingPreferences};

use super::analysis::{model, Table};
use super::settings::{decimal, fixed_decimal};
use super::RuntimeState;
use crate::data::DataMode;
use crate::finance;
use crate::preferences;
use crate::pricing::{self, Catalog, Quote, Selection, SIZES};
use crate::{AppWindow, Navigation, Page, PriceRow, Pricing};

pub(super) struct Prices {
    catalog: Option<Catalog>,
    selection: Selection,
    table: Table,
    providers: Vec<String>,
    catalog_job: Job<Catalog>,
    pub(super) quote_job: Job<Quote>,
    save_job: Job<PricingPreferences>,
}

impl Default for Prices {
    fn default() -> Self {
        Self {
            catalog: None,
            selection: Selection::default(),
            table: Table::new(10),
            providers: Vec::new(),
            catalog_job: None,
            quote_job: None,
            save_job: None,
        }
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<Pricing>();
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_select(move |action, index| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        state.select_price(&window, &action, index);
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, key| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        let ui = window.global::<Pricing>();
        ui.set_error(Default::default());
        ui.set_validation(Default::default());
        if let Err(error) = state.price_command(&window, &action, &key) {
            if action == "save" {
                ui.set_validation(error.into());
            } else {
                ui.set_error(error.into());
            }
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_search(move |text| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        state.prices.selection.search = text.to_string();
        state.prices.table.page = 1;
        state.render_prices(&window);
    });
}

fn show_editor(ui: &Pricing<'_>, entry: Option<&Entry>) {
    ui.set_entry_key(entry.map(pricing::key).unwrap_or_default().into());
    ui.set_vendor(
        entry
            .map(|item| item.provider_id.as_str())
            .unwrap_or_default()
            .into(),
    );
    ui.set_identifier(
        entry
            .map(|item| item.model_id.as_str())
            .unwrap_or_default()
            .into(),
    );
    let [input, output, read, write, reasoning] = entry
        .map(pricing::rates)
        .unwrap_or_default()
        .map(|rate| -> SharedString {
            rate.map(|value| decimal(value as u64, 9))
                .unwrap_or_default()
                .into()
        });
    ui.set_input(input);
    ui.set_output(output);
    ui.set_cache_read(read);
    ui.set_cache_write(write);
    ui.set_reasoning(reasoning);
    ui.set_confirm(Default::default());
    ui.set_editing(true);
}

fn parse_rate(raw: &str) -> Result<Option<i64>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    if !raw.ends_with('.') {
        if let Some(value) = fixed_decimal(raw, 9, 9_007_199_254_740_991) {
            return Ok(Some(value as i64));
        }
    }
    Err("费率须为非负数字，最多保留 9 位小数".into())
}

fn entry(ui: &Pricing<'_>) -> Result<Entry, String> {
    Ok(Entry {
        provider_id: ui.get_vendor().trim().to_ascii_lowercase(),
        model_id: ui.get_identifier().trim().into(),
        input_rate_nanos: parse_rate(&ui.get_input())?,
        output_rate_nanos: parse_rate(&ui.get_output())?,
        cache_read_rate_nanos: parse_rate(&ui.get_cache_read())?,
        cache_write_rate_nanos: parse_rate(&ui.get_cache_write())?,
        reasoning_rate_nanos: parse_rate(&ui.get_reasoning())?,
    })
}

impl RuntimeState {
    pub(super) fn clear_prices(&mut self, window: &AppWindow) {
        self.prices = Prices::default();
        let ui = window.global::<Pricing>();
        ui.set_editing(false);
        ui.set_confirm(Default::default());
        ui.set_query(Default::default());
        ui.set_error(Default::default());
        ui.set_rows(Default::default());
        ui.set_providers(Default::default());
        ui.set_summary(Default::default());
        ui.set_source(Default::default());
        ui.set_paging(Default::default());
        ui.set_loading(false);
        ui.set_quote_loading(false);
    }

    pub(super) fn enter_prices(&mut self, window: &AppWindow) {
        if self.prices.catalog.is_none() && self.prices.catalog_job.is_none() {
            self.prices.table.size = self.preferences.display.price_rows;
            if let Err(error) = self.load_prices(window, false) {
                window.global::<Pricing>().set_error(error.into());
            }
        }
        self.render_prices(window);
    }

    fn load_prices(&mut self, window: &AppWindow, refresh: bool) -> Result<(), String> {
        if self.prices.catalog_job.is_some() || self.prices.save_job.is_some() {
            return Ok(());
        }
        let mode = self.mode.clone();
        let manual = self
            .preferences
            .pricing
            .get(&finance::scope(&mode))
            .cloned();
        let ui = window.global::<Pricing>();
        self.prices.catalog_job = Some(spawn(move || {
            if let DataMode::Live(path) = &mode {
                if refresh {
                    crate::agent::refresh_prices(path)?;
                }
                Catalog::load(&mode, None)
            } else {
                Catalog::load(&mode, manual)
            }
        })?);
        ui.set_loading(true);
        if refresh {
            self.show_toast(
                window,
                if matches!(self.mode, DataMode::Demo) {
                    "正在重载离线目录"
                } else {
                    "正在读取本机价格目录"
                },
                0,
            );
        }
        Ok(())
    }

    pub(super) fn fetch_quote(&mut self, window: &AppWindow) -> Result<(), String> {
        if self.prices.quote_job.is_some() {
            return Ok(());
        }
        if matches!(self.mode, DataMode::Demo) {
            return Err("离线样例使用手动汇率，切换本机数据源后可在线取价".into());
        }
        self.prices.quote_job = Some(spawn(Quote::fetch)?);
        let ui = window.global::<Pricing>();
        ui.set_online(true);
        ui.set_quote_loading(true);
        ui.set_quote("刷新中…".into());
        let prefs_ui = window.global::<crate::PreferencesUi>();
        prefs_ui.set_online_rate(true);
        prefs_ui.set_rate_loading(true);
        prefs_ui.set_rate_quote("刷新中…".into());
        Ok(())
    }

    pub(super) fn poll_prices(&mut self, window: &AppWindow) {
        let ui = window.global::<Pricing>();
        if let Some(result) = receive(&mut self.prices.catalog_job) {
            ui.set_loading(false);
            match result {
                Ok(data) => {
                    self.prices.catalog = Some(data);
                    ui.set_error(Default::default());
                }
                Err(error) => ui.set_error(error.into()),
            }
            self.render_prices(window);
        }
        if let Some(result) = receive(&mut self.prices.save_job) {
            ui.set_loading(false);
            match result {
                Ok(prices) => {
                    if let Some(catalog) = &mut self.prices.catalog {
                        catalog.preferences = prices;
                    }
                    ui.set_editing(false);
                    ui.set_confirm(Default::default());
                    ui.set_error(Default::default());
                    self.show_toast(window, "已保存本机定价设置", 0);
                    self.refresh(window);
                }
                Err(error) if ui.get_editing() => ui.set_validation(error.into()),
                Err(error) => ui.set_error(error.into()),
            }
            self.render_prices(window);
        }
        if let Some(result) = receive(&mut self.prices.quote_job) {
            ui.set_quote_loading(false);
            let prefs_ui = window.global::<crate::PreferencesUi>();
            prefs_ui.set_rate_loading(false);
            match result {
                Ok(quote) => {
                    self.preferences.display.online_quote = Some(quote);
                    self.preferences.display.rate_online = true;
                    self.apply_display(window);
                    ui.set_error(Default::default());
                }
                Err(error) => {
                    let msg = format!("{error}，沿用已有汇率");
                    ui.set_error(msg.as_str().into());
                    prefs_ui.set_rate_quote(msg.into());
                }
            }
            self.render_prices(window);
        }
    }

    pub(super) fn render_prices(&mut self, window: &AppWindow) {
        if window.global::<Navigation>().get_current().id != Page::Pricing {
            return;
        }
        let ui = window.global::<Pricing>();
        let display = &self.preferences.display;
        ui.set_online(
            !matches!(self.mode, DataMode::Demo)
                && (display.rate_online || self.prices.quote_job.is_some()),
        );
        if self.prices.quote_job.is_none() {
            ui.set_quote(
                display
                    .online_quote
                    .as_ref()
                    .map(|quote| format!("{} · {}", decimal(quote.rate, 6), quote.label()))
                    .unwrap_or_else(|| "等待报价".into())
                    .into(),
            );
        }
        let Some(catalog) = self.prices.catalog.as_ref() else {
            return;
        };
        let currency = self.settings.display_currency();
        let list = catalog.list(&self.prices.selection);
        let manual = catalog.preferences.manual_entries.len();
        let manual_label = if manual > 0 {
            format!(" · {manual} 条手动报价")
        } else {
            String::new()
        };
        ui.set_summary(
            format!(
                "{} 个模型 · {} 家厂商{manual_label}",
                list.count,
                list.providers.len()
            )
            .into(),
        );
        let timestamp = catalog
            .updated
            .and_then(DateTime::from_timestamp_millis)
            .map(|time| {
                format!(
                    " · {} 更新",
                    time.with_timezone(&Local).format("%Y年%m月%d日 %H:%M")
                )
            })
            .unwrap_or_default();
        let source = if matches!(self.mode, DataMode::Demo) {
            "离线样例"
        } else {
            "Models.dev 基础费率"
        };
        ui.set_source(format!("{source} · 不含阶梯价{timestamp}").into());
        ui.set_manual_count(manual as i32);
        ui.set_matching(catalog.preferences.keyword_matching);
        let mut labels = vec!["全部厂商".into()];
        self.prices.providers.clear();
        self.prices.providers.push(String::new());
        for (name, count) in list.providers {
            self.prices.providers.push(name.to_owned());
            labels.push(format!("{name}  ({count})").into());
        }
        let filters = &self.prices.selection;
        ui.set_provider(
            self.prices
                .providers
                .iter()
                .position(|name| name == &filters.provider)
                .unwrap_or_default() as i32,
        );
        ui.set_providers(model(labels));
        ui.set_query(filters.search.as_str().into());
        ui.set_manual_only(filters.manual_only);
        ui.set_sort(filters.column as i32);
        ui.set_descending(filters.descending);
        let info = self.prices.table.bounds(list.rows.len());
        let rows = list
            .rows
            .into_iter()
            .skip(info.offset as usize)
            .take(info.count as usize)
            .map(|row| {
                let entry = row.entry;
                PriceRow {
                    manual: row.manual,
                    key: pricing::key(entry).into(),
                    model: entry.model_id.as_str().into(),
                    provider: entry.provider_id.as_str().into(),
                    rates: model(
                        pricing::rates(entry)
                            .into_iter()
                            .map(|rate| pricing::formatted_rate(rate, currency).into())
                            .collect(),
                    ),
                }
            })
            .collect();
        ui.set_paging(info);
        ui.set_rows(model(rows));
    }

    pub(super) fn select_price(&mut self, window: &AppWindow, action: &str, index: i32) {
        let ui = window.global::<Pricing>();
        ui.set_error(Default::default());
        let selection = &mut self.prices.selection;
        match action {
            "online" => {
                if index == 1 {
                    if let Err(error) = self.fetch_quote(window) {
                        ui.set_error(error.as_str().into());
                        self.show_toast(window, &error, 1);
                    }
                } else {
                    self.prices.quote_job = None;
                    ui.set_quote_loading(false);
                    let prefs_ui = window.global::<crate::PreferencesUi>();
                    prefs_ui.set_online_rate(false);
                    prefs_ui.set_rate_loading(false);
                    self.preferences.display.rate_online = false;
                    self.apply_display(window);
                }
                return;
            }
            "size" => {
                self.prices.table.select_size(index as usize, &SIZES);
                self.preferences.display.price_rows = self.prices.table.size;
                self.save_display(window);
            }
            "page" if index > 0 => self.prices.table.page = index as usize,
            "provider" => {
                let Some(provider) = self.prices.providers.get(index as usize) else {
                    return;
                };
                selection.provider = provider.clone();
                self.prices.table.page = 1;
            }
            "sort" if (0..=6).contains(&index) => {
                selection.descending = if selection.column == index as usize {
                    !selection.descending
                } else {
                    index >= 2
                };
                selection.column = index as usize;
                self.prices.table.page = 1;
            }
            _ => return,
        }
        self.render_prices(window);
    }

    fn save_prices(
        &mut self,
        window: &AppWindow,
        prices: PricingPreferences,
    ) -> Result<(), String> {
        pricing::validate(&prices)?;
        if let DataMode::Live(path) = self.mode.clone() {
            let expected = self
                .prices
                .catalog
                .as_ref()
                .ok_or("请先加载报价目录")?
                .preferences
                .clone();
            self.prices.save_job = Some(spawn(move || {
                let current =
                    PricingPreferences::read(&path).map_err(|_| "原报价文件不可读，未写入")?;
                if current != expected {
                    return Err("本机报价已在其他窗口更新，请先重新读取".into());
                }
                prices.write(&path).map_err(|_| "无法保存本机报价")?;
                Ok(prices)
            })?);
            window.global::<Pricing>().set_loading(true);
            return Ok(());
        }
        let mut prefs = self.preferences.clone();
        prefs
            .pricing
            .insert(finance::scope(&self.mode), prices.clone());
        preferences::save_to_path(
            self.preferences_path.as_ref().ok_or("找不到偏好目录")?,
            &prefs,
        )?;
        self.preferences = prefs;
        if let Some(catalog) = &mut self.prices.catalog {
            catalog.preferences = prices;
        }
        self.show_toast(window, "已保存模型定价设置", 0);
        Ok(())
    }

    fn price_command(&mut self, window: &AppWindow, action: &str, key: &str) -> Result<(), String> {
        let ui = window.global::<Pricing>();
        match action {
            "reload" => return self.load_prices(window, true),
            "quote" => return self.fetch_quote(window),
            "cancel" => {
                ui.set_editing(false);
                ui.set_confirm(Default::default());
            }
            "manual" => {
                self.prices.selection.manual_only = !self.prices.selection.manual_only;
                self.prices.table.page = 1;
            }
            "reset" => {
                self.prices.selection = Selection::default();
                self.prices.table.page = 1;
            }
            _ => {
                if self.prices.catalog_job.is_some() || self.prices.save_job.is_some() {
                    return Err("请等待目录加载完成".into());
                }
                let mut prefs = self
                    .prices
                    .catalog
                    .as_ref()
                    .ok_or("请先加载价格目录")?
                    .preferences
                    .clone();
                let manual = &mut prefs.manual_entries;
                let existing = manual.iter().position(|item| pricing::key(item) == key);
                match action {
                    "edit" => {
                        if key.is_empty() {
                            show_editor(&ui, None);
                        } else {
                            show_editor(&ui, Some(&manual[existing.ok_or("未找到原报价")?]));
                        }
                        return Ok(());
                    }
                    "confirm" if existing.is_some() => {
                        ui.set_confirm(key.into());
                        return Ok(());
                    }
                    "delete" if ui.get_confirm() == key && !key.is_empty() => {
                        manual.remove(existing.ok_or("报价已移除")?);
                    }
                    "matching" => prefs.keyword_matching = !prefs.keyword_matching,
                    "save" if ui.get_editing() => {
                        let updated = entry(&ui)?;
                        let old = ui.get_entry_key();
                        let target = pricing::key(&updated);
                        if !old.is_empty()
                            && old != target
                            && manual.iter().any(|row| pricing::key(row) == target)
                        {
                            return Err("该厂商和模型已有手动报价".into());
                        }
                        manual.retain(|row| {
                            pricing::key(row) != target && pricing::key(row) != old.as_str()
                        });
                        manual.insert(0, updated);
                    }
                    _ => return Err("无效定价操作".into()),
                }
                self.save_prices(window, prefs)?;
                if action != "matching" && self.prices.save_job.is_none() {
                    ui.set_confirm(Default::default());
                    ui.set_editing(false);
                    self.prices.table.page = 1;
                    self.prices.selection.search.clear();
                    self.prices.selection.provider.clear();
                }
            }
        }
        self.render_prices(window);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_price_fields_keep_all_nine_decimals_and_missing_is_not_zero() {
        assert_eq!(parse_rate("0.000000001").unwrap(), Some(1));
        assert_eq!(parse_rate("0").unwrap(), Some(0));
        assert_eq!(parse_rate(" ").unwrap(), None);
        for value in ["-1", "1e8", "1.0011223344", "1."] {
            assert!(parse_rate(value).is_err());
        }
    }
}
