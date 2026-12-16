<script context="module" lang="ts">
  export type SelectOption = {
    key: string;
    label: string;
    count?: number;
    subtext?: string;
  };

  let nextSelectId = 0;
</script>

<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { selectMenuPosition } from './selectMenuPosition';

  export let options: readonly SelectOption[] = [];
  export let value: string = '';
  export let placeholder: string = '请选择';
  export let ariaLabel: string = '选择框';
  export let disabled: boolean = false;
  export let align: 'left' | 'right' = 'left';
  export let onChange: ((val: string) => void) | undefined = undefined;

  let isOpen = false;
  let activeIndex = -1;
  let listenersAttached = false;
  let containerRef: HTMLDivElement | null = null;
  let triggerRef: HTMLButtonElement;
  let dropdownRef: HTMLDivElement;
  let optionsRef: HTMLDivElement;
  const listboxId = `select-listbox-${++nextSelectId}`;

  $: selectedOption = options.find((opt) => opt.key === value);
  $: if (isOpen && activeIndex >= options.length) {
    activeIndex = options.length > 0 ? options.length - 1 : -1;
  }

  function attachGlobalListeners() {
    if (listenersAttached) return;
    document.addEventListener('pointerdown', handleClickOutside);
    window.addEventListener('scroll', handleScroll, true);
    window.addEventListener('resize', positionDropdown);
    listenersAttached = true;
  }

  function detachGlobalListeners() {
    if (!listenersAttached) return;
    document.removeEventListener('pointerdown', handleClickOutside);
    window.removeEventListener('scroll', handleScroll, true);
    window.removeEventListener('resize', positionDropdown);
    listenersAttached = false;
  }

  function scrollActiveIntoView(index: number) {
    if (!optionsRef || index < 0) return;
    const optionEl = optionsRef.children[index];
    if (optionEl instanceof HTMLElement) {
      optionEl.scrollIntoView({ block: 'nearest' });
    }
  }

  function positionDropdown() {
    if (!isOpen || !dropdownRef || !optionsRef) return;
    const rect = triggerRef.getBoundingClientRect();
    const viewport = document.documentElement;
    dropdownRef.style.width = 'max-content';
    const contentWidth = Math.ceil(dropdownRef.getBoundingClientRect().width);
    const contentHeight = optionsRef.scrollHeight + 2;
    const availableHeight = Math.max(viewport.clientHeight - rect.bottom - 12, rect.top - 12);
    const scrollbarReserve = contentHeight > Math.min(242, availableHeight) ? 6 : 0;
    const desiredWidth = Math.min(contentWidth + scrollbarReserve, Math.max(rect.width, 280));
    const position = selectMenuPosition(rect, viewport.clientWidth, viewport.clientHeight, contentHeight, align, desiredWidth);
    dropdownRef.style.width = position.width + 'px';
    dropdownRef.style.left = position.left + 'px';
    dropdownRef.style.top = position.top + 'px';
    dropdownRef.style.maxHeight = position.maxHeight + 'px';
    optionsRef.style.maxHeight = Math.max(0, position.maxHeight - 2) + 'px';
    dropdownRef.style.transform = position.up ? 'translateY(-100%)' : '';
  }

  async function openMenu(initialIndex?: number) {
    if (disabled || isOpen) return;
    const selectedIndex = options.findIndex((opt) => opt.key === value);
    activeIndex =
      initialIndex !== undefined
        ? initialIndex
        : selectedIndex >= 0
          ? selectedIndex
          : options.length > 0
            ? 0
            : -1;
    isOpen = true;
    attachGlobalListeners();
    await tick();
    if (!isOpen || !dropdownRef) return;
    dropdownRef.showPopover?.();
    positionDropdown();
    scrollActiveIntoView(activeIndex);
  }

  async function toggleOpen() {
    if (disabled) return;
    if (isOpen) {
      close();
      return;
    }
    await openMenu();
  }

  function close(restoreFocus = false) {
    if (!isOpen) return;
    detachGlobalListeners();
    if (dropdownRef?.hidePopover && dropdownRef.matches(':popover-open')) dropdownRef.hidePopover();
    isOpen = false;
    activeIndex = -1;
    if (restoreFocus) triggerRef?.focus();
  }

  function handleSelect(optionKey: string) {
    if (disabled) return;
    value = optionKey;
    close(true);
    onChange?.(optionKey);
  }

  function moveActive(delta: number) {
    if (options.length === 0) return;
    if (activeIndex < 0) {
      activeIndex = delta >= 0 ? 0 : options.length - 1;
    } else {
      activeIndex = (activeIndex + delta + options.length) % options.length;
    }
    scrollActiveIntoView(activeIndex);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (disabled) return;
    if (!isOpen) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        void openMenu(event.key === 'ArrowUp' && options.length > 0 ? options.length - 1 : undefined);
      }
      return;
    }

    switch (event.key) {
      case 'Escape':
        event.preventDefault();
        close(true);
        break;
      case 'ArrowDown':
        event.preventDefault();
        moveActive(1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        moveActive(-1);
        break;
      case 'Home':
        if (options.length > 0) {
          event.preventDefault();
          activeIndex = 0;
          scrollActiveIntoView(activeIndex);
        }
        break;
      case 'End':
        if (options.length > 0) {
          event.preventDefault();
          activeIndex = options.length - 1;
          scrollActiveIntoView(activeIndex);
        }
        break;
      case 'Enter':
      case ' ':
        if (activeIndex >= 0 && activeIndex < options.length) {
          event.preventDefault();
          handleSelect(options[activeIndex].key);
        }
        break;
      case 'Tab':
        close();
        break;
    }
  }

  function handleClickOutside(event: PointerEvent) {
    if (containerRef && !containerRef.contains(event.target as Node)) close();
  }

  function handleScroll(event: Event) {
    const target = event.target;
    if (isOpen && (!(target instanceof Node) || !dropdownRef?.contains(target))) close();
  }

  onDestroy(() => {
    detachGlobalListeners();
  });
</script>

<div
  class="custom-select-container"
  bind:this={containerRef}
  class:is-open={isOpen}
  class:is-disabled={disabled}
  role="group"
  aria-label={ariaLabel}
>
  <button
    type="button"
    role="combobox"
    class="select-trigger"
    onclick={toggleOpen}
    onkeydown={handleKeydown}
    bind:this={triggerRef}
    {disabled}
    aria-label={ariaLabel}
    aria-haspopup="listbox"
    aria-expanded={isOpen}
    aria-controls={isOpen ? listboxId : undefined}
    aria-activedescendant={isOpen && activeIndex >= 0 && options[activeIndex] ? `${listboxId}-opt-${activeIndex}` : undefined}
  >
    <span class="trigger-label" class:is-placeholder={!selectedOption}>
      {selectedOption ? selectedOption.label : placeholder}
    </span>

    {#if selectedOption?.count !== undefined}
      <span class="trigger-count">· {selectedOption.count}</span>
    {/if}

    <span class="chevron-icon" class:rotated={isOpen} aria-hidden="true">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <polyline points="6 9 12 15 18 9" />
      </svg>
    </span>
  </button>

  {#if isOpen}
    <div id={listboxId} class="select-dropdown" bind:this={dropdownRef} popover="manual" role="listbox" tabindex="-1" aria-label={ariaLabel} onkeydown={handleKeydown}>
      <div class="options-scroll" bind:this={optionsRef}>
        {#each options as opt, index}
          {@const isSelected = opt.key === value}
          {@const isActive = index === activeIndex}
          <button
            id={`${listboxId}-opt-${index}`}
            type="button"
            class="select-option"
            class:selected={isSelected}
            class:is-active={isActive}
            role="option"
            tabindex="-1"
            aria-selected={isSelected}
            onmouseenter={() => { activeIndex = index; }}
            onclick={() => handleSelect(opt.key)}
          >
            <span class="option-label">{opt.label}</span>

            {#if opt.count !== undefined}
              <span class="option-count">· {opt.count}</span>
            {:else if opt.subtext}
              <span class="option-subtext">{opt.subtext}</span>
            {/if}

            {#if isSelected}
              <span class="check-icon" aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="20 6 9 17 4 12" />
                </svg>
              </span>
            {/if}
          </button>
        {/each}

        {#if options.length === 0}
          <div class="empty-option">暂无可用选项</div>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .custom-select-container {
    position: relative;
    width: 100%;
    min-width: 0;
    user-select: none;
    font-size: 0.75rem;
  }

  .select-trigger {
    width: 100%;
    height: 34px;
    padding: 0 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    background-color: var(--bg-input);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font: inherit;
    font-size: 0.75rem;
    cursor: pointer;
    outline: none;
    transition: border-color var(--transition-fast), background-color var(--transition-fast), box-shadow var(--transition-fast);
  }

  .select-trigger:hover:not(:disabled) {
    border-color: var(--border-strong);
    background-color: var(--bg-card);
  }

  .custom-select-container.is-open .select-trigger,
  .select-trigger:focus-visible {
    border-color: var(--brand-primary);
    background-color: var(--bg-card);
    box-shadow: 0 0 0 2px var(--brand-subtle);
  }

  .select-trigger:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .trigger-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
    text-align: left;
    flex: 1;
    min-width: 0;
    color: var(--text-primary);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .trigger-label.is-placeholder {
    color: var(--text-muted);
    font-weight: 400;
  }

  .trigger-count {
    color: var(--text-muted);
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .chevron-icon {
    width: 13px;
    height: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    transition: transform var(--transition-fast);
    flex-shrink: 0;
  }

  .chevron-icon svg {
    width: 100%;
    height: 100%;
  }

  .chevron-icon.rotated {
    transform: rotate(180deg);
    color: var(--brand-primary);
  }

  /* Dropdown Popover */
  .select-dropdown {
    position: fixed;
    inset: auto;
    margin: 0;
    padding: 0;
    box-sizing: border-box;
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    box-shadow: var(--shadow-lg, 0 10px 25px -5px rgba(0, 0, 0, 0.15), 0 8px 10px -6px rgba(0, 0, 0, 0.1));
    z-index: 999;
    overflow: hidden;
  }

  .options-scroll {
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .options-scroll::-webkit-scrollbar {
    width: 4px;
  }
  .options-scroll::-webkit-scrollbar-thumb {
    background-color: var(--border-strong);
    border-radius: 9999px;
  }

  .select-option {
    flex: 0 0 auto;
    width: 100%;
    padding: 5px 8px;
    display: flex;
    align-items: center;
    gap: 6px;
    background: transparent;
    border: none;
    border-radius: 4px;
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    line-height: 1.4;
    text-align: left;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--transition-fast), color var(--transition-fast);
  }

  .select-option:hover,
  .select-option.is-active {
    background-color: var(--bg-secondary);
    color: var(--text-primary);
  }

  .select-option.selected {
    background-color: var(--brand-subtle);
    color: var(--brand-strong);
    font-weight: 600;
  }

  .option-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .option-count,
  .option-subtext {
    font-size: 0.65625rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .select-option.selected .option-count {
    color: var(--brand-strong);
    opacity: 0.8;
  }

  .check-icon {
    width: 12px;
    height: 12px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--brand-primary);
    flex-shrink: 0;
  }

  .check-icon svg {
    width: 100%;
    height: 100%;
  }

  .empty-option {
    padding: 12px 8px;
    text-align: center;
    font-size: 0.6875rem;
    color: var(--text-muted);
  }
</style>
