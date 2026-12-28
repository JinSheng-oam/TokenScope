use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    client::{HubClient, HubClientError},
    pairing::DeviceToken,
    sync::{UsageAckStatus, UsageBatchResponse, MAX_PROJECT_NAME_BATCH, MAX_SYNC_BATCH},
};
use tokenscope_local_store::{LocalStore, ProjectName};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncReport {
    pub uploaded: usize,
    pub unchanged: usize,
    pub superseded: usize,
    pub acknowledged: usize,
    pub blocked: usize,
    pub remaining_due: usize,
}

#[derive(Debug)]
pub enum SyncWorkerError {
    Hub(HubClientError),
    Store(String),
}
impl From<HubClientError> for SyncWorkerError {
    fn from(v: HubClientError) -> Self {
        Self::Hub(v)
    }
}

pub fn now_ms() -> Result<i64, SyncWorkerError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| SyncWorkerError::Store("system_clock_before_epoch".into()))?;
    i64::try_from(duration.as_millis())
        .map_err(|_| SyncWorkerError::Store("system_clock_out_of_range".into()))
}

fn retryable(error: &HubClientError) -> bool {
    matches!(
        error,
        HubClientError::Transport
            | HubClientError::RateLimited
            | HubClientError::ServerUnavailable
            | HubClientError::RequestTooLarge
            | HubClientError::ServerRejected(500..=599)
    )
}

fn safe_error_code(error: &HubClientError) -> &'static str {
    match error {
        HubClientError::Transport => "transport",
        HubClientError::RateLimited => "rate_limited",
        HubClientError::ServerUnavailable => "server_unavailable",
        HubClientError::RequestTooLarge => "request_too_large",
        HubClientError::ServerRejected(_) => "server_error",
        _ => "non_retryable",
    }
}

/// Upload one due Outbox page. Retry times are persisted in SQLite and survive
/// process restarts. Superseded rows are quarantined instead of hot-looping.
pub fn sync_outbox_once(
    client: &HubClient,
    store: &mut LocalStore,
    token: &DeviceToken,
) -> Result<SyncReport, SyncWorkerError> {
    let now = now_ms()?;
    let pending = store
        .pending_outbox_due(MAX_SYNC_BATCH, now)
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    if pending.is_empty() {
        // Do not rewrite last_attempt_ms when no network request was made.
        return Ok(SyncReport::default());
    }
    let mut records: Vec<_> = pending.iter().map(|entry| entry.envelope.clone()).collect();
    let response = loop {
        // A reduced body is a distinct logical batch and receives a fresh ID.
        let batch_id = uuid::Uuid::new_v4().simple().to_string();
        match client.push_usage_batch(token, &batch_id, &records) {
            Ok(response) => break response,
            Err(HubClientError::RequestTooLarge) if records.len() > 1 => {
                let next_len = (records.len() / 2).max(1);
                records.truncate(next_len);
            }
            Err(error) => {
                if retryable(&error) {
                    let retry_at = now_ms()?;
                    let code = safe_error_code(&error);
                    for entry in pending.iter().take(records.len()) {
                        let _ = store
                            .schedule_outbox_retry(
                                &entry.envelope.record.record_id,
                                entry.envelope.record_revision,
                                retry_at,
                                code,
                            )
                            .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
                    }
                    store
                        .update_sync_state(retry_at, "deferred", Some(code))
                        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
                    return Err(SyncWorkerError::Hub(error));
                }
                let status = match error {
                    HubClientError::Unauthorized | HubClientError::DeviceRevoked => "auth_required",
                    _ => "error",
                };
                let at = now_ms()?;
                store
                    .update_sync_state(at, status, Some(safe_error_code(&error)))
                    .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
                return Err(SyncWorkerError::Hub(error));
            }
        }
    };
    let mut report = acknowledge_batch(store, &response, now)?;
    let finished = now_ms()?;
    let status = if report.blocked > 0 {
        "blocked"
    } else {
        "success"
    };
    store
        .update_sync_state(
            finished,
            status,
            if report.blocked > 0 {
                Some("hub_superseded")
            } else {
                None
            },
        )
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    let status_snapshot = store
        .sync_outbox_status(finished)
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    report.remaining_due = usize::try_from(status_snapshot.pending).unwrap_or(usize::MAX);
    Ok(report)
}

fn acknowledge_batch(
    store: &mut LocalStore,
    response: &UsageBatchResponse,
    now: i64,
) -> Result<SyncReport, SyncWorkerError> {
    let mut report = SyncReport::default();
    let mut acknowledged = Vec::with_capacity(response.results.len());
    for ack in &response.results {
        match ack.status {
            UsageAckStatus::Accepted => {
                report.uploaded += 1;
                acknowledged.push((ack.record_id.as_str(), ack.record_revision));
            }
            UsageAckStatus::Unchanged => {
                report.unchanged += 1;
                acknowledged.push((ack.record_id.as_str(), ack.record_revision));
            }
            UsageAckStatus::Superseded => {
                report.superseded += 1;
                if store
                    .block_outbox_revision(
                        &ack.record_id,
                        ack.record_revision,
                        now,
                        "hub_superseded",
                    )
                    .map_err(|e| SyncWorkerError::Store(e.to_string()))?
                {
                    report.blocked += 1;
                }
            }
        }
    }
    report.acknowledged = store
        .ack_outbox_batch_if_revision(&acknowledged)
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    Ok(report)
}

/// Push local display names independently of usage outbox revisions.
pub fn push_project_names_once(
    client: &HubClient,
    store: &LocalStore,
    token: &DeviceToken,
) -> Result<usize, SyncWorkerError> {
    let names = store
        .project_names()
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    let mut uploaded = 0usize;
    for batch in names.chunks(MAX_PROJECT_NAME_BATCH) {
        match client.put_project_names(token, batch) {
            Ok(count) => uploaded += count,
            Err(HubClientError::NotFound) => return Ok(0),
            Err(error) => return Err(SyncWorkerError::Hub(error)),
        }
    }
    Ok(uploaded)
}

/// Pull one bounded remote change-feed page. Cache rows and cursor are committed
/// in one SQLite transaction so a crash cannot advance the cursor past unapplied data.
pub fn pull_usage_changes_once(
    client: &HubClient,
    store: &mut LocalStore,
    token: &DeviceToken,
    limit: usize,
) -> Result<usize, SyncWorkerError> {
    let cursor = store
        .pull_cursor()
        .map_err(|e| SyncWorkerError::Store(e.to_string()))?;
    let page = client.pull_usage_changes(token, cursor, limit)?;
    let changes = page
        .changes
        .into_iter()
        .map(|c| tokenscope_local_store::RemoteUsageChange {
            change_seq: c.change_seq,
            owner_device_id: c.owner_device_id,
            envelope: c.envelope,
        })
        .collect::<Vec<_>>();
    store
        .apply_remote_changes(&changes, page.next_cursor)
        .map_err(|e| SyncWorkerError::Store(e.to_string()))
}

/// Pull all paired-device project names, even when the usage cursor has no new events.
pub fn pull_project_names_once(
    client: &HubClient,
    store: &mut LocalStore,
    token: &DeviceToken,
) -> Result<usize, SyncWorkerError> {
    let mut after_device_id = String::new();
    let mut after_project_id = String::new();
    let mut names = Vec::new();
    loop {
        let page = match client.list_project_names(token, &after_device_id, &after_project_id, 200)
        {
            Ok(page) => page,
            Err(HubClientError::NotFound) => return Ok(0),
            Err(error) => return Err(SyncWorkerError::Hub(error)),
        };
        names.extend(page.project_names.into_iter().map(|remote| ProjectName {
            project_id: remote.project_id,
            name: remote.name,
            updated_at_ms: remote.updated_at_ms,
        }));
        if !page.has_more {
            break;
        }
        if page.next_device_id == after_device_id && page.next_project_id == after_project_id {
            return Err(SyncWorkerError::Store(
                "project name cursor did not advance".into(),
            ));
        }
        after_device_id = page.next_device_id;
        after_project_id = page.next_project_id;
    }
    store
        .merge_project_names(&names)
        .map_err(|e| SyncWorkerError::Store(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_errors_are_retryable_but_auth_errors_are_not() {
        assert!(retryable(&HubClientError::Transport));
        assert!(retryable(&HubClientError::RateLimited));
        assert!(retryable(&HubClientError::ServerUnavailable));
        assert!(retryable(&HubClientError::ServerRejected(503)));
        assert!(!retryable(&HubClientError::Unauthorized));
        assert!(!retryable(&HubClientError::DeviceRevoked));
        assert!(!retryable(&HubClientError::ProtocolMismatch));
    }

    #[test]
    fn hub_acknowledgements_keep_superseded_records_quarantined() {
        use crate::sync::UsageAckItem;
        use tokenscope_core_domain::{stable_record_id, RevisionedRecord};
        use tokenscope_local_store::{LocalIdentity, SourceCheckpoint};

        let mut store = LocalStore::open_in_memory().unwrap();
        store
            .init_identity(&LocalIdentity {
                device_id: "local".into(),
                display_name: "Local".into(),
                time_zone: "UTC".into(),
            })
            .unwrap();
        let fixture = include_str!("../../../fixtures/domain/canonical-record-v1.json");
        let sample: RevisionedRecord = serde_json::from_str(fixture).unwrap();
        let records = (0..3)
            .map(|index| {
                let mut record = sample.record.clone();
                record.owner_device_id = "local".into();
                record.tool_id = "codex".into();
                record.record_id =
                    stable_record_id("codex", b"source", format!("{index}").as_bytes()).unwrap();
                record
            })
            .collect::<Vec<_>>();
        let checkpoint = SourceCheckpoint {
            tool_id: "codex".into(),
            source_key: "source".into(),
            source_fingerprint: "test".into(),
            read_offset: 1,
            parser_version: 1,
            last_scan_ms: 100,
            last_complete_scan_ms: Some(100),
            last_status: "complete".into(),
        };
        store
            .apply_scan(None, &checkpoint, &records, 100, false)
            .unwrap();
        let response = UsageBatchResponse {
            protocol_version: 1,
            batch_id: "test".into(),
            results: records
                .iter()
                .zip([
                    UsageAckStatus::Accepted,
                    UsageAckStatus::Unchanged,
                    UsageAckStatus::Superseded,
                ])
                .map(|(record, status)| UsageAckItem {
                    record_id: record.record_id.clone(),
                    record_revision: 1,
                    status,
                    hub_revision: 1,
                })
                .collect(),
        };
        let report = acknowledge_batch(&mut store, &response, 200).unwrap();
        assert_eq!(
            (report.uploaded, report.unchanged, report.superseded),
            (1, 1, 1)
        );
        assert_eq!((report.acknowledged, report.blocked), (2, 1));
        let pending = store.pending_outbox(200).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].envelope.record.record_id, records[2].record_id);
        assert_eq!(store.sync_outbox_status(200).unwrap().blocked, 1);
    }
}
