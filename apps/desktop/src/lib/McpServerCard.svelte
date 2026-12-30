<script lang="ts">
  import { icons } from './icons';
  import { ALL_MCP_PROVIDERS } from './providerBadges';
  import {
    formatServerSummary,
    getMcpDeployment,
    isMcpEnabledInScope,
    transportBadgeLabel,
    type McpLibraryItem,
    type McpProvider,
    type McpProviderStatus,
  } from './mcpForm';

  export let item: McpLibraryItem;
  export let providerScope: 'all' | McpProvider = 'all';
  export let providerStatuses: readonly McpProviderStatus[] = [];
  export let multiSelect = false;
  export let selected = false;
  export let busy = false;
  export let managed = true;
  export let onOpen: (item: McpLibraryItem) => void = () => {};
  export let onMenu: (item: McpLibraryItem, event: MouseEvent | KeyboardEvent) => void = () => {};
  export let onToggleEnabled: (item: McpLibraryItem) => void = () => {};
  export let onToggleProvider: (item: McpLibraryItem, provider: McpProvider) => void = () => {};
  export let onToggleSelect: (key: string) => void = () => {};

  $: scopeEnabled = isMcpEnabledInScope(item, providerScope);
  $: summary = formatServerSummary(
    providerScope !== 'all'
      ? (getMcpDeployment(item, providerScope)?.entry ?? item.canonical)
      : item.canonical,
  );
  $: envCount = Object.keys(item.canonical.env ?? {}).length;
  $: headerCount = Object.keys(item.canonical.headers ?? {}).length;
  $: enabledCount = item.deployments.filter((d) => d.enabled).length;
  $: deployedCount = item.deployments.length;

  function statusFor(provider: McpProvider): McpProviderStatus | undefined {
    return providerStatuses.find((s) => s.provider === provider);
  }

  function handleCardClick() {
    if (multiSelect) {
      onToggleSelect(item.key);
    } else {
      onOpen(item);
    }
  }
</script>

<div
  class="mcp-card"
  class:is-selected={multiSelect && selected}
  class:is-disabled={!scopeEnabled}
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
      <span class="transport-badge">{transportBadgeLabel(item.canonical.transport)}</span>
      {#if item.hasDivergence}
        <span class="divergence-badge" title="不同工具中的配置参数不一致，点击查看或统一同步">有差异</span>
      {/if}
    </div>

    <div class="card-head-right">
      {#if multiSelect}
        <input
          type="checkbox"
          class="select-box"
          checked={selected}
          aria-label={`选择 ${item.name}`}
          onclick={(e) => e.stopPropagation()}
          onchange={() => onToggleSelect(item.key)}
        />
      {:else if managed}
        <button
          type="button"
          class="mcp-switch"
          role="switch"
          aria-checked={scopeEnabled}
          aria-label={scopeEnabled ? `停用 ${item.name}` : `启用 ${item.name}`}
          title={providerScope === 'all'
            ? scopeEnabled
              ? '在所有已配置工具中停用（保留配置）'
              : deployedCount > 0
                ? '在已配置工具中启用此 MCP'
                : '部署并启用到所有已安装工具'
            : scopeEnabled
              ? `在当前工具中停用 ${item.name}`
              : getMcpDeployment(item, providerScope)
                ? `在当前工具中启用 ${item.name}`
                : `部署并启用 ${item.name} 到当前工具`}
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
          class="card-action-btn"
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

  <div class="card-body">
    <p class="card-summary mono" title={summary}>{summary}</p>
    {#if envCount > 0 || headerCount > 0 || item.inCentral}
      <div class="card-meta-tags">
        {#if item.inCentral}
          <span class="meta-tag central" title="已保存至本机统一库，停用或移除部署时不会丢失模板">统一库</span>
        {/if}
        {#if envCount > 0}
          <span class="meta-tag">{envCount} 环境变量</span>
        {/if}
        {#if headerCount > 0}
          <span class="meta-tag">{headerCount} 请求头</span>
        {/if}
      </div>
    {/if}
  </div>

  <div class="card-foot">
    <div class="deploy-summary">
      {#if deployedCount === 0}
        <span class="muted">仅统一库模板</span>
      {:else}
        <span>已启用 {enabledCount}/{deployedCount} 工具</span>
      {/if}
    </div>

    <div class="provider-strip" aria-label="快速切换各工具启用状态">
      {#each ALL_MCP_PROVIDERS as p (p.id)}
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
          class:diverged={Boolean(dep?.differsFromCanonical)}
          style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
          disabled={!managed || busy || !ready}
          aria-pressed={isOn}
          title={!ready
            ? `${p.label}：${st?.error || (st?.installed ? '未初始化' : '未安装')}`
            : isOn
              ? `${p.label}：已启用 · 点击停用${dep?.differsFromCanonical ? '（配置有差异）' : ''}`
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
  </div>
</div>

<style>
  .mcp-card {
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
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast);
    min-height: 120px;
  }

  .mcp-card:hover {
    border-color: var(--brand-border);
    box-shadow: 0 4px 14px rgba(15, 23, 42, 0.06);
  }

  .mcp-card:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 1px;
  }

  .mcp-card.is-selected {
    border-color: var(--brand-primary);
    background: color-mix(in srgb, var(--brand-subtle) 55%, var(--bg-card));
  }

  .mcp-card.is-disabled {
    opacity: 0.84;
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

  .card-head-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .select-box {
    width: 16px;
    height: 16px;
    accent-color: var(--brand-primary);
    cursor: pointer;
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

  .card-action-btn {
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
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .card-action-btn:hover {
    background: var(--bg-secondary);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .btn-glyph {
    display: inline-flex;
    width: 13px;
    height: 13px;
  }

  .btn-glyph :global(svg),
  .provider-chip :global(svg) {
    width: 100%;
    height: 100%;
  }

  .card-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .card-summary {
    margin: 0;
    font-size: 0.71875rem;
    line-height: 1.45;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-all;
  }

  .card-meta-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .meta-tag {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.625rem;
  }

  .meta-tag.central {
    color: var(--brand-text);
    background: color-mix(in srgb, var(--brand-subtle) 65%, var(--bg-card));
    border-color: var(--brand-border);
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

  .deploy-summary {
    font-size: 0.6875rem;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .deploy-summary .muted {
    color: var(--text-muted);
  }

  .provider-strip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .provider-chip {
    position: relative;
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

  .provider-chip.diverged::after {
    content: '';
    position: absolute;
    top: 1px;
    right: 1px;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--color-estimated);
  }

  .provider-chip:disabled {
    cursor: not-allowed;
  }
</style>
