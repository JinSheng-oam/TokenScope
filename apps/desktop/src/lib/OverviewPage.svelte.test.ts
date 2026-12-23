// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import OverviewPage from './OverviewPage.svelte';
import { DEFAULT_DASHBOARD_CARDS, resetDashboardLayout, saveDashboardCardRows, saveDashboardLayout } from './dashboardLayout';
import { buildHeatmapCalendar, type HeatmapCalendar } from './heatmap';
import { resetHeatmapConfig } from './heatmapConfig';
import { DEFAULT_TREND_TOOLTIP_FIELDS, trendTooltipFields } from './trendTooltip';
import type { DashboardSnapshot, UsageBreakdown } from './types';

describe('overview card rows', () => {
  afterEach(() => {
    resetDashboardLayout();
    resetHeatmapConfig();
    trendTooltipFields.set([...DEFAULT_TREND_TOOLTIP_FIELDS]);
    localStorage.removeItem('tokenscope:trend-tooltip-fields:v1');
  });

  it('keeps the configured row space when the number of records changes', async () => {
    saveDashboardCardRows(8);
    saveDashboardLayout(DEFAULT_DASHBOARD_CARDS.map((card) => ({
      ...card,
      visible: card.id === 'models' || card.id === 'sessions',
      ...(card.id === 'models' ? { rows: 3 as const } : {}),
    })));
    const snapshot = {
      session_usage: { sessions: [] },
      by_tool: [],
      source_health: [],
    } as unknown as DashboardSnapshot;
    const { container, rerender } = render(OverviewPage, {
      props: {
        snapshot,
        local: undefined,
        exactRatio: '—',
        cacheHitRate: '0',
        inputShareRate: '0',
        outputShareRate: '0',
        cacheShareRate: '0',
        reasoningShareRate: '0',
        cacheTokens: 0,
        trendViewMode: 'curve',
        hoveredCurveIndex: null,
        hoveredHeatmapCell: null,
        chartValues: [],
        chartMax: 1,
        chartPoints: [],
        hoveredCurvePoint: null,
        heatmapCalendar: { rangeStartDate: '', rangeEndDate: '', weeks: [] } as unknown as HeatmapCalendar,
        topToolTotal: 1,
        onSwitchTrendView: vi.fn(),
        onNavigateTools: vi.fn(),
        onNavigateSessions: vi.fn(),
        isEditingLayout: true,
      },
    });

    const models = container.querySelector<HTMLElement>('[data-card-id="models"]')!;
    const sessions = container.querySelector<HTMLElement>('[data-card-id="sessions"]')!;
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('3');
    expect(sessions.style.getPropertyValue('--overview-card-rows')).toBe('8');
    expect(within(models).getByText('暂无模型消耗记录')).toBeTruthy();

    const seamHandle = within(models).getByRole('separator', { name: '调整模型用量分布与最近会话动态宽度' });
    expect(within(models).getByText('33%')).toBeTruthy();
    expect(within(sessions).getByText('67%')).toBeTruthy();
    // Moving seam right grows models and automatically shrinks adjacent sessions!
    await fireEvent.keyDown(seamHandle, { key: 'ArrowRight', shiftKey: true });
    expect(within(models).getByText('38%')).toBeTruthy();
    expect(within(sessions).getByText('62%')).toBeTruthy();
    // Double-click restores default ratio proportionally within the pair.
    await fireEvent.dblClick(seamHandle);
    expect(within(models).getByText('33%')).toBeTruthy();
    expect(within(sessions).getByText('67%')).toBeTruthy();
    // Larger right step pushes models into half-width bucket while sessions shrinks.
    await fireEvent.keyDown(seamHandle, { key: 'ArrowRight', shiftKey: true });
    await fireEvent.keyDown(seamHandle, { key: 'ArrowRight', shiftKey: true });
    await fireEvent.keyDown(seamHandle, { key: 'ArrowRight', shiftKey: true });
    expect(within(models).getByText('48%')).toBeTruthy();
    expect(within(sessions).getByText('52%')).toBeTruthy();
    expect(models.classList.contains('col-span-6')).toBe(true);

    const modelsRowsInput = within(models).getByRole('spinbutton', { name: '显示行数数值' }) as HTMLInputElement;
    await fireEvent.input(modelsRowsInput, { target: { value: '7' } });
    await fireEvent.change(modelsRowsInput);
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('7');
    const toolbar = container.querySelector<HTMLElement>('.layout-edit-banner')!;
    const globalRowsInput = within(toolbar).getByRole('spinbutton', { name: '数据卡片显示行数数值' }) as HTMLInputElement;
    await fireEvent.input(globalRowsInput, { target: { value: '12' } });
    await fireEvent.change(globalRowsInput);
    expect(sessions.style.getPropertyValue('--overview-card-rows')).toBe('12');
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('7');
    const model = { key: 'model', label: '模型', total_tokens: 100, estimated_cost_microusd: null } as UsageBreakdown;
    await rerender({ sortedModels: [model] });
    expect(models.querySelectorAll('.rank-item')).toHaveLength(1);
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('7');
    await rerender({ sortedModels: [] });
    expect(within(models).getByText('暂无模型消耗记录')).toBeTruthy();
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('7');

    const dragHandle = within(models).getByRole('button', { name: '模型用量分布' });
    const dataTransfer = { effectAllowed: '', dropEffect: '', setData: vi.fn(), setDragImage: vi.fn() };
    await fireEvent.dragStart(dragHandle, { dataTransfer });
    await fireEvent.dragOver(sessions, { dataTransfer });
    await fireEvent.drop(sessions, { dataTransfer });
    expect(Array.from(container.querySelectorAll<HTMLElement>('.overview-card-wrapper')).map((card) => card.dataset.cardId))
      .toEqual(['sessions', 'models']);
  });

  it('only exposes tooltip settings while editing, for both trend modes', async () => {
    saveDashboardLayout(DEFAULT_DASHBOARD_CARDS.map((card) => ({ ...card, visible: card.id === 'trend' })));
    const snapshot = {
      daily: [], session_usage: { sessions: [] }, by_tool: [], source_health: [],
    } as unknown as DashboardSnapshot;
    const onSwitchTrendView = vi.fn();
    const { container, rerender } = render(OverviewPage, {
      props: {
        snapshot, local: undefined, exactRatio: '—', cacheHitRate: '0', inputShareRate: '0',
        outputShareRate: '0', cacheShareRate: '0', reasoningShareRate: '0', cacheTokens: 0,
        trendViewMode: 'curve', hoveredCurveIndex: null, hoveredHeatmapCell: null,
        chartValues: [], chartMax: 1, chartPoints: [], hoveredCurvePoint: null,
        heatmapCalendar: buildHeatmapCalendar([], '2026-12-07'), topToolTotal: 1,
        onSwitchTrendView, onNavigateTools: vi.fn(), onNavigateSessions: vi.fn(),
      },
    });
    const trend = container.querySelector<HTMLElement>('[data-card-id="trend"]')!;
    expect(within(trend).queryByText('悬浮数据')).toBeNull();

    await rerender({ isEditingLayout: true });
    const settings = within(trend).getByRole('region', { name: '趋势图设置' });
    await fireEvent.click(within(settings).getByText('悬浮数据'));
    expect(within(settings).getByRole('group', { name: '选择图表悬浮数据' })).toBeTruthy();
    await fireEvent.click(within(settings).getByRole('checkbox', { name: '缓存读取' }));
    expect(onSwitchTrendView).not.toHaveBeenCalled();

    const rangeOptions = within(settings).getByRole('group', { name: '热力图日期范围' });
    await fireEvent.click(within(rangeOptions).getByRole('button', { name: '自定义' }));
    expect(onSwitchTrendView).toHaveBeenCalledWith('heatmap');
    const daysInput = within(settings).getByLabelText('热力图自定义天数') as HTMLInputElement;
    expect(daysInput).toBeTruthy();
    await fireEvent.input(daysInput, { target: { value: '45' } });
    await fireEvent.change(daysInput);
    expect(daysInput.value).toBe('45');

    await rerender({ trendViewMode: 'heatmap' });
    expect(within(trend).getByText('悬浮数据')).toBeTruthy();
    await rerender({ isEditingLayout: false });
    expect(within(trend).queryByText('悬浮数据')).toBeNull();
    await rerender({ isEditingLayout: true });
    await fireEvent.click(within(trend).getByText('悬浮数据'));
    expect((within(trend).getByRole('checkbox', { name: '缓存读取' }) as HTMLInputElement).checked).toBe(true);
  });

  it('shows truthful cache savings and export menu in overview header', async () => {
    saveDashboardLayout(DEFAULT_DASHBOARD_CARDS.map((card) => ({ ...card, visible: card.id === 'metrics' })));
    const snapshot = {
      daily: [],
      session_usage: { sessions: [] },
      by_tool: [],
      source_health: [],
    } as unknown as DashboardSnapshot;

    const { getByRole, getByText, rerender } = render(OverviewPage, {
      props: {
        snapshot,
        local: {
          total_tokens: 1000,
          input_tokens: 200,
          cache_read_tokens: 500,
          cache_write_tokens: 0,
          output_tokens: 300,
          unclassified_tokens: 0,
          reasoning_tokens: 0,
          reasoning_known_records: 0,
          record_count: 1,
          estimated_cost_microusd: 1_000_000,
          estimated_cache_savings_microusd: null,
          priced_records: 1,
          unpriced_records: 0,
          exact_records: 1,
          aggregate_records: 0,
          estimated_records: 0,
          unknown_precision_records: 0,
        },
        exactRatio: '100.0',
        cacheHitRate: '71.4',
        inputShareRate: '20.0',
        outputShareRate: '30.0',
        cacheShareRate: '50.0',
        reasoningShareRate: '0.0',
        cacheTokens: 500,
        trendViewMode: 'curve',
        hoveredCurveIndex: null,
        hoveredHeatmapCell: null,
        chartValues: [],
        chartMax: 1,
        chartPoints: [],
        hoveredCurvePoint: null,
        heatmapCalendar: buildHeatmapCalendar([], '2026-12-07'),
        topToolTotal: 1,
        onSwitchTrendView: vi.fn(),
        onNavigateTools: vi.fn(),
        onNavigateSessions: vi.fn(),
      },
    });

    expect(getByRole('button', { name: '导出' })).toBeTruthy();
    expect(getByText('缓存省 暂无费率')).toBeTruthy();

    await rerender({
      local: {
        total_tokens: 1000,
        input_tokens: 200,
        cache_read_tokens: 500,
        cache_write_tokens: 0,
        output_tokens: 300,
        unclassified_tokens: 0,
        reasoning_tokens: 0,
        reasoning_known_records: 0,
        record_count: 1,
        estimated_cost_microusd: 1_000_000,
        estimated_cache_savings_microusd: 1_250_000,
        priced_records: 1,
        unpriced_records: 0,
        exact_records: 1,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
      },
    });
    expect(getByText('$1.25')).toBeTruthy();
  });

  it('reverts layout edits back to pre-edit snapshot when clicking cancel edit', async () => {
    saveDashboardCardRows(5);
    saveDashboardLayout(DEFAULT_DASHBOARD_CARDS.map((card) => ({
      ...card,
      visible: card.id === 'models' || card.id === 'sessions',
    })));
    const snapshot = {
      daily: [],
      session_usage: { sessions: [] },
      by_tool: [],
      source_health: [],
    } as unknown as DashboardSnapshot;
    const onToggleEditLayout = vi.fn();
    const { container, rerender } = render(OverviewPage, {
      props: {
        snapshot,
        local: undefined,
        exactRatio: '—',
        cacheHitRate: '0',
        inputShareRate: '0',
        outputShareRate: '0',
        cacheShareRate: '0',
        reasoningShareRate: '0',
        cacheTokens: 0,
        trendViewMode: 'curve',
        hoveredCurveIndex: null,
        hoveredHeatmapCell: null,
        chartValues: [],
        chartMax: 1,
        chartPoints: [],
        hoveredCurvePoint: null,
        heatmapCalendar: buildHeatmapCalendar([], '2026-12-07'),
        topToolTotal: 1,
        onSwitchTrendView: vi.fn(),
        onNavigateTools: vi.fn(),
        onNavigateSessions: vi.fn(),
        isEditingLayout: false,
        onToggleEditLayout,
      },
    });

    await rerender({ isEditingLayout: true });
    const toolbar = container.querySelector<HTMLElement>('.layout-edit-banner')!;
    const globalRowsInput = within(toolbar).getByRole('spinbutton', { name: '数据卡片显示行数数值' }) as HTMLInputElement;
    await fireEvent.input(globalRowsInput, { target: { value: '12' } });
    await fireEvent.change(globalRowsInput);
    const sessions = container.querySelector<HTMLElement>('[data-card-id="sessions"]')!;
    expect(sessions.style.getPropertyValue('--overview-card-rows')).toBe('12');

    await fireEvent.click(within(toolbar).getByRole('button', { name: '取消修改' }));
    expect(onToggleEditLayout).toHaveBeenCalledTimes(1);
    expect(sessions.style.getPropertyValue('--overview-card-rows')).toBe('5');
  });

  it('merges same-name projects in the overview card and keeps unnamed workspaces separate', async () => {
    saveDashboardLayout(DEFAULT_DASHBOARD_CARDS.map((card) => ({ ...card, visible: card.id === 'projects' })));
    const workspace = (key: string, label: string, total_tokens: number): UsageBreakdown => ({
      key,
      label,
      total_tokens,
      record_count: 1,
      exact_records: 1,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
      untimed_records: 0,
      estimated_cost_microusd: null,
    });
    const snapshot = {
      session_usage: { sessions: [] },
      by_tool: [],
      source_health: [],
    } as unknown as DashboardSnapshot;
    const onNavigateProjects = vi.fn();
    const onInspectProject = vi.fn();
    const { container, rerender } = render(OverviewPage, {
      props: {
        snapshot,
        local: undefined,
        scopedProjects: [
          workspace('prj_aaaa', 'TokenScope', 200),
          workspace('prj_bbbb', 'tokenscope ', 100),
          workspace('prj_cccc', '项目名称未提供', 50),
          workspace('prj_dddd', '项目名称未提供', 40),
        ],
        exactRatio: '—',
        cacheHitRate: '0',
        inputShareRate: '0',
        outputShareRate: '0',
        reasoningShareRate: '0',
        cacheShareRate: '0',
        cacheTokens: 0,
        trendViewMode: 'curve',
        hoveredCurveIndex: null,
        hoveredHeatmapCell: null,
        chartValues: [],
        chartMax: 1,
        chartPoints: [],
        hoveredCurvePoint: null,
        heatmapCalendar: buildHeatmapCalendar([], '2026-12-07'),
        topToolTotal: 1,
        onSwitchTrendView: vi.fn(),
        onNavigateTools: vi.fn(),
        onNavigateSessions: vi.fn(),
        onNavigateProjects,
        onInspectProject,
      },
    });

    const projects = container.querySelector<HTMLElement>('[data-card-id="projects"]')!;
    const rows = projects.querySelectorAll('.rank-item');
    expect(rows).toHaveLength(3);
    expect(within(projects).getAllByText('TokenScope')).toHaveLength(1);
    expect(within(projects).getAllByText('项目名称未提供')).toHaveLength(2);
    expect(within(projects).getByText('300')).toBeTruthy();

    await fireEvent.click(within(projects).getByText('TokenScope'));
    expect(onNavigateProjects).toHaveBeenCalledTimes(1);
    expect(onInspectProject).not.toHaveBeenCalled();

    const unnamedRows = [...projects.querySelectorAll('.rank-item')].filter((row) =>
      row.textContent?.includes('项目名称未提供'));
    await fireEvent.click(unnamedRows[0]);
    expect(onInspectProject).toHaveBeenCalledWith('prj_cccc');
    expect(onNavigateProjects).toHaveBeenCalledTimes(1);

    await rerender({ scopedProjects: [workspace('prj_aaaa', 'TokenScope', 200)] });
    await fireEvent.click(within(projects).getByText('TokenScope'));
    expect(onInspectProject).toHaveBeenCalledWith('prj_aaaa');
    expect(onNavigateProjects).toHaveBeenCalledTimes(1);
  });
});
