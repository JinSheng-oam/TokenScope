// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor, within } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { createModelActivityCache } from './modelActivityCache';
import ModelsPage from './ModelsPage.svelte';
import type { DashboardSnapshot, UsageBreakdown } from './types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

describe('model search and preferences', () => {
  afterEach(() => localStorage.clear());

  it('keeps existing activity while refreshing the same range and clears it for a different range', async () => {
    let first!: (value: unknown) => void;
    let refresh!: (value: unknown) => void;
    let nextRange!: (value: unknown) => void;
    vi.mocked(invoke)
      .mockReturnValueOnce(new Promise((done) => { first = done; }))
      .mockReturnValueOnce(new Promise((done) => { refresh = done; }))
      .mockReturnValueOnce(new Promise((done) => { nextRange = done; }));
    const snapshot = { range_start_ms: null, range_end_ms: null, data_revision: 1 } as DashboardSnapshot;
    const view = render(ModelsPage, {
      props: { snapshot, deviceScope: 'local', sortedModels: [], topModelTotal: 0, modelSortBy: 'tokens' },
    });
    expect(view.getByRole('status', { name: '正在加载模型活动' })).toBeTruthy();
    first([{ tool_id: 'codex', model_id: 'first-model', response_count: 7, time_scope: 'selected_range' }]);
    await view.findByText('first-model');

    await view.rerender({ snapshot: { ...snapshot, data_revision: 2 } });
    expect(view.getByText('first-model')).toBeTruthy();
    expect(view.getByText('first-model').closest('[aria-busy]')?.getAttribute('aria-busy')).toBe('true');

    await view.rerender({ snapshot: { ...snapshot, range_start_ms: 1000, data_revision: 2 } });
    expect(view.queryByText('first-model')).toBeNull();
    expect(view.getByRole('status', { name: '正在加载模型活动' })).toBeTruthy();
    nextRange([{ tool_id: 'codex', model_id: 'new-model', response_count: 3, time_scope: 'selected_range' }]);
    await view.findByText('new-model');
    refresh([{ tool_id: 'codex', model_id: 'stale-model', response_count: 2, time_scope: 'selected_range' }]);
    await waitFor(() => expect(view.queryByText('stale-model')).toBeNull());
    expect(view.getByText('new-model')).toBeTruthy();
  });

  it('searches both model lists without changing the model’s actual rank', async () => {
    vi.mocked(invoke).mockResolvedValue([
      { tool_id: 'codex', model_id: 'gemini-pro', response_count: 7, time_scope: 'selected_range' },
      { tool_id: 'codex', model_id: 'other', response_count: 4, time_scope: 'selected_range' },
    ]);
    const models = ['a', 'b', 'c', 'd', 'gemini-pro'].map((label, index) => ({
      key: label, label, total_tokens: 500 - index * 100, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
    })) as UsageBreakdown[];
    const snapshot = { range_start_ms: null, range_end_ms: null, data_revision: 1 } as DashboardSnapshot;
    const { getByRole, getAllByText, getByText, queryByText } = render(ModelsPage, {
      props: { snapshot, deviceScope: 'local', sortedModels: models, topModelTotal: 500, modelSortBy: 'tokens' },
    });
    await waitFor(() => expect(getByText('other')).toBeTruthy());
    expect(queryByText('gemini-pro')).toBeTruthy(); // Activity can include models beyond the first ranking page.
    await fireEvent.input(getByRole('searchbox', { name: '搜索模型' }), { target: { value: 'GEMINI' } });
    expect(getAllByText('gemini-pro')).toHaveLength(2);
    expect(queryByText('other')).toBeNull();
    const rank = getAllByText('gemini-pro')[0].closest('.rank-item') as HTMLElement;
    expect(within(rank).getByText('05')).toBeTruthy();
    await fireEvent.input(getByRole('searchbox', { name: '搜索模型' }), { target: { value: '不存在' } });
    expect(getByText('没有匹配的模型')).toBeTruthy();
    expect(getByText('没有匹配的模型调用记录。')).toBeTruthy();
  });

  it('remembers each list page size after remounting', async () => {
    vi.mocked(invoke).mockResolvedValue([{ tool_id: 'codex', model_id: 'a', response_count: 1, time_scope: 'selected_range' }]);
    const model = { key: 'a', label: 'a', total_tokens: 1, record_count: 1, exact_records: 1, aggregate_records: 0, estimated_records: 0, unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null } as UsageBreakdown;
    const props = { snapshot: { range_start_ms: null, range_end_ms: null, data_revision: 1 } as DashboardSnapshot, deviceScope: 'local', sortedModels: [model], topModelTotal: 1, modelSortBy: 'tokens' as const };
    const first = render(ModelsPage, { props });
    await fireEvent.click(first.getByRole('combobox', { name: '设置模型消耗总榜每页数量' }));
    await fireEvent.click(first.getByRole('option', { name: '15 条 / 页' }));
    const activitySize = await first.findByRole('combobox', { name: '设置模型调用量每页数量' });
    await fireEvent.click(activitySize);
    await fireEvent.click(first.getByRole('option', { name: '8 条 / 页' }));
    first.unmount();
    const second = render(ModelsPage, { props });
    expect(second.getByRole('combobox', { name: '设置模型消耗总榜每页数量' }).textContent).toContain('15 条 / 页');
    expect((await second.findByRole('combobox', { name: '设置模型调用量每页数量' })).textContent).toContain('8 条 / 页');
  });

  it('reuses cached activity across remounts without reloading or flashing a skeleton', async () => {
    vi.mocked(invoke).mockClear();
    vi.mocked(invoke).mockResolvedValueOnce([
      { tool_id: 'codex', model_id: 'cached-model', response_count: 12, time_scope: 'selected_range' },
    ]);
    const activityCache = createModelActivityCache({ persist: false });
    const props = {
      snapshot: { range_start_ms: null, range_end_ms: null, data_revision: 5 } as DashboardSnapshot,
      deviceScope: 'local',
      sortedModels: [],
      topModelTotal: 0,
      modelSortBy: 'tokens' as const,
      activityCache,
    };

    const first = render(ModelsPage, { props });
    await first.findByText('cached-model');
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(1);
    first.unmount();

    const second = render(ModelsPage, { props });
    expect(second.getByText('cached-model')).toBeTruthy();
    expect(second.queryByRole('status', { name: '正在加载模型活动' })).toBeNull();
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(1);
  });

  it('copies raw model id with inline confirmation feedback', async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const model = {
      key: 'provider-a/gpt-6.1',
      label: 'provider-a/gpt-6.1',
      total_tokens: 420,
      record_count: 1,
      exact_records: 1,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
      untimed_records: 0,
      estimated_cost_microusd: null,
    } as UsageBreakdown;
    const { getByRole } = render(ModelsPage, {
      props: {
        snapshot: { range_start_ms: null, range_end_ms: null, data_revision: 1 } as DashboardSnapshot,
        deviceScope: 'local',
        sortedModels: [model],
        topModelTotal: 420,
        modelSortBy: 'tokens',
      },
    });
    const copyBtn = getByRole('button', { name: '复制模型 ID provider-a/gpt-6.1' });
    await fireEvent.click(copyBtn);
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('provider-a/gpt-6.1'));
    expect(copyBtn.classList.contains('copied')).toBe(true);
  });

  it('restores persisted activity immediately while verifying once per session', async () => {
    vi.mocked(invoke).mockClear();
    const writer = createModelActivityCache({ persist: true });
    writer.set('null|null', 7, [
      { tool_id: 'codex', model_id: 'persisted-model', response_count: 9, time_scope: 'selected_range' },
    ]);

    let resolveVerify!: (value: unknown) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise((done) => { resolveVerify = done; }));

    const restoredCache = createModelActivityCache({ persist: true });
    const view = render(ModelsPage, {
      props: {
        snapshot: { range_start_ms: null, range_end_ms: null, data_revision: 7 } as DashboardSnapshot,
        deviceScope: 'local',
        sortedModels: [],
        topModelTotal: 0,
        modelSortBy: 'tokens' as const,
        activityCache: restoredCache,
      },
    });

    expect(view.getByText('persisted-model')).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在加载模型活动' })).toBeNull();
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(1);

    resolveVerify([
      { tool_id: 'codex', model_id: 'persisted-model', response_count: 10, time_scope: 'selected_range' },
    ]);
    await view.findByText('10');
    view.unmount();

    const remounted = render(ModelsPage, {
      props: {
        snapshot: { range_start_ms: null, range_end_ms: null, data_revision: 7 } as DashboardSnapshot,
        deviceScope: 'local',
        sortedModels: [],
        topModelTotal: 0,
        modelSortBy: 'tokens' as const,
        activityCache: restoredCache,
      },
    });
    expect(remounted.getByText('persisted-model')).toBeTruthy();
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(1);
  });
});
