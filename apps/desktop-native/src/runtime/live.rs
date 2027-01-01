use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::{DataMode, SessionActivityView};
use crate::{agent, session_activity, AppWindow, Navigation, Page, PreferencesUi};
use slint::ComponentHandle;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A worker can outlive a hidden or re-created window. Retire file watchers
/// after the last pending read, even when its reply has been discarded.
#[derive(Default)]
struct Watch;
impl Drop for Watch {
    fn drop(&mut self) {
        session_activity::stop_watching();
    }
}

#[derive(Default)]
pub(super) struct Connection {
    probe: Job<(agent::State, Option<String>)>,
    next_probe: Option<Instant>,
    activity: Job<Vec<SessionActivityView>>,
    next_activity: Option<Instant>,
    watch: Option<Arc<Watch>>,
    state: Option<agent::State>,
}

impl Connection {
    pub(super) fn ready(&mut self) {
        self.next_activity = None;
        self.next_probe = None;
    }
    pub(super) fn reset(&mut self, window: &AppWindow) {
        *self = Self::default();
        let ui = window.global::<PreferencesUi>();
        ui.set_agent_busy(false);
        ui.set_agent_status("正在检查…".into());
        ui.set_agent_button(Default::default());
        ui.set_live_confirm(false);
        ui.set_agent_confirm(false);
    }
}

impl RuntimeState {
    pub(super) fn agent_action(&mut self, window: &AppWindow, change: bool) {
        let DataMode::Live(path) = self.mode.clone() else {
            return;
        };
        if self.live.probe.is_some() {
            return;
        }
        let ui = window.global::<PreferencesUi>();
        let before = self.live.state;
        let job = spawn(move || {
            let mut state = agent::status(&path)?;
            let mut response = None;
            if change {
                if Some(state) != before {
                    return Err("采集器状态已变化，请重新确认".into());
                }
                response = Some(match state {
                    agent::State::Owned => agent::stop()?,
                    agent::State::Stopped => agent::start(&path)?,
                    _ => return Err("无法操作外部采集器".into()),
                });
                state = agent::status(&path)?;
            }
            Ok((state, response))
        });
        ui.set_agent_confirm(false);
        self.live.next_probe = Some(Instant::now() + Duration::from_secs(15));
        match job {
            Ok(job) => {
                self.live.probe = Some(job);
                ui.set_agent_busy(change);
            }
            Err(error) => ui.set_agent_status(error.into()),
        }
    }

    pub(super) fn poll_live(&mut self, window: &AppWindow) {
        if !matches!(self.mode, DataMode::Live(_)) {
            return;
        }
        let page = window.global::<Navigation>().get_current().id;
        if let Some(result) = receive(&mut self.live.probe) {
            let ui = window.global::<PreferencesUi>();
            ui.set_agent_busy(false);
            match result {
                Ok((status, notice)) => {
                    let (label, button) = match status {
                        agent::State::Owned => ("由当前窗口所属的原生应用管理", "停止采集"),
                        agent::State::External => ("外部采集器运行中，已复用", ""),
                        agent::State::Stopped => ("未运行", "启动采集"),
                        agent::State::Missing => {
                            ("未找到 tokenscope-agent，请先构建本机采集器", "")
                        }
                    };
                    if self.live.state != Some(status) {
                        ui.set_agent_confirm(false);
                    }
                    self.live.state = Some(status);
                    ui.set_agent_status(label.into());
                    ui.set_agent_button(button.into());
                    if let Some(message) = notice {
                        self.show_toast(window, &message, 0);
                        self.refresh(window);
                    }
                }
                Err(error) => {
                    self.live.state = None;
                    ui.set_agent_status(error.into());
                    ui.set_agent_button(Default::default());
                }
            }
        }
        if page == Page::Settings && self.live.next_probe.is_none_or(|at| Instant::now() >= at) {
            self.agent_action(window, false);
        }
        if let Some(result) = receive(&mut self.live.activity) {
            if let (Ok(items), Some(current)) = (result, &mut self.current) {
                let data = &mut current.data.supplemental;
                let changed = !data.availability.session_activity || data.session_activity != items;
                data.session_activity = items;
                data.availability.session_activity = true;
                if changed {
                    if let Err(error) = self.rebuild_view(window) {
                        self.show_toast(window, &error, 2);
                    }
                }
            }
        }
        if !matches!(page, Page::Sessions | Page::Overview)
            || self.live.activity.is_some()
            || self
                .live
                .next_activity
                .is_some_and(|at| Instant::now() < at)
            || self.preferences.display.privacy
            || !window.window().is_visible()
        {
            return;
        }
        let Some(current) = &self.current else {
            return;
        };
        let Some(path) = self
            .preferences_path
            .as_deref()
            .map(|p| p.with_file_name("session-speed-snapshots.json"))
        else {
            return;
        };
        let mut requested: Vec<_> = current
            .data
            .snapshot
            .session_usage
            .sessions
            .iter()
            .map(|row| (row.tool_id.clone(), row.session_id.clone()))
            .collect();
        requested.extend(
            self.analysis
                .session_targets
                .values()
                .map(|target| (target.tool.clone(), target.id.clone())),
        );
        requested.sort();
        requested.dedup();
        let watch = Arc::clone(self.live.watch.get_or_insert_with(Default::default));
        self.live.next_activity = Some(Instant::now() + Duration::from_secs(3));
        self.live.activity = spawn(move || {
            let _watch = watch;
            session_activity::collect(&path, &requested)
        })
        .ok();
    }
}
