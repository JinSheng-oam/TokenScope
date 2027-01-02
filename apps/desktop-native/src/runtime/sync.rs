use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};
use tokenscope_config::update_network::UpdateProxyMode;
use tokenscope_sync_client::pairing::DeviceSummary;

use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::sync_ops;
use crate::{AppWindow, RemoteDeviceRow, SyncUi};

enum Reply {
    Loaded(sync_ops::SyncOverview),
    Message(String),
    Renamed(String),
    WebDavDevices(Vec<DeviceSummary>),
    HubDevices(Vec<DeviceSummary>),
    HubRenamed(String),
    HubPaired(String),
    UpdateChecked(sync_ops::ReleaseCheck),
    ProxySaved(String),
    ProxyTested(String),
    AiSaved(crate::ai_ops::AiConfig),
    AiModels(Vec<String>),
}

#[derive(Default)]
pub(super) struct SyncState {
    job: Job<Reply>,
    loaded: bool,
    ai_models: Vec<String>,
}

fn device_rows(items: Vec<DeviceSummary>) -> ModelRc<RemoteDeviceRow> {
    ModelRc::new(VecModel::from(
        items
            .into_iter()
            .map(|d| {
                let seen = d
                    .last_seen_ms
                    .and_then(chrono::DateTime::from_timestamp_millis)
                    .map(|t| {
                        t.with_timezone(&chrono::Local)
                            .format("%m-%d %H:%M")
                            .to_string()
                    })
                    .unwrap_or_else(|| "—".to_owned());
                RemoteDeviceRow {
                    id: d.device_id.into(),
                    name: d.display_name.into(),
                    detail: format!("{} · v{} · {}", d.os_name, d.app_version, d.time_zone).into(),
                    seen: seen.into(),
                    revoked: d.revoked_at_ms.is_some(),
                }
            })
            .collect::<Vec<_>>(),
    ))
}

impl SyncState {
    pub(super) fn reset(&mut self, window: &AppWindow, mode: &DataMode) {
        self.job = None;
        self.loaded = false;
        let ui = window.global::<SyncUi>();
        ui.set_live(matches!(mode, DataMode::Live(_)));
        ui.set_busy(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_webdav_password(Default::default());
        ui.set_hub_pairing_code(Default::default());
        ui.set_webdav_devices(Default::default());
        ui.set_hub_devices(Default::default());
        ui.set_webdav_has_password(false);
        ui.set_webdav_last_sync(Default::default());
        ui.set_hub_paired(false);
        ui.set_hub_renaming(false);
        ui.set_webdav_confirm_disconnect(false);
        ui.set_hub_confirm_disconnect(false);
        ui.set_renaming_local(false);
    }

    fn dispatch(
        &mut self,
        ui: &SyncUi<'_>,
        work: impl FnOnce() -> Result<Reply, String> + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        ui.set_error(Default::default());
        ui.set_notice(Default::default());
        match spawn(work) {
            Ok(job) => {
                self.job = Some(job);
                ui.set_busy(true);
            }
            Err(error) => ui.set_error(error.into()),
        }
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<SyncUi>();
    let cfg = sync_ops::load_proxy_config();
    ui.set_proxy_mode(match cfg.mode {
        UpdateProxyMode::System => 0,
        UpdateProxyMode::Direct => 1,
        UpdateProxyMode::Custom => 2,
    });
    ui.set_proxy_url(cfg.url.into());
    let ai = crate::ai_ops::load_config();
    ui.set_ai_mode(i32::from(crate::ai_ops::is_codex_mode(&ai.mode)));
    ui.set_ai_api_url(ai.api_url.into());
    ui.set_ai_model(ai.model.into());
    ui.set_ai_has_key(ai.has_api_key);

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, arg| {
        if let Some(window) = weak.upgrade() {
            shared
                .borrow_mut()
                .sync_command(&window, action.as_str(), arg.as_str());
        }
    });

    let auto_update = state.borrow().preferences.display.auto_check_updates;
    let last_check = state.borrow().preferences.display.last_update_check_ms;
    ui.set_auto_check_updates(auto_update);
    if cfg!(not(test))
        && auto_update
        && std::env::var_os("TOKENSCOPE_CAPTURE_DIR").is_none()
        && std::env::var_os("TOKENSCOPE_NATIVE_NO_UPDATE_CHECK").is_none()
    {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let day_ms = 24 * 60 * 60 * 1000;
        if last_check.is_none_or(|prev| now_ms.saturating_sub(prev) >= day_ms) {
            state.borrow_mut().sync.dispatch(&ui, || {
                sync_ops::check_latest_release().map(Reply::UpdateChecked)
            });
        }
    }
}

impl RuntimeState {
    pub(super) fn enter_devices(&mut self, window: &AppWindow) {
        let ui = window.global::<SyncUi>();
        let DataMode::Live(db) = self.mode.clone() else {
            ui.set_live(false);
            return;
        };
        ui.set_live(true);
        if !self.sync.loaded {
            self.sync
                .dispatch(&ui, move || sync_ops::load_overview(&db).map(Reply::Loaded));
        }
    }

    pub(super) fn poll_sync(&mut self, window: &AppWindow) {
        let Some(result) = receive(&mut self.sync.job) else {
            return;
        };
        let ui = window.global::<SyncUi>();
        ui.set_busy(false);
        match result {
            Ok(Reply::Loaded(info)) => {
                self.sync.loaded = true;
                ui.set_webdav_enabled(info.webdav_enabled);
                ui.set_webdav_has_password(info.webdav_has_password);
                ui.set_webdav_url(info.webdav_url.into());
                ui.set_webdav_username(info.webdav_username.into());
                ui.set_hub_url(info.hub_url.into());
                ui.set_hub_paired(info.hub_paired);
                ui.set_local_device_name_or_clear(&info.local_device_name, &info.local_device_id);
                ui.set_webdav_stats(info.stats_text.into());
            }
            Ok(Reply::Message(msg)) => {
                ui.set_notice(msg.as_str().into());
                ui.set_webdav_password(Default::default());
                if msg.contains("同步完成") || msg.contains("迁移") {
                    ui.set_webdav_last_sync(
                        chrono::Local::now().format("%H:%M:%S").to_string().into(),
                    );
                }
                if let DataMode::Live(db) = self.mode.clone() {
                    if let Ok(info) = sync_ops::load_overview(&db) {
                        ui.set_webdav_enabled(info.webdav_enabled);
                        ui.set_webdav_has_password(info.webdav_has_password);
                        ui.set_webdav_stats(info.stats_text.into());
                        ui.set_hub_url(info.hub_url.into());
                        ui.set_hub_paired(info.hub_paired);
                    }
                }
                self.show_toast(window, &msg, 0);
            }
            Ok(Reply::HubRenamed(name)) => {
                ui.set_hub_renaming(false);
                ui.set_local_name(name.as_str().into());
                ui.set_notice(format!("已在 Hub 更新本机名称为「{name}」").into());
                self.show_toast(window, "已更新 Hub 设备名称", 0);
            }
            Ok(Reply::Renamed(name)) => {
                ui.set_local_name(name.as_str().into());
                ui.set_renaming_local(false);
                ui.set_notice(format!("已更新本机名称为「{name}」").into());
                self.refresh(window);
            }
            Ok(Reply::WebDavDevices(items)) => {
                let count = items.len();
                ui.set_webdav_devices(device_rows(items));
                ui.set_notice(format!("已读取 {count} 台 WebDAV 远端设备").into());
            }
            Ok(Reply::HubDevices(items)) => {
                let count = items.len();
                ui.set_hub_devices(device_rows(items));
                ui.set_notice(format!("已读取 {count} 台 Hub 设备").into());
            }
            Ok(Reply::HubPaired(msg)) => {
                // One-use pairing code must be cleared from transient form state.
                ui.set_hub_pairing_code(Default::default());
                ui.set_hub_paired(true);
                ui.set_notice(msg.as_str().into());
                self.show_toast(window, &msg, 0);
            }
            Ok(Reply::UpdateChecked(check)) => {
                let ignored = self.preferences.display.ignored_update_version.as_str();
                let show_badge = check.has_update && check.latest_version != ignored;
                self.preferences.display.last_update_check_ms =
                    Some(chrono::Utc::now().timestamp_millis());
                self.persist_preferences(window);
                ui.set_update_available(check.has_update);
                ui.set_update_latest_version(check.latest_version.as_str().into());
                ui.set_update_release_url(check.release_url.as_str().into());
                ui.set_update_status(check.summary_text.as_str().into());
                window
                    .global::<crate::Navigation>()
                    .set_has_update(show_badge);
                if show_badge {
                    self.show_toast(window, &check.summary_text, 0);
                }
            }
            Ok(Reply::ProxySaved(msg)) => {
                ui.set_proxy_status(msg.as_str().into());
                self.show_toast(window, &msg, 0);
            }
            Ok(Reply::ProxyTested(msg)) => {
                ui.set_proxy_status(msg.as_str().into());
                self.show_toast(window, &msg, 0);
            }
            Ok(Reply::AiSaved(cfg)) => {
                ui.set_ai_mode(i32::from(crate::ai_ops::is_codex_mode(&cfg.mode)));
                ui.set_ai_api_url(cfg.api_url.into());
                ui.set_ai_model(cfg.model.into());
                ui.set_ai_has_key(cfg.has_api_key);
                ui.set_ai_api_key(Default::default());
                ui.set_ai_status("已保存 AI 助手设置".into());
                self.show_toast(window, "已保存 AI 助手设置", 0);
            }
            Ok(Reply::AiModels(models)) => {
                self.sync.ai_models = models.clone();
                let current = ui.get_ai_model().to_string();
                let idx = models.iter().position(|m| m == &current).unwrap_or(0);
                let slint_models: Vec<slint::SharedString> =
                    models.iter().map(|m| m.as_str().into()).collect();
                ui.set_ai_models(ModelRc::new(VecModel::from(slint_models)));
                let msg = if let Some(first) = models.first() {
                    if current.trim().is_empty() {
                        ui.set_ai_model(first.as_str().into());
                        ui.set_ai_model_index(0);
                    } else {
                        ui.set_ai_model_index(idx as i32);
                    }
                    format!("已读取 {} 个模型（首个：{first}）", models.len())
                } else {
                    ui.set_ai_model_index(-1);
                    "接口未返回可用模型".into()
                };
                ui.set_ai_status(msg.as_str().into());
                self.show_toast(window, &msg, 0);
            }
            Err(error) => {
                ui.set_error(error.as_str().into());
                self.show_toast(window, &error, 2);
            }
        }
    }

    fn sync_command(&mut self, window: &AppWindow, action: &str, arg: &str) {
        let ui = window.global::<SyncUi>();
        match action {
            "proxy-save" => {
                let mode = ui.get_proxy_mode();
                let url = ui.get_proxy_url().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::save_proxy_config(mode, &url)?;
                    Ok(Reply::ProxySaved("已保存网络代理设置".into()))
                });
                return;
            }
            "proxy-test" => {
                let mode = ui.get_proxy_mode();
                let url = ui.get_proxy_url().to_string();
                ui.set_proxy_status("正在测试连接…".into());
                self.sync.dispatch(&ui, move || {
                    sync_ops::test_proxy_connection(mode, &url).map(Reply::ProxyTested)
                });
                return;
            }
            "ai-pick-model" => {
                if let Ok(index) = arg.parse::<usize>() {
                    if let Some(model) = self.sync.ai_models.get(index) {
                        ui.set_ai_model_index(index as i32);
                        ui.set_ai_model(model.as_str().into());
                    }
                }
                return;
            }
            "remote-pick" => {
                if let Ok(index) = arg.parse::<i32>() {
                    if let Some(current) = self.current.as_ref() {
                        super::analysis::status::refresh_remote_drilldown(
                            &current.data.snapshot,
                            index,
                            &ui,
                        );
                    }
                }
                return;
            }
            "check-update" => {
                ui.set_update_status("正在检查更新…".into());
                self.sync.dispatch(&ui, || {
                    sync_ops::check_latest_release().map(Reply::UpdateChecked)
                });
                return;
            }
            "open-release" => {
                let url = ui.get_update_release_url().to_string();
                let target = if url.is_empty() {
                    "https://github.com/JinSheng-oam/TokenScope/releases/latest"
                } else {
                    url.as_str()
                };
                if webbrowser::open(target).is_err() {
                    self.show_toast(window, "无法打开默认浏览器", 2);
                }
                return;
            }
            "ignore-update" => {
                let ver = ui.get_update_latest_version().to_string();
                if !ver.is_empty() {
                    self.preferences.display.ignored_update_version = ver.clone();
                    self.persist_preferences(window);
                    window.global::<crate::Navigation>().set_has_update(false);
                    ui.set_update_status(format!("已忽略 v{ver} 提醒").into());
                    self.show_toast(window, &format!("已忽略 v{ver} 提醒"), 0);
                }
                return;
            }
            "ai-save" | "ai-clear-key" => {
                let mode = if ui.get_ai_mode() == 1 {
                    "codex"
                } else {
                    "openai"
                };
                let api_url = ui.get_ai_api_url().to_string();
                let model = ui.get_ai_model().to_string();
                let api_key = ui.get_ai_api_key().to_string();
                let clear_key = action == "ai-clear-key";
                self.sync.dispatch(&ui, move || {
                    crate::ai_ops::save_config(mode, &api_url, &model, &api_key, clear_key)
                        .map(Reply::AiSaved)
                });
                return;
            }
            "ai-models" => {
                let mode = if ui.get_ai_mode() == 1 {
                    "codex"
                } else {
                    "openai"
                };
                let api_url = ui.get_ai_api_url().to_string();
                let api_key = ui.get_ai_api_key().to_string();
                self.sync.dispatch(&ui, move || {
                    crate::ai_ops::fetch_models(mode, &api_url, &api_key).map(Reply::AiModels)
                });
                return;
            }
            "rename-begin" => {
                ui.set_local_name_draft(ui.get_local_name());
                ui.set_renaming_local(true);
                return;
            }
            _ => {}
        }

        let DataMode::Live(db) = self.mode.clone() else {
            return;
        };
        match action {
            "rename-save" => {
                let name = ui.get_local_name_draft().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::rename_local_device(&db, &name).map(Reply::Renamed)
                });
            }
            "webdav-test" => {
                let url = ui.get_webdav_url().to_string();
                let username = ui.get_webdav_username().to_string();
                let password = ui.get_webdav_password().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::test_webdav(&url, &username, password).map(Reply::Message)
                });
            }
            "webdav-save" => {
                let url = ui.get_webdav_url().to_string();
                let username = ui.get_webdav_username().to_string();
                let password = ui.get_webdav_password().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::save_webdav(&url, &username, password).map(Reply::Message)
                });
            }
            "webdav-disconnect" => {
                self.sync
                    .dispatch(&ui, || sync_ops::disconnect_webdav().map(Reply::Message));
            }
            "webdav-devices" => {
                self.sync.dispatch(&ui, || {
                    sync_ops::list_webdav_devices().map(Reply::WebDavDevices)
                });
            }
            "webdav-sync" => {
                self.sync.dispatch(&ui, move || {
                    sync_ops::sync_webdav(&db, false).map(Reply::Message)
                });
            }
            "webdav-resync" => {
                self.sync.dispatch(&ui, move || {
                    sync_ops::sync_webdav(&db, true).map(Reply::Message)
                });
            }
            "webdav-migrate" => {
                let url = ui.get_migrate_url().to_string();
                let username = ui.get_migrate_username().to_string();
                let password = ui.get_migrate_password().to_string();
                let mode = ui.get_migrate_mode();
                let reset_cursor = ui.get_migrate_reset_cursor();
                ui.set_webdav_migrating(false);
                ui.set_migrate_password(Default::default());
                self.sync.dispatch(&ui, move || {
                    sync_ops::migrate_webdav(&db, &url, &username, password, mode, reset_cursor)
                        .map(Reply::Message)
                });
            }
            "hub-rename" => {
                let hub_url = ui.get_hub_url().to_string();
                let new_name = ui.get_hub_rename_draft().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::rename_hub_device(&db, &hub_url, &new_name).map(Reply::HubRenamed)
                });
            }
            "hub-pair" => {
                let hub_url = ui.get_hub_url().to_string();
                let pairing_code = ui.get_hub_pairing_code().to_string();
                let display_name = ui.get_hub_display_name().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::pair_hub(&db, &hub_url, pairing_code, &display_name)
                        .map(Reply::HubPaired)
                });
            }
            "hub-devices" => {
                let hub_url = ui.get_hub_url().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::list_hub_devices(&db, &hub_url).map(Reply::HubDevices)
                });
            }
            "hub-rotate" => {
                let hub_url = ui.get_hub_url().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::rotate_hub_token(&db, &hub_url).map(Reply::Message)
                });
            }
            "hub-disconnect" => {
                let hub_url = ui.get_hub_url().to_string();
                self.sync.dispatch(&ui, move || {
                    sync_ops::disconnect_hub(&db, &hub_url).map(Reply::Message)
                });
            }
            _ => {}
        }
    }
}

trait LocalNameExt {
    fn set_local_device_name_or_clear(&self, name: &str, id: &str);
}

impl LocalNameExt for SyncUi<'_> {
    fn set_local_device_name_or_clear(&self, name: &str, id: &str) {
        self.set_local_name(name.into());
        self.set_local_id(id.into());
    }
}
