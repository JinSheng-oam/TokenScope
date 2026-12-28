<script lang="ts">
  import DashboardTopbar from './lib/DashboardTopbar.svelte';
  import HorizontalNav from './lib/HorizontalNav.svelte';
  import WindowControls from './lib/WindowControls.svelte';
  import { mergeSessionRates, type SessionRates } from './lib/sessionRates';
  import { dashboardRequestKey } from './lib/dashboardRequests';
  import { createDashboardLoader } from './lib/dashboardLoader';
  import { onMount, tick } from 'svelte';
  import { findVisiblePageSearchInput, hasOpenModal, matchGlobalShortcut } from './lib/keyboardShortcuts';
  import { startOnlineExchangeRateRefresh } from './lib/displayCurrency';
  import { listen } from '@tauri-apps/api/event';
  import {
    buildDashboardProjection,
    filterActiveAntigravityQuotas,
    formatCompactTokens,
    type DeviceScope,
    type ModelSortBy,
    type TrendViewMode,
  } from './lib/dashboardView';
  import { heatmapConfig } from './lib/heatmapConfig';
  import { codexQuotaFallbackDue, filterActiveCodexQuotas } from './lib/quotaPageView';
  import {
    getDashboardSnapshot,
    getRecentSessionActivity,
    getSessionSpeedHistory,
    isTauriRuntime,
    refreshAntigravityQuotaNow,
    refreshCodexQuotaNow,
    renameLocalDevice,
    runDiagnostics,
  } from './lib/api';
  import { toIsoDate, type HeatmapCell } from './lib/heatmap';
  import { createHubController } from './lib/hubController';
  import { createModelActivityCache } from './lib/modelActivityCache';
  import { createWebDavController } from './lib/webdavController';
  import appIcon from '../src-tauri/icons/tokenscope-v1/128x128.png';
  import { icons } from './lib/icons';
  import { createSessionController } from './lib/sessionController';
  import { createSettingsController } from './lib/settingsController';
  import { privacyMode, maskDeviceName } from './lib/privacyMode';
  import { budgetStatusStore, loadBudgetAlertConfigAndStatus, refreshBudgetStatus } from './lib/budgetStore';
  import { billingCycleDayStore, resolveBillingCycle } from './lib/billingCycle';
  import { subscriptionPlansStore, loadSubscriptionPlans } from './lib/subscriptionStore';
  import type { AgentStatus, AntigravityQuota, CodexQuota, DashboardObservations, DashboardRange, DashboardSnapshot, RemoteDevice, SessionActivity, SessionUsage } from './lib/types';
  import OverviewPage from './lib/OverviewPage.svelte';
  import DashboardLoading from './lib/DashboardLoading.svelte';
  import AppDialogHost from './lib/AppDialogHost.svelte';
  import OperationToast from './lib/OperationToast.svelte';
  import { pendingProjectUpdate, projectUpdateNotice, startProjectUpdateChecks } from './lib/projectUpdateState';
  import { confirmDialog } from './lib/dialogStore';

  type Tab = 'overview' | 'devices' | 'tools' | 'models' | 'pricing' | 'sessions' | 'projects' | 'quota' | 'settings' | 'customizations' | 'shared-instruction' | 'mcp';
  type SecondaryTab = Exclude<Tab, 'overview'>;
  interface LoadedPages {
    devices?: typeof import('./lib/DevicesPage.svelte').default;
    tools?: typeof import('./lib/ToolsPage.svelte').default;
    models?: typeof import('./lib/ModelsPage.svelte').default;
    pricing?: typeof import('./lib/ModelPricingPage.svelte').default;
    sessions?: typeof import('./lib/SessionsPage.svelte').default;
    projects?: typeof import('./lib/ProjectsPage.svelte').default;
    quota?: typeof import('./lib/QuotaPage.svelte').default;
    settings?: typeof import('./lib/SettingsPage.svelte').default;
    customizations?: typeof import('./lib/AgentCustomizations.svelte').default;
    'shared-instruction'?: typeof import('./lib/SharedInstructionPage.svelte').default;
    mcp?: typeof import('./lib/McpConfigPage.svelte').default;
  }
  const pageLoaders: { [K in SecondaryTab]: () => Promise<{ default: NonNullable<LoadedPages[K]> }> } = {
    devices: () => import('./lib/DevicesPage.svelte'),
    tools: () => import('./lib/ToolsPage.svelte'),
    models: () => import('./lib/ModelsPage.svelte'),
    pricing: () => import('./lib/ModelPricingPage.svelte'),
    sessions: () => import('./lib/SessionsPage.svelte'),
    projects: () => import('./lib/ProjectsPage.svelte'),
    quota: () => import('./lib/QuotaPage.svelte'),
    settings: () => import('./lib/SettingsPage.svelte'),
    customizations: () => import('./lib/AgentCustomizations.svelte'),
    'shared-instruction': () => import('./lib/SharedInstructionPage.svelte'),
    mcp: () => import('./lib/McpConfigPage.svelte'),
  };
  let loadedPages: LoadedPages = {};
  let pendingTab: Tab | null = null;
  let failedTab: Tab | null = null;
  let pageLoadError = '';
  let navSequence = 0;
  let activeTab: Tab = 'overview';
  let isEditingOverviewLayout = false;
  let shareModalOpen = false;
  let shareModalComponent: typeof import('./lib/ShareStudioModal.svelte').default | null = null;
  let shareModalLoading = false;

  async function openShareModal() {
    shareModalOpen = true;
    if (shareModalComponent || shareModalLoading) return;
    shareModalLoading = true;
    try {
      const mod = await import('./lib/ShareStudioModal.svelte');
      shareModalComponent = mod.default;
    } catch {
      shareModalOpen = false;
    } finally {
      shareModalLoading = false;
    }
  }
  let customizationDirty = false;
  let sharedInstructionDirty = false;
  let mcpConfigDirty = false;
  let range: DashboardRange = 'all';
  let customStart = '';
  let customEnd = '';
  let todayIso = '';

  let snapshot: DashboardSnapshot | null = null;
  // The projection uses usage and daily data only; quota/sync observations
  // update snapshot without changing those aggregates.
  let projectionSnapshot: DashboardSnapshot | null = null;
  let restoredDashboardSnapshot = false;
  let agent: AgentStatus | null = null;
  let loading = true;
  let refreshing = false;
  let rangeSwitching = false;
  let rangeSwitchTimer: number | undefined;
  let codexQuotaRefreshing = false;
  let antigravityQuotaRefreshing = false;
  let codexQuotaError = '';
  let antigravityQuotaError = '';
  let codexQuotaOverride: CodexQuota[] | null = null;
  let antigravityQuotaOverride: AntigravityQuota[] | null = null;
  let sessionActivity: SessionActivity[] = [];
  let historicalSessionRates: Record<string, NonNullable<SessionActivity['output_speed']>> = {};
  let requestedSpeedKeys = new Set<string>();
  let speedHistoryLoading = false;
  let sessionRates: SessionRates | null = null;
  $: sessionRates = mergeSessionRates(sessionActivity, historicalSessionRates);
  let activityPolling = false;
  let activityTimer: number | undefined;
  let quotaTimer: number | undefined;
  let lastQuotaAttemptAt = 0;
  let quotaVisibleSince = Date.now();
  let errorMessage = '';
  let runtimeAvailable = isTauriRuntime();
  let latestObservations: DashboardObservations | null = null;
  let unlistenObservations: (() => void) | undefined;
  let disposed = false;
  let unlistenDashboard: (() => void) | undefined;
  let heatmapRequest = 0;

  let sidebarCollapsed = typeof localStorage !== 'undefined' && localStorage.getItem('tokenscope.sidebarCollapsed') === '1';
  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('tokenscope.sidebarCollapsed', sidebarCollapsed ? '1' : '0');
    }
  }
  let remoteSelectedDevice = 'all';
  let deviceScope: DeviceScope = (typeof localStorage !== 'undefined' && localStorage.getItem('tokenscope.deviceScope')) || 'all';
  const modelActivityCache = createModelActivityCache();

  const { load: loadDashboard, setRefreshInterval: applyRefreshInterval, resetForLocalDateChange: resetDashboardForLocalDateChange, acceptSnapshot, dispose: disposeDashboard } = createDashboardLoader({
    runtimeAvailable: () => runtimeAvailable,
    selection: () => ({ range, start: customStart, end: customEnd }),
    agentChanged: (value) => { agent = value; },
    loadingChanged: (value) => { loading = value; },
    refreshingChanged: (value) => { refreshing = value; },
    errorChanged: (value) => { errorMessage = value; },
    snapshotCleared: () => { snapshot = null; projectionSnapshot = null; },
    snapshotChanged: applySnapshot,
    cachedSnapshotChanged: (restored) => { restoredDashboardSnapshot = restored; },
    snapshotLoaded: (next) => {
      if (!$hubState.displayName && next.identity?.display_name) hubController.setDisplayName(next.identity.display_name);
      if (activeTab === "sessions") void sessionController.load(false, next.data_revision);
      if (runtimeAvailable) void refreshBudgetStatus();
    },
  });

  const sessionController = createSessionController({
    isRuntimeAvailable: () => runtimeAvailable,
    isActive: () => activeTab === 'sessions',
    range: () => range,
    customStart: () => customStart,
    customEnd: () => customEnd,
    refreshDashboard: async (showSpinner) => { await loadDashboard(showSpinner); },
  });
  const sessionState = sessionController.state;
  const hubController = createHubController(() => runtimeAvailable);
  const hubState = hubController.state;
  const webdavController = createWebDavController(() => runtimeAvailable, {
    refreshDashboard: async () => { await loadDashboard(false); },
  });
  const webdavState = webdavController.state;
  const settingsController = createSettingsController(() => runtimeAvailable);
  const settingsState = settingsController.state;

  // Sort & Trend View States
  let modelSortBy: ModelSortBy = 'tokens';
  let trendViewMode: TrendViewMode = 'curve';
  let hoveredCurveIndex: number | null = null;
  let heatmapSnapshot: DashboardSnapshot | null = null;
  let hoveredHeatmapCell: HeatmapCell | null = null;

  $: quotaRefreshing = codexQuotaRefreshing || antigravityQuotaRefreshing;
  $: isContentRefreshing = (refreshing || rangeSwitching) && !loading && !isLocalConfigTab;
  $: quotaRows = antigravityQuotaOverride ?? snapshot?.antigravity_quota ?? [];
  $: activeAntigravityQuotas = filterActiveAntigravityQuotas(quotaRows);
  $: activeCodexQuotas = filterActiveCodexQuotas(codexQuotaOverride ?? snapshot?.codex_quota ?? []);
  $: exhaustedQuotaCount = (
    activeCodexQuotas.filter((q) => q.remaining_basis_points === 0).length +
    activeAntigravityQuotas.filter((q) => q.remaining_basis_points !== null && q.remaining_basis_points === 0).length
  );
  $: warningQuotaCount = (
    activeCodexQuotas.filter((q) => q.remaining_basis_points !== null && q.remaining_basis_points > 0 && q.remaining_basis_points < 2000).length +
    activeAntigravityQuotas.filter((q) => q.remaining_basis_points !== null && q.remaining_basis_points > 0 && q.remaining_basis_points < 2000).length
  );

  async function ensureHeatmapAllDaily() {
    if (!runtimeAvailable) return;
    if (range === 'all' && snapshot?.daily) {
      heatmapSnapshot = snapshot;
      return;
    }
    const request = ++heatmapRequest;
    try {
      const fullSnap = await getDashboardSnapshot('all', 0, undefined, undefined, false);
      if (request === heatmapRequest && (!heatmapSnapshot || fullSnap.generated_at_ms >= heatmapSnapshot.generated_at_ms)) heatmapSnapshot = fullSnap;
    } catch {
      // Fallback to current snapshot.daily silently
    }
  }

  function handleSwitchTrendView(mode: TrendViewMode) {
    trendViewMode = mode;
    hoveredCurveIndex = null;
    hoveredHeatmapCell = null;
    if (mode === 'heatmap') {
      void ensureHeatmapAllDaily();
    }
  }

  // Navigation Items (Grouped)
  type NavItem = { id: Tab; label: string; iconKey: keyof typeof icons };
  const monitoringNavItems: NavItem[] = [
    { id: 'overview', label: '使用总览', iconKey: 'dashboard' },
    { id: 'quota', label: '额度活动', iconKey: 'quota' },
    { id: 'sessions', label: '会话分析', iconKey: 'sessions' },
    { id: 'models', label: '模型排行', iconKey: 'models' },
    { id: 'tools', label: '工具分析', iconKey: 'tools' },
    { id: 'projects', label: '项目分析', iconKey: 'projects' },
    { id: 'devices', label: '设备网络', iconKey: 'devices' },
  ];
  const toolboxNavItems: NavItem[] = [
    { id: 'customizations', label: '技能库', iconKey: 'layers' },
    { id: 'shared-instruction', label: '指令文件', iconKey: 'edit' },
    { id: 'mcp', label: 'MCP 配置', iconKey: 'cpu' },
    { id: 'pricing', label: '模型定价', iconKey: 'pricing' },
  ];
  const settingsNavItem: NavItem = { id: 'settings', label: '系统设置', iconKey: 'settings' };
  const navItems: NavItem[] = [...monitoringNavItems, ...toolboxNavItems, settingsNavItem];
  const toolboxTabSet = new Set<Tab>(toolboxNavItems.map((item) => item.id));

  $: displayedTab = pendingTab ?? failedTab ?? activeTab;
  function reconcileToolboxTab(showToolbox: boolean) {
    if (showToolbox) return;
    const current = pendingTab ?? failedTab ?? activeTab;
    if (toolboxTabSet.has(current)) {
      navSequence += 1;
      pendingTab = null;
      failedTab = null;
      pageLoadError = '';
      activeTab = 'overview';
    }
  }
  $: reconcileToolboxTab($settingsState.showAgentToolbox);
  $: isLocalConfigTab =
    displayedTab === 'pricing' ||
    displayedTab === 'customizations' ||
    displayedTab === 'shared-instruction' ||
    displayedTab === 'mcp' ||
    displayedTab === 'settings';

  // All dashboard-specific projection rules live behind this pure view module.
  $: dashboardView = buildDashboardProjection({
    snapshot: projectionSnapshot,
    heatmapSnapshot,
    todayIso,
    remoteSelectedDevice,
    deviceScope,
    modelSortBy,
    range,
    customStart,
    customEnd,
    heatmapConfig: $heatmapConfig,
  });
  $: hoveredCurvePoint = hoveredCurveIndex === null ? null : dashboardView.chartPoints[hoveredCurveIndex] ?? null;

  $: sessionPage = $sessionState.analysis?.page;
  $: activeTabLabel = navItems.find((t) => t.id === displayedTab)?.label ?? '使用总览';
  $: sessionPageStart = sessionPage && sessionPage.total > 0 ? sessionPage.offset + 1 : 0;
  $: sessionPageEnd = Math.min((sessionPage?.offset ?? 0) + (sessionPage?.sessions.length ?? 0), sessionPage?.total ?? 0);
  $: sessionFilterOptions = $sessionState.analysis?.filter_options ?? { tools: [], models: [], projects: [] };
  $: hasSessionFilters = Boolean($sessionState.search.trim() || $sessionState.toolFilter || $sessionState.modelFilter || $sessionState.projectFilter);

  $: allRemoteDevices = (() => {
    const map = new Map<string, RemoteDevice>();
    for (const d of $hubState.devices) {
      map.set(d.device_id, d);
    }
    for (const d of $webdavState.devices) {
      const existing = map.get(d.device_id);
      if (!existing || (d.last_seen_ms ?? 0) >= (existing.last_seen_ms ?? 0)) {
        map.set(d.device_id, d);
      }
    }
    for (const r of snapshot?.remote_by_device ?? []) {
      if (!map.has(r.owner_device_id) && r.owner_device_id !== snapshot?.identity?.device_id) {
        map.set(r.owner_device_id, {
          device_id: r.owner_device_id,
          display_name: `远端设备 (${r.owner_device_id.slice(0, 6)})`,
          os_name: 'other',
          app_version: 'synced',
          time_zone: snapshot?.time_zone ?? 'UTC',
          created_at_ms: 0,
          last_seen_ms: null,
          revoked_at_ms: null,
        });
      }
    }
    return Array.from(map.values());
  })();

  $: deviceScopeLabel = (() => {
    const rawLocalName = snapshot?.identity?.display_name ?? '本机工作站';
    const localName = $privacyMode
      ? maskDeviceName(rawLocalName, snapshot?.identity?.device_id, true)
      : rawLocalName;
    if (deviceScope === 'all') {
      return selectableRemoteDevices.length > 0 || (snapshot?.remote.total_tokens ?? 0) > 0
        ? `全部设备汇总 (${1 + Math.max(selectableRemoteDevices.length, snapshot?.remote_by_device.length ?? 0)}台)`
        : `全部设备 · ${localName}`;
    }
    if (deviceScope === 'local') {
      return `本机 · ${localName}`;
    }
    const found = selectableRemoteDevices.find((d) => d.device_id === deviceScope);
    const remoteName = found
      ? ($privacyMode ? maskDeviceName(found.display_name, found.device_id, false) : found.display_name)
      : ($privacyMode ? maskDeviceName(deviceScope, deviceScope, false) : deviceScope.slice(0, 6));
    return `远端 · ${remoteName}`;
  })();

  function selectDeviceScope(nextScope: DeviceScope) {
    deviceScope = nextScope;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('tokenscope.deviceScope', nextScope);
    }
  }

  async function handleRenameLocalDevice(displayName: string): Promise<string> {
    const saved = await renameLocalDevice(displayName);
    if (snapshot?.identity) {
      snapshot = {
        ...snapshot,
        identity: {
          ...snapshot.identity,
          display_name: saved,
        },
      };
    }
    void loadDashboard(false);
    return saved;
  }

  $: selectableRemoteDevices = allRemoteDevices.filter(
    (d) => d.device_id !== snapshot?.identity?.device_id && d.revoked_at_ms === null
  );

  function quotaCovers(stored: CodexQuota[], candidate: CodexQuota[]) {
    return candidate.length > 0 && candidate.every((q) => stored.some((s) =>
      s.source_id === q.source_id && s.pool_id === q.pool_id &&
      (s.observed_at_ms > q.observed_at_ms ||
        (s.observed_at_ms === q.observed_at_ms && s.window_duration_minutes === q.window_duration_minutes))
    ));
  }

  function antigravityQuotaCovers(stored: AntigravityQuota[], candidate: AntigravityQuota[]) {
    return candidate.length > 0 && candidate.every((q) => stored.some((s) =>
      s.source_id === q.source_id && s.pool_id === q.pool_id && s.window_id === q.window_id &&
      s.observed_at_ms >= q.observed_at_ms
    ));
  }

  function applySnapshot(next: DashboardSnapshot) {
    if (latestObservations && latestObservations.observed_at_ms > next.generated_at_ms) {
      const { observed_at_ms, ...update } = latestObservations;
      next = { ...next, ...update };
    }
    snapshot = next;
    projectionSnapshot = next;
    if (next.range === 'all') heatmapSnapshot = next;
    else if (trendViewMode === 'heatmap') void ensureHeatmapAllDaily();
    if (codexQuotaOverride && quotaCovers(next.codex_quota, codexQuotaOverride)) codexQuotaOverride = null;
    if (antigravityQuotaOverride && antigravityQuotaCovers(next.antigravity_quota, antigravityQuotaOverride)) antigravityQuotaOverride = null;
  }

  function recordCompletedRates(activities: SessionActivity[]) {
    let next: Record<string, NonNullable<SessionActivity['output_speed']>> | null = null;
    for (const activity of activities) {
      const speed = activity.output_speed;
      if (!speed || speed.kind === 'live_turn_est' || speed.generation_ms <= 0 || speed.output_tokens <= 0) continue;
      const key = `${activity.tool_id}:${activity.session_id}`;
      const existing = (next ?? historicalSessionRates)[key];
      if (!existing || speed.completed_at_ms > existing.completed_at_ms) {
        if (!next) next = { ...historicalSessionRates };
        next[key] = speed;
      }
    }
    if (next) historicalSessionRates = next;
  }

  function speedHistoryCandidates(): Array<{ tool_id: string; session_id: string }> {
    const source =
      activeTab === 'sessions'
        ? (sessionPage?.sessions ?? [])
        : activeTab === 'overview'
          ? (snapshot?.session_usage.sessions ?? [])
          : [];
    const seen = new Set<string>();
    const pending: Array<{ tool_id: string; session_id: string }> = [];
    for (const session of source) {
      if (session.tool_id !== 'codex' && session.tool_id !== 'antigravity' && session.tool_id !== 'pi') continue;
      const key = `${session.tool_id}:${session.session_id}`;
      if (seen.has(key) || requestedSpeedKeys.has(key) || historicalSessionRates[key]) continue;
      seen.add(key);
      pending.push({ tool_id: session.tool_id, session_id: session.session_id });
    }
    return pending;
  }

  async function syncSessionSpeedHistory() {
    if (!runtimeAvailable || speedHistoryLoading || disposed) return;
    if (activeTab !== 'overview' && activeTab !== 'sessions') return;
    const pending = speedHistoryCandidates();
    if (pending.length === 0) return;
    const batch = pending.slice(0, 24);
    for (const item of batch) {
      requestedSpeedKeys.add(`${item.tool_id}:${item.session_id}`);
    }
    speedHistoryLoading = true;
    try {
      const fetched = await getSessionSpeedHistory(batch);
      if (disposed) return;
      const entries = Object.entries(fetched);
      if (entries.length > 0) {
        const next = { ...historicalSessionRates };
        let changed = false;
        for (const [key, speed] of entries) {
          const existing = next[key];
          if (!existing || speed.completed_at_ms >= existing.completed_at_ms) {
            next[key] = speed;
            changed = true;
          }
        }
        if (changed) historicalSessionRates = next;
      }
    } catch {
      // Allow retrying failed session speed backfill on a subsequent pass.
      for (const item of batch) {
        requestedSpeedKeys.delete(`${item.tool_id}:${item.session_id}`);
      }
    } finally {
      speedHistoryLoading = false;
      if (!disposed && speedHistoryCandidates().length > 0) {
        void syncSessionSpeedHistory();
      }
    }
  }

  $: if (runtimeAvailable && (activeTab === 'overview' || activeTab === 'sessions')) {
    void snapshot?.session_usage.sessions;
    void sessionPage?.sessions;
    void syncSessionSpeedHistory();
  }

  async function pollSessionActivity() {
    if (!runtimeAvailable || (activeTab !== 'overview' && activeTab !== 'sessions') || document.visibilityState !== 'visible' || activityPolling) return;
    activityPolling = true;
    try {
      sessionActivity = await getRecentSessionActivity();
      recordCompletedRates(sessionActivity);
    } catch {
      sessionActivity = [];
    } finally {
      activityPolling = false;
    }
  }

  async function handleRefreshCodexQuota() {
    if (!runtimeAvailable || codexQuotaRefreshing) return;
    lastQuotaAttemptAt = Date.now();
    codexQuotaRefreshing = true;
    codexQuotaError = '';
    try {
      const result = await refreshCodexQuotaNow();
      const storedIsNewer = quotaCovers(snapshot?.codex_quota ?? [], result.snapshots);
      codexQuotaOverride = storedIsNewer ? null : result.snapshots;
      codexQuotaError = result.warning ?? '';
      if (result.persisted && snapshot && !storedIsNewer) {
        snapshot = { ...snapshot, codex_quota: result.snapshots };
      }
    } catch (error) {
      codexQuotaError = error instanceof Error ? error.message : String(error);
    } finally {
      codexQuotaRefreshing = false;
    }
  }

  async function handleRefreshAntigravityQuota() {
    if (!runtimeAvailable || antigravityQuotaRefreshing) return;
    antigravityQuotaRefreshing = true;
    antigravityQuotaError = '';
    try {
      const result = await refreshAntigravityQuotaNow();
      const storedIsNewer = antigravityQuotaCovers(
        snapshot?.antigravity_quota ?? [],
        result.snapshots,
      );
      antigravityQuotaOverride = storedIsNewer ? null : result.snapshots;
    } catch (error) {
      antigravityQuotaError = error instanceof Error ? error.message : String(error);
    } finally {
      antigravityQuotaRefreshing = false;
    }
  }

  async function handleRefreshQuota() {
    if (!runtimeAvailable || quotaRefreshing) return;
    lastQuotaAttemptAt = Date.now();
    await Promise.all([
      handleRefreshCodexQuota(),
      handleRefreshAntigravityQuota(),
    ]);
  }

  function pollVisibleCodexQuota() {
    if (!runtimeAvailable || activeTab !== 'quota' || document.visibilityState !== 'visible' || codexQuotaRefreshing) return;
    if (codexQuotaFallbackDue(codexQuotaOverride ?? snapshot?.codex_quota ?? [], Date.now(), lastQuotaAttemptAt, quotaVisibleSince)) {
      void handleRefreshCodexQuota();
    }
  }

  function beginRangeSwitchTransition() {
    rangeSwitching = true;
    if (rangeSwitchTimer !== undefined) window.clearTimeout(rangeSwitchTimer);
    rangeSwitchTimer = window.setTimeout(() => {
      rangeSwitchTimer = undefined;
      rangeSwitching = false;
    }, 520);
  }

  function handleSelectRange(next: Exclude<DashboardRange, 'custom'>) {
    if (range === next) return;
    beginRangeSwitchTransition();
    sessionController.resetForRangeChange();
    range = next;
    void loadDashboard();
  }

  function applyCustomRange({ start, end }: { start: string; end: string }) {
    if (!start || !end || start > end) {
      errorMessage = '请选择有效的起止日期';
      return;
    }
    if (end > todayIso) {
      errorMessage = '结束日期不能晚于今天';
      return;
    }
    customStart = start;
    customEnd = end;
    beginRangeSwitchTransition();
    sessionController.resetForRangeChange();
    range = 'custom';
    void loadDashboard();
  }

  function handleDrillDownDate(date: string) {
    if (!date) return;
    applyCustomRange({ start: date, end: date });
    if (deviceScope === 'all' || deviceScope === 'local') {
      sessionController.applyFilters({});
      void handleSelectTab('sessions');
    }
  }

  function handleInspectTool(toolId: string) {
    if ((deviceScope === 'all' || deviceScope === 'local') && snapshot?.by_tool.some((item) => item.key === toolId)) {
      sessionController.applyFilters({ toolFilter: toolId });
      void handleSelectTab('sessions');
      return;
    }
    void handleSelectTab('tools');
  }

  function handleInspectModel(modelId: string) {
    if ((deviceScope === 'all' || deviceScope === 'local') && snapshot?.by_model.some((item) => item.key === modelId)) {
      sessionController.applyFilters({ modelFilter: modelId });
      void handleSelectTab('sessions');
      return;
    }
    void handleSelectTab('models');
  }

  function handleInspectProject(projectId: string) {
    const projectMatch = snapshot?.by_project.find((item) => item.key === projectId);
    const hasFilterOption = Boolean(
      projectMatch && projectMatch.label !== '项目名称未提供' && !projectMatch.label.startsWith('prj_'),
    );
    if ((deviceScope === 'all' || deviceScope === 'local') && hasFilterOption) {
      sessionController.applyFilters({ projectFilter: projectId });
      void handleSelectTab('sessions');
      return;
    }
    void handleSelectTab('projects');
  }

  function handleInspectSession(session: SessionUsage) {
    sessionController.applyFilters({ openSessionKey: sessionController.actionKey(session) });
    void handleSelectTab('sessions');
  }

  function handleInspectActivity(activity: SessionActivity) {
    sessionController.applyFilters({ toolFilter: activity.tool_id });
    void handleSelectTab('sessions');
  }

  function handleSelectCurrentBillingCycle() {
    const today = todayIso || toIsoDate(new Date());
    const cycle = resolveBillingCycle(today, $billingCycleDayStore);
    applyCustomRange({
      start: cycle.startDate,
      end: today < cycle.endDate ? today : cycle.endDate,
    });
  }

  function runTabEnterEffects(nextTab: Tab) {
    if (nextTab === 'overview') void pollSessionActivity();
    if (nextTab === 'quota') pollVisibleCodexQuota();
    if (nextTab === 'sessions') {
      void pollSessionActivity();
      if (snapshot) void sessionController.load(false, snapshot.data_revision);
    }
    if (nextTab === 'devices' && $webdavState.enabled) void webdavController.refreshDevices();
  }

  async function handleSelectTab(nextTab: Tab) {
    if (!$settingsState.showAgentToolbox && toolboxTabSet.has(nextTab)) return;
    if (pendingTab === nextTab || (!pendingTab && !failedTab && activeTab === nextTab)) return;
    const activeDirtyPrompt =
      activeTab === 'customizations' && customizationDirty
        ? { title: '未保存的更改', message: '当前文件有未保存的更改，确定放弃更改并切换页面？' }
        : activeTab === 'shared-instruction' && sharedInstructionDirty
          ? { title: '未保存的统一指令', message: '统一指令主稿有未保存的更改，确定放弃并切换页面？' }
          : activeTab === 'mcp' && mcpConfigDirty
            ? { title: '未保存的 MCP 修改', message: '当前 MCP 配置有未保存的修改，确定放弃并切换页面？' }
            : null;
    if (
      activeDirtyPrompt &&
      !(await confirmDialog({
        title: activeDirtyPrompt.title,
        message: activeDirtyPrompt.message,
        confirmText: '放弃更改',
      }))
    ) {
      return;
    }
    if (activeTab === 'customizations') customizationDirty = false;
    if (activeTab === 'shared-instruction') sharedInstructionDirty = false;
    if (activeTab === 'mcp') mcpConfigDirty = false;

    const seq = ++navSequence;
    failedTab = null;
    pageLoadError = '';
    if (nextTab === 'overview' || loadedPages[nextTab]) {
      pendingTab = null;
      activeTab = nextTab;
      runTabEnterEffects(nextTab);
      return;
    }

    pendingTab = nextTab;
    try {
      const mod = await pageLoaders[nextTab]();
      if (disposed || seq !== navSequence) return;
      loadedPages = { ...loadedPages, [nextTab]: mod.default };
      activeTab = nextTab;
      pendingTab = null;
      runTabEnterEffects(nextTab);
    } catch (error) {
      if (disposed || seq !== navSequence) return;
      pendingTab = null;
      failedTab = nextTab;
      pageLoadError = error instanceof Error ? error.message : String(error);
    }
  }

  onMount(() => {
    const cleanSettingsListener = settingsController.mount();
    const finishExchangeRateRefresh = runtimeAvailable ? startOnlineExchangeRateRefresh() : undefined;
    const stopProjectUpdateChecks = runtimeAvailable ? startProjectUpdateChecks() : undefined;
    let localDayTimer: number | undefined;
    const syncLocalDay = () => {
      const now = new Date();
      const nextDay = toIsoDate(now);
      const changed = Boolean(todayIso && todayIso !== nextDay);
      todayIso = nextDay;
      if (changed && (range === 'today' || range === '7d' || range === '30d')) {
        sessionController.resetForRangeChange(true);
        resetDashboardForLocalDateChange();
        if (runtimeAvailable) void loadDashboard();
      }
      if (localDayTimer !== undefined) window.clearTimeout(localDayTimer);
      const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
      localDayTimer = window.setTimeout(syncLocalDay, Math.max(1000, midnight.getTime() - now.getTime() + 50));
    };
    syncLocalDay();
    const syncVisibilityTimers = () => {
      const visible = document.visibilityState === 'visible';
      document.documentElement.toggleAttribute('data-page-hidden', !visible);
      if (visible) {
        if (activityTimer === undefined) {
          activityTimer = window.setInterval(() => void pollSessionActivity(), 10_000);
        }
        if (quotaTimer === undefined) {
          quotaTimer = window.setInterval(pollVisibleCodexQuota, 30_000);
        }
      } else {
        if (activityTimer !== undefined) {
          window.clearInterval(activityTimer);
          activityTimer = undefined;
        }
        if (quotaTimer !== undefined) {
          window.clearInterval(quotaTimer);
          quotaTimer = undefined;
        }
      }
      return visible;
    };
    let wasVisible = syncVisibilityTimers();
    const handleVisibilityChange = () => {
      const isVisible = syncVisibilityTimers();
      if (!wasVisible && isVisible) {
        quotaVisibleSince = Date.now();
        syncLocalDay();
        if (activeTab === 'overview' || activeTab === 'sessions') void pollSessionActivity();
        if (activeTab === 'quota') pollVisibleCodexQuota();
      }
      wasVisible = isVisible;
    };
    document.addEventListener('visibilitychange', handleVisibilityChange);
    window.addEventListener('focus', syncLocalDay);
    const unsubscribeRefreshInterval = settingsState.subscribe((current) => {
      applyRefreshInterval(current.refreshIntervalMs);
    });

    if (!customEnd) customEnd = todayIso;
    if (!customStart) customStart = toIsoDate(new Date(Date.now() - 6 * 86_400_000));

    if (runtimeAvailable) {
      hubController.restoreOrigin();
      void listen<{ protocol_version: number; request_key: string; snapshot: DashboardSnapshot }>('dashboard-updated', (event) => {
        const next = event.payload?.snapshot;
        if (!next || event.payload.request_key !== dashboardRequestKey(range, customStart, customEnd)) return;
        acceptSnapshot(next, event.payload.request_key);
        errorMessage = '';
        if (activeTab === 'sessions') void sessionController.load(false, next.data_revision);
      }).then((unlisten) => {
        if (disposed) unlisten(); else unlistenDashboard = unlisten;
      });
    }

    if (runtimeAvailable) {
      void listen<DashboardObservations>('dashboard-observations-updated', ({payload}) => {
        if (latestObservations && payload.observed_at_ms < latestObservations.observed_at_ms) return;
        latestObservations = payload;
        if (snapshot && payload.observed_at_ms >= snapshot.generated_at_ms) {
          const { observed_at_ms, ...update } = payload;
          snapshot = { ...snapshot, ...update };
          if (codexQuotaOverride && quotaCovers(update.codex_quota,codexQuotaOverride)) codexQuotaOverride = null;
        }
      }).then((unlisten) => { if (disposed) unlisten(); else unlistenObservations = unlisten; });
    }

    void pollSessionActivity();
    void loadBudgetAlertConfigAndStatus();
    void loadSubscriptionPlans();

    void loadDashboard().then(() => {
      if ($hubState.hubUrl) void hubController.refreshDevices();
      void webdavController.loadConfig();
    });

    return () => {
      disposed = true;
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      window.removeEventListener('focus', syncLocalDay);
      if (localDayTimer !== undefined) window.clearTimeout(localDayTimer);
      document.documentElement.removeAttribute('data-page-hidden');
      disposeDashboard();
      heatmapRequest += 1;
      unsubscribeRefreshInterval();
      if (activityTimer !== undefined) window.clearInterval(activityTimer);
      if (quotaTimer !== undefined) window.clearInterval(quotaTimer);
      if (rangeSwitchTimer !== undefined) window.clearTimeout(rangeSwitchTimer);
      sessionController.dispose();
      unlistenDashboard?.();
      unlistenObservations?.();
      cleanSettingsListener();
      finishExchangeRateRefresh?.();
      stopProjectUpdateChecks?.();
    };
  });

  async function handleGlobalKeydown(event: KeyboardEvent) {
    const pageSearch = findVisiblePageSearchInput();
    const action = matchGlobalShortcut(event, {
      modalOpen: hasOpenModal(),
      hasPageSearch: Boolean(pageSearch),
    });
    if (!action) return;
    event.preventDefault();
    if (action === 'focus-search') {
      pageSearch?.focus();
      pageSearch?.select();
      return;
    }
    if (action === 'open-sessions-search') {
      const targetTab: Tab = (deviceScope === 'all' || deviceScope === 'local') ? 'sessions' : 'models';
      await handleSelectTab(targetTab);
      await tick();
      const targetInput = findVisiblePageSearchInput();
      targetInput?.focus();
      targetInput?.select();
      return;
    }
    if (action === 'refresh') {
      const refreshBtn = document.querySelector<HTMLButtonElement>('.topbar .refresh-btn');
      if (refreshBtn && !refreshBtn.disabled) {
        refreshBtn.click();
      } else if (!isLocalConfigTab) {
        void loadDashboard();
      }
    }
  }
</script>

<svelte:head>
  <title>TokenScope · 跨设备 AI Token 监控</title>
</svelte:head>

<svelte:window onkeydown={handleGlobalKeydown} />

<div id="operation-toast-stack"></div>
<OperationToast message={$projectUpdateNotice} duration={8_000} />
<div class="app-shell" class:layout-top={$settingsState.navLayout === 'top'}>
  {#if $settingsState.navLayout === 'sidebar'}
    <!-- Sidebar -->
    <aside class="sidebar" class:collapsed={sidebarCollapsed}>
    <div class="brand-row" title="TokenScope" data-tauri-drag-region>
      <img class="brand-icon" src={appIcon} alt="" width="28" height="28" data-tauri-drag-region />
      <div class="brand-title" data-tauri-drag-region>
        TokenScope
      </div>
      <button
        type="button"
        class="sidebar-toggle-btn"
        aria-label={sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'}
        title={sidebarCollapsed ? '展开侧边栏' : '收起侧边栏'}
        onclick={toggleSidebar}
      >
        {@html sidebarCollapsed ? icons.sidebarExpand : icons.sidebarCollapse}
      </button>
    </div>

    <nav aria-label="主导航">
      <div class="nav-group" role="group" aria-label="用量与配额监控">
        <div class="nav-group-label" aria-hidden="true">用量与配额监控</div>
        {#each monitoringNavItems as item (item.id)}
          <button type="button"
            class="nav-button"
            class:active={displayedTab === item.id}
            aria-current={displayedTab === item.id ? 'page' : undefined}
            aria-label={item.label}
            title={item.label}
            onclick={() => handleSelectTab(item.id)}
          >
            <span class="nav-icon">{@html icons[item.iconKey]}</span>
            <span class="nav-label">{item.label}</span>
            {#if item.id === 'quota' && exhaustedQuotaCount > 0}
              <span class="nav-badge alert" title={`${exhaustedQuotaCount} 个额度池已耗尽`}>{exhaustedQuotaCount}</span>
            {:else if item.id === 'quota' && warningQuotaCount > 0}
              <span class="nav-badge warn" title={`${warningQuotaCount} 个额度池即将用尽`}>{warningQuotaCount}</span>
            {/if}
          </button>
        {/each}
      </div>

      {#if $settingsState.showAgentToolbox}
        <div class="nav-group-divider" aria-hidden="true"></div>
        <div class="nav-group" role="group" aria-label="Agent 配置工具箱">
          <div class="nav-group-label" aria-hidden="true">Agent 配置工具箱</div>
          {#each toolboxNavItems as item (item.id)}
            <button type="button"
              class="nav-button"
              class:active={displayedTab === item.id}
              aria-current={displayedTab === item.id ? 'page' : undefined}
              aria-label={item.label}
              title={item.label}
              onclick={() => handleSelectTab(item.id)}
            >
              <span class="nav-icon">{@html icons[item.iconKey]}</span>
              <span class="nav-label">{item.label}</span>
            </button>
          {/each}
        </div>
      {/if}

      <div class="sidebar-spacer"></div>

      <div class="nav-bottom-group">
        <button type="button"
          class="nav-button"
          class:active={displayedTab === settingsNavItem.id}
          aria-current={displayedTab === settingsNavItem.id ? 'page' : undefined}
          aria-label={$pendingProjectUpdate ? `${settingsNavItem.label}，发现新版本 v${$pendingProjectUpdate}` : settingsNavItem.label}
          title={$pendingProjectUpdate ? `发现新版本 v${$pendingProjectUpdate}` : settingsNavItem.label}
          onclick={() => handleSelectTab(settingsNavItem.id)}
        >
          <span class="nav-icon">{@html icons[settingsNavItem.iconKey]}</span>
          <span class="nav-label">{settingsNavItem.label}</span>
          {#if $pendingProjectUpdate}
            <span class="nav-badge" aria-hidden="true">新</span>
          {/if}
        </button>
      </div>
    </nav>

    <div class="sidebar-footer">
      <!-- Theme Switcher -->
      <div class="theme-switch-row" title="切换显示主题">
        <button type="button"
          class="theme-button"
          class:active={$settingsState.theme === 'dark'}
          aria-pressed={$settingsState.theme === 'dark'}
          onclick={() => settingsController.setTheme('dark')}
          title="深色模式"
        >
          {@html icons.moon}
        </button>
        <button type="button"
          class="theme-button"
          class:active={$settingsState.theme === 'light'}
          aria-pressed={$settingsState.theme === 'light'}
          onclick={() => settingsController.setTheme('light')}
          title="浅色模式"
        >
          {@html icons.sun}
        </button>
        <button type="button"
          class="theme-button"
          class:active={$settingsState.theme === 'system'}
          aria-pressed={$settingsState.theme === 'system'}
          onclick={() => settingsController.setTheme('system')}
          title="跟随系统"
        >
          {@html icons.laptop}
        </button>
      </div>
    </div>
    </aside>
  {:else}
    <header class="top-nav-header" data-tauri-drag-region>
      <div class="top-nav-brand" title="TokenScope" data-tauri-drag-region>
        <img class="brand-icon" src={appIcon} alt="" width="24" height="24" data-tauri-drag-region />
        <div class="brand-title" data-tauri-drag-region>TokenScope</div>
      </div>

      <HorizontalNav
        monitoringItems={monitoringNavItems}
        toolboxItems={toolboxNavItems}
        showAgentToolbox={$settingsState.showAgentToolbox}
        {displayedTab}
        {exhaustedQuotaCount}
        {warningQuotaCount}
        onSelectTab={handleSelectTab}
      />

      <div class="top-nav-right" data-tauri-drag-region>
        <div class="top-nav-theme" role="group" aria-label="切换显示主题">
          <button
            type="button"
            class="theme-button"
            class:active={$settingsState.theme === 'dark'}
            aria-pressed={$settingsState.theme === 'dark'}
            onclick={() => settingsController.setTheme('dark')}
            title="深色模式"
            aria-label="深色模式"
          >{@html icons.moon}</button>
          <button
            type="button"
            class="theme-button"
            class:active={$settingsState.theme === 'light'}
            aria-pressed={$settingsState.theme === 'light'}
            onclick={() => settingsController.setTheme('light')}
            title="浅色模式"
            aria-label="浅色模式"
          >{@html icons.sun}</button>
          <button
            type="button"
            class="theme-button"
            class:active={$settingsState.theme === 'system'}
            aria-pressed={$settingsState.theme === 'system'}
            onclick={() => settingsController.setTheme('system')}
            title="跟随系统"
            aria-label="跟随系统"
          >{@html icons.laptop}</button>
        </div>

        <button
          type="button"
          class="top-nav-settings-btn"
          class:active={displayedTab === settingsNavItem.id}
          aria-current={displayedTab === settingsNavItem.id ? 'page' : undefined}
          aria-label={$pendingProjectUpdate ? `${settingsNavItem.label}，发现新版本 v${$pendingProjectUpdate}` : settingsNavItem.label}
          title={$pendingProjectUpdate ? `发现新版本 v${$pendingProjectUpdate}` : settingsNavItem.label}
          onclick={() => handleSelectTab(settingsNavItem.id)}
        >
          {@html icons[settingsNavItem.iconKey]}
          {#if $pendingProjectUpdate}
            <span class="top-nav-settings-dot" aria-hidden="true"></span>
          {/if}
        </button>

        <WindowControls />
      </div>
    </header>
  {/if}

  <!-- Main Area -->
  <main class="main-area">
    <!-- Topbar -->
    {#if $settingsState.navLayout === 'sidebar' || !isLocalConfigTab}
      <DashboardTopbar {activeTabLabel} {deviceScope} {deviceScopeLabel} {selectableRemoteDevices} {snapshot}
        {range} {todayIso} {customStart} {customEnd} billingCycleDay={$billingCycleDayStore}
        {refreshing} restoredSnapshot={restoredDashboardSnapshot} rangeLoading={rangeSwitching || refreshing} {selectDeviceScope} {handleSelectRange} {applyCustomRange} {loadDashboard} showControls={!isLocalConfigTab}
        {isEditingOverviewLayout}
        onToggleOverviewLayout={() => (isEditingOverviewLayout = !isEditingOverviewLayout)}
        onOpenShare={openShareModal}
        hideWindowControls={$settingsState.navLayout === 'top'}
        isSubbar={$settingsState.navLayout === 'top'}
      />
    {/if}

    <!-- Page Content Area -->
    <section
      class="page-content"
      class:fit-viewport={loading && !isLocalConfigTab && displayedTab !== 'overview'}
      class:overview-page={displayedTab === 'overview'}
      class:workspace-page={displayedTab === 'sessions' || displayedTab === 'pricing' || displayedTab === 'projects' || displayedTab === 'customizations' || displayedTab === 'mcp'}
      class:compact-page={displayedTab === 'models' || displayedTab === 'projects' || isLocalConfigTab}
      class:compact-session={displayedTab === 'sessions' && ($sessionState.pageSize <= 7 || ($sessionState.loading && !$sessionState.analysis))}
      class:is-refreshing={isContentRefreshing}
      aria-busy={Boolean(pendingTab) || (!isLocalConfigTab && loading) || isContentRefreshing || undefined}
    >
      {#if errorMessage && !isLocalConfigTab && !pendingTab && !failedTab}
        <div class="notice-box" role="alert">
          {@html icons.alert}
          <p>{errorMessage}</p>
          <button type="button" class="notice-btn" onclick={() => void loadDashboard()}>重试</button>
        </div>
      {/if}

      {#if pendingTab}
        <div class="page-header"><h1>{activeTabLabel}</h1></div>
        <DashboardLoading activeTab={pendingTab} label={`正在加载${activeTabLabel}`} />
      {:else if failedTab}
        <div class="page-header"><h1>{activeTabLabel}</h1></div>
        <section class="panel-card empty-box" role="alert">
          <p>页面加载失败：{pageLoadError}</p>
          <button type="button" class="btn-secondary" onclick={() => void handleSelectTab(failedTab!)}>重试打开</button>
        </section>
      {:else if activeTab === 'pricing' && loadedPages.pricing}
        {@const ModelPricingView = loadedPages.pricing}
        <ModelPricingView {runtimeAvailable} />
      {:else if activeTab === 'customizations' && loadedPages.customizations}
        {@const AgentCustomizationsView = loadedPages.customizations}
        <AgentCustomizationsView {runtimeAvailable} bind:dirty={customizationDirty} />
      {:else if activeTab === 'shared-instruction' && loadedPages['shared-instruction']}
        {@const SharedInstructionPageView = loadedPages['shared-instruction']}
        <SharedInstructionPageView {runtimeAvailable} bind:dirty={sharedInstructionDirty} />
      {:else if activeTab === 'mcp' && loadedPages.mcp}
        {@const McpConfigPageView = loadedPages.mcp}
        <McpConfigPageView {runtimeAvailable} bind:dirty={mcpConfigDirty} />
      {:else if activeTab === 'settings' && loadedPages.settings}
        {@const SettingsView = loadedPages.settings}
        <SettingsView
          currentTheme={$settingsState.theme}
          typography={$settingsState.typography}
          rollingNumbersEnabled={$settingsState.rollingNumbersEnabled}
          showAgentToolbox={$settingsState.showAgentToolbox}
          navLayout={$settingsState.navLayout}
          cardStyle={$settingsState.cardStyle}
          refreshIntervalMs={$settingsState.refreshIntervalMs}
          autostartEnabled={$settingsState.autostartEnabled}
          autostartLoaded={$settingsState.autostartLoaded}
          autostartBusy={$settingsState.autostartBusy}
          autostartError={$settingsState.autostartError}
          {runtimeAvailable}
          {agent}
          onSwitchTheme={settingsController.setTheme}
          onSetTypography={settingsController.setTypography}
          onToggleRollingNumbers={settingsController.toggleRollingNumbers}
          onToggleAgentToolbox={settingsController.toggleShowAgentToolbox}
          onSetNavLayout={settingsController.setNavLayout}
          onSetCardStyle={settingsController.setCardStyle}
          onSetRefreshInterval={settingsController.setRefreshInterval}
          onToggleAutostart={settingsController.toggleAutostart}
          onRefreshAutostart={settingsController.refreshAutostart}
          onRunDiagnostics={runDiagnostics}
        />
      {:else if loading}
        <div class="page-header"><h1>{activeTabLabel}</h1></div>
        <DashboardLoading {activeTab} label={`正在加载${activeTabLabel}`} />
      {:else if snapshot}
        <!-- TAB 1: OVERVIEW (DASHBOARD) -->
        {#if activeTab === 'overview'}
          <OverviewPage
            {snapshot}
            {deviceScope}
            {deviceScopeLabel}
            {range}
            rangeLabel={dashboardView.rangeLabel}
            {customStart}
            {customEnd}
            {todayIso}
            billingCycleDay={$billingCycleDayStore}
            budgetStatus={$budgetStatusStore}
            subscriptionPlans={$subscriptionPlansStore}
            {sessionActivity}
            {sessionRates}
            local={dashboardView.local}
            tools={dashboardView.scopedTools}
            sortedModels={dashboardView.sortedModels}
            topModelTotal={dashboardView.topModelTotal}
            scopedProjects={dashboardView.scopedProjects}
            {activeAntigravityQuotas}
            {activeCodexQuotas}
            {codexQuotaRefreshing}
            onRefreshCodexQuota={handleRefreshCodexQuota}
            remoteDevices={allRemoteDevices}
            exactRatio={dashboardView.exactRatio}
            cacheHitRate={dashboardView.tokenShares.cacheHitRate}
            inputShareRate={dashboardView.tokenShares.inputShareRate}
            outputShareRate={dashboardView.tokenShares.outputShareRate}
            cacheShareRate={dashboardView.tokenShares.cacheShareRate}
            reasoningShareRate={dashboardView.tokenShares.reasoningShareRate}
            cacheTokens={dashboardView.tokenShares.cacheTokens}
            {trendViewMode}
            bind:hoveredCurveIndex
            bind:hoveredHeatmapCell
            chartValues={dashboardView.chartValues}
            chartMax={dashboardView.chartMax}
            chartPoints={dashboardView.chartPoints}
            {hoveredCurvePoint}
            heatmapCalendar={dashboardView.heatmapCalendar}
            topToolTotal={dashboardView.topToolTotal}
            onSwitchTrendView={handleSwitchTrendView}
            cardStyle={$settingsState.cardStyle}
            rollingNumbersEnabled={$settingsState.rollingNumbersEnabled}
            onNavigateTools={() => handleSelectTab('tools')}
            onNavigateSessions={() => handleSelectTab('sessions')}
            onNavigateModels={() => handleSelectTab('models')}
            onNavigateProjects={() => handleSelectTab('projects')}
            onNavigateQuota={() => handleSelectTab('quota')}
            onNavigateDevices={() => handleSelectTab('devices')}
            onNavigatePricing={() => handleSelectTab('pricing')}
            onNavigateBudgetSettings={() => {
              void handleSelectTab('settings').then(() => {
                setTimeout(() => document.getElementById('budget-settings')?.scrollIntoView({ behavior: 'smooth', block: 'start' }), 60);
              });
            }}
            onSelectBillingCycle={handleSelectCurrentBillingCycle}
            onSelectDate={handleDrillDownDate}
            onInspectTool={handleInspectTool}
            onInspectModel={handleInspectModel}
            onInspectProject={handleInspectProject}
            onInspectSession={handleInspectSession}
            onInspectActivity={handleInspectActivity}
            isEditingLayout={isEditingOverviewLayout}
            onToggleEditLayout={() => (isEditingOverviewLayout = !isEditingOverviewLayout)}
            onOpenShare={openShareModal}
          />
        <!-- TAB 2: MULTI-DEVICE (多设备网络) -->
        {:else if activeTab === 'devices' && loadedPages.devices}
          {@const DevicesView = loadedPages.devices}
          <DevicesView
            {snapshot}
            local={dashboardView.local}
            remoteDevices={allRemoteDevices}
            {selectableRemoteDevices}
            bind:remoteSelectedDevice
            remoteToolRows={dashboardView.remoteToolRows}
            remoteModelRows={dashboardView.remoteModelRows}
            bind:hubUrl={$hubState.hubUrl}
            bind:pairingCode={$hubState.pairingCode}
            bind:hubDisplayName={$hubState.displayName}
            hubBusy={$hubState.busy}
            hubError={$hubState.error}
            hubSuccess={$hubState.success}
            hubPaired={$hubState.paired}
            onPairWithHub={hubController.pair}
            onRefreshHubDevices={hubController.refreshDevices}
            onRenameHubDevice={hubController.renameDevice}
            onRotateHubCredential={hubController.rotateCredential}
            onDisconnectHub={hubController.disconnect}
            bind:webdavUrl={$webdavState.url}
            bind:webdavUsername={$webdavState.username}
            bind:webdavPassword={$webdavState.password}
            webdavSavedUrl={$webdavState.savedUrl}
            webdavSavedUsername={$webdavState.savedUsername}
            webdavEnabled={$webdavState.enabled}
            webdavBusy={$webdavState.busy}
            webdavTesting={$webdavState.testing}
            webdavSyncing={$webdavState.syncing}
            webdavMigrating={$webdavState.migrating}
            webdavError={$webdavState.error}
            webdavSuccess={$webdavState.success}
            webdavLastSyncAt={$webdavState.lastSyncAt}
            webdavMigrationPrompt={$webdavState.migrationPrompt}
            onTestWebDav={webdavController.testConnection}
            onSaveWebDav={webdavController.saveConfig}
            onSyncWebDavNow={webdavController.syncNow}
            onRefreshWebDavDevices={webdavController.refreshDevices}
            onDisconnectWebDav={webdavController.disconnect}
            onConfirmWebDavMigration={webdavController.executeMigration}
            onCancelWebDavMigration={webdavController.dismissMigrationPrompt}
            onRepublishWebDavHistory={webdavController.republishCurrentHistory}
            onResetWebDavCursors={webdavController.resetCursorsAndSync}
            onRenameLocalDevice={handleRenameLocalDevice}
          />
        <!-- TAB 3: TOOLS ANALYSIS (工具分析) -->
        {:else if activeTab === 'tools' && loadedPages.tools}
          {@const ToolsView = loadedPages.tools}
          <ToolsView snapshot={snapshot} local={dashboardView.local} tools={dashboardView.scopedTools} />
        <!-- TAB 4: MODELS ANALYSIS (模型分析) -->
        {:else if activeTab === 'models' && loadedPages.models}
          {@const ModelsView = loadedPages.models}
          <ModelsView
            {snapshot}
            {deviceScope}
            {deviceScopeLabel}
            {range}
            rangeLabel={dashboardView.rangeLabel}
            sortedModels={dashboardView.sortedModels}
            topModelTotal={dashboardView.topModelTotal}
            bind:modelSortBy
            activityCache={modelActivityCache}
            onOpenShare={openShareModal}
          />
        {:else if activeTab === 'sessions' && loadedPages.sessions}
          {@const SessionsView = loadedPages.sessions}
          {#if deviceScope !== 'all' && deviceScope !== 'local'}
            <div class="page-header"><h1>会话分析</h1></div>
            <section class="panel-card empty-box">
              <p>远端会话明细和实时状态暂未同步，请在源设备查看。</p>
              <button type="button" class="btn-secondary" onclick={() => selectDeviceScope('local')}>查看本机会话</button>
            </section>
          {:else}
          <SessionsView
            timeZone={snapshot?.time_zone ?? 'UTC'}
            {sessionActivity}
            {sessionRates}
            pendingOpenSessionKey={$sessionState.pendingOpenKey}
            onClearPendingOpenSession={sessionController.clearPendingOpenKey}
            {sessionPage}
            {sessionPageStart}
            {sessionPageEnd}
            {range}
            {deviceScopeLabel}
            rangeLabel={dashboardView.rangeLabel}
            bind:sessionSearch={$sessionState.search}
            bind:sessionToolFilter={$sessionState.toolFilter}
            bind:sessionModelFilter={$sessionState.modelFilter}
            bind:sessionProjectFilter={$sessionState.projectFilter}
            sessionLoading={$sessionState.loading}
            sessionError={$sessionState.error}
            sessionOffset={$sessionState.offset}
            sessionPageSize={$sessionState.pageSize}
            onSetSessionPageSize={sessionController.setPageSize}
            pendingSessionDeleteKey={$sessionState.pendingDeleteKey}
            deletingSessionKey={$sessionState.deletingKey}
            sessionActionMessage={$sessionState.actionMessage}
            sessionActionError={$sessionState.actionError}
            {sessionFilterOptions}
            {hasSessionFilters}
            {refreshing}
            sessionActionKey={sessionController.actionKey}
            onScheduleSessionAnalysis={sessionController.schedule}
            onClearSessionFilters={sessionController.clearFilters}
            onSessionPage={sessionController.setPage}
            getSessionProjectLabel={sessionController.projectLabel}
            onRequestSessionDelete={sessionController.requestDelete}
            onCancelSessionDelete={sessionController.cancelDelete}
            onConfirmSessionDelete={sessionController.confirmDelete}
            onShowAllDates={() => handleSelectRange('all')}
            onLoadSessionAnalysis={sessionController.load}
            onOpenShare={openShareModal}
          />
          {/if}
        <!-- TAB 5: PROJECTS (项目分析) -->
        {:else if activeTab === 'projects' && loadedPages.projects}
          {@const ProjectsView = loadedPages.projects}
          <ProjectsView snapshot={snapshot} local={dashboardView.local} projects={dashboardView.scopedProjects} remoteDevices={allRemoteDevices} {deviceScope} {deviceScopeLabel} {range} rangeLabel={dashboardView.rangeLabel} onOpenShare={openShareModal} />
        <!-- PROVIDER QUOTAS AND ACTIVITY -->
        {:else if activeTab === 'quota' && loadedPages.quota}
          {@const QuotaView = loadedPages.quota}
          <QuotaView
            codexQuotas={activeCodexQuotas}
            antigravityQuotas={quotaRows}
            refreshing={quotaRefreshing}
            codexRefreshing={codexQuotaRefreshing}
            antigravityRefreshing={antigravityQuotaRefreshing}
            {codexQuotaError}
            {antigravityQuotaError}
            onRefreshQuota={handleRefreshQuota}
          />
        {/if}
      {/if}
    </section>
  </main>
</div>

<AppDialogHost />

{#if shareModalOpen && snapshot && shareModalComponent}
  <svelte:component
    this={shareModalComponent}
    {snapshot}
    {heatmapSnapshot}
    {deviceScope}
    remoteDevices={allRemoteDevices}
    initialRange={range}
    initialCustomStart={customStart}
    initialCustomEnd={customEnd}
    {todayIso}
    billingCycleDay={$billingCycleDayStore}
    onClose={() => (shareModalOpen = false)}
  />
{/if}
