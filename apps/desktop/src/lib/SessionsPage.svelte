<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import './sessionTimeline.css';
  import { tick } from 'svelte';
  import SessionLoading from './SessionLoading.svelte';
  import SessionDetailsDrawer from './SessionDetailsDrawer.svelte';
  import { groupSessionTimeline, sessionCacheRate, sessionEventTime, sessionProjectLabels } from './sessionTimeline';
  import CustomSelect from './CustomSelect.svelte';
  import ExportMenu from './ExportMenu.svelte';
  import { displayCurrency } from './displayCurrency';
  import { formatNumber, formatToolLabel, percentOf, relativeTime } from '../lib/format';
  import { icons } from '../lib/icons';
  import { maskProjectName, maskSessionTitle, privacyMode } from '../lib/privacyMode';
  import { buildSessionsReport } from '../lib/reportExport';
  import {
    resolveSessionActivityState,
    sortSessions,
    type SessionSortDirection,
    type SessionSortField,
  } from '../lib/dashboardView';
  import { isLiveSessionRate, sessionRateLabel, sessionRateTitle, speedRateMode, type SessionRates } from './sessionRates';
  import { liveMinute } from '../lib/liveClock';
  import { SESSION_PAGE_SIZES } from '../lib/sessionController';
  import type {
    DashboardRange,
    SessionActivity,
    SessionFilterOptions,
    SessionUsage,
    SessionUsagePage,
  } from '../lib/types';

  export let sessionPage: SessionUsagePage | undefined;
  export let sessionPageStart: number;
  export let sessionPageEnd: number;
  export let range: DashboardRange;
  export let rangeLabel: string;
  export let deviceScopeLabel: string = '本机设备';
  export let onOpenShare: (() => void) | undefined = undefined;
  export let timeZone: string;
  export let sessionSearch: string;
  export let sessionToolFilter: string;
  export let sessionModelFilter: string;
  export let sessionProjectFilter: string;
  export let sessionLoading: boolean;
  export let sessionError: string;
  export let sessionOffset: number;
  export let sessionPageSize: number = 7;
  export let onSetSessionPageSize: (size: number) => void = () => {};

  const pageSizeOptions = SESSION_PAGE_SIZES.map((n) => ({
    key: String(n),
    label: `${n} 条 / 页`,
  }));
  export let pendingSessionDeleteKey: string;
  export let deletingSessionKey: string;
  export let sessionActionMessage: string;
  export let sessionActionError: string;
  export let sessionFilterOptions: SessionFilterOptions;
  export let hasSessionFilters: boolean;
  export let refreshing: boolean;
  export let sessionActionKey: (session: Pick<SessionUsage, 'tool_id' | 'session_id'>) => string;
  export let onScheduleSessionAnalysis: () => void;
  export let onClearSessionFilters: () => void;
  export let onSessionPage: (nextOffset: number) => Promise<void>;
  export let getSessionProjectLabel: (projectId: string) => string;
  export let onRequestSessionDelete: (session: SessionUsage) => void;
  export let onCancelSessionDelete: () => void;
  export let onConfirmSessionDelete: (session: SessionUsage) => Promise<void>;
  export let onShowAllDates: () => void;
  export let onLoadSessionAnalysis: () => Promise<void>;

  export let sessionActivity: SessionActivity[] = [];
  export let sessionRates: SessionRates | null = null;
  export let pendingOpenSessionKey: string = '';
  export let onClearPendingOpenSession: () => void = () => {};
  let historySession: SessionUsage | null = null;
  let SessionHistoryDialogComponent: typeof import('./SessionHistoryDialog.svelte').default | null = null;
  let historyOpening = false;
  let historyOpenError = '';
  let historyOpenSeq = 0;
  const historyTools = new Set(['codex', 'claude', 'deepseek-harness', 'antigravity', 'pi']);
  const readOnlyHistoryTools = new Set(['antigravity', 'pi']);

  const SORT_BY_STORAGE_KEY = 'tokenscope.sessions.sortBy.v1';
  const SORT_DIR_STORAGE_KEY = 'tokenscope.sessions.sortDir.v1';
  const VALID_SORT_FIELDS: SessionSortField[] = ['time', 'status', 'tokens', 'responses', 'records'];

  function restoreSortBy(): SessionSortField {
    try {
      const raw = typeof sessionStorage !== 'undefined' ? sessionStorage.getItem(SORT_BY_STORAGE_KEY) : null;
      return raw && VALID_SORT_FIELDS.includes(raw as SessionSortField) ? (raw as SessionSortField) : 'time';
    } catch {
      return 'time';
    }
  }

  function restoreSortDir(): SessionSortDirection {
    try {
      const raw = typeof sessionStorage !== 'undefined' ? sessionStorage.getItem(SORT_DIR_STORAGE_KEY) : null;
      return raw === 'asc' || raw === 'desc' ? raw : 'desc';
    } catch {
      return 'desc';
    }
  }

  let sortBy: SessionSortField = restoreSortBy();
  let sortDir: SessionSortDirection = restoreSortDir();

  let isPaginating = false;
  let timelineStart: HTMLDivElement;

  async function handleSessionPage(nextOffset: number) {
    isPaginating = true;
    const request = onSessionPage(nextOffset);
    await tick();
    if (timelineStart) {
      const pageContainer = timelineStart.closest('.page-content');
      if (pageContainer && pageContainer.scrollTop > 0 && timelineStart.getBoundingClientRect().top < 68) {
        timelineStart.scrollIntoView({ block: 'start' });
      }
    }
    try {
      await request;
    } finally {
      isPaginating = false;
    }
  }

  let selectedKey: string | null = null;
  let detailsTrigger: HTMLButtonElement | null = null;
  let searchInput: HTMLInputElement;

  function openDetails(session: SessionUsage, event: MouseEvent) {
    detailsTrigger = event.currentTarget as HTMLButtonElement;
    selectedKey = sessionActionKey(session);
  }

  async function openHistory(session: SessionUsage) {
    if (historyOpening && !SessionHistoryDialogComponent) return;
    const seq = ++historyOpenSeq;
    if (SessionHistoryDialogComponent) {
      historySession = session;
      return;
    }
    historyOpening = true;
    historyOpenError = '';
    try {
      const mod = await import('./SessionHistoryDialog.svelte');
      if (seq !== historyOpenSeq) return;
      SessionHistoryDialogComponent = mod.default;
      historySession = session;
    } catch (error) {
      if (seq === historyOpenSeq) historyOpenError = `打开历史失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
      if (seq === historyOpenSeq) historyOpening = false;
    }
  }

  async function closeDetails() {
    historyOpenSeq += 1;
    historyOpening = false;
    historyOpenError = '';
    if (pendingSessionDeleteKey && !deletingSessionKey) onCancelSessionDelete();
    selectedKey = null;
    await tick();
    if (detailsTrigger?.isConnected) detailsTrigger.focus();
    else searchInput?.focus();
    detailsTrigger = null;
  }

  const sortOptions: { key: SessionSortField; label: string }[] = [
    { key: 'time', label: '最近事件' },
    { key: 'status', label: '当前状态' },
    { key: 'tokens', label: 'Token' },
    { key: 'responses', label: '响应次数' },
    { key: 'records', label: '记录数' },
  ];

  function selectSort(field: SessionSortField) {
    if (sortBy === field) {
      sortDir = sortDir === 'desc' ? 'asc' : 'desc';
    } else {
      sortBy = field;
      sortDir = 'desc';
    }
    try {
      if (typeof sessionStorage !== 'undefined') {
        sessionStorage.setItem(SORT_BY_STORAGE_KEY, sortBy);
        sessionStorage.setItem(SORT_DIR_STORAGE_KEY, sortDir);
      }
    } catch {
      // Persisting view sort preference is best-effort.
    }
  }

  $: sortClock = sortBy === 'status' ? $liveMinute : 0;
  $: groupClock = Math.floor($liveMinute / 60_000) * 60_000;
  $: sortedSessions = sessionPage
    ? sortSessions(sessionPage.sessions, sortBy, sortDir, sessionActivity, sortClock)
    : [];
  $: groups = groupSessionTimeline(sortedSessions, sortBy === 'time', timeZone, groupClock);
  $: largestTokens = sortedSessions.reduce((max, session) => Math.max(max, session.total_tokens), 0);
  $: sessionTotalPages = sessionPage ? Math.max(1, Math.ceil(sessionPage.total / sessionPage.limit)) : 1;
  $: sessionCurrentPage = sessionPage ? Math.min(sessionTotalPages, Math.floor(sessionOffset / sessionPage.limit) + 1) : 1;
  $: detailSession = selectedKey === null ? null
    : sessionPage?.sessions.find((session) => sessionActionKey(session) === selectedKey) ?? null;
  $: if (selectedKey && !detailSession && !sessionLoading) void closeDetails();
  $: if (pendingOpenSessionKey && !sessionLoading && sessionPage) {
    const matched = sessionPage.sessions.find((session) => sessionActionKey(session) === pendingOpenSessionKey);
    if (matched) selectedKey = pendingOpenSessionKey;
    onClearPendingOpenSession();
  }
  $: selectedToolLabel = sessionToolFilter
    ? (sessionFilterOptions.tools.find((o) => o.key === sessionToolFilter)?.label ?? formatToolLabel(sessionToolFilter))
    : '';
  $: selectedModelLabel = sessionModelFilter
    ? (sessionFilterOptions.models.find((o) => o.key === sessionModelFilter)?.label ?? sessionModelFilter)
    : '';
  $: selectedProjectLabel = sessionProjectFilter
    ? (cleanProjectOptions.find((o) => o.key === sessionProjectFilter)?.label ?? (getSessionProjectLabel(sessionProjectFilter) || sessionProjectFilter))
    : '';
  $: cleanProjectOptions = [
    { key: '', label: '全部项目' },
    ...sessionFilterOptions.projects
      .filter((o) => !o.label.startsWith('prj_') && o.label !== '项目名称未提供')
      .map((o) => ({
        key: o.key,
        label: $privacyMode ? maskProjectName(o.label, o.key) : o.label,
        count: o.session_count,
      })),
  ];

</script>

<section class="session-workspace" aria-label="会话分析">
  <div class="page-header">
    <h1>会话分析</h1>
    <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
      <span class="panel-tag">仅本机</span>
      <ExportMenu
        onShare={onOpenShare}
        disabled={!sessionPage || sortedSessions.length === 0}
        buildReport={() =>
          buildSessionsReport({
            range,
            rangeLabel,
            deviceScopeLabel,
            currency: $displayCurrency,
            privacyMode: $privacyMode,
            sessions: sortedSessions,
            getProjectLabel: getSessionProjectLabel,
            totalFilteredCount: sessionPage?.total,
          })}
      />
    </div>
  </div>

  <div class="session-filter-panel">
    <div class="session-filter-row">
      <label class="session-filter-field session-search-field">
        <span class="session-search-icon" aria-hidden="true">{@html icons.search}</span>
        <input
          type="search"
          data-page-search
          bind:this={searchInput}
          bind:value={sessionSearch}
          oninput={onScheduleSessionAnalysis}
          placeholder="名称、会话 ID、模型或项目"
          aria-label="搜索会话名称、会话 ID、模型或项目"
        />
        {#if sessionSearch.length > 0}
          <button
            type="button"
            class="session-search-clear"
            aria-label="清空搜索"
            title="清空搜索"
            onclick={() => {
              sessionSearch = '';
              onScheduleSessionAnalysis();
              searchInput?.focus();
            }}
          >
            {@html icons.close}
          </button>
        {/if}
      </label>
      <div class="session-filter-field">
        <span>工具</span>
        <CustomSelect
          value={sessionToolFilter}
          options={[
            { key: '', label: '全部工具' },
            ...sessionFilterOptions.tools.map((o) => ({ key: o.key, label: o.label, count: o.session_count })),
          ]}
          ariaLabel="按工具筛选会话"
          onChange={(val) => { sessionToolFilter = val; onScheduleSessionAnalysis(); }}
        />
      </div>
      <div class="session-filter-field">
        <span>模型</span>
        <CustomSelect
          value={sessionModelFilter}
          options={[
            { key: '', label: '全部模型' },
            ...sessionFilterOptions.models.map((o) => ({ key: o.key, label: o.label, count: o.session_count })),
          ]}
          ariaLabel="按模型筛选会话"
          onChange={(val) => { sessionModelFilter = val; onScheduleSessionAnalysis(); }}
        />
      </div>
      <div class="session-filter-field">
        <span>项目</span>
        <CustomSelect
          value={sessionProjectFilter}
          options={cleanProjectOptions}
          ariaLabel="按项目筛选会话"
          onChange={(val) => { sessionProjectFilter = val; onScheduleSessionAnalysis(); }}
        />
      </div>
      <button type="button" class="btn-secondary session-clear-btn" disabled={!hasSessionFilters} onclick={onClearSessionFilters}>清除筛选</button>
    </div>
    {#if hasSessionFilters}
      <div class="session-active-filters" role="region" aria-label="当前筛选条件">
        {#if sessionSearch.trim()}
          <button
            type="button"
            class="session-filter-pill"
            title="移除关键词筛选"
            onclick={() => { sessionSearch = ''; onScheduleSessionAnalysis(); }}
          >
            <span>关键词：{sessionSearch.trim()}</span>
            <span class="pill-close" aria-hidden="true">{@html icons.close}</span>
          </button>
        {/if}
        {#if sessionToolFilter}
          <button
            type="button"
            class="session-filter-pill"
            title="移除工具筛选"
            onclick={() => { sessionToolFilter = ''; onScheduleSessionAnalysis(); }}
          >
            <span>工具：{selectedToolLabel}</span>
            <span class="pill-close" aria-hidden="true">{@html icons.close}</span>
          </button>
        {/if}
        {#if sessionModelFilter}
          <button
            type="button"
            class="session-filter-pill"
            title="移除模型筛选"
            onclick={() => { sessionModelFilter = ''; onScheduleSessionAnalysis(); }}
          >
            <span>模型：{selectedModelLabel}</span>
            <span class="pill-close" aria-hidden="true">{@html icons.close}</span>
          </button>
        {/if}
        {#if sessionProjectFilter}
          <button
            type="button"
            class="session-filter-pill"
            title="移除项目筛选"
            onclick={() => { sessionProjectFilter = ''; onScheduleSessionAnalysis(); }}
          >
            <span>项目：{selectedProjectLabel}</span>
            <span class="pill-close" aria-hidden="true">{@html icons.close}</span>
          </button>
        {/if}
      </div>
    {/if}
  </div>

  <OperationToast message={sessionActionError ? '' : sessionActionMessage} error={detailSession ? '' : sessionActionError} />
  <OperationToast error={sessionError} />

  {#if sessionLoading && (!sessionPage || sessionPage.sessions.length === 0)}
    <SessionLoading rows={sessionPageSize} />
  {:else if sessionPage && sessionPage.sessions.length > 0}
    <div class="session-sort-bar" role="group" aria-label="会话排序，仅对本页生效">
      <span class="session-sort-label">本页排序：</span>
      {#each sortOptions as opt}
        <button
          type="button"
          class="session-sort-chip"
          class:selected={sortBy === opt.key}
          aria-pressed={sortBy === opt.key}
          onclick={() => selectSort(opt.key)}
        >
          {opt.label}
          {#if sortBy === opt.key}<span class="sort-arrow" aria-hidden="true">{sortDir === 'desc' ? '↓' : '↑'}</span>{/if}
        </button>
      {/each}
    </div>
    {@const timelineUpdating = sessionLoading}
    <div class="session-timeline" class:is-updating={timelineUpdating} bind:this={timelineStart} aria-busy={sessionLoading}>
      {#if timelineUpdating}
        <div class="session-table-progress session-timeline-progress" aria-hidden="true"></div>
      {/if}
      {#each groups as group (group.key)}
          <div class="session-day" class:dated={!!group.label}>
            {#if group.label}<h2><span>{group.label}</span></h2>{/if}
            <ul>
              {#each group.sessions as session (sessionActionKey(session))}
                {@const projects = $privacyMode
                  ? session.project_ids.map((pid) => maskProjectName(getSessionProjectLabel(pid), pid)).filter(Boolean)
                  : sessionProjectLabels(session, getSessionProjectLabel)}
                {@const visibleTitle = $privacyMode ? maskSessionTitle(session.display_name, session.session_id) : (session.display_name ?? '未命名会话')}
                {@const state = resolveSessionActivityState(session, sessionActivity, $liveMinute)}
                {@const rate = sessionRateLabel(sessionRates, session, $liveMinute, $speedRateMode)}
                {@const rateLive = isLiveSessionRate(sessionRates, session, $liveMinute)}
                {@const eventTime = sessionEventTime(session)}
                <li>
                  <button type="button" class="session-entry" class:chosen={selectedKey === sessionActionKey(session)}
                    aria-haspopup="dialog" onclick={(event) => openDetails(session, event)}>
                    <span class="session-entry-main">
                      <span class="session-entry-title">
                        <strong title={$privacyMode ? visibleTitle : (session.display_name ?? undefined)}>{visibleTitle}</strong>
                        {#if state}<span class="session-activity">{state === 'generating' ? '进行中' : '近期活跃'}</span>{/if}
                      </span>
                      <span class="session-entry-meta">
                        {#if projects[0]}<span title={projects.join(' · ')}>{@html icons.projects}{projects[0]}</span>{/if}
                        <span>{@html icons.tools}{formatToolLabel(session.tool_id)}</span>
                        {#if session.models[0]?.model_id}
                          <span title={session.models[0].model_id}>{@html icons.models}{session.models[0].model_id}</span>
                        {/if}
                        {#if session.models.length > 1}<span>+{session.models.length - 1}</span>{/if}
                      </span>
                      <span class="session-entry-usage">
                        <span class="session-usage-track" title="相对本页最高 Token 用量" aria-hidden="true">
                          <span style:width={percentOf(session.total_tokens, largestTokens) + '%'}></span>
                        </span>
                        <span>缓存率 {sessionCacheRate(session)}</span>
                      </span>
                    </span>
                    <span class="session-entry-metric">
                      <span>Token 用量</span>
                      <span class="session-token-value">
                        <strong>{formatNumber(session.total_tokens)}</strong>
                        {#if session.usage_record_count > 0 && session.exact_records === session.usage_record_count}
                          <small class="session-entry-precision">精确</small>
                        {/if}
                      </span>
                      {#if rate}<small class:is-live-rate={rateLive} title={sessionRateTitle(sessionRates, session, $liveMinute, $speedRateMode)}>{rate}</small>{/if}
                    </span>
                    <span class="session-entry-metric session-entry-responses">
                      <span>{session.tool_id === 'antigravity' ? '响应 · 来源累计' : '响应次数'}</span>
                      <strong>{session.known_response_count === null ? '—' : formatNumber(session.known_response_count)}</strong>
                      {#if sortBy !== 'time'}
                        <small>{eventTime === null ? '时间未知' : relativeTime(eventTime, $liveMinute)}</small>
                      {/if}
                    </span>
                    <span class="session-entry-arrow" aria-hidden="true">{@html icons.chevronRight}</span>
                  </button>
                </li>
              {/each}
            </ul>
          </div>
        {/each}
    </div>
    <div class="data-pagination">
      <span class="data-pagination-info tabular" role="status">
        显示 <strong>{formatNumber(sessionPageStart)}–{formatNumber(sessionPageEnd)}</strong> / 共 <strong>{formatNumber(sessionPage.total)}</strong> 条会话
      </span>
      <div class="data-pagination-controls">
        <div class="data-page-size">
          <span>每页</span>
          <CustomSelect
            value={String(sessionPageSize)}
            options={pageSizeOptions}
            align="right"
            ariaLabel="设置每页会话数量"
            onChange={(val) => onSetSessionPageSize(Number(val))}
          />
        </div>
        <div class="data-page-nav" role="group" aria-label="会话分页">
          <button type="button" class="btn-secondary btn-page" disabled={sessionOffset === 0 || refreshing || isPaginating} onclick={() => handleSessionPage(0)} title="第一页">首页</button>
          <button type="button" class="btn-secondary btn-page" disabled={sessionOffset === 0 || refreshing || isPaginating} onclick={() => handleSessionPage(Math.max(0, sessionOffset - sessionPage.limit))}>上一页</button>
          <span class="data-page-indicator tabular">第 <strong>{sessionCurrentPage}</strong> / {sessionTotalPages} 页</span>
          <button type="button" class="btn-secondary btn-page" disabled={sessionOffset + sessionPage.limit >= sessionPage.total || refreshing || isPaginating} onclick={() => handleSessionPage(sessionOffset + sessionPage.limit)}>下一页</button>
          <button type="button" class="btn-secondary btn-page" disabled={sessionOffset + sessionPage.limit >= sessionPage.total || refreshing || isPaginating} onclick={() => handleSessionPage((sessionTotalPages - 1) * sessionPage.limit)} title="最后一页">末页</button>
        </div>
      </div>
    </div>
  {:else if sessionPage && sessionPage.total === 0 && hasSessionFilters}
    <div class="session-empty-state">
      <strong>没有匹配的会话</strong>
      <p>调整或清除筛选条件。</p>
      <button type="button" class="btn-secondary" onclick={onClearSessionFilters}>清除筛选</button>
    </div>
  {:else if sessionPage}
    <div class="session-empty-state">
      <strong>这个时间范围内没有会话用量</strong>
      <p>切换到“全部”查看历史会话。</p>
      <button type="button" class="btn-secondary" disabled={range === 'all'} onclick={onShowAllDates}>查看全部日期</button>
    </div>
  {:else if sessionError}
    <div class="session-empty-state">
      <strong>会话数据暂时无法读取</strong>
      <button type="button" class="btn-secondary" disabled={sessionLoading} onclick={() => void onLoadSessionAnalysis()}>重试</button>
    </div>
  {:else}
    <div class="session-empty-state" role="status">选择“会话分析”后会读取当前日期范围的会话。</div>
  {/if}
</section>

{#if detailSession}
  <SessionDetailsDrawer
    session={detailSession}
    projects={$privacyMode
      ? detailSession.project_ids.map((pid) => maskProjectName(getSessionProjectLabel(pid), pid)).filter(Boolean)
      : sessionProjectLabels(detailSession, getSessionProjectLabel)}
    {rangeLabel}
    historyLabel={!historyTools.has(detailSession.tool_id) ? null : readOnlyHistoryTools.has(detailSession.tool_id) ? '查看历史' : '编辑历史'}
    actionError={sessionActionError}
    historyLoading={historyOpening}
    historyError={historyOpenError}
    confirming={pendingSessionDeleteKey === selectedKey}
    deleting={deletingSessionKey === selectedKey}
    deleteDisabled={refreshing || deletingSessionKey !== ''}
    onClose={() => void closeDetails()}
    onHistory={() => void openHistory(detailSession)}
    onRequestDelete={() => onRequestSessionDelete(detailSession)}
    onCancelDelete={onCancelSessionDelete}
    onConfirmDelete={() => void onConfirmSessionDelete(detailSession)}
  />
{/if}

{#if historySession && SessionHistoryDialogComponent}
  {@const HistoryDialog = SessionHistoryDialogComponent}
  <HistoryDialog
    session={historySession}
    isGenerating={resolveSessionActivityState(historySession, sessionActivity, $liveMinute) === 'generating'}
    onClose={() => { historySession = null; }}
  />
{/if}
