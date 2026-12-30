import type { Provider } from './agentCustomizationEntries';

export type McpProvider = Provider | 'claude-desktop';
export type McpTransport = 'stdio' | 'http' | 'sse' | 'streamable-http';

export interface McpServerEntry {
  name: string;
  transport: McpTransport | string;
  command: string | null;
  args: string[];
  url: string | null;
  env: Record<string, string>;
  headers: Record<string, string>;
  cwd: string | null;
  enabled: boolean;
  hasExtraFields?: boolean;
}

export interface McpView {
  path: string;
  format: 'TOML' | 'JSON';
  draft: string;
  revision: string;
  servers: McpServerEntry[];
}

export interface McpProviderStatus {
  provider: McpProvider;
  installed: boolean;
  ready: boolean;
  path: string;
  format: 'TOML' | 'JSON' | string;
  revision: string | null;
  error: string | null;
}

export interface McpDeployment {
  provider: McpProvider;
  name: string;
  enabled: boolean;
  transport: string;
  entry: McpServerEntry;
  differsFromCanonical: boolean;
}

export interface McpLibraryItem {
  key: string;
  name: string;
  canonical: McpServerEntry;
  inCentral: boolean;
  enabled: boolean;
  hasDivergence: boolean;
  deployments: McpDeployment[];
}

export interface McpLibrary {
  centralPath: string;
  items: McpLibraryItem[];
  providers: McpProviderStatus[];
}

export interface McpBatchImportResult {
  library: McpLibrary;
  importedNames: string[];
  skippedNames: string[];
}

export type McpViewMode = 'grid' | 'list';
export type McpStatusFilter = 'all' | 'enabled' | 'disabled';
export type McpTransportFilter = 'all' | 'stdio' | 'http' | 'sse';

export interface McpFilterState {
  query: string;
  status: McpStatusFilter;
  transport: McpTransportFilter;
  onlyDivergent: boolean;
  provider: 'all' | McpProvider;
}

export type McpManagement = Map<string, boolean>;

const MCP_MANAGEMENT_STORAGE_KEY = 'tokenscope.mcpManagement.v1';

export interface KvRow {
  key: string;
  value: string;
  reveal?: boolean;
}

export interface McpFormDraft {
  name: string;
  transport: 'stdio' | 'http' | 'sse';
  command: string;
  args: string[];
  url: string;
  cwd: string;
  env: KvRow[];
  headers: KvRow[];
  enabled: boolean;
}

const DEEPSEEK_NAME_RE = /^[A-Za-z0-9_-]{1,32}$/;

export function createEmptyFormDraft(transport: 'stdio' | 'http' | 'sse' = 'stdio'): McpFormDraft {
  return {
    name: '',
    transport,
    command: '',
    args: [],
    url: '',
    cwd: '',
    env: [],
    headers: [],
    enabled: true,
  };
}

export function entryToFormDraft(entry: McpServerEntry): McpFormDraft {
  const transport: 'stdio' | 'http' | 'sse' =
    entry.transport === 'sse'
      ? 'sse'
      : entry.transport === 'http' || entry.transport === 'streamable-http'
        ? 'http'
        : 'stdio';
  return {
    name: entry.name,
    transport,
    command: entry.command ?? '',
    args: [...entry.args],
    url: entry.url ?? '',
    cwd: entry.cwd ?? '',
    env: Object.entries(entry.env ?? {}).map(([key, value]) => ({ key, value, reveal: false })),
    headers: Object.entries(entry.headers ?? {}).map(([key, value]) => ({ key, value, reveal: false })),
    enabled: entry.enabled !== false,
  };
}

export function formDraftToEntry(
  draft: McpFormDraft,
  provider: McpProvider | 'library' = 'library',
): McpServerEntry {
  const isRemote = draft.transport !== 'stdio';
  const transport: McpTransport = isRemote
    ? provider === 'deepseek'
      ? 'streamable-http'
      : draft.transport
    : 'stdio';
  const env: Record<string, string> = {};
  for (const row of draft.env) {
    const key = row.key.trim();
    if (key) env[key] = row.value;
  }
  const headers: Record<string, string> = {};
  for (const row of draft.headers) {
    const key = row.key.trim();
    if (key) headers[key] = row.value;
  }
  return {
    name: draft.name.trim(),
    transport,
    command: isRemote ? null : draft.command.trim() || null,
    args: isRemote ? [] : draft.args.map((a) => a.trim()).filter(Boolean),
    url: isRemote ? draft.url.trim() || null : null,
    env: isRemote ? {} : env,
    headers: isRemote ? headers : {},
    cwd: isRemote ? null : draft.cwd.trim() || null,
    enabled: draft.enabled,
  };
}

export function validateUnifiedFormDraft(
  draft: McpFormDraft,
  targetProviders: readonly McpProvider[],
  existingNames: string[],
  originalName: string | null,
): string | null {
  const name = draft.name.trim();
  if (!name) return '请填写服务器名称';
  if (name.length > 128 || /\s/.test(name)) {
    return '服务器名称不能包含空白字符，且长度不超过 128';
  }
  if (targetProviders.includes('deepseek') && !DEEPSEEK_NAME_RE.test(name)) {
    return 'DeepSeek 服务器名称仅允许 1–32 个英文字母、数字、下划线或连字符';
  }
  const normalizedOriginal = originalName?.trim().toLowerCase() ?? null;
  if (
    name.toLowerCase() !== normalizedOriginal &&
    existingNames.some((existing) => existing.toLowerCase() === name.toLowerCase())
  ) {
    return `已存在同名 MCP 服务器：${name}`;
  }
  if (draft.transport === 'stdio') {
    if (!draft.command.trim()) return '请填写启动命令（如 npx、uvx、node）';
    for (const row of draft.env) {
      const k = row.key.trim();
      if (!k) continue;
      if (k.includes('=') || /\s/.test(k)) return `环境变量名无效：${k}`;
    }
  } else {
    if (targetProviders.includes('deepseek') && draft.transport === 'sse') {
      return 'DeepSeek 仅支持 stdio 或 HTTP (streamable-http)';
    }
    const url = draft.url.trim();
    if (!url) return '请填写远端服务地址（URL）';
    if (!/^https?:\/\/\S+$/.test(url)) {
      return '服务地址必须是以 http:// 或 https:// 开头的有效 URL';
    }
    for (const row of draft.headers) {
      const k = row.key.trim();
      if (!k) continue;
      if (/\s/.test(k)) return `请求头名称无效：${k}`;
    }
  }
  return null;
}

export function validateFormDraft(
  draft: McpFormDraft,
  provider: McpProvider,
  existingNames: string[],
  originalName: string | null,
): string | null {
  return validateUnifiedFormDraft(draft, [provider], existingNames, originalName);
}

export function formatServerSummary(entry: McpServerEntry): string {
  if (entry.transport !== 'stdio' && entry.url) {
    return entry.url;
  }
  const parts = [entry.command ?? '', ...entry.args].filter(Boolean);
  return parts.join(' ') || '未配置命令或地址';
}

export function transportBadgeLabel(transport: string): string {
  if (transport === 'streamable-http' || transport === 'http') return 'HTTP';
  if (transport === 'sse') return 'SSE';
  return 'STDIO';
}

function objectToFormDraft(name: string, config: Record<string, unknown>): McpFormDraft {
  const command = typeof config.command === 'string' ? config.command.trim() : '';
  const url =
    typeof config.url === 'string'
      ? config.url.trim()
      : typeof config.serverUrl === 'string'
        ? config.serverUrl.trim()
        : '';
  const rawTransport =
    typeof config.transport === 'string'
      ? config.transport
      : typeof config.type === 'string'
        ? config.type
        : '';
  const transport: 'stdio' | 'http' | 'sse' =
    rawTransport === 'sse'
      ? 'sse'
      : rawTransport === 'http' || rawTransport === 'streamable-http' || (url && !command)
        ? 'http'
        : 'stdio';

  const args = Array.isArray(config.args)
    ? config.args.filter((item): item is string => typeof item === 'string')
    : [];
  const cwd = typeof config.cwd === 'string' ? config.cwd.trim() : '';
  const env: KvRow[] =
    config.env && typeof config.env === 'object' && !Array.isArray(config.env)
      ? Object.entries(config.env as Record<string, unknown>)
          .filter(([, v]) => typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean')
          .map(([key, v]) => ({ key, value: String(v), reveal: false }))
      : [];
  const headers: KvRow[] =
    config.headers && typeof config.headers === 'object' && !Array.isArray(config.headers)
      ? Object.entries(config.headers as Record<string, unknown>)
          .filter(([, v]) => typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean')
          .map(([key, v]) => ({ key, value: String(v), reveal: false }))
      : [];
  const enabled =
    typeof config.enabled === 'boolean'
      ? config.enabled
      : typeof config.disabled === 'boolean'
        ? !config.disabled
        : true;

  return {
    name,
    transport,
    command,
    args,
    url,
    cwd,
    env,
    headers,
    enabled,
  };
}

export function parseMcpJsonBundle(
  raw: string,
): { items: McpFormDraft[] } | { error: string } {
  const trimmed = raw.trim();
  if (!trimmed) return { error: '请先粘贴 JSON 配置片段' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return { error: 'JSON 格式无效，请检查引号或逗号' };
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { error: '请粘贴 JSON 对象（如 mcpServers 或单个服务器配置）' };
  }

  const root = parsed as Record<string, unknown>;
  const isServerConfig = (obj: Record<string, unknown>) =>
    typeof obj.command === 'string' ||
    typeof obj.url === 'string' ||
    typeof obj.serverUrl === 'string' ||
    Array.isArray(obj.args);

  if (root.mcpServers && typeof root.mcpServers === 'object' && !Array.isArray(root.mcpServers)) {
    const entries = Object.entries(root.mcpServers as Record<string, unknown>).filter(
      ([, v]) => v && typeof v === 'object' && !Array.isArray(v),
    );
    if (entries.length === 0) return { error: 'mcpServers 中未找到有效的服务器对象' };
    return {
      items: entries.map(([name, cfg]) =>
        objectToFormDraft(name, cfg as Record<string, unknown>),
      ),
    };
  }

  if (isServerConfig(root)) {
    return { items: [objectToFormDraft('', root)] };
  }

  const entries = Object.entries(root).filter(
    ([, v]) => v && typeof v === 'object' && !Array.isArray(v) && isServerConfig(v as Record<string, unknown>),
  );
  if (entries.length > 0) {
    return {
      items: entries.map(([name, cfg]) =>
        objectToFormDraft(name, cfg as Record<string, unknown>),
      ),
    };
  }

  return { error: '未识别到 command 或 url 字段，请检查 JSON 结构' };
}

export function parseMcpJsonSnippet(
  raw: string,
): { draft: McpFormDraft; extraCount: number } | { error: string } {
  const parsed = parseMcpJsonBundle(raw);
  if ('error' in parsed) return parsed;
  return {
    draft: parsed.items[0],
    extraCount: Math.max(0, parsed.items.length - 1),
  };
}

export function getMcpDeployment(
  item: McpLibraryItem,
  provider: McpProvider,
): McpDeployment | undefined {
  return item.deployments.find((d) => d.provider === provider);
}

export function isMcpProviderDeployed(item: McpLibraryItem, provider: McpProvider): boolean {
  return item.deployments.some((d) => d.provider === provider);
}

export function isMcpProviderEnabled(item: McpLibraryItem, provider: McpProvider): boolean {
  return item.deployments.some((d) => d.provider === provider && d.enabled);
}

export function isMcpEnabledInScope(
  item: McpLibraryItem,
  providerScope: 'all' | McpProvider,
): boolean {
  if (providerScope === 'all') return item.enabled;
  return isMcpProviderEnabled(item, providerScope);
}

export function canonicalTransportKind(transport: string): 'stdio' | 'http' | 'sse' {
  if (transport === 'sse') return 'sse';
  if (transport === 'http' || transport === 'streamable-http') return 'http';
  return 'stdio';
}

export function filterMcpItems(
  items: McpLibraryItem[],
  filter: McpFilterState,
): McpLibraryItem[] {
  const q = filter.query.trim().toLowerCase();
  return items.filter((item) => {
    if (filter.provider !== 'all') {
      const deployed = isMcpProviderDeployed(item, filter.provider);
      const enabledInProvider = isMcpProviderEnabled(item, filter.provider);
      if (filter.status === 'enabled' && !enabledInProvider) return false;
      if (filter.status === 'disabled' && (!deployed || enabledInProvider)) {
        // When scoped to a provider and filtering "disabled", show disabled or undeployed?
        // Only hide ones that are enabled in this provider so user can toggle/deploy them cleanly.
        if (enabledInProvider) return false;
      }
    } else {
      if (filter.status === 'enabled' && !item.enabled) return false;
      if (filter.status === 'disabled' && item.enabled) return false;
    }

    if (filter.transport !== 'all') {
      if (canonicalTransportKind(item.canonical.transport) !== filter.transport) {
        return false;
      }
    }

    if (filter.onlyDivergent && !item.hasDivergence) {
      return false;
    }

    if (q) {
      const haystack = [
        item.name,
        item.canonical.command ?? '',
        ...item.canonical.args,
        item.canonical.url ?? '',
        item.canonical.cwd ?? '',
        ...item.deployments.map((d) => `${d.provider} ${d.entry.command ?? ''} ${d.entry.url ?? ''}`),
      ]
        .join(' ')
        .toLowerCase();
      if (!haystack.includes(q)) return false;
    }

    return true;
  });
}

export function serverEntryToJsonSnippet(entry: McpServerEntry): string {
  const body: Record<string, unknown> = {};
  if (canonicalTransportKind(entry.transport) === 'stdio') {
    if (entry.command) body.command = entry.command;
    if (entry.args.length > 0) body.args = entry.args;
    if (entry.cwd) body.cwd = entry.cwd;
    if (Object.keys(entry.env ?? {}).length > 0) body.env = entry.env;
  } else {
    body.type = entry.transport === 'sse' ? 'sse' : 'http';
    if (entry.url) body.url = entry.url;
    if (Object.keys(entry.headers ?? {}).length > 0) body.headers = entry.headers;
  }
  return JSON.stringify({ mcpServers: { [entry.name]: body } }, null, 2);
}

export function readMcpManagement(): McpManagement {
  try {
    const raw = localStorage.getItem(MCP_MANAGEMENT_STORAGE_KEY);
    if (!raw) return new Map();
    const parsed: unknown = JSON.parse(raw);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return new Map(
        Object.entries(parsed).filter(
          (entry): entry is [string, boolean] =>
            entry[0].startsWith('mcp:') && typeof entry[1] === 'boolean',
        ),
      );
    }
  } catch {
    // ignore storage parse failures
  }
  return new Map();
}

export function saveMcpManagement(management: McpManagement): void {
  localStorage.setItem(
    MCP_MANAGEMENT_STORAGE_KEY,
    JSON.stringify(Object.fromEntries(management)),
  );
}

export function isMcpManaged(item: McpLibraryItem, management: McpManagement): boolean {
  return management.get(item.key) ?? true;
}
