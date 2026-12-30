<script lang="ts">
  import { formatCompactTokens } from "./dashboardView";
  import { positionHeatmapTooltip } from './chartInteraction';
  import { displayCurrency } from './displayCurrency';
  import TrendTooltipContent from './TrendTooltipContent.svelte';
  import { trendTooltipAriaLabel, trendTooltipFields } from './trendTooltip';
  import type { HeatmapCalendar, HeatmapCell } from "./heatmap";
  import { heatmapConfig, resolveHeatmapPaletteStyle } from "./heatmapConfig";

  export let heatmapCalendar: HeatmapCalendar;
  export let hoveredHeatmapCell: HeatmapCell | null;
  export let onSelectDate: ((date: string) => void) | undefined = undefined;

  $: paletteStyle = resolveHeatmapPaletteStyle($heatmapConfig);
  $: [t2, t3, t4] = heatmapCalendar.thresholds;

  const heatmapWeekdayLabels = ['一', '', '三', '', '五', '', '日'];

  // 热力图格子尺寸跟随可用高度，保证 7 行完整落在面板内，并在格子较少时避免被拉得过大。
  let heatmapStageWidth = 0;
  let heatmapStageHeight = 0;
  let heatmapStage: HTMLDivElement;
  let focusedDate: string | null = null;
  let hoveredElement: HTMLElement | null = null;
  let tooltipAnchor = { x: 0, y: 0, halfWidth: 8, halfHeight: 8 };
  let tooltipWidth = 196;
  let tooltipHeight = 100;
  $: focusableCells = heatmapCalendar.weeks.flat().filter((cell) => !cell.isFuture);
  $: focusableDate = focusableCells.some((cell) => cell.date === focusedDate)
    ? focusedDate : focusableCells.at(-1)?.date;
  const HEATMAP_LABEL_COL = 25; // 星期标签列 22px + 3px 间距
  $: heatmapWeekCount = Math.max(1, heatmapCalendar.weeks.length);
  $: heatmapCellSize = Math.max(4, Math.min(15, (heatmapStageHeight - 46) / 7));
  $: heatmapMaxWidth = HEATMAP_LABEL_COL + heatmapWeekCount * (heatmapCellSize + 3);
  $: tooltipPosition = positionHeatmapTooltip(
    tooltipAnchor.x,
    tooltipAnchor.y,
    heatmapStageWidth,
    heatmapStageHeight,
    tooltipWidth,
    tooltipHeight,
    tooltipAnchor.halfWidth,
    tooltipAnchor.halfHeight,
  );

  function updateTooltipAnchor() {
    if (!hoveredElement || !heatmapStage) return;
    const cell = hoveredElement.getBoundingClientRect();
    const stage = heatmapStage.getBoundingClientRect();
    tooltipAnchor = {
      x: cell.left - stage.left + cell.width / 2,
      y: cell.top - stage.top + cell.height / 2,
      halfWidth: cell.width > 0 ? cell.width / 2 : 8,
      halfHeight: cell.height > 0 ? cell.height / 2 : 8,
    };
  }

  function isCellActionable(cell: HeatmapCell): boolean {
    return !cell.isFuture && (cell.total_tokens > 0 || (cell.record_count ?? 0) > 0);
  }

  function showCell(cell: HeatmapCell, element: HTMLElement) {
    if (cell.isFuture) return;
    hoveredElement = element;
    updateTooltipAnchor();
    hoveredHeatmapCell = cell;
  }

  function navigateCell(event: KeyboardEvent, cell: HeatmapCell) {
    if ((event.key === 'Enter' || event.key === ' ') && !cell.isFuture) {
      event.preventDefault();
      hoveredHeatmapCell = cell;
      if (onSelectDate && isCellActionable(cell)) {
        hoveredHeatmapCell = null;
        onSelectDate(cell.date);
      }
      return;
    }
    const delta = event.key === 'ArrowLeft' ? -7 : event.key === 'ArrowRight' ? 7
      : event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0;
    if (!delta && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    const index = cell.colIndex * 7 + cell.rowIndex;
    const target = event.key === 'Home' ? focusableCells[0]
      : event.key === 'End' ? focusableCells.at(-1)
      : heatmapCalendar.weeks[Math.floor((index + delta) / 7)]?.[(index + delta) % 7];
    if (target && !target.isFuture) {
      focusedDate = target.date;
      heatmapStage.querySelector<HTMLElement>(`[data-heatmap-date="${target.date}"]`)?.focus();
    }
  }

</script>

<!-- GitHub-Style Contribution Heatmap -->
<div class="chart-wrap" style={paletteStyle}>
  <div
    class="heatmap-stage"
    role="region"
    aria-label="每日 Token 热力图；按方向键、Home 或 End 浏览每日数据"
    bind:this={heatmapStage}
    bind:clientWidth={heatmapStageWidth}
    bind:clientHeight={heatmapStageHeight}
    onmouseleave={() => (hoveredHeatmapCell = null)}
  >
    <div class="heatmap-scroll" onscroll={updateTooltipAnchor}>
      <div class="heatmap-inner" style={`max-width: ${heatmapMaxWidth}px;`}>
        <div
          class="heatmap-months"
          style={`grid-template-columns: repeat(${heatmapCalendar.weeks.length}, minmax(0, 1fr));`}
        >
          {#each heatmapCalendar.weeks as _, colIdx}
            {@const header = heatmapCalendar.monthHeaders.find((m) => m.colIndex === colIdx)}
            <span
              class="heatmap-month-label"
              class:edge-end={header?.align === 'end'}
            >{header ? header.label : ''}</span>
          {/each}
        </div>

        <div
          class="heatmap-grid"
          role="group"
          aria-label="每日热力图格子"
          style={`grid-template-columns: 22px repeat(${heatmapCalendar.weeks.length}, minmax(4px, 1fr));`}
          onmouseleave={() => (hoveredHeatmapCell = null)}
        >
          {#each heatmapWeekdayLabels as weekdayLabel, rowIndex}
            <span class="heatmap-weekday" aria-hidden="true">{weekdayLabel}</span>
            {#each heatmapCalendar.weeks as weekCol}
              {@const cell = weekCol[rowIndex]}
              {#if cell}
                <div
                  class={`heatmap-cell level-${cell.level}`}
                  class:is-today={cell.isToday}
                  class:is-future={cell.isFuture}
                  class:is-actionable={Boolean(onSelectDate) && isCellActionable(cell)}
                  role="button"
                  aria-disabled={cell.isFuture}
                  tabindex={!cell.isFuture && cell.date === focusableDate ? 0 : -1}
                  data-heatmap-date={cell.date}
                  aria-label={trendTooltipAriaLabel(cell, cell.weekdayLabel, $trendTooltipFields, $displayCurrency)}
                  onmouseenter={(event) => showCell(cell, event.currentTarget)}
                  onfocus={(event) => {
                    if (!cell.isFuture) { focusedDate = cell.date; showCell(cell, event.currentTarget); }
                  }}
                  onblur={() => (hoveredHeatmapCell = null)}
                  onkeydown={(event) => navigateCell(event, cell)}
                  onclick={(event) => {
                    showCell(cell, event.currentTarget);
                    if (onSelectDate && isCellActionable(cell)) {
                      hoveredHeatmapCell = null;
                      onSelectDate(cell.date);
                    }
                  }}
                ></div>
              {/if}
            {/each}
          {/each}
        </div>
      </div>
    </div>

    {#if hoveredHeatmapCell}
      <div
        class="chart-hover-tooltip"
        style={`transform: translate3d(${tooltipPosition.left}px, ${tooltipPosition.top}px, 0);`}
        bind:clientWidth={tooltipWidth}
        bind:clientHeight={tooltipHeight}
      >
        <TrendTooltipContent day={hoveredHeatmapCell} weekday={hoveredHeatmapCell.weekdayLabel} isToday={hoveredHeatmapCell.isToday} />
      </div>
    {/if}
  </div>

  <div class="chart-axis-labels">
    <span>
      {#if heatmapCalendar.peakDate}
        单日峰值：{heatmapCalendar.peakDate} ({formatCompactTokens(heatmapCalendar.peakTokens)})
      {:else}
        当前范围暂无消耗峰值
      {/if}
    </span>
    <span class="heatmap-legend-scale" aria-label="热力图颜色强度图例">
      <span>少</span>
      <span class="heatmap-legend-swatch level-0" title="0 Token"></span>
      <span class="heatmap-legend-swatch level-1" title={`> 0 且 < ${formatCompactTokens(t2)} Token`}></span>
      <span class="heatmap-legend-swatch level-2" title={`≥ ${formatCompactTokens(t2)} Token`}></span>
      <span class="heatmap-legend-swatch level-3" title={`≥ ${formatCompactTokens(t3)} Token`}></span>
      <span class="heatmap-legend-swatch level-4" title={`≥ ${formatCompactTokens(t4)} Token`}></span>
      <span>多</span>
    </span>
  </div>
</div>

<style>
  /* GitHub-Style Contribution Heatmap */
  :where(.heatmap-stage) {
    position: relative;
    width: 100%;
    height: 180px;
  }

  .heatmap-scroll {
    position: absolute;
    inset: 2px 0 4px;
    display: flex;
    align-items: center;
    overflow-x: auto;
    overflow-y: hidden;
    padding: 2px 3px;
  }

  .heatmap-inner {
    width: 100%;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .heatmap-months {
    display: grid;
    padding-left: 28px;
    font-size: 0.6875rem;
    font-family: var(--font-mono);
    color: var(--text-muted);
    line-height: 1.2;
    min-height: 14px;
  }

  .heatmap-month-label {
    pointer-events: none;
    white-space: nowrap;
    overflow: visible;
  }

  .heatmap-month-label.edge-end {
    align-self: start;
    justify-self: start;
    transform: translateX(-50%);
  }

  .heatmap-grid {
    display: grid;
    width: 100%;
    gap: 3px;
    align-items: center;
  }

  .heatmap-weekday {
    padding-right: 2px;
    color: var(--text-muted);
    font-size: 0.6875rem;
    line-height: 1;
    text-align: right;
  }

  .heatmap-cell {
    width: 100%;
    aspect-ratio: 1 / 1;
    min-width: 0;
    min-height: 4px;
    border-radius: 2px;
    background-color: var(--heatmap-0);
    border: 1px solid rgba(128, 128, 128, 0.08);
    cursor: default;
    transition: transform 100ms ease, border-color 100ms ease;
  }

  .heatmap-cell.is-actionable {
    cursor: pointer;
  }

  .heatmap-cell.level-0 { background-color: var(--heatmap-0); }
  .heatmap-cell.level-1 { background-color: var(--heatmap-1); }
  .heatmap-cell.level-2 { background-color: var(--heatmap-2); }
  .heatmap-cell.level-3 { background-color: var(--heatmap-3); }
  .heatmap-cell.level-4 { background-color: var(--heatmap-4); }

  .heatmap-cell.is-future {
    opacity: 0.25;
    pointer-events: none;
  }

  .heatmap-cell.is-today {
    outline: 1.5px solid var(--brand-primary);
    outline-offset: 1px;
  }

  .heatmap-cell:hover {
    transform: scale(1.12);
    border-color: var(--text-primary);
    z-index: 2;
  }

  .heatmap-cell:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 2px;
    z-index: 3;
  }

  .heatmap-legend-scale {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-ui);
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .heatmap-legend-swatch {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    border: 1px solid rgba(128, 128, 128, 0.12);
  }

  .heatmap-legend-swatch.level-0 { background-color: var(--heatmap-0); }
  .heatmap-legend-swatch.level-1 { background-color: var(--heatmap-1); }
  .heatmap-legend-swatch.level-2 { background-color: var(--heatmap-2); }
  .heatmap-legend-swatch.level-3 { background-color: var(--heatmap-3); }
  .heatmap-legend-swatch.level-4 { background-color: var(--heatmap-4); }
</style>
