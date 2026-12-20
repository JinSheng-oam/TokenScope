<script lang="ts">
  import { icons } from "./icons";

  type Tab = 'overview' | 'devices' | 'tools' | 'models' | 'pricing' | 'sessions' | 'projects' | 'quota' | 'settings' | 'customizations' | 'shared-instruction' | 'mcp';
  type NavItem = { id: Tab; label: string; iconKey: keyof typeof icons };

  export let monitoringItems: NavItem[];
  export let toolboxItems: NavItem[];
  export let showAgentToolbox = true;
  export let displayedTab: Tab;
  export let exhaustedQuotaCount = 0;
  export let warningQuotaCount = 0;
  export let onSelectTab: (tab: Tab) => void | Promise<void>;

  let toolboxOpen = false;

  $: activeToolboxItem = toolboxItems.find((item) => item.id === displayedTab) ?? null;

  function chooseToolboxItem(tab: Tab) {
    toolboxOpen = false;
    void onSelectTab(tab);
  }
</script>

<svelte:window
  onmousedown={(e) => {
    if (toolboxOpen && !(e.target as Element | null)?.closest(".top-nav-toolbox-wrap")) {
      toolboxOpen = false;
    }
  }}
  onkeydown={(e) => {
    if (e.key === "Escape" && toolboxOpen) {
      toolboxOpen = false;
    }
  }}
/>

<nav class="top-nav-pill" aria-label="主导航">
  {#each monitoringItems as item (item.id)}
    {@const isActive = displayedTab === item.id}
    <button
      type="button"
      class="top-nav-item"
      class:active={isActive}
      aria-current={isActive ? "page" : undefined}
      onclick={() => {
        toolboxOpen = false;
        void onSelectTab(item.id);
      }}
    >
      {#if isActive}
        <span class="top-nav-active-dot" aria-hidden="true"></span>
      {/if}
      <span>{item.label}</span>
      {#if item.id === "quota" && exhaustedQuotaCount > 0}
        <span class="top-nav-badge alert" title={`${exhaustedQuotaCount} 个额度池已耗尽`}>{exhaustedQuotaCount}</span>
      {:else if item.id === "quota" && warningQuotaCount > 0}
        <span class="top-nav-badge warn" title={`${warningQuotaCount} 个额度池即将用尽`}>{warningQuotaCount}</span>
      {/if}
    </button>
  {/each}

  {#if showAgentToolbox && toolboxItems.length > 0}
    <div class="top-nav-toolbox-wrap">
      <button
        type="button"
        class="top-nav-item top-nav-toolbox-btn"
        class:active={Boolean(activeToolboxItem)}
        class:open={toolboxOpen}
        aria-haspopup="menu"
        aria-expanded={toolboxOpen}
        onclick={() => (toolboxOpen = !toolboxOpen)}
      >
        {#if activeToolboxItem}
          <span class="top-nav-active-dot" aria-hidden="true"></span>
        {/if}
        <span>{activeToolboxItem ? activeToolboxItem.label : "Agent 配置箱"}</span>
        <svg class="top-nav-chevron" class:rotated={toolboxOpen} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <polyline points="6 9 12 15 18 9" />
        </svg>
      </button>

      {#if toolboxOpen}
        <div class="top-nav-dropdown" role="menu" aria-label="Agent 配置工具箱">
          {#each toolboxItems as item (item.id)}
            {@const isSubActive = displayedTab === item.id}
            <button
              type="button"
              class="top-nav-dropdown-item"
              class:active={isSubActive}
              role="menuitem"
              aria-current={isSubActive ? "page" : undefined}
              onclick={() => chooseToolboxItem(item.id)}
            >
              <span class="top-nav-dropdown-icon" aria-hidden="true">{@html icons[item.iconKey]}</span>
              <span>{item.label}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</nav>
