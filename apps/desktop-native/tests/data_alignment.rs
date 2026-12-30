use chrono::NaiveDate;
use tokenscope_desktop_native::data::{
    clamp_heatmap_custom_days, heatmap_custom_window, DemoSource, OverviewSource, RangePreset,
    RangeSelection,
};
use tokenscope_desktop_native::format::{format_cost, format_number, DisplayCurrency};
use tokenscope_desktop_native::projection::{
    resolve_scoped_breakdown, resolve_scoped_totals, split_model_label, token_shares, DeviceScope,
    ModelSortBy,
};
use tokenscope_local_store::{RemoteUsageTotals, UsageBreakdown, UsageTotals};

fn totals(total_tokens: u64) -> UsageTotals {
    UsageTotals {
        total_tokens,
        input_tokens: total_tokens,
        record_count: if total_tokens == 0 { 0 } else { 1 },
        exact_records: if total_tokens == 0 { 0 } else { 1 },
        priced_records: if total_tokens == 0 { 0 } else { 1 },
        ..Default::default()
    }
}

#[test]
fn cache_rate_uses_only_input_cache_read_and_cache_write() {
    let totals = UsageTotals {
        total_tokens: 1_250,
        input_tokens: 100,
        cache_read_tokens: 800,
        cache_write_tokens: 100,
        output_tokens: 200,
        unclassified_tokens: 50,
        reasoning_tokens: 40,
        ..Default::default()
    };
    let shares = token_shares(&totals).unwrap();
    assert!((shares.cache_read_fraction.unwrap() - 0.8).abs() < f64::EPSILON);
    assert_eq!(totals.total_tokens, 1_250);
}

#[test]
fn all_scope_is_local_plus_remote_without_extra_buckets() {
    let fixed = NaiveDate::from_ymd_opt(2026, 6, 18).unwrap();
    let source = DemoSource::with_clock(fixed, 1_781_798_400_000);
    let mut snapshot = source
        .load(&RangeSelection::preset(RangePreset::All))
        .unwrap()
        .snapshot;
    snapshot.local = totals(1_000);
    snapshot.remote = RemoteUsageTotals {
        total_tokens: 500,
        ..Default::default()
    };
    snapshot.remote_by_device = vec![
        tokenscope_local_store::RemoteDeviceUsage {
            owner_device_id: "device-a".into(),
            total_tokens: 200,
            record_count: 1,
            estimated_cost_microusd: None,
            usage: RemoteUsageTotals {
                total_tokens: 200,
                record_count: 1,
                ..Default::default()
            },
        },
        tokenscope_local_store::RemoteDeviceUsage {
            owner_device_id: "device-b".into(),
            total_tokens: 300,
            record_count: 1,
            estimated_cost_microusd: None,
            usage: RemoteUsageTotals {
                total_tokens: 300,
                record_count: 1,
                ..Default::default()
            },
        },
    ];
    snapshot.unassigned = totals(9_999);
    snapshot.account_global = totals(8_888);

    assert_eq!(
        resolve_scoped_totals(&snapshot, &DeviceScope::All)
            .unwrap()
            .total_tokens,
        1_500
    );
    assert_eq!(
        resolve_scoped_totals(&snapshot, &DeviceScope::Remote("device-a".into()))
            .unwrap()
            .total_tokens,
        200
    );
}

#[test]
fn same_display_model_name_keeps_provider_rows_separate() {
    let local = vec![
        UsageBreakdown {
            key: "openai/gpt-6".into(),
            label: "openai/gpt-6".into(),
            total_tokens: 60,
            ..Default::default()
        },
        UsageBreakdown {
            key: "anthropic/gpt-6".into(),
            label: "anthropic/gpt-6".into(),
            total_tokens: 40,
            ..Default::default()
        },
    ];
    let mut rows = resolve_scoped_breakdown(&local, &[], &DeviceScope::All).unwrap();
    tokenscope_desktop_native::projection::sort_models(&mut rows, &ModelSortBy::Tokens);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].total_tokens, 60);
    assert_eq!(rows[1].total_tokens, 40);
    let first = split_model_label(&rows[0].label);
    let second = split_model_label(&rows[1].label);
    assert_eq!(first.name, "gpt-6");
    assert_eq!(second.name, "gpt-6");
    assert_eq!(first.provider.as_deref(), Some("openai"));
    assert_eq!(second.provider.as_deref(), Some("anthropic"));
}

#[test]
fn wide_totals_format_without_truncation_and_zero_cost_is_distinct_from_missing() {
    let value = 26_037_356_148_u64;
    assert_eq!(format_number(value), "26,037,356,148");
    assert!(format_number(value).contains("037"));
    assert_eq!(format_cost(Some(0), DisplayCurrency::USD), "$0.00");
    assert_eq!(format_cost(None, DisplayCurrency::USD), "暂无价格数据");

    let fixed = NaiveDate::from_ymd_opt(2026, 6, 18).unwrap();
    let source = DemoSource::with_clock(fixed, 1_781_798_400_000);
    let snapshot = source
        .load(&RangeSelection::preset(RangePreset::All))
        .unwrap()
        .snapshot;
    assert!(snapshot.daily.iter().any(|day| {
        day.priced_records > 0
            && day.unpriced_records == 0
            && day.estimated_cost_microusd == Some(0)
    }));
    assert!(snapshot.daily.iter().any(|day| {
        day.record_count > 0 && day.priced_records == 0 && day.estimated_cost_microusd.is_none()
    }));
}

#[test]
fn custom_is_capped_at_93_days_while_heatmap_accepts_365() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let start_94 = today - chrono::Duration::days(93);
    assert!(RangeSelection::custom(start_94, today).is_err());
    let start_93 = today - chrono::Duration::days(92);
    assert!(RangeSelection::custom(start_93, today).is_ok());

    assert_eq!(clamp_heatmap_custom_days(365), 365);
    let (heatmap_start, heatmap_end) = heatmap_custom_window(today, 365);
    assert_eq!((heatmap_end - heatmap_start).num_days() + 1, 365);

    let source = DemoSource::with_clock(today, 1_798_732_800_000);
    let bundle = source
        .load(&RangeSelection::custom(start_93, today).unwrap())
        .unwrap();
    assert_eq!(bundle.snapshot.range, "custom");
    assert_eq!(bundle.heatmap_snapshot.range, "all");
}
