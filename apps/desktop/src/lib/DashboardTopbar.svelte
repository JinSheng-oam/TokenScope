<script lang="ts">
  import { onDestroy } from "svelte";
  import { resolveBillingCycleWindowForRange } from "./billingCycle";
  import DateRangePicker from "./DateRangePicker.svelte";
  import WindowControls from "./WindowControls.svelte";
  import { formatCompactTokens, type DeviceScope } from "./dashboardView";
  import { relativeTime } from "./format";
  import { icons } from "./icons";
  import { liveMinute } from "./liveClock";
  import { maskDeviceId, maskDeviceName, privacyMode, togglePrivacyMode } from "./privacyMode";
  import type { DashboardSnapshot, DashboardRange } from "./types";

  export let activeTabLabel: string;
  export let showControls = true;
  export let deviceScope: DeviceScope;
  export let deviceScopeLabel: string;
  export let selectableRemoteDevices: { device_id: string; display_name: string }[];
  export let snapshot: DashboardSnapshot | null;
  export let range: DashboardRange;
  export let customStart: string;
  export let customEnd: string;
  export let todayIso: string;
  export let billingCycleDay: number = 1;
  export let refreshing: boolean;
  export let rangeLoading = false;
  export let restoredSnapshot = false;
  export let selectDeviceScope: (scope: DeviceScope) => void;
  export let handleSelectRange: (range: Exclude<DashboardRange, "custom">) => void;
  export let applyCustomRange: (selection: { start: string; end: string }) => void;
  export let loadDashboard: () => Promise<boolean>;
  export let isEditingOverviewLayout: boolean = false;
  export let onToggleOverviewLayout: () => void = () => {};
  export let onOpenShare: (() => void) | undefined = undefined;
  export let hideWindowControls = false;
  export let isSubbar = false;

  let customOpen = false;
  let deviceMenuOpen = false;
  let justRefreshed = false;
  let refreshDoneTimer: ReturnType<typeof setTimeout> | undefined;
  let destroyed = false;

  const isWindows =
    typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

  onDestroy(() => {
    destroyed = true;
    if (refreshDoneTimer !== undefined) clearTimeout(refreshDoneTimer);
  });

  function chooseDevice(scope: DeviceScope) {
    deviceMenuOpen = false;
    selectDeviceScope(scope);
  }

  async function handleManualRefresh() {
    if (refreshing) return;
    justRefreshed = false;
    if (refreshDoneTimer !== undefined) {
      clearTimeout(refreshDoneTimer);
      refreshDoneTimer = undefined;
    }
    try {
      const updated = await loadDashboard();
      if (destroyed || !updated) return;
      justRefreshed = true;
      refreshDoneTimer = setTimeout(() => {
        justRefreshed = false;
        refreshDoneTimer = undefined;
      }, 1600);
    } catch {
      // Errors are surfaced by loadDashboard's own state.
    }
  }

  $: customCycleMatch = range === 'custom' && customStart && customEnd
    ? resolveBillingCycleWindowForRange(customStart, customEnd, todayIso, billingCycleDay)
    : null;
  $: customRangeTitle = customCycleMatch
    ? `${customCycleMatch.kind === 'current' ? '本账单周期' : '上个账单周期'}：${customStart} 至 ${customEnd}`
    : range === 'custom' && customStart && customEnd
      ? `${customStart} 至 ${customEnd}`
      : '选择自定义日期或账单周期';
  $: refreshTooltip = refreshing
    ? '正在刷新统计数据…'
    : snapshot?.generated_at_ms
      ? `刷新统计（上次更新：${relativeTime(snapshot.generated_at_ms, $liveMinute)}）`
      : '刷新统计';
</script>

<svelte:window
  onmousedown={(e) => {
    if (deviceMenuOpen && !(e.target as Element | null)?.closest('.device-switcher-wrap')) {
      deviceMenuOpen = false;
    }
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape' && deviceMenuOpen) {
      deviceMenuOpen = false;
    }
  }}
/>

<header class="topbar" class:has-window-controls={isWindows && !hideWindowControls} class:is-subbar={isSubbar} data-tauri-drag-region>
  <div class="breadcrumbs" data-tauri-drag-region>
    <span data-tauri-drag-region>TokenScope</span>
    <span class="sep" data-tauri-drag-region>/</span>
    <strong data-tauri-drag-region>{activeTabLabel}</strong>
    {#if showControls && restoredSnapshot && snapshot && !refreshing}
      <small title={new Date(snapshot.generated_at_ms).toLocaleString()} data-tauri-drag-region>
        上次更新 {relativeTime(snapshot.generated_at_ms, $liveMinute)}
      </small>
    {/if}
  </div>

  <div class="topbar-right" data-tauri-drag-region>
    {#if showControls}
      <div class="topbar-actions">
      <div class="device-switcher-wrap">
        <button
          type="button"
          class="machine-capsule interactive"
          class:active={deviceMenuOpen || deviceScope !== 'local'}
          title="切换设备数据统计范围（可汇总全部设备或单看某台设备）"
          aria-haspopup="listbox"
          aria-expanded={deviceMenuOpen}
          onclick={() => (deviceMenuOpen = !deviceMenuOpen)}
        >
          {@html icons.cpu}
          <span>{deviceScopeLabel}</span>
          <svg class="capsule-chevron" class:rotated={deviceMenuOpen} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </button>

        {#if deviceMenuOpen}
          <div class="device-scope-dropdown" role="listbox" aria-label="选择统计设备范围">
            <button
              type="button"
              class="device-scope-option"
              class:selected={deviceScope === 'all'}
              role="option"
              aria-selected={deviceScope === 'all'}
              onclick={() => chooseDevice('all')}
            >
              <div class="scope-opt-main">
                <span class="scope-opt-title">全部设备汇总</span>
              </div>
              <span class="scope-opt-badge tabular">
                {formatCompactTokens((snapshot?.local.total_tokens ?? 0) + (snapshot?.remote.total_tokens ?? 0))}
              </span>
            </button>

            <button
              type="button"
              class="device-scope-option"
              class:selected={deviceScope === 'local'}
              role="option"
              aria-selected={deviceScope === 'local'}
              onclick={() => chooseDevice('local')}
            >
              <div class="scope-opt-main">
                <span class="scope-opt-title">本机 · {$privacyMode ? maskDeviceName(snapshot?.identity?.display_name ?? 'This device', snapshot?.identity?.device_id, true) : (snapshot?.identity?.display_name ?? 'This device')}</span>
              </div>
              <span class="scope-opt-badge tabular">
                {formatCompactTokens(snapshot?.local.total_tokens ?? 0)}
              </span>
            </button>

            {#if selectableRemoteDevices.length > 0}
              <div class="device-scope-divider">已同步远端设备</div>
              {#each selectableRemoteDevices as rDev}
                {@const rTokens = snapshot?.remote_by_device.find((x) => x.owner_device_id === rDev.device_id)?.total_tokens ?? 0}
                <button
                  type="button"
                  class="device-scope-option"
                  class:selected={deviceScope === rDev.device_id}
                  role="option"
                  aria-selected={deviceScope === rDev.device_id}
                  onclick={() => chooseDevice(rDev.device_id)}
                >
                  <div class="scope-opt-main">
                    <span class="scope-opt-title">{$privacyMode ? maskDeviceName(rDev.display_name, rDev.device_id, false) : rDev.display_name}</span>
                    <span class="scope-opt-sub">ID: {$privacyMode ? maskDeviceId(rDev.device_id) : `…${rDev.device_id.slice(-8)}`}</span>
                  </div>
                  <span class="scope-opt-badge tabular">{formatCompactTokens(rTokens)}</span>
                </button>
              {/each}
            {/if}
          </div>
        {/if}
      </div>

      <div class="range-capsule" class:is-loading={rangeLoading} role="group" aria-label="时间跨度">
        {#each [
          { value: 'today', label: '今天' },
          { value: '7d', label: '7 天' },
          { value: '30d', label: '30 天' },
          { value: 'all', label: '全部' },
        ] as opt}
          <button type="button"
            class="range-btn"
            class:selected={range === opt.value}
            aria-pressed={range === opt.value}
            onclick={() => {
              customOpen = false;
              handleSelectRange(opt.value as Exclude<DashboardRange, "custom">);
            }}
          >
            {opt.label}
          </button>
        {/each}

        <div class="custom-range-wrap">
          <button type="button"
            class="range-btn"
            class:selected={range === 'custom'}
            aria-pressed={range === 'custom'}
            title={customRangeTitle}
            onclick={() => (customOpen = !customOpen)}
          >
            {#if range === 'custom' && customStart && customEnd}
              {customStart.slice(5)} ~ {customEnd.slice(5)}
            {:else}
              自定义
            {/if}
          </button>

          {#if customOpen}
            <DateRangePicker
              startDate={customStart}
              endDate={customEnd}
              maxDate={todayIso}
              {billingCycleDay}
              onApply={({ start, end }) => {
                customOpen = false;
                applyCustomRange({ start, end });
              }}
              onClose={() => (customOpen = false)}
            />
          {/if}
        </div>
      </div>

      {#if snapshot && onOpenShare}
        <button
          type="button"
          class="icon-btn"
          aria-label="生成分享图"
          title="分析指定数据并生成分享图"
          onclick={onOpenShare}
        >
          {@html icons.share}
        </button>
      {/if}

      <button
        type="button"
        class="icon-btn privacy-toggle-btn"
        class:active={$privacyMode}
        aria-label={$privacyMode ? '关闭隐私脱敏模式' : '开启隐私脱敏模式'}
        aria-pressed={$privacyMode}
        title={$privacyMode ? '隐私脱敏已开启：隐藏项目、设备与会话名称（点击关闭）' : '开启隐私脱敏模式：截图或演示时隐藏敏感项目、设备与会话名称'}
        onclick={() => togglePrivacyMode()}
      >
        {@html $privacyMode ? icons.eyeOff : icons.eye}
      </button>

      {#if activeTabLabel === '使用总览'}
        <button
          type="button"
          class="icon-btn"
          class:active={isEditingOverviewLayout}
          aria-label={isEditingOverviewLayout ? '完成看板编辑' : '自定义看板布局'}
          title={isEditingOverviewLayout ? '完成看板编辑' : '自定义看板布局'}
          onclick={onToggleOverviewLayout}
        >
          {@html isEditingOverviewLayout ? icons.check : icons.layout}
        </button>
      {/if}

      <button
        type="button"
        class="icon-btn refresh-btn"
        class:is-refreshing={refreshing}
        class:is-done={justRefreshed && !refreshing}
        aria-label={refreshing ? '正在刷新数据' : justRefreshed ? '统计已更新' : '刷新统计'}
        aria-busy={refreshing}
        title={refreshTooltip}
        disabled={refreshing}
        onclick={() => void handleManualRefresh()}
      >
        <span class="refresh-btn-icon" class:spin={refreshing}>
          {@html justRefreshed && !refreshing ? icons.check : icons.refresh}
        </span>
      </button>
    </div>
  {/if}

    {#if !hideWindowControls}
      <WindowControls />
    {/if}
  </div>
</header>
