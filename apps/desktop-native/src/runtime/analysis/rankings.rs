use std::collections::{HashMap, HashSet};

use tokenscope_local_store::UsageBreakdown;

use super::worker::{Filters, Query, ResultPage};
use super::{
    fact, int, model, strings, Analysis, AnalysisState, Context, DataMode, Details, DeviceScope,
    Page, Report,
};
use crate::format::{
    format_compact_tokens, format_cost, format_number, format_ratio, format_tool_label,
};
use crate::privacy;
use crate::projection::{
    merge_breakdown, resolve_scoped_breakdown, resolve_scoped_totals, sort_models,
    split_model_label, ModelSortBy,
};
use crate::UsageLine;

fn unnamed(row: &UsageBreakdown) -> bool {
    matches!(row.label.trim(), "" | "项目名称未提供" | "no-project")
        || (row.key.starts_with("prj_") && row.label == row.key)
}

fn sum_tokens(rows: &[UsageBreakdown]) -> Result<u64, String> {
    rows.iter()
        .try_fold(0u64, |sum, row| sum.checked_add(row.total_tokens))
        .ok_or_else(|| "分组用量超过可表示范围".to_owned())
}

#[derive(Default)]
struct Groups {
    rows: Vec<UsageBreakdown>,
    workspaces: HashMap<String, Vec<UsageBreakdown>>,
    unassigned: u64,
}

fn projects(rows: Vec<UsageBreakdown>, merge: bool) -> Result<Groups, String> {
    let mut groups = Groups::default();
    let mut names = HashMap::<String, usize>::new();
    for row in rows {
        if row.key == "no-project" || row.label == "未关联项目" {
            groups.unassigned = groups
                .unassigned
                .checked_add(row.total_tokens)
                .ok_or("未关联项目用量超出范围")?;
            continue;
        }
        let index = if merge && !unnamed(&row) {
            *names
                .entry(row.label.trim().to_lowercase())
                .or_insert(groups.rows.len())
        } else {
            groups.rows.len()
        };
        if let Some(group) = groups.rows.get_mut(index) {
            merge_breakdown(group, &row).map_err(|error| error.to_string())?;
        } else {
            groups.rows.push(row.clone());
        }
        groups
            .workspaces
            .entry(groups.rows[index].key.clone())
            .or_default()
            .push(row);
    }
    groups.rows.sort_by(|left, right| {
        right
            .total_tokens
            .cmp(&left.total_tokens)
            .then_with(|| unnamed(left).cmp(&unnamed(right)))
    });
    Ok(groups)
}

fn precision(row: &UsageBreakdown) -> Vec<String> {
    [
        ("精确", row.exact_records),
        ("聚合", row.aggregate_records),
        ("估算", row.estimated_records),
        ("未知", row.unknown_precision_records),
        ("无时间", row.untimed_records),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(label, count)| format!("{label} {}", format_number(count)))
    .collect()
}

fn ratio(tokens: u64, denominator: u64) -> String {
    format_ratio((denominator > 0).then(|| tokens as f64 / denominator as f64))
}

fn masked_key(key: &str, privacy: bool) -> String {
    if privacy {
        privacy::masked_id("project-id", key)
    } else {
        key.to_owned()
    }
}

fn project_owners(context: &Context<'_>) -> HashMap<String, Vec<String>> {
    let mut result = HashMap::<String, Vec<String>>::new();
    if !matches!(context.scope, DeviceScope::Remote(_)) {
        for workspace in &context.snapshot.by_project {
            result
                .entry(workspace.key.clone())
                .or_default()
                .push("本机".to_owned());
        }
    }
    if !matches!(context.scope, DeviceScope::Local) {
        for workspace in &context.snapshot.remote_by_project {
            if matches!(context.scope,DeviceScope::Remote(id) if id != &workspace.owner_device_id) {
                continue;
            }
            let id = format!("device:{}", workspace.owner_device_id);
            if let Some(device) = context.view.devices.iter().find(|device| device.id == id) {
                result
                    .entry(workspace.key.clone())
                    .or_default()
                    .push(device.label.clone());
            }
        }
    }
    result
}

impl AnalysisState {
    pub(super) fn rankings(
        &mut self,
        page: Page,
        context: &Context<'_>,
        ui: &Analysis<'_>,
    ) -> Result<(), String> {
        let snapshot = context.snapshot;
        let totals =
            resolve_scoped_totals(snapshot, context.scope).map_err(|error| error.to_string())?;
        let (local, remote) = match page {
            Page::Projects => (&snapshot.by_project, &snapshot.remote_by_project),
            Page::Tools => (&snapshot.by_tool, &snapshot.remote_by_tool),
            _ => (&snapshot.by_model, &snapshot.remote_by_model),
        };
        let rows = resolve_scoped_breakdown(local, remote, context.scope)
            .map_err(|error| error.to_string())?;
        let mut groups = if page == Page::Projects {
            projects(rows, self.projects.sort == 0)?
        } else {
            let mut groups = Groups {
                rows,
                ..Groups::default()
            };
            let sort = if page == Page::Models && self.models.sort == 1 {
                ModelSortBy::Cost
            } else {
                ModelSortBy::Tokens
            };
            sort_models(&mut groups.rows, &sort);
            groups
        };
        let grouped_tokens = sum_tokens(&groups.rows)?;
        let denominator = match page {
            Page::Models => grouped_tokens,
            Page::Projects => grouped_tokens.max(totals.total_tokens).max(1),
            _ => totals.total_tokens,
        };
        let mut owners = HashMap::new();
        if page == Page::Projects {
            owners = project_owners(context);
            let count = groups.workspaces.values().map(Vec::len).sum::<usize>();
            let named = groups.rows.iter().filter(|item| !unnamed(item)).count();
            ui.set_summary(model(vec![
                fact(
                    if self.projects.sort == 0 {
                        "归并后项目数"
                    } else {
                        "已识别工作区"
                    },
                    groups.rows.len().to_string(),
                    format!("{named} 个具名项目 · {count} 个工作区"),
                ),
                fact(
                    "项目关联 Token",
                    format_compact_tokens(grouped_tokens),
                    format!(
                        "占 {} · {}",
                        ratio(grouped_tokens, denominator),
                        format_number(grouped_tokens)
                    ),
                ),
                fact(
                    "未关联项目",
                    format_compact_tokens(groups.unassigned),
                    format!(
                        "占 {} · {}",
                        ratio(groups.unassigned, denominator),
                        format_number(groups.unassigned)
                    ),
                ),
            ]));
            for row in &mut groups.rows {
                row.label = if context.privacy {
                    privacy::project(&row.label, &row.key)
                } else if unnamed(row) {
                    "项目名称未提供".to_owned()
                } else {
                    row.label.trim().to_owned()
                };
            }
        }
        if page == Page::Tools {
            ui.set_message(context.view.sources_empty_text.as_str().into());
            ui.set_extra(model(
                context
                    .view
                    .sources
                    .iter()
                    .map(|row| {
                        fact(
                            row.tool.as_str(),
                            row.status.as_str(),
                            format!("{} · {}", row.source_count, row.last_scan),
                        )
                    })
                    .collect(),
            ));
        }
        let mut positions = HashMap::new();
        for (index, row) in groups.rows.iter().enumerate() {
            positions.insert(row.key.clone(), int(index + 1));
        }
        let needle = self.table(page).unwrap().search.trim().to_lowercase();
        groups.rows.retain(|row| {
            needle.is_empty()
                || row.label.to_lowercase().contains(&needle)
                || ((page != Page::Projects || !context.privacy)
                    && row.key.to_lowercase().contains(&needle))
        });
        let top = groups
            .rows
            .iter()
            .map(|row| row.total_tokens)
            .max()
            .unwrap_or(1)
            .max(1);
        if page != Page::Tools {
            self.report = Some(Report::ranking(
                &groups.rows,
                page == Page::Models,
                context.currency,
                Some(denominator),
            )?);
        }
        let focus = self.focus.clone();
        let table = self.table(page).unwrap();
        if let Some(key) = focus.as_deref() {
            if let Some(index) = groups.rows.iter().position(|row| {
                row.key == key
                    || groups
                        .workspaces
                        .get(&row.key)
                        .is_some_and(|workspaces| workspaces.iter().any(|item| item.key == key))
            }) {
                table.page = index / table.size + 1;
            }
        }
        let info = table.bounds(groups.rows.len());
        let mut visible = Vec::new();
        for row in groups.rows.iter().skip(table.offset()).take(table.size) {
            let workspaces = groups
                .workspaces
                .get(&row.key)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let mut devices = Vec::new();
            let mut distinct = HashSet::new();
            for workspace in workspaces {
                for owner in owners.get(&workspace.key).into_iter().flatten() {
                    if distinct.insert(owner) {
                        devices.push(owner.as_str());
                    }
                }
            }
            let tools = row
                .tool_ids
                .iter()
                .map(|tool| format_tool_label(tool))
                .collect::<Vec<_>>()
                .join("、");
            let (label, name, subtitle, identifier) = match page {
                Page::Models => {
                    let parts = split_model_label(&row.label);
                    (
                        "模型明细",
                        parts.name,
                        parts.provider.unwrap_or_default(),
                        row.key.clone(),
                    )
                }
                Page::Projects => {
                    let identifier = masked_key(&row.key, context.privacy);
                    let subtitle = if workspaces.len() > 1 {
                        format!("{} 个工作区", workspaces.len())
                    } else {
                        identifier.clone()
                    };
                    (
                        "项目明细",
                        row.label.clone(),
                        subtitle,
                        if workspaces.len() > 1 {
                            String::new()
                        } else {
                            identifier
                        },
                    )
                }
                _ => (
                    "工具明细",
                    format_tool_label(&row.key).to_owned(),
                    String::new(),
                    row.key.clone(),
                ),
            };
            let tokens = format_number(row.total_tokens);
            let records = format_number(row.record_count);
            let average = format_number(if row.record_count == 0 {
                0
            } else {
                ((row.total_tokens as u128 + row.record_count as u128 / 2)
                    / row.record_count as u128) as u64
            });
            let cost = format_cost(row.estimated_cost_microusd, context.currency);
            let share = ratio(row.total_tokens, denominator);
            let mut badges = precision(row);
            let mut items = vec![
                fact(
                    "Token 消耗量",
                    tokens.as_str(),
                    format!("占当前范围 {share}"),
                ),
                fact("预估费用", cost.as_str(), ""),
                fact("用量记录数", records.as_str(), badges.join(" · ")),
                fact("单笔均值", average.as_str(), ""),
            ];
            if !tools.is_empty() {
                items.push(fact("关联工具", tools.as_str(), ""));
            }
            if page == Page::Projects {
                let owner_label = devices.join("、");
                badges = vec![[owner_label.as_str(), tools.as_str()]
                    .into_iter()
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")];
                for workspace in workspaces {
                    let owners = owners
                        .get(&workspace.key)
                        .map(|values| values.join("、"))
                        .unwrap_or_default();
                    let key = masked_key(&workspace.key, context.privacy);
                    items.push(fact(
                        "工作区",
                        format_number(workspace.total_tokens),
                        format!("{key} · {owners}"),
                    ));
                }
            }
            visible.push(UsageLine {
                key: row.key.as_str().into(),
                name: name.as_str().into(),
                subtitle: subtitle.into(),
                tokens: tokens.into(),
                records: records.into(),
                amount: cost.into(),
                share: share.into(),
                average: average.into(),
                fraction: row.total_tokens as f32 / top as f32,
                badges: strings(badges),
                position: positions[&row.key],
            });
            let filter = if matches!(context.scope, DeviceScope::Remote(_))
                || !local.iter().any(|local_row| local_row.key == row.key)
            {
                None
            } else {
                match page {
                    Page::Models => Some(Filters {
                        model: row.key.clone(),
                        ..Filters::default()
                    }),
                    Page::Projects if workspaces.len() == 1 => Some(Filters {
                        project: row.key.clone(),
                        ..Filters::default()
                    }),
                    Page::Tools => Some(Filters {
                        tool: row.key.clone(),
                        ..Filters::default()
                    }),
                    _ => None,
                }
            };
            let selected_key = focus
                .as_ref()
                .filter(|key| workspaces.iter().any(|workspace| workspace.key == **key))
                .unwrap_or(&row.key);
            self.details.push(Details {
                key: selected_key.clone(),
                label: label.into(),
                name,
                identifier,
                items,
                filter,
            });
        }
        ui.set_paging(info);
        ui.set_rows(model(visible));
        if page == Page::Models {
            self.model_activity(context, ui, &needle);
        }
        Ok(())
    }

    fn model_activity(&mut self, context: &Context<'_>, ui: &Analysis<'_>, needle: &str) {
        ui.set_activity(Default::default());
        if matches!(context.scope, DeviceScope::Remote(_)) {
            ui.set_message("远端设备未同步模型响应次数".into());
            return;
        }
        let data = match context.mode {
            DataMode::Demo => &context.snapshot.model_activity,
            DataMode::ReadOnly(path) => match self.queries.query(
                path,
                Query::Activity {
                    start: context.snapshot.range_start_ms,
                    end: context.snapshot.range_end_ms,
                },
            ) {
                Ok(Some(ResultPage::Activity(rows))) => rows,
                Err(_) => {
                    ui.set_message("读取响应调用量失败，请刷新重试".into());
                    return;
                }
                _ => {
                    ui.set_pending(true);
                    return;
                }
            },
        };
        let mut rows = data
            .iter()
            .filter(|row| {
                needle.is_empty()
                    || row.model_id.to_lowercase().contains(needle)
                    || row.tool_id.to_lowercase().contains(needle)
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|row| std::cmp::Reverse(row.response_count));
        let top = rows
            .first()
            .map(|row| row.response_count)
            .unwrap_or_default()
            .max(1);
        ui.set_secondary(self.activity.bounds(rows.len()));
        ui.set_activity(model(
            rows.into_iter()
                .skip(self.activity.offset())
                .take(self.activity.size)
                .map(|row| UsageLine {
                    name: row.model_id.as_str().into(),
                    subtitle: format_tool_label(&row.tool_id).into(),
                    tokens: format_number(row.response_count).into(),
                    fraction: row.response_count as f32 / top as f32,
                    amount: if row.time_scope == "all_time" {
                        "来源累计"
                    } else {
                        "当前时间范围"
                    }
                    .into(),
                    ..UsageLine::default()
                })
                .collect(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, label: &str, tokens: u64) -> UsageBreakdown {
        UsageBreakdown {
            key: key.into(),
            label: label.into(),
            total_tokens: tokens,
            record_count: 1,
            estimated_cost_microusd: None,
            exact_records: 1,
            aggregate_records: 0,
            estimated_records: 0,
            unknown_precision_records: 0,
            untimed_records: 0,
            tool_ids: vec!["codex".into()],
        }
    }

    #[test]
    fn project_grouping_keeps_anonymous_and_unattributed_rows_separate() {
        let rows = vec![
            row("prj_a", "Test", 15),
            row("prj_b", " test ", 5),
            row("prj_c", "", 4),
            row("prj_d", "", 6),
            row("no-project", "未关联项目", 7),
        ];
        let merged = projects(rows.clone(), true).unwrap();
        assert_eq!(merged.rows.len(), 3);
        assert_eq!(merged.unassigned, 7);
        assert_eq!(merged.rows[0].total_tokens, 20);
        assert_eq!(merged.rows[0].record_count, 2);
        assert_eq!(merged.workspaces["prj_a"].len(), 2);
        assert_eq!(projects(rows, false).unwrap().rows.len(), 4);
        assert!(projects(vec![row("first", "A", u64::MAX), row("next", "A", 1)], true).is_err());
    }
}
