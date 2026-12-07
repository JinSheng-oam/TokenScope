// @vitest-environment happy-dom
import { fireEvent, render, within } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { beforeEach, expect, it, vi } from 'vitest';
import SkillLibraryView from './SkillLibraryView.svelte';
import type { SkillLibraryItem } from './skillLibraryTypes';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

beforeEach(() => {
  localStorage.clear();
  vi.mocked(invoke).mockReset();
});

function localSkill(): SkillLibraryItem {
  const id = { provider: 'codex', root: 'codex-skills', name: 'local-demo' } as const;
  const path = 'C:\\skills\\local-demo\\SKILL.md';
  return {
    key: 'skill:local-demo', name: id.name, primary_id: id, path,
    exists: true, editable: true, builtin: false, linked: false, enabled: true,
    description: '', summary: null,
    source: { source_type: 'local', source_group: '未分类', source_ref: null,
      resolved_url: null, subpath: null, revision: null },
    deployments: [{ id, provider: 'codex', root: id.root, path,
      enabled: true, linked: false, editable: true, builtin: false }],
  };
}

it('shows the library skeleton before the first result instead of an empty state', async () => {
  let resolve!: (value: unknown) => void;
  vi.mocked(invoke).mockReturnValueOnce(new Promise((done) => { resolve = done; }));
  const view = render(SkillLibraryView, { runtimeAvailable: true });
  expect(view.getByRole('status', { name: '正在加载技能库' })).toBeTruthy();
  expect(view.queryByText(/还没有纳入管理的技能/)).toBeNull();
  resolve({ items: [], installed_providers: [] });
  expect(await view.findByText(/还没有纳入管理的技能/)).toBeTruthy();
});

it('imports discovered skills in place and persists removal through the context menu', async () => {
  const item = localSkill();
  vi.mocked(invoke).mockResolvedValue({ items: [item], installed_providers: ['codex'] });
  const view = render(SkillLibraryView, { runtimeAvailable: true });
  await view.findByText(/还没有纳入管理的技能/);
  await fireEvent.click(view.getByRole('button', { name: '导入技能' }));
  await fireEvent.click(view.getByRole('checkbox', { name: /local-demo/ }));
  await fireEvent.click(view.getByRole('button', { name: '纳入管理（1）' }));

  const skill = await view.findByText('local-demo', { exact: true });
  await fireEvent.contextMenu(skill, { clientX: 100, clientY: 100 });
  const menu = await view.findByRole('menu');
  await fireEvent.click(within(menu).getByRole('menuitem', { name: '移出管理' }));
  expect(view.queryByText('local-demo', { exact: true })).toBeNull();

  view.unmount();
  const restored = render(SkillLibraryView, { runtimeAvailable: true });
  await restored.findByText(/还没有纳入管理的技能/);
  await fireEvent.click(restored.getByRole('button', { name: '未纳入' }));
  const more = await restored.findByRole('button', { name: 'local-demo 更多操作' });
  await fireEvent.click(more);
  await restored.findByRole('menuitem', { name: '纳入管理' });
  await fireEvent.keyDown(restored.getByRole('menu'), { key: 'Escape' });
  await fireEvent.click(restored.getByRole('button', { name: '紧凑列表视图' }));
  const row = await restored.findByText('local-demo', { exact: true });
  await fireEvent.keyDown(row.closest('[role="button"]')!, { key: 'F10', shiftKey: true });
  await restored.findByRole('menuitem', { name: '纳入管理' });
  expect(new Set(vi.mocked(invoke).mock.calls.map(([command]) => command)))
    .toEqual(new Set(['list_skill_library']));
});

it.each([
  { scenario: 'a failed deployment', providers: ['codex', 'claude'] },
  { scenario: 'no installed Agent', providers: [] },
])('opens the saved skill for editing with $scenario', async ({ providers }) => {
  const item: SkillLibraryItem = { ...localSkill(), primary_id: {
    provider: 'library', root: 'tokenscope-skills', name: 'local-demo',
  }, deployments: [] };
  let saved = '';
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'list_skill_library') {
      return { items: saved ? [item] : [], installed_providers: providers };
    }
    if (command === 'save_customization' && args && 'content' in args) saved = String(args.content);
    if (command === 'read_customization') return saved;
    if (command === 'set_skill_provider_enabled' && args && 'targetProvider' in args && args.targetProvider === 'codex') {
      throw new Error('目录不可写');
    }
  });
  const view = render(SkillLibraryView, { runtimeAvailable: true });
  await view.findByText(/还没有纳入管理的技能/);
  await fireEvent.click(view.getByRole('button', { name: '新建' }));
  await fireEvent.input(view.getByLabelText('名称'), { target: { value: 'local-demo' } });
  await fireEvent.input(view.getByLabelText('指令正文（可选）'), { target: { value: '执行检查' } });
  await fireEvent.submit(view.getByLabelText('名称').closest('form')!);

  await view.findByRole('textbox', { name: '文件内容' });
  expect(saved).toContain('description: "local-demo"');
  expect(saved).toContain('执行检查');
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'set_skill_provider_enabled')
    .map(([, args]) => args && 'targetProvider' in args ? args.targetProvider : undefined)).toEqual(providers);
  if (providers.length) {
    expect((await view.findByRole('alert')).textContent).toContain('部分 Agent 部署未完成');
  } else {
    expect(view.queryByRole('alert')).toBeNull();
  }
});

it('rejects a duplicate name that exists outside unified management', async () => {
  vi.mocked(invoke).mockResolvedValue({ items: [localSkill()], installed_providers: [] });
  const view = render(SkillLibraryView, { runtimeAvailable: true });
  await view.findByText(/还没有纳入管理的技能/);
  await fireEvent.click(view.getByRole('button', { name: '新建' }));
  await fireEvent.input(view.getByLabelText('名称'), { target: { value: 'local-demo' } });
  await fireEvent.submit(view.getByLabelText('名称').closest('form')!);
  expect((await view.findByRole('alert')).textContent).toContain('本机已有同名 Skill');
  expect(vi.mocked(invoke)).not.toHaveBeenCalledWith('save_customization', expect.anything());
});
