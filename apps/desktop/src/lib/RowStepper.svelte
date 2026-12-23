<script lang="ts">
  export let value: number;
  export let min = 1;
  export let max = 30;
  export let ariaLabel = '显示行数';
  export let unit = '行';
  export let onChange: (next: number) => void;

  let draft = String(value);
  let focused = false;

  $: if (!focused) {
    draft = String(value);
  }

  function clamp(next: number): number {
    return Math.min(max, Math.max(min, Math.round(next)));
  }

  function commitValue(raw: string | number) {
    const parsed = typeof raw === 'number' ? raw : Number.parseInt(raw.trim(), 10);
    if (!Number.isFinite(parsed)) {
      draft = String(value);
      return;
    }
    const clamped = clamp(parsed);
    draft = String(clamped);
    if (clamped !== value) {
      onChange(clamped);
    }
  }

  function step(delta: number) {
    const next = clamp(value + delta);
    draft = String(next);
    if (next !== value) {
      onChange(next);
    }
  }
</script>

<div class="row-stepper" role="group" aria-label={ariaLabel}>
  <button
    type="button"
    class="row-stepper-btn"
    aria-label={`减少${ariaLabel}`}
    disabled={value <= min}
    onclick={() => step(-1)}
  >−</button>
  <label class="row-stepper-field">
    <input
      type="number"
      class="row-stepper-input tabular"
      aria-label={`${ariaLabel}数值`}
      {min}
      {max}
      step="1"
      inputmode="numeric"
      bind:value={draft}
      onfocus={() => (focused = true)}
      onblur={() => {
        focused = false;
        commitValue(draft);
      }}
      onchange={() => commitValue(draft)}
      onkeydown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          commitValue(draft);
          e.currentTarget.blur();
        } else if (e.key === 'Escape') {
          draft = String(value);
          e.currentTarget.blur();
        }
      }}
    />
    {#if unit}
      <span class="row-stepper-unit" aria-hidden="true">{unit}</span>
    {/if}
  </label>
  <button
    type="button"
    class="row-stepper-btn"
    aria-label={`增加${ariaLabel}`}
    disabled={value >= max}
    onclick={() => step(1)}
  >+</button>
</div>

<style>
  .row-stepper {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 1px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-pill);
    background: var(--bg-card);
    gap: 1px;
    flex-shrink: 0;
  }

  .row-stepper-btn {
    width: 20px;
    height: 20px;
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.78125rem;
    font-weight: 600;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color var(--transition-fast), color var(--transition-fast);
  }

  .row-stepper-btn:hover:not(:disabled) {
    background: var(--bg-secondary);
    color: var(--text-primary);
  }

  .row-stepper-btn:disabled {
    opacity: 0.32;
    cursor: not-allowed;
  }

  .row-stepper-btn:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 0;
  }

  .row-stepper-field {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    padding: 0 3px;
    cursor: text;
  }

  .row-stepper-input {
    width: 26px;
    height: 20px;
    padding: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 0.6875rem;
    font-weight: 650;
    text-align: center;
    appearance: textfield;
    -moz-appearance: textfield;
  }

  .row-stepper-input::-webkit-inner-spin-button,
  .row-stepper-input::-webkit-outer-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .row-stepper-input:focus-visible {
    color: var(--brand-primary);
  }

  .row-stepper-unit {
    font-size: 0.65625rem;
    color: var(--text-muted);
    font-weight: 500;
    user-select: none;
  }
</style>
