import { describe, expect, it, vi } from 'vitest';
import { createWebDavController, type WebDavControllerState } from './webdavController';
import type { RemoteDevice } from './types';

function mockDevice(id: string): RemoteDevice {
  return {
    device_id: id,
    display_name: id,
    os_name: 'windows',
    app_version: '0.1.0',
    time_zone: 'Asia/Shanghai',
    created_at_ms: 1000,
    last_seen_ms: 2000,
    revoked_at_ms: null,
  };
}

function getState(controller: ReturnType<typeof createWebDavController>): WebDavControllerState {
  let result = undefined as WebDavControllerState | undefined;
  controller.state.subscribe((value) => {
    result = value;
  })();
  return result!;
}

describe('webdav controller', () => {
  it('tests connection, saves config and wipes password from memory', async () => {
    const api = {
      testWebDavConnection: vi.fn().mockResolvedValue(true),
      saveWebDavConfig: vi.fn().mockResolvedValue(true),
      getWebDavConfig: vi.fn().mockResolvedValue({
        enabled: true,
        url: 'https://dav.jianguoyun.com/dav/TokenScope/',
        username: 'user@example.com',
      }),
      disconnectWebDav: vi.fn().mockResolvedValue(true),
      listWebDavDevices: vi.fn().mockResolvedValue({
        protocol_version: 1,
        devices: [mockDevice('node-mac')],
      }),
      syncWebDavNow: vi.fn().mockResolvedValue({
        uploaded_records: 10,
        uploaded_batches: 1,
        pulled_records: 5,
        pulled_batches: 1,
        remaining_due: 0,
      }),
    };

    const controller = createWebDavController(() => true, {
      api,
      confirm: () => true,
    });

    controller.setUrl('https://dav.jianguoyun.com/dav/TokenScope/');
    controller.setUsername('user@example.com');
    controller.setPassword('app_password_xyz');

    const testOk = await controller.testConnection();
    expect(testOk).toBe(true);
    expect(api.testWebDavConnection).toHaveBeenCalledWith(
      'https://dav.jianguoyun.com/dav/TokenScope/',
      'user@example.com',
      'app_password_xyz',
    );

    await controller.saveConfig();

    expect(api.saveWebDavConfig).toHaveBeenCalledWith(
      'https://dav.jianguoyun.com/dav/TokenScope/',
      'user@example.com',
      'app_password_xyz',
    );
    expect(api.syncWebDavNow).toHaveBeenCalled();
    expect(api.listWebDavDevices).toHaveBeenCalled();

    const current = getState(controller);
    expect(current.enabled).toBe(true);
    // Password must be purged from in-memory state
    expect(current.password).toBe('');
    expect(current.devices.length).toBe(1);
    expect(current.devices[0].device_id).toBe('node-mac');
  });

  it('disconnect clears state after confirmation', async () => {
    const api = {
      testWebDavConnection: vi.fn(),
      saveWebDavConfig: vi.fn(),
      getWebDavConfig: vi.fn(),
      disconnectWebDav: vi.fn().mockResolvedValue(true),
      listWebDavDevices: vi.fn(),
      syncWebDavNow: vi.fn(),
    };

    const controller = createWebDavController(() => true, {
      api,
      confirm: () => true,
    });

    controller.state.update((s) => ({
      ...s,
      enabled: true,
      url: 'https://dav.example.com',
      devices: [mockDevice('dev-1')],
    }));

    await controller.disconnect();
    expect(api.disconnectWebDav).toHaveBeenCalled();
    const current = getState(controller);
    expect(current.enabled).toBe(false);
    expect(current.url).toBe('');
    expect(current.devices).toEqual([]);
  });

  it('opens switch_server migration prompt when endpoint changes and executes copy_from_old', async () => {
    const refreshDashboard = vi.fn(async () => {});
    const api = {
      testWebDavConnection: vi.fn().mockResolvedValue(true),
      saveWebDavConfig: vi.fn().mockResolvedValue(true),
      getWebDavConfig: vi.fn().mockResolvedValue({
        enabled: true,
        url: 'https://old.example.com/dav/TokenScope/',
        username: 'old@example.com',
      }),
      disconnectWebDav: vi.fn(),
      listWebDavDevices: vi.fn().mockResolvedValue({ protocol_version: 1, devices: [mockDevice('node-mac')] }),
      syncWebDavNow: vi.fn(),
      getWebDavLocalSyncStats: vi.fn().mockResolvedValue({
        local_records: 120,
        outbox_pending: 5,
        remote_cursors: 2,
      }),
      migrateWebDavServer: vi.fn().mockResolvedValue({
        url: 'https://new.example.com/dav/TokenScope/',
        username: 'new@example.com',
        migration: {
          copied_devices: 2,
          copied_batches: 4,
          copied_records: 80,
          copied_instructions: true,
          skipped_devices: 0,
        },
        sync_report: {
          uploaded_records: 5,
          uploaded_batches: 1,
          pulled_records: 0,
          pulled_batches: 0,
          remaining_due: 0,
        },
        requeued_records: 0,
        reset_cursors: 0,
      }),
      resetWebDavCursorsAndSync: vi.fn(),
    };

    const controller = createWebDavController(() => true, {
      api,
      confirm: () => true,
      refreshDashboard,
    });

    await controller.loadConfig();
    controller.setUrl('https://new.example.com/dav/TokenScope/');
    controller.setUsername('new@example.com');
    controller.setPassword('new_pass_123');

    await controller.saveConfig();
    expect(api.saveWebDavConfig).not.toHaveBeenCalled();
    expect(getState(controller).migrationPrompt).toEqual({
      kind: 'switch_server',
      url: 'https://new.example.com/dav/TokenScope/',
      username: 'new@example.com',
      localRecords: 120,
      untrackedLocalRecords: 115,
      remoteCursors: 2,
    });

    await controller.executeMigration('copy_from_old', false);
    expect(api.migrateWebDavServer).toHaveBeenCalledWith(
      'https://new.example.com/dav/TokenScope/',
      'new@example.com',
      'new_pass_123',
      'copy_from_old',
      false,
    );
    const updated = getState(controller);
    expect(updated.migrationPrompt).toBeNull();
    expect(updated.savedUrl).toBe('https://new.example.com/dav/TokenScope/');
    expect(updated.savedUsername).toBe('new@example.com');
    expect(updated.password).toBe('');
    expect(updated.success).toContain('复制 2 台设备');
    expect(refreshDashboard).toHaveBeenCalledTimes(1);
  });

  it('prompts enable_with_history when archived local records are not in outbox and supports republish/cursor reset', async () => {
    const api = {
      testWebDavConnection: vi.fn(),
      saveWebDavConfig: vi.fn(),
      getWebDavConfig: vi.fn(),
      disconnectWebDav: vi.fn(),
      listWebDavDevices: vi.fn().mockResolvedValue({ protocol_version: 1, devices: [] }),
      syncWebDavNow: vi.fn(),
      getWebDavLocalSyncStats: vi.fn().mockResolvedValue({
        local_records: 50,
        outbox_pending: 2,
        remote_cursors: 1,
      }),
      migrateWebDavServer: vi.fn().mockResolvedValue({
        url: 'https://dav.example.com/dav/TokenScope/',
        username: 'alice',
        migration: {
          copied_devices: 0,
          copied_batches: 0,
          copied_records: 0,
          copied_instructions: false,
          skipped_devices: 0,
        },
        sync_report: {
          uploaded_records: 50,
          uploaded_batches: 1,
          pulled_records: 3,
          pulled_batches: 1,
          remaining_due: 0,
        },
        requeued_records: 50,
        reset_cursors: 1,
      }),
      resetWebDavCursorsAndSync: vi.fn().mockResolvedValue({
        uploaded_records: 0,
        uploaded_batches: 0,
        pulled_records: 12,
        pulled_batches: 1,
        remaining_due: 0,
      }),
    };

    const controller = createWebDavController(() => true, {
      api,
      confirm: () => true,
      confirmRepublish: () => true,
    });

    controller.setUrl('https://dav.example.com/dav/TokenScope/');
    controller.setUsername('alice');
    controller.setPassword('secret');

    await controller.saveConfig();
    expect(getState(controller).migrationPrompt?.kind).toBe('enable_with_history');

    await controller.executeMigration('republish_local', true);
    expect(api.migrateWebDavServer).toHaveBeenCalledWith(
      'https://dav.example.com/dav/TokenScope/',
      'alice',
      'secret',
      'republish_local',
      true,
    );

    await controller.republishCurrentHistory();
    expect(api.migrateWebDavServer).toHaveBeenLastCalledWith(
      'https://dav.example.com/dav/TokenScope/',
      'alice',
      '',
      'republish_local',
      true,
    );

    await controller.resetCursorsAndSync();
    expect(api.resetWebDavCursorsAndSync).toHaveBeenCalledTimes(1);
    expect(getState(controller).success).toContain('拉取 12 条远端记录');
  });
});
