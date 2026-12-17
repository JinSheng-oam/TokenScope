import { get, writable } from 'svelte/store';
import {
  disconnectWebDav,
  getWebDavConfig,
  getWebDavLocalSyncStats,
  listWebDavDevices,
  migrateWebDavServer,
  resetWebDavCursorsAndSync,
  saveWebDavConfig,
  syncWebDavNow,
  testWebDavConnection,
  type WebDavLocalSyncStats,
  type WebDavMigrationMode,
  type WebDavMigrationResult,
  type WebDavPublicConfig,
  type WebDavSyncReport,
} from './api';
import { confirmDialog } from './dialogStore';
import type { RemoteDevice } from './types';

export type WebDavApi = {
  testWebDavConnection: typeof testWebDavConnection;
  saveWebDavConfig: typeof saveWebDavConfig;
  getWebDavConfig: typeof getWebDavConfig;
  disconnectWebDav: typeof disconnectWebDav;
  listWebDavDevices: typeof listWebDavDevices;
  syncWebDavNow: typeof syncWebDavNow;
  getWebDavLocalSyncStats?: typeof getWebDavLocalSyncStats;
  migrateWebDavServer?: typeof migrateWebDavServer;
  resetWebDavCursorsAndSync?: typeof resetWebDavCursorsAndSync;
};

export type WebDavRuntime = {
  api: WebDavApi;
  confirm: (message: string) => Promise<boolean> | boolean;
  confirmRepublish?: (message: string) => Promise<boolean> | boolean;
  refreshDashboard?: () => Promise<void>;
};

export type WebDavMigrationPrompt = {
  kind: 'switch_server' | 'enable_with_history';
  url: string;
  username: string;
  localRecords: number;
  untrackedLocalRecords: number;
  remoteCursors: number;
};

export type WebDavControllerState = {
  url: string;
  username: string;
  password: string;
  savedUrl: string;
  savedUsername: string;
  enabled: boolean;
  devices: RemoteDevice[];
  busy: boolean;
  testing: boolean;
  syncing: boolean;
  migrating: boolean;
  error: string;
  success: string;
  lastSyncReport: WebDavSyncReport | null;
  lastSyncAt: number | null;
  migrationPrompt: WebDavMigrationPrompt | null;
};

const INITIAL_STATE: WebDavControllerState = {
  url: '',
  username: '',
  password: '',
  savedUrl: '',
  savedUsername: '',
  enabled: false,
  devices: [],
  busy: false,
  testing: false,
  syncing: false,
  migrating: false,
  error: '',
  success: '',
  lastSyncReport: null,
  lastSyncAt: null,
  migrationPrompt: null,
};

function normalizeEndpointUrl(url: string): string {
  return url.trim().replace(/\/+$/, '');
}

export function isWebDavEndpointChanged(state: Pick<WebDavControllerState, 'enabled' | 'url' | 'username' | 'savedUrl' | 'savedUsername'>): boolean {
  if (!state.enabled) return false;
  return (
    normalizeEndpointUrl(state.url) !== normalizeEndpointUrl(state.savedUrl) ||
    state.username.trim() !== state.savedUsername.trim()
  );
}

export function createWebDavController(
  isRuntimeAvailable: () => boolean,
  runtimeOverrides: Partial<WebDavRuntime> = {},
) {
  const runtime: WebDavRuntime = {
    api: {
      testWebDavConnection,
      saveWebDavConfig,
      getWebDavConfig,
      disconnectWebDav,
      listWebDavDevices,
      syncWebDavNow,
      getWebDavLocalSyncStats,
      migrateWebDavServer,
      resetWebDavCursorsAndSync,
    },
    confirm: (message) => confirmDialog({ title: '断开 WebDAV 同步', message, tone: 'danger', confirmText: '断开同步' }),
    confirmRepublish: (message) => confirmDialog({ title: '重新上传本机历史数据', message, confirmText: '开始上传' }),
    ...runtimeOverrides,
  };
  const state = writable<WebDavControllerState>({ ...INITIAL_STATE });

  function update(patch: Partial<WebDavControllerState>) {
    state.update((current) => ({ ...current, ...patch }));
  }

  async function readLocalSyncStatsSafe(): Promise<WebDavLocalSyncStats | null> {
    if (!runtime.api.getWebDavLocalSyncStats) return null;
    try {
      return await runtime.api.getWebDavLocalSyncStats();
    } catch {
      return null;
    }
  }

  async function loadConfig() {
    if (!isRuntimeAvailable()) return;
    try {
      const config: WebDavPublicConfig | null = await runtime.api.getWebDavConfig();
      if (config && config.enabled) {
        update({
          url: config.url,
          username: config.username,
          savedUrl: config.url,
          savedUsername: config.username,
          enabled: true,
          error: '',
        });
        await refreshDevices();
      } else {
        update({ enabled: false, savedUrl: '', savedUsername: '' });
      }
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    }
  }

  async function testConnection(): Promise<boolean> {
    const current = get(state);
    if (current.busy || !isRuntimeAvailable()) return false;
    const url = current.url.trim();
    const username = current.username.trim();
    const password = current.password;

    if (!url) {
      update({ error: '请输入 WebDAV 服务器地址' });
      return false;
    }
    if (!username) {
      update({ error: '请输入 WebDAV 账号或邮箱' });
      return false;
    }
    if (!password) {
      update({ error: '请输入 WebDAV 应用密码或访问令牌' });
      return false;
    }

    update({ busy: true, testing: true, error: '', success: '' });
    try {
      await runtime.api.testWebDavConnection(url, username, password);
      update({ success: 'WebDAV 服务器连接成功，验证通过！' });
      return true;
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
      return false;
    } finally {
      update({ busy: false, testing: false });
    }
  }

  async function saveConfig() {
    const current = get(state);
    if (current.busy || !isRuntimeAvailable()) return;
    const url = current.url.trim();
    const username = current.username.trim();
    const password = current.password;

    if (!url || !username || !password) {
      update({ error: '请完整填写 WebDAV 服务器地址、账号及密码' });
      return;
    }

    if (isWebDavEndpointChanged(current) && runtime.api.migrateWebDavServer) {
      update({ busy: true, error: '', success: '' });
      const stats = await readLocalSyncStatsSafe();
      const localRecords = stats?.local_records ?? 0;
      const outboxPending = stats?.outbox_pending ?? 0;
      update({
        busy: false,
        migrationPrompt: {
          kind: 'switch_server',
          url,
          username,
          localRecords,
          untrackedLocalRecords: Math.max(0, localRecords - outboxPending),
          remoteCursors: stats?.remote_cursors ?? 0,
        },
      });
      return;
    }

    if (!current.enabled && runtime.api.migrateWebDavServer) {
      const stats = await readLocalSyncStatsSafe();
      if (stats && stats.local_records > stats.outbox_pending) {
        update({
          error: '',
          success: '',
          migrationPrompt: {
            kind: 'enable_with_history',
            url,
            username,
            localRecords: stats.local_records,
            untrackedLocalRecords: stats.local_records - stats.outbox_pending,
            remoteCursors: stats.remote_cursors,
          },
        });
        return;
      }
    }

    update({ busy: true, error: '', success: '' });
    try {
      await runtime.api.saveWebDavConfig(url, username, password);
      update({
        enabled: true,
        savedUrl: url,
        savedUsername: username,
        password: '', // Never retain password in UI state once saved to Keyring
        success: 'WebDAV 同步配置已安全加密保存至系统凭据库，并已启用！',
      });
      await syncNow();
      await refreshDevices();
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ busy: false });
    }
  }

  function formatMigrationSuccess(mode: WebDavMigrationMode, res: WebDavMigrationResult): string {
    const remainingMsg = res.sync_report.remaining_due > 0 ? `，待上报余量 ${res.sync_report.remaining_due} 条` : '';
    if (mode === 'copy_from_old') {
      const instrText = res.migration.copied_instructions ? '及统一指令' : '';
      return `WebDAV 服务器迁移完成：已复制 ${res.migration.copied_devices} 台设备（${res.migration.copied_batches} 批次 / ${res.migration.copied_records} 条记录）${instrText}，并同步新服务器（本机上报 ${res.sync_report.uploaded_records} 条，拉取 ${res.sync_report.pulled_records} 条）${remainingMsg}。`;
    }
    if (mode === 'republish_local') {
      return `本机历史数据上传完成：已重入队 ${res.requeued_records} 条记录，上传 ${res.sync_report.uploaded_records} 条（${res.sync_report.uploaded_batches} 批次），拉取 ${res.sync_report.pulled_records} 条远端记录${remainingMsg}。`;
    }
    return `已切换至新 WebDAV 服务器：上报 ${res.sync_report.uploaded_records} 条记录，拉取 ${res.sync_report.pulled_records} 条远端记录${remainingMsg}。`;
  }

  async function executeMigration(mode: WebDavMigrationMode, resetCursors = false, useSavedEndpoint = false) {
    const current = get(state);
    if (current.busy || current.syncing || !isRuntimeAvailable() || !runtime.api.migrateWebDavServer) return;

    const url = (useSavedEndpoint ? current.savedUrl || current.url : current.url).trim();
    const username = (useSavedEndpoint ? current.savedUsername || current.username : current.username).trim();
    const password = useSavedEndpoint ? '' : current.password;
    const sameEndpoint =
      current.enabled &&
      normalizeEndpointUrl(url) === normalizeEndpointUrl(current.savedUrl) &&
      username === current.savedUsername.trim();

    if (!url || !username) {
      update({ error: '请完整填写目标 WebDAV 服务器地址与账号' });
      return;
    }
    if (!password && !(sameEndpoint && mode === 'republish_local')) {
      update({ error: '请输入目标 WebDAV 服务器的密码' });
      return;
    }

    update({ busy: true, migrating: true, error: '', success: '' });
    try {
      const res = await runtime.api.migrateWebDavServer(url, username, password, mode, resetCursors);
      update({
        enabled: true,
        url: res.url,
        username: res.username,
        savedUrl: res.url,
        savedUsername: res.username,
        password: '',
        migrationPrompt: null,
        lastSyncReport: res.sync_report,
        lastSyncAt: Date.now(),
        success: formatMigrationSuccess(mode, res),
      });
      if (runtime.refreshDashboard) {
        await runtime.refreshDashboard();
      }
      await refreshDevices();
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ busy: false, migrating: false });
    }
  }

  async function republishCurrentHistory() {
    const current = get(state);
    if (current.busy || current.syncing || !current.enabled || !isRuntimeAvailable()) return;
    const confirmFn =
      runtime.confirmRepublish ??
      ((message: string) =>
        confirmDialog({ title: '重新上传本机历史数据', message, confirmText: '开始上传' }));
    if (
      !(await confirmFn(
        '确定要将本机数据库中的全部历史用量重新加入同步队列并上传到当前 WebDAV 服务器吗？\n同时会重置本机记录的远端拉取游标（保留本地已有远端缓存），以对齐各设备数据。',
      ))
    ) {
      return;
    }
    await executeMigration('republish_local', true, true);
  }

  async function resetCursorsAndSync() {
    const current = get(state);
    if (current.busy || current.syncing || !isRuntimeAvailable() || !runtime.api.resetWebDavCursorsAndSync) return;
    update({ syncing: true, busy: true, error: '', success: '' });
    try {
      const report = await runtime.api.resetWebDavCursorsAndSync();
      const remainingMsg = report.remaining_due > 0 ? `，待上报余量 ${report.remaining_due} 条` : '';
      update({
        lastSyncReport: report,
        lastSyncAt: Date.now(),
        success: `已重置拉取游标并完成同步：上报 ${report.uploaded_records} 条，拉取 ${report.pulled_records} 条远端记录${remainingMsg}。`,
      });
      if (runtime.refreshDashboard) {
        await runtime.refreshDashboard();
      }
      await refreshDevices();
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ syncing: false, busy: false });
    }
  }

  function dismissMigrationPrompt() {
    update({ migrationPrompt: null, error: '' });
  }

  async function syncNow() {
    const current = get(state);
    if (current.syncing || !isRuntimeAvailable()) return;
    update({ syncing: true, error: '' });
    try {
      const report = await runtime.api.syncWebDavNow();
      const remainingMsg = report.remaining_due > 0 ? `，待上报余量 ${report.remaining_due} 条` : '';
      update({
        lastSyncReport: report,
        lastSyncAt: Date.now(),
        success: `同步完成：上报 ${report.uploaded_records} 条记录（${report.uploaded_batches} 批次），拉取 ${report.pulled_records} 条远端记录${remainingMsg}。`,
      });
      if (runtime.refreshDashboard) {
        await runtime.refreshDashboard();
      }
      await refreshDevices();
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ syncing: false });
    }
  }

  async function refreshDevices() {
    if (!isRuntimeAvailable()) return;
    try {
      const result = await runtime.api.listWebDavDevices();
      update({ devices: result.devices });
    } catch (error) {
      // Non-blocking device refresh failure
      const msg = error instanceof Error ? error.message : String(error);
      if (msg.includes('尚未配置')) {
        update({ devices: [], enabled: false, savedUrl: '', savedUsername: '' });
      }
    }
  }

  async function disconnect() {
    const current = get(state);
    if (current.busy || !isRuntimeAvailable()) return;
    if (
      !(await runtime.confirm(
        '确定要断开 WebDAV 同步吗？\n断开后将清除本机保存的密码与同步配置，但不会删除本地或 WebDAV 云盘已有数据。',
      ))
    ) {
      return;
    }
    update({ busy: true, error: '', success: '' });
    try {
      await runtime.api.disconnectWebDav();
      update({
        ...INITIAL_STATE,
        success: '已断开 WebDAV 同步并清除系统凭据。',
      });
    } catch (error) {
      update({ error: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ busy: false });
    }
  }

  return {
    state,
    loadConfig,
    testConnection,
    saveConfig,
    executeMigration,
    republishCurrentHistory,
    resetCursorsAndSync,
    dismissMigrationPrompt,
    syncNow,
    refreshDevices,
    disconnect,
    setUrl: (url: string) => update({ url }),
    setUsername: (username: string) => update({ username }),
    setPassword: (password: string) => update({ password }),
  };
}
