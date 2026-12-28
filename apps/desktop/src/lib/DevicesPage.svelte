<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { adaptiveFitRow, adaptiveFitText } from './adaptiveFit';
  import { buildTokenCandidates } from './adaptiveFormat';
  import CustomSelect from './CustomSelect.svelte';
  import { formatNumber, modelLabelTitle, percentOf, relativeTime, splitModelLabel } from '../lib/format';
  import { icons } from '../lib/icons';
  import { maskDeviceId, maskDeviceName, privacyMode } from '../lib/privacyMode';
  import type { WebDavMigrationMode } from '../lib/api';
  import type { WebDavMigrationPrompt } from '../lib/webdavController';
  import type { DashboardSnapshot, RemoteDevice, RemoteUsageBreakdown, UsageTotals } from '../lib/types';

  export let snapshot: DashboardSnapshot;
  export let local: UsageTotals | undefined;
  export let remoteDevices: RemoteDevice[];
  export let selectableRemoteDevices: RemoteDevice[];
  export let remoteSelectedDevice: string;
  export let remoteToolRows: RemoteUsageBreakdown[];
  export let remoteModelRows: RemoteUsageBreakdown[];

  // Hub Props
  export let hubUrl: string;
  export let pairingCode: string;
  export let hubDisplayName: string;
  export let hubBusy: boolean;
  export let hubError: string;
  export let hubSuccess: string;
  export let hubPaired: boolean;
  export let onPairWithHub: () => Promise<void>;
  export let onRefreshHubDevices: () => Promise<void>;
  export let onRenameHubDevice: () => Promise<void>;
  export let onRotateHubCredential: () => Promise<void>;
  export let onDisconnectHub: () => Promise<void>;

  // WebDAV Props
  export let webdavUrl = '';
  export let webdavUsername = '';
  export let webdavPassword = '';
  export let webdavSavedUrl = '';
  export let webdavSavedUsername = '';
  export let webdavEnabled = false;
  export let webdavBusy = false;
  export let webdavTesting = false;
  export let webdavSyncing = false;
  export let webdavMigrating = false;
  export let webdavError = '';
  export let webdavSuccess = '';
  export let webdavLastSyncAt: number | null = null;
  export let webdavMigrationPrompt: WebDavMigrationPrompt | null = null;
  export let onTestWebDav: () => Promise<boolean> = async () => false;
  export let onSaveWebDav: () => Promise<void> = async () => {};
  export let onSyncWebDavNow: () => Promise<void> = async () => {};
  export let onRefreshWebDavDevices: () => Promise<void> = async () => {};
  export let onDisconnectWebDav: () => Promise<void> = async () => {};
  export let onConfirmWebDavMigration: (mode: WebDavMigrationMode, resetCursors?: boolean) => Promise<void> = async () => {};
  export let onCancelWebDavMigration: () => void = () => {};
  export let onRepublishWebDavHistory: () => Promise<void> = async () => {};
  export let onResetWebDavCursors: () => Promise<void> = async () => {};
  export let onRenameLocalDevice: (displayName: string) => Promise<string> = async (name) => name;

  let syncTab: 'webdav' | 'hub' = 'webdav';
  let syncTabUserSelected = false;
  $: if (!syncTabUserSelected && hubPaired && !webdavEnabled) {
    syncTab = 'hub';
  }

  let showPassword = false;
  let confirmingDisconnectWebDav = false;
  let confirmingDisconnectHub = false;
  let activePresetTip = '';
  let editingLocalName = false;
  let localNameDraft = '';
  let renamingLocal = false;
  let renameLocalError = '';
  let selectedMigrationMode: WebDavMigrationMode = 'copy_from_old';
  let switchResetCursors = false;
  let lastMigrationPromptKind: WebDavMigrationPrompt['kind'] | null = null;

  $: if (webdavMigrationPrompt && webdavMigrationPrompt.kind !== lastMigrationPromptKind) {
    lastMigrationPromptKind = webdavMigrationPrompt.kind;
    selectedMigrationMode =
      webdavMigrationPrompt.kind === 'switch_server' ? 'copy_from_old' : 'republish_local';
    switchResetCursors = false;
  } else if (!webdavMigrationPrompt) {
    lastMigrationPromptKind = null;
  }

  $: webdavEndpointChanged =
    webdavEnabled &&
    (webdavUrl.trim().replace(/\/+$/, '') !== webdavSavedUrl.trim().replace(/\/+$/, '') ||
      webdavUsername.trim() !== webdavSavedUsername.trim());
  $: webdavCursorError =
    webdavEnabled &&
    (webdavError.includes('已回退') || webdavError.includes('不连续'));

  function startEditLocalName() {
    localNameDraft = snapshot.identity?.display_name ?? '';
    renameLocalError = '';
    editingLocalName = true;
  }

  function cancelEditLocalName() {
    editingLocalName = false;
    renameLocalError = '';
  }

  async function submitLocalName() {
    const next = localNameDraft.trim();
    if (!next) {
      renameLocalError = '设备名称不能为空';
      return;
    }
    renamingLocal = true;
    renameLocalError = '';
    try {
      await onRenameLocalDevice(next);
      editingLocalName = false;
    } catch (error) {
      renameLocalError = error instanceof Error ? error.message : String(error);
    } finally {
      renamingLocal = false;
    }
  }

  function applyPreset(provider: 'jianguoyun' | 'nextcloud' | 'alist' | 'infinicloud') {
    switch (provider) {
      case 'jianguoyun':
        webdavUrl = 'https://dav.jianguoyun.com/dav/TokenScope/';
        activePresetTip = '坚果云提示：账号请填坚果云注册邮箱；密码请前往坚果云网页版『账户信息 -> 安全选项 -> 第三方应用管理』添加应用授权密码（禁止使用账户主密码）。';
        break;
      case 'nextcloud':
        webdavUrl = 'https://your-domain.com/remote.php/dav/files/USERNAME/TokenScope/';
        activePresetTip = 'Nextcloud 提示：请将 URL 中的 your-domain.com 与 USERNAME 替换为您自己的域名与用户名。建议在个人设置『安全』中创建专属应用密码。';
        break;
      case 'alist':
        webdavUrl = 'https://your-alist-domain.com/dav/TokenScope/';
        activePresetTip = 'Alist 提示：建议在 Alist 管理后台为 TokenScope 指定专用用户及只读/读写挂载目录路径。';
        break;
      case 'infinicloud':
        webdavUrl = 'https://<your-id>.teracloud.jp/dav/TokenScope/';
        activePresetTip = 'InfiniCLOUD 提示：请在官网个人设置中开启 WebDAV 访问权限，并获取对应的连接地址与连接密码。';
        break;
    }
  }

  $: allDeviceTotal = (local?.total_tokens ?? 0) + snapshot.remote.total_tokens;
  $: topRemoteToolTotal = Math.max(1, ...remoteToolRows.map((r) => r.total_tokens));
  $: topRemoteModelTotal = Math.max(1, ...remoteModelRows.map((r) => r.total_tokens));
  $: otherRemoteDevices = remoteDevices.filter((d) => d.device_id !== snapshot.identity?.device_id);
</script>

<div class="page-header">
  <h1>多设备网络</h1>
</div>

<!-- Cross-device Summary -->
<div class="device-summary-strip">
  <div class="summary-pill-card">
    <span class="summary-label">全设备 Token 总计</span>
    <strong class="tabular">{formatNumber(allDeviceTotal)}</strong>
    <span class="summary-foot">含本机与 {otherRemoteDevices.length} 台远端节点</span>
  </div>
  <div class="summary-pill-card">
    <div class="summary-head-row">
      <span class="summary-label">本机设备用量</span>
      <span class="precision-chip exact">占 {percentOf(local?.total_tokens ?? 0, allDeviceTotal).toFixed(1)}%</span>
    </div>
    <strong class="tabular">{formatNumber(local?.total_tokens)}</strong>
    <span class="summary-foot">时区 {snapshot.time_zone} · DB v{snapshot.schema_version}</span>
  </div>
  <div class="summary-pill-card">
    <div class="summary-head-row">
      <span class="summary-label">远端设备缓存</span>
      <span class="precision-chip quota">占 {percentOf(snapshot.remote.total_tokens, allDeviceTotal).toFixed(1)}%</span>
    </div>
    <strong class="tabular">{formatNumber(snapshot.remote.total_tokens)}</strong>
    <span class="summary-foot">{otherRemoteDevices.length} 台外部活跃节点</span>
  </div>
</div>

<!-- Device Topology Matrix -->
<div class="panel-head" style="margin-top: 8px;">
  <div>
    <h2>设备列表</h2>
  </div>
  <span class="panel-tag">{otherRemoteDevices.length + 1} 台设备</span>
</div>

<div class="device-matrix-grid">
  <!-- This Machine Card -->
  <article class="device-matrix-card this-machine">
    <div class="device-card-top">
      <div class="device-avatar-wrap">
        <div class="device-os-icon">{@html icons.windows}</div>
        <div class="device-name-block">
          {#if editingLocalName}
            <form
              class="device-rename-form"
              onsubmit={(e) => {
                e.preventDefault();
                void submitLocalName();
              }}
            >
              <input
                class="device-rename-input"
                type="text"
                maxlength="128"
                bind:value={localNameDraft}
                disabled={renamingLocal}
                placeholder="输入本机设备名称"
                onkeydown={(e) => {
                  if (e.key === 'Escape') cancelEditLocalName();
                }}
              />
              <button type="submit" class="device-rename-save" disabled={renamingLocal}>
                {renamingLocal ? '保存中' : '保存'}
              </button>
              <button type="button" class="device-rename-cancel" disabled={renamingLocal} onclick={cancelEditLocalName}>
                取消
              </button>
            </form>
          {:else}
            {@const localTitle = $privacyMode ? maskDeviceName(snapshot.identity?.display_name ?? '本机设备', snapshot.identity?.device_id, true) : (snapshot.identity?.display_name ?? '本机设备')}
            <div class="device-name-row">
              <strong title={localTitle}>
                {localTitle}
              </strong>
              {#if snapshot.identity && !$privacyMode}
                <button
                  type="button"
                  class="device-rename-btn"
                  title="修改本机名称"
                  aria-label="修改本机名称"
                  onclick={startEditLocalName}
                >
                  {@html icons.edit}
                </button>
              {/if}
            </div>
          {/if}
          <small>本机节点 · {$privacyMode ? maskDeviceId(snapshot.identity?.device_id) : (snapshot.identity?.device_id ?? '未分配')}</small>
          {#if renameLocalError}
            <span class="device-rename-error" role="alert">{renameLocalError}</span>
          {/if}
        </div>
      </div>
      <span class="precision-chip exact">本机</span>
    </div>
    <div class="device-token-total" use:adaptiveFitRow>
      <span>本机 Token 消耗</span>
      <div class="device-token-val">
        <strong class="tabular" use:adaptiveFitText={{ candidates: buildTokenCandidates(local?.total_tokens), title: `${formatNumber(local?.total_tokens)} Token` }}></strong>
        <span class="rank-share tabular">{percentOf(local?.total_tokens ?? 0, allDeviceTotal).toFixed(1)}%</span>
      </div>
    </div>
    <div class="metric-foot">
      <span>时区：{snapshot.time_zone} · 本机采集节点</span>
    </div>
  </article>

  <!-- Remote Devices Cards -->
  {#each otherRemoteDevices as dev}
    {@const devTokens = snapshot.remote_by_device.find((d) => d.owner_device_id === dev.device_id)?.total_tokens ?? 0}
    {@const remoteTitle = $privacyMode ? maskDeviceName(dev.display_name, dev.device_id, false) : dev.display_name}
    <article class="device-matrix-card">
      <div class="device-card-top">
        <div class="device-avatar-wrap">
          <div class="device-os-icon">
            {#if dev.os_name === 'macos'}
              {@html icons.macos}
            {:else if dev.os_name === 'linux'}
              {@html icons.linux}
            {:else}
              {@html icons.windows}
            {/if}
          </div>
          <div class="device-name-block">
            <strong title={remoteTitle}>{remoteTitle}</strong>
            <small>{$privacyMode ? maskDeviceId(dev.device_id) : dev.device_id}</small>
          </div>
        </div>
        <span class="precision-chip" class:quota={!dev.revoked_at_ms} class:danger={!!dev.revoked_at_ms}>
          {dev.revoked_at_ms ? '已注销' : '已同步'}
        </span>
      </div>
      <div class="device-token-total" use:adaptiveFitRow>
        <span>远端 Token 缓存</span>
        <div class="device-token-val">
          <strong class="tabular" use:adaptiveFitText={{ candidates: buildTokenCandidates(devTokens), title: `${formatNumber(devTokens)} Token` }}></strong>
          <span class="rank-share tabular">{percentOf(devTokens, allDeviceTotal).toFixed(1)}%</span>
        </div>
      </div>
      <div class="metric-foot">
        <span>{dev.os_name} · v{dev.app_version} · 上次同步：{relativeTime(dev.last_seen_ms)}</span>
      </div>
    </article>
  {/each}
</div>

{#if otherRemoteDevices.length === 0}
  <div class="device-empty-banner">
    <span>在其他设备上配置相同的 WebDAV 或 Hub。</span>
  </div>
{/if}

<!-- Single Device Drilldown -->
<section class="panel-card device-drilldown">
  <div class="panel-head device-drilldown-head">
    <div>
      <h2>远端设备用量</h2>
    </div>
    <div class="device-drilldown-selector">
      <span>选择设备：</span>
      <div class="device-drilldown-select">
        <CustomSelect
          value={remoteSelectedDevice}
          options={[
            { key: 'all', label: '全部远端设备汇总' },
            ...selectableRemoteDevices.map((d) => ({
              key: d.device_id,
              label: $privacyMode ? maskDeviceName(d.display_name, d.device_id, false) : d.display_name,
              subtext: $privacyMode ? maskDeviceId(d.device_id) : d.device_id.slice(-6),
            })),
          ]}
          ariaLabel="选择远端透视设备"
          onChange={(val) => { remoteSelectedDevice = val; }}
        />
      </div>
    </div>
  </div>

  {#if otherRemoteDevices.length === 0}
    <div class="drilldown-empty-state">
      <div class="drilldown-empty-icon">{@html icons.devices}</div>
      <h4>暂无远端设备用量</h4>
    </div>
  {:else}
  <div class="device-drilldown-body">
  <div class="two-col-grid device-drilldown-grid">
    <div class="device-rank-col">
      <h3 class="device-rank-heading">远端工具分布</h3>
      {#if remoteToolRows.length > 0}
        <div class="rank-list">
          {#each remoteToolRows.slice(0, 6) as row, idx}
            <div class="rank-item">
              <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 120 }}>
                <span class="rank-title">
                  <span class="rank-num tabular">0{idx + 1}</span>
                  <strong title={row.label}>{row.label}</strong>
                </span>
                <span class="rank-meta">
                  <span
                    class="rank-value tabular"
                    use:adaptiveFitText={{ candidates: buildTokenCandidates(row.total_tokens), title: `${formatNumber(row.total_tokens)} Token` }}
                  ></span>
                  <span class="rank-share tabular">{percentOf(row.total_tokens, topRemoteToolTotal).toFixed(1)}%</span>
                </span>
              </div>
              <div class="rank-track">
                <div class="rank-fill" style={`width: ${percentOf(row.total_tokens, topRemoteToolTotal)}%`}></div>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="empty-box">暂无远端工具记录</div>
      {/if}
    </div>

    <div class="device-rank-col">
      <h3 class="device-rank-heading">远端模型分布</h3>
      {#if remoteModelRows.length > 0}
        <div class="rank-list">
          {#each remoteModelRows.slice(0, 6) as row, idx}
            {@const info = splitModelLabel(row.label)}
            <div class="rank-item">
              <div class="rank-row" use:adaptiveFitRow={{ minTitleWidth: 140 }}>
                <span class="rank-title">
                  <span class="rank-num tabular">0{idx + 1}</span>
                  <strong title={modelLabelTitle(row.label)} aria-label={info.provider ? `${info.name}，供应商：${info.provider}` : info.name}>{info.name}</strong>
                </span>
                <span class="rank-meta">
                  <span
                    class="rank-value tabular"
                    use:adaptiveFitText={{ candidates: buildTokenCandidates(row.total_tokens), title: `${formatNumber(row.total_tokens)} Token` }}
                  ></span>
                  <span class="rank-share tabular">{percentOf(row.total_tokens, topRemoteModelTotal).toFixed(1)}%</span>
                </span>
              </div>
              <div class="rank-track">
                <div class="rank-fill" style={`width: ${percentOf(row.total_tokens, topRemoteModelTotal)}%`}></div>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="empty-box">暂无远端模型记录</div>
      {/if}
    </div>
  </div>
  </div>
  {/if}
</section>

<!-- Multi-Device Sync Provider Management -->
<section class="panel-card">
  <div class="panel-head" style="margin-bottom: 16px;">
    <div>
      <h2>同步设置</h2>
    </div>
    <div class="sync-provider-tabs">
      <button type="button"
        class="sync-tab-btn"
        class:active={syncTab === 'webdav'}
        onclick={() => {
          syncTabUserSelected = true;
          syncTab = 'webdav';
        }}
      >
        {@html icons.cloud} WebDAV 云盘同步
        {#if webdavEnabled}
          <span class="provider-badge active">已启用</span>
        {/if}
      </button>
      <button type="button"
        class="sync-tab-btn"
        class:active={syncTab === 'hub'}
        onclick={() => {
          syncTabUserSelected = true;
          syncTab = 'hub';
        }}
      >
        {@html icons.shield} 自建 Hub 配对
        {#if hubPaired}
          <span class="provider-badge active">已连接</span>
        {/if}
      </button>
    </div>
  </div>

  {#if syncTab === 'webdav'}
    <!-- WebDAV Sync Panel -->
    <div class="webdav-sync-panel">
      <div class="sync-intro-box">
        <div class="sync-intro-main">
          <div class="sync-intro-icon">{@html icons.cloud}</div>
          <div class="sync-intro-text">
            <div class="sync-intro-title-row">
              <strong>WebDAV 同步</strong>
              <span class="sync-security-pill">{@html icons.lock} 系统凭证库</span>
            </div>
          </div>
        </div>

        <div class="provider-preset-row">
          <span class="preset-label">快捷模板：</span>
          <button type="button" class="preset-chip" onclick={() => applyPreset('jianguoyun')}>
            坚果云
          </button>
          <button type="button" class="preset-chip" onclick={() => applyPreset('nextcloud')}>
            Nextcloud
          </button>
          <button type="button" class="preset-chip" onclick={() => applyPreset('alist')}>
            Alist
          </button>
          <button type="button" class="preset-chip" onclick={() => applyPreset('infinicloud')}>
            InfiniCLOUD
          </button>
        </div>
      </div>

      {#if activePresetTip}
        <div class="provider-guide-tip">
          {@html icons.info}
          <span>{activePresetTip}</span>
        </div>
      {/if}

      <div class="form-grid" style="margin-top: 14px;">
        <label class="field-label">
          <span>WebDAV 服务器地址 (URL)</span>
          <input
            class="field-input"
            type="url"
            bind:value={webdavUrl}
            placeholder="例如：https://dav.jianguoyun.com/dav/TokenScope/"
          />
        </label>
        <label class="field-label">
          <span>WebDAV 账号 / 邮箱</span>
          <input
            class="field-input"
            type="text"
            bind:value={webdavUsername}
            placeholder="例如：user@example.com"
          />
        </label>
        <label class="field-label">
          <span>应用授权密码 / 访问令牌</span>
          <div class="password-input-wrap">
            <input
              class="field-input"
              class:has-keyring-badge={webdavEnabled && !webdavPassword}
              type={showPassword ? "text" : "password"}
              bind:value={webdavPassword}
              placeholder={webdavEnabled ? "已加密存储（修改请直接输入新密码）" : "请输入网盘生成的应用专用密码"}
            />
            {#if webdavPassword}
              <button
                type="button"
                class="password-toggle-btn"
                onclick={() => (showPassword = !showPassword)}
                title={showPassword ? "隐藏密码" : "显示密码"}
              >
                {@html showPassword ? icons.eyeOff : icons.eye}
              </button>
            {:else if webdavEnabled}
              <span class="keyring-stored-badge" title="密码已安全保存在操作系统凭据管理器中">
                {@html icons.lock} 已加密
              </span>
            {/if}
          </div>
        </label>
      </div>

      <div class="sync-actions-bar">
        <div class="sync-actions-left">
          {#if webdavEnabled}
            <button type="button"
              class={webdavEndpointChanged ? 'btn-secondary' : 'btn-primary'}
              disabled={webdavBusy || webdavSyncing || webdavMigrating}
              onclick={() => void onSyncWebDavNow()}
            >
              <span class:spin={webdavSyncing}>{@html icons.refresh}</span> 立即同步
            </button>
            <button type="button"
              class={webdavEndpointChanged ? 'btn-primary' : 'btn-secondary'}
              disabled={webdavBusy || webdavTesting || webdavSyncing || webdavMigrating || !webdavUrl.trim() || !webdavUsername.trim()}
              onclick={() => void onSaveWebDav()}
            >
              {@html icons.shield} {webdavEndpointChanged ? '更换并迁移' : '保存配置'}
            </button>
          {:else}
            <button type="button"
              class="btn-primary"
              disabled={webdavBusy || webdavTesting || webdavSyncing || webdavMigrating || !webdavUrl.trim() || !webdavUsername.trim()}
              onclick={() => void onSaveWebDav()}
            >
              {@html icons.shield} 保存并启用 WebDAV 同步
            </button>
          {/if}

          <button type="button"
            class="btn-secondary"
            disabled={webdavBusy || webdavTesting || webdavMigrating || !webdavUrl.trim() || !webdavUsername.trim() || (!webdavPassword.trim() && !webdavEnabled)}
            onclick={() => void onTestWebDav()}
            title={!webdavPassword.trim() && webdavEnabled ? "如需测试新密码请先在密码框输入" : "测试 WebDAV 服务器连通性"}
          >
            <span class:spin={webdavTesting}>{@html icons.zap}</span> 测试连接
          </button>

          {#if webdavEnabled}
            <button type="button"
              class="btn-secondary"
              disabled={webdavBusy || webdavMigrating}
              onclick={() => void onRefreshWebDavDevices()}
            >
              {@html icons.devices} 刷新设备列表
            </button>
            <button type="button"
              class="btn-secondary"
              disabled={webdavBusy || webdavSyncing || webdavMigrating || webdavEndpointChanged}
              onclick={() => void onRepublishWebDavHistory()}
              title={webdavEndpointChanged ? "请先点击「更换并迁移」完成服务器切换" : "将本机全部历史记录重新加入队列并上传到当前 WebDAV 服务器"}
            >
              {@html icons.upload} 重传历史
            </button>
          {/if}
        </div>

        <div class="sync-actions-right">
          {#if webdavLastSyncAt}
            <span class="sync-last-time-pill" title="最近一次成功执行 WebDAV 同步的时间">
              <span class="sync-status-dot"></span>
              上次同步：{relativeTime(webdavLastSyncAt)}
            </span>
          {/if}

          {#if webdavEnabled}
            {#if confirmingDisconnectWebDav}
              <div class="disconnect-confirm-group">
                <span class="confirm-tip">确认断开？将清除安全密码库凭据</span>
                <button type="button"
                  class="btn-danger"
                  disabled={webdavBusy || webdavMigrating}
                  onclick={() => {
                    confirmingDisconnectWebDav = false;
                    void onDisconnectWebDav();
                  }}
                >
                  {@html icons.unlink} 确认断开
                </button>
                <button type="button"
                  class="btn-secondary"
                  onclick={() => (confirmingDisconnectWebDav = false)}
                >
                  取消
                </button>
              </div>
            {:else}
              <button type="button"
                class="btn-danger-ghost"
                disabled={webdavBusy || webdavMigrating}
                onclick={() => (confirmingDisconnectWebDav = true)}
                title="断开 WebDAV 同步并清除本地保存的凭据"
              >
                {@html icons.unlink} 断开 WebDAV
              </button>
            {/if}
          {/if}
        </div>
      </div>

      <OperationToast message={webdavSuccess} error={webdavError} />
      {#if webdavCursorError}
        <div class="webdav-recovery-bar">
          <span>若远端服务器刚重建或更换，可重置本机拉取游标后重新全量对齐：</span>
          <button
            type="button"
            class="btn-secondary"
            disabled={webdavBusy || webdavSyncing || webdavMigrating}
            onclick={() => void onResetWebDavCursors()}
          >
            {@html icons.refresh} 重置拉取游标并同步
          </button>
        </div>
      {/if}
    </div>

    {#if webdavMigrationPrompt}
      <div
        class="webdav-modal-backdrop"
        role="presentation"
        onclick={() => {
          if (!webdavMigrating) onCancelWebDavMigration();
        }}
        onkeydown={(e) => {
          if (e.key === 'Escape' && !webdavMigrating) {
            e.preventDefault();
            onCancelWebDavMigration();
          }
        }}
      >
        <div
          class="webdav-modal-card"
          role="dialog"
          aria-modal="true"
          aria-labelledby="webdav-migration-title"
          tabindex="-1"
          onclick={(e) => e.stopPropagation()}
          onkeydown={(e) => {
            if (e.key === 'Escape' && !webdavMigrating) {
              e.preventDefault();
              onCancelWebDavMigration();
            }
          }}
        >
          <div class="webdav-modal-head">
            <div class="webdav-modal-title-wrap">
              <span class="webdav-modal-icon">{@html icons.cloud}</span>
              <h2 id="webdav-migration-title">
                {webdavMigrationPrompt.kind === 'switch_server' ? '更换 WebDAV 服务器' : '同步本机历史数据到 WebDAV'}
              </h2>
            </div>
            <button
              type="button"
              class="icon-btn"
              aria-label="关闭弹窗"
              disabled={webdavMigrating}
              onclick={onCancelWebDavMigration}
            >
              {@html icons.close}
            </button>
          </div>

          <form
            class="webdav-modal-body"
            onsubmit={(e) => {
              e.preventDefault();
              void onConfirmWebDavMigration(selectedMigrationMode, switchResetCursors);
            }}
          >
            <div class="webdav-migration-endpoints">
              {#if webdavMigrationPrompt.kind === 'switch_server'}
                <div><span>原服务器</span><strong title={webdavSavedUrl}>{webdavSavedUrl}</strong></div>
              {/if}
              <div><span>目标服务器</span><strong title={webdavMigrationPrompt.url}>{webdavMigrationPrompt.url}</strong></div>
            </div>

            <div class="webdav-migration-options">
              {#if webdavMigrationPrompt.kind === 'switch_server'}
                <label class="webdav-mode-option" class:selected={selectedMigrationMode === 'copy_from_old'}>
                  <input type="radio" name="webdav-migration-mode" value="copy_from_old" bind:group={selectedMigrationMode} disabled={webdavMigrating} />
                  <div>
                    <strong>从原服务器迁移全部云端数据（推荐）</strong>
                    <p>将原服务器中的全部设备批次、项目名及统一指令复制到新服务器后切换，其他设备改用新地址即可无缝续传。</p>
                  </div>
                </label>
              {/if}

              <label class="webdav-mode-option" class:selected={selectedMigrationMode === 'republish_local'}>
                <input type="radio" name="webdav-migration-mode" value="republish_local" bind:group={selectedMigrationMode} disabled={webdavMigrating} />
                <div>
                  <strong>
                    {webdavMigrationPrompt.kind === 'switch_server'
                      ? '重新上传本机全部历史数据到新服务器'
                      : '携带本机全部历史数据启用（推荐）'}
                  </strong>
                  <p>
                    无需连接原服务器。将本机已有 {formatNumber(webdavMigrationPrompt.localRecords)} 条用量记录重新入队并上传，同时重置本机远端拉取游标（保留本地已有远端缓存）。
                  </p>
                </div>
              </label>

              <div class="webdav-mode-option-card" class:selected={selectedMigrationMode === 'switch_only'}>
                <label class="webdav-mode-main">
                  <input type="radio" name="webdav-migration-mode" value="switch_only" bind:group={selectedMigrationMode} disabled={webdavMigrating} />
                  <div>
                    <strong>
                      {webdavMigrationPrompt.kind === 'switch_server'
                        ? '仅切换服务器配置'
                        : '仅启用（从现在开始同步新增数据）'}
                    </strong>
                    <p>
                      {webdavMigrationPrompt.kind === 'switch_server'
                        ? '适合目标服务器已由其他设备完成搬迁，当前设备只需跟随切换。'
                        : `跳过未在待同步队列中的 ${formatNumber(webdavMigrationPrompt.untrackedLocalRecords)} 条旧记录，仅同步当前队列及后续新产生的数据。`}
                    </p>
                  </div>
                </label>
                {#if selectedMigrationMode === 'switch_only' && (webdavMigrationPrompt.kind === 'switch_server' || webdavMigrationPrompt.remoteCursors > 0)}
                  <label class="webdav-sub-check">
                    <input type="checkbox" bind:checked={switchResetCursors} disabled={webdavMigrating} />
                    <span>重置本机远端拉取游标（当目标服务器为重建而非完整复制时勾选）</span>
                  </label>
                {/if}
              </div>
            </div>

            {#if webdavError}
              <p class="webdav-modal-error" role="alert">{webdavError}</p>
            {/if}

            <div class="webdav-modal-foot">
              <button type="button" class="btn-secondary" disabled={webdavMigrating} onclick={onCancelWebDavMigration}>
                取消
              </button>
              <button type="submit" class="btn-primary" disabled={webdavMigrating}>
                <span class:spin={webdavMigrating}>{@html webdavMigrating ? icons.refresh : icons.shield}</span>
                {webdavMigrating ? '正在迁移并同步...' : '确认执行'}
              </button>
            </div>
          </form>
        </div>
      </div>
    {/if}
  {:else}
    <!-- Hub Pairing Management -->
    <div>
      <div class="form-grid">
        <label class="field-label">
          <span>Hub 服务节点 (HTTPS 或 127.0.0.1)</span>
          <input class="field-input" type="url" bind:value={hubUrl} placeholder="https://hub.example.com" />
        </label>
        <label class="field-label">
          <span>一次性安全配对码 (52 位)</span>
          <input class="field-input" type="password" bind:value={pairingCode} placeholder="粘贴由 Hub 生成的配对码" />
        </label>
        <label class="field-label">
          <span>本机在 Hub 中的别名</span>
          <input class="field-input" type="text" bind:value={hubDisplayName} placeholder="例如：办公室 Windows" />
        </label>
      </div>

      <div class="sync-actions-bar">
        <div class="sync-actions-left">
          <button type="button"
            class="btn-primary"
            disabled={hubBusy || !hubUrl.trim() || !pairingCode.trim()}
            onclick={() => void onPairWithHub()}
          >
            {@html icons.shield} 配对此设备
          </button>
          <button type="button" class="btn-secondary" disabled={hubBusy || !hubUrl.trim()} onclick={() => void onRefreshHubDevices()}>
            {@html icons.refresh} 刷新设备列表
          </button>
          {#if hubPaired}
            <button type="button" class="btn-secondary" disabled={hubBusy} onclick={() => void onRenameHubDevice()}>
              {@html icons.edit} 重命名本机
            </button>
            <button type="button" class="btn-secondary" disabled={hubBusy} onclick={() => void onRotateHubCredential()}>
              {@html icons.key} 轮换安全凭证
            </button>
          {/if}
        </div>

        {#if hubPaired}
          <div class="sync-actions-right">
            {#if confirmingDisconnectHub}
              <div class="disconnect-confirm-group">
                <span class="confirm-tip">确认断开与 Hub 的配对？</span>
                <button type="button"
                  class="btn-danger"
                  disabled={hubBusy}
                  onclick={() => {
                    confirmingDisconnectHub = false;
                    void onDisconnectHub();
                  }}
                >
                  {@html icons.unlink} 确认断开
                </button>
                <button type="button"
                  class="btn-secondary"
                  onclick={() => (confirmingDisconnectHub = false)}
                >
                  取消
                </button>
              </div>
            {:else}
              <button type="button"
                class="btn-danger-ghost"
                disabled={hubBusy}
                onclick={() => (confirmingDisconnectHub = true)}
              >
                {@html icons.unlink} 断开连接
              </button>
            {/if}
          </div>
        {/if}
      </div>

      <OperationToast message={hubSuccess} error={hubError} />
    </div>
  {/if}
</section>
