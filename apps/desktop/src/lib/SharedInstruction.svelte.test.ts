// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import SharedInstruction from './SharedInstruction.svelte';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const initialView = {
  draft: '原主稿',
  enabled: true,
  auto_apply: false,
  selected: ['codex'],
  targets: [
    { key: 'codex', label: 'Codex', path: 'C:/codex/AGENTS.md', initialized: true },
    { key: 'claude', label: 'Claude Code', path: 'C:/claude/CLAUDE.md', initialized: false },
  ],
  changes: [],
  results: [],
  conflict: null,
  conflict_token: null,
  message: '',
};

describe('SharedInstruction.svelte', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
  });

  it('shows a workbench skeleton until the initial draft is available', async () => {
    let resolve!: (value: typeof initialView) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise((done) => { resolve = done; }));
    const view = render(SharedInstruction, { props: { standalone: true } });

    expect(view.getByRole('status', { name: '正在加载统一指令' })).toBeTruthy();
    expect(view.queryByRole('textbox', { name: '主稿内容' })).toBeNull();
    resolve(initialView);
    expect(await view.findByDisplayValue('原主稿')).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在加载统一指令' })).toBeNull();
  });

  it('keeps editing, target selection, preview, application and sync available', async () => {
    vi.mocked(invoke).mockResolvedValueOnce(initialView);
    const view = render(SharedInstruction, { props: { standalone: true } });
    const editor = await view.findByDisplayValue('原主稿');
    expect(view.getByRole('group', { name: '设备同步' })).toBeTruthy();
    expect(view.getByRole('group', { name: '本机应用目标' })).toBeTruthy();
    expect(view.getByText('已应用')).toBeTruthy();
    expect(view.getByText('未应用')).toBeTruthy();

    await fireEvent.input(editor, { target: { value: '新主稿' } });
    expect((view.getByRole('button', { name: '预览并应用到本机' }) as HTMLButtonElement).disabled).toBe(true);
    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, draft: '新主稿' });
    await fireEvent.click(view.getByRole('button', { name: '保存主稿' }));
    await waitFor(() => expect(invoke).toHaveBeenLastCalledWith('shared_instruction', {
      action: { kind: 'save', markdown: '新主稿', expected: '原主稿' },
    }));
    await waitFor(() => expect((view.getByRole('button', { name: '预览并应用到本机' }) as HTMLButtonElement).disabled).toBe(false));

    const selectedView = { ...initialView, draft: '新主稿', selected: ['codex', 'claude'] };
    vi.mocked(invoke).mockResolvedValueOnce(selectedView);
    await fireEvent.click(view.getByRole('checkbox', { name: /Claude Code/ }));
    await waitFor(() => expect(invoke).toHaveBeenLastCalledWith('shared_instruction', {
      action: { kind: 'configure', enabled: true, auto_apply: false, selected: ['codex', 'claude'] },
    }));
    await view.findByText('2 / 2 已选');

    vi.mocked(invoke).mockResolvedValueOnce({
      ...selectedView,
      changes: [{ key: 'codex', path: 'C:/codex/AGENTS.md', before: '旧内容', after: '新内容', error: null, token: 'approval' }],
    });
    await fireEvent.click(view.getByRole('button', { name: '预览并应用到本机' }));
    const apply = await view.findByRole('button', { name: '应用可写目标' });
    vi.mocked(invoke).mockResolvedValueOnce(selectedView);
    await fireEvent.click(apply);
    await waitFor(() => expect(invoke).toHaveBeenLastCalledWith('shared_instruction', {
      action: { kind: 'apply', approved: { codex: 'approval' } },
    }));
    await waitFor(() => expect(view.queryByRole('button', { name: '应用可写目标' })).toBeNull());

    vi.mocked(invoke).mockResolvedValueOnce(selectedView);
    await fireEvent.click(view.getByRole('button', { name: '同步到设备' }));
    await waitFor(() => expect(invoke).toHaveBeenLastCalledWith('shared_instruction', { action: { kind: 'sync' } }));
  });

  it('offers a retry when the initial load fails', async () => {
    vi.mocked(invoke).mockRejectedValueOnce('读取失败').mockResolvedValueOnce(initialView);
    const view = render(SharedInstruction, { props: { standalone: true } });

    expect(await view.findByText('加载失败')).toBeTruthy();
    await fireEvent.click(view.getByRole('button', { name: '重新加载' }));
    expect(await view.findByDisplayValue('原主稿')).toBeTruthy();
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(2);
  });

  it('does not replay old results on load and shows feedback for each new action', async () => {
    const previousResults = ['Codex：已应用', 'Claude Code：已应用'];
    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, results: previousResults });
    const view = render(SharedInstruction, { props: { standalone: true } });

    await view.findByDisplayValue('原主稿');
    expect(view.queryByText(/Codex：已应用/)).toBeNull();

    const apply = view.getByRole('button', { name: '一键应用到本机' });
    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, results: previousResults });
    await fireEvent.click(apply);
    expect(await view.findByText(/Codex：已应用/)).toBeTruthy();
    await fireEvent.click(view.getByRole('button', { name: '关闭通知' }));

    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, results: previousResults });
    await fireEvent.click(apply);
    expect(await view.findByText(/Codex：已应用/)).toBeTruthy();
    await fireEvent.click(view.getByRole('button', { name: '关闭通知' }));

    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, message: '本机设置已保存', results: [] });
    await fireEvent.click(view.getByRole('checkbox', { name: /Claude Code/ }));
    expect(await view.findByText('本机设置已保存')).toBeTruthy();
    expect(view.queryByText(/Codex：已应用/)).toBeNull();

    view.unmount();
    vi.mocked(invoke).mockResolvedValueOnce({ ...initialView, results: previousResults });
    const reopened = render(SharedInstruction, { props: { standalone: true } });
    await reopened.findByDisplayValue('原主稿');
    expect(reopened.queryByText(/Codex：已应用/)).toBeNull();
  });
});
