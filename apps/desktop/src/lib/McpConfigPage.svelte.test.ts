// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import McpConfigPage from './McpConfigPage.svelte';
import type { McpLibrary } from './mcpForm';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

function makeLibrary(): McpLibrary {
  return {
    centralPath: 'C:/Users/demo/.tokenscope/mcp.json',
    providers: [
      {
        provider: 'codex',
        installed: true,
        ready: true,
        path: 'C:/Users/demo/.codex/config.toml',
        format: 'TOML',
        revision: 'r-codex',
        error: null,
      },
      {
        provider: 'claude',
        installed: true,
        ready: true,
        path: 'C:/Users/demo/.claude.json',
        format: 'JSON',
        revision: 'r-claude',
        error: null,
      },
      {
        provider: 'antigravity',
        installed: true,
        ready: true,
        path: 'C:/Users/demo/.gemini/config/mcp_config.json',
        format: 'JSON',
        revision: 'r-agy',
        error: null,
      },
      {
        provider: 'pi',
        installed: false,
        ready: false,
        path: 'C:/Users/demo/.pi/agent/mcp.json',
        format: 'JSON',
        revision: null,
        error: null,
      },
      {
        provider: 'deepseek',
        installed: false,
        ready: false,
        path: 'C:/Users/demo/.dsh/profiles/desktop/cordis.patch.yml',
        format: 'JSON',
        revision: null,
        error: '尚未初始化该 DeepSeek 配置档案',
      },
    ],
    items: [
      {
        key: 'mcp:filesystem',
        name: 'filesystem',
        inCentral: true,
        enabled: true,
        hasDivergence: false,
        canonical: {
          name: 'filesystem',
          transport: 'stdio',
          command: 'npx',
          args: ['-y', '@modelcontextprotocol/server-filesystem'],
          url: null,
          env: {},
          headers: {},
          cwd: null,
          enabled: true,
        },
        deployments: [
          {
            provider: 'codex',
            name: 'filesystem',
            enabled: true,
            transport: 'stdio',
            differsFromCanonical: false,
            entry: {
              name: 'filesystem',
              transport: 'stdio',
              command: 'npx',
              args: ['-y', '@modelcontextprotocol/server-filesystem'],
              url: null,
              env: {},
              headers: {},
              cwd: null,
              enabled: true,
            },
          },
          {
            provider: 'claude',
            name: 'filesystem',
            enabled: false,
            transport: 'stdio',
            differsFromCanonical: false,
            entry: {
              name: 'filesystem',
              transport: 'stdio',
              command: 'npx',
              args: ['-y', '@modelcontextprotocol/server-filesystem'],
              url: null,
              env: {},
              headers: {},
              cwd: null,
              enabled: false,
            },
          },
        ],
      },
    ],
  };
}

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  localStorage.clear();
});

describe('McpConfigPage unified management', () => {
  it('loads unified MCP catalog and allows per-agent individual toggling and global switch', async () => {
    const initial = makeLibrary();
    const afterClaudeEnable = makeLibrary();
    afterClaudeEnable.items[0].deployments[1].enabled = true;

    const afterGlobalDisable = makeLibrary();
    afterGlobalDisable.items[0].enabled = false;
    afterGlobalDisable.items[0].deployments.forEach((d) => {
      d.enabled = false;
    });

    vi.mocked(invoke)
      .mockResolvedValueOnce(initial)
      .mockResolvedValueOnce(afterClaudeEnable)
      .mockResolvedValueOnce(afterGlobalDisable);

    const view = render(McpConfigPage, { props: { runtimeAvailable: true } });

    expect(await view.findByText('filesystem')).toBeTruthy();
    expect(view.getByText('已启用 1/2 工具')).toBeTruthy();

    // Toggle individual Claude chip -> enables Claude while keeping Codex
    const claudeChip = view.getByTitle('Claude Code：已停用（保留配置）· 点击启用');
    await fireEvent.click(claudeChip);

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('set_mcp_provider_enabled', expect.objectContaining({
        name: 'filesystem',
        targetProvider: 'claude',
        enabled: true,
      }));
    });
    expect(await view.findByText('已启用 2/2 工具')).toBeTruthy();

    // Toggle main switch -> calls set_mcp_all_enabled with false
    const mainSwitch = view.getByRole('switch', { name: '停用 filesystem' });
    await fireEvent.click(mainSwitch);

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('set_mcp_all_enabled', expect.objectContaining({
        name: 'filesystem',
        enabled: false,
        targetProviders: ['codex', 'claude', 'antigravity'],
      }));
    });
  });

  it('scopes card switch to selected Agent filter and switches cleanly to source mode', async () => {
    const lib = makeLibrary();
    const toggledCodex = makeLibrary();
    toggledCodex.items[0].deployments[0].enabled = false;
    toggledCodex.items[0].enabled = false;

    vi.mocked(invoke)
      .mockResolvedValueOnce(lib)
      .mockResolvedValueOnce(toggledCodex)
      .mockResolvedValueOnce({
        path: 'C:/Users/demo/.codex/config.toml',
        format: 'TOML',
        draft: '[mcp_servers]',
        revision: 'r-codex',
        servers: [],
      });

    const view = render(McpConfigPage, { props: { runtimeAvailable: true } });
    expect(await view.findByText('filesystem')).toBeTruthy();

    // Select Codex filter scope
    await fireEvent.click(view.getByRole('button', { name: 'Codex' }));
    expect(view.getByText(/卡片开关直接控制该工具的启停/)).toBeTruthy();

    // Clicking main switch inside Codex scope targets ONLY codex
    await fireEvent.click(view.getByRole('switch', { name: '停用 filesystem' }));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('set_mcp_provider_enabled', expect.objectContaining({
        name: 'filesystem',
        targetProvider: 'codex',
        enabled: false,
      }));
    });

    // Switch to raw source mode
    await fireEvent.click(view.getByRole('button', { name: '打开源码' }));
    expect(await view.findByText('显示并编辑')).toBeTruthy();
  });

  it('creates a unified MCP server deployed across selected Agents', async () => {
    const lib = makeLibrary();
    const afterCreate = makeLibrary();
    afterCreate.items.push({
      key: 'mcp:context7',
      name: 'context7',
      inCentral: true,
      enabled: true,
      hasDivergence: false,
      canonical: {
        name: 'context7',
        transport: 'http',
        command: null,
        args: [],
        url: 'https://mcp.context7.com/mcp',
        env: {},
        headers: {},
        cwd: null,
        enabled: true,
      },
      deployments: [],
    });

    vi.mocked(invoke).mockResolvedValueOnce(lib).mockResolvedValueOnce(afterCreate);

    const view = render(McpConfigPage, { props: { runtimeAvailable: true } });
    expect(await view.findByText('filesystem')).toBeTruthy();

    await fireEvent.click(view.getByRole('button', { name: '添加 MCP' }));
    await fireEvent.input(view.getByLabelText('服务器名称'), { target: { value: 'context7' } });
    await fireEvent.click(view.getByRole('button', { name: '远端 HTTP' }));
    await fireEvent.input(view.getByLabelText('服务地址（URL）'), {
      target: { value: 'https://mcp.context7.com/mcp' },
    });
    await fireEvent.click(view.getByRole('button', { name: '保存并部署' }));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'save_mcp_library_server',
        expect.objectContaining({
          originalName: null,
          targetProviders: ['codex', 'claude', 'antigravity'],
          saveToCentral: true,
          entry: expect.objectContaining({
            name: 'context7',
            transport: 'http',
            url: 'https://mcp.context7.com/mcp',
          }),
        }),
      );
    });
    expect(await view.findByText('context7')).toBeTruthy();
  });

  it('edits a divergent provider independently without overwriting other tools', async () => {
    const lib = makeLibrary();
    lib.items.push({
      key: 'mcp:magpie-memory',
      name: 'magpie-memory',
      inCentral: false,
      enabled: true,
      hasDivergence: true,
      canonical: {
        name: 'magpie-memory',
        transport: 'http',
        command: null,
        args: [],
        url: 'http://127.0.0.1:3425/mcp/run/magpie-memory',
        env: {},
        headers: {},
        cwd: null,
        enabled: true,
      },
      deployments: [
        {
          provider: 'codex',
          name: 'magpie-memory',
          enabled: true,
          transport: 'http',
          differsFromCanonical: false,
          entry: {
            name: 'magpie-memory',
            transport: 'http',
            command: null,
            args: [],
            url: 'http://127.0.0.1:3425/mcp/run/magpie-memory',
            env: {},
            headers: {},
            cwd: null,
            enabled: true,
          },
        },
        {
          provider: 'claude',
          name: 'magpie-memory',
          enabled: true,
          transport: 'stdio',
          differsFromCanonical: true,
          entry: {
            name: 'magpie-memory',
            transport: 'stdio',
            command: 'magpie.exe',
            args: ['mcp', 'memory'],
            url: null,
            env: {},
            headers: {},
            cwd: null,
            enabled: true,
          },
        },
      ],
    });

    const afterSingleSave = makeLibrary();
    afterSingleSave.items.push({
      ...lib.items[1],
      deployments: [
        lib.items[1].deployments[0],
        {
          ...lib.items[1].deployments[1],
          entry: {
            ...lib.items[1].deployments[1].entry,
            command: 'magpie-custom.exe',
          },
        },
      ],
    });

    vi.mocked(invoke).mockResolvedValueOnce(lib).mockResolvedValueOnce(afterSingleSave);

    const view = render(McpConfigPage, { props: { runtimeAvailable: true } });
    expect(await view.findByText('magpie-memory')).toBeTruthy();

    // Open edit dialog for divergent server
    await fireEvent.click(view.getByText('magpie-memory'));
    expect(await view.findByText('编辑 MCP：magpie-memory')).toBeTruthy();

    // Click 单独修改 on Claude's divergent chip
    await fireEvent.click(view.getByRole('button', { name: '单独修改' }));
    const cmdInput = (await view.findByLabelText('启动命令')) as HTMLInputElement;
    expect(cmdInput.value).toBe('magpie.exe');

    await fireEvent.input(cmdInput, { target: { value: 'magpie-custom.exe' } });
    await fireEvent.click(view.getByRole('button', { name: '仅保存 Claude' }));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'save_mcp_provider_server',
        expect.objectContaining({
          targetProvider: 'claude',
          originalName: 'magpie-memory',
          entry: expect.objectContaining({
            name: 'magpie-memory',
            transport: 'stdio',
            command: 'magpie-custom.exe',
            args: ['mcp', 'memory'],
          }),
        }),
      );
    });
    expect(invoke).not.toHaveBeenCalledWith('save_mcp_library_server', expect.anything());
  });

  it('toggles Claude Desktop MCP independently from Claude Code CLI', async () => {
    const lib = makeLibrary();
    lib.providers.splice(2, 0, {
      provider: 'claude-desktop',
      installed: true,
      ready: true,
      path: 'C:/Users/demo/AppData/Local/Packages/Claude_demo/LocalCache/Local/Claude-3p/claude_desktop_config.json',
      format: 'JSON',
      revision: 'r-claude-desktop',
      error: null,
    });
    const afterEnable = makeLibrary();
    afterEnable.providers.splice(2, 0, {
      provider: 'claude-desktop',
      installed: true,
      ready: true,
      path: 'C:/Users/demo/AppData/Local/Packages/Claude_demo/LocalCache/Local/Claude-3p/claude_desktop_config.json',
      format: 'JSON',
      revision: 'r-claude-desktop',
      error: null,
    });
    afterEnable.items[0].deployments.push({
      provider: 'claude-desktop',
      name: 'filesystem',
      enabled: true,
      transport: 'stdio',
      differsFromCanonical: false,
      entry: { ...afterEnable.items[0].canonical },
    });

    vi.mocked(invoke).mockResolvedValueOnce(lib).mockResolvedValueOnce(afterEnable);

    const view = render(McpConfigPage, { props: { runtimeAvailable: true } });
    expect(await view.findByText('filesystem')).toBeTruthy();

    const desktopChip = view.getByTitle('Claude Desktop：未配置 · 点击部署并启用');
    await fireEvent.click(desktopChip);

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'set_mcp_provider_enabled',
        expect.objectContaining({
          name: 'filesystem',
          targetProvider: 'claude-desktop',
          enabled: true,
        }),
      );
    });
    expect(await view.findByText('已启用 2/3 工具')).toBeTruthy();
  });
});
