<script lang="ts">
  import { icons } from './icons';
  import { ALL_PROVIDERS } from './providerBadges';
  import type { Provider } from './agentCustomizationEntries';
  import {
    formatServerSummary,
    getMcpDeployment,
    isMcpEnabledInScope,
    transportBadgeLabel,
    type McpLibraryItem,
    type McpProviderStatus,
  } from './mcpForm';

  export let item: McpLibraryItem;
  export let providerScope: 'all' | Provider = 'all';
  export let providerStatuses: readonly McpProviderStatus[] = [];
  export let multiSelect = false;
  export let selected = false;
  export let busy = false;
  export let managed = true;
  export let onOpen: (item: McpLibraryItem) => void = () => {};
  export let onMenu: (item: McpLibraryItem, event: MouseEvent | KeyboardEvent) => void = () => {};
  export let onToggleEnabled: (item: McpLibraryItem) => void = () => {};
  export let onToggleProvider: (item: McpLibraryItem, provider: Provider) => void = () => {};
  export let onToggleSelect: (key: string) => void = () => {};

  $: scopeEnabled = isMcpEnabledInScope(item, providerScope);
  $: summary = formatServerSummary(
    providerScope !== 'all'
      ? (getMcpDeployment(item, providerScope)?.entry ?? item.canonical)
      : item.canonical,
  );
  $: deployedCount = item.deployments.length;

  function statusFor(provider: Provider): McpProviderStatus | undefined {
    return providerStatuses.find((s) => s.provider === provider);
  }

  function handleRowClick() {
    if (multiSelect) {
      onToggleSelect(item.key);
    } else {
      onOpen(item);
    }
  }
</script>

<div
  class="mcp-row"
  class:is-selected={multiSelect && selected}
  class:is-disabled={!scopeEnabled}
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
    <span class="transport-badge">{transportBadgeLabel(item.canonical.transport)}</span>
    {#if item.hasDivergence}
      <span class="divergence-badge" title="不同工具中的配置存在差异">差异</span>
    {/if}
  </div>

  <div class="row-summary-col mono" title={summary}>
    {summary}
  </div>

  <div class="row-meta-col">
    <div class="provider-strip" aria-label="快速切换各工具启用状态">
      {#each ALL_PROVIDERS as p (p.id)}
        {@const st = statusFor(p.id)}
        {@const dep = getMcpDeployment(item, p.id)}
        {@const ready = Boolean(st?.ready)}
        {@const isOn = Boolean(dep?.enabled)}
        {@const isDeployed = Boolean(dep)}
        <button
          type="button"
          class="provider-chip"
          class:inactive={!isOn}
          class:deployed-off={isDeployed && !isOn}
          class:undeployed={!isDeployed}
          class:focused={providerScope === p.id}
          style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
          disabled={!managed || busy || !ready}
          aria-pressed={isOn}
          title={!ready
            ? `${p.label}：${st?.error || (st?.installed ? '未初始化' : '未安装')}`
            : isOn
              ? `${p.label}：已启用 · 点击停用`
              : isDeployed
                ? `${p.label}：已停用（保留配置）· 点击启用`
                : `${p.label}：未配置 · 点击部署并启用`}
          onclick={(e) => {
            e.stopPropagation();
            if (managed && ready) onToggleProvider(item, p.id);
          }}
        >
          {@html p.icon}
        </button>
      {/each}
    </div>

    {#if !multiSelect && managed}
      <button
        type="button"
        class="mcp-switch"
        role="switch"
        aria-checked={scopeEnabled}
        aria-label={scopeEnabled ? `停用 ${item.name}` : `启用 ${item.name}`}
        title={providerScope === 'all'
          ? scopeEnabled
            ? '在所有已配置工具中停用'
            : deployedCount > 0
              ? '在已配置工具中启用'
              : '部署并启用到全部工具'
          : undefined}
        disabled={busy || !providerStatuses.some((s) => s.ready)}
        onclick={(e) => {
          e.stopPropagation();
          onToggleEnabled(item);
        }}
      >
        <span></span>
      </button>
    {/if}
    {#if !multiSelect}
      <button
        type="button"
        class="row-action-btn"
        title="更多操作"
        aria-label={`${item.name} 更多操作`}
        aria-haspopup="menu"
        onclick={(event) => {
          event.stopPropagation();
          onMenu(item, event);
        }}
      >
        <span class="btn-glyph">{@html icons.more}</span>
      </button>
    {/if}
  </div>
</div>

<style>
  .mcp-row {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 9px 14px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    cursor: pointer;
    overflow: hidden;
    transition: border-color var(--transition-fast), background-color var(--transition-fast), opacity var(--transition-fast);
  }

  .mcp-row:hover {
    border-color: var(--brand-border);
    background: var(--bg-card-hover);
  }

  .mcp-row.is-selected {
    border-color: var(--brand-primary);
    background: color-mix(in srgb, var(--brand-subtle) 55%, var(--bg-card));
  }

  .mcp-row.is-disabled {
    opacity: 0.84;
  }

  .row-name-col {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 220px;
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
  }

  .transport-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    font-size: 0.625rem;
    font-weight: 600;
    line-height: 1.1;
    color: var(--brand-text, var(--brand-primary));
    background: var(--brand-subtle);
    border: 1px solid var(--brand-border);
    flex-shrink: 0;
  }

  .divergence-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    font-size: 0.625rem;
    font-weight: 600;
    line-height: 1.1;
    color: var(--color-estimated);
    background: var(--color-estimated-bg);
    border: 1px solid var(--color-estimated-border);
    flex-shrink: 0;
  }

  .row-summary-col {
    flex: 1;
    min-width: 0;
    font-size: 0.71875rem;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-meta-col {
    display: inline-flex;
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

  .provider-chip.inactive.deployed-off {
    opacity: 0.52;
    filter: grayscale(0.4);
    border: 1px dashed var(--border-default);
    background: var(--bg-secondary);
  }

  .provider-chip.inactive.undeployed {
    opacity: 0.24;
    filter: grayscale(1);
    background: var(--bg-secondary);
  }

  .provider-chip.focused {
    border-color: var(--p-color);
  }

  .provider-chip:disabled {
    cursor: not-allowed;
  }

  .provider-chip :global(svg),
  .btn-glyph :global(svg) {
    width: 100%;
    height: 100%;
  }

  .mcp-switch {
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

  .mcp-switch span {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.16);
    transition: transform 150ms ease;
  }

  .mcp-switch[aria-checked='true'] {
    background: #22c55e;
  }

  .mcp-switch[aria-checked='true'] span {
    transform: translateX(14px);
  }

  .mcp-switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .row-action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .row-action-btn:hover {
    background: var(--bg-secondary);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .btn-glyph {
    display: inline-flex;
    width: 13px;
    height: 13px;
  }

  @media (max-width: 780px) {
    .mcp-row {
      flex-wrap: wrap;
      gap: 8px;
    }

    .row-name-col {
      width: auto;
      flex: 1 1 160px;
    }

    .row-summary-col {
      order: 3;
      flex: 1 1 100%;
    }
  }
</style>
