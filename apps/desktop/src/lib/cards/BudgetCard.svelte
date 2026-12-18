<script lang="ts">
  import { displayCurrency } from '../displayCurrency';
  import { formatCost, formatToolLabel } from '../format';
  import type { BudgetPeriod, BudgetRuleStatus, BudgetStatusSnapshot } from '../types';

  let {
    cardRows = 5,
    budgetStatus = null,
    onNavigateBudgetSettings = () => {},
  }: {
    cardRows?: number;
    budgetStatus?: BudgetStatusSnapshot | null;
    onNavigateBudgetSettings?: () => void;
  } = $props();

  const PERIOD_LABELS: Record<BudgetPeriod, string> = {
    daily: '每日',
    weekly: '每周',
    monthly: '每月',
  };

  function resolveTier(rule: BudgetRuleStatus): 'ok' | 'warning' | 'exceeded' {
    if (rule.alertLevel === 'exceeded' || rule.percentUsed >= 100) return 'exceeded';
    if (rule.alertLevel === 'warning' || rule.percentUsed >= 80) return 'warning';
    return 'ok';
  }

  const TIER_PRIORITY: Record<'exceeded' | 'warning' | 'ok', number> = {
    exceeded: 0,
    warning: 1,
    ok: 2,
  };

  let enabledRules = $derived(
    [...(budgetStatus?.rules ?? [])]
      .filter((r) => r.enabled)
      .sort((a, b) => {
        const diff = TIER_PRIORITY[resolveTier(a)] - TIER_PRIORITY[resolveTier(b)];
        if (diff !== 0) return diff;
        return b.percentUsed - a.percentUsed;
      }),
  );
</script>

<section class="panel-card budget-card">
  <div class="panel-head">
    <div>
      <h2>预算监控</h2>
    </div>
    <button type="button" class="panel-tag" onclick={onNavigateBudgetSettings}>预算设置 →</button>
  </div>

  {#if enabledRules.length > 0}
    <div class="budget-list">
      {#each enabledRules.slice(0, cardRows) as rule (rule.ruleId)}
        {@const tier = resolveTier(rule)}
        {@const clampedPct = Math.max(0, Math.min(100, rule.percentUsed))}
        <button
          type="button"
          class="budget-item"
          onclick={onNavigateBudgetSettings}
          title={`${rule.label} · 点击调整预算规则`}
        >
          <div class="budget-item-top">
            <span class="budget-item-title">
              <strong>{rule.label}</strong>
              <span class="budget-scope-chip">{rule.toolId ? formatToolLabel(rule.toolId) : '全局'}</span>
              <span class="budget-period-chip">{PERIOD_LABELS[rule.period]}</span>
              {#if rule.periodStartDate && rule.periodEndDate && rule.period === 'monthly'}
                <span class="budget-period-chip tabular">{rule.periodStartDate.slice(5)}~{rule.periodEndDate.slice(5)}</span>
              {/if}
            </span>
            <span class={`budget-pct tabular tier-${tier}`}>{rule.percentUsed.toFixed(1)}%</span>
          </div>
          <div class="budget-track" aria-hidden="true">
            <div class={`budget-fill tier-${tier}`} style={`width: ${clampedPct}%`}></div>
          </div>
          <div class="budget-item-foot tabular">
            <span>已用 {formatCost(rule.spentMicrousd, $displayCurrency)} / 上限 {formatCost(rule.limitMicrousd, $displayCurrency)}</span>
            {#if rule.unpricedRecords > 0}
              <span class="budget-unpriced">含 {rule.unpricedRecords} 笔未计价</span>
            {/if}
          </div>
        </button>
      {/each}
    </div>
  {:else}
    <div class="budget-empty">
      <p>暂未启用预算规则</p>
      <button type="button" class="btn-secondary btn-sm" onclick={onNavigateBudgetSettings}>
        配置预算与告警
      </button>
    </div>
  {/if}
</section>

<style>
  .budget-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .budget-item {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    text-align: left;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
  }

  .budget-item:hover {
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .budget-item-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .budget-item-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .budget-item-title strong {
    font-size: 0.78125rem;
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .budget-scope-chip,
  .budget-period-chip {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    font-size: 0.625rem;
    font-weight: 600;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .budget-pct {
    font-size: 0.75rem;
    font-weight: 700;
    flex-shrink: 0;
  }

  .budget-pct.tier-ok {
    color: var(--color-exact);
  }

  .budget-pct.tier-warning {
    color: var(--color-estimated);
  }

  .budget-pct.tier-exceeded {
    color: var(--color-danger);
  }

  .budget-track {
    width: 100%;
    height: 6px;
    border-radius: var(--radius-pill);
    background: var(--bg-card);
    overflow: hidden;
  }

  .budget-fill {
    height: 100%;
    border-radius: var(--radius-pill);
    transition: width var(--transition-base);
  }

  .budget-fill.tier-ok {
    background: var(--color-exact);
  }

  .budget-fill.tier-warning {
    background: var(--color-estimated);
  }

  .budget-fill.tier-exceeded {
    background: var(--color-danger);
  }

  .budget-item-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .budget-unpriced {
    color: var(--text-warning);
  }

  .budget-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 20px 12px;
    color: var(--text-muted);
    font-size: 0.75rem;
  }

  .budget-empty p {
    margin: 0;
  }
</style>
