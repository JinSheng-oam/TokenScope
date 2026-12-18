<script lang="ts">
  import { displayCurrency } from '../displayCurrency';
  import { formatCost, formatToolLabel } from '../format';
  import { calculateSubscriptionRoi } from '../subscriptionRoi';
  import type { DashboardRange, SubscriptionPlan, UsageBreakdown, UsageTotals } from '../types';

  let {
    local,
    tools = [],
    plans = [],
    range = 'all',
    rangeStartMs = null,
    rangeEndMs = null,
    customStart = '',
    customEnd = '',
    todayIso = '',
    billingCycleDay = 1,
    dailyCount = 0,
    onNavigatePricing = () => {},
    onSelectBillingCycle = undefined,
  }: {
    local?: UsageTotals;
    tools?: UsageBreakdown[];
    plans?: SubscriptionPlan[];
    range?: DashboardRange;
    rangeStartMs?: number | null;
    rangeEndMs?: number | null;
    customStart?: string;
    customEnd?: string;
    todayIso?: string;
    billingCycleDay?: number;
    dailyCount?: number;
    onNavigatePricing?: () => void;
    onSelectBillingCycle?: () => void;
  } = $props();

  let roi = $derived(
    calculateSubscriptionRoi({
      apiCostMicrousd: local?.estimated_cost_microusd ?? null,
      plans,
      range,
      rangeStartMs,
      rangeEndMs,
      customStart,
      customEnd,
      todayIso,
      billingCycleDay,
      dailyCount,
      byTool: tools,
    }),
  );
</script>

<section class="panel-card roi-card">
  <div class="panel-head">
    <div>
      <h2>订阅月费 ROI</h2>
    </div>
    <div style="display: inline-flex; align-items: center; gap: 6px;">
      {#if onSelectBillingCycle && roi.billingCycleMatch?.kind !== 'current'}
        <button type="button" class="panel-tag" onclick={onSelectBillingCycle} title={`按每月 ${billingCycleDay} 日账单周期查看`}>
          本账单周期
        </button>
      {/if}
      <button type="button" class="panel-tag" onclick={onNavigatePricing}>订阅配置 →</button>
    </div>
  </div>

  {#if roi.status === 'no-plans'}
    <div class="roi-empty">
      <p>暂未配置启用的订阅计划</p>
      <button type="button" class="btn-secondary btn-sm" onclick={onNavigatePricing}>
        添加订阅计划
      </button>
    </div>
  {:else}
    <div class="roi-hero">
      <div class="roi-hero-main">
        <span class="roi-label">
          {roi.billingCycleMatch
            ? roi.billingCycleMatch.kind === 'current'
              ? '本账单周期回本倍率'
              : '上个账单周期倍率'
            : roi.isMonthlyDirect
              ? '30 天回本倍率'
              : `${roi.periodDays} 天折算倍率`}
        </span>
        {#if roi.roiMultiple !== null}
          <strong class="roi-value tabular" class:surplus={roi.paidBack} class:under={!roi.paidBack}>
            {roi.roiMultiple.toFixed(2)}x
          </strong>
        {:else}
          <strong class="roi-value tabular">暂无费率</strong>
        {/if}
      </div>
      {#if roi.status === 'surplus' && roi.netDifferenceMicrousd !== null}
        <span class="precision-chip exact tabular">
          已超值 +{formatCost(roi.netDifferenceMicrousd, $displayCurrency)}
        </span>
      {:else if roi.status === 'under' && roi.netDifferenceMicrousd !== null}
        <span class="precision-chip estimated tabular">
          距回本差 {formatCost(Math.abs(roi.netDifferenceMicrousd), $displayCurrency)}
        </span>
      {:else}
        <span class="precision-chip muted">待模型计价</span>
      {/if}
    </div>

    <div class="roi-track" aria-hidden="true">
      <div
        class="roi-fill"
        class:surplus={roi.paidBack}
        style={`width: ${roi.progressPercent}%`}
      ></div>
    </div>

    <div class="roi-meta-grid tabular">
      <div>
        <span>API 等效成本</span>
        <strong>{roi.apiCostMicrousd != null ? formatCost(roi.apiCostMicrousd, $displayCurrency) : '暂无报价'}</strong>
      </div>
      <div>
        <span>{roi.isMonthlyDirect ? '订阅月费' : '周期折算订阅'}</span>
        <strong>{formatCost(roi.proratedSubscriptionMicrousd, $displayCurrency)}</strong>
      </div>
    </div>

    {#if roi.toolBreakdowns.length > 0}
      <div class="roi-tools">
        {#each roi.toolBreakdowns.slice(0, 3) as item}
          <div class="roi-tool-row">
            <span class="roi-tool-name">{item.toolId ? formatToolLabel(item.toolId) : '通用订阅'} · {item.planNames.join(' / ')}</span>
            <span class="roi-tool-val tabular">
              {item.roiMultiple !== null ? `${item.roiMultiple.toFixed(1)}x` : '—'}
            </span>
          </div>
        {/each}
      </div>
    {/if}

    <p class="roi-basis">{roi.basisNote}</p>
  {/if}
</section>

<style>
  .roi-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 20px 12px;
    color: var(--text-muted);
    font-size: 0.75rem;
  }

  .roi-empty p {
    margin: 0;
  }

  .roi-hero {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 8px;
  }

  .roi-hero-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .roi-label {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .roi-value {
    font-size: 1.375rem;
    font-weight: 750;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    line-height: 1.2;
  }

  .roi-value.surplus {
    color: var(--color-exact);
  }

  .roi-value.under {
    color: var(--color-estimated);
  }

  .roi-track {
    width: 100%;
    height: 7px;
    border-radius: var(--radius-pill);
    background: var(--bg-secondary);
    overflow: hidden;
    margin-bottom: 10px;
  }

  .roi-fill {
    height: 100%;
    border-radius: var(--radius-pill);
    background: var(--color-estimated);
    transition: width var(--transition-base);
  }

  .roi-fill.surplus {
    background: var(--color-exact);
  }

  .roi-meta-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    margin-bottom: 8px;
  }

  .roi-meta-grid > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .roi-meta-grid span {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .roi-meta-grid strong {
    font-size: 0.8125rem;
    color: var(--text-primary);
  }

  .roi-tools {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 6px;
  }

  .roi-tool-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.6875rem;
    color: var(--text-secondary);
  }

  .roi-tool-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .roi-tool-val {
    font-weight: 600;
    color: var(--text-primary);
  }

  .roi-basis {
    margin: 0;
    font-size: 0.6875rem;
    color: var(--text-muted);
    line-height: 1.4;
  }
</style>
