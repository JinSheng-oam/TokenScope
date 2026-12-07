export function nextChartIndex(
  current: number | null,
  direction: 'prev' | 'next' | 'home' | 'end',
  length: number,
): number | null {
  if (length <= 0) return null;
  if (direction === 'home') return 0;
  if (direction === 'end') return length - 1;
  const safeCurrent = current === null ? 0 : Math.max(0, Math.min(current, length - 1));
  return Math.max(0, Math.min(length - 1, safeCurrent + (direction === 'next' ? 1 : -1)));
}

/** Keep the tooltip in the chart when possible, even for narrow cards. */
export function positionChartTooltip(
  anchorX: number, anchorY: number, width: number, height: number, tooltipWidth: number, tooltipHeight: number,
): { left: number; top: number } {
  const margin = 4;
  const gap = 10;
  const clamp = (value: number, max: number) => Math.max(margin, Math.min(value, Math.max(margin, max)));
  const below = anchorY + gap;
  const preferredTop = below + tooltipHeight <= height - margin ? below : anchorY - tooltipHeight - gap;
  return {
    left: clamp(anchorX - tooltipWidth / 2, width - tooltipWidth - margin),
    top: clamp(preferredTop, height - tooltipHeight - margin),
  };
}
