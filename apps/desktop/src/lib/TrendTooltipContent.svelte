<script lang="ts">
  import { displayCurrency } from './displayCurrency';
  import { trendTooltipFields, trendTooltipRows } from './trendTooltip';
  import type { DailyUsage } from './types';

  export let day: DailyUsage;
  export let weekday: string;
  export let isToday = false;

  $: rows = trendTooltipRows(day, $trendTooltipFields, $displayCurrency);
</script>

<div class="tooltip-head">
  <span>{day.date}{isToday ? '（今天）' : ''}</span>
  <span class="tooltip-weekday">{weekday}</span>
</div>
<div class="tooltip-breakdown">
  {#each rows as row (row.id)}
    <div class="tooltip-row" class:tooltip-total-row={row.id === 'total'}>
      <span class="tooltip-row-label">{row.label}</span>
      {#if row.id === 'total'}
        <strong class="tooltip-row-val">{row.value}</strong>
      {:else}
        <span class="tooltip-row-val">{row.value}</span>
      {/if}
    </div>
  {/each}
</div>
