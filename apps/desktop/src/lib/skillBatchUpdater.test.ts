import { describe, expect, it } from 'vitest';
import {
  createSkillBatchUpdater,
  emptyBatchUpdateProgress,
  type BatchUpdateProgress,
} from './skillBatchUpdater';
import type { SkillLibraryItem } from './skillLibraryTypes';

function makeSkill(name: string): SkillLibraryItem {
  return {
    key: `skill:${name}`,
    name,
    primary_id: { provider: 'library', root: 'tokenscope-skills', name },
    path: `C:\\skills\\${name}\\SKILL.md`,
    exists: true,
    editable: true,
    builtin: false,
    linked: false,
    enabled: true,
    description: '',
    summary: null,
    source: {
      source_type: 'git',
      source_group: 'owner/repo',
      source_ref: 'https://github.com/owner/repo',
      resolved_url: 'https://github.com/owner/repo.git',
      subpath: null,
      revision: null,
    },
    deployments: [],
  };
}

describe('skillBatchUpdater', () => {
  it('checks all skills and updates only those with available updates', async () => {
    const items = [makeSkill('a'), makeSkill('b'), makeSkill('c')];
    let latest: BatchUpdateProgress = emptyBatchUpdateProgress();
    const updatedNames: string[] = [];

    const updater = createSkillBatchUpdater({
      checkBatch: async (targets) => targets.map((item) => ({ Ok: {
        kind: 'git',
        source: item.source.source_ref,
        status: item.name === 'b' ? 'available' : 'current',
        detail: item.name === 'b' ? '检测到更新' : '已是最新',
      }})),
      updateOne: async (item) => {
        updatedNames.push(item.name);
        return { detail: '已更新', updated_at_ms: 123 };
      },
      onChange: (p) => {
        latest = p;
      },
    });

    await updater.checkBatch(items);
    expect(latest.availableCount).toBe(1);
    expect(latest.items['skill:b'].status).toBe('available');
    expect(latest.items['skill:a'].status).toBe('current');

    await updater.updateAvailable(items, 2);
    expect(updatedNames).toEqual(['b']);
    expect(latest.updatedCount).toBe(1);
    expect(latest.availableCount).toBe(0);
    expect(Object.values(latest.lastUpdated)).toEqual([123]);
  });

  it('retains the last actual update when the source reports no change', async () => {
    const item = makeSkill('a');
    let latest = emptyBatchUpdateProgress();
    const updater = createSkillBatchUpdater({
      checkBatch: async () => [{ Err: '网络不可用' }],
      updateOne: async () => ({ detail: '当前已是最新版本', updated_at_ms: null }),
      onChange: (progress) => { latest = progress; },
      savedUpdateTimes: { [JSON.stringify([item.path, item.name])]: 123 },
    });

    await updater.checkBatch([item]);
    updater.reconcile([item]);
    expect(latest.items[item.key].status).toBe('error');
    await updater.updateSingle(item);
    expect(latest.items[item.key].status).toBe('current');
    expect(Object.values(latest.lastUpdated)).toEqual([123]);
  });

  it('preserves unknown status and migrates update timestamp on rename', async () => {
    const item = makeSkill('old-name');
    const saved: Record<string, number>[] = [];
    let latest = emptyBatchUpdateProgress();
    const updater = createSkillBatchUpdater({
      checkBatch: async () => [{
        Ok: { kind: 'git', source: item.source.source_ref, status: 'unknown', detail: '远端不可达' },
      }],
      updateOne: async () => ({ detail: '已更新', updated_at_ms: 456 }),
      onChange: (progress) => { latest = progress; },
      savedUpdateTimes: { [JSON.stringify([item.path, item.name])]: 789 },
      persistUpdateTimes: (times) => saved.push({ ...times }),
    });

    await updater.checkBatch([item]);
    expect(latest.items[item.key].status).toBe('unknown');
    updater.migrateRenamed(item, 'new-name');
    expect(latest.lastUpdated[JSON.stringify(['C:\\skills\\new-name\\SKILL.md', 'new-name'])]).toBe(789);
    expect(latest.lastUpdated[JSON.stringify([item.path, item.name])]).toBeUndefined();
    expect(saved.length).toBeGreaterThan(0);
  });
});
