<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import ContentSkeleton from './ContentSkeleton.svelte';
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { confirmDialog } from './dialogStore';

  let {
    source = null,
    unsaved = $bindable(false),
    configured = $bindable(false),
    standalone = false,
    onClose = undefined,
  }: {
    source?: string | null;
    unsaved?: boolean;
    configured?: boolean;
    standalone?: boolean;
    onClose?: () => void;
  } = $props();

  type Target = { key: string; label: string; path: string; initialized: boolean };
  type Change = { key: string; path: string; before: string | null; after: string | null; error: string | null; token: string | null };
  type View = {
    draft: string | null;
    enabled: boolean;
    auto_apply: boolean;
    selected: string[];
    targets: Target[];
    changes: Change[];
    results: string[];
    conflict: string | null;
    conflict_token: string | null;
    message: string;
  };

  function normalizeLines(val: string | null | undefined): string {
    return (val ?? '').replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  }

  let view = $state<View | null>(null);
  let draft = $state('');
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let noticeRevision = $state(0);
  let conflict = $state<{ text: string; token: string } | null>(null);
  let dirty = $derived(normalizeLines(draft) !== normalizeLines(view?.draft));
  let draftLines = $derived(draft ? draft.split('\n').length : 0);

  $effect(() => {
    unsaved = dirty;
    configured = Boolean(view && view.draft?.trim());
  });

  onDestroy(() => {
    unsaved = false;
    configured = false;
  });

  async function run(kind: string, args: Record<string, unknown> = {}, updateDraft = false) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      const next = await invoke<View>('shared_instruction', { action: { kind, ...args } });
      const replaceDraft = updateDraft || (kind === 'configure' && !dirty);
      view = next;
      if (kind !== 'load') {
        notice = [next.message, ...next.results].filter(Boolean).join('\n');
        noticeRevision += 1;
      }
      if (replaceDraft) draft = normalizeLines(next.draft ?? '');
      if (kind === 'sync' || kind === 'save' || next.conflict !== null || !next.enabled) {
        conflict = next.conflict !== null && next.conflict_token
          ? { text: next.conflict, token: next.conflict_token }
          : null;
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void run('load', {}, true);
  });

  function configure(selected: string[], enabled = view?.enabled ?? false, auto_apply = view?.auto_apply ?? false) {
    void run('configure', { selected, enabled, auto_apply });
  }

  function toggle(key: string) {
    const selected = view?.selected ?? [];
    configure(selected.includes(key) ? selected.filter((item) => item !== key) : [...selected, key]);
  }

  function apply() {
    const approved = Object.fromEntries((view?.changes ?? []).filter((c) => c.token).map((c) => [c.key, c.token]));
    void run('apply', { approved });
  }
</script>

<section
  class="shared"
  class:standalone
  class:fit-standalone={standalone && !(view?.changes.length) && !conflict}
  aria-label="统一指令"
>
  <div class="shared-head">
    <div class="shared-title-group">
      <div class="shared-title-row">
        <h2>{standalone ? '主稿与分发' : '统一指令'}</h2>
        {#if !view}
          <span class="state-pill muted" role="status">{error ? '加载失败' : '正在加载…'}</span>
        {:else if dirty}
          <span class="state-pill warn">有未保存修改</span>
        {:else if view?.draft}
          <span class="state-pill ok">主稿已就绪</span>
        {:else}
          <span class="state-pill muted">主稿为空</span>
        {/if}
      </div>
    </div>

    {#if source !== null || onClose || (!view && error)}
      <div class="shared-head-actions">
        {#if !view && error}
          <button type="button" class="btn-secondary btn-compact-action" disabled={busy} onclick={() => run('load', {}, true)}>
            重新加载
          </button>
        {/if}
        {#if source !== null}
          <button
            type="button"
            class="btn-secondary btn-compact-action"
            disabled={busy}
            title="将当前打开的指令文件内容导入为主稿"
            onclick={() => {
              if (source !== null) draft = normalizeLines(source);
            }}
          >
            从当前文件导入
          </button>
        {/if}
        {#if onClose}
          <button type="button" class="btn-close-panel" onclick={onClose} title="收起统一指令面板">✕ 收起</button>
        {/if}
      </div>
    {/if}
  </div>

  {#if !view && !error}
    <ContentSkeleton variant="workbench" label="正在加载统一指令" />
  {:else}
  <div class="shared-workbench">
    <!-- Left Column: Master Draft Editor -->
    <div class="shared-editor-pane">
      <div class="editor-label-bar">
        <label for="shared-instruction-draft">主稿内容</label>
        {#if view}<span class="draft-metrics">{draftLines} 行 · {draft.length} 字符</span>{/if}
      </div>

      <textarea
        id="shared-instruction-draft"
        bind:value={draft}
        disabled={busy || !view}
        rows="9"
        spellcheck="false"
        placeholder="在此输入跨 Agent 工具共享的 Markdown 指令主稿（例如：终端环境约束、编码风格、Git 提交规范等）…"
      ></textarea>
    </div>

    <!-- Right Column: Sync & Local Application Targets -->
    {#if view}
      <div class="shared-side-pane">
        <fieldset class="shared-card-fieldset sync-fieldset" aria-labelledby="shared-sync-title" disabled={busy}>
          <div class="fieldset-header">
            <h3 id="shared-sync-title">设备同步</h3>
            <span class="sync-badge" class:enabled={view.enabled}>
              {view.enabled ? 'WebDAV 已启用' : '仅本机'}
            </span>
          </div>

          <div class="sync-options">
            <label class="check-row">
              <input
                type="checkbox"
                checked={view.enabled}
                onchange={(e) => configure(view?.selected ?? [], e.currentTarget.checked)}
              />
              <span class="check-text">
                <strong>启用统一指令 WebDAV 同步</strong>
                <small>启用后立即同步；保存主稿时也会同步。仅同步正文。</small>
              </span>
            </label>

            <label class="check-row" class:disabled={!view.enabled}>
              <input
                type="checkbox"
                disabled={!view.enabled}
                checked={view.auto_apply}
                onchange={(e) => configure(view?.selected ?? [], true, e.currentTarget.checked)}
              />
              <span class="check-text">
                <span>收到更新后自动应用到本机已启用的目标</span>
              </span>
            </label>
          </div>
        </fieldset>

        <fieldset class="shared-card-fieldset targets-fieldset" aria-labelledby="shared-targets-title" disabled={busy}>
          <div class="fieldset-header">
            <div class="fieldset-title-left">
              <h3 id="shared-targets-title">本机应用目标</h3>
              <span class="target-count-pill">{view.selected.length} / {view.targets.length} 已选</span>
            </div>
            <button
              type="button"
              class="btn-select-all"
              onclick={() => {
                if (!view) return;
                configure(
                  view.selected.length === view.targets.length
                    ? []
                    : view.targets.map((t) => t.key)
                );
              }}
            >
              {view.selected.length === view.targets.length ? '取消全选' : '全选目标'}
            </button>
          </div>

          <div class="target-list">
            {#each view.targets as target (target.key)}
              {@const isChecked = view.selected.includes(target.key)}
              <div class="target">
                <label class="target-label">
                  <input
                    type="checkbox"
                    checked={isChecked}
                    onchange={() => toggle(target.key)}
                  />
                  <span class="target-info">
                    <span class="target-name-row">
                      <strong class="target-title">{target.label}</strong>
                      <span class="target-status-tag" class:initialized={target.initialized}>
                        {target.initialized ? '已应用' : '未应用'}
                      </span>
                    </span>
                    <small class="target-path" title={target.path}>{target.path}</small>
                  </span>
                </label>
                {#if target.initialized}
                  <button
                    type="button"
                    class="btn-restore"
                    onclick={async () => {
                      if (await confirmDialog({
                        title: '恢复备份版本',
                        message: `确定将「${target.label}」恢复到上一次应用前的版本？`,
                        confirmText: '恢复备份',
                      })) {
                        void run('restore', { key: target.key });
                      }
                    }}
                  >
                    恢复备份
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        </fieldset>
      </div>
    {/if}
  </div>
  {/if}

  <div class="shared-actions">
    <div class="actions">
      <button
        type="button"
        class="btn-primary"
        disabled={busy || !view || (!dirty && view.draft !== null)}
        onclick={() => {
          const toSave = view?.draft && view.draft.includes('\r\n') ? draft.replace(/\r?\n/g, '\r\n') : draft;
          void run('save', { markdown: toSave, expected: view?.draft ?? null }, true);
        }}
      >
        保存主稿
      </button>
      <button
        type="button"
        class="btn-secondary"
        disabled={busy || dirty || view?.draft == null || !view.selected.length}
        onclick={() => run('preview')}
      >
        预览并应用到本机
      </button>
      {#if view?.targets.some((t) => t.initialized && view?.selected.includes(t.key))}
        <button
          type="button"
          class="btn-secondary selected"
          disabled={busy || dirty}
          onclick={() => run('quick_apply')}
        >
          一键应用到本机
        </button>
      {/if}
    </div>
    <button
      type="button"
      class="btn-secondary"
      disabled={busy || dirty || !view?.enabled}
      onclick={() => run('sync', {}, true)}
    >
      同步到设备
    </button>
  </div>

  {#if view}
    {#if view.changes.length}
      <div class="review">
        <div class="review-head">
          <h3>应用预览</h3>
          <button
            type="button"
            class="btn-primary btn-compact-action"
            disabled={busy || dirty || !view.changes.some((c) => c.token)}
            onclick={apply}
          >
            应用可写目标
          </button>
        </div>
        <div class="review-list">
          {#each view.changes as change (change.key)}
            <details class="diff-details" open>
              <summary>{change.path}{change.error ? ' · 无法应用' : ''}</summary>
              {#if change.error}
                <p class="error">{change.error}</p>
              {:else}
                <div class="versions">
                  <div class="version-col">
                    <span class="version-label">当前文件</span>
                    <pre>{change.before ?? '文件尚不存在'}</pre>
                  </div>
                  <div class="version-col">
                    <span class="version-label after">应用后</span>
                    <pre>{change.after}</pre>
                  </div>
                </div>
              {/if}
            </details>
          {/each}
        </div>
      </div>
    {/if}

    {#if conflict}
      <div class="review conflict-review">
        <div class="review-head">
          <div>
            <h3>两台设备都修改了主稿</h3>
            <p>可载入远端版本，或保存合并稿后发布。</p>
          </div>
          <div class="actions">
            <button
              type="button"
              class="btn-secondary btn-compact-action"
              disabled={busy}
              onclick={() => {
                if (conflict) draft = normalizeLines(conflict.text);
              }}
            >
              载入远端到编辑器
            </button>
            <button
              type="button"
              class="btn-primary btn-compact-action"
              disabled={busy || dirty}
              onclick={() => run('sync', { resolve: conflict?.token }, true)}
            >
              发布已保存的主稿
            </button>
          </div>
        </div>
        <pre>{conflict.text}</pre>
      </div>
    {/if}

  {/if}
</section>

<OperationToast
  message={notice}
  revision={noticeRevision}
  {error}
  duration={8000}
  dismissible
/>

<style>
  .shared {
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-card);
    animation: sharedFadeIn 150ms ease-out;
  }

  @keyframes sharedFadeIn {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .shared-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .shared-title-group {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .shared-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  h2 {
    font-size: 0.9375rem;
    font-weight: 700;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .state-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 0.65625rem;
    font-weight: 600;
    white-space: nowrap;
  }

  .state-pill.ok {
    background: var(--color-exact-bg);
    color: var(--color-exact);
    border: 1px solid var(--color-exact-border);
  }

  .state-pill.warn {
    background: var(--color-estimated-bg);
    color: var(--color-estimated);
    border: 1px solid var(--color-estimated-border);
  }

  .state-pill.muted {
    background: var(--bg-secondary);
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
  }

  .shared-head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .btn-compact-action {
    min-height: 28px;
    padding: 0 10px;
    font-size: 0.71875rem;
  }

  /* Two-Column Workbench Layout */
  .shared-workbench {
    display: grid;
    grid-template-columns: minmax(0, 1.35fr) minmax(300px, 1fr);
    align-items: stretch;
  }

  .shared-editor-pane {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
    padding: 16px 18px;
  }

  .editor-label-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .editor-label-bar label {
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .draft-metrics {
    font-family: var(--font-mono);
    font-size: 0.65625rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  textarea {
    width: 100%;
    flex: 1;
    min-height: 200px;
    resize: vertical;
    box-sizing: border-box;
    padding: 12px 14px;
    color: var(--text-primary);
    background: var(--bg-input);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    font: 0.75rem/1.6 var(--font-mono);
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
  }

  textarea::placeholder {
    color: var(--text-muted);
  }

  textarea:focus {
    outline: none;
    border-color: var(--brand-primary);
    box-shadow: 0 0 0 2px var(--brand-subtle);
    background: var(--bg-card);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .shared-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 12px 18px;
    border-top: 1px solid var(--border-subtle);
  }

  /* Right Column: Sync & Targets */
  .shared-side-pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 16px 18px;
    border-left: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
  }

  .shared-card-fieldset {
    margin: 0;
    padding: 0;
    min-width: 0;
    border: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sync-fieldset {
    padding-bottom: 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .targets-fieldset {
    padding-top: 16px;
  }

  .fieldset-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .fieldset-title-left {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .fieldset-header h3 {
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .sync-badge {
    font-size: 0.625rem;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
  }

  .sync-badge.enabled {
    background: var(--color-exact-bg);
    color: var(--color-exact);
    border-color: var(--color-exact-border);
  }

  .sync-options {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .check-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 0.75rem;
    color: var(--text-primary);
    cursor: pointer;
    user-select: none;
  }

  .check-row.disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .check-row input[type='checkbox'],
  .target-label input[type='checkbox'] {
    margin-top: 2px;
    accent-color: var(--brand-strong);
    width: 14px;
    height: 14px;
    flex-shrink: 0;
    cursor: pointer;
  }

  .check-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    line-height: 1.35;
  }

  .check-text strong {
    font-weight: 500;
    font-size: 0.75rem;
  }

  .check-text small {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .target-count-pill {
    font-family: var(--font-mono);
    font-size: 0.625rem;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-card);
    color: var(--text-secondary);
    border: 1px solid var(--border-subtle);
  }

  .btn-select-all {
    height: 22px;
    padding: 0 8px;
    font-size: 0.65625rem;
    font-weight: 500;
    color: var(--brand-strong);
    background: var(--brand-subtle);
    border: 1px solid var(--brand-border);
    border-radius: 4px;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .btn-select-all:hover:not(:disabled) {
    background: var(--brand-strong);
    color: #ffffff;
  }

  .target-list {
    display: flex;
    flex-direction: column;
    max-height: 212px;
    overflow-y: auto;
    padding-right: 4px;
  }

  .target-list::-webkit-scrollbar {
    width: 5px;
  }

  .target-list::-webkit-scrollbar-thumb {
    background: var(--border-strong);
    border-radius: 999px;
  }

  .target-list::-webkit-scrollbar-track {
    background: transparent;
  }

  .target {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    min-width: 0;
    padding: 9px 6px;
    border-bottom: 1px solid var(--border-subtle);
    transition: background-color var(--transition-fast);
  }

  .target:last-child {
    border-bottom: 0;
  }

  .target:hover {
    background: var(--bg-card-hover);
  }

  .target-label {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }

  .target-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .target-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .target-title {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--text-primary);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .target-status-tag {
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-muted);
    flex-shrink: 0;
    white-space: nowrap;
  }

  .target-status-tag.initialized {
    color: var(--color-exact);
  }

  .target-path {
    display: block;
    font-family: var(--font-mono);
    font-size: 0.65625rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .btn-restore {
    height: 24px;
    padding: 0 8px;
    font-size: 0.65625rem;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .btn-restore:hover:not(:disabled) {
    color: var(--text-primary);
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .btn-restore:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Diff Preview & Conflict Panels */
  .review {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--brand-border);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    min-width: 0;
    margin: 0 18px 16px;
  }

  .conflict-review {
    border-color: var(--color-estimated-border);
    background: var(--color-estimated-bg);
  }

  .review-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .review-head h3 {
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .review-head p {
    font-size: 0.71875rem;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .review-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .diff-details {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 8px 10px;
  }

  .diff-details summary {
    font-family: var(--font-mono);
    font-size: 0.71875rem;
    font-weight: 600;
    color: var(--text-primary);
    cursor: pointer;
  }

  .versions {
    display: grid;
    gap: 10px;
    margin-top: 8px;
    grid-template-columns: repeat(auto-fit, minmax(min(240px, 100%), 1fr));
  }

  .version-col {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .version-label {
    font-size: 0.65625rem;
    font-weight: 600;
    color: var(--text-muted);
  }

  .version-label.after {
    color: var(--color-exact);
  }

  pre {
    margin: 0;
    padding: 8px 10px;
    font: 0.6875rem/1.5 var(--font-mono);
    color: var(--text-primary);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 15rem;
    overflow: auto;
  }

  .error {
    font-size: 0.71875rem;
    color: var(--color-danger);
  }

  .shared.fit-standalone {
    flex: 1;
    min-height: 0;
  }

  .shared.fit-standalone .shared-workbench {
    flex: 1;
    min-height: 0;
    grid-template-rows: minmax(0, 1fr);
  }

  .shared.fit-standalone .shared-editor-pane,
  .shared.fit-standalone .shared-side-pane {
    min-height: 0;
    height: 100%;
  }

  .shared.fit-standalone textarea {
    min-height: 120px;
    resize: none;
  }

  .shared.fit-standalone .targets-fieldset {
    flex: 1;
    min-height: 0;
  }

  .shared.fit-standalone .target-list {
    flex: 1;
    min-height: 0;
    max-height: none;
  }

  @media (max-width: 980px), (max-height: 650px) {
    .shared.fit-standalone {
      flex: none;
    }

    .shared.fit-standalone .shared-workbench {
      flex: none;
      grid-template-rows: auto;
    }

    .shared.fit-standalone .shared-editor-pane,
    .shared.fit-standalone .shared-side-pane {
      height: auto;
    }

    .shared.fit-standalone textarea {
      min-height: 240px;
      resize: vertical;
    }

    .shared.fit-standalone .target-list {
      flex: none;
      max-height: 260px;
    }
  }

  @media (max-width: 980px) {
    .shared-workbench {
      grid-template-columns: 1fr;
    }

    .shared-side-pane {
      border-top: 1px solid var(--border-subtle);
      border-left: 0;
    }
  }
</style>
