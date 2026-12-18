import { describe, expect, it } from 'vitest';
import {
  buildFunComparison,
  buildShareCardData,
  computeActivityStats,
  DEFAULT_SHARE_CONFIG,
  suggestShareTitle,
} from './shareAnalytics';
import type { DashboardSnapshot } from './types';

function makeSnapshot(overrides: Partial<DashboardSnapshot> = {}): DashboardSnapshot {
  return {
    data_revision: 1,
    schema_version: 2,
    generated_at_ms: Date.UTC(2026, 11, 18, 8, 0, 0),
    range: '7d',
    range_start_ms: null,
    range_end_ms: null,
    time_zone: 'Asia/Shanghai',
    time_zone_valid: true,
    identity: {
      device_id: 'dev-local-123',
      display_name: '公司主力机',
      time_zone: 'Asia/Shanghai',
    },
    local: {
      total_tokens: 120_000_000,
      input_tokens: 20_000_000,
      cache_read_tokens: 85_000_000,
      cache_write_tokens: 5_000_000,
      output_tokens: 10_000_000,
      unclassified_tokens: 0,
      reasoning_tokens: 2_500_000,
      reasoning_known_records: 50,
      record_count: 100,
      estimated_cost_microusd: 42_500_000,
      estimated_cache_savings_microusd: 18_200_000,
      priced_records: 95,
      unpriced_records: 5,
      exact_records: 98,
      aggregate_records: 2,
      estimated_records: 0,
      unknown_precision_records: 0,
    },
    remote: {
      total_tokens: 30_000_000,
      input_tokens: 5_000_000,
      cache_read_tokens: 20_000_000,
      cache_write_tokens: 1_000_000,
      output_tokens: 4_000_000,
      unclassified_tokens: 0,
      reasoning_tokens: 500_000,
      reasoning_known_records: 10,
      record_count: 25,
      estimated_cost_microusd: 10_000_000,
      estimated_cache_savings_microusd: 4_000_000,
      priced_records: 25,
      unpriced_records: 0,
      exact_records: 25,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
    },
    remote_by_device: [
      {
        owner_device_id: 'dev-remote-456',
        total_tokens: 30_000_000,
        record_count: 25,
        estimated_cost_microusd: 10_000_000,
        usage: {
          total_tokens: 30_000_000,
          input_tokens: 5_000_000,
          cache_read_tokens: 20_000_000,
          cache_write_tokens: 1_000_000,
          output_tokens: 4_000_000,
          unclassified_tokens: 0,
          reasoning_tokens: 500_000,
          reasoning_known_records: 10,
          record_count: 25,
          estimated_cost_microusd: 10_000_000,
          estimated_cache_savings_microusd: 4_000_000,
          priced_records: 25,
          unpriced_records: 0,
          exact_records: 25,
          aggregate_records: 0,
          estimated_records: 0,
          unknown_precision_records: 0,
        },
      },
    ],
    remote_by_tool: [],
    remote_by_model: [],
    remote_by_project: [],
    unassigned: {
      total_tokens: 0,
      input_tokens: 0,
      cache_read_tokens: 0,
      cache_write_tokens: 0,
      output_tokens: 0,
      unclassified_tokens: 0,
      reasoning_tokens: 0,
      reasoning_known_records: 0,
      record_count: 0,
      estimated_cost_microusd: null,
      priced_records: 0,
      unpriced_records: 0,
      exact_records: 0,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
    },
    account_global: {
      total_tokens: 0,
      input_tokens: 0,
      cache_read_tokens: 0,
      cache_write_tokens: 0,
      output_tokens: 0,
      unclassified_tokens: 0,
      reasoning_tokens: 0,
      reasoning_known_records: 0,
      record_count: 0,
      estimated_cost_microusd: null,
      priced_records: 0,
      unpriced_records: 0,
      exact_records: 0,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
    },
    by_tool: [
      {
        key: 'codex',
        label: 'Codex',
        total_tokens: 80_000_000,
        record_count: 60,
        estimated_cost_microusd: 25_000_000,
        exact_records: 60,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
      {
        key: 'claude',
        label: 'Claude',
        total_tokens: 40_000_000,
        record_count: 40,
        estimated_cost_microusd: 17_500_000,
        exact_records: 38,
        aggregate_records: 2,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
    ],
    by_model: [
      {
        key: 'anthropic/claude-opus-4-6',
        label: 'anthropic/claude-opus-4-6',
        total_tokens: 90_000_000,
        record_count: 70,
        estimated_cost_microusd: 35_000_000,
        exact_records: 70,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
    ],
    model_activity: [],
    by_project: [
      {
        key: 'prj_1',
        label: 'TokenScope',
        total_tokens: 50_000_000,
        record_count: 40,
        estimated_cost_microusd: 20_000_000,
        exact_records: 40,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
        tool_ids: ['codex'],
      },
      {
        key: 'prj_2',
        label: 'TokenScope',
        total_tokens: 20_000_000,
        record_count: 15,
        estimated_cost_microusd: 5_000_000,
        exact_records: 15,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
        tool_ids: ['claude'],
      },
      {
        key: 'no-project',
        label: '未关联项目',
        total_tokens: 10_000_000,
        record_count: 5,
        estimated_cost_microusd: null,
        exact_records: 5,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
    ],
    session_usage: { sessions: [], total: 0, offset: 0, limit: 20 },
    daily: [
      { date: '2026-12-14', total_tokens: 10_000_000, input_tokens: 2_000_000, output_tokens: 1_000_000 },
      { date: '2026-12-15', total_tokens: 45_000_000, input_tokens: 8_000_000, output_tokens: 4_000_000 },
      { date: '2026-12-16', total_tokens: 0, input_tokens: 0, output_tokens: 0 },
      { date: '2026-12-17', total_tokens: 35_000_000, input_tokens: 5_000_000, output_tokens: 3_000_000 },
      { date: '2026-12-18', total_tokens: 30_000_000, input_tokens: 5_000_000, output_tokens: 2_000_000 },
    ],
    remote_daily: [],
    source_health: [],
    antigravity_quota: [],
    codex_quota: [],
    antigravity_activity: { known_turns: 0, unknown_turns: 0, conversations: 0, by_model: [] },
    sync_status: {
      pending: 0,
      deferred: 0,
      blocked: 0,
      oldest_pending_at_ms: null,
      next_attempt_at_ms: null,
      last_attempt_ms: null,
      last_success_ms: null,
      last_pull_seq: 0,
      last_pull_ms: null,
      last_status: 'idle',
      last_error: null,
    },
    ...overrides,
  };
}

describe('shareAnalytics', () => {
  it('computes activity streaks, peak day, and active average cleanly', () => {
    const stats = computeActivityStats(
      [
        { date: '2026-12-14', total_tokens: 10_000_000, input_tokens: 0, output_tokens: 0 },
        { date: '2026-12-15', total_tokens: 45_000_000, input_tokens: 0, output_tokens: 0 },
        { date: '2026-12-16', total_tokens: 0, input_tokens: 0, output_tokens: 0 },
        { date: '2026-12-17', total_tokens: 35_000_000, input_tokens: 0, output_tokens: 0 },
        { date: '2026-12-18', total_tokens: 30_000_000, input_tokens: 0, output_tokens: 0 },
      ],
      '2026-12-18',
    );

    expect(stats.activeDays).toBe(4);
    expect(stats.longestStreak).toBe(2);
    expect(stats.currentStreak).toBe(2);
    expect(stats.avgDailyTokens).toBe(30_000_000);
    expect(stats.peakDayDate).toBe('2026-12-15');
    expect(stats.peakDayTokens).toBe(45_000_000);
  });

  it('merges same-named projects, aggregates multi-device totals, and hides sensitive info in privacy mode', () => {
    const snapshot = makeSnapshot();
    const unmasked = buildShareCardData({
      snapshot,
      deviceScope: 'all',
      remoteDevices: [
        {
          device_id: 'dev-remote-456',
          display_name: '家庭工作站',
          os_name: 'windows',
          app_version: '0.5.0',
          time_zone: 'Asia/Shanghai',
          created_at_ms: 0,
          last_seen_ms: 0,
          revoked_at_ms: null,
        },
      ],
      range: '7d',
      todayIso: '2026-12-18',
      config: { ...DEFAULT_SHARE_CONFIG, privacyMask: false, showCost: true },
    });

    expect(unmasked.totals.totalTokens).toBe(150_000_000);
    expect(unmasked.personaTitle).toBe('上下文缓存大师');
    expect(unmasked.totals.costDisplay).toBe('$52.50');
    expect(unmasked.projects).toHaveLength(1);
    expect(unmasked.projects[0].label).toBe('TokenScope');
    expect(unmasked.projects[0].totalTokens).toBe(70_000_000);
    expect(unmasked.devices.map((d) => d.label)).toEqual(['公司主力机 (本机)', '家庭工作站']);

    const masked = buildShareCardData({
      snapshot,
      deviceScope: 'all',
      remoteDevices: [
        {
          device_id: 'dev-remote-456',
          display_name: '家庭工作站',
          os_name: 'windows',
          app_version: '0.5.0',
          time_zone: 'Asia/Shanghai',
          created_at_ms: 0,
          last_seen_ms: 0,
          revoked_at_ms: null,
        },
      ],
      range: '7d',
      todayIso: '2026-12-18',
      config: { ...DEFAULT_SHARE_CONFIG, privacyMask: true, showCost: false },
    });

    expect(masked.totals.costDisplay).toBeNull();
    expect(masked.totals.cacheSavingsDisplay).toBeNull();
    expect(masked.projects[0].label).toMatch(/^项目 #[0-9A-F]{4}$/);
    expect(masked.devices[0].label).toBe('本机设备');
    expect(masked.devices[1].label).toMatch(/^设备 #[0-9A-F]{4}$/);
    expect(masked.models[0].costDisplay).toBeNull();
  });

  it('produces readable fun equivalents and suggested titles', () => {
    expect(buildFunComparison(0)).toBeNull();
    const fun = buildFunComparison(120_000_000);
    expect(fun?.codeLinesLabel).toContain('万行代码');
    expect(fun?.booksLabel).toContain('本书');
    expect(suggestShareTitle('billingCycle')).toBe('本账单周期 AI 战报');
  });
});
