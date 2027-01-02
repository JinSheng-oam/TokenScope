use chrono::{Local, TimeZone};

use super::{fact, model, Analysis, Context, DeviceScope};
use crate::format::{
    format_basis_points, format_compact_tokens, format_number, format_relative_time,
};
use crate::optional_cards::{format_countdown, quota_status, unified_quotas, UnifiedQuota};
use crate::{QuotaLine, UsageLine};

fn quota_line(item: &UnifiedQuota, now: i64, group: String) -> QuotaLine {
    let (label, level) = quota_status(item.remaining_basis_points);
    let expired = item.reset_at_ms.is_some_and(|reset| reset <= now);
    let tone = if item.stale || expired { 0 } else { level };
    let status = if item.stale {
        "快照已过期"
    } else if expired {
        "等待新快照"
    } else if level == 1 {
        ""
    } else {
        label
    };
    let reset = item
        .reset_at_ms
        .and_then(|stamp| Local.timestamp_millis_opt(stamp).single())
        .map(|time| time.format("%m-%d %H:%M 重置").to_string())
        .unwrap_or_else(|| "未提供重置时间".to_owned());
    let (badge, source) = if item.provider == "codex" {
        ("CX", "CODEX APP-SERVER")
    } else {
        ("AG", "LOOPBACK RPC")
    };
    QuotaLine {
        name: item.name.as_str().into(),
        period: item.period.as_str().into(),
        provider: item.provider.into(),
        remaining: format_basis_points(item.remaining_basis_points).into(),
        fraction: f32::from(item.remaining_basis_points.unwrap_or_default()) / 10_000.0,
        tone,
        status: status.into(),
        reset: reset.into(),
        countdown: format_countdown(item.reset_at_ms, now).into(),
        observed: format!(
            "更新于 {}",
            format_relative_time(Some(item.observed_at_ms), now)
        )
        .into(),
        group: group.into(),
        badge: badge.into(),
        source: source.into(),
    }
}

fn reset_bucket(stamp: Option<i64>, now: i64) -> String {
    let Some(target) = stamp.and_then(|ms| Local.timestamp_millis_opt(ms).single()) else {
        return "待定".to_owned();
    };
    let Some(today) = Local.timestamp_millis_opt(now).single() else {
        return target.format("%m-%d").to_string();
    };
    let diff = (target.date_naive() - today.date_naive()).num_days();
    match diff {
        0 => "今天".to_owned(),
        1 => "明天".to_owned(),
        _ => target.format("%m-%d").to_string(),
    }
}

pub(super) fn quotas(context: &Context<'_>, ui: &Analysis<'_>) {
    let snapshot = context.snapshot;
    if matches!(context.scope, DeviceScope::Remote(_)) {
        ui.set_empty("额度快照仅在本机保存".into());
        ui.set_codex(Default::default());
        ui.set_antigravity(Default::default());
        ui.set_resets(Default::default());
        return;
    }
    ui.set_empty("尚未读取到额度快照".into());
    let mut quota = unified_quotas(
        &snapshot.codex_quota,
        &snapshot.antigravity_quota,
        context.now,
    );
    for provider in ["codex", "antigravity"] {
        let entries = model(
            quota
                .iter()
                .filter(|item| item.provider == provider)
                .map(|item| quota_line(item, context.now, String::new()))
                .collect(),
        );
        if provider == "codex" {
            ui.set_codex(entries);
        } else {
            ui.set_antigravity(entries);
        }
    }
    quota.retain(|item| item.reset_at_ms.is_some_and(|reset| reset > context.now));
    quota.sort_by_key(|item| item.reset_at_ms);
    let mut last_bucket = String::new();
    ui.set_resets(model(
        quota
            .iter()
            .map(|item| {
                let bucket = reset_bucket(item.reset_at_ms, context.now);
                let heading = if bucket != last_bucket {
                    last_bucket = bucket.clone();
                    bucket
                } else {
                    String::new()
                };
                quota_line(item, context.now, heading)
            })
            .collect(),
    ));
    let activity = &snapshot.antigravity_activity;
    if activity.conversations > 0 || activity.known_turns > 0 || activity.unknown_turns > 0 {
        let mut items = vec![
            fact(
                "Antigravity 会话",
                format_number(activity.conversations),
                "",
            ),
            fact("已知响应次数", format_number(activity.known_turns), ""),
            fact("未知回合", format_number(activity.unknown_turns), ""),
        ];
        items.extend(
            activity.by_model.iter().map(|(name, count)| {
                fact(name.as_str(), format!("{} 次", format_number(*count)), "")
            }),
        );
        ui.set_extra(model(items));
    }
}

pub(super) fn devices(context: &Context<'_>, ui: &Analysis<'_>) {
    let snapshot = context.snapshot;
    let data = &context.view.optional_cards.devices;
    let current = super::super::scope_id(context.scope);
    ui.set_summary(model(vec![
        fact(
            "已识别设备",
            format!("{} 台", data.rows.len()),
            format!("本机 1 台 · 远端 {} 台", data.rows.len().saturating_sub(1)),
        ),
        fact(
            "本机 Token",
            format_compact_tokens(snapshot.local.total_tokens),
            format!("{} 笔记录", format_number(snapshot.local.record_count)),
        ),
        fact(
            "远端 Token",
            format_compact_tokens(snapshot.remote.total_tokens),
            format!("{} 笔记录", format_number(snapshot.remote.record_count)),
        ),
    ]));
    ui.set_extra(model(
        data.facts
            .iter()
            .map(|item| fact(item.label.as_str(), item.value.as_str(), ""))
            .collect(),
    ));
    ui.set_message(data.badge.as_str().into());
    ui.set_rows(model(
        data.rows
            .iter()
            .map(|row| {
                let id = if row.key == "local" {
                    row.key.clone()
                } else {
                    format!("device:{}", row.key)
                };
                UsageLine {
                    position: i32::from(id == current),
                    key: id.into(),
                    name: row.label.as_str().into(),
                    subtitle: row.detail.as_str().into(),
                    tokens: row.value.as_str().into(),
                    share: row.share.as_str().into(),
                    fraction: row.bar,
                    ..UsageLine::default()
                }
            })
            .collect(),
    ));
}

pub(in crate::runtime) fn refresh_remote_drilldown(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    selected_index: i32,
    sync_ui: &crate::SyncUi<'_>,
) {
    let mut remote_ids: Vec<(String, String)> = snapshot
        .remote_by_device
        .iter()
        .map(|d| {
            let short = if d.owner_device_id.len() > 8 {
                &d.owner_device_id[d.owner_device_id.len() - 8..]
            } else {
                d.owner_device_id.as_str()
            };
            (d.owner_device_id.clone(), format!("远端设备 {short}"))
        })
        .collect();
    for entry in snapshot
        .remote_by_tool
        .iter()
        .chain(snapshot.remote_by_model.iter())
    {
        if !remote_ids
            .iter()
            .any(|(id, _)| id == &entry.owner_device_id)
        {
            remote_ids.push((entry.owner_device_id.clone(), entry.owner_device_id.clone()));
        }
    }
    if remote_ids.is_empty() {
        sync_ui.set_remote_device_options(Default::default());
        sync_ui.set_remote_device_index(0);
        sync_ui.set_remote_tools(Default::default());
        sync_ui.set_remote_models(Default::default());
        return;
    }
    let mut options: Vec<slint::SharedString> = vec!["全部远端设备".into()];
    options.extend(remote_ids.iter().map(|(_, name)| name.as_str().into()));
    let clamped = (selected_index.max(0) as usize).min(remote_ids.len());
    let target_id = clamped
        .checked_sub(1)
        .and_then(|idx| remote_ids.get(idx))
        .map(|(id, _)| id.as_str());

    let aggregate = |rows: &[tokenscope_local_store::RemoteUsageBreakdown], is_tool: bool| {
        let mut map = std::collections::BTreeMap::<String, u64>::new();
        for row in rows {
            if target_id.is_some_and(|id| id != row.owner_device_id) {
                continue;
            }
            let key = if is_tool {
                crate::format::format_tool_label(&row.key).to_owned()
            } else if row.label.trim().is_empty() || row.key == "unknown-model" {
                "来源未提供模型".to_owned()
            } else {
                row.label.clone()
            };
            *map.entry(key).or_default() += row.total_tokens;
        }
        let total: u64 = map.values().sum::<u64>().max(1);
        let mut items: Vec<(String, u64)> = map.into_iter().collect();
        items.sort_by(|a, b| b.1.cmp(&a.1));
        items.truncate(12);
        model(
            items
                .into_iter()
                .map(|(label, tokens)| {
                    fact(
                        label,
                        format_compact_tokens(tokens),
                        format!("{:.1}%", tokens as f64 / total as f64 * 100.0),
                    )
                })
                .collect(),
        )
    };

    sync_ui.set_remote_device_options(model(options));
    sync_ui.set_remote_device_index(clamped as i32);
    sync_ui.set_remote_tools(aggregate(&snapshot.remote_by_tool, true));
    sync_ui.set_remote_models(aggregate(&snapshot.remote_by_model, false));
}
