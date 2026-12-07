// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import CostBreakdownCard from './CostBreakdownCard.svelte';
import type { BudgetStatusSnapshot, SubscriptionPlan, UsageTotals } from '../types';

function makeTotals(patch: Partial<UsageTotals> = {}): UsageTotals {
  return {
    total_tokens: 10_000,
    input_tokens: 2_000,
    cache_read_tokens: 5_000,
    cache_write_tokens: 0,
    output_tokens: 3_000,
    unclassified_tokens: 0,
    reasoning_tokens: 0,
    reasoning_known_records: 0,
    record_count: 5,
    estimated_cost_microusd: 40_000_000,
    estimated_cache_savings_microusd: 12_400_000,
    priced_records: 5,
    unpriced_records: 0,
    exact_records: 5,
    aggregate_records: 0,
    estimated_records: 0,
    unknown_precision_records: 0,
    ...patch,
  };
}

describe('CostBreakdownCard.svelte', () => {
  it('shows cache savings, primary budget progress bar, and subscription ROI strip', async () => {
    const onNavigateBudgetSettings = vi.fn();
    const onNavigatePricing = vi.fn();
    const budgetStatus: BudgetStatusSnapshot = {
      generatedAtMs: Date.now(),
      timeZone: 'Asia/Shanghai',
      rules: [
        {
          ruleId: 'r1',
          label: '月度总限额',
          toolId: null,
          period: 'monthly',
          periodKey: '2026-12',
          limitMicrousd: 50_000_000,
          spentMicrousd: 42_500_000,
          pricedRecords: 5,
          unpricedRecords: 0,
          percentUsed: 85,
          alertLevel: 'warning',
          enabled: true,
        },
      ],
    };
    const subscriptionPlans: SubscriptionPlan[] = [
      {
        id: 's1',
        toolId: 'claude',
        planName: 'Claude Pro',
        monthlyPriceMicrousd: 20_000_000,
        enabled: true,
      },
    ];

    const { getByText, getByRole } = render(CostBreakdownCard, {
      props: {
        local: makeTotals(),
        sortedModels: [],
        budgetStatus,
        subscriptionPlans,
        range: '30d',
        onNavigateBudgetSettings,
        onNavigatePricing,
      },
    });

    expect(getByText('缓存省 $12.40')).toBeTruthy();
    expect(getByText('预算：月度总限额')).toBeTruthy();
    expect(getByText('2.0x 已回本')).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: /预算：月度总限额/ }));
    expect(onNavigateBudgetSettings).toHaveBeenCalledTimes(1);
  });

  it('shows 暂无费率 when cache_read_tokens > 0 and savings is null', () => {
    const { getByText } = render(CostBreakdownCard, {
      props: {
        local: makeTotals({ estimated_cache_savings_microusd: null, cache_read_tokens: 100 }),
        sortedModels: [],
      },
    });
    expect(getByText('暂无费率')).toBeTruthy();
  });
});
