import { describe, expect, it } from 'vitest';
import { nextChartIndex, positionChartTooltip } from './chartInteraction';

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
