import { describe, expect, it } from 'vitest';
import { nextChartIndex, positionChartTooltip, positionHeatmapTooltip } from './chartInteraction';

describe('chart keyboard navigation', () => {
  it('moves within chart bounds and supports home and end', () => {
    expect(nextChartIndex(null, 'next', 4)).toBe(1);
    expect(nextChartIndex(0, 'prev', 4)).toBe(0);
    expect(nextChartIndex(2, 'next', 4)).toBe(3);
    expect(nextChartIndex(3, 'next', 4)).toBe(3);
    expect(nextChartIndex(1, 'home', 4)).toBe(0);
    expect(nextChartIndex(1, 'end', 4)).toBe(3);
  });

  it('returns no point for an empty chart', () => {
    expect(nextChartIndex(null, 'next', 0)).toBeNull();
  });
});

it('keeps tall and wide chart tooltips inside the available space when possible', () => {
  expect(positionChartTooltip(8, 10, 250, 180, 196, 100)).toEqual({ left: 4, top: 20 });
  expect(positionChartTooltip(248, 160, 250, 180, 196, 100)).toEqual({ left: 50, top: 50 });
  expect(positionChartTooltip(20, 20, 100, 80, 196, 160)).toEqual({ left: 4, top: 4 });
});

describe('positionHeatmapTooltip', () => {
  it('places tooltips to the left or right of the hovered cell without overlapping it', () => {
    // Rightmost column in a 650x180 stage (e.g. yesterday in a middle row): place to the left.
    const rightCell = positionHeatmapTooltip(580, 94, 650, 180, 196, 108, 7.5, 7.5);
    expect(rightCell.left + 196).toBeLessThanOrEqual(580 - 7.5);
    expect(rightCell.left).toBeGreaterThanOrEqual(4);
    expect(rightCell.top).toBeGreaterThanOrEqual(4);
    expect(rightCell.top + 108).toBeLessThanOrEqual(176);

    // Leftmost column: place to the right.
    const leftCell = positionHeatmapTooltip(40, 40, 650, 180, 196, 108, 7.5, 7.5);
    expect(leftCell.left).toBeGreaterThanOrEqual(40 + 7.5);
    expect(leftCell.left + 196).toBeLessThanOrEqual(646);
    expect(leftCell.top).toBe(4);
  });

  it('falls back to above or below on narrow stages without covering middle cells', () => {
    const narrowMiddleTop = positionHeatmapTooltip(180, 85, 340, 180, 196, 108, 7, 7);
    expect(narrowMiddleTop.top).toBeGreaterThanOrEqual(85 + 7);
    expect(narrowMiddleTop.left).toBeGreaterThanOrEqual(4);
    expect(narrowMiddleTop.left + 196).toBeLessThanOrEqual(336);

    const narrowMiddleBottom = positionHeatmapTooltip(180, 95, 340, 180, 196, 108, 7, 7);
    expect(narrowMiddleBottom.top + 108).toBeLessThanOrEqual(95 - 7);
    expect(narrowMiddleBottom.left).toBeGreaterThanOrEqual(4);
  });

  it('handles unmeasured zero-dimension stages safely', () => {
    expect(positionHeatmapTooltip(0, 0, 0, 0, 196, 100)).toEqual({ left: 4, top: 4 });
  });
});
