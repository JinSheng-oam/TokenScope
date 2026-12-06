// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import OverviewPage from './OverviewPage.svelte';
import { DEFAULT_DASHBOARD_CARDS, resetDashboardLayout, saveDashboardCardRows, saveDashboardLayout } from './dashboardLayout';
import type { HeatmapCalendar } from './heatmap';
import type { DashboardSnapshot, UsageBreakdown } from './types';

describe('overview card rows', () => {
  afterEach(() => {
    resetDashboardLayout();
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

    await fireEvent.click(within(models).getByRole('button', { name: '5行' }));
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('5');
    const toolbar = container.querySelector<HTMLElement>('.layout-edit-banner')!;
    await fireEvent.click(within(toolbar).getByRole('button', { name: '10 行' }));
    expect(sessions.style.getPropertyValue('--overview-card-rows')).toBe('10');
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('5');
    const model = { key: 'model', label: '模型', total_tokens: 100, estimated_cost_microusd: null } as UsageBreakdown;
    await rerender({ sortedModels: [model] });
    expect(models.querySelectorAll('.rank-item')).toHaveLength(1);
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('5');
    await rerender({ sortedModels: [] });
    expect(within(models).getByText('暂无模型消耗记录')).toBeTruthy();
    expect(models.style.getPropertyValue('--overview-card-rows')).toBe('5');
  });
});
