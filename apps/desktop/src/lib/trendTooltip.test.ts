import { describe, expect, it } from 'vitest';
import { USD_DISPLAY } from './displayCurrency';
import { DEFAULT_TREND_TOOLTIP_FIELDS, normalizeTrendTooltipFields, trendTooltipRows } from './trendTooltip';
import type { DailyUsage } from './types';

const day: DailyUsage = {
  date: '2026-12-07', total_tokens: 160, input_tokens: 20, output_tokens: 20,
  cache_read_tokens: 100, cache_write_tokens: 10, unclassified_tokens: 10,
  record_count: 2, priced_records: 1, unpriced_records: 1, estimated_cost_microusd: 0,
};

describe('chart tooltip fields', () => {
  it('uses the requested defaults and sanitizes saved preferences', () => {
    expect(normalizeTrendTooltipFields(null)).toEqual(['total', 'cacheRate', 'cost']);
    expect(normalizeTrendTooltipFields(['output', 'bogus', 'output', 'total'])).toEqual(['total', 'output']);
    expect(normalizeTrendTooltipFields([])).toEqual(DEFAULT_TREND_TOOLTIP_FIELDS);
  });

  it('uses actual cache reads, marks partial data and preserves a zero price', () => {
    const rows = trendTooltipRows(day, DEFAULT_TREND_TOOLTIP_FIELDS, USD_DISPLAY);
    expect(rows.map((row) => row.value)).toEqual(['160', '76.9%（已分类）', '$0.00（部分计价）']);
    expect(trendTooltipRows({ ...day, unclassified_tokens: 0, unpriced_records: 0, estimated_cost_microusd: 1_000_000 }, ['cost'], { code: 'CNY', multiplier: 7.2, costDecimalPlaces: 2 })[0].value).toMatch(/[¥￥]7\.20/);
  });

  it('does not fabricate a cache rate or cost from an old snapshot or unclassified-only data', () => {
    const legacy = { date: day.date, total_tokens: 100, input_tokens: 0, output_tokens: 0 };
    expect(trendTooltipRows(legacy, ['cacheRate', 'cost', 'cacheRead'], USD_DISPLAY).map((row) => row.value)).toEqual(['—', '未知', '未知']);
    expect(trendTooltipRows({ ...day, input_tokens: 0, cache_read_tokens: 0, cache_write_tokens: 0, estimated_cost_microusd: null }, ['cacheRate', 'cost'], USD_DISPLAY).map((row) => row.value)).toEqual(['—', '暂无价格数据']);
  });
});
