import { invoke } from '@tauri-apps/api/core';
import { getVersion } from '@tauri-apps/api/app';
import { get, writable } from 'svelte/store';

type ProjectUpdate = { latest_version: string; update_available: boolean; can_install: boolean };

export type InstallProgress =
  | { phase: 'downloading'; received: number; total: number | null }
  | { phase: 'installing' };

const preferenceKey = 'tokenscope.projectUpdates.autoCheck';
const lastAttemptKey = 'tokenscope.projectUpdates.lastAttempt';
const lastNotifiedKey = 'tokenscope.projectUpdates.lastNotifiedVersion';
const pendingVersionKey = 'tokenscope.projectUpdates.pendingVersion';
const dismissedVersionKey = 'tokenscope.projectUpdates.dismissedVersion';
const checkInterval = 24 * 60 * 60 * 1000;

function read(key: string) {
  try { return localStorage.getItem(key); } catch { return null; }
}

function write(key: string, value: string) {
  try { localStorage.setItem(key, value); } catch { /* Keep the setting in memory. */ }
}

const autoCheck = writable(read(preferenceKey) !== 'false');
const check = writable<{ pending: boolean; result?: ProjectUpdate | null; error?: string }>({ pending: false });
const updateNotice = writable('');
const pendingVersion = writable(read(pendingVersionKey) || '');
let lastAttempt = Number(read(lastAttemptKey)) || 0;
let lastNotified = read(lastNotifiedKey);

export const autoCheckProjectUpdates = { subscribe: autoCheck.subscribe };
export const projectUpdateCheck = { subscribe: check.subscribe };
export const projectUpdateNotice = { subscribe: updateNotice.subscribe };
export const pendingProjectUpdate = { subscribe: pendingVersion.subscribe };
export const projectUpdateInstallation = writable<{ progress?: InstallProgress; error?: string }>({});

function setPendingVersion(version: string) {
  pendingVersion.set(version);
  write(pendingVersionKey, version);
}

export function dismissProjectUpdate() {
  const version = get(pendingVersion);
  if (version) write(dismissedVersionKey, version);
  setPendingVersion('');
  updateNotice.set('');
}

function isAtLeastVersion(current: string, target: string): boolean {
  const parse = (value: string) => /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(value);
  const a = parse(current);
  const b = parse(target);
  if (!a || !b) return false;
  for (let i = 1; i <= 3; i++) {
    const left = BigInt(a[i]);
    const right = BigInt(b[i]);
    if (left !== right) return left > right;
  }
  if (!a[4]) return true;
  if (!b[4]) return false;
  const left = a[4].split('.');
  const right = b[4].split('.');
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    if (left[i] === undefined) return false;
    if (right[i] === undefined) return true;
    if (left[i] === right[i]) continue;
    const leftNumeric = /^\d+$/.test(left[i]);
    const rightNumeric = /^\d+$/.test(right[i]);
    if (leftNumeric && rightNumeric) return BigInt(left[i]) > BigInt(right[i]);
    if (leftNumeric !== rightNumeric) return rightNumeric;
    return left[i] > right[i];
  }
  return true;
}

export function setAutoCheckProjectUpdates(enabled: boolean) {
  autoCheck.set(enabled);
  write(preferenceKey, String(enabled));
  if (!enabled) updateNotice.set('');
}

export async function checkProjectUpdates(automatic = false) {
  const previous = get(check);
  if (previous.pending || get(projectUpdateInstallation).progress) return;
  lastAttempt = Date.now();
  write(lastAttemptKey, String(lastAttempt));
  check.set({ pending: true, result: previous.result });
  try {
    const result = await invoke<ProjectUpdate | null>('check_project_update');
    check.set({ pending: false, result });
    if (!automatic || get(autoCheck)) {
      const needsReminder = Boolean(result?.update_available && result.latest_version !== read(dismissedVersionKey));
      setPendingVersion(needsReminder ? result!.latest_version : '');
      if (automatic && needsReminder && result!.latest_version !== lastNotified) {
        lastNotified = result!.latest_version;
        write(lastNotifiedKey, lastNotified);
        updateNotice.set(`发现新版本 v${lastNotified}，可在「系统设置 → 关于项目」查看。`);
      }
    }
  } catch (error) {
    check.set({ pending: false, result: previous.result,
      error: automatic ? undefined : error instanceof Error ? error.message : String(error) });
  }
}

export function startProjectUpdateChecks() {
  void getVersion().then((current) => {
    const pending = get(pendingVersion);
    if (pending && isAtLeastVersion(current, pending)) setPendingVersion('');
  }).catch(() => { /* Preserve the reminder until the next successful check. */ });
  let timer: ReturnType<typeof setTimeout> | undefined;
  function schedule() {
    clearTimeout(timer);
    if (!get(autoCheck) || document.visibilityState !== 'visible') return;
    const elapsed = Date.now() - lastAttempt;
    const delay = elapsed < 0 ? 8_000 : Math.max(8_000, checkInterval - elapsed);
    timer = setTimeout(async () => {
      await checkProjectUpdates(true);
      if (!disposed) schedule();
    }, delay);
  }
  let disposed = false;
  const unsubscribe = autoCheck.subscribe(schedule);
  document.addEventListener('visibilitychange', schedule);
  return () => {
    disposed = true;
    clearTimeout(timer);
    unsubscribe();
    document.removeEventListener('visibilitychange', schedule);
  };
}
