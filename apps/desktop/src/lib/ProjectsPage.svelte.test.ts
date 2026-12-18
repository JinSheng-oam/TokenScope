// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import ProjectsPage from './ProjectsPage.svelte';
import type { DashboardSnapshot, RemoteDevice, UsageBreakdown } from './types';

describe('project grouping', () => {
  afterEach(() => {
    sessionStorage.clear();
    localStorage.clear();
  });
  it('merges same-name workspaces by default, allows expanding raw workspaces, and shows device and tool names', async () => {
    const project = (key: string, total_tokens: number, tool_ids: string[]): UsageBreakdown => ({
      key, label: '同名项目', total_tokens, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
      tool_ids,
    });
    const first = project('prj_aaaaaaaaaaaaaa', 100, ['codex']);
    const second = project('prj_bbbbbbbbbbbbbb', 200, ['antigravity', 'claude']);
    const snapshot = {
      identity: { device_id: 'dev-local', display_name: '台式工作站', time_zone: 'UTC' },
      by_project: [first],
      remote_by_project: [{ ...second, owner_device_id: 'dev-remote' }],
      unassigned: { total_tokens: 0 },
    } as unknown as DashboardSnapshot;
    const remoteDevices = [
      {
        device_id: 'dev-remote',
        display_name: '笔记本 Mac',
        os_name: 'macos',
        app_version: '0.1.9',
        time_zone: 'UTC',
        created_at_ms: 0,
        last_seen_ms: null,
        revoked_at_ms: null,
      },
    ] as RemoteDevice[];

    const { getByRole, getAllByText, queryByRole } = render(ProjectsPage, {
      props: { snapshot, local: undefined, projects: [first, second], remoteDevices },
    });

    expect(getByRole('button', { name: '按名称归并' }).getAttribute('aria-pressed')).toBe('true');

    // Merged summary row collapses extra devices/tools by default and allows toggling inline
    expect(getByRole('button', { name: '展开 同名项目 的全部 2 台设备与 3 个工具' })).toBeTruthy();
    const expandToolsBtn = getByRole('button', { name: '展开 同名项目 的其余 2 个工具' });
    expect(expandToolsBtn.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(expandToolsBtn);
    const collapseMetaBtn = getByRole('button', { name: '收起 同名项目 的设备与工具明细' });
    expect(collapseMetaBtn.getAttribute('aria-expanded')).toBe('true');
    await fireEvent.click(collapseMetaBtn);
    expect(getByRole('button', { name: '展开 同名项目 的其余 2 个工具' })).toBeTruthy();

    const expand = getByRole('button', { name: '展开 同名项目 的 2 个工作区' });
    expect(expand.getAttribute('aria-expanded')).toBe('false');
    await fireEvent.click(expand);

    const details = getByRole('list', { name: '同名项目 的工作区明细' });
    expect(within(details).getByLabelText('100 Token').textContent).toBe('100');
    expect(within(details).getByLabelText('200 Token').textContent).toBe('200');
    expect(within(details).getByText('33.3%')).toBeTruthy();
    expect(within(details).getByText('66.7%')).toBeTruthy();
    expect(within(details).getByText('本机 · 台式工作站')).toBeTruthy();
    expect(within(details).getByText('远端 · 笔记本 Mac')).toBeTruthy();
    expect(within(details).getByText('Codex')).toBeTruthy();
    expect(within(details).getByText('Antigravity')).toBeTruthy();
    expect(within(details).getByText('Claude')).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '收起 同名项目 的 2 个工作区' }));
    expect(queryByRole('list', { name: '同名项目 的工作区明细' })).toBeNull();

    await fireEvent.click(getByRole('button', { name: /按工作区展开/ }));
    expect(getAllByText('同名项目')).toHaveLength(2);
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

  it('preserves group mode across remounts', async () => {
    const project = {
      key: 'prj_aaaaaaaaaaaaaa', label: '项目A', total_tokens: 100, record_count: 1,
      exact_records: 1, aggregate_records: 0, estimated_records: 0,
      unknown_precision_records: 0, untimed_records: 0, estimated_cost_microusd: null,
    } as UsageBreakdown;
    const snapshot = { by_project: [project], remote_by_project: [], unassigned: { total_tokens: 0 } } as unknown as DashboardSnapshot;
    const first = render(ProjectsPage, { props: { snapshot, local: undefined, projects: [project] } });
    await fireEvent.click(first.getByRole('button', { name: /按工作区展开/ }));
    expect(first.getByRole('button', { name: /按工作区展开/ }).getAttribute('aria-pressed')).toBe('true');
    first.unmount();

    const second = render(ProjectsPage, { props: { snapshot, local: undefined, projects: [project] } });
    expect(second.getByRole('button', { name: /按工作区展开/ }).getAttribute('aria-pressed')).toBe('true');
  });
});
