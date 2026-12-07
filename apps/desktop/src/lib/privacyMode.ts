import { writable } from 'svelte/store';

export const PRIVACY_MODE_STORAGE_KEY = 'tokenscope.privacyMode';

function readStoredPrivacyMode(): boolean {
  try {
    if (typeof localStorage === 'undefined') return false;
    const raw = localStorage.getItem(PRIVACY_MODE_STORAGE_KEY);
    return raw === '1' || raw === 'true';
  } catch {
    return false;
  }
}

function writeStoredPrivacyMode(enabled: boolean): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(PRIVACY_MODE_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // Keep in-memory state when storage is unavailable.
  }
}

export const privacyMode = writable<boolean>(readStoredPrivacyMode());

export function setPrivacyMode(enabled: boolean): void {
  writeStoredPrivacyMode(enabled);
  privacyMode.set(enabled);
}

export function togglePrivacyMode(): boolean {
  let next = false;
  privacyMode.update((current) => {
    next = !current;
    writeStoredPrivacyMode(next);
    return next;
  });
  return next;
}

export function refreshPrivacyModeFromStorage(): boolean {
  const stored = readStoredPrivacyMode();
  privacyMode.set(stored);
  return stored;
}

function stableHash4(seed: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < seed.length; i += 1) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  const code = (hash >>> 0) & 0xffff;
  return code.toString(16).toUpperCase().padStart(4, '0');
}

const PRESERVED_PROJECT_LABELS = new Set([
  '未关联项目',
  'no-project',
  '全部项目',
]);

export function maskProjectName(label: string, key?: string): string {
  const trimmedLabel = (label ?? '').trim();
  const trimmedKey = (key ?? '').trim();
  if (
    PRESERVED_PROJECT_LABELS.has(trimmedLabel) ||
    PRESERVED_PROJECT_LABELS.has(trimmedKey)
  ) {
    return trimmedLabel === 'no-project' || !trimmedLabel ? '未关联项目' : trimmedLabel;
  }
  const seed = trimmedKey || trimmedLabel;
  if (!seed) return '未关联项目';
  return `项目 #${stableHash4(`project:${seed}`)}`;
}

export function maskDeviceName(name: string, id?: string, isLocal?: boolean): string {
  if (isLocal) return '本机设备';
  const seed = (id ?? '').trim() || (name ?? '').trim();
  if (!seed) return '设备 #0000';
  return `设备 #${stableHash4(`device:${seed}`)}`;
}

export function maskSessionTitle(title: string | null | undefined, sessionId: string): string {
  const seed = (sessionId ?? '').trim() || (title ?? '').trim() || 'unknown';
  return `会话 #${stableHash4(`session:${seed}`)}`;
}

export function maskDeviceId(deviceId: string | null | undefined): string {
  const seed = (deviceId ?? '').trim();
  if (!seed) return '••••';
  return `••••${stableHash4(`device-id:${seed}`)}`;
}

export function maskSessionId(sessionId: string): string {
  const seed = (sessionId ?? '').trim();
  if (!seed) return '••••';
  return `••••${stableHash4(`session-id:${seed}`)}`;
}
