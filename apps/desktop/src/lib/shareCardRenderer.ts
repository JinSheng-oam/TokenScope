import { formatCompactTokens } from './dashboardView';
import { HEATMAP_COLOR_PRESETS } from './heatmapConfig';
import type { ShareCardData, ShareDeviceItem, ShareLayoutId, ShareRankedItem, ShareThemeId } from './shareAnalytics';

export const SHARE_CARD_WIDTH = 680;
export const SHARE_BENTO_WIDTH = 1080;
export const SHARE_COMPACT_WIDTH = 600;
export const SHARE_CARD_SCALE = 2;

export function resolveShareLayoutWidth(layout: ShareLayoutId): number {
  if (layout === 'bento') return SHARE_BENTO_WIDTH;
  if (layout === 'compact') return SHARE_COMPACT_WIDTH;
  return SHARE_CARD_WIDTH;
}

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

function measureHeatmapHeight(w: number, data: ShareCardData): number {
  if (!data.heatmapCalendar) return 182;
  const weeks = Math.max(1, data.heatmapCalendar.weeks.length);
  const availW = w - 36 - 24;
  const gap = weeks > 20 ? 3 : 4;
  const cell = Math.max(7, Math.min(18, Math.floor((availW - (weeks - 1) * gap) / weeks)));
  const gridH = cell * 7 + gap * 6;
  return 62 + gridH + 30;
}

function drawBackground(
  ctx: CanvasRenderingContext2D,
  cardW: number,
  cardH: number,
  tokens: ThemeTokens,
): void {
  ctx.fillStyle = tokens.bg;
  ctx.fillRect(0, 0, cardW, cardH);

  const glow1 = ctx.createRadialGradient(110, 40, 10, 110, 40, 380);
  glow1.addColorStop(0, tokens.glowA);
  glow1.addColorStop(1, 'transparent');
  ctx.fillStyle = glow1;
  ctx.fillRect(0, 0, cardW, cardH);

  const glow2 = ctx.createRadialGradient(cardW - 60, cardH * 0.55, 10, cardW - 60, cardH * 0.55, 360);
  glow2.addColorStop(0, tokens.glowB);
  glow2.addColorStop(1, 'transparent');
  ctx.fillStyle = glow2;
  ctx.fillRect(0, 0, cardW, cardH);

  ctx.fillStyle = tokens.dotGrid;
  for (let gx = 16; gx < cardW; gx += 18) {
    for (let gy = 16; gy < Math.min(220, cardH); gy += 18) {
      ctx.beginPath();
      ctx.arc(gx, gy, 1, 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

function drawHeaderZone(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  data: ShareCardData,
  tokens: ThemeTokens,
  compactMode = false,
): void {
  fillRoundedRect(ctx, x, y, 24, 24, 7, tokens.brand);
  ctx.strokeStyle = tokens.isDark ? '#0B0D14' : '#FFFFFF';
  ctx.lineWidth = 1.9;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  ctx.beginPath();
  ctx.moveTo(x + 7, y + 15);
  ctx.lineTo(x + 12, y + 7);
  ctx.lineTo(x + 17, y + 15);
  ctx.closePath();
  ctx.stroke();

  ctx.font = `700 13px ${FONT_UI}`;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  ctx.fillText('TokenScope', x + 32, y + 12);

  ctx.font = `600 11px ${FONT_UI}`;
  const rangePillText = data.rangeLabel;
  const devicePillText = truncateText(ctx, data.deviceScopeLabel, compactMode ? 130 : 200);
  const rangePillW = Math.ceil(ctx.measureText(rangePillText).width + 20);
  const devicePillW = Math.ceil(ctx.measureText(devicePillText).width + 20);
  drawPill(ctx, x + w - rangePillW, y, rangePillText, {
    bg: tokens.cardBg,
    border: tokens.cardBorder,
    color: tokens.textSecondary,
    height: 24,
  });
  drawPill(ctx, x + w - rangePillW - 8 - devicePillW, y, devicePillText, {
    bg: tokens.cardBg,
    border: tokens.cardBorder,
    color: tokens.textSecondary,
    height: 24,
  });

  const titleFit = measureFittedFont(
    ctx,
    data.title,
    w,
    800,
    compactMode ? 21 : 24,
    17,
    FONT_UI,
  );
  ctx.font = titleFit.font;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText(titleFit.text, x, y + 34);

  const badgeW = drawPill(ctx, x, y + (compactMode ? 64 : 69), data.personaTitle, {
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
    truncateText(ctx, data.personaTagline, w - badgeW - 12),
    x + badgeW + 10,
    y + (compactMode ? 75.5 : 80.5),
  );

  if (data.insightChips.length > 0 && !compactMode) {
    let chipX = x;
    const chipY = y + 103;
    for (const chip of data.insightChips) {
      ctx.font = `600 11px ${FONT_UI}`;
      const cw = Math.ceil(ctx.measureText(chip).width + 18);
      if (chipX + cw > x + w) break;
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
}

function drawHeroCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  data: ShareCardData,
  tokens: ThemeTokens,
): void {
  fillRoundedRect(ctx, x, y, w, h, 16, tokens.cardBg, tokens.cardBorder);

  const stripeGrad = ctx.createLinearGradient(x, y, x + w, y);
  stripeGrad.addColorStop(0, tokens.brand);
  stripeGrad.addColorStop(0.5, tokens.output);
  stripeGrad.addColorStop(1, tokens.exact);
  fillRoundedRect(ctx, x + 18, y, w - 36, 2.5, 1.5, stripeGrad);

  ctx.font = `600 11.5px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  ctx.fillText('总 Token 消耗量', x + 20, y + 16);

  if (data.totals.costDisplay) {
    const costText = `API 估算 ${data.totals.costDisplay}`;
    ctx.font = `700 12px ${FONT_MONO}`;
    const costW = Math.ceil(ctx.measureText(costText).width + 20);
    drawPill(ctx, x + w - 20 - costW, y + 12, costText, {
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
    drawPill(ctx, x + w - 20 - ew, y + 12, exactText, {
      bg: tokens.exactSoft,
      color: tokens.exact,
      height: 23,
    });
  }

  const totalFit = measureFittedFont(
    ctx,
    data.totals.totalFormatted,
    w - 40,
    800,
    32,
    22,
    FONT_MONO,
  );
  ctx.font = totalFit.font;
  ctx.fillStyle = tokens.textPrimary;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'top';
  ctx.fillText(totalFit.text, x + 20, y + 37);

  const barX = x + 20;
  const barY = y + 80;
  const barW = w - 40;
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
  const tileGap = 8;
  const tileW = (barW - tileGap * 3) / 4;
  const tileY = y + 101;
  const tileH = 61;

  for (let i = 0; i < tiles.length; i += 1) {
    const t = tiles[i];
    const tx = barX + i * (tileW + tileGap);
    fillRoundedRect(ctx, tx, tileY, tileW, tileH, 10, tokens.cardAltBg, tokens.cardBorder);

    ctx.beginPath();
    ctx.arc(tx + 11, tileY + 15, 2.8, 0, Math.PI * 2);
    ctx.fillStyle = t.dot;
    ctx.fill();

    ctx.font = `500 10.5px ${FONT_UI}`;
    ctx.fillStyle = tokens.textMuted;
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'left';
    ctx.fillText(truncateText(ctx, t.label, tileW - 22), tx + 18, tileY + 15);

    const valFit = measureFittedFont(ctx, t.value, tileW - 18, 700, 14.5, 11, FONT_MONO);
    ctx.font = valFit.font;
    ctx.fillStyle = tokens.textPrimary;
    ctx.fillText(valFit.text, tx + 9, tileY + 34);

    ctx.font = `500 10px ${FONT_UI}`;
    ctx.fillStyle = tokens.textMuted;
    ctx.fillText(truncateText(ctx, t.sub, tileW - 18), tx + 9, tileY + 50);
  }
}

function drawInsightsCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  data: ShareCardData,
  tokens: ThemeTokens,
  compactMode = false,
): void {
  fillRoundedRect(ctx, x, y, w, h, 14, tokens.cardBg, tokens.cardBorder);

  const kpis = [
    { label: '活跃天数', value: `${data.activity.activeDays} 天` },
    { label: '最长连更', value: `${data.activity.longestStreak} 天` },
    { label: '活跃日均', value: data.activity.avgDailyCompact },
    { label: '单日峰值', value: data.activity.peakDayCompact ?? '—' },
  ];
  const kpiGap = 8;
  const innerPad = 14;
  const kpiW = (w - innerPad * 2 - kpiGap * 3) / 4;
  const boxH = compactMode ? 44 : 50;
  for (let i = 0; i < kpis.length; i += 1) {
    const kx = x + innerPad + i * (kpiW + kpiGap);
    const ky = y + (compactMode ? 10 : 12);
    fillRoundedRect(ctx, kx, ky, kpiW, boxH, 10, tokens.cardAltBg, tokens.cardBorder);

    ctx.font = `500 10.5px ${FONT_UI}`;
    ctx.fillStyle = tokens.textMuted;
    ctx.textBaseline = 'top';
    ctx.textAlign = 'left';
    ctx.fillText(kpis[i].label, kx + 10, ky + (compactMode ? 7 : 9));

    const kpiFit = measureFittedFont(ctx, kpis[i].value, kpiW - 20, 700, 14, 11, FONT_MONO);
    ctx.font = kpiFit.font;
    ctx.fillStyle = tokens.textPrimary;
    ctx.fillText(kpiFit.text, kx + 10, ky + (compactMode ? 23 : 26));
  }

  if (data.funComparison && !compactMode) {
    const funY = y + 70;
    fillRoundedRect(ctx, x + innerPad, funY, w - innerPad * 2, 32, 9, tokens.brandSoft, tokens.brandBorder);
    ctx.font = `600 11.5px ${FONT_UI}`;
    ctx.fillStyle = tokens.brandText;
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'left';
    ctx.fillText(
      truncateText(ctx, `算力换算：${data.funComparison.summaryText}`, w - innerPad * 2 - 24),
      x + innerPad + 12,
      funY + 16,
    );
  }
}

function measureCompactSummaryHeight(data: ShareCardData): number {
  const topModels = data.sections.models ? data.models.slice(0, 3) : [];
  const topTools = data.sections.tools ? data.tools.slice(0, 3) : [];
  const hasTopColumns = topModels.length > 0 || topTools.length > 0;
  const maxRows = Math.max(topModels.length, topTools.length);
  const topBlockH = hasTopColumns ? 34 + maxRows * 30 : 0;

  const hasProjects = data.sections.projects && data.projects.length > 0;
  const hasDevices = data.sections.devices && data.devices.length > 0;
  const extraLines = (hasProjects ? 1 : 0) + (hasDevices ? 1 : 0);
  if (!hasTopColumns && extraLines === 0) return 0;

  const extraBlockH = extraLines > 0 ? (hasTopColumns ? 10 : 12) + extraLines * 24 + 8 : 10;
  return 12 + topBlockH + extraBlockH;
}

function drawCompactSummaryCard(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  data: ShareCardData,
  tokens: ThemeTokens,
): void {
  fillRoundedRect(ctx, x, y, w, h, 14, tokens.cardBg, tokens.cardBorder);

  const topModels = data.sections.models ? data.models.slice(0, 3) : [];
  const topTools = data.sections.tools ? data.tools.slice(0, 3) : [];
  const hasModels = topModels.length > 0;
  const hasTools = topTools.length > 0;
  const innerPad = 16;

  let nextY = y + 14;

  const drawMiniList = (
    lx: number,
    ly: number,
    lw: number,
    heading: string,
    items: ShareRankedItem[],
  ) => {
    ctx.save();
    ctx.font = `700 12px ${FONT_UI}`;
    ctx.fillStyle = tokens.textPrimary;
    ctx.textBaseline = 'top';
    ctx.textAlign = 'left';
    ctx.fillText(heading, lx, ly);

    const maxVal = Math.max(1, ...items.map((item) => item.totalTokens));
    let ry = ly + 24;
    for (const item of items) {
      ctx.beginPath();
      ctx.arc(lx + 4, ry + 7, 3, 0, Math.PI * 2);
      ctx.fillStyle = item.accentColor;
      ctx.fill();

      const statText = `${item.tokensDisplay} · ${item.sharePercent.toFixed(0)}%`;
      ctx.font = `600 10.5px ${FONT_MONO}`;
      const statW = ctx.measureText(statText).width;
      ctx.fillStyle = tokens.textSecondary;
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(statText, lx + lw, ry + 7);

      const labelFit = measureFittedFont(
        ctx,
        item.label,
        Math.max(48, lw - statW - 18),
        600,
        11.5,
        10,
        FONT_UI,
      );
      ctx.font = labelFit.font;
      ctx.fillStyle = tokens.textPrimary;
      ctx.textAlign = 'left';
      ctx.fillText(labelFit.text, lx + 12, ry + 7);

      fillRoundedRect(ctx, lx, ry + 18, lw, 4.5, 2.25, tokens.trackBg);
      const fillW = Math.max(5, Math.round((item.totalTokens / maxVal) * lw));
      fillRoundedRect(ctx, lx, ry + 18, fillW, 4.5, 2.25, item.accentColor);
      ry += 30;
    }
    ctx.restore();
  };

  if (hasModels && hasTools) {
    const colGap = 18;
    const colW = (w - innerPad * 2 - colGap) / 2;
    drawMiniList(x + innerPad, nextY, colW, '主力模型 Top 3', topModels);
    drawMiniList(x + innerPad + colW + colGap, nextY, colW, '工具生态 Top 3', topTools);
    nextY += 24 + Math.max(topModels.length, topTools.length) * 30;
  } else if (hasModels) {
    drawMiniList(x + innerPad, nextY, w - innerPad * 2, '主力模型 Top 3', topModels);
    nextY += 24 + topModels.length * 30;
  } else if (hasTools) {
    drawMiniList(x + innerPad, nextY, w - innerPad * 2, '工具生态 Top 3', topTools);
    nextY += 24 + topTools.length * 30;
  }

  const hasProjects = data.sections.projects && data.projects.length > 0;
  const hasDevices = data.sections.devices && data.devices.length > 0;
  if (hasProjects || hasDevices) {
    if (hasModels || hasTools) {
      nextY += 6;
      ctx.beginPath();
      ctx.moveTo(x + innerPad, nextY);
      ctx.lineTo(x + w - innerPad, nextY);
      ctx.strokeStyle = tokens.cardBorder;
      ctx.lineWidth = 1;
      ctx.stroke();
      nextY += 10;
    }

    ctx.save();
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'left';

    if (hasProjects) {
      const summary = data.projects
        .slice(0, 3)
        .map((p) => `${p.label} (${p.sharePercent.toFixed(0)}%)`)
        .join(' · ');
      ctx.font = `600 10.5px ${FONT_UI}`;
      ctx.fillStyle = tokens.textMuted;
      ctx.fillText('热门项目', x + innerPad, nextY + 9);
      const labelFit = measureFittedFont(
        ctx,
        summary,
        w - innerPad * 2 - 58,
        600,
        11,
        9.5,
        FONT_UI,
      );
      ctx.font = labelFit.font;
      ctx.fillStyle = tokens.textPrimary;
      ctx.fillText(labelFit.text, x + innerPad + 54, nextY + 9);
      nextY += 24;
    }

    if (hasDevices) {
      const summary = data.devices
        .slice(0, 3)
        .map((d) => `${d.label} (${d.sharePercent.toFixed(0)}%)`)
        .join(' · ');
      ctx.font = `600 10.5px ${FONT_UI}`;
      ctx.fillStyle = tokens.textMuted;
      ctx.fillText('节点算力', x + innerPad, nextY + 9);
      const labelFit = measureFittedFont(
        ctx,
        summary,
        w - innerPad * 2 - 58,
        600,
        11,
        9.5,
        FONT_UI,
      );
      ctx.font = labelFit.font;
      ctx.fillStyle = tokens.textPrimary;
      ctx.fillText(labelFit.text, x + innerPad + 54, nextY + 9);
    }
    ctx.restore();
  }
}

function drawFooterZone(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  data: ShareCardData,
  tokens: ThemeTokens,
): void {
  ctx.beginPath();
  ctx.moveTo(x, y);
  ctx.lineTo(x + w, y);
  ctx.strokeStyle = tokens.cardBorder;
  ctx.lineWidth = 1;
  ctx.stroke();

  const footTextY = y + 20;
  ctx.font = `500 11px ${FONT_UI}`;
  ctx.fillStyle = tokens.textMuted;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  const leftFoot = data.authorNote
    ? `${data.authorNote} · Generated by TokenScope`
    : 'TokenScope · Local-first AI Token Analytics';
  ctx.fillText(truncateText(ctx, leftFoot, w - 180), x, footTextY);

  ctx.font = `500 10.5px ${FONT_MONO}`;
  ctx.textAlign = 'right';
  const rightFoot = data.privacyMask ? `脱敏保护 · ${data.generatedDateLabel}` : data.generatedDateLabel;
  ctx.fillText(rightFoot, x + w, footTextY);
}

interface PlacedCard {
  x: number;
  y: number;
  w: number;
  h: number;
  draw: () => void;
}

export function renderShareCardToCanvas(
  canvas: HTMLCanvasElement,
  data: ShareCardData,
  theme: ShareThemeId,
  scale = SHARE_CARD_SCALE,
  layout: ShareLayoutId = 'poster',
): { width: number; height: number } {
  const tokens = resolveThemeTokens(theme, data);
  const cardW = resolveShareLayoutWidth(layout);
  const isCompact = layout === 'compact';
  const padX = isCompact ? 20 : PAD_X;
  const innerW = cardW - padX * 2;

  const modelsList = data.models;
  const toolsList = data.tools;
  const projectsList = data.projects;
  const devicesList = data.devices;

  const rankedCardH = (count: number) => 46 + count * 34;
  const headerH = isCompact ? 94 : data.insightChips.length > 0 ? 142 : 114;
  const heroH = data.sections.hero ? 178 : 0;
  const insightsH = data.sections.insights
    ? isCompact
      ? 64
      : data.funComparison
        ? 114
        : 74
    : 0;
  const footerH = 38;

  let totalH = 20 + headerH;
  const placements: PlacedCard[] = [];

  const createTrendCard = (tx: number, ty: number, tw: number): { h: number; draw: () => void } | null => {
    if (!data.sections.trend) return null;
    if (data.trendMode === 'heatmap' && data.heatmapCalendar) {
      const th = measureHeatmapHeight(tw, data);
      return {
        h: th,
        draw: () => drawHeatmapCard(ctx!, tx, ty, tw, th, data, tokens),
      };
    }
    const th = isCompact ? 132 : 182;
    return {
      h: th,
      draw: () => drawCurveChart(ctx!, tx, ty, tw, th, data, tokens),
    };
  };

  let ctx: CanvasRenderingContext2D | null = null;

  if (layout === 'bento') {
    const colGap = 14;
    const halfW = (innerW - colGap) / 2;

    const rightItems: { h: number; makeDraw: (cx: number, cy: number, cw: number, ch: number) => () => void }[] = [];
    if (data.sections.models && modelsList.length > 0) {
      rightItems.push({
        h: rankedCardH(modelsList.length),
        makeDraw: (cx, cy, cw, ch) => () =>
          drawRankedCard(ctx!, cx, cy, cw, ch, `主力模型 Top ${modelsList.length}`, '按消耗总量排序', modelsList, tokens),
      });
    }
    if (data.sections.tools && toolsList.length > 0) {
      rightItems.push({
        h: rankedCardH(toolsList.length),
        makeDraw: (cx, cy, cw, ch) => () =>
          drawRankedCard(ctx!, cx, cy, cw, ch, '工具生态分布', `${toolsList.length} 款工具`, toolsList, tokens),
      });
    }
    if (data.sections.projects && projectsList.length > 0) {
      rightItems.push({
        h: rankedCardH(projectsList.length),
        makeDraw: (cx, cy, cw, ch) => () =>
          drawRankedCard(
            ctx!,
            cx,
            cy,
            cw,
            ch,
            `热门项目 Top ${projectsList.length}`,
            data.privacyMask ? '已按隐私规则脱敏' : '同名工作区已归并',
            projectsList,
            tokens,
          ),
      });
    }
    if (data.sections.devices && devicesList.length > 0) {
      rightItems.push({
        h: rankedCardH(devicesList.length),
        makeDraw: (cx, cy, cw, ch) => () => drawDevicesCard(ctx!, cx, cy, cw, ch, devicesList, tokens),
      });
    }

    const hasLeft = data.sections.hero || data.sections.insights || data.sections.trend;
    const hasRight = rightItems.length > 0;

    const leftW = hasRight ? halfW : innerW;
    const rightX = hasLeft ? padX + halfW + colGap : padX;
    const rightW = hasLeft ? halfW : innerW;

    let leftY = 20 + headerH;
    let rightY = 20 + headerH;

    if (data.sections.hero) {
      leftY += SECTION_GAP;
      const yPos = leftY;
      placements.push({ x: padX, y: yPos, w: leftW, h: heroH, draw: () => drawHeroCard(ctx!, padX, yPos, leftW, heroH, data, tokens) });
      leftY += heroH;
    }
    if (data.sections.insights) {
      leftY += SECTION_GAP;
      const yPos = leftY;
      placements.push({ x: padX, y: yPos, w: leftW, h: insightsH, draw: () => drawInsightsCard(ctx!, padX, yPos, leftW, insightsH, data, tokens, false) });
      leftY += insightsH;
    }
    if (data.sections.trend) {
      leftY += SECTION_GAP;
      const yPos = leftY;
      const trend = createTrendCard(padX, yPos, leftW);
      if (trend) {
        placements.push({ x: padX, y: yPos, w: leftW, h: trend.h, draw: trend.draw });
        leftY += trend.h;
      }
    }

    // Balance ranked cards across Right & Left columns so bottom heights align cleanly without empty voids.
    for (let i = 0; i < rightItems.length; i += 1) {
      const item = rightItems[i];
      const useLeft = hasLeft && i > 0 && leftY + 24 < rightY;
      const cx = useLeft ? padX : rightX;
      const cw = useLeft ? leftW : rightW;
      if (useLeft) {
        leftY += SECTION_GAP;
        const yPos = leftY;
        placements.push({ x: cx, y: yPos, w: cw, h: item.h, draw: item.makeDraw(cx, yPos, cw, item.h) });
        leftY += item.h;
      } else {
        rightY += SECTION_GAP;
        const yPos = rightY;
        placements.push({ x: cx, y: yPos, w: cw, h: item.h, draw: item.makeDraw(cx, yPos, cw, item.h) });
        rightY += item.h;
      }
    }

    totalH = Math.max(leftY, rightY) + 14 + footerH + 16;
  } else if (isCompact) {
    let cursorY = 20 + headerH;

    if (data.sections.hero) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      placements.push({ x: padX, y: yPos, w: innerW, h: heroH, draw: () => drawHeroCard(ctx!, padX, yPos, innerW, heroH, data, tokens) });
      cursorY += heroH;
    }
    if (data.sections.insights) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      placements.push({ x: padX, y: yPos, w: innerW, h: insightsH, draw: () => drawInsightsCard(ctx!, padX, yPos, innerW, insightsH, data, tokens, true) });
      cursorY += insightsH;
    }
    if (data.sections.trend) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const trend = createTrendCard(padX, yPos, innerW);
      if (trend) {
        placements.push({ x: padX, y: yPos, w: innerW, h: trend.h, draw: trend.draw });
        cursorY += trend.h;
      }
    }

    const summaryH = measureCompactSummaryHeight(data);
    if (summaryH > 0) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      placements.push({
        x: padX,
        y: yPos,
        w: innerW,
        h: summaryH,
        draw: () => drawCompactSummaryCard(ctx!, padX, yPos, innerW, summaryH, data, tokens),
      });
      cursorY += summaryH;
    }

    totalH = cursorY + 12 + footerH + 16;
  } else {
    let cursorY = 20 + headerH;

    if (data.sections.hero) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      placements.push({ x: padX, y: yPos, w: innerW, h: heroH, draw: () => drawHeroCard(ctx!, padX, yPos, innerW, heroH, data, tokens) });
      cursorY += heroH;
    }
    if (data.sections.insights) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      placements.push({ x: padX, y: yPos, w: innerW, h: insightsH, draw: () => drawInsightsCard(ctx!, padX, yPos, innerW, insightsH, data, tokens, false) });
      cursorY += insightsH;
    }
    if (data.sections.trend) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const trend = createTrendCard(padX, yPos, innerW);
      if (trend) {
        placements.push({ x: padX, y: yPos, w: innerW, h: trend.h, draw: trend.draw });
        cursorY += trend.h;
      }
    }
    if (data.sections.models && modelsList.length > 0) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const h = rankedCardH(modelsList.length);
      placements.push({
        x: padX,
        y: yPos,
        w: innerW,
        h,
        draw: () =>
          drawRankedCard(ctx!, padX, yPos, innerW, h, `主力模型 Top ${modelsList.length}`, '按消耗总量排序', modelsList, tokens),
      });
      cursorY += h;
    }
    if (data.sections.tools && toolsList.length > 0) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const h = rankedCardH(toolsList.length);
      placements.push({
        x: padX,
        y: yPos,
        w: innerW,
        h,
        draw: () =>
          drawRankedCard(ctx!, padX, yPos, innerW, h, '工具生态分布', `${toolsList.length} 款工具`, toolsList, tokens),
      });
      cursorY += h;
    }
    if (data.sections.devices && devicesList.length > 0) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const h = rankedCardH(devicesList.length);
      placements.push({
        x: padX,
        y: yPos,
        w: innerW,
        h,
        draw: () => drawDevicesCard(ctx!, padX, yPos, innerW, h, devicesList, tokens),
      });
      cursorY += h;
    }
    if (data.sections.projects && projectsList.length > 0) {
      cursorY += SECTION_GAP;
      const yPos = cursorY;
      const h = rankedCardH(projectsList.length);
      placements.push({
        x: padX,
        y: yPos,
        w: innerW,
        h,
        draw: () =>
          drawRankedCard(
            ctx!,
            padX,
            yPos,
            innerW,
            h,
            `热门项目 Top ${projectsList.length}`,
            data.privacyMask ? '已按隐私规则脱敏' : '同名工作区已归并',
            projectsList,
            tokens,
          ),
      });
      cursorY += h;
    }

    totalH = cursorY + 14 + footerH + 16;
  }

  canvas.width = cardW * scale;
  canvas.height = totalH * scale;

  ctx = canvas.getContext('2d');
  if (!ctx) {
    return { width: cardW, height: totalH };
  }

  ctx.save();
  ctx.scale(scale, scale);

  drawBackground(ctx, cardW, totalH, tokens);
  drawHeaderZone(ctx, padX, 20, innerW, data, tokens, isCompact);
  for (const card of placements) {
    card.draw();
  }
  drawFooterZone(ctx, padX, totalH - footerH - 16, innerW, data, tokens);

  ctx.restore();
  return { width: cardW, height: totalH };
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
    const statText = `${item.tokensDisplay}${costPart} · ${item.sharePercent.toFixed(1)}%`;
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
