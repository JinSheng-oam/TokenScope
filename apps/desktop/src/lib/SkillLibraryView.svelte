<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import CustomSelect from './CustomSelect.svelte';
  import SkillToolsModal from './SkillToolsModal.svelte';
  import { onDestroy, onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { confirmDialog } from './dialogStore';
  import { icons } from './icons';
  import { ALL_PROVIDERS, PROVIDER_BADGE_MAP } from './providerBadges';
  import type { Id, Provider } from './agentCustomizationEntries';
  import type { SkillSummary } from './agentSkillSourceTypes';
  import {
    filterSkillItems,
    groupSkillItemsBySource,
    isItemEnabledInScope,
    isSkillAnalyzable,
    type SkillAiFilter,
    type SkillFilterState,
    type SkillLibrary,
    type SkillLibraryItem,
    type SkillSourceFilter,
    type SkillStatusFilter,
    type SkillSyncMode,
    type SkillViewMode,
  } from './skillLibraryTypes';
  import {
    getProviderConfiguredSyncMode,
    loadProviderSyncPrefs,
    setProviderConfiguredSyncMode,
    syncModeLabel,
    type ProviderSyncPrefs,
  } from './skillSyncPrefs';
  import {
    createSkillBatchController,
    emptyBatchProgress,
    loadBatchAnalysisPrefs,
    saveBatchAnalysisPrefs,
    selectBatchTargets,
    type BatchAnalysisMode,
    type BatchAnalysisPrefs,
    type BatchProgress,
  } from './skillBatchAnalyzer';
  import { skillUpdateIdentity } from './skillBatchUpdater';
  import { formatSkillUpdateTime, skillBatchUpdater, skillUpdateProgress } from './skillUpdateState';
  import SkillBatchPanel from './SkillBatchPanel.svelte';
  import SkillCard from './SkillCard.svelte';
  import SkillListRow from './SkillListRow.svelte';
  import SkillDetailView from './SkillDetailView.svelte';
  import AgentCreatePanel from './AgentCreatePanel.svelte';
  import AgentSkillImport from './AgentSkillImport.svelte';
  import LocalSkillImport from './LocalSkillImport.svelte';
  import SkillContextMenu from './SkillContextMenu.svelte';
  import { isSkillManaged, readSkillManagement, saveSkillManagement } from './skillManagement';

  export let runtimeAvailable: boolean;
  export let hasAiConfig = false;
  export let dirty = false;
  export let totalCount = 0;
  export let onOpenAiConfig: () => void = () => {};

  const VIEW_STORAGE_KEY = 'tokenscope:skill-library-view';
  const sortOptions = [
    { key: 'default', label: '默认排序' },
    { key: 'name-asc', label: '名称升序' },
    { key: 'name-desc', label: '名称降序' },
    { key: 'updated', label: '最近更新' },
    { key: 'enabled-first', label: '已启用优先' },
    { key: 'disabled-first', label: '未启用优先' },
  ] as const;
  type SkillSort = typeof sortOptions[number]['key'];
  const skillNames = new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' });

  const providerRoots: Record<Provider, { id: string; label: string }[]> = {
    codex: [
      { id: 'codex-skills', label: 'Codex skills' },
      { id: 'shared-skills', label: '共享 skills' },
    ],
    claude: [{ id: 'claude-skills', label: 'Claude skills' }],
    antigravity: [{ id: 'antigravity-skills', label: 'Antigravity skills' }],
    pi: [
      { id: 'pi-skills', label: 'Pi skills' },
      { id: 'pi-shared-skills', label: '共享 skills' },
    ],
    deepseek: [
      { id: 'dsh-skills', label: 'DeepSeek skills' },
      { id: 'dsh-shared-skills', label: '共享 skills' },
    ],
  };

  let items: SkillLibraryItem[] = [];
  let refreshGeneration = 0;
  let loading = runtimeAvailable;
  let busy = false;
  let error = '';
  let notice = '';
  let noticeRevision = 0;
  let destroyed = false;

  function showNotice(message: string) {
    if (destroyed) return;
    notice = message;
    noticeRevision += 1;
  }

  let viewMode: SkillViewMode = 'grid';
  let skillSort: SkillSort = 'default';
  let grouped = false;
  let collapsedGroups: Record<string, boolean> = {};

  let filter: SkillFilterState = {
    query: '',
    status: 'all',
    source: 'all',
    ai: 'all',
    provider: 'all',
    showBuiltin: false,
  };

  let filterDisclosure: HTMLDetailsElement | undefined;
  let filterSummary: HTMLElement | undefined;
  $: activeFilterCount = Number(filter.status !== 'all') + Number(filter.source !== 'all')
    + Number(filter.ai !== 'all') + Number(filter.showBuiltin);

  function closeFiltersOnOutsidePress(event: PointerEvent) {
    if (filterDisclosure?.open && event.target instanceof Node && !filterDisclosure.contains(event.target)) {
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

  let providerSyncPrefs: ProviderSyncPrefs = loadProviderSyncPrefs();
  let installedProviders: Provider[] = [];
  let installationStatusLoaded = false;
  let showSyncSettings = false;

  let multiSelect = false;
  let selectedKeys = new Set<string>();
  let bulkTargetProviders = new Set<Provider>(ALL_PROVIDERS.map((p) => p.id));
  let activeItemKey: string | null = null;
  let editNewSkillKey: string | null = null;
  let detailDirty = false;

  // Create / Import overlays
  let panelMode: 'none' | 'create' | 'import' = 'none';
  let importMode: 'local' | 'remote' = 'local';
  let management = readSkillManagement();
  let managementView: 'managed' | 'unmanaged' = 'managed';
  let context: { key: string; x: number; y: number; origin: HTMLElement } | null = null;
  let targetProvider: Provider = 'codex';
  let installTargetProviders = new Set<Provider>();
  let skillRoot = providerRoots.codex[0].id;
  let skillName = '';
  let skillDescription = '';
  let skillBody = '';

  // Batch AI Analysis state
  let showBatchPanel = false;
  let showToolsModal = false;
  let batchMode: BatchAnalysisMode = 'unanalyzed';
  let batchPrefs: BatchAnalysisPrefs = loadBatchAnalysisPrefs();
  let batchProgress: BatchProgress = emptyBatchProgress();

  const recentSummaryWrites = new Map<string, { generation: number; summary: SkillSummary }>();

  const batchController = createSkillBatchController({
    analyze: (item) => invoke<SkillSummary>('generate_skill_summary', { id: item.primary_id }),
    onItemSuccess: (item, summary) => {
      recentSummaryWrites.set(item.key, { generation: refreshGeneration, summary });
      items = items.map((entry) => (entry.key === item.key ? { ...entry, summary } : entry));
    },
    onChange: (next) => {
      batchProgress = next;
    },
  });

  function loadViewPrefs() {
    try {
      const raw = localStorage.getItem(VIEW_STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as { viewMode?: SkillViewMode; grouped?: boolean; skillSort?: string };
      if (parsed.viewMode === 'grid' || parsed.viewMode === 'list') viewMode = parsed.viewMode;
      if (typeof parsed.grouped === 'boolean') grouped = parsed.grouped;
      skillSort = sortOptions.find(({ key }) => key === parsed.skillSort)?.key ?? 'default';
    } catch {
      // ignore
    }
  }

  function persistViewPrefs() {
    try {
      localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify({ viewMode, grouped, skillSort }));
    } catch {
      // ignore
    }
  }

  function sortSkills(
    matches: SkillLibraryItem[],
    sort: SkillSort,
    provider: SkillFilterState['provider'],
    lastUpdated: Readonly<Record<string, number>>,
  ) {
    if (sort === 'default') return matches;
    return [...matches].sort((a, b) => {
      if (sort === 'updated') {
        const delta = (lastUpdated[skillUpdateIdentity(b)] ?? 0) - (lastUpdated[skillUpdateIdentity(a)] ?? 0);
        if (delta !== 0) return delta;
      }
      if (sort === 'enabled-first' || sort === 'disabled-first') {
        const delta = Number(isItemEnabledInScope(b, provider)) - Number(isItemEnabledInScope(a, provider));
        if (delta !== 0) return sort === 'enabled-first' ? delta : -delta;
      }
      return sort === 'name-desc' ? skillNames.compare(b.name, a.name) : skillNames.compare(a.name, b.name);
    });
  }

  $: userItems = items.filter((i) => isSkillManaged(i, management));
  $: unmanagedItems = items.filter((i) => !i.builtin && !isSkillManaged(i, management));
  $: managedScope = filter.showBuiltin || filter.source === 'builtin'
    ? [...userItems, ...items.filter((i) => i.builtin)] : userItems;
  $: contextItem = context ? items.find((item) => item.key === context?.key) : undefined;
  $: latestSkillUpdate = userItems.reduce((latest, item) =>
    Math.max(latest, $skillUpdateProgress.lastUpdated[skillUpdateIdentity(item)] ?? 0), 0);
  $: builtinCount = items.filter((item) => item.builtin).length;
  $: diagnosticCount = items.filter((item) => (item.diagnostics?.length ?? 0) > 0).length;
  $: totalCount = managementView === 'managed' ? managedScope.length : unmanagedItems.length;
  $: dirty = detailDirty;
  $: failedKeySet = new Set(batchProgress.failedList.map((f) => f.key));
  $: filteredItems = sortSkills(
    filterSkillItems(managementView === 'managed' ? managedScope : unmanagedItems, filter, failedKeySet),
    skillSort, filter.provider, $skillUpdateProgress.lastUpdated);
  $: groupedItems = grouped ? groupSkillItemsBySource(filteredItems) : [];
  $: activeItem = activeItemKey ? items.find((i) => i.key === activeItemKey) ?? null : null;
  $: analyzableItems = managedScope.filter(isSkillAnalyzable);
  $: unanalyzedCount = analyzableItems.filter((i) => i.summary === null).length;
  $: batchTargetCount = selectBatchTargets(
    managedScope,
    batchMode,
    selectedKeys,
    batchPrefs.skipAnalyzedOnSelected
  ).length;
  $: providerRootOptions = providerRoots[targetProvider].map((r) => ({ key: r.id, label: r.label }));
  $: selectedInstallProviders = installedProviders.filter((p) => installTargetProviders.has(p));
  $: allInstallTargetsSelected =
    installedProviders.length > 0 && selectedInstallProviders.length === installedProviders.length;
  $: activeProviderLabel =
    filter.provider === 'all'
      ? ''
      : ALL_PROVIDERS.find((p) => p.id === filter.provider)?.label ?? filter.provider;

  async function refresh() {
    if (!runtimeAvailable) return;
    const generation = ++refreshGeneration;
    loading = true;
    error = '';
    try {
      const library = await invoke<SkillLibrary>('list_skill_library');
      if (generation !== refreshGeneration) return;
      items = library.items.map((entry) => {
        const pending = recentSummaryWrites.get(entry.key);
        if (pending && pending.generation >= generation) {
          return { ...entry, summary: pending.summary };
        }
        if (pending) recentSummaryWrites.delete(entry.key);
        return entry;
      });
      skillBatchUpdater.reconcile(items.filter((item) => isSkillManaged(item, management)));
      installedProviders = library.installed_providers;
      installationStatusLoaded = true;
      if (filter.provider !== 'all' && !installedProviders.includes(filter.provider)) {
        filter = { ...filter, provider: 'all' };
      }
      if (!installedProviders.includes(targetProvider)) {
        if (installedProviders[0]) handleTargetProviderChange(installedProviders[0]);
      }
      if (activeItemKey && !items.some((i) => i.key === activeItemKey)) {
        activeItemKey = null;
        editNewSkillKey = null;
      }
      const existing = new Set(items.map((i) => i.key));
      const nextSelected = new Set<string>();
      for (const k of selectedKeys) {
        if (existing.has(k)) nextSelected.add(k);
      }
      selectedKeys = nextSelected;
    } catch (e) {
      if (generation === refreshGeneration) error = String(e);
    } finally {
      if (generation === refreshGeneration) loading = false;
    }
  }

  function updateManagement(keys: string[], include: boolean) {
    const next = new Map(management);
    for (const key of keys) next.set(key, include);
    saveSkillManagement(next);
    management = next;
    selectedKeys = new Set([...selectedKeys].filter((key) => !keys.includes(key)));
    skillBatchUpdater.reconcile(items.filter((item) => isSkillManaged(item, next)));
  }

  function finishLocalImport(keys: string[]) {
    let prefError = '';
    try {
      updateManagement(keys, true);
    } catch (e) {
      const next = new Map(management);
      for (const key of keys) next.set(key, true);
      management = next;
      prefError = `管理状态未能持久化：${String(e)}`;
    }
    changeManagementView('managed');
    filter = { ...filter, query: '' };
    panelMode = 'none';
    if (prefError) error = prefError;
    showNotice(`已纳入管理 ${keys.length} 个技能。`);
  }

  async function importLocalFolder(path: string, name: string) {
    await invoke('import_local_skill', { path: path.trim(), name });
    finishLocalImport([`skill:${name.toLowerCase()}`]);
    await refresh();
  }

  function toggleManagement(item: SkillLibraryItem) {
    if (item.builtin || busy || batchProgress.running || $skillUpdateProgress.phase !== 'idle') return;
    const include = !isSkillManaged(item, management);
    try {
      updateManagement([item.key], include);
      showNotice(include ? `已纳入管理：${item.name}` : `已移出管理：${item.name}`);
    } catch (e) {
      error = `无法保存管理状态：${String(e)}`;
    }
  }

  function changeManagementView(view: 'managed' | 'unmanaged') {
    managementView = view;
    exitMultiSelect();
    filter = { ...filter, status: 'all', source: 'all', ai: 'all' };
  }

  function openContextMenu(item: SkillLibraryItem, event: MouseEvent | KeyboardEvent) {
    event.preventDefault();
    const origin = event.currentTarget as HTMLElement;
    const rect = origin.getBoundingClientRect();
    const usePointer = event instanceof MouseEvent && event.type === 'contextmenu'
      && (event.clientX !== 0 || event.clientY !== 0);
    context = { key: item.key, origin,
      x: usePointer ? event.clientX : rect.left, y: usePointer ? event.clientY : rect.bottom };
  }

  function closeContextMenu(restoreFocus = false) {
    const origin = context?.origin;
    context = null;
    if (restoreFocus) void tick().then(() => origin?.focus());
  }

  async function copySkillPath(item: SkillLibraryItem) {
    try {
      await navigator.clipboard.writeText(item.path);
      showNotice('已复制技能路径。');
    } catch (e) {
      error = `复制失败：${String(e)}`;
    }
  }

  async function deleteSkill(item: SkillLibraryItem) {
    if (busy || batchProgress.running || item.builtin || $skillUpdateProgress.phase !== 'idle') return;
    busy = true;
    error = '';
    try {
      const paths = await invoke<string[]>('preview_skill_removal', { key: item.key });
      if (destroyed) return;
      const confirmed = await confirmDialog({
        title: `删除「${item.name}」？`,
        message: `以下 ${paths.length} 个本机技能目录或链接将移到技能根目录旁的 .tokenscope-trash，可手动恢复。\n\n${paths.join('\n')}`,
        confirmText: '删除技能',
        tone: 'danger',
      });
      if (!confirmed || destroyed) return;
      await invoke('delete_library_skill', { key: item.key, expectedPaths: paths });
      items = items.filter((existing) => existing.key !== item.key);
      const next = new Map(management);
      next.delete(item.key);
      management = next;
      try { saveSkillManagement(next); } catch { /* The skill has already been removed. */ }
      activeItemKey = null;
      detailDirty = false;
      await refresh();
      showNotice(`已删除 ${item.name}，可在 .tokenscope-trash 中恢复。`);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function skillMenuActions(item: SkillLibraryItem) {
    const managed = isSkillManaged(item, management);
    const managing = busy || batchProgress.running || $skillUpdateProgress.phase !== 'idle';
    return [
      { label: '查看详情', icon: 'eye', run: () => { activeItemKey = item.key; } },
      ...(item.path ? [{ label: '复制路径', icon: 'copy', run: () => void copySkillPath(item) }] : []),
      ...(!item.builtin ? [{
        label: managed ? '移出管理' : '纳入管理',
        icon: managed ? 'unlink' : 'plus', disabled: managing, run: () => toggleManagement(item),
      }] : []),
      ...(managed ? [
        { label: isItemEnabledInScope(item, filter.provider) ? '停用技能' : '启用技能', icon: 'zap',
          disabled: managing || !installedProviders.length, run: () => void toggleCardEnabled(item) },
        { label: '检查更新', icon: 'refresh', disabled: managing,
          run: () => void skillBatchUpdater.checkBatch([item]) },
      ] : []),
      ...(!item.builtin && item.exists ? [{
        label: '删除技能', icon: 'trash', danger: true, disabled: managing, run: () => void deleteSkill(item),
      }] : []),
    ];
  }

  async function handleChangeProviderSyncMode(targetProviderId: Provider, mode: SkillSyncMode) {
    if (busy || !installedProviders.includes(targetProviderId)) return;
    busy = true;
    error = '';
    try {
      const converted = await invoke<number>('apply_provider_sync_mode', {
        targetProvider: targetProviderId,
        syncMode: mode,
        managedKeys: userItems.map((item) => item.key),
      });
      providerSyncPrefs = setProviderConfiguredSyncMode(providerSyncPrefs, targetProviderId, mode);
      await refresh();
      const label = PROVIDER_BADGE_MAP[targetProviderId].label;
      const modeLabel = syncModeLabel(mode);
      showNotice(converted ? `${label} 已切换为${modeLabel}，转换了 ${converted} 个技能。` : `${label} 已切换为${modeLabel}。`);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function toggleProviderEnabled(item: SkillLibraryItem, targetProviderId: Provider, enabled: boolean) {
    if (busy || !isSkillManaged(item, management) || !installedProviders.includes(targetProviderId)) return;
    const syncMode = getProviderConfiguredSyncMode(providerSyncPrefs, targetProviderId);
    busy = true;
    error = '';
    try {
      await invoke('set_skill_provider_enabled', {
        sourceId: item.primary_id,
        targetProvider: targetProviderId,
        enabled,
        syncMode,
      });
      await refresh();
      const label = PROVIDER_BADGE_MAP[targetProviderId].label;
      showNotice(`已在 ${label} ${enabled ? '启用' : '停用'} ${item.name}。`);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function toggleCardEnabled(item: SkillLibraryItem) {
    if (busy || !isSkillManaged(item, management) || !installedProviders.length) return;
    if (filter.provider !== 'all') {
      const currentlyOn = isItemEnabledInScope(item, filter.provider);
      await toggleProviderEnabled(item, filter.provider, !currentlyOn);
      return;
    }

    const nextEnabled = !item.enabled;
    busy = true;
    error = '';
    try {
      await invoke('set_skill_all_enabled', {
        sourceId: item.primary_id,
        enabled: nextEnabled,
        syncMode: 'link',
        targetProviders: installedProviders,
        providerSyncModes: providerSyncPrefs,
      });
      await refresh();
      showNotice(`已${nextEnabled ? '启用' : '停用'} ${item.name}。`);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function toggleBulkTargetProvider(p: Provider) {
    const next = new Set(bulkTargetProviders);
    if (next.has(p)) next.delete(p);
    else next.add(p);
    bulkTargetProviders = next;
  }

  async function bulkApplyProviders(enable: boolean) {
    if (busy || selectedKeys.size === 0) return;
    const targetProviders =
      filter.provider !== 'all'
        ? [filter.provider]
        : installedProviders.filter((provider) => bulkTargetProviders.has(provider));
    if (targetProviders.length === 0) {
      error = '请至少选择一个目标应用工具。';
      return;
    }
    const targets = userItems.filter((i) => selectedKeys.has(i.key));
    if (targets.length === 0) return;

    busy = true;
    error = '';
    const errors: string[] = [];
    try {
      for (const item of targets) {
        for (const tp of targetProviders) {
          const syncMode = getProviderConfiguredSyncMode(providerSyncPrefs, tp);
          try {
            await invoke('set_skill_provider_enabled', {
              sourceId: item.primary_id,
              targetProvider: tp,
              enabled: enable,
              syncMode,
            });
          } catch (e) {
            errors.push(`${item.name}/${tp}: ${String(e)}`);
          }
        }
      }
      await refresh();
      if (errors.length > 0) {
        error = `部分操作失败：${errors.slice(0, 2).join('；')}`;
      } else {
        showNotice(`已在 ${targetProviders.length} 个工具中批量${enable ? '启用' : '停用'} ${targets.length} 个技能。`);
      }
    } finally {
      busy = false;
    }
  }

  function formatBatchUpdateErrors(targets: SkillLibraryItem[], verb: '检查' | '更新'): string {
    const failed = targets.filter(({ key }) => $skillUpdateProgress.items[key]?.status === 'error');
    if (failed.length === 0) return '';
    const preview = failed
      .slice(0, 5)
      .map((item) => `${item.name}：${$skillUpdateProgress.items[item.key]?.detail ?? '未知错误'}`)
      .join('\n');
    const suffix = failed.length > 5 ? `\n… 等共 ${failed.length} 个技能` : '';
    return `${failed.length} 个技能${verb}失败：\n${preview}${suffix}`;
  }

  async function handleCheckAllUpdates() {
    error = '';
    const scope = multiSelect && selectedKeys.size > 0
      ? userItems.filter((i) => selectedKeys.has(i.key))
      : userItems;
    await skillBatchUpdater.checkBatch(scope);
    const failedMessage = formatBatchUpdateErrors(scope, '检查');
    if (failedMessage) error = failedMessage;
    else {
      const count = scope.filter(({ key }) => $skillUpdateProgress.items[key]?.status === 'available').length;
      showNotice(count ? `检查完成，${count} 个技能可更新。` : '检查完成，暂无可用更新。');
    }
  }

  async function handleUpdateAllAvailable() {
    error = '';
    const onlyKeys = multiSelect && selectedKeys.size > 0 ? selectedKeys : undefined;
    const targets = userItems.filter(({ key }) =>
      (!onlyKeys || onlyKeys.has(key)) && $skillUpdateProgress.items[key]?.status === 'available');
    if (targets.length === 0) return;
    const names = targets.slice(0, 6).map((item) => item.name).join('、');
    const suffix = targets.length > 6 ? ` 等 ${targets.length} 个技能` : '';
    const ok = await confirmDialog({
      title: `批量更新 ${targets.length} 个技能？`,
      message: `将从各自来源更新：${names}${suffix}。更新前会检查本地修改并保留锁定保护。`,
      confirmText: '开始更新',
    });
    if (!ok) return;
    await skillBatchUpdater.updateAvailable(userItems, 3, onlyKeys);
    await refresh();
    const failedMessage = formatBatchUpdateErrors(targets, '更新');
    if (failedMessage) error = failedMessage;
    else if (targets.length) {
      const count = targets.filter(({ key }) => $skillUpdateProgress.items[key]?.status === 'updated').length;
      showNotice(count ? `已更新 ${count} 个技能。` : '选中的技能已是最新版本。');
    }
  }

  async function handleUpdateSingle(item: SkillLibraryItem) {
    if (!isSkillManaged(item, management)) return;
    error = '';
    try {
      const result = await skillBatchUpdater.updateSingle(item);
      await refresh();
      showNotice(`${item.name} · ${result}`);
    } catch (e) {
      error = `${item.name} 更新失败：${e instanceof Error ? e.message : String(e)}`;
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

  function selectUnanalyzedFiltered() {
    selectedKeys = new Set(
      filteredItems.filter((i) => isSkillAnalyzable(i) && i.summary === null).map((i) => i.key)
    );
  }

  function exitMultiSelect() {
    multiSelect = false;
    selectedKeys = new Set();
    if (batchMode === 'selected') batchMode = 'unanalyzed';
  }

  function handleUpdateBatchPrefs(next: BatchAnalysisPrefs) {
    batchPrefs = saveBatchAnalysisPrefs(next);
  }

  function openBatchAnalysis(preferredMode?: BatchAnalysisMode) {
    if (preferredMode) batchMode = preferredMode;
    showBatchPanel = true;
  }

  async function startBatchAnalysis() {
    if (!hasAiConfig) {
      onOpenAiConfig();
      error = '请先完成 AI 助手接口和模型配置后再运行批量分析。';
      return;
    }
    error = '';
    await batchController.start(managedScope, {
      mode: batchMode,
      selectedKeys,
      skipAnalyzedOnSelected: batchPrefs.skipAnalyzedOnSelected,
      concurrency: batchPrefs.concurrency,
      maxRetries: batchPrefs.maxRetries,
    });
  }

  async function retryFailedBatch() {
    if (!hasAiConfig) {
      onOpenAiConfig();
      return;
    }
    error = '';
    await batchController.retryFailed(managedScope, {
      concurrency: batchPrefs.concurrency,
      maxRetries: batchPrefs.maxRetries,
    });
  }

  async function analyzeSingleItem(item: SkillLibraryItem) {
    if (!item.builtin && !isSkillManaged(item, management)) return;
    if (!hasAiConfig) {
      onOpenAiConfig();
      error = '请先完成 AI 助手接口和模型配置。';
      return;
    }
    error = '';
    await batchController.retrySingle(item, batchPrefs.maxRetries);
  }

  function retrySingleByKey(key: string) {
    const target = items.find((i) => i.key === key);
    if (target) void analyzeSingleItem(target);
  }

  function setStatusFilter(next: SkillStatusFilter) {
    filter = { ...filter, status: next };
  }

  function toggleSourceFilter(next: Exclude<SkillSourceFilter, 'all'>) {
    filter = { ...filter, source: filter.source === next ? 'all' : next };
  }

  function toggleAiFilter(next: Exclude<SkillAiFilter, 'all'>) {
    filter = { ...filter, ai: filter.ai === next ? 'all' : next };
  }

  function setProviderFilter(next: 'all' | Provider) {
    filter = { ...filter, provider: filter.provider === next ? 'all' : next };
  }

  function toggleShowBuiltin() {
    const next = !filter.showBuiltin;
    filter = {
      ...filter,
      showBuiltin: next,
      source: !next && filter.source === 'builtin' ? 'all' : filter.source,
    };
  }

  function toggleGroupCollapsed(group: string) {
    collapsedGroups = { ...collapsedGroups, [group]: !collapsedGroups[group] };
  }

  function initInstallTargets() {
    if (filter.provider !== 'all' && installedProviders.includes(filter.provider)) {
      installTargetProviders = new Set([filter.provider]);
      targetProvider = filter.provider;
    } else {
      installTargetProviders = new Set(installedProviders);
      if (installedProviders[0]) targetProvider = installedProviders[0];
    }
    skillRoot = providerRoots[targetProvider][0].id;
  }

  function toggleInstallTargetProvider(p: Provider) {
    if (!installedProviders.includes(p)) return;
    const next = new Set(installTargetProviders);
    if (next.has(p)) {
      if (next.size <= 1 && panelMode !== 'create') return;
      next.delete(p);
    } else {
      next.add(p);
    }
    installTargetProviders = next;
    const first = installedProviders.find((id) => next.has(id));
    if (first) {
      targetProvider = first;
      skillRoot = providerRoots[first][0].id;
    }
  }

  function toggleInstallAllProviders() {
    if (allInstallTargetsSelected && installedProviders.length > 0) {
      const keep = installedProviders[0];
      installTargetProviders = new Set(panelMode === 'create' ? [] : [keep]);
      targetProvider = keep;
      skillRoot = providerRoots[keep][0].id;
    } else {
      installTargetProviders = new Set(installedProviders);
      if (installedProviders[0]) {
        targetProvider = installedProviders[0];
        skillRoot = providerRoots[installedProviders[0]][0].id;
      }
    }
  }

  function openCreateSkill() {
    initInstallTargets();
    panelMode = 'create';
    skillName = '';
    skillDescription = '';
    skillBody = '';
    error = '';
  }

  function openImportSkill() {
    initInstallTargets();
    importMode = 'local';
    panelMode = 'import';
    error = '';
  }

  function handleTargetProviderChange(next: Provider) {
    targetProvider = next;
    skillRoot = providerRoots[next][0].id;
  }

  async function handleCreateSkill() {
    if (busy) return;
    const name = skillName.trim();
    if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(name) || name.length > 64) {
      error = '名称使用小写字母、数字和连字符，最长 64 个字符。';
      return;
    }
    const targets = selectedInstallProviders;
    const key = `skill:${name}`;
    const centralId = { provider: 'library', root: 'tokenscope-skills', name };
    const description = JSON.stringify(skillDescription.trim() || name);
    const body = skillBody.trim() || `# ${name}`;
    busy = true;
    error = '';
    try {
      const library = await invoke<SkillLibrary>('list_skill_library');
      if (library.items.some((item) => item.key === key)) {
        error = '本机已有同名 Skill，请打开现有技能或使用其他名称。';
        return;
      }
      const starter = `---\nname: ${name}\ndescription: ${description}\n---\n\n${body}\n`;
      await invoke('save_customization', { id: centralId, expected: null, content: starter });
      let preferenceError = '';
      try { updateManagement([key], true); }
      catch (e) {
        management = new Map(management).set(key, true);
        preferenceError = `无法保存管理状态：${String(e)}`;
      }
      const installed: string[] = [];
      const failed: string[] = [];
      for (const p of targets) {
        const syncMode = getProviderConfiguredSyncMode(providerSyncPrefs, p);
        const label = PROVIDER_BADGE_MAP[p].shortLabel;
        try {
          await invoke('set_skill_provider_enabled', {
            sourceId: centralId,
            targetProvider: p,
            enabled: true,
            syncMode,
          });
          installed.push(label);
        } catch (e) {
          failed.push(`${label}：${String(e)}`);
        }
      }
      changeManagementView('managed');
      filter = { ...filter, query: '' };
      panelMode = 'none';
      await refresh();
      if (items.some((item) => item.key === key)) {
        editNewSkillKey = key;
        activeItemKey = key;
      }
      const result = installed.length ? `，已部署到 ${installed.join('、')}` : '，已保存到技能库';
      showNotice(`已创建 ${name}${result}。`);
      error = [error, preferenceError, failed.length
        ? `部分 Agent 部署未完成，可在技能详情重试。\n${failed.join('\n')}` : '']
        .filter(Boolean).join('\n');
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    loadViewPrefs();
    void refresh();
    let wasUpdating = false;
    return skillUpdateProgress.subscribe(({ phase }) => {
      if (wasUpdating && phase === 'idle') void refresh();
      wasUpdating = phase === 'updating';
    });
  });

  onDestroy(() => {
    destroyed = true;
    refreshGeneration += 1;
    batchController.stop();
  });
</script>

{#if activeItem}
  <div class="detail-scroll-wrap">
    <SkillDetailView
      item={activeItem}
      startInEditor={activeItem.key === editNewSkillKey}
      managed={isSkillManaged(activeItem, management)}
      managementBusy={busy || batchProgress.running || $skillUpdateProgress.phase !== 'idle'}
      onToggleManagement={toggleManagement}
      onRenamed={(item, name) => {
        const keys = new Map(management);
        keys.delete(item.key);
        keys.set(`skill:${name.toLowerCase()}`, true);
        management = keys;
        skillBatchUpdater.migrateRenamed(item, name);
        try { saveSkillManagement(keys); }
        catch (e) { error = `技能已改名，无法保存管理状态：${String(e)}`; }
        showNotice(`已重命名为 ${name}`);
      }}
      updateState={$skillUpdateProgress.items[activeItem.key]}
      updateBusy={$skillUpdateProgress.phase !== 'idle'}
      onCheckUpdate={(item) => skillBatchUpdater.checkBatch([item])}
      onApplyUpdate={skillBatchUpdater.updateSingle}
      onAdopted={skillBatchUpdater.recordCheck}
      {installedProviders}
      batchState={batchProgress.items[activeItem.key]}
      {providerSyncPrefs}
      {hasAiConfig}
      bind:dirty={detailDirty}
      onClose={() => { activeItemKey = null; editNewSkillKey = null; detailDirty = false; }}
      onRefreshLibrary={refresh}
      onDelete={deleteSkill}
      onAnalyzeSingle={(target) => void analyzeSingleItem(target)}
      onToggleEnabled={toggleCardEnabled}
      onToggleProvider={toggleProviderEnabled}
      onChangeProviderSyncMode={handleChangeProviderSyncMode}
      {onOpenAiConfig}
    />
  </div>
{:else if panelMode !== 'none'}
  <div class="overlay-card">
    {#if panelMode === 'import'}
      <div class="import-header">
        <h2>导入技能</h2>
        <div class="segmented" role="group" aria-label="导入方式">
          <button type="button" class="seg-btn" class:active={importMode === 'local'}
            aria-pressed={importMode === 'local'} disabled={busy}
            onclick={() => { importMode = 'local'; error = ''; }}>本机已有</button>
          <button type="button" class="seg-btn" class:active={importMode === 'remote'}
            aria-pressed={importMode === 'remote'} disabled={busy}
            onclick={() => { importMode = 'remote'; error = ''; }}>从仓库安装</button>
        </div>
      </div>
    {/if}
    {#if panelMode === 'create' || importMode === 'remote'}
    <div class="overlay-provider-bar">
      <span class="overlay-label">{panelMode === 'create' ? '安装到 Agent（可选）' : '安装到 Agent'}</span>
      <div class="overlay-provider-pills">
        {#if installedProviders.length > 1}
          <button
            type="button"
            class="overlay-provider-btn overlay-all-btn"
            class:selected={allInstallTargetsSelected}
            aria-pressed={allInstallTargetsSelected}
            disabled={busy}
            onclick={toggleInstallAllProviders}
          >
            全部安装 ({installedProviders.length})
          </button>
        {/if}
        {#each ALL_PROVIDERS as p (p.id)}
          {@const installed = installedProviders.includes(p.id)}
          {@const selected = installTargetProviders.has(p.id)}
          <button
            type="button"
            class="overlay-provider-btn"
            class:selected={installed && selected}
            style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
            disabled={busy || !installed}
            aria-pressed={installed && selected}
            onclick={() => toggleInstallTargetProvider(p.id)}
          >
            <span class="pf-icon">{@html p.icon}</span>
            <span>{p.label}{installed ? '' : ' · 未安装'}</span>
          </button>
        {/each}
      </div>
    </div>
    {/if}

    {#if error}<p class="msg error" role="alert">{error}</p>{/if}

    {#if panelMode === 'create'}
      <AgentCreatePanel
        mode="skill"
        provider={targetProvider}
        {busy}
        {providerRootOptions}
        hideSkillRoot={true}
        submitLabel={selectedInstallProviders.length === 0 ? '保存到技能库' : allInstallTargetsSelected && selectedInstallProviders.length > 1
          ? `创建并全部安装 (${selectedInstallProviders.length})`
          : `创建并安装 (${selectedInstallProviders.length})`}
        bind:skillRoot
        bind:skillName
        bind:skillDescription
        bind:skillBody
        onCreateSkill={() => void handleCreateSkill()}
        onCancel={() => { panelMode = 'none'; error = ''; }}
      />
    {:else if importMode === 'local'}
      <LocalSkillImport items={unmanagedItems}
        disabled={loading || busy || batchProgress.running || $skillUpdateProgress.phase !== 'idle'}
        onImport={finishLocalImport}
        onImportFolder={async (path, name) => {
          busy = true;
          try { await importLocalFolder(path, name); }
          finally { busy = false; }
        }}
        onCancel={() => { panelMode = 'none'; error = ''; }}
      />
    {:else}
      <AgentSkillImport
        targetProviders={selectedInstallProviders}
        allTargetsSelected={allInstallTargetsSelected}
        {providerSyncPrefs}
        bind:busy
        bind:error
        onInstall={(name) => {
          const targetNames = selectedInstallProviders.map((p) => PROVIDER_BADGE_MAP[p].shortLabel).join('、');
          const key = `skill:${name.toLowerCase()}`;
          try {
            updateManagement([key], true);
          } catch (e) {
            management = new Map(management).set(key, true);
            error = `技能已安装，但管理状态未能持久化：${String(e)}`;
          }
          managementView = 'managed';
          panelMode = 'none';
          showNotice(targetNames ? `技能已安装到 ${targetNames}。` : '技能已导入。');
          void refresh();
        }}
        onCancel={() => { panelMode = 'none'; error = ''; }}
      />
    {/if}
  </div>
{:else}
  <div class="library-shell">
    <div class="library-toolbar">
      <div class="toolbar-row">
        <div class="segmented" role="group" aria-label="技能管理范围">
          <button type="button" class="seg-btn" class:active={managementView === 'managed'}
            aria-pressed={managementView === 'managed'} onclick={() => changeManagementView('managed')}>管理中</button>
          <button type="button" class="seg-btn" class:active={managementView === 'unmanaged'}
            aria-pressed={managementView === 'unmanaged'} onclick={() => changeManagementView('unmanaged')}>未纳入</button>
        </div>
        <div class="search-box">
          <span class="search-icon" aria-hidden="true">{@html icons.search}</span>
          <input
            type="search"
            data-page-search
            class="search-input"
            bind:value={filter.query}
            placeholder="搜索名称、AI 简介或来源"
            aria-label="搜索技能"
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
        <div class="toolbar-action-groups">
          {#if managementView === 'managed'}
            <div class="toolbar-actions" role="group" aria-label="更新与分析">
              <button
                type="button"
                class="toolbar-btn"
                class:is-checking={$skillUpdateProgress.phase === 'checking'}
                aria-busy={$skillUpdateProgress.phase === 'checking'}
                aria-label={$skillUpdateProgress.phase === 'checking'
                  ? `正在检查 ${$skillUpdateProgress.total} 个技能`
                  : '检查全部'}
                disabled={$skillUpdateProgress.phase !== 'idle' || userItems.length === 0}
                onclick={() => void handleCheckAllUpdates()}
                title={$skillUpdateProgress.phase === 'checking'
                  ? `正在检查 ${$skillUpdateProgress.total} 个技能…`
                  : ($skillUpdateProgress.lastCheckedAt ? "上次检查 " + formatSkillUpdateTime($skillUpdateProgress.lastCheckedAt) : "检查技能是否有远程更新")}
              >
                <span class="btn-svg" class:spin={$skillUpdateProgress.phase === 'checking'} aria-hidden="true">{@html icons.refresh}</span>
                <span class="update-check-label">
                  <span class="update-check-slot">
                    <span class="update-check-text" class:is-hidden={$skillUpdateProgress.phase === 'checking'} aria-hidden={$skillUpdateProgress.phase === 'checking'}>检查全部</span>
                    <span class="update-check-text" class:is-hidden={$skillUpdateProgress.phase !== 'checking'} aria-hidden={$skillUpdateProgress.phase !== 'checking'}>检查中…</span>
                  </span>
                  {#if latestSkillUpdate}
                    <small class="last-skill-update">上次更新 <time datetime={new Date(latestSkillUpdate).toISOString()}>{formatSkillUpdateTime(latestSkillUpdate)}</time></small>
                  {/if}
                </span>
              </button>

              {#if $skillUpdateProgress.availableCount > 0 || $skillUpdateProgress.phase === 'updating'}
                <button
                  type="button"
                  class="toolbar-btn update-all-btn"
                  class:has-updates={$skillUpdateProgress.availableCount > 0}
                  disabled={$skillUpdateProgress.phase !== 'idle' || $skillUpdateProgress.availableCount === 0}
                  onclick={() => void handleUpdateAllAvailable()}
                  title="批量更新所有检测到新版本的技能"
                >
                  <span>
                    {$skillUpdateProgress.phase === 'updating'
                      ? `更新中 ${$skillUpdateProgress.completed}/${$skillUpdateProgress.total}`
                      : `全部更新 (${$skillUpdateProgress.availableCount})`}
                  </span>
                </button>
              {/if}

              <button
                type="button"
                class="toolbar-btn ai-batch-btn"
                class:active={showBatchPanel || batchProgress.running}
                onclick={() => {
                  if (batchProgress.running) {
                    showBatchPanel = true;
                  } else {
                    showBatchPanel = !showBatchPanel;
                  }
                }}
              >
                <span class="btn-svg" class:spin={batchProgress.running} aria-hidden="true">{@html icons.sparkle}</span>
                {#if batchProgress.running}
                  <span>分析中 {batchProgress.completed}/{batchProgress.total}</span>
                {:else}
                  <span>批量 AI 分析</span>
                  {#if unanalyzedCount > 0}
                    <span class="count-pill">{unanalyzedCount}</span>
                  {/if}
                {/if}
              </button>
            </div>
          {/if}
          <div class="toolbar-actions" role="group" aria-label="添加技能">
            <button type="button" class="toolbar-btn create-skill-btn" disabled={busy || loading} onclick={openCreateSkill}>
              <span class="btn-svg" aria-hidden="true">{@html icons.plus}</span>
              <span>新建</span>
            </button>

            <button type="button" class="toolbar-btn" aria-label="导入技能" disabled={busy} onclick={openImportSkill}>
              <span class="btn-svg" aria-hidden="true">{@html icons.arrowDown}</span>
              <span>导入</span>
            </button>

            <button type="button" class="toolbar-btn" aria-label="健康诊断与回收站" disabled={loading} onclick={() => { showToolsModal = true; }}>
              <span>诊断</span>
              {#if diagnosticCount > 0}
                <span class="count-pill">{diagnosticCount}</span>
              {/if}
            </button>
          </div>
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
          {#each ALL_PROVIDERS as p (p.id)}
            {@const installed = installedProviders.includes(p.id)}
            <button
              type="button"
              class="provider-filter-chip"
              class:active={filter.provider === p.id}
              aria-pressed={filter.provider === p.id}
              disabled={!installed}
              style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
              title={installed ? `切换到 ${p.label} 视图（当前：${syncModeLabel(getProviderConfiguredSyncMode(providerSyncPrefs, p.id))}）` : undefined}
              onclick={() => setProviderFilter(p.id)}
            >
              <span class="pf-icon">{@html p.icon}</span>
              <span>{p.shortLabel}{!installed && installationStatusLoaded ? ' · 未安装' : ''}</span>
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
                    onclick={() => setStatusFilter('all')}
                  >
                    全部
                  </button>
                  <button
                    type="button"
                    class="filter-chip"
                    class:active={filter.status === 'enabled'}
                    aria-pressed={filter.status === 'enabled'}
                    onclick={() => setStatusFilter('enabled')}
                  >
                    {activeProviderLabel ? `${activeProviderLabel} 已启用` : '已启用'}
                  </button>
                  <button
                    type="button"
                    class="filter-chip"
                    class:active={filter.status === 'disabled'}
                    aria-pressed={filter.status === 'disabled'}
                    onclick={() => setStatusFilter('disabled')}
                  >
                    {activeProviderLabel ? `${activeProviderLabel} 未启用` : '未启用'}
                  </button>
                </div>
              </div>
              <div class="filter-section">
                <span class="filter-label">来源</span>
                <div class="filter-options" role="group" aria-label="按来源筛选">
                  {#each [
                    { id: 'local', label: '本地' },
                    { id: 'import', label: '导入' },
                    { id: 'git', label: 'Git' },
                    { id: 'skills.sh', label: 'skills.sh' },
                  ] as chip (chip.id)}
                    <button
                      type="button"
                      class="filter-chip"
                      class:active={filter.source === chip.id}
                      aria-pressed={filter.source === chip.id}
                      onclick={() => toggleSourceFilter(chip.id as Exclude<SkillSourceFilter, 'all'>)}
                    >
                      {chip.label}
                    </button>
                  {/each}
                </div>
              </div>
              <div class="filter-section">
                <span class="filter-label">AI 分析</span>
                <div class="filter-options" role="group" aria-label="按 AI 分析状态筛选">
                  <button
                    type="button"
                    class="filter-chip"
                    class:active={filter.ai === 'analyzed'}
                    aria-pressed={filter.ai === 'analyzed'}
                    onclick={() => toggleAiFilter('analyzed')}
                  >
                    已分析
                  </button>
                  <button
                    type="button"
                    class="filter-chip"
                    class:active={filter.ai === 'unanalyzed'}
                    aria-pressed={filter.ai === 'unanalyzed'}
                    onclick={() => toggleAiFilter('unanalyzed')}
                  >
                    未分析 ({unanalyzedCount})
                  </button>
                  {#if batchProgress.failed > 0 || filter.ai === 'failed'}
                    <button
                      type="button"
                      class="filter-chip danger-chip"
                      class:active={filter.ai === 'failed'}
                      aria-pressed={filter.ai === 'failed'}
                      onclick={() => toggleAiFilter('failed')}
                    >
                      分析失败 ({batchProgress.failed})
                    </button>
                  {/if}
                </div>
              </div>
              <div class="filter-footer">
                {#if builtinCount > 0 || filter.showBuiltin}
                  <button
                    type="button"
                    class="filter-chip"
                    class:active={filter.showBuiltin}
                    aria-pressed={filter.showBuiltin}
                    title="默认隐藏各工具自带的内置技能，点击可展开查看"
                    onclick={toggleShowBuiltin}
                  >
                    显示内置 ({builtinCount})
                  </button>
                {/if}
                <button type="button" class="scope-clear-btn" disabled={activeFilterCount === 0}
                  onclick={() => (filter = { ...filter, status: 'all', source: 'all', ai: 'all', showBuiltin: false })}>
                  清除筛选
                </button>
              </div>
            </div>
          </details>
          <button
            type="button"
            class="toolbar-btn"
            class:active={showSyncSettings}
            aria-expanded={showSyncSettings}
            onclick={() => (showSyncSettings = !showSyncSettings)}
            title="为每个应用单独设置静态链接或文件复制"
          >
            同步方式
          </button>
          <div class="skill-sort-select">
            <CustomSelect
              value={skillSort}
              options={sortOptions}
              align="right"
              ariaLabel="技能排序"
              onChange={(value) => {
                const option = sortOptions.find(({ key }) => key === value);
                if (!option) return;
                skillSort = option.key;
                persistViewPrefs();
              }}
            />
          </div>
          <div class="view-switcher" role="group" aria-label="视图布局">
            <button
              type="button"
              class="view-btn"
              class:active={viewMode === 'grid'}
              aria-pressed={viewMode === 'grid'}
              title="卡片网格视图"
              aria-label="卡片网格视图"
              onclick={() => { viewMode = 'grid'; persistViewPrefs(); }}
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
              onclick={() => { viewMode = 'list'; persistViewPrefs(); }}
            >
              {@html icons.list}
            </button>
            <button
              type="button"
              class="view-btn"
              class:active={grouped}
              title={grouped ? '取消按来源分组' : '按来源分组'}
              aria-label="按来源分组"
              aria-pressed={grouped}
              onclick={() => { grouped = !grouped; persistViewPrefs(); }}
            >
              {@html icons.groupTree}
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

    {#if showSyncSettings}
      <div class="provider-sync-panel" role="region" aria-label="各应用同步方式设置">
        <div class="psp-head">
          <strong>各应用同步方式</strong>
          <button type="button" class="scope-clear-btn" onclick={() => (showSyncSettings = false)}>收起</button>
        </div>
        <div class="psp-grid">
          {#each ALL_PROVIDERS as p (p.id)}
            {@const mode = getProviderConfiguredSyncMode(providerSyncPrefs, p.id)}
            {@const installed = installedProviders.includes(p.id)}
            <div class="psp-item">
              <div class="psp-app">
                <span class="pf-icon" style={`--p-color: ${p.color}`}>{@html p.icon}</span>
                <span>{p.label}{!installed && installationStatusLoaded ? ' · 未安装' : ''}</span>
              </div>
              <div class="global-sync-toggle">
                <button
                  type="button"
                  class="sync-opt"
                  class:active={mode === 'link'}
                  disabled={busy || !installed}
                  onclick={() => void handleChangeProviderSyncMode(p.id, 'link')}
                >
                  静态链接
                </button>
                <button
                  type="button"
                  class="sync-opt"
                  class:active={mode === 'copy'}
                  disabled={busy || !installed}
                  onclick={() => void handleChangeProviderSyncMode(p.id, 'copy')}
                >
                  文件复制
                </button>
              </div>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    {#if filter.provider !== 'all'}
      {@const scopedProvider = filter.provider}
      {@const scopedMode = getProviderConfiguredSyncMode(providerSyncPrefs, scopedProvider)}
      <div class="scope-hint-bar">
        <span>当前按 <strong>{activeProviderLabel}</strong> 管理：卡片开关直接控制该应用的启停。</span>
        <div class="scope-right">
          <div class="global-sync-toggle" title={`设置 ${activeProviderLabel} 的同步方式`}>
            <span class="sync-label">{activeProviderLabel} 同步</span>
            <button
              type="button"
              class="sync-opt"
              class:active={scopedMode === 'link'}
              disabled={busy}
              onclick={() => void handleChangeProviderSyncMode(scopedProvider, 'link')}
            >
              静态链接
            </button>
            <button
              type="button"
              class="sync-opt"
              class:active={scopedMode === 'copy'}
              disabled={busy}
              onclick={() => void handleChangeProviderSyncMode(scopedProvider, 'copy')}
            >
              文件复制
            </button>
          </div>
          <button type="button" class="scope-clear-btn" onclick={() => (filter = { ...filter, provider: 'all' })}>
            返回全部应用
          </button>
        </div>
      </div>
    {/if}

    {#if multiSelect}
      <div class="bulk-bar">
        <div class="bulk-left">
          <strong>已选 {selectedKeys.size} 项</strong>
          <button type="button" class="bulk-link" onclick={selectAllFiltered}>全选当前 ({filteredItems.length})</button>
          <button type="button" class="bulk-link" onclick={selectUnanalyzedFiltered}>仅选未分析</button>
          {#if selectedKeys.size > 0}
            <button type="button" class="bulk-link" onclick={() => (selectedKeys = new Set())}>清空</button>
          {/if}
        </div>

        <div class="bulk-actions">
          {#if filter.provider === 'all'}
            <div class="bulk-app-picker" title="选择批量启用或禁用的目标应用">
              {#each ALL_PROVIDERS.filter((p) => installedProviders.includes(p.id)) as p (p.id)}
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
            disabled={selectedKeys.size === 0 || busy || !installedProviders.length}
            onclick={() => void bulkApplyProviders(true)}
          >
            {activeProviderLabel ? `启用到 ${activeProviderLabel}` : '批量启用'}
          </button>
          <button
            type="button"
            class="btn-secondary btn-xs"
            disabled={selectedKeys.size === 0 || busy || !installedProviders.length}
            onclick={() => void bulkApplyProviders(false)}
          >
            {activeProviderLabel ? `在 ${activeProviderLabel} 禁用` : '批量禁用'}
          </button>
          <button
            type="button"
            class="btn-secondary btn-xs"
            disabled={selectedKeys.size === 0 || $skillUpdateProgress.phase !== 'idle'}
            onclick={() => void handleCheckAllUpdates()}
          >
            检查更新
          </button>
          <button
            type="button"
            class="btn-primary btn-xs"
            disabled={selectedKeys.size === 0 || batchProgress.running}
            onclick={() => openBatchAnalysis('selected')}
          >
            批量 AI 分析
          </button>
          <button type="button" class="btn-secondary btn-xs" onclick={exitMultiSelect}>退出多选</button>
        </div>
      </div>
    {/if}

    {#if showBatchPanel || batchProgress.running || batchProgress.failed > 0}
      <SkillBatchPanel
        bind:mode={batchMode}
        prefs={batchPrefs}
        progress={batchProgress}
        {unanalyzedCount}
        analyzableCount={analyzableItems.length}
        selectedCount={selectedKeys.size}
        targetCount={batchTargetCount}
        {hasAiConfig}
        onUpdatePrefs={handleUpdateBatchPrefs}
        onStart={() => void startBatchAnalysis()}
        onStop={() => batchController.stop()}
        onRetryFailed={() => void retryFailedBatch()}
        onRetrySingle={retrySingleByKey}
        {onOpenAiConfig}
        onClose={() => {
          showBatchPanel = false;
          if (!batchProgress.running) batchController.clear();
        }}
      />
    {/if}

    <div class="library-scroll-body" aria-busy={loading}>
    {#if loading && items.length === 0}
      <div class="skill-loading-shell" role="status" aria-live="polite" aria-label="正在加载技能库">
        <div class="skill-loading-bar"></div>
        {#if grouped}
          <div class="groups-container">
            {#each [{ w: '140px', count: 3 }, { w: '172px', count: 3 }] as grpSk, gIdx}
              <div class="source-group-section">
                <div class="sk-group-head" style={`--delay: ${gIdx * 90}ms`}>
                  <span class="sk-bone sk-dot-sm"></span>
                  <span class="sk-bone sk-group-title" style={`width: ${grpSk.w}`}></span>
                  <span class="sk-bone sk-count-pill"></span>
                </div>
                {#if viewMode === 'grid'}
                  <div class="skills-grid">
                    {#each Array(grpSk.count) as _, cIdx}
                      {@const idx = gIdx * 3 + cIdx}
                      <div class="skeleton-skill-card" style={`--delay: ${idx * 55}ms`}>
                        <div class="sk-card-head">
                          <span class="sk-bone sk-status-dot"></span>
                          <span class="sk-bone sk-card-title" style={`width: ${['48%', '62%', '42%', '56%', '50%', '44%'][idx % 6]}`}></span>
                          <span class="sk-bone sk-switch-pill"></span>
                        </div>
                        <div class="sk-card-body">
                          <span class="sk-bone sk-desc-line" style={`width: ${['92%', '84%', '96%', '88%', '90%', '82%'][idx % 6]}`}></span>
                          <span class="sk-bone sk-desc-line" style={`width: ${['68%', '58%', '74%', '62%', '66%', '54%'][idx % 6]}`}></span>
                        </div>
                        <div class="sk-card-foot">
                          <span class="sk-bone sk-source-pill"></span>
                          <div class="sk-provider-row">
                            {#each Array(5) as _, pIdx}
                              <span class="sk-bone sk-provider-dot" style={`--delay: ${idx * 55 + pIdx * 35}ms`}></span>
                            {/each}
                          </div>
                        </div>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <div class="skills-list">
                    {#each Array(grpSk.count) as _, cIdx}
                      {@const idx = gIdx * 3 + cIdx}
                      <div class="skeleton-skill-row" style={`--delay: ${idx * 50}ms`}>
                        <span class="sk-bone sk-status-dot"></span>
                        <span class="sk-bone sk-row-title" style={`width: ${['128px', '156px', '112px', '144px', '132px', '120px'][idx % 6]}`}></span>
                        <span class="sk-bone sk-row-desc" style={`width: ${['42%', '36%', '46%', '38%', '44%', '34%'][idx % 6]}`}></span>
                        <div class="sk-provider-row sk-row-right">
                          {#each Array(5) as _, pIdx}
                            <span class="sk-bone sk-provider-dot" style={`--delay: ${idx * 50 + pIdx * 30}ms`}></span>
                          {/each}
                          <span class="sk-bone sk-source-pill"></span>
                          <span class="sk-bone sk-switch-pill"></span>
                        </div>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {:else if viewMode === 'grid'}
          <div class="skills-grid">
            {#each Array(9) as _, idx}
              <div class="skeleton-skill-card" style={`--delay: ${idx * 50}ms`}>
                <div class="sk-card-head">
                  <span class="sk-bone sk-status-dot"></span>
                  <span class="sk-bone sk-card-title" style={`width: ${['46%', '60%', '40%', '54%', '48%', '64%', '44%', '58%', '50%'][idx]}`}></span>
                  <span class="sk-bone sk-switch-pill"></span>
                </div>
                <div class="sk-card-body">
                  <span class="sk-bone sk-desc-line" style={`width: ${['94%', '86%', '92%', '88%', '96%', '84%', '90%', '86%', '92%'][idx]}`}></span>
                  <span class="sk-bone sk-desc-line" style={`width: ${['64%', '56%', '72%', '60%', '68%', '52%', '66%', '58%', '62%'][idx]}`}></span>
                </div>
                <div class="sk-card-foot">
                  <span class="sk-bone sk-source-pill"></span>
                  <div class="sk-provider-row">
                    {#each Array(5) as _, pIdx}
                      <span class="sk-bone sk-provider-dot" style={`--delay: ${idx * 50 + pIdx * 30}ms`}></span>
                    {/each}
                  </div>
                </div>
              </div>
            {/each}
          </div>
        {:else}
          <div class="skills-list">
            {#each Array(8) as _, idx}
              <div class="skeleton-skill-row" style={`--delay: ${idx * 45}ms`}>
                <span class="sk-bone sk-status-dot"></span>
                <span class="sk-bone sk-row-title" style={`width: ${['136px', '160px', '118px', '148px', '128px', '152px', '124px', '142px'][idx]}`}></span>
                <span class="sk-bone sk-row-desc" style={`width: ${['44%', '36%', '48%', '40%', '46%', '34%', '42%', '38%'][idx]}`}></span>
                <div class="sk-provider-row sk-row-right">
                  {#each Array(5) as _, pIdx}
                    <span class="sk-bone sk-provider-dot" style={`--delay: ${idx * 45 + pIdx * 28}ms`}></span>
                  {/each}
                  <span class="sk-bone sk-source-pill"></span>
                  <span class="sk-bone sk-switch-pill"></span>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {:else if filteredItems.length === 0}
      <div class="empty-library">
        <div class="empty-icon">{@html icons.layers}</div>
        <p>{managementView === 'unmanaged' && unmanagedItems.length === 0
          ? '没有待纳入的本机技能。'
          : managementView === 'managed' && managedScope.length === 0
            ? '还没有纳入管理的技能，可通过「导入」选择本机已有技能。'
            : '没有符合当前筛选条件的技能。'}</p>
      </div>
    {:else if grouped}
      <div class="groups-container">
        {#each groupedItems as grp (grp.group)}
          {@const collapsed = Boolean(collapsedGroups[grp.group])}
          <div class="source-group-section">
            <button
              type="button"
              class="group-header-btn"
              aria-expanded={!collapsed}
              onclick={() => toggleGroupCollapsed(grp.group)}
            >
              <span class="group-chevron" class:open={!collapsed} aria-hidden="true">{@html icons.chevronRight}</span>
              <span class="group-name">{grp.group}</span>
              <span class="group-count">{grp.items.length}</span>
            </button>

            {#if !collapsed}
              {#if viewMode === 'grid'}
                <div class="skills-grid">
                  {#each grp.items as item (item.key)}
                    <SkillCard
                      {installedProviders}
                      {item}
                      providerScope={filter.provider}
                      managed={isSkillManaged(item, management)}
                      onMenu={openContextMenu}
                      {providerSyncPrefs}
                      batchState={batchProgress.items[item.key]}
                      updateState={$skillUpdateProgress.items[item.key]}
                      lastUpdatedAt={$skillUpdateProgress.lastUpdated[skillUpdateIdentity(item)]}
                      multiSelect={multiSelect && managementView === 'managed'}
                      selected={selectedKeys.has(item.key)}
                      {busy}
                      onOpen={(target) => { activeItemKey = target.key; }}
                      onToggleEnabled={(target) => void toggleCardEnabled(target)}
                      onToggleProvider={(target, p, nextOn) => void toggleProviderEnabled(target, p, nextOn)}
                      onToggleSelect={toggleSelectKey}
                      onAnalyzeSingle={(target) => void analyzeSingleItem(target)}
                      onUpdateSingle={(target) => void handleUpdateSingle(target)}
                    />
                  {/each}
                </div>
              {:else}
                <div class="skills-list">
                  {#each grp.items as item (item.key)}
                    <SkillListRow
                      {installedProviders}
                      {item}
                      providerScope={filter.provider}
                      managed={isSkillManaged(item, management)}
                      onMenu={openContextMenu}
                      {providerSyncPrefs}
                      batchState={batchProgress.items[item.key]}
                      updateState={$skillUpdateProgress.items[item.key]}
                      lastUpdatedAt={$skillUpdateProgress.lastUpdated[skillUpdateIdentity(item)]}
                      multiSelect={multiSelect && managementView === 'managed'}
                      selected={selectedKeys.has(item.key)}
                      {busy}
                      onOpen={(target) => { activeItemKey = target.key; }}
                      onToggleEnabled={(target) => void toggleCardEnabled(target)}
                      onToggleProvider={(target, p, nextOn) => void toggleProviderEnabled(target, p, nextOn)}
                      onToggleSelect={toggleSelectKey}
                      onAnalyzeSingle={(target) => void analyzeSingleItem(target)}
                      onUpdateSingle={(target) => void handleUpdateSingle(target)}
                    />
                  {/each}
                </div>
              {/if}
            {/if}
          </div>
        {/each}
      </div>
    {:else if viewMode === 'grid'}
      <div class="skills-grid">
        {#each filteredItems as item (item.key)}
          <SkillCard
            {installedProviders}
            {item}
            providerScope={filter.provider}
            managed={isSkillManaged(item, management)}
            onMenu={openContextMenu}
            {providerSyncPrefs}
            batchState={batchProgress.items[item.key]}
            updateState={$skillUpdateProgress.items[item.key]}
            lastUpdatedAt={$skillUpdateProgress.lastUpdated[skillUpdateIdentity(item)]}
            multiSelect={multiSelect && managementView === 'managed'}
            selected={selectedKeys.has(item.key)}
            {busy}
            onOpen={(target) => { activeItemKey = target.key; }}
            onToggleEnabled={(target) => void toggleCardEnabled(target)}
            onToggleProvider={(target, p, nextOn) => void toggleProviderEnabled(target, p, nextOn)}
            onToggleSelect={toggleSelectKey}
            onAnalyzeSingle={(target) => void analyzeSingleItem(target)}
            onUpdateSingle={(target) => void handleUpdateSingle(target)}
          />
        {/each}
      </div>
    {:else}
      <div class="skills-list">
        {#each filteredItems as item (item.key)}
          <SkillListRow
            {installedProviders}
            {item}
            providerScope={filter.provider}
            managed={isSkillManaged(item, management)}
            onMenu={openContextMenu}
            {providerSyncPrefs}
            batchState={batchProgress.items[item.key]}
            updateState={$skillUpdateProgress.items[item.key]}
            lastUpdatedAt={$skillUpdateProgress.lastUpdated[skillUpdateIdentity(item)]}
            multiSelect={multiSelect && managementView === 'managed'}
            selected={selectedKeys.has(item.key)}
            {busy}
            onOpen={(target) => { activeItemKey = target.key; }}
            onToggleEnabled={(target) => void toggleCardEnabled(target)}
            onToggleProvider={(target, p, nextOn) => void toggleProviderEnabled(target, p, nextOn)}
            onToggleSelect={toggleSelectKey}
            onAnalyzeSingle={(target) => void analyzeSingleItem(target)}
            onUpdateSingle={(target) => void handleUpdateSingle(target)}
          />
        {/each}
      </div>
    {/if}
    </div>
  </div>
{/if}

<svelte:window onpointerdown={closeFiltersOnOutsidePress} onkeydown={closeFiltersOnEscape} />

<OperationToast message={notice} error={panelMode === 'none' ? error : ''} revision={noticeRevision} />

{#if context && contextItem}
  {#key context}
    <SkillContextMenu x={context.x} y={context.y} name={contextItem.name}
      actions={skillMenuActions(contextItem)} close={closeContextMenu} />
  {/key}
{/if}

  {#if showToolsModal}
  <SkillToolsModal
    {items}
    {installedProviders}
    {providerSyncPrefs}
    onSelectSkill={(key) => { activeItemKey = key; }}
    onRefreshLibrary={refresh}
    onClose={() => { showToolsModal = false; }}
    onNotice={showNotice}
  />
{/if}

<style>
  .import-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .import-header h2 { margin: 0; font-size: 1rem; }
  .library-shell {
    flex: 1 1 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .library-scroll-body {
    flex: 1 1 0;
    min-height: 8rem;
    overflow-y: auto;
    padding-right: 4px;
    padding-bottom: 8px;
  }

  .detail-scroll-wrap {
    flex: 1 1 0;
    min-height: 12rem;
    overflow-y: auto;
    padding-right: 4px;
  }

  .library-toolbar {
    display: grid;
    gap: 8px;
  }

  .update-check-label {
    display: grid;
    text-align: start;
    line-height: 1.2;
  }

  .update-check-slot {
    display: inline-grid;
    align-items: center;
  }

  .update-check-text {
    grid-area: 1 / 1;
    transition: opacity var(--transition-fast);
  }

  .update-check-text.is-hidden {
    opacity: 0;
    visibility: hidden;
  }

  .last-skill-update {
    color: var(--text-muted);
    font-size: 0.625rem;
  }

  .toolbar-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toolbar-action-groups,
  .toolbar-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .toolbar-action-groups {
    margin-inline-start: auto;
    justify-content: flex-end;
    gap: 6px 12px;
    min-inline-size: 0;
  }

  .search-box {
    position: relative;
    flex: 1 1 12rem;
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
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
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
  .group-chevron :global(svg),
  .empty-icon :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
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
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .seg-btn:hover {
    color: var(--text-primary);
  }

  .seg-btn.active {
    background: var(--bg-secondary);
    color: var(--text-primary);
    font-weight: 600;
  }

  .toolbar-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 32px;
    padding: 2px 9px;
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

  .toolbar-btn:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-default);
    background: var(--bg-card-hover);
  }

  .toolbar-btn:disabled {
    opacity: 0.52;
    cursor: not-allowed;
  }

  .toolbar-btn.active {
    color: var(--brand-text);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .toolbar-btn.is-checking {
    position: relative;
    overflow: hidden;
    color: var(--brand-text);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }

  .toolbar-btn.is-checking:disabled {
    opacity: 1;
    cursor: wait;
  }

  .toolbar-btn.is-checking::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    pointer-events: none;
    background: linear-gradient(90deg, transparent 0%, var(--brand-primary) 50%, transparent 100%);
    transform: translateX(-100%);
    animation: skill-check-sweep 1.15s cubic-bezier(0.4, 0, 0.2, 1) infinite;
  }

  .toolbar-btn.is-checking .last-skill-update {
    color: var(--brand-text);
    opacity: 0.78;
  }

  .update-all-btn.has-updates {
    color: var(--color-exact);
    background: var(--color-exact-bg);
    border-color: var(--color-exact-border);
    font-weight: 600;
  }

  .ai-batch-btn {
    color: var(--brand-text);
    border-color: var(--brand-border);
    background: color-mix(in srgb, var(--brand-subtle) 70%, var(--bg-card));
  }

  .ai-batch-btn:hover:not(:disabled) {
    background: var(--brand-subtle);
    color: var(--brand-strong);
  }

  .count-pill {
    padding: 0 5px;
    min-width: 17px;
    height: 16px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--brand-primary);
    color: #fff;
    font-size: 0.625rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .btn-svg {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 13px;
    height: 13px;
    line-height: 0;
    transform-origin: center;
  }

  .btn-svg.spin {
    animation: skill-btn-spin 0.85s linear infinite;
  }

  @keyframes skill-btn-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @keyframes skill-check-sweep {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(100%);
    }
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
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .view-btn:hover {
    color: var(--text-primary);
  }

  .view-btn.active {
    background: var(--bg-secondary);
    color: var(--brand-text);
  }

  .toolbar-options {
    position: relative;
    padding-block-start: 8px;
    border-block-start: 1px solid var(--border-subtle);
  }

  .toolbar-options > .toolbar-actions {
    margin-inline-start: auto;
  }

  .skill-sort-select {
    inline-size: 6.5rem;
  }

  .skill-sort-select :global(.select-trigger) {
    height: 32px;
    font-size: 0.71875rem;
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

  .filter-disclosure > summary:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 2px;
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
    inline-size: min(100%, 23rem);
    max-block-size: min(24rem, 38vh);
    overflow-y: auto;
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
    min-height: 24px;
  }

  .filter-footer .scope-clear-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .create-skill-btn {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-text);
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
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .filter-chip:hover {
    color: var(--text-primary);
    border-color: var(--border-default);
  }

  .filter-chip.active {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-text);
    font-weight: 600;
  }

  .filter-chip.danger-chip {
    color: var(--color-danger);
    border-color: var(--color-danger-border);
    background: var(--color-danger-bg);
  }

  .global-sync-toggle {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px 3px 2px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
  }

  .sync-label {
    font-size: 0.65625rem;
    color: var(--text-muted);
    margin-right: 3px;
  }

  .sync-opt {
    height: 20px;
    padding: 0 7px;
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

  .pf-icon {
    display: inline-flex;
    width: 12px;
    height: 12px;
    color: var(--p-color);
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
  }

  .scope-right {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .provider-sync-panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
  }

  .psp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 0.75rem;
    color: var(--text-primary);
  }

  .psp-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 225px), 1fr));
    gap: 8px;
  }

  .psp-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .psp-app {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--text-primary);
  }

  .scope-hint-bar strong {
    color: var(--brand-strong);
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
  }

  .bulk-left,
  .bulk-actions,
  .bulk-app-picker {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .bulk-link {
    border: none;
    background: transparent;
    color: var(--brand-strong);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
    padding: 0;
  }

  .bulk-link:hover {
    text-decoration: underline;
  }

  .btn-xs {
    height: 25px;
    padding: 0 10px;
    font-size: 0.71875rem;
  }

  .msg {
    margin: 0;
    padding: 7px 12px;
    border-radius: var(--radius-sm);
    font-size: 0.75rem;
    border: 1px solid var(--border-subtle);
  }

  .msg.error {
    color: var(--color-danger);
    background: var(--color-danger-bg);
    border-color: var(--color-danger-border);
  }

  .skills-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 290px), 1fr));
    gap: 10px;
  }

  .skills-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .groups-container {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .source-group-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .group-header-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    align-self: flex-start;
    padding: 3px 6px;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 0.78125rem;
    font-weight: 600;
    cursor: pointer;
  }

  .group-header-btn:hover {
    background: var(--bg-secondary);
  }

  .group-chevron {
    display: inline-flex;
    width: 13px;
    height: 13px;
    color: var(--text-muted);
    transition: transform 140ms ease;
  }

  .group-chevron.open {
    transform: rotate(90deg);
  }

  .group-count {
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .skill-loading-shell {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .skill-loading-bar {
    position: relative;
    height: 2px;
    width: 100%;
    border-radius: 999px;
    background: var(--border-subtle);
    overflow: hidden;
  }

  .skill-loading-bar::after {
    content: '';
    position: absolute;
    inset: 0 auto 0 0;
    width: 36%;
    border-radius: 999px;
    background: linear-gradient(90deg, transparent 0%, var(--brand-primary) 50%, transparent 100%);
    animation: skill-progress-slide 1.25s cubic-bezier(0.4, 0, 0.2, 1) infinite;
  }

  @keyframes skill-progress-slide {
    0% { transform: translateX(-110%); }
    100% { transform: translateX(310%); }
  }

  @keyframes skill-sk-enter {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .sk-group-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 2px 8px;
    animation: skill-sk-enter 220ms ease both;
    animation-delay: var(--delay, 0ms);
  }

  .sk-dot-sm {
    width: 12px;
    height: 12px;
    border-radius: 4px;
  }

  .sk-group-title {
    height: 13px;
    border-radius: 5px;
  }

  .sk-count-pill {
    width: 24px;
    height: 16px;
    border-radius: 999px;
  }

  .skeleton-skill-card {
    min-height: 124px;
    padding: 13px 14px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    display: flex;
    flex-direction: column;
    gap: 10px;
    animation: skill-sk-enter 240ms ease both;
    animation-delay: var(--delay, 0ms);
  }

  .sk-card-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .sk-status-dot {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .sk-card-title {
    height: 14px;
    border-radius: 5px;
  }

  .sk-switch-pill {
    width: 30px;
    height: 17px;
    border-radius: 999px;
    margin-left: auto;
    flex-shrink: 0;
  }

  .sk-card-body {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .sk-desc-line {
    height: 11px;
    border-radius: 4px;
  }

  .sk-card-foot {
    margin-top: auto;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .sk-source-pill {
    width: 58px;
    height: 16px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .sk-provider-row {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .sk-provider-dot {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    flex-shrink: 0;
  }

  .skeleton-skill-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 8px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    animation: skill-sk-enter 220ms ease both;
    animation-delay: var(--delay, 0ms);
  }

  .sk-row-title {
    height: 13px;
    border-radius: 5px;
    flex-shrink: 0;
  }

  .sk-row-desc {
    height: 11px;
    border-radius: 4px;
  }

  .sk-row-right {
    margin-left: auto;
    gap: 8px;
  }

  @media (prefers-reduced-motion: reduce) {
    .btn-svg.spin,
    .toolbar-btn.is-checking::after,
    .skill-loading-bar::after,
    .sk-group-head,
    .skeleton-skill-card,
    .skeleton-skill-row {
      animation: none;
    }
  }

  .empty-library {
    padding: 48px 20px;
    border: 1px dashed var(--border-default);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    color: var(--text-muted);
    font-size: 0.78125rem;
  }

  .empty-library p {
    margin: 0;
  }

  .empty-icon {
    width: 32px;
    height: 32px;
    opacity: 0.6;
  }

  .overlay-card {
    flex: 1 1 0;
    min-height: 12rem;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    overflow: auto;
  }

  .overlay-provider-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }

  .overlay-label {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .overlay-provider-pills {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .overlay-provider-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .overlay-provider-btn:hover:not(:disabled) {
    border-color: var(--border-default);
    color: var(--text-primary);
  }

  .overlay-provider-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .overlay-provider-btn.selected {
    background: var(--p-bg, var(--brand-subtle));
    border-color: var(--p-color, var(--brand-border));
    color: var(--text-primary);
    font-weight: 600;
  }

  .overlay-provider-btn.overlay-all-btn.selected {
    background: var(--brand-subtle);
    border-color: var(--brand-primary);
    color: var(--brand-text);
  }

  @media (max-width: 960px) {
    .skills-grid {
      grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
      gap: 8px;
    }
  }
</style>
