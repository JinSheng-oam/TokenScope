import { getAgentStatus, getDashboardSnapshot, startAgent } from './api';
import { createRequestGate, dashboardRequestKey } from './dashboardRequests';
import { readDashboardSnapshot, saveDashboardSnapshot } from './dashboardSnapshotStorage';
import type { AgentStatus, DashboardRange, DashboardSnapshot } from './types';

interface DashboardLoaderOptions {
  runtimeAvailable: () => boolean;
  selection: () => { range: DashboardRange; start: string; end: string };
  agentChanged: (status: AgentStatus) => void;
  loadingChanged: (loading: boolean) => void;
  refreshingChanged: (refreshing: boolean) => void;
  errorChanged: (message: string) => void;
  snapshotCleared: () => void;
  snapshotChanged: (snapshot: DashboardSnapshot) => void;
  snapshotLoaded: (snapshot: DashboardSnapshot) => void;
  cachedSnapshotChanged?: (restored: boolean) => void;
}

export function createDashboardLoader(options: DashboardLoaderOptions) {
  const dashboardRequests = createRequestGate();
  let agentStarted = false;
  let appliedSnapshotKey = '';
  let appliedAt = 0;
  let restored = false;
  let refreshTimer: number | undefined;
  let appliedRefreshIntervalMs = -1;
  let pending: { key: string; promise: Promise<boolean> } | undefined;

  function acceptSnapshot(next: DashboardSnapshot, key: string) {
    const { range, start, end } = options.selection();
    if (key !== dashboardRequestKey(range, start, end)) return;
    if (!restored && appliedSnapshotKey === key && appliedAt > next.generated_at_ms) return;
    const shouldSave = restored || appliedSnapshotKey !== key || appliedAt !== next.generated_at_ms;
    appliedSnapshotKey = key;
    appliedAt = next.generated_at_ms;
    restored = false;
    options.cachedSnapshotChanged?.(false);
    options.snapshotChanged(next);
    if (shouldSave) saveDashboardSnapshot(range, key, next);
  }

  function clearSnapshot() {
    appliedAt = 0;
    appliedSnapshotKey = '';
    restored = false;
    options.cachedSnapshotChanged?.(false);
    options.snapshotCleared();
  }

  function resetForLocalDateChange() {
    dashboardRequests.invalidate();
    pending = undefined;
    clearSnapshot();
    options.refreshingChanged(false);
  }

  function fetchSnapshot(selectedRange: DashboardRange, start: string, end: string) {
    return getDashboardSnapshot(
      selectedRange,
      0,
      selectedRange === 'custom' ? start : undefined,
      selectedRange === 'custom' ? end : undefined
    );
  }

  function loadDashboard(showSpinner = true): Promise<boolean> {
    const { range, start, end } = options.selection();
    const key = dashboardRequestKey(range, start, end);
    if (pending?.key === key) {
      if (showSpinner) options.refreshingChanged(true);
      return pending.promise;
    }
    const promise = loadSelection(showSpinner, range, start, end, key).finally(() => {
      if (pending?.promise === promise) pending = undefined;
    });
    pending = { key, promise };
    return promise;
  }

  async function loadSelection(showSpinner: boolean, selectedRange: DashboardRange, start: string, end: string, key: string) {
    const request = dashboardRequests.begin();
    if (!options.runtimeAvailable()) {
      options.errorChanged('请在 TokenScope 桌面端运行环境查看实时统计。');
      options.loadingChanged(false);
      options.refreshingChanged(false);
      return false;
    }
    if (showSpinner) options.refreshingChanged(true);
    options.errorChanged('');
    if (appliedSnapshotKey !== key) {
      const saved = readDashboardSnapshot(selectedRange, key);
      if (saved) {
        appliedSnapshotKey = key;
        restored = true;
        options.cachedSnapshotChanged?.(true);
        options.snapshotChanged(saved);
        options.loadingChanged(false);
      } else {
        clearSnapshot();
        options.loadingChanged(true);
      }
    }
    try {
      const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
      let currentAgent: AgentStatus;
      if (!agentStarted) {
        currentAgent = await startAgent(timeZone);
        agentStarted = true;
      } else {
        currentAgent = await getAgentStatus();
        if (!currentAgent.running && currentAgent.binaryFound) {
          currentAgent = await startAgent(timeZone);
        }
      }
      if (!dashboardRequests.isCurrent(request)) return false;
      options.agentChanged(currentAgent);
      if (!currentAgent.running) {
        options.errorChanged(currentAgent.message);
        if (appliedSnapshotKey !== key) clearSnapshot();
      } else if (!currentAgent.databaseReady) {
        options.errorChanged('Agent 已启动，正在初始化本地 SQLite WAL 数据库…');
        if (appliedSnapshotKey !== key) clearSnapshot();
      } else {
        const nextSnapshot = await fetchSnapshot(selectedRange, start, end);
        if (!dashboardRequests.isCurrent(request)) return false;
        acceptSnapshot(nextSnapshot, key);
        options.snapshotLoaded(nextSnapshot);
        return true;
      }
      return false;
    } catch (error) {
      if (dashboardRequests.isCurrent(request)) options.errorChanged(error instanceof Error ? error.message : String(error));
      return false;
    } finally {
      if (dashboardRequests.isCurrent(request)) { options.loadingChanged(false); options.refreshingChanged(false); }
    }
  }

  function applyRefreshInterval(intervalMs: number) {
    if (intervalMs === appliedRefreshIntervalMs) return;
    appliedRefreshIntervalMs = intervalMs;
    if (refreshTimer !== undefined) {
      window.clearInterval(refreshTimer);
      refreshTimer = undefined;
    }
    if (intervalMs > 0) {
      refreshTimer = window.setInterval(() => { if (document.visibilityState === 'visible') void loadDashboard(false); }, intervalMs);
    }
  }

  function dispose() {
    dashboardRequests.invalidate();
    pending = undefined;
    if (refreshTimer !== undefined) window.clearInterval(refreshTimer);
    refreshTimer = undefined;
  }

  return { load: loadDashboard, setRefreshInterval: applyRefreshInterval, resetForLocalDateChange, acceptSnapshot, dispose };
}
