use std::time::{SystemTime, UNIX_EPOCH};

use tokenscope_local_store::LocalStore;

use super::{
    client::{WebDavClient, WebDavClientError},
    model::{
        WebDavBatchEntry, WebDavBatchFile, WebDavDeviceInfo, WebDavDeviceManifest,
        WebDavProjectNamesFile, WebDavServerMigrationReport, WebDavSyncReport,
    },
};
use crate::sync::MAX_SYNC_BATCH;

const DEFAULT_MAX_PUSH_BATCHES: usize = 150;
const DRAIN_MAX_PUSH_BATCHES: usize = 5_000;
const SHARED_INSTRUCTIONS_FILE: &str = "tokenscope-shared-instructions-v1.json";
const SHARED_INSTRUCTIONS_BYTE_LIMIT: usize = 128 * 1024 * 6 + 100;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Push local outbox records to WebDAV for this device (bounded to 150 batches per cycle).
pub fn sync_webdav_push(
    client: &WebDavClient,
    store: &mut LocalStore,
    device_info: &WebDavDeviceInfo,
) -> Result<(usize, usize), WebDavClientError> {
    sync_webdav_push_limited(client, store, device_info, DEFAULT_MAX_PUSH_BATCHES)
}

fn sync_webdav_push_limited(
    client: &WebDavClient,
    store: &mut LocalStore,
    device_info: &WebDavDeviceInfo,
    max_batches: usize,
) -> Result<(usize, usize), WebDavClientError> {
    let now = now_ms();
    let pending = store
        .pending_outbox_due(MAX_SYNC_BATCH, now)
        .map_err(|e| WebDavClientError::Transport(e.to_string()))?;

    // Always update device presence file in devices/{device_id}.json
    client.ensure_collection("devices")?;
    let dev_data_dir = format!("data/{}", device_info.device_id);
    // The recursive call also ensures the parent data collection exists.
    client.ensure_collection(&dev_data_dir)?;
    let mut updated_info = device_info.clone();
    updated_info.last_seen_ms = now;
    client.put_json(
        &format!("devices/{}.json", device_info.device_id),
        &updated_info,
    )?;

    let project_names = store
        .project_names()
        .map_err(|e| WebDavClientError::Transport(e.to_string()))?;
    let names_file = WebDavProjectNamesFile {
        protocol_version: 1,
        device_id: device_info.device_id.clone(),
        updated_at_ms: now,
        project_names,
    };
    client.put_json(&format!("{dev_data_dir}/project_names.json"), &names_file)?;

    if pending.is_empty() {
        return Ok((0, 0));
    }

    let manifest_path = format!("{dev_data_dir}/manifest.json");
    let mut manifest: WebDavDeviceManifest = client
        .get_json(&manifest_path)?
        .unwrap_or_else(|| WebDavDeviceManifest::new(device_info.device_id.clone()));

    let mut current_pending = pending;
    let mut total_acked = 0usize;
    let mut total_batches = 0usize;

    // Drain pending outbox records in bounded batches
    while !current_pending.is_empty() && total_batches < max_batches {
        let batch_now = now_ms();
        let records: Vec<_> = current_pending.iter().map(|e| e.envelope.clone()).collect();
        let next_seq = manifest.last_batch_seq + 1;
        let batch_id = uuid::Uuid::new_v4().simple().to_string();
        let file_name = format!("batch_{next_seq:06}.json");
        let batch_file_path = format!("{dev_data_dir}/{file_name}");

        let batch_file = WebDavBatchFile {
            protocol_version: 1,
            batch_id: batch_id.clone(),
            device_id: device_info.device_id.clone(),
            batch_seq: next_seq,
            records,
        };

        // 1. Upload batch file
        client.put_json(&batch_file_path, &batch_file)?;

        // 2. Update manifest
        manifest.batches.push(WebDavBatchEntry {
            batch_seq: next_seq,
            batch_id,
            count: current_pending.len(),
            file_name,
            created_at_ms: batch_now,
        });
        manifest.last_batch_seq = next_seq;
        manifest.updated_at_ms = batch_now;
        client.put_json(&manifest_path, &manifest)?;

        // 3. Acknowledge uploaded records locally
        let acknowledgements: Vec<_> = current_pending
            .iter()
            .map(|entry| {
                (
                    entry.envelope.record.record_id.as_str(),
                    entry.envelope.record_revision,
                )
            })
            .collect();
        total_acked += store
            .ack_outbox_batch_if_revision(&acknowledgements)
            .map_err(|e| WebDavClientError::Transport(e.to_string()))?;
        total_batches += 1;

        // Fetch next pending batch
        current_pending = store
            .pending_outbox_due(MAX_SYNC_BATCH, batch_now)
            .map_err(|e| WebDavClientError::Transport(e.to_string()))?;
    }

    Ok((total_acked, total_batches))
}

/// Pull records from all remote devices on WebDAV into local store.
pub fn sync_webdav_pull(
    client: &WebDavClient,
    store: &mut LocalStore,
    local_device_id: &str,
) -> Result<(usize, usize, Vec<WebDavDeviceInfo>), WebDavClientError> {
    let now = now_ms();
    let device_files = client.list_device_files()?;
    let mut pulled_records = 0usize;
    let mut pulled_batches = 0usize;
    let mut remote_devices = Vec::new();

    for file in device_files {
        let dev_id = file.trim_end_matches(".json");
        let dev_path = format!("devices/{file}");
        let info: Option<WebDavDeviceInfo> = client.get_json(&dev_path)?;
        let Some(info) = info else { continue };

        remote_devices.push(info.clone());

        if dev_id == local_device_id {
            continue;
        }

        let project_names_path = format!("data/{dev_id}/project_names.json");
        if let Some(names_file) = client.get_json::<WebDavProjectNamesFile>(&project_names_path)? {
            if names_file.protocol_version != 1
                || names_file.device_id != dev_id
                || names_file.updated_at_ms < 0
            {
                return Err(WebDavClientError::Serialization(
                    "invalid project names document".into(),
                ));
            }
            store
                .merge_project_names(&names_file.project_names)
                .map_err(|e| WebDavClientError::Transport(e.to_string()))?;
        }

        let current_cursor = store
            .webdav_cursor(dev_id)
            .map_err(|e| WebDavClientError::Transport(e.to_string()))?;

        let manifest_path = format!("data/{dev_id}/manifest.json");
        let manifest: Option<WebDavDeviceManifest> = client.get_json(&manifest_path)?;
        let Some(manifest) = manifest else { continue };
        if manifest.protocol_version != 1
            || manifest.device_id != dev_id
            || manifest.last_batch_seq < current_cursor
        {
            return Err(WebDavClientError::Serialization(
                "WebDAV 设备清单无效或已回退".into(),
            ));
        }

        // Process batches that are strictly greater than current cursor in order
        let mut missing_batches: Vec<_> = manifest
            .batches
            .into_iter()
            .filter(|b| b.batch_seq > current_cursor)
            .collect();
        missing_batches.sort_by_key(|b| b.batch_seq);

        // Check the whole remaining sequence before advancing any cursor.
        let mut expected = current_cursor;
        for batch in &missing_batches {
            expected = expected
                .checked_add(1)
                .ok_or_else(|| WebDavClientError::Serialization("WebDAV 批次序号无效".into()))?;
            if batch.batch_seq != expected {
                return Err(WebDavClientError::Serialization(
                    "WebDAV 批次序号不连续，已保留同步进度".into(),
                ));
            }
        }
        if expected != manifest.last_batch_seq {
            return Err(WebDavClientError::Serialization(
                "WebDAV 批次序号不连续，已保留同步进度".into(),
            ));
        }

        for batch_entry in missing_batches {
            let batch_path = format!("data/{dev_id}/{}", batch_entry.file_name);
            let batch: Option<WebDavBatchFile> = client.get_json(&batch_path)?;
            let batch = batch.ok_or_else(|| {
                WebDavClientError::Serialization("WebDAV 数据批次暂时缺失，请稍后重试".into())
            })?;
            if batch.protocol_version != 1
                || batch.device_id != dev_id
                || batch.batch_seq != batch_entry.batch_seq
                || batch.batch_id != batch_entry.batch_id
                || batch.records.len() != batch_entry.count
            {
                return Err(WebDavClientError::Serialization(
                    "WebDAV 数据批次与设备清单不一致".into(),
                ));
            }

            let applied = store
                .apply_remote_device_records(dev_id, batch_entry.batch_seq, &batch.records, now)
                .map_err(|e| WebDavClientError::Transport(e.to_string()))?;

            pulled_records += applied;
            pulled_batches += 1;
        }
    }

    Ok((pulled_records, pulled_batches, remote_devices))
}

/// Execute a complete WebDAV push and pull sync cycle.
pub fn sync_webdav_cycle(
    client: &WebDavClient,
    store: &mut LocalStore,
    device_info: &WebDavDeviceInfo,
) -> Result<(WebDavSyncReport, Vec<WebDavDeviceInfo>), WebDavClientError> {
    sync_webdav_cycle_with_limit(client, store, device_info, DEFAULT_MAX_PUSH_BATCHES)
}

/// Execute a WebDAV sync cycle with an expanded push cap for historical data migrations.
pub fn sync_webdav_cycle_drain(
    client: &WebDavClient,
    store: &mut LocalStore,
    device_info: &WebDavDeviceInfo,
) -> Result<(WebDavSyncReport, Vec<WebDavDeviceInfo>), WebDavClientError> {
    sync_webdav_cycle_with_limit(client, store, device_info, DRAIN_MAX_PUSH_BATCHES)
}

fn sync_webdav_cycle_with_limit(
    client: &WebDavClient,
    store: &mut LocalStore,
    device_info: &WebDavDeviceInfo,
    max_push_batches: usize,
) -> Result<(WebDavSyncReport, Vec<WebDavDeviceInfo>), WebDavClientError> {
    let now = now_ms();
    let (up_records, up_batches) =
        match sync_webdav_push_limited(client, store, device_info, max_push_batches) {
            Ok(res) => res,
            Err(err) => {
                let status = match err {
                    WebDavClientError::Unauthorized => "auth_required",
                    _ => "error",
                };
                let _ = store.update_sync_state(now, status, Some("webdav_push_failed"));
                return Err(err);
            }
        };

    let (down_records, down_batches, devices) =
        match sync_webdav_pull(client, store, &device_info.device_id) {
            Ok(res) => res,
            Err(err) => {
                let status = match err {
                    WebDavClientError::Unauthorized => "auth_required",
                    _ => "error",
                };
                let _ = store.update_sync_state(now, status, Some("webdav_pull_failed"));
                return Err(err);
            }
        };

    let finished = now_ms();
    let _ = store.update_sync_state(finished, "success", None);

    let status_snapshot = store
        .sync_outbox_status(finished)
        .map_err(|e| WebDavClientError::Transport(e.to_string()))?;

    let report = WebDavSyncReport {
        uploaded_records: up_records,
        uploaded_batches: up_batches,
        pulled_records: down_records,
        pulled_batches: down_batches,
        remaining_due: status_snapshot.pending as usize,
    };

    Ok((report, devices))
}

/// Copy all device metadata, project names, usage batches/manifests, and shared instructions
/// from an existing WebDAV server to a new WebDAV server without losing batch sequences.
pub fn migrate_webdav_server_data(
    old_client: &WebDavClient,
    new_client: &WebDavClient,
) -> Result<WebDavServerMigrationReport, WebDavClientError> {
    let mut report = WebDavServerMigrationReport::default();
    new_client.ensure_collection("devices")?;

    let device_files = old_client.list_device_files()?;
    for file in device_files {
        let dev_id = file.trim_end_matches(".json");
        let dev_path = format!("devices/{file}");
        let Some(old_info) = old_client.get_json::<WebDavDeviceInfo>(&dev_path)? else {
            continue;
        };

        let dev_data_dir = format!("data/{dev_id}");
        new_client.ensure_collection(&dev_data_dir)?;

        let new_info: Option<WebDavDeviceInfo> = new_client.get_json(&dev_path)?;
        if new_info
            .as_ref()
            .is_none_or(|existing| old_info.last_seen_ms > existing.last_seen_ms)
        {
            new_client.put_json(&dev_path, &old_info)?;
        }

        let project_names_path = format!("{dev_data_dir}/project_names.json");
        if let Some(old_names) = old_client.get_json::<WebDavProjectNamesFile>(&project_names_path)?
        {
            if old_names.protocol_version != 1
                || old_names.device_id != dev_id
                || old_names.updated_at_ms < 0
            {
                return Err(WebDavClientError::Serialization(format!(
                    "原 WebDAV 设备 {dev_id} 的项目名称清单无效"
                )));
            }
            let new_names: Option<WebDavProjectNamesFile> =
                new_client.get_json(&project_names_path)?;
            if new_names
                .as_ref()
                .is_none_or(|existing| old_names.updated_at_ms > existing.updated_at_ms)
            {
                new_client.put_json(&project_names_path, &old_names)?;
            }
        }

        let manifest_path = format!("{dev_data_dir}/manifest.json");
        if let Some(old_manifest) = old_client.get_json::<WebDavDeviceManifest>(&manifest_path)? {
            if old_manifest.protocol_version != 1 || old_manifest.device_id != dev_id {
                return Err(WebDavClientError::Serialization(format!(
                    "原 WebDAV 设备 {dev_id} 的同步清单无效"
                )));
            }

            let new_manifest: Option<WebDavDeviceManifest> =
                new_client.get_json(&manifest_path)?;
            let existing_seq = if let Some(nm) = &new_manifest {
                if nm.protocol_version != 1 || nm.device_id != dev_id {
                    return Err(WebDavClientError::Serialization(format!(
                        "目标 WebDAV 设备 {dev_id} 的同步清单无效"
                    )));
                }
                if nm.last_batch_seq >= old_manifest.last_batch_seq {
                    report.skipped_devices += 1;
                    continue;
                }
                let mut existing_batches = nm.batches.clone();
                existing_batches.sort_by_key(|b| b.batch_seq);
                let mut source_batches = old_manifest.batches.clone();
                source_batches.sort_by_key(|b| b.batch_seq);
                for existing_entry in &existing_batches {
                    let matched = source_batches.iter().any(|src| {
                        src.batch_seq == existing_entry.batch_seq
                            && src.batch_id == existing_entry.batch_id
                    });
                    if !matched {
                        return Err(WebDavClientError::Serialization(format!(
                            "目标 WebDAV 中设备 {dev_id} 已存在不兼容的历史批次，请换用空目录或选择「仅切换配置」"
                        )));
                    }
                }
                nm.last_batch_seq
            } else {
                0
            };

            let mut missing_batches: Vec<_> = old_manifest
                .batches
                .iter()
                .filter(|b| b.batch_seq > existing_seq)
                .cloned()
                .collect();
            missing_batches.sort_by_key(|b| b.batch_seq);

            for entry in missing_batches {
                let batch_path = format!("{dev_data_dir}/{}", entry.file_name);
                let batch: WebDavBatchFile = old_client
                    .get_json(&batch_path)?
                    .ok_or_else(|| {
                        WebDavClientError::Serialization(format!(
                            "原 WebDAV 缺少数据批次 {batch_path}，无法完整迁移"
                        ))
                    })?;
                if batch.protocol_version != 1
                    || batch.device_id != dev_id
                    || batch.batch_seq != entry.batch_seq
                    || batch.batch_id != entry.batch_id
                    || batch.records.len() != entry.count
                {
                    return Err(WebDavClientError::Serialization(format!(
                        "原 WebDAV 数据批次 {batch_path} 与设备清单不一致"
                    )));
                }
                new_client.put_json(&batch_path, &batch)?;
                report.copied_batches += 1;
                report.copied_records += batch.records.len();
            }

            new_client.put_json(&manifest_path, &old_manifest)?;
        }

        report.copied_devices += 1;
    }

    if let Some((body, _)) =
        old_client.read_versioned_document(SHARED_INSTRUCTIONS_FILE, SHARED_INSTRUCTIONS_BYTE_LIMIT)?
    {
        if new_client
            .read_versioned_document(SHARED_INSTRUCTIONS_FILE, SHARED_INSTRUCTIONS_BYTE_LIMIT)?
            .is_none()
        {
            let doc_value: serde_json::Value = serde_json::from_str(&body)
                .map_err(|e| WebDavClientError::Serialization(e.to_string()))?;
            new_client.put_json(SHARED_INSTRUCTIONS_FILE, &doc_value)?;
            report.copied_instructions = true;
        }
    }

    Ok(report)
}
