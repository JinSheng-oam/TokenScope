<script lang="ts">
  import { TREND_TOOLTIP_OPTIONS, setTrendTooltipField, trendTooltipFields } from './trendTooltip';

  let disclosure: HTMLDetailsElement;

  function closeOnOutside(event: MouseEvent) {
    if (disclosure?.open && !disclosure.contains(event.target as Node)) disclosure.open = false;
  }

  function closeOnEscape(event: KeyboardEvent) {
    if (event.key === 'Escape' && disclosure?.open) {
      disclosure.open = false;
      disclosure.querySelector('summary')?.focus();
    }
  }
</script>

<svelte:window onclick={closeOnOutside} onkeydown={closeOnEscape} />
<details class="tooltip-settings" bind:this={disclosure}>
  <summary title="选择图表悬浮时显示的数据">悬浮数据</summary>
  <div class="tooltip-settings-panel" role="group" aria-label="选择图表悬浮数据">
    {#each TREND_TOOLTIP_OPTIONS as option (option.id)}
      <label title={option.id === 'cacheRate' ? '缓存读取 ÷（未缓存输入 + 缓存读取 + 缓存写入）；未分类 Token 不参与计算' : option.id === 'cost' ? '按已有价格估算，未定价记录不会计入' : undefined}>
        <input
          type="checkbox"
          checked={$trendTooltipFields.includes(option.id)}
          disabled={$trendTooltipFields.length === 1 && $trendTooltipFields.includes(option.id)}
          onchange={(event) => setTrendTooltipField(option.id, event.currentTarget.checked)}
        />
        <span>{option.label}</span>
      </label>
    {/each}
  </div>
</details>

<style>
  .tooltip-settings { position: relative; }
  summary {
    display: flex;
    align-items: center;
    min-height: 27px;
    padding: 2px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.6875rem;
    white-space: nowrap;
    cursor: pointer;
    list-style: none;
  }
  summary::-webkit-details-marker { display: none; }
  summary:hover, details[open] summary { color: var(--brand-primary); }
  summary:focus-visible { outline: 2px solid var(--brand-primary); outline-offset: 2px; }
  .tooltip-settings-panel {
    position: absolute;
    z-index: 40;
    right: 0;
    top: calc(100% + 6px);
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 2px 10px;
    width: 238px;
    padding: 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    box-shadow: var(--shadow-elevated);
  }
  label { display: flex; align-items: center; gap: 6px; padding: 5px 3px; white-space: nowrap; font-size: 0.75rem; cursor: pointer; }
  input { accent-color: var(--brand-primary); }
</style>
