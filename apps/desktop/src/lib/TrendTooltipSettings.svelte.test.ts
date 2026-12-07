// @vitest-environment happy-dom
import { afterEach, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import { get } from 'svelte/store';
import TrendTooltipSettings from './TrendTooltipSettings.svelte';
import TrendTooltipContent from './TrendTooltipContent.svelte';
import { DEFAULT_TREND_TOOLTIP_FIELDS, trendTooltipFields } from './trendTooltip';

afterEach(() => {
  trendTooltipFields.set([...DEFAULT_TREND_TOOLTIP_FIELDS]);
  localStorage.removeItem('tokenscope:trend-tooltip-fields:v1');
});

it('updates the shared tooltip and persists the selected fields', async () => {
  render(TrendTooltipSettings);
  render(TrendTooltipContent, { props: { day: {
    date: '2026-12-07', total_tokens: 10, input_tokens: 4, output_tokens: 6,
    cache_read_tokens: 0, cache_write_tokens: 0, unclassified_tokens: 0,
    record_count: 1, priced_records: 1, unpriced_records: 0, estimated_cost_microusd: 0,
  }, weekday: '周一' } });
  await fireEvent.click(screen.getByText('悬浮数据'));
  const options = screen.getByRole('group', { name: '选择图表悬浮数据' });
  const output = options.querySelector<HTMLInputElement>('input[type=checkbox]:not(:checked)')!;
  await fireEvent.click(output);
  expect(get(trendTooltipFields)).toContain('input');
  expect(localStorage.getItem('tokenscope:trend-tooltip-fields:v1')).toContain('input');
  expect(screen.getByText('输入（未缓存）', { selector: '.tooltip-row-label' })).toBeTruthy();
});
