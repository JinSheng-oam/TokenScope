import { formatCompactTokens } from './dashboardView';
import { HEATMAP_COLOR_PRESETS } from './heatmapConfig';
import type { ShareCardData, ShareDeviceItem, ShareRankedItem, ShareThemeId } from './shareAnalytics';

export const SHARE_CARD_WIDTH = 680;
export const SHARE_CARD_SCALE = 2;

const PAD_X = 26;
const INNER_W = SHARE_CARD_WIDTH - PAD_X * 2;
const SECTION_GAP = 10;
const FONT_UI =
  "'TokenScope Inter', 'Inter', 'Segoe UI Variable Text', 'Microsoft YaHei UI', 'PingFang SC', system-ui, sans-serif";
const FONT_MONO = "'JetBrains Mono', 'Cascadia Code', Consolas, monospace";

interface ThemeTokens {
  isDark: boolean;
  bg: string;
  bgSecondary: string;
  glowA: string;
  glowB: string;
  dotGrid: string;
  cardBg: string;
  cardAltBg: string;
  cardBorder: string;
  trackBg: string;
  textPrimary: string;
  textSecondary: string;
  textMuted: string;
  brand: string;
  brandSoft: string;
  brandBorder: string;
  brandText: string;
  exact: string;
  exactSoft: string;
  input: string;
  output: string;
  cache: string;
  curveStroke: string;
  curveFillTop: string;
  curveFillBottom: string;
  heatmap0: string;
  heatmapRamp: [string, string, string, string];
}

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return `rgba(94, 106, 210, ${alpha})`;
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function resolveThemeTokens(theme: ShareThemeId, data: ShareCardData): ThemeTokens {
  const presetAccent =
    data.heatmapColorScheme === 'custom'
      ? data.heatmapCustomColor
      : HEATMAP_COLOR_PRESETS.find((p) => p.id === data.heatmapColorScheme)?.color ?? '#10b981';

  const makeRamp = (accent: string, isDark: boolean): [string, string, string, string] =>
    isDark
      ? [hexToRgba(accent, 0.28), hexToRgba(accent, 0.52), hexToRgba(accent, 0.78), accent]
      : [hexToRgba(accent, 0.24), hexToRgba(accent, 0.48), hexToRgba(accent, 0.74), accent];

  switch (theme) {
    case 'alabaster':
      return {
        isDark: false,
        bg: '#F4F6FA',
        bgSecondary: '#E9EEF6',
        glowA: 'rgba(79, 91, 213, 0.14)',
        glowB: 'rgba(16, 185, 129, 0.11)',
        dotGrid: 'rgba(15, 23, 42, 0.045)',
        cardBg: '#FFFFFF',
        cardAltBg: '#F8FAFC',
        cardBorder: 'rgba(15, 23, 42, 0.09)',
        trackBg: '#E6EAF2',
        textPrimary: '#0F172A',
        textSecondary: '#334155',
        textMuted: '#64748B',
        brand: '#4F5BD5',
        brandSoft: 'rgba(79, 91, 213, 0.10)',
        brandBorder: 'rgba(79, 91, 213, 0.26)',
        brandText: '#404BC2',
        exact: '#059669',
        exactSoft: 'rgba(16, 185, 129, 0.12)',
        input: '#4F5BD5',
        output: '#7C3AED',
        cache: '#10B981',
        curveStroke: '#4F5BD5',
        curveFillTop: 'rgba(79, 91, 213, 0.28)',
        curveFillBottom: 'rgba(79, 91, 213, 0.01)',
        heatmap0: '#EAEEF5',
        heatmapRamp: makeRamp(presetAccent, false),
      };
    case 'aurora':
      return {
        isDark: true,
        bg: '#07111B',
        bgSecondary: '#0C1A28',
        glowA: 'rgba(16, 185, 129, 0.20)',
        glowB: 'rgba(6, 182, 212, 0.16)',
        dotGrid: 'rgba(255, 255, 255, 0.04)',
        cardBg: 'rgba(15, 29, 43, 0.88)',
        cardAltBg: 'rgba(255, 255, 255, 0.035)',
        cardBorder: 'rgba(148, 224, 214, 0.14)',
        trackBg: 'rgba(255, 255, 255, 0.07)',
        textPrimary: '#F0FDF9',
        textSecondary: '#B3D1D8',
        textMuted: '#73939E',
        brand: '#34D399',
        brandSoft: 'rgba(52, 211, 153, 0.14)',
        brandBorder: 'rgba(52, 211, 153, 0.34)',
        brandText: '#6EE7B7',
        exact: '#34D399',
        exactSoft: 'rgba(52, 211, 153, 0.15)',
        input: '#38BDF8',
        output: '#A78BFA',
        cache: '#34D399',
        curveStroke: '#34D399',
        curveFillTop: 'rgba(52, 211, 153, 0.34)',
        curveFillBottom: 'rgba(52, 211, 153, 0.00)',
        heatmap0: 'rgba(255, 255, 255, 0.06)',
        heatmapRamp: makeRamp(data.heatmapColorScheme === 'emerald' ? '#34D399' : presetAccent, true),
      };
    case 'sunset':
      return {
        isDark: true,
        bg: '#130F0D',
        bgSecondary: '#1C1613',
        glowA: 'rgba(245, 158, 11, 0.20)',
        glowB: 'rgba(244, 63, 94, 0.14)',
        dotGrid: 'rgba(255, 240, 230, 0.04)',
        cardBg: 'rgba(29, 23, 20, 0.90)',
        cardAltBg: 'rgba(255, 255, 255, 0.035)',
        cardBorder: 'rgba(251, 191, 36, 0.15)',
        trackBg: 'rgba(255, 255, 255, 0.075)',
        textPrimary: '#FDF8F5',
        textSecondary: '#D6C7BE',
        textMuted: '#99877D',
        brand: '#F59E0B',
        brandSoft: 'rgba(245, 158, 11, 0.15)',
        brandBorder: 'rgba(245, 158, 11, 0.34)',
        brandText: '#FCD34D',
        exact: '#34D399',
        exactSoft: 'rgba(52, 211, 153, 0.14)',
        input: '#F59E0B',
        output: '#FB7185',
        cache: '#34D399',
        curveStroke: '#F59E0B',
        curveFillTop: 'rgba(245, 158, 11, 0.32)',
        curveFillBottom: 'rgba(245, 158, 11, 0.00)',
        heatmap0: 'rgba(255, 255, 255, 0.06)',
        heatmapRamp: makeRamp(data.heatmapColorScheme === 'emerald' ? '#F59E0B' : presetAccent, true),
      };
    case 'obsidian':
    default:
      return {
        isDark: true,
        bg: '#0B0D14',
        bgSecondary: '#111521',
        glowA: 'rgba(94, 106, 210, 0.24)',
        glowB: 'rgba(139, 92, 246, 0.16)',
        dotGrid: 'rgba(255, 255, 255, 0.04)',
        cardBg: 'rgba(21, 25, 34, 0.92)',
        cardAltBg: 'rgba(255, 255, 255, 0.035)',
        cardBorder: 'rgba(255, 255, 255, 0.09)',
        trackBg: 'rgba(255, 255, 255, 0.075)',
        textPrimary: '#F3F5F8',
        textSecondary: '#B2BBC8',
        textMuted: '#7C8795',
        brand: '#8E99F3',
        brandSoft: 'rgba(117, 129, 245, 0.15)',
        brandBorder: 'rgba(117, 129, 245, 0.34)',
        brandText: '#A5AEFF',
        exact: '#34D399',
        exactSoft: 'rgba(52, 211, 153, 0.14)',
        input: '#6366F1',
        output: '#A855F7',
        cache: '#10B981',
        curveStroke: '#8E99F3',
        curveFillTop: 'rgba(142, 153, 243, 0.34)',
        curveFillBottom: 'rgba(142, 153, 243, 0.00)',
        heatmap0: 'rgba(255, 255, 255, 0.06)',
        heatmapRamp: makeRamp(presetAccent, true),
      };
  }
}

function roundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const radius = Math.max(0, Math.min(r, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.lineTo(x + w - radius, y);
  ctx.arcTo(x + w, y, x + w, y + radius, radius);
  ctx.lineTo(x + w, y + h - radius);
  ctx.arcTo(x + w, y + h, x + w - radius, y + h, radius);
  ctx.lineTo(x + radius, y + h);
  ctx.arcTo(x, y + h, x, y + h - radius, radius);
  ctx.lineTo(x, y + radius);
  ctx.arcTo(x, y, x + radius, y, radius);
  ctx.closePath();
}

function fillRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
  fill: string | CanvasGradient,
  stroke?: string,
): void {
  roundedRectPath(ctx, x, y, w, h, r);
  ctx.fillStyle = fill;
  ctx.fill();
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = 1;
    ctx.stroke();
  }
}

function truncateText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (maxWidth <= 8) return '';
  if (ctx.measureText(text).width <= maxWidth) return text;
  let end = text.length;
  while (end > 1 && ctx.measureText(`${text.slice(0, end)}…`).width > maxWidth) {
    end -= 1;
  }
  return `${text.slice(0, end)}…`;
}

function measureFittedFont(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  weight: number,
  maxPx: number,
  minPx: number,
  family: string,
): { font: string; text: string } {
  for (let size = maxPx; size >= minPx; size -= 0.5) {
    const font = `${weight} ${size}px ${family}`;
    ctx.font = font;
    if (ctx.measureText(text).width <= maxWidth) {
      return { font, text };
    }
  }
  const minFont = `${weight} ${minPx}px ${family}`;
  ctx.font = minFont;
  return { font: minFont, text: truncateText(ctx, text, maxWidth) };
}

function drawPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  text: string,
  opts: {
    bg: string;
    border?: string;
    color: string;
    font?: string;
    height?: number;
    padX?: number;
  },
): number {
  const height = opts.height ?? 24;
  const padX = opts.padX ?? 10;
  ctx.save();
  ctx.font = opts.font ?? `600 11px ${FONT_UI}`;
  const textW = ctx.measureText(text).width;
  const width = Math.ceil(textW + padX * 2);
  fillRoundedRect(ctx, x, y, width, height, height / 2, opts.bg, opts.border);
  ctx.fillStyle = opts.color;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  ctx.fillText(text, x + padX, y + height / 2 + 0.5);
  ctx.restore();
  return width;
}

function measureSectionHeights(data: ShareCardData): {
  headerH: number;
  heroH: number;
  insightsH: number;
  trendH: number;
  modelsH: number;
  toolsH: number;
  projectsH: number;
  devicesH: number;
  footerH: number;
  totalH: number;
} {
  const headerH = data.insightChips.length > 0 ? 142 : 114;
  const heroH = data.sections.hero ? 178 : 0;
  const insightsH = data.sections.insights ? (data.funComparison ? 114 : 74) : 0;

  let trendH = 0;
  if (data.sections.trend) {
    if (data.trendMode === 'heatmap' && data.heatmapCalendar) {
      const weeks = Math.max(1, data.heatmapCalendar.weeks.length);
      const availW = INNER_W - 64;
      const gap = weeks > 20 ? 3 : 4;
      const cell = Math.max(7, Math.min(18, Math.floor((availW - (weeks - 1) * gap) / weeks)));
      const gridH = cell * 7 + gap * 6;
      trendH = 62 + gridH + 30;
    } else {
      trendH = 182;
    }
  }

  const rankedCardH = (count: number) => 46 + count * 34;
  const modelsH = data.sections.models ? rankedCardH(data.models.length) : 0;
  const toolsH = data.sections.tools ? rankedCardH(data.tools.length) : 0;
  const devicesH = data.sections.devices ? rankedCardH(data.devices.length) : 0;
  const projectsH = data.sections.projects ? rankedCardH(data.projects.length) : 0;

  const footerH = 40;

  let totalH = 22 + headerH;
  if (heroH > 0) totalH += SECTION_GAP + heroH;
  if (insightsH > 0) totalH += SECTION_GAP + insightsH;
  if (trendH > 0) totalH += SECTION_GAP + trendH;
  if (modelsH > 0) totalH += SECTION_GAP + modelsH;
  if (toolsH > 0) totalH += SECTION_GAP + toolsH;
  if (devicesH > 0) totalH += SECTION_GAP + devicesH;
  if (projectsH > 0) totalH += SECTION_GAP + projectsH;
  totalH += 14 + footerH + 18;

  return {
    headerH,
    heroH,
    insightsH,
    trendH,
    modelsH,
    toolsH,
    projectsH,
    devicesH,
    footerH,
    totalH,
  };
}

function drawRankedCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  title: string,
  subtitle: string,
  items: ShareRankedItem[],
  tokens: ThemeTokens,
): void {
  fillRoundedRect(ctx, x, y, w, h, 14, tokens.cardBg, tokens.cardBorder);

  ctx.save();
  ctx.font = `700 13px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText(title, x + 18, y + 14);

  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textAlign = 'right';
  ctx.fillText(subtitle, x + w - 18, y + 15);

  let rowY = y + 42;
  const maxVal = Math.max(1, ...items.map((item) => item.totalTokens));
  const innerW = w - 36;

  for (const item of items) {
    // Dot
    ctx.beginPath();
    ctx.arc(x + 23, rowY + 8, 3.5, 0, Math.PI * 2);
    ctx.fillStyle = item.accentColor;
    ctx.fill();

    // Right stats first so we know remaining space for label
    const costPart = item.costDisplay ? ` · ${item.costDisplay}` : '';
    const statText = `${item.tokensDisplay}${costPart}  ${item.sharePercent.toFixed(1)}%`;
    ctx.font = `600 11.5px ${FONT_MONO}`;
    const statW = ctx.measureText(statText).width;

    ctx.fillStyle = tokens.textSecondary;
    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    ctx.fillText(statText, x + w - 18, rowY + 8);

    const labelMaxW = Math.max(80, innerW - statW - 22);
    const labelBase = item.subLabel ? `${item.label} · ${item.subLabel}` : item.label;
    const fitted = measureFittedFont(ctx, labelBase, labelMaxW, 600, 12, 10.5, FONT_UI);
    ctx.font = fitted.font;
    ctx.fillStyle = tokens.textPrimary;
    ctx.textAlign = 'left';
    ctx.fillText(fitted.text, x + 33, rowY + 8);

    // Track
    const barY = rowY + 20;
    fillRoundedRect(ctx, x + 18, barY, innerW, 5.5, 2.75, tokens.trackBg);
    const fillW = Math.max(6, Math.round((item.totalTokens / maxVal) * innerW));
    fillRoundedRect(ctx, x + 18, barY, fillW, 5.5, 2.75, item.accentColor);

    rowY += 34;
  }
  ctx.restore();
}

function drawDevicesCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  devices: ShareDeviceItem[],
  tokens: ThemeTokens,
): void {
  const ranked: ShareRankedItem[] = devices.map((d, idx) => ({
    key: d.key,
    label: d.label,
    subLabel: d.isLocal ? '当前主机' : '同步节点',
    totalTokens: d.totalTokens,
    tokensDisplay: d.tokensDisplay,
    sharePercent: d.sharePercent,
    costDisplay: null,
    accentColor: idx === 0 ? tokens.exact : tokens.brand,
  }));
  drawRankedCard(ctx, x, y, w, h, '多设备算力分布', `${devices.length} 个节点`, ranked, tokens);
}

function drawCurveChart(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  data: ShareCardData,
  tokens: ThemeTokens,
): void {
  fillRoundedRect(ctx, x, y, w, h, 14, tokens.cardBg, tokens.cardBorder);

  const daily = data.curveDaily;
  ctx.save();
  ctx.font = `700 13px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText('每日 Token 趋势', x + 18, y + 16);

  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textAlign = 'right';
  ctx.fillText(`${daily.length} 天样本`, x + w - 18, y + 17);

  const plotX = x + 22;
  const plotY = y + 48;
  const plotW = w - 44;
  const plotH = h - 80;
  const topHeadroom = 24;

  // Grid lines
  for (let i = 0; i <= 2; i += 1) {
    const gy = plotY + topHeadroom + ((plotH - topHeadroom) * i) / 2;
    ctx.beginPath();
    ctx.setLineDash([3, 3]);
    ctx.moveTo(plotX, gy);
    ctx.lineTo(plotX + plotW, gy);
    ctx.strokeStyle = tokens.cardBorder;
    ctx.lineWidth = 1;
    ctx.stroke();
  }
  ctx.setLineDash([]);

  const maxTokens = Math.max(1, ...daily.map((d) => d.total_tokens));
  const usableH = Math.max(24, plotH - topHeadroom);
  const points = daily.map((d, idx) => {
    const px = daily.length === 1 ? plotX + plotW / 2 : plotX + (idx / (daily.length - 1)) * plotW;
    const py = plotY + plotH - (d.total_tokens / maxTokens) * usableH;
    return { x: px, y: py, date: d.date, tokens: d.total_tokens };
  });

  if (points.length === 1) {
    const pt = points[0];
    ctx.beginPath();
    ctx.arc(pt.x, pt.y, 5, 0, Math.PI * 2);
    ctx.fillStyle = tokens.curveStroke;
    ctx.fill();
  } else if (points.length > 1) {
    const buildCurvePath = () => {
      ctx.beginPath();
      ctx.moveTo(points[0].x, points[0].y);
      for (let i = 1; i < points.length; i += 1) {
        const prev = points[i - 1];
        const curr = points[i];
        const midX = (prev.x + curr.x) / 2;
        ctx.bezierCurveTo(midX, prev.y, midX, curr.y, curr.x, curr.y);
      }
    };

    // Area fill
    const grad = ctx.createLinearGradient(0, plotY, 0, plotY + plotH);
    grad.addColorStop(0, tokens.curveFillTop);
    grad.addColorStop(1, tokens.curveFillBottom);
    buildCurvePath();
    ctx.lineTo(points[points.length - 1].x, plotY + plotH);
    ctx.lineTo(points[0].x, plotY + plotH);
    ctx.closePath();
    ctx.fillStyle = grad;
    ctx.fill();

    // Stroke
    buildCurvePath();
    ctx.strokeStyle = tokens.curveStroke;
    ctx.lineWidth = 2.4;
    ctx.stroke();

    // Peak highlight
    let peak = points[0];
    for (const p of points) {
      if (p.tokens > peak.tokens) peak = p;
    }
    if (peak.tokens > 0) {
      ctx.beginPath();
      ctx.arc(peak.x, peak.y, 6, 0, Math.PI * 2);
      ctx.fillStyle = hexToRgba(tokens.curveStroke, 0.28);
      ctx.fill();

      ctx.beginPath();
      ctx.arc(peak.x, peak.y, 3.5, 0, Math.PI * 2);
      ctx.fillStyle = tokens.curveStroke;
      ctx.fill();

      const label = `峰值 ${formatCompactTokens(peak.tokens)} (${peak.date.slice(5)})`;
      ctx.font = `600 10px ${FONT_MONO}`;
      ctx.fillStyle = tokens.brandText;
      ctx.textAlign = peak.x > plotX + plotW * 0.72 ? 'right' : peak.x < plotX + plotW * 0.28 ? 'left' : 'center';
      ctx.textBaseline = 'bottom';
      ctx.fillText(label, peak.x, Math.max(plotY + 14, peak.y - 9));
    }
  }

  // Axis dates
  if (daily.length > 0) {
    ctx.font = `500 10.5px ${FONT_MONO}`;
    ctx.fillStyle = tokens.textMuted;
    ctx.textBaseline = 'bottom';
    ctx.textAlign = 'left';
    ctx.fillText(daily[0].date, plotX, y + h - 12);
    if (daily.length > 1) {
      ctx.textAlign = 'right';
      ctx.fillText(daily[daily.length - 1].date, plotX + plotW, y + h - 12);
    }
  }
  ctx.restore();
}

function drawHeatmapCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  data: ShareCardData,
  tokens: ThemeTokens,
): void {
  const cal = data.heatmapCalendar;
  if (!cal) return;
  fillRoundedRect(ctx, x, y, w, h, 14, tokens.cardBg, tokens.cardBorder);

  ctx.save();
  ctx.font = `700 13px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText('活跃度热力图', x + 18, y + 16);

  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textAlign = 'right';
  ctx.fillText(
    `${cal.weeks.length} 周 · 活跃 ${cal.activeDays} 天 · ${cal.rangeStartDate} ~ ${cal.rangeEndDate}`,
    x + w - 18,
    y + 17,
  );

  const weeks = cal.weeks.length;
  const labelLeftW = 24;
  const availW = w - 36 - labelLeftW;
  const gap = weeks > 20 ? 3 : 4;
  const cellSize = Math.max(7, Math.min(18, Math.floor((availW - (weeks - 1) * gap) / weeks)));
  const gridW = weeks * cellSize + (weeks - 1) * gap;
  const gridStartX = x + 18 + labelLeftW + Math.max(0, Math.floor((availW - gridW) / 2));
  const gridStartY = y + 58;

  // Month headers
  ctx.font = `500 10px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'bottom';
  for (const mh of cal.monthHeaders) {
    const mx = gridStartX + mh.colIndex * (cellSize + gap);
    ctx.textAlign = mh.align === 'end' ? 'right' : 'left';
    ctx.fillText(mh.label, mh.align === 'end' ? mx + cellSize : mx, gridStartY - 5);
  }

  // Weekday labels (Mon / Wed / Fri / Sun -> rows 0, 2, 4, 6)
  const dayTags: [number, string][] = [
    [0, '一'],
    [2, '三'],
    [4, '五'],
    [6, '日'],
  ];
  ctx.font = `500 10px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'right';
  for (const [rowIdx, label] of dayTags) {
    const cy = gridStartY + rowIdx * (cellSize + gap) + cellSize / 2;
    ctx.fillText(label, gridStartX - 8, cy);
  }

  // Cells
  const cellRadius = Math.max(2, Math.floor(cellSize * 0.24));
  for (let col = 0; col < cal.weeks.length; col += 1) {
    const week = cal.weeks[col];
    for (let row = 0; row < week.length; row += 1) {
      const cell = week[row];
      if (cell.isFuture) continue;
      const cx = gridStartX + col * (cellSize + gap);
      const cy = gridStartY + row * (cellSize + gap);
      const fill =
        cell.level === 0
          ? tokens.heatmap0
          : tokens.heatmapRamp[cell.level - 1] ?? tokens.heatmapRamp[3];
      fillRoundedRect(ctx, cx, cy, cellSize, cellSize, cellRadius, fill);
    }
  }

  // Bottom footer row: Peak left + Legend right
  const footY = y + h - 18;
  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  const peakText =
    cal.peakDate && cal.peakTokens > 0
      ? `单日峰值：${cal.peakDate} (${formatCompactTokens(cal.peakTokens)})`
      : '暂无活跃记录';
  ctx.fillText(peakText, x + 18, footY);

  // Legend: 少 [][][][][] 多
  const boxSize = 10;
  const boxGap = 3;
  const colors = [tokens.heatmap0, ...tokens.heatmapRamp];
  ctx.font = `500 10.5px ${FONT_UI}`;
  const moreW = ctx.measureText('多').width;
  const lessW = ctx.measureText('少').width;
  const swatchesW = colors.length * boxSize + (colors.length - 1) * boxGap;
  let lx = x + w - 18 - moreW - 6 - swatchesW - 6 - lessW;
  ctx.textAlign = 'left';
  ctx.fillText('少', lx, footY);
  lx += lessW + 6;
  for (const colColor of colors) {
    fillRoundedRect(ctx, lx, footY - boxSize / 2, boxSize, boxSize, 2.5, colColor);
    lx += boxSize + boxGap;
  }
  ctx.fillText('多', lx - boxGap + 6, footY);

  ctx.restore();
}

export function renderShareCardToCanvas(
  canvas: HTMLCanvasElement,
  data: ShareCardData,
  theme: ShareThemeId,
  scale = SHARE_CARD_SCALE,
): { width: number; height: number } {
  const tokens = resolveThemeTokens(theme, data);
  const layout = measureSectionHeights(data);

  canvas.width = SHARE_CARD_WIDTH * scale;
  canvas.height = layout.totalH * scale;

  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return { width: SHARE_CARD_WIDTH, height: layout.totalH };
  }

  ctx.save();
  ctx.scale(scale, scale);

  // 1. Background canvas + subtle ambient glow + dot grid
  ctx.fillStyle = tokens.bg;
  ctx.fillRect(0, 0, SHARE_CARD_WIDTH, layout.totalH);

  const glow1 = ctx.createRadialGradient(110, 40, 10, 110, 40, 340);
  glow1.addColorStop(0, tokens.glowA);
  glow1.addColorStop(1, 'transparent');
  ctx.fillStyle = glow1;
  ctx.fillRect(0, 0, SHARE_CARD_WIDTH, layout.totalH);

  const glow2 = ctx.createRadialGradient(SHARE_CARD_WIDTH - 60, layout.totalH * 0.55, 10, SHARE_CARD_WIDTH - 60, layout.totalH * 0.55, 320);
  glow2.addColorStop(0, tokens.glowB);
  glow2.addColorStop(1, 'transparent');
  ctx.fillStyle = glow2;
  ctx.fillRect(0, 0, SHARE_CARD_WIDTH, layout.totalH);

  // Subtle top dot matrix texture
  ctx.fillStyle = tokens.dotGrid;
  for (let gx = 16; gx < SHARE_CARD_WIDTH; gx += 18) {
    for (let gy = 16; gy < Math.min(220, layout.totalH); gy += 18) {
      ctx.beginPath();
      ctx.arc(gx, gy, 1, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  // 2. Header Zone
  let cursorY = 22;

  // Brand mark + Meta pills
  fillRoundedRect(ctx, PAD_X, cursorY, 24, 24, 7, tokens.brand);
  // Geometric prism inside mark
  ctx.strokeStyle = tokens.isDark ? '#0B0D14' : '#FFFFFF';
  ctx.lineWidth = 1.9;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  ctx.beginPath();
  ctx.moveTo(PAD_X + 7, cursorY + 15);
  ctx.lineTo(PAD_X + 12, cursorY + 7);
  ctx.lineTo(PAD_X + 17, cursorY + 15);
  ctx.closePath();
  ctx.stroke();

  ctx.font = `700 13px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  ctx.fillText('TokenScope', PAD_X + 32, cursorY + 12);

  // Top right scope pills
  ctx.font = `600 11px ${FONT_UI}`;
  const rangePillText = data.rangeLabel;
  const devicePillText = truncateText(ctx, data.deviceScopeLabel, 170);
  const rangePillW = Math.ceil(ctx.measureText(rangePillText).width + 20);
  const devicePillW = Math.ceil(ctx.measureText(devicePillText).width + 20);
  drawPill(ctx, SHARE_CARD_WIDTH - PAD_X - rangePillW, cursorY, rangePillText, {
    bg: tokens.cardBg,
    border: tokens.cardBorder,
    color: tokens.textSecondary,
    height: 24,
  });
  drawPill(ctx, SHARE_CARD_WIDTH - PAD_X - rangePillW - 8 - devicePillW, cursorY, devicePillText, {
    bg: tokens.cardBg,
    border: tokens.cardBorder,
    color: tokens.textSecondary,
    height: 24,
  });

  // Title
  ctx.font = `800 24px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText(truncateText(ctx, data.title, INNER_W), PAD_X, cursorY + 34);

  // Persona badge + tagline
  const badgeW = drawPill(ctx, PAD_X, cursorY + 69, data.personaTitle, {
    bg: tokens.brandSoft,
    border: tokens.brandBorder,
    color: tokens.brandText,
    height: 23,
    padX: 11,
  });

  ctx.font = `500 11.5px ${FONT_UI}`;
  ctx.fillStyle = tokens.textSecondary;
  ctx.textBaseline = 'middle';
  ctx.fillText(
    truncateText(ctx, data.personaTagline, INNER_W - badgeW - 12),
    PAD_X + badgeW + 10,
    cursorY + 80.5,
  );

  // Insight chips row
  if (data.insightChips.length > 0) {
    let chipX = PAD_X;
    const chipY = cursorY + 103;
    for (const chip of data.insightChips) {
      ctx.font = `600 11px ${FONT_UI}`;
      const cw = Math.ceil(ctx.measureText(chip).width + 18);
      if (chipX + cw > SHARE_CARD_WIDTH - PAD_X) break;
      drawPill(ctx, chipX, chipY, chip, {
        bg: tokens.cardAltBg,
        border: tokens.cardBorder,
        color: tokens.textSecondary,
        height: 22,
        padX: 9,
      });
      chipX += cw + 8;
    }
  }

  cursorY += layout.headerH;

  // 3. Hero KPI Card
  if (data.sections.hero) {
    cursorY += SECTION_GAP;
    const cardY = cursorY;
    fillRoundedRect(ctx, PAD_X, cardY, INNER_W, layout.heroH, 16, tokens.cardBg, tokens.cardBorder);

    // Subtle accent stripe along top
    const stripeGrad = ctx.createLinearGradient(PAD_X, cardY, PAD_X + INNER_W, cardY);
    stripeGrad.addColorStop(0, tokens.brand);
    stripeGrad.addColorStop(0.5, tokens.output);
    stripeGrad.addColorStop(1, tokens.exact);
    fillRoundedRect(ctx, PAD_X + 18, cardY, INNER_W - 36, 2.5, 1.5, stripeGrad);

    ctx.font = `600 11.5px ${FONT_UI}`;
    ctx.fillStyle = tokens.textMuted;
    ctx.textBaseline = 'top';
    ctx.textAlign = 'left';
    ctx.fillText('总 Token 消耗量', PAD_X + 20, cardY + 16);

    // Cost or exact badge top-right
    if (data.totals.costDisplay) {
      const costText = `API 估算 ${data.totals.costDisplay}`;
      ctx.font = `700 12px ${FONT_MONO}`;
      const costW = Math.ceil(ctx.measureText(costText).width + 20);
      drawPill(ctx, SHARE_CARD_WIDTH - PAD_X - 20 - costW, cardY + 12, costText, {
        bg: tokens.brandSoft,
        border: tokens.brandBorder,
        color: tokens.brandText,
        font: `700 12px ${FONT_MONO}`,
        height: 24,
      });
    } else {
      const exactText = `精确度 ${data.totals.exactRatioText}`;
      ctx.font = `600 11px ${FONT_UI}`;
      const ew = Math.ceil(ctx.measureText(exactText).width + 18);
      drawPill(ctx, SHARE_CARD_WIDTH - PAD_X - 20 - ew, cardY + 12, exactText, {
        bg: tokens.exactSoft,
        color: tokens.exact,
        height: 23,
      });
    }

    // Giant Total Tokens (full width below pill row so never clipped)
    const totalFit = measureFittedFont(
      ctx,
      data.totals.totalFormatted,
      INNER_W - 40,
      800,
      32,
      24,
      FONT_MONO,
    );
    ctx.font = totalFit.font;
    ctx.fillStyle = tokens.textPrimary;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillText(totalFit.text, PAD_X + 20, cardY + 37);

    // Stacked Split Bar
    const barX = PAD_X + 20;
    const barY = cardY + 80;
    const barW = INNER_W - 40;
    const barH = 9;
    fillRoundedRect(ctx, barX, barY, barW, barH, 4.5, tokens.trackBg);

    const segs = [
      { pct: data.totals.inputShare, color: tokens.input },
      { pct: data.totals.outputShare, color: tokens.output },
      { pct: data.totals.cacheShare, color: tokens.cache },
    ].filter((s) => s.pct > 0);
    let segX = barX;
    ctx.save();
    roundedRectPath(ctx, barX, barY, barW, barH, 4.5);
    ctx.clip();
    for (let i = 0; i < segs.length; i += 1) {
      const seg = segs[i];
      const remaining = barX + barW - segX;
      if (remaining <= 0) break;
      const sw = Math.min(remaining, Math.max(4, Math.round((seg.pct / 100) * barW)));
      ctx.fillStyle = seg.color;
      ctx.fillRect(segX, barY, sw, barH);
      segX += sw;
    }
    ctx.restore();

    // 4 Sub-metric Mini Tiles
    const tiles = [
      { label: '净输入', value: data.totals.inputFormatted, sub: `占 ${data.totals.inputShare.toFixed(1)}%`, dot: tokens.input },
      { label: '生成输出', value: data.totals.outputFormatted, sub: `推理 ${data.totals.reasoningShare.toFixed(1)}%`, dot: tokens.output },
      { label: '缓存读写', value: data.totals.cacheFormatted, sub: `命中 ${data.totals.cacheHitRateText}`, dot: tokens.cache },
      {
        label: data.totals.cacheSavingsDisplay ? '缓存节省' : '采样精确率',
        value: data.totals.cacheSavingsDisplay ?? data.totals.exactRatioText,
        sub: data.totals.recordCountText,
        dot: tokens.exact,
      },
    ];
    const tileGap = 10;
    const tileW = (barW - tileGap * 3) / 4;
    const tileY = cardY + 101;
    const tileH = 61;

    for (let i = 0; i < tiles.length; i += 1) {
      const t = tiles[i];
      const tx = barX + i * (tileW + tileGap);
      fillRoundedRect(ctx, tx, tileY, tileW, tileH, 10, tokens.cardAltBg, tokens.cardBorder);

      ctx.beginPath();
      ctx.arc(tx + 12, tileY + 15, 3, 0, Math.PI * 2);
      ctx.fillStyle = t.dot;
      ctx.fill();

      ctx.font = `500 10.5px ${FONT_UI}`;
      ctx.fillStyle = tokens.textMuted;
      ctx.textBaseline = 'middle';
      ctx.textAlign = 'left';
      ctx.fillText(t.label, tx + 20, tileY + 15);

      const valFit = measureFittedFont(ctx, t.value, tileW - 20, 700, 14.5, 11.5, FONT_MONO);
      ctx.font = valFit.font;
      ctx.fillStyle = tokens.textPrimary;
      ctx.fillText(valFit.text, tx + 10, tileY + 34);

      ctx.font = `500 10px ${FONT_UI}`;
      ctx.fillStyle = tokens.textMuted;
      ctx.fillText(truncateText(ctx, t.sub, tileW - 20), tx + 10, tileY + 50);
    }

    cursorY += layout.heroH;
  }

  // 4. Activity Insights & Fun Analogy
  if (data.sections.insights) {
    cursorY += SECTION_GAP;
    const cardY = cursorY;
    fillRoundedRect(ctx, PAD_X, cardY, INNER_W, layout.insightsH, 14, tokens.cardBg, tokens.cardBorder);

    const kpis = [
      { label: '活跃天数', value: `${data.activity.activeDays} 天` },
      { label: '最长连更', value: `${data.activity.longestStreak} 天` },
      { label: '活跃日均', value: data.activity.avgDailyCompact },
      {
        label: '单日峰值',
        value: data.activity.peakDayCompact ?? '—',
      },
    ];
    const kpiGap = 10;
    const innerPad = 16;
    const kpiW = (INNER_W - innerPad * 2 - kpiGap * 3) / 4;
    for (let i = 0; i < kpis.length; i += 1) {
      const kx = PAD_X + innerPad + i * (kpiW + kpiGap);
      const ky = cardY + 12;
      fillRoundedRect(ctx, kx, ky, kpiW, 50, 10, tokens.cardAltBg, tokens.cardBorder);

      ctx.font = `500 10.5px ${FONT_UI}`;
      ctx.fillStyle = tokens.textMuted;
      ctx.textBaseline = 'top';
      ctx.textAlign = 'left';
      ctx.fillText(kpis[i].label, kx + 12, ky + 9);

      const kpiFit = measureFittedFont(ctx, kpis[i].value, kpiW - 22, 700, 14.5, 11.5, FONT_MONO);
      ctx.font = kpiFit.font;
      ctx.fillStyle = tokens.textPrimary;
      ctx.fillText(kpiFit.text, kx + 12, ky + 26);
    }

    if (data.funComparison) {
      const funY = cardY + 70;
      fillRoundedRect(ctx, PAD_X + innerPad, funY, INNER_W - innerPad * 2, 32, 9, tokens.brandSoft, tokens.brandBorder);
      ctx.font = `600 11.5px ${FONT_UI}`;
      ctx.fillStyle = tokens.brandText;
      ctx.textBaseline = 'middle';
      ctx.textAlign = 'left';
      ctx.fillText(
        truncateText(ctx, `算力换算：${data.funComparison.summaryText}`, INNER_W - innerPad * 2 - 24),
        PAD_X + innerPad + 12,
        funY + 16,
      );
    }

    cursorY += layout.insightsH;
  }

  // 5. Trend Visual
  if (data.sections.trend) {
    cursorY += SECTION_GAP;
    if (data.trendMode === 'heatmap' && data.heatmapCalendar) {
      drawHeatmapCard(ctx, PAD_X, cursorY, INNER_W, layout.trendH, data, tokens);
    } else {
      drawCurveChart(ctx, PAD_X, cursorY, INNER_W, layout.trendH, data, tokens);
    }
    cursorY += layout.trendH;
  }

  // 6. Top Models
  if (data.sections.models) {
    cursorY += SECTION_GAP;
    drawRankedCard(
      ctx,
      PAD_X,
      cursorY,
      INNER_W,
      layout.modelsH,
      `主力模型 Top ${data.models.length}`,
      '按消耗总量排序',
      data.models,
      tokens,
    );
    cursorY += layout.modelsH;
  }

  // 7. Tools & Devices (full-width cards so tool names & record counts never truncate)
  if (data.sections.tools) {
    cursorY += SECTION_GAP;
    drawRankedCard(
      ctx,
      PAD_X,
      cursorY,
      INNER_W,
      layout.toolsH,
      '工具生态分布',
      `${data.tools.length} 款工具`,
      data.tools,
      tokens,
    );
    cursorY += layout.toolsH;
  }

  if (data.sections.devices) {
    cursorY += SECTION_GAP;
    drawDevicesCard(ctx, PAD_X, cursorY, INNER_W, layout.devicesH, data.devices, tokens);
    cursorY += layout.devicesH;
  }

  // 8. Top Projects
  if (data.sections.projects) {
    cursorY += SECTION_GAP;
    drawRankedCard(
      ctx,
      PAD_X,
      cursorY,
      INNER_W,
      layout.projectsH,
      `热门项目 Top ${data.projects.length}`,
      data.privacyMask ? '已按隐私规则脱敏' : '同名工作区已归并',
      data.projects,
      tokens,
    );
    cursorY += layout.projectsH;
  }

  // 9. Footer Watermark
  cursorY += 14;
  ctx.beginPath();
  ctx.moveTo(PAD_X, cursorY);
  ctx.lineTo(SHARE_CARD_WIDTH - PAD_X, cursorY);
  ctx.strokeStyle = tokens.cardBorder;
  ctx.lineWidth = 1;
  ctx.stroke();

  const footTextY = cursorY + 20;
  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  const leftFoot = data.authorNote
    ? `${data.authorNote} · Generated by TokenScope`
    : 'TokenScope · Local-first AI Token Analytics';
  ctx.fillText(truncateText(ctx, leftFoot, INNER_W - 180), PAD_X, footTextY);

  ctx.font = `500 10.5px ${FONT_MONO}`;
  ctx.textAlign = 'right';
  const rightFoot = data.privacyMask ? `脱敏保护 · ${data.generatedDateLabel}` : data.generatedDateLabel;
  ctx.fillText(rightFoot, SHARE_CARD_WIDTH - PAD_X, footTextY);

  ctx.restore();
  return { width: SHARE_CARD_WIDTH, height: layout.totalH };
}

export async function exportCanvasPng(
  canvas: HTMLCanvasElement,
): Promise<{ dataUrl: string; base64: string; blob: Blob }> {
  const dataUrl = canvas.toDataURL('image/png');
  const base64 = dataUrl.replace(/^data:image\/png;base64,/, '');

  const blob = await new Promise<Blob>((resolve, reject) => {
    if (typeof canvas.toBlob === 'function') {
      canvas.toBlob((out) => {
        if (out) resolve(out);
        else reject(new Error('无法生成 PNG Blob'));
      }, 'image/png');
      return;
    }
    try {
      const bin = atob(base64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
      resolve(new Blob([bytes], { type: 'image/png' }));
    } catch (err) {
      reject(err);
    }
  });

  return { dataUrl, base64, blob };
}
