import type { ModelActivityBreakdown } from './types';

export interface CachedModelActivityEntry {
  revision: number;
  data: ModelActivityBreakdown[];
  verifiedInSession: boolean;
}

export interface ModelActivityCache {
  get: (selectionKey: string) => CachedModelActivityEntry | undefined;
  set: (selectionKey: string, revision: number, data: ModelActivityBreakdown[]) => void;
}

interface StoredModelActivityEntry {
  revision: number;
  savedAtMs: number;
  data: ModelActivityBreakdown[];
}

const STORAGE_KEY = 'tokenscope.modelActivity.v1';
const MAX_MEMORY_ENTRIES = 16;
const MAX_STORAGE_ENTRIES = 8;
const MAX_STORAGE_BYTES = 180_000;
const MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;

function readStorageEntries(): Record<string, StoredModelActivityEntry> {
  try {
    if (typeof localStorage === 'undefined') return {};
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw || raw.length > MAX_STORAGE_BYTES) return {};
    const parsed = JSON.parse(raw) as Record<string, StoredModelActivityEntry>;
    if (!parsed || typeof parsed !== 'object') return {};
    const now = Date.now();
    const valid: Record<string, StoredModelActivityEntry> = {};
    for (const [key, entry] of Object.entries(parsed)) {
      if (
        !entry ||
        typeof entry.revision !== 'number' ||
        typeof entry.savedAtMs !== 'number' ||
        !Array.isArray(entry.data)
      ) {
        continue;
      }
      const age = now - entry.savedAtMs;
      if (!Number.isFinite(age) || age < 0 || age > MAX_AGE_MS) continue;
      valid[key] = entry;
    }
    return valid;
  } catch {
    return {};
  }
}

function writeStorageEntries(entries: Record<string, StoredModelActivityEntry>) {
  try {
    if (typeof localStorage === 'undefined') return;
    const sorted = Object.entries(entries)
      .sort((a, b) => b[1].savedAtMs - a[1].savedAtMs)
      .slice(0, MAX_STORAGE_ENTRIES);
    const trimmed = Object.fromEntries(sorted);
    const serialized = JSON.stringify(trimmed);
    if (serialized.length <= MAX_STORAGE_BYTES) {
      localStorage.setItem(STORAGE_KEY, serialized);
    }
  } catch {
    // Storage is optional and may be unavailable or full.
  }
}

export function createModelActivityCache(options: { persist?: boolean } = {}): ModelActivityCache {
  const persist = options.persist ?? true;
  const memory = new Map<string, CachedModelActivityEntry>();
  if (persist) {
    for (const [key, entry] of Object.entries(readStorageEntries())) {
      memory.set(key, {
        revision: entry.revision,
        data: entry.data,
        verifiedInSession: false,
      });
    }
  }

  return {
    get(selectionKey: string) {
      const hit = memory.get(selectionKey);
      if (!hit) return undefined;
      memory.delete(selectionKey);
      memory.set(selectionKey, hit);
      return hit;
    },
    set(selectionKey: string, revision: number, data: ModelActivityBreakdown[]) {
      memory.delete(selectionKey);
      memory.set(selectionKey, {
        revision,
        data,
        verifiedInSession: true,
      });
      while (memory.size > MAX_MEMORY_ENTRIES) {
        const oldest = memory.keys().next();
        if (oldest.done) break;
        memory.delete(oldest.value);
      }
      if (persist) {
        const stored = readStorageEntries();
        stored[selectionKey] = {
          revision,
          savedAtMs: Date.now(),
          data,
        };
        writeStorageEntries(stored);
      }
    },
  };
}
