// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import UsageHeatmap from './UsageHeatmap.svelte';
import { buildHeatmapCalendar } from './heatmap';

it('allows keyboard navigation and exposes the configured daily details', async () => {
  const heatmapCalendar = buildHeatmapCalendar([
    { date: '2026-12-01', total_tokens: 10, input_tokens: 5, output_tokens: 5,
      cache_read_tokens: 0, cache_write_tokens: 0, unclassified_tokens: 0,
      record_count: 1, priced_records: 1, unpriced_records: 0, estimated_cost_microusd: 0 },
    { date: '2026-12-02', total_tokens: 20, input_tokens: 5, output_tokens: 5,
      cache_read_tokens: 10, cache_write_tokens: 0, unclassified_tokens: 0,
      record_count: 1, priced_records: 1, unpriced_records: 0, estimated_cost_microusd: 0 },
  ], '2026-12-02');
  const { container } = render(UsageHeatmap, { props: { heatmapCalendar, hoveredHeatmapCell: null } });
  const today = container.querySelector<HTMLElement>('[data-heatmap-date="2026-12-02"]')!;
  const previous = container.querySelector<HTMLElement>('[data-heatmap-date="2026-12-01"]')!;
  expect(container.querySelectorAll('.heatmap-cell[tabindex="0"]')).toHaveLength(1);
  expect(today.getAttribute('aria-label')).toContain('缓存率 66.7%');
  today.focus();
  await fireEvent.keyDown(today, { key: 'ArrowUp' });
  expect(document.activeElement).toBe(previous);
  expect(container.querySelector('.chart-hover-tooltip')?.textContent).toContain('2026-12-01');
  const grid = container.querySelector<HTMLElement>('.heatmap-grid')!;
  await fireEvent.mouseLeave(grid);
  expect(container.querySelector('.chart-hover-tooltip')).toBeNull();
});
