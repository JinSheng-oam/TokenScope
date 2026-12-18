// @vitest-environment happy-dom
import { afterAll, beforeAll, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import UsageCurve from './UsageCurve.svelte';
import { buildChartPoints } from './dashboardView';
import type { DailyUsage } from './types';

let resizeCallbacks: Array<{ target: Element; callback: ResizeObserverCallback }> = [];

beforeAll(() => {
  vi.stubGlobal('ResizeObserver', class {
    private callback: ResizeObserverCallback;
    constructor(callback: ResizeObserverCallback) {
      this.callback = callback;
    }
    observe(target: Element) {
      Object.defineProperty(target, 'clientWidth', { configurable: true, value: 600 });
      Object.defineProperty(target, 'clientHeight', { configurable: true, value: 180 });
      resizeCallbacks.push({ target, callback: this.callback });
      queueMicrotask(() => {
        this.callback([{ target, contentRect: { width: 600, height: 180 } } as unknown as ResizeObserverEntry], this as unknown as ResizeObserver);
      });
    }
    unobserve() {}
    disconnect() {}
  });
});

afterAll(() => {
  resizeCallbacks = [];
  vi.unstubAllGlobals();
});

it('drills down when clicking an active day point and ignores zero-usage points', async () => {
  const onSelectDate = vi.fn();
  const chartValues: DailyUsage[] = [
    {
      date: '2026-12-01',
      total_tokens: 0,
      input_tokens: 0,
      output_tokens: 0,
      cache_read_tokens: 0,
      cache_write_tokens: 0,
      unclassified_tokens: 0,
      record_count: 0,
    },
    {
      date: '2026-12-02',
      total_tokens: 1500,
      input_tokens: 1000,
      output_tokens: 500,
      cache_read_tokens: 0,
      cache_write_tokens: 0,
      unclassified_tokens: 0,
      record_count: 3,
    },
  ];
  const chartPoints = buildChartPoints(chartValues);
  const { container } = render(UsageCurve, {
    props: {
      inputShareRate: '66.7',
      outputShareRate: '33.3',
      cacheShareRate: '0.0',
      hoveredCurveIndex: null,
      chartValues,
      chartMax: 1500,
      chartPoints,
      hoveredCurvePoint: null,
      onSelectDate,
    },
  });

  await Promise.resolve();
  await tick();

  const hitRects = container.querySelectorAll('.chart-hit-rect');
  expect(hitRects).toHaveLength(2);

  await fireEvent.click(hitRects[0]);
  expect(onSelectDate).not.toHaveBeenCalled();

  await fireEvent.click(hitRects[1]);
  expect(onSelectDate).toHaveBeenCalledWith('2026-12-02');
});
