// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import BudgetCard from './BudgetCard.svelte';
import type { BudgetStatusSnapshot } from '../types';

describe('BudgetCard.svelte', () => {
  it('renders empty state and navigates to budget settings on click', async () => {
    const onNavigateBudgetSettings = vi.fn();
    const { getByRole, getByText } = render(BudgetCard, {
      props: { budgetStatus: null, onNavigateBudgetSettings },
    });

    expect(getByText('暂未启用预算规则')).toBeTruthy();
    await fireEvent.click(getByRole('button', { name: '配置预算与告警' }));
    expect(onNavigateBudgetSettings).toHaveBeenCalledTimes(1);
  });

  it('renders tiered budget bars sorted by alert severity', async () => {
    const onNavigateBudgetSettings = vi.fn();
    const budgetStatus: BudgetStatusSnapshot = {
      generatedAtMs: Date.now(),
      timeZone: 'Asia/Shanghai',
      rules: [
        {
          ruleId: 'r-ok',
          label: '日常预算',
          toolId: 'codex',
          period: 'daily',
          periodKey: '2026-12-07',
          limitMicrousd: 10_000_000,
          spentMicrousd: 3_000_000,
          pricedRecords: 5,
          unpricedRecords: 0,
          percentUsed: 30,
          alertLevel: 'ok',
          enabled: true,
        },
        {
          ruleId: 'r-warn',
          label: '每周预警',
          toolId: 'claude',
          period: 'weekly',
          periodKey: '2026-W49',
          limitMicrousd: 20_000_000,
          spentMicrousd: 17_000_000,
          pricedRecords: 10,
          unpricedRecords: 2,
          percentUsed: 85,
          alertLevel: 'warning',
          enabled: true,
        },
        {
          ruleId: 'r-over',
          label: '月度总预算',
          toolId: null,
          period: 'monthly',
          periodKey: '2026-12-15',
          periodStartDate: '2026-12-15',
          periodEndDate: '2027-01-14',
          limitMicrousd: 50_000_000,
          spentMicrousd: 60_000_000,
          pricedRecords: 20,
          unpricedRecords: 0,
          percentUsed: 120,
          alertLevel: 'exceeded',
          enabled: true,
        },
      ],
    };

    const { container, getByText } = render(BudgetCard, {
      props: { budgetStatus, onNavigateBudgetSettings },
    });

    const items = Array.from(container.querySelectorAll('.budget-item'));
    expect(items).toHaveLength(3);
    expect(items[0].textContent).toContain('月度总预算');
    expect(items[0].textContent).toContain('12-15~01-14');
    expect(items[0].querySelector('.budget-fill.tier-exceeded')).toBeTruthy();
    expect(items[1].textContent).toContain('每周预警');
    expect(items[1].querySelector('.budget-fill.tier-warning')).toBeTruthy();
    expect(items[2].textContent).toContain('日常预算');
    expect(items[2].querySelector('.budget-fill.tier-ok')).toBeTruthy();
    expect(getByText('含 2 笔未计价')).toBeTruthy();

    await fireEvent.click(items[0]);
    await waitFor(() => expect(onNavigateBudgetSettings).toHaveBeenCalledTimes(1));
  });
});
