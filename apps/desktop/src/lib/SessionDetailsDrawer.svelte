<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { createCopyState } from './clipboardCopy';
  import { formatNumber, formatToolLabel, percentOf, relativeTime } from './format';
  import { icons } from './icons';
  import { maskSessionId, maskSessionTitle, privacyMode } from './privacyMode';
  import { sessionCacheRate } from './sessionTimeline';
  import type { SessionUsage } from './types';

  export let session: SessionUsage;
  export let projects: string[];
  export let rangeLabel: string;
  export let historyLabel: string | null;
  export let actionError: string;
  export let historyLoading = false;
  export let historyError = '';
  export let confirming: boolean;
  export let deleting: boolean;
  export let deleteDisabled: boolean;
  export let onClose: () => void;
  export let onHistory: () => void;
  export let onRequestDelete: () => void;
  export let onCancelDelete: () => void;
  export let onConfirmDelete: () => void;

  let dialog: HTMLDialogElement;
  let closeButton: HTMLButtonElement;
  let deleteButton: HTMLButtonElement;
  let backdropPressed = false;
  let copiedSessionId = '';
  const copyState = createCopyState((id) => (copiedSessionId = id));
  onDestroy(() => copyState.dispose());
  onMount(() => {
    const element = dialog;
    element.showModal();
    closeButton.focus();
    return () => { if (element.open) element.close(); };
  });

  $: precision = [
    { kind: 'exact', label: '精确', count: session.exact_records },
    { kind: 'aggregate', label: '聚合', count: session.aggregate_records },
    { kind: 'estimated', label: '估算', count: session.estimated_records },
    { kind: 'unknown', label: '未知', count: session.unknown_precision_records },
  ].filter(({ count }) => count > 0);
  $: drawerTitle = $privacyMode
    ? maskSessionTitle(session.display_name, session.session_id)
    : (session.display_name ?? '未命名会话');
</script>

<dialog
  class="session-drawer"
  bind:this={dialog}
  aria-labelledby="session-details-heading"
  oncancel={(event) => { event.preventDefault(); onClose(); }}
  onpointerdown={(event) => { backdropPressed = event.target === dialog; }}
  onclick={(event) => { if (backdropPressed && event.target === dialog) onClose(); }}
>
  <div class="session-drawer-inner">
    <header class="session-drawer-header">
      <div class="session-drawer-title-group">
        <h2 id="session-details-heading">{drawerTitle}</h2>
        <div class="session-drawer-subtitle">
          {#if projects.length > 0}
            <span class="session-drawer-meta-item" title={projects.join(' · ')}>{@html icons.projects}{projects.join(' · ')}</span>
          {/if}
          <span class="session-drawer-meta-item">{@html icons.tools}{formatToolLabel(session.tool_id)}</span>
          <button
            type="button"
            class="session-drawer-id session-drawer-id-btn"
            class:copied={copiedSessionId === session.session_id}
            aria-label="复制会话 ID"
            title={$privacyMode ? '点击复制完整会话 ID' : `点击复制完整会话 ID：${session.session_id}`}
            onclick={() => void copyState.copy(session.session_id)}
          >
            {copiedSessionId === session.session_id ? '已复制' : ($privacyMode ? maskSessionId(session.session_id) : `…${session.session_id.slice(-8)}`)}
          </button>
        </div>
      </div>
      <button type="button" class="session-icon-button" bind:this={closeButton} onclick={onClose} aria-label="关闭会话详情">
        {@html icons.close}
      </button>
    </header>

    <div class="session-drawer-body">
      <OperationToast error={historyError || actionError} />
      <div class="session-drawer-total">
        <div class="session-drawer-total-head">
          <span>Token 用量 · {rangeLabel}</span>
          {#if session.model_count > 0}
            <span class="panel-tag">{formatNumber(session.model_count)} 个模型</span>
          {/if}
        </div>
        <strong>{formatNumber(session.total_tokens)}</strong>
        {#if session.input_uncached_tokens !== undefined || session.cache_read_tokens !== undefined || session.cache_write_tokens !== undefined}
          <div class="session-drawer-token-parts tabular">
            {#if session.input_uncached_tokens !== undefined}
              <span>非缓存输入 <strong>{formatNumber(session.input_uncached_tokens)}</strong></span>
            {/if}
            {#if session.cache_read_tokens !== undefined}
              <span>缓存读取 <strong>{formatNumber(session.cache_read_tokens)}</strong></span>
            {/if}
            {#if session.cache_write_tokens !== undefined && session.cache_write_tokens > 0}
              <span>缓存写入 <strong>{formatNumber(session.cache_write_tokens)}</strong></span>
            {/if}
          </div>
        {/if}
      </div>
      <dl class="session-drawer-metrics">
        <div>
          <dt>响应次数{session.tool_id === 'antigravity' ? ' · 来源累计' : ''}</dt>
          <dd>{session.known_response_count === null ? '—' : formatNumber(session.known_response_count)}</dd>
          {#if session.unknown_response_count}<small>另有 {formatNumber(session.unknown_response_count)} 次未识别</small>{/if}
        </div>
        <div><dt>用量记录</dt><dd>{formatNumber(session.usage_record_count)} 笔</dd></div>
        <div><dt>缓存率</dt><dd>{sessionCacheRate(session)}</dd></div>
        <div>
          <dt>记录精度</dt>
          <dd class="session-precision-list">
            {#each precision as item (item.kind)}
              <span class="session-precision {item.kind}">{item.label} {formatNumber(item.count)}</span>
            {:else}—{/each}
          </dd>
        </div>
      </dl>

      <section class="session-drawer-models" aria-label="模型用量">
        <h3>模型用量</h3>
        <div class="session-model-list">
          {#each session.models as model (model.model_id)}
            {@const share = percentOf(model.total_tokens, session.total_tokens)}
            <div class="session-model-detail">
              <div class="session-model-row">
                <span class="session-model-name" title={model.model_id ?? undefined}>{model.model_id ?? '来源未提供模型'}</span>
                <span class="session-model-numbers tabular">
                  <strong>{formatNumber(model.total_tokens)}</strong>
                  <small>{session.total_tokens > 0 ? share.toFixed(1) + '%' : '—'}</small>
                </span>
              </div>
              <div class="session-usage-track" aria-hidden="true"><span style:width={share + '%'}></span></div>
              <div class="session-model-foot tabular">
                <span>记录 {formatNumber(model.record_count)} 笔</span>
              </div>
            </div>
          {:else}
            <p class="session-model-empty">来源未提供模型用量。</p>
          {/each}
        </div>
      </section>

      <dl class="session-drawer-events">
        <div><dt>最近事件</dt><dd>{session.last_event_at_ms === null ? '时间未知' : relativeTime(session.last_event_at_ms)}</dd></div>
        {#if session.tool_id === 'antigravity' && session.activity_observed_at_ms !== null}
          <div><dt>最近检查</dt><dd>{relativeTime(session.activity_observed_at_ms)}</dd></div>
        {/if}
        {#if session.untimed_records > 0}
          <div><dt>时间未知的记录</dt><dd>{formatNumber(session.untimed_records)} 笔</dd></div>
        {/if}
      </dl>
    </div>

    <footer class="session-drawer-footer">
      {#if confirming}
        <span>仅从本机统计移除？</span>
        <button type="button" class="btn-secondary" disabled={deleting} onclick={() => { onCancelDelete(); requestAnimationFrame(() => deleteButton?.focus()); }}>取消</button>
        <button type="button" class="btn-danger" disabled={deleting} onclick={onConfirmDelete}>{deleting ? '移除中…' : '确认移除'}</button>
      {:else}
        <button type="button" class="btn-danger-ghost session-remove-button" bind:this={deleteButton} disabled={deleteDisabled} onclick={() => { onRequestDelete(); closeButton.focus(); }}>{@html icons.trash} 从统计移除</button>
        {#if historyLabel}
          <button type="button" class="btn-secondary session-history-action" disabled={historyLoading} aria-busy={historyLoading} onclick={onHistory}>
            {@html icons.quota} {historyLoading ? '正在打开…' : historyError ? '重试打开历史' : historyLabel}
          </button>
        {/if}
      {/if}
    </footer>
  </div>
</dialog>
