<script lang="ts">
  import { icons } from './icons';
  import { ALL_PROVIDERS } from './providerBadges';
  import type { Provider } from './agentCustomizationEntries';
  import {
    deriveCardBrief,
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
  $: isUpdateError = updateState?.status === 'error';
  $: updateErrorLabel = updateState?.failedPhase === 'update' ? '更新失败' : '检查失败';
  $: groupTag =
    item.source.source_group && item.source.source_group !== '未分类' && item.source.source_group !== '内置技能'
      ? item.source.source_group
      : 'Default';

  function handleRowClick() {
    if (multiSelect) {
      onToggleSelect(item.key);
    } else {
      onOpen(item);
    }
  }
</script>

<div
  class="skill-row"
  class:is-selected={multiSelect && selected}
  class:is-disabled={!scopeEnabled}
  class:is-analyzing={isRunning || isUpdating}
  class:is-failed={isFailed}
  role="button"
  tabindex="0"
  aria-haspopup="menu"
  oncontextmenu={(event) => onMenu(item, event)}
  onclick={handleRowClick}
  onkeydown={(e) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      onMenu(item, e);
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      handleRowClick();
    }
  }}
>
  <div class="row-name-col">
    {#if multiSelect}
      <input
        type="checkbox"
        class="select-box"
        checked={selected}
        aria-label={`选择 ${item.name}`}
        onclick={(e) => e.stopPropagation()}
        onchange={() => onToggleSelect(item.key)}
      />
    {:else}
      <span class="status-dot" class:enabled={scopeEnabled}></span>
    {/if}
    <strong class="row-name" title={item.name}>{item.name}</strong>
    {#if hasUpdate}
      <button
        type="button"
        class="update-badge-btn"
        disabled={isUpdating || busy}
        title="检测到新版本，点击更新"
        onclick={(e) => {
          e.stopPropagation();
          onUpdateSingle(item);
        }}
      >
        可更新
      </button>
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
    {/if}
  </div>

  <div class="row-brief-col" title={brief.text || undefined}>
    {#if isRunning}
      <span class="row-state running">
        {batchState?.status === 'retrying'
          ? `重试 ${batchState.attempt}/${batchState.maxRetries}…`
          : 'AI 分析中…'}
      </span>
    {:else if isQueued}
      <span class="row-state queued">排队中</span>
    {:else if isFailed}
      <span class="row-state failed" title={batchState?.error}>分析失败</span>
    {:else if isUpdateError}
      <span class="row-state failed row-update-error" title={updateState?.detail}>{updateState?.detail ?? updateErrorLabel}</span>
    {:else if brief.isAi}
      <span class="brief-ai-mark" title="AI 智能分析简介">{@html icons.sparkle}</span>
    {/if}
    <span class="row-brief-text" class:is-ai={brief.isAi}>
      {brief.text || '暂无简介'}
    </span>
  </div>

  <div class="row-meta-col">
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

    <div
      class="row-source-col"
      title={lastUpdatedAt ? `${sourceTypeLabel(item.source.source_type)} · ${groupTag} · 上次更新 ${formatSkillUpdateTime(lastUpdatedAt)}` : `${sourceTypeLabel(item.source.source_type)} · ${groupTag}`}
    >
      <span class="row-source">{sourceTypeLabel(item.source.source_type)}</span>
      <span class="row-group">{groupTag}</span>
    </div>

    {#if (managed || item.builtin) && analyzable && !multiSelect}
      <button
        type="button"
        class="row-ai-btn"
        class:failed={isFailed}
        disabled={isRunning || isQueued}
        title={isFailed ? `重试分析：${batchState?.error ?? ''}` : item.summary ? '重新 AI 分析' : 'AI 分析'}
        onclick={(e) => {
          e.stopPropagation();
          onAnalyzeSingle(item);
        }}
      >
        <span class="ai-icon" class:spin={isRunning}>{@html icons.sparkle}</span>
      </button>
    {/if}

    {#if !multiSelect && managed && !item.builtin}
      <button
        type="button"
        class="skill-switch"
        role="switch"
        aria-checked={scopeEnabled}
        aria-label={scopeEnabled ? `禁用 ${item.name}` : `启用 ${item.name}`}
        disabled={busy || !installedProviders.length}
        onclick={(e) => {
          e.stopPropagation();
          onToggleEnabled(item);
        }}
      >
        <span></span>
      </button>
    {:else if !multiSelect && item.builtin}
      <span class="builtin-tag">内置</span>
    {/if}
    {#if !multiSelect}
      <button type="button" class="row-ai-btn menu-trigger" title="更多操作"
        aria-label={`${item.name} 更多操作`} aria-haspopup="menu"
        onclick={(event) => { event.stopPropagation(); onMenu(item, event); }}>
        <span class="ai-icon">{@html icons.more}</span>
      </button>
    {/if}
  </div>
</div>

<style>
  .skill-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 9px 14px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    cursor: pointer;
    overflow: hidden;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
  }

  .skill-row:hover {
    border-color: var(--brand-border);
    background: var(--bg-card-hover);
  }

  .skill-row.is-selected {
    border-color: var(--brand-primary);
    background: color-mix(in srgb, var(--brand-subtle) 55%, var(--bg-card));
  }

  .skill-row.is-disabled {
    opacity: 0.82;
  }

  .skill-row.is-failed {
    border-color: var(--color-danger-border);
  }

  .skill-row.is-analyzing::after {
    content: '';
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: linear-gradient(90deg, transparent 20%, rgba(79, 91, 213, 0.1) 50%, transparent 80%);
    animation: row-sweep 1.4s linear infinite;
  }

  @keyframes row-sweep {
    0% { transform: translateX(-100%); }
    100% { transform: translateX(100%); }
  }

  .row-name-col {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 210px;
    flex-shrink: 0;
    min-width: 0;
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

  .select-box {
    width: 15px;
    height: 15px;
    accent-color: var(--brand-primary);
    cursor: pointer;
    flex-shrink: 0;
  }

  .row-name {
    font-size: 0.78125rem;
    font-weight: 650;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
  }

  .update-badge-btn {
    height: 17px;
    padding: 0 5px;
    border: 1px solid var(--color-exact-border);
    border-radius: 999px;
    background: var(--color-exact-bg);
    color: var(--color-exact);
    font: inherit;
    font-size: 0.59375rem;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .update-badge-btn.is-error {
    border-color: var(--color-danger-border);
    background: var(--color-danger-bg);
    color: var(--color-danger);
  }

  .row-update-error {
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-brief-col {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .row-state {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 0.625rem;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .row-state.running {
    background: var(--brand-subtle);
    color: var(--brand-strong);
  }

  .row-state.queued {
    background: var(--bg-secondary);
    color: var(--text-muted);
  }

  .row-state.failed {
    background: var(--color-danger-bg);
    color: var(--color-danger);
  }

  .brief-ai-mark {
    display: inline-flex;
    width: 11px;
    height: 11px;
    color: var(--brand-primary);
    flex-shrink: 0;
  }

  .brief-ai-mark :global(svg),
  .provider-chip :global(svg),
  .ai-icon :global(svg) {
    width: 100%;
    height: 100%;
  }

  .row-brief-text {
    font-size: 0.75rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
  }

  .row-brief-text.is-ai {
    color: var(--text-primary);
  }

  .row-meta-col {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .provider-strip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .provider-chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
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

  .row-source-col {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    width: 152px;
    flex-shrink: 0;
    min-width: 0;
  }

  .row-source {
    font-size: 0.6875rem;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .row-group {
    font-size: 0.6875rem;
    color: var(--color-estimated);
    font-weight: 500;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
  }

  .row-ai-btn {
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
  }

  .row-ai-btn:hover:not(:disabled) {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .row-ai-btn.failed {
    color: var(--color-danger);
    background: var(--color-danger-bg);
  }
  .menu-trigger { color: var(--text-secondary); }

  .ai-icon {
    display: inline-flex;
    width: 13px;
    height: 13px;
  }

  .ai-icon.spin {
    animation: spin 1.1s linear infinite;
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

  .builtin-tag {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 0.625rem;
    color: var(--text-muted);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
  }

  @media (max-width: 1080px) {
    .row-source-col {
      display: none;
    }
    .row-name-col {
      width: 185px;
    }
  }

  @media (max-width: 820px) {
    .skill-row {
      flex-wrap: wrap;
      padding: 8px 10px;
      gap: 6px 10px;
    }
    .row-name-col {
      width: auto;
      flex: 1 1 140px;
    }
    .row-meta-col {
      gap: 6px;
      margin-left: auto;
    }
    .provider-chip {
      width: 18px;
      height: 18px;
      padding: 2px;
    }
  }
</style>
