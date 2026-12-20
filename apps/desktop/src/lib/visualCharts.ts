export const DONUT_PALETTE = [
  '#5b7cfa',
  '#7c6af7',
  '#b06ce8',
  '#e87c9a',
  '#f29a72',
  '#34b399',
  '#4fa3d1',
  '#9aa4b2',
] as const;

export interface DonutSegment {
  color: string;
  dashArray: string;
  dashOffset: number;
}

/**
 * Generates smooth SVG cubic bezier path strings for a compact sparkline.
 * Returns both linePath and areaPath (closed to the bottom edge).
 */
export function buildSparklinePaths(
  values: number[],
  width = 84,
  height = 30,
  padY = 3,
): { linePath: string; areaPath: string } {
  const safeValues =
    values.length >= 2
      ? values.slice(-24).map((v) => (Number.isFinite(v) && v >= 0 ? v : 0))
      : [0, 0];
  const min = Math.min(...safeValues);
  const max = Math.max(...safeValues);
  const span = max - min || 1;
  const usableH = Math.max(4, height - padY * 2);
  const stepX = width / Math.max(1, safeValues.length - 1);

  const pts = safeValues.map((v, i) => ({
    x: i * stepX,
    y:
      max === min
        ? height - padY - usableH * 0.3
        : height - padY - ((v - min) / span) * usableH,
  }));

  let line = `M ${pts[0].x.toFixed(1)} ${pts[0].y.toFixed(1)}`;
  for (let i = 1; i < pts.length; i++) {
    const prev = pts[i - 1];
    const curr = pts[i];
    const cx = ((prev.x + curr.x) / 2).toFixed(1);
    line += ` C ${cx} ${prev.y.toFixed(1)}, ${cx} ${curr.y.toFixed(1)}, ${curr.x.toFixed(1)} ${curr.y.toFixed(1)}`;
  }

  const area = `${line} L ${width.toFixed(1)} ${height.toFixed(1)} L 0 ${height.toFixed(1)} Z`;
  return { linePath: line, areaPath: area };
}

/**
 * Builds proportional SVG stroke-dasharray / stroke-dashoffset segments for a donut ring.
 */
export function buildDonutSegments(
  values: number[],
  radius = 42,
): DonutSegment[] {
  const positive = values.map((v) => (Number.isFinite(v) && v > 0 ? v : 0));
  const total = positive.reduce((sum, v) => sum + v, 0);
  if (total <= 0) return [];

  const circumference = 2 * Math.PI * radius;
  const gap = positive.filter((v) => v > 0).length > 1 ? 1.8 : 0;
  let offset = 0;

  return positive.map((v, idx) => {
    const rawLen = (v / total) * circumference;
    const drawLen = Math.max(0, rawLen - gap);
    const segment: DonutSegment = {
      color: DONUT_PALETTE[idx % DONUT_PALETTE.length],
      dashArray: `${drawLen.toFixed(2)} ${circumference.toFixed(2)}`,
      dashOffset: -offset,
    };
    offset += rawLen;
    return segment;
  });
}

export function toolShortBadge(toolId: string): { label: string; color: string; bg: string } {
  const key = toolId.toLowerCase();
  if (key.includes('codex')) return { label: 'CX', color: '#2563eb', bg: 'rgba(37, 99, 235, 0.12)' };
  if (key.includes('claude')) return { label: 'CL', color: '#c2591a', bg: 'rgba(217, 119, 6, 0.13)' };
  if (key.includes('antigravity') || key.includes('gemini')) return { label: 'AG', color: '#4f46e5', bg: 'rgba(79, 70, 229, 0.12)' };
  if (key.includes('deepseek')) return { label: 'DS', color: '#0d9488', bg: 'rgba(13, 148, 136, 0.12)' };
  if (key.includes('pi')) return { label: 'PI', color: '#9333ea', bg: 'rgba(147, 51, 234, 0.12)' };
  const clean = toolId.replace(/[^a-zA-Z0-9]/g, '').slice(0, 2).toUpperCase() || 'AI';
  return { label: clean, color: '#64748b', bg: 'rgba(100, 116, 139, 0.12)' };
}

export function sourcePulsePath(status: string): string {
  if (status === 'complete') return 'M 0 12 L 10 12 L 14 5 L 18 16 L 22 9 L 26 12 L 38 12';
  if (status === 'partial') return 'M 0 12 L 12 12 L 16 7 L 20 14 L 24 12 L 38 12';
  return 'M 0 12 L 38 12';
}
