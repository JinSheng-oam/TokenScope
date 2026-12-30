<script lang="ts">
  import { onMount } from 'svelte';
  import { icons } from './icons';

  let { x, y, name, actions, close }: {
    x: number;
    y: number;
    name: string;
    actions: { label: string; icon: string; run: () => void; danger?: boolean; disabled?: boolean }[];
    close: (restoreFocus?: boolean) => void;
  } = $props();
  let menu: HTMLDivElement;
  let left = $state(0);
  let top = $state(0);
  let positioned = $state(false);

  const buttons = () => [...menu.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
  onMount(() => {
    left = Math.max(8, Math.min(x, window.innerWidth - menu.offsetWidth - 8));
    top = Math.max(8, Math.min(y, window.innerHeight - menu.offsetHeight - 8));
    positioned = true;
    buttons()[0]?.focus();
    const handleScroll = () => close();
    window.addEventListener('scroll', handleScroll, true);
    return () => window.removeEventListener('scroll', handleScroll, true);
  });

  function navigate(event: KeyboardEvent) {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      close(true);
      return;
    }
    if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const entries = buttons();
    if (!entries.length) return;
    const current = entries.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? entries.length - 1
      : (current + (event.key === 'ArrowDown' ? 1 : -1) + entries.length) % entries.length;
    entries[next].focus();
  }
</script>

<svelte:window
  onpointerdown={(event) => { if (!menu.contains(event.target as Node)) close(); }}
  onblur={() => close()}
  onresize={() => close(true)}
/>

<div class="skill-menu" bind:this={menu} role="menu" tabindex="-1" aria-label={`${name} 管理菜单`}
  style:left={`${left}px`} style:top={`${top}px`} style:visibility={positioned ? 'visible' : 'hidden'} onkeydown={navigate}>
  {#each actions as action (action.label)}
    <button type="button" role="menuitem" tabindex="-1" class:danger={action.danger}
      disabled={action.disabled} onclick={() => { close(true); action.run(); }}>
      {@html icons[action.icon as keyof typeof icons] ?? ''}
      <span>{action.label}</span>
    </button>
  {/each}
</div>

<style>
  .skill-menu {
    position: fixed;
    z-index: 105;
    display: grid;
    min-width: min(174px, calc(100vw - 16px));
    max-height: calc(100dvh - 16px);
    overflow: auto;
    padding: 4px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background: var(--bg-card);
    box-shadow: var(--shadow-elevated);
  }
  button {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 34px;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    font: inherit;
    font-size: 0.8125rem;
    cursor: pointer;
  }
  button :global(svg) { width: 15px; height: 15px; flex: none; }
  button:not(:disabled):is(:hover, :focus-visible) { background: var(--bg-card-hover); }
  button:focus-visible { outline: 1px solid var(--brand-primary); outline-offset: -1px; }
  button:disabled { opacity: 0.55; cursor: default; }
  .danger { color: var(--color-danger); }
</style>
