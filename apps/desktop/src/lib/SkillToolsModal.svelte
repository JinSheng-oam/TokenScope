<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { confirmDialog } from './dialogStore';
  import { icons } from './icons';
  import { ALL_PROVIDERS } from './providerBadges';
  import {
    formatTokenEstimate,
    isProviderEnabled,
    type SkillLibraryItem,
    type TrashedSkillEntry,
  } from './skillLibraryTypes';
  import type { Provider } from './agentCustomizationEntries';

  let {
    items,
    installedProviders,
    onSelectSkill,
    onRefreshLibrary,
    onClose,
    onNotice,
  }: {
    items: SkillLibraryItem[];
    installedProviders: readonly Provider[];
    onSelectSkill: (key: string) => void;
    onRefreshLibrary: () => Promise<void>;
    onClose: () => void;
    onNotice: (message: string) => void;
  } = $props();

  let tab = $state<'health' | 'trash'>('health');
  let trash = $state<TrashedSkillEntry[]>([]);
  let loadingTrash = $state(false);
  let trashBusy = $state(false);
  let error = $state('');

  let providerBudgets = $derived(
    ALL_PROVIDERS.filter((p) => installedProviders.includes(p.id)).map((p) => {
      const enabled = items.filter((item) => isProviderEnabled(item, p.id));
      const resident = enabled.reduce(
        (sum, item) => sum + (item.token_estimate?.frontmatter_tokens ?? 0),
        0,
      );
      const total = enabled.reduce(
        (sum, item) => sum + (item.token_estimate?.total_tokens ?? 0),
        0,
      );
      return { provider: p, count: enabled.length, resident, total };
    }),
  );

  let maxResident = $derived(Math.max(100, ...providerBudgets.map((b) => b.resident)));

  let diagnosticItems = $derived(
    items.filter((item) => (item.diagnostics?.length ?? 0) > 0),
  );

  async function loadTrash() {
    loadingTrash = true;
    error = '';
    try {
      trash = await invoke<TrashedSkillEntry[]>('list_trashed_skills');
    } catch (e) {
      error = String(e);
    } finally {
      loadingTrash = false;
    }
  }

  async function restore(entry: TrashedSkillEntry) {
    if (trashBusy) return;
    trashBusy = true;
    error = '';
    try {
      await invoke('restore_trashed_skill', { slotPath: entry.slot_path });
      await Promise.all([loadTrash(), onRefreshLibrary()]);
      onNotice(`已恢复技能：${entry.skill_name}`);
    } catch (e) {
      error = String(e);
    } finally {
      trashBusy = false;
    }
  }

  async function purge(entry: TrashedSkillEntry) {
    if (trashBusy) return;
    const ok = await confirmDialog({
      title: `彻底删除「${entry.skill_name}」？`,
      message: entry.is_link
        ? '此项为符号链接/目录联接，仅移除链接本身，不会删除源目录。'
        : '此操作不可恢复，将永久删除该回收站副本。',
      confirmText: '彻底删除',
      tone: 'danger',
    });
    if (!ok) return;
    trashBusy = true;
    error = '';
    try {
      await invoke('purge_trashed_skill', { slotPath: entry.slot_path });
      await loadTrash();
      onNotice(`已清理：${entry.skill_name}`);
    } catch (e) {
      error = String(e);
    } finally {
      trashBusy = false;
    }
  }

  function formatTime(ms: number): string {
    if (!ms) return '';
    try {
      return new Date(ms).toLocaleString('zh-CN', {
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
      });
    } catch {
      return '';
    }
  }

  onMount(() => {
    void loadTrash();
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape' && !document.querySelector('dialog[open]')) {
      e.preventDefault();
      onClose();
    }
  }}
/>

<div class="tools-overlay">
  <div class="tools-panel" role="dialog" aria-modal="true" aria-label="技能健康与回收站">
    <div class="tools-head">
      <div class="tools-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'health'}
          class="tools-tab"
          class:active={tab === 'health'}
          onclick={() => { tab = 'health'; }}
        >
          健康与预算{#if diagnosticItems.length > 0}<span class="pill warn">{diagnosticItems.length}</span>{/if}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'trash'}
          class="tools-tab"
          class:active={tab === 'trash'}
          onclick={() => { tab = 'trash'; void loadTrash(); }}
        >
          回收站{#if trash.length > 0}<span class="pill">{trash.length}</span>{/if}
        </button>
      </div>
      <button type="button" class="close-btn" aria-label="关闭" onclick={onClose}>
        {@html icons.close}
      </button>
    </div>

    {#if error}
      <div class="tools-error" role="alert">{error}</div>
    {/if}

    <div class="tools-body">
      {#if tab === 'health'}
        <section class="tools-section">
          <h3>已启用技能上下文估算</h3>
          <div class="budget-list">
            {#each providerBudgets as row (row.provider.id)}
              <div class="budget-row">
                <div class="budget-label">
                  <span class="budget-dot" style:background={row.provider.color}></span>
                  <span>{row.provider.label}</span>
                  <span class="budget-meta">{row.count} 个</span>
                </div>
                <div class="budget-bar-wrap">
                  <div
                    class="budget-bar"
                    style:width={`${Math.min(100, (row.resident / maxResident) * 100)}%`}
                    style:background={row.provider.color}
                  ></div>
                </div>
                <div class="budget-vals">
                  <span>常驻 {formatTokenEstimate(row.resident)}</span>
                  <span class="muted">全量 {formatTokenEstimate(row.total)}</span>
                </div>
              </div>
            {/each}
          </div>
        </section>

        <section class="tools-section">
          <h3>诊断告警（{diagnosticItems.length}）</h3>
          {#if diagnosticItems.length === 0}
            <p class="empty-msg">未发现断链、缺失 frontmatter、超大文档或高危脚本特征。</p>
          {:else}
            <div class="diag-list">
              {#each diagnosticItems as item (item.key)}
                <div class="diag-card">
                  <div class="diag-head">
                    <button
                      type="button"
                      class="diag-name"
                      onclick={() => { onSelectSkill(item.key); onClose(); }}
                    >
                      {item.name}
                    </button>
                    <span class="muted">{formatTokenEstimate(item.token_estimate?.total_tokens)}</span>
                  </div>
                  <ul>
                    {#each item.diagnostics ?? [] as diag (`${diag.code}:${diag.message}`)}
                      <li class:is-error={diag.severity === 'error'}>{diag.message}</li>
                    {/each}
                  </ul>
                </div>
              {/each}
            </div>
          {/if}
        </section>
      {:else}
        <section class="tools-section">
          <div class="section-head">
            <h3>.tokenscope-trash（{trash.length}）</h3>
            <button type="button" class="btn-secondary btn-xs" disabled={loadingTrash} onclick={() => void loadTrash()}>
              刷新
            </button>
          </div>
          {#if loadingTrash}
            <p class="empty-msg">正在扫描回收站…</p>
          {:else if trash.length === 0}
            <p class="empty-msg">回收站为空。</p>
          {:else}
            <div class="trash-list">
              {#each trash as entry (entry.slot_path)}
                <div class="trash-row">
                  <div class="trash-info">
                    <div class="trash-title">
                      <strong>{entry.skill_name}</strong>
                      {#if entry.is_link}<span class="tag">链接</span>{/if}
                      {#if entry.exists_conflict}<span class="tag conflict">同名冲突</span>{/if}
                      {#if entry.trashed_at_ms}<span class="muted">{formatTime(entry.trashed_at_ms)}</span>{/if}
                    </div>
                    <span class="trash-path" title={entry.original_root_path}>{entry.original_root_path}</span>
                  </div>
                  <div class="trash-actions">
                    <button
                      type="button"
                      class="btn-secondary btn-xs"
                      disabled={trashBusy || entry.exists_conflict}
                      onclick={() => void restore(entry)}
                    >
                      恢复
                    </button>
                    <button
                      type="button"
                      class="btn-danger-ghost btn-xs"
                      disabled={trashBusy}
                      onclick={() => void purge(entry)}
                    >
                      彻底删除
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </section>
      {/if}
    </div>
  </div>
</div>

<style>
  .tools-overlay {
    position: fixed;
    inset: 0;
    z-index: 95;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(15, 17, 23, 0.48);
  }
  .tools-panel {
    display: flex;
    flex-direction: column;
    width: min(680px, 100%);
    max-height: min(82vh, 640px);
    background: var(--bg-card);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
  }
  .tools-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .tools-tabs {
    display: flex;
    gap: 6px;
  }
  .tools-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 500;
    cursor: pointer;
  }
  .tools-tab.active {
    background: var(--brand-subtle);
    color: var(--brand-text);
    border-color: var(--brand-border);
  }
  .pill {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.6875rem;
    line-height: 18px;
  }
  .pill.warn {
    background: var(--color-estimated-bg);
    color: var(--color-estimated);
  }
  .close-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }
  .close-btn:hover { background: var(--bg-card-hover); }
  .close-btn :global(svg) { width: 15px; height: 15px; }
  .tools-error {
    margin: 10px 16px 0;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--color-danger-border);
    background: var(--color-danger-bg);
    color: var(--color-danger);
    font-size: 0.75rem;
  }
  .tools-body {
    overflow-y: auto;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .tools-section h3 {
    margin: 0 0 10px;
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-primary);
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 10px;
  }
  .section-head h3 { margin: 0; }
  .budget-list, .diag-list, .trash-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .budget-row {
    display: grid;
    grid-template-columns: 150px 1fr 128px;
    align-items: center;
    gap: 10px;
    font-size: 0.75rem;
  }
  .budget-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .budget-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .budget-meta, .muted { color: var(--text-muted); font-size: 0.6875rem; }
  .budget-bar-wrap {
    height: 6px;
    border-radius: 999px;
    background: var(--bg-secondary);
    overflow: hidden;
  }
  .budget-bar { height: 100%; border-radius: 999px; }
  .budget-vals {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .diag-card, .trash-row {
    padding: 9px 11px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }
  .diag-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 4px;
  }
  .diag-name {
    padding: 0;
    border: 0;
    background: none;
    color: var(--brand-text);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }
  .diag-card ul {
    margin: 0;
    padding-left: 16px;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }
  .diag-card li.is-error { color: var(--color-danger); }
  .trash-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .trash-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .trash-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 0.8125rem;
  }
  .trash-path {
    font-size: 0.6875rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .trash-actions { display: flex; gap: 6px; flex-shrink: 0; }
  .tag {
    padding: 0 5px;
    border-radius: 4px;
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.625rem;
    line-height: 16px;
  }
  .tag.conflict {
    background: var(--color-danger-bg);
    color: var(--color-danger);
  }
  .empty-msg {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.75rem;
  }
  .btn-xs {
    height: 24px;
    padding: 0 8px;
    font-size: 0.6875rem;
  }
  @media (max-width: 560px) {
    .budget-row { grid-template-columns: 1fr; gap: 4px; }
    .budget-vals { justify-content: flex-start; }
    .trash-row { flex-direction: column; align-items: flex-start; }
  }
</style>
