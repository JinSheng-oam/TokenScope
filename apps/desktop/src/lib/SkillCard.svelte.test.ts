// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import SkillCard from './SkillCard.svelte';
import type { SkillLibraryItem } from './skillLibraryTypes';
import type { BatchItemState } from './skillBatchAnalyzer';

describe('skill card analysis feedback', () => {
  it('uses the same content slot for description, progress, and retry', async () => {
    const id = { provider: 'codex', root: 'codex-skills', name: 'demo' } as const;
    const item: SkillLibraryItem = {
      key: 'skill:demo', name: id.name, primary_id: id, path: 'C:\\skills\\demo\\SKILL.md',
      exists: true, editable: true, builtin: false, linked: false, enabled: true,
      description: '技能简介', summary: null,
      source: { source_type: 'local', source_group: '未分类', source_ref: null, resolved_url: null, subpath: null, revision: null },
      deployments: [],
    };
    const state: BatchItemState = { key: item.key, name: item.name, status: 'running', attempt: 0, maxRetries: 2 };
    const onAnalyzeSingle = vi.fn();
    const { container, getByText, getByRole, rerender } = render(SkillCard, {
      props: { item, installedProviders: ['codex'], onAnalyzeSingle },
    });
    const slot = container.querySelector('.card-brief-slot');
    expect(getByText('技能简介')).toBeTruthy();
    await rerender({ batchState: state });
    expect(container.querySelector('.card-brief-slot')).toBe(slot);
    expect(getByText('AI 正在分析技能用途…')).toBeTruthy();
    await rerender({ batchState: { ...state, status: 'failed', error: '网络错误' } });
    expect(container.querySelector('.card-brief-slot')).toBe(slot);
    expect(getByText('分析失败：网络错误')).toBeTruthy();
    await fireEvent.click(getByRole('button', { name: '重试' }));
    expect(onAnalyzeSingle).toHaveBeenCalledWith(item);
    await rerender({ batchState: { ...state, status: 'done' }, lastUpdatedAt: Date.now() });
    expect(container.querySelector('.card-brief-slot')).toBe(slot);
    expect(getByText('技能简介')).toBeTruthy();
    expect(container.querySelector('time.last-skill-update')).toBeTruthy();

    const onUpdateSingle = vi.fn();
    await rerender({
      batchState: undefined,
      onUpdateSingle,
      updateState: {
        key: item.key,
        name: item.name,
        status: 'error',
        failedPhase: 'update',
        detail: '网络超时',
      },
    });
    expect(getByText('更新失败')).toBeTruthy();
    expect(getByText('更新失败：网络超时')).toBeTruthy();
    await fireEvent.click(getByRole('button', { name: '重试' }));
    expect(onUpdateSingle).toHaveBeenCalledWith(item);

    await rerender({
      updateState: undefined,
      item: {
        ...item,
        summary: {
          skill_name: item.name,
          brief: '摘要',
          overview: '概览',
          scenarios: '',
          usage_guide: '',
          raw_response: '',
          model: 'test-model',
          updated_at_ms: 1,
          stale: true,
        },
      },
    });
    const staleTag = getByText('AI 摘要待更新');
    expect(staleTag.getAttribute('title')).toContain('非技能版本更新');
  });
});
