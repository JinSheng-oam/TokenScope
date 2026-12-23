<script lang="ts">
  import { get } from 'svelte/store';
  import { displayCurrency } from './displayCurrency';
  import { findActivityForSession, type DeviceScope, type TrendViewMode } from '../lib/dashboardView';
  import UsageCurve from './UsageCurve.svelte';
  import UsageHeatmap from './UsageHeatmap.svelte';
  import HeatmapSettingsPanel from './HeatmapSettingsPanel.svelte';
  import { describeHeatmapRangeMode, heatmapConfig, normalizeHeatmapConfig, restoreHeatmapConfig, type HeatmapConfig } from './heatmapConfig';
  import { replaceTrendTooltipFields, trendTooltipFields, type TrendTooltipField } from './trendTooltip';
  import { adaptiveFitRow, adaptiveFitText } from './adaptiveFit';
  import { buildCostCandidates, buildNaturalTokenCandidates } from './adaptiveFormat';
  import { formatCost, formatNumber, percentOf } from '../lib/format';
  import type { ChartPoint } from '../lib/dashboardView';
  import type { HeatmapCalendar, HeatmapCell } from '../lib/heatmap';
  import { icons } from '../lib/icons';
  import RollingNumber from './RollingNumber.svelte';
  import ExportMenu from './ExportMenu.svelte';
  import { privacyMode } from './privacyMode';
  import { buildOverviewReport } from './reportExport';
  import { type SessionRates } from './sessionRates';
  import { liveMinute } from '../lib/liveClock';
  import type {
    BudgetStatusSnapshot,
    CodexQuota,
    DashboardRange,
    DashboardSnapshot,
    RemoteDevice,
    SessionActivity,
    SessionUsage,
    SubscriptionPlan,
    UsageBreakdown,
    UsageTotals,
  } from '../lib/types';
  import {
    loadDashboardLayout,
    loadDashboardCardGap,
    loadDashboardCardRows,
    saveDashboardLayout,
    saveDashboardCardGap,
    saveDashboardCardRows,
    resetDashboardLayout,
    reorderCards,
    updateCardWidth,
    updateCardWidths,
    updateCardRows,
    setCardVisibility,
    CARD_CATALOG,
    CARD_GAP_OPTIONS,
    CARD_MIN_FRAC,
    CARD_ROWS_MAX,
    CARD_ROWS_MIN,
    DEFAULT_CARD_GAP,
    DEFAULT_CARD_ROWS,
    DEFAULT_DASHBOARD_CARDS,
    ROW_EPS,
    buildRowGridColumns,
    cardWidthToFraction,
    cardWidthToGridClass,
    cardWidthToSpan,
    collectRowSeamFracs,
    formatCardWidthPercent,
    fractionToCardWidth,
    packCardsIntoRows,
    snapResizeWidth,
    type CardGap,
    type CardId,
    type CardRows,
    type CardWidth,
    type DashboardCardConfig,
  } from './dashboardLayout';
  import AddCardDialog from './AddCardDialog.svelte';
  import OverviewSupportCard from './OverviewSupportCard.svelte';
  import RowStepper from './RowStepper.svelte';
  import type { CardStyleMode } from './settingsController';
  import { buildSparklinePaths } from './visualCharts';

  export let snapshot: DashboardSnapshot;
  export let deviceScope: DeviceScope = 'local';
  export let deviceScopeLabel: string = '本机设备';
  export let range: DashboardRange = 'all';
  export let rangeLabel: string = '全部';
  export let customStart: string = '';
  export let customEnd: string = '';
  export let todayIso: string = '';
  export let billingCycleDay: number = 1;
  export let budgetStatus: BudgetStatusSnapshot | null = null;
  export let subscriptionPlans: SubscriptionPlan[] = [];
  export let sessionActivity: SessionActivity[] = [];
  export let sessionRates: SessionRates | null = null;
  export let local: UsageTotals | undefined;
  export let tools: UsageBreakdown[] | undefined = undefined;
  export let sortedModels: UsageBreakdown[] = [];
  export let topModelTotal: number = 1;
  export let scopedProjects: UsageBreakdown[] = [];
  export let activeAntigravityQuotas: DashboardSnapshot['antigravity_quota'] = [];
  export let activeCodexQuotas: CodexQuota[] = [];
  export let codexQuotaRefreshing = false;
  export let onRefreshCodexQuota: (() => void) | null = null;
  export let remoteDevices: RemoteDevice[] = [];
  export let exactRatio: string;
  export let cacheHitRate: string;
  export let inputShareRate: string;
  export let outputShareRate: string;
  export let cacheShareRate: string;
  export let reasoningShareRate: string;
  export let cacheTokens: number;
  export let trendViewMode: TrendViewMode;
  export let hoveredCurveIndex: number | null;
  export let hoveredHeatmapCell: HeatmapCell | null;
  export let chartValues: DashboardSnapshot['daily'];
  export let chartMax: number;
  export let chartPoints: ChartPoint[];
  export let hoveredCurvePoint: ChartPoint | null;
  export let heatmapCalendar: HeatmapCalendar;
  export let topToolTotal: number;
  export let onSwitchTrendView: (mode: TrendViewMode) => void;
  export let cardStyle: CardStyleMode = 'classic';
  export let onNavigateTools: () => void;
  export let onNavigateSessions: () => void;
  export let onNavigateModels: () => void = () => {};
  export let onNavigateProjects: () => void = () => {};
  export let onNavigateQuota: () => void = () => {};
  export let onNavigateDevices: () => void = () => {};
  export let onNavigatePricing: () => void = () => {};
  export let onNavigateBudgetSettings: () => void = () => {};
  export let onSelectBillingCycle: (() => void) | undefined = undefined;
  export let onSelectDate: ((date: string) => void) | undefined = undefined;
  export let onInspectTool: ((toolId: string) => void) | undefined = undefined;
  export let onInspectModel: ((modelId: string) => void) | undefined = undefined;
  export let onInspectProject: ((projectId: string) => void) | undefined = undefined;
  export let onInspectSession: ((session: SessionUsage) => void) | undefined = undefined;
  export let onInspectActivity: ((activity: SessionActivity) => void) | undefined = undefined;
  export let rollingNumbersEnabled = true;
  export let isEditingLayout = false;
  export let onToggleEditLayout: () => void = () => {};
  export let onOpenShare: (() => void) | undefined = undefined;

  let cards: DashboardCardConfig[] = loadDashboardLayout();
  let cardGap = loadDashboardCardGap();
  let cardRows: CardRows = loadDashboardCardRows();
  interface ActiveResize {
    leftId: CardId;
    rightId: CardId | null;
    leftStartFrac: number;
    leftStartEdgeFrac: number;
    pairTotalFrac: number;
    maxSelfFrac: number;
    rowInnerWidth: number;
    startClientX: number;
    leftFrac: number;
    rightFrac: number;
    snapTargets: number[];
    snappedEdgeFrac: number | null;
  }

  let showAddCardModal = false;
  let draggedIndex: number | null = null;
  let dragOverIndex: number | null = null;
  let overviewGridEl: HTMLElement | null = null;
  let activeResize: ActiveResize | null = null;
  let resizeRafId: number | null = null;
  let pendingResizeClientX = 0;
  let pendingResizeBypassSnap = false;

  interface EditSnapshot {
    cards: DashboardCardConfig[];
    cardGap: CardGap;
    cardRows: CardRows;
    heatmap: HeatmapConfig;
    tooltipFields: TrendTooltipField[];
  }
  let wasEditingLayout = false;
  let editSnapshot: EditSnapshot | null = null;

  $: if (isEditingLayout && !wasEditingLayout) {
    wasEditingLayout = true;
    editSnapshot = {
      cards: cards.map((card) => ({ ...card })),
      cardGap,
      cardRows,
      heatmap: normalizeHeatmapConfig(get(heatmapConfig)),
      tooltipFields: [...get(trendTooltipFields)],
    };
  } else if (!isEditingLayout && wasEditingLayout) {
    wasEditingLayout = false;
    editSnapshot = null;
  }

  $: visibleCards = cards.filter((c) => c.visible);
  $: packedRows = packCardsIntoRows(visibleCards);
  $: visibleCardIndexMap = new Map(visibleCards.map((c, i) => [c.id, i]));
  $: resizeOverrides = activeResize
    ? new Map<CardId, number>([
        [activeResize.leftId, activeResize.leftFrac],
        ...(activeResize.rightId ? [[activeResize.rightId, activeResize.rightFrac] as [CardId, number]] : []),
      ])
    : undefined;

  $: sessionsCardRows = cards.find((c) => c.id === 'sessions')?.rows ?? cardRows;
  $: recentSessions = snapshot.session_usage.sessions.slice(0, sessionsCardRows);
  $: pendingActivity = sessionActivity.filter(
    (item) =>
      Boolean(item.display_name?.trim()) &&
      item.observed_at_ms - $liveMinute <= 60_000 &&
      Math.max(0, $liveMinute - item.observed_at_ms) <= 120_000 &&
      !recentSessions.some((session) => findActivityForSession(session, sessionActivity)?.session_id === item.session_id)
  ).slice(0, sessionsCardRows);
  $: visibleRecentSessions = recentSessions.slice(0, Math.max(0, sessionsCardRows - pendingActivity.length));
  $: activeTools = tools ?? snapshot.by_tool;
  $: untimedRecordCount = activeTools.reduce((sum, tool) => sum + tool.untimed_records, 0);
  $: heatmapRangeLabel = `${heatmapCalendar.rangeStartDate} 至 ${heatmapCalendar.rangeEndDate}`;

  $: allModelTokens = sortedModels.reduce((sum, m) => sum + m.total_tokens, 0);
  $: rawOverviewProjects = scopedProjects.filter((p) => p.key !== 'no-project' && p.label !== '未关联项目');
  // 项目用量分布默认按名称归并同名工作区，未命名工作区保持独立（与项目分析页的归并模式一致）。
  $: overviewProjectGroups = (() => {
    const byGroup = new Map<string, { project: UsageBreakdown; merged: boolean }>();
    for (const row of rawOverviewProjects) {
      const anonymous =
        !row.label || row.label === '项目名称未提供' || (row.label === row.key && row.key.startsWith('prj_'));
      const groupId = anonymous ? `unnamed:${row.key}` : `name:${row.label.trim().toLowerCase()}`;
      const existing = byGroup.get(groupId);
      if (existing) {
        existing.project.total_tokens += row.total_tokens;
        existing.project.record_count += row.record_count;
        existing.project.exact_records += row.exact_records;
        existing.project.aggregate_records += row.aggregate_records;
        existing.project.estimated_records += row.estimated_records;
        existing.project.unknown_precision_records += row.unknown_precision_records;
        existing.project.untimed_records += row.untimed_records;
        if (row.estimated_cost_microusd !== null) {
          existing.project.estimated_cost_microusd =
            (existing.project.estimated_cost_microusd ?? 0) + row.estimated_cost_microusd;
        }
        if (row.tool_ids?.length) {
          existing.project.tool_ids = [
            ...new Set([...(existing.project.tool_ids ?? []), ...row.tool_ids]),
          ];
        }
        existing.merged = true;
      } else {
        byGroup.set(groupId, {
          project: { ...row, ...(row.tool_ids?.length ? { tool_ids: [...row.tool_ids] } : {}) },
          merged: false,
        });
      }
    }
    return Array.from(byGroup.values()).sort(
      (a, b) => b.project.total_tokens - a.project.total_tokens,
    );
  })();
  $: visibleProjects = overviewProjectGroups.map((group) => group.project);
  $: mergedProjectKeys = new Set(
    overviewProjectGroups.filter((group) => group.merged).map((group) => group.project.key),
  );
  $: allProjectTokens = visibleProjects.reduce((sum, p) => sum + p.total_tokens, 0);
  $: topProjectTotal = Math.max(1, ...visibleProjects.map((p) => p.total_tokens));

  function inspectOverviewProject(projectId: string) {
    // 归并后的项目包含多个工作区，会话筛选只支持单个工作区，跳转到项目分析页查看明细。
    if (mergedProjectKeys.has(projectId)) {
      onNavigateProjects();
      return;
    }
    onInspectProject?.(projectId);
  }

  function handleDragStart(e: DragEvent, index: number) {
    draggedIndex = index;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = 'move';
      e.dataTransfer.setData('text/plain', String(index));
      const target = e.currentTarget as HTMLElement | null;
      const cardEl = target?.closest('.overview-card-wrapper') as HTMLElement | null;
      if (cardEl && e.dataTransfer.setDragImage) {
        e.dataTransfer.setDragImage(cardEl, 30, 20);
      }
    }
  }

  function handleDragEnter(e: DragEvent, index: number) {
    if (draggedIndex === null || draggedIndex === index) return;
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = 'move';
    }
    dragOverIndex = index;
  }

  function handleDragOver(e: DragEvent, index: number) {
    if (draggedIndex === null || draggedIndex === index) return;
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = 'move';
    }
    dragOverIndex = index;
  }

  function handleDrop(e: DragEvent, targetIndex: number) {
    const fromIndex = draggedIndex;
    if (fromIndex === null) return;

    e.preventDefault();
    e.stopPropagation();
    handleDragEnd();
    if (fromIndex === targetIndex) return;

    const sourceCard = visibleCards[fromIndex];
    const targetCard = visibleCards[targetIndex];
    if (!sourceCard || !targetCard) return;

    const sourceIndexInAll = cards.findIndex((c) => c.id === sourceCard.id);
    const targetIndexInAll = cards.findIndex((c) => c.id === targetCard.id);

    cards = reorderCards(cards, sourceIndexInAll, targetIndexInAll);
    saveDashboardLayout(cards);
  }

  function handleDragEnd() {
    draggedIndex = null;
    dragOverIndex = null;
  }

  function handleMoveCard(index: number, delta: number) {
    const targetIndex = index + delta;
    if (targetIndex < 0 || targetIndex >= visibleCards.length) return;

    const sourceCard = visibleCards[index];
    const targetCard = visibleCards[targetIndex];
    if (!sourceCard || !targetCard) return;

    const sourceIndexInAll = cards.findIndex((c) => c.id === sourceCard.id);
    const targetIndexInAll = cards.findIndex((c) => c.id === targetCard.id);

    cards = reorderCards(cards, sourceIndexInAll, targetIndexInAll);
    saveDashboardLayout(cards);
  }

  function clamp(value: number, min: number, max: number): number {
    return Math.min(max, Math.max(min, value));
  }

  function applyResizeClientX(clientX: number, bypassSnap = false) {
    if (!activeResize || activeResize.rowInnerWidth <= 0) return;
    const deltaFrac = (clientX - activeResize.startClientX) / activeResize.rowInnerWidth;
    const rawLeft = activeResize.leftStartFrac + deltaFrac;
    const maxLeft = activeResize.rightId
      ? Math.max(CARD_MIN_FRAC, activeResize.pairTotalFrac - CARD_MIN_FRAC)
      : Math.max(CARD_MIN_FRAC, activeResize.maxSelfFrac);
    const snapped = bypassSnap
      ? { leftFrac: clamp(rawLeft, CARD_MIN_FRAC, maxLeft), snappedEdgeFrac: null }
      : snapResizeWidth(
          rawLeft,
          activeResize.leftStartEdgeFrac,
          CARD_MIN_FRAC,
          maxLeft,
          activeResize.snapTargets
        );

    if (activeResize.rightId) {
      activeResize = {
        ...activeResize,
        leftFrac: snapped.leftFrac,
        rightFrac: activeResize.pairTotalFrac - snapped.leftFrac,
        snappedEdgeFrac: snapped.snappedEdgeFrac,
      };
    } else {
      activeResize = {
        ...activeResize,
        leftFrac: snapped.leftFrac,
        snappedEdgeFrac: snapped.snappedEdgeFrac,
      };
    }
  }

  function handleResizeStart(
    e: PointerEvent,
    leftCard: DashboardCardConfig,
    rightCard: DashboardCardConfig | null,
    row: DashboardCardConfig[]
  ) {
    if (e.button !== 0) return;
    const handle = e.currentTarget as HTMLElement | null;
    const rowEl = handle?.closest('.overview-row') as HTMLElement | null;
    if (!handle || !rowEl) return;

    e.preventDefault();
    e.stopPropagation();

    const rowRect = rowEl.getBoundingClientRect();
    if (rowRect.width <= 0) return;

    const rowSum = row.reduce((acc, c) => acc + cardWidthToFraction(c.width), 0);
    const trackCount = sumTracks(row, rowSum);
    const rowInnerWidth = Math.max(1, rowRect.width - Math.max(0, trackCount - 1) * cardGap);
    const leftStartFrac = cardWidthToFraction(leftCard.width);
    const rightStartFrac = rightCard ? cardWidthToFraction(rightCard.width) : 0;
    let leftStartEdgeFrac = 0;
    for (const item of row) {
      if (item.id === leftCard.id) break;
      leftStartEdgeFrac += cardWidthToFraction(item.width);
    }

    activeResize = {
      leftId: leftCard.id,
      rightId: rightCard ? rightCard.id : null,
      leftStartFrac,
      leftStartEdgeFrac,
      pairTotalFrac: rightCard ? leftStartFrac + rightStartFrac : leftStartFrac,
      maxSelfFrac: Math.min(1, Math.max(CARD_MIN_FRAC, 1 - (rowSum - leftStartFrac))),
      rowInnerWidth,
      startClientX: e.clientX,
      leftFrac: leftStartFrac,
      rightFrac: rightStartFrac,
      snapTargets: collectRowSeamFracs(packedRows, row),
      snappedEdgeFrac: null,
    };
    pendingResizeClientX = e.clientX;
    pendingResizeBypassSnap = e.shiftKey;
    handle.setPointerCapture?.(e.pointerId);
  }

  function sumTracks(row: DashboardCardConfig[], rowSum: number): number {
    return rowSum < 1 - ROW_EPS ? row.length + 1 : row.length;
  }

  function handleResizeMove(e: PointerEvent) {
    if (!activeResize) return;
    e.preventDefault();
    pendingResizeClientX = e.clientX;
    pendingResizeBypassSnap = e.shiftKey;
    if (typeof requestAnimationFrame === 'function') {
      if (resizeRafId === null) {
        resizeRafId = requestAnimationFrame(() => {
          resizeRafId = null;
          applyResizeClientX(pendingResizeClientX, pendingResizeBypassSnap);
        });
      }
    } else {
      applyResizeClientX(e.clientX, e.shiftKey);
    }
  }

  function handleResizeEnd(e: PointerEvent) {
    if (!activeResize) return;
    if (resizeRafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(resizeRafId);
      resizeRafId = null;
    }
    applyResizeClientX(e.clientX, e.shiftKey);
    const finished = activeResize;
    activeResize = null;
    const handle = e.currentTarget as HTMLElement | null;
    handle?.releasePointerCapture?.(e.pointerId);

    const updates: Partial<Record<CardId, CardWidth>> = {
      [finished.leftId]: fractionToCardWidth(finished.leftFrac),
    };
    if (finished.rightId) {
      updates[finished.rightId] = fractionToCardWidth(finished.rightFrac);
    }
    cards = updateCardWidths(cards, updates);
    saveDashboardLayout(cards);
  }

  function handleResizeKeydown(
    e: KeyboardEvent,
    leftCard: DashboardCardConfig,
    rightCard: DashboardCardConfig | null,
    row: DashboardCardConfig[]
  ) {
    const step = e.shiftKey ? 0.05 : 0.01;
    const leftFrac = cardWidthToFraction(leftCard.width);
    const rightFrac = rightCard ? cardWidthToFraction(rightCard.width) : 0;
    const pairTotal = rightCard ? leftFrac + rightFrac : 0;
    const rowSum = row.reduce((acc, c) => acc + cardWidthToFraction(c.width), 0);
    const maxSelf = Math.min(1, Math.max(CARD_MIN_FRAC, 1 - (rowSum - leftFrac)));
    const maxTarget = rightCard ? Math.max(CARD_MIN_FRAC, pairTotal - CARD_MIN_FRAC) : maxSelf;

    let nextLeft: number | null = null;
    if (e.key === 'ArrowLeft') nextLeft = leftFrac - step;
    else if (e.key === 'ArrowRight') nextLeft = leftFrac + step;
    else if (e.key === 'Home') nextLeft = CARD_MIN_FRAC;
    else if (e.key === 'End') nextLeft = maxTarget;
    if (nextLeft === null) return;

    e.preventDefault();
    const clampedLeft = clamp(nextLeft, CARD_MIN_FRAC, maxTarget);
    if (rightCard) {
      const clampedRight = pairTotal - clampedLeft;
      cards = updateCardWidths(cards, {
        [leftCard.id]: fractionToCardWidth(clampedLeft),
        [rightCard.id]: fractionToCardWidth(clampedRight),
      });
    } else {
      cards = updateCardWidth(cards, leftCard.id, fractionToCardWidth(clampedLeft));
    }
    saveDashboardLayout(cards);
  }

  function defaultCardWidth(id: CardId): CardWidth {
    return DEFAULT_DASHBOARD_CARDS.find((c) => c.id === id)?.width ?? CARD_CATALOG[id].defaultWidth;
  }

  function handleResetResizePair(leftCard: DashboardCardConfig, rightCard: DashboardCardConfig | null) {
    const leftMeta = CARD_CATALOG[leftCard.id];
    if (!leftMeta?.canResize) return;
    if (!rightCard) {
      cards = updateCardWidth(cards, leftCard.id, defaultCardWidth(leftCard.id));
      saveDashboardLayout(cards);
      return;
    }
    const rightMeta = CARD_CATALOG[rightCard.id];
    if (!rightMeta?.canResize) return;
    const pairTotal = cardWidthToFraction(leftCard.width) + cardWidthToFraction(rightCard.width);
    const defLeft = cardWidthToFraction(defaultCardWidth(leftCard.id));
    const defRight = cardWidthToFraction(defaultCardWidth(rightCard.id));
    const defSum = defLeft + defRight;
    if (defSum <= 0) return;
    const nextLeft = clamp(
      (defLeft / defSum) * pairTotal,
      CARD_MIN_FRAC,
      Math.max(CARD_MIN_FRAC, pairTotal - CARD_MIN_FRAC)
    );
    cards = updateCardWidths(cards, {
      [leftCard.id]: fractionToCardWidth(nextLeft),
      [rightCard.id]: fractionToCardWidth(pairTotal - nextLeft),
    });
    saveDashboardLayout(cards);
  }

  function handleResetCardWidth(id: CardId) {
    const meta = CARD_CATALOG[id];
    if (!meta?.canResize) return;
    cards = updateCardWidth(cards, id, defaultCardWidth(id));
    saveDashboardLayout(cards);
  }

  function handleHideCard(id: CardId) {
    cards = setCardVisibility(cards, id, false);
    saveDashboardLayout(cards);
  }

  function handleAddCard(id: CardId) {
    cards = setCardVisibility(cards, id, true);
    saveDashboardLayout(cards);
  }

  function handleResetDefaultLayout() {
    cards = resetDashboardLayout();
    cardGap = DEFAULT_CARD_GAP;
    cardRows = DEFAULT_CARD_ROWS;
  }

  function handleCancelEditLayout() {
    if (editSnapshot) {
      cards = editSnapshot.cards.map((card) => ({ ...card }));
      saveDashboardLayout(cards);
      cardGap = editSnapshot.cardGap;
      saveDashboardCardGap(cardGap);
      cardRows = editSnapshot.cardRows;
      saveDashboardCardRows(cardRows);
      restoreHeatmapConfig(editSnapshot.heatmap);
      replaceTrendTooltipFields(editSnapshot.tooltipFields);
    }
    onToggleEditLayout();
  }

  function handleSetCardGap(gap: CardGap) {
    cardGap = gap;
    saveDashboardCardGap(gap);
  }

  function handleSetCardRows(rows: CardRows) {
    cardRows = rows;
    saveDashboardCardRows(rows);
  }

  function handleSetCardItemRows(id: CardId, rows: CardRows) {
    cards = updateCardRows(cards, id, rows);
    saveDashboardLayout(cards);
  }

  $: exactRatioNum = Math.min(100, Math.max(0, Number(exactRatio) || 0));
  $: cacheHitRateNum = Math.min(100, Math.max(0, Number(cacheHitRate) || 0));
  $: gaugeArcLen = 75.4; // π * 24
  $: gaugeDashOffset = gaugeArcLen * (1 - exactRatioNum / 100);
  $: ringCircumference = 106.81; // 2 * π * 17
  $: ringDashOffset = ringCircumference * (1 - cacheHitRateNum / 100);
  $: inputSpark = buildSparklinePaths(chartValues.map((d) => d.input_tokens ?? 0), 84, 30, 3);
  $: outputSpark = buildSparklinePaths(chartValues.map((d) => d.output_tokens ?? 0), 84, 30, 3);
  $: nonCacheTokens = Math.max(0, (local?.total_tokens ?? 0) - cacheTokens);
</script>

<div class="overview-layout">
  <div class="page-header overview-header">
    <div class="overview-header-left">
      <h1>使用总览</h1>
    </div>
    <ExportMenu
      onShare={onOpenShare}
      buildReport={() =>
        buildOverviewReport({
          range,
          rangeLabel,
          deviceScopeLabel,
          currency: $displayCurrency,
          privacyMode: $privacyMode,
          local,
          daily: chartValues,
        })}
    />
  </div>

  {#if isEditingLayout}
    <div class="layout-edit-banner" role="region" aria-label="看板布局自定义工具栏">
      <div class="edit-banner-top">
        <div class="edit-banner-info">
          <span class="edit-banner-badge">{@html icons.layout} 布局编辑模式</span>
          <span class="edit-banner-desc">拖拽重排卡片 · 拖动左右边缘或分隔线平滑调整占比</span>
        </div>
        <div class="edit-banner-actions">
          <button type="button" class="btn-banner-action" onclick={() => (showAddCardModal = true)}>
            {@html icons.plus} 添加卡片
          </button>
          <button type="button" class="btn-banner-action" onclick={handleResetDefaultLayout}>
            {@html icons.undo} 恢复默认
          </button>
          <span class="edit-banner-divider" aria-hidden="true"></span>
          <button type="button" class="btn-banner-action" onclick={handleCancelEditLayout}>
            {@html icons.close} 取消修改
          </button>
          <button type="button" class="btn-banner-primary" onclick={onToggleEditLayout}>
            {@html icons.check} 完成编辑
          </button>
        </div>
      </div>
      <div class="edit-banner-controls">
        <div class="edit-banner-spacing">
          <span>卡片间距</span>
          <div class="card-size-group" role="group" aria-label="卡片间距">
            {#each CARD_GAP_OPTIONS as option (option.value)}
              <button
                type="button"
                class="size-pill"
                class:active={cardGap === option.value}
                aria-pressed={cardGap === option.value}
                onclick={() => handleSetCardGap(option.value)}
              >{option.label}</button>
            {/each}
          </div>
        </div>
        <div class="edit-banner-spacing">
          <span>默认行数</span>
          <RowStepper
            value={cardRows}
            min={CARD_ROWS_MIN}
            max={CARD_ROWS_MAX}
            ariaLabel="数据卡片显示行数"
            onChange={handleSetCardRows}
          />
        </div>
      </div>
    </div>
  {/if}

  <!-- Smooth Row-Based Responsive Overview Grid -->
  <div
    class="overview-grid"
    bind:this={overviewGridEl}
    style:--overview-card-gap={`${cardGap}px`}
    class:is-editing={isEditingLayout}
    class:is-dragging-any={draggedIndex !== null}
    class:is-resizing-any={activeResize !== null}
  >
    {#if activeResize && activeResize.snappedEdgeFrac !== null && activeResize.snappedEdgeFrac < 0.999}
      <div
        class="resize-snap-guide"
        style:left={`calc(${(activeResize.snappedEdgeFrac * 100).toFixed(3)}% - 0.5px)`}
        aria-hidden="true"
      ></div>
    {/if}
    {#each packedRows as row (row.map((c) => c.id).join('+'))}
      <div
        class="overview-row"
        class:is-single={row.length === 1}
        style:grid-template-columns={buildRowGridColumns(row, resizeOverrides)}
      >
        {#each row as card, colIdx (card.id)}
          {@const idx = visibleCardIndexMap.get(card.id) ?? 0}
          {@const meta = CARD_CATALOG[card.id]}
          {@const leftNeighbor = colIdx > 0 ? row[colIdx - 1] : null}
          {@const rightNeighbor = colIdx < row.length - 1 ? row[colIdx + 1] : null}
          {@const canSplitLeft = Boolean(meta.canResize && leftNeighbor && CARD_CATALOG[leftNeighbor.id].canResize)}
          {@const canSplitRight = Boolean(meta.canResize && rightNeighbor && CARD_CATALOG[rightNeighbor.id].canResize)}
          {@const liveFrac = resizeOverrides?.get(card.id) ?? cardWidthToFraction(card.width)}
          {@const widthPercent = `${Math.round(liveFrac * 100)}%`}
          {@const widthSpan = cardWidthToSpan(card.width)}
          {@const isResizingLeftSide = activeResize?.rightId === card.id}
          {@const isResizingRightSide = activeResize?.leftId === card.id}
          <div
            class={`overview-card-wrapper ${cardWidthToGridClass(card.width)}`}
            class:has-row-setting={meta.canSetRows}
            class:is-editing={isEditingLayout}
            class:is-dragging={draggedIndex === idx}
            class:is-drop-target={dragOverIndex === idx}
            class:is-resizing={isResizingLeftSide || isResizingRightSide}
            class:is-resizing-left={isResizingLeftSide}
            class:is-resizing-right={isResizingRightSide}
            data-card-id={card.id}
            data-card-width={card.width}
            style:--overview-card-span={widthSpan}
            style:--overview-card-rows={card.rows ?? cardRows}
            ondragover={(e) => handleDragOver(e, idx)}
            ondragenter={(e) => handleDragEnter(e, idx)}
            ondrop={(e) => handleDrop(e, idx)}
            role="region"
            aria-label={meta.title}
          >
        {#if isEditingLayout}
          <div class="card-edit-bar" class:has-options={meta.canResize || meta.canSetRows}>
            <div
              role="button"
              tabindex="0"
              class="card-drag-handle"
              draggable="true"
              ondragstart={(e) => handleDragStart(e, idx)}
              ondragend={handleDragEnd}
              onkeydown={(e) => {
                if (e.key === 'ArrowUp') handleMoveCard(idx, -1);
                if (e.key === 'ArrowDown') handleMoveCard(idx, 1);
              }}
              title="按住拖拽以重排位置，也可按键盘 ↑ / ↓ 键移动"
            >
              <span class="drag-icon">{@html icons.grip}</span>
              <span class="drag-title">{meta.title}</span>
            </div>

            <div class="card-control-actions">
              <button
                type="button"
                class="quick-move-btn"
                disabled={idx === 0}
                title="向前移动"
                aria-label="向前移动"
                onclick={() => handleMoveCard(idx, -1)}
              >
                {@html icons.arrowUp}
              </button>
              <button
                type="button"
                class="quick-move-btn"
                disabled={idx === visibleCards.length - 1}
                title="向后移动"
                aria-label="向后移动"
                onclick={() => handleMoveCard(idx, 1)}
              >
                {@html icons.arrowDown}
              </button>
              <button
                type="button"
                class="card-hide-btn"
                title="从看板中隐藏"
                aria-label="从看板中隐藏"
                onclick={() => handleHideCard(card.id)}
              >
                {@html icons.close}
              </button>
            </div>

            {#if meta.canResize || meta.canSetRows}
              <div class="card-edit-options">
                {#if meta.canResize}
                  <button
                    type="button"
                    class="card-width-chip tabular"
                    title="拖动卡片右侧边框自由调整宽度，双击恢复默认"
                    aria-label={`${meta.title}当前宽度 ${widthPercent}，双击恢复默认`}
                    ondblclick={() => handleResetCardWidth(card.id)}
                  >
                    {widthPercent}
                  </button>
                {/if}

                {#if meta.canSetRows}
                  {@const activeRows = card.rows ?? cardRows}
                  <RowStepper
                    value={activeRows}
                    min={CARD_ROWS_MIN}
                    max={CARD_ROWS_MAX}
                    ariaLabel="显示行数"
                    onChange={(next) => handleSetCardItemRows(card.id, next)}
                  />
                {/if}
              </div>
            {/if}

          </div>

          {#if canSplitLeft && leftNeighbor}
            <div
              class="card-resize-left-hit"
              aria-hidden="true"
              onpointerdown={(e) => handleResizeStart(e, leftNeighbor, card, row)}
              onpointermove={handleResizeMove}
              onpointerup={handleResizeEnd}
              onpointercancel={handleResizeEnd}
              ondblclick={() => handleResetResizePair(leftNeighbor, card)}
            ></div>
          {/if}

          {#if meta.canResize}
            {@const seamPartner = canSplitRight ? rightNeighbor : null}
            {@const seamLabel = seamPartner
              ? `调整${meta.title}与${CARD_CATALOG[seamPartner.id].title}宽度`
              : `调整${meta.title}宽度`}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <div
              class="card-resize-handle"
              class:is-seam={seamPartner !== null}
              role="separator"
              tabindex="0"
              aria-orientation="vertical"
              aria-label={seamLabel}
              aria-valuemin={Math.round(CARD_MIN_FRAC * 100)}
              aria-valuemax={100}
              aria-valuenow={Math.round(liveFrac * 100)}
              title={seamPartner
                ? '拖动分隔线平滑调整相邻两卡比例，双击恢复默认（← / → 键微调）'
                : '按住左右拖动平滑调整宽度，双击恢复默认（← / → 键微调）'}
              onpointerdown={(e) => handleResizeStart(e, card, seamPartner, row)}
              onpointermove={handleResizeMove}
              onpointerup={handleResizeEnd}
              onpointercancel={handleResizeEnd}
              onkeydown={(e) => handleResizeKeydown(e, card, seamPartner, row)}
              ondblclick={() => handleResetResizePair(card, seamPartner)}
            >
              <span class="card-resize-grip" aria-hidden="true"></span>
              {#if activeResize?.leftId === card.id}
                <span
                  class="card-resize-tooltip tabular"
                  class:is-snapped={activeResize.snappedEdgeFrac !== null}
                  aria-hidden="true"
                >
                  {#if seamPartner && activeResize.rightId === seamPartner.id}
                    {Math.round(activeResize.leftFrac * 100)}% · {Math.round(activeResize.rightFrac * 100)}%
                  {:else}
                    {widthPercent}
                  {/if}
                </span>
              {/if}
            </div>
          {/if}

          {#if card.id === 'trend'}
            <HeatmapSettingsPanel
              onEnsureHeatmapMode={() => {
                if (trendViewMode !== 'heatmap') onSwitchTrendView('heatmap');
              }}
            />
          {/if}
        {/if}

        <!-- Card Contents -->
        {#if card.id === 'metrics'}
          <!-- 4 Metric Cards -->
          <div class="metric-grid">
            <article class="metric-card hero-card">
              <div class="metric-head">
                <span class="metric-title">总 Token</span>
                <span class="precision-chip exact" title={`${exactRatio}% 的用量记录为精确精度`}>
                  {@html icons.shield} 精确 {exactRatio}%
                </span>
              </div>
              {#if cardStyle === 'visual'}
                <div class="metric-body-visual">
                  <div class="metric-val">
                    <RollingNumber value={local?.total_tokens} enabled={rollingNumbersEnabled} />
                  </div>
                  <div class="metric-visual-aside" aria-hidden="true">
                    <svg class="kpi-gauge-svg" viewBox="0 0 64 38">
                      <path d="M 8 32 A 24 24 0 0 1 56 32" fill="none" stroke="var(--bg-secondary)" stroke-width="5" stroke-linecap="round" />
                      <path d="M 8 32 A 24 24 0 0 1 56 32" fill="none" stroke="var(--color-exact)" stroke-width="5" stroke-linecap="round" stroke-dasharray={gaugeArcLen} stroke-dashoffset={gaugeDashOffset} />
                    </svg>
                  </div>
                </div>
              {:else}
                <div class="metric-val">
                  <RollingNumber value={local?.total_tokens} enabled={rollingNumbersEnabled} />
                </div>
              {/if}
              <div class="metric-split-bar" aria-label="Token 构成比例">
                <div class="metric-split-seg input" style={`width: ${inputShareRate}%`} title={`输入 ${inputShareRate}%`}></div>
                <div class="metric-split-seg output" style={`width: ${outputShareRate}%`} title={`输出 ${outputShareRate}%`}></div>
                <div class="metric-split-seg cache" style={`width: ${cacheShareRate}%`} title={`缓存 ${cacheShareRate}%`}></div>
              </div>
              <div class="metric-foot" use:adaptiveFitRow>
                <span>非缓存 <strong use:adaptiveFitText={{ candidates: buildNaturalTokenCandidates(nonCacheTokens), priority: 0 }}></strong></span>
                {#if local?.estimated_cost_microusd != null}
                  <span title="按公开基础费率估算。Antigravity 未分类 Token 按输入价；缺报价时参考 Gemini 3 Flash。">基础估算 <strong use:adaptiveFitText={{ candidates: buildCostCandidates(local.estimated_cost_microusd, $displayCurrency), priority: 1, title: '按公开基础费率估算。Antigravity 未分类 Token 按输入价；缺报价时参考 Gemini 3 Flash。' }}></strong></span>
                {:else}
                  <span class="metric-foot-sub">含缓存读写</span>
                {/if}
              </div>
            </article>

            <article class="metric-card">
              <div class="metric-head">
                <span class="metric-title">输入 Token</span>
                <span class="panel-tag tabular">占总量 {inputShareRate}%</span>
              </div>
              {#if cardStyle === 'visual'}
                <div class="metric-body-visual">
                  <div class="metric-val">
                    <RollingNumber value={local?.input_tokens} enabled={rollingNumbersEnabled} />
                  </div>
                  <div class="metric-visual-aside" aria-hidden="true">
                    <svg class="kpi-sparkline-svg is-input" viewBox="0 0 84 30">
                      <path class="kpi-sparkline-area" d={inputSpark.areaPath} />
                      <path class="kpi-sparkline-line" d={inputSpark.linePath} />
                    </svg>
                  </div>
                </div>
              {:else}
                <div class="metric-val">
                  <RollingNumber value={local?.input_tokens} enabled={rollingNumbersEnabled} />
                </div>
              {/if}
              <div class="metric-split-bar" aria-hidden="true">
                <div class="metric-split-seg input" style={`width: ${Math.min(100, Math.max(4, Number(inputShareRate) || 0))}%`}></div>
              </div>
              <div class="metric-foot">
                <span>净输入上下文</span>
                <span class="metric-foot-sub">不含缓存读写</span>
              </div>
            </article>

            <article class="metric-card">
              <div class="metric-head">
                <span class="metric-title">输出 Token</span>
                <span class="panel-tag tabular">推理 {reasoningShareRate}%</span>
              </div>
              {#if cardStyle === 'visual'}
                <div class="metric-body-visual">
                  <div class="metric-val">
                    <RollingNumber value={local?.output_tokens} enabled={rollingNumbersEnabled} />
                  </div>
                  <div class="metric-visual-aside" aria-hidden="true">
                    <svg class="kpi-sparkline-svg is-output" viewBox="0 0 84 30">
                      <path class="kpi-sparkline-area" d={outputSpark.areaPath} />
                      <path class="kpi-sparkline-line" d={outputSpark.linePath} />
                    </svg>
                  </div>
                </div>
              {:else}
                <div class="metric-val">
                  <RollingNumber value={local?.output_tokens} enabled={rollingNumbersEnabled} />
                </div>
              {/if}
              <div class="metric-split-bar" aria-hidden="true">
                <div class="metric-split-seg output" style={`width: ${Math.min(100, Math.max(4, Number(reasoningShareRate) || 0))}%`}></div>
              </div>
              <div class="metric-foot" use:adaptiveFitRow>
                <span>推理 <strong use:adaptiveFitText={{ candidates: buildNaturalTokenCandidates(local?.reasoning_tokens) }}></strong></span>
                <span class="metric-foot-sub">占总量 {outputShareRate}%</span>
              </div>
            </article>

            <article class="metric-card">
              <div class="metric-head">
                <span class="metric-title">缓存 Token</span>
                <span class="precision-chip exact" title={`输入缓存命中率 ${cacheHitRate}%`}>缓存率 {cacheHitRate}%</span>
              </div>
              {#if cardStyle === 'visual'}
                <div class="metric-body-visual">
                  <div class="metric-val">
                    <RollingNumber value={cacheTokens} enabled={rollingNumbersEnabled} />
                  </div>
                  <div class="metric-visual-aside" aria-hidden="true">
                    <div class="kpi-ring-wrap">
                      <svg class="kpi-ring-svg" viewBox="0 0 44 44">
                        <circle cx="22" cy="22" r="17" fill="none" stroke="var(--bg-secondary)" stroke-width="4.5" />
                        <circle cx="22" cy="22" r="17" fill="none" stroke="var(--color-exact)" stroke-width="4.5" stroke-linecap="round" stroke-dasharray={ringCircumference} stroke-dashoffset={ringDashOffset} />
                      </svg>
                      <span class="kpi-ring-icon">{@html icons.database}</span>
                    </div>
                  </div>
                </div>
              {:else}
                <div class="metric-val">
                  <RollingNumber value={cacheTokens} enabled={rollingNumbersEnabled} />
                </div>
              {/if}
              <div class="metric-split-bar" aria-hidden="true">
                <div class="metric-split-seg cache" style={`width: ${Math.min(100, Math.max(4, Number(cacheHitRate) || 0))}%`}></div>
              </div>
              <div class="metric-foot" use:adaptiveFitRow>
                <span>读取 <strong use:adaptiveFitText={{ candidates: buildNaturalTokenCandidates(local?.cache_read_tokens) }}></strong> · 写 <strong use:adaptiveFitText={{ candidates: buildNaturalTokenCandidates(local?.cache_write_tokens) }}></strong></span>
                {#if local?.estimated_cache_savings_microusd != null}
                  <span class="tabular" style="color: var(--color-exact);" title="缓存读取相比全价输入的估算节省费用">
                    缓存省 <strong use:adaptiveFitText={{ candidates: buildCostCandidates(local.estimated_cache_savings_microusd, $displayCurrency), priority: 1, title: '缓存读取相比全价输入的估算节省费用' }}></strong>
                  </span>
                {:else if (local?.cache_read_tokens ?? 0) > 0}
                  <span class="metric-foot-sub" title="当前存在缓存读取但缺少对应模型缓存费率">缓存省 暂无费率</span>
                {/if}
              </div>
            </article>
          </div>

        {:else if card.id === 'integrity'}
          <!-- Data Precision Integrity Guardrail -->
          <div class="integrity-banner">
            <div class="integrity-left">
              <span class="integrity-item" class:is-zero={(local?.exact_records ?? 0) === 0}>
                <span class="integrity-dot exact"></span>精确记录 <strong>{formatNumber(local?.exact_records)}</strong> 笔
              </span>
              <span class="integrity-item" class:is-zero={(local?.aggregate_records ?? 0) === 0}>
                <span class="integrity-dot aggregate"></span>聚合粗粒度 <strong>{formatNumber(local?.aggregate_records)}</strong> 笔
              </span>
              <span class="integrity-item" class:is-zero={(local?.estimated_records ?? 0) === 0}>
                <span class="integrity-dot estimated"></span>显式估算 <strong>{formatNumber(local?.estimated_records)}</strong> 笔
              </span>
              {#if (local?.unknown_precision_records ?? 0) > 0}
                <span class="integrity-item">
                  <span class="integrity-dot muted"></span>精度未知 <strong>{formatNumber(local?.unknown_precision_records)}</strong> 笔
                </span>
              {/if}
              {#if (local?.priced_records ?? 0) > 0}
                <span class="integrity-item">
                  计价 <strong>{formatNumber(local?.priced_records)} / {formatNumber((local?.priced_records ?? 0) + (local?.unpriced_records ?? 0))}</strong> 笔
                </span>
              {/if}
            </div>
            <div class="integrity-right">
              {#if untimedRecordCount > 0}
                <span class="warning" title="已计入累计但不进入日趋势">
                  时间未知 {formatNumber(untimedRecordCount)} 条（不入日趋势）
                </span>
              {/if}
              {#if snapshot.unassigned.total_tokens > 0}
                <span>未归属 {formatNumber(snapshot.unassigned.total_tokens)} Token</span>
              {:else if untimedRecordCount === 0}
                <span class="integrity-clean-badge">时间戳与归属校验完整 · 共 {formatNumber(local?.record_count)} 笔有效记录</span>
              {/if}
            </div>
          </div>

        {:else if card.id === 'trend'}
          <!-- Trend Chart -->
          <section class="panel-card trend-panel">
            <div class="panel-head trend-panel-head">
              <div>
                <h2>Token 使用趋势</h2>
                <p>
                  {trendViewMode === 'heatmap'
                    ? `${describeHeatmapRangeMode($heatmapConfig)} · ${heatmapCalendar.weeks.length} 周 · ${heatmapRangeLabel}`
                    : '按本机时区自然日汇集'}
                </p>
              </div>
              <div class="panel-head-actions">
                <span class="panel-tag">
                  {trendViewMode === 'heatmap'
                    ? `活跃 ${heatmapCalendar.activeDays} 天`
                    : `${snapshot.daily.length} 天样本`}
                </span>
                <div class="trend-mode-switch" role="group" aria-label="趋势图显示模式">
                  <button type="button"
                    class="trend-mode-btn"
                    class:selected={trendViewMode === 'curve'}
                    aria-pressed={trendViewMode === 'curve'}
                    onclick={() => onSwitchTrendView('curve')}
                  >
                    曲线图
                  </button>
                  <button type="button"
                    class="trend-mode-btn"
                    class:selected={trendViewMode === 'heatmap'}
                    aria-pressed={trendViewMode === 'heatmap'}
                    onclick={() => onSwitchTrendView('heatmap')}
                  >
                    热力图
                  </button>
                </div>
              </div>
            </div>

            {#if trendViewMode === 'curve'}
              <UsageCurve bind:hoveredCurveIndex {hoveredCurvePoint} {chartValues} {chartMax} {chartPoints} {inputShareRate} {outputShareRate} {cacheShareRate} {onSelectDate} />
            {:else}
              <UsageHeatmap {heatmapCalendar} bind:hoveredHeatmapCell {onSelectDate} />
            {/if}
          </section>

        {:else}
          <OverviewSupportCard
            cardId={card.id}
            cardRows={card.rows ?? cardRows}
            {cardStyle}
            {snapshot}
            {deviceScope}
            {chartValues}
            {local}
            {activeTools}
            {topToolTotal}
            {sortedModels}
            {allModelTokens}
            {topModelTotal}
            {pendingActivity}
            {visibleRecentSessions}
            {sessionActivity}
            {sessionRates}
            {visibleProjects}
            {allProjectTokens}
            {topProjectTotal}
            {activeAntigravityQuotas}
            {activeCodexQuotas}
            {codexQuotaRefreshing}
            {onRefreshCodexQuota}
            {remoteDevices}
            {heatmapCalendar}
            {cacheHitRate}
            {inputShareRate}
            {outputShareRate}
            {cacheShareRate}
            {reasoningShareRate}
            {cacheTokens}
            {range}
            {customStart}
            {customEnd}
            {todayIso}
            {billingCycleDay}
            {budgetStatus}
            {subscriptionPlans}
            {onNavigateTools}
            {onNavigateModels}
            {onNavigateSessions}
            {onNavigateProjects}
            {onNavigateQuota}
            {onNavigateDevices}
            {onNavigatePricing}
            {onNavigateBudgetSettings}
            {onSelectBillingCycle}
            {onInspectTool}
            {onInspectModel}
            onInspectProject={inspectOverviewProject}
            {onInspectSession}
            {onInspectActivity}
          />
        {/if}
      </div>
        {/each}
      </div>
    {/each}
  </div>
</div>

{#if showAddCardModal}
  <AddCardDialog
    {cards}
    onAddCard={handleAddCard}
    onClose={() => (showAddCardModal = false)}
  />
{/if}
