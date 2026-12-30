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
  <div class="panel-head about-head">
    <div class="about-identity">
      <span class="about-mark" aria-hidden="true">{@html icons.layers}</span>
      <div>
        <h2 id="project-about-title">关于项目</h2>
        <p>TokenScope</p>
      </div>
    </div>
    <div class="about-actions">
      <a class="release-link" href={repository + '/releases'} target="_blank" rel="noopener noreferrer" onclick={(event) => openPage(event, true)}>
        <span>查看发布页</span>
        <span class="inline-icon" aria-hidden="true">{@html icons.arrowUpRight}</span>
      </a>
      <button type="button" class="btn-secondary about-check-button" disabled={busy || !runtimeAvailable} onclick={checkUpdates}>
        <span class="inline-icon" class:spinning={$check.pending} aria-hidden="true">{@html icons.refresh}</span>
        <span>{$check.pending ? '检查中…' : '检查更新'}</span>
      </button>
    </div>
  </div>

  <dl class="project-details">
    <div>
      <dt>当前版本</dt>
      <dd class="mono tabular">{version ? 'v' + version : '—'}</dd>
    </div>
    <div>
      <dt>作者</dt>
      <dd>JinSheng-oam</dd>
    </div>
    <div>
      <dt>GitHub</dt>
      <dd>
        <a href={repository} target="_blank" rel="noopener noreferrer" onclick={(event) => openPage(event, false)}>
          <span>JinSheng-oam/TokenScope</span>
          <span class="inline-icon" aria-hidden="true">{@html icons.arrowUpRight}</span>
        </a>
      </dd>
    </div>
  </dl>

  <div class="about-settings">
    <div class="auto-check-row">
      <div class="setting-copy">
        <label id="project-auto-check-label" for="project-auto-check">自动检测更新</label>
        <p id="project-auto-check-detail">窗口打开时每天检查一次，发现新版本后提示。</p>
      </div>
      <button id="project-auto-check" type="button" class="about-switch" role="switch"
        aria-checked={$autoCheckProjectUpdates} aria-labelledby="project-auto-check-label"
        aria-describedby="project-auto-check-detail" disabled={!runtimeAvailable}
        onclick={() => setAutoCheckProjectUpdates(!$autoCheckProjectUpdates)}>
        <span></span>
      </button>
    </div>

    <div class="update-network-row">
      <div class="network-head">
        <div class="setting-copy">
          <span class="update-network-label">更新下载网络</span>
          <p id="update-proxy-detail">检查应用与技能更新、下载安装包时使用。默认跟随系统代理。</p>
        </div>
        <div class="proxy-mode-options" role="group" aria-label="更新下载代理模式" aria-describedby="update-proxy-detail">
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
      </div>
      {#if proxyMode === 'custom'}
        <div class="proxy-custom-panel">
          <div class="proxy-url-field">
            <label for="update-proxy-url">代理地址</label>
            <input id="update-proxy-url" type="url" inputmode="url" autocomplete="off" spellcheck="false"
              placeholder="http://127.0.0.1:7897" bind:value={proxyUrl} oninput={() => (proxyEdited = true)}
              disabled={!runtimeAvailable || proxyBusy} aria-describedby="update-proxy-url-hint" />
          </div>
          <p id="update-proxy-url-hint" class="proxy-hint">支持 HTTP / HTTPS 代理，例如 http://127.0.0.1:7897。暂不支持带账号密码的代理地址。</p>
        </div>
      {/if}
      <div class="network-footer">
        <div class="proxy-feedback-slot" aria-live="polite">
          {#if proxyError}<p class="proxy-feedback failed" role="alert">{proxyError}</p>{/if}
          {#if proxyNotice}<p class="proxy-feedback" role="status">{proxyNotice}</p>{/if}
        </div>
        <div class="proxy-action-row">
          <button type="button" class="btn-secondary btn-sm" disabled={!runtimeAvailable || proxyBusy || proxyTesting} onclick={testNetworkConfig}>
            {#if proxyTesting}测试中…{:else}<span class="inline-icon" aria-hidden="true">{@html icons.zap}</span><span>测试连接</span>{/if}
          </button>
          <button type="button" class="btn-primary btn-sm" disabled={!runtimeAvailable || proxyBusy || proxyTesting} onclick={saveNetworkConfig}>
            {proxyBusy ? '保存中…' : '保存'}
          </button>
        </div>
      </div>
    </div>
  </div>

  {#if $check.pending || $check.error || $check.result || $installation.progress || $pendingProjectUpdate}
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
      {#if $pendingProjectUpdate || $check.result?.can_install}
        <div class="release-actions">
          {#if $pendingProjectUpdate}
            <button type="button" class="btn-secondary btn-sm" onclick={dismissProjectUpdate}>忽略此版本提醒</button>
          {/if}
          {#if $check.result?.can_install}
            <button type="button" class="btn-primary btn-sm" disabled={busy || !runtimeAvailable} onclick={installUpdate}>
              {$installation.error ? '重试更新' : '下载安装'}
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  <OperationToast error={$installation.error || linkError} />
</section>

<style>
  .about-card { margin: 0; }

  .about-head {
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 16px;
    margin-bottom: 14px;
  }
  .about-identity {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .about-mark {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    flex-shrink: 0;
    border: 1px solid var(--brand-border);
    border-radius: var(--radius-sm);
    background: var(--brand-subtle);
    color: var(--brand-primary);
  }
  .about-mark :global(svg) {
    width: 17px;
    height: 17px;
  }
  .about-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 14px;
    margin-inline-start: auto;
  }
  .inline-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    line-height: 0;
  }
  .release-link {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 4px 2px;
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 500;
    text-decoration: none;
    white-space: nowrap;
    transition: color var(--transition-fast);
  }
  .release-link:hover {
    color: var(--brand-primary);
  }
  .release-link .inline-icon :global(svg) {
    display: block;
    width: 12px;
    height: 12px;
  }
  .about-check-button {
    min-height: 32px;
  }
  .about-check-button .spinning {
    animation: about-spin 0.9s linear infinite;
  }
  @keyframes about-spin {
    to { transform: rotate(360deg); }
  }

  .project-details {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 0;
    overflow: hidden;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
  }
  .project-details > div {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding: 11px 14px;
  }
  .project-details > div + div {
    border-inline-start: 1px solid var(--border-subtle);
  }
  .project-details dt {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.6875rem;
    font-weight: 500;
    line-height: 1.35;
  }
  .project-details dd {
    margin: 0;
    color: var(--text-primary);
    font-size: 0.8125rem;
    font-weight: 600;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .project-details dd.mono {
    font-size: 0.78125rem;
    letter-spacing: -0.01em;
  }
  .project-details a {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    width: fit-content;
    max-width: 100%;
    color: var(--brand-primary);
    font-weight: 600;
    text-decoration: none;
    text-underline-offset: 3px;
    transition: color var(--transition-fast);
  }
  .project-details a:hover {
    color: var(--brand-primary-hover);
    text-decoration: underline;
  }
  .project-details a .inline-icon {
    transition: transform var(--transition-fast);
  }
  .project-details a:hover .inline-icon {
    transform: translate(1px, -1px);
  }
  .project-details a .inline-icon :global(svg) {
    display: block;
    width: 12px;
    height: 12px;
  }

  .about-settings {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }
  .auto-check-row,
  .network-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px 20px;
  }
  .setting-copy {
    min-width: 0;
  }
  .setting-copy label,
  .update-network-label {
    display: block;
    color: var(--text-primary);
    font-size: 0.8125rem;
    font-weight: 600;
    line-height: 1.4;
  }
  .setting-copy p {
    margin: 3px 0 0;
    color: var(--text-muted);
    font-size: 0.75rem;
    line-height: 1.45;
  }
  .about-switch {
    flex: none;
    display: flex;
    align-items: center;
    width: 42px;
    height: 24px;
    padding: 2px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--bg-secondary);
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast);
  }
  .about-switch span {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--text-muted);
    transition: transform 160ms cubic-bezier(0.16, 1, 0.3, 1), background-color 160ms ease;
  }
  .about-switch[aria-checked='true'] {
    border-color: var(--brand-strong);
    background: var(--brand-strong);
  }
  .about-switch[aria-checked='true'] span {
    background: #FFFFFF;
    transform: translateX(18px);
  }
  .about-switch:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .update-network-row {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }
  .network-head {
    align-items: flex-start;
    flex-wrap: wrap;
  }
  .proxy-mode-options {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px;
    flex-shrink: 0;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
  }
  .proxy-mode-button {
    min-height: 28px;
    padding: 0 12px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 500;
    white-space: nowrap;
    transition: color var(--transition-fast), background-color var(--transition-fast), border-color var(--transition-fast), box-shadow var(--transition-fast);
  }
  .proxy-mode-button:hover:not(:disabled):not(.selected) {
    color: var(--text-primary);
    background: var(--bg-card-hover);
  }
  .proxy-mode-button.selected {
    border-color: var(--brand-border);
    background: var(--bg-elevated);
    color: var(--brand-primary);
    font-weight: 600;
    box-shadow: var(--shadow-card);
  }
  .proxy-mode-button:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  .proxy-custom-panel {
    display: grid;
    gap: 6px;
    padding: 11px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
  }
  .proxy-url-field {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 10px;
  }
  .proxy-url-field label {
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .proxy-url-field input {
    flex: 1 1 220px;
    max-width: 32rem;
    min-width: 0;
    min-height: 32px;
    padding: 0 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 0.75rem;
    transition: border-color var(--transition-fast), box-shadow var(--transition-fast);
  }
  .proxy-url-field input::placeholder {
    color: var(--text-muted);
  }
  .proxy-url-field input:hover:not(:disabled) {
    border-color: var(--border-strong);
  }
  .proxy-url-field input:focus {
    border-color: var(--brand-primary);
    box-shadow: 0 0 0 3px var(--brand-subtle);
  }
  .proxy-url-field input:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .proxy-hint {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.6875rem;
    line-height: 1.5;
  }
  .network-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 14px;
  }
  .proxy-feedback-slot {
    display: flex;
    align-items: center;
    flex: 1 1 12rem;
    min-width: 0;
    min-height: 18px;
  }
  .proxy-feedback {
    margin: 0;
    color: var(--color-exact);
    font-size: 0.75rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .proxy-feedback.failed {
    color: var(--color-danger);
  }
  .proxy-action-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-inline-start: auto;
  }

  .release-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px 16px;
    margin-top: 14px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 0.75rem;
  }
  .release-status {
    display: grid;
    gap: 6px;
    flex: 1 1 14rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .release-status progress {
    width: min(16rem, 100%);
    height: 6px;
    accent-color: var(--brand-primary);
  }
  .release-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-inline-start: auto;
  }
  .failed {
    color: var(--color-danger);
  }

  @media (max-width: 640px) {
    .about-head {
      align-items: flex-start;
    }
    .about-actions {
      width: 100%;
      justify-content: space-between;
      margin-inline-start: 0;
    }
    .project-details {
      grid-template-columns: 1fr;
    }
    .project-details > div {
      padding: 10px 12px;
    }
    .project-details > div + div {
      border-inline-start: none;
      border-top: 1px solid var(--border-subtle);
    }
    .network-head {
      flex-direction: column;
      align-items: stretch;
    }
    .proxy-mode-options {
      align-self: flex-start;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .about-switch span,
    .project-details a .inline-icon,
    .proxy-mode-button {
      transition: none;
    }
    .about-check-button .spinning {
      animation: none;
    }
  }
</style>
