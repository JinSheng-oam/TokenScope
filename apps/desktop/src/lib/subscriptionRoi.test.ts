import { describe, expect, it } from 'vitest';
import { calculateSubscriptionRoi, SUBSCRIPTION_PRESETS } from './subscriptionRoi';
import type { SubscriptionPlan, UsageBreakdown } from './types';

function makePlan(patch: Partial<SubscriptionPlan> = {}): SubscriptionPlan {
  return {
    id: 'plan-1',
    toolId: 'claude',
    planName: 'Claude Pro',
    monthlyPriceMicrousd: 20_000_000,
    enabled: true,
    ...patch,
  };
}

describe('subscriptionRoi', () => {
  it('returns no-plans when no enabled plans exist', () => {
    const result = calculateSubscriptionRoi({
      apiCostMicrousd: 50_000_000,
      plans: [makePlan({ enabled: false })],
      range: '30d',
    });
    expect(result.status).toBe('no-plans');
    expect(result.roiMultiple).toBeNull();
  });

  it('returns unpriced without fabricating zero when apiCostMicrousd is null', () => {
    const result = calculateSubscriptionRoi({
      apiCostMicrousd: null,
      plans: [makePlan()],
      range: '30d',
    });
    expect(result.status).toBe('unpriced');
    expect(result.roiMultiple).toBeNull();
    expect(result.netDifferenceMicrousd).toBeNull();
    expect(result.proratedSubscriptionMicrousd).toBe(20_000_000);
  });

  it('computes direct 30d comparison with surplus and under states', () => {
    const surplus = calculateSubscriptionRoi({
      apiCostMicrousd: 56_000_000,
      plans: [makePlan()],
      range: '30d',
    });
    expect(surplus.isMonthlyDirect).toBe(true);
    expect(surplus.periodDays).toBe(30);
    expect(surplus.status).toBe('surplus');
    expect(surplus.paidBack).toBe(true);
    expect(surplus.roiMultiple).toBeCloseTo(2.8, 3);
    expect(surplus.netDifferenceMicrousd).toBe(36_000_000);
    expect(surplus.progressPercent).toBe(100);

    const under = calculateSubscriptionRoi({
      apiCostMicrousd: 10_000_000,
      plans: [makePlan()],
      range: '30d',
    });
    expect(under.status).toBe('under');
    expect(under.paidBack).toBe(false);
    expect(under.roiMultiple).toBeCloseTo(0.5, 3);
    expect(under.netDifferenceMicrousd).toBe(-10_000_000);
    expect(under.progressPercent).toBe(50);
  });

  it('prorates shorter ranges without fabricating annualization', () => {
    const week = calculateSubscriptionRoi({
      apiCostMicrousd: 14_000_000,
      plans: [makePlan({ monthlyPriceMicrousd: 30_000_000 })],
      range: '7d',
    });
    expect(week.isMonthlyDirect).toBe(false);
    expect(week.periodDays).toBe(7);
    expect(week.proratedSubscriptionMicrousd).toBe(7_000_000);
    expect(week.roiMultiple).toBeCloseTo(2.0, 3);
    expect(week.basisNote).toContain('7 天实际口径');

    const day = calculateSubscriptionRoi({
      apiCostMicrousd: 1_000_000,
      plans: [makePlan({ monthlyPriceMicrousd: 30_000_000 })],
      range: 'today',
    });
    expect(day.periodDays).toBe(1);
    expect(day.proratedSubscriptionMicrousd).toBe(1_000_000);
    expect(day.roiMultiple).toBeCloseTo(1.0, 3);
  });

  it('computes custom range days and tool breakdowns', () => {
    const byTool: UsageBreakdown[] = [
      {
        key: 'claude',
        label: 'Claude',
        total_tokens: 1000,
        record_count: 1,
        estimated_cost_microusd: 45_000_000,
        exact_records: 1,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
    ];
    const result = calculateSubscriptionRoi({
      apiCostMicrousd: 45_000_000,
      plans: [makePlan({ toolId: 'claude', monthlyPriceMicrousd: 30_000_000 })],
      range: 'custom',
      rangeStartMs: 0,
      rangeEndMs: 15 * 86_400_000,
      byTool,
    });
    expect(result.periodDays).toBe(15);
    expect(result.proratedSubscriptionMicrousd).toBe(15_000_000);
    expect(result.roiMultiple).toBeCloseTo(3.0, 3);
    expect(result.toolBreakdowns[0].roiMultiple).toBeCloseTo(3.0, 3);
    expect(SUBSCRIPTION_PRESETS.length).toBe(4);
  });

  it('compares active billing cycle ranges directly against full monthly subscription fee', () => {
    const result = calculateSubscriptionRoi({
      apiCostMicrousd: 30_000_000,
      plans: [makePlan({ monthlyPriceMicrousd: 20_000_000 })],
      range: 'custom',
      customStart: '2026-12-15',
      customEnd: '2026-12-18',
      todayIso: '2026-12-18',
      billingCycleDay: 15,
    });
    expect(result.isMonthlyDirect).toBe(true);
    expect(result.billingCycleMatch?.kind).toBe('current');
    expect(result.billingCycleMatch?.elapsedDays).toBe(4);
    expect(result.billingCycleMatch?.remainingDays).toBe(27);
    expect(result.proratedSubscriptionMicrousd).toBe(20_000_000);
    expect(result.roiMultiple).toBeCloseTo(1.5, 3);
    expect(result.basisNote).toContain('本账单周期');
  });
});
