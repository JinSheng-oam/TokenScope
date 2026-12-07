// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import DashboardTopbar from './DashboardTopbar.svelte';
import { maskDeviceName, setPrivacyMode } from './privacyMode';
import type { DashboardSnapshot } from './types';

describe('DashboardTopbar.svelte', () => {
  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
    setPrivacyMode(false);
  });

  const baseProps = {
    activeTabLabel: '使用总览',
    showControls: true,
    deviceScope: 'all' as const,
    deviceScopeLabel: '全部设备',
    selectableRemoteDevices: [],
    snapshot: {
      generated_at_ms: Date.now() - 120_000,
      local: { total_tokens: 1000 },
      remote: { total_tokens: 0 },
      remote_by_device: [],
    } as unknown as DashboardSnapshot,
    range: 'all' as const,
    customStart: '',
    customEnd: '',
    todayIso: '2026-11-24',
    refreshing: false,
    selectDeviceScope: vi.fn(),
    handleSelectRange: vi.fn(),
    applyCustomRange: vi.fn(),
    loadDashboard: vi.fn().mockResolvedValue(true),
  };

  it('shows transient done feedback after manual refresh and resets cleanly', async () => {
    vi.useFakeTimers();
    const loadDashboard = vi.fn().mockResolvedValue(true);

    const { getByRole } = render(DashboardTopbar, {
      props: {
        ...baseProps,
        loadDashboard,
      },
    });

    const btn = getByRole('button', { name: '刷新统计' });
    expect(btn.getAttribute('title')).toContain('上次更新：');
    expect(btn.textContent?.trim()).toBe('');

    await fireEvent.click(btn);
    expect(loadDashboard).toHaveBeenCalledTimes(1);

    await tick();
    expect(btn.classList.contains('is-done')).toBe(true);
    expect(btn.getAttribute('aria-label')).toBe('统计已更新');

    vi.advanceTimersByTime(1600);
    await tick();
    expect(btn.classList.contains('is-done')).toBe(false);
    expect(btn.getAttribute('aria-label')).toBe('刷新统计');
  });

  it('does not show success when the refresh fails or is superseded', async () => {
    const loadDashboard = vi.fn().mockResolvedValue(false);
    const { getByRole } = render(DashboardTopbar, { props: { ...baseProps, loadDashboard } });
    const btn = getByRole('button', { name: '刷新统计' });
    await fireEvent.click(btn);
    await tick();
    expect(btn.classList.contains('is-done')).toBe(false);
    expect(btn.getAttribute('aria-label')).toBe('刷新统计');
  });

  it('displays busy state and disables click while refreshing', async () => {
    const loadDashboard = vi.fn().mockResolvedValue(undefined);
    const { getByRole } = render(DashboardTopbar, {
      props: {
        ...baseProps,
        refreshing: true,
        loadDashboard,
      },
    });

    const btn = getByRole('button', { name: '正在刷新数据' }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect(btn.getAttribute('aria-busy')).toBe('true');
    expect(btn.classList.contains('is-refreshing')).toBe(true);

    await fireEvent.click(btn);
    expect(loadDashboard).not.toHaveBeenCalled();
  });

  it('marks range capsule as loading when rangeLoading is true', () => {
    const { getByRole } = render(DashboardTopbar, {
      props: {
        ...baseProps,
        range: '7d',
        rangeLoading: true,
      },
    });

    const capsule = getByRole('group', { name: '时间跨度' });
    expect(capsule.classList.contains('is-loading')).toBe(true);
  });

  it('shows an update status while a cached snapshot is refreshed', async () => {
    const { getByRole, queryByRole, getByText, rerender } = render(DashboardTopbar, {
      props: { ...baseProps, restoredSnapshot: true, refreshing: true },
    });

    expect(getByRole('status').textContent).toContain('正在更新统计');
    await rerender({ refreshing: false });
    expect(queryByRole('status')).toBeNull();
    expect(getByText(/上次更新/)).toBeTruthy();
  });

  it('toggles privacy mode and masks device dropdown labels', async () => {
    const { getByRole, getByText, queryByText } = render(DashboardTopbar, {
      props: {
        ...baseProps,
        snapshot: {
          ...baseProps.snapshot,
          identity: { device_id: 'local-secret', display_name: 'Alice-Laptop', time_zone: 'UTC' },
        } as unknown as DashboardSnapshot,
        selectableRemoteDevices: [{ device_id: 'remote-secret-1234', display_name: 'Bob-Workstation' }],
      },
    });

    const privacyBtn = getByRole('button', { name: '开启隐私脱敏模式' });
    expect(privacyBtn.getAttribute('aria-pressed')).toBe('false');

    await fireEvent.click(privacyBtn);
    expect(getByRole('button', { name: '关闭隐私脱敏模式' }).getAttribute('aria-pressed')).toBe('true');

    await fireEvent.click(getByRole('button', { name: /全部设备/ }));
    expect(queryByText(/Alice-Laptop/)).toBeNull();
    expect(queryByText(/Bob-Workstation/)).toBeNull();
    expect(getByText(`本机 · ${maskDeviceName('Alice-Laptop', 'local-secret', true)}`)).toBeTruthy();
    expect(getByText(maskDeviceName('Bob-Workstation', 'remote-secret-1234', false))).toBeTruthy();
  });
});
