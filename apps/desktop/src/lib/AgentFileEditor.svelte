<script lang="ts">
  export let content: string;
  export let busy: boolean;
  export let dirty: boolean;
  export let exists: boolean;
  export let readOnly = false;

  $: editorLines = content ? content.split('\n').length : 0;
  $: editorChars = content ? content.length : 0;
</script>

<div class="editor-textarea-wrap">
  <label class="sr-only" for="agent-editor">文件内容</label>
  <textarea
    id="agent-editor"
    spellcheck="false"
    bind:value={content}
    disabled={busy}
    readonly={readOnly}
    placeholder="文件为空，在此输入文本内容..."
  ></textarea>
</div>

<div class="editor-foot">
  <div class="editor-foot-left">
    {#if readOnly}
      <span class="foot-status">Agent 自带 · 只读</span>
    {:else if dirty}
      <span class="foot-status dirty">
        <span class="status-dot dirty"></span> 有未保存的更改
      </span>
    {:else if exists}
      <span class="foot-status saved">
        <span class="status-dot saved"></span> 已保存
      </span>
    {:else}
      <span class="foot-status unsaved">
        <span class="status-dot unsaved"></span> 文件尚未创建
      </span>
    {/if}
    <span class="foot-divider">·</span>
    <span class="foot-metrics">{editorLines} 行 · {editorChars} 字符</span>
  </div>
  <div class="editor-foot-right">
    <span>UTF-8</span>
    <span class="foot-divider">·</span>
    <span>最大 1 MiB</span>
  </div>
</div>

<style>
  /* Textarea Editor Box */
  .editor-textarea-wrap {
    flex: 1;
    min-height: 240px;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--bg-secondary) 44%, var(--bg-card));
  }

  textarea {
    flex: 1;
    width: 100%;
    height: 100%;
    min-height: 0;
    resize: none;
    padding: 14px 18px;
    border: none;
    outline: none;
    color: var(--text-primary);
    background: transparent;
    font: 0.78125rem/1.68 var(--font-mono, 'JetBrains Mono', 'Cascadia Code', Consolas, monospace);
    tab-size: 2;
    scrollbar-width: thin;
    scrollbar-color: var(--border-strong) transparent;
  }

  textarea:focus-visible {
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--brand-primary) 55%, transparent);
  }

  /* Editor Footer Status Bar */
  .editor-foot {
    display: flex;
    flex-shrink: 0;
    flex-wrap: wrap;
    gap: 4px 12px;
    align-items: center;
    justify-content: space-between;
    padding: 6px 16px;
    border-top: 1px solid var(--border-subtle);
    font-size: 0.6875rem;
    color: var(--text-muted);
    background: var(--bg-card);
  }

  .editor-foot-left, .editor-foot-right {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .foot-metrics {
    font-variant-numeric: tabular-nums;
  }

  .foot-status {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
  }

  .foot-status.dirty {
    color: var(--color-estimated);
  }

  .foot-status.saved {
    color: var(--color-exact);
  }

  .foot-status .status-dot.dirty {
    background: var(--color-estimated);
  }

  .foot-status .status-dot.saved {
    background: var(--color-exact);
  }

  .foot-divider {
    color: var(--border-default);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .status-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: currentColor;
  }

  :global(.fit-workspace) .editor-textarea-wrap {
    min-height: 160px;
  }
</style>
