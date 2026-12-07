// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';

const pendingPage = vi.hoisted(() => {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => { resolve = done; });
  return { promise, resolve };
});

vi.mock('./lib/SettingsPage.svelte', async () => {
  await pendingPage.promise;
  return import('./lib/LoadingStatus.svelte');
});
vi.mock('./lib/McpConfigPage.svelte', () => { throw new Error('页面资源不可用'); });

import App from './App.svelte';

describe('lazy page navigation', () => {
  it('shows the requested page while loading and allows recovery from a failed import', async () => {
    const { getByRole, getByText, queryByText } = render(App);
    await fireEvent.click(getByRole('button', { name: '系统设置' }));
    expect(getByText('正在打开页面…').closest('[role="status"]')).toBeTruthy();
    expect(getByRole('button', { name: '系统设置' }).getAttribute('aria-current')).toBe('page');

    await fireEvent.click(getByRole('button', { name: '使用总览' }));
    pendingPage.resolve();
    await waitFor(() => expect(queryByText('正在打开页面…')).toBeNull());
    expect(getByRole('button', { name: '使用总览' }).getAttribute('aria-current')).toBe('page');

    await fireEvent.click(getByRole('button', { name: 'MCP 配置' }));
    await waitFor(() => expect(getByRole('button', { name: '重试打开' })).toBeTruthy());
    expect(getByRole('alert').textContent).toContain('页面加载失败');
    await fireEvent.click(getByRole('button', { name: '重试打开' }));
    await waitFor(() => expect(getByRole('button', { name: '重试打开' })).toBeTruthy());
    await fireEvent.click(getByRole('button', { name: '使用总览' }));
    expect(queryByText(/页面加载失败/)).toBeNull();
  });
});
