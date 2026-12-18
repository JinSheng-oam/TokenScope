import { get, writable } from 'svelte/store';
import type { DisplayCurrency } from './displayCurrency';
import { formatCost, formatNumber } from './format';
import type { DailyUsage } from './types';

export const TREND_TOOLTIP_OPTIONS = [
  { id: 'total', label: '总量' },
  { id: 'cacheRate', label: '缓存率' },
  { id: 'cost', label: '预计费用' },
  { id: 'input', label: '输入（未缓存）' },
  { id: 'output', label: '输出' },
  { id: 'cacheRead', label: '缓存读取' },
  { id: 'cacheWrite', label: '缓存写入' },
  { id: 'unclassified', label: '未分类' },
] as const;

export type TrendTooltipField = (typeof TREND_TOOLTIP_OPTIONS)[number]['id'];
export const DEFAULT_TREND_TOOLTIP_FIELDS: TrendTooltipField[] = ['total', 'cacheRate', 'cost'];
const STORAGE_KEY = 'tokenscope:trend-tooltip-fields:v1';

export function normalizeTrendTooltipFields(raw: unknown): TrendTooltipField[] {
  if (!Array.isArray(raw)) return [...DEFAULT_TREND_TOOLTIP_FIELDS];
  const fields = TREND_TOOLTIP_OPTIONS.filter((option) => raw.includes(option.id)).map((option) => option.id);
  return fields.length ? fields : [...DEFAULT_TREND_TOOLTIP_FIELDS];
}

function loadFields(): TrendTooltipField[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return normalizeTrendTooltipFields(raw ? JSON.parse(raw) : null);
  } catch {
    return [...DEFAULT_TREND_TOOLTIP_FIELDS];
  }
}

export const trendTooltipFields = writable<TrendTooltipField[]>(loadFields());

export function setTrendTooltipField(field: TrendTooltipField, enabled: boolean) {
  const current = get(trendTooltipFields);
  const next = normalizeTrendTooltipFields(enabled ? [...current, field] : current.filter((item) => item !== field));
  trendTooltipFields.set(next);
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(next)); } catch { /* Optional preference. */ }
}

export function replaceTrendTooltipFields(fields: readonly TrendTooltipField[]) {
  const next = normalizeTrendTooltipFields(fields);
  trendTooltipFields.set(next);
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(next)); } catch { /* Optional preference. */ }
}

type TooltipRow = { id: TrendTooltipField; label: string; value: string };

export function trendTooltipRows(day: DailyUsage, fields: readonly TrendTooltipField[], currency: DisplayCurrency): TooltipRow[] {
  // Heatmaps may contain thousands of cells; format only enabled fields.
  const value = (field: TrendTooltipField): string => {
    switch (field) {
      case 'total': return formatNumber(day.total_tokens);
      case 'input': return formatNumber(day.input_tokens);
      case 'output': return formatNumber(day.output_tokens);
      case 'cacheRead': return day.cache_read_tokens === undefined ? '未知' : formatNumber(day.cache_read_tokens);
      case 'cacheWrite': return day.cache_write_tokens === undefined ? '未知' : formatNumber(day.cache_write_tokens);
      case 'unclassified': return day.unclassified_tokens === undefined ? '未知' : formatNumber(day.unclassified_tokens);
      case 'cacheRate': {
        const read = day.cache_read_tokens;
        const write = day.cache_write_tokens;
        const unclassified = day.unclassified_tokens;
        if (read === undefined || write === undefined || unclassified === undefined) return '—';
        const denominator = day.input_tokens + read + write;
        return denominator === 0 ? '—' : `${(read / denominator * 100).toFixed(1)}%`;
      }
      case 'cost':
        if (day.priced_records === undefined || day.unpriced_records === undefined) return '未知';
        if (day.record_count === 0) return '—';
        if (day.estimated_cost_microusd == null) return '暂无价格数据';
        return formatCost(day.estimated_cost_microusd, currency);
    }
  };
  return TREND_TOOLTIP_OPTIONS.filter((option) => fields.includes(option.id))
    .map((option) => ({ ...option, value: value(option.id) }));
}

export function trendTooltipAriaLabel(day: DailyUsage, weekday: string, fields: readonly TrendTooltipField[], currency: DisplayCurrency): string {
  return `${day.date} ${weekday}，${trendTooltipRows(day, fields, currency).map((row) => `${row.label} ${row.value}`).join('，')}`;
}
