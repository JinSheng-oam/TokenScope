// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import ProjectsPage from './ProjectsPage.svelte';
import type { DashboardSnapshot, UsageBreakdown } from './types';

describe('project grouping', () => {
  it('keeps same-name workspaces separate by default and exposes each grouped total', async () => {
    const project = (key: string, total_tokens: number): UsageBreakdown => ({
      key, label: '同名项目', total_tokens, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
    });
    const first = project('prj_aaaaaaaaaaaaaa', 100);
    const second = project('prj_bbbbbbbbbbbbbb', 200);
    const snapshot = {
      by_project: [first], remote_by_project: [second], unassigned: { total_tokens: 0 },
    } as unknown as DashboardSnapshot;
    const { getByRole, getAllByText, queryByRole } = render(ProjectsPage, {
      props: { snapshot, local: undefined, projects: [first, second] },
    });

    expect(getByRole('button', { name: /按工作区展开/ }).getAttribute('aria-pressed')).toBe('true');
    expect(getAllByText('同名项目')).toHaveLength(2);
    await fireEvent.click(getByRole('button', { name: '按名称归并' }));
    const expand = getByRole('button', { name: '展开 同名项目 的 2 个工作区' });
    expect(expand.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(expand);
    const details = getByRole('list', { name: '同名项目 的工作区明细' });
    expect(within(details).getByText('100 Token')).toBeTruthy();
    expect(within(details).getByText('200 Token')).toBeTruthy();
    await fireEvent.click(getByRole('button', { name: '收起 同名项目 的 2 个工作区' }));
    expect(queryByRole('list', { name: '同名项目 的工作区明细' })).toBeNull();
  });

  it('uses the selected device for project sources and excludes unknown-scope usage', () => {
    const project = {
      key: 'same-project', label: '项目', total_tokens: 100, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
    } as UsageBreakdown;
    const noProject = { ...project, key: 'no-project', label: '未关联项目', total_tokens: 25 };
    const snapshot = {
      by_project: [project],
      remote_by_project: [{ ...project, owner_device_id: 'remote-device' }],
      unassigned: { total_tokens: 777 },
    } as unknown as DashboardSnapshot;
    const { getByText, queryByText } = render(ProjectsPage, {
      props: { snapshot, local: undefined, projects: [project, noProject], deviceScope: 'remote-device' },
    });
    expect(getByText('远端设备')).toBeTruthy();
    expect(queryByText('本机 + 远端')).toBeNull();
    expect(getByText('25')).toBeTruthy();
    expect(queryByText('802')).toBeNull();
  });

  it('does not merge unrelated workspaces merely because both lack names', async () => {
    const unnamed = (key: string) => ({
      key, label: '项目名称未提供', total_tokens: 100, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
    }) as UsageBreakdown;
    const projects = [unnamed('prj_aaaaaaaaaaaaaa'), unnamed('prj_bbbbbbbbbbbbbb')];
    const snapshot = { by_project: projects, remote_by_project: [], unassigned: { total_tokens: 0 } } as unknown as DashboardSnapshot;
    const { getByRole, getAllByText, queryByRole } = render(ProjectsPage, {
      props: { snapshot, local: undefined, projects },
    });
    await fireEvent.click(getByRole('button', { name: '按名称归并' }));
    expect(getAllByText('未命名 / 尚无项目名称')).toHaveLength(2);
    expect(queryByRole('button', { name: /展开.*工作区/ })).toBeNull();
  });
});
