// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import OverviewSupportCard from './OverviewSupportCard.svelte';
import type { DashboardSnapshot, SessionUsage, UsageBreakdown } from './types';

describe('overview model labels', () => {
  it('shows model names while keeping the providers and their usage rows separate', () => {
    const rows = [
      { key: 'provider-a/gpt-6.1', label: 'provider-a/gpt-6.1', total_tokens: 120, estimated_cost_microusd: null },
      { key: 'provider-b/gpt-6.1', label: 'provider-b/gpt-6.1', total_tokens: 80, estimated_cost_microusd: null },
    ] as UsageBreakdown[];
    const view = render(OverviewSupportCard, { props: {
      cardId: 'models', snapshot: {} as DashboardSnapshot, local: undefined,
      sortedModels: rows, topModelTotal: 120, allModelTokens: 200,
    } });
    expect(view.getAllByText('gpt-6.1')).toHaveLength(2);
    expect(view.getByTitle('供应商：provider-a')).toBeTruthy();
    expect(view.getByTitle('供应商：provider-b')).toBeTruthy();
    expect(view.container.querySelectorAll('.rank-item')).toHaveLength(2);
  });

  it('triggers drill-down callbacks when clicking model, tool, or recent session rows', async () => {
    const onInspectModel = vi.fn();
    const models = [
      { key: 'provider-a/gpt-6.1', label: 'provider-a/gpt-6.1', total_tokens: 120, estimated_cost_microusd: null },
    ] as UsageBreakdown[];
    const modelView = render(OverviewSupportCard, {
      props: {
        cardId: 'models',
        snapshot: {} as DashboardSnapshot,
        local: undefined,
        sortedModels: models,
        topModelTotal: 120,
        allModelTokens: 120,
        onInspectModel,
      },
    });
    await fireEvent.click(modelView.container.querySelector('.rank-item-btn')!);
    expect(onInspectModel).toHaveBeenCalledWith('provider-a/gpt-6.1');

    const onInspectSession = vi.fn();
    const session = {
      session_id: 'sess-99',
      tool_id: 'codex',
      total_tokens: 500,
      usage_record_count: 1,
      exact_records: 1,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
      untimed_records: 0,
      model_count: 1,
      known_response_count: 1,
      unknown_response_count: 0,
      last_event_at_ms: 1700000000000,
      activity_observed_at_ms: null,
      display_name: '测试会话',
      project_ids: [],
      models: [{ model_id: 'gpt-6.1', total_tokens: 500, record_count: 1 }],
    } as SessionUsage;
    const sessionView = render(OverviewSupportCard, {
      props: {
        cardId: 'sessions',
        snapshot: {} as DashboardSnapshot,
        local: undefined,
        visibleRecentSessions: [session],
        onInspectSession,
      },
    });
    await fireEvent.click(sessionView.container.querySelector('.recent-session-row-btn')!);
    expect(onInspectSession).toHaveBeenCalledWith(session);
  });
});
