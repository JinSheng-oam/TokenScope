import { USD_DISPLAY, type DisplayCurrency } from './displayCurrency';
import {
  buildRangeLabel,
  getTokenShares,
  resolveScopedBreakdown,
  resolveScopedDaily,
  resolveScopedTotals,
  type DeviceScope,
} from './dashboardView';
import {
  formatCompactTokens,
} from './dashboardView';
import {
  formatCost,
  formatNumber,
  formatToolLabel,
  percentOf,
  splitModelLabel,
} from './format';
import { buildHeatmapCalendar, formatWeekday, parseIsoLocal, toIsoDate, type HeatmapCalendar } from './heatmap';
import type { HeatmapConfig } from './heatmapConfig';
import { maskDeviceName, maskProjectName } from './privacyMode';
import type { DailyUsage, DashboardRange, DashboardSnapshot, RemoteDevice, UsageBreakdown, UsageTotals } from './types';

export type ShareThemeId = 'obsidian' | 'alabaster' | 'aurora' | 'sunset';
export type ShareLayoutId = 'poster' | 'bento' | 'compact';
export type ShareTrendMode = 'heatmap' | 'curve' | 'none';
export type ShareRangePreset = 'today' | '7d' | '30d' | 'billingCycle' | 'all' | 'custom';

export interface ShareCardConfig {
  title: string;
  authorNote: string;
  theme: ShareThemeId;
  layout: ShareLayoutId;
  trendMode: ShareTrendMode;
  showHeroMetrics: boolean;
  showInsights: boolean;
  showFunComparison: boolean;
  showModels: boolean;
  showTools: boolean;
  showProjects: boolean;
  showDevices: boolean;
  showCost: boolean;
  privacyMask: boolean;
  topLimit: 3 | 5;
}

export interface ShareRankedItem {
  key: string;
  label: string;
  subLabel: string | null;
  totalTokens: number;
  tokensDisplay: string;
  sharePercent: number;
  costDisplay: string | null;
  accentColor: string;
}

export interface ShareDeviceItem {
  key: string;
  label: string;
  isLocal: boolean;
  totalTokens: number;
  tokensDisplay: string;
  sharePercent: number;
}

export interface ShareFunMetric {
  codeLinesLabel: string;
  booksLabel: string;
  summaryText: string;
}

export interface ShareCardData {
  title: string;
  subtitle: string;
  authorNote: string;
  generatedDateLabel: string;
  rangeLabel: string;
  deviceScopeLabel: string;
  privacyMask: boolean;
  showCost: boolean;
  personaTitle: string;
  personaTagline: string;
  insightChips: string[];
  totals: {
    totalTokens: number;
    totalFormatted: string;
    totalCompact: string;
    inputFormatted: string;
    outputFormatted: string;
    cacheFormatted: string;
    reasoningFormatted: string;
    exactRatioText: string;
    cacheHitRateText: string;
    inputShare: number;
    outputShare: number;
    cacheShare: number;
    reasoningShare: number;
    costDisplay: string | null;
    cacheSavingsDisplay: string | null;
    recordCountText: string;
  };
  activity: {
    activeDays: number;
    longestStreak: number;
    currentStreak: number;
    avgDailyCompact: string;
    peakDayDate: string | null;
    peakDayWeekday: string | null;
    peakDayCompact: string | null;
    peakDayTokens: number;
  };
  funComparison: ShareFunMetric | null;
  trendMode: ShareTrendMode;
  curveDaily: DailyUsage[];
  heatmapCalendar: HeatmapCalendar | null;
  heatmapColorScheme: HeatmapConfig['colorScheme'];
  heatmapCustomColor: string;
  models: ShareRankedItem[];
  tools: ShareRankedItem[];
  projects: ShareRankedItem[];
  devices: ShareDeviceItem[];
  sections: {
    hero: boolean;
    insights: boolean;
    trend: boolean;
    models: boolean;
    tools: boolean;
    projects: boolean;
    devices: boolean;
  };
}

export const SHARE_THEME_META: { id: ShareThemeId; label: string; shortLabel: string; previewBg: string; previewAccent: string }[] = [
  { id: 'obsidian', label: '曜石极客', shortLabel: '曜石', previewBg: '#0B0D14', previewAccent: '#8E99F3' },
  { id: 'alabaster', label: '清透晨白', shortLabel: '晨白', previewBg: '#F8FAFC', previewAccent: '#4F5BD5' },
  { id: 'aurora', label: '极光夜幕', shortLabel: '极光', previewBg: '#07131E', previewAccent: '#34D399' },
  { id: 'sunset', label: '琥珀暖暮', shortLabel: '暖暮', previewBg: '#15100D', previewAccent: '#F59E0B' },
];

export const SHARE_LAYOUT_META: { id: ShareLayoutId; label: string; hint: string }[] = [
  { id: 'poster', label: '标准长图', hint: '竖版完整战报' },
  { id: 'bento', label: '宽屏双栏', hint: '横版桌面网格' },
  { id: 'compact', label: '精简名片', hint: '轻量社交卡片' },
];

export const DEFAULT_SHARE_CONFIG: ShareCardConfig = {
  title: '我的 AI 编程战报',
  authorNote: '',
  theme: 'obsidian',
  layout: 'poster',
  trendMode: 'heatmap',
  showHeroMetrics: true,
  showInsights: true,
  showFunComparison: true,
  showModels: true,
  showTools: true,
  showProjects: true,
  showDevices: true,
  showCost: true,
  privacyMask: false,
  topLimit: 5,
};

const TOOL_COLORS: Record<string, string> = {
  claude: '#D97757',
  codex: '#10A37F',
  antigravity: '#6366F1',
  pi: '#64748B',
  'deepseek-harness': '#3B82F6',
};

const RANK_PALETTE = ['#6366F1', '#10B981', '#F59E0B', '#EC4899', '#06B6D4'];

export function suggestShareTitle(preset: ShareRangePreset): string {
  switch (preset) {
    case 'today':
      return '今日 AI 编码战报';
    case '7d':
      return '近 7 日 AI 算力周报';
    case '30d':
      return '近 30 日 AI 编码战报';
    case 'billingCycle':
      return '本账单周期 AI 战报';
    case 'custom':
      return '阶段性 AI 编程战报';
    case 'all':
    default:
      return '我的 AI 编程全景账单';
  }
}

function addOneDayIso(iso: string): string {
  const dt = parseIsoLocal(iso);
  dt.setDate(dt.getDate() + 1);
  return toIsoDate(dt);
}

export function computeActivityStats(
  daily: readonly DailyUsage[],
  todayIso: string,
): {
  activeDays: number;
  longestStreak: number;
  currentStreak: number;
  avgDailyTokens: number;
  peakDayDate: string | null;
  peakDayWeekday: string | null;
  peakDayTokens: number;
} {
  const activeMap = new Map<string, number>();
  let totalDailyTokens = 0;
  let peakDayDate: string | null = null;
  let peakDayTokens = 0;

  for (const row of daily) {
    if (row.total_tokens > 0) {
      activeMap.set(row.date, (activeMap.get(row.date) ?? 0) + row.total_tokens);
      totalDailyTokens += row.total_tokens;
    }
  }

  for (const [date, tokens] of activeMap) {
    if (tokens > peakDayTokens || (tokens === peakDayTokens && (!peakDayDate || date > peakDayDate))) {
      peakDayTokens = tokens;
      peakDayDate = date;
    }
  }

  const sortedDates = Array.from(activeMap.keys()).sort();
  const activeDays = sortedDates.length;
  const avgDailyTokens = activeDays > 0 ? Math.round(totalDailyTokens / activeDays) : 0;

  let longestStreak = 0;
  let run = 0;
  let prevDate = '';
  for (const date of sortedDates) {
    if (prevDate && addOneDayIso(prevDate) === date) {
      run += 1;
    } else {
      run = 1;
    }
    if (run > longestStreak) longestStreak = run;
    prevDate = date;
  }

  // Current streak counts backwards from anchor day (today, or yesterday if today has 0 tokens yet).
  let currentStreak = 0;
  if (activeDays > 0) {
    const anchor = todayIso || sortedDates[sortedDates.length - 1];
    const anchorDate = parseIsoLocal(anchor);
    const yesterdayDate = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() - 1);
    const yesterdayIso = toIsoDate(yesterdayDate);
    let cursorIso = activeMap.has(anchor)
      ? anchor
      : activeMap.has(yesterdayIso)
        ? yesterdayIso
        : '';

    while (cursorIso && activeMap.has(cursorIso)) {
      currentStreak += 1;
      const dt = parseIsoLocal(cursorIso);
      dt.setDate(dt.getDate() - 1);
      cursorIso = toIsoDate(dt);
    }
  }

  return {
    activeDays,
    longestStreak,
    currentStreak,
    avgDailyTokens,
    peakDayDate,
    peakDayWeekday: peakDayDate ? formatWeekday(peakDayDate) : null,
    peakDayTokens,
  };
}

export function buildFunComparison(totalTokens: number): ShareFunMetric | null {
  if (totalTokens <= 0) return null;
  // Rough human-friendly scale: ~12 tokens/line of code, ~150k tokens/technical book
  const lines = Math.max(1, Math.round(totalTokens / 12));
  const books = totalTokens / 150_000;
  const codeLinesLabel =
    lines >= 100_000_000
      ? `${(lines / 100_000_000).toFixed(1)} 亿行代码`
      : lines >= 10_000
        ? `${(lines / 10_000).toFixed(lines >= 1_000_000 ? 0 : 1)} 万行代码`
        : `${formatNumber(lines)} 行代码`;
  const booksLabel =
    books >= 1000
      ? `${formatNumber(Math.round(books))} 本书`
      : books >= 10
        ? `${Math.round(books)} 本书`
        : `${Math.max(0.1, Number(books.toFixed(1)))} 本书`;

  return {
    codeLinesLabel,
    booksLabel,
    summaryText: `约合 ${codeLinesLabel} 吞吐量 · 相当于精读 ${booksLabel}`,
  };
}

function mergeOverviewStyleProjects(rows: readonly UsageBreakdown[]): UsageBreakdown[] {
  const byGroup = new Map<string, UsageBreakdown>();
  for (const row of rows) {
    if (row.key === 'no-project' || row.label === '未关联项目') continue;
    const anonymous =
      !row.label || row.label === '项目名称未提供' || (row.label === row.key && row.key.startsWith('prj_'));
    const groupId = anonymous ? `unnamed:${row.key}` : `name:${row.label.trim().toLowerCase()}`;
    const existing = byGroup.get(groupId);
    if (existing) {
      existing.total_tokens += row.total_tokens;
      existing.record_count += row.record_count;
      if (row.estimated_cost_microusd !== null) {
        existing.estimated_cost_microusd = (existing.estimated_cost_microusd ?? 0) + row.estimated_cost_microusd;
      }
      if (row.tool_ids?.length) {
        existing.tool_ids = [...new Set([...(existing.tool_ids ?? []), ...row.tool_ids])];
      }
    } else {
      byGroup.set(groupId, { ...row, ...(row.tool_ids?.length ? { tool_ids: [...row.tool_ids] } : {}) });
    }
  }
  return Array.from(byGroup.values()).sort((a, b) => b.total_tokens - a.total_tokens);
}

function derivePersona(params: {
  totalTokens: number;
  cacheHitRate: number;
  reasoningShare: number;
  activeToolsCount: number;
  longestStreak: number;
  activeDays: number;
}): { title: string; tagline: string } {
  const { totalTokens, cacheHitRate, reasoningShare, activeToolsCount, longestStreak, activeDays } = params;
  if (totalTokens <= 0) {
    return { title: '整装待发', tagline: '当前筛选区间暂无 Token 消耗记录' };
  }
  if (cacheHitRate >= 75 && totalTokens >= 1_000_000) {
    return {
      title: '上下文缓存大师',
      tagline: `高达 ${cacheHitRate.toFixed(1)}% 的缓存命中率，最大化压榨长会话复用效率`,
    };
  }
  if (reasoningShare >= 20) {
    return {
      title: '深度推理攻坚手',
      tagline: `深度思考占比 ${reasoningShare.toFixed(1)}%，擅长用慢思考拆解复杂系统工程`,
    };
  }
  if (longestStreak >= 7) {
    return {
      title: '全勤连击创造者',
      tagline: `保持连续 ${longestStreak} 天稳定高频协同，持续输出项目推进力`,
    };
  }
  if (activeToolsCount >= 3) {
    return {
      title: '多工具生态协奏师',
      tagline: `灵活驾驭 ${activeToolsCount} 款 AI 编码工具，因地制宜匹配最佳工作流`,
    };
  }
  if (totalTokens >= 100_000_000) {
    return {
      title: '亿级算力领航员',
      tagline: `累计吞吐 ${formatCompactTokens(totalTokens)} Token，重度 AI 原生开发实践`,
    };
  }
  return {
    title: 'AI 效能探索者',
    tagline: `累计活跃 ${activeDays} 天，持续构建人机协同的工程节奏`,
  };
}

function formatDeviceLabel(
  snapshot: DashboardSnapshot,
  deviceScope: DeviceScope,
  remoteDevices: readonly RemoteDevice[],
  privacyMask: boolean,
): string {
  if (deviceScope === 'all') return '全部设备汇总';
  if (deviceScope === 'local') {
    const raw = snapshot.identity?.display_name ?? 'This device';
    const masked = privacyMask ? maskDeviceName(raw, snapshot.identity?.device_id, true) : raw;
    return `本机 · ${masked}`;
  }
  const found = remoteDevices.find((d) => d.device_id === deviceScope);
  const raw = found?.display_name ?? `设备 ${deviceScope.slice(-6)}`;
  return privacyMask ? maskDeviceName(raw, deviceScope, false) : raw;
}

export interface BuildShareCardInput {
  snapshot: DashboardSnapshot;
  heatmapSnapshot?: DashboardSnapshot | null;
  deviceScope: DeviceScope;
  remoteDevices?: readonly RemoteDevice[];
  range: DashboardRange;
  customStart?: string;
  customEnd?: string;
  todayIso: string;
  currency?: DisplayCurrency;
  heatmapConfig?: Partial<HeatmapConfig>;
  config: ShareCardConfig;
}

export function buildShareCardData(input: BuildShareCardInput): ShareCardData {
  const {
    snapshot,
    heatmapSnapshot,
    deviceScope,
    remoteDevices = [],
    range,
    customStart = '',
    customEnd = '',
    todayIso,
    currency = USD_DISPLAY,
    heatmapConfig,
    config,
  } = input;

  const totals: UsageTotals | undefined = resolveScopedTotals(snapshot, deviceScope);
  const totalTokens = totals?.total_tokens ?? 0;
  const scopedTools = resolveScopedBreakdown(snapshot.by_tool ?? [], snapshot.remote_by_tool ?? [], deviceScope)
    .filter((row) => row.total_tokens > 0);
  const scopedModels = resolveScopedBreakdown(snapshot.by_model ?? [], snapshot.remote_by_model ?? [], deviceScope)
    .filter((row) => row.total_tokens > 0);
  const scopedProjects = mergeOverviewStyleProjects(
    resolveScopedBreakdown(snapshot.by_project ?? [], snapshot.remote_by_project ?? [], deviceScope),
  ).filter((row) => row.total_tokens > 0);
  const scopedDaily = resolveScopedDaily(snapshot, deviceScope);

  const shares = getTokenShares(totals);
  const exactRatioNum =
    totals && totals.record_count > 0 ? (totals.exact_records / totals.record_count) * 100 : 0;
  const exactRatioText =
    totals && totals.record_count > 0 ? `${exactRatioNum.toFixed(1)}%` : '—';

  const anchorIso =
    (range === 'custom' && customEnd ? customEnd : todayIso) ||
    scopedDaily[scopedDaily.length - 1]?.date ||
    toIsoDate(new Date());

  const activity = computeActivityStats(scopedDaily, anchorIso);

  const heatmapDailySource =
    heatmapSnapshot
      ? resolveScopedDaily(heatmapSnapshot, deviceScope)
      : scopedDaily;

  // Keep share heatmap readable by bounding to max 26 weeks ending at anchorIso.
  const shareHeatmapRange =
    config.trendMode === 'heatmap'
      ? (heatmapConfig?.range === '12w' || heatmapConfig?.range === '26w' ? heatmapConfig.range : '26w')
      : '26w';
  const heatmapCalendar =
    config.trendMode === 'heatmap'
      ? buildHeatmapCalendar(heatmapDailySource, anchorIso, {
          ...heatmapConfig,
          range: shareHeatmapRange,
        })
      : null;

  const rangeLabel = buildRangeLabel(range, customStart, customEnd);
  const deviceScopeLabel = formatDeviceLabel(snapshot, deviceScope, remoteDevices, config.privacyMask);

  const cacheHitNum = Number(shares.cacheHitRate) || 0;
  const reasoningShareNum = Number(shares.reasoningShareRate) || 0;
  const persona = derivePersona({
    totalTokens,
    cacheHitRate: cacheHitNum,
    reasoningShare: reasoningShareNum,
    activeToolsCount: scopedTools.length,
    longestStreak: activity.longestStreak,
    activeDays: activity.activeDays,
  });

  const costDisplay =
    config.showCost && totals?.estimated_cost_microusd != null
      ? formatCost(totals.estimated_cost_microusd, currency)
      : null;
  const cacheSavingsDisplay =
    config.showCost && totals?.estimated_cache_savings_microusd != null
      ? formatCost(totals.estimated_cache_savings_microusd, currency)
      : null;

  const insightChips: string[] = [];
  if (activity.peakDayDate && activity.peakDayTokens > 0) {
    insightChips.push(`单日峰值 ${formatCompactTokens(activity.peakDayTokens)} (${activity.peakDayDate.slice(5)})`);
  }
  if (cacheSavingsDisplay) {
    insightChips.push(`缓存省 ${cacheSavingsDisplay}`);
  } else if (cacheHitNum > 0) {
    insightChips.push(`缓存命中 ${cacheHitNum.toFixed(1)}%`);
  }
  if (activity.longestStreak >= 2) {
    insightChips.push(`最长连续 ${activity.longestStreak} 天`);
  }
  if (totals && totals.record_count > 0) {
    insightChips.push(`精确计量 ${exactRatioText}`);
  }

  const limit = config.topLimit;
  const modelDenom = Math.max(1, totalTokens, scopedModels.reduce((s, m) => s + m.total_tokens, 0));
  const models: ShareRankedItem[] = scopedModels.slice(0, limit).map((item, idx) => {
    const split = splitModelLabel(item.label);
    return {
      key: item.key,
      label: split.name,
      subLabel: split.provider,
      totalTokens: item.total_tokens,
      tokensDisplay: formatCompactTokens(item.total_tokens),
      sharePercent: percentOf(item.total_tokens, modelDenom),
      costDisplay:
        config.showCost && item.estimated_cost_microusd != null
          ? formatCost(item.estimated_cost_microusd, currency)
          : null,
      accentColor: RANK_PALETTE[idx % RANK_PALETTE.length],
    };
  });

  const toolDenom = Math.max(1, scopedTools.reduce((s, t) => s + t.total_tokens, 0));
  const tools: ShareRankedItem[] = scopedTools.slice(0, 5).map((item, idx) => ({
    key: item.key,
    label: formatToolLabel(item.key),
    subLabel: `${formatNumber(item.record_count)} 笔`,
    totalTokens: item.total_tokens,
    tokensDisplay: formatCompactTokens(item.total_tokens),
    sharePercent: percentOf(item.total_tokens, toolDenom),
    costDisplay:
      config.showCost && item.estimated_cost_microusd != null
        ? formatCost(item.estimated_cost_microusd, currency)
        : null,
    accentColor: TOOL_COLORS[item.key] ?? RANK_PALETTE[idx % RANK_PALETTE.length],
  }));

  const projectDenom = Math.max(1, scopedProjects.reduce((s, p) => s + p.total_tokens, 0));
  const projects: ShareRankedItem[] = scopedProjects.slice(0, limit).map((item, idx) => ({
    key: item.key,
    label: config.privacyMask ? maskProjectName(item.label, item.key) : item.label,
    subLabel: item.tool_ids?.length
      ? item.tool_ids.slice(0, 2).map(formatToolLabel).join(' · ')
      : null,
    totalTokens: item.total_tokens,
    tokensDisplay: formatCompactTokens(item.total_tokens),
    sharePercent: percentOf(item.total_tokens, projectDenom),
    costDisplay:
      config.showCost && item.estimated_cost_microusd != null
        ? formatCost(item.estimated_cost_microusd, currency)
        : null,
    accentColor: RANK_PALETTE[(idx + 1) % RANK_PALETTE.length],
  }));

  const devices: ShareDeviceItem[] = (() => {
    if (deviceScope !== 'all') return [];
    const list: { key: string; label: string; isLocal: boolean; totalTokens: number }[] = [];
    const localTokens = snapshot.local?.total_tokens ?? 0;
    if (localTokens > 0) {
      const rawName = snapshot.identity?.display_name ?? '本机设备';
      list.push({
        key: snapshot.identity?.device_id ?? 'local',
        label: config.privacyMask
          ? maskDeviceName(rawName, snapshot.identity?.device_id, true)
          : `${rawName} (本机)`,
        isLocal: true,
        totalTokens: localTokens,
      });
    }
    for (const r of snapshot.remote_by_device ?? []) {
      if (r.total_tokens <= 0) continue;
      const meta = remoteDevices.find((d) => d.device_id === r.owner_device_id);
      const rawName = meta?.display_name ?? `节点 ${r.owner_device_id.slice(-6)}`;
      list.push({
        key: r.owner_device_id,
        label: config.privacyMask ? maskDeviceName(rawName, r.owner_device_id, false) : rawName,
        isLocal: false,
        totalTokens: r.total_tokens,
      });
    }
    if (list.length <= 1) return [];
    const totalDev = Math.max(1, list.reduce((s, d) => s + d.totalTokens, 0));
    return list
      .sort((a, b) => b.totalTokens - a.totalTokens)
      .slice(0, 5)
      .map((item) => ({
        ...item,
        tokensDisplay: formatCompactTokens(item.totalTokens),
        sharePercent: percentOf(item.totalTokens, totalDev),
      }));
  })();

  const hasHeatmap = Boolean(heatmapCalendar && heatmapCalendar.weeks.length > 0);
  const hasCurve = scopedDaily.length > 0;
  const showTrend =
    config.trendMode === 'heatmap' ? hasHeatmap : config.trendMode === 'curve' ? hasCurve : false;

  return {
    title: config.title.trim() || '我的 AI 编程战报',
    subtitle: `${rangeLabel} · ${deviceScopeLabel}`,
    authorNote: config.authorNote.trim(),
    generatedDateLabel: anchorIso,
    rangeLabel,
    deviceScopeLabel,
    privacyMask: config.privacyMask,
    showCost: config.showCost,
    personaTitle: persona.title,
    personaTagline: persona.tagline,
    insightChips: insightChips.slice(0, 3),
    totals: {
      totalTokens,
      totalFormatted: formatNumber(totalTokens),
      totalCompact: formatCompactTokens(totalTokens),
      inputFormatted: formatCompactTokens(totals?.input_tokens ?? 0),
      outputFormatted: formatCompactTokens(totals?.output_tokens ?? 0),
      cacheFormatted: formatCompactTokens(shares.cacheTokens),
      reasoningFormatted: formatCompactTokens(totals?.reasoning_tokens ?? 0),
      exactRatioText,
      cacheHitRateText: `${shares.cacheHitRate}%`,
      inputShare: Number(shares.inputShareRate) || 0,
      outputShare: Number(shares.outputShareRate) || 0,
      cacheShare: Number(shares.cacheShareRate) || 0,
      reasoningShare: Number(shares.reasoningShareRate) || 0,
      costDisplay,
      cacheSavingsDisplay,
      recordCountText: `${formatNumber(totals?.record_count ?? 0)} 笔记录`,
    },
    activity: {
      activeDays: activity.activeDays,
      longestStreak: activity.longestStreak,
      currentStreak: activity.currentStreak,
      avgDailyCompact: formatCompactTokens(activity.avgDailyTokens),
      peakDayDate: activity.peakDayDate,
      peakDayWeekday: activity.peakDayWeekday,
      peakDayCompact: activity.peakDayDate ? formatCompactTokens(activity.peakDayTokens) : null,
      peakDayTokens: activity.peakDayTokens,
    },
    funComparison: config.showFunComparison ? buildFunComparison(totalTokens) : null,
    trendMode: config.trendMode,
    curveDaily: scopedDaily,
    heatmapCalendar,
    heatmapColorScheme: heatmapConfig?.colorScheme ?? 'emerald',
    heatmapCustomColor: heatmapConfig?.customColor ?? '#10b981',
    models,
    tools,
    projects,
    devices,
    sections: {
      hero: config.showHeroMetrics,
      insights: config.showInsights,
      trend: showTrend,
      models: config.showModels && models.length > 0,
      tools: config.showTools && tools.length > 0,
      projects: config.showProjects && projects.length > 0,
      devices: config.showDevices && devices.length > 0,
    },
  };
}
