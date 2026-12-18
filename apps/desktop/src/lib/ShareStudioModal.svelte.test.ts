// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import ShareStudioModal from './ShareStudioModal.svelte';
import type { DashboardSnapshot } from './types';

vi.mock('./api', () => ({
  isTauriRuntime: vi.fn(() => true),
  getDashboardSnapshot: vi.fn(),
  saveShareImage: vi.fn(async (filename: string) => ({
    path: `C:/Users/demo/Downloads/${filename}`,
    bytes: 1280,
  })),
}));

vi.mock('./shareCardRenderer', () => ({
  SHARE_CARD_WIDTH: 680,
  SHARE_CARD_SCALE: 2,
  renderShareCardToCanvas: vi.fn((canvas: HTMLCanvasElement) => {
    canvas.width = 1360;
    canvas.height = 1400;
    return { width: 680, height: 700 };
  }),
  exportCanvasPng: vi.fn(async () => ({
    dataUrl: 'data:image/png;base64,iVBORw0KGgo=',
    base64: 'iVBORw0KGgo=',
    blob: new Blob(['png'], { type: 'image/png' }),
  })),
}));

import { getDashboardSnapshot, saveShareImage } from './api';
import { renderShareCardToCanvas } from './shareCardRenderer';

const baseSnapshot = {
  data_revision: 1,
  schema_version: 2,
  generated_at_ms: Date.UTC(2026, 11, 18, 8, 0, 0),
  range: '7d',
  range_start_ms: null,
  range_end_ms: null,
  time_zone: 'Asia/Shanghai',
  time_zone_valid: true,
  identity: { device_id: 'd1', display_name: 'WorkPC', time_zone: 'Asia/Shanghai' },
  local: {
    total_tokens: 50_000_000,
    input_tokens: 10_000_000,
    cache_read_tokens: 34_000_000,
    cache_write_tokens: 1_000_000,
    output_tokens: 5_000_000,
    unclassified_tokens: 0,
    reasoning_tokens: 1_000_000,
    reasoning_known_records: 20,
    record_count: 60,
    estimated_cost_microusd: 15_000_000,
    estimated_cache_savings_microusd: 7_500_000,
    priced_records: 60,
    unpriced_records: 0,
    exact_records: 60,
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
  by_tool: [{ key: 'codex', label: 'Codex', total_tokens: 50_000_000, record_count: 60, estimated_cost_microusd: 15_000_000, exact_records: 60, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
  by_model: [{ key: 'gpt-5.4', label: 'openai/gpt-5.4', total_tokens: 50_000_000, record_count: 60, estimated_cost_microusd: 15_000_000, exact_records: 60, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
  model_activity: [],
  by_project: [{ key: 'prj_ts', label: 'TokenScope', total_tokens: 50_000_000, record_count: 60, estimated_cost_microusd: 15_000_000, exact_records: 60, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0 }],
  session_usage: { sessions: [], total: 0, offset: 0, limit: 20 },
  daily: [{ date: '2026-12-18', total_tokens: 50_000_000, input_tokens: 10_000_000, output_tokens: 5_000_000 }],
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

describe('ShareStudioModal.svelte', () => {
  beforeEach(() => {
    vi.mocked(getDashboardSnapshot).mockResolvedValue({
      ...baseSnapshot,
      range: '30d',
      local: { ...baseSnapshot.local, total_tokens: 180_000_000 },
    });
  });

  afterEach(() => {
    localStorage.clear();
    vi.clearAllMocks();
  });

  it('analyzes selected range data, updates theme/privacy, copies image and saves PNG', async () => {
    const clipboardWrite = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { write: clipboardWrite },
    });
    vi.stubGlobal(
      'ClipboardItem',
      class MockClipboardItem {
        constructor(public readonly items: Record<string, Blob>) {}
      },
    );

    const onClose = vi.fn();
    const { getByRole, getByText } = render(ShareStudioModal, {
      props: {
        snapshot: baseSnapshot,
        deviceScope: 'all',
        initialRange: '7d',
        todayIso: '2026-12-18',
        billingCycleDay: 1,
        onClose,
      },
    });

    await waitFor(() => expect(renderShareCardToCanvas).toHaveBeenCalled());

    await fireEvent.click(getByRole('button', { name: '近 30 天' }));
    await waitFor(() => expect(getDashboardSnapshot).toHaveBeenCalledWith('30d', 0, undefined, undefined, false));

    await fireEvent.click(getByRole('button', { name: '清透晨白' }));
    await waitFor(() =>
      expect(renderShareCardToCanvas).toHaveBeenLastCalledWith(
        expect.anything(),
        expect.objectContaining({
          totals: expect.objectContaining({ totalTokens: 180_000_000 }),
        }),
        'alabaster',
        2,
        'poster',
      ),
    );

    await fireEvent.click(getByRole('button', { name: '宽屏双栏' }));
    await waitFor(() =>
      expect(renderShareCardToCanvas).toHaveBeenLastCalledWith(
        expect.anything(),
        expect.anything(),
        'alabaster',
        2,
        'bento',
      ),
    );

    await fireEvent.click(getByRole('button', { name: '全览' }));
    expect(document.querySelector('.share-preview-scroll.fit-contain')).toBeTruthy();
    await fireEvent.click(getByRole('button', { name: '适宽' }));
    expect(document.querySelector('.share-preview-scroll.fit-contain')).toBeNull();

    await fireEvent.click(getByRole('button', { name: '复制图片' }));
    await waitFor(() => expect(clipboardWrite).toHaveBeenCalledTimes(1));
    expect(getByText(/已复制高清图片/)).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '保存 PNG' }));
    await waitFor(() =>
      expect(saveShareImage).toHaveBeenCalledWith(
        'tokenscope-share-30d-2026-12-18.png',
        'iVBORw0KGgo=',
      ),
    );
    expect(getByText(/已保存至 C:\/Users\/demo\/Downloads\/tokenscope-share-30d-2026-12-18\.png/)).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '关闭分享窗口' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
