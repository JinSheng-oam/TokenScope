// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { tick } from 'svelte';
import AgentAiConfig from './AgentAiConfig.svelte';
import AgentInstructionsWorkspace from './AgentInstructionsWorkspace.svelte';
import AgentMcpConfig from './AgentMcpConfig.svelte';
import AgentSkillImport from './AgentSkillImport.svelte';
import SettingsPage from './SettingsPage.svelte';
import SkillDetailView from './SkillDetailView.svelte';
import type { SkillLibraryItem } from './skillLibraryTypes';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: vi.fn().mockResolvedValue('0.1.8') }));

function deferred() {
  let resolve!: (value: unknown) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

beforeEach(() => vi.mocked(invoke).mockReset());

describe('content loading states', () => {
  it('shows MCP skeleton until the initial read finishes', async () => {
    const pending = deferred();
    vi.mocked(invoke).mockReturnValueOnce(pending.promise);
    const view = render(AgentMcpConfig, { props: { provider: 'codex' } });
    expect(view.getByRole('status', { name: '正在加载 MCP 配置' })).toBeTruthy();
    expect(view.queryByText('暂未配置 MCP 服务器')).toBeNull();
    pending.resolve({ path: 'C:/codex/config.toml', format: 'TOML', draft: '', revision: 'r1', servers: [] });
    expect(await view.findByText('暂未配置 MCP 服务器')).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在加载 MCP 配置' })).toBeNull();
  });

  it('stops showing the MCP skeleton on failure and shows it again on retry', async () => {
    const pending = deferred();
    vi.mocked(invoke).mockReturnValueOnce(pending.promise);
    const view = render(AgentMcpConfig, { props: { provider: 'codex' } });
    pending.reject('读取失败');
    expect(await view.findByRole('alert')).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在加载 MCP 配置' })).toBeNull();
    const retry = deferred();
    vi.mocked(invoke).mockReturnValueOnce(retry.promise);
    await fireEvent.click(view.getByRole('button', { name: '重新读取' }));
    expect(view.getByRole('status', { name: '正在加载 MCP 配置' })).toBeTruthy();
    retry.resolve({ path: 'C:/codex/config.toml', format: 'TOML', draft: '', revision: 'r1', servers: [] });
    expect(await view.findByText('暂未配置 MCP 服务器')).toBeTruthy();
  });

  it('loads the instruction catalog and selected document without false empty states', async () => {
    const catalog = deferred();
    const document = deferred();
    vi.mocked(invoke).mockReturnValueOnce(catalog.promise).mockReturnValueOnce(document.promise);
    const view = render(AgentInstructionsWorkspace, { props: { runtimeAvailable: true } });
    expect(view.getByRole('status', { name: '正在加载指令文件' })).toBeTruthy();
    expect(view.queryByText('暂无指令文件')).toBeNull();

    catalog.resolve([{ id: { provider: 'codex', root: 'codex-instructions', name: 'AGENTS.md' }, path: 'C:/codex/AGENTS.md', kind: 'instruction', exists: true, editable: true, linked: false, enabled: true, instructionEntry: true }]);
    await fireEvent.click(await view.findByRole('button', { name: /AGENTS\.md/ }));
    expect(view.getByRole('status', { name: '正在读取指令内容' })).toBeTruthy();
    document.resolve('指令正文');
    expect(await view.findByDisplayValue('指令正文')).toBeTruthy();

    const nextCatalog = deferred();
    vi.mocked(invoke).mockReturnValueOnce(nextCatalog.promise);
    await fireEvent.click(view.getByRole('button', { name: 'Claude Code' }));
    expect(view.getByRole('status', { name: '正在加载指令文件' })).toBeTruthy();
    expect(view.queryByText('AGENTS.md')).toBeNull();
    nextCatalog.resolve([]);
    expect(await view.findByText('暂无指令文件')).toBeTruthy();
  });

  it('prevents editing the AI configuration before a failed read is retried', async () => {
    const pending = deferred();
    vi.mocked(invoke).mockReturnValueOnce(pending.promise);
    const view = render(AgentAiConfig, { props: { runtimeAvailable: true, showAiConfig: true, error: '', notice: '' } });
    expect(view.getByRole('status', { name: '正在加载 AI 助手配置' })).toBeTruthy();
    expect(view.queryByRole('button', { name: '保存配置' })).toBeNull();
    pending.reject('读取失败');
    expect(await view.findByRole('alert')).toBeTruthy();
    expect(view.queryByRole('button', { name: '保存配置' })).toBeNull();
    vi.mocked(invoke).mockResolvedValueOnce({ mode: 'openai', api_url: 'https://example.test/v1', api_key: '', model: 'test' });
    await fireEvent.click(view.getByRole('button', { name: '重试' }));
    expect(await view.findByDisplayValue('https://example.test/v1')).toBeTruthy();
  });

  it('shows a skeleton while inspecting a remote skill source', async () => {
    const pending = deferred();
    vi.mocked(invoke).mockReturnValueOnce(pending.promise);
    const view = render(AgentSkillImport, { props: { busy: false, error: '', onInstall: vi.fn(), onCancel: vi.fn() } });
    await fireEvent.input(view.getByLabelText('GitHub 或 skills.sh 链接'), { target: { value: 'https://github.com/example/skills' } });
    await fireEvent.click(view.getByRole('button', { name: '读取仓库' }));
    expect(view.getByRole('status', { name: '正在读取技能来源' })).toBeTruthy();
    pending.resolve({ source: { url: 'https://github.com/example/skills', branch: null, subpath: null, skill: null }, revision: 'abcdef123456', candidates: [{ path: 'demo', name: 'demo', preview: '说明' }] });
    expect(await view.findByRole('combobox', { name: '选择要安装的 Skill' })).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在读取技能来源' })).toBeNull();
  });

  it('shows diagnostics skeleton while the first report runs and a failure state afterwards', async () => {
    const pending = deferred();
    const view = render(SettingsPage, { props: {
      currentTheme: 'light', typography: { font: 'default', scale: 100 }, onSetTypography: vi.fn(),
      autostartEnabled: false, autostartLoaded: true, autostartBusy: false, autostartError: '',
      runtimeAvailable: true, agent: null, onSwitchTheme: vi.fn(), onToggleAutostart: vi.fn(),
      onRefreshAutostart: vi.fn(), onRunDiagnostics: vi.fn().mockReturnValue(pending.promise),
    } });
    await fireEvent.click(view.getByRole('button', { name: '运行诊断' }));
    expect(view.getByRole('status', { name: '正在运行系统诊断' })).toBeTruthy();
    expect(view.queryByText(/尚未运行诊断/)).toBeNull();
    pending.reject('诊断失败');
    expect(await view.findByText('诊断未完成，请重试。')).toBeTruthy();
    expect(view.queryByRole('status', { name: '正在运行系统诊断' })).toBeNull();
  });

  it('shows a retryable error instead of an empty skill document when reading fails', async () => {
    const pending = deferred();
    vi.mocked(invoke).mockReturnValueOnce(pending.promise);
    const item: SkillLibraryItem = {
      key: 'skill:demo', name: 'demo', primary_id: { provider: 'codex', root: 'codex-skills', name: 'demo' },
      path: 'C:/skills/demo/SKILL.md', exists: true, editable: true, builtin: false, linked: false, enabled: true,
      description: '', summary: null, source: { source_type: 'local', source_group: '', source_ref: null, resolved_url: null, subpath: null, revision: null }, deployments: [],
    };
    const view = render(SkillDetailView, { props: {
      item, managed: true, managementBusy: false, updateState: undefined, updateBusy: false, installedProviders: ['codex'],
      onToggleManagement: vi.fn(), onRenamed: vi.fn(), onCheckUpdate: vi.fn(), onApplyUpdate: vi.fn(), onAdopted: vi.fn(), onDelete: vi.fn(),
    } });
    expect(view.getByRole('status', { name: '正在读取技能正文' })).toBeTruthy();
    expect(view.queryByText('文件内容为空。')).toBeNull();
    pending.reject('文件不可读');
    expect((await view.findByRole('alert')).textContent).toContain('技能正文读取失败');
    vi.mocked(invoke).mockResolvedValueOnce('# 技能正文');
    await fireEvent.click(view.getByRole('button', { name: '重试' }));
    await waitFor(() => expect(view.getByText('技能正文')).toBeTruthy());
  });

  it('does not replace a newly selected skill with a late document response', async () => {
    const first = deferred();
    const second = deferred();
    vi.mocked(invoke).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    const item: SkillLibraryItem = {
      key: 'skill:first', name: 'first', primary_id: { provider: 'codex', root: 'codex-skills', name: 'first' },
      path: 'C:/skills/first/SKILL.md', exists: true, editable: true, builtin: false, linked: false, enabled: true,
      description: '', summary: null, source: { source_type: 'local', source_group: '', source_ref: null, resolved_url: null, subpath: null, revision: null }, deployments: [],
    };
    const view = render(SkillDetailView, { props: {
      item, managed: true, managementBusy: false, updateState: undefined, updateBusy: false, installedProviders: ['codex'],
      onToggleManagement: vi.fn(), onRenamed: vi.fn(), onCheckUpdate: vi.fn(), onApplyUpdate: vi.fn(), onAdopted: vi.fn(), onDelete: vi.fn(),
    } });
    await view.rerender({ item: { ...item, key: 'skill:second', name: 'second', primary_id: { ...item.primary_id, name: 'second' } } });
    second.resolve('# 新技能正文');
    await view.findByText('新技能正文');
    first.resolve('# 旧技能正文');
    await Promise.resolve();
    await tick();
    expect(view.getByText('新技能正文')).toBeTruthy();
    expect(view.queryByText('旧技能正文')).toBeNull();
  });
});
