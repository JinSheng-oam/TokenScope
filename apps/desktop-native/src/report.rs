use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use tokenscope_local_store::UsageBreakdown;

use crate::format::{format_cost, format_number, format_ratio, CurrencyCode, DisplayCurrency};
use crate::projection::split_model_label;
use crate::view_model::OverviewViewModel;

const MAX_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Report {
    pub kind: &'static str,
    pub title: &'static str,
    pub columns: Vec<(&'static str, &'static str)>,
    pub rows: Vec<Value>,
    pub summary: Vec<(&'static str, String)>,
}

impl Report {
    pub fn overview(view: &OverviewViewModel) -> Self {
        let metrics = &view.metrics;
        let rows = view
            .trend
            .curve
            .points
            .iter()
            .map(|day| {
                json!({
                    "date": day.date,
                    "total_tokens": day.total_tokens,
                    "input_tokens": day.input_tokens,
                    "output_tokens": day.output_tokens,
                    "cache_read_tokens": day.cache_read_tokens,
                    "cache_write_tokens": day.cache_write_tokens,
                    "estimated_cost": day.cost,
                })
            })
            .collect();
        Self {
            kind: "overview",
            title: "TokenScope 使用总览报告",
            columns: vec![
                ("date", "日期"),
                ("total_tokens", "总 Token"),
                ("input_tokens", "输入 Token"),
                ("output_tokens", "输出 Token"),
                ("cache_read_tokens", "缓存读取"),
                ("cache_write_tokens", "缓存写入"),
                ("estimated_cost", "预估费用"),
            ],
            summary: vec![
                ("总 Token", metrics.total_full.clone()),
                ("净输入 Token", metrics.input_full.clone()),
                ("输出 Token", metrics.output_full.clone()),
                ("缓存读取 Token", metrics.cache_read_full.clone()),
                ("缓存写入 Token", metrics.cache_write_full.clone()),
                ("推理 Token", metrics.reasoning_full.clone()),
                ("预估 API 费用", metrics.base_cost.clone()),
                ("缓存节省估算", metrics.cache_savings.clone()),
            ],
            rows,
        }
    }

    pub fn ranking(
        entries: &[UsageBreakdown],
        models: bool,
        currency: DisplayCurrency,
        denominator: Option<u64>,
    ) -> Result<Self, String> {
        let total = entries
            .iter()
            .try_fold(0_u64, |sum, row| sum.checked_add(row.total_tokens))
            .ok_or("导出总用量超出范围")?;
        let divisor = denominator.unwrap_or(total).max(1);
        let rows = entries
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut value = json!({
                    "rank": index + 1,
                    "total_tokens": row.total_tokens,
                    "share": format_ratio(Some(row.total_tokens as f64 / divisor as f64)),
                    "estimated_cost": format_cost(row.estimated_cost_microusd, currency),
                    "record_count": row.record_count,
                });
                if models {
                    let label = split_model_label(&row.label);
                    value["model"] = json!(label.name);
                    value["provider"] = json!(label.provider.as_deref().unwrap_or("—"));
                    value["exact_records"] = json!(row.exact_records);
                } else {
                    value["project"] = json!(row.label);
                    let average =
                        (row.total_tokens as f64 / row.record_count.max(1) as f64).round() as u64;
                    value["avg_tokens"] = json!(if row.record_count == 0 { 0 } else { average });
                }
                value
            })
            .collect();
        let columns = if models {
            vec![
                ("rank", "排名"),
                ("model", "模型名称"),
                ("provider", "供应商"),
                ("total_tokens", "总 Token"),
                ("share", "占比"),
                ("estimated_cost", "预估费用"),
                ("record_count", "记录数"),
                ("exact_records", "精确记录"),
            ]
        } else {
            vec![
                ("rank", "排名"),
                ("project", "项目名称"),
                ("total_tokens", "Token 消耗量"),
                ("share", "占比"),
                ("record_count", "记录数"),
                ("avg_tokens", "单笔均值"),
                ("estimated_cost", "预估费用"),
            ]
        };
        Ok(Self {
            kind: if models { "models" } else { "projects" },
            title: if models {
                "TokenScope 模型排行报告"
            } else {
                "TokenScope 项目消耗报告"
            },
            summary: vec![
                (
                    if models {
                        "模型条目数"
                    } else {
                        "项目条目数"
                    },
                    format_number(entries.len() as u64),
                ),
                (
                    if models {
                        "总 Token"
                    } else {
                        "项目总 Token"
                    },
                    format_number(total),
                ),
            ],
            columns,
            rows,
        })
    }

    pub fn sessions(rows: Vec<Value>, filtered: u64) -> Result<Self, String> {
        let total = rows
            .iter()
            .try_fold(0_u64, |sum, row| {
                sum.checked_add(row["total_tokens"].as_u64()?)
            })
            .ok_or("会话总用量超出范围")?;
        Ok(Self {
            kind: "sessions",
            title: "TokenScope 会话分析报告",
            columns: vec![
                ("title", "会话标题"),
                ("tool", "工具"),
                ("project", "关联项目"),
                ("model", "主要模型"),
                ("total_tokens", "Token 用量"),
                ("cache_rate", "缓存率"),
                ("responses", "响应次数"),
                ("records", "记录数"),
                ("last_event", "最近事件"),
            ],
            summary: vec![
                ("导出会话数", format_number(rows.len() as u64)),
                ("筛选匹配总数", format_number(filtered)),
                ("本页 Token 合计", format_number(total)),
            ],
            rows,
        })
    }

    pub fn serialize(
        &self,
        format: &str,
        range: &str,
        view: &OverviewViewModel,
        currency: DisplayCurrency,
        privacy: bool,
    ) -> Result<String, String> {
        let code = if currency.code == CurrencyCode::Cny {
            "CNY"
        } else {
            "USD"
        };
        let exported = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let label = |key: &str, title: &str| {
            if key == "estimated_cost" {
                format!("{title} ({code})")
            } else {
                title.to_owned()
            }
        };
        let headers: Vec<_> = self
            .columns
            .iter()
            .map(|(key, title)| label(key, title))
            .collect();
        match format {
            "json" => {
                let summary = self
                    .summary
                    .iter()
                    .map(|(label, value)| json!({"label":label,"value":value}))
                    .collect::<Vec<_>>();
                serde_json::to_string_pretty(&json!({
                    "reportType": self.kind, "title": self.title, "exportedAt": exported,
                    "range": range, "rangeLabel": view.range_label, "deviceScope": view.device_label,
                    "currency": code, "privacyMode": privacy, "summary":summary, "rows":self.rows,
                })).map_err(|error|error.to_string())
            }
            "csv" => {
                let mut lines = vec![headers.join(",")];
                for row in &self.rows {
                    lines.push(
                        self.columns
                            .iter()
                            .map(|(key, _)| csv_cell(&row[key]))
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                }
                Ok(format!("\u{feff}{}", lines.join("\r\n")))
            }
            "md" | "copy" => {
                let mut lines = vec![
                    format!("# {}", self.title),
                    String::new(),
                    format!("- 统计时间范围：{}", view.range_label),
                    format!("- 设备范围：{}", clean_markdown(&view.device_label)),
                    format!("- 展示币种：{code}"),
                    format!("- 隐私脱敏：{}", if privacy { "已开启" } else { "未开启" }),
                    format!("- 导出时间：{exported}"),
                    String::new(),
                    "## 核心汇总".into(),
                    String::new(),
                ];
                for (label, value) in &self.summary {
                    lines.push(format!("- **{label}**：{}", clean_markdown(value)));
                }
                lines.extend([String::new(), "## 明细数据".into(), String::new()]);
                if self.rows.is_empty() {
                    lines.push("_暂无可导出的数据记录。_".into());
                } else {
                    lines.push(format!("| {} |", headers.join(" | ")));
                    lines.push(format!("| {} |", vec!["---"; headers.len()].join(" | ")));
                    for row in &self.rows {
                        let cells = self
                            .columns
                            .iter()
                            .map(|(key, _)| clean_markdown(&cell(&row[key])))
                            .collect::<Vec<_>>();
                        lines.push(format!("| {} |", cells.join(" | ")));
                    }
                }
                Ok(lines.join("\n"))
            }
            _ => Err("不支持的导出格式".to_owned()),
        }
    }
}

fn cell(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn csv_cell(value: &Value) -> String {
    let mut text = cell(value);
    if value.is_string() && text.trim_start().starts_with(['=', '+', '-', '@']) {
        text.insert(0, '\'');
    }
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn clean_markdown(value: &str) -> String {
    value.replace('|', "\\|").replace(['\n', '\r'], " ")
}

pub fn save_download(stem: &str, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let filename = format!("tokenscope-{stem}-{}", Utc::now().format("%Y-%m-%d"));
    if let Some(dir) = dirs::download_dir() {
        if let Ok(path) = save_unique(&dir, &filename, extension, bytes) {
            return Ok(path);
        }
    }
    let fallback = crate::preferences::default_path()?.with_file_name("exports");
    save_unique(&fallback, &filename, extension, bytes)
}

fn save_unique(dir: &Path, stem: &str, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() > MAX_BYTES
        || !matches!(extension, "csv" | "json" | "md" | "png")
        || stem.is_empty()
        || !stem
            .chars()
            .all(|ch| ch == '-' || ch.is_ascii_alphanumeric())
    {
        return Err("导出文件名无效或内容超过 20 MiB".into());
    }
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    for index in 0..=100_000 {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let path = dir.join(format!("{stem}{suffix}.{extension}"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(format!("写入导出文件失败：{error}"));
                }
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("无法分配导出文件名".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_escapes_formulas_quotes_and_multiline_labels() {
        assert_eq!(csv_cell(&json!("a,\"b\"\nc")), "\"a,\"\"b\"\"\nc\"");
        assert_eq!(csv_cell(&json!(" =1+1")), "' =1+1");
        assert_eq!(csv_cell(&json!(-1)), "-1");
        assert_eq!(clean_markdown("a|b\nc"), "a\\|b c");
    }

    #[test]
    fn export_does_not_overwrite_and_rejects_paths() {
        let directory = std::env::temp_dir().join(format!(
            "native-export-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let first = save_unique(&directory, "demo", "md", b"one").unwrap();
        let second = save_unique(&directory, "demo", "md", b"two").unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert!(save_unique(&directory, "../escape", "csv", b"test").is_err());
        assert!(save_unique(&directory, "demo", "exe", b"test").is_err());
        fs::remove_file(first).unwrap();
        fs::remove_file(second).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
