<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { createCopyState } from './clipboardCopy';
  import CustomSelect from './CustomSelect.svelte';
  import ContentSkeleton from './ContentSkeleton.svelte';
  import { displayCurrency } from './displayCurrency';
  import ExportMenu from './ExportMenu.svelte';
  import { icons } from './icons';
  import { formatCost, formatNumber, formatToolLabel, modelLabelTitle, percentOf, splitModelLabel } from '../lib/format';
  import { privacyMode } from '../lib/privacyMode';
  import { buildModelsReport } from '../lib/reportExport';
  import { createModelActivityCache, type ModelActivityCache } from '../lib/modelActivityCache';
  import type { ModelSortBy } from '../lib/dashboardView';
  import type { DashboardRange, DashboardSnapshot, ModelActivityBreakdown, UsageBreakdown } from '../lib/types';

  export let snapshot: DashboardSnapshot;
  export let deviceScope: string;
  export let deviceScopeLabel: string = '本机设备';
  export let range: DashboardRange = 'all';
  export let rangeLabel: string = '全部';
  export let sortedModels: UsageBreakdown[];
  export let topModelTotal: number;
  export let modelSortBy: ModelSortBy;
  export let activityCache: ModelActivityCache = createModelActivityCache({ persist: false });
  export let onOpenShare: (() => void) | undefined = undefined;

  const RANK_PAGE_SIZES = [4, 8, 15, 30] as const;
  const ACTIVITY_PAGE_SIZES = [4, 8, 15, 30] as const;
  const rankPageSizeOptions = RANK_PAGE_SIZES.map((n) => ({ key: String(n), label: `${n} 条 / 页` }));
  const activityPageSizeOptions = ACTIVITY_PAGE_SIZES.map((n) => ({ key: String(n), label: `${n} 条 / 页` }));
  const RANK_SIZE_KEY = 'tokenscope.models.rankPageSize';
  const ACTIVITY_SIZE_KEY = 'tokenscope.models.activityPageSize';
  let copiedModelKey = '';
  const modelCopyState = createCopyState((id) => (copiedModelKey = id));
  onDestroy(() => modelCopyState.dispose());

  function readPageSize(key: string): number {
    try {
      const saved = Number(localStorage.getItem(key));
      return (RANK_PAGE_SIZES as readonly number[]).includes(saved) ? saved : 4;
    } catch { return 4; }
  }

  function savePageSize(key: string, value: number) {
    try { localStorage.setItem(key, String(value)); } catch { /* Optional preference. */ }
  }

  let modelSearch = '';
  let rankPageSize = readPageSize(RANK_SIZE_KEY);
  let rankPage = 1;
  let activityPageSize = readPageSize(ACTIVITY_SIZE_KEY);
  let activityPage = 1;
  let prevSortBy = modelSortBy;

  $: if (modelSortBy !== prevSortBy) {
    prevSortBy = modelSortBy;
    rankPage = 1;
  }

  $: allModelTokens = sortedModels.reduce((sum, m) => sum + m.total_tokens, 0);
  $: searchTerm = modelSearch.trim().toLocaleLowerCase();
  $: modelRanks = new Map(sortedModels.map((model, index) => [model.key, index + 1]));
  $: filteredModels = searchTerm ? sortedModels.filter((model) => `${model.label} ${model.key}`.toLocaleLowerCase().includes(searchTerm)) : sortedModels;
  $: rankTotalPages = Math.max(1, Math.ceil(filteredModels.length / rankPageSize));
  $: currentRankPage = Math.min(rankPage, rankTotalPages);
  $: rankOffset = (currentRankPage - 1) * rankPageSize;
  $: visibleModels = filteredModels.slice(rankOffset, rankOffset + rankPageSize);

  let modelActivity: ModelActivityBreakdown[] = [];
  let activityLoading = false;
  let activityError = '';
  let activityRequest = 0;
  let activityKey = '';
  let activitySelection = '';

  function updateActivity(fromMs: number | null, toMs: number | null, revision: number, scope: string, force = false) {
    const selection = scope === 'all' || scope === 'local' ? `${fromMs}|${toMs}` : '';
    const key = selection ? `${selection}|${revision}` : '';
    if (!force && key === activityKey) return;
    activityKey = key;
    const request = ++activityRequest;
    activityError = '';
    if (!key) {
      if (selection !== activitySelection) modelActivity = [];
      activitySelection = selection;
      activityLoading = false;
      return;
    }

    const cached = force ? undefined : activityCache.get(selection);
    if (cached) {
      modelActivity = cached.data;
      activitySelection = selection;
      if (cached.revision === revision && cached.verifiedInSession) {
        activityLoading = false;
        return;
      }
      // Show cached rows immediately without flashing the skeleton while verifying or refreshing.
      activityLoading = cached.revision !== revision;
    } else {
      if (selection !== activitySelection) modelActivity = [];
      activitySelection = selection;
      activityLoading = true;
    }

    void invoke<ModelActivityBreakdown[]>('get_model_activity', { fromMs, toMs })
      .then((result) => {
        activityCache.set(selection, revision, result);
        if (request === activityRequest) modelActivity = result;
      })
      .catch((error) => {
        if (request === activityRequest && (!cached || force)) {
          activityError = String(error);
        }
      })
      .finally(() => {
        if (request === activityRequest) activityLoading = false;
      });
  }

  $: updateActivity(snapshot.range_start_ms, snapshot.range_end_ms, snapshot.data_revision, deviceScope);
  $: filteredActivity = searchTerm ? modelActivity.filter((activity) => `${activity.model_id} ${activity.model_id === 'unknown-model' ? '来源未提供模型' : ''}`.toLocaleLowerCase().includes(searchTerm)) : modelActivity;
  $: activityTotalPages = Math.max(1, Math.ceil(filteredActivity.length / activityPageSize));
  $: currentActivityPage = Math.min(activityPage, activityTotalPages);
  $: activityOffset = (currentActivityPage - 1) * activityPageSize;
  $: visibleActivity = filteredActivity.slice(activityOffset, activityOffset + activityPageSize);
</script>

<div class="page-header">
  <h1>模型排行与用量分析</h1>
  <div class="models-toolbar">
  <label class="models-search">
    <span aria-hidden="true">{@html icons.search}</span>
    <input type="search" data-page-search bind:value={modelSearch} oninput={() => { rankPage = 1; activityPage = 1; }} placeholder="搜索模型" aria-label="搜索模型" />
    {#if modelSearch}
      <button
        type="button"
        class="models-search-clear"
        aria-label="清空搜索"
        title="清空搜索"
        onclick={() => { modelSearch = ''; rankPage = 1; activityPage = 1; }}
      >
        {@html icons.close}
      </button>
    {/if}
  </label>
  <div class="range-capsule" role="group" aria-label="模型列表排序模式">
    <button type="button"
      class="range-btn"
      class:selected={modelSortBy === 'tokens'}
      aria-pressed={modelSortBy === 'tokens'}
      onclick={() => (modelSortBy = 'tokens')}
    >
      按 Token 排序
    </button>
    <button type="button"
      class="range-btn"
      class:selected={modelSortBy === 'cost'}
      aria-pressed={modelSortBy === 'cost'}
      onclick={() => (modelSortBy = 'cost')}
    >
      按 估算成本 排序
    </button>
  </div>
  <ExportMenu
    onShare={onOpenShare}
    buildReport={() =>
      buildModelsReport({
        range,
        rangeLabel,
        deviceScopeLabel,
        currency: $displayCurrency,
        privacyMode: $privacyMode,
        models: filteredModels,
      })}
  />
  </div>
</div>

<div class="models-stack">
  <section class="panel-card models-panel">
    <div class="panel-head">
      <div>
        <h2>模型消耗总榜</h2>
      </div>
      <span class="panel-tag">{searchTerm ? `${filteredModels.length} / ${sortedModels.length}` : sortedModels.length} 个模型分组</span>
    </div>

    {#if filteredModels.length > 0}
      <div class="rank-list models-rank-list">
        {#each visibleModels as item, index (item.key)}
          {@const info = splitModelLabel(item.label)}
          <div class="rank-item models-rank-item">
            <div class="rank-row">
              <span class="rank-title" style="min-width: 0;">
                <span class="rank-num tabular">{String(modelRanks.get(item.key) ?? rankOffset + index + 1).padStart(2, '0')}</span>
                <strong style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-block: 2px; margin-block: -2px;" title={modelLabelTitle(item.label)} aria-label={info.provider ? `${info.name}，供应商：${info.provider}` : info.name}>
                  {info.name}
                </strong>
                <button
                  type="button"
                  class="model-copy-btn"
                  class:copied={copiedModelKey === item.key}
                  aria-label={`复制模型 ID ${item.key}`}
                  title={copiedModelKey === item.key ? '已复制模型 ID' : `复制模型 ID：${item.key}`}
                  onclick={() => void modelCopyState.copy(item.key)}
                >
                  {@html copiedModelKey === item.key ? icons.check : icons.copy}
                </button>
              </span>
              <span class="rank-meta">
                <span class="rank-value tabular">{formatNumber(item.total_tokens)}</span>
                {#if item.estimated_cost_microusd != null}
                  <span class="panel-tag" style="font-size: 0.65625rem; font-weight: 500;">
                    {formatCost(item.estimated_cost_microusd, $displayCurrency)}
                  </span>
                {/if}
                <span class="rank-share tabular">{percentOf(item.total_tokens, allModelTokens).toFixed(1)}%</span>
              </span>
            </div>
            <div class="rank-track">
              <div class="rank-fill" style={`width: ${percentOf(item.total_tokens, topModelTotal)}%`}></div>
            </div>
            <div class="metric-foot models-rank-foot">
              <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
                <span style="color: var(--text-muted);">记录 {formatNumber(item.record_count)} 笔</span>
                <span class="integrity-item"><span class="integrity-dot exact"></span>精确 {formatNumber(item.exact_records)}</span>
                <span class="integrity-item"><span class="integrity-dot aggregate"></span>聚合 {formatNumber(item.aggregate_records)}</span>
                <span class="integrity-item"><span class="integrity-dot estimated"></span>估算 {formatNumber(item.estimated_records)}</span>
                {#if item.unknown_precision_records > 0}
                  <span class="integrity-item"><span class="integrity-dot muted"></span>未知 {formatNumber(item.unknown_precision_records)}</span>
                {/if}
              </div>
              {#if item.untimed_records > 0}
                <span style="color: var(--text-warning);">{formatNumber(item.untimed_records)} 条无时间</span>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <div class="data-pagination">
        <span class="data-pagination-info tabular" role="status">
          显示 <strong>{formatNumber(rankOffset + 1)}–{formatNumber(rankOffset + visibleModels.length)}</strong> / 共 <strong>{formatNumber(filteredModels.length)}</strong> 个模型
        </span>
        <div class="data-pagination-controls">
          <div class="data-page-size">
            <span>每页</span>
            <CustomSelect
              value={String(rankPageSize)}
              options={rankPageSizeOptions}
              align="right"
              ariaLabel="设置模型消耗总榜每页数量"
              onChange={(val) => { rankPageSize = Number(val); savePageSize(RANK_SIZE_KEY, rankPageSize); rankPage = 1; }}
            />
          </div>
          <div class="data-page-nav" role="group" aria-label="模型消耗总榜分页">
            <button type="button" class="btn-secondary btn-page" disabled={currentRankPage <= 1} onclick={() => (rankPage = 1)}>首页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentRankPage <= 1} onclick={() => (rankPage = currentRankPage - 1)}>上一页</button>
            <span class="data-page-indicator tabular">第 <strong>{currentRankPage}</strong> / {rankTotalPages} 页</span>
            <button type="button" class="btn-secondary btn-page" disabled={currentRankPage >= rankTotalPages} onclick={() => (rankPage = currentRankPage + 1)}>下一页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentRankPage >= rankTotalPages} onclick={() => (rankPage = rankTotalPages)}>末页</button>
          </div>
        </div>
      </div>
    {:else}
      <div class="empty-box">{searchTerm ? '没有匹配的模型' : '暂无模型记录'}</div>
    {/if}
  </section>

  <section class="panel-card models-panel">
    <div class="panel-head">
      <div>
        <h2>模型响应与调用量</h2>
      </div>
      {#if deviceScope === 'all'}
        <span class="precision-chip muted">仅本机</span>
      {/if}
    </div>

    {#if deviceScope !== 'all' && deviceScope !== 'local'}
      <div class="empty-box">暂无该设备的调用数据。</div>
    {:else if activityLoading && filteredActivity.length === 0}
      <ContentSkeleton variant="table" label="正在加载模型活动" rows={activityPageSize} />
    {:else if activityError}
      <p class="empty-state" role="alert">{activityError}
        <button type="button" class="range-btn" onclick={() => {
          updateActivity(snapshot.range_start_ms, snapshot.range_end_ms, snapshot.data_revision, deviceScope, true);
        }}>重试</button>
      </p>
    {:else if filteredActivity.length > 0}
      <div class="table-wrap" class:is-refreshing={activityLoading} aria-busy={activityLoading}>
        {#if activityLoading}<div class="session-table-progress" aria-hidden="true"></div>{/if}
        <table class="models-activity-table">
          <thead>
            <tr>
              <th style="width: 140px;">来源工具</th>
              <th>模型名称</th>
              <th class="tabular" style="width: 140px;">调用量</th>
              <th style="width: 130px;">统计范围</th>
            </tr>
          </thead>
          <tbody>
            {#each visibleActivity as activity}
              {@const info = splitModelLabel(activity.model_id)}
              <tr>
                <td>
                  <span class="session-facet-chip" style="font-weight: 500;">
                    {formatToolLabel(activity.tool_id)}
                  </span>
                </td>
                <td>
                  <strong
                    title={activity.model_id === 'unknown-model'
                      ? '来源会话没有提供模型标识；响应已计入统计'
                      : modelLabelTitle(activity.model_id)}
                    aria-label={activity.model_id === 'unknown-model' ? '来源未提供模型' : info.provider ? `${info.name}，供应商：${info.provider}` : info.name}
                  >
                    {activity.model_id === 'unknown-model' ? '来源未提供模型' : info.name}
                  </strong>
                </td>
                <td class="tabular"><strong>{formatNumber(activity.response_count)}</strong></td>
                <td>
                  <span class="precision-chip" class:quota={activity.time_scope === 'selected_range'} class:muted={activity.time_scope !== 'selected_range'}>
                    {activity.time_scope === 'selected_range' ? '当前时间范围' : '来源累计'}
                  </span>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <div class="data-pagination">
        <span class="data-pagination-info tabular" role="status">
          显示 <strong>{formatNumber(activityOffset + 1)}–{formatNumber(activityOffset + visibleActivity.length)}</strong> / 共 <strong>{formatNumber(filteredActivity.length)}</strong> 条调用
        </span>
        <div class="data-pagination-controls">
          <div class="data-page-size">
            <span>每页</span>
            <CustomSelect
              value={String(activityPageSize)}
              options={activityPageSizeOptions}
              align="right"
              ariaLabel="设置模型调用量每页数量"
              onChange={(val) => { activityPageSize = Number(val); savePageSize(ACTIVITY_SIZE_KEY, activityPageSize); activityPage = 1; }}
            />
          </div>
          <div class="data-page-nav" role="group" aria-label="模型响应调用量分页">
            <button type="button" class="btn-secondary btn-page" disabled={currentActivityPage <= 1} onclick={() => (activityPage = 1)}>首页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentActivityPage <= 1} onclick={() => (activityPage = currentActivityPage - 1)}>上一页</button>
            <span class="data-page-indicator tabular">第 <strong>{currentActivityPage}</strong> / {activityTotalPages} 页</span>
            <button type="button" class="btn-secondary btn-page" disabled={currentActivityPage >= activityTotalPages} onclick={() => (activityPage = currentActivityPage + 1)}>下一页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentActivityPage >= activityTotalPages} onclick={() => (activityPage = activityTotalPages)}>末页</button>
          </div>
        </div>
      </div>
    {:else}
      <div class="empty-box">{searchTerm && modelActivity.length > 0 ? '没有匹配的模型调用记录。' : '暂无响应次数记录。'}</div>
    {/if}
  </section>
</div>

<style>
  .models-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    min-width: 0;
  }

  .models-search {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 5px 9px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    color: var(--text-muted);
  }

  .models-search:focus-within {
    outline: 2px solid var(--brand-primary);
    outline-offset: 1px;
  }

  .models-search span { display: inline-flex; width: 14px; height: 14px; flex-shrink: 0; }
  .models-search span :global(svg) { width: 100%; height: 100%; }
  .models-search input {
    width: 10rem;
    min-width: 0;
    padding: 0;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 0.75rem;
  }
  .models-search input::-webkit-search-cancel-button {
    -webkit-appearance: none;
    appearance: none;
  }
  .models-search-clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border-radius: 50%;
    color: var(--text-muted);
    flex-shrink: 0;
    transition: color var(--transition-fast), background-color var(--transition-fast);
  }
  .models-search-clear:hover {
    color: var(--text-primary);
    background-color: var(--bg-hover);
  }
  .models-search-clear :global(svg) {
    width: 12px;
    height: 12px;
  }
  .models-stack {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .models-panel {
    padding: 12px 16px;
  }

  .models-panel .panel-head {
    margin-bottom: 8px;
  }

  .models-rank-list {
    gap: 8px;
  }

  .models-rank-item {
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .model-copy-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border-radius: var(--radius-xs);
    color: var(--text-muted);
    opacity: 0.45;
    flex-shrink: 0;
    transition: opacity var(--transition-fast), color var(--transition-fast), background-color var(--transition-fast);
  }
  .models-rank-item:hover .model-copy-btn,
  .model-copy-btn:focus-visible,
  .model-copy-btn.copied {
    opacity: 1;
  }
  .model-copy-btn:hover {
    color: var(--brand-primary);
    background-color: var(--bg-hover);
  }
  .model-copy-btn.copied {
    color: var(--color-exact);
  }
  .model-copy-btn :global(svg) {
    width: 12px;
    height: 12px;
  }

  .models-rank-item:last-child {
    padding-bottom: 0;
    border-bottom: none;
  }

  .models-rank-foot {
    margin-top: 4px;
    font-size: 0.6875rem;
  }

  .models-activity-table th {
    padding: 7px 14px;
  }

  .models-activity-table td {
    padding: 6px 14px;
  }
</style>
