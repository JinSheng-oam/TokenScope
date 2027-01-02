use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::{Analysis, AppWindow, Navigation, Page};
use serde::de::DeserializeOwned;
use slint::ComponentHandle;
use tokenscope_local_store::{AntigravityQuota, CodexQuota, DashboardSnapshot};

const STALE: Duration = Duration::from_secs(150);
const GRACE: Duration = Duration::from_secs(20);
const MAX_REPLY: u64 = 4 * 1024 * 1024;

fn query<T: DeserializeOwned>(flag: &str, name: &str) -> Result<Vec<T>, String> {
    let binary = crate::paths::agent_binary().ok_or("未找到本机采集器")?;
    let mut command = Command::new(binary);
    // The query-only CLI never opens the database or acquires the writer lock.
    command
        .arg(flag)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|_| format!("无法启动 {name} 额度查询"))?;
    let stdout = child.stdout.take().ok_or("无法读取查询结果")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_REPLY + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                // Only the stateless query child launched above can be stopped here.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} 额度查询超时，请稍后重试"));
            }
        }
    };
    let bytes = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("额度响应读取失败")?;
    if !result || bytes.len() as u64 > MAX_REPLY {
        return Err(format!("{name} 查询失败，请确认本机客户端已登录"));
    }
    let rows: Vec<T> =
        serde_json::from_slice(&bytes).map_err(|_| format!("{name} 额度格式无效"))?;
    if rows.is_empty() {
        return Err(format!("{name} 未返回可用额度窗口"));
    }
    Ok(rows)
}

/// Keep each window's newest observation. A measured zero must survive, and
/// a missing observation must never be converted into an exhausted quota.
fn merge<T: Clone>(
    rows: &mut Vec<T>,
    pending: &mut Vec<T>,
    same: impl Fn(&T, &T) -> bool,
    observed: impl Fn(&T) -> i64,
) {
    pending.retain(|fresh| {
        if let Some(found) = rows.iter_mut().find(|stored| same(stored, fresh)) {
            if observed(found) > observed(fresh) {
                return false;
            }
            if observed(found) == observed(fresh) {
                return true;
            }
            found.clone_from(fresh);
        } else {
            rows.push(fresh.clone());
        }
        true
    });
}

#[derive(Default)]
pub(super) struct Quotas {
    codex: Job<Vec<CodexQuota>>,
    ag: Job<Vec<AntigravityQuota>>,
    codex_data: Vec<CodexQuota>,
    ag_data: Vec<AntigravityQuota>,
    visible: Option<Instant>,
    last: Option<Instant>,
}

impl Quotas {
    pub(super) fn apply(&mut self, snapshot: &mut Arc<DashboardSnapshot>) {
        if self.codex_data.is_empty() && self.ag_data.is_empty() {
            return;
        }
        let snapshot = Arc::make_mut(snapshot);
        merge(
            &mut snapshot.codex_quota,
            &mut self.codex_data,
            |a, b| {
                a.source_id == b.source_id
                    && a.pool_id == b.pool_id
                    && a.window_duration_minutes == b.window_duration_minutes
            },
            |row| row.observed_at_ms,
        );
        merge(
            &mut snapshot.antigravity_quota,
            &mut self.ag_data,
            |a, b| {
                a.source_id == b.source_id && a.pool_id == b.pool_id && a.window_id == b.window_id
            },
            |row| row.observed_at_ms,
        );
    }

    pub(super) fn reset(&mut self, window: &AppWindow) {
        *self = Self::default();
        let ui = window.global::<Analysis>();
        ui.set_quota_busy(false);
        ui.set_codex_busy(false);
        ui.set_ag_busy(false);
        ui.set_codex_error(Default::default());
        ui.set_ag_error(Default::default());
    }

    fn query(&mut self, window: &AppWindow, both: bool) {
        let ui = window.global::<Analysis>();
        if self.codex.is_none() {
            self.last = Some(Instant::now());
            ui.set_codex_error(Default::default());
            match spawn(|| query("--query-codex-quota-json", "Codex")) {
                Ok(task) => self.codex = Some(task),
                Err(error) => ui.set_codex_error(error.into()),
            }
        }
        if both && self.ag.is_none() {
            ui.set_ag_error(Default::default());
            match spawn(|| query("--query-antigravity-quota-json", "Antigravity")) {
                Ok(task) => self.ag = Some(task),
                Err(error) => ui.set_ag_error(error.into()),
            }
        }
        ui.set_codex_busy(self.codex.is_some());
        ui.set_ag_busy(self.ag.is_some());
        ui.set_quota_busy(self.codex.is_some() || self.ag.is_some());
    }
}

impl RuntimeState {
    pub(super) fn refresh_quota(&mut self, window: &AppWindow) {
        if matches!(self.mode, DataMode::Live(_)) {
            self.quotas.query(window, true);
        } else {
            self.refresh(window);
        }
    }
    pub(super) fn poll_quotas(&mut self, window: &AppWindow) {
        if !matches!(self.mode, DataMode::Live(_)) {
            return;
        }
        let ui = window.global::<Analysis>();
        let mut changed = false;
        if let Some(result) = receive(&mut self.quotas.codex) {
            match result {
                Ok(rows) => {
                    self.quotas.codex_data = rows;
                    changed = true;
                }
                Err(error) => ui.set_codex_error(error.into()),
            }
        }
        if let Some(result) = receive(&mut self.quotas.ag) {
            match result {
                Ok(rows) => {
                    self.quotas.ag_data = rows;
                    changed = true;
                }
                Err(error) => ui.set_ag_error(error.into()),
            }
        }
        ui.set_codex_busy(self.quotas.codex.is_some());
        ui.set_ag_busy(self.quotas.ag.is_some());
        ui.set_quota_busy(self.quotas.codex.is_some() || self.quotas.ag.is_some());
        if changed {
            if let Some(current) = &mut self.current {
                self.quotas.apply(&mut current.data.snapshot);
                if let Err(error) = self.rebuild_view(window) {
                    self.show_toast(window, &error, 2);
                }
            }
        }
        if window.global::<Navigation>().get_current().id != Page::Quota
            || !window.window().is_visible()
        {
            self.quotas.visible = None;
            return;
        }
        let newest = self
            .current
            .as_ref()
            .and_then(|current| {
                current
                    .data
                    .snapshot
                    .codex_quota
                    .iter()
                    .map(|row| row.observed_at_ms)
                    .max()
            })
            .unwrap_or_default();
        if self
            .quotas
            .visible
            .get_or_insert_with(Instant::now)
            .elapsed()
            >= GRACE
            && self.quotas.last.is_none_or(|last| last.elapsed() >= STALE)
            && chrono::Utc::now().timestamp_millis().saturating_sub(newest)
                >= STALE.as_millis() as i64
        {
            self.quotas.query(window, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_replies_cannot_overwrite_fresh_zeros_or_missing_amounts() {
        let mut stored = vec![(0, 70, Some(0)), (1, 40, None)];
        let mut fresh = vec![(0, 60, Some(100)), (1, 44, Some(0)), (2, 80, None)];
        merge(&mut stored, &mut fresh, |a, b| a.0 == b.0, |a| a.1);
        assert_eq!(
            stored,
            vec![(0, 70, Some(0)), (1, 44, Some(0)), (2, 80, None)]
        );
        assert_eq!(fresh.len(), 2);
    }
}
