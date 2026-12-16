<script lang="ts">
  export let label: string;
  export let variant: 'list' | 'table' | 'document' | 'workbench' | 'form' = 'list';
  export let rows = 4;

  const widths = ['72%', '58%', '81%', '64%', '76%', '54%', '68%', '60%'];
  $: rowCount = Math.max(1, Math.min(8, rows));
</script>

<div class="content-skeleton" class:workbench={variant === 'workbench'} role="status" aria-live="polite" aria-label={label}>
  {#if variant === 'workbench'}
    <div class="workbench-grid" aria-hidden="true">
      <div class="workbench-column">
        <span class="sk-bone heading"></span>
        <div class="document-surface">
          {#each widths.slice(0, 6) as width, index}
            <span class="sk-bone line" style:width={width} style:--delay={`${index * 65}ms`}></span>
          {/each}
        </div>
      </div>
      <div class="workbench-column">
        <span class="sk-bone heading"></span>
        {#each widths.slice(0, 4) as width, index}
          <div class="list-row">
            <span class="sk-bone line" style:width={width} style:--delay={`${index * 70}ms`}></span>
            <span class="sk-bone subline" style:--delay={`${index * 70 + 35}ms`}></span>
          </div>
        {/each}
      </div>
    </div>
  {:else if variant === 'document'}
    <div class="document" aria-hidden="true">
      <span class="sk-bone heading"></span>
      {#each widths as width, index}
        <span class="sk-bone line" class:paragraph-start={index === 3 || index === 6} style:width={width} style:--delay={`${index * 65}ms`}></span>
      {/each}
    </div>
  {:else if variant === 'form'}
    <div class="form" aria-hidden="true">
      {#each [0, 1, 2] as index}
        <div class="form-field">
          <span class="sk-bone heading" style:--delay={`${index * 75}ms`}></span>
          <span class="sk-bone field" style:--delay={`${index * 75 + 35}ms`}></span>
        </div>
      {/each}
    </div>
  {:else if variant === 'table'}
    <div class="table" aria-hidden="true">
      {#each Array(rowCount) as _, index}
        <div class="table-row">
          <span class="sk-bone line" style:width="65%" style:--delay={`${index * 70}ms`}></span>
          <span class="sk-bone line" style:width={widths[index]} style:--delay={`${index * 70 + 25}ms`}></span>
          <span class="sk-bone line" style:width="48%" style:--delay={`${index * 70 + 50}ms`}></span>
          <span class="sk-bone line" style:width="68%" style:--delay={`${index * 70 + 75}ms`}></span>
        </div>
      {/each}
    </div>
  {:else}
    <div class="list" aria-hidden="true">
      {#each Array(rowCount) as _, index}
        <div class="list-row">
          <span class="sk-bone line" style:width={widths[index]} style:--delay={`${index * 70}ms`}></span>
          <span class="sk-bone subline" style:--delay={`${index * 70 + 35}ms`}></span>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .content-skeleton { min-width: 0; width: 100%; }
  .content-skeleton.workbench { flex: 1 1 auto; }
  .content-skeleton :global(.sk-bone) { border-radius: 5px; }
  .workbench-grid { display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); gap: 20px; padding: 16px 18px; }
  .workbench-column, .document, .form-field { display: flex; flex-direction: column; min-width: 0; gap: 10px; }
  .document { padding: 20px; min-height: 220px; }
  .document-surface { display: flex; flex-direction: column; gap: 10px; min-height: 180px; padding: 16px; border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); }
  .heading { width: 112px; max-width: 60%; height: 13px; }
  .line { height: 11px; max-width: 100%; }
  .subline { width: 40%; height: 9px; opacity: 0.75; }
  .paragraph-start { margin-top: 12px; }
  .list-row { display: flex; flex-direction: column; gap: 8px; padding: 12px; border-bottom: 1px solid var(--border-subtle); }
  .list-row:last-child { border-bottom: 0; }
  .table-row { display: grid; grid-template-columns: 1fr 1.7fr .8fr 1fr; align-items: center; gap: 16px; min-height: 42px; padding: 0 12px; border-bottom: 1px solid var(--border-subtle); }
  .table-row:last-child { border-bottom: 0; }
  .form { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr)); gap: 14px; }
  .field { width: 100%; height: 34px; }
  @media (prefers-reduced-motion: no-preference) {
    .content-skeleton { animation: skeleton-breathe 1.6s ease-in-out infinite; }
  }
  @keyframes skeleton-breathe {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.48; }
  }
  @media (max-width: 980px) { .workbench-grid { grid-template-columns: 1fr; } }
</style>
