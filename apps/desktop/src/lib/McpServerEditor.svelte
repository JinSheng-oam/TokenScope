<script lang="ts">
  import { ALL_MCP_PROVIDERS, MCP_PROVIDER_BADGE_MAP } from './providerBadges';
  import { confirmDialog } from './dialogStore';
  import { icons } from './icons';
  import {
    createEmptyFormDraft,
    entryToFormDraft,
    formatServerSummary,
    formDraftToEntry,
    getMcpDeployment,
    parseMcpJsonBundle,
    parseMcpJsonSnippet,
    transportBadgeLabel,
    validateUnifiedFormDraft,
    type McpFormDraft,
    type McpLibraryItem,
    type McpProvider,
    type McpProviderStatus,
    type McpServerEntry,
  } from './mcpForm';

  export let mode: 'create' | 'edit' | 'batch-import';
  export let editingItem: McpLibraryItem | null = null;
  export let existingNames: string[] = [];
  export let allItems: readonly McpLibraryItem[] = [];
  export let providerStatuses: readonly McpProviderStatus[] = [];
  export let defaultTargetProviders: McpProvider[] = [];
  export let initialEditScope: 'unified' | McpProvider = 'unified';
  export let busy = false;
  export let dirty = false;
  export let error = '';
  export let onSaveSingle: (payload: {
    originalName: string | null;
    entry: McpServerEntry;
    targetProviders: McpProvider[];
    removeFromProviders: McpProvider[];
    providerStates: Record<string, boolean>;
    saveToCentral: boolean;
  }) => Promise<void>;
  export let onSaveProvider:
    | ((payload: {
        targetProvider: McpProvider;
        originalName: string | null;
        entry: McpServerEntry;
      }) => Promise<void>)
    | undefined = undefined;
  export let onImportBatch: (payload: {
    entries: McpServerEntry[];
    targetProviders: McpProvider[];
    saveToCentral: boolean;
    overwriteExisting: boolean;
  }) => Promise<void>;
  export let onDeleteSingle:
    | ((item: McpLibraryItem, targetProvider?: McpProvider) => Promise<void>)
    | undefined = undefined;
  export let onCancel: () => void = () => {};

  $: readyProviders = providerStatuses.filter((s) => s.ready).map((s) => s.provider);

  let editScope: 'unified' | McpProvider = 'unified';
  let form: McpFormDraft = createEmptyFormDraft('stdio');
  let selectedProviders = new Set<McpProvider>();
  let providerEnabledStates: Record<string, boolean> = {};
  let saveToCentral = true;
  let initialSnapshot = '';
  let initializedKey = '';

  let showJsonImport = false;
  let jsonSnippet = '';
  let snippetNotice = '';

  // Batch JSON import state
  let batchRawJson = '';
  let overwriteExisting = false;
  $: parsedBatch = batchRawJson.trim() ? parseMcpJsonBundle(batchRawJson) : null;
  $: parsedBatchItems = parsedBatch && 'items' in parsedBatch ? parsedBatch.items : [];
  $: parsedBatchError = parsedBatch && 'error' in parsedBatch ? parsedBatch.error : '';

  function buildScopeSnapshot(
    scope: 'unified' | McpProvider,
    draft: McpFormDraft,
    targets: Set<McpProvider>,
    states: Record<string, boolean>,
    central: boolean,
  ): string {
    if (scope !== 'unified') {
      return JSON.stringify({ scope, form: draft });
    }
    return JSON.stringify({
      scope,
      form: draft,
      selectedProviders: [...targets].sort(),
      providerEnabledStates: states,
      saveToCentral: central,
    });
  }

  function applyUnifiedStateFromItem(item: McpLibraryItem) {
    form = entryToFormDraft(item.canonical);
    const deployed = item.deployments.map((d) => d.provider);
    selectedProviders = new Set(deployed);
    const states: Record<string, boolean> = {};
    for (const p of readyProviders) {
      const dep = getMcpDeployment(item, p);
      states[p] = dep ? dep.enabled : form.enabled;
    }
    providerEnabledStates = states;
    saveToCentral = item.inCentral || deployed.length === 0;
  }

  function applyScopeState(scope: 'unified' | McpProvider, item: McpLibraryItem) {
    editScope = scope;
    snippetNotice = '';
    error = '';
    if (scope === 'unified') {
      applyUnifiedStateFromItem(item);
    } else {
      const dep = getMcpDeployment(item, scope);
      form = dep
        ? entryToFormDraft(dep.entry)
        : { ...entryToFormDraft(item.canonical), enabled: true };
    }
    initialSnapshot = buildScopeSnapshot(
      editScope,
      form,
      selectedProviders,
      providerEnabledStates,
      saveToCentral,
    );
  }

  function syncFromProps() {
    const scopeKey = mode === 'edit' ? initialEditScope : defaultTargetProviders.join(',');
    const nextKey = `${mode}:${editingItem?.key ?? 'new'}:${scopeKey}`;
    if (nextKey === initializedKey) return;
    initializedKey = nextKey;
    snippetNotice = '';
    showJsonImport = false;
    jsonSnippet = '';
    batchRawJson = '';

    if (mode === 'edit' && editingItem) {
      const resolvedScope: 'unified' | McpProvider =
        initialEditScope !== 'unified' && readyProviders.includes(initialEditScope)
          ? initialEditScope
          : 'unified';
      applyScopeState(resolvedScope, editingItem);
      return;
    }

    editScope = 'unified';
    form = createEmptyFormDraft('stdio');
    const initial =
      defaultTargetProviders.length > 0
        ? defaultTargetProviders.filter((p) => readyProviders.includes(p))
        : readyProviders;
    selectedProviders = new Set(initial);
    const states: Record<string, boolean> = {};
    for (const p of readyProviders) {
      states[p] = true;
    }
    providerEnabledStates = states;
    saveToCentral = true;

    initialSnapshot = buildScopeSnapshot(
      editScope,
      form,
      selectedProviders,
      providerEnabledStates,
      saveToCentral,
    );
  }

  $: mode, editingItem, readyProviders, initialEditScope, syncFromProps();

  $: editingProvider =
    mode === 'edit' && editScope !== 'unified' ? (editScope as McpProvider) : null;
  $: activeProviderDeployment =
    editingItem && editingProvider ? getMcpDeployment(editingItem, editingProvider) : undefined;
  $: activeTargetProviders = readyProviders.filter((p) => selectedProviders.has(p));
  $: effectiveTargetProviders = editingProvider ? [editingProvider] : activeTargetProviders;
  $: allTargetsSelected =
    readyProviders.length > 0 && activeTargetProviders.length === readyProviders.length;

  $: dirty =
    mode === 'batch-import'
      ? batchRawJson.trim().length > 0
      : buildScopeSnapshot(
          editScope,
          form,
          selectedProviders,
          providerEnabledStates,
          saveToCentral,
        ) !== initialSnapshot;

  function statusFor(provider: McpProvider): McpProviderStatus | undefined {
    return providerStatuses.find((s) => s.provider === provider);
  }

  function toggleTargetProvider(provider: McpProvider) {
    if (!readyProviders.includes(provider)) return;
    const next = new Set(selectedProviders);
    if (next.has(provider)) {
      next.delete(provider);
    } else {
      next.add(provider);
      if (providerEnabledStates[provider] === undefined) {
        providerEnabledStates = { ...providerEnabledStates, [provider]: form.enabled };
      }
    }
    selectedProviders = next;
  }

  function toggleAllTargets() {
    if (allTargetsSelected) {
      selectedProviders = new Set();
    } else {
      selectedProviders = new Set(readyProviders);
    }
  }

  function toggleProviderState(provider: McpProvider) {
    providerEnabledStates = {
      ...providerEnabledStates,
      [provider]: !providerEnabledStates[provider],
    };
  }

  function applyCommandPreset(cmd: string, defaultArgs: string[]) {
    form = {
      ...form,
      command: cmd,
      args: form.args.length > 0 ? form.args : [...defaultArgs],
    };
  }

  function addArg() {
    form = { ...form, args: [...form.args, ''] };
  }

  function updateArg(index: number, value: string) {
    const next = [...form.args];
    next[index] = value;
    form = { ...form, args: next };
  }

  function removeArg(index: number) {
    form = { ...form, args: form.args.filter((_, i) => i !== index) };
  }

  function addKv(field: 'env' | 'headers') {
    form = { ...form, [field]: [...form[field], { key: '', value: '', reveal: false }] };
  }

  function updateKv(field: 'env' | 'headers', index: number, prop: 'key' | 'value', value: string) {
    const next = form[field].map((row, i) => (i === index ? { ...row, [prop]: value } : row));
    form = { ...form, [field]: next };
  }

  function toggleKvReveal(field: 'env' | 'headers', index: number) {
    const next = form[field].map((row, i) => (i === index ? { ...row, reveal: !row.reveal } : row));
    form = { ...form, [field]: next };
  }

  function removeKv(field: 'env' | 'headers', index: number) {
    form = { ...form, [field]: form[field].filter((_, i) => i !== index) };
  }

  function handleImportSnippet() {
    error = '';
    snippetNotice = '';
    const parsed = parseMcpJsonSnippet(jsonSnippet);
    if ('error' in parsed) {
      error = parsed.error;
      return;
    }
    form = {
      ...parsed.draft,
      name: parsed.draft.name || form.name,
    };
    showJsonImport = false;
    jsonSnippet = '';
    snippetNotice =
      parsed.extraCount > 0
        ? `已填充首个配置（片段共含 ${parsed.extraCount + 1} 个，如需全部导入请使用「批量导入」）。`
        : '已解析并填充表单，请核对后保存。';
  }

  async function switchEditScope(nextScope: 'unified' | McpProvider) {
    if (mode !== 'edit' || !editingItem || nextScope === editScope || busy) return;
    if (nextScope !== 'unified' && !readyProviders.includes(nextScope)) return;
    if (dirty) {
      const ok = await confirmDialog({
        title: '切换编辑范围',
        message: '当前表单有未保存修改，切换范围将丢弃未保存修改并载入目标配置，确定继续？',
        confirmText: '切换范围',
      });
      if (!ok) return;
    }
    applyScopeState(nextScope, editingItem);
  }

  function applyCurrentAsUnifiedTemplate() {
    if (!editingItem || !editingProvider || busy) return;
    const promotedForm: McpFormDraft = {
      ...form,
      args: [...form.args],
      env: form.env.map((row) => ({ ...row })),
      headers: form.headers.map((row) => ({ ...row })),
    };
    const sourceLabel = MCP_PROVIDER_BADGE_MAP[editingProvider].label;
    applyScopeState('unified', editingItem);
    form = { ...promotedForm, name: editingItem.name };
    snippetNotice = `已将 ${sourceLabel} 的配置填入统一表单，确认同步目标后点击「保存并同步」即可统一覆盖。`;
  }

  async function handleSubmitSingle() {
    error = '';
    if (mode === 'edit' && editingItem && editingProvider && onSaveProvider) {
      const scopedExisting =
        allItems.length > 0
          ? allItems
              .filter((item) => getMcpDeployment(item, editingProvider) !== undefined)
              .map((item) => item.name)
          : [];
      const validationError = validateUnifiedFormDraft(
        form,
        [editingProvider],
        scopedExisting,
        activeProviderDeployment?.name ?? null,
      );
      if (validationError) {
        error = validationError;
        return;
      }
      const entry = formDraftToEntry(form, editingProvider);
      await onSaveProvider({
        targetProvider: editingProvider,
        originalName: activeProviderDeployment?.name ?? null,
        entry,
      });
      return;
    }

    if (!saveToCentral && activeTargetProviders.length === 0) {
      error = '请至少选择一个目标工具，或勾选「保存到统一库」。';
      return;
    }
    const validationError = validateUnifiedFormDraft(
      form,
      activeTargetProviders,
      existingNames,
      editingItem?.name ?? null,
    );
    if (validationError) {
      error = validationError;
      return;
    }

    const entry = formDraftToEntry(form, 'library');
    const previouslyDeployed = editingItem
      ? editingItem.deployments.map((d) => d.provider)
      : [];
    const removeFromProviders = previouslyDeployed.filter(
      (p) => !activeTargetProviders.includes(p),
    );
    const statesToApply: Record<string, boolean> = {};
    for (const p of activeTargetProviders) {
      statesToApply[p] =
        mode === 'edit' && editingItem
          ? (providerEnabledStates[p] ?? entry.enabled)
          : entry.enabled;
    }

    await onSaveSingle({
      originalName: editingItem?.name ?? null,
      entry,
      targetProviders: activeTargetProviders,
      removeFromProviders,
      providerStates: statesToApply,
      saveToCentral,
    });
  }

  async function handleSubmitBatch() {
    error = '';
    if (!parsedBatchItems.length) {
      error = parsedBatchError || '请先粘贴包含服务器配置的 JSON 片段';
      return;
    }
    if (!saveToCentral && activeTargetProviders.length === 0) {
      error = '请至少选择一个目标工具，或勾选「保存到统一库」。';
      return;
    }
    const seen = new Set<string>();
    const entries: McpServerEntry[] = [];
    for (const draft of parsedBatchItems) {
      const normalized = draft.name.trim();
      if (!normalized) {
        error = '批量 JSON 中的每个服务器都需要包含名称键名';
        return;
      }
      if (seen.has(normalized.toLowerCase())) {
        error = `JSON 片段中存在重复服务器名称：${normalized}`;
        return;
      }
      seen.add(normalized.toLowerCase());
      const vErr = validateUnifiedFormDraft(draft, activeTargetProviders, [], null);
      if (vErr) {
        error = `${normalized}: ${vErr}`;
        return;
      }
      entries.push(formDraftToEntry(draft, 'library'));
    }

    await onImportBatch({
      entries,
      targetProviders: activeTargetProviders,
      saveToCentral,
      overwriteExisting,
    });
  }
</script>

<div class="editor-card">
  <div class="editor-header">
    <div class="editor-title-row">
      <button type="button" class="btn-back" disabled={busy} onclick={onCancel}>
        ← 返回列表
      </button>
      <strong>
        {mode === 'batch-import'
          ? '批量导入 MCP 服务器'
          : editingItem
            ? `编辑 MCP：${editingItem.name}`
            : '添加 MCP 服务器'}
      </strong>
    </div>

    <div class="editor-header-right">
      {#if mode !== 'batch-import'}
        <button
          type="button"
          class="btn-link"
          disabled={busy}
          onclick={() => {
            showJsonImport = !showJsonImport;
            error = '';
          }}
        >
          {showJsonImport ? '收起 JSON 填充' : '从 JSON 片段填充'}
        </button>
      {/if}
      {#if mode === 'edit' && editingItem && onDeleteSingle}
        {@const canRemoveSingleOnly =
          Boolean(editingProvider && activeProviderDeployment) &&
          (editingItem.inCentral || editingItem.deployments.length > 1)}
        <button
          type="button"
          class="btn-danger-ghost"
          disabled={busy}
          onclick={() => {
            if (!editingItem) return;
            void onDeleteSingle?.(editingItem, canRemoveSingleOnly && editingProvider ? editingProvider : undefined);
          }}
        >
          {@html icons.trash}
          <span>
            {canRemoveSingleOnly && editingProvider
              ? `从 ${MCP_PROVIDER_BADGE_MAP[editingProvider].shortLabel} 移除`
              : '删除'}
          </span>
        </button>
      {/if}
    </div>
  </div>

  <!-- Target Agent Deployment Selector / Edit Scope Switcher -->
  <div class="target-panel">
    {#if mode === 'edit' && editingItem}
      <div class="scope-switcher-row">
        <span class="target-label">编辑范围</span>
        <div class="scope-pills" role="tablist" aria-label="选择编辑范围">
          <button
            type="button"
            role="tab"
            aria-selected={editScope === 'unified'}
            class="target-pill scope-pill all-pill"
            class:selected={editScope === 'unified'}
            disabled={busy}
            onclick={() => void switchEditScope('unified')}
          >
            <span>统一同步</span>
            {#if editingItem.hasDivergence}
              <span class="pill-note warn">含差异</span>
            {/if}
          </button>
          {#each ALL_MCP_PROVIDERS as p (p.id)}
            {@const st = statusFor(p.id)}
            {@const ready = Boolean(st?.ready)}
            {@const dep = getMcpDeployment(editingItem, p.id)}
            {#if ready}
              <button
                type="button"
                role="tab"
                aria-selected={editScope === p.id}
                class="target-pill scope-pill"
                class:selected={editScope === p.id}
                style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
                disabled={busy}
                title={dep?.differsFromCanonical
                  ? `单独修改 ${p.label} 的差异配置`
                  : dep
                    ? `单独修改 ${p.label} 的独立配置`
                    : `为 ${p.label} 单独部署独立配置`}
                onclick={() => void switchEditScope(p.id)}
              >
                <span class="pf-icon">{@html p.icon}</span>
                <span>{p.shortLabel}</span>
                {#if dep?.differsFromCanonical}
                  <span class="pill-note warn">有差异</span>
                {:else if !dep}
                  <span class="pill-note">未部署</span>
                {/if}
              </button>
            {/if}
          {/each}
        </div>
      </div>
    {/if}

    {#if editingProvider && editingItem}
      {@const activeInfo = MCP_PROVIDER_BADGE_MAP[editingProvider]}
      <div class="single-scope-banner">
        <div class="single-scope-info">
          <span class="pf-icon" style={`--p-color: ${activeInfo.color}`}>{@html activeInfo.icon}</span>
          <span>
            {#if activeProviderDeployment}
              <strong>仅修改 {activeInfo.label}</strong>（独立更新，不影响其他工具或统一库）
            {:else}
              <strong>为 {activeInfo.label} 单独配置</strong>（保存后仅部署到此工具）
            {/if}
          </span>
          {#if activeProviderDeployment?.entry.hasExtraFields}
            <span class="pill-note">将保留特有字段</span>
          {/if}
        </div>

        <div class="single-scope-controls">
          <label class="central-check">
            <input type="checkbox" bind:checked={form.enabled} disabled={busy} />
            <span>在 {activeInfo.shortLabel} 中启用</span>
          </label>
          <button
            type="button"
            class="btn-link"
            disabled={busy}
            onclick={applyCurrentAsUnifiedTemplate}
            title="将此配置填入统一同步表单，随后可同步至多个工具"
          >
            设为统一配置
          </button>
        </div>
      </div>
    {:else}
      <div class="target-panel-head">
        <span class="target-label">同步部署到 Agent</span>
        <label class="central-check">
          <input type="checkbox" bind:checked={saveToCentral} disabled={busy} />
          <span>保存到统一库（停用或取消部署后保留模板）</span>
        </label>
      </div>

      <div class="target-pills">
        {#if readyProviders.length > 1}
          <button
            type="button"
            class="target-pill all-pill"
            class:selected={allTargetsSelected}
            aria-pressed={allTargetsSelected}
            disabled={busy}
            onclick={toggleAllTargets}
          >
            {allTargetsSelected ? '取消全选' : `全部选择 (${readyProviders.length})`}
          </button>
        {/if}
        {#each ALL_MCP_PROVIDERS as p (p.id)}
          {@const st = statusFor(p.id)}
          {@const ready = Boolean(st?.ready)}
          {@const selected = selectedProviders.has(p.id)}
          {@const existingDep = editingItem ? getMcpDeployment(editingItem, p.id) : undefined}
          <button
            type="button"
            class="target-pill"
            class:selected={ready && selected}
            style={`--p-color: ${p.color}; --p-bg: ${p.bg}`}
            disabled={busy || !ready}
            aria-pressed={ready && selected}
            title={!ready
              ? `${p.label}：${st?.error || (st?.installed ? '未初始化' : '未安装')}`
              : selected
                ? `已选择同步到 ${p.label}（点击取消部署）`
                : `点击部署到 ${p.label}`}
            onclick={() => toggleTargetProvider(p.id)}
          >
            <span class="pf-icon">{@html p.icon}</span>
            <span>{p.label}</span>
            {#if !ready}
              <span class="pill-note">{st?.installed ? '未初始化' : '未安装'}</span>
            {:else if existingDep?.differsFromCanonical}
              <span class="pill-note warn">有差异</span>
            {/if}
          </button>
        {/each}
      </div>

      {#if mode === 'edit' && editingItem && activeTargetProviders.length > 0}
        <div class="per-provider-states">
          <span class="states-label">各工具独立开关：</span>
          <div class="states-row">
            {#each activeTargetProviders as pid (pid)}
              {@const pInfo = MCP_PROVIDER_BADGE_MAP[pid]}
              {@const dep = getMcpDeployment(editingItem, pid)}
              {@const isOn = Boolean(providerEnabledStates[pid])}
              <div class="provider-state-chip" class:on={isOn}>
                <button
                  type="button"
                  class="state-toggle-btn"
                  disabled={busy}
                  onclick={() => toggleProviderState(pid)}
                  title={`切换 ${pInfo.label} 启用状态`}
                >
                  <span class="pf-icon" style={`--p-color: ${pInfo.color}`}>{@html pInfo.icon}</span>
                  <span class="state-provider-name">{pInfo.shortLabel}</span>
                  <span class="state-badge" class:on={isOn}>{isOn ? '启用' : '停用'}</span>
                </button>
                {#if dep?.differsFromCanonical}
                  <button
                    type="button"
                    class="load-variant-btn"
                    disabled={busy}
                    onclick={() => void switchEditScope(pid)}
                    title={`单独编辑 ${pInfo.label} 的差异配置，不覆盖其他工具`}
                  >
                    单独修改
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
  </div>

  {#if snippetNotice}
    <p class="snippet-notice">{snippetNotice}</p>
  {/if}

  {#if mode === 'batch-import'}
    <div class="batch-box">
      <div class="mcp-field">
        <label for="mcp-batch-json">粘贴 MCP 配置 JSON（支持 `mcpServers` 多服务器对象）</label>
        <textarea
          id="mcp-batch-json"
          class="mcp-snippet-input mono"
          bind:value={batchRawJson}
          disabled={busy}
          spellcheck="false"
          placeholder={'{\n  "mcpServers": {\n    "filesystem": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "D:/Projects"] },\n    "context7": { "type": "http", "url": "https://mcp.context7.com/mcp" }\n  }\n}'}
        ></textarea>
      </div>

      {#if parsedBatchError}
        <p class="parse-error">{parsedBatchError}</p>
      {:else if parsedBatchItems.length > 0}
        <div class="batch-preview">
          <div class="batch-preview-head">
            <strong>识别到 {parsedBatchItems.length} 个服务器</strong>
            <label class="central-check">
              <input type="checkbox" bind:checked={overwriteExisting} disabled={busy} />
              <span>覆盖同名已有配置</span>
            </label>
          </div>
          <div class="batch-preview-list">
            {#each parsedBatchItems as item, idx (`${item.name}-${idx}`)}
              {@const dup = existingNames.some((n) => n.toLowerCase() === item.name.trim().toLowerCase())}
              <div class="preview-row">
                <span class="preview-name">{item.name || '未命名'}</span>
                <span class="preview-transport">{transportBadgeLabel(item.transport)}</span>
                <span class="preview-summary mono">{formatServerSummary(formDraftToEntry(item, 'library'))}</span>
                {#if dup}
                  <span class="preview-dup" class:overwrite={overwriteExisting}>
                    {overwriteExisting ? '将覆盖' : '将跳过'}
                  </span>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div class="editor-footer">
        <button type="button" class="btn-secondary" disabled={busy} onclick={onCancel}>取消</button>
        <button
          type="button"
          class="btn-primary"
          disabled={busy || parsedBatchItems.length === 0}
          onclick={() => void handleSubmitBatch()}
        >
          {busy ? '导入中…' : `批量导入 (${parsedBatchItems.length})`}
        </button>
      </div>
    </div>
  {:else}
    <form
      class="mcp-form"
      onsubmit={(event) => {
        event.preventDefault();
        void handleSubmitSingle();
      }}
    >
      {#if showJsonImport}
        <div class="mcp-json-import">
          <textarea
            class="mcp-snippet-input mono"
            bind:value={jsonSnippet}
            disabled={busy}
            spellcheck="false"
            placeholder={'粘贴单个或 mcpServers JSON，例如：{"mcpServers":{"filesystem":{"command":"npx","args":["-y","@modelcontextprotocol/server-filesystem","/path"]}}}'}
          ></textarea>
          <div class="mcp-import-actions">
            <button
              type="button"
              class="btn-secondary"
              disabled={busy || !jsonSnippet.trim()}
              onclick={handleImportSnippet}
            >
              解析并填充表单
            </button>
          </div>
        </div>
      {/if}

      <div class="mcp-form-grid">
        <div class="mcp-field">
          <label for="unified-mcp-name">服务器名称</label>
          <input
            id="unified-mcp-name"
            type="text"
            bind:value={form.name}
            disabled={busy}
            placeholder={effectiveTargetProviders.includes('deepseek')
              ? '仅限字母、数字、_ 或 -'
              : '例如 filesystem、context7、github'}
            autocomplete="off"
            spellcheck="false"
          />
        </div>

        <div class="mcp-field">
          <span class="mcp-field-label">传输方式</span>
          <div class="mcp-transport-group" role="group" aria-label="传输方式">
            <button
              type="button"
              class="mcp-transport-btn"
              class:active={form.transport === 'stdio'}
              disabled={busy}
              onclick={() => (form = { ...form, transport: 'stdio' })}
            >
              本地进程 (STDIO)
            </button>
            <button
              type="button"
              class="mcp-transport-btn"
              class:active={form.transport === 'http'}
              disabled={busy}
              onclick={() => (form = { ...form, transport: 'http' })}
            >
              远端 HTTP
            </button>
            <button
              type="button"
              class="mcp-transport-btn"
              class:active={form.transport === 'sse'}
              disabled={busy || effectiveTargetProviders.includes('deepseek')}
              title={effectiveTargetProviders.includes('deepseek')
                ? '已选择 DeepSeek，DeepSeek 仅支持 STDIO 或 HTTP'
                : undefined}
              onclick={() => (form = { ...form, transport: 'sse' })}
            >
              SSE
            </button>
          </div>
        </div>
      </div>

      {#if form.transport === 'stdio'}
        <div class="mcp-form-grid">
          <div class="mcp-field">
            <div class="mcp-field-head">
              <label for="unified-mcp-command">启动命令</label>
              {#if !editingItem && !form.command.trim()}
                <div class="mcp-presets">
                  <button type="button" class="mcp-preset-chip" onclick={() => applyCommandPreset('npx', ['-y'])}>npx</button>
                  <button type="button" class="mcp-preset-chip" onclick={() => applyCommandPreset('uvx', [])}>uvx</button>
                  <button type="button" class="mcp-preset-chip" onclick={() => applyCommandPreset('node', [])}>node</button>
                  <button type="button" class="mcp-preset-chip" onclick={() => applyCommandPreset('python', ['-m'])}>python</button>
                </div>
              {/if}
            </div>
            <input
              id="unified-mcp-command"
              class="mono"
              type="text"
              bind:value={form.command}
              disabled={busy}
              placeholder="例如 npx、uvx、node 或可执行文件路径"
              autocomplete="off"
              spellcheck="false"
            />
          </div>

          <div class="mcp-field">
            <label for="unified-mcp-cwd">工作目录（可选）</label>
            <input
              id="unified-mcp-cwd"
              class="mono"
              type="text"
              bind:value={form.cwd}
              disabled={busy}
              placeholder="留空则使用默认目录"
              autocomplete="off"
              spellcheck="false"
            />
          </div>
        </div>

        <div class="mcp-field">
          <div class="mcp-field-head">
            <span class="mcp-field-label">命令参数（Args）</span>
            <button type="button" class="btn-link" disabled={busy} onclick={addArg}>+ 添加参数</button>
          </div>
          {#if form.args.length > 0}
            <div class="mcp-list-rows">
              {#each form.args as arg, index}
                <div class="mcp-arg-row">
                  <input
                    class="mono"
                    type="text"
                    value={arg}
                    disabled={busy}
                    placeholder={`参数 ${index + 1}`}
                    autocomplete="off"
                    spellcheck="false"
                    oninput={(event) => updateArg(index, (event.currentTarget as HTMLInputElement).value)}
                  />
                  <button
                    type="button"
                    class="btn-row-remove"
                    disabled={busy}
                    onclick={() => removeArg(index)}
                    title="移除参数"
                    aria-label="移除参数"
                  >
                    {@html icons.close}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <div class="mcp-field">
          <div class="mcp-field-head">
            <span class="mcp-field-label">环境变量（Env，仅保存在本机）</span>
            <button type="button" class="btn-link" disabled={busy} onclick={() => addKv('env')}>+ 添加变量</button>
          </div>
          {#if form.env.length > 0}
            <div class="mcp-list-rows">
              {#each form.env as row, index}
                <div class="mcp-kv-row">
                  <input
                    class="mono"
                    type="text"
                    value={row.key}
                    disabled={busy}
                    placeholder="KEY"
                    autocomplete="off"
                    spellcheck="false"
                    oninput={(event) => updateKv('env', index, 'key', (event.currentTarget as HTMLInputElement).value)}
                  />
                  <div class="mcp-secret-wrap">
                    <input
                      class="mono"
                      type={row.reveal ? 'text' : 'password'}
                      value={row.value}
                      disabled={busy}
                      placeholder="VALUE"
                      autocomplete="off"
                      spellcheck="false"
                      oninput={(event) => updateKv('env', index, 'value', (event.currentTarget as HTMLInputElement).value)}
                    />
                    <button
                      type="button"
                      class="btn-eye"
                      disabled={busy}
                      onclick={() => toggleKvReveal('env', index)}
                      title={row.reveal ? '隐藏值' : '显示值'}
                      aria-label={row.reveal ? '隐藏值' : '显示值'}
                    >
                      {@html row.reveal ? icons.eyeOff : icons.eye}
                    </button>
                  </div>
                  <button
                    type="button"
                    class="btn-row-remove"
                    disabled={busy}
                    onclick={() => removeKv('env', index)}
                    title="移除变量"
                    aria-label="移除变量"
                  >
                    {@html icons.close}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
        <div class="mcp-field">
          <label for="unified-mcp-url">服务地址（URL）</label>
          <input
            id="unified-mcp-url"
            class="mono"
            type="text"
            bind:value={form.url}
            disabled={busy}
            placeholder="https://example.com/mcp"
            autocomplete="off"
            spellcheck="false"
          />
        </div>

        <div class="mcp-field">
          <div class="mcp-field-head">
            <span class="mcp-field-label">请求头（Headers，仅保存在本机）</span>
            <button type="button" class="btn-link" disabled={busy} onclick={() => addKv('headers')}>+ 添加请求头</button>
          </div>
          {#if form.headers.length > 0}
            <div class="mcp-list-rows">
              {#each form.headers as row, index}
                <div class="mcp-kv-row">
                  <input
                    class="mono"
                    type="text"
                    value={row.key}
                    disabled={busy}
                    placeholder="Authorization"
                    autocomplete="off"
                    spellcheck="false"
                    oninput={(event) => updateKv('headers', index, 'key', (event.currentTarget as HTMLInputElement).value)}
                  />
                  <div class="mcp-secret-wrap">
                    <input
                      class="mono"
                      type={row.reveal ? 'text' : 'password'}
                      value={row.value}
                      disabled={busy}
                      placeholder="Bearer ..."
                      autocomplete="off"
                      spellcheck="false"
                      oninput={(event) => updateKv('headers', index, 'value', (event.currentTarget as HTMLInputElement).value)}
                    />
                    <button
                      type="button"
                      class="btn-eye"
                      disabled={busy}
                      onclick={() => toggleKvReveal('headers', index)}
                      title={row.reveal ? '隐藏值' : '显示值'}
                      aria-label={row.reveal ? '隐藏值' : '显示值'}
                    >
                      {@html row.reveal ? icons.eyeOff : icons.eye}
                    </button>
                  </div>
                  <button
                    type="button"
                    class="btn-row-remove"
                    disabled={busy}
                    onclick={() => removeKv('headers', index)}
                    title="移除请求头"
                    aria-label="移除请求头"
                  >
                    {@html icons.close}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class="editor-footer">
        {#if mode === 'create'}
          <label class="mcp-check-row">
            <input type="checkbox" bind:checked={form.enabled} disabled={busy} />
            <span>创建后默认启用</span>
          </label>
        {:else if editingProvider}
          <span class="footer-note">仅更新 {MCP_PROVIDER_BADGE_MAP[editingProvider].label} 配置文件，统一库与其余工具保持不变</span>
        {:else}
          <span class="footer-note">保存后会同步更新勾选工具与统一库</span>
        {/if}

        <div class="editor-actions">
          <button type="button" class="btn-secondary" disabled={busy} onclick={onCancel}>取消</button>
          <button type="submit" class="btn-primary" disabled={busy}>
            {#if busy}
              保存中…
            {:else if mode === 'edit' && editingProvider}
              仅保存 {MCP_PROVIDER_BADGE_MAP[editingProvider].shortLabel}
            {:else if mode === 'edit'}
              保存并同步
            {:else}
              保存并部署
            {/if}
          </button>
        </div>
      </div>
    </form>
  {/if}
</div>

<style>
  .editor-card {
    display: grid;
    gap: 14px;
    padding: 16px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    box-shadow: var(--shadow-card);
  }

  .editor-header,
  .editor-title-row,
  .editor-header-right,
  .target-panel-head,
  .mcp-field-head,
  .editor-footer,
  .editor-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .editor-header,
  .target-panel-head,
  .mcp-field-head,
  .editor-footer {
    justify-content: space-between;
  }

  .editor-title-row strong {
    font-size: 0.9375rem;
    color: var(--text-primary);
  }

  .btn-back {
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-back:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-default);
  }

  .btn-danger-ghost {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border: 1px solid var(--color-danger-border);
    border-radius: var(--radius-sm);
    background: var(--color-danger-bg);
    color: var(--color-danger);
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-danger-ghost :global(svg) {
    width: 13px;
    height: 13px;
  }

  .target-panel {
    display: grid;
    gap: 10px;
    padding: 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
  }

  .scope-switcher-row,
  .single-scope-banner,
  .single-scope-info,
  .single-scope-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .scope-switcher-row {
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .scope-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .single-scope-banner {
    justify-content: space-between;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    font-size: 0.71875rem;
    color: var(--text-secondary);
  }

  .single-scope-info strong {
    color: var(--text-primary);
    font-weight: 600;
  }

  .target-label,
  .states-label {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .central-check,
  .mcp-check-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 0.71875rem;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .target-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .target-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 28px;
    padding: 3px 10px;
    border: 1px solid var(--border-subtle);
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    line-height: 1.2;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .target-pill.selected {
    border-color: var(--p-color, var(--brand-border));
    background: var(--p-bg, var(--brand-subtle));
    color: var(--text-primary);
    font-weight: 600;
  }

  .target-pill.all-pill.selected {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-text);
  }

  .target-pill:disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }

  .pf-icon {
    display: inline-flex;
    width: 13px;
    height: 13px;
    color: var(--p-color);
  }

  .pf-icon :global(svg),
  .btn-row-remove :global(svg),
  .btn-eye :global(svg) {
    width: 100%;
    height: 100%;
  }

  .pill-note {
    display: inline-flex;
    align-items: center;
    font-size: 0.625rem;
    line-height: 1.2;
    color: var(--text-muted);
  }

  .pill-note.warn {
    color: var(--color-estimated);
    font-weight: 600;
  }

  .per-provider-states {
    display: grid;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .states-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .provider-state-chip {
    display: inline-flex;
    align-items: stretch;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-card);
    overflow: hidden;
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
  }

  .provider-state-chip.on {
    border-color: var(--color-exact-border);
  }

  .state-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 4px 8px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    line-height: 1.2;
    cursor: pointer;
  }

  .state-toggle-btn:hover:not(:disabled) {
    background: var(--bg-card-hover);
  }

  .state-provider-name {
    line-height: 1.2;
  }

  .state-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 18px;
    padding: 2px 6px;
    border-radius: 999px;
    font-size: 0.65625rem;
    font-weight: 500;
    line-height: 1;
    background: var(--bg-secondary);
    color: var(--text-muted);
  }

  .state-badge.on {
    background: var(--color-exact-bg);
    color: var(--color-exact);
    font-weight: 600;
  }

  .load-variant-btn {
    display: inline-flex;
    align-items: center;
    min-height: 28px;
    padding: 4px 8px;
    border: none;
    border-left: 1px solid var(--color-estimated-border);
    background: var(--color-estimated-bg);
    color: var(--color-estimated);
    font: inherit;
    font-size: 0.6875rem;
    font-weight: 500;
    line-height: 1.2;
    cursor: pointer;
    transition: filter var(--transition-fast);
  }

  .load-variant-btn:hover:not(:disabled) {
    filter: brightness(0.96);
  }

  .snippet-notice {
    margin: 0;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    background: var(--brand-subtle);
    color: var(--brand-text);
    font-size: 0.75rem;
  }

  .mcp-form,
  .batch-box {
    display: grid;
    gap: 12px;
  }

  .mcp-form-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  .mcp-field {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  label,
  .mcp-field-label {
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .mcp-field input[type='text'],
  .mcp-field input[type='password'] {
    width: 100%;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 0.75rem;
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
  }

  .mcp-field input:focus,
  textarea:focus {
    border-color: var(--brand-primary);
    box-shadow: 0 0 0 2px var(--brand-subtle);
    outline: none;
  }

  .mcp-transport-group {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .mcp-transport-btn {
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 500;
    cursor: pointer;
  }

  .mcp-transport-btn.active {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-text, var(--brand-primary));
  }

  .mcp-transport-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .mcp-presets {
    display: inline-flex;
    gap: 4px;
  }

  .mcp-preset-chip {
    height: 20px;
    padding: 0 7px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font: 0.6875rem var(--font-mono);
    cursor: pointer;
  }

  .mcp-list-rows {
    display: grid;
    gap: 6px;
  }

  .mcp-arg-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 28px;
    gap: 6px;
    align-items: center;
  }

  .mcp-kv-row {
    display: grid;
    grid-template-columns: minmax(120px, 0.9fr) minmax(0, 1.4fr) 28px;
    gap: 6px;
    align-items: center;
  }

  .mcp-secret-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .mcp-secret-wrap input {
    padding-right: 30px;
  }

  .btn-eye {
    position: absolute;
    right: 4px;
    width: 24px;
    height: 24px;
    padding: 4px;
    color: var(--text-muted);
    border-radius: var(--radius-xs);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .btn-row-remove {
    width: 28px;
    height: 28px;
    padding: 6px;
    color: var(--text-muted);
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .btn-row-remove:hover:not(:disabled) {
    color: var(--color-danger);
    background: var(--color-danger-bg);
  }

  .btn-link {
    font-size: 0.71875rem;
    font-weight: 500;
    color: var(--brand-text, var(--brand-primary));
    padding: 2px 4px;
    border-radius: var(--radius-xs);
  }

  .mcp-json-import {
    display: grid;
    gap: 8px;
  }

  .mcp-snippet-input {
    width: 100%;
    min-height: 112px;
    resize: vertical;
    padding: 10px 12px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 0.75rem;
    line-height: 1.5;
  }

  .mcp-import-actions {
    display: flex;
    justify-content: flex-end;
  }

  .parse-error {
    margin: 0;
    font-size: 0.75rem;
    color: var(--color-danger);
  }

  .batch-preview {
    display: grid;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
  }

  .batch-preview-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.75rem;
  }

  .batch-preview-list {
    display: grid;
    gap: 5px;
    max-height: 180px;
    overflow-y: auto;
  }

  .preview-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: var(--radius-xs);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    font-size: 0.71875rem;
  }

  .preview-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .preview-transport {
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: var(--brand-subtle);
    color: var(--brand-text);
    font-size: 0.625rem;
    font-weight: 600;
  }

  .preview-summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .preview-dup {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 0.625rem;
    background: var(--bg-secondary);
    color: var(--text-muted);
  }

  .preview-dup.overwrite {
    background: var(--color-estimated-bg);
    color: var(--color-estimated);
  }

  .footer-note {
    font-size: 0.71875rem;
    color: var(--text-muted);
  }

  @media (max-width: 780px) {
    .mcp-form-grid,
    .mcp-kv-row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
