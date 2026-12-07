// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/svelte';
import OverviewSupportCard from './OverviewSupportCard.svelte';
import type { DashboardSnapshot, UsageBreakdown } from './types';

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
});
