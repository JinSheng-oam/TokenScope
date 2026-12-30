import type { UpdateInfo, UpdateOutcome } from './agentSkillSourceTypes';
import type { SkillLibraryItem } from './skillLibraryTypes';

export type SkillUpdateCheckStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'current'
  | 'local_changes'
  | 'unknown'
  | 'unsupported'
  | 'updating'
  | 'updated'
  | 'error';

export type SkillUpdateItemState = {
  key: string;
  name: string;
  status: SkillUpdateCheckStatus;
  detail: string;
  source?: string | null;
  failedPhase?: 'check' | 'update';
  info?: UpdateInfo;
};

export type BatchUpdateProgress = {
  phase: 'idle' | 'checking' | 'updating';
  total: number;
  completed: number;
  availableCount: number;
  updatedCount: number;
  errorCount: number;
  lastCheckedAt: number | null;
  lastUpdated: Record<string, number>;
  items: Record<string, SkillUpdateItemState>;
};

export function emptyBatchUpdateProgress(): BatchUpdateProgress {
  return {
    phase: 'idle',
    total: 0,
    completed: 0,
    availableCount: 0,
    updatedCount: 0,
    errorCount: 0,
    lastCheckedAt: null,
    lastUpdated: {},
    items: {},
  };
}

export function normalizeCheckStatus(raw: string): SkillUpdateCheckStatus {
  if (raw === 'available' || raw === 'update_available') return 'available';
  if (raw === 'current' || raw === 'up_to_date') return 'current';
  if (raw === 'local_changes') return 'local_changes';
  if (raw === 'unknown') return 'unknown';
  if (raw === 'unsupported' || raw === 'source_missing') return 'unsupported';
  return 'error';
}

export function skillUpdateIdentity(item: SkillLibraryItem): string {
  return JSON.stringify([item.path, item.name]);
}

export function createSkillBatchUpdater(options: {
  checkBatch: (items: SkillLibraryItem[]) => Promise<Array<{ Ok: UpdateInfo } | { Err: string }>>;
  updateOne: (item: SkillLibraryItem) => Promise<UpdateOutcome>;
  onChange: (progress: BatchUpdateProgress) => void;
  savedUpdateTimes?: Record<string, number>;
  persistUpdateTimes?: (times: Record<string, number>) => void;
}) {
  let phase: 'idle' | 'checking' | 'updating' = 'idle';
  let total = 0;
  let completed = 0;
  let itemStates: Record<string, SkillUpdateItemState> = {};
  const identities = new Map<string, string>();
  const lastUpdated = { ...options.savedUpdateTimes };
  let lastCheckedAt: number | null = null;

  function emit() {
    const values = Object.values(itemStates);
    let availableCount = 0;
    let updatedCount = 0;
    let errorCount = 0;
    for (const s of values) {
      if (s.status === 'available') availableCount += 1;
      else if (s.status === 'updated') updatedCount += 1;
      else if (s.status === 'error') errorCount += 1;
    }
    options.onChange({
      phase,
      total,
      completed,
      availableCount,
      updatedCount,
      errorCount,
      lastCheckedAt,
      lastUpdated: { ...lastUpdated },
      items: { ...itemStates },
    });
  }

  async function runWorkers<T>(
    list: T[],
    concurrency: number,
    fn: (entry: T) => Promise<void>
  ) {
    let cursor = 0;
    const workers = Array.from({ length: Math.min(Math.max(1, concurrency), list.length) }, async () => {
      while (true) {
        const idx = cursor;
        cursor += 1;
        if (idx >= list.length) break;
        await fn(list[idx]);
      }
    });
    await Promise.all(workers);
  }

  function recordCheck(item: SkillLibraryItem, info: UpdateInfo) {
    itemStates[item.key] = {
      key: item.key,
      name: item.name,
      status: normalizeCheckStatus(info.status),
      detail: info.detail,
      source: info.source,
      info,
    };
  }

  function isCurrentItem(item: SkillLibraryItem): boolean {
    return identities.get(item.key) === skillUpdateIdentity(item);
  }

  function recordError(item: SkillLibraryItem, err: unknown, failedPhase?: 'check' | 'update') {
    const prev = itemStates[item.key];
    itemStates[item.key] = {
      key: item.key,
      name: item.name,
      status: 'error',
      detail: err instanceof Error ? err.message : String(err),
      source: prev?.source,
      failedPhase,
    };
  }

  async function applyOne(item: SkillLibraryItem): Promise<string> {
    try {
      const result = await options.updateOne(item);
      if (result.updated_at_ms !== null) {
        lastUpdated[skillUpdateIdentity(item)] = result.updated_at_ms;
        options.persistUpdateTimes?.(lastUpdated);
      }
      if (isCurrentItem(item)) {
        itemStates[item.key] = {
          key: item.key,
          name: item.name,
          status: result.updated_at_ms !== null ? 'updated' : 'current',
          detail: result.detail,
        };
      }
      return result.detail;
    } catch (err) {
      if (isCurrentItem(item)) recordError(item, err, 'update');
      throw err;
    } finally {
      completed += 1;
      emit();
    }
  }

  function beginUpdate(items: SkillLibraryItem[]) {
    phase = 'updating';
    total = items.length;
    completed = 0;
    for (const item of items) {
      identities.set(item.key, skillUpdateIdentity(item));
      const prevSource = itemStates[item.key]?.source;
      itemStates[item.key] = {
        key: item.key,
        name: item.name,
        status: 'updating',
        detail: '正在更新…',
        source: prevSource,
      };
    }
    emit();
  }

  return {
    reconcile(items: SkillLibraryItem[]) {
      const current = new Map(items.map((item) => [item.key, skillUpdateIdentity(item)]));
      for (const key of Object.keys(itemStates)) {
        if (!current.has(key) || (identities.has(key) && identities.get(key) !== current.get(key))) delete itemStates[key];
      }
      identities.clear();
      current.forEach((value, key) => identities.set(key, value));
      emit();
    },

    recordCheck(item: SkillLibraryItem, info: UpdateInfo) {
      if (!isCurrentItem(item)) return;
      recordCheck(item, info);
      emit();
    },

    migrateRenamed(oldItem: SkillLibraryItem, newName: string) {
      const oldIdentity = skillUpdateIdentity(oldItem);
      const savedTime = lastUpdated[oldIdentity];
      if (savedTime !== undefined) {
        const sep = oldItem.path.includes('\\') ? '\\' : '/';
        const parts = oldItem.path.split(/[\\/]/);
        if (parts.length >= 2) {
          parts[parts.length - 2] = newName;
        }
        const nextIdentity = JSON.stringify([parts.join(sep), newName]);
        lastUpdated[nextIdentity] = savedTime;
        delete lastUpdated[oldIdentity];
        options.persistUpdateTimes?.(lastUpdated);
        emit();
      }
    },

    async checkBatch(items: SkillLibraryItem[]) {
      if (phase !== 'idle') return;
      const targets = items.filter((i) => !i.builtin && i.exists);
      if (targets.length === 0) return;

      phase = 'checking';
      total = targets.length;
      completed = 0;

      for (const item of targets) {
        identities.set(item.key, skillUpdateIdentity(item));
        itemStates[item.key] = {
          key: item.key,
          name: item.name,
          status: 'checking',
          detail: '检查更新中…',
        };
      }
      emit();

      try {
        const results = await options.checkBatch(targets);
        for (const [index, item] of targets.entries()) {
          if (!isCurrentItem(item)) continue;
          const result = results[index];
          if (result && 'Ok' in result) recordCheck(item, result.Ok);
          else recordError(item, result?.Err ?? '未收到技能检查结果', 'check');
        }
      } catch (error) {
        for (const item of targets) if (isCurrentItem(item)) recordError(item, error, 'check');
      } finally {
        lastCheckedAt = Date.now();
        completed = total;
        phase = 'idle';
        emit();
      }
    },

    async updateAvailable(items: SkillLibraryItem[], concurrency = 3, onlyKeys?: ReadonlySet<string>) {
      if (phase !== 'idle') return;
      const targets = items.filter((item) => {
        if (item.builtin || !item.exists) return false;
        if (onlyKeys && !onlyKeys.has(item.key)) return false;
        const st = itemStates[item.key];
        return st?.status === 'available';
      });
      if (targets.length === 0) return;

      beginUpdate(targets);
      await runWorkers(targets, concurrency, async (item) => {
        try {
          await applyOne(item);
        } catch { /* The individual error is already recorded. */ }
      });

      phase = 'idle';
      emit();
    },

    async updateSingle(item: SkillLibraryItem) {
      if (phase !== 'idle' || item.builtin || !item.exists) throw new Error('暂时无法更新此技能');
      beginUpdate([item]);
      try {
        return await applyOne(item);
      } finally {
        phase = 'idle';
        emit();
      }
    },
  };
}
