import { invoke } from '@tauri-apps/api/core';
import { writable } from 'svelte/store';
import type { UpdateInfo, UpdateOutcome } from './agentSkillSourceTypes';
import { createSkillBatchUpdater, emptyBatchUpdateProgress } from './skillBatchUpdater';

const STORAGE_KEY = 'tokenscope.skillLastUpdated';

function readUpdateTimes(): Record<string, number> {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}');
    if (saved && typeof saved === 'object' && !Array.isArray(saved)) {
      return Object.fromEntries(Object.entries(saved).filter(([, value]) =>
        typeof value === 'number' && Number.isFinite(value) && value > 0 && value <= 8.64e15
      ));
    }
  } catch {
    // The skill library can operate without local storage.
  }
  return {};
}

const savedUpdateTimes = readUpdateTimes();
const progress = writable({ ...emptyBatchUpdateProgress(), lastUpdated: savedUpdateTimes });
export const skillUpdateProgress = { subscribe: progress.subscribe };

export const skillBatchUpdater = createSkillBatchUpdater({
  checkBatch: (items) => invoke<Array<{ Ok: UpdateInfo } | { Err: string }>>('check_skill_updates', {
    ids: items.map((item) => item.primary_id),
  }),
  updateOne: (item) => invoke<UpdateOutcome>('update_skill_source', { id: item.primary_id }),
  onChange: progress.set,
  savedUpdateTimes,
  persistUpdateTimes(times) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(times));
    } catch {
      // Retain the timestamp in memory if persistence is unavailable.
    }
  },
});

const timestampFormat = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', hour12: false,
});
export const formatSkillUpdateTime = (ms: number) => timestampFormat.format(ms);
