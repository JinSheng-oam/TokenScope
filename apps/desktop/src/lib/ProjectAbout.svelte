<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { onDestroy, onMount } from 'svelte';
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
  type UpdateProxyMode = 'system' | 'custom' | 'direct';
  type UpdateNetworkConfig = { mode: UpdateProxyMode; url: string };
  let proxyMode: UpdateProxyMode = 'system';
  let proxyUrl = '';
  let proxyEdited = false;
  let proxyBusy = false;
  let proxyTesting = false;
  let proxyNotice = '';
  let proxyError = '';
  let proxyNoticeTimer: number | undefined;
  $: downloading = $installation.progress?.phase === 'downloading' ? $installation.progress : undefined;
  $: percent = downloading?.total ? Math.min(100, Math.floor(downloading.received / downloading.total * 100)) : undefined;
  $: busy = $check.pending || Boolean($installation.progress) || confirming;

  onMount(() => {
    if (!runtimeAvailable) return;
    void getVersion().then((value) => (version = value)).catch(() => {});
    void loadNetworkConfig();
  });

  onDestroy(() => {
    if (proxyNoticeTimer) window.clearTimeout(proxyNoticeTimer);
  });

  function normalizeNetworkConfig(value: unknown): UpdateNetworkConfig | null {
    if (!value || typeof value !== 'object') return null;
    const raw = value as Record<string, unknown>;
    const mode = raw.mode === 'custom' || raw.mode === 'direct' || raw.mode === 'system' ? raw.mode : 'system';
    return { mode, url: typeof raw.url === 'string' ? raw.url : '' };
  }

  function showProxyNotice(message: string) {
    proxyError = '';
    proxyNotice = message;
    if (proxyNoticeTimer) window.clearTimeout(proxyNoticeTimer);
    proxyNoticeTimer = window.setTimeout(() => {
      proxyNotice = '';
      proxyNoticeTimer = undefined;
    }, 2400);
  }

  function currentNetworkConfig(): UpdateNetworkConfig {
    return { mode: proxyMode, url: proxyMode === 'custom' ? proxyUrl.trim() : '' };
  }

  function selectProxyMode(mode: UpdateProxyMode) {
    proxyEdited = true;
    proxyMode = mode;
    proxyError = '';
    proxyNotice = '';
  }

  async function loadNetworkConfig() {
    if (!runtimeAvailable) return;
    try {
      const config = normalizeNetworkConfig(await invoke('get_update_network_config'));
      if (!config || proxyEdited) return;
      proxyMode = config.mode;
      proxyUrl = config.url;
    } catch {
      // Keep the safe default (follow system proxy).
    }
  }

  async function saveNetworkConfig() {
    if (!runtimeAvailable || proxyBusy) return;
    proxyBusy = true;
    proxyError = '';
    proxyNotice = '';
    try {
      const saved = normalizeNetworkConfig(
        await invoke('save_update_network_config', { config: currentNetworkConfig() }),
      );
      if (saved) {
        proxyMode = saved.mode;
        proxyUrl = saved.url;
      }
      proxyEdited = false;
      showProxyNotice('更新网络设置已保存');
    } catch (error) {
      proxyError = error instanceof Error ? error.message : String(error);
    } finally {
      proxyBusy = false;
    }
  }

  async function testNetworkConfig() {
    if (!runtimeAvailable || proxyTesting || proxyBusy) return;
    proxyTesting = true;
    proxyError = '';
    proxyNotice = '';
    try {
      await invoke('test_update_network_config', { config: currentNetworkConfig() });
      showProxyNotice('GitHub 连接正常');
    } catch (error) {
      proxyError = error instanceof Error ? error.message : String(error);
    } finally {
      proxyTesting = false;
    }
  }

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
  <div class="update-network-row">
    <div class="update-network-copy">
      <span class="update-network-label">更新下载网络</span>
      <p id="update-proxy-detail">检查更新和下载安装包时使用。默认跟随系统代理。</p>
    </div>
    <div class="update-network-controls">
      <div class="proxy-mode-options" role="group" aria-label="更新下载代理模式">
        <button type="button" class="proxy-mode-button" class:selected={proxyMode === 'system'}
          aria-pressed={proxyMode === 'system'} disabled={!runtimeAvailable || proxyBusy}
          onclick={() => selectProxyMode('system')}>跟随系统</button>
        <button type="button" class="proxy-mode-button" class:selected={proxyMode === 'custom'}
          aria-pressed={proxyMode === 'custom'} disabled={!runtimeAvailable || proxyBusy}
          onclick={() => selectProxyMode('custom')}>自定义</button>
        <button type="button" class="proxy-mode-button" class:selected={proxyMode === 'direct'}
          aria-pressed={proxyMode === 'direct'} disabled={!runtimeAvailable || proxyBusy}
          onclick={() => selectProxyMode('direct')}>直连</button>
      </div>
      {#if proxyMode === 'custom'}
        <div class="proxy-url-field">
          <label for="update-proxy-url">代理地址</label>
          <input id="update-proxy-url" type="url" inputmode="url" autocomplete="off" spellcheck="false"
            placeholder="http://127.0.0.1:7897" bind:value={proxyUrl} oninput={() => (proxyEdited = true)}
            disabled={!runtimeAvailable || proxyBusy} aria-describedby="update-proxy-url-hint" />
        </div>
        <p id="update-proxy-url-hint" class="proxy-hint">支持 HTTP / HTTPS 代理，例如 http://127.0.0.1:7897。暂不支持带账号密码的代理地址。</p>
      {/if}
      <div class="proxy-action-row">
        <button type="button" class="btn-secondary" disabled={!runtimeAvailable || proxyBusy || proxyTesting} onclick={saveNetworkConfig}>
          {proxyBusy ? '保存中…' : '保存'}
        </button>
        <button type="button" class="btn-secondary" disabled={!runtimeAvailable || proxyBusy || proxyTesting} onclick={testNetworkConfig}>
          {proxyTesting ? '测试中…' : '测试连接'}
        </button>
      </div>
      {#if proxyError}<p class="proxy-feedback failed" role="alert">{proxyError}</p>{/if}
      {#if proxyNotice}<p class="proxy-feedback" role="status">{proxyNotice}</p>{/if}
    </div>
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
  .update-network-row {
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .update-network-label { font-size: 0.8125rem; font-weight: 600; color: var(--text-primary); }
  .update-network-copy p { margin: 3px 0 0; font-size: 0.75rem; color: var(--text-muted); }
  .update-network-controls { display: flex; flex-direction: column; gap: 8px; }
  .proxy-mode-options { display: flex; flex-wrap: wrap; gap: 6px; }
  .proxy-mode-button {
    min-height: 30px;
    padding: 0 10px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.75rem;
    cursor: pointer;
  }
  .proxy-mode-button:hover:not(:disabled) { border-color: var(--border-strong); }
  .proxy-mode-button.selected {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-primary);
    font-weight: 600;
  }
  .proxy-mode-button:disabled { opacity: 0.5; cursor: default; }
  .proxy-url-field { display: grid; gap: 4px; }
  .proxy-url-field label { font-size: 0.75rem; color: var(--text-secondary); }
  .proxy-url-field input {
    width: 100%;
    min-height: 32px;
    padding: 0 9px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 0.75rem;
  }
  .proxy-url-field input:focus { outline: none; border-color: var(--brand-primary); }
  .proxy-hint { margin: 0; font-size: 0.6875rem; line-height: 1.45; color: var(--text-muted); }
  .proxy-action-row { display: flex; flex-wrap: wrap; gap: 8px; }
  .proxy-feedback { margin: 0; font-size: 0.75rem; color: var(--color-exact); }
  .proxy-feedback.failed { color: var(--color-danger); }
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
