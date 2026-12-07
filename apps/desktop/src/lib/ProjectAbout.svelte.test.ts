// @vitest-environment happy-dom
import { fireEvent, render } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { expect, it, vi } from 'vitest';
import ProjectAbout from './ProjectAbout.svelte';
import { confirmDialog } from './dialogStore';

vi.mock('@tauri-apps/api/app', () => ({ getVersion: vi.fn().mockResolvedValue('0.1.6') }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
  Channel: class { onmessage = (_progress: unknown) => {}; },
}));
vi.mock('./dialogStore', () => ({ confirmDialog: vi.fn() }));

it('shows progress, keeps the result across navigation and retries failed installs', async () => {
  vi.mocked(confirmDialog).mockResolvedValueOnce(false).mockResolvedValue(true);
  let failInstall!: (reason: string) => void;
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'check_project_update') {
      return { latest_version: '0.1.7', update_available: true, can_install: true } as never;
    }
    if (command === 'install_project_update') {
      const { progress } = args as { progress: { onmessage: (message: unknown) => void } };
      progress.onmessage({ phase: 'downloading', received: 70, total: 100 });
      return new Promise<never>((_, reject) => { failInstall = reject; });
    }
    throw new Error(`Unexpected command ${command}`);
  });

  const about = render(ProjectAbout, { runtimeAvailable: true });
  await fireEvent.click(about.getByRole('button', { name: '检查更新' }));
  const install = await about.findByRole('button', { name: '下载安装' });
  await fireEvent.click(install);
  expect(invoke).not.toHaveBeenCalledWith('install_project_update', expect.anything());

  await fireEvent.click(install);
  await about.findByText('正在下载更新 · 70%');
  expect((about.getByRole('button', { name: '检查更新' }) as HTMLButtonElement).disabled).toBe(true);
  about.unmount();

  const reopened = render(ProjectAbout, { runtimeAvailable: true });
  await reopened.findByText('正在下载更新 · 70%');
  failInstall('下载失败');
  const retry = await reopened.findByRole('button', { name: '重试更新' });
  await fireEvent.click(retry);
  await reopened.findByText('正在下载更新 · 70%');
  failInstall('下载失败');
  await reopened.findByRole('button', { name: '重试更新' });
});

it('saves the automatic-check switch across page navigation', async () => {
  const about = render(ProjectAbout, { runtimeAvailable: true });
  const toggle = about.getByRole('switch', { name: '自动检测更新' });
  expect(toggle.getAttribute('aria-checked')).toBe('true');
  await fireEvent.click(toggle);
  expect(localStorage.getItem('tokenscope.projectUpdates.autoCheck')).toBe('false');
  about.unmount();
  const reopened = render(ProjectAbout, { runtimeAvailable: true });
  expect(reopened.getByRole('switch', { name: '自动检测更新' }).getAttribute('aria-checked')).toBe('false');
});

it('lets the user dismiss a version reminder without hiding the available update', async () => {
  vi.mocked(invoke).mockResolvedValue({ latest_version: '0.2.0', update_available: true, can_install: true });
  const about = render(ProjectAbout, { runtimeAvailable: true });
  await fireEvent.click(about.getByRole('button', { name: '检查更新' }));
  const dismiss = await about.findByRole('button', { name: '忽略此版本提醒' });
  await fireEvent.click(dismiss);
  expect(about.queryByRole('button', { name: '忽略此版本提醒' })).toBeNull();
  expect(about.getByRole('button', { name: '下载安装' })).toBeTruthy();
  expect(about.getByText('发现新版本 v0.2.0')).toBeTruthy();
});
