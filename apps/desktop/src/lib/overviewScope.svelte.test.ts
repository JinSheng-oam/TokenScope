// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { render, within } from '@testing-library/svelte';
import OverviewSupportCard from './OverviewSupportCard.svelte';
import ActivitySummaryCard from './cards/ActivitySummaryCard.svelte';
import type { DashboardSnapshot, SessionUsage } from './types';

describe('overview device scope', () => {
  it('does not present a local session as belonging to a selected remote device', async () => {
    const snapshot = { source_health: [] } as unknown as DashboardSnapshot;
    const session = {
      session_id: 'session-local', tool_id: 'codex', display_name: '本机测试会话',
      models: [], total_tokens: 100, last_event_at_ms: null, activity_observed_at_ms: null,
    } as unknown as SessionUsage;
    const { queryByText, getByText, rerender } = render(OverviewSupportCard, {
      props: { cardId: 'sessions', snapshot, local: undefined, deviceScope: 'remote-device', visibleRecentSessions: [session] },
    });

    expect(getByText('远端会话明细和实时状态暂未同步')).toBeTruthy();
    expect(queryByText('本机测试会话')).toBeNull();
    await rerender({ deviceScope: 'all' });
    expect(getByText('本机测试会话')).toBeTruthy();
    expect(getByText('本机最近会话')).toBeTruthy();
  });

  it('uses the selected daily totals but only local totals for local session averages', async () => {
    const snapshot = {
      local: { total_tokens: 2000 },
      session_usage: { total: 2 },
    } as DashboardSnapshot;
    const daily = [{ date: '2026-12-07', total_tokens: 9000, input_tokens: 8000, output_tokens: 1000 }];
    const { container, rerender } = render(ActivitySummaryCard, {
      props: { snapshot, daily, deviceScope: 'all' },
    });
    const items = container.querySelectorAll('.mini-kpi-item');
    expect(within(items[0] as HTMLElement).getByText('9.0K')).toBeTruthy();
    expect(within(items[3] as HTMLElement).getByText('1.0K')).toBeTruthy();

    await rerender({ deviceScope: 'remote-device' });
    expect(within(items[2] as HTMLElement).getByText('—')).toBeTruthy();
    expect(within(items[3] as HTMLElement).getByText('—')).toBeTruthy();
  });
});
