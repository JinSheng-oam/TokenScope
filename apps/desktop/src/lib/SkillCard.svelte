<script lang="ts">
  import { icons } from './icons';
  import { ALL_PROVIDERS } from './providerBadges';
  import type { Provider } from './agentCustomizationEntries';
  import {
    deriveCardBrief,
    formatTokenEstimate,
    getProviderSyncMode,
    isItemEnabledInScope,
    isProviderEnabled,
    isSkillAnalyzable,
    sourceTypeLabel,
    type SkillLibraryItem,
  } from './skillLibraryTypes';
  import {
    DEFAULT_PROVIDER_SYNC_PREFS,
    getProviderConfiguredSyncMode,
    syncModeLabel,
    type ProviderSyncPrefs,
  } from './skillSyncPrefs';
  import type { BatchItemState } from './skillBatchAnalyzer';
  import type { SkillUpdateItemState } from './skillBatchUpdater';
  import { formatSkillUpdateTime } from './skillUpdateState';

  export let item: SkillLibraryItem;
  export let providerScope: 'all' | Provider = 'all';
  export let installedProviders: readonly Provider[];
  export let providerSyncPrefs: ProviderSyncPrefs = DEFAULT_PROVIDER_SYNC_PREFS;
  export let batchState: BatchItemState | undefined = undefined;
  export let lastUpdatedAt: number | undefined = undefined;
  export let updateState: SkillUpdateItemState | undefined = undefined;
  export let multiSelect = false;
  export let selected = false;
  export let busy = false;
  export let managed = true;
  export let onMenu: (item: SkillLibraryItem, event: MouseEvent | KeyboardEvent) => void = () => {};
  export let onOpen: (item: SkillLibraryItem) => void = () => {};
  export let onToggleEnabled: (item: SkillLibraryItem) => void = () => {};
  export let onToggleProvider: (item: SkillLibraryItem, provider: Provider, enabled: boolean) => void = () => {};
  export let onToggleSelect: (key: string) => void = () => {};
  export let onAnalyzeSingle: (item: SkillLibraryItem) => void = () => {};
  export let onUpdateSingle: (item: SkillLibraryItem) => void = () => {};

  $: brief = deriveCardBrief(item);
  $: analyzable = isSkillAnalyzable(item);
  $: scopeEnabled = isItemEnabledInScope(item, providerScope);
  $: isRunning = batchState?.status === 'running' || batchState?.status === 'retrying';
  $: isQueued = batchState?.status === 'queued';
  $: isFailed = batchState?.status === 'failed';
  $: hasUpdate = updateState?.status === 'available';
  $: isUpdating = updateState?.status === 'updating';
  $: isCheckingUpdate = updateState?.status === 'checking';
  $: isUpdateError = updateState?.status === 'error';
  $: updateErrorLabel = updateState?.failedPhase === 'update' ? '更新失败' : '检查失败';
  $: groupTag =
    item.source.source_group && item.source.source_group !== '未分类' && item.source.source_group !== '内置技能'
      ? item.source.source_group
      : 'Default';

  function handleCardClick() {
    if (multiSelect) {
      onToggleSelect(item.key);
    } else {
      onOpen(item);
    }
  }
</script>

<div
  class="skill-card"
  class:is-selected={multiSelect && selected}
  class:is-disabled={!scopeEnabled}
  class:is-analyzing={isRunning || isUpdating}
  class:is-failed={isFailed}
  role="button"
  tabindex="0"
  aria-haspopup="menu"
  oncontextmenu={(event) => onMenu(item, event)}
  onclick={handleCardClick}
  onkeydown={(e) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      onMenu(item, e);
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      handleCardClick();
    }
  }}
>
  <div class="card-head">
    <div class="card-title-wrap">
      <span class="status-dot" class:enabled={scopeEnabled}></span>
      <strong class="card-name" title={item.name}>{item.name}</strong>
      {#if hasUpdate}
        <button
          type="button"
          class="update-badge-btn"
          title={`${updateState?.detail ?? '检测到更新'}（点击立即更新）`}
          disabled={isUpdating || busy}
          onclick={(e) => {
            e.stopPropagation();
            onUpdateSingle(item);
          }}
        >
          可更新
        </button>
      {:else if isUpdating}
        <span class="update-state-tag">更新中…</span>
      {:else if isCheckingUpdate}
        <span class="update-state-tag">检查中…</span>
      {:else if isUpdateError}
        <button
          type="button"
          class="update-badge-btn is-error"
          title={`${updateErrorLabel}：${updateState?.detail ?? '点击查看详情'}`}
          onclick={(e) => {
            e.stopPropagation();
            onOpen(item);
          }}
        >
          {updateErrorLabel}
        </button>
      {:else if item.summary?.stale}
        <span
          class="update-state-tag summary-stale-tag"
          title="AI 摘要待更新：SKILL.md 内容已变化或摘要模板已升级，点击右上角 AI 按钮重新生成（非技能版本更新）"
        >
          AI 摘要待更新
        </span>
      {/if}
      {#if (item.diagnostics?.length ?? 0) > 0}
        <span class="update-state-tag diag-tag" title={item.diagnostics?.map((d) => d.message).join('\n')}>
          {item.diagnostics?.length} 提醒
        </span>
      {/if}
    </div>

    <div class="card-head-right">
      {#if (managed || item.builtin) && analyzable && !multiSelect}
        <button
          type="button"
          class="card-ai-btn"
          class:always-show={isFailed || isRunning}
          class:failed={isFailed}
          disabled={isRunning || isQueued}
          title={isFailed
            ? `分析失败：${batchState?.error ?? ''}（点击重试）`
            : item.summary
              ? '重新 AI 分析'
              : '用 AI 生成简短与详细分析'}
          aria-label={isFailed ? `重试分析 ${item.name}` : item.summary ? `重新分析 ${item.name}` : `AI 分析 ${item.name}`}
          onclick={(e) => {
            e.stopPropagation();
            onAnalyzeSingle(item);
          }}
        >
          <span class="ai-icon" class:spin={isRunning} aria-hidden="true">{@html icons.sparkle}</span>
        </button>
      {/if}

      {#if multiSelect}
        <input
          type="checkbox"
          class="select-box"
          checked={selected}
          aria-label={`选择 ${item.name}`}
          onclick={(e) => e.stopPropagation()}
          onchange={() => onToggleSelect(item.key)}
        />
      {:else if managed && !item.builtin}
        <button
          type="button"
          class="skill-switch"
          role="switch"
          aria-checked={scopeEnabled}
          aria-label={scopeEnabled ? `禁用 ${item.name}` : `启用 ${item.name}`}
          title={providerScope === 'all'
            ? scopeEnabled
              ? '在所有工具中禁用此技能'
              : '启用此技能'
            : scopeEnabled
              ? `在当前工具中禁用 ${item.name}`
              : `在当前工具中启用 ${item.name}（${syncModeLabel(getProviderConfiguredSyncMode(providerSyncPrefs, providerScope))}）`}
          disabled={busy || !installedProviders.length}
          onclick={(e) => {
            e.stopPropagation();
            onToggleEnabled(item);
          }}
        >
          <span></span>
        </button>
      {:else if item.builtin}
        <span class="builtin-tag">内置</span>
      {/if}
      {#if !multiSelect}
        <button type="button" class="card-ai-btn always-show menu-trigger" title="更多操作"
          aria-label={`${item.name} 更多操作`} aria-haspopup="menu"
          onclick={(event) => { event.stopPropagation(); onMenu(item, event); }}>
          <span class="ai-icon">{@html icons.more}</span>
        </button>
      {/if}
    </div>
  </div>

  <div class="card-body">
    <div class="card-brief-slot">
    {#if isRunning}
      <div class="live-status-row running">
        <span class="live-dot"></span>
        <span>
          {batchState?.status === 'retrying'
            ? `AI 分析重试中 (${batchState.attempt}/${batchState.maxRetries})…`
            : 'AI 正在分析技能用途…'}
        </span>
      </div>
    {:else if isQueued}
      <div class="live-status-row queued">
        <span>已加入批量队列，等待分析…</span>
      </div>
    {:else if isFailed}
      <div class="live-status-row failed" title={batchState?.error}>
        <span class="failed-text">分析失败：{batchState?.error ?? '请求出错'}</span>
        <button
          type="button"
          class="inline-retry-btn"
          onclick={(e) => {
            e.stopPropagation();
            onAnalyzeSingle(item);
          }}
        >
          重试
        </button>
      </div>
    {:else if isUpdateError}
      <div class="live-status-row failed" title={updateState?.detail}>
        <span class="failed-text">{updateErrorLabel}：{updateState?.detail ?? '请求出错'}</span>
        {#if updateState?.failedPhase === 'update'}
          <button
            type="button"
            class="inline-retry-btn"
            disabled={busy}
            onclick={(e) => {
              e.stopPropagation();
              onUpdateSingle(item);
            }}
          >
            重试
          </button>
        {/if}
      </div>
    {:else}
    <p class="card-brief" class:is-ai={brief.isAi} class:is-empty={!brief.text} title={brief.text || undefined}>
      {#if brief.isAi}
        <span class="brief-ai-mark" title="AI 智能分析简介">{@html icons.sparkle}</span>
      {/if}
      <span>{brief.text || '暂无简介，点击右上角 AI 按钮生成中文功能摘要'}</span>
    </p>
    {/if}
    </div>
    {#if lastUpdatedAt}
      <time class="last-skill-update" datetime={new Date(lastUpdatedAt).toISOString()}>上次更新 {formatSkillUpdateTime(lastUpdatedAt)}</time>
    {:else}
      <span class="last-skill-update" aria-hidden="true">&nbsp;</span>
    {/if}
  </div>

  <div class="card-foot">
    <div class="card-source">
      <span class="source-pill">{sourceTypeLabel(item.source.source_type)}</span>
      <span class="source-dot">·</span>
      <span class="source-group" title={groupTag}>{groupTag}</span>
      {#if !item.summary && analyzable && !isRunning && !isQueued && !isFailed}
        <span class="unanalyzed-dot" title="尚未进行 AI 分析">未分析</span>
      {/if}
      {#if (item.token_estimate?.total_tokens ?? 0) > 0}
        <span class="token-est-pill" title={`常驻 frontmatter 约 ${item.token_estimate?.frontmatter_tokens ?? 0} tokens，正文约 ${item.token_estimate?.body_tokens ?? 0} tokens`}>
          {formatTokenEstimate(item.token_estimate?.total_tokens)} tok
        </span>
      {/if}
    </div>

    <div class="provider-strip" aria-label="快速切换各工具启用状态">
      {#each ALL_PROVIDERS as p (p.id)}
        {@const installed = installedProviders.includes(p.id)}
        {@const isOn = isProviderEnabled(item, p.id)}
        {@const pMode = getProviderSyncMode(item, p.id)}
        {@const cfgMode = getProviderConfiguredSyncMode(providerSyncPrefs, p.id)}
        <button
          type="button"
          class="provider-chip"
          class:inactive={!isOn}
          class:focused={providerScope === p.id}
          style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
          disabled={!managed || item.builtin || busy || !installed}
          aria-pressed={isOn}
          title={!installed ? `${p.label} 未安装`
            : item.builtin
            ? `${p.label}（内置）`
            : isOn
              ? `${p.label}：已启用（${pMode === 'copy' ? '复制' : '链接'}）· 点击禁用`
              : `${p.label}：已禁用 · 点击启用（${syncModeLabel(cfgMode)}）`}
          onclick={(e) => {
            e.stopPropagation();
            if (managed && !item.builtin) onToggleProvider(item, p.id, !isOn);
          }}
        >
          {@html p.icon}
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  .last-skill-update {
    color: var(--text-muted);
    font-size: 0.6875rem;
    line-height: 1.4;
  }

  .skill-card {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 10px;
    padding: 13px 14px 11px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    cursor: pointer;
    overflow: hidden;
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
    min-height: 124px;
  }

  .skill-card:hover {
    border-color: var(--brand-border);
    box-shadow: 0 4px 14px rgba(15, 23, 42, 0.06);
  }

  .skill-card:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 1px;
  }

  .skill-card.is-selected {
    border-color: var(--brand-primary);
    background: color-mix(in srgb, var(--brand-subtle) 55%, var(--bg-card));
  }

  .skill-card.is-disabled {
    opacity: 0.82;
  }

  .skill-card.is-failed {
    border-color: var(--color-danger-border);
  }

  .skill-card.is-analyzing {
    border-color: var(--brand-border);
  }

  .skill-card.is-analyzing::after {
    content: '';
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: linear-gradient(
      110deg,
      transparent 20%,
      rgba(79, 91, 213, 0.09) 46%,
      rgba(255, 255, 255, 0.35) 52%,
      rgba(79, 91, 213, 0.09) 58%,
      transparent 82%
    );
    animation: skill-card-sweep 1.5s linear infinite;
  }

  @keyframes skill-card-sweep {
    0% { transform: translateX(-100%); }
    100% { transform: translateX(100%); }
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .card-title-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .status-dot.enabled {
    background: var(--color-exact);
  }

  .card-name {
    font-size: 0.8125rem;
    font-weight: 650;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 1.3;
    padding-block: 2px;
    margin-block: -2px;
  }

  .update-badge-btn {
    height: 18px;
    padding: 0 6px;
    border: 1px solid var(--color-exact-border);
    border-radius: 999px;
    background: var(--color-exact-bg);
    color: var(--color-exact);
    font: inherit;
    font-size: 0.625rem;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
    white-space: nowrap;
  }

  .update-badge-btn:hover:not(:disabled) {
    background: var(--color-exact);
    color: var(--text-inverse);
  }

  .update-badge-btn.is-error {
    border-color: var(--color-danger-border);
    background: var(--color-danger-bg);
    color: var(--color-danger);
  }

  .update-badge-btn.is-error:hover:not(:disabled) {
    background: var(--color-danger);
    color: var(--text-inverse);
  }

  .update-state-tag {
    font-size: 0.625rem;
    color: var(--brand-text);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .update-state-tag.summary-stale-tag {
    color: var(--text-muted);
  }

  .update-state-tag.diag-tag {
    color: var(--color-estimated);
  }

  .token-est-pill {
    font-size: 0.625rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .card-head-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .card-ai-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--brand-primary);
    cursor: pointer;
    opacity: 0;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .skill-card:hover .card-ai-btn,
  .card-ai-btn:focus-visible,
  .card-ai-btn.always-show {
    opacity: 1;
  }

  .card-ai-btn:hover:not(:disabled) {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .card-ai-btn.failed {
    color: var(--color-danger);
    background: var(--color-danger-bg);
    border-color: var(--color-danger-border);
  }
  .menu-trigger { color: var(--text-secondary); }

  .ai-icon {
    display: inline-flex;
    width: 13px;
    height: 13px;
  }

  .ai-icon :global(svg),
  .brief-ai-mark :global(svg),
  .provider-chip :global(svg) {
    width: 100%;
    height: 100%;
  }

  .ai-icon.spin {
    animation: spin 1.1s linear infinite;
  }

  .select-box {
    width: 16px;
    height: 16px;
    accent-color: var(--brand-primary);
    cursor: pointer;
  }

  .skill-switch {
    display: flex;
    align-items: center;
    width: 34px;
    height: 20px;
    padding: 2px;
    border: none;
    border-radius: 999px;
    background: var(--border-strong);
    cursor: pointer;
    transition: background-color 150ms ease;
    flex-shrink: 0;
  }

  .skill-switch span {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.16);
    transition: transform 150ms ease;
  }

  .skill-switch[aria-checked='true'] {
    background: #22c55e;
  }

  .skill-switch[aria-checked='true'] span {
    transform: translateX(14px);
  }

  .skill-switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .builtin-tag {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 0.625rem;
    font-weight: 500;
    color: var(--text-muted);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
  }

  .card-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-height: 36px;
  }

  .card-brief-slot {
    min-width: 0;
    min-height: 2.25rem;
  }

  .live-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 3px 7px;
    border-radius: var(--radius-xs);
    font-size: 0.65625rem;
    font-weight: 500;
    min-width: 0;
  }

  .live-status-row > span:not(.live-dot) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-status-row.running {
    background: var(--brand-subtle);
    color: var(--brand-text);
    justify-content: flex-start;
  }

  .live-status-row.queued {
    background: var(--bg-secondary);
    color: var(--text-muted);
    justify-content: flex-start;
  }

  .live-status-row.failed {
    background: var(--color-danger-bg);
    color: var(--color-danger);
  }

  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--brand-primary);
    animation: pulse-dot 1s ease-in-out infinite;
    flex-shrink: 0;
  }

  @keyframes pulse-dot {
    0%, 100% { opacity: 0.35; }
    50% { opacity: 1; }
  }

  .failed-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .inline-retry-btn {
    height: 18px;
    padding: 0 6px;
    border: 1px solid var(--color-danger-border);
    border-radius: 4px;
    background: var(--bg-card);
    color: var(--color-danger);
    font: inherit;
    font-size: 0.625rem;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .card-brief {
    margin: 0;
    font-size: 0.75rem;
    line-height: 1.5;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .card-brief.is-ai {
    color: var(--text-primary);
  }

  .card-brief.is-empty {
    color: var(--text-muted);
    font-size: 0.71875rem;
  }

  .brief-ai-mark {
    display: inline-flex;
    width: 11px;
    height: 11px;
    color: var(--brand-primary);
    vertical-align: -1px;
    margin-right: 4px;
  }

  .card-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid color-mix(in srgb, var(--border-subtle) 75%, transparent);
    min-width: 0;
  }

  .card-source {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .source-pill {
    white-space: nowrap;
    flex-shrink: 0;
  }

  .source-dot {
    color: var(--border-default);
    flex-shrink: 0;
  }

  .source-group {
    color: var(--color-estimated);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unanalyzed-dot {
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-secondary);
    color: var(--text-muted);
    font-size: 0.59375rem;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .provider-strip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .provider-chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 21px;
    height: 21px;
    padding: 3px;
    border: 1px solid transparent;
    border-radius: 5px;
    color: var(--p-color);
    background: var(--p-bg);
    cursor: pointer;
    transition: transform 120ms ease, opacity 120ms ease, border-color 120ms ease, filter 120ms ease;
  }

  .provider-chip:hover:not(:disabled) {
    transform: translateY(-1px);
    border-color: var(--p-color);
    opacity: 1;
    filter: none;
  }

  .provider-chip.inactive {
    opacity: 0.28;
    filter: grayscale(1);
    background: var(--bg-secondary);
  }

  .provider-chip.focused {
    border-color: var(--p-color);
  }

  .provider-chip:disabled {
    cursor: default;
  }
</style>
