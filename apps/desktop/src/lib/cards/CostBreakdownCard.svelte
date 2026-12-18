<script lang="ts">
  import { adaptiveFitRow, adaptiveFitText } from '../adaptiveFit';
  import { buildCostCandidates } from '../adaptiveFormat';
  import { displayCurrency } from '../displayCurrency';
  import { formatCost, formatNumber, modelLabelTitle, percentOf, splitModelLabel } from '../format';
  import { calculateSubscriptionRoi } from '../subscriptionRoi';
  import type {
    BudgetRuleStatus,
    BudgetStatusSnapshot,
    DashboardRange,
    SubscriptionPlan,
    UsageBreakdown,
    UsageTotals,
  } from '../types';

  let {
    cardRows = 5,
    local,
    sortedModels = [],
    budgetStatus = null,
    subscriptionPlans = [],
    range = 'all',
    rangeStartMs = null,
    rangeEndMs = null,
    customStart = '',
    customEnd = '',
    todayIso = '',
    billingCycleDay = 1,
    dailyCount = 0,
    onNavigatePricing = () => {},
    onNavigateBudgetSettings = () => {},
  }: {
    cardRows?: number;
    local?: UsageTotals;
    sortedModels?: UsageBreakdown[];
    budgetStatus?: BudgetStatusSnapshot | null;
    subscriptionPlans?: SubscriptionPlan[];
    range?: DashboardRange;
    rangeStartMs?: number | null;
    rangeEndMs?: number | null;
    customStart?: string;
    customEnd?: string;
    todayIso?: string;
    billingCycleDay?: number;
    dailyCount?: number;
    onNavigatePricing?: () => void;
    onNavigateBudgetSettings?: () => void;
  } = $props();

  let costRankedModels = $derived(
    [...sortedModels]
      .filter((m) => (m.estimated_cost_microusd ?? 0) > 0)
      .sort((a, b) => (b.estimated_cost_microusd ?? 0) - (a.estimated_cost_microusd ?? 0)),
  );
  let totalCostMicrousd = $derived(
    local?.estimated_cost_microusd ?? costRankedModels.reduce((s, m) => s + (m.estimated_cost_microusd ?? 0), 0),
  );
  let topModelCostMicrousd = $derived(
    Math.max(1, ...costRankedModels.map((m) => m.estimated_cost_microusd ?? 0)),
  );
  let pricedRecords = $derived(local?.priced_records ?? 0);
  let totalPriceableRecords = $derived(pricedRecords + (local?.unpriced_records ?? 0));
  let pricingCoveragePct = $derived(
    totalPriceableRecords > 0 ? Math.round((pricedRecords / totalPriceableRecords) * 100) : 0,
  );
  let hasCacheSavings = $derived(local?.estimated_cache_savings_microusd != null);
  let hasCacheRead = $derived((local?.cache_read_tokens ?? 0) > 0);
  let primaryBudgetRule = $derived.by<BudgetRuleStatus | null>(() => {
    const enabled = (budgetStatus?.rules ?? []).filter((r) => r.enabled);
    if (enabled.length === 0) return null;
    const rank = (r: BudgetRuleStatus) => (r.alertLevel === 'exceeded' || r.percentUsed >= 100 ? 0 : r.alertLevel === 'warning' || r.percentUsed >= 80 ? 1 : 2);
    return [...enabled].sort((a, b) => rank(a) - rank(b) || b.percentUsed - a.percentUsed)[0];
  });
  let primaryBudgetTier = $derived.by<'ok' | 'warning' | 'exceeded'>(() => {
    if (!primaryBudgetRule) return 'ok';
    if (primaryBudgetRule.alertLevel === 'exceeded' || primaryBudgetRule.percentUsed >= 100) return 'exceeded';
    if (primaryBudgetRule.alertLevel === 'warning' || primaryBudgetRule.percentUsed >= 80) return 'warning';
    return 'ok';
  });
  let roi = $derived(
    calculateSubscriptionRoi({
      apiCostMicrousd: local?.estimated_cost_microusd ?? null,
      plans: subscriptionPlans,
      range,
      rangeStartMs,
      rangeEndMs,
      customStart,
      customEnd,
      todayIso,
      billingCycleDay,
      dailyCount,
    }),
  );
</script>

<section class="panel-card cost-breakdown-card">
  <div class="panel-head">
    <div>
      <h2>费用估算分析</h2>
    </div>
    <button type="button" class="panel-tag" onclick={onNavigatePricing}>模型定价 →</button>
  </div>

  <div class="cost-hero-row" use:adaptiveFitRow>
    <div class="cost-hero-main">
      <span class="cost-hero-label">当前范围预估</span>
      {#if local?.estimated_cost_microusd != null}
        <strong class="cost-hero-value tabular" use:adaptiveFitText={{ candidates: buildCostCandidates(local.estimated_cost_microusd, $displayCurrency) }}></strong>
      {:else}
        <strong class="cost-hero-value tabular">暂无报价</strong>
      {/if}
    </div>
    {#if totalPriceableRecords > 0}
      <span class="panel-tag tabular" title={`已计价 ${formatNumber(pricedRecords)} / ${formatNumber(totalPriceableRecords)} 笔`}>
        计价覆盖 {pricingCoveragePct}%
      </span>
    {/if}
  </div>

  {#if hasCacheSavings || hasCacheRead}
    <div class="cost-inline-strip tabular">
      <span class="cost-inline-label">缓存读取节省</span>
      {#if hasCacheSavings}
        <strong class="cost-inline-savings">缓存省 {formatCost(local?.estimated_cache_savings_microusd, $displayCurrency)}</strong>
      {:else}
        <span class="cost-inline-muted">暂无费率</span>
      {/if}
    </div>
  {/if}

  {#if primaryBudgetRule}
    <button
      type="button"
      class="cost-budget-strip"
      onclick={onNavigateBudgetSettings}
      title={`${primaryBudgetRule.label} · 点击前往预算设置`}
    >
      <div class="cost-budget-top">
        <span>预算：{primaryBudgetRule.label}</span>
        <span class={`cost-budget-pct tabular tier-${primaryBudgetTier}`}>
          {formatCost(primaryBudgetRule.spentMicrousd, $displayCurrency)} / {formatCost(primaryBudgetRule.limitMicrousd, $displayCurrency)} · {primaryBudgetRule.percentUsed.toFixed(0)}%
        </span>
      </div>
      <div class="cost-budget-track" aria-hidden="true">
        <div class={`cost-budget-fill tier-${primaryBudgetTier}`} style={`width: ${Math.max(0, Math.min(100, primaryBudgetRule.percentUsed))}%`}></div>
      </div>
    </button>
  {/if}

  {#if roi.status !== 'no-plans'}
    <button
      type="button"
      class="cost-roi-strip"
      onclick={onNavigatePricing}
      title={roi.basisNote}
    >
      <div class="cost-roi-top">
        <span>订阅对比（{roi.isMonthlyDirect ? '30 天' : `${roi.periodDays} 天折算`}）</span>
        {#if roi.roiMultiple !== null}
          <span class={`cost-roi-badge tabular ${roi.paidBack ? 'surplus' : 'under'}`}>
            {roi.roiMultiple.toFixed(1)}x {roi.paidBack ? '已回本' : '未回本'}
          </span>
        {:else}
          <span class="cost-inline-muted">暂无费率</span>
        {/if}
      </div>
      <div class="cost-budget-track" aria-hidden="true">
        <div class={`cost-roi-fill ${roi.paidBack ? 'surplus' : 'under'}`} style={`width: ${roi.progressPercent}%`}></div>
      </div>
    </button>
  {/if}

  {#if costRankedModels.length > 0}
    <div class="rank-list">
      {#each costRankedModels.slice(0, cardRows) as model, idx}
        {@const modelCost = model.estimated_cost_microusd ?? 0}
        {@const info = splitModelLabel(model.label)}
        <div class="rank-item">
          <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 112 }}>
            <span class="rank-title">
              <span class="rank-num tabular">{String(idx + 1).padStart(2, '0')}</span>
              <strong title={modelLabelTitle(model.label)} aria-label={info.provider ? `${info.name}，供应商：${info.provider}` : info.name}>{info.name}</strong>
            </span>
            <span class="rank-meta">
              <span class="rank-value tabular" use:adaptiveFitText={{ candidates: buildCostCandidates(modelCost, $displayCurrency), title: formatCost(modelCost, $displayCurrency) }}></span>
              <span class="rank-share tabular">{percentOf(modelCost, Math.max(1, totalCostMicrousd)).toFixed(1)}%</span>
            </span>
          </div>
          <div class="rank-track">
            <div class="rank-fill cost-fill" style={`width: ${percentOf(modelCost, topModelCostMicrousd)}%`}></div>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <div class="empty-box">暂无可计价的模型消耗记录</div>
  {/if}
</section>

<style>
  .cost-hero-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 12px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .cost-hero-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cost-hero-label {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .cost-hero-value {
    font-size: 1.375rem;
    font-weight: 750;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    line-height: 1.2;
  }

  .rank-fill.cost-fill {
    background: linear-gradient(90deg, var(--accent-cost-start) 0%, var(--accent-cost-end) 100%);
  }

  .cost-inline-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 10px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    font-size: 0.6875rem;
  }

  .cost-inline-label {
    color: var(--text-secondary);
  }

  .cost-inline-savings {
    color: var(--color-exact);
    font-weight: 600;
  }

  .cost-inline-muted {
    color: var(--text-muted);
  }

  .cost-budget-strip,
  .cost-roi-strip {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    padding: 7px 10px;
    margin-bottom: 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    text-align: left;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
  }

  .cost-budget-strip:hover,
  .cost-roi-strip:hover {
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .cost-budget-top,
  .cost-roi-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.6875rem;
    color: var(--text-secondary);
  }

  .cost-budget-pct {
    font-weight: 600;
  }

  .cost-budget-pct.tier-ok {
    color: var(--color-exact);
  }

  .cost-budget-pct.tier-warning {
    color: var(--color-estimated);
  }

  .cost-budget-pct.tier-exceeded {
    color: var(--color-danger);
  }

  .cost-budget-track {
    width: 100%;
    height: 5px;
    border-radius: var(--radius-pill);
    background: var(--bg-card);
    overflow: hidden;
  }

  .cost-budget-fill {
    height: 100%;
    border-radius: var(--radius-pill);
  }

  .cost-budget-fill.tier-ok {
    background: var(--color-exact);
  }

  .cost-budget-fill.tier-warning {
    background: var(--color-estimated);
  }

  .cost-budget-fill.tier-exceeded {
    background: var(--color-danger);
  }

  .cost-roi-badge {
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    font-size: 0.625rem;
    font-weight: 600;
  }

  .cost-roi-badge.surplus {
    color: var(--color-exact);
    background: var(--color-exact-bg);
  }

  .cost-roi-badge.under {
    color: var(--color-estimated);
    background: var(--color-estimated-bg);
  }

  .cost-roi-fill {
    height: 100%;
    border-radius: var(--radius-pill);
  }

  .cost-roi-fill.surplus {
    background: var(--color-exact);
  }

  .cost-roi-fill.under {
    background: var(--color-estimated);
  }
</style>
