<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onDestroy, onMount, tick } from 'svelte';
  import AgentMcpConfig from './AgentMcpConfig.svelte';
  import McpServerCard from './McpServerCard.svelte';
  import McpServerEditor from './McpServerEditor.svelte';
  import McpServerRow from './McpServerRow.svelte';
  import OperationToast from './OperationToast.svelte';
  import SkillContextMenu from './SkillContextMenu.svelte';
  import { copyToClipboard } from './clipboardCopy';
  import { confirmDialog } from './dialogStore';
  import { icons } from './icons';
  import { ALL_MCP_PROVIDERS, MCP_PROVIDER_BADGE_MAP } from './providerBadges';
  import {
    filterMcpItems,
    getMcpDeployment,
    isMcpEnabledInScope,
    isMcpManaged,
    isMcpProviderDeployed,
    readMcpManagement,
    saveMcpManagement,
    serverEntryToJsonSnippet,
    type McpBatchImportResult,
    type McpFilterState,
    type McpLibrary,
    type McpLibraryItem,
    type McpManagement,
    type McpProvider,
    type McpProviderStatus,
    type McpServerEntry,
    type McpTransportFilter,
    type McpViewMode,
  } from './mcpForm';

  let {
    runtimeAvailable,
    dirty = $bindable(false),
  }: {
    runtimeAvailable: boolean;
    dirty?: boolean;
  } = $props();

  const VIEW_STORAGE_KEY = 'tokenscope:mcp-library-view';
  const rawProviders: { id: McpProvider; label: string }[] = [
    { id: 'codex', label: 'Codex' },
    { id: 'claude', label: 'Claude Code' },
    { id: 'claude-desktop', label: 'Claude Desktop' },
    { id: 'antigravity', label: 'Antigravity' },
    { id: 'pi', label: 'Pi Agent' },
    { id: 'deepseek', label: 'DeepSeek Harness' },
  ];

  let library = $state<McpLibrary | null>(null);
  let loading = $state(false);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let refreshGeneration = 0;
  let destroyed = false;

  let deepseekProfile = $state<'desktop' | 'web'>('desktop');
  let viewMode = $state<McpViewMode>('grid');
  let management = $state<McpManagement>(readMcpManagement());
  let managementView = $state<'managed' | 'unmanaged'>('managed');

  let filter = $state<McpFilterState>({
    query: '',
    status: 'all',
    transport: 'all',
    onlyDivergent: false,
    provider: 'all',
  });

  let filterDisclosure = $state<HTMLDetailsElement | undefined>(undefined);
  let filterSummary = $state<HTMLElement | undefined>(undefined);

  // Sub-views & overlays
  let panelMode = $state<'none' | 'create' | 'edit' | 'batch-import'>('none');
  let editingItemKey = $state<string | null>(null);
  let initialEditScope = $state<'unified' | McpProvider>('unified');
  let editorDirty = $state(false);

  let rawMode = $state(false);
  let rawProvider = $state<McpProvider>('codex');
  let rawDirty = $state(false);

  // Multi-select
  let multiSelect = $state(false);
  let selectedKeys = $state(new Set<string>());
  let bulkTargetProviders = $state(new Set<McpProvider>(ALL_MCP_PROVIDERS.map((p) => p.id)));

  // Context menu
  let context = $state<{ key: string; x: number; y: number; origin: HTMLElement } | null>(null);

  let allItems = $derived(library?.items ?? []);
  let providerStatuses = $derived<McpProviderStatus[]>(library?.providers ?? []);
  let readyProviders = $derived(providerStatuses.filter((p) => p.ready).map((p) => p.provider));
  let managedItems = $derived(allItems.filter((item) => isMcpManaged(item, management)));
  let unmanagedItems = $derived(allItems.filter((item) => !isMcpManaged(item, management)));
  let scopedListBase = $derived(managementView === 'managed' ? managedItems : unmanagedItems);
  let filteredItems = $derived(filterMcpItems(scopedListBase, filter));
  let totalCount = $derived(scopedListBase.length);
  let divergentCount = $derived(scopedListBase.filter((item) => item.hasDivergence).length);
  let activeFilterCount = $derived(
    Number(filter.status !== 'all') +
      Number(filter.transport !== 'all') +
      Number(filter.onlyDivergent),
  );
  let activeProviderLabel = $derived(
    filter.provider === 'all'
      ? ''
      : (MCP_PROVIDER_BADGE_MAP[filter.provider]?.label ?? filter.provider),
  );
  let scopedProviderStatus = $derived(
    filter.provider === 'all'
      ? undefined
      : providerStatuses.find((p) => p.provider === filter.provider),
  );
  let editingItem = $derived(
    editingItemKey ? allItems.find((item) => item.key === editingItemKey) ?? null : null,
  );
  let contextItem = $derived(
    context ? allItems.find((item) => item.key === context?.key) : undefined,
  );

  $effect(() => {
    dirty = rawMode ? rawDirty : editorDirty;
  });

  function loadViewPrefs() {
    try {
      const raw = localStorage.getItem(VIEW_STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as { viewMode?: McpViewMode };
      if (parsed.viewMode === 'grid' || parsed.viewMode === 'list') {
        viewMode = parsed.viewMode;
      }
    } catch {
      // ignore
    }
  }

  function persistViewPrefs() {
    try {
      localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify({ viewMode }));
    } catch {
      // ignore
    }
  }

  function closeFiltersOnOutsidePress(event: PointerEvent) {
    if (
      filterDisclosure?.open &&
      event.target instanceof Node &&
      !filterDisclosure.contains(event.target)
    ) {
      filterDisclosure.open = false;
    }
  }

  function closeFiltersOnEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !filterDisclosure?.open || event.defaultPrevented) return;
    if (event.target instanceof Node && filterDisclosure.contains(event.target)) {
      event.preventDefault();
      filterSummary?.focus();
    }
    filterDisclosure.open = false;
  }

  async function refresh() {
    if (!runtimeAvailable) return;
    const generation = ++refreshGeneration;
    loading = true;
    error = '';
    try {
      const next = await invoke<McpLibrary>('list_mcp_library', {
        profile: deepseekProfile,
      });
      if (generation !== refreshGeneration || destroyed) return;
      library = next;
      const existing = new Set(next.items.map((item) => item.key));
      const nextSelected = new Set<string>();
      for (const k of selectedKeys) {
        if (existing.has(k)) nextSelected.add(k);
      }
      selectedKeys = nextSelected;
      if (editingItemKey && !existing.has(editingItemKey)) {
        editingItemKey = null;
        if (panelMode === 'edit') panelMode = 'none';
      }
    } catch (e) {
      if (generation === refreshGeneration && !destroyed) {
        error = String(e);
      }
    } finally {
      if (generation === refreshGeneration && !destroyed) {
        loading = false;
      }
    }
  }

  async function confirmDiscardEditor(): Promise<boolean> {
    if (!editorDirty) return true;
    return confirmDialog({
      title: '未保存的 MCP 修改',
      message: '当前 MCP 编辑表单有未保存修改，确定放弃？',
      confirmText: '放弃修改',
    });
  }

  async function confirmDiscardRaw(): Promise<boolean> {
    if (!rawDirty) return true;
    return confirmDialog({
      title: '未保存的源码修改',
      message: '当前源码编辑区有未保存修改，确定放弃并离开？',
      confirmText: '放弃修改',
    });
  }

  async function enterRawMode(target?: McpProvider) {
    if (panelMode !== 'none' && !(await confirmDiscardEditor())) return;
    panelMode = 'none';
    editingItemKey = null;
    editorDirty = false;
    rawProvider =
      target ??
      (filter.provider !== 'all' ? filter.provider : (readyProviders[0] ?? 'codex'));
    rawDirty = false;
    rawMode = true;
  }

  async function exitRawMode() {
    if (!(await confirmDiscardRaw())) return;
    rawDirty = false;
    rawMode = false;
    void refresh();
  }

  async function switchRawProvider(next: McpProvider) {
    if (rawProvider === next) return;
    if (!(await confirmDiscardRaw())) return;
    rawDirty = false;
    rawProvider = next;
  }

  async function switchDeepseekProfile(next: 'desktop' | 'web') {
    if (deepseekProfile === next || busy) return;
    deepseekProfile = next;
    await refresh();
  }

  function updateManagement(keys: string[], include: boolean) {
    const next = new Map(management);
    for (const k of keys) next.set(k, include);
    saveMcpManagement(next);
    management = next;
    selectedKeys = new Set([...selectedKeys].filter((k) => !keys.includes(k)));
  }

  function toggleManagement(item: McpLibraryItem) {
    if (busy) return;
    const include = !isMcpManaged(item, management);
    updateManagement([item.key], include);
    notice = include ? `已将「${item.name}」纳入统一管理。` : `已将「${item.name}」移出统一管理。`;
  }

  function changeManagementView(view: 'managed' | 'unmanaged') {
    managementView = view;
    exitMultiSelect();
    filter = { ...filter, status: 'all', transport: 'all', onlyDivergent: false };
  }

  function statusFor(provider: McpProvider): McpProviderStatus | undefined {
    return providerStatuses.find((s) => s.provider === provider);
  }

  async function toggleProviderEnabled(item: McpLibraryItem, targetProvider: McpProvider) {
    if (busy || !isMcpManaged(item, management)) return;
    const st = statusFor(targetProvider);
    if (!st?.ready) return;
    const deployed = isMcpProviderDeployed(item, targetProvider);
    const currentlyOn = item.deployments.some((d) => d.provider === targetProvider && d.enabled);
    const nextEnabled = !currentlyOn;
    busy = true;
    error = '';
    notice = '';
    try {
      library = await invoke<McpLibrary>('set_mcp_provider_enabled', {
        name: item.name,
        sourceEntry: item.canonical,
        targetProvider,
        profile: deepseekProfile,
        enabled: nextEnabled,
      });
      const label = MCP_PROVIDER_BADGE_MAP[targetProvider].label;
      if (!deployed && nextEnabled) {
        notice = `已将「${item.name}」部署并启用到 ${label}。`;
      } else {
        notice = `已在 ${label} ${nextEnabled ? '启用' : '停用'}「${item.name}」。`;
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function toggleCardEnabled(item: McpLibraryItem) {
    if (busy || !isMcpManaged(item, management) || !readyProviders.length) return;
    if (filter.provider !== 'all') {
      await toggleProviderEnabled(item, filter.provider);
      return;
    }

    const nextEnabled = !item.enabled;
    busy = true;
    error = '';
    notice = '';
    try {
      library = await invoke<McpLibrary>('set_mcp_all_enabled', {
        name: item.name,
        sourceEntry: item.canonical,
        targetProviders: readyProviders,
        profile: deepseekProfile,
        enabled: nextEnabled,
      });
      notice = `已${nextEnabled ? '启用' : '停用'}「${item.name}」。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function handleSaveSingle(payload: {
    originalName: string | null;
    entry: McpServerEntry;
    targetProviders: McpProvider[];
    removeFromProviders: McpProvider[];
    providerStates: Record<string, boolean>;
    saveToCentral: boolean;
  }) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      library = await invoke<McpLibrary>('save_mcp_library_server', {
        originalName: payload.originalName,
        entry: payload.entry,
        targetProviders: payload.targetProviders,
        removeFromProviders: payload.removeFromProviders,
        providerStates: payload.providerStates,
        profile: deepseekProfile,
        saveToCentral: payload.saveToCentral,
      });
      const key = `mcp:${payload.entry.name.toLowerCase()}`;
      if (payload.originalName && payload.originalName.toLowerCase() !== payload.entry.name.toLowerCase()) {
        const next = new Map(management);
        next.delete(`mcp:${payload.originalName.toLowerCase()}`);
        next.set(key, true);
        saveMcpManagement(next);
        management = next;
      } else {
        updateManagement([key], true);
      }
      editorDirty = false;
      panelMode = 'none';
      editingItemKey = null;
      managementView = 'managed';
      notice = payload.targetProviders.length > 0
        ? `已保存「${payload.entry.name}」并同步到 ${payload.targetProviders.length} 个工具。`
        : `已保存「${payload.entry.name}」到统一库。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function handleSaveProvider(payload: {
    targetProvider: McpProvider;
    originalName: string | null;
    entry: McpServerEntry;
  }) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      library = await invoke<McpLibrary>('save_mcp_provider_server', {
        targetProvider: payload.targetProvider,
        originalName: payload.originalName,
        entry: payload.entry,
        profile: deepseekProfile,
      });
      const key = `mcp:${payload.entry.name.toLowerCase()}`;
      updateManagement([key], true);
      editorDirty = false;
      panelMode = 'none';
      editingItemKey = null;
      initialEditScope = 'unified';
      managementView = 'managed';
      notice = `已保存「${payload.entry.name}」在 ${MCP_PROVIDER_BADGE_MAP[payload.targetProvider].label} 的独立配置。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function handleImportBatch(payload: {
    entries: McpServerEntry[];
    targetProviders: McpProvider[];
    saveToCentral: boolean;
    overwriteExisting: boolean;
  }) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      const result = await invoke<McpBatchImportResult>('import_mcp_library_batch', {
        entries: payload.entries,
        targetProviders: payload.targetProviders,
        profile: deepseekProfile,
        saveToCentral: payload.saveToCentral,
        overwriteExisting: payload.overwriteExisting,
      });
      library = result.library;
      updateManagement(
        result.importedNames.map((n) => `mcp:${n.toLowerCase()}`),
        true,
      );
      editorDirty = false;
      panelMode = 'none';
      managementView = 'managed';
      const skipPart =
        result.skippedNames.length > 0
          ? `，跳过 ${result.skippedNames.length} 个同名项`
          : '';
      notice = `已批量导入 ${result.importedNames.length} 个 MCP 服务器${skipPart}。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function deleteServer(item: McpLibraryItem, explicitTargetProvider?: McpProvider) {
    if (busy) return;
    const scopedProvider =
      explicitTargetProvider ?? (filter.provider !== 'all' ? filter.provider : null);
    const scopeTarget = scopedProvider ? [scopedProvider] : readyProviders;
    const isSingleProviderOnly =
      scopedProvider !== null &&
      (item.inCentral || item.deployments.some((d) => d.provider !== scopedProvider));
    const scopedLabel = scopedProvider ? MCP_PROVIDER_BADGE_MAP[scopedProvider].label : '';
    const confirmed = await confirmDialog({
      title: isSingleProviderOnly
        ? `从 ${scopedLabel} 移除「${item.name}」？`
        : `删除 MCP「${item.name}」？`,
      message: isSingleProviderOnly
        ? `仅从 ${scopedLabel} 的配置中移除「${item.name}」，统一库和其他工具的部署会保留。`
        : `将从本机统一库及已部署的工具配置中彻底移除「${item.name}」。`,
      confirmText: isSingleProviderOnly ? '仅移除部署' : '删除服务器',
      tone: 'danger',
    });
    if (!confirmed) return;

    busy = true;
    error = '';
    notice = '';
    try {
      library = await invoke<McpLibrary>('delete_mcp_library_server', {
        name: item.name,
        targetProviders: scopeTarget,
        profile: deepseekProfile,
        deleteCentral: !isSingleProviderOnly,
      });
      if (!isSingleProviderOnly) {
        const next = new Map(management);
        next.delete(item.key);
        saveMcpManagement(next);
        management = next;
      }
      if (editingItemKey === item.key) {
        editorDirty = false;
        editingItemKey = null;
        initialEditScope = 'unified';
        panelMode = 'none';
      }
      notice = isSingleProviderOnly
        ? `已从 ${scopedLabel} 移除「${item.name}」。`
        : `已删除「${item.name}」。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function toggleSelectKey(key: string) {
    const next = new Set(selectedKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    selectedKeys = next;
  }

  function selectAllFiltered() {
    selectedKeys = new Set(filteredItems.map((i) => i.key));
  }

  function exitMultiSelect() {
    multiSelect = false;
    selectedKeys = new Set();
  }

  function toggleBulkTargetProvider(p: McpProvider) {
    const next = new Set(bulkTargetProviders);
    if (next.has(p)) next.delete(p);
    else next.add(p);
    bulkTargetProviders = next;
  }

  async function bulkApplyEnabled(enable: boolean) {
    if (busy || selectedKeys.size === 0) return;
    const targets =
      filter.provider !== 'all'
        ? [filter.provider]
        : readyProviders.filter((p) => bulkTargetProviders.has(p));
    if (targets.length === 0) {
      error = '请至少选择一个目标应用工具。';
      return;
    }
    const items = managedItems.filter((i) => selectedKeys.has(i.key));
    if (items.length === 0) return;

    busy = true;
    error = '';
    notice = '';
    try {
      for (const item of items) {
        library = await invoke<McpLibrary>('set_mcp_all_enabled', {
          name: item.name,
          sourceEntry: item.canonical,
          targetProviders: targets,
          profile: deepseekProfile,
          enabled: enable,
        });
      }
      notice = `已批量${enable ? '启用' : '停用'} ${items.length} 个 MCP 服务器。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function bulkDeleteSelected() {
    if (busy || selectedKeys.size === 0) return;
    const items = managedItems.filter((i) => selectedKeys.has(i.key));
    if (items.length === 0) return;
    const confirmed = await confirmDialog({
      title: `批量删除 ${items.length} 个 MCP？`,
      message: `将从统一库及所有已部署工具中移除选中的 ${items.length} 个 MCP 服务器，此操作不可撤销。`,
      confirmText: '全部删除',
      tone: 'danger',
    });
    if (!confirmed) return;

    busy = true;
    error = '';
    notice = '';
    try {
      for (const item of items) {
        library = await invoke<McpLibrary>('delete_mcp_library_server', {
          name: item.name,
          targetProviders: readyProviders,
          profile: deepseekProfile,
          deleteCentral: true,
        });
      }
      const next = new Map(management);
      for (const item of items) next.delete(item.key);
      saveMcpManagement(next);
      management = next;
      selectedKeys = new Set();
      notice = `已删除 ${items.length} 个 MCP 服务器。`;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function openCreateEditor() {
    error = '';
    notice = '';
    editingItemKey = null;
    initialEditScope = 'unified';
    panelMode = 'create';
  }

  function openEditEditor(item: McpLibraryItem, scope?: 'unified' | McpProvider) {
    error = '';
    notice = '';
    editingItemKey = item.key;
    if (scope) {
      initialEditScope = scope;
    } else if (filter.provider !== 'all' && readyProviders.includes(filter.provider)) {
      const filteredDep = getMcpDeployment(item, filter.provider);
      initialEditScope = filteredDep?.differsFromCanonical ? filter.provider : 'unified';
    } else {
      initialEditScope = 'unified';
    }
    panelMode = 'edit';
  }

  function openBatchImportEditor() {
    error = '';
    notice = '';
    editingItemKey = null;
    initialEditScope = 'unified';
    panelMode = 'batch-import';
  }

  async function closeEditor() {
    if (!(await confirmDiscardEditor())) return;
    editorDirty = false;
    panelMode = 'none';
    editingItemKey = null;
    initialEditScope = 'unified';
    error = '';
  }

  function openContextMenu(item: McpLibraryItem, event: MouseEvent | KeyboardEvent) {
    event.preventDefault();
    const origin = event.currentTarget as HTMLElement;
    const rect = origin.getBoundingClientRect();
    const usePointer =
      event instanceof MouseEvent &&
      event.type === 'contextmenu' &&
      (event.clientX !== 0 || event.clientY !== 0);
    context = {
      key: item.key,
      origin,
      x: usePointer ? event.clientX : rect.left,
      y: usePointer ? event.clientY : rect.bottom,
    };
  }

  function closeContextMenu(restoreFocus = false) {
    const origin = context?.origin;
    context = null;
    if (restoreFocus) void tick().then(() => origin?.focus());
  }

  async function copyServerJson(item: McpLibraryItem) {
    const ok = await copyToClipboard(serverEntryToJsonSnippet(item.canonical));
    if (ok) notice = `已复制「${item.name}」的 JSON 配置片段。`;
    else error = '复制配置失败，请检查剪贴板权限。';
  }

  function mcpMenuActions(item: McpLibraryItem) {
    const managed = isMcpManaged(item, management);
    const enabledInScope = isMcpEnabledInScope(item, filter.provider);
    return [
      { label: '编辑与同步', icon: 'edit', disabled: busy, run: () => openEditEditor(item) },
      { label: '复制 JSON 配置', icon: 'copy', run: () => void copyServerJson(item) },
      ...(managed
        ? [
            {
              label: enabledInScope ? '停用 MCP' : '启用 MCP',
              icon: 'zap',
              disabled: busy || !readyProviders.length,
              run: () => void toggleCardEnabled(item),
            },
          ]
        : []),
      {
        label: managed ? '移出统一管理' : '纳入统一管理',
        icon: managed ? 'unlink' : 'plus',
        disabled: busy,
        run: () => toggleManagement(item),
      },
      {
        label: filter.provider !== 'all' ? `从 ${activeProviderLabel} 移除` : '删除 MCP',
        icon: 'trash',
        danger: true,
        disabled: busy,
        run: () => void deleteServer(item),
      },
    ];
  }

  function setProviderFilter(next: 'all' | McpProvider) {
    filter = {
      ...filter,
      provider: filter.provider === next ? 'all' : next,
    };
  }

  onMount(() => {
    loadViewPrefs();
    void refresh();
  });

  onDestroy(() => {
    destroyed = true;
    refreshGeneration += 1;
  });
</script>

<svelte:window onpointerdown={closeFiltersOnOutsidePress} onkeydown={closeFiltersOnEscape} />

<div class="mcp-page">
  <div class="page-header standalone-heading">
    <div class="heading-left">
      <h1>MCP 配置</h1>
      {#if !rawMode && totalCount > 0}
        <span class="heading-count-pill">{totalCount}</span>
      {/if}
    </div>

    <div class="heading-right">
      {#if runtimeAvailable}
        <button
          type="button"
          class="mode-toggle-btn"
          class:active={rawMode}
          aria-pressed={rawMode}
          disabled={busy}
          onclick={() => (rawMode ? void exitRawMode() : void enterRawMode())}
          title="查看或直接编辑各 Agent 的原始 MCP 配置文件"
        >
          <span>{rawMode ? '返回统一管理' : '源码模式'}</span>
        </button>
      {/if}
      <span class="local-badge" title="MCP 配置可能包含 API 密钥，仅读写本机文件，不进入数据库或云同步">
        {@html icons.shield}
        <span>仅操作本机文件</span>
      </span>
    </div>
  </div>

  {#if !runtimeAvailable}
    <div class="empty-box">请在 TokenScope 桌面应用中管理本机 MCP 配置。</div>
  {:else if rawMode}
    <div class="mcp-provider-toolbar">
      <div class="provider-tabs" role="group" aria-label="选择工具源码">
        {#each rawProviders as item (item.id)}
          <button
            type="button"
            class="provider-tab-btn"
            class:selected={rawProvider === item.id}
            aria-pressed={rawProvider === item.id}
            onclick={() => void switchRawProvider(item.id)}
          >
            {item.label}
          </button>
        {/each}
      </div>
      <button type="button" class="scope-clear-btn" onclick={() => void exitRawMode()}>
        返回统一管理
      </button>
    </div>

    {#key rawProvider}
      <AgentMcpConfig
        provider={rawProvider}
        initialMode="raw"
        initialProfile={deepseekProfile}
        title={`${rawProviders.find((p) => p.id === rawProvider)?.label ?? 'MCP'} 原始配置`}
        onSaved={() => void refresh()}
        bind:dirty={rawDirty}
      />
    {/key}
  {:else}
    <OperationToast message={notice} {error} />

    {#if panelMode !== 'none'}
      <div class="mcp-scroll-body">
        <McpServerEditor
          mode={panelMode}
          editingItem={panelMode === 'edit' ? editingItem : null}
          existingNames={allItems.map((i) => i.name)}
          {allItems}
          {providerStatuses}
          defaultTargetProviders={filter.provider !== 'all' ? [filter.provider] : readyProviders}
          {initialEditScope}
          {busy}
          bind:dirty={editorDirty}
          bind:error
          onSaveSingle={handleSaveSingle}
          onSaveProvider={handleSaveProvider}
          onImportBatch={handleImportBatch}
          onDeleteSingle={deleteServer}
          onCancel={() => void closeEditor()}
        />
      </div>
    {:else}
      <div class="mcp-shell">
        <div class="mcp-toolbar">
          <div class="toolbar-row">
            {#if unmanagedItems.length > 0 || managementView === 'unmanaged'}
              <div class="segmented" role="group" aria-label="MCP 管理范围">
                <button
                  type="button"
                  class="seg-btn"
                  class:active={managementView === 'managed'}
                  aria-pressed={managementView === 'managed'}
                  onclick={() => changeManagementView('managed')}
                >
                  管理中
                </button>
                <button
                  type="button"
                  class="seg-btn"
                  class:active={managementView === 'unmanaged'}
                  aria-pressed={managementView === 'unmanaged'}
                  onclick={() => changeManagementView('unmanaged')}
                >
                  未纳入 ({unmanagedItems.length})
                </button>
              </div>
            {/if}

            <div class="search-box">
              <span class="search-icon" aria-hidden="true">{@html icons.search}</span>
              <input
                type="search"
                data-page-search
                class="search-input"
                bind:value={filter.query}
                placeholder="搜索 MCP 名称、命令或地址"
                aria-label="搜索 MCP 服务器"
              />
              {#if filter.query}
                <button
                  type="button"
                  class="search-clear"
                  onclick={() => (filter = { ...filter, query: '' })}
                  aria-label="清除搜索"
                >
                  {@html icons.close}
                </button>
              {/if}
            </div>

            <div class="toolbar-actions">
              <button
                type="button"
                class="toolbar-btn primary-tint"
                disabled={busy || loading}
                onclick={openCreateEditor}
              >
                <span class="btn-svg" aria-hidden="true">{@html icons.plus}</span>
                <span>添加 MCP</span>
              </button>

              <button
                type="button"
                class="toolbar-btn"
                disabled={busy || loading}
                onclick={openBatchImportEditor}
              >
                <span class="btn-svg" aria-hidden="true">{@html icons.upload}</span>
                <span>批量导入</span>
              </button>

              <button
                type="button"
                class="toolbar-btn icon-only"
                disabled={busy || loading}
                onclick={() => void refresh()}
                title="重新读取所有工具 MCP 配置"
                aria-label="重新读取 MCP 配置"
              >
                <span class="btn-svg" class:spin={loading} aria-hidden="true">{@html icons.refresh}</span>
              </button>
            </div>
          </div>

          <div class="toolbar-row toolbar-options">
            <div class="app-scope-group" role="group" aria-label="按应用单独管理启停">
              <button
                type="button"
                class="provider-filter-chip"
                class:active={filter.provider === 'all'}
                aria-pressed={filter.provider === 'all'}
                onclick={() => (filter = { ...filter, provider: 'all' })}
              >
                全部应用
              </button>
              {#each ALL_MCP_PROVIDERS as p (p.id)}
                {@const st = statusFor(p.id)}
                {@const ready = Boolean(st?.ready)}
                <button
                  type="button"
                  class="provider-filter-chip"
                  class:active={filter.provider === p.id}
                  aria-pressed={filter.provider === p.id}
                  disabled={!st?.installed && !ready}
                  style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
                  title={st?.error
                    ? `${p.label}：${st.error}`
                    : ready
                      ? `按 ${p.label} 查看并独立控制开关`
                      : `${p.label} 未安装`}
                  onclick={() => setProviderFilter(p.id)}
                >
                  <span class="pf-icon">{@html p.icon}</span>
                  <span>
                    {p.shortLabel}{#if st && !ready && st.installed} · 未就绪{:else if st && !st.installed && !ready} · 未安装{/if}
                  </span>
                </button>
              {/each}
            </div>

            <div class="toolbar-actions">
              <details class="filter-disclosure" bind:this={filterDisclosure}>
                <summary class="toolbar-btn" class:active={activeFilterCount > 0} bind:this={filterSummary}>
                  筛选{#if activeFilterCount > 0}<span class="filter-count">{activeFilterCount}</span>{/if}
                  <span class="filter-chevron" aria-hidden="true"></span>
                </summary>
                <div class="filter-panel">
                  <div class="filter-section">
                    <span class="filter-label">启用状态</span>
                    <div class="filter-options" role="group" aria-label="按启用状态筛选">
                      <button
                        type="button"
                        class="filter-chip"
                        class:active={filter.status === 'all'}
                        aria-pressed={filter.status === 'all'}
                        onclick={() => (filter = { ...filter, status: 'all' })}
                      >
                        全部
                      </button>
                      <button
                        type="button"
                        class="filter-chip"
                        class:active={filter.status === 'enabled'}
                        aria-pressed={filter.status === 'enabled'}
                        onclick={() => (filter = { ...filter, status: 'enabled' })}
                      >
                        {activeProviderLabel ? `${activeProviderLabel} 已启用` : '已启用'}
                      </button>
                      <button
                        type="button"
                        class="filter-chip"
                        class:active={filter.status === 'disabled'}
                        aria-pressed={filter.status === 'disabled'}
                        onclick={() => (filter = { ...filter, status: 'disabled' })}
                      >
                        {activeProviderLabel ? `${activeProviderLabel} 未启用` : '未启用'}
                      </button>
                    </div>
                  </div>

                  <div class="filter-section">
                    <span class="filter-label">传输方式</span>
                    <div class="filter-options" role="group" aria-label="按传输方式筛选">
                      {#each [
                        { id: 'all', label: '全部' },
                        { id: 'stdio', label: 'STDIO' },
                        { id: 'http', label: 'HTTP' },
                        { id: 'sse', label: 'SSE' },
                      ] as chip (chip.id)}
                        <button
                          type="button"
                          class="filter-chip"
                          class:active={filter.transport === chip.id}
                          aria-pressed={filter.transport === chip.id}
                          onclick={() =>
                            (filter = {
                              ...filter,
                              transport: chip.id as McpTransportFilter,
                            })}
                        >
                          {chip.label}
                        </button>
                      {/each}
                    </div>
                  </div>

                  <div class="filter-footer">
                    {#if divergentCount > 0 || filter.onlyDivergent}
                      <button
                        type="button"
                        class="filter-chip"
                        class:active={filter.onlyDivergent}
                        aria-pressed={filter.onlyDivergent}
                        onclick={() =>
                          (filter = { ...filter, onlyDivergent: !filter.onlyDivergent })}
                      >
                        配置有差异 ({divergentCount})
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="scope-clear-btn"
                      disabled={activeFilterCount === 0}
                      onclick={() =>
                        (filter = {
                          ...filter,
                          status: 'all',
                          transport: 'all',
                          onlyDivergent: false,
                        })}
                    >
                      清除筛选
                    </button>
                  </div>
                </div>
              </details>

              <div class="view-switcher" role="group" aria-label="视图布局">
                <button
                  type="button"
                  class="view-btn"
                  class:active={viewMode === 'grid'}
                  aria-pressed={viewMode === 'grid'}
                  title="卡片网格视图"
                  aria-label="卡片网格视图"
                  onclick={() => {
                    viewMode = 'grid';
                    persistViewPrefs();
                  }}
                >
                  {@html icons.grid}
                </button>
                <button
                  type="button"
                  class="view-btn"
                  class:active={viewMode === 'list'}
                  aria-pressed={viewMode === 'list'}
                  title="紧凑列表视图"
                  aria-label="紧凑列表视图"
                  onclick={() => {
                    viewMode = 'list';
                    persistViewPrefs();
                  }}
                >
                  {@html icons.list}
                </button>
              </div>

              <button
                type="button"
                class="toolbar-btn"
                class:active={multiSelect}
                aria-pressed={multiSelect}
                disabled={managementView !== 'managed'}
                onclick={() => {
                  if (multiSelect) exitMultiSelect();
                  else multiSelect = true;
                }}
              >
                <span class="btn-svg" aria-hidden="true">{@html icons.checkSquare}</span>
                <span>多选</span>
              </button>
            </div>
          </div>
        </div>

        {#if filter.provider !== 'all'}
          <div class="scope-hint-bar" class:has-warning={Boolean(scopedProviderStatus?.error)}>
            <div class="scope-left">
              <span>
                当前按 <strong>{activeProviderLabel}</strong> 管理：卡片开关直接控制该工具的启停。
              </span>
              {#if scopedProviderStatus?.error}
                <span class="scope-error">{scopedProviderStatus.error}</span>
              {:else if scopedProviderStatus?.path}
                <span class="scope-path mono">{scopedProviderStatus.path}</span>
              {/if}
            </div>
            <div class="scope-right">
              {#if filter.provider === 'deepseek'}
                <div class="dsh-profile-switch" role="group" aria-label="DeepSeek 配置档案">
                  <button
                    type="button"
                    class="sync-opt"
                    class:active={deepseekProfile === 'desktop'}
                    disabled={busy || loading}
                    onclick={() => void switchDeepseekProfile('desktop')}
                  >
                    Desktop
                  </button>
                  <button
                    type="button"
                    class="sync-opt"
                    class:active={deepseekProfile === 'web'}
                    disabled={busy || loading}
                    onclick={() => void switchDeepseekProfile('web')}
                  >
                    Web
                  </button>
                </div>
              {/if}
              <button
                type="button"
                class="scope-clear-btn"
                onclick={() => void enterRawMode(filter.provider === 'all' ? undefined : filter.provider)}
              >
                打开源码
              </button>
              <button
                type="button"
                class="scope-clear-btn"
                onclick={() => (filter = { ...filter, provider: 'all' })}
              >
                返回全部应用
              </button>
            </div>
          </div>
        {/if}

        {#if multiSelect}
          <div class="bulk-bar">
            <div class="bulk-left">
              <strong>已选 {selectedKeys.size} 项</strong>
              <button type="button" class="bulk-link" onclick={selectAllFiltered}>
                全选当前 ({filteredItems.length})
              </button>
              {#if selectedKeys.size > 0}
                <button type="button" class="bulk-link" onclick={() => (selectedKeys = new Set())}>
                  清空
                </button>
              {/if}
            </div>

            <div class="bulk-actions">
              {#if filter.provider === 'all'}
                <div class="bulk-app-picker" title="选择批量启用或停用的目标工具">
                  {#each ALL_MCP_PROVIDERS.filter((p) => readyProviders.includes(p.id)) as p (p.id)}
                    <button
                      type="button"
                      class="bulk-app-chip"
                      class:active={bulkTargetProviders.has(p.id)}
                      style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
                      onclick={() => toggleBulkTargetProvider(p.id)}
                    >
                      <span class="pf-icon">{@html p.icon}</span>
                      <span>{p.shortLabel}</span>
                    </button>
                  {/each}
                </div>
              {/if}

              <button
                type="button"
                class="btn-secondary btn-xs"
                disabled={selectedKeys.size === 0 || busy || !readyProviders.length}
                onclick={() => void bulkApplyEnabled(true)}
              >
                {activeProviderLabel ? `启用到 ${activeProviderLabel}` : '批量启用'}
              </button>
              <button
                type="button"
                class="btn-secondary btn-xs"
                disabled={selectedKeys.size === 0 || busy || !readyProviders.length}
                onclick={() => void bulkApplyEnabled(false)}
              >
                {activeProviderLabel ? `在 ${activeProviderLabel} 停用` : '批量停用'}
              </button>
              <button
                type="button"
                class="btn-danger-xs"
                disabled={selectedKeys.size === 0 || busy}
                onclick={() => void bulkDeleteSelected()}
              >
                批量删除
              </button>
              <button type="button" class="btn-secondary btn-xs" onclick={exitMultiSelect}>
                退出多选
              </button>
            </div>
          </div>
        {/if}

        <div class="mcp-scroll-body" aria-busy={loading}>
          {#if loading && !library}
            <div class="mcp-loading-shell" role="status" aria-live="polite" aria-label="正在加载 MCP 配置">
              <div class="mcp-loading-bar"></div>
              {#if viewMode === 'grid'}
                <div class="mcp-grid">
                  {#each Array(6) as _, idx}
                    <div class="skeleton-mcp-card" style={`--delay: ${idx * 50}ms`}>
                      <div class="sk-head">
                        <span class="sk-bone sk-dot"></span>
                        <span class="sk-bone sk-title" style={`width: ${['46%', '58%', '42%', '54%', '48%', '62%'][idx]}`}></span>
                        <span class="sk-bone sk-switch"></span>
                      </div>
                      <div class="sk-body">
                        <span class="sk-bone sk-line" style={`width: ${['92%', '84%', '88%', '94%', '80%', '90%'][idx]}`}></span>
                        <span class="sk-bone sk-line" style={`width: ${['64%', '56%', '72%', '60%', '68%', '54%'][idx]}`}></span>
                      </div>
                      <div class="sk-foot">
                        <span class="sk-bone sk-pill"></span>
                        <div class="sk-chips">
                          {#each Array(5) as _}
                            <span class="sk-bone sk-chip"></span>
                          {/each}
                        </div>
                      </div>
                    </div>
                  {/each}
                </div>
              {:else}
                <div class="mcp-list">
                  {#each Array(6) as _, idx}
                    <div class="skeleton-mcp-row" style={`--delay: ${idx * 45}ms`}>
                      <span class="sk-bone sk-dot"></span>
                      <span class="sk-bone sk-title" style={`width: ${['120px', '148px', '110px', '136px', '128px', '140px'][idx]}`}></span>
                      <span class="sk-bone sk-line" style={`width: ${['44%', '38%', '48%', '40%', '46%', '36%'][idx]}`}></span>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {:else if filteredItems.length === 0}
            <div class="mcp-empty">
              <div class="empty-icon">{@html icons.tools}</div>
              <p>
                {managementView === 'unmanaged' && unmanagedItems.length === 0
                  ? '没有移出统一管理的 MCP 服务器。'
                  : allItems.length === 0
                    ? '暂未在各 Agent 中发现或创建 MCP 服务器。'
                    : '没有符合当前筛选条件的 MCP 服务器。'}
              </p>
              {#if allItems.length === 0}
                <div class="empty-actions">
                  <button type="button" class="btn-primary" onclick={openCreateEditor}>
                    <span class="btn-svg" aria-hidden="true">{@html icons.plus}</span>
                    <span>添加第一个 MCP</span>
                  </button>
                  <button type="button" class="btn-secondary" onclick={openBatchImportEditor}>
                    批量导入 JSON
                  </button>
                </div>
              {/if}
            </div>
          {:else if viewMode === 'grid'}
            <div class="mcp-grid">
              {#each filteredItems as item (item.key)}
                <McpServerCard
                  {item}
                  providerScope={filter.provider}
                  {providerStatuses}
                  managed={isMcpManaged(item, management)}
                  multiSelect={multiSelect && managementView === 'managed'}
                  selected={selectedKeys.has(item.key)}
                  {busy}
                  onOpen={openEditEditor}
                  onMenu={openContextMenu}
                  onToggleEnabled={(target) => void toggleCardEnabled(target)}
                  onToggleProvider={(target, p) => void toggleProviderEnabled(target, p)}
                  onToggleSelect={toggleSelectKey}
                />
              {/each}
            </div>
          {:else}
            <div class="mcp-list">
              {#each filteredItems as item (item.key)}
                <McpServerRow
                  {item}
                  providerScope={filter.provider}
                  {providerStatuses}
                  managed={isMcpManaged(item, management)}
                  multiSelect={multiSelect && managementView === 'managed'}
                  selected={selectedKeys.has(item.key)}
                  {busy}
                  onOpen={openEditEditor}
                  onMenu={openContextMenu}
                  onToggleEnabled={(target) => void toggleCardEnabled(target)}
                  onToggleProvider={(target, p) => void toggleProviderEnabled(target, p)}
                  onToggleSelect={toggleSelectKey}
                />
              {/each}
            </div>
          {/if}
        </div>
      </div>
    {/if}
  {/if}
</div>

{#if context && contextItem}
  <SkillContextMenu
    x={context.x}
    y={context.y}
    name={contextItem.name}
    actions={mcpMenuActions(contextItem)}
    close={closeContextMenu}
  />
{/if}

<style>
  .mcp-page {
    width: 100%;
    max-width: 1440px;
    margin: 0 auto;
    flex: 1 1 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--page-heading-gap, 14px);
    min-width: 0;
  }

  .standalone-heading {
    flex-shrink: 0;
    margin-bottom: 0;
  }

  .heading-left,
  .heading-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .heading-count-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 24px;
    height: 22px;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-card);
    color: var(--text-secondary);
    font-size: 0.71875rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .mode-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 0 10px;
    white-space: nowrap;
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .mode-toggle-btn:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-default);
    background: var(--bg-card-hover);
  }

  .mode-toggle-btn.active {
    color: var(--brand-text);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .local-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .local-badge :global(svg) {
    width: 12px;
    height: 12px;
    color: var(--color-exact);
  }

  .mcp-provider-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 4px 16px;
    padding: 6px 8px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }

  .provider-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .provider-tab-btn {
    min-height: 32px;
    padding: 3px 10px;
    border: 1px solid transparent;
    background: transparent;
    border-radius: var(--radius-xs);
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--text-secondary);
    cursor: pointer;
    white-space: nowrap;
  }

  .provider-tab-btn.selected {
    background: var(--brand-subtle);
    color: var(--brand-text);
    border-color: var(--brand-border);
  }

  .mcp-shell {
    flex: 1 1 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .mcp-scroll-body {
    flex: 1 1 0;
    min-height: 8rem;
    overflow-y: auto;
    padding-right: 4px;
    padding-bottom: 8px;
  }

  .mcp-toolbar {
    display: grid;
    gap: 8px;
    flex-shrink: 0;
  }

  .toolbar-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toolbar-options {
    position: relative;
    padding-block-start: 8px;
    border-block-start: 1px solid var(--border-subtle);
  }

  .toolbar-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .toolbar-options > .toolbar-actions {
    margin-inline-start: auto;
  }

  .segmented {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
  }

  .seg-btn {
    height: 26px;
    padding: 0 9px;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .seg-btn.active {
    background: var(--bg-secondary);
    color: var(--text-primary);
    font-weight: 600;
  }

  .search-box {
    position: relative;
    flex: 1 1 14rem;
    min-inline-size: min(100%, 12rem);
  }

  .search-input {
    width: 100%;
    height: 32px;
    padding: 0 28px 0 30px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    color: var(--text-primary);
    font: inherit;
    font-size: 0.75rem;
  }

  .search-input:focus {
    outline: none;
    border-color: var(--brand-primary);
    box-shadow: 0 0 0 2px var(--brand-subtle);
  }

  .search-input::-webkit-search-cancel-button {
    appearance: none;
  }

  .search-icon {
    position: absolute;
    left: 9px;
    top: 50%;
    transform: translateY(-50%);
    width: 14px;
    height: 14px;
    display: inline-flex;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-clear {
    position: absolute;
    right: 6px;
    top: 50%;
    transform: translateY(-50%);
    width: 18px;
    height: 18px;
    padding: 3px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .search-icon :global(svg),
  .search-clear :global(svg),
  .btn-svg :global(svg),
  .view-btn :global(svg),
  .pf-icon :global(svg),
  .empty-icon :global(svg) {
    width: 100%;
    height: 100%;
  }

  .toolbar-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 32px;
    padding: 2px 10px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .toolbar-btn.icon-only {
    width: 32px;
    padding: 0;
    justify-content: center;
  }

  .toolbar-btn.primary-tint {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-text);
    font-weight: 600;
  }

  .toolbar-btn:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-default);
    background: var(--bg-card-hover);
  }

  .toolbar-btn.active {
    color: var(--brand-text);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .toolbar-btn:disabled {
    opacity: 0.52;
    cursor: not-allowed;
  }

  .btn-svg {
    display: inline-flex;
    width: 13px;
    height: 13px;
  }

  .btn-svg.spin {
    animation: spin 0.9s linear infinite;
  }

  .app-scope-group,
  .filter-options {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .app-scope-group {
    flex: 1 1 auto;
  }

  .provider-filter-chip,
  .bulk-app-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.6875rem;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .provider-filter-chip:hover:not(:disabled),
  .bulk-app-chip:hover {
    border-color: var(--border-default);
    color: var(--text-primary);
  }

  .provider-filter-chip.active,
  .bulk-app-chip.active {
    border-color: var(--p-color, var(--brand-border));
    background: var(--p-bg, var(--brand-subtle));
    color: var(--text-primary);
    font-weight: 600;
  }

  .provider-filter-chip:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .pf-icon {
    display: inline-flex;
    width: 12px;
    height: 12px;
    color: var(--p-color);
  }

  .filter-disclosure > summary {
    list-style: none;
    min-inline-size: 4.5rem;
    justify-content: center;
  }

  .filter-disclosure > summary::-webkit-details-marker {
    display: none;
  }

  .filter-disclosure[open] > summary {
    color: var(--brand-text);
    border-color: var(--brand-border);
    background: var(--brand-subtle);
  }

  .filter-chevron {
    inline-size: 6px;
    block-size: 6px;
    margin: -3px 2px 0;
    border-inline-end: 1px solid currentColor;
    border-block-end: 1px solid currentColor;
    transform: rotate(45deg);
  }

  .filter-disclosure[open] .filter-chevron {
    margin-block-start: 3px;
    transform: rotate(225deg);
  }

  .filter-count {
    font-variant-numeric: tabular-nums;
    font-weight: 650;
  }

  .filter-panel {
    position: absolute;
    z-index: 5;
    inset-block-start: calc(100% + 6px);
    inset-inline-end: 0;
    inline-size: min(100%, 22rem);
    display: grid;
    gap: 10px;
    padding: 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    box-shadow: var(--shadow-elevated);
  }

  .filter-section {
    display: grid;
    gap: 5px;
  }

  .filter-label {
    color: var(--text-secondary);
    font-size: 0.71875rem;
    font-weight: 600;
  }

  .filter-chip {
    height: 24px;
    padding: 0 9px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.6875rem;
    font-weight: 500;
    cursor: pointer;
  }

  .filter-chip.active {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-text);
    font-weight: 600;
  }

  .filter-footer {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    padding-block-start: 8px;
    border-block-start: 1px solid var(--border-subtle);
  }

  .filter-footer .scope-clear-btn {
    margin-inline-start: auto;
  }

  .view-switcher {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
  }

  .view-btn {
    width: 26px;
    height: 26px;
    padding: 5px;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .view-btn.active {
    background: var(--bg-secondary);
    color: var(--brand-text);
  }

  .scope-hint-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 7px 12px;
    border: 1px solid var(--brand-border);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--brand-subtle) 50%, var(--bg-card));
    font-size: 0.71875rem;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .scope-hint-bar.has-warning {
    border-color: var(--color-estimated-border);
    background: var(--color-estimated-bg);
  }

  .scope-left,
  .scope-right {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .scope-hint-bar strong {
    color: var(--brand-strong);
  }

  .scope-path {
    color: var(--text-muted);
    font-size: 0.6875rem;
  }

  .scope-error {
    color: var(--color-danger);
    font-weight: 500;
  }

  .dsh-profile-switch {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
  }

  .sync-opt {
    height: 20px;
    padding: 0 8px;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.65625rem;
    cursor: pointer;
  }

  .sync-opt.active {
    background: var(--brand-subtle);
    color: var(--brand-text);
    font-weight: 600;
  }

  .scope-clear-btn {
    border: none;
    background: transparent;
    color: var(--brand-text);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }

  .scope-clear-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .bulk-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 8px 12px;
    border: 1px solid var(--brand-border);
    border-radius: var(--radius-sm);
    background: var(--brand-subtle);
    font-size: 0.75rem;
    flex-shrink: 0;
  }

  .bulk-left,
  .bulk-actions,
  .bulk-app-picker {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .bulk-link {
    border: none;
    background: transparent;
    color: var(--brand-text);
    font: inherit;
    font-size: 0.71875rem;
    cursor: pointer;
    text-decoration: underline;
  }

  .btn-xs {
    height: 26px;
    padding: 0 9px;
    font-size: 0.71875rem;
  }

  .btn-danger-xs {
    height: 26px;
    padding: 0 9px;
    border: 1px solid var(--color-danger-border);
    border-radius: var(--radius-xs);
    background: var(--color-danger-bg);
    color: var(--color-danger);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
  }

  .mcp-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 290px), 1fr));
    gap: 10px;
  }

  .mcp-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .mcp-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 40px 20px;
    border: 1px dashed var(--border-default);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    color: var(--text-secondary);
    font-size: 0.8125rem;
  }

  .empty-icon {
    width: 28px;
    height: 28px;
    color: var(--text-muted);
  }

  .empty-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mcp-loading-shell {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .mcp-loading-bar {
    position: relative;
    height: 2px;
    width: 100%;
    border-radius: 999px;
    background: var(--border-subtle);
    overflow: hidden;
  }

  .mcp-loading-bar::after {
    content: '';
    position: absolute;
    inset: 0 auto 0 0;
    width: 36%;
    border-radius: 999px;
    background: linear-gradient(90deg, transparent 0%, var(--brand-primary) 50%, transparent 100%);
    animation: mcp-progress-slide 1.25s cubic-bezier(0.4, 0, 0.2, 1) infinite;
  }

  @keyframes mcp-progress-slide {
    0% {
      transform: translateX(-110%);
    }
    100% {
      transform: translateX(310%);
    }
  }

  .skeleton-mcp-card {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 12px;
    min-height: 120px;
    padding: 13px 14px 11px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
  }

  .skeleton-mcp-row {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 44px;
    padding: 9px 14px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
  }

  .sk-head,
  .sk-foot,
  .sk-chips {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .sk-foot {
    justify-content: space-between;
  }

  .sk-body {
    display: grid;
    gap: 6px;
  }

  .sk-bone {
    display: inline-block;
    border-radius: 999px;
    background-color: color-mix(in srgb, var(--border-default) 45%, var(--bg-secondary));
    animation: sk-shimmer 1.4s ease-in-out infinite;
    animation-delay: var(--delay, 0ms);
  }

  @keyframes sk-shimmer {
    0%, 100% {
      opacity: 0.55;
    }
    50% {
      opacity: 1;
    }
  }

  .sk-dot {
    width: 7px;
    height: 7px;
  }

  .sk-title {
    height: 13px;
  }

  .sk-switch {
    width: 34px;
    height: 18px;
    margin-left: auto;
  }

  .sk-line {
    height: 10px;
  }

  .sk-pill {
    width: 72px;
    height: 10px;
  }

  .sk-chip {
    width: 20px;
    height: 20px;
    border-radius: 5px;
  }

  @media (max-width: 820px) {
    .local-badge {
      display: none;
    }
  }
</style>
