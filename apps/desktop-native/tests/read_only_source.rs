use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tokenscope_core_domain::{
    stable_record_id, CanonicalRecord, Precision, TokenBreakdown, UsageScope,
};
use tokenscope_desktop_native::data::{
    OverviewSource, RangePreset, RangeSelection, ReadOnlySource,
};
use tokenscope_local_store::{LocalIdentity, LocalStore, SourceCheckpoint};

fn temp_db(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "tokenscope-native-{label}-{}-{nanos}.sqlite",
        std::process::id()
    ))
}

fn seed_database(path: &Path) {
    let mut store = LocalStore::open(path).unwrap();
    store
        .init_identity(&LocalIdentity {
            device_id: "dev-readonly-test".into(),
            display_name: "测试设备".into(),
            time_zone: "UTC".into(),
        })
        .unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let record = CanonicalRecord {
        record_id: stable_record_id("codex", b"readonly-source", b"record-1").unwrap(),
        owner_device_id: "dev-readonly-test".into(),
        tool_id: "codex".into(),
        scope: UsageScope::DeviceLocal,
        precision: Precision::Exact,
        account_id: None,
        model_id: Some("openai/gpt-6".into()),
        project_id: None,
        session_id: None,
        event_at_ms: Some(now),
        usage: TokenBreakdown {
            input_uncached_tokens: 42,
            output_tokens: 8,
            reasoning_tokens: Some(3),
            ..Default::default()
        },
        estimated_cost_microusd: Some(125),
        price_version: Some("synthetic-v1".into()),
        is_deleted: false,
    };
    let checkpoint = SourceCheckpoint {
        tool_id: "codex".into(),
        source_key: "readonly-test-source".into(),
        source_fingerprint: "file:synthetic".into(),
        read_offset: 100,
        parser_version: 1,
        last_scan_ms: now,
        last_complete_scan_ms: Some(now),
        last_status: "complete".into(),
    };
    store
        .apply_scan(None, &checkpoint, &[record], now, false)
        .unwrap();
}

#[test]
fn temporary_database_is_read_without_modifying_the_file() {
    let path = temp_db("readonly");
    let _ = std::fs::remove_file(&path);
    seed_database(&path);
    let before = std::fs::read(&path).unwrap();

    let source = ReadOnlySource::new(&path);
    let bundle = source
        .load(&RangeSelection::preset(RangePreset::All))
        .unwrap();
    assert_eq!(bundle.snapshot.local.total_tokens, 50);
    assert_eq!(bundle.snapshot.local.record_count, 1);
    assert_eq!(bundle.snapshot.local.estimated_cost_microusd, Some(125));
    assert!(bundle.supplemental.session_activity.is_empty());
    assert!(bundle.supplemental.budget_status.is_none());
    assert!(bundle.supplemental.subscription_plans.is_empty());

    let after = std::fs::read(&path).unwrap();
    assert_eq!(before, after);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn corrupted_database_fails_without_repair_or_modification() {
    let path = temp_db("corrupt");
    let _ = std::fs::remove_file(&path);
    let original = b"this is not a sqlite database".to_vec();
    std::fs::write(&path, &original).unwrap();

    let source = ReadOnlySource::new(&path);
    assert!(source
        .load(&RangeSelection::preset(RangePreset::All))
        .is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn unsupported_schema_fails_without_migration() {
    let path = temp_db("schema");
    let _ = std::fs::remove_file(&path);
    seed_database(&path);
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch("PRAGMA user_version=999;")
            .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let source = ReadOnlySource::new(&path);
    let error = source
        .load(&RangeSelection::preset(RangePreset::All))
        .unwrap_err();
    assert!(error.contains("只读") || error.contains("schema") || error.contains("Schema"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let _ = std::fs::remove_file(&path);
}
