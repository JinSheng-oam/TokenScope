<script lang="ts">
  import { onMount } from 'svelte';
  import OperationToast from './OperationToast.svelte';
  import {
    getWidgetsConfig,
    getWidgetsRuntimeStatus,
    isWidgetsSupported,
    resetFloatingWidgetPosition,
    saveWidgetsConfig,
  } from './api';
  import type {
    FloatingLayout,
    TaskbarAnchor,
    WidgetAccentColor,
    WidgetBackdrop,
    WidgetClickAction,
    WidgetMetric,
    WidgetsConfig,
    WidgetsRuntimeStatus,
    WidgetThemeMode,
  } from './types';

  export let runtimeAvailable = false;

  const TASKBAR_METRICS: { key: WidgetMetric; label: string }[] = [
    { key: 'today_tokens', label: '今日 Token' },
    { key: 'today_cost', label: '今日费用' },
    { key: 'lowest_quota', label: '最低额度' },
    { key: 'live_speed', label: '实时速率' },
    { key: 'budget', label: '预算进度' },
    { key: 'cache_hit_rate', label: '缓存命中率' },
  ];

  const FLOATING_METRICS: { key: WidgetMetric; label: string }[] = [
    { key: 'today_tokens', label: '今日 Token' },
    { key: 'today_cost', label: '今日费用' },
    { key: 'cache_hit_rate', label: '缓存命中率' },
    { key: 'cache_savings', label: '缓存节省' },
    { key: 'budget', label: '预算进度' },
    { key: 'codex_quota', label: 'Codex 额度' },
    { key: 'antigravity_quota', label: 'Antigravity 额度' },
    { key: 'live_speed', label: '实时速率' },
    { key: 'tool_breakdown', label: '工具分布' },
    { key: 'daily_trend', label: '7 日趋势' },
  ];

  const TASKBAR_ANCHORS: { key: TaskbarAnchor; label: string }[] = [
    { key: 'tray_left', label: '托盘左侧' },
    { key: 'bar_left', label: '任务栏左侧' },
    { key: 'custom_offset', label: '自定义偏移' },
  ];

  const TASKBAR_THEMES: { key: WidgetThemeMode; label: string }[] = [
    { key: 'system_taskbar', label: '跟随任务栏' },
    { key: 'follow_app', label: '跟随应用' },
    { key: 'dark', label: '深色' },
    { key: 'light', label: '浅色' },
  ];

  const FLOATING_THEMES: { key: WidgetThemeMode; label: string }[] = [
    { key: 'follow_app', label: '跟随应用' },
    { key: 'dark', label: '深色' },
    { key: 'light', label: '浅色' },
  ];

  const FLOATING_LAYOUTS: { key: FloatingLayout; label: string }[] = [
    { key: 'compact', label: '紧凑胶囊' },
    { key: 'standard', label: '标准卡片' },
    { key: 'minimal', label: '极简透明' },
  ];

  const ACCENT_COLORS: { key: WidgetAccentColor; label: string; hex: string }[] = [
    { key: 'indigo', label: '蓝紫', hex: '#5e6ad2' },
    { key: 'emerald', label: '翡翠', hex: '#10b981' },
    { key: 'sky', label: '天蓝', hex: '#0ea5e9' },
    { key: 'amber', label: '琥珀', hex: '#f59e0b' },
    { key: 'rose', label: '玫瑰', hex: '#f43f5e' },
  ];

  const BACKDROP_OPTIONS: { key: WidgetBackdrop; label: string }[] = [
    { key: 'none', label: '关闭' },
    { key: 'blur', label: '模糊' },
    { key: 'acrylic', label: '亚克力' },
    { key: 'mica', label: '云母' },
    { key: 'mica_alt', label: '云母Alt' },
  ];

  const BACKDROP_CORNER_OPTIONS: { value: number; label: string }[] = [
    { value: 0, label: '直角' },
    { value: 4, label: '小圆角' },
    { value: 8, label: '标准圆角' },
  ];

  function backdropCornerBucket(radius: number): number {
    if (radius === 0) return 0;
    if (radius <= 5) return 4;
    return 8;
  }

  const TASKBAR_CLICK_ACTIONS: { key: WidgetClickAction; label: string }[] = [
    { key: 'open_app', label: '打开主窗' },
    { key: 'refresh', label: '刷新数据' },
    { key: 'toggle_other', label: '切悬浮窗' },
    { key: 'none', label: '无' },
  ];

  const FLOATING_CLICK_ACTIONS: { key: WidgetClickAction; label: string }[] = [
    { key: 'open_app', label: '打开主窗' },
    { key: 'refresh', label: '刷新数据' },
    { key: 'toggle_other', label: '切任务栏' },
    { key: 'none', label: '无' },
  ];

  const REFRESH_INTERVALS = [1, 3, 5, 10, 30];

  let activeTab: 'taskbar' | 'floating' = 'taskbar';
  let supported = false;
  let loaded = false;
  let saving = false;
  let error = '';
  let toastMessage = '';
  let toastRev = 0;
  let taskbarMode: WidgetsRuntimeStatus['taskbarMode'] = 'off';
  let taskbarError = '';

  const TASKBAR_MODE_LABELS: Record<WidgetsRuntimeStatus['taskbarMode'], string> = {
    off: '',
    overlay: '安全悬浮',
    layered: '已嵌入 · 分层',
    gdi: '已嵌入 · GDI',
    fallback: '已回退悬浮',
  };

  let config: WidgetsConfig = {
    version: 1,
    refreshIntervalSec: 3,
    includeTtft: false,
    taskbar: {
      enabled: false,
      metrics: ['today_tokens', 'today_cost', 'lowest_quota', 'live_speed'],
      anchor: 'tray_left',
      offsetX: 0,
      offsetY: 0,
      scale: 1,
      theme: 'system_taskbar',
      accent: 'indigo',
      opacity: 0.96,
      cornerRadius: 9,
      showLabels: true,
      showDots: true,
      showBorder: true,
      blurBackground: false,
      backdrop: 'none',
      clickAction: 'open_app',
      autoHideFullscreen: true,
      embedInTaskbar: false,
      embedGdiChild: false,
    },
    floating: {
      enabled: false,
      layout: 'standard',
      metrics: [
        'today_tokens',
        'today_cost',
        'cache_hit_rate',
        'budget',
        'codex_quota',
        'antigravity_quota',
        'live_speed',
        'daily_trend',
      ],
      title: '',
      theme: 'follow_app',
      accent: 'indigo',
      opacity: 0.94,
      scale: 1,
      cornerRadius: 14,
      showHeader: true,
      showBorder: true,
      showShadow: true,
      blurBackground: false,
      backdrop: 'none',
      snapToEdges: true,
      autoHideFullscreen: false,
      clickAction: 'open_app',
      alwaysOnTop: true,
      pinToDesktop: false,
      clickThrough: false,
      locked: false,
      x: null,
      y: null,
    },
    currency: {
      code: 'USD',
      exchangeRate: 7.25,
      decimalPlaces: 2,
    },
  };

  $: controlsDisabled = !runtimeAvailable || !supported || !loaded || saving;
  $: taskbarBackdrop = config.taskbar.backdrop ?? (config.taskbar.blurBackground ? 'blur' : 'none');
  $: floatingBackdrop = config.floating.backdrop ?? (config.floating.blurBackground ? 'blur' : 'none');

  onMount(() => {
    void loadWidgets();
  });

  async function refreshStatus() {
    try {
      const status = await getWidgetsRuntimeStatus();
      taskbarMode = status.taskbarMode;
      taskbarError = status.taskbarError ?? '';
    } catch {
      taskbarMode = 'off';
      taskbarError = '';
    }
  }

  async function loadWidgets() {
    error = '';
    try {
      const [isSup, loadedCfg] = await Promise.all([
        isWidgetsSupported(),
        getWidgetsConfig(),
      ]);
      supported = isSup;
      config = loadedCfg;
      if (loadedCfg.floating.enabled && !loadedCfg.taskbar.enabled) {
        activeTab = 'floating';
      }
      await refreshStatus();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      loaded = true;
    }
  }

  function feedback(msg: string) {
    error = '';
    toastMessage = msg;
    toastRev += 1;
  }

  async function persist(next: WidgetsConfig, message?: string) {
    saving = true;
    error = '';
    try {
      config = await saveWidgetsConfig(next);
      setTimeout(() => void refreshStatus(), 250);
      if (message) feedback(message);
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }

  function toggleMetric(target: 'taskbar' | 'floating', metric: WidgetMetric) {
    const list = config[target].metrics;
    const exists = list.includes(metric);
    if (exists && list.length <= 1) return;
    const metrics = exists ? list.filter((item) => item !== metric) : [...list, metric];
    void persist({
      ...config,
      [target]: { ...config[target], metrics },
    });
  }

  function setBackdrop(target: 'taskbar' | 'floating', backdrop: WidgetBackdrop) {
    const prev = config[target].backdrop ?? (config[target].blurBackground ? 'blur' : 'none');
    const enable = backdrop !== 'none';
    const nextOpacity =
      prev === 'none' && enable && config[target].opacity > 0.78
        ? 0.72
        : config[target].opacity;
    void persist({
      ...config,
      [target]: {
        ...config[target],
        backdrop,
        blurBackground: enable,
        opacity: nextOpacity,
      },
    });
  }

  async function handleResetPosition() {
    saving = true;
    error = '';
    try {
      config = await resetFloatingWidgetPosition();
      feedback('已重置悬浮面板位置与穿透状态');
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

<section id="widgets-settings" class="panel-card settings-card settings-section">
  <div class="widget-section-head">
    <h2>监控小组件</h2>
    <div class="widget-panel-tools">
      {#if supported && loaded}
        <div class="widget-inline-setting">
          <span>刷新频率</span>
          <div class="range-capsule" role="group" aria-label="小组件数据刷新频率">
            {#each REFRESH_INTERVALS as sec}
              <button
                type="button"
                class="range-btn"
                class:selected={(config.refreshIntervalSec ?? 3) === sec}
                aria-pressed={(config.refreshIntervalSec ?? 3) === sec}
                disabled={controlsDisabled}
                onclick={() => void persist({ ...config, refreshIntervalSec: sec })}
              >{sec}s</button>
            {/each}
          </div>
        </div>
      {/if}
      {#if runtimeAvailable && !supported && loaded}
        <span class="precision-chip aggregate">当前版本仅支持 Windows</span>
      {:else if !runtimeAvailable}
        <span class="precision-chip aggregate">仅桌面端可用</span>
      {/if}
    </div>
  </div>

  <!-- 2-card selector with inline master switches -->
  <div class="widget-selector-grid" role="tablist" aria-label="选择小组件配置">
    <div
      class="widget-selector-card"
      class:selected={activeTab === 'taskbar'}
      role="presentation"
    >
      <button
        type="button"
        class="widget-selector-trigger"
        role="tab"
        aria-selected={activeTab === 'taskbar'}
        aria-controls="widget-panel-taskbar"
        onclick={() => (activeTab = 'taskbar')}
      >
        <span class="widget-selector-title">
          <strong>任务栏监控条</strong>
          {#if taskbarMode !== 'off' && TASKBAR_MODE_LABELS[taskbarMode]}
            <span class="widget-mode-badge" title={taskbarError || undefined}>
              {TASKBAR_MODE_LABELS[taskbarMode]}{taskbarError ? ` · ${taskbarError}` : ''}
            </span>
          {/if}
        </span>
        <small>贴合任务栏托盘左侧的低内存原生条</small>
      </button>
      <button
        type="button"
        class="widget-switch"
        role="switch"
        aria-label="任务栏监控条"
        aria-checked={config.taskbar.enabled}
        disabled={controlsDisabled}
        onclick={() => {
          const next = !config.taskbar.enabled;
          if (next) activeTab = 'taskbar';
          void persist(
            { ...config, taskbar: { ...config.taskbar, enabled: next } },
            next ? '已开启任务栏监控条' : '已关闭任务栏监控条'
          );
        }}
      ><span></span></button>
    </div>

    <div
      class="widget-selector-card"
      class:selected={activeTab === 'floating'}
      role="presentation"
    >
      <button
        type="button"
        class="widget-selector-trigger"
        role="tab"
        aria-selected={activeTab === 'floating'}
        aria-controls="widget-panel-floating"
        onclick={() => (activeTab = 'floating')}
      >
        <span class="widget-selector-title">
          <strong>桌面悬浮小面板</strong>
        </span>
        <small>自由拖动、边缘吸附、缩放与鼠标穿透</small>
      </button>
      <div class="widget-head-actions">
        {#if config.floating.clickThrough}
          <button
            type="button"
            class="widget-alert-pill"
            disabled={controlsDisabled}
            onclick={() =>
              void persist(
                { ...config, floating: { ...config.floating, clickThrough: false } },
                '已解除悬浮面板鼠标穿透'
              )}
          >穿透中 · 解除</button>
        {/if}
        <button
          type="button"
          class="widget-switch"
          role="switch"
          aria-label="桌面悬浮小面板"
          aria-checked={config.floating.enabled}
          disabled={controlsDisabled}
          onclick={() => {
            const next = !config.floating.enabled;
            if (next) activeTab = 'floating';
            void persist(
              { ...config, floating: { ...config.floating, enabled: next } },
              next ? '已开启桌面悬浮面板' : '已关闭桌面悬浮面板'
            );
          }}
        ><span></span></button>
      </div>
    </div>
  </div>

  <!-- Full-width detail panel for the selected widget -->
  {#if activeTab === 'taskbar'}
    <div id="widget-panel-taskbar" class="widget-detail-panel" role="tabpanel">
      <div class="widget-pref-row widget-pref-row-stack">
        <span class="widget-pref-label">显示指标</span>
        <div class="widget-chips" role="group" aria-label="任务栏监控指标">
          {#each TASKBAR_METRICS as item}
            <button
              type="button"
              class="widget-chip"
              class:selected={config.taskbar.metrics.includes(item.key)}
              aria-pressed={config.taskbar.metrics.includes(item.key)}
              disabled={controlsDisabled}
              onclick={() => toggleMetric('taskbar', item.key)}
            >{item.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">停靠位置</span>
        <div class="range-capsule" role="group" aria-label="任务栏停靠位置">
          {#each TASKBAR_ANCHORS as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={config.taskbar.anchor === opt.key}
              aria-pressed={config.taskbar.anchor === opt.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, taskbar: { ...config.taskbar, anchor: opt.key } })}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      {#if config.taskbar.anchor === 'custom_offset'}
        <div class="widget-pref-row">
          <span class="widget-pref-label">水平偏移</span>
          <div class="widget-slider">
            <input
              type="range"
              min="-800"
              max="0"
              step="4"
              aria-label="任务栏水平偏移"
              disabled={controlsDisabled}
              bind:value={config.taskbar.offsetX}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{config.taskbar.offsetX}px</span>
          </div>
        </div>
      {/if}

      <div class="widget-pref-row">
        <span class="widget-pref-label">外观主题</span>
        <div class="range-capsule" role="group" aria-label="任务栏外观主题">
          {#each TASKBAR_THEMES as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={config.taskbar.theme === opt.key}
              aria-pressed={config.taskbar.theme === opt.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, taskbar: { ...config.taskbar, theme: opt.key } })}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">强调色</span>
        <div class="accent-swatches" role="group" aria-label="任务栏监控条强调色">
          {#each ACCENT_COLORS as color}
            <button
              type="button"
              class="accent-swatch"
              class:selected={config.taskbar.accent === color.key}
              style={`--swatch: ${color.hex}`}
              title={color.label}
              aria-label={`任务栏强调色 ${color.label}`}
              aria-pressed={config.taskbar.accent === color.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, taskbar: { ...config.taskbar, accent: color.key } })}
            ></button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">背景材质</span>
        <div class="range-capsule" role="group" aria-label="任务栏背景材质">
          {#each BACKDROP_OPTIONS as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={taskbarBackdrop === opt.key}
              aria-pressed={taskbarBackdrop === opt.key}
              disabled={controlsDisabled}
              onclick={() => setBackdrop('taskbar', opt.key)}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">圆角大小</span>
        {#if taskbarBackdrop !== 'none'}
          <div class="range-capsule" role="group" aria-label="任务栏监控条圆角档位">
            {#each BACKDROP_CORNER_OPTIONS as opt}
              <button
                type="button"
                class="range-btn"
                class:selected={backdropCornerBucket(config.taskbar.cornerRadius ?? 9) === opt.value}
                aria-pressed={backdropCornerBucket(config.taskbar.cornerRadius ?? 9) === opt.value}
                disabled={controlsDisabled}
                onclick={() =>
                  void persist({
                    ...config,
                    taskbar: { ...config.taskbar, cornerRadius: opt.value },
                  })}
              >{opt.label}</button>
            {/each}
          </div>
        {:else}
          <div class="widget-slider">
            <input
              type="range"
              min="0"
              max="20"
              step="1"
              aria-label="任务栏监控条圆角大小"
              disabled={controlsDisabled}
              bind:value={config.taskbar.cornerRadius}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{config.taskbar.cornerRadius ?? 9}px</span>
          </div>
        {/if}
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">缩放与透明度</span>
        <div class="widget-dual-sliders">
          <label class="widget-slider">
            <span class="slider-tag">缩放</span>
            <input
              type="range"
              min="0.8"
              max="1.3"
              step="0.05"
              aria-label="任务栏监控条缩放大小"
              disabled={controlsDisabled}
              bind:value={config.taskbar.scale}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{Math.round((config.taskbar.scale ?? 1) * 100)}%</span>
          </label>
          <label class="widget-slider">
            <span class="slider-tag">不透明</span>
            <input
              type="range"
              min="0.4"
              max="1"
              step="0.02"
              aria-label="任务栏监控条不透明度"
              disabled={controlsDisabled}
              bind:value={config.taskbar.opacity}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{Math.round(config.taskbar.opacity * 100)}%</span>
          </label>
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">垂直偏移</span>
        <div class="widget-slider">
          <input
            type="range"
            min="-24"
            max="24"
            step="1"
            aria-label="任务栏垂直偏移"
            disabled={controlsDisabled}
            bind:value={config.taskbar.offsetY}
            onchange={() => void persist(config)}
          />
          <span class="slider-val">{config.taskbar.offsetY ?? 0}px</span>
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">单击动作</span>
        <div class="range-capsule" role="group" aria-label="任务栏单击动作">
          {#each TASKBAR_CLICK_ACTIONS as act}
            <button
              type="button"
              class="range-btn"
              class:selected={config.taskbar.clickAction === act.key}
              aria-pressed={config.taskbar.clickAction === act.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, taskbar: { ...config.taskbar, clickAction: act.key } })}
            >{act.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-toggle-grid">
        <div class="widget-toggle-item">
          <span>显示标签</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="任务栏显示标签"
            aria-checked={config.taskbar.showLabels}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                taskbar: { ...config.taskbar, showLabels: !config.taskbar.showLabels },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>显示圆点</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="任务栏显示圆点"
            aria-checked={config.taskbar.showDots}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                taskbar: { ...config.taskbar, showDots: !config.taskbar.showDots },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>显示边框</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="任务栏显示边框"
            aria-checked={config.taskbar.showBorder}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                taskbar: { ...config.taskbar, showBorder: !config.taskbar.showBorder },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>全屏隐藏</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="全屏自动隐藏"
            aria-checked={config.taskbar.autoHideFullscreen}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                taskbar: { ...config.taskbar, autoHideFullscreen: !config.taskbar.autoHideFullscreen },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>嵌入任务栏（仅 Win10）</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="嵌入任务栏（仅 Win10）"
            aria-checked={Boolean(config.taskbar.embedInTaskbar)}
            disabled={controlsDisabled}
            onclick={() => {
              const nextEmbed = !config.taskbar.embedInTaskbar;
              void persist(
                {
                  ...config,
                  taskbar: {
                    ...config.taskbar,
                    embedInTaskbar: nextEmbed,
                    embedGdiChild: nextEmbed ? Boolean(config.taskbar.embedGdiChild) : false,
                  },
                },
                nextEmbed
                  ? '已开启嵌入模式（Win11 将自动保持安全悬浮）'
                  : '已切换回安全悬浮模式'
              );
            }}
          ><span></span></button>
        </div>
      </div>
    </div>
  {:else}
    <div id="widget-panel-floating" class="widget-detail-panel" role="tabpanel">
      <div class="widget-pref-row">
        <span class="widget-pref-label">布局模式</span>
        <div class="range-capsule" role="group" aria-label="悬浮面板布局模式">
          {#each FLOATING_LAYOUTS as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={config.floating.layout === opt.key}
              aria-pressed={config.floating.layout === opt.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, floating: { ...config.floating, layout: opt.key } })}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row widget-pref-row-stack">
        <span class="widget-pref-label">显示指标</span>
        <div class="widget-chips" role="group" aria-label="悬浮面板监控指标">
          {#each FLOATING_METRICS as item}
            <button
              type="button"
              class="widget-chip"
              class:selected={config.floating.metrics.includes(item.key)}
              aria-pressed={config.floating.metrics.includes(item.key)}
              disabled={controlsDisabled}
              onclick={() => toggleMetric('floating', item.key)}
            >{item.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">外观主题</span>
        <div class="range-capsule" role="group" aria-label="悬浮面板外观主题">
          {#each FLOATING_THEMES as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={config.floating.theme === opt.key}
              aria-pressed={config.floating.theme === opt.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, floating: { ...config.floating, theme: opt.key } })}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">自定义标题</span>
        <input
          type="text"
          class="widget-text-input"
          maxlength="24"
          placeholder="TokenScope"
          aria-label="悬浮面板自定义标题"
          disabled={controlsDisabled}
          bind:value={config.floating.title}
          onchange={() => void persist(config)}
        />
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">强调色</span>
        <div class="accent-swatches" role="group" aria-label="悬浮面板强调色">
          {#each ACCENT_COLORS as color}
            <button
              type="button"
              class="accent-swatch"
              class:selected={config.floating.accent === color.key}
              style={`--swatch: ${color.hex}`}
              title={color.label}
              aria-label={`悬浮面板强调色 ${color.label}`}
              aria-pressed={config.floating.accent === color.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, floating: { ...config.floating, accent: color.key } })}
            ></button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">背景材质</span>
        <div class="range-capsule" role="group" aria-label="悬浮面板背景材质">
          {#each BACKDROP_OPTIONS as opt}
            <button
              type="button"
              class="range-btn"
              class:selected={floatingBackdrop === opt.key}
              aria-pressed={floatingBackdrop === opt.key}
              disabled={controlsDisabled}
              onclick={() => setBackdrop('floating', opt.key)}
            >{opt.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">圆角大小</span>
        {#if floatingBackdrop !== 'none'}
          <div class="range-capsule" role="group" aria-label="悬浮面板圆角档位">
            {#each BACKDROP_CORNER_OPTIONS as opt}
              <button
                type="button"
                class="range-btn"
                class:selected={backdropCornerBucket(config.floating.cornerRadius ?? 14) === opt.value}
                aria-pressed={backdropCornerBucket(config.floating.cornerRadius ?? 14) === opt.value}
                disabled={controlsDisabled}
                onclick={() =>
                  void persist({
                    ...config,
                    floating: { ...config.floating, cornerRadius: opt.value },
                  })}
              >{opt.label}</button>
            {/each}
          </div>
        {:else}
          <div class="widget-slider">
            <input
              type="range"
              min="0"
              max="24"
              step="1"
              aria-label="悬浮面板圆角大小"
              disabled={controlsDisabled}
              bind:value={config.floating.cornerRadius}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{config.floating.cornerRadius ?? 14}px</span>
          </div>
        {/if}
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">缩放与透明度</span>
        <div class="widget-dual-sliders">
          <label class="widget-slider">
            <span class="slider-tag">缩放</span>
            <input
              type="range"
              min="0.75"
              max="1.6"
              step="0.05"
              aria-label="悬浮面板缩放大小"
              disabled={controlsDisabled}
              bind:value={config.floating.scale}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{Math.round((config.floating.scale ?? 1) * 100)}%</span>
          </label>
          <label class="widget-slider">
            <span class="slider-tag">不透明</span>
            <input
              type="range"
              min="0.4"
              max="1"
              step="0.02"
              aria-label="悬浮面板不透明度"
              disabled={controlsDisabled}
              bind:value={config.floating.opacity}
              onchange={() => void persist(config)}
            />
            <span class="slider-val">{Math.round(config.floating.opacity * 100)}%</span>
          </label>
        </div>
      </div>

      <div class="widget-pref-row">
        <span class="widget-pref-label">双击动作</span>
        <div class="range-capsule" role="group" aria-label="悬浮面板双击动作">
          {#each FLOATING_CLICK_ACTIONS as act}
            <button
              type="button"
              class="range-btn"
              class:selected={config.floating.clickAction === act.key}
              aria-pressed={config.floating.clickAction === act.key}
              disabled={controlsDisabled}
              onclick={() => void persist({ ...config, floating: { ...config.floating, clickAction: act.key } })}
            >{act.label}</button>
          {/each}
        </div>
      </div>

      <div class="widget-toggle-grid">
        <div class="widget-toggle-item">
          <span>显示标题</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="悬浮面板显示标题"
            aria-checked={config.floating.showHeader}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, showHeader: !config.floating.showHeader },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>显示边框</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="悬浮面板显示边框"
            aria-checked={config.floating.showBorder}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, showBorder: !config.floating.showBorder },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>显示阴影</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="悬浮面板显示阴影"
            aria-checked={config.floating.showShadow}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, showShadow: !config.floating.showShadow },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>边缘吸附</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="边缘吸附"
            aria-checked={config.floating.snapToEdges}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, snapToEdges: !config.floating.snapToEdges },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>全屏隐藏</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="悬浮面板全屏自动隐藏"
            aria-checked={config.floating.autoHideFullscreen}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, autoHideFullscreen: !config.floating.autoHideFullscreen },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>始终置顶</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="始终置顶"
            aria-checked={config.floating.alwaysOnTop}
            disabled={controlsDisabled}
            onclick={() => {
              const nextTop = !config.floating.alwaysOnTop;
              void persist({
                ...config,
                floating: {
                  ...config.floating,
                  alwaysOnTop: nextTop,
                  pinToDesktop: nextTop ? false : config.floating.pinToDesktop,
                },
              });
            }}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item" title="固定在桌面层，Win+D 显示桌面时不会隐藏">
          <span>固定在桌面</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="固定在桌面"
            aria-checked={Boolean(config.floating.pinToDesktop)}
            disabled={controlsDisabled}
            onclick={() => {
              const nextPin = !config.floating.pinToDesktop;
              void persist(
                {
                  ...config,
                  floating: {
                    ...config.floating,
                    pinToDesktop: nextPin,
                    alwaysOnTop: nextPin ? false : config.floating.alwaysOnTop,
                  },
                },
                nextPin ? '已固定在桌面（Win+D 不会隐藏）' : '已取消固定在桌面'
              );
            }}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>锁定位置</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="锁定位置"
            aria-checked={config.floating.locked}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, locked: !config.floating.locked },
              })}
          ><span></span></button>
        </div>
        <div class="widget-toggle-item">
          <span>鼠标穿透</span>
          <button
            type="button"
            class="widget-switch"
            role="switch"
            aria-label="鼠标穿透"
            aria-checked={config.floating.clickThrough}
            disabled={controlsDisabled}
            onclick={() =>
              void persist({
                ...config,
                floating: { ...config.floating, clickThrough: !config.floating.clickThrough },
              })}
          ><span></span></button>
        </div>
      </div>

      <div class="widget-footer-actions">
        <button
          type="button"
          class="btn-secondary btn-sm"
          disabled={controlsDisabled}
          onclick={() => void handleResetPosition()}
        >重置位置</button>
      </div>
    </div>
  {/if}

  <OperationToast message={toastMessage} revision={toastRev} {error} />
</section>

<style>
  .settings-section {
    scroll-margin-top: 14px;
  }

  .widget-section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 14px;
  }

  .widget-section-head h2 {
    margin: 0;
    font-size: 0.875rem;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .widget-panel-tools {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .widget-inline-setting {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 0.71875rem;
    color: var(--text-secondary);
  }

  .widget-selector-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    margin-bottom: 14px;
  }

  .widget-selector-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    transition: border-color 150ms ease, background-color 150ms ease;
  }

  .widget-selector-card:hover {
    border-color: var(--border-strong);
  }

  .widget-selector-card.selected {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
  }

  .widget-selector-trigger {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 0;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }

  .widget-selector-trigger:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .widget-selector-title {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .widget-selector-title strong {
    font-size: 0.78125rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .widget-selector-card.selected .widget-selector-title strong {
    color: var(--brand-primary);
  }

  .widget-selector-trigger small {
    font-size: 0.6875rem;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .widget-mode-badge {
    display: inline-block;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-card);
    color: var(--text-secondary);
    font-size: 0.65625rem;
    font-weight: 500;
  }

  .widget-detail-panel {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }

  .widget-pref-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 0.75rem;
    color: var(--text-secondary);
    flex-wrap: wrap;
  }

  .widget-pref-row-stack {
    align-items: flex-start;
  }

  .widget-pref-label {
    color: var(--text-primary);
    font-size: 0.75rem;
    font-weight: 500;
    flex-shrink: 0;
  }

  .widget-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    flex: 1;
    justify-content: flex-end;
  }

  .widget-chip {
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 0.71875rem;
    cursor: pointer;
    transition: border-color 150ms ease, background-color 150ms ease, color 150ms ease;
  }

  .widget-chip:hover:not(:disabled) {
    border-color: var(--brand-border);
    color: var(--text-primary);
  }

  .widget-chip.selected {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-primary);
    font-weight: 600;
  }

  .widget-chip:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .widget-dual-sliders {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
  }

  .widget-slider {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 170px;
  }

  .slider-tag {
    font-size: 0.6875rem;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .widget-slider input[type='range'] {
    flex: 1;
    min-width: 96px;
    accent-color: var(--brand-primary);
  }

  .slider-val {
    min-width: 38px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    font-size: 0.71875rem;
    color: var(--text-primary);
  }

  .widget-toggle-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px 12px;
    padding-top: 12px;
  }

  .widget-toggle-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 11px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    font-size: 0.75rem;
    color: var(--text-secondary);
  }

  .widget-footer-actions {
    display: flex;
    justify-content: flex-end;
    padding-top: 12px;
  }

  .widget-switch {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    width: 38px;
    height: 22px;
    padding: 2px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--bg-card);
    cursor: pointer;
    transition: border-color 150ms ease, background-color 150ms ease;
  }

  .widget-switch span {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--text-muted);
    transition: transform 150ms ease, background-color 150ms ease;
  }

  .widget-switch[aria-checked='true'] {
    border-color: var(--brand-strong);
    background: var(--brand-strong);
  }

  .widget-switch[aria-checked='true'] span {
    background: #fff;
    transform: translateX(16px);
  }

  .widget-switch:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 2px;
  }

  .widget-switch:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  @media (prefers-reduced-motion: reduce) {
    .widget-switch,
    .widget-switch span,
    .widget-selector-card,
    .widget-chip {
      transition: none;
    }
  }

  .widget-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .widget-alert-pill {
    padding: 3px 8px;
    border-radius: 999px;
    border: 1px solid var(--color-estimated-border);
    background: var(--color-estimated-bg);
    color: var(--color-estimated);
    font-size: 0.6875rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }

  .accent-swatches {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .accent-swatch {
    width: 20px;
    height: 20px;
    border-radius: 999px;
    border: 2px solid transparent;
    background: var(--swatch);
    cursor: pointer;
    padding: 0;
    transition: transform 140ms ease, box-shadow 140ms ease;
  }

  .accent-swatch.selected {
    transform: scale(1.1);
    border-color: var(--bg-card);
    box-shadow: 0 0 0 2px var(--swatch);
  }

  .accent-swatch:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .widget-text-input {
    width: 200px;
    padding: 5px 10px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-primary);
    font-size: 0.75rem;
    outline: none;
  }

  .widget-text-input:focus {
    border-color: var(--brand-primary);
    background: var(--bg-card);
  }

  .widget-text-input:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  @media (max-width: 680px) {
    .widget-selector-grid,
    .widget-toggle-grid {
      grid-template-columns: 1fr;
    }

    .widget-chips {
      justify-content: flex-start;
    }
  }
</style>
