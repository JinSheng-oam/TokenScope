use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use tokenscope_local_store::{ModelActivityBreakdown, SessionAnalysisOptions, SessionAnalysisPage};

use crate::data::{RangeSelection, ReadOnlySource};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Filters {
    pub search: String,
    pub tool: String,
    pub model: String,
    pub project: String,
}

fn optional(value: &str) -> Option<&str> {
    (!value.trim().is_empty()).then(|| value.trim())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Query {
    Sessions {
        range: RangeSelection,
        filters: Filters,
        size: u32,
        offset: u64,
    },
    Activity {
        start: Option<i64>,
        end: Option<i64>,
    },
}

pub(super) enum ResultPage {
    Sessions(SessionAnalysisPage),
    Activity(Vec<ModelActivityBreakdown>),
}

fn read(path: &std::path::Path, query: &Query) -> Result<ResultPage, String> {
    let store = ReadOnlySource::new(path).open()?;
    match query {
        Query::Sessions {
            range,
            filters,
            size,
            offset,
        } => {
            range.validate()?;
            let (start, end) = range.custom_strings();
            store
                .session_analysis_for_range(SessionAnalysisOptions {
                    range: range.api_range(),
                    session_offset: *offset,
                    session_limit: *size,
                    search: optional(&filters.search),
                    tool_id: optional(&filters.tool),
                    model_id: optional(&filters.model),
                    project_id: optional(&filters.project),
                    start_date: start.as_deref(),
                    end_date: end.as_deref(),
                    include_filter_options: true,
                })
                .map(ResultPage::Sessions)
        }
        Query::Activity { start, end } => store
            .model_activity_breakdown(*start, *end)
            .map(ResultPage::Activity)
            .map_err(|error| error.to_string()),
    }
}

struct Work {
    serial: u64,
    query: Query,
}

struct Reply {
    serial: u64,
    data: Result<ResultPage, String>,
}

struct Worker {
    requests: Sender<Work>,
    results: Receiver<Reply>,
}

impl Worker {
    fn start(path: PathBuf) -> Result<Self, String> {
        let (requests, queue) = mpsc::channel::<Work>();
        let (results, replies) = mpsc::channel();
        thread::Builder::new()
            .name("tokenscope-analysis".into())
            .spawn(move || {
                while let Ok(work) = queue.recv() {
                    let latest = queue.try_iter().last().unwrap_or(work);
                    let result = read(&path, &latest.query);
                    if results
                        .send(Reply {
                            serial: latest.serial,
                            data: result,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            })
            .map_err(|error| format!("无法启动分析线程：{error}"))?;
        Ok(Self {
            requests,
            results: replies,
        })
    }
}

#[derive(Default)]
pub(super) struct Queries {
    worker: Option<Worker>,
    serial: u64,
    active: Option<Query>,
    result: Option<Result<ResultPage, String>>,
}

impl Queries {
    pub fn invalidate(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.active = None;
        self.result = None;
    }

    pub fn query(
        &mut self,
        path: &std::path::Path,
        query: Query,
    ) -> Result<Option<&ResultPage>, String> {
        if self.active.as_ref() != Some(&query) {
            self.invalidate();
            if self.worker.is_none() {
                self.worker = Some(Worker::start(path.to_owned())?);
            }
            let worker = self.worker.as_ref().ok_or("分析线程不可用")?;
            if worker
                .requests
                .send(Work {
                    serial: self.serial,
                    query: query.clone(),
                })
                .is_err()
            {
                self.worker = None;
                return Err("分析线程已退出，请刷新重试".into());
            }
            self.active = Some(query);
        }
        self.result
            .as_ref()
            .map(|result| result.as_ref().map_err(Clone::clone))
            .transpose()
    }

    pub fn poll(&mut self) -> bool {
        if self.active.is_none() || self.result.is_some() {
            return false;
        }
        let Some(worker) = &self.worker else {
            return false;
        };
        loop {
            match worker.results.try_recv() {
                Ok(reply) if reply.serial == self.serial => {
                    self.result = Some(reply.data);
                    return true;
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.result = Some(Err("分析线程已退出，请刷新重试".into()));
                    return true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::RangePreset;
    use chrono::Utc;
    use std::time::Duration;
    use tokenscope_core_domain::{
        stable_record_id, CanonicalRecord, Precision, TokenBreakdown, UsageScope,
    };
    use tokenscope_local_store::{LocalIdentity, LocalStore, SourceCheckpoint};

    #[test]
    fn readonly_session_filters_page_beyond_overview_and_ignore_superseded_queries() {
        let now = Utc::now().timestamp_millis();
        let path = std::env::temp_dir().join(format!(
            "tokenscope-analysis-{}-{now}.sqlite",
            std::process::id()
        ));
        let mut store = LocalStore::open(&path).unwrap();
        store
            .init_identity(&LocalIdentity {
                device_id: "dev-native".into(),
                display_name: "测试设备".into(),
                time_zone: "UTC".into(),
            })
            .unwrap();
        let checkpoint = SourceCheckpoint {
            tool_id: "codex".into(),
            source_key: "native-analysis".into(),
            source_fingerprint: "test".into(),
            read_offset: 14,
            parser_version: 1,
            last_scan_ms: now,
            last_complete_scan_ms: Some(now),
            last_status: "complete".into(),
        };
        let records = (0..14u64)
            .map(|index| CanonicalRecord {
                record_id: stable_record_id("codex", b"native-analysis", &index.to_le_bytes())
                    .unwrap(),
                owner_device_id: "dev-native".into(),
                tool_id: "codex".into(),
                scope: UsageScope::DeviceLocal,
                precision: Precision::Exact,
                account_id: None,
                model_id: Some(
                    if index == 13 {
                        "rare-model"
                    } else {
                        "other-model"
                    }
                    .into(),
                ),
                project_id: None,
                session_id: Some(format!("sess_{index:064x}")),
                event_at_ms: Some(now - index as i64 * 100),
                usage: TokenBreakdown {
                    input_uncached_tokens: 20 + index,
                    output_tokens: 2,
                    ..Default::default()
                },
                estimated_cost_microusd: None,
                price_version: None,
                is_deleted: false,
            })
            .collect::<Vec<_>>();
        store
            .apply_scan(None, &checkpoint, &records, now, false)
            .unwrap();
        drop(store);
        let before = std::fs::read(&path).unwrap();
        let request = |offset, search: &str| Query::Sessions {
            range: RangeSelection::preset(RangePreset::All),
            size: 7,
            offset,
            filters: Filters {
                search: search.into(),
                ..Filters::default()
            },
        };
        let ResultPage::Sessions(data) = read(&path, &request(7, "")).unwrap() else {
            panic!("expected sessions")
        };
        assert_eq!(data.page.total, 14);
        assert_eq!(data.page.sessions.len(), 7);
        assert_eq!(data.filter_options.models.len(), 2);
        let mut worker = Queries::default();
        assert!(worker
            .query(&path, request(0, "other-model"))
            .unwrap()
            .is_none());
        assert!(worker
            .query(&path, request(0, "rare-model"))
            .unwrap()
            .is_none());
        let channel = worker.worker.as_ref().unwrap();
        let latest = loop {
            let reply = channel
                .results
                .recv_timeout(Duration::from_secs(4))
                .unwrap();
            if reply.serial == worker.serial {
                break reply;
            }
        };
        let ResultPage::Sessions(found) = latest.data.unwrap() else {
            panic!("expected sessions")
        };
        assert_eq!(found.page.total, 1);
        assert_eq!(found.page.sessions[0].total_tokens, 35);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(worker);
        std::fs::remove_file(path).unwrap();
    }
}
