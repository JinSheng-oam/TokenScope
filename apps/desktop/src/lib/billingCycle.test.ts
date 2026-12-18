import { describe, expect, it } from 'vitest';
import {
  normalizeBillingDay,
  resolveBillingCycle,
  resolveBillingCycleWindowForRange,
  resolvePreviousBillingCycle,
} from './billingCycle';

describe('billingCycle', () => {
  it('computes calendar month cycles when billing day is 1', () => {
    const current = resolveBillingCycle('2026-12-18', 1);
    expect(current).toEqual({
      billingDay: 1,
      startDate: '2026-12-01',
      endDate: '2026-12-31',
      totalDays: 31,
      elapsedDays: 18,
      remainingDays: 13,
    });
    const prev = resolvePreviousBillingCycle('2026-12-18', 1);
    expect(prev.startDate).toBe('2026-11-01');
    expect(prev.endDate).toBe('2026-11-30');
  });

  it('handles mid-month billing cycles across month and year boundaries', () => {
    const afterStart = resolveBillingCycle('2026-12-18', 15);
    expect(afterStart).toEqual({
      billingDay: 15,
      startDate: '2026-12-15',
      endDate: '2027-01-14',
      totalDays: 31,
      elapsedDays: 4,
      remainingDays: 27,
    });

    const beforeStart = resolveBillingCycle('2026-12-18', 25);
    expect(beforeStart).toEqual({
      billingDay: 25,
      startDate: '2026-11-25',
      endDate: '2026-12-24',
      totalDays: 30,
      elapsedDays: 24,
      remainingDays: 6,
    });

    const prevFromDec = resolvePreviousBillingCycle('2026-12-18', 15);
    expect(prevFromDec.startDate).toBe('2026-11-15');
    expect(prevFromDec.endDate).toBe('2026-12-14');
  });

  it('clamps day 31 safely in shorter months like February', () => {
    expect(normalizeBillingDay(35)).toBe(31);
    expect(normalizeBillingDay(0)).toBe(1);
    const mar10 = resolveBillingCycle('2026-03-10', 31);
    expect(mar10.startDate).toBe('2026-02-28');
    expect(mar10.endDate).toBe('2026-03-30');
  });

  it('detects matching current and previous billing cycle custom ranges', () => {
    expect(resolveBillingCycleWindowForRange('2026-12-15', '2026-12-18', '2026-12-18', 15)).toMatchObject({
      kind: 'current',
      startDate: '2026-12-15',
      endDate: '2027-01-14',
      elapsedDays: 4,
      remainingDays: 27,
    });
    expect(resolveBillingCycleWindowForRange('2026-11-15', '2026-12-14', '2026-12-18', 15)).toMatchObject({
      kind: 'previous',
      startDate: '2026-11-15',
      endDate: '2026-12-14',
    });
    expect(resolveBillingCycleWindowForRange('2026-12-01', '2026-12-10', '2026-12-18', 15)).toBeNull();
  });
});
