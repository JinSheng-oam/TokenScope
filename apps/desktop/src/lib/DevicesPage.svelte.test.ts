// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import DevicesPage from './DevicesPage.svelte';
import type { DashboardSnapshot, RemoteDevice, RemoteUsageBreakdown } from './types';

describe('remote device breakdown', () => {
  it('keeps the full model identity and exact token value available for long names', async () => {
    const model = 'magpie-responses/command/deepseek/deepseek-v4.1-flash';
    const remote = {
      device_id: 'remote-1', display_name: '远端设备', os_name: 'windows', app_version: '0.1.8',
      time_zone: 'Asia/Shanghai', created_at_ms: 0, last_seen_ms: null, revoked_at_ms: null,
    } satisfies RemoteDevice;
    const snapshot = {
      identity: { device_id: 'local-1', display_name: '本机', time_zone: 'Asia/Shanghai' },
      remote: { total_tokens: 11_188_906 }, remote_by_device: [], time_zone: 'Asia/Shanghai', schema_version: 1,
    } as unknown as DashboardSnapshot;
    const modelRow = { label: model, total_tokens: 11_188_906 } as RemoteUsageBreakdown;
    const toolRow = { label: 'DeepSeek Harness', total_tokens: 11_188_906 } as RemoteUsageBreakdown;
    const noop = vi.fn(async () => {});
    const view = render(DevicesPage, { props: {
      snapshot, local: undefined, remoteDevices: [remote], selectableRemoteDevices: [remote],
      remoteSelectedDevice: 'all', remoteToolRows: [toolRow], remoteModelRows: [modelRow],
      hubUrl: '', pairingCode: '', hubDisplayName: '', hubBusy: false, hubError: '', hubSuccess: '', hubPaired: false,
      onPairWithHub: noop, onRefreshHubDevices: noop, onRenameHubDevice: noop, onRotateHubCredential: noop, onDisconnectHub: noop,
    } });

    const panel = view.getByRole('heading', { name: '远端设备用量' }).closest('section')!;
    const label = within(panel).getByTitle('供应商：magpie-responses/command/deepseek');
    expect(label.textContent?.trim()).toBe('deepseek-v4.1-flash');
    expect(label.getAttribute('aria-label')).toContain('magpie-responses/command/deepseek');
    const value = label.closest('.rank-row')?.querySelector<HTMLElement>('.rank-value');
    expect(value?.textContent).toBe('11,188,906');
    expect(value?.title).toBe('11,188,906 Token');

    await view.rerender({ remoteModelRows: [{ ...modelRow, label: 'gpt-5.5', total_tokens: 1_234 }] });
    const shortLabel = within(panel).getByTitle('gpt-5.5');
    expect(shortLabel.textContent?.trim()).toBe('gpt-5.5');
    expect(shortLabel.closest('.rank-row')?.querySelector('.rank-value')?.textContent).toBe('1,234');
  });

  it('shows migration button on WebDAV endpoint edit and submits selected mode in modal', async () => {
    const snapshot = {
      identity: { device_id: 'local-1', display_name: '本机', time_zone: 'Asia/Shanghai' },
      remote: { total_tokens: 0 }, remote_by_device: [], time_zone: 'Asia/Shanghai', schema_version: 1,
    } as unknown as DashboardSnapshot;
    const noop = vi.fn(async () => {});
    const onConfirmWebDavMigration = vi.fn(async () => {});
    const view = render(DevicesPage, { props: {
      snapshot, local: undefined, remoteDevices: [], selectableRemoteDevices: [],
      remoteSelectedDevice: 'all', remoteToolRows: [], remoteModelRows: [],
      hubUrl: '', pairingCode: '', hubDisplayName: '', hubBusy: false, hubError: '', hubSuccess: '', hubPaired: false,
      onPairWithHub: noop, onRefreshHubDevices: noop, onRenameHubDevice: noop, onRotateHubCredential: noop, onDisconnectHub: noop,
      webdavEnabled: true,
      webdavUrl: 'https://new.example.com/dav/TokenScope/',
      webdavUsername: 'alice',
      webdavPassword: 'pw',
      webdavSavedUrl: 'https://old.example.com/dav/TokenScope/',
      webdavSavedUsername: 'alice',
      webdavError: 'WebDAV 同步失败：WebDAV 设备清单无效或已回退',
      webdavMigrationPrompt: {
        kind: 'switch_server',
        url: 'https://new.example.com/dav/TokenScope/',
        username: 'alice',
        localRecords: 42,
        untrackedLocalRecords: 40,
        remoteCursors: 1,
      },
      onConfirmWebDavMigration,
    } });

    expect(view.getByRole('button', { name: /更换并迁移/ })).toBeTruthy();
    expect(view.getByRole('button', { name: /重置拉取游标并同步/ })).toBeTruthy();

    const modal = view.getByRole('dialog');
    await fireEvent.click(within(modal).getByRole('radio', { name: /重新上传本机全部历史数据到新服务器/ }));
    await fireEvent.click(within(modal).getByRole('button', { name: /确认执行/ }));
    expect(onConfirmWebDavMigration).toHaveBeenCalledWith('republish_local', false);
  });
});
