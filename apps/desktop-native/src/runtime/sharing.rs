use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use chrono::{Datelike, Days, Local, Months, NaiveDate};
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer};
use tokenscope_local_store::DashboardSnapshot;

use super::analysis::model;
use super::{parse_scope_id, scope_id, OverviewData, RuntimeState};
use crate::data::{
    DataMode, DemoSource, OverviewSource, RangePreset, RangeSelection, ReadOnlySource,
    SupplementalData,
};
use crate::format::DisplayCurrency;
use crate::privacy;
use crate::projection::{resolve_scoped_totals, DeviceScope};
use crate::report::save_download;
use crate::share::{self, Design, Picture};
use crate::trend::{format_hex_color, parse_hex_color, HeatmapConfig, HeatmapRangeMode};
use crate::view_model::{build_overview_view_parts_with_charts, ChartBuildContext};
use crate::{AppWindow, Share};

pub(super) fn billing_cycle(today: NaiveDate, day: u8) -> Result<(NaiveDate, NaiveDate), String> {
    let month = today.with_day(1).ok_or("账期月份无效")?;
    let anchor = |month: NaiveDate| {
        let last = month.checked_add_months(Months::new(1))?.pred_opt()?;
        month.with_day(u32::from(day.clamp(1, 31)).min(last.day()))
    };
    let active = anchor(month).ok_or("账期起点无效")?;
    let (start, next) = if today >= active {
        (
            active,
            month
                .checked_add_months(Months::new(1))
                .and_then(anchor)
                .ok_or("账期终点无效")?,
        )
    } else {
        (
            month
                .checked_sub_months(Months::new(1))
                .and_then(anchor)
                .ok_or("账期起点无效")?,
            active,
        )
    };
    Ok((
        start,
        next.checked_sub_days(Days::new(1)).ok_or("账期终点无效")?,
    ))
}

fn suggested_title(range: i32) -> &'static str {
    match range {
        0 => "今日 AI 编码战报",
        1 => "近 7 日 AI 算力周报",
        2 => "近 30 日 AI 编码战报",
        3 => "本账单周期 AI 战报",
        5 => "阶段性 AI 编程战报",
        _ => "我的 AI 编程全景账单",
    }
}

fn selected_range(ui: &Share<'_>, billing_day: u8) -> Result<RangeSelection, String> {
    match ui.get_range() {
        0 => Ok(RangeSelection::today()),
        1 => Ok(RangeSelection::preset(RangePreset::SevenDays)),
        2 => Ok(RangeSelection::preset(RangePreset::ThirtyDays)),
        3 => {
            let (start, end) = billing_cycle(Local::now().date_naive(), billing_day)?;
            RangeSelection::custom(start, end)
        }
        4 => Ok(RangeSelection::preset(RangePreset::All)),
        _ => RangeSelection::from_ui("custom", &ui.get_start(), &ui.get_end()),
    }
}

struct Job {
    generation: u64,
    range: RangeSelection,
    scope: DeviceScope,
    design: Design,
}

struct Reply {
    generation: u64,
    picture: Result<share::Rendered, String>,
}

struct Renderer {
    mode: DataMode,
    source: OverviewData,
    range: RangeSelection,
    currency: DisplayCurrency,
    heatmap: HeatmapConfig,
    cached: Option<(RangeSelection, DashboardSnapshot)>,
}

impl Renderer {
    fn draw(&mut self, job: &Job) -> Result<share::Rendered, String> {
        let snapshot = if job.range == self.range {
            self.source.snapshot.as_ref()
        } else if job.range.preset == RangePreset::All {
            self.source.heatmap_snapshot.as_ref()
        } else {
            if self
                .cached
                .as_ref()
                .is_none_or(|(range, _)| range != &job.range)
            {
                let snapshot = match &self.mode {
                    DataMode::Demo => DemoSource::new().load_snapshot(&job.range)?,
                    DataMode::ReadOnly(path) => {
                        ReadOnlySource::new(path).load_snapshot(&job.range)?
                    }
                };
                self.cached = Some((job.range.clone(), snapshot));
            }
            &self.cached.as_ref().ok_or("未读取到分享数据")?.1
        };
        let total = resolve_scoped_totals(snapshot, &job.scope)
            .map_err(|error| error.to_string())?
            .total_tokens;
        let today = Local::now().date_naive();
        let charts = ChartBuildContext {
            snapshot,
            heatmap_snapshot: &self.source.heatmap_snapshot,
            today: job.range.end_date.unwrap_or(today).min(today),
            heatmap_config: &self.heatmap,
        };
        let mut view = build_overview_view_parts_with_charts(
            &charts,
            &SupplementalData::default(),
            &job.range,
            &job.scope,
            "",
            self.currency,
            Local::now().timestamp_millis(),
        )?;
        if job.design.flags[7] {
            privacy::redact(&mut view, &job.scope);
        }
        if !matches!(job.scope, DeviceScope::All) {
            view.optional_cards.devices.rows.clear();
        }
        share::render(&view, &job.design, total)
    }
}

pub(super) struct Studio {
    requests: Sender<Job>,
    results: Receiver<Reply>,
    generation: u64,
    latest: Option<Picture>,
    due: Option<Instant>,
    devices: Vec<String>,
}

impl Studio {
    fn new(mut renderer: Renderer, devices: Vec<String>) -> Result<Self, String> {
        let (requests, queue) = mpsc::channel::<Job>();
        let (replies, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("tokenscope-share".into())
            .spawn(move || {
                while let Ok(first) = queue.recv() {
                    let job = queue.try_iter().last().unwrap_or(first);
                    let picture = renderer.draw(&job);
                    if replies
                        .send(Reply {
                            generation: job.generation,
                            picture,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| "无法启动分享图绘制线程")?;
        Ok(Self {
            requests,
            results,
            generation: 0,
            latest: None,
            due: None,
            devices,
        })
    }

    fn update(&mut self, ui: &Share<'_>, debounce: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.latest = None;
        self.due = Some(
            Instant::now()
                + if debounce {
                    Duration::from_millis(230)
                } else {
                    Duration::ZERO
                },
        );
        ui.set_busy(true);
        ui.set_message(Default::default());
        ui.set_picture(Default::default());
    }

    fn request(&self, ui: &Share<'_>, state: &RuntimeState) -> Result<(), String> {
        let range = selected_range(ui, state.preferences.display.billing_day)?;
        let device = self
            .devices
            .get(ui.get_scope() as usize)
            .ok_or("请选择设备")?;
        let scope = parse_scope_id(device)?;
        let heatmap = &state.preferences.heatmap;
        let heat_color = format_hex_color(
            heatmap
                .color_scheme
                .base_hex(parse_hex_color(&heatmap.custom_color).unwrap_or(0x10b981)),
        );
        let mut flags =
            std::array::from_fn(|index| ui.get_flags().row_data(index).unwrap_or_default());
        flags[7] |= state.preferences.display.privacy;
        let design = Design {
            title: ui.get_title().chars().take(64).collect(),
            author: ui.get_author().chars().take(64).collect(),
            theme: ui.get_theme(),
            layout: ui.get_layout(),
            trend: ui.get_trend(),
            top: ui.get_limit() as usize,
            flags,
            heat_color,
            demo: matches!(state.mode, DataMode::Demo),
        };
        self.requests
            .send(Job {
                generation: self.generation,
                range,
                scope,
                design,
            })
            .map_err(|_| "分享图绘制线程已退出".to_owned())
    }

    fn receive(&mut self, ui: &Share<'_>) -> Result<(), String> {
        loop {
            match self.results.try_recv() {
                Ok(reply) if self.generation == reply.generation => {
                    let rendered = reply
                        .picture
                        .map_err(|_| "生成失败，请检查统计范围和数据源")?;
                    let picture = rendered.preview;
                    ui.set_pixel_width(rendered.original.width as i32);
                    ui.set_pixel_height(rendered.original.height as i32);
                    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                        &picture.rgba,
                        picture.width,
                        picture.height,
                    );
                    ui.set_picture(Image::from_rgba8(buffer));
                    ui.set_busy(false);
                    self.latest = Some(rendered.original);
                    return Ok(());
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => return Err("分享图绘制线程不可用".into()),
            }
        }
    }
}

impl RuntimeState {
    pub(super) fn open_share(&mut self, window: &AppWindow) {
        let Some(current) = self
            .current
            .as_ref()
            .filter(|data| data.selection == self.selection)
        else {
            return;
        };
        let Some(view) = &self.view else { return };
        let ui = window.global::<Share>();
        let mut heatmap = self.preferences.heatmap.clone();
        if heatmap.range != HeatmapRangeMode::Weeks12 {
            heatmap.range = HeatmapRangeMode::Weeks26;
        }
        let renderer = Renderer {
            mode: self.mode.clone(),
            source: current.data.clone(),
            range: current.selection.clone(),
            currency: self.settings.display_currency(),
            heatmap,
            cached: None,
        };
        let devices = view
            .devices
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let selected = devices
            .iter()
            .position(|id| id == &scope_id(&self.scope))
            .unwrap_or_default();
        let mut studio = match Studio::new(renderer, devices) {
            Ok(studio) => studio,
            Err(error) => {
                self.show_toast(window, &error, 2);
                return;
            }
        };
        window.invoke_dismiss_popups();
        let range = match self.selection.preset {
            RangePreset::Today => 0,
            RangePreset::SevenDays => 1,
            RangePreset::ThirtyDays => 2,
            RangePreset::All => 4,
            RangePreset::Custom => 5,
        };
        ui.set_range(range);
        ui.set_start(window.get_custom_start());
        ui.set_end(window.get_custom_end());
        ui.set_title(suggested_title(range).into());
        ui.set_author(Default::default());
        ui.set_scope(selected as i32);
        ui.set_devices(model(
            view.devices
                .iter()
                .map(|item| {
                    if item.id == "local" {
                        "仅本机".into()
                    } else {
                        item.label.as_str().into()
                    }
                })
                .collect(),
        ));
        ui.set_flags(model(vec![
            true,
            true,
            true,
            true,
            true,
            true,
            true,
            self.preferences.display.privacy,
            false,
        ]));
        ui.set_can_copy(cfg!(windows));
        studio.update(&ui, false);
        self.studio = Some(studio);
        window.set_share_open(true);
        self.poll_share(window);
    }

    pub(super) fn poll_share(&mut self, window: &AppWindow) {
        if self.studio.is_none() {
            return;
        }
        let ui = window.global::<Share>();
        if !window.get_share_open() {
            self.studio = None;
            ui.set_picture(Default::default());
            ui.set_devices(Default::default());
            ui.set_author(Default::default());
            ui.set_title(Default::default());
            return;
        }
        let Some(mut studio) = self.studio.take() else {
            return;
        };
        let result = if studio.due.is_some_and(|due| Instant::now() >= due) {
            studio.due = None;
            studio.request(&ui, self)
        } else if ui.get_busy() {
            studio.receive(&ui)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            ui.set_busy(false);
            ui.set_message(error.into());
        }
        self.studio = Some(studio);
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    window.global::<Share>().on_change(move |action, index| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Share>();
        let mut state = shared.borrow_mut();
        if !window.get_share_open() {
            return;
        }
        match action.as_str() {
            "range" if (0..=5).contains(&index) => {
                if ui.get_title() == suggested_title(ui.get_range()) {
                    ui.set_title(suggested_title(index).into());
                }
                ui.set_range(index);
            }
            "theme" if (0..=3).contains(&index) => ui.set_theme(index),
            "layout" if (0..=2).contains(&index) => ui.set_layout(index),
            "scope" if index >= 0 && (index as usize) < ui.get_devices().row_count() => {
                ui.set_scope(index)
            }
            "limit" if matches!(index, 3 | 5) => ui.set_limit(index),
            "trend" if (0..=2).contains(&index) => ui.set_trend(index),
            "flag" if (0..=8).contains(&index) => {
                let mut flags = ui.get_flags().iter().collect::<Vec<_>>();
                if index == 7 && state.preferences.display.privacy {
                    return;
                }
                if let Some(value) = flags.get_mut(index as usize) {
                    *value = !*value;
                }
                ui.set_flags(model(flags));
            }
            _ => return,
        }
        if let Some(studio) = &mut state.studio {
            studio.update(&ui, false);
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    window.global::<Share>().on_action(move |action| {
        let Some(window) = weak.upgrade() else { return };
        let ui = window.global::<Share>();
        let mut state = shared.borrow_mut();
        if action == "close" {
            window.set_share_open(false);
            state.poll_share(&window);
            return;
        }
        if !window.get_share_open() {
            return;
        }
        let masked =
            state.preferences.display.privacy || ui.get_flags().row_data(7).unwrap_or_default();
        let Some(studio) = &mut state.studio else {
            return;
        };
        if action == "edit" {
            studio.update(&ui, true);
            return;
        }
        let Some(picture) = &studio.latest else {
            return;
        };
        let result = match action.as_str() {
            "save" => picture
                .png()
                .and_then(|bytes| save_download("share", "png", &bytes))
                .map(|path| {
                    if masked {
                        "分享图已保存".into()
                    } else {
                        format!("分享图已保存至 {}", path.display())
                    }
                })
                .map_err(|error| {
                    if masked {
                        "保存分享图失败".to_owned()
                    } else {
                        error
                    }
                }),
            #[cfg(windows)]
            "copy" => picture.copy(),
            _ => return,
        };
        state.notify(&window, result);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_end_billing_preserves_the_configured_anchor() {
        let today = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let (start, end) = billing_cycle(today, 31).unwrap();
        assert_eq!(start, today);
        assert_eq!(end.to_string(), "2024-03-30");
        let (start, end) = billing_cycle(today.pred_opt().unwrap(), 31).unwrap();
        assert_eq!(start.to_string(), "2024-01-31");
        assert_eq!(end.to_string(), "2024-02-28");
    }
}
