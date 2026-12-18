// @vitest-environment happy-dom
import { invoke } from '@tauri-apps/api/core';
import { getVersion } from '@tauri-apps/api/app';
import { get } from 'svelte/store';
import { expect, it, vi } from 'vitest';
import {
  checkProjectUpdates, dismissProjectUpdate, pendingProjectUpdate, projectUpdateNotice, setAutoCheckProjectUpdates, startProjectUpdateChecks,
} from './projectUpdateState';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: vi.fn().mockResolvedValue('0.1.6') }));

it('checks once per day while visible and supports disabling automatic checks', async () => {
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
  vi.mocked(invoke).mockResolvedValue({ latest_version: '0.1.7', update_available: true, can_install: true });
  const stop = startProjectUpdateChecks();
  try {
    await vi.advanceTimersByTimeAsync(8_000);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(get(projectUpdateNotice)).toContain('v0.1.7');
    expect(get(pendingProjectUpdate)).toBe('0.1.7');
    expect(localStorage.getItem('tokenscope.projectUpdates.pendingVersion')).toBe('0.1.7');

    visibility.mockReturnValue('hidden');
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(24 * 60 * 60 * 1000);
    expect(invoke).toHaveBeenCalledTimes(1);

    visibility.mockReturnValue('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(8_000);
    expect(invoke).toHaveBeenCalledTimes(2);

    setAutoCheckProjectUpdates(false);
    expect(get(projectUpdateNotice)).toBe('');
    expect(get(pendingProjectUpdate)).toBe('0.1.7');
    await vi.advanceTimersByTimeAsync(24 * 60 * 60 * 1000);
    expect(invoke).toHaveBeenCalledTimes(2);
    await checkProjectUpdates();
    expect(invoke).toHaveBeenCalledTimes(3);
  } finally {
    stop();
    visibility.mockRestore();
    vi.useRealTimers();
  }
});

it('keeps an ignored version quiet but reports a newer version', async () => {
  vi.mocked(invoke).mockResolvedValue({ latest_version: '0.1.7', update_available: true, can_install: true });
  dismissProjectUpdate();
  expect(get(pendingProjectUpdate)).toBe('');
  await checkProjectUpdates();
  expect(get(pendingProjectUpdate)).toBe('');
  vi.mocked(invoke).mockResolvedValue({ latest_version: '0.1.8', update_available: true, can_install: false });
  await checkProjectUpdates();
  expect(get(pendingProjectUpdate)).toBe('0.1.8');
});

it('restores a pending version across restarts and clears it after upgrading', { timeout: 30_000 }, async () => {
  localStorage.setItem('tokenscope.projectUpdates.pendingVersion', '0.2.0');
  vi.resetModules();
  vi.mocked(getVersion).mockResolvedValue('0.1.9');
  const restarted = await import('./projectUpdateState');
  expect(get(restarted.pendingProjectUpdate)).toBe('0.2.0');
  const stop = restarted.startProjectUpdateChecks();
  await vi.waitFor(() => expect(getVersion).toHaveBeenCalled(), { timeout: 15_000 });
  expect(get(restarted.pendingProjectUpdate)).toBe('0.2.0');
  stop();

  vi.resetModules();
  vi.mocked(getVersion).mockResolvedValue('0.2.1');
  const upgraded = await import('./projectUpdateState');
  const stopAfterUpgrade = upgraded.startProjectUpdateChecks();
  await vi.waitFor(() => expect(get(upgraded.pendingProjectUpdate)).toBe(''), { timeout: 15_000 });
  expect(localStorage.getItem('tokenscope.projectUpdates.pendingVersion')).toBe('');
  stopAfterUpgrade();
});
