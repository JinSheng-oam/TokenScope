// @vitest-environment happy-dom
import { invoke } from '@tauri-apps/api/core';
import { get } from 'svelte/store';
import { expect, it, vi } from 'vitest';
import {
  checkProjectUpdates, projectUpdateNotice, setAutoCheckProjectUpdates, startProjectUpdateChecks,
} from './projectUpdateState';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

it('checks once per day while visible and supports disabling automatic checks', async () => {
  vi.useFakeTimers();
  const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
  vi.mocked(invoke).mockResolvedValue({ latest_version: '0.1.7', update_available: true, can_install: true });
  const stop = startProjectUpdateChecks();
  try {
    await vi.advanceTimersByTimeAsync(8_000);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(get(projectUpdateNotice)).toContain('v0.1.7');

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
