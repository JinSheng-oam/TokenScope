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

/** Position heatmap tooltips alongside the hovered cell so they never obscure the cursor or target cell. */
export function positionHeatmapTooltip(
  anchorX: number,
  anchorY: number,
  width: number,
  height: number,
  tooltipWidth: number,
  tooltipHeight: number,
  cellHalfWidth = 8,
  cellHalfHeight = 8,
): { left: number; top: number } {
  const margin = 4;
  const gap = 14;
  if (width <= 0 || height <= 0) return { left: margin, top: margin };

  const safeHalfW = Math.max(4, cellHalfWidth);
  const safeHalfH = Math.max(4, cellHalfHeight);
  const clampX = (value: number) => Math.max(margin, Math.min(value, Math.max(margin, width - tooltipWidth - margin)));
  const clampY = (value: number) => Math.max(margin, Math.min(value, Math.max(margin, height - tooltipHeight - margin)));

  const rightLeft = anchorX + safeHalfW + gap;
  const leftLeft = anchorX - safeHalfW - gap - tooltipWidth;
  const rightFits = rightLeft + tooltipWidth <= width - margin;
  const leftFits = leftLeft >= margin;

  // Prefer horizontal side placement facing inward so the cell and cursor remain unobstructed.
  const preferLeft = anchorX > width / 2;
  if (preferLeft && leftFits) return { left: leftLeft, top: clampY(anchorY - tooltipHeight / 2) };
  if (!preferLeft && rightFits) return { left: rightLeft, top: clampY(anchorY - tooltipHeight / 2) };
  if (rightFits) return { left: rightLeft, top: clampY(anchorY - tooltipHeight / 2) };
  if (leftFits) return { left: leftLeft, top: clampY(anchorY - tooltipHeight / 2) };

  // Narrow stage fallback: place vertically clear of the cell (outside stage bounds only if middle row needs it).
  const belowTop = anchorY + safeHalfH + gap;
  const aboveTop = anchorY - safeHalfH - gap - tooltipHeight;
  const belowFits = belowTop + tooltipHeight <= height - margin;
  const aboveFits = aboveTop >= margin;

  if (anchorY < height / 2) {
    if (belowFits) return { left: clampX(anchorX - tooltipWidth / 2), top: belowTop };
    if (aboveFits) return { left: clampX(anchorX - tooltipWidth / 2), top: aboveTop };
    return { left: clampX(anchorX - tooltipWidth / 2), top: belowTop };
  }
  if (aboveFits) return { left: clampX(anchorX - tooltipWidth / 2), top: aboveTop };
  if (belowFits) return { left: clampX(anchorX - tooltipWidth / 2), top: belowTop };
  return { left: clampX(anchorX - tooltipWidth / 2), top: aboveTop };
}
