<script lang="ts">
  import { adaptiveFitRow, adaptiveFitText } from './adaptiveFit';
  import { buildCostCandidates, buildTokenCandidates } from './adaptiveFormat';
  import { displayCurrency } from './displayCurrency';
  import { resolveSessionActivityState, type DeviceScope } from './dashboardView';
  import { formatCost, formatNumber, formatToolLabel, modelLabelTitle, percentOf, relativeTime, splitModelLabel } from './format';
  import type { HeatmapCalendar } from './heatmap';
  import { liveMinute } from './liveClock';
  import { maskProjectName, maskSessionTitle, privacyMode } from './privacyMode';
  import { isLiveSessionRate, sessionRateLabel, sessionRateTitle, speedRateMode, type SessionRates } from './sessionRates';
  import type { CardId } from './dashboardLayout';
  import type { CodexQuota, DashboardSnapshot, RemoteDevice, SessionActivity, SessionUsage, UsageBreakdown, UsageTotals } from './types';
  import QuotaMonitorCard from './cards/QuotaMonitorCard.svelte';
  import QuotaResetsCard from './cards/QuotaResetsCard.svelte';
  import CostBreakdownCard from './cards/CostBreakdownCard.svelte';
  import EfficiencyCard from './cards/EfficiencyCard.svelte';
  import DevicesSyncCard from './cards/DevicesSyncCard.svelte';
  import ActivitySummaryCard from './cards/ActivitySummaryCard.svelte';
  import BudgetCard from './cards/BudgetCard.svelte';
  import SubscriptionRoiCard from './cards/SubscriptionRoiCard.svelte';
  import type { BudgetStatusSnapshot, DashboardRange, SubscriptionPlan } from './types';
  import type { CardStyleMode } from './settingsController';
  import { DONUT_PALETTE, buildDonutSegments, sourcePulsePath, toolShortBadge } from './visualCharts';

  let {
    cardId,
    cardRows = 5,
    cardStyle = 'classic',
    snapshot,
    deviceScope = 'local',
    chartValues = [],
    local,
    activeTools = [],
    topToolTotal = 1,
    sortedModels = [],
    allModelTokens = 0,
    topModelTotal = 1,
    pendingActivity = [],
    visibleRecentSessions = [],
    sessionActivity = [],
    sessionRates = null,
    visibleProjects = [],
    allProjectTokens = 0,
    topProjectTotal = 1,
    activeAntigravityQuotas = [],
    activeCodexQuotas = [],
    codexQuotaRefreshing = false,
    onRefreshCodexQuota = null,
    remoteDevices = [],
    heatmapCalendar = null,
    cacheHitRate = '0',
    inputShareRate = '0',
    outputShareRate = '0',
    cacheShareRate = '0',
    reasoningShareRate = '0',
    cacheTokens = 0,
    range = 'all',
    customStart = '',
    customEnd = '',
    todayIso = '',
    billingCycleDay = 1,
    budgetStatus = null,
    subscriptionPlans = [],
    onNavigateTools = () => {},
    onNavigateModels = () => {},
    onNavigateSessions = () => {},
    onNavigateProjects = () => {},
    onNavigateQuota = () => {},
    onNavigateDevices = () => {},
    onNavigatePricing = () => {},
    onNavigateBudgetSettings = () => {},
    onSelectBillingCycle = undefined,
    onInspectTool = undefined,
    onInspectModel = undefined,
    onInspectProject = undefined,
    onInspectSession = undefined,
    onInspectActivity = undefined,
  }: {
    cardId: CardId;
    cardRows?: number;
    cardStyle?: CardStyleMode;
    snapshot: DashboardSnapshot;
    deviceScope?: DeviceScope;
    chartValues?: DashboardSnapshot['daily'];
    local: UsageTotals | undefined;
    activeTools?: UsageBreakdown[];
    topToolTotal?: number;
    sortedModels?: UsageBreakdown[];
    allModelTokens?: number;
    topModelTotal?: number;
    pendingActivity?: SessionActivity[];
    visibleRecentSessions?: SessionUsage[];
    sessionActivity?: SessionActivity[];
    sessionRates?: SessionRates | null;
    visibleProjects?: UsageBreakdown[];
    allProjectTokens?: number;
    topProjectTotal?: number;
    activeAntigravityQuotas?: DashboardSnapshot['antigravity_quota'];
    activeCodexQuotas?: CodexQuota[];
    codexQuotaRefreshing?: boolean;
    onRefreshCodexQuota?: (() => void) | null;
    remoteDevices?: RemoteDevice[];
    heatmapCalendar?: HeatmapCalendar | null;
    cacheHitRate?: string;
    inputShareRate?: string;
    outputShareRate?: string;
    cacheShareRate?: string;
    reasoningShareRate?: string;
    cacheTokens?: number;
    range?: DashboardRange;
    customStart?: string;
    customEnd?: string;
    todayIso?: string;
    billingCycleDay?: number;
    budgetStatus?: BudgetStatusSnapshot | null;
    subscriptionPlans?: SubscriptionPlan[];
    onNavigateTools?: () => void;
    onNavigateModels?: () => void;
    onNavigateSessions?: () => void;
    onNavigateProjects?: () => void;
    onNavigateQuota?: () => void;
    onNavigateDevices?: () => void;
    onNavigatePricing?: () => void;
    onNavigateBudgetSettings?: () => void;
    onSelectBillingCycle?: () => void;
    onInspectTool?: (toolId: string) => void;
    onInspectModel?: (modelId: string) => void;
    onInspectProject?: (projectId: string) => void;
    onInspectSession?: (session: SessionUsage) => void;
    onInspectActivity?: (activity: SessionActivity) => void;
  } = $props();

</script>

{#snippet toolRowBody(tool: UsageBreakdown, idx: number)}
  <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 96 }}>
    <span class="rank-title">
      {#if cardStyle === 'visual'}
        <span class="rank-legend-dot" style={`background-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}`} aria-hidden="true"></span>
      {/if}
      <span class="rank-num tabular">{String(idx + 1).padStart(2, '0')}</span>
      <span class="rank-label" title={tool.label}>{tool.label}</span>
    </span>
    <span class="rank-meta">
      <span class="rank-value tabular" use:adaptiveFitText={{ candidates: buildTokenCandidates(tool.total_tokens) }}></span>
      <span class="rank-share tabular">{percentOf(tool.total_tokens, local?.total_tokens ?? topToolTotal).toFixed(1)}%</span>
    </span>
  </div>
  <div class="rank-track">
    <div class="rank-fill" style={cardStyle === 'visual' ? `width: ${percentOf(tool.total_tokens, topToolTotal)}%; --bar-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}` : `width: ${percentOf(tool.total_tokens, topToolTotal)}%`}></div>
  </div>
{/snippet}

{#snippet modelRowBody(model: UsageBreakdown, idx: number)}
  {@const info = splitModelLabel(model.label)}
  <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 112 }}>
    <span class="rank-title">
      {#if cardStyle === 'visual'}
        <span class="rank-legend-dot" style={`background-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}`} aria-hidden="true"></span>
      {/if}
      <span class="rank-num tabular">{String(idx + 1).padStart(2, '0')}</span>
      <strong title={modelLabelTitle(model.label)} aria-label={info.provider ? `${info.name}，供应商：${info.provider}` : info.name}>{info.name}</strong>
    </span>
    <span class="rank-meta">
      <span
        class="rank-value tabular"
        use:adaptiveFitText={{ candidates: buildTokenCandidates(model.total_tokens), priority: 0, title: `${formatNumber(model.total_tokens)} Token` }}
      ></span>
      {#if model.estimated_cost_microusd != null && cardStyle !== 'visual'}
        {@const cost = formatCost(model.estimated_cost_microusd, $displayCurrency)}
        <span
          class="panel-tag small-cost-tag tabular"
          use:adaptiveFitText={{ candidates: buildCostCandidates(model.estimated_cost_microusd, $displayCurrency), priority: 1, title: `预估费用：${cost}` }}
        ></span>
      {/if}
      <span class="rank-share tabular">{percentOf(model.total_tokens, allModelTokens).toFixed(1)}%</span>
    </span>
  </div>
  <div class="rank-track">
    <div class="rank-fill model-fill" style={cardStyle === 'visual' ? `width: ${percentOf(model.total_tokens, topModelTotal)}%; --bar-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}` : `width: ${percentOf(model.total_tokens, topModelTotal)}%`}></div>
  </div>
{/snippet}

{#snippet projectRowBody(project: UsageBreakdown, idx: number)}
  {@const projectTitle = $privacyMode ? maskProjectName(project.label, project.key) : project.label}
  <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 112 }}>
    <span class="rank-title">
      {#if cardStyle === 'visual'}
        <span class="rank-legend-dot" style={`background-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}`} aria-hidden="true"></span>
      {/if}
      <span class="rank-num tabular">{String(idx + 1).padStart(2, '0')}</span>
      <strong title={projectTitle}>{projectTitle}</strong>
    </span>
    <span class="rank-meta">
      <span class="rank-value tabular" use:adaptiveFitText={{ candidates: buildTokenCandidates(project.total_tokens) }}></span>
      <span class="rank-share tabular">{percentOf(project.total_tokens, allProjectTokens).toFixed(1)}%</span>
    </span>
  </div>
  <div class="rank-track">
    <div class="rank-fill project-fill" style={cardStyle === 'visual' ? `width: ${percentOf(project.total_tokens, topProjectTotal)}%; --bar-color: ${DONUT_PALETTE[idx % DONUT_PALETTE.length]}` : `width: ${percentOf(project.total_tokens, topProjectTotal)}%`}></div>
  </div>
{/snippet}

{#snippet donutChart(values: number[])}
  {@const segments = buildDonutSegments(values, 36)}
  <div class="donut-chart-box" aria-hidden="true">
    <svg class="donut-chart-svg" viewBox="0 0 100 100">
      <circle cx="50" cy="50" r="36" fill="none" stroke="var(--bg-secondary)" stroke-width="14" />
      {#each segments as seg}
        <circle
          cx="50"
          cy="50"
          r="36"
          fill="none"
          stroke={seg.color}
          stroke-width="14"
          stroke-dasharray={seg.dashArray}
          stroke-dashoffset={seg.dashOffset}
        />
      {/each}
    </svg>
  </div>
{/snippet}

{#snippet activityRowBody(activity: SessionActivity, index: number)}
  {@const rate = sessionRateLabel(sessionRates, activity, $liveMinute, $speedRateMode)}
  {@const rateLive = isLiveSessionRate(sessionRates, activity, $liveMinute)}
  {@const actTitle = $privacyMode ? maskSessionTitle(activity.display_name, activity.session_id) : (activity.display_name || '未命名会话')}
  {@const badge = toolShortBadge(activity.tool_id)}
  <span class="recent-session-rank tabular">{String(index + 1).padStart(2, '0')}</span>
  {#if cardStyle === 'visual'}
    <span class="recent-session-avatar" style={`color: ${badge.color}; background-color: ${badge.bg}`} aria-hidden="true">{badge.label}</span>
  {/if}
  <span class="recent-session-main">
    <strong title={actTitle}>{actTitle}</strong>
    <small>{[formatToolLabel(activity.tool_id), activity.model_id, relativeTime(activity.observed_at_ms, $liveMinute)].filter(Boolean).join(' · ')}</small>
  </span>
  <span class="recent-session-right">
    {#if activity.state === 'generating'}
      <span class="recent-session-status generating" title="任务日志仍在更新，等待结束事件">
        <span class="recent-session-spinner" aria-hidden="true"></span>进行中
      </span>
    {:else}
      <span class="recent-session-status recent" title="最近检测到会话活动">
        <span class="recent-session-live-dot" aria-hidden="true"></span>近期活跃
      </span>
    {/if}
    <span class="recent-session-pending-value">
      用量待更新
      {#if rate}<small class="session-token-rate" class:is-live={rateLive} title={sessionRateTitle(sessionRates, activity, $liveMinute, $speedRateMode)}>{rate}</small>{/if}
    </span>
  </span>
{/snippet}

{#snippet sessionRowBody(session: SessionUsage, index: number)}
  {@const actState = resolveSessionActivityState(session, sessionActivity, $liveMinute)}
  {@const rate = sessionRateLabel(sessionRates, session, $liveMinute, $speedRateMode)}
  {@const rateLive = isLiveSessionRate(sessionRates, session, $liveMinute)}
  {@const sessTitle = $privacyMode ? maskSessionTitle(session.display_name, session.session_id) : (session.display_name ?? '未命名会话')}
  {@const badge = toolShortBadge(session.tool_id)}
  <span class="recent-session-rank tabular">{String(index + pendingActivity.length + 1).padStart(2, '0')}</span>
  {#if cardStyle === 'visual'}
    <span class="recent-session-avatar" style={`color: ${badge.color}; background-color: ${badge.bg}`} aria-hidden="true">{badge.label}</span>
  {/if}
  <span class="recent-session-main">
    <strong title={$privacyMode ? sessTitle : (session.display_name ?? session.session_id)}>
      {sessTitle}
    </strong>
    <small>
      {[
        formatToolLabel(session.tool_id),
        session.models[0]?.model_id,
        relativeTime(session.last_event_at_ms ?? session.activity_observed_at_ms, $liveMinute),
      ]
        .filter(Boolean)
        .join(' · ')}
    </small>
  </span>
  <span class="recent-session-right">
    {#if actState === 'generating'}
      <span class="recent-session-status generating" title="任务日志仍在更新，等待结束事件">
        <span class="recent-session-spinner" aria-hidden="true"></span>进行中
      </span>
    {:else if actState === 'recent'}
      <span class="recent-session-status recent" title="最近检测到会话活动">
        <span class="recent-session-live-dot" aria-hidden="true"></span>近期活跃
      </span>
    {/if}
    <span class="recent-session-value tabular">
      <span use:adaptiveFitText={{ candidates: buildTokenCandidates(session.total_tokens) }}></span>
      {#if rate}<small class="session-token-rate" class:is-live={rateLive} title={sessionRateTitle(sessionRates, session, $liveMinute, $speedRateMode)}>{rate}</small>{/if}
    </span>
  </span>
{/snippet}

{#if cardId === 'tools'}
  <section class="panel-card">
    <div class="panel-head">
      <div>
        <h2>工具用量分布</h2>
      </div>
      <button type="button" class="panel-tag" onclick={onNavigateTools}>查看明细 →</button>
    </div>

    {#if activeTools.length > 0}
      {@const visibleTools = activeTools.slice(0, cardRows)}
      <div class:donut-rank-layout={cardStyle === 'visual'}>
        {#if cardStyle === 'visual'}
          {@render donutChart(visibleTools.map((t) => t.total_tokens))}
        {/if}
        <div class="rank-list">
          {#each visibleTools as tool, idx}
            {#if onInspectTool}
              <button type="button" class="rank-item rank-item-btn" onclick={() => onInspectTool(tool.key)}>
                {@render toolRowBody(tool, idx)}
              </button>
            {:else}
              <div class="rank-item">
                {@render toolRowBody(tool, idx)}
              </div>
            {/if}
          {/each}
        </div>
      </div>
    {:else}
      <div class="empty-box">暂无工具消耗记录</div>
    {/if}
  </section>

{:else if cardId === 'models'}
  <section class="panel-card model-usage-card">
    <div class="panel-head">
      <div>
        <h2>模型用量分布</h2>
      </div>
      <button type="button" class="panel-tag" onclick={onNavigateModels}>查看明细 →</button>
    </div>

    {#if sortedModels.length > 0}
      {@const visibleModels = sortedModels.slice(0, cardRows)}
      <div class:donut-rank-layout={cardStyle === 'visual'}>
        {#if cardStyle === 'visual'}
          {@render donutChart(visibleModels.map((m) => m.total_tokens))}
        {/if}
        <div class="rank-list">
          {#each visibleModels as model, idx}
            {#if onInspectModel}
              <button type="button" class="rank-item rank-item-btn" onclick={() => onInspectModel(model.key)}>
                {@render modelRowBody(model, idx)}
              </button>
            {:else}
              <div class="rank-item">
                {@render modelRowBody(model, idx)}
              </div>
            {/if}
          {/each}
        </div>
      </div>
    {:else}
      <div class="empty-box">暂无模型消耗记录</div>
    {/if}
  </section>

{:else if cardId === 'sessions'}
  <section class="panel-card">
    <div class="panel-head">
      <div>
        <h2>本机最近会话</h2>
      </div>
      <button type="button" class="panel-tag" onclick={onNavigateSessions}>查看全部 →</button>
    </div>

    {#if deviceScope !== 'all' && deviceScope !== 'local'}
      <div class="empty-box">远端会话明细和实时状态暂未同步</div>
    {:else if pendingActivity.length > 0 || visibleRecentSessions.length > 0}
      <div class="recent-session-list">
        {#each pendingActivity as activity, index (`${activity.tool_id}:${activity.session_id}`)}
          {#if onInspectActivity}
            <button type="button" class="recent-session-row recent-session-row-btn" onclick={() => onInspectActivity(activity)}>
              {@render activityRowBody(activity, index)}
            </button>
          {:else}
            <div class="recent-session-row">
              {@render activityRowBody(activity, index)}
            </div>
          {/if}
        {/each}
        {#each visibleRecentSessions as session, index}
          {#if onInspectSession}
            <button type="button" class="recent-session-row recent-session-row-btn" use:adaptiveFitRow={{ minTitleWidth: 120 }} onclick={() => onInspectSession(session)}>
              {@render sessionRowBody(session, index)}
            </button>
          {:else}
            <div class="recent-session-row" use:adaptiveFitRow={{ minTitleWidth: 120 }}>
              {@render sessionRowBody(session, index)}
            </div>
          {/if}
        {/each}
      </div>
    {:else}
      <div class="empty-box">当前范围暂无会话记录</div>
    {/if}
  </section>

{:else if cardId === 'sources'}
  <section class="panel-card">
    <div class="panel-head">
      <div>
        <h2>本机采集源状态</h2>
      </div>
      <button type="button" class="panel-tag" onclick={onNavigateTools}>运行明细 →</button>
    </div>

    {#if snapshot.source_health.length > 0}
      {#if cardStyle === 'visual'}
        <div class="source-health-grid">
          {#each snapshot.source_health.slice(0, cardRows) as source}
            {@const badge = toolShortBadge(source.tool_id)}
            <div class="source-health-card" title={`上次扫描：${relativeTime(source.last_scan_ms, $liveMinute)}`}>
              <div class="source-health-card-top">
                <span class="recent-session-avatar" style={`color: ${badge.color}; background-color: ${badge.bg}`} aria-hidden="true">{badge.label}</span>
                <span
                  class="source-health-pill"
                  class:complete={source.status === 'complete'}
                  class:partial={source.status === 'partial'}
                  class:degraded={source.status === 'degraded'}
                >
                  <span class="source-pill-dot" aria-hidden="true"></span>
                  {source.status === 'complete' ? '正常' : source.status === 'partial' ? '部分' : source.status === 'degraded' ? '异常' : '未知'}
                </span>
              </div>
              <div class="source-health-card-bottom">
                <div class="source-health-card-info">
                  <strong>{formatToolLabel(source.tool_id)}</strong>
                  <small>{source.source_count} 个来源</small>
                </div>
                <svg class="source-pulse-svg" viewBox="0 0 38 20" aria-hidden="true">
                  <path
                    d={sourcePulsePath(source.status)}
                    fill="none"
                    stroke={source.status === 'complete' ? 'var(--color-exact)' : source.status === 'partial' ? '#d97706' : 'var(--color-danger)'}
                    stroke-width="1.6"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </svg>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="source-health-list">
          {#each snapshot.source_health.slice(0, cardRows) as source}
            <div class="source-health-row">
              <span
                class="source-status-dot"
                class:complete={source.status === 'complete'}
                class:partial={source.status === 'partial'}
                class:degraded={source.status === 'degraded'}
              ></span>
              <span class="source-health-name">{formatToolLabel(source.tool_id)}</span>
              <span class="source-health-meta">
                {relativeTime(source.last_scan_ms, $liveMinute)} · {source.source_count} 个来源
              </span>
              <span
                class="source-health-status"
                class:complete={source.status === 'complete'}
                class:partial={source.status === 'partial'}
                class:degraded={source.status === 'degraded'}
              >
                {source.status === 'complete' ? '正常' : source.status === 'partial' ? '部分' : source.status === 'degraded' ? '异常' : '未知'}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    {:else}
      <div class="empty-box">暂无采集来源检查点</div>
    {/if}
  </section>

{:else if cardId === 'projects'}
  <section class="panel-card">
    <div class="panel-head">
      <div>
        <h2>项目用量分布</h2>
      </div>
      <button type="button" class="panel-tag" onclick={onNavigateProjects}>查看明细 →</button>
    </div>

    {#if visibleProjects.length > 0}
      {@const shownProjects = visibleProjects.slice(0, cardRows)}
      <div class:donut-rank-layout={cardStyle === 'visual'}>
        {#if cardStyle === 'visual'}
          {@render donutChart(shownProjects.map((p) => p.total_tokens))}
        {/if}
        <div class="rank-list">
          {#each shownProjects as project, idx}
            {#if onInspectProject}
              <button type="button" class="rank-item rank-item-btn" onclick={() => onInspectProject(project.key)}>
                {@render projectRowBody(project, idx)}
              </button>
            {:else}
              <div class="rank-item">
                {@render projectRowBody(project, idx)}
              </div>
            {/if}
          {/each}
        </div>
      </div>
    {:else}
      <div class="empty-box">暂无工作区项目记录</div>
    {/if}
  </section>

{:else if cardId === 'quotas'}
  <QuotaMonitorCard
    {cardRows}
    {activeCodexQuotas}
    {activeAntigravityQuotas}
    {codexQuotaRefreshing}
    {onRefreshCodexQuota}
    {onNavigateQuota}
  />

{:else if cardId === 'cost'}
  <CostBreakdownCard
    {cardRows}
    {local}
    {sortedModels}
    {budgetStatus}
    {subscriptionPlans}
    {range}
    rangeStartMs={snapshot.range_start_ms}
    rangeEndMs={snapshot.range_end_ms}
    {customStart}
    {customEnd}
    {todayIso}
    {billingCycleDay}
    dailyCount={chartValues.length}
    {onNavigatePricing}
    {onNavigateBudgetSettings}
  />

{:else if cardId === 'budget'}
  <BudgetCard {cardRows} {budgetStatus} {onNavigateBudgetSettings} />

{:else if cardId === 'subscription_roi'}
  <SubscriptionRoiCard
    {local}
    tools={activeTools}
    plans={subscriptionPlans}
    {range}
    rangeStartMs={snapshot.range_start_ms}
    rangeEndMs={snapshot.range_end_ms}
    {customStart}
    {customEnd}
    {todayIso}
    {billingCycleDay}
    dailyCount={chartValues.length}
    {onNavigatePricing}
    {onSelectBillingCycle}
  />

{:else if cardId === 'efficiency'}
  <EfficiencyCard
    {local}
    {cacheHitRate}
    {inputShareRate}
    {outputShareRate}
    {cacheShareRate}
    {reasoningShareRate}
    {cacheTokens}
  />

{:else if cardId === 'devices'}
  <DevicesSyncCard {cardRows} {snapshot} {remoteDevices} {onNavigateDevices} />

{:else if cardId === 'activity'}
  <ActivitySummaryCard {snapshot} {deviceScope} daily={chartValues} {heatmapCalendar} />

{:else if cardId === 'resets'}
  <QuotaResetsCard {activeCodexQuotas} {activeAntigravityQuotas} {onNavigateQuota} />
{/if}
