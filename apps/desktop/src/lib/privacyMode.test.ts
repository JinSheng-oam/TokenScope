// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest';
import {
  PRIVACY_MODE_STORAGE_KEY,
  maskDeviceId,
  maskDeviceName,
  maskProjectName,
  maskSessionId,
  maskSessionTitle,
  privacyMode,
  refreshPrivacyModeFromStorage,
  setPrivacyMode,
  togglePrivacyMode,
} from './privacyMode';

describe('privacyMode', () => {
  afterEach(() => {
    localStorage.clear();
    setPrivacyMode(false);
  });

  it('defaults to false and persists changes to localStorage', () => {
    expect(refreshPrivacyModeFromStorage()).toBe(false);
    let current = false;
    const unsub = privacyMode.subscribe((v) => { current = v; });

    expect(togglePrivacyMode()).toBe(true);
    expect(current).toBe(true);
    expect(localStorage.getItem(PRIVACY_MODE_STORAGE_KEY)).toBe('1');

    setPrivacyMode(false);
    expect(current).toBe(false);
    expect(localStorage.getItem(PRIVACY_MODE_STORAGE_KEY)).toBe('0');

    localStorage.setItem(PRIVACY_MODE_STORAGE_KEY, 'true');
    expect(refreshPrivacyModeFromStorage()).toBe(true);
    unsub();
  });

  it('produces stable deterministic project masks while preserving system placeholders', () => {
    const first = maskProjectName('TokenScope', 'prj_abc123');
    const second = maskProjectName('TokenScope (Renamed)', 'prj_abc123');
    const other = maskProjectName('OtherRepo', 'prj_xyz789');

    expect(first).toMatch(/^项目 #[0-9A-F]{4}$/);
    expect(second).toBe(first);
    expect(other).not.toBe(first);

    expect(maskProjectName('未关联项目', 'no-project')).toBe('未关联项目');
    expect(maskProjectName('no-project', 'no-project')).toBe('未关联项目');
    expect(maskProjectName('', '')).toBe('未关联项目');
  });

  it('masks local and remote device names consistently', () => {
    expect(maskDeviceName('My MacBook Pro', 'dev-1', true)).toBe('本机设备');
    const remoteA = maskDeviceName('Office PC', 'dev-remote-1', false);
    const remoteA2 = maskDeviceName('Office PC Renamed', 'dev-remote-1', false);
    const remoteB = maskDeviceName('Server Node', 'dev-remote-2', false);

    expect(remoteA).toMatch(/^设备 #[0-9A-F]{4}$/);
    expect(remoteA2).toBe(remoteA);
    expect(remoteB).not.toBe(remoteA);
    expect(maskDeviceId('dev-remote-1')).toMatch(/^••••[0-9A-F]{4}$/);
  });

  it('masks session titles stably by sessionId', () => {
    const a1 = maskSessionTitle('Fix secret auth bug', 'sess-123');
    const a2 = maskSessionTitle(null, 'sess-123');
    const b = maskSessionTitle('Fix secret auth bug', 'sess-456');

    expect(a1).toMatch(/^会话 #[0-9A-F]{4}$/);
    expect(a2).toBe(a1);
    expect(b).not.toBe(a1);
    expect(maskSessionId('sess-123')).toMatch(/^••••[0-9A-F]{4}$/);
  });
});
