// @vitest-environment happy-dom
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import QuotaMonitorCard from './QuotaMonitorCard.svelte';
import type { CodexQuota, DashboardSnapshot } from '../types';

describe('QuotaMonitorCard.svelte', () => {
  let resizeCallback: ResizeObserverCallback;

  beforeAll(() => {
    vi.stubGlobal('ResizeObserver', class {
      constructor(callback: ResizeObserverCallback) { resizeCallback = callback; }
      observe() {}
      unobserve() {}
      disconnect() {}
    });
  });

  afterAll(() => {
    vi.unstubAllGlobals();
  });

  it('renders merged Codex & Antigravity quotas with status pills and action buttons', async () => {
    const now = Date.now();
    const onRefreshCodexQuota = vi.fn();
    const onNavigateQuota = vi.fn();

    const activeCodexQuotas: CodexQuota[] = [
      {
        source_id: 'codex-1',
        pool_id: 'default',
        window_duration_minutes: 300,
        remaining_basis_points: 1500, // 15.0% -> warning
        reset_at_ms: now + 3_600_000,
        observed_at_ms: now - 60_000,
      },
    ];

    const activeAntigravityQuotas: DashboardSnapshot['antigravity_quota'] = [
      {
        source_id: 'ag-1',
        pool_id: 'claude_gpt',
        window_id: 'five_hour',
        remaining_basis_points: 8800, // 88.0% -> healthy
        reset_at_ms: now + 7_200_000,
        observed_at_ms: now - 60_000,
      },
    ];

    const { getByText, getByRole } = render(QuotaMonitorCard, {
      props: {
        activeCodexQuotas,
        activeAntigravityQuotas,
        onRefreshCodexQuota,
        onNavigateQuota,
      },
    });

    expect(getByText('1 即将用尽')).toBeTruthy();
    expect(getByText('15.0%')).toBeTruthy();
    expect(getByText('88.0%')).toBeTruthy();
    expect(getByText('Claude / GPT')).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '刷新本机 Codex 额度' }));
    expect(onRefreshCodexQuota).toHaveBeenCalledTimes(1);

    await fireEvent.click(getByRole('button', { name: '查看明细 →' }));
    expect(onNavigateQuota).toHaveBeenCalledTimes(1);
  });

  it('fills the configured number of rows as the quota grid changes width', async () => {
    const now = Date.now();
    const activeCodexQuotas: CodexQuota[] = Array.from({ length: 10 }, (_, index) => ({
      source_id: `codex-${index}`,
      pool_id: 'default',
      window_duration_minutes: 300,
      remaining_basis_points: 5000,
      reset_at_ms: null,
      observed_at_ms: now,
    }));
    const { container, rerender } = render(QuotaMonitorCard, {
      props: { cardRows: 3, activeCodexQuotas },
    });
    const grid = container.querySelector<HTMLElement>('.quota-widget-grid')!;
    const card = container.querySelector<HTMLElement>('.quota-monitor-card')!;
    const setWidth = async (width: number) => {
      resizeCallback([{ target: grid, contentRect: { width } } as unknown as ResizeObserverEntry], {} as ResizeObserver);
      await tick();
    };

    expect(grid.querySelectorAll('.quota-widget-card')).toHaveLength(3);
    await setWidth(520);
    expect(grid.querySelectorAll('.quota-widget-card')).toHaveLength(6);
    await setWidth(860);
    expect(grid.querySelectorAll('.quota-widget-card')).toHaveLength(9);
    await setWidth(519.5);
    expect(grid.querySelectorAll('.quota-widget-card')).toHaveLength(3);
    await rerender({ activeCodexQuotas: [] });
    expect(grid.textContent).toContain('暂无 Codex 或 Antigravity 在线额度数据');
    expect(card.style.getPropertyValue('--overview-card-rows')).toBe('3');
  });
});
