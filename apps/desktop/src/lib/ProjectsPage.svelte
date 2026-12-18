<script lang="ts">
  import { onDestroy } from 'svelte';
  import CustomSelect from './CustomSelect.svelte';
  import ExportMenu from './ExportMenu.svelte';
  import { displayCurrency } from './displayCurrency';
  import { icons } from './icons';
  import { formatCompactTokens, type DeviceScope } from '../lib/dashboardView';
  import { formatNumber, formatToolLabel, percentOf } from '../lib/format';
  import { maskDeviceName, maskProjectName, privacyMode } from '../lib/privacyMode';
  import { buildProjectsReport } from '../lib/reportExport';
  import type { DashboardRange, DashboardSnapshot, RemoteDevice, UsageBreakdown, UsageTotals } from '../lib/types';

  export let snapshot: DashboardSnapshot;
  export let local: UsageTotals | undefined;
  export let projects: UsageBreakdown[] | undefined = undefined;
  export let remoteDevices: RemoteDevice[] = [];
  export let deviceScope: DeviceScope = 'all';
  export let deviceScopeLabel: string = '全部设备';
  export let range: DashboardRange = 'all';
  export let rangeLabel: string = '全部';
  export let onOpenShare: (() => void) | undefined = undefined;

  const PAGE_SIZES = [12, 20, 30, 50] as const;
  const pageSizeOptions = PAGE_SIZES.map((n) => ({ key: String(n), label: `${n} 条 / 页` }));
  const GROUP_MODE_STORAGE_KEY = 'tokenscope.projects.groupMode.v1';
  const PAGE_SIZE_STORAGE_KEY = 'tokenscope.projects.pageSize.v1';

  function restoreGroupMode(): 'merged' | 'raw' {
    try {
      const raw = typeof sessionStorage !== 'undefined' ? sessionStorage.getItem(GROUP_MODE_STORAGE_KEY) : null;
      return raw === 'raw' || raw === 'merged' ? raw : 'merged';
    } catch {
      return 'merged';
    }
  }

  function restorePageSize(): number {
    try {
      const raw = typeof localStorage !== 'undefined' ? Number(localStorage.getItem(PAGE_SIZE_STORAGE_KEY)) : NaN;
      return (PAGE_SIZES as readonly number[]).includes(raw) ? raw : 12;
    } catch {
      return 12;
    }
  }

  function selectGroupMode(next: 'merged' | 'raw') {
    groupMode = next;
    expandedKey = '';
    expandedMetaKey = '';
    page = 1;
    try {
      if (typeof sessionStorage !== 'undefined') sessionStorage.setItem(GROUP_MODE_STORAGE_KEY, next);
    } catch {
      // Best-effort persistence.
    }
  }

  function selectPageSize(next: number) {
    if (!(PAGE_SIZES as readonly number[]).includes(next)) return;
    pageSize = next;
    page = 1;
    try {
      if (typeof localStorage !== 'undefined') localStorage.setItem(PAGE_SIZE_STORAGE_KEY, String(next));
    } catch {
      // Best-effort persistence.
    }
  }

  let groupMode: 'merged' | 'raw' = restoreGroupMode();
  let expandedKey = '';
  let expandedMetaKey = '';
  let copiedKey = '';
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  onDestroy(() => {
    if (copyTimer !== undefined) clearTimeout(copyTimer);
  });
  let pageSize = restorePageSize();
  let page = 1;

  $: rawProjects = projects ?? snapshot.by_project;
  $: workspaceProjects = rawProjects.filter((project) => !isUnassignedProject(project));
  $: unassignedProjectTokens = rawProjects
    .filter(isUnassignedProject)
    .reduce((sum, project) => sum + project.total_tokens, 0);
  $: localProjectKeys = new Set((deviceScope === 'all' || deviceScope === 'local' ? snapshot.by_project : []).map((p) => p.key));
  $: remoteProjectRows = deviceScope === 'local'
    ? []
    : snapshot.remote_by_project.filter((p) => deviceScope === 'all' || p.owner_device_id === deviceScope);
  $: remoteProjectKeys = new Set(remoteProjectRows.map((p) => p.key));
  $: remoteDeviceMap = new Map(remoteDevices.map((d) => [d.device_id, d]));

  interface DeviceChip {
    id: string;
    kind: 'local' | 'remote';
    label: string;
    title: string;
  }

  interface DisplayProject extends UsageBreakdown {
    isAnonymous: boolean;
    workspaceKeys: string[];
    workspaces: UsageBreakdown[];
    hasLocal: boolean;
    hasRemote: boolean;
    devices: DeviceChip[];
    toolIds: string[];
  }

  function resolveLocalDeviceChip(privacy: boolean): DeviceChip {
    const rawName = snapshot.identity?.display_name?.trim();
    if (!rawName) {
      return { id: 'local', kind: 'local', label: '本机工作区', title: '本机工作区' };
    }
    const name = privacy ? maskDeviceName(rawName, snapshot.identity?.device_id, true) : rawName;
    return { id: snapshot.identity?.device_id || 'local', kind: 'local', label: `本机 · ${name}`, title: `本机设备：${name}` };
  }

  function resolveRemoteDeviceChip(deviceId: string, privacy: boolean): DeviceChip {
    const rawName = remoteDeviceMap.get(deviceId)?.display_name?.trim();
    if (!rawName) {
      return { id: deviceId, kind: 'remote', label: '远端设备', title: `远端设备：${deviceId}` };
    }
    const name = privacy ? maskDeviceName(rawName, deviceId, false) : rawName;
    return { id: deviceId, kind: 'remote', label: `远端 · ${name}`, title: `远端设备：${name}` };
  }

  function resolveWorkspaceDevices(workspaceKey: string, privacy: boolean): DeviceChip[] {
    const chips: DeviceChip[] = [];
    const seen = new Set<string>();
    if (localProjectKeys.has(workspaceKey)) {
      const localChip = resolveLocalDeviceChip(privacy);
      seen.add(`${localChip.kind}:${localChip.id}`);
      chips.push(localChip);
    }
    for (const remote of remoteProjectRows) {
      if (remote.key !== workspaceKey) continue;
      const chip = resolveRemoteDeviceChip(remote.owner_device_id, privacy);
      const dedupKey = `${chip.kind}:${chip.id}`;
      if (!seen.has(dedupKey)) {
        seen.add(dedupKey);
        chips.push(chip);
      }
    }
    return chips;
  }

  function mergeDevices(target: DeviceChip[], incoming: DeviceChip[]) {
    for (const chip of incoming) {
      if (!target.some((item) => item.kind === chip.kind && item.id === chip.id)) {
        target.push(chip);
      }
    }
  }

  function mergeTools(target: string[], incoming?: string[]) {
    for (const id of incoming ?? []) {
      if (id && !target.includes(id)) target.push(id);
    }
  }

  function isUnassignedProject(project: Pick<UsageBreakdown, 'key' | 'label'>): boolean {
    return project.key === 'no-project' || project.label === '未关联项目';
  }

  function isUnnamedLabel(label: string, key: string): boolean {
    if (!label || label === '项目名称未提供' || label === 'no-project') {
      return true;
    }
    return label === key && key.startsWith('prj_');
  }

  function shortHash(key: string): string {
    if (!key) return '';
    if (key.startsWith('prj_') && key.length > 14) {
      return `#${key.slice(4, 10)}`;
    }
    if (key.length > 14) {
      return `${key.slice(0, 6)}…${key.slice(-4)}`;
    }
    return key;
  }

  async function copyProjectKey(key: string) {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.writeText(key);
        copiedKey = key;
        if (copyTimer !== undefined) clearTimeout(copyTimer);
        copyTimer = setTimeout(() => {
          if (copiedKey === key) copiedKey = '';
          copyTimer = undefined;
        }, 1600);
      }
    } catch {
      // ignore clipboard errors
    }
  }

  $: displayProjects = ((): DisplayProject[] => {
    const privacy = $privacyMode;
    if (groupMode === 'raw') {
      return workspaceProjects.map((p) => {
        const anon = isUnnamedLabel(p.label, p.key);
        return {
          ...p,
          label: anon ? `未命名工作区 ${shortHash(p.key)}` : p.label,
          isAnonymous: anon,
          workspaceKeys: [p.key],
          workspaces: [p],
          hasLocal: localProjectKeys.has(p.key),
          hasRemote: remoteProjectKeys.has(p.key),
          devices: resolveWorkspaceDevices(p.key, privacy),
          toolIds: [...(p.tool_ids ?? [])],
        };
      });
    }

    const byGroup = new Map<string, DisplayProject>();
    for (const p of workspaceProjects) {
      const anon = isUnnamedLabel(p.label, p.key);
      const groupId = anon ? `unnamed:${p.key}` : `name:${p.label.trim().toLowerCase()}`;
      const existing = byGroup.get(groupId);
      const hasLocal = localProjectKeys.has(p.key);
      const hasRemote = remoteProjectKeys.has(p.key);
      const wsDevices = resolveWorkspaceDevices(p.key, privacy);

      if (existing) {
        existing.total_tokens += p.total_tokens;
        existing.record_count += p.record_count;
        existing.exact_records += p.exact_records;
        existing.aggregate_records += p.aggregate_records;
        existing.estimated_records += p.estimated_records;
        existing.unknown_precision_records += p.unknown_precision_records;
        existing.untimed_records += p.untimed_records;
        if (p.estimated_cost_microusd !== null) {
          existing.estimated_cost_microusd =
            (existing.estimated_cost_microusd ?? 0) + p.estimated_cost_microusd;
        }
        if (!existing.workspaceKeys.includes(p.key)) {
          existing.workspaceKeys.push(p.key);
          existing.workspaces.push(p);
        }
        existing.hasLocal = existing.hasLocal || hasLocal;
        existing.hasRemote = existing.hasRemote || hasRemote;
        mergeDevices(existing.devices, wsDevices);
        mergeTools(existing.toolIds, p.tool_ids);
      } else {
        byGroup.set(groupId, {
          ...p,
          label: anon ? '未命名 / 尚无项目名称' : p.label,
          isAnonymous: anon,
          workspaceKeys: [p.key],
          workspaces: [p],
          hasLocal,
          hasRemote,
          devices: [...wsDevices],
          toolIds: [...(p.tool_ids ?? [])],
        });
      }
    }

    return Array.from(byGroup.values()).sort((a, b) => {
      // Keep named projects ranked by tokens, and if tied, named before anonymous
      if (b.total_tokens !== a.total_tokens) return b.total_tokens - a.total_tokens;
      return Number(a.isAnonymous) - Number(b.isAnonymous);
    });
  })();

  $: namedProjectCount = displayProjects.filter((p) => !p.isAnonymous).length;
  $: totalProjectTokens = workspaceProjects.reduce((sum, prj) => sum + prj.total_tokens, 0);
  $: shareDenominator = Math.max(local?.total_tokens ?? 0, totalProjectTokens, 1);
  $: topProjectTokens = Math.max(1, ...displayProjects.map((p) => p.total_tokens));
  $: totalPages = Math.max(1, Math.ceil(displayProjects.length / pageSize));
  $: currentPage = Math.min(page, totalPages);
  $: offset = (currentPage - 1) * pageSize;
  $: visibleProjects = displayProjects.slice(offset, offset + pageSize);
</script>

<div class="page-header">
  <h1>项目分析</h1>
  <div class="project-header-actions">
    {#if workspaceProjects.length > 0}
      <div class="range-capsule" role="group" aria-label="项目展示聚合方式">
        <button
          type="button"
          class="range-btn"
          class:selected={groupMode === 'merged'}
          aria-pressed={groupMode === 'merged'}
          title="将名称相同的工作区合并统计"
          onclick={() => selectGroupMode('merged')}
        >
          按名称归并
        </button>
        <button
          type="button"
          class="range-btn"
          class:selected={groupMode === 'raw'}
          aria-pressed={groupMode === 'raw'}
          onclick={() => selectGroupMode('raw')}
        >
          按工作区展开 ({workspaceProjects.length})
        </button>
      </div>
    {/if}
    <ExportMenu
      onShare={onOpenShare}
      buildReport={() =>
        buildProjectsReport({
          range,
          rangeLabel,
          deviceScopeLabel,
          currency: $displayCurrency,
          privacyMode: $privacyMode,
          projects: displayProjects,
          shareDenominator,
        })}
    />
  </div>
</div>

<!-- Project Summary Strip -->
<div class="device-summary-strip project-summary-strip">
  <div class="summary-pill-card">
    <div class="summary-head-row">
      <span class="summary-label">{groupMode === 'raw' ? '已识别工作区' : '归并后项目数'}</span>
      {#if namedProjectCount > 0}
        <span class="precision-chip quota">{namedProjectCount} 个具名{groupMode === 'raw' ? '工作区' : '项目'}</span>
      {/if}
    </div>
    <strong class="tabular">{displayProjects.length}</strong>
    <span class="summary-foot">统计 {workspaceProjects.length} 个项目工作区</span>
  </div>
  <div class="summary-pill-card">
    <div class="summary-head-row">
      <span class="summary-label">项目关联 Token</span>
      <span class="precision-chip exact">占 {percentOf(totalProjectTokens, shareDenominator).toFixed(1)}%</span>
    </div>
    <strong class="tabular">{formatNumber(totalProjectTokens)}</strong>
    <span class="summary-foot">已归属至具体工作区消耗</span>
  </div>
  <div class="summary-pill-card">
    <div class="summary-head-row">
      <span class="summary-label">未关联项目</span>
      <span class="precision-chip muted">当前设备范围</span>
    </div>
    <strong class="tabular">{formatNumber(unassignedProjectTokens)}</strong>
    <span class="summary-foot">未关联工作区的用量</span>
  </div>
</div>

<section class="panel-card project-matrix-panel">
  <div class="panel-head">
    <div>
      <h2>项目用量矩阵</h2>
      <p>按名称归并同名工作区；点击工作区数量可展开来源设备与工具明细。</p>
    </div>
    <div class="panel-head-actions">
      <span class="panel-tag">共 {displayProjects.length} 个{groupMode === 'raw' ? '工作区' : '项目'}</span>
    </div>
  </div>

  {#if displayProjects.length > 0}
    <div class="table-wrap">
      <table class="project-table">
        <thead>
          <tr>
            <th class="col-prj-rank">#</th>
            <th class="col-prj-name">项目名称 / 工作区标识</th>
            <th class="col-prj-status">所属设备 / 工具</th>
            <th class="col-prj-tokens tabular">Token 消耗量</th>
            <th class="col-prj-records tabular">记录数</th>
            <th class="col-prj-avg tabular">单笔均值</th>
            <th class="col-prj-share tabular">份额占比</th>
          </tr>
        </thead>
        <tbody>
          {#each visibleProjects as prj, idx}
            {@const avgTokens = prj.record_count > 0 ? Math.round(prj.total_tokens / prj.record_count) : 0}
            {@const visibleProjectLabel = $privacyMode ? maskProjectName(prj.label, prj.key) : prj.label}
            {@const primaryDevice = prj.devices[0]}
            {@const isMetaExpanded = expandedMetaKey === prj.key}
            {@const collapsedToolLimit = prj.devices.length > 1 || prj.toolIds.length > 2 ? 1 : 2}
            {@const visibleDevices = isMetaExpanded ? prj.devices : (primaryDevice ? [primaryDevice] : [])}
            {@const visibleTools = isMetaExpanded ? prj.toolIds : prj.toolIds.slice(0, collapsedToolLimit)}
            {@const extraDeviceCount = Math.max(0, prj.devices.length - 1)}
            {@const extraToolCount = Math.max(0, prj.toolIds.length - collapsedToolLimit)}
            {@const hasExtraMeta = extraDeviceCount > 0 || extraToolCount > 0}
            <tr class:project-row-anon={prj.isAnonymous} class:project-row-expanded={expandedKey === prj.key && prj.workspaces.length > 1}>
              <td><span class="rank-num tabular">{String(offset + idx + 1).padStart(2, '0')}</span></td>
              <td>
                <div class="project-identity-cell">
                  <strong class="project-title" class:anon={prj.isAnonymous} title={visibleProjectLabel}>
                    {visibleProjectLabel}
                  </strong>

                  {#if prj.workspaceKeys.length === 1}
                    {@const singleKey = prj.workspaceKeys[0]}
                    {#if singleKey && singleKey !== prj.label && !$privacyMode}
                      <button
                        type="button"
                        class="project-hash-pill"
                        title={`点击复制完整标识：${singleKey}`}
                        onclick={() => copyProjectKey(singleKey)}
                      >
                        {copiedKey === singleKey ? '已复制' : shortHash(singleKey)}
                      </button>
                    {/if}
                  {:else if prj.workspaceKeys.length > 1}
                    <button
                      type="button"
                      class="project-workspace-badge"
                      class:expanded={expandedKey === prj.key}
                      aria-expanded={expandedKey === prj.key}
                      aria-label={`${expandedKey === prj.key ? '收起' : '展开'} ${visibleProjectLabel} 的 ${prj.workspaceKeys.length} 个工作区`}
                      onclick={() => (expandedKey = expandedKey === prj.key ? '' : prj.key)}
                    >
                      <span>{prj.workspaceKeys.length} 个工作区</span>
                      <span class="badge-chevron" aria-hidden="true">{@html icons.chevronRight}</span>
                    </button>
                  {/if}
                </div>
              </td>
              <td class="project-status-td">
                {#if isMetaExpanded && hasExtraMeta}
                  <div class="project-meta-stack">
                    <div class="project-meta-row">
                      <span class="project-meta-kicker">设备</span>
                      <div class="project-meta-chips">
                        {#if visibleDevices.length > 0}
                          {#each visibleDevices as device (`${device.kind}:${device.id}`)}
                            <span
                              class="precision-chip"
                              class:exact={device.kind === 'local'}
                              class:muted={device.kind === 'remote'}
                              title={device.title}
                            >
                              {device.label}
                            </span>
                          {/each}
                        {:else if prj.hasLocal && prj.hasRemote}
                          <span class="precision-chip quota">本机 + 远端</span>
                        {:else if prj.hasRemote && !prj.hasLocal}
                          <span class="precision-chip muted" title="项目用量来自另一台已配对设备">远端设备</span>
                        {:else if prj.isAnonymous}
                          <span class="precision-chip muted" title="采集来源未提供可显示的项目名称">缺少项目名称</span>
                        {:else}
                          <span class="precision-chip exact">本机工作区</span>
                        {/if}
                      </div>
                      <button
                        type="button"
                        class="project-meta-collapse"
                        aria-expanded="true"
                        aria-label={`收起 ${visibleProjectLabel} 的设备与工具明细`}
                        onclick={() => (expandedMetaKey = '')}
                      >
                        <span>收起</span>
                        <span class="meta-collapse-chevron" aria-hidden="true">{@html icons.chevronRight}</span>
                      </button>
                    </div>
                    {#if prj.toolIds.length > 0}
                      <div class="project-meta-row">
                        <span class="project-meta-kicker">工具</span>
                        <div class="project-meta-chips">
                          {#each visibleTools as toolId (toolId)}
                            <span class="session-facet-chip project-tool-chip" title={`使用工具：${formatToolLabel(toolId)}`}>{formatToolLabel(toolId)}</span>
                          {/each}
                        </div>
                      </div>
                    {/if}
                  </div>
                {:else}
                  <div class="project-status-cell">
                    <div class="project-device-slot">
                      {#if visibleDevices.length > 0}
                        {#each visibleDevices as device (`${device.kind}:${device.id}`)}
                          <span
                            class="precision-chip"
                            class:exact={device.kind === 'local'}
                            class:muted={device.kind === 'remote'}
                            title={prj.devices.map((d) => d.title).join(' / ')}
                          >
                            {device.label}
                          </span>
                        {/each}
                        {#if extraDeviceCount > 0}
                          <button
                            type="button"
                            class="precision-chip quota project-meta-toggle"
                            aria-expanded="false"
                            aria-label={`展开 ${visibleProjectLabel} 的全部 ${prj.devices.length} 台设备与 ${prj.toolIds.length} 个工具`}
                            title={`点击展开全部设备：${prj.devices.map((d) => d.label).join('、')}`}
                            onclick={() => (expandedMetaKey = prj.key)}
                          >
                            +{extraDeviceCount} 台
                          </button>
                        {/if}
                      {:else if prj.hasLocal && prj.hasRemote}
                        <span class="precision-chip quota">本机 + 远端</span>
                      {:else if prj.hasRemote && !prj.hasLocal}
                        <span class="precision-chip muted" title="项目用量来自另一台已配对设备">远端设备</span>
                      {:else if prj.isAnonymous}
                        <span class="precision-chip muted" title="采集来源未提供可显示的项目名称">缺少项目名称</span>
                      {:else}
                        <span class="precision-chip exact">本机工作区</span>
                      {/if}
                    </div>
                    <div class="project-tool-slot">
                      {#each visibleTools as toolId (toolId)}
                        <span class="session-facet-chip project-tool-chip" title={`使用工具：${formatToolLabel(toolId)}`}>{formatToolLabel(toolId)}</span>
                      {/each}
                      {#if extraToolCount > 0}
                        <button
                          type="button"
                          class="session-facet-chip project-tool-chip project-meta-toggle"
                          aria-expanded="false"
                          aria-label={`展开 ${visibleProjectLabel} 的其余 ${extraToolCount} 个工具`}
                          title={`点击展开全部工具：${prj.toolIds.map(formatToolLabel).join('、')}`}
                          onclick={() => (expandedMetaKey = prj.key)}
                        >
                          +{extraToolCount}
                        </button>
                      {/if}
                    </div>
                  </div>
                {/if}
              </td>
              <td class="tabular"><strong class="project-token-val">{formatNumber(prj.total_tokens)}</strong></td>
              <td class="tabular">{formatNumber(prj.record_count)}</td>
              <td class="tabular" style="color: var(--text-muted);">{formatCompactTokens(avgTokens)}/笔</td>
              <td class="tabular">
                <div class="table-track-cell">
                  <div class="rank-track">
                    <div class="rank-fill" style={`width: ${percentOf(prj.total_tokens, topProjectTokens)}%`}></div>
                  </div>
                  <span class="rank-share tabular">{percentOf(prj.total_tokens, shareDenominator).toFixed(1)}%</span>
                </div>
              </td>
            </tr>
            {#if expandedKey === prj.key && prj.workspaces.length > 1}
              {@const visibleGroupLabel = $privacyMode ? maskProjectName(prj.label, prj.key) : prj.label}
              <tr class="workspace-detail-row">
                <td colspan="7">
                  <div class="workspace-detail-shell">
                    <ul class="workspace-detail-list" aria-label={`${visibleGroupLabel} 的工作区明细`}>
                      {#each prj.workspaces as workspace (workspace.key)}
                        {@const wsLabel = $privacyMode ? maskProjectName(workspace.label, workspace.key) : (isUnnamedLabel(workspace.label, workspace.key) ? '未命名工作区' : workspace.label)}
                        {@const wsDevices = resolveWorkspaceDevices(workspace.key, $privacyMode)}
                        {@const wsTools = workspace.tool_ids ?? []}
                        {@const wsAvg = workspace.record_count > 0 ? Math.round(workspace.total_tokens / workspace.record_count) : 0}
                        <li>
                          <span class="workspace-detail-branch" aria-hidden="true"></span>
                          <span class="workspace-detail-ident">
                            <span class="workspace-detail-name" title={wsLabel}>{wsLabel}</span>
                            {#if !$privacyMode}
                              <button type="button" class="project-hash-pill" title={`点击复制完整标识：${workspace.key}`} onclick={() => copyProjectKey(workspace.key)}>{copiedKey === workspace.key ? '已复制' : shortHash(workspace.key)}</button>
                            {/if}
                          </span>
                          <span class="workspace-detail-meta">
                            <span class="project-device-slot">
                              {#if wsDevices.length > 0}
                                {#each wsDevices as device (`${device.kind}:${device.id}`)}
                                  <span
                                    class="precision-chip"
                                    class:exact={device.kind === 'local'}
                                    class:muted={device.kind === 'remote'}
                                    title={device.title}
                                  >
                                    {device.label}
                                  </span>
                                {/each}
                              {:else}
                                <span class="precision-chip muted">{localProjectKeys.has(workspace.key) && remoteProjectKeys.has(workspace.key) ? '本机 + 远端' : remoteProjectKeys.has(workspace.key) ? '远端设备' : '本机'}</span>
                              {/if}
                            </span>
                            <span class="project-tool-slot">
                              {#each wsTools as toolId (toolId)}
                                <span class="session-facet-chip project-tool-chip" title={`使用工具：${formatToolLabel(toolId)}`}>{formatToolLabel(toolId)}</span>
                              {/each}
                            </span>
                          </span>
                          <strong class="workspace-detail-tokens tabular" aria-label={`${formatNumber(workspace.total_tokens)} Token`}>{formatNumber(workspace.total_tokens)}</strong>
                          <span class="workspace-detail-stat tabular">{formatNumber(workspace.record_count)}</span>
                          <span class="workspace-detail-stat workspace-detail-avg tabular">{formatCompactTokens(wsAvg)}/笔</span>
                          <span class="workspace-detail-share tabular">
                            <span class="table-track-cell">
                              <span class="rank-track">
                                <span class="rank-fill" style={`width: ${percentOf(workspace.total_tokens, topProjectTokens)}%`}></span>
                              </span>
                              <span class="rank-share tabular">{percentOf(workspace.total_tokens, shareDenominator).toFixed(1)}%</span>
                            </span>
                          </span>
                        </li>
                      {/each}
                    </ul>
                  </div>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>

    <div class="data-pagination">
      <span class="data-pagination-info tabular" role="status">
        显示 <strong>{formatNumber(offset + 1)}–{formatNumber(offset + visibleProjects.length)}</strong> / 共 <strong>{formatNumber(displayProjects.length)}</strong> 个条目
      </span>
      <div class="data-pagination-controls">
        <div class="data-page-size">
          <span>每页</span>
          <CustomSelect
            value={String(pageSize)}
            options={pageSizeOptions}
            align="right"
            ariaLabel="设置项目每页显示数量"
            onChange={(val) => selectPageSize(Number(val))}
          />
        </div>
        <div class="data-page-nav" role="group" aria-label="项目分页">
          <button type="button" class="btn-secondary btn-page" disabled={currentPage <= 1} onclick={() => (page = 1)}>首页</button>
          <button type="button" class="btn-secondary btn-page" disabled={currentPage <= 1} onclick={() => (page = currentPage - 1)}>上一页</button>
          <span class="data-page-indicator tabular">第 <strong>{currentPage}</strong> / {totalPages} 页</span>
          <button type="button" class="btn-secondary btn-page" disabled={currentPage >= totalPages} onclick={() => (page = currentPage + 1)}>下一页</button>
          <button type="button" class="btn-secondary btn-page" disabled={currentPage >= totalPages} onclick={() => (page = totalPages)}>末页</button>
        </div>
      </div>
    </div>
  {:else}
    <div class="project-empty-state">
      <span class="project-empty-icon" aria-hidden="true">{@html icons.projects}</span>
      <strong>当前范围尚未解析出项目标识</strong>
      <p>采集到带有工作区路径的用量后，会自动汇总在这里。</p>
    </div>
  {/if}
</section>

<style>
  .project-header-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .project-summary-strip {
    flex-shrink: 0;
    margin-bottom: 12px;
  }

  .project-summary-strip :global(.summary-pill-card) {
    padding: 12px 15px;
  }

  .project-summary-strip :global(.summary-head-row) {
    align-items: flex-start;
    gap: 10px;
  }

  .project-matrix-panel {
    flex: 1 1 0;
    min-height: 0;
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
  }

  .project-matrix-panel .panel-head {
    flex-shrink: 0;
    align-items: flex-start;
    margin-bottom: 10px;
  }

  .project-matrix-panel :global(.table-wrap) {
    flex: 1 1 0;
    min-height: 8rem;
    overflow: auto;
  }

  .project-matrix-panel :global(.project-table thead th) {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-card);
  }

  .project-matrix-panel :global(.data-pagination) {
    flex-shrink: 0;
  }

  .project-matrix-panel :global(.project-table th),
  .project-matrix-panel :global(.project-table td) {
    padding-top: 6px;
    padding-bottom: 6px;
  }

  .project-table .project-status-td {
    white-space: nowrap;
    overflow: hidden;
  }
  .project-status-cell {
    overflow: hidden;
    white-space: nowrap;
  }
  .project-device-slot,
  .project-tool-slot {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .project-device-slot > :global(.precision-chip:not(.project-meta-toggle)),
  .project-tool-slot > .project-tool-chip:not(.project-meta-toggle) {
    display: inline-block;
    flex: 0 1 auto;
    min-width: 0;
  }
  .project-meta-stack {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    padding: 2px 0;
  }
  .project-meta-row {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    min-width: 0;
  }
  .project-meta-kicker {
    flex-shrink: 0;
    min-width: 24px;
    font-size: 0.65625rem;
    font-weight: 500;
    line-height: 20px;
    color: var(--text-muted);
    user-select: none;
  }
  .project-meta-chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .project-meta-chips > :global(.precision-chip),
  .project-meta-chips > .project-tool-chip {
    max-width: 100%;
  }
  .project-table :global(.precision-chip),
  .project-tool-chip {
    padding: 1px 6px;
    font-size: 0.65625rem;
    line-height: 1.35;
  }
  .project-tool-chip {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-pill);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .project-meta-toggle {
    flex-shrink: 0;
    cursor: pointer;
    transition: color var(--transition-fast), background-color var(--transition-fast), border-color var(--transition-fast);
  }
  .project-meta-toggle:hover {
    color: var(--text-primary);
    border-color: var(--border-default);
    background: var(--bg-card-hover);
  }
  .project-meta-collapse {
    flex-shrink: 0;
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    min-height: 20px;
    padding: 0 5px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--brand-primary);
    font-size: 0.65625rem;
    font-weight: 500;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast);
  }
  .project-meta-collapse:hover {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }
  .meta-collapse-chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 0;
    transform: rotate(-90deg);
  }
  .meta-collapse-chevron :global(svg) {
    display: block;
    width: 10px;
    height: 10px;
  }

  .project-workspace-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    cursor: pointer;
    transition: color var(--transition-fast), background-color var(--transition-fast), border-color var(--transition-fast);
  }
  .project-workspace-badge:hover {
    color: var(--text-primary);
    background: var(--bg-card-hover);
    border-color: var(--border-default);
  }
  .project-workspace-badge.expanded {
    color: var(--brand-primary);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
  }
  .badge-chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    line-height: 0;
    transition: transform var(--transition-fast);
  }
  .badge-chevron :global(svg) {
    display: block;
    width: 11px;
    height: 11px;
  }
  .project-workspace-badge.expanded .badge-chevron {
    transform: rotate(90deg);
  }

  .project-row-expanded > td {
    background: var(--bg-card-hover);
  }

  .project-table .workspace-detail-row > td {
    padding: 0;
    background: color-mix(in srgb, var(--bg-secondary) 50%, transparent);
    box-shadow: inset 2px 0 0 var(--brand-border);
    white-space: normal;
    overflow: visible;
    text-overflow: clip;
  }
  .workspace-detail-shell {
    padding: 2px 0;
  }
  .workspace-detail-list {
    list-style: none;
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
  }
  .workspace-detail-list li {
    position: relative;
    display: grid;
    grid-template-columns:
      var(--prj-col-rank, 38px)
      minmax(0, 1fr)
      minmax(0, 1fr)
      var(--prj-col-tokens, 102px)
      var(--prj-col-records, 58px)
      var(--prj-col-avg, 76px)
      var(--prj-col-share, 104px);
    align-items: center;
    gap: 0;
    color: var(--text-secondary);
    font-size: 0.75rem;
    line-height: 1.4;
  }
  .workspace-detail-list li + li {
    border-top: 1px dashed color-mix(in srgb, var(--border-subtle) 75%, transparent);
  }
  .workspace-detail-list li:hover {
    background: color-mix(in srgb, var(--bg-card-hover) 58%, transparent);
  }
  .workspace-detail-branch {
    position: relative;
    align-self: stretch;
    display: block;
    min-height: 28px;
  }
  .workspace-detail-branch::before {
    content: '';
    position: absolute;
    left: 18px;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--border-default);
  }
  .workspace-detail-list li + li .workspace-detail-branch::before {
    top: -1px;
  }
  .workspace-detail-list li:last-child .workspace-detail-branch::before {
    bottom: 50%;
  }
  .workspace-detail-branch::after {
    content: '';
    position: absolute;
    left: 18px;
    top: 50%;
    width: 12px;
    height: 1px;
    background: var(--border-default);
  }
  .workspace-detail-ident,
  .workspace-detail-meta,
  .workspace-detail-tokens,
  .workspace-detail-stat {
    padding: 5px 8px;
    min-width: 0;
  }
  .workspace-detail-ident {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .workspace-detail-name {
    min-width: 0;
    padding-block: 2px;
    margin-block: -2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
    font-weight: 500;
  }
  .workspace-detail-row .project-hash-pill {
    min-height: 18px;
    padding: 0 5px;
    font-size: 0.625rem;
  }
  .workspace-detail-meta {
    display: grid;
    grid-template-columns: clamp(96px, 46%, 126px) minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .workspace-detail-meta .project-tool-slot {
    flex-wrap: wrap;
    overflow: visible;
  }
  .workspace-detail-tokens {
    text-align: right;
    white-space: nowrap;
    color: var(--text-primary);
    font-family: var(--font-ui);
    font-size: 0.75rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .workspace-detail-stat {
    text-align: right;
    white-space: nowrap;
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }
  .workspace-detail-avg {
    color: var(--text-muted);
  }
  .workspace-detail-share {
    padding: 5px 12px 5px 8px;
    min-width: 0;
  }
  .workspace-detail-share :global(.rank-track),
  .workspace-detail-share :global(.rank-fill) {
    display: block;
  }
  .workspace-detail-share :global(.rank-fill) {
    opacity: 0.65;
  }

  .project-empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    min-height: 160px;
    padding: 32px 20px;
    color: var(--text-muted);
    text-align: center;
  }
  .project-empty-icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    margin-bottom: 4px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-secondary);
    color: var(--text-muted);
  }
  .project-empty-icon :global(svg) {
    width: 18px;
    height: 18px;
  }
  .project-empty-state strong {
    color: var(--text-primary);
    font-size: 0.8125rem;
    font-weight: 600;
  }
  .project-empty-state p {
    margin: 0;
    font-size: 0.75rem;
    line-height: 1.5;
  }

  @media (prefers-reduced-motion: reduce) {
    .badge-chevron,
    .project-workspace-badge {
      transition: none;
    }
  }
</style>
