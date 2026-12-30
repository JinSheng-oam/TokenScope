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
  import {
    DEFAULT_PROVIDER_SYNC_PREFS,
    getProviderConfiguredSyncMode,
    type ProviderSyncPrefs,
  } from './skillSyncPrefs';
  import type { Provider } from './agentCustomizationEntries';

  type SkillPreset = {
    name: string;
    enabled_matrix: Record<string, string[]>;
    updated_at_ms: number;
  };

  type ManifestDiffItem = {
    name: string;
    status: 'installed' | 'missing_remote' | 'missing_local';
    url?: string;
    subpath?: string;
    enabled_providers: string[];
  };

  type ManifestImportPreview = {
    total: number;
    installed: number;
    missing_remote: number;
    missing_local: number;
    items: ManifestDiffItem[];
  };

  let {
    items,
    installedProviders,
    providerSyncPrefs = DEFAULT_PROVIDER_SYNC_PREFS,
    onSelectSkill,
    onRefreshLibrary,
    onClose,
    onNotice,
  }: {
    items: SkillLibraryItem[];
    installedProviders: readonly Provider[];
    providerSyncPrefs?: ProviderSyncPrefs;
    onSelectSkill: (key: string) => void;
    onRefreshLibrary: () => Promise<void>;
    onClose: () => void;
    onNotice: (message: string) => void;
  } = $props();

  type DetectedSourceRow = {
    item: SkillLibraryItem;
    detected_source: string | null;
    detected_via: 'git' | 'manager' | 'manager_name' | 'frontmatter' | null;
    error: string | null;
    selected: boolean;
    bindStatus: 'idle' | 'binding' | 'done' | 'error';
    bindMessage?: string;
  };

  const VIA_LABEL: Record<string, string> = {
    git: 'Git',
    manager: 'skills-manager',
    manager_name: 'skills-manager 同名',
    frontmatter: 'Frontmatter',
  };

  let tab = $state<'health' | 'sources' | 'presets' | 'trash'>('health');
  let trash = $state<TrashedSkillEntry[]>([]);
  let loadingTrash = $state(false);
  let trashBusy = $state(false);
  let presets = $state<SkillPreset[]>([]);
  let presetName = $state('');
  let presetBusy = $state(false);
  let manifestInput = $state('');
  let manifestPreview = $state<ManifestImportPreview | null>(null);
  let manifestBusy = $state(false);
  let sourceRows = $state<DetectedSourceRow[]>([]);
  let scanningSources = $state(false);
  let bindingSources = $state(false);
  let sourcesScanned = $state(false);
  let error = $state('');

  let unboundCandidates = $derived(
    items.filter(
      (item) =>
        !item.builtin &&
        (!item.source?.source_type ||
          item.source.source_type === 'local' ||
          item.source.source_type === 'import'),
    ),
  );
  let detectedSourceRows = $derived(sourceRows.filter((r) => Boolean(r.detected_source)));
  let undetectedSourceRows = $derived(sourceRows.filter((r) => !r.detected_source));
  let selectedBindCount = $derived(
    detectedSourceRows.filter((r) => r.selected && r.bindStatus !== 'done').length,
  );

  async function scanUnboundSources() {
    if (scanningSources || bindingSources) return;
    scanningSources = true;
    error = '';
    try {
      const targets = unboundCandidates;
      if (targets.length === 0) {
        sourceRows = [];
        sourcesScanned = true;
        return;
      }
      const res = await invoke<
        Array<{
          id: SkillLibraryItem['primary_id'];
          detected_source: string | null;
          detected_via: 'git' | 'manager' | 'manager_name' | 'frontmatter' | null;
          error: string | null;
        }>
      >('detect_skill_sources_batch', {
        ids: targets.map((t) => t.primary_id),
      });
      sourceRows = targets.map((item, i) => {
        const entry = res[i];
        return {
          item,
          detected_source: entry?.detected_source ?? null,
          detected_via: entry?.detected_via ?? null,
          error: entry?.error ?? null,
          selected: Boolean(entry?.detected_source),
          bindStatus: 'idle',
        };
      });
      sourcesScanned = true;
    } catch (e) {
      error = `扫描来源失败：${String(e)}`;
    } finally {
      scanningSources = false;
    }
  }

  async function bindSelectedSources() {
    if (bindingSources || selectedBindCount === 0) return;
    bindingSources = true;
    error = '';
    let bound = 0;
    let failed = 0;
    for (const row of sourceRows) {
      if (!row.detected_source || !row.selected || row.bindStatus === 'done') continue;
      row.bindStatus = 'binding';
      row.bindMessage = undefined;
      try {
        await invoke('adopt_skill_source', {
          id: row.item.primary_id,
          sourceInput: row.detected_source,
          candidatePath: null,
        });
        row.bindStatus = 'done';
        row.bindMessage = '已绑定';
        bound += 1;
      } catch (e) {
        row.bindStatus = 'error';
        row.bindMessage = String(e);
        failed += 1;
      }
    }
    await onRefreshLibrary();
    bindingSources = false;
    if (failed > 0) {
      error = `已绑定 ${bound} 个，${failed} 个需要进入详情手动指定子目录或地址`;
    } else if (bound > 0) {
      onNotice(`已批量绑定 ${bound} 个技能来源`);
    }
  }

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

  async function loadPresets() {
    try {
      presets = await invoke<SkillPreset[]>('list_skill_presets');
    } catch (e) {
      error = String(e);
    }
  }

  function presetResidentTokens(preset: SkillPreset): number {
    let total = 0;
    for (const item of items) {
      const enabled = preset.enabled_matrix[item.key];
      if (enabled && enabled.length > 0) {
        total += item.token_estimate?.frontmatter_tokens ?? 0;
      }
    }
    return total;
  }

  async function saveCurrentPreset() {
    const trimmed = presetName.trim();
    if (!trimmed || presetBusy) return;
    presetBusy = true;
    error = '';
    try {
      const matrix: Record<string, string[]> = {};
      for (const item of items) {
        if (item.builtin) continue;
        const enabled = installedProviders.filter((p) => isProviderEnabled(item, p));
        if (enabled.length > 0) matrix[item.key] = enabled;
      }
      const next = [
        ...presets.filter((p) => p.name !== trimmed),
        { name: trimmed, enabled_matrix: matrix, updated_at_ms: Date.now() },
      ];
      presets = await invoke<SkillPreset[]>('save_skill_presets', { presets: next });
      presetName = '';
      onNotice(`已保存预设：${trimmed}`);
    } catch (e) {
      error = String(e);
    } finally {
      presetBusy = false;
    }
  }

  async function applyPreset(preset: SkillPreset) {
    if (presetBusy) return;
    const ok = await confirmDialog({
      title: `应用预设「${preset.name}」？`,
      message: `将按预设切换各已安装 Agent 的技能启停状态（预估常驻 ${formatTokenEstimate(presetResidentTokens(preset))} tokens）。`,
      confirmText: '应用预设',
    });
    if (!ok) return;
    presetBusy = true;
    error = '';
    const errors: string[] = [];
    let changed = 0;
    try {
      for (const item of items) {
        if (item.builtin || !item.exists) continue;
        const desired = new Set(preset.enabled_matrix[item.key] ?? []);
        for (const p of installedProviders) {
          const currentOn = isProviderEnabled(item, p);
          const wantOn = desired.has(p);
          if (currentOn === wantOn) continue;
          try {
            await invoke('set_skill_provider_enabled', {
              sourceId: item.primary_id,
              targetProvider: p,
              enabled: wantOn,
              syncMode: getProviderConfiguredSyncMode(providerSyncPrefs, p),
            });
            changed += 1;
          } catch (e) {
            errors.push(`${item.name}/${p}: ${String(e)}`);
          }
        }
      }
      await onRefreshLibrary();
      if (errors.length > 0) {
        error = `预设部分应用失败：${errors.slice(0, 2).join('；')}`;
      } else {
        onNotice(`已应用预设「${preset.name}」（调整 ${changed} 项）。`);
      }
    } finally {
      presetBusy = false;
    }
  }

  async function deletePreset(name: string) {
    if (presetBusy) return;
    presetBusy = true;
    error = '';
    try {
      const next = presets.filter((p) => p.name !== name);
      presets = await invoke<SkillPreset[]>('save_skill_presets', { presets: next });
      onNotice(`已删除预设：${name}`);
    } catch (e) {
      error = String(e);
    } finally {
      presetBusy = false;
    }
  }

  async function exportManifest() {
    manifestBusy = true;
    error = '';
    try {
      const json = await invoke<string>('export_skills_manifest');
      manifestInput = json;
      await navigator.clipboard.writeText(json);
      onNotice('已导出 skills-manifest.json 并复制到剪贴板（不含密钥与绝对路径）。');
    } catch (e) {
      error = String(e);
    } finally {
      manifestBusy = false;
    }
  }

  async function previewManifest() {
    if (!manifestInput.trim()) return;
    manifestBusy = true;
    error = '';
    try {
      manifestPreview = await invoke<ManifestImportPreview>('preview_manifest_import', {
        rawJson: manifestInput,
      });
    } catch (e) {
      error = String(e);
      manifestPreview = null;
    } finally {
      manifestBusy = false;
    }
  }

  onMount(() => {
    void loadTrash();
    void loadPresets();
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
          aria-selected={tab === 'sources'}
          class="tools-tab"
          class:active={tab === 'sources'}
          onclick={() => {
            tab = 'sources';
            if (!sourcesScanned) void scanUnboundSources();
          }}
        >
          来源扫描{#if unboundCandidates.length > 0}<span class="pill">{unboundCandidates.length}</span>{/if}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'presets'}
          class="tools-tab"
          class:active={tab === 'presets'}
          onclick={() => { tab = 'presets'; void loadPresets(); }}
        >
          预设与清单{#if presets.length > 0}<span class="pill">{presets.length}</span>{/if}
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
      {:else if tab === 'sources'}
        <section class="tools-section">
          <div class="source-scan-head">
            <h3>自动识别未绑定来源（{unboundCandidates.length}）</h3>
            <div class="source-scan-actions">
              <button
                type="button"
                class="btn-secondary btn-xs"
                disabled={scanningSources || bindingSources || unboundCandidates.length === 0}
                onclick={() => void scanUnboundSources()}
              >
                {scanningSources ? '扫描中…' : '重新扫描'}
              </button>
              {#if detectedSourceRows.length > 0}
                <button
                  type="button"
                  class="btn-primary btn-xs"
                  disabled={bindingSources || selectedBindCount === 0}
                  onclick={() => void bindSelectedSources()}
                >
                  {bindingSources ? '绑定中…' : `绑定所选 (${selectedBindCount})`}
                </button>
              {/if}
            </div>
          </div>

          {#if scanningSources}
            <p class="empty-tip">正在检查 .git、skills-manager 与 Frontmatter…</p>
          {:else if unboundCandidates.length === 0}
            <p class="empty-tip">所有用户技能均已绑定来源</p>
          {:else if detectedSourceRows.length === 0 && sourcesScanned}
            <p class="empty-tip">未自动识别到远端仓库地址（{undetectedSourceRows.length} 个为纯本地或需手动指定）</p>
          {:else}
            <div class="source-scan-list">
              {#each detectedSourceRows as row (row.item.key)}
                <label class="source-scan-row">
                  <input
                    type="checkbox"
                    bind:checked={row.selected}
                    disabled={bindingSources || row.bindStatus === 'done'}
                  />
                  <div class="source-scan-info">
                    <div class="source-scan-title">
                      <strong>{row.item.name}</strong>
                      {#if row.detected_via}
                        <span
                          class="tag"
                          title={row.detected_via === 'manager_name'
                            ? '同名匹配自 Skills Manager，绑定时会拉取远端校验'
                            : undefined}
                        >{VIA_LABEL[row.detected_via] ?? row.detected_via}</span>
                      {/if}
                      {#if row.bindStatus === 'done'}
                        <span class="tag ok">已绑定</span>
                      {:else if row.bindStatus === 'error'}
                        <span class="tag conflict" title={row.bindMessage}>需手动指定</span>
                      {/if}
                    </div>
                    <span class="source-scan-url" title={row.detected_source ?? ''}>{row.detected_source}</span>
                  </div>
                </label>
              {/each}
            </div>
            {#if undetectedSourceRows.length > 0}
              <p class="source-scan-foot">另有 {undetectedSourceRows.length} 个未识别到仓库地址的纯本地技能</p>
            {/if}
          {/if}
        </section>
      {:else if tab === 'presets'}
        <section class="tools-section">
          <h3>场景预设</h3>
          <div class="inline-form">
            <input
              type="text"
              placeholder="预设名称，如：前端 / Rust / 精简"
              maxlength="40"
              bind:value={presetName}
              disabled={presetBusy}
            />
            <button
              type="button"
              class="btn-primary btn-xs"
              disabled={presetBusy || !presetName.trim()}
              onclick={() => void saveCurrentPreset()}
            >
              保存当前启停
            </button>
          </div>
          {#if presets.length === 0}
            <p class="empty-msg">尚未保存场景预设。</p>
          {:else}
            <div class="trash-list">
              {#each presets as preset (preset.name)}
                <div class="trash-row">
                  <div class="trash-info">
                    <div class="trash-title">
                      <strong>{preset.name}</strong>
                      <span class="muted">常驻 {formatTokenEstimate(presetResidentTokens(preset))} tok</span>
                    </div>
                    <span class="muted">包含 {Object.keys(preset.enabled_matrix).length} 个已启用技能</span>
                  </div>
                  <div class="trash-actions">
                    <button type="button" class="btn-secondary btn-xs" disabled={presetBusy} onclick={() => void applyPreset(preset)}>
                      应用
                    </button>
                    <button type="button" class="btn-danger-ghost btn-xs" disabled={presetBusy} onclick={() => void deletePreset(preset.name)}>
                      删除
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </section>

        <section class="tools-section">
          <div class="section-head">
            <h3>skills-manifest.json</h3>
            <div class="trash-actions">
              <button type="button" class="btn-secondary btn-xs" disabled={manifestBusy} onclick={() => void exportManifest()}>
                导出并复制
              </button>
              <button type="button" class="btn-secondary btn-xs" disabled={manifestBusy || !manifestInput.trim()} onclick={() => void previewManifest()}>
                预览差异
              </button>
            </div>
          </div>
          <textarea
            class="manifest-input"
            rows="6"
            placeholder="粘贴 skills-manifest.json 以预览与本机的差异…"
            bind:value={manifestInput}
          ></textarea>
          {#if manifestPreview}
            <div class="manifest-summary">
              <span>总计 {manifestPreview.total}</span>
              <span>已存在 {manifestPreview.installed}</span>
              <span>缺失可拉取 {manifestPreview.missing_remote}</span>
              <span>需本地导入 {manifestPreview.missing_local}</span>
            </div>
            <div class="diag-list">
              {#each manifestPreview.items.filter((i) => i.status !== 'installed') as item (item.name)}
                <div class="trash-row">
                  <div class="trash-info">
                    <strong>{item.name}</strong>
                    <span class="trash-path">{item.url ?? '无远端 GitHub/skills.sh 来源'}</span>
                  </div>
                  <span class="tag">{item.status === 'missing_remote' ? '可从远端安装' : '需本地导入'}</span>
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
    height: min(82vh, 560px);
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
  .inline-form {
    display: flex;
    gap: 8px;
    margin-bottom: 10px;
  }
  .inline-form input {
    flex: 1;
    height: 28px;
    padding: 0 8px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    color: var(--text-primary);
    font: inherit;
    font-size: 0.75rem;
  }
  .manifest-input {
    width: 100%;
    box-sizing: border-box;
    padding: 8px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-family: var(--font-mono, monospace);
    font-size: 0.71875rem;
    resize: vertical;
  }
  .manifest-summary {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 8px 0;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }
  .source-scan-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }
  .source-scan-head h3 {
    margin: 0;
  }
  .source-scan-actions {
    display: flex;
    gap: 8px;
  }
  .source-scan-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .source-scan-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
    cursor: pointer;
  }
  .source-scan-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .source-scan-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 0.78125rem;
  }
  .source-scan-url {
    font-family: var(--font-mono, monospace);
    font-size: 0.6875rem;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .source-scan-foot {
    margin: 10px 0 0;
    font-size: 0.71875rem;
    color: var(--text-muted);
  }
  .tag.ok {
    background: var(--color-exact-bg);
    border-color: var(--color-exact-border);
    color: var(--color-exact);
  }
  @media (max-width: 560px) {
    .budget-row { grid-template-columns: 1fr; gap: 4px; }
    .budget-vals { justify-content: flex-start; }
    .trash-row { flex-direction: column; align-items: flex-start; }
  }
</style>
