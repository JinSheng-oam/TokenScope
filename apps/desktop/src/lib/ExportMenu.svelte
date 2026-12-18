<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { icons } from './icons';
  import {
    exportReportFile,
    serializeReport,
    type ExportFormat,
    type StructuredReport,
  } from './reportExport';

  let {
    buildReport,
    label = '导出',
    disabled = false,
    onShare,
  }: {
    buildReport: () => StructuredReport;
    label?: string;
    disabled?: boolean;
    onShare?: () => void;
  } = $props();

  let open = $state(false);
  let busy = $state(false);
  let toastMessage = $state('');
  let toastRevision = $state(0);
  let toastError = $state('');

  function showToast(msg: string) {
    toastError = '';
    toastMessage = msg;
    toastRevision += 1;
  }

  async function handleExport(format: ExportFormat) {
    if (busy || disabled) return;
    open = false;
    busy = true;
    toastError = '';
    try {
      const report = buildReport();
      const result = await exportReportFile(report, format);
      showToast(`已导出 ${result.path}`);
    } catch (error) {
      toastError = `导出失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
      busy = false;
    }
  }

  async function handleCopyMarkdown() {
    if (busy || disabled) return;
    open = false;
    busy = true;
    toastError = '';
    try {
      const report = buildReport();
      const { content } = serializeReport(report, 'markdown');
      if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
        throw new Error('当前环境不支持剪贴板写入');
      }
      await navigator.clipboard.writeText(content);
      showToast('已复制 Markdown 报表');
    } catch (error) {
      toastError = `复制失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onmousedown={(e) => {
    if (open && !(e.target as Element | null)?.closest('.export-menu-wrap')) {
      open = false;
    }
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape' && open) {
      open = false;
    }
  }}
/>

<div class="export-menu-wrap">
  <button
    type="button"
    class="btn-secondary btn-sm export-trigger"
    class:active={open}
    aria-haspopup="menu"
    aria-expanded={open}
    disabled={disabled || busy}
    onclick={() => (open = !open)}
    title="导出当前统计报表 (CSV / JSON / Markdown)"
  >
    {@html icons.download}
    <span>{busy ? '导出中…' : label}</span>
  </button>

  {#if open}
    <div class="export-dropdown" role="menu" aria-label="选择导出格式">
      <button type="button" class="export-option" role="menuitem" onclick={() => void handleExport('csv')}>
        <span>导出 CSV</span>
        <small>Excel 兼容</small>
      </button>
      <button type="button" class="export-option" role="menuitem" onclick={() => void handleExport('json')}>
        <span>导出 JSON</span>
        <small>结构化数据</small>
      </button>
      <button type="button" class="export-option" role="menuitem" onclick={() => void handleExport('markdown')}>
        <span>导出 Markdown</span>
        <small>.md 文档</small>
      </button>
      <div class="export-divider" role="separator"></div>
      <button type="button" class="export-option" role="menuitem" onclick={() => void handleCopyMarkdown()}>
        <span>复制 Markdown</span>
        <small>写入剪贴板</small>
      </button>
      {#if onShare}
        <div class="export-divider" role="separator"></div>
        <button
          type="button"
          class="export-option"
          role="menuitem"
          onclick={() => {
            open = false;
            onShare?.();
          }}
        >
          <span>生成分享图</span>
          <small>PNG 长图</small>
        </button>
      {/if}
    </div>
  {/if}
</div>

<OperationToast message={toastMessage} revision={toastRevision} error={toastError} />

<style>
  .export-menu-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .export-trigger {
    min-height: 30px;
    height: 30px;
    padding: 0 10px;
    font-size: 0.71875rem;
  }

  .export-trigger.active {
    border-color: var(--brand-border);
    background-color: var(--brand-subtle);
    color: var(--brand-primary);
  }

  .export-trigger :global(svg) {
    width: 13px;
    height: 13px;
  }

  .export-dropdown {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    min-width: 168px;
    padding: 4px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-default);
    box-shadow: var(--shadow-elevated);
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .export-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 7px 9px;
    border-radius: var(--radius-xs);
    font-size: 0.75rem;
    color: var(--text-primary);
    text-align: left;
    transition: background-color var(--transition-fast);
  }

  .export-option:hover {
    background-color: var(--bg-hover);
  }

  .export-option small {
    font-size: 0.65625rem;
    color: var(--text-muted);
  }

  .export-divider {
    height: 1px;
    margin: 2px 4px;
    background-color: var(--border-subtle);
  }
</style>
