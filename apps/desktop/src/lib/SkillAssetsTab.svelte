<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import type { SkillLibraryId } from './skillLibraryTypes';

  type SkillAssetEntry = {
    path: string;
    size_bytes: number;
    text_previewable: boolean;
  };

  let { id }: { id: SkillLibraryId } = $props();

  let assets = $state<SkillAssetEntry[]>([]);
  let loading = $state(false);
  let error = $state('');
  let selectedPath = $state('');
  let preview = $state('');
  let loadingPreview = $state(false);
  let loadedFor = '';

  function formatSize(bytes: number): string {
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
    return `${bytes} B`;
  }

  async function loadAssets() {
    loading = true;
    error = '';
    selectedPath = '';
    preview = '';
    try {
      assets = await invoke<SkillAssetEntry[]>('list_skill_assets', { id });
    } catch (e) {
      error = String(e);
      assets = [];
    } finally {
      loading = false;
    }
  }

  async function openAsset(entry: SkillAssetEntry) {
    selectedPath = entry.path;
    preview = '';
    error = '';
    if (!entry.text_previewable) return;
    loadingPreview = true;
    try {
      preview = await invoke<string>('read_skill_asset', { id, relativePath: entry.path });
    } catch (e) {
      error = String(e);
    } finally {
      loadingPreview = false;
    }
  }

  $effect(() => {
    const key = `${id.provider}:${id.root}:${id.name}`;
    if (key !== loadedFor) {
      loadedFor = key;
      void loadAssets();
    }
  });
</script>

<div class="assets-wrap">
  {#if error}
    <div class="assets-error" role="alert">{error}</div>
  {/if}
  {#if loading}
    <p class="assets-empty">正在读取辅助文件…</p>
  {:else if assets.length === 0}
    <p class="assets-empty">该技能没有额外的 scripts / references / assets 文件。</p>
  {:else}
    <div class="assets-grid">
      <ul class="assets-list" aria-label="技能辅助文件列表">
        {#each assets as entry (entry.path)}
          <li>
            <button
              type="button"
              class="asset-item"
              class:active={selectedPath === entry.path}
              onclick={() => void openAsset(entry)}
            >
              <span class="asset-name">{entry.path}</span>
              <span class="asset-size">{formatSize(entry.size_bytes)}</span>
            </button>
          </li>
        {/each}
      </ul>
      <div class="asset-preview">
        {#if !selectedPath}
          <p class="assets-empty">选择左侧文件查看只读内容。</p>
        {:else if loadingPreview}
          <p class="assets-empty">正在加载 {selectedPath}…</p>
        {:else if !assets.find((a) => a.path === selectedPath)?.text_previewable}
          <p class="assets-empty">该文件为二进制或超过 256 KiB，暂不支持文本预览。</p>
        {:else}
          <pre class="asset-code">{preview}</pre>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .assets-wrap { padding: 12px 14px; }
  .assets-error {
    margin-bottom: 8px;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--color-danger-border);
    background: var(--color-danger-bg);
    color: var(--color-danger);
    font-size: 0.75rem;
  }
  .assets-empty { margin: 0; color: var(--text-muted); font-size: 0.75rem; }
  .assets-grid {
    display: grid;
    grid-template-columns: minmax(180px, 240px) 1fr;
    gap: 12px;
    min-height: 220px;
  }
  .assets-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 360px;
    overflow-y: auto;
  }
  .asset-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 0.75rem;
    text-align: left;
    cursor: pointer;
  }
  .asset-item:hover { background: var(--bg-card-hover); }
  .asset-item.active {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-text);
  }
  .asset-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .asset-size { color: var(--text-muted); font-size: 0.6875rem; flex-shrink: 0; }
  .asset-preview {
    min-width: 0;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    padding: 10px;
    max-height: 360px;
    overflow: auto;
  }
  .asset-code {
    margin: 0;
    font-family: var(--font-mono, monospace);
    font-size: 0.75rem;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  @media (max-width: 720px) {
    .assets-grid { grid-template-columns: 1fr; }
  }
</style>
