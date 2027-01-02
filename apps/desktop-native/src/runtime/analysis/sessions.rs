use chrono::{Datelike, TimeZone};
use chrono_tz::Tz;
use serde_json::json;
use slint::SharedString;
use tokenscope_local_store::{
    SessionAnalysisPage, SessionFilterOption, SessionFilterOptions, SessionUsage, SessionUsagePage,
};

use super::worker::{Filters, Query, ResultPage};
use super::{
    fact, int, model, strings, Analysis, AnalysisState, Context, DataMode, Details, DeviceScope,
    PrecisionPill, Report, SessionDetailData, SessionModelDetail,
};
use crate::format::{format_number, format_ratio, format_relative_time, format_tool_label};
use crate::privacy;
use crate::view_model::build_local_sessions;
use crate::SessionLine;

fn project(context: &Context<'_>, key: &str) -> String {
    let name = context
        .snapshot
        .by_project
        .iter()
        .find(|row| row.key == key)
        .map(|row| row.label.as_str())
        .unwrap_or("项目名称未提供");
    if context.privacy {
        privacy::project(name, key)
    } else {
        name.to_owned()
    }
}

fn add_option(values: &mut Vec<SessionFilterOption>, key: &str, label: &str) {
    if let Some(option) = values.iter_mut().find(|item| item.key == key) {
        option.session_count += 1;
    } else {
        values.push(SessionFilterOption {
            key: key.into(),
            label: label.into(),
            session_count: 1,
        });
    }
}

fn demo_page(
    context: &Context<'_>,
    filters: &Filters,
    offset: usize,
    size: usize,
) -> SessionAnalysisPage {
    let mut options = SessionFilterOptions::default();
    let mut selected = Vec::new();
    let needle = filters.search.trim().to_lowercase();
    for row in &context.snapshot.session_usage.sessions {
        add_option(
            &mut options.tools,
            &row.tool_id,
            format_tool_label(&row.tool_id),
        );
        let mut terms = vec![row.tool_id.clone()];
        if !context.privacy {
            terms.extend(row.display_name.clone());
            terms.push(row.session_id.clone());
        }
        for model_id in row
            .models
            .iter()
            .filter_map(|model| model.model_id.as_ref())
        {
            add_option(&mut options.models, model_id, model_id);
            terms.push(model_id.clone());
        }
        for key in &row.project_ids {
            let label = project(context, key);
            add_option(&mut options.projects, key, &label);
            terms.push(label);
        }
        if !filters.tool.is_empty() && filters.tool != row.tool_id {
            continue;
        }
        if !filters.model.is_empty()
            && !row
                .models
                .iter()
                .any(|model| model.model_id.as_deref() == Some(filters.model.as_str()))
        {
            continue;
        }
        if !filters.project.is_empty() && !row.project_ids.contains(&filters.project) {
            continue;
        }
        if !needle.is_empty()
            && !terms
                .iter()
                .any(|term| term.to_lowercase().contains(&needle))
        {
            continue;
        }
        selected.push(row);
    }
    let total = selected.len() as u64;
    let sessions = selected
        .into_iter()
        .skip(offset)
        .take(size)
        .cloned()
        .collect();
    SessionAnalysisPage {
        page: SessionUsagePage {
            sessions,
            total,
            offset: offset as u64,
            limit: size as u32,
        },
        filter_options: options,
    }
}

fn labels(
    options: &mut Vec<SessionFilterOption>,
    chosen: &str,
    placeholder: &str,
    mask: bool,
) -> (Vec<String>, i32) {
    if !chosen.is_empty() && !options.iter().any(|item| item.key == chosen) {
        options.push(SessionFilterOption {
            key: chosen.to_owned(),
            label: chosen.to_owned(),
            session_count: 0,
        });
    }
    let mut values = vec![placeholder.to_owned()];
    let mut index = 0;
    for option in options {
        if option.key == chosen {
            index = int(values.len());
        }
        let label = if mask {
            privacy::project(&option.label, &option.key)
        } else if placeholder == "全部工具" {
            format_tool_label(&option.key).to_owned()
        } else {
            option.label.clone()
        };
        values.push(format!("{} ({})", label, option.session_count));
    }
    (values, index)
}

fn event(row: &SessionUsage) -> Option<i64> {
    row.last_event_at_ms.or(row.activity_observed_at_ms)
}

fn date_label(zone: Tz, now: i64, timestamp: Option<i64>) -> (String, String) {
    let Some(time) = timestamp.and_then(|stamp| zone.timestamp_millis_opt(stamp).single()) else {
        return ("时间未知".into(), "—".into());
    };
    let today = zone
        .timestamp_millis_opt(now)
        .single()
        .map(|value| value.date_naive());
    let date = time.date_naive();
    let prefix = if today == Some(date) {
        "今天 · "
    } else if today == date.succ_opt() {
        "昨天 · "
    } else {
        ""
    };
    let year = if today.is_some_and(|today| today.year() == date.year()) {
        String::new()
    } else {
        format!("{}年", date.year())
    };
    (
        format!("{prefix}{year}{}月{}日", date.month(), date.day()),
        time.format("%H:%M").to_string(),
    )
}

fn cache_rate(row: &SessionUsage) -> Option<f64> {
    let total = u128::from(row.input_uncached_tokens)
        + u128::from(row.cache_read_tokens)
        + u128::from(row.cache_write_tokens);
    (total > 0).then(|| row.cache_read_tokens as f64 / total as f64)
}

impl AnalysisState {
    fn session_filters(&mut self, context: &Context<'_>, ui: &Analysis<'_>) {
        let (tools, tool_index) = labels(
            &mut self.options.tools,
            &self.filters.tool,
            "全部工具",
            false,
        );
        let (models, model_index) = labels(
            &mut self.options.models,
            &self.filters.model,
            "全部模型",
            false,
        );
        let (projects, project_index) = labels(
            &mut self.options.projects,
            &self.filters.project,
            "全部项目",
            context.privacy,
        );
        ui.set_tools(strings(tools));
        ui.set_tool_index(tool_index);
        ui.set_models(strings(models));
        ui.set_model_index(model_index);
        ui.set_projects(strings(projects));
        ui.set_project_index(project_index);
    }

    pub(super) fn session_page(
        &mut self,
        context: &Context<'_>,
        ui: &Analysis<'_>,
    ) -> Result<(), String> {
        self.filters.search.clone_from(&self.sessions.search);
        let remote = matches!(context.scope, DeviceScope::Remote(_));
        if remote || context.snapshot.identity.is_none() {
            self.options = SessionFilterOptions::default();
            self.session_filters(context, ui);
            ui.set_sessions(Default::default());
            ui.set_empty(
                if remote {
                    "远端设备未同步会话，请切换到本机或全部设备"
                } else {
                    "本机设备尚未初始化"
                }
                .into(),
            );
            ui.set_paging(self.sessions.bounds(0));
            self.focus = None;
            return Ok(());
        }
        let offset = self.sessions.offset();
        let size = self.sessions.size;
        let page = match context.mode {
            DataMode::Demo => demo_page(context, &self.filters, offset, size),
            DataMode::ReadOnly(path) | DataMode::Live(path) => {
                let query = Query::Sessions {
                    range: context.selection.clone(),
                    filters: self.filters.clone(),
                    size: size as u32,
                    offset: offset as u64,
                };
                match self.queries.query(path, query)? {
                    Some(ResultPage::Sessions(data)) => data.clone(),
                    _ => {
                        ui.set_pending(true);
                        self.session_filters(context, ui);
                        return Ok(());
                    }
                }
            }
        };
        let total = page.page.total;
        let info = self.sessions.bounds(total.min(i32::MAX as u64) as usize);
        if offset != self.sessions.offset() {
            return self.session_page(context, ui);
        }
        self.options = page.filter_options;
        self.session_filters(context, ui);
        ui.set_paging(info);
        let zone: Tz = context.snapshot.time_zone.parse().unwrap_or(chrono_tz::UTC);
        let sessions = page.page.sessions;
        let formatted = build_local_sessions(&sessions, context.supplemental, context.now);
        let mut rows = sessions.into_iter().zip(formatted).collect::<Vec<_>>();
        let priority = |kind| if matches!(kind, 1 | 2) { kind } else { 0 };
        rows.sort_by(|(left, left_view), (right, right_view)| {
            let order = match self.sessions.sort {
                1 => priority(left_view.status_kind).cmp(&priority(right_view.status_kind)),
                2 => left.total_tokens.cmp(&right.total_tokens),
                3 => left.known_response_count.cmp(&right.known_response_count),
                4 => left.usage_record_count.cmp(&right.usage_record_count),
                _ => event(left).cmp(&event(right)),
            };
            if self.sessions.ascending {
                order
            } else {
                order.reverse()
            }
        });
        let mut last_date = String::new();
        let mut shown = Vec::new();
        let mut export = Vec::new();
        for (row, card) in rows {
            let key = &row.session_id;
            self.session_targets.insert(
                key.clone(),
                super::super::history::Target {
                    tool: row.tool_id.clone(),
                    id: key.clone(),
                    generating: card.status_kind == 2,
                },
            );
            let identifier = if context.privacy {
                privacy::masked_id("session-id", key)
            } else {
                key.clone()
            };
            let name = if context.privacy {
                privacy::session(key)
            } else {
                card.name
            };
            let projects = row
                .project_ids
                .iter()
                .map(|key| project(context, key))
                .filter(|name| {
                    !name.is_empty() && name != "项目名称未提供" && !name.starts_with("prj_")
                })
                .collect::<Vec<_>>();
            let primary = row
                .models
                .first()
                .and_then(|model| model.model_id.as_deref())
                .unwrap_or("—");
            let project = if projects.is_empty() {
                "—".to_owned()
            } else {
                projects.join(" · ")
            };
            let mut meta = projects;
            meta.push(card.tool.clone());
            if primary != "—" {
                meta.push(primary.to_owned());
            }
            let fraction = cache_rate(&row);
            let cache = format_ratio(fraction);
            let (date, time) = date_label(zone, context.now, event(&row));
            let date_heading = if self.sessions.sort == 0 && last_date != date {
                date.clone()
            } else {
                String::new()
            };
            last_date = date.clone();
            let status = if card.status_kind == 2 {
                "进行中"
            } else {
                &card.status
            };
            let tone = match card.status_kind {
                2 => 4,
                1 => 1,
                _ => 0,
            };
            let is_live = card.status_kind == 2 && !card.rate_label.is_empty();
            let rate = if card.rate_label.is_empty() {
                format_relative_time(event(&row), context.now)
            } else {
                card.rate_label
            };
            let exact_badge =
                if row.usage_record_count > 0 && row.exact_records == row.usage_record_count {
                    "精确"
                } else {
                    ""
                };
            let extra_models = if row.models.len() > 1 {
                format!("+{}", row.models.len() - 1)
            } else {
                String::new()
            };
            shown.push(SessionLine {
                key: key.as_str().into(),
                name: name.as_str().into(),
                status: status.into(),
                tone,
                date: date_heading.into(),
                time: time.as_str().into(),
                info: meta.join(" · ").into(),
                tokens: card.tokens_full.as_str().into(),
                speed: rate.as_str().into(),
                responses: card.responses.as_str().into(),
                records: format!("{} 笔记录", format_number(row.usage_record_count)).into(),
                cache: cache.as_str().into(),
                fraction: fraction.unwrap_or_default() as f32,
                tool: card.tool.as_str().into(),
                exact_badge: exact_badge.into(),
                extra_models: extra_models.into(),
                is_live,
            });
            export.push(json!({
                "title":name,"tool":card.tool,"project":project,"model":primary,
                "total_tokens":row.total_tokens,"cache_rate":cache,"responses":row.known_response_count.map_or(json!("—"), |count|json!(count)),
                "records":row.usage_record_count,"last_event":format_relative_time(event(&row),context.now),
            }));
            let mut items = vec![
                fact("当前状态", status, format!("{date} {time}")),
                fact("使用工具", card.tool.as_str(), ""),
                fact("关联项目", project.as_str(), ""),
                fact("总 Token", card.tokens_full.as_str(), rate),
                fact("未缓存输入", format_number(row.input_uncached_tokens), ""),
                fact(
                    "缓存读取",
                    format_number(row.cache_read_tokens),
                    format!("缓存率 {cache}"),
                ),
                fact("缓存写入", format_number(row.cache_write_tokens), ""),
                fact(
                    "响应次数",
                    card.responses.as_str(),
                    row.unknown_response_count
                        .map(|count| format!("另有 {} 条未知", format_number(count)))
                        .unwrap_or_default(),
                ),
                fact(
                    "用量记录",
                    format_number(row.usage_record_count),
                    format!(
                        "精确 {} · 聚合 {} · 估算 {} · 未知 {}",
                        row.exact_records,
                        row.aggregate_records,
                        row.estimated_records,
                        row.unknown_precision_records
                    ),
                ),
            ];
            if row.untimed_records > 0 {
                items.push(fact(
                    "时间未知记录",
                    format_number(row.untimed_records),
                    "无法定位到具体时间的记录",
                ));
            }
            if let Some(observed) = row.activity_observed_at_ms {
                items.push(fact(
                    "最近检查",
                    format_relative_time(Some(observed), context.now),
                    "",
                ));
            }
            for model_row in &row.models {
                let share = if row.total_tokens > 0 {
                    format!(
                        " · {:.1}%",
                        (model_row.total_tokens as f64 / row.total_tokens as f64) * 100.0
                    )
                } else {
                    String::new()
                };
                items.push(fact(
                    model_row.model_id.as_deref().unwrap_or("未知模型"),
                    format!("{} Token", format_number(model_row.total_tokens)),
                    format!("{} 笔记录{share}", format_number(model_row.record_count)),
                ));
            }
            let mut precisions = Vec::new();
            if row.exact_records > 0 {
                precisions.push(PrecisionPill {
                    label: format!("精确 {}", format_number(row.exact_records)).into(),
                    kind: 0,
                });
            }
            if row.aggregate_records > 0 {
                precisions.push(PrecisionPill {
                    label: format!("聚合 {}", format_number(row.aggregate_records)).into(),
                    kind: 1,
                });
            }
            if row.estimated_records > 0 {
                precisions.push(PrecisionPill {
                    label: format!("估算 {}", format_number(row.estimated_records)).into(),
                    kind: 2,
                });
            }
            if row.unknown_precision_records > 0 {
                precisions.push(PrecisionPill {
                    label: format!("未知 {}", format_number(row.unknown_precision_records)).into(),
                    kind: 3,
                });
            }
            let model_details = row
                .models
                .iter()
                .map(|model_row| {
                    let frac = if row.total_tokens > 0 {
                        (model_row.total_tokens as f64 / row.total_tokens as f64).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let share_text = if row.total_tokens > 0 {
                        format!("{:.1}%", frac * 100.0)
                    } else {
                        "—".to_owned()
                    };
                    SessionModelDetail {
                        name: model_row
                            .model_id
                            .as_deref()
                            .unwrap_or("来源未提供模型")
                            .into(),
                        tokens: format_number(model_row.total_tokens).into(),
                        share_text: share_text.into(),
                        fraction: frac as f32,
                        records: format!("记录 {} 笔", format_number(model_row.record_count))
                            .into(),
                    }
                })
                .collect::<Vec<_>>();
            let short_id = if context.privacy {
                identifier.clone()
            } else {
                let tail: Vec<char> = key.chars().collect();
                if tail.len() > 8 {
                    format!("…{}", tail[tail.len() - 8..].iter().collect::<String>())
                } else {
                    key.clone()
                }
            };
            let projects_line = if project == "—" {
                String::new()
            } else {
                project.clone()
            };
            let session_detail = SessionDetailData {
                active: true,
                title: name.as_str().into(),
                projects: projects_line.into(),
                tool: card.tool.as_str().into(),
                short_id: short_id.into(),
                full_id: key.as_str().into(),
                status: status.into(),
                status_tone: tone,
                range_label: context.selection.label().into(),
                model_count_label: if row.models.is_empty() {
                    SharedString::default()
                } else {
                    format!("{} 个模型", format_number(row.models.len() as u64)).into()
                },
                total_tokens: card.tokens_full.as_str().into(),
                input_uncached: format_number(row.input_uncached_tokens).into(),
                cache_read: format_number(row.cache_read_tokens).into(),
                cache_write: if row.cache_write_tokens > 0 {
                    format_number(row.cache_write_tokens).into()
                } else {
                    SharedString::default()
                },
                responses: card.responses.as_str().into(),
                responses_note: row
                    .unknown_response_count
                    .filter(|&count| count > 0)
                    .map(|count| format!("另有 {} 次未识别", format_number(count)))
                    .unwrap_or_default()
                    .into(),
                usage_records: format!("{} 笔", format_number(row.usage_record_count)).into(),
                cache_rate: cache.as_str().into(),
                precisions: model(precisions),
                models: model(model_details),
                last_event: if event(&row).is_none() {
                    "时间未知".into()
                } else {
                    format_relative_time(event(&row), context.now).into()
                },
                last_observed: if row.tool_id == "antigravity" {
                    row.activity_observed_at_ms
                        .map(|ms| format_relative_time(Some(ms), context.now))
                        .unwrap_or_default()
                        .into()
                } else {
                    SharedString::default()
                },
                untimed_records: if row.untimed_records > 0 {
                    format!("{} 笔", format_number(row.untimed_records)).into()
                } else {
                    SharedString::default()
                },
            };
            self.details.push(Details {
                key: key.clone(),
                label: "会话详情".into(),
                name,
                identifier,
                items,
                filter: None,
                session: Some(session_detail),
            });
        }
        self.report = Some(Report::sessions(export, total)?);
        ui.set_sessions(model(shown));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_respects_identity_zone_and_daylight_saving() {
        let zone = chrono_tz::America::New_York;
        let today = zone
            .with_ymd_and_hms(2026, 3, 9, 0, 10, 0)
            .single()
            .unwrap();
        let yesterday = zone
            .with_ymd_and_hms(2026, 3, 8, 0, 15, 0)
            .single()
            .unwrap();
        assert_eq!(
            date_label(
                zone,
                today.timestamp_millis(),
                Some(yesterday.timestamp_millis())
            ),
            ("昨天 · 3月8日".into(), "00:15".into())
        );
    }
}
