mod common;
use common::{rec, setup};
#[test]
fn remote_pull_applies_revision_and_advances_cursor_atomically() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::RemoteUsageChange;
    let mut db = setup();
    let mut remote = rec("remote-event", 40);
    remote.owner_device_id = "remote-pc-001".into();
    let first = RevisionedRecord::from_store(remote.clone(), 1).unwrap();
    let n = db
        .apply_remote_changes(
            &[RemoteUsageChange {
                change_seq: 1,
                owner_device_id: "remote-pc-001".into(),
                envelope: first,
            }],
            1,
        )
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(db.pull_cursor().unwrap(), 1);
    let totals = db
        .remote_usage_totals(Some("remote-pc-001"), None, None)
        .unwrap();
    assert_eq!(totals.total_tokens, 42);
    assert_eq!(totals.record_count, 1);
    let by_device = db.remote_usage_by_device(None, None).unwrap();
    assert_eq!(by_device.len(), 1);
    assert_eq!(by_device[0].owner_device_id, "remote-pc-001");
    remote.usage.input_uncached_tokens = 80;
    let second = RevisionedRecord::from_store(remote.clone(), 2).unwrap();
    assert_eq!(
        db.apply_remote_changes(
            &[RemoteUsageChange {
                change_seq: 2,
                owner_device_id: "remote-pc-001".into(),
                envelope: second
            }],
            2
        )
        .unwrap(),
        1
    );
    assert_eq!(
        db.remote_usage_totals(None, None, None)
            .unwrap()
            .total_tokens,
        82
    );
    remote.is_deleted = true;
    remote.usage = Default::default();
    remote.estimated_cost_microusd = None;
    let tombstone = RevisionedRecord::from_store(remote, 3).unwrap();
    db.apply_remote_changes(
        &[RemoteUsageChange {
            change_seq: 3,
            owner_device_id: "remote-pc-001".into(),
            envelope: tombstone,
        }],
        3,
    )
    .unwrap();
    assert_eq!(
        db.remote_usage_totals(None, None, None)
            .unwrap()
            .total_tokens,
        0
    );
}

#[test]
fn remote_breakdowns_keep_device_tool_model_and_project_dimensions() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::RemoteUsageChange;
    let mut db = setup();
    let mut a = rec("remote-a", 10);
    a.owner_device_id = "remote-pc-001".into();
    let prj = tokenscope_core_domain::project_key("codex", b"alpha").unwrap();
    a.tool_id = "codex".into();
    a.model_id = Some("gpt-6".into());
    a.project_id = Some(prj);
    let env = RevisionedRecord::from_store(a, 1).unwrap();
    db.apply_remote_changes(
        &[RemoteUsageChange {
            change_seq: 1,
            owner_device_id: "remote-pc-001".into(),
            envelope: env,
        }],
        1,
    )
    .unwrap();
    let tools = db.remote_usage_breakdown("tool_id", None, None).unwrap();
    let models = db.remote_usage_breakdown("model_id", None, None).unwrap();
    let projects = db.remote_usage_breakdown("project_id", None, None).unwrap();
    assert_eq!(
        (
            tools.len(),
            tools[0].owner_device_id.as_str(),
            tools[0].key.as_str(),
            tools[0].total_tokens
        ),
        (1, "remote-pc-001", "codex", 12)
    );
    assert_eq!(models[0].key, "gpt-6");
    assert_eq!(projects[0].owner_device_id, "remote-pc-001");
    assert!(db
        .remote_usage_breakdown("payload_json", None, None)
        .is_err());
}

#[test]
fn remote_dashboard_estimates_cache_savings_for_remote_totals_and_devices() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::{DashboardQuery, ModelPriceEntry, RemoteUsageChange};
    let mut db = setup();
    db.install_model_price_catalog(
        &format!("models.dev:{}", "b".repeat(64)),
        &[ModelPriceEntry {
            provider_id: "openai".into(),
            model_id: "gpt-6".into(),
            input_rate_nanos: Some(1_000_000_000),
            output_rate_nanos: Some(1_000_000_000),
            cache_read_rate_nanos: Some(200_000_000),
            cache_write_rate_nanos: Some(1_000_000_000),
            reasoning_rate_nanos: None,
        }],
        None,
        1_000,
    )
    .unwrap();
    let mut remote = rec("remote-cache-savings", 0);
    remote.owner_device_id = "remote-pc-001".into();
    remote.usage.cache_read_tokens = 3;
    let envelope = RevisionedRecord::from_store(remote, 1).unwrap();
    db.apply_remote_changes(
        &[RemoteUsageChange {
            change_seq: 1,
            owner_device_id: "remote-pc-001".into(),
            envelope,
        }],
        1,
    )
    .unwrap();
    let snapshot = db
        .dashboard_snapshot(DashboardQuery {
            range: "all",
            from_ms: None,
            to_ms: None,
            daily_ranges: &[],
            generated_at_ms: 2_000,
            time_zone: "UTC".into(),
            time_zone_valid: true,
            session_offset: 0,
        })
        .unwrap();
    assert_eq!(snapshot.remote.estimated_cache_savings_microusd, Some(2));
    assert_eq!(
        snapshot.remote_by_device[0]
            .usage
            .estimated_cache_savings_microusd,
        Some(2)
    );
}

#[test]
fn remote_total_rounds_same_model_across_devices_before_summing() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::{DashboardQuery, ModelPriceEntry, RemoteUsageChange};
    let mut db = setup();
    db.install_model_price_catalog(
        &format!("models.dev:{}", "e".repeat(64)),
        &[ModelPriceEntry {
            provider_id: "openai".into(),
            model_id: "gpt-6".into(),
            input_rate_nanos: Some(750_000_000),
            output_rate_nanos: Some(750_000_000),
            cache_read_rate_nanos: Some(500_000_000),
            cache_write_rate_nanos: Some(750_000_000),
            reasoning_rate_nanos: None,
        }],
        None,
        1_000,
    )
    .unwrap();
    let mut changes = Vec::new();
    for (sequence, owner) in [(1, "remote-a"), (2, "remote-b")] {
        let mut remote = rec(&format!("remote-cache-{owner}"), 0);
        remote.owner_device_id = owner.into();
        remote.usage.cache_read_tokens = 1;
        remote.usage.reasoning_tokens = None;
        changes.push(RemoteUsageChange {
            change_seq: sequence,
            owner_device_id: owner.into(),
            envelope: RevisionedRecord::from_store(remote, 1).unwrap(),
        });
    }
    db.apply_remote_changes(&changes, 2).unwrap();
    let snapshot = db
        .dashboard_snapshot(DashboardQuery {
            range: "all",
            from_ms: None,
            to_ms: None,
            daily_ranges: &[],
            generated_at_ms: 2_000,
            time_zone: "UTC".into(),
            time_zone_valid: true,
            session_offset: 0,
        })
        .unwrap();
    assert_eq!(snapshot.remote.estimated_cache_savings_microusd, Some(1));
    assert_eq!(snapshot.remote_by_device.len(), 2);
    assert!(snapshot
        .remote_by_device
        .iter()
        .all(|device| device.usage.estimated_cache_savings_microusd == Some(0)));
}

#[test]
fn invalid_remote_page_rolls_back_cache_and_cursor() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::RemoteUsageChange;
    let mut db = setup();
    let mut remote = rec("remote-event", 5);
    remote.owner_device_id = "remote-pc-001".into();
    let valid = RevisionedRecord::from_store(remote.clone(), 1).unwrap();
    let mut invalid = RevisionedRecord::from_store(remote, 2).unwrap();
    invalid.payload_hash = "a".repeat(64);
    let page = [
        RemoteUsageChange {
            change_seq: 1,
            owner_device_id: "remote-pc-001".into(),
            envelope: valid,
        },
        RemoteUsageChange {
            change_seq: 2,
            owner_device_id: "remote-pc-001".into(),
            envelope: invalid,
        },
    ];
    assert!(db.apply_remote_changes(&page, 2).is_err());
    assert_eq!(db.pull_cursor().unwrap(), 0);
    assert_eq!(
        db.remote_usage_totals(None, None, None)
            .unwrap()
            .record_count,
        0
    );
}

#[test]
fn webdav_device_batch_apply_and_cursor_tracking() {
    use tokenscope_core_domain::RevisionedRecord;
    let mut db = setup();
    assert_eq!(db.webdav_cursor("remote-mac-01").unwrap(), 0);

    let mut remote = rec("remote-msg-1", 100);
    remote.owner_device_id = "remote-mac-01".into();
    let env1 = RevisionedRecord::from_store(remote.clone(), 1).unwrap();

    let applied = db
        .apply_remote_device_records("remote-mac-01", 1, &[env1], 1000)
        .unwrap();
    assert_eq!(applied, 1);
    assert_eq!(db.webdav_cursor("remote-mac-01").unwrap(), 1);

    // Re-applying same or older batch seq is a no-op
    let reapply = db
        .apply_remote_device_records("remote-mac-01", 1, &[], 2000)
        .unwrap();
    assert_eq!(reapply, 0);

    // A missing batch must never advance the cursor past data we have not read.
    assert!(db
        .apply_remote_device_records("remote-mac-01", 3, &[], 2500)
        .is_err());
    assert_eq!(db.webdav_cursor("remote-mac-01").unwrap(), 1);

    // Apply batch 2 with an updated record
    remote.usage.output_tokens = 50;
    let env2 = RevisionedRecord::from_store(remote, 2).unwrap();
    let applied2 = db
        .apply_remote_device_records("remote-mac-01", 2, &[env2], 3000)
        .unwrap();
    assert_eq!(applied2, 1);
    assert_eq!(db.webdav_cursor("remote-mac-01").unwrap(), 2);

    let totals = db
        .remote_usage_totals(Some("remote-mac-01"), None, None)
        .unwrap();
    assert_eq!(totals.record_count, 1);
    assert_eq!(totals.output_tokens, 50);

    let cursors = db.all_webdav_cursors().unwrap();
    assert_eq!(cursors.len(), 1);
    assert_eq!(cursors[0], ("remote-mac-01".to_string(), 2));
}

#[test]
fn remote_models_estimate_keyword_aliases_without_rewriting_peer_costs() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::{ModelPriceEntry, RemoteUsageChange};

    let mut db = setup();
    db.install_model_price_catalog(
        &format!("models.dev:base-v4:{}", "a".repeat(64)),
        &[ModelPriceEntry {
            provider_id: "deepseek".into(),
            model_id: "deepseek-v4-flash".into(),
            input_rate_nanos: Some(1_000_000_000),
            output_rate_nanos: Some(2_000_000_000),
            cache_read_rate_nanos: None,
            cache_write_rate_nanos: None,
            reasoning_rate_nanos: None,
        }],
        None,
        1_000,
    )
    .unwrap();

    let mut raw = rec("remote-alias", 10);
    raw.owner_device_id = "remote-pc-001".into();
    raw.estimated_cost_microusd = None;
    raw.price_version = None;
    raw.model_id = Some("magpie/command/deepseek/deepseek-v4.1-flash".into());
    let mut priced = rec("remote-alias-priced", 10);
    priced.owner_device_id.clone_from(&raw.owner_device_id);
    priced.model_id.clone_from(&raw.model_id);
    priced.estimated_cost_microusd = Some(20);
    db.apply_remote_changes(
        &[raw, priced]
            .into_iter()
            .enumerate()
            .map(|(i, record)| RemoteUsageChange {
                change_seq: (i + 1) as u64,
                owner_device_id: record.owner_device_id.clone(),
                envelope: RevisionedRecord::from_store(record, 1).unwrap(),
            })
            .collect::<Vec<_>>(),
        2,
    )
    .unwrap();

    let snapshot = db
        .dashboard_snapshot(tokenscope_local_store::DashboardQuery {
            range: "all",
            from_ms: None,
            to_ms: None,
            daily_ranges: &[("1970-01-01".into(), 0, 2_000)],
            generated_at_ms: 1_000,
            time_zone: "UTC".into(),
            time_zone_valid: true,
            session_offset: 0,
        })
        .unwrap();
    assert_eq!(snapshot.remote.estimated_cost_microusd, Some(34));
    assert_eq!(snapshot.remote.priced_records, 2);
    assert_eq!(snapshot.remote.unpriced_records, 0);
    let daily = &snapshot.remote_daily[0].usage;
    assert_eq!(
        (
            daily.priced_records,
            daily.unpriced_records,
            daily.estimated_cost_microusd
        ),
        (2, 0, Some(34))
    );
    assert_eq!(
        snapshot.remote_by_device[0].usage.estimated_cost_microusd,
        Some(34)
    );
    assert_eq!(
        snapshot.remote_by_device[0].estimated_cost_microusd,
        Some(34)
    );
    for rows in [
        &snapshot.remote_by_model,
        &snapshot.remote_by_tool,
        &snapshot.remote_by_project,
    ] {
        assert_eq!(rows[0].estimated_cost_microusd, Some(34));
        assert_eq!(rows[0].record_count, 2);
    }
    assert_eq!(
        db.remote_usage_totals(None, None, None)
            .unwrap()
            .estimated_cost_microusd,
        Some(20)
    );

    // Calendar boundaries can differ from the main totals query.
    let daily_only = db
        .dashboard_snapshot(tokenscope_local_store::DashboardQuery {
            range: "custom",
            from_ms: Some(2_000),
            to_ms: Some(3_000),
            daily_ranges: &[("1970-01-01".into(), 0, 2_000)],
            generated_at_ms: 3_000,
            time_zone: "UTC".into(),
            time_zone_valid: true,
            session_offset: 0,
        })
        .unwrap();
    assert_eq!(daily_only.remote.record_count, 0);
    assert_eq!(
        daily_only.remote_daily[0].usage.estimated_cost_microusd,
        Some(34)
    );
    assert_eq!(daily_only.remote_daily[0].usage.unpriced_records, 0);
}

#[test]
fn remote_daily_estimates_keep_devices_dates_and_unknown_prices_separate() {
    use tokenscope_core_domain::RevisionedRecord;
    use tokenscope_local_store::{DashboardQuery, ModelPriceEntry, RemoteUsageChange};

    let mut db = setup();
    db.install_model_price_catalog(
        &format!("models.dev:base-v4:{}", "b".repeat(64)),
        &[ModelPriceEntry {
            provider_id: "deepseek".into(),
            model_id: "deepseek-v4-flash".into(),
            input_rate_nanos: Some(1_000_000_000),
            output_rate_nanos: Some(2_000_000_000),
            cache_read_rate_nanos: None,
            cache_write_rate_nanos: None,
            reasoning_rate_nanos: None,
        }],
        None,
        1_000,
    )
    .unwrap();
    let mut first = rec("daily-estimate-first", 10);
    first.owner_device_id = "remote-a".into();
    first.event_at_ms = Some(999);
    first.model_id = Some("magpie/deepseek/deepseek-v4.1-flash".into());
    first.estimated_cost_microusd = None;
    first.price_version = None;
    let mut unknown = first.clone();
    unknown.record_id = rec("daily-estimate-unknown", 10).record_id;
    unknown.model_id = Some("provider/model-without-price".into());
    let mut next = first.clone();
    next.record_id = rec("daily-estimate-next", 10).record_id;
    next.event_at_ms = Some(1_000);
    let mut untimed = first.clone();
    untimed.record_id = rec("daily-estimate-untimed", 10).record_id;
    untimed.event_at_ms = None;
    let mut free = rec("daily-estimate-free", 10);
    free.owner_device_id = "remote-b".into();
    free.event_at_ms = Some(999);
    free.estimated_cost_microusd = Some(0);
    let changes: Vec<_> = [first, unknown, next, untimed, free]
        .into_iter()
        .enumerate()
        .map(|(i, record)| RemoteUsageChange {
            change_seq: i as u64 + 1,
            owner_device_id: record.owner_device_id.clone(),
            envelope: RevisionedRecord::from_store(record, 1).unwrap(),
        })
        .collect();
    db.apply_remote_changes(&changes, changes.len() as u64)
        .unwrap();

    let result = db
        .dashboard_snapshot(DashboardQuery {
            range: "all",
            from_ms: None,
            to_ms: None,
            daily_ranges: &[
                ("1970-01-01".into(), 0, 1_000),
                ("1970-01-02".into(), 1_000, 2_000),
            ],
            generated_at_ms: 2_000,
            time_zone: "UTC".into(),
            time_zone_valid: true,
            session_offset: 0,
        })
        .unwrap();
    let find = |device: &str, date: &str| {
        &result
            .remote_daily
            .iter()
            .find(|row| row.owner_device_id == device && row.usage.date == date)
            .unwrap()
            .usage
    };
    let partial = find("remote-a", "1970-01-01");
    assert_eq!(
        (
            partial.priced_records,
            partial.unpriced_records,
            partial.estimated_cost_microusd
        ),
        (1, 1, Some(14))
    );
    assert_eq!(
        find("remote-a", "1970-01-02").estimated_cost_microusd,
        Some(14)
    );
    assert_eq!(
        find("remote-b", "1970-01-01").estimated_cost_microusd,
        Some(0)
    );
    assert_eq!(
        (
            result.remote.priced_records,
            result.remote.unpriced_records,
            result.remote.estimated_cost_microusd
        ),
        (4, 1, Some(42))
    );
}

#[test]
fn prepare_webdav_resync_requeues_local_records_and_resets_cursors_preserving_cache() {
    use tokenscope_core_domain::RevisionedRecord;
    let mut db = setup();
    let local_record = rec("local-resync-1", 30);
    let local_record_id = local_record.record_id.clone();
    let checkpoint = tokenscope_local_store::SourceCheckpoint {
        tool_id: "codex".into(),
        source_key: "local".into(),
        source_fingerprint: "fp-1".into(),
        read_offset: 1,
        parser_version: 1,
        last_scan_ms: 100,
        last_complete_scan_ms: Some(100),
        last_status: "complete".into(),
    };
    db.apply_scan(None, &checkpoint, &[local_record], 100, false)
        .unwrap();
    // Simulate previously synced local outbox having been cleared.
    assert!(db.ack_outbox_if_revision(&local_record_id, 1).unwrap());

    // Apply one remote device batch so cursor + remote cache exist.
    let mut remote_rec = rec("remote-resync-1", 50);
    remote_rec.owner_device_id = "remote-mac".into();
    let remote_env = RevisionedRecord::from_store(remote_rec, 1).unwrap();
    assert_eq!(
        db.apply_remote_device_records("remote-mac", 1, &[remote_env], 200)
            .unwrap(),
        1
    );

    let before = db.webdav_local_sync_stats().unwrap();
    assert_eq!(
        (
            before.local_records,
            before.outbox_pending,
            before.remote_cursors
        ),
        (1, 0, 1)
    );

    let (requeued, reset_cursors) = db.prepare_webdav_resync(true, true, 300).unwrap();
    assert_eq!((requeued, reset_cursors), (1, 1));

    let after = db.webdav_local_sync_stats().unwrap();
    assert_eq!(
        (
            after.local_records,
            after.outbox_pending,
            after.remote_cursors
        ),
        (1, 1, 0)
    );
    assert_eq!(db.webdav_cursor("remote-mac").unwrap(), 0);
    // Remote cache remains preserved locally.
    assert_eq!(
        db.remote_usage_totals(Some("remote-mac"), None, None)
            .unwrap()
            .total_tokens,
        52
    );
}
