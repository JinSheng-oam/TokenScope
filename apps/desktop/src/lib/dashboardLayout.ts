import { writable } from 'svelte/store';

export type CardId =
  | 'metrics'
  | 'integrity'
  | 'trend'
  | 'tools'
  | 'models'
  | 'sessions'
  | 'sources'
  | 'projects'
  | 'quotas'
  | 'cost'
  | 'efficiency'
  | 'devices'
  | 'activity'
  | 'resets'
  | 'budget'
  | 'subscription_roi';

export const CARD_GRID_COLS = 24;
export const CARD_MIN_COLS = 6;
export const CARD_MIN_FRAC = 0.2;
export const ROW_EPS = 0.005;

export type CardWidth = '1/3' | '1/2' | '2/3' | 'full' | `${number}/24` | `${number}%`;

export interface DashboardCardConfig {
  id: CardId;
  visible: boolean;
  width: CardWidth;
  rows?: CardRows;
}

export interface CardMeta {
  id: CardId;
  title: string;
  description: string;
  defaultWidth: CardWidth;
  canResize: boolean;
  canSetRows?: boolean;
  minWidth?: CardWidth;
}

export const CARD_CATALOG: Record<CardId, CardMeta> = {
  metrics: {
    id: 'metrics',
    title: '核心用量指标',
    description: '总 Token、输入、输出、缓存及估算费用核心指标卡',
    defaultWidth: 'full',
    canResize: false,
  },
  integrity: {
    id: 'integrity',
    title: '数据校验横幅',
    description: '精确度（精确/聚合/估算）及时间戳有效性校验横幅',
    defaultWidth: 'full',
    canResize: false,
  },
  trend: {
    id: 'trend',
    title: 'Token 使用趋势',
    description: 'Token 每日消耗趋势分析，支持曲线图与热力图视图切换',
    defaultWidth: '2/3',
    canResize: true,
  },
  tools: {
    id: 'tools',
    title: '工具用量分布',
    description: 'Codex、Claude、Antigravity 等各开发工具消耗排行与占比',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  models: {
    id: 'models',
    title: '模型用量分布',
    description: '各 AI 模型（GPT-4、Claude 3.7、Gemini 等）用量排行、费用与占比',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  sessions: {
    id: 'sessions',
    title: '最近会话动态',
    description: '实时会话活动检测、任务生成状态与 Token 消耗速率',
    defaultWidth: '1/2',
    canResize: true,
    canSetRows: true,
  },
  sources: {
    id: 'sources',
    title: '采集源状态',
    description: '本机各采集工具检查点扫描状态与健康度监控',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  projects: {
    id: 'projects',
    title: '项目用量分布',
    description: '关联工作区项目 Token 消耗分布与排行榜',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  quotas: {
    id: 'quotas',
    title: '额度与限额监控',
    description: 'Codex 与 Antigravity 实时剩余额度、耗尽预警与重置倒计时',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  cost: {
    id: 'cost',
    title: '费用估算分析',
    description: '总预估费用、计价覆盖率及按模型消耗费用排行榜',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  efficiency: {
    id: 'efficiency',
    title: 'Token 构成与效率',
    description: '输入/输出/推理/缓存结构拆解、缓存命中率与单笔均耗',
    defaultWidth: '1/3',
    canResize: true,
  },
  devices: {
    id: 'devices',
    title: '多设备与同步',
    description: '本机与远端设备用量对比以及跨端同步引擎状态',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  activity: {
    id: 'activity',
    title: '日均与峰值统计',
    description: '活跃日均消耗、单日峰值、连续活跃天数与近 14 日走势',
    defaultWidth: '1/3',
    canResize: true,
  },
  resets: {
    id: 'resets',
    title: '额度重置倒计时',
    description: '按时间顺序列出今天与后续即将重置的额度池倒计时',
    defaultWidth: '1/3',
    canResize: true,
  },
  budget: {
    id: 'budget',
    title: '预算监控',
    description: '日/周/月预算消耗进度、预警水位与超额警示',
    defaultWidth: '1/3',
    canResize: true,
    canSetRows: true,
  },
  subscription_roi: {
    id: 'subscription_roi',
    title: '订阅月费 ROI',
    description: '对比订阅月费与等效 API 估算成本，评估回本倍率与净差额',
    defaultWidth: '1/3',
    canResize: true,
  },
};

export const DEFAULT_DASHBOARD_CARDS: DashboardCardConfig[] = [
  { id: 'metrics', visible: true, width: 'full' },
  { id: 'trend', visible: true, width: '2/3' },
  { id: 'models', visible: true, width: '1/3' },
  { id: 'sessions', visible: true, width: '2/3' },
  { id: 'sources', visible: true, width: '1/3' },
  { id: 'budget', visible: false, width: '1/3' },
  { id: 'integrity', visible: false, width: 'full' },
  { id: 'tools', visible: false, width: '1/3' },
  { id: 'projects', visible: false, width: '1/2' },
  { id: 'quotas', visible: false, width: '1/3' },
  { id: 'cost', visible: false, width: '1/3' },
  { id: 'efficiency', visible: false, width: '1/3' },
  { id: 'devices', visible: false, width: '1/3' },
  { id: 'activity', visible: false, width: '1/3' },
  { id: 'resets', visible: false, width: '1/3' },
  { id: 'subscription_roi', visible: false, width: '1/3' },
];

export const STORAGE_KEY = 'tokenscope.dashboardLayout.v3';
const GAP_STORAGE_KEY = 'tokenscope.dashboardCardGap';
const ROWS_STORAGE_KEY = 'tokenscope.dashboardCardRows';
export const CARD_GAP_OPTIONS = [
  { value: 8, label: '紧凑' },
  { value: 14, label: '默认' },
  { value: 22, label: '宽松' },
] as const;
export type CardGap = (typeof CARD_GAP_OPTIONS)[number]['value'];
export const DEFAULT_CARD_GAP: CardGap = 14;

export const CARD_ROWS_MIN = 1;
export const CARD_ROWS_MAX = 30;
export const CARD_ROWS_OPTIONS = [
  { value: 3, label: '3 行' },
  { value: 5, label: '5 行' },
  { value: 8, label: '8 行' },
  { value: 10, label: '10 行' },
] as const;
export type CardRows = number;
export const DEFAULT_CARD_ROWS: CardRows = 5;

export function clampCardRows(rows: number): CardRows {
  if (!Number.isFinite(rows)) return DEFAULT_CARD_ROWS;
  return Math.min(CARD_ROWS_MAX, Math.max(CARD_ROWS_MIN, Math.round(rows)));
}

export function loadDashboardCardGap(): CardGap {
  try {
    const stored = localStorage.getItem(GAP_STORAGE_KEY);
    return CARD_GAP_OPTIONS.find(({ value }) => String(value) === stored)?.value ?? DEFAULT_CARD_GAP;
  } catch {
    return DEFAULT_CARD_GAP;
  }
}

export function saveDashboardCardGap(gap: CardGap): void {
  try {
    localStorage.setItem(GAP_STORAGE_KEY, String(gap));
  } catch {
    // Keep the active setting when storage is unavailable.
  }
  dashboardLayoutPrefs.update((prev) => ({ ...prev, gap }));
}

export function loadDashboardCardRows(): CardRows {
  try {
    const stored = localStorage.getItem(ROWS_STORAGE_KEY);
    if (!stored) return DEFAULT_CARD_ROWS;
    const parsed = Number.parseInt(stored, 10);
    return isValidCardRows(parsed) ? parsed : DEFAULT_CARD_ROWS;
  } catch {
    return DEFAULT_CARD_ROWS;
  }
}

export function saveDashboardCardRows(rows: CardRows): void {
  const clamped = clampCardRows(rows);
  try {
    localStorage.setItem(ROWS_STORAGE_KEY, String(clamped));
  } catch {
    // Keep the active setting when storage is unavailable.
  }
  dashboardLayoutPrefs.update((prev) => ({ ...prev, defaultRows: clamped }));
}

const VALID_CARD_IDS = new Set<CardId>([
  'metrics',
  'integrity',
  'trend',
  'tools',
  'models',
  'sessions',
  'sources',
  'projects',
  'quotas',
  'cost',
  'efficiency',
  'devices',
  'activity',
  'resets',
  'budget',
  'subscription_roi',
]);

const VALID_WIDTHS = new Set<CardWidth>(['1/3', '1/2', '2/3', 'full']);

export function isValidCardId(id: unknown): id is CardId {
  return typeof id === 'string' && VALID_CARD_IDS.has(id as CardId);
}

export function isValidCardRows(rows: unknown): rows is CardRows {
  return (
    typeof rows === 'number' &&
    Number.isInteger(rows) &&
    rows >= CARD_ROWS_MIN &&
    rows <= CARD_ROWS_MAX
  );
}

const CUSTOM_WIDTH_PATTERN = /^(\d+)\/24$/;
const PERCENT_WIDTH_PATTERN = /^(\d+(?:\.\d)?)%$/;

export function isValidWidth(width: unknown): width is CardWidth {
  if (typeof width !== 'string') return false;
  if (VALID_WIDTHS.has(width as CardWidth)) return true;
  const colMatch = CUSTOM_WIDTH_PATTERN.exec(width);
  if (colMatch) {
    const cols = Number.parseInt(colMatch[1], 10);
    return cols >= CARD_MIN_COLS && cols <= CARD_GRID_COLS;
  }
  const pctMatch = PERCENT_WIDTH_PATTERN.exec(width);
  if (pctMatch) {
    const pct = Number.parseFloat(pctMatch[1]);
    return Number.isFinite(pct) && pct >= CARD_MIN_FRAC * 100 && pct <= 100;
  }
  return false;
}

export function cardWidthToFraction(width: CardWidth): number {
  switch (width) {
    case '1/3':
      return 1 / 3;
    case '1/2':
      return 0.5;
    case '2/3':
      return 2 / 3;
    case 'full':
      return 1;
    default: {
      const colMatch = CUSTOM_WIDTH_PATTERN.exec(width);
      if (colMatch) {
        const cols = Number.parseInt(colMatch[1], 10);
        if (Number.isFinite(cols)) {
          return Math.min(1, Math.max(CARD_MIN_FRAC, cols / CARD_GRID_COLS));
        }
      }
      const pctMatch = PERCENT_WIDTH_PATTERN.exec(width);
      if (pctMatch) {
        const pct = Number.parseFloat(pctMatch[1]);
        if (Number.isFinite(pct)) {
          return Math.min(1, Math.max(CARD_MIN_FRAC, pct / 100));
        }
      }
      return 1;
    }
  }
}

export function fractionToCardWidth(frac: number): CardWidth {
  if (!Number.isFinite(frac)) return 'full';
  const clamped = Math.min(1, Math.max(CARD_MIN_FRAC, frac));
  if (Math.abs(clamped - 1 / 3) < 0.0015) return '1/3';
  if (Math.abs(clamped - 0.5) < 0.0015) return '1/2';
  if (Math.abs(clamped - 2 / 3) < 0.0015) return '2/3';
  if (Math.abs(clamped - 1) < 0.0015) return 'full';
  const pct = Math.round(clamped * 1000) / 10;
  return `${pct}%`;
}

export function cardWidthToSpan(width: CardWidth): number {
  return Math.min(
    CARD_GRID_COLS,
    Math.max(CARD_MIN_COLS, Math.round(cardWidthToFraction(width) * CARD_GRID_COLS))
  );
}

export function spanToCardWidth(span: number): CardWidth {
  const clamped = Number.isFinite(span)
    ? Math.min(CARD_GRID_COLS, Math.max(CARD_MIN_COLS, Math.round(span)))
    : CARD_GRID_COLS;
  switch (clamped) {
    case 8:
      return '1/3';
    case 12:
      return '1/2';
    case 16:
      return '2/3';
    case CARD_GRID_COLS:
      return 'full';
    default:
      return `${clamped}/24`;
  }
}

export function formatCardWidthPercent(width: CardWidth): string {
  return `${Math.round(cardWidthToFraction(width) * 100)}%`;
}

export function packCardsIntoRows(cards: DashboardCardConfig[]): DashboardCardConfig[][] {
  const rows: DashboardCardConfig[][] = [];
  let current: DashboardCardConfig[] = [];
  let sum = 0;
  for (const card of cards) {
    const frac = cardWidthToFraction(card.width);
    if (current.length > 0 && sum + frac > 1 + ROW_EPS) {
      rows.push(current);
      current = [];
      sum = 0;
    }
    current.push(card);
    sum += frac;
  }
  if (current.length > 0) rows.push(current);
  return rows;
}

export function buildRowGridColumns(
  row: DashboardCardConfig[],
  overrides?: ReadonlyMap<CardId, number>
): string {
  const fracs = row.map((card) => overrides?.get(card.id) ?? cardWidthToFraction(card.width));
  const sum = fracs.reduce((acc, f) => acc + f, 0);
  const tracks = fracs.map((f) => `minmax(0, ${f.toFixed(4)}fr)`);
  if (sum < 1 - ROW_EPS) {
    tracks.push(`minmax(0, ${(1 - sum).toFixed(4)}fr)`);
  }
  return tracks.join(' ');
}

export const RESIZE_SNAP_TARGETS = [0.25, 1 / 3, 0.5, 2 / 3, 0.75, 1] as const;
export const RESIZE_SNAP_THRESHOLD = 0.015;

export interface ResizeSnapResult {
  leftFrac: number;
  snappedEdgeFrac: number | null;
}

export function collectRowSeamFracs(
  rows: DashboardCardConfig[][],
  excludeRow: DashboardCardConfig[]
): number[] {
  const excludeIds = new Set(excludeRow.map((card) => card.id));
  const edges: number[] = [];
  for (const row of rows) {
    if (row.length < 2 || row.some((card) => excludeIds.has(card.id))) continue;
    let acc = 0;
    for (let i = 0; i < row.length - 1; i++) {
      acc += cardWidthToFraction(row[i].width);
      if (acc > 0.05 && acc < 0.95) edges.push(acc);
    }
  }
  return edges;
}

export function snapResizeWidth(
  rawLeftFrac: number,
  leftStartEdgeFrac: number,
  minLeftFrac: number,
  maxLeftFrac: number,
  extraEdgeTargets: readonly number[] = [],
  threshold = RESIZE_SNAP_THRESHOLD
): ResizeSnapResult {
  const clampedLeft = Math.min(maxLeftFrac, Math.max(minLeftFrac, rawLeftFrac));
  const minEdge = leftStartEdgeFrac + minLeftFrac;
  const maxEdge = leftStartEdgeFrac + maxLeftFrac;
  const rawEdge = leftStartEdgeFrac + clampedLeft;

  let bestEdge: number | null = null;
  let bestDist = threshold;

  for (const widthTarget of RESIZE_SNAP_TARGETS) {
    const edgeTarget = leftStartEdgeFrac + widthTarget;
    if (edgeTarget < minEdge - 0.0001 || edgeTarget > maxEdge + 0.0001) continue;
    const dist = Math.abs(rawEdge - edgeTarget);
    if (dist <= bestDist) {
      bestDist = dist;
      bestEdge = Math.min(maxEdge, Math.max(minEdge, edgeTarget));
    }
  }

  for (const edgeTarget of extraEdgeTargets) {
    if (edgeTarget < minEdge - 0.0001 || edgeTarget > maxEdge + 0.0001) continue;
    const dist = Math.abs(rawEdge - edgeTarget);
    if (dist < bestDist) {
      bestDist = dist;
      bestEdge = Math.min(maxEdge, Math.max(minEdge, edgeTarget));
    }
  }

  if (bestEdge === null) {
    return { leftFrac: clampedLeft, snappedEdgeFrac: null };
  }
  return {
    leftFrac: bestEdge - leftStartEdgeFrac,
    snappedEdgeFrac: bestEdge,
  };
}

export function updateCardWidths(
  cards: DashboardCardConfig[],
  updates: Partial<Record<CardId, CardWidth>>
): DashboardCardConfig[] {
  return cards.map((card) => {
    const nextWidth = updates[card.id];
    const meta = CARD_CATALOG[card.id];
    if (!nextWidth || !meta?.canResize || !isValidWidth(nextWidth)) {
      return card;
    }
    return { ...card, width: nextWidth };
  });
}

export function widthPxToCardSpan(widthPx: number, gridWidthPx: number, gapPx: number): number {
  if (!Number.isFinite(widthPx) || !Number.isFinite(gridWidthPx) || gridWidthPx <= 0) {
    return CARD_GRID_COLS;
  }
  const safeGap = Number.isFinite(gapPx) && gapPx > 0 ? gapPx : 0;
  const colPitch = (gridWidthPx + safeGap) / CARD_GRID_COLS;
  if (colPitch <= 0) return CARD_GRID_COLS;
  const rawCols = Math.round((widthPx + safeGap) / colPitch);
  return Math.min(CARD_GRID_COLS, Math.max(CARD_MIN_COLS, rawCols));
}

export function cardWidthToGridClass(width: CardWidth): string {
  const frac = cardWidthToFraction(width);
  if (frac <= 0.39) return 'col-span-4';
  if (frac <= 0.59) return 'col-span-6';
  if (frac <= 0.8) return 'col-span-8';
  return 'col-span-12';
}

export function loadDashboardLayout(): DashboardCardConfig[] {
  if (typeof localStorage === 'undefined') {
    return DEFAULT_DASHBOARD_CARDS.map((c) => ({ ...c }));
  }

  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return DEFAULT_DASHBOARD_CARDS.map((c) => ({ ...c }));
    }

    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed) || parsed.length === 0) {
      return DEFAULT_DASHBOARD_CARDS.map((c) => ({ ...c }));
    }

    const seen = new Set<CardId>();
    const loadedCards: DashboardCardConfig[] = [];

    for (const item of parsed) {
      if (item && typeof item === 'object' && 'id' in item && isValidCardId((item as { id: unknown }).id)) {
        const id = (item as { id: CardId }).id;
        if (!seen.has(id)) {
          seen.add(id);
          const meta = CARD_CATALOG[id];
          const rawWidth = 'width' in item ? (item as { width: unknown }).width : undefined;
          const width = meta.canResize && isValidWidth(rawWidth) ? rawWidth : meta.defaultWidth;
          const rawRows = 'rows' in item ? (item as { rows: unknown }).rows : undefined;
          const rows = meta.canSetRows && isValidCardRows(rawRows) ? rawRows : undefined;
          loadedCards.push({
            id,
            visible: Boolean((item as { visible?: unknown }).visible),
            width,
            ...(rows !== undefined ? { rows } : {}),
          });
        }
      }
    }

    // Merge any missing cards from catalog so new cards are available
    for (const def of DEFAULT_DASHBOARD_CARDS) {
      if (!seen.has(def.id)) {
        loadedCards.push({ ...def });
      }
    }

    return loadedCards;
  } catch {
    return DEFAULT_DASHBOARD_CARDS.map((c) => ({ ...c }));
  }
}

export interface DashboardLayoutPrefs {
  cards: DashboardCardConfig[];
  gap: CardGap;
  defaultRows: CardRows;
}

function readDashboardLayoutPrefs(): DashboardLayoutPrefs {
  return {
    cards: loadDashboardLayout(),
    gap: loadDashboardCardGap(),
    defaultRows: loadDashboardCardRows(),
  };
}

export const dashboardLayoutPrefs = writable<DashboardLayoutPrefs>(readDashboardLayoutPrefs());

export function refreshDashboardLayoutPrefs(): DashboardLayoutPrefs {
  const next = readDashboardLayoutPrefs();
  dashboardLayoutPrefs.set(next);
  return next;
}

export function saveDashboardCardGapWithPrefs(gap: CardGap): void {
  saveDashboardCardGap(gap);
}

export function saveDashboardLayout(cards: DashboardCardConfig[]): void {
  if (typeof localStorage !== 'undefined') {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(cards));
    } catch {
      // Ignore storage quota or security errors
    }
  }
  dashboardLayoutPrefs.update((prev) => ({
    ...prev,
    cards: cards.map((c) => ({ ...c })),
  }));
}

export function resetDashboardLayout(): DashboardCardConfig[] {
  if (typeof localStorage !== 'undefined') {
    try {
      localStorage.removeItem(STORAGE_KEY);
      localStorage.removeItem(GAP_STORAGE_KEY);
      localStorage.removeItem(ROWS_STORAGE_KEY);
    } catch {
      // Ignore
    }
  }
  const reset = DEFAULT_DASHBOARD_CARDS.map((c) => ({ ...c }));
  dashboardLayoutPrefs.set({
    cards: reset.map((c) => ({ ...c })),
    gap: DEFAULT_CARD_GAP,
    defaultRows: DEFAULT_CARD_ROWS,
  });
  return reset;
}

export function reorderCards(
  cards: DashboardCardConfig[],
  fromIndex: number,
  toIndex: number
): DashboardCardConfig[] {
  if (
    fromIndex < 0 ||
    fromIndex >= cards.length ||
    toIndex < 0 ||
    toIndex >= cards.length ||
    fromIndex === toIndex
  ) {
    return cards;
  }

  const next = [...cards];
  const [removed] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, removed);
  return next;
}

export function updateCardWidth(
  cards: DashboardCardConfig[],
  id: CardId,
  width: CardWidth
): DashboardCardConfig[] {
  const meta = CARD_CATALOG[id];
  if (!meta || !meta.canResize || !isValidWidth(width)) {
    return cards;
  }

  return cards.map((c) => (c.id === id ? { ...c, width } : c));
}

export function updateCardRows(
  cards: DashboardCardConfig[],
  id: CardId,
  rows: CardRows
): DashboardCardConfig[] {
  const meta = CARD_CATALOG[id];
  if (!meta || !meta.canSetRows || !isValidCardRows(rows)) {
    return cards;
  }

  return cards.map((c) => (c.id === id ? { ...c, rows } : c));
}

export function setCardVisibility(
  cards: DashboardCardConfig[],
  id: CardId,
  visible: boolean
): DashboardCardConfig[] {
  return cards.map((c) => (c.id === id ? { ...c, visible } : c));
}
