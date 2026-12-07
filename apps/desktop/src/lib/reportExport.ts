import { saveExportFile } from './api';
import { USD_DISPLAY, type DisplayCurrency } from './displayCurrency';
import { formatCost, formatNumber, formatToolLabel, percentOf, relativeTime, splitModelLabel } from './format';
import { maskDeviceName, maskProjectName, maskSessionTitle } from './privacyMode';
import { sessionCacheRate, sessionProjectLabels } from './sessionTimeline';
import type {
  DailyUsage,
  DashboardRange,
  ExportSaveResult,
  SessionUsage,
  UsageBreakdown,
  UsageTotals,
} from './types';

export type ExportFormat = 'csv' | 'json' | 'markdown';

export type ReportColumn = {
  key: string;
  label: string;
  align?: 'left' | 'right';
};

export type ReportSummaryItem = {
  label: string;
  value: string;
};

export type StructuredReport = {
  reportType: 'overview' | 'models' | 'projects' | 'sessions';
  title: string;
  fileStem: string;
  exportedAtIso: string;
  range: DashboardRange | string;
  rangeLabel: string;
  deviceScopeLabel: string;
  currencyCode: string;
  privacyMode: boolean;
  summary: ReportSummaryItem[];
  columns: ReportColumn[];
  rows: Record<string, string | number | null>[];
};

export type ReportMetaOptions = {
  range: DashboardRange | string;
  rangeLabel: string;
  deviceScopeLabel: string;
  currency?: DisplayCurrency;
  privacyMode?: boolean;
  exportedAtMs?: number;
};

function sanitizeCell(value: string | number | null | undefined): string {
  if (value === null || value === undefined) return '';
  return String(value);
}

export function escapeCsvField(value: string | number | null | undefined): string {
  const raw = sanitizeCell(value);
  if (/[",\r\n]/.test(raw)) {
    return `"${raw.replace(/"/g, '""')}"`;
  }
  return raw;
}

function escapeMarkdownCell(value: string | number | null | undefined): string {
  return sanitizeCell(value).replace(/\|/g, '\\|').replace(/\r?\n/g, ' ');
}

export function formatReportAsCsv(report: StructuredReport): string {
  const header = report.columns.map((c) => escapeCsvField(c.label)).join(',');
  const lines = report.rows.map((row) =>
    report.columns.map((c) => escapeCsvField(row[c.key])).join(','),
  );
  return `\uFEFF${[header, ...lines].join('\r\n')}`;
}

export function formatReportAsJson(report: StructuredReport): string {
  return JSON.stringify(
    {
      reportType: report.reportType,
      title: report.title,
      exportedAt: report.exportedAtIso,
      range: report.range,
      rangeLabel: report.rangeLabel,
      deviceScope: report.deviceScopeLabel,
      currency: report.currencyCode,
      privacyMode: report.privacyMode,
      summary: report.summary,
      rows: report.rows,
    },
    null,
    2,
  );
}

export function formatReportAsMarkdown(report: StructuredReport): string {
  const lines: string[] = [
    `# ${report.title}`,
    '',
    `- 统计时间范围：${report.rangeLabel}`,
    `- 设备范围：${report.deviceScopeLabel}`,
    `- 展示币种：${report.currencyCode}`,
    `- 隐私脱敏：${report.privacyMode ? '已开启' : '未开启'}`,
    `- 导出时间：${report.exportedAtIso}`,
  ];

  if (report.summary.length > 0) {
    lines.push('', '## 核心汇总', '');
    for (const item of report.summary) {
      lines.push(`- **${item.label}**：${item.value}`);
    }
  }

  lines.push('', '## 明细数据', '');
  if (report.rows.length === 0) {
    lines.push('_暂无可导出的数据记录。_');
    return lines.join('\n');
  }

  const widths = report.columns.map((col) => {
    const headerLen = col.label.length;
    const maxCell = report.rows.reduce(
      (max, row) => Math.max(max, escapeMarkdownCell(row[col.key]).length),
      0,
    );
    return Math.max(3, headerLen, maxCell);
  });

  const padCell = (text: string, width: number, align: 'left' | 'right' = 'left') =>
    align === 'right' ? text.padStart(width, ' ') : text.padEnd(width, ' ');

  const headerRow = `| ${report.columns.map((c, idx) => padCell(c.label, widths[idx], c.align)).join(' | ')} |`;
  const dividerRow = `| ${report.columns
    .map((c, idx) => (c.align === 'right' ? `${'-'.repeat(Math.max(2, widths[idx] - 1))}:` : '-'.repeat(widths[idx])))
    .join(' | ')} |`;

  const dataRows = report.rows.map(
    (row) =>
      `| ${report.columns
        .map((c, idx) => padCell(escapeMarkdownCell(row[c.key]), widths[idx], c.align))
        .join(' | ')} |`,
  );

  lines.push(headerRow, dividerRow, ...dataRows);
  return lines.join('\n');
}

export function serializeReport(report: StructuredReport, format: ExportFormat): { filename: string; content: string } {
  const dateTag = report.exportedAtIso.slice(0, 10);
  const ext = format === 'csv' ? 'csv' : format === 'json' ? 'json' : 'md';
  const filename = `${report.fileStem}-${dateTag}.${ext}`;
  const content =
    format === 'csv'
      ? formatReportAsCsv(report)
      : format === 'json'
        ? formatReportAsJson(report)
        : formatReportAsMarkdown(report);
  return { filename, content };
}

export async function exportReportFile(report: StructuredReport, format: ExportFormat): Promise<ExportSaveResult> {
  const { filename, content } = serializeReport(report, format);
  return saveExportFile(filename, content);
}

function buildMeta(
  reportType: StructuredReport['reportType'],
  title: string,
  fileStem: string,
  opts: ReportMetaOptions,
) {
  const currency = opts.currency ?? USD_DISPLAY;
  const privacy = Boolean(opts.privacyMode);
  const exportedAtIso = new Date(opts.exportedAtMs ?? Date.now()).toISOString();
  const deviceScopeLabel = privacy
    ? opts.deviceScopeLabel.startsWith('本机')
      ? `本机 · ${maskDeviceName(opts.deviceScopeLabel, 'local', true)}`
      : opts.deviceScopeLabel.startsWith('远端')
        ? `远端 · ${maskDeviceName(opts.deviceScopeLabel, opts.deviceScopeLabel, false)}`
        : opts.deviceScopeLabel
    : opts.deviceScopeLabel;

  return {
    reportType,
    title,
    fileStem,
    exportedAtIso,
    range: opts.range,
    rangeLabel: opts.rangeLabel,
    deviceScopeLabel,
    currencyCode: currency.code,
    privacyMode: privacy,
    currency,
  };
}

export function buildOverviewReport(
  opts: ReportMetaOptions & {
    local: UsageTotals | undefined;
    daily: readonly DailyUsage[];
  },
): StructuredReport {
  const meta = buildMeta('overview', 'TokenScope 使用总览报告', 'tokenscope-overview', opts);
  const totals = opts.local;
  const cacheSavings =
    totals?.estimated_cache_savings_microusd != null
      ? formatCost(totals.estimated_cache_savings_microusd, meta.currency)
      : (totals?.cache_read_tokens ?? 0) > 0
        ? '暂无费率'
        : '—';

  const summary: ReportSummaryItem[] = [
    { label: '总 Token', value: formatNumber(totals?.total_tokens ?? 0) },
    { label: '净输入 Token', value: formatNumber(totals?.input_tokens ?? 0) },
    { label: '输出 Token', value: formatNumber(totals?.output_tokens ?? 0) },
    { label: '缓存读取 Token', value: formatNumber(totals?.cache_read_tokens ?? 0) },
    { label: '缓存写入 Token', value: formatNumber(totals?.cache_write_tokens ?? 0) },
    { label: '推理 Token', value: formatNumber(totals?.reasoning_tokens ?? 0) },
    {
      label: '预估 API 费用',
      value: totals?.estimated_cost_microusd != null ? formatCost(totals.estimated_cost_microusd, meta.currency) : '暂无价格数据',
    },
    { label: '缓存节省估算', value: cacheSavings },
  ];

  const columns: ReportColumn[] = [
    { key: 'date', label: '日期', align: 'left' },
    { key: 'total_tokens', label: '总 Token', align: 'right' },
    { key: 'input_tokens', label: '输入 Token', align: 'right' },
    { key: 'output_tokens', label: '输出 Token', align: 'right' },
    { key: 'cache_read_tokens', label: '缓存读取', align: 'right' },
    { key: 'cache_write_tokens', label: '缓存写入', align: 'right' },
    { key: 'estimated_cost', label: `预估费用 (${meta.currencyCode})`, align: 'right' },
  ];

  const rows = opts.daily.map((day) => ({
    date: day.date,
    total_tokens: day.total_tokens,
    input_tokens: day.input_tokens,
    output_tokens: day.output_tokens,
    cache_read_tokens: day.cache_read_tokens ?? 0,
    cache_write_tokens: day.cache_write_tokens ?? 0,
    estimated_cost:
      day.estimated_cost_microusd != null
        ? formatCost(day.estimated_cost_microusd, meta.currency)
        : '暂无价格数据',
  }));

  return {
    reportType: meta.reportType,
    title: meta.title,
    fileStem: meta.fileStem,
    exportedAtIso: meta.exportedAtIso,
    range: meta.range,
    rangeLabel: meta.rangeLabel,
    deviceScopeLabel: meta.deviceScopeLabel,
    currencyCode: meta.currencyCode,
    privacyMode: meta.privacyMode,
    summary,
    columns,
    rows,
  };
}

export function buildModelsReport(
  opts: ReportMetaOptions & {
    models: readonly UsageBreakdown[];
  },
): StructuredReport {
  const meta = buildMeta('models', 'TokenScope 模型排行报告', 'tokenscope-models', opts);
  const totalTokens = opts.models.reduce((sum, m) => sum + m.total_tokens, 0);
  const summary: ReportSummaryItem[] = [
    { label: '模型条目数', value: formatNumber(opts.models.length) },
    { label: '总 Token', value: formatNumber(totalTokens) },
  ];

  const columns: ReportColumn[] = [
    { key: 'rank', label: '排名', align: 'right' },
    { key: 'model', label: '模型名称', align: 'left' },
    { key: 'provider', label: '供应商', align: 'left' },
    { key: 'total_tokens', label: '总 Token', align: 'right' },
    { key: 'share', label: '占比', align: 'right' },
    { key: 'estimated_cost', label: `预估费用 (${meta.currencyCode})`, align: 'right' },
    { key: 'record_count', label: '记录数', align: 'right' },
    { key: 'exact_records', label: '精确记录', align: 'right' },
  ];

  const rows = opts.models.map((item, index) => {
    const info = splitModelLabel(item.label);
    return {
      rank: index + 1,
      model: info.name,
      provider: info.provider ?? '—',
      total_tokens: item.total_tokens,
      share: `${percentOf(item.total_tokens, Math.max(1, totalTokens)).toFixed(1)}%`,
      estimated_cost:
        item.estimated_cost_microusd != null
          ? formatCost(item.estimated_cost_microusd, meta.currency)
          : '暂无价格数据',
      record_count: item.record_count,
      exact_records: item.exact_records,
    };
  });

  return {
    reportType: meta.reportType,
    title: meta.title,
    fileStem: meta.fileStem,
    exportedAtIso: meta.exportedAtIso,
    range: meta.range,
    rangeLabel: meta.rangeLabel,
    deviceScopeLabel: meta.deviceScopeLabel,
    currencyCode: meta.currencyCode,
    privacyMode: meta.privacyMode,
    summary,
    columns,
    rows,
  };
}

export function buildProjectsReport(
  opts: ReportMetaOptions & {
    projects: readonly UsageBreakdown[];
    shareDenominator?: number;
  },
): StructuredReport {
  const meta = buildMeta('projects', 'TokenScope 项目消耗报告', 'tokenscope-projects', opts);
  const totalTokens = opts.projects.reduce((sum, p) => sum + p.total_tokens, 0);
  const denom = Math.max(1, opts.shareDenominator ?? totalTokens);

  const summary: ReportSummaryItem[] = [
    { label: '项目条目数', value: formatNumber(opts.projects.length) },
    { label: '项目总 Token', value: formatNumber(totalTokens) },
  ];

  const columns: ReportColumn[] = [
    { key: 'rank', label: '排名', align: 'right' },
    { key: 'project', label: '项目名称', align: 'left' },
    { key: 'total_tokens', label: 'Token 消耗量', align: 'right' },
    { key: 'share', label: '占比', align: 'right' },
    { key: 'record_count', label: '记录数', align: 'right' },
    { key: 'avg_tokens', label: '单笔均值', align: 'right' },
    { key: 'estimated_cost', label: `预估费用 (${meta.currencyCode})`, align: 'right' },
  ];

  const rows = opts.projects.map((prj, index) => ({
    rank: index + 1,
    project: meta.privacyMode ? maskProjectName(prj.label, prj.key) : prj.label,
    total_tokens: prj.total_tokens,
    share: `${percentOf(prj.total_tokens, denom).toFixed(1)}%`,
    record_count: prj.record_count,
    avg_tokens: prj.record_count > 0 ? Math.round(prj.total_tokens / prj.record_count) : 0,
    estimated_cost:
      prj.estimated_cost_microusd != null
        ? formatCost(prj.estimated_cost_microusd, meta.currency)
        : '暂无价格数据',
  }));

  return {
    reportType: meta.reportType,
    title: meta.title,
    fileStem: meta.fileStem,
    exportedAtIso: meta.exportedAtIso,
    range: meta.range,
    rangeLabel: meta.rangeLabel,
    deviceScopeLabel: meta.deviceScopeLabel,
    currencyCode: meta.currencyCode,
    privacyMode: meta.privacyMode,
    summary,
    columns,
    rows,
  };
}

export function buildSessionsReport(
  opts: ReportMetaOptions & {
    sessions: readonly SessionUsage[];
    getProjectLabel: (projectId: string) => string;
    totalFilteredCount?: number;
  },
): StructuredReport {
  const meta = buildMeta('sessions', 'TokenScope 会话分析报告', 'tokenscope-sessions', opts);
  const totalTokens = opts.sessions.reduce((sum, s) => sum + s.total_tokens, 0);

  const summary: ReportSummaryItem[] = [
    { label: '导出会话数', value: formatNumber(opts.sessions.length) },
    ...(opts.totalFilteredCount !== undefined
      ? [{ label: '筛选匹配总数', value: formatNumber(opts.totalFilteredCount) }]
      : []),
    { label: '本页 Token 合计', value: formatNumber(totalTokens) },
  ];

  const columns: ReportColumn[] = [
    { key: 'title', label: '会话标题', align: 'left' },
    { key: 'tool', label: '工具', align: 'left' },
    { key: 'project', label: '关联项目', align: 'left' },
    { key: 'model', label: '主要模型', align: 'left' },
    { key: 'total_tokens', label: 'Token 用量', align: 'right' },
    { key: 'cache_rate', label: '缓存率', align: 'right' },
    { key: 'responses', label: '响应次数', align: 'right' },
    { key: 'records', label: '记录数', align: 'right' },
    { key: 'last_event', label: '最近事件', align: 'left' },
  ];

  const rows = opts.sessions.map((session) => {
    const projectNames = sessionProjectLabels(session, opts.getProjectLabel);
    const displayProjects = meta.privacyMode
      ? session.project_ids.map((pid) => maskProjectName(opts.getProjectLabel(pid), pid))
      : projectNames;

    return {
      title: meta.privacyMode
        ? maskSessionTitle(session.display_name, session.session_id)
        : (session.display_name ?? '未命名会话'),
      tool: formatToolLabel(session.tool_id),
      project: displayProjects.length > 0 ? displayProjects.join(' · ') : '—',
      model: session.models[0]?.model_id ?? '—',
      total_tokens: session.total_tokens,
      cache_rate: sessionCacheRate(session),
      responses: session.known_response_count ?? '—',
      records: session.usage_record_count,
      last_event:
        session.last_event_at_ms != null
          ? relativeTime(session.last_event_at_ms, opts.exportedAtMs ?? Date.now())
          : '时间未知',
    };
  });

  return {
    reportType: meta.reportType,
    title: meta.title,
    fileStem: meta.fileStem,
    exportedAtIso: meta.exportedAtIso,
    range: meta.range,
    rangeLabel: meta.rangeLabel,
    deviceScopeLabel: meta.deviceScopeLabel,
    currencyCode: meta.currencyCode,
    privacyMode: meta.privacyMode,
    summary,
    columns,
    rows,
  };
}
