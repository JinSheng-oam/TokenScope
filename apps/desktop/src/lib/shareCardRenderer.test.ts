// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { buildShareCardData, DEFAULT_SHARE_CONFIG } from './shareAnalytics';
import {
  renderShareCardToCanvas,
  SHARE_BENTO_WIDTH,
  SHARE_CARD_WIDTH,
  SHARE_COMPACT_WIDTH,
} from './shareCardRenderer';
import type { DashboardSnapshot } from './types';

function makeCanvasContextStub() {
  const noop = () => {};
  const grad = { addColorStop: noop };
  return {
    save: noop,
    restore: noop,
    scale: noop,
    fillRect: noop,
    beginPath: noop,
    closePath: noop,
    moveTo: noop,
    lineTo: noop,
    arc: noop,
    arcTo: noop,
    bezierCurveTo: noop,
    fill: noop,
    stroke: noop,
    clip: noop,
    setLineDash: noop,
    fillText: vi.fn(),
    measureText: (text: string) => ({ width: text.length * 7 }),
    createLinearGradient: () => grad,
    createRadialGradient: () => grad,
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    lineCap: 'butt',
    lineJoin: 'miter',
    font: '',
    textBaseline: 'alphabetic',
    textAlign: 'left',
  } as unknown as CanvasRenderingContext2D;
}

describe('shareCardRenderer', () => {
  const sampleSnapshot = {
    data_revision: 1,
    schema_version: 2,
    generated_at_ms: 0,
    range: '7d',
    range_start_ms: null,
    range_end_ms: null,
    time_zone: 'UTC',
    time_zone_valid: true,
    identity: { device_id: 'd1', display_name: 'Workstation', time_zone: 'UTC' },
    local: {
      total_tokens: 45_000_000,
      input_tokens: 10_000_000,
      cache_read_tokens: 30_000_000,
      cache_write_tokens: 1_000_000,
      output_tokens: 4_000_000,
      unclassified_tokens: 0,
      reasoning_tokens: 1_000_000,
      reasoning_known_records: 10,
      record_count: 50,
      estimated_cost_microusd: 12_340_000,
      estimated_cache_savings_microusd: 5_000_000,
      priced_records: 50,
      unpriced_records: 0,
      exact_records: 50,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
    },
    remote: {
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
    remote_by_device: [],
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
    by_tool: [{ key: 'codex', label: 'Codex', total_tokens: 45_000_000, record_count: 50, estimated_cost_microusd: 12_340_000, exact_records: 50, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
    by_model: [{ key: 'gpt-5.4', label: 'openai/gpt-5.4', total_tokens: 45_000_000, record_count: 50, estimated_cost_microusd: 12_340_000, exact_records: 50, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
    model_activity: [],
    by_project: [{ key: 'prj_ts', label: 'TokenScope', total_tokens: 45_000_000, record_count: 50, estimated_cost_microusd: 12_340_000, exact_records: 50, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
    session_usage: { sessions: [], total: 0, offset: 0, limit: 20 },
    daily: [
      { date: '2026-12-16', total_tokens: 15_000_000, input_tokens: 3_000_000, output_tokens: 2_000_000 },
      { date: '2026-12-17', total_tokens: 20_000_000, input_tokens: 4_000_000, output_tokens: 1_500_000 },
      { date: '2026-12-18', total_tokens: 10_000_000, input_tokens: 3_000_000, output_tokens: 500_000 },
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
  } as unknown as DashboardSnapshot;

  it('draws all enabled sections across themes without throwing and scales height dynamically', () => {
    const canvas = document.createElement('canvas');
    const ctxStub = makeCanvasContextStub();
    vi.spyOn(canvas, 'getContext').mockReturnValue(ctxStub);

    const fullData = buildShareCardData({
      snapshot: sampleSnapshot,
      deviceScope: 'all',
      range: '7d',
      todayIso: '2026-12-18',
      config: { ...DEFAULT_SHARE_CONFIG, trendMode: 'heatmap' },
    });
    const fullSize = renderShareCardToCanvas(canvas, fullData, 'obsidian', 2);
    expect(fullSize.width).toBe(SHARE_CARD_WIDTH);
    expect(fullSize.height).toBeGreaterThan(600);
    expect(canvas.width).toBe(SHARE_CARD_WIDTH * 2);
    expect(canvas.height).toBe(fullSize.height * 2);

    const minimalData = buildShareCardData({
      snapshot: sampleSnapshot,
      deviceScope: 'all',
      range: '7d',
      todayIso: '2026-12-18',
      config: {
        ...DEFAULT_SHARE_CONFIG,
        trendMode: 'curve',
        showModels: false,
        showTools: false,
        showProjects: false,
        showInsights: false,
      },
    });
    const compactSize = renderShareCardToCanvas(canvas, minimalData, 'alabaster', 2, 'poster');
    expect(compactSize.height).toBeLessThan(fullSize.height);

    const bentoSize = renderShareCardToCanvas(canvas, fullData, 'aurora', 2, 'bento');
    expect(bentoSize.width).toBe(SHARE_BENTO_WIDTH);
    expect(bentoSize.height).toBeLessThan(fullSize.height);

    const cardSize = renderShareCardToCanvas(canvas, fullData, 'sunset', 2, 'compact');
    expect(cardSize.width).toBe(SHARE_COMPACT_WIDTH);
    expect(cardSize.height).toBeLessThan(850);
    expect(cardSize.height).toBeLessThan(fullSize.height);
  });
});
