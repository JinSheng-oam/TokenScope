import { invoke } from '@tauri-apps/api/core';
import type {
  AgentStatus,
  AntigravityQuotaRefreshResult,
  BudgetAlertConfig,
  BudgetStatusSnapshot,
  CodexQuotaRefreshResult,
  DashboardRange,
  DashboardResponse,
  DashboardSnapshot,
  DiagnosticReport,
  ExportSaveResult,
  PairHubResult,
  RemoteDeviceList,
  SessionActivity,
  SessionAnalysisPage,
  SessionAnalysisResponse,
  SubscriptionPlan,
  WidgetsConfig,
  WidgetsRuntimeStatus,
} from './types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function startAgent(timeZone: string): Promise<AgentStatus> {
  return invoke<AgentStatus>('start_agent', { timeZone });
}

export async function getAgentStatus(): Promise<AgentStatus> {
  return invoke<AgentStatus>('get_agent_status');
}

export async function refreshCodexQuotaNow(): Promise<CodexQuotaRefreshResult> {
  return invoke<CodexQuotaRefreshResult>('refresh_codex_quota_now');
}

export async function refreshAntigravityQuotaNow(): Promise<AntigravityQuotaRefreshResult> {
  return invoke<AntigravityQuotaRefreshResult>('refresh_antigravity_quota_now');
}

export async function getRecentSessionActivity(): Promise<SessionActivity[]> {
  return invoke<SessionActivity[]>('recent_session_activity');
}

export async function getSessionSpeedHistory(
  sessions: Array<{ tool_id: string; session_id: string }>
): Promise<Record<string, NonNullable<SessionActivity['output_speed']>>> {
  return invoke<Record<string, NonNullable<SessionActivity['output_speed']>>>('get_session_speed_history', {
    sessions,
  });
}

export async function runDiagnostics(): Promise<DiagnosticReport> {
  return invoke<DiagnosticReport>('run_diagnostics');
}

export async function getDashboardSnapshot(
  range: DashboardRange,
  sessionOffset = 0,
  startDate?: string,
  endDate?: string,
  watch = true
): Promise<DashboardSnapshot> {
  const response = await invoke<DashboardResponse>('get_dashboard_snapshot', {
    range,
    sessionOffset,
    watch,
    startDate: startDate ?? null,
    endDate: endDate ?? null,
  });
  if (response.protocol_version !== 2) throw new Error('Agent IPC 协议版本不兼容，请更新桌面端和 Agent');
  return response.snapshot;
}

export async function getSessionAnalysis(
  range: DashboardRange,
  sessionOffset: number,
  filters: { search: string; toolId: string; modelId: string; projectId: string; pageSize?: number },
  startDate?: string,
  endDate?: string
): Promise<SessionAnalysisPage> {
  const response = await invoke<SessionAnalysisResponse>('get_session_analysis', {
    range,
    sessionOffset,
    search: filters.search.trim() || null,
    sessionLimit: filters.pageSize ?? null,
    toolId: filters.toolId || null,
    modelId: filters.modelId || null,
    projectId: filters.projectId || null,
    startDate: startDate ?? null,
    endDate: endDate ?? null,
  });
  if (response.protocol_version !== 1) throw new Error('会话查询协议版本不兼容，请更新桌面端和 Agent');
  return response.analysis;
}

export async function deleteSession(toolId: string, sessionId: string): Promise<number> {
  const response = await invoke<{ deletedRecords: number }>('delete_session', { toolId, sessionId });
  return response.deletedRecords;
}

export async function getAutostartEnabled(): Promise<boolean> {
  return invoke<boolean>('get_autostart_enabled');
}

export async function setAutostartEnabled(enabled: boolean): Promise<boolean> {
  return invoke<boolean>('set_autostart_enabled', { enabled });
}

export async function getLowMemoryMode(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return invoke<boolean>('get_low_memory_mode');
}

export async function setLowMemoryMode(enabled: boolean): Promise<boolean> {
  return invoke<boolean>('set_low_memory_mode', { enabled });
}

export async function setThemePreference(mode: 'dark' | 'light' | 'system'): Promise<void> {
  return invoke<void>('set_theme_preference', { mode });
}


export async function pairHubDevice(hubUrl: string, pairingCode: string, displayName: string): Promise<PairHubResult> {
  return invoke<PairHubResult>('pair_hub_device', { hubUrl, pairingCode, displayName });
}

export async function listHubDevices(hubUrl: string): Promise<RemoteDeviceList> {
  const response = await invoke<RemoteDeviceList>('list_hub_devices', { hubUrl });
  if (response.protocol_version !== 1) throw new Error('Hub API 协议版本不兼容');
  return response;
}

export async function renameHubDevice(hubUrl: string, displayName: string): Promise<string> {
  return invoke<string>('rename_hub_device', { hubUrl, displayName });
}

export async function renameLocalDevice(displayName: string): Promise<string> {
  return invoke<string>('rename_local_device', { displayName });
}

export async function rotateHubDeviceToken(hubUrl: string): Promise<number> {
  return invoke<number>('rotate_hub_device_token', { hubUrl });
}

export type WebDavPublicConfig = {
  enabled: boolean;
  url: string;
  username: string;
};

export type WebDavSyncReport = {
  uploaded_records: number;
  uploaded_batches: number;
  pulled_records: number;
  pulled_batches: number;
  remaining_due: number;
};

export type WebDavLocalSyncStats = {
  local_records: number;
  outbox_pending: number;
  remote_cursors: number;
};

export type WebDavServerMigrationReport = {
  copied_devices: number;
  copied_batches: number;
  copied_records: number;
  copied_instructions: boolean;
  skipped_devices: number;
};

export type WebDavMigrationMode = 'copy_from_old' | 'republish_local' | 'switch_only';

export type WebDavMigrationResult = {
  url: string;
  username: string;
  migration: WebDavServerMigrationReport;
  sync_report: WebDavSyncReport;
  requeued_records: number;
  reset_cursors: number;
};

export async function testWebDavConnection(url: string, username: string, password: string): Promise<boolean> {
  return invoke<boolean>('test_webdav_connection', { url, username, password });
}

export async function saveWebDavConfig(url: string, username: string, password: string): Promise<boolean> {
  return invoke<boolean>('save_webdav_config', { url, username, password });
}

export async function getWebDavConfig(): Promise<WebDavPublicConfig | null> {
  return invoke<WebDavPublicConfig | null>('get_webdav_config');
}

export async function disconnectWebDav(): Promise<boolean> {
  return invoke<boolean>('disconnect_webdav');
}

export async function listWebDavDevices(): Promise<RemoteDeviceList> {
  const response = await invoke<RemoteDeviceList>('list_webdav_devices');
  if (response.protocol_version !== 1) throw new Error('WebDAV API 协议版本不兼容');
  return response;
}

export async function syncWebDavNow(): Promise<WebDavSyncReport> {
  return invoke<WebDavSyncReport>('sync_webdav_now');
}

export async function getWebDavLocalSyncStats(): Promise<WebDavLocalSyncStats> {
  return invoke<WebDavLocalSyncStats>('get_webdav_local_sync_stats');
}

export async function migrateWebDavServer(
  url: string,
  username: string,
  password: string,
  mode: WebDavMigrationMode,
  resetCursors = false,
): Promise<WebDavMigrationResult> {
  return invoke<WebDavMigrationResult>('migrate_webdav_server', {
    url,
    username,
    password,
    mode,
    resetCursors,
  });
}

export async function resetWebDavCursorsAndSync(): Promise<WebDavSyncReport> {
  return invoke<WebDavSyncReport>('reset_webdav_cursors_and_sync');
}

export async function disconnectHubDevice(hubUrl: string): Promise<boolean> {
  return invoke<boolean>('disconnect_hub_device', { hubUrl });
}

const PREVIEW_BUDGET_KEY = 'tokenscope.preview.budgetAlertConfig';
const PREVIEW_SUBSCRIPTIONS_KEY = 'tokenscope.preview.subscriptionPlans';
const PREVIEW_WIDGETS_KEY = 'tokenscope.preview.widgetsConfig';

const DEFAULT_BUDGET_ALERT_CONFIG: BudgetAlertConfig = {
  quotaAlertsEnabled: true,
  quotaWarningPercent: 20,
  quotaResetNotifyEnabled: true,
  budgetAlertsEnabled: true,
  rules: [],
};

function readPreviewJson<T>(storageKey: string, fallback: T): T {
  try {
    if (typeof localStorage === 'undefined') return fallback;
    const raw = localStorage.getItem(storageKey);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writePreviewJson<T>(storageKey: string, value: T): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(storageKey, JSON.stringify(value));
  } catch {
    // Ignore storage failures in browser preview mode.
  }
}

export async function getBudgetAlertConfig(): Promise<BudgetAlertConfig> {
  if (!isTauriRuntime()) {
    return readPreviewJson<BudgetAlertConfig>(PREVIEW_BUDGET_KEY, {
      ...DEFAULT_BUDGET_ALERT_CONFIG,
      rules: [],
    });
  }
  return invoke<BudgetAlertConfig>('get_budget_alert_config');
}

export async function saveBudgetAlertConfig(config: BudgetAlertConfig): Promise<BudgetAlertConfig> {
  if (!isTauriRuntime()) {
    writePreviewJson(PREVIEW_BUDGET_KEY, config);
    return config;
  }
  return invoke<BudgetAlertConfig>('save_budget_alert_config', { config });
}

export async function getBudgetStatus(): Promise<BudgetStatusSnapshot> {
  if (!isTauriRuntime()) {
    const cfg = readPreviewJson<BudgetAlertConfig>(PREVIEW_BUDGET_KEY, DEFAULT_BUDGET_ALERT_CONFIG);
    return {
      generatedAtMs: Date.now(),
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
      rules: cfg.rules.map((rule) => ({
        ruleId: rule.id,
        label: rule.label,
        toolId: rule.toolId,
        period: rule.period,
        periodKey: 'preview',
        limitMicrousd: rule.limitMicrousd,
        spentMicrousd: 0,
        pricedRecords: 0,
        unpricedRecords: 0,
        percentUsed: 0,
        alertLevel: 'ok',
        enabled: rule.enabled,
      })),
    };
  }
  return invoke<BudgetStatusSnapshot>('get_budget_status');
}

export async function sendTestNotification(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return invoke<void>('send_test_notification');
}

export async function getSubscriptionPlans(): Promise<SubscriptionPlan[]> {
  if (!isTauriRuntime()) {
    return readPreviewJson<SubscriptionPlan[]>(PREVIEW_SUBSCRIPTIONS_KEY, []);
  }
  return invoke<SubscriptionPlan[]>('get_subscription_plans');
}

export async function saveSubscriptionPlans(plans: SubscriptionPlan[]): Promise<SubscriptionPlan[]> {
  if (!isTauriRuntime()) {
    writePreviewJson(PREVIEW_SUBSCRIPTIONS_KEY, plans);
    return plans;
  }
  return invoke<SubscriptionPlan[]>('save_subscription_plans', { plans });
}

export async function saveExportFile(filename: string, content: string): Promise<ExportSaveResult> {
  if (!isTauriRuntime()) {
    const bytes = new TextEncoder().encode(content).byteLength;
    if (typeof document !== 'undefined' && typeof URL !== 'undefined') {
      const mime = filename.endsWith('.json')
        ? 'application/json;charset=utf-8'
        : filename.endsWith('.md')
          ? 'text/markdown;charset=utf-8'
          : 'text/csv;charset=utf-8';
      const blob = new Blob([content], { type: mime });
      const href = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = href;
      anchor.download = filename;
      anchor.style.display = 'none';
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      setTimeout(() => URL.revokeObjectURL(href), 1000);
    }
    return { path: filename, bytes };
  }
  return invoke<ExportSaveResult>('save_export_file', { filename, content });
}

export async function saveShareImage(filename: string, pngBase64: string): Promise<ExportSaveResult> {
  const cleaned = pngBase64.replace(/^data:image\/png;base64,/, '');
  if (!isTauriRuntime()) {
    const binary = typeof atob === 'function' ? atob(cleaned) : '';
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    if (typeof document !== 'undefined' && typeof URL !== 'undefined') {
      const blob = new Blob([bytes], { type: 'image/png' });
      const href = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = href;
      anchor.download = filename;
      anchor.style.display = 'none';
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      setTimeout(() => URL.revokeObjectURL(href), 1000);
    }
    return { path: filename, bytes: bytes.byteLength };
  }
  return invoke<ExportSaveResult>('save_share_image', { filename, pngBase64: cleaned });
}

const DEFAULT_WIDGETS_CONFIG: WidgetsConfig = {
  version: 1,
  refreshIntervalSec: 3,
  includeTtft: false,
  taskbar: {
    enabled: false,
    metrics: ['today_tokens', 'today_cost', 'lowest_quota', 'live_speed'],
    anchor: 'tray_left',
    offsetX: 0,
    offsetY: 0,
    scale: 1,
    theme: 'system_taskbar',
    accent: 'indigo',
    opacity: 0.96,
    cornerRadius: 9,
    showLabels: true,
    showDots: true,
    showBorder: true,
    blurBackground: false,
    backdrop: 'none',
    clickAction: 'open_app',
    autoHideFullscreen: true,
    embedInTaskbar: false,
    embedGdiChild: false,
  },
  floating: {
    enabled: false,
    layout: 'standard',
    metrics: [
      'today_tokens',
      'today_cost',
      'cache_hit_rate',
      'budget',
      'codex_quota',
      'antigravity_quota',
      'live_speed',
      'daily_trend',
    ],
    title: '',
    theme: 'follow_app',
    accent: 'indigo',
    opacity: 0.94,
    scale: 1,
    cornerRadius: 14,
    showHeader: true,
    showBorder: true,
    showShadow: true,
    blurBackground: false,
    backdrop: 'none',
    snapToEdges: true,
    autoHideFullscreen: false,
    clickAction: 'open_app',
    alwaysOnTop: true,
    pinToDesktop: false,
    clickThrough: false,
    locked: false,
    x: null,
    y: null,
  },
  currency: {
    code: 'USD',
    exchangeRate: 7.25,
    decimalPlaces: 2,
  },
};

export async function isWidgetsSupported(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('is_widgets_supported');
}

export async function getWidgetsRuntimeStatus(): Promise<WidgetsRuntimeStatus> {
  if (!isTauriRuntime()) return { taskbarMode: 'off' };
  return invoke<WidgetsRuntimeStatus>('get_widgets_runtime_status');
}

export async function getWidgetsConfig(): Promise<WidgetsConfig> {
  if (!isTauriRuntime()) {
    return readPreviewJson(PREVIEW_WIDGETS_KEY, DEFAULT_WIDGETS_CONFIG);
  }
  return invoke<WidgetsConfig>('get_widgets_config');
}

export async function saveWidgetsConfig(config: WidgetsConfig): Promise<WidgetsConfig> {
  if (!isTauriRuntime()) {
    writePreviewJson(PREVIEW_WIDGETS_KEY, config);
    return config;
  }
  return invoke<WidgetsConfig>('save_widgets_config', { config });
}

export async function toggleWidget(kind: 'taskbar' | 'floating', enabled: boolean): Promise<WidgetsConfig> {
  if (!isTauriRuntime()) {
    const current = readPreviewJson(PREVIEW_WIDGETS_KEY, DEFAULT_WIDGETS_CONFIG);
    const next: WidgetsConfig = {
      ...current,
      [kind]: { ...current[kind], enabled },
    };
    writePreviewJson(PREVIEW_WIDGETS_KEY, next);
    return next;
  }
  return invoke<WidgetsConfig>('toggle_widget', { kind, enabled });
}

export async function syncWidgetCurrency(
  code: 'USD' | 'CNY',
  exchangeRate: number,
  decimalPlaces: number
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('sync_widget_currency', { code, exchangeRate, decimalPlaces });
}

export async function resetFloatingWidgetPosition(): Promise<WidgetsConfig> {
  if (!isTauriRuntime()) {
    const current = readPreviewJson(PREVIEW_WIDGETS_KEY, DEFAULT_WIDGETS_CONFIG);
    const next: WidgetsConfig = {
      ...current,
      floating: { ...current.floating, x: null, y: null, clickThrough: false, locked: false },
    };
    writePreviewJson(PREVIEW_WIDGETS_KEY, next);
    return next;
  }
  return invoke<WidgetsConfig>('reset_floating_widget_position');
}
