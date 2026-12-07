<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { onMount } from 'svelte';
  import { getVersion } from '@tauri-apps/api/app';
  import { Channel, invoke } from '@tauri-apps/api/core';
  import { icons } from './icons';
  import { confirmDialog } from './dialogStore';
  import {
    autoCheckProjectUpdates, checkProjectUpdates, projectUpdateCheck as check,
    pendingProjectUpdate, dismissProjectUpdate, projectUpdateInstallation as installation, setAutoCheckProjectUpdates, type InstallProgress,
  } from './projectUpdateState';

  export let runtimeAvailable: boolean;

  const repository = 'https://github.com/JinSheng-oam/TokenScope';
  let version = '';
  let confirming = false;
  let linkError = '';
  $: downloading = $installation.progress?.phase === 'downloading' ? $installation.progress : undefined;
  $: percent = downloading?.total ? Math.min(100, Math.floor(downloading.received / downloading.total * 100)) : undefined;
  $: busy = $check.pending || Boolean($installation.progress) || confirming;

  onMount(() => {
    if (runtimeAvailable) void getVersion().then((value) => (version = value)).catch(() => {});
  });

  async function checkUpdates() {
    if (!runtimeAvailable || busy) return;
    installation.set({});
    await checkProjectUpdates();
  }

  async function installUpdate() {
    const update = $check.result;
    if (!runtimeAvailable || busy || !update?.can_install) return;
    confirming = true;
    const confirmed = await confirmDialog({
      title: `更新到 v${update.latest_version}`,
      message: '安装时 TokenScope 会关闭并重新打开。请先保存正在编辑的内容。',
      confirmText: '下载并安装',
    });
    confirming = false;
    if (!confirmed) return;

    installation.set({ progress: { phase: 'downloading', received: 0, total: null } });
    try {
      const channel = new Channel<InstallProgress>();
      channel.onmessage = (progress) => installation.set({ progress });
      await invoke('install_project_update', { version: update.latest_version, progress: channel });
    } catch (error) {
      installation.set({ error: error instanceof Error ? error.message : String(error) });
    }
  }

  async function openPage(event: MouseEvent, releases: boolean) {
    if (!runtimeAvailable) return;
    event.preventDefault();
    linkError = '';
    try {
      await invoke('open_project_page', { releases });
    } catch (error) {
      linkError = error instanceof Error ? error.message : String(error);
    }
  }
</script>

<section class="panel-card about-card" aria-labelledby="project-about-title">
  <div class="panel-head">
    <div>
      <h2 id="project-about-title">关于项目</h2>
      <p>TokenScope</p>
    </div>
    <button type="button" class="btn-secondary" disabled={busy || !runtimeAvailable} onclick={checkUpdates}>
      {@html icons.refresh}
      {$check.pending ? '检查中…' : '检查更新'}
    </button>
  </div>

  <dl class="project-details">
    <div><dt>当前版本</dt><dd class="mono">{version ? 'v' + version : '—'}</dd></div>
    <div><dt>作者</dt><dd>JinSheng-oam</dd></div>
    <div>
      <dt>GitHub</dt>
      <dd><a href={repository} target="_blank" rel="noopener noreferrer" onclick={(event) => openPage(event, false)}>JinSheng-oam/TokenScope ↗</a></dd>
    </div>
  </dl>

  <div class="auto-check-row">
    <div>
      <label id="project-auto-check-label" for="project-auto-check">自动检测更新</label>
      <p id="project-auto-check-detail">窗口打开时每天检查一次，发现新版本后提示。</p>
    </div>
    <button id="project-auto-check" type="button" class="auto-check-switch" role="switch"
      aria-checked={$autoCheckProjectUpdates} aria-labelledby="project-auto-check-label"
      aria-describedby="project-auto-check-detail" disabled={!runtimeAvailable}
      onclick={() => setAutoCheckProjectUpdates(!$autoCheckProjectUpdates)}>
      <span></span>
    </button>
  </div>
  <div class="release-row">
    <div class="release-status">
      <span role="status" class:failed={Boolean($check.error)}>
        {#if $check.pending}正在查询 GitHub 正式发布…
        {:else if $check.error}{$check.error}
        {:else if downloading}{percent === undefined ? '正在下载更新' : `正在下载更新 · ${percent}%`}
        {:else if $installation.progress?.phase === 'installing'}正在安装更新…
        {:else if $check.result === null}GitHub 尚未发布正式版本
        {:else if $check.result?.update_available}
          发现新版本 v{$check.result.latest_version}{#if !$check.result.can_install} · 请前往发布页更新{/if}
        {:else if $check.result}已是最新版本（GitHub 正式版 v{$check.result.latest_version}）
        {:else if $pendingProjectUpdate}发现新版本 v{$pendingProjectUpdate} · 检查更新后可查看安装方式
        {/if}
      </span>
      {#if downloading}<progress aria-label="更新下载进度" max="100" value={percent}></progress>{/if}
    </div>
    <div class="release-actions">
      <a href={repository + '/releases'} target="_blank" rel="noopener noreferrer" onclick={(event) => openPage(event, true)}>查看发布页 ↗</a>
      {#if $pendingProjectUpdate}
        <button type="button" class="btn-secondary" onclick={dismissProjectUpdate}>忽略此版本提醒</button>
      {/if}
      {#if $check.result?.can_install}
        <button type="button" class="btn-primary" disabled={busy || !runtimeAvailable} onclick={installUpdate}>
          {$installation.error ? '重试更新' : '下载安装'}
        </button>
      {/if}
    </div>
  </div>
  <OperationToast error={$installation.error || linkError} />
</section>

<style>
  .about-card { margin: 0; }
  .project-details {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: 10px;
    margin: 0;
  }
  .project-details > div {
    padding: 10px 12px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }
  dt, .release-row {
    font-size: 0.75rem;
    color: var(--text-muted);
  }
  dd {
    margin: 4px 0 0;
    font-size: 0.8125rem;
    font-weight: 500;
    color: var(--text-primary);
  }
  a {
    color: var(--brand-primary);
    text-decoration: none;
    text-underline-offset: 3px;
    transition: color var(--transition-fast);
  }
  a:hover {
    color: var(--brand-primary-hover);
    text-decoration: underline;
  }
  .release-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 14px;
    padding-top: 12px;
    margin-top: 12px;
    border-top: 1px solid var(--border-subtle);
  }
  .release-row span:empty { display: none; }
  .release-status { display: grid; gap: 6px; min-width: 0; overflow-wrap: anywhere; }
  .release-status progress { width: min(14rem, 100%); accent-color: var(--brand-primary); }
  .release-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; margin-inline-start: auto; }
  .auto-check-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 12px;
  }
  .auto-check-row label { font-size: 0.8125rem; font-weight: 600; }
  .auto-check-row p { margin: 3px 0 0; font-size: 0.75rem; color: var(--text-muted); }
  .auto-check-switch {
    flex: none;
    display: flex;
    align-items: center;
    width: 36px;
    height: 20px;
    padding: 2px;
    border: 1px solid var(--border-default);
    border-radius: 999px;
    background: var(--bg-secondary);
    color: var(--text-muted);
    cursor: pointer;
  }
  .auto-check-switch span { width: 14px; height: 14px; border-radius: 50%; background: currentColor; }
  .auto-check-switch[aria-checked='true'] {
    justify-content: flex-end;
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-primary);
  }
  .auto-check-switch:disabled { opacity: 0.5; cursor: default; }
  .failed { color: var(--color-danger); }
</style>
