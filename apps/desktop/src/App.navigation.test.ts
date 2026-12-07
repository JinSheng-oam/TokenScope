// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor, within } from '@testing-library/svelte';

const pendingPage = vi.hoisted(() => {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => { resolve = done; });
  return { promise, resolve };
});
const pendingQuota = vi.hoisted(() => {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => { resolve = done; });
  return { promise, resolve };
});

vi.mock('./lib/SettingsPage.svelte', async () => {
  await pendingPage.promise;
  return import('./lib/LoadingStatus.svelte');
});
vi.mock('./lib/QuotaPage.svelte', async () => {
  await pendingQuota.promise;
  return import('./lib/LoadingStatus.svelte');
});
vi.mock('./lib/McpConfigPage.svelte', () => { throw new Error('页面资源不可用'); });

import App from './App.svelte';

describe('lazy page navigation', () => {
  afterEach(() => {
    localStorage.clear();
  });

  it('shows the requested page while loading and allows recovery from a failed import', async () => {
    const { container, getByRole, queryByRole, queryByText } = render(App);
    await fireEvent.click(getByRole('button', { name: '系统设置' }));
    expect(getByRole('status', { name: '正在加载系统设置' }).getAttribute('data-loading-tab')).toBe('settings');
    expect(container.querySelector('[data-loading-tab="settings"] .loading-skeleton-panel')).toBeTruthy();
    expect(container.querySelector('[data-loading-tab="settings"] .loading-spinner-ring')).toBeNull();
    expect(getByRole('button', { name: '系统设置' }).getAttribute('aria-current')).toBe('page');

    await fireEvent.click(getByRole('button', { name: '额度活动' }));
    expect(getByRole('status', { name: '正在加载额度活动' }).getAttribute('data-loading-tab')).toBe('quota');
    expect(container.querySelector('[data-loading-tab="quota"] .loading-quota-grid')).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '使用总览' }));
    pendingPage.resolve();
    pendingQuota.resolve();
    await waitFor(() => expect(queryByRole('status', { name: '正在加载额度活动' })).toBeNull());
    expect(getByRole('button', { name: '使用总览' }).getAttribute('aria-current')).toBe('page');

    await fireEvent.click(getByRole('button', { name: 'MCP 配置' }));
    await waitFor(() => expect(getByRole('button', { name: '重试打开' })).toBeTruthy());
    expect(getByRole('alert').textContent).toContain('页面加载失败');
    await fireEvent.click(getByRole('button', { name: '重试打开' }));
    await waitFor(() => expect(getByRole('button', { name: '重试打开' })).toBeTruthy());
    await fireEvent.click(getByRole('button', { name: '使用总览' }));
    expect(queryByText(/页面加载失败/)).toBeNull();
  });

  it('renders grouped sidebar navigation and hides Agent toolbox when disabled', async () => {
    const view = render(App);
    const nav = view.getByRole('navigation', { name: '主导航' });
    expect(within(nav).getByRole('group', { name: '用量与配额监控' })).toBeTruthy();
    expect(within(nav).getByRole('group', { name: 'Agent 配置工具箱' })).toBeTruthy();
    expect(within(nav).getByRole('button', { name: '模型定价' })).toBeTruthy();
    expect(within(nav).getByRole('button', { name: '系统设置' })).toBeTruthy();
    view.unmount();

    localStorage.setItem('tokenscope.showAgentToolbox', 'false');
    const hiddenView = render(App);
    const hiddenNav = hiddenView.getByRole('navigation', { name: '主导航' });
    expect(within(hiddenNav).getByRole('group', { name: '用量与配额监控' })).toBeTruthy();
    expect(within(hiddenNav).queryByRole('group', { name: 'Agent 配置工具箱' })).toBeNull();
    expect(within(hiddenNav).queryByRole('button', { name: '技能库' })).toBeNull();
    expect(within(hiddenNav).getByRole('button', { name: '系统设置' })).toBeTruthy();
  });
});
