<script lang="ts">
  import {
    buildCurveHitBands,
    nextChartIndex,
    positionHeatmapTooltip,
    resolveCurveIndexFromX,
  } from "./chartInteraction";
  import { formatCompactTokens, type ChartPoint } from "./dashboardView";
  import { displayCurrency } from './displayCurrency';
  import TrendTooltipContent from './TrendTooltipContent.svelte';
  import { trendTooltipAriaLabel, trendTooltipFields } from './trendTooltip';
  import type { DashboardSnapshot } from "./types";

  export let inputShareRate: string;
  export let outputShareRate: string;
  export let cacheShareRate: string;
  export let hoveredCurveIndex: number | null;
  export let chartValues: DashboardSnapshot['daily'];
  export let chartMax: number;
  export let chartPoints: ChartPoint[];
  export let hoveredCurvePoint: ChartPoint | null;
  export let onSelectDate: ((date: string) => void) | undefined = undefined;

  // 趋势图按舞台实际像素尺寸绘制，避免 viewBox 等比缩放导致曲线压扁、文字过小。
  // dashboardView 输出的坐标基于 800×176 归一化空间（x: 64→772，y: 156→32）。
  const CHART_PAD = { left: 48, right: 16, top: 18, bottom: 22 };
  const CURVE_DOT_LIMIT = 12;
  let stageWidth = 0;
  let stageHeight = 0;
  let tooltipWidth = 196;
  let tooltipHeight = 100;

  function computeNiceAxisMax(rawMax: number): number {
    if (!Number.isFinite(rawMax) || rawMax <= 0) return 100;
    const exp = Math.floor(Math.log10(rawMax));
    const pow = 10 ** exp;
    const norm = rawMax / pow;
    let step = 10;
    if (norm <= 1) step = 1;
    else if (norm <= 1.2) step = 1.2;
    else if (norm <= 1.5) step = 1.5;
    else if (norm <= 2) step = 2;
    else if (norm <= 2.5) step = 2.5;
    else if (norm <= 3) step = 3;
    else if (norm <= 4) step = 4;
    else if (norm <= 5) step = 5;
    else if (norm <= 6) step = 6;
    else if (norm <= 8) step = 8;
    return Math.max(1, Math.round(step * pow));
  }

  function formatAxisLabel(value: number): string {
    return formatCompactTokens(value).replace(/\.0([KMB])$/, '$1');
  }

  function buildMonotoneCubicPath(
    pts: Array<{ px: number; py: number }>,
    topBound: number,
    bottomBound: number,
  ): string {
    const n = pts.length;
    if (n === 0) return '';
    if (n === 1) return `M ${pts[0].px.toFixed(1)} ${pts[0].py.toFixed(1)}`;
    if (n === 2) {
      return `M ${pts[0].px.toFixed(1)} ${pts[0].py.toFixed(1)} L ${pts[1].px.toFixed(1)} ${pts[1].py.toFixed(1)}`;
    }

    const dx: number[] = [];
    const dy: number[] = [];
    const m: number[] = [];
    for (let i = 0; i < n - 1; i++) {
      const spanX = Math.max(0.001, pts[i + 1].px - pts[i].px);
      const spanY = pts[i + 1].py - pts[i].py;
      dx.push(spanX);
      dy.push(spanY);
      m.push(spanY / spanX);
    }

    const t = new Array<number>(n).fill(0);
    t[0] = m[0];
    t[n - 1] = m[n - 2];
    for (let i = 1; i < n - 1; i++) {
      if (m[i - 1] * m[i] <= 0) t[i] = 0;
      else t[i] = (m[i - 1] + m[i]) / 2;
    }

    for (let i = 0; i < n - 1; i++) {
      if (m[i] === 0) {
        t[i] = 0;
        t[i + 1] = 0;
        continue;
      }
      const a = t[i] / m[i];
      const b = t[i + 1] / m[i];
      const s = a * a + b * b;
      if (s > 9) {
        const tau = 3 / Math.sqrt(s);
        t[i] = tau * a * m[i];
        t[i + 1] = tau * b * m[i];
      }
    }

    const clampY = (y: number) => Math.min(bottomBound, Math.max(topBound, y));
    let d = `M ${pts[0].px.toFixed(1)} ${pts[0].py.toFixed(1)}`;
    for (let i = 0; i < n - 1; i++) {
      const third = dx[i] / 3;
      const cp1x = pts[i].px + third;
      const cp1y = clampY(pts[i].py + t[i] * third);
      const cp2x = pts[i + 1].px - third;
      const cp2y = clampY(pts[i + 1].py - t[i + 1] * third);
      d += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${pts[i + 1].px.toFixed(1)} ${pts[i + 1].py.toFixed(1)}`;
    }
    return d;
  }

  function buildAxisTickIndices(count: number, width: number): number[] {
    if (count <= 0) return [];
    if (count === 1) return [0];
    const maxTicks = Math.max(2, Math.min(count <= 7 ? count : 6, Math.floor(width / 92)));
    if (count <= maxTicks) return Array.from({ length: count }, (_, i) => i);
    const indices: number[] = [];
    for (let i = 0; i < maxTicks; i++) {
      const idx = Math.round((i / (maxTicks - 1)) * (count - 1));
      if (indices[indices.length - 1] !== idx) indices.push(idx);
    }
    return indices;
  }

  $: plotLeft = CHART_PAD.left;
  $: plotRight = Math.max(plotLeft + 1, stageWidth - CHART_PAD.right);
  $: plotTop = CHART_PAD.top;
  $: plotBottom = Math.max(plotTop + 1, stageHeight - CHART_PAD.bottom);
  $: plotWidth = plotRight - plotLeft;
  $: plotHeight = plotBottom - plotTop;
  $: dataMax = Math.max(chartMax, ...chartPoints.map((point) => point.total_tokens ?? 0));
  $: axisMax = computeNiceAxisMax(dataMax);
  $: plotted = chartPoints.map((point) => {
    const ratio = axisMax > 0 ? Math.min(1, Math.max(0, (point.total_tokens ?? 0) / axisMax)) : 0;
    return {
      ...point,
      px: plotLeft + ((point.x - 64) / 708) * plotWidth,
      py: plotBottom - ratio * plotHeight,
    };
  });
  $: plottedPath = buildMonotoneCubicPath(plotted, plotTop, plotBottom);
  $: peakInfo = (() => {
    if (plotted.length <= 1) return null;
    let bestIdx = -1;
    let bestVal = 0;
    for (let i = 0; i < plotted.length; i++) {
      const val = plotted[i].total_tokens ?? 0;
      if (val > bestVal) {
        bestVal = val;
        bestIdx = i;
      }
    }
    if (bestIdx < 0 || bestVal <= 0) return null;
    const point = plotted[bestIdx];
    const align: 'start' | 'middle' | 'end' =
      point.px < plotLeft + 52 ? 'start' : point.px > plotRight - 52 ? 'end' : 'middle';
    const labelY = Math.max(10, point.py - 8);
    return { idx: bestIdx, point, label: formatCompactTokens(bestVal), align, labelY };
  })();
  $: showPeakLabel =
    Boolean(peakInfo) &&
    plotWidth >= 180 &&
    (hoveredCurveIndex === null || Math.abs(hoveredCurveIndex - (peakInfo?.idx ?? -99)) > Math.max(2, Math.round(plotted.length * 0.08)));
  $: xTickIndices = buildAxisTickIndices(plotted.length, plotWidth);
  $: hoveredPlotted = hoveredCurveIndex !== null ? plotted[hoveredCurveIndex] ?? null : null;
  $: tooltipPosition = hoveredPlotted
    ? positionHeatmapTooltip(hoveredPlotted.px, hoveredPlotted.py, stageWidth, stageHeight, tooltipWidth, tooltipHeight, 8, 8)
    : { left: 0, top: 0 };

  function isPointActionable(point: ChartPoint): boolean {
    return Boolean(onSelectDate) && (point.total_tokens > 0 || (point.record_count ?? 0) > 0);
  }

  function selectDatePoint(point: ChartPoint) {
    if (!onSelectDate || !isPointActionable(point)) return;
    hoveredCurveIndex = null;
    onSelectDate(point.date);
  }
  $: showCurveDots = plotted.length <= CURVE_DOT_LIMIT;
  $: hasInteractivePoints = Boolean(onSelectDate) && plotted.some(isPointActionable);
  $: hitBands = buildCurveHitBands(
    plotted.map((point) => point.px),
    plotLeft,
    plotRight,
  );
  $: gridFractions = [1, 0.5, 0];

  function gridY(fraction: number) {
    return plotBottom - fraction * plotHeight;
  }

  function handleTrendPointerMove(event: PointerEvent) {
    if (plotted.length === 0) return;
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const localX = event.clientX - bounds.left;
    if (localX < plotLeft - 8 || localX > plotRight + 8) {
      hoveredCurveIndex = null;
      return;
    }
    hoveredCurveIndex = resolveCurveIndexFromX(localX, plotLeft, plotWidth, plotted.length);
  }
</script>

{#if chartValues.length > 0}
  <div class="chart-wrap">
    <div
      class="chart-stage"
      class:is-interactive={hasInteractivePoints}
      role="region"
      aria-label="Token 趋势交互区；按方向键、Home 或 End 浏览每日数据"
      bind:clientWidth={stageWidth}
      bind:clientHeight={stageHeight}
      onmouseleave={() => (hoveredCurveIndex = null)}
      onpointermove={handleTrendPointerMove}
    >
      {#if stageWidth > 0 && stageHeight > 0}
        <svg
          class="trend-svg"
          viewBox={`0 0 ${stageWidth} ${stageHeight}`}
          width={stageWidth}
          height={stageHeight}
          role="img"
          aria-label="每日 Token 使用曲线"
        >
          <defs>
            <linearGradient id="trendGradient" x1="0" x2="0" y1="0" y2="1">
              <stop offset="0%" stop-color="var(--brand-primary)" stop-opacity="0.24" />
              <stop offset="65%" stop-color="var(--brand-primary)" stop-opacity="0.06" />
              <stop offset="100%" stop-color="var(--brand-primary)" stop-opacity="0" />
            </linearGradient>
          </defs>

          <!-- Y-Axis Labels & Horizontal Grid Lines -->
          {#each gridFractions as fraction}
            <line
              x1={plotLeft}
              x2={plotRight}
              y1={gridY(fraction)}
              y2={gridY(fraction)}
              stroke={fraction === 0 ? 'var(--border-subtle)' : 'var(--chart-grid)'}
              stroke-dasharray={fraction === 0 ? undefined : '3 5'}
            />
          {/each}
          <text x={plotLeft - 8} y={gridY(1)} class="chart-grid-label" text-anchor="end" dominant-baseline="middle">{formatAxisLabel(axisMax)}</text>
          <text x={plotLeft - 8} y={gridY(0.5)} class="chart-grid-label" text-anchor="end" dominant-baseline="middle">{formatAxisLabel(Math.round(axisMax / 2))}</text>
          <text x={plotLeft - 8} y={gridY(0)} class="chart-grid-label" text-anchor="end" dominant-baseline="middle">0</text>

          <!-- X-Axis Date Ticks -->
          {#each xTickIndices as tickIdx, pos (tickIdx)}
            {@const tickPoint = plotted[tickIdx]}
            {@const isFirst = pos === 0 && xTickIndices.length > 1}
            {@const isLast = pos === xTickIndices.length - 1 && xTickIndices.length > 1}
            <text
              x={tickPoint.px}
              y={plotBottom + 14}
              class="chart-grid-label chart-x-label"
              text-anchor={isFirst ? 'start' : isLast ? 'end' : 'middle'}
            >{tickPoint.date.slice(5)}</text>
          {/each}

          {#if hoveredPlotted}
            <line
              x1={hoveredPlotted.px}
              x2={hoveredPlotted.px}
              y1={plotTop}
              y2={plotBottom}
              stroke="var(--brand-primary)"
              stroke-opacity="0.6"
              stroke-width="1.25"
              stroke-dasharray="3 3"
            />
          {/if}

          {#if plotted.length > 1}
            <path
              d={`${plottedPath} L ${plotted[plotted.length - 1].px.toFixed(1)} ${plotBottom} L ${plotted[0].px.toFixed(1)} ${plotBottom} Z`}
              fill="url(#trendGradient)"
              pointer-events="none"
            />
            <path
              d={plottedPath}
              fill="none"
              stroke="var(--brand-primary)"
              stroke-width={showCurveDots ? 2.2 : 2}
              stroke-linecap="round"
              stroke-linejoin="round"
              pointer-events="none"
            />
            {#if showPeakLabel && peakInfo}
              <text
                x={peakInfo.point.px}
                y={peakInfo.labelY}
                class="chart-peak-label"
                text-anchor={peakInfo.align}
                pointer-events="none"
              >峰值 {peakInfo.label}</text>
            {/if}
            {#each plotted as point, idx}
              {@const band = hitBands[idx]}
              {@const isPeakDot = !showCurveDots && peakInfo?.idx === idx}
              {#if hoveredCurveIndex === idx}
                <circle cx={point.px} cy={point.py} r="9" fill="var(--brand-subtle)" pointer-events="none" />
              {/if}
              {#if showCurveDots || isPeakDot || hoveredCurveIndex === idx}
                <circle
                  cx={point.px}
                  cy={point.py}
                  r={hoveredCurveIndex === idx ? 4.5 : isPeakDot ? 3.5 : 3}
                  fill={hoveredCurveIndex === idx || isPeakDot ? 'var(--brand-primary)' : 'var(--bg-card)'}
                  stroke={isPeakDot && hoveredCurveIndex !== idx ? 'var(--bg-card)' : 'var(--brand-primary)'}
                  stroke-width={hoveredCurveIndex === idx ? 2 : 1.75}
                  pointer-events="none"
                />
              {/if}
              <rect
                class="chart-hit-rect"
                class:clickable={isPointActionable(point)}
                tabindex="0"
                role="button"
                aria-label={trendTooltipAriaLabel(point, point.weekdayLabel, $trendTooltipFields, $displayCurrency)}
                aria-pressed={hoveredCurveIndex === idx}
                x={band.x}
                y={plotTop}
                width={band.width}
                height={plotHeight}
                onfocus={() => (hoveredCurveIndex = idx)}
                onblur={() => (hoveredCurveIndex = null)}
                onclick={() => selectDatePoint(point)}
                onkeydown={(event) => {
                  if ((event.key === 'Enter' || event.key === ' ') && isPointActionable(point)) {
                    event.preventDefault();
                    selectDatePoint(point);
                    return;
                  }
                  if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
                    event.preventDefault();
                    hoveredCurveIndex = nextChartIndex(
                      idx,
                      event.key === 'ArrowLeft'
                        ? 'prev'
                        : event.key === 'ArrowRight'
                          ? 'next'
                          : event.key === 'Home' ? 'home' : 'end',
                      plotted.length,
                    );
                  }
                }}
              />
            {/each}
          {:else if plotted.length === 1}
            <!-- Single-Day Visual Pulse ("今天" / 1-Day Sample) -->
            <line
              x1={plotLeft}
              x2={plotRight}
              y1={plotted[0].py}
              y2={plotted[0].py}
              stroke="var(--brand-border)"
              stroke-dasharray="3 4"
            />
            <rect
              x={plotted[0].px - 32}
              y={plotted[0].py}
              width="64"
              height={Math.max(6, plotBottom - plotted[0].py)}
              rx="6"
              fill="url(#trendGradient)"
              stroke="var(--brand-border)"
            />
            <circle cx={plotted[0].px} cy={plotted[0].py} r="11" fill="var(--brand-subtle)" />
            <circle
              cx={plotted[0].px}
              cy={plotted[0].py}
              r="4.5"
              fill="var(--bg-card)"
              stroke="var(--brand-primary)"
              stroke-width="2.5"
            />
            <rect
              class="chart-hit-rect"
              class:clickable={isPointActionable(plotted[0])}
              tabindex="0"
              role="button"
              aria-label={trendTooltipAriaLabel(plotted[0], plotted[0].weekdayLabel, $trendTooltipFields, $displayCurrency)}
              aria-pressed={hoveredCurveIndex === 0}
              x={plotLeft}
              y={plotTop}
              width={plotWidth}
              height={plotHeight}
              onmouseenter={() => (hoveredCurveIndex = 0)}
              onfocus={() => (hoveredCurveIndex = 0)}
              onblur={() => (hoveredCurveIndex = null)}
              onclick={() => selectDatePoint(plotted[0])}
              onkeydown={(event) => {
                if ((event.key === 'Enter' || event.key === ' ') && isPointActionable(plotted[0])) {
                  event.preventDefault();
                  selectDatePoint(plotted[0]);
                }
              }}
            />
          {/if}
        </svg>
      {/if}

      {#if hoveredPlotted && hoveredCurvePoint}
        <div
          class="chart-hover-tooltip"
          style={`transform: translate3d(${tooltipPosition.left}px, ${tooltipPosition.top}px, 0);`}
          bind:clientWidth={tooltipWidth}
          bind:clientHeight={tooltipHeight}
        >
          <TrendTooltipContent day={hoveredCurvePoint} weekday={hoveredCurvePoint.weekdayLabel} />
        </div>
      {/if}
    </div>
    <div class="chart-axis-labels">
      <span class="chart-date-range">
        {chartValues.length > 1
          ? `${chartValues[0]?.date ?? ''} 至 ${chartValues[chartValues.length - 1]?.date ?? ''}`
          : (chartValues[0]?.date ?? '')}
      </span>
      <span class="chart-legend-inline">
        <span class="chart-legend-item"><span class="integrity-dot" style="background: var(--brand-primary);"></span>输入 {inputShareRate}%</span>
        <span class="chart-legend-item"><span class="integrity-dot aggregate"></span>输出 {outputShareRate}%</span>
        <span class="chart-legend-item"><span class="integrity-dot exact"></span>缓存 {cacheShareRate}%</span>
      </span>
    </div>
  </div>
{:else}
  <div class="empty-box">当前时间范围暂无可绘制的用量记录</div>
{/if}

<style>
  /* 舞台尺寸由布局决定，SVG 绝对定位并按实际像素绘制，避免尺寸反馈循环 */
  :where(.chart-stage) {
    position: relative;
    width: 100%;
    height: 180px;
    cursor: default;
  }

  .chart-stage.is-interactive {
    cursor: pointer;
  }

  .trend-svg {
    position: absolute;
    inset: 0;
    overflow: visible;
    display: block;
  }

  .chart-hit-rect {
    fill: transparent;
    cursor: inherit;
    outline: none;
  }

  .chart-hit-rect:focus-visible {
    fill: color-mix(in srgb, var(--brand-primary) 8%, transparent);
    stroke: var(--brand-primary);
    stroke-width: 1.5px;
  }

  .chart-grid-label {
    font-size: 0.65625rem;
    font-family: var(--font-mono);
    fill: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .chart-x-label {
    font-size: 0.625rem;
  }

  .chart-peak-label {
    font-size: 0.625rem;
    font-family: var(--font-mono);
    font-weight: 600;
    fill: var(--brand-primary);
    font-variant-numeric: tabular-nums;
  }

  .chart-date-range {
    font-size: 0.65625rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .chart-legend-inline {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    font-family: var(--font-ui);
    font-size: 0.6875rem;
    color: var(--text-secondary);
  }

  .chart-legend-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
</style>
