mod common;
use common::unique_db;
use common::{cp, rec, setup};
use tokenscope_core_domain::{
    project_key, Precision, RevisionedRecord, TokenBreakdown, UsageScope,
};
use tokenscope_local_store::{
    CodexQuota, DashboardQuery, DashboardSnapshot, LocalStore, ModelPriceEntry, PricingPreferences,
    ProjectName, RemoteUsageChange,
};

fn snapshot(db: &LocalStore, days: &[(String, i64, i64)]) -> DashboardSnapshot {
    db.dashboard_snapshot(DashboardQuery {
        range: "all",
        from_ms: None,
        to_ms: None,
        daily_ranges: days,
        generated_at_ms: 200_000_000,
        time_zone: "UTC".into(),
        time_zone_valid: true,
        session_offset: 0,
    })
    .unwrap()
}

#[test]
fn dashboard_estimates_cache_savings_from_active_catalog() {
    let mut db = setup();
    let mut record = rec("cache-savings", 0);
    record.model_id = Some("gpt-6".into());
    record.usage.cache_read_tokens = 3;
    db.apply_scan(None, &cp("cache-savings", 1_000), &[record], 1_000, false)
        .unwrap();
    db.install_model_price_catalog(
        &format!("models.dev:{}", "a".repeat(64)),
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
    let snapshot = snapshot(&db, &[]);
    assert_eq!(snapshot.local.estimated_cache_savings_microusd, Some(2));
}

#[test]
fn budget_usage_query_is_local_and_respects_period_boundaries() {
    let mut db = setup();
    let mut inside = rec("budget-inside", 10);
    inside.event_at_ms = Some(1_500);
    inside.estimated_cost_microusd = Some(250);
    let mut unpriced = rec("budget-unpriced", 10);
    unpriced.event_at_ms = Some(1_900);
    unpriced.estimated_cost_microusd = None;
    let mut outside = rec("budget-outside", 10);
    outside.event_at_ms = Some(2_000);
    db.apply_scan(
        None,
        &cp("budget-period", 2_000),
        &[inside, unpriced, outside],
        2_000,
        false,
    )
    .unwrap();
    let usage = db
        .budget_usage_by_tool("dev-test-001", 1_000, 2_000)
        .unwrap();
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].tool_id, "codex");
    assert_eq!(usage[0].spent_microusd, 250);
    assert_eq!(usage[0].priced_records, 1);
    assert_eq!(usage[0].unpriced_records, 1);
}

#[test]
fn cache_savings_without_a_matching_rate_is_none() {
    let mut db = setup();
    let mut record = rec("cache-savings-unpriced", 0);
    record.usage.cache_read_tokens = 20;
    db.apply_scan(
        None,
        &cp("cache-savings-unpriced", 1_000),
        &[record],
        1_000,
        false,
    )
    .unwrap();
    assert_eq!(
        snapshot(&db, &[]).local.estimated_cache_savings_microusd,
        None
    );
}

#[test]
fn cache_savings_uses_manual_pricing_preferences() {
    let path = unique_db();
    let mut db = LocalStore::open(&path).unwrap();
    db.init_identity(&common::identity()).unwrap();
    let mut record = rec("cache-savings-manual", 0);
    record.tool_id = "claude".into();
    record.model_id = Some("claude-sonnet-4-5-high".into());
    record.usage.cache_read_tokens = 4;
    let mut checkpoint = cp("cache-savings-manual", 1_000);
    checkpoint.tool_id = "claude".into();
    db.apply_scan(None, &checkpoint, &[record], 1_000, false)
        .unwrap();
    PricingPreferences {
        keyword_matching: true,
        manual_entries: vec![ModelPriceEntry {
            provider_id: "anthropic".into(),
            model_id: "claude-sonnet-4-5".into(),
            input_rate_nanos: Some(1_000_000_000),
            output_rate_nanos: Some(1_000_000_000),
            cache_read_rate_nanos: Some(250_000_000),
            cache_write_rate_nanos: None,
            reasoning_rate_nanos: None,
        }],
    }
    .write(&path)
    .unwrap();
    assert_eq!(
        snapshot(&db, &[]).local.estimated_cache_savings_microusd,
        Some(3)
    );
    drop(db);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("pricing.json"));
}

#[test]
fn manual_cache_savings_requires_both_rates_and_keeps_equal_rates_valid() {
    let path = unique_db();
    let mut db = LocalStore::open(&path).unwrap();
    db.init_identity(&common::identity()).unwrap();
    let mut missing_cache = rec("manual-missing-cache", 0);
    missing_cache.model_id = Some("manual-missing-cache".into());
    missing_cache.usage.cache_read_tokens = 1;
    let checkpoint = cp("manual-cache-rates", 1_000);
    db.apply_scan(None, &checkpoint, &[missing_cache], 1_000, false)
        .unwrap();
    PricingPreferences {
        keyword_matching: false,
        manual_entries: vec![ModelPriceEntry {
            provider_id: "openai".into(),
            model_id: "manual-missing-cache".into(),
            input_rate_nanos: Some(1_000_000_000),
            output_rate_nanos: Some(1_000_000_000),
            cache_read_rate_nanos: None,
            cache_write_rate_nanos: None,
            reasoning_rate_nanos: None,
        }],
    }
    .write(&path)
    .unwrap();
    assert_eq!(
        snapshot(&db, &[]).local.estimated_cache_savings_microusd,
        None
    );

    let mut equal_rate = rec("manual-equal-rate", 0);
    equal_rate.model_id = Some("manual-equal-rate".into());
    equal_rate.usage.cache_read_tokens = 1;
    db.apply_scan(
        None,
        &cp("manual-equal-rate", 2_000),
        &[equal_rate],
        2_000,
        false,
    )
    .unwrap();
    PricingPreferences {
        keyword_matching: false,
        manual_entries: vec![ModelPriceEntry {
            provider_id: "openai".into(),
            model_id: "manual-equal-rate".into(),
            input_rate_nanos: Some(500_000_000),
            output_rate_nanos: Some(500_000_000),
            cache_read_rate_nanos: Some(500_000_000),
            cache_write_rate_nanos: None,
            reasoning_rate_nanos: None,
        }],
    }
    .write(&path)
    .unwrap();
    assert_eq!(
        snapshot(&db, &[]).local.estimated_cache_savings_microusd,
        Some(0)
    );
    drop(db);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("pricing.json"));
}

#[test]
fn cache_savings_accumulates_multiple_models_with_checked_arithmetic() {
    let mut db = setup();
    let mut first = rec("cache-model-a", 0);
    first.model_id = Some("gpt-6".into());
    first.usage.cache_read_tokens = 2;
    let mut second = rec("cache-model-b", 0);
    second.model_id = Some("gpt-5".into());
    second.usage.cache_read_tokens = 2;
    db.apply_scan(
        None,
        &cp("cache-multi-model", 1_000),
        &[first, second],
        1_000,
        false,
    )
    .unwrap();
    let price = |model: &str| ModelPriceEntry {
        provider_id: "openai".into(),
        model_id: model.into(),
        input_rate_nanos: Some(1_000_000_000),
        output_rate_nanos: Some(1_000_000_000),
        cache_read_rate_nanos: Some(250_000_000),
        cache_write_rate_nanos: Some(1_000_000_000),
        reasoning_rate_nanos: None,
    };
    db.install_model_price_catalog(
        &format!("models.dev:{}", "c".repeat(64)),
        &[price("gpt-5"), price("gpt-6")],
        None,
        1_000,
    )
    .unwrap();
    assert_eq!(
        snapshot(&db, &[]).local.estimated_cache_savings_microusd,
        Some(4)
    );
}

#[test]
fn cache_savings_reports_overflow_instead_of_wrapping() {
    let mut db = setup();
    let mut record = rec("cache-savings-overflow", 0);
    record.usage.cache_read_tokens = i64::MAX as u64;
    record.usage.output_tokens = 0;
    record.usage.reasoning_tokens = None;
    db.apply_scan(
        None,
        &cp("cache-savings-overflow", 1_000),
        &[record],
        1_000,
        false,
    )
    .unwrap();
    db.install_model_price_catalog(
        &format!("models.dev:{}", "d".repeat(64)),
        &[ModelPriceEntry {
            provider_id: "openai".into(),
            model_id: "gpt-6".into(),
            input_rate_nanos: Some(1_000_000_000_000),
            output_rate_nanos: Some(1_000_000_000_000),
            cache_read_rate_nanos: Some(0),
            cache_write_rate_nanos: Some(0),
            reasoning_rate_nanos: None,
        }],
        None,
        1_000,
    )
    .unwrap();
    assert!(db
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
        .is_err());
}

#[test]
fn repeated_remote_project_names_are_noops_but_newer_names_still_merge() {
    let mut db = setup();
    let project_id = project_key("codex", b"workspace").unwrap();
    let initial = ProjectName {
        project_id,
        name: "Project".into(),
        updated_at_ms: 100,
    };
    assert_eq!(
        db.merge_project_names(std::slice::from_ref(&initial))
            .unwrap(),
        1
    );
    let revision = db.dashboard_revisions().unwrap().0;
    assert_eq!(
        db.merge_project_names(std::slice::from_ref(&initial))
            .unwrap(),
        0
    );
    assert_eq!(db.dashboard_revisions().unwrap().0, revision);

    let mut newer = initial.clone();
    newer.updated_at_ms = 200;
    assert_eq!(
        db.merge_project_names(std::slice::from_ref(&newer))
            .unwrap(),
        1
    );
    assert_eq!(db.project_names().unwrap(), vec![newer.clone()]);
    assert_eq!(db.dashboard_revisions().unwrap().0, revision);

    let mut stale = initial;
    stale.name = "Stale".into();
    assert_eq!(db.merge_project_names(&[stale]).unwrap(), 0);
    newer.name = "Renamed".into();
    assert_eq!(
        db.merge_project_names(std::slice::from_ref(&newer))
            .unwrap(),
        1
    );
    assert_eq!(db.project_names().unwrap(), vec![newer]);
    assert!(db.dashboard_revisions().unwrap().0 > revision);
}

#[test]
fn devices_and_calendar_keep_real_components_precision_and_day_boundaries() {
    let mut db = setup();
    let boundary = 23 * 60 * 60 * 1000; // A short DST day followed by a 25-hour day.
    let days = vec![
        ("2026-03-08".into(), 0, boundary),
        ("2026-03-09".into(), boundary, 48 * 60 * 60 * 1000),
    ];
    let mut local = rec("local", 50);
    local.event_at_ms = Some(boundary - 1);
    db.apply_scan(None, &cp("local", 1), &[local], 1, false)
        .unwrap();
    let mut a = rec("a", 100);
    a.owner_device_id = "remote-a".into();
    a.event_at_ms = Some(boundary - 1);
    a.precision = Precision::Estimated;
    let mut b = rec("b", 0);
    b.owner_device_id = "remote-b".into();
    b.event_at_ms = Some(boundary);
    b.usage.output_tokens = 900;
    b.precision = Precision::Aggregate;
    b.estimated_cost_microusd = None;
    b.price_version = None;
    let mut untimed = rec("untimed", 7);
    untimed.owner_device_id = "remote-b".into();
    untimed.event_at_ms = None;
    db.apply_remote_changes(
        &[a, b, untimed]
            .into_iter()
            .enumerate()
            .map(|(i, r)| RemoteUsageChange {
                change_seq: i as u64 + 1,
                owner_device_id: r.owner_device_id.clone(),
                envelope: RevisionedRecord::from_store(r, 1).unwrap(),
            })
            .collect::<Vec<_>>(),
        3,
    )
    .unwrap();
    let s = snapshot(&db, &days);
    assert_eq!(
        s.daily.iter().map(|d| d.total_tokens).collect::<Vec<_>>(),
        vec![52, 0]
    );
    assert_eq!(s.remote_daily.len(), 2);
    assert_eq!(
        (
            s.remote_daily[0].usage.date.as_str(),
            s.remote_daily[0].usage.total_tokens
        ),
        ("2026-03-08", 102)
    );
    assert_eq!(
        (
            s.remote_daily[1].usage.date.as_str(),
            s.remote_daily[1].usage.total_tokens
        ),
        ("2026-03-09", 900)
    );
    let a = &s.remote_by_device[0].usage;
    assert_eq!(
        (
            a.input_tokens,
            a.output_tokens,
            a.estimated_records,
            a.exact_records
        ),
        (100, 2, 1, 0)
    );
    let b = &s.remote_by_device[1].usage;
    assert_eq!(
        (
            b.input_tokens,
            b.output_tokens,
            b.aggregate_records,
            b.priced_records
        ),
        (7, 902, 1, 1)
    );
    assert_eq!(s.remote.reasoning_tokens, 3);
    assert_eq!(
        s.remote_by_tool
            .iter()
            .map(|r| r.estimated_records)
            .sum::<u64>(),
        1
    );
    assert_eq!(
        s.remote_by_tool
            .iter()
            .map(|r| r.untimed_records)
            .sum::<u64>(),
        1
    );
}

#[test]
fn daily_components_and_pricing_preserve_partial_hours_and_zero_cost() {
    let mut db = setup();
    let split = 5_400_000;
    let days = vec![
        ("1970-01-01".into(), 0, split),
        ("1970-01-02".into(), split, 9_000_000),
    ];
    let mut first = rec("daily-first", 10);
    first.usage.cache_read_tokens = 30;
    first.usage.cache_write_tokens = 5;
    first.usage.unclassified_tokens = 7;
    first.precision = Precision::Aggregate;
    first.estimated_cost_microusd = Some(0);
    let mut second = rec("daily-second", 20);
    second.event_at_ms = Some(3_600_005);
    second.usage.cache_read_tokens = 40;
    second.usage.cache_write_tokens = 6;
    second.estimated_cost_microusd = None;
    second.price_version = None;
    db.apply_scan(None, &cp("daily", 1), &[first, second], 1, false)
        .unwrap();

    let mut before = rec("remote-before", 1);
    before.owner_device_id = "remote-a".into();
    before.event_at_ms = Some(split - 1);
    before.usage.cache_read_tokens = 3;
    before.estimated_cost_microusd = Some(8);
    let mut after = rec("remote-after", 2);
    after.owner_device_id = "remote-a".into();
    after.event_at_ms = Some(split);
    after.usage.cache_write_tokens = 4;
    after.estimated_cost_microusd = Some(0);
    let mut untimed = rec("remote-untimed-daily", 9);
    untimed.owner_device_id = "remote-a".into();
    untimed.event_at_ms = None;
    let changes: Vec<_> = [before, after, untimed]
        .into_iter()
        .enumerate()
        .map(|(i, r)| RemoteUsageChange {
            change_seq: i as u64 + 1,
            owner_device_id: r.owner_device_id.clone(),
            envelope: RevisionedRecord::from_store(r, 1).unwrap(),
        })
        .collect();
    db.apply_remote_changes(&changes, changes.len() as u64)
        .unwrap();

    let result = snapshot(&db, &days);
    let local = &result.daily[0];
    assert_eq!(
        (local.total_tokens, local.input_tokens, local.output_tokens),
        (122, 30, 4)
    );
    assert_eq!(
        (
            local.cache_read_tokens,
            local.cache_write_tokens,
            local.unclassified_tokens
        ),
        (70, 11, 7)
    );
    assert_eq!(
        (
            local.record_count,
            local.priced_records,
            local.unpriced_records,
            local.estimated_cost_microusd
        ),
        (2, 1, 1, Some(0))
    );
    assert_eq!(
        (
            result.daily[1].record_count,
            result.daily[1].estimated_cost_microusd
        ),
        (0, None)
    );
    assert_eq!(
        (
            result.remote_daily[0].usage.cache_read_tokens,
            result.remote_daily[0].usage.estimated_cost_microusd
        ),
        (3, Some(8))
    );
    assert_eq!(
        (
            result.remote_daily[1].usage.cache_write_tokens,
            result.remote_daily[1].usage.estimated_cost_microusd
        ),
        (4, Some(0))
    );
    assert_eq!(
        result
            .remote_daily
            .iter()
            .map(|day| day.usage.record_count)
            .sum::<u64>(),
        2
    );
}

#[test]
fn all_projects_reach_the_ui_before_name_merging() {
    let mut db = setup();
    let records = (0..30)
        .map(|i| {
            let mut r = rec(&format!("project-{i}"), i + 1);
            let key = project_key("codex", format!("workspace-{i}").as_bytes()).unwrap();
            db.upsert_project_name(&key, &format!("project-{}", i % 5), 1)
                .unwrap();
            r.project_id = Some(key);
            r
        })
        .collect::<Vec<_>>();
    db.apply_scan(None, &cp("projects", 1), &records, 1, false)
        .unwrap();
    let s = snapshot(&db, &[]);
    assert_eq!(s.by_project.len(), 30);
    assert_eq!(
        s.by_project.iter().map(|p| p.total_tokens).sum::<u64>(),
        s.local.total_tokens
    );
}

#[test]
fn grouped_remote_dashboard_matches_independent_queries_for_each_range() {
    let mut db = setup();
    let mut records = Vec::new();
    for i in 0..24 {
        let mut r = rec(&format!("remote-{i}"), i as u64 * 3);
        r.owner_device_id = format!("remote-{}", i % 3);
        r.model_id = (i % 4 != 0).then(|| format!("model-{}", i % 4));
        r.project_id = (i % 3 == 0)
            .then(|| project_key("codex", format!("project-{}", i % 2).as_bytes()).unwrap());
        r.event_at_ms = (i % 5 != 0).then_some(1000 + i * 100);
        if i % 3 == 0 {
            r.estimated_cost_microusd = None;
            r.price_version = None;
        }
        if i % 4 == 0 {
            r.precision = Precision::Aggregate;
        }
        if i == 22 {
            r.scope = UsageScope::Unknown;
        }
        if i == 23 {
            r.is_deleted = true;
            r.usage = TokenBreakdown::default();
            r.estimated_cost_microusd = None;
        }
        records.push(r);
    }
    let changes: Vec<_> = records
        .into_iter()
        .enumerate()
        .map(|(index, record)| RemoteUsageChange {
            change_seq: index as u64 + 1,
            owner_device_id: record.owner_device_id.clone(),
            envelope: RevisionedRecord::from_store(record, 1).unwrap(),
        })
        .collect();
    db.apply_remote_changes(&changes, changes.len() as u64)
        .unwrap();

    for (start, end) in [
        (None, None),
        (Some(1600), Some(2600)),
        (Some(2000), None),
        (None, Some(2000)),
    ] {
        let result = db
            .dashboard_snapshot(DashboardQuery {
                range: "all",
                from_ms: start,
                to_ms: end,
                daily_ranges: &[],
                generated_at_ms: 10_000,
                time_zone: "UTC".into(),
                time_zone_valid: true,
                session_offset: 0,
            })
            .unwrap();
        macro_rules! assert_json_eq {
            ($actual:expr, $expected:expr) => {
                assert_eq!(
                    serde_json::to_value($actual).unwrap(),
                    serde_json::to_value($expected).unwrap()
                );
            };
        }
        assert_json_eq!(
            result.remote,
            db.remote_usage_totals(None, start, end).unwrap()
        );
        assert_json_eq!(
            result.remote_by_device,
            db.remote_usage_by_device(start, end).unwrap()
        );
        assert_json_eq!(
            result.remote_by_tool,
            db.remote_usage_breakdown("tool_id", start, end).unwrap()
        );
        assert_json_eq!(
            result.remote_by_model,
            db.remote_usage_breakdown("model_id", start, end).unwrap()
        );
        assert_json_eq!(
            result.remote_by_project,
            db.remote_usage_breakdown("project_id", start, end).unwrap()
        );
    }
}

#[test]
fn earliest_event_ignores_missing_times_across_local_and_remote_sources() {
    let mut db = setup();
    assert_eq!(
        db.earliest_dashboard_event_ms("dev-test-001").unwrap(),
        None
    );
    let mut local = rec("earliest-local", 10);
    local.event_at_ms = None;
    db.apply_scan(None, &cp("earliest", 1), &[local], 1, false)
        .unwrap();
    let mut remote = rec("earliest-remote", 5);
    remote.owner_device_id = "remote-a".into();
    remote.event_at_ms = Some(2_000);
    db.apply_remote_changes(
        &[RemoteUsageChange {
            change_seq: 1,
            owner_device_id: remote.owner_device_id.clone(),
            envelope: RevisionedRecord::from_store(remote, 1).unwrap(),
        }],
        1,
    )
    .unwrap();
    assert_eq!(
        db.earliest_dashboard_event_ms("dev-test-001").unwrap(),
        Some(2_000)
    );
    let mut local = rec("earliest-local", 10);
    local.event_at_ms = Some(1_000);
    db.apply_scan(
        Some(&cp("earliest", 1)),
        &cp("earliest", 2),
        &[local],
        2,
        false,
    )
    .unwrap();
    assert_eq!(
        db.earliest_dashboard_event_ms("dev-test-001").unwrap(),
        Some(1_000)
    );
}

#[test]
fn checkpoints_and_quota_only_dirty_observations_while_edits_and_deletions_dirty_usage() {
    let mut db = setup();
    let checkpoint = cp("source", 1);
    let record = rec("event", 10);
    db.apply_scan(None, &checkpoint, std::slice::from_ref(&record), 1, false)
        .unwrap();
    let first = db.dashboard_revisions().unwrap();
    let next = cp("source", 2);
    db.apply_scan(
        Some(&checkpoint),
        &next,
        std::slice::from_ref(&record),
        2,
        false,
    )
    .unwrap();
    let scanned = db.dashboard_revisions().unwrap();
    assert_eq!(first.0, scanned.0);
    assert!(scanned.1 > first.1);
    db.upsert_codex_quotas(
        &[CodexQuota {
            source_id: "local".into(),
            pool_id: "codex".into(),
            window_duration_minutes: 300,
            remaining_basis_points: Some(5000),
            reset_at_ms: None,
            observed_at_ms: 3,
        }],
        3,
    )
    .unwrap();
    let quota = db.dashboard_revisions().unwrap();
    assert_eq!(quota.0, first.0);
    assert!(quota.1 > scanned.1);
    assert_eq!(db.dashboard_observations(4).unwrap().codex_quota.len(), 1);
    db.upsert_session_name("session", "codex", "First", 4)
        .unwrap();
    let named = db.dashboard_revisions().unwrap().0;
    db.upsert_session_name("session", "codex", "First", 5)
        .unwrap();
    assert_eq!(db.dashboard_revisions().unwrap().0, named);
    db.upsert_session_name("session", "codex", "Renamed", 6)
        .unwrap();
    assert!(db.dashboard_revisions().unwrap().0 > named);
    let before_delete = db.dashboard_revisions().unwrap().0;
    db.reconcile_complete_source(Some(&next), &cp("source", 7), [], 7)
        .unwrap();
    assert!(db.dashboard_revisions().unwrap().0 > before_delete);
    assert_eq!(snapshot(&db, &[]).local.total_tokens, 0);
}
