<script lang="ts">
  import { icons } from './icons';

  let { message = '', error = '', duration = 4000, revision = 0, dismissible = false }: {
    message?: string;
    error?: string;
    duration?: number;
    revision?: number;
    dismissible?: boolean;
  } = $props();

  let visibleMessage = $state('');
  let visibleError = $state('');

  $effect(() => {
    void revision;
    visibleMessage = message;
    if (!message) return;
    const timer = setTimeout(() => { visibleMessage = ''; }, duration);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    visibleError = error;
  });

  function stack(node: HTMLDivElement) {
    // Native dialogs are in the top layer and need their own notification.
    const host = node.closest('dialog') ? null : document.getElementById('operation-toast-stack');
    if (!host) return;
    host.append(node);
    return { destroy: () => node.remove() };
  }
</script>

<div class="operation-toast" class:empty={!visibleMessage && !visibleError} use:stack>
  <div role="status" aria-atomic="true">
    {#if visibleMessage}
      <div class="toast-card">
        <span class="toast-icon" aria-hidden="true">{@html icons.check}</span>
        <p>{visibleMessage}</p>
        {#if dismissible}
          <button class="dismiss" type="button" aria-label="关闭通知" onclick={() => { visibleMessage = ''; }}>
            {@html icons.close}
          </button>
        {/if}
      </div>
    {/if}
  </div>
  {#if visibleError}
    <div class="toast-card failed">
      <p role="alert">{visibleError}</p>
      <button class="dismiss" type="button" aria-label="关闭错误提示" onclick={() => { visibleError = ''; }}>
        {@html icons.close}
      </button>
    </div>
  {/if}
</div>

<style>
  :global(#operation-toast-stack), .operation-toast {
    position: fixed;
    inset: auto 20px 20px auto;
    z-index: 100;
    display: grid;
    gap: 6px;
    max-width: min(390px, calc(100vw - 40px));
    pointer-events: none;
  }

  :global(#operation-toast-stack) > .operation-toast {
    position: relative;
    inset: auto;
  }

  :global(#operation-toast-stack) > .empty,
  .operation-toast > :empty {
    position: absolute;
  }

  .toast-card {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--color-exact-border);
    border-radius: var(--radius-md);
    background: var(--bg-card);
    box-shadow: var(--shadow-elevated);
    color: var(--text-primary);
    font-size: 0.8125rem;
  }

  .failed {
    border-color: var(--color-danger-border);
    color: var(--color-danger);
    pointer-events: auto;
  }

  p {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }

  .failed p {
    flex: 1;
    min-width: 0;
    max-height: min(35vh, 14rem);
    overflow-y: auto;
  }

  .toast-icon, .dismiss {
    display: inline-flex;
    flex: 0 0 18px;
    width: 18px;
    height: 18px;
  }

  .toast-icon { color: var(--color-exact); }
  .dismiss { pointer-events: auto; }

  button {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    cursor: pointer;
  }

</style>
