import { resolveBillingCycleWindowForRange, type BillingCycleRangeMatch } from './billingCycle';
import type { DashboardRange, SubscriptionPlan, UsageBreakdown } from './types';

export type SubscriptionPreset = {
  key: string;
  toolId: string | null;
  planName: string;
  monthlyPriceMicrousd: number;
};

export const SUBSCRIPTION_PRESETS: SubscriptionPreset[] = [
  { key: 'claude-pro', toolId: 'claude', planName: 'Claude Pro', monthlyPriceMicrousd: 20_000_000 },
  { key: 'claude-max', toolId: 'claude', planName: 'Claude Max', monthlyPriceMicrousd: 100_000_000 },
  { key: 'chatgpt-plus', toolId: 'codex', planName: 'ChatGPT Plus', monthlyPriceMicrousd: 20_000_000 },
  { key: 'chatgpt-pro', toolId: 'codex', planName: 'ChatGPT Pro', monthlyPriceMicrousd: 200_000_000 },
];

export type SubscriptionRoiInput = {
  apiCostMicrousd: number | null | undefined;
  plans: readonly SubscriptionPlan[];
  range: DashboardRange;
  rangeStartMs?: number | null;
  rangeEndMs?: number | null;
  customStart?: string;
  customEnd?: string;
  todayIso?: string;
  billingCycleDay?: number;
  dailyCount?: number;
  byTool?: readonly UsageBreakdown[];
};

export type ToolRoiBreakdown = {
  toolId: string | null;
  planNames: string[];
  monthlyPriceMicrousd: number;
  proratedPriceMicrousd: number;
  apiCostMicrousd: number | null;
  roiMultiple: number | null;
};

export type SubscriptionRoiSummary = {
  enabledPlanCount: number;
  monthlySubscriptionMicrousd: number;
  periodDays: number;
  isMonthlyDirect: boolean;
  billingCycleMatch: BillingCycleRangeMatch | null;
  proratedSubscriptionMicrousd: number;
  apiCostMicrousd: number | null;
  roiMultiple: number | null;
  netDifferenceMicrousd: number | null;
  paidBack: boolean;
  progressPercent: number;
  status: 'no-plans' | 'unpriced' | 'surplus' | 'under';
  basisNote: string;
  toolBreakdowns: ToolRoiBreakdown[];
};

const DAY_MS = 86_400_000;

export function resolveRangePeriodDays(
  range: DashboardRange,
  rangeStartMs?: number | null,
  rangeEndMs?: number | null,
  dailyCount = 0,
): number {
  if (range === 'today') return 1;
  if (range === '7d') return 7;
  if (range === '30d') return 30;
  if (rangeStartMs != null && rangeEndMs != null && rangeEndMs > rangeStartMs) {
    return Math.max(1, Math.round((rangeEndMs - rangeStartMs) / DAY_MS));
  }
  return Math.max(1, dailyCount || 30);
}

export function calculateSubscriptionRoi(input: SubscriptionRoiInput): SubscriptionRoiSummary {
  const activePlans = input.plans.filter((p) => p.enabled && p.monthlyPriceMicrousd > 0);
  const billingCycleMatch =
    input.range === 'custom' && input.customStart && input.customEnd && input.todayIso
      ? resolveBillingCycleWindowForRange(
          input.customStart,
          input.customEnd,
          input.todayIso,
          input.billingCycleDay ?? 1,
        )
      : null;
  const periodDays = resolveRangePeriodDays(
    input.range,
    input.rangeStartMs,
    input.rangeEndMs,
    input.dailyCount ?? 0,
  );
  const isMonthlyDirect = input.range === '30d' || periodDays === 30 || billingCycleMatch !== null;
  const monthlySubscriptionMicrousd = activePlans.reduce((sum, p) => sum + p.monthlyPriceMicrousd, 0);
  const proratedSubscriptionMicrousd = billingCycleMatch
    ? monthlySubscriptionMicrousd
    : Math.round((monthlySubscriptionMicrousd * periodDays) / 30);

  const apiCostMicrousd = input.apiCostMicrousd ?? null;
  const basisNote = billingCycleMatch
    ? billingCycleMatch.kind === 'current'
      ? `本账单周期（已过 ${billingCycleMatch.elapsedDays}/${billingCycleMatch.totalDays} 天，余 ${billingCycleMatch.remainingDays} 天）：实际 API 成本对比整月订阅费`
      : `上个账单周期（共 ${billingCycleMatch.totalDays} 天）：整周期实际 API 成本对比整月订阅费`
    : isMonthlyDirect
      ? '按 30 天整月口径：当前 30 天实际 API 等效成本对比订阅月费'
      : `按 ${periodDays} 天实际口径：当前范围实际 API 成本对比 ${periodDays}/30 折算订阅成本`;

  if (activePlans.length === 0 || proratedSubscriptionMicrousd <= 0) {
    return {
      enabledPlanCount: 0,
      monthlySubscriptionMicrousd: 0,
      periodDays,
      isMonthlyDirect,
      billingCycleMatch,
      proratedSubscriptionMicrousd: 0,
      apiCostMicrousd,
      roiMultiple: null,
      netDifferenceMicrousd: null,
      paidBack: false,
      progressPercent: 0,
      status: 'no-plans',
      basisNote,
      toolBreakdowns: [],
    };
  }

  const byToolMap = new Map<string, number | null>();
  for (const row of input.byTool ?? []) {
    byToolMap.set(row.key, row.estimated_cost_microusd);
  }

  const byPlanTool = new Map<string, SubscriptionPlan[]>();
  for (const plan of activePlans) {
    const key = plan.toolId ?? '__global__';
    const list = byPlanTool.get(key) ?? [];
    list.push(plan);
    byPlanTool.set(key, list);
  }

  const toolBreakdowns: ToolRoiBreakdown[] = Array.from(byPlanTool.entries()).map(([key, plans]) => {
    const toolId = key === '__global__' ? null : key;
    const monthly = plans.reduce((sum, p) => sum + p.monthlyPriceMicrousd, 0);
    const prorated = billingCycleMatch ? monthly : Math.round((monthly * periodDays) / 30);
    const toolCost = toolId === null ? apiCostMicrousd : (byToolMap.get(toolId) ?? null);
    return {
      toolId,
      planNames: plans.map((p) => p.planName),
      monthlyPriceMicrousd: monthly,
      proratedPriceMicrousd: prorated,
      apiCostMicrousd: toolCost,
      roiMultiple: toolCost !== null && prorated > 0 ? toolCost / prorated : null,
    };
  });

  if (apiCostMicrousd === null) {
    return {
      enabledPlanCount: activePlans.length,
      monthlySubscriptionMicrousd,
      periodDays,
      isMonthlyDirect,
      billingCycleMatch,
      proratedSubscriptionMicrousd,
      apiCostMicrousd: null,
      roiMultiple: null,
      netDifferenceMicrousd: null,
      paidBack: false,
      progressPercent: 0,
      status: 'unpriced',
      basisNote,
      toolBreakdowns,
    };
  }

  const roiMultiple = apiCostMicrousd / proratedSubscriptionMicrousd;
  const netDifferenceMicrousd = apiCostMicrousd - proratedSubscriptionMicrousd;
  const paidBack = roiMultiple >= 1;

  return {
    enabledPlanCount: activePlans.length,
    monthlySubscriptionMicrousd,
    periodDays,
    isMonthlyDirect,
    billingCycleMatch,
    proratedSubscriptionMicrousd,
    apiCostMicrousd,
    roiMultiple,
    netDifferenceMicrousd,
    paidBack,
    progressPercent: Math.max(0, Math.min(100, roiMultiple * 100)),
    status: paidBack ? 'surplus' : 'under',
    basisNote,
    toolBreakdowns,
  };
}
