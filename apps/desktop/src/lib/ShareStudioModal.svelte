<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { getDashboardSnapshot, isTauriRuntime, saveShareImage } from './api';
  import { resolveBillingCycle } from './billingCycle';
  import { formatCompactTokens, type DeviceScope } from './dashboardView';
  import { displayCurrency } from './displayCurrency';
  import { heatmapConfig } from './heatmapConfig';
  import { icons } from './icons';
  import { maskDeviceName, privacyMode } from './privacyMode';
  import {
    buildShareCardData,
    DEFAULT_SHARE_CONFIG,
    SHARE_LAYOUT_META,
    SHARE_THEME_META,
    suggestShareTitle,
    type ShareCardConfig,
    type ShareRangePreset,
  } from './shareAnalytics';
  import {
    exportCanvasPng,
    renderShareCardToCanvas,
    SHARE_CARD_SCALE,
    SHARE_CARD_WIDTH,
  } from './shareCardRenderer';
  import type { DashboardRange, DashboardSnapshot, RemoteDevice } from './types';

  interface Props {
    snapshot: DashboardSnapshot;
    heatmapSnapshot?: DashboardSnapshot | null;
    deviceScope: DeviceScope;
    remoteDevices?: RemoteDevice[];
    initialRange: DashboardRange;
    initialCustomStart?: string;
    initialCustomEnd?: string;
    todayIso: string;
    billingCycleDay?: number;
    onClose: () => void;
  }

  let {
    snapshot,
    heatmapSnapshot = null,
    deviceScope,
    remoteDevices = [],
    initialRange,
    initialCustomStart = '',
    initialCustomEnd = '',
    todayIso,
    billingCycleDay = 1,
    onClose,
  }: Props = $props();

  const CONFIG_STORAGE_KEY = 'tokenscope:share-config:v1';

  function loadStoredConfig(): ShareCardConfig {
    try {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(CONFIG_STORAGE_KEY) : null;
      if (!raw) return { ...DEFAULT_SHARE_CONFIG, privacyMask: $privacyMode };
      const parsed = JSON.parse(raw) as Partial<ShareCardConfig>;
      return {
        ...DEFAULT_SHARE_CONFIG,
        ...parsed,
        privacyMask: typeof parsed.privacyMask === 'boolean' ? parsed.privacyMask : $privacyMode,
        topLimit: parsed.topLimit === 3 ? 3 : 5,
      };
    } catch {
      return { ...DEFAULT_SHARE_CONFIG, privacyMask: $privacyMode };
    }
  }

  function resolveInitialPreset(): ShareRangePreset {
    if (initialRange === 'today' || initialRange === '7d' || initialRange === '30d' || initialRange === 'all') {
      return initialRange;
    }
    return 'custom';
  }

  const initialPreset = resolveInitialPreset();
  let config = $state<ShareCardConfig>({
    ...loadStoredConfig(),
    title: suggestShareTitle(initialPreset),
  });
  let titleEditedManually = $state(false);
  let selectedPreset = $state<ShareRangePreset>(initialPreset);
  let customStart = $state(initialCustomStart || todayIso);
  let customEnd = $state(initialCustomEnd || todayIso);
  let selectedDeviceScope = $state<DeviceScope>(deviceScope);

  // Cache snapshots fetched within this modal session by request key.
  let snapshotCache = $state<Record<string, DashboardSnapshot>>({});
  let loadingRange = $state(false);
  let rangeError = $state('');
  let fetchSequence = 0;

  // Preview canvas + exported PNG assets kept warm for instant clipboard copy.
  let previewCanvas = $state<HTMLCanvasElement | null>(null);
  let cachedBlob = $state<Blob | null>(null);
  let cachedBase64 = $state('');
  let renderedSize = $state<{ width: number; height: number }>({ width: SHARE_CARD_WIDTH, height: 680 });
  let renderSeq = 0;

  let copying = $state(false);
  let saving = $state(false);
  let previewFit = $state<'width' | 'contain'>('width');
  let actionFeedback = $state('');
  let actionError = $state('');
  let feedbackTimer: ReturnType<typeof setTimeout> | undefined;

  function requestCacheKey(range: DashboardRange, start: string, end: string): string {
    return range === 'custom' ? `custom:${start}:${end}` : range;
  }

  function resolveQueryTarget(): { range: DashboardRange; start: string; end: string } {
    if (selectedPreset === 'billingCycle') {
      const cycle = resolveBillingCycle(todayIso, billingCycleDay);
      return { range: 'custom', start: cycle.startDate, end: cycle.endDate };
    }
    if (selectedPreset === 'custom') {
      const start = customStart || todayIso;
      const end = customEnd && customEnd >= start ? customEnd : start;
      return { range: 'custom', start, end };
    }
    return { range: selectedPreset, start: '', end: '' };
  }

  const queryTarget = $derived(resolveQueryTarget());

  const activeSnapshot = $derived.by(() => {
    const target = queryTarget;
    const key = requestCacheKey(target.range, target.start, target.end);
    if (snapshotCache[key]) return snapshotCache[key];
    if (
      target.range === snapshot.range &&
      (target.range !== 'custom' || (target.start === initialCustomStart && target.end === initialCustomEnd))
    ) {
      return snapshot;
    }
    return snapshot;
  });

  const activeHeatmapSnapshot = $derived.by(() => {
    if (snapshotCache['all']) return snapshotCache['all'];
    if (heatmapSnapshot) return heatmapSnapshot;
    if (snapshot.range === 'all') return snapshot;
    return null;
  });

  const hasMultiDevice = $derived(
    (activeSnapshot.remote_by_device?.some((d) => d.total_tokens > 0) ?? false) ||
      remoteDevices.length > 0,
  );

  const selectableRemotes = $derived.by(() => {
    const map = new Map<string, string>();
    for (const dev of remoteDevices) {
      map.set(dev.device_id, dev.display_name);
    }
    for (const item of activeSnapshot.remote_by_device ?? []) {
      if (!map.has(item.owner_device_id)) {
        map.set(item.owner_device_id, `设备 ${item.owner_device_id.slice(-6)}`);
      }
    }
    return Array.from(map.entries()).map(([device_id, display_name]) => ({ device_id, display_name }));
  });

  const shareData = $derived.by(() =>
    buildShareCardData({
      snapshot: activeSnapshot,
      heatmapSnapshot: activeHeatmapSnapshot,
      deviceScope: selectedDeviceScope,
      remoteDevices,
      range: queryTarget.range,
      customStart: queryTarget.start,
      customEnd: queryTarget.end,
      todayIso,
      currency: $displayCurrency,
      heatmapConfig: $heatmapConfig,
      config,
    }),
  );

  function persistConfig() {
    try {
      if (typeof localStorage === 'undefined') return;
      const toStore = {
        ...config,
        // Title follows preset dynamically unless customized during session
      };
      localStorage.setItem(CONFIG_STORAGE_KEY, JSON.stringify(toStore));
    } catch {
      // Ignore storage quota errors
    }
  }

  function showSuccess(msg: string) {
    actionError = '';
    actionFeedback = msg;
    if (feedbackTimer !== undefined) clearTimeout(feedbackTimer);
    feedbackTimer = setTimeout(() => {
      actionFeedback = '';
      feedbackTimer = undefined;
    }, 2600);
  }

  async function ensureRangeSnapshotLoaded(target: { range: DashboardRange; start: string; end: string }) {
    const key = requestCacheKey(target.range, target.start, target.end);
    const matchesInitial =
      target.range === snapshot.range &&
      (target.range !== 'custom' || (target.start === initialCustomStart && target.end === initialCustomEnd));

    if (matchesInitial) {
      snapshotCache = { ...snapshotCache, [key]: snapshot };
      rangeError = '';
      return;
    }
    if (snapshotCache[key] || !isTauriRuntime()) {
      rangeError = '';
      return;
    }

    const seq = ++fetchSequence;
    loadingRange = true;
    rangeError = '';
    try {
      const next = await getDashboardSnapshot(
        target.range,
        0,
        target.range === 'custom' ? target.start : undefined,
        target.range === 'custom' ? target.end : undefined,
        false,
      );
      if (seq !== fetchSequence) return;
      snapshotCache = { ...snapshotCache, [key]: next };
    } catch (error) {
      if (seq !== fetchSequence) return;
      rangeError = `拉取该时段数据失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
      if (seq === fetchSequence) loadingRange = false;
    }
  }

  async function ensureAllHeatmapLoaded() {
    if (config.trendMode !== 'heatmap') return;
    if (activeHeatmapSnapshot || !isTauriRuntime()) return;
    try {
      const allSnap = await getDashboardSnapshot('all', 0, undefined, undefined, false);
      snapshotCache = { ...snapshotCache, all: allSnap };
    } catch {
      // Fallback gracefully to active snapshot daily array.
    }
  }

  function handleSelectPreset(preset: ShareRangePreset) {
    selectedPreset = preset;
    if (!titleEditedManually) {
      config.title = suggestShareTitle(preset);
    }
    if (preset === 'custom') {
      if (!customStart) customStart = todayIso;
      if (!customEnd) customEnd = todayIso;
    }
    const target = resolveQueryTarget();
    void ensureRangeSnapshotLoaded(target);
  }

  function handleApplyCustomDates() {
    if (!customStart) customStart = todayIso;
    if (!customEnd || customEnd < customStart) customEnd = customStart;
    void ensureRangeSnapshotLoaded(resolveQueryTarget());
  }

  $effect(() => {
    persistConfig();
  });

  $effect(() => {
    if (config.trendMode === 'heatmap') {
      void ensureAllHeatmapLoaded();
    }
  });

  $effect(() => {
    const canvas = previewCanvas;
    const data = shareData;
    const theme = config.theme;
    const layout = config.layout;
    if (!canvas) return;

    const seq = ++renderSeq;
    const size = renderShareCardToCanvas(canvas, data, theme, SHARE_CARD_SCALE, layout);
    renderedSize = size;

    void exportCanvasPng(canvas)
      .then((assets) => {
        if (seq !== renderSeq) return;
        cachedBlob = assets.blob;
        cachedBase64 = assets.base64;
      })
      .catch(() => {
        // Canvas may be unimplemented in test environments without 2d context
      });
  });

  async function handleCopyImage() {
    if (copying || !previewCanvas) return;
    copying = true;
    actionError = '';
    try {
      let blob = cachedBlob;
      if (!blob) {
        const assets = await exportCanvasPng(previewCanvas);
        blob = assets.blob;
        cachedBlob = assets.blob;
        cachedBase64 = assets.base64;
      }
      if (
        typeof navigator === 'undefined' ||
        !navigator.clipboard?.write ||
        typeof ClipboardItem === 'undefined'
      ) {
        throw new Error('当前环境不支持剪贴板图片写入，请点击「保存 PNG」');
      }
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
      showSuccess('已复制高清图片，可直接粘贴发送给朋友');
    } catch (error) {
      actionError =
        error instanceof Error && error.message.includes('保存 PNG')
          ? error.message
          : `复制图片失败，可改用「保存 PNG」（${error instanceof Error ? error.message : String(error)}）`;
    } finally {
      copying = false;
    }
  }

  async function handleSavePng() {
    if (saving || !previewCanvas) return;
    saving = true;
    actionError = '';
    try {
      let base64 = cachedBase64;
      if (!base64) {
        const assets = await exportCanvasPng(previewCanvas);
        base64 = assets.base64;
        cachedBlob = assets.blob;
        cachedBase64 = assets.base64;
      }
      const dateTag = shareData.generatedDateLabel || todayIso || 'today';
      const filename = `tokenscope-share-${selectedPreset}-${dateTag}.png`;
      const res = await saveShareImage(filename, base64);
      showSuccess(`已保存至 ${res.path}`);
    } catch (error) {
      actionError = `保存图片失败：${error instanceof Error ? error.message : String(error)}`;
    } finally {
      saving = false;
    }
  }

  onMount(async () => {
    await tick();
    const key = requestCacheKey(queryTarget.range, queryTarget.start, queryTarget.end);
    snapshotCache = { ...snapshotCache, [key]: snapshot };
    if (heatmapSnapshot) {
      snapshotCache = { ...snapshotCache, all: heatmapSnapshot };
    } else if (config.trendMode === 'heatmap') {
      void ensureAllHeatmapLoaded();
    }
  });

  onDestroy(() => {
    if (feedbackTimer !== undefined) clearTimeout(feedbackTimer);
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    }
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="share-modal-backdrop"
  onmousedown={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
>
  <div
    class="share-modal-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="share-studio-title"
  >
    <header class="share-modal-head">
      <div class="share-modal-title-wrap">
        <span class="share-modal-icon" aria-hidden="true">{@html icons.share}</span>
        <div>
          <h2 id="share-studio-title">生成分享图</h2>
          <p class="share-modal-sub">分析指定数据并排版为高清战报长图，一键复制或保存发送</p>
        </div>
      </div>
      <button type="button" class="icon-btn" aria-label="关闭分享窗口" onclick={onClose}>
        {@html icons.close}
      </button>
    </header>

    <div class="share-studio-body">
      <!-- Left: Controls & Data Analysis Config -->
      <aside class="share-controls-pane" aria-label="分享图配置">
        <section class="share-ctrl-group">
          <div class="share-ctrl-head">
            <span>统计时间范围</span>
            {#if loadingRange}
              <span class="share-loading-pill">分析中…</span>
            {/if}
          </div>
          <div class="share-chip-grid" role="group" aria-label="选择分享时间范围">
            {#each [
              { id: 'today', label: '今天' },
              { id: '7d', label: '近 7 天' },
              { id: '30d', label: '近 30 天' },
              { id: 'billingCycle', label: '本账单周期' },
              { id: 'all', label: '全部历史' },
              { id: 'custom', label: '自定义' },
            ] as opt (opt.id)}
              <button
                type="button"
                class="share-chip"
                class:active={selectedPreset === opt.id}
                aria-pressed={selectedPreset === opt.id}
                onclick={() => handleSelectPreset(opt.id as ShareRangePreset)}
              >
                {opt.label}
              </button>
            {/each}
          </div>

          {#if selectedPreset === 'custom'}
            <div class="share-custom-dates">
              <input
                type="date"
                aria-label="分享开始日期"
                max={todayIso || undefined}
                bind:value={customStart}
              />
              <span>至</span>
              <input
                type="date"
                aria-label="分享结束日期"
                min={customStart || undefined}
                max={todayIso || undefined}
                bind:value={customEnd}
              />
              <button type="button" class="btn-secondary btn-sm" onclick={handleApplyCustomDates}>
                应用
              </button>
            </div>
          {/if}

          {#if rangeError}
            <p class="share-inline-error" role="alert">{rangeError}</p>
          {/if}
        </section>

        {#if hasMultiDevice}
          <section class="share-ctrl-group">
            <div class="share-ctrl-head"><span>统计设备范围</span></div>
            <div class="share-chip-grid" role="group" aria-label="选择统计设备">
              <button
                type="button"
                class="share-chip"
                class:active={selectedDeviceScope === 'all'}
                onclick={() => (selectedDeviceScope = 'all')}
              >
                全部设备
              </button>
              <button
                type="button"
                class="share-chip"
                class:active={selectedDeviceScope === 'local'}
                onclick={() => (selectedDeviceScope = 'local')}
              >
                仅本机
              </button>
              {#each selectableRemotes as rDev (rDev.device_id)}
                <button
                  type="button"
                  class="share-chip"
                  class:active={selectedDeviceScope === rDev.device_id}
                  onclick={() => (selectedDeviceScope = rDev.device_id)}
                >
                  {config.privacyMask ? maskDeviceName(rDev.display_name, rDev.device_id, false) : rDev.display_name}
                </button>
              {/each}
            </div>
          </section>
        {/if}

        <section class="share-ctrl-group">
          <div class="share-ctrl-head"><span>排版样式</span></div>
          <div class="share-segmented" role="group" aria-label="选择排版样式">
            {#each SHARE_LAYOUT_META as item (item.id)}
              <button
                type="button"
                class="share-seg-btn"
                class:active={config.layout === item.id}
                aria-pressed={config.layout === item.id}
                title={item.hint}
                onclick={() => (config.layout = item.id)}
              >
                {item.label}
              </button>
            {/each}
          </div>
        </section>

        <section class="share-ctrl-group">
          <div class="share-ctrl-head"><span>海报视觉风格</span></div>
          <div class="share-theme-grid" role="group" aria-label="选择海报主题">
            {#each SHARE_THEME_META as item (item.id)}
              <button
                type="button"
                class="share-theme-btn"
                class:active={config.theme === item.id}
                aria-pressed={config.theme === item.id}
                aria-label={item.label}
                title={item.label}
                onclick={() => (config.theme = item.id)}
              >
                <span
                  class="theme-swatch"
                  style={`background: ${item.previewBg}; border-color: ${item.previewAccent};`}
                >
                  <span class="theme-swatch-dot" style={`background: ${item.previewAccent};`}></span>
                </span>
                <span>{item.shortLabel}</span>
              </button>
            {/each}
          </div>
        </section>

        <section class="share-ctrl-group">
          <div class="share-ctrl-head">
            <span>趋势图样式</span>
          </div>
          <div class="share-segmented" role="group" aria-label="选择趋势图样式">
            {#each [
              { id: 'heatmap', label: '热力图' },
              { id: 'curve', label: '每日曲线' },
              { id: 'none', label: '隐藏' },
            ] as mode (mode.id)}
              <button
                type="button"
                class="share-seg-btn"
                class:active={config.trendMode === mode.id}
                aria-pressed={config.trendMode === mode.id}
                onclick={() => (config.trendMode = mode.id as ShareCardConfig['trendMode'])}
              >
                {mode.label}
              </button>
            {/each}
          </div>
        </section>

        <section class="share-ctrl-group">
          <div class="share-ctrl-head">
            <span>分析模块</span>
            <div class="share-limit-pills" role="group" aria-label="排行展示条数">
              <button
                type="button"
                class="limit-pill"
                class:active={config.topLimit === 3}
                onclick={() => (config.topLimit = 3)}
              >Top 3</button>
              <button
                type="button"
                class="limit-pill"
                class:active={config.topLimit === 5}
                onclick={() => (config.topLimit = 5)}
              >Top 5</button>
            </div>
          </div>
          <div class="share-toggle-grid">
            <label class="share-check-pill" class:checked={config.showHeroMetrics}>
              <input type="checkbox" bind:checked={config.showHeroMetrics} />
              <span>核心用量总览</span>
            </label>
            <label class="share-check-pill" class:checked={config.showInsights}>
              <input type="checkbox" bind:checked={config.showInsights} />
              <span>活跃与连续天数</span>
            </label>
            <label class="share-check-pill" class:checked={config.showFunComparison}>
              <input type="checkbox" bind:checked={config.showFunComparison} />
              <span>趣味算力换算</span>
            </label>
            <label class="share-check-pill" class:checked={config.showModels}>
              <input type="checkbox" bind:checked={config.showModels} />
              <span>主力模型榜</span>
            </label>
            <label class="share-check-pill" class:checked={config.showTools}>
              <input type="checkbox" bind:checked={config.showTools} />
              <span>工具生态占比</span>
            </label>
            <label class="share-check-pill" class:checked={config.showProjects}>
              <input type="checkbox" bind:checked={config.showProjects} />
              <span>热门项目榜</span>
            </label>
            {#if hasMultiDevice}
              <label class="share-check-pill" class:checked={config.showDevices}>
                <input type="checkbox" bind:checked={config.showDevices} />
                <span>多设备分布</span>
              </label>
            {/if}
          </div>
        </section>

        <section class="share-ctrl-group">
          <div class="share-ctrl-head"><span>隐私与署名</span></div>
          <div class="share-toggle-grid">
            <label class="share-check-pill" class:checked={config.privacyMask}>
              <input type="checkbox" bind:checked={config.privacyMask} />
              <span>脱敏项目/设备名</span>
            </label>
            <label class="share-check-pill" class:checked={!config.showCost}>
              <input
                type="checkbox"
                checked={!config.showCost}
                onchange={(e) => (config.showCost = !(e.currentTarget as HTMLInputElement).checked)}
              />
              <span>隐藏费用金额</span>
            </label>
          </div>
          <div class="share-inputs">
            <input
              type="text"
              class="share-input"
              aria-label="海报主标题"
              placeholder="海报标题"
              maxlength="40"
              value={config.title}
              oninput={(e) => {
                titleEditedManually = true;
                config.title = (e.currentTarget as HTMLInputElement).value;
              }}
            />
            <input
              type="text"
              class="share-input"
              aria-label="底部署名"
              placeholder="底部署名（可选，如 @你的昵称）"
              maxlength="36"
              bind:value={config.authorNote}
            />
          </div>
        </section>
      </aside>

      <!-- Right: Live Poster Canvas Preview -->
      <div class="share-preview-stage">
        <div class="share-preview-scroll" class:fit-contain={previewFit === 'contain'}>
          <div
            class="share-canvas-frame"
            class:fit-contain={previewFit === 'contain'}
            class:is-bento={config.layout === 'bento'}
            class:is-compact={config.layout === 'compact'}
          >
            <canvas
              bind:this={previewCanvas}
              class="share-preview-canvas"
              aria-label={`分享图实时预览：${shareData.title}，共 ${formatCompactTokens(shareData.totals.totalTokens)} Token`}
            ></canvas>
          </div>
        </div>

        <footer class="share-modal-foot">
          <div class="share-foot-status">
            <div class="share-fit-switch" role="group" aria-label="预览缩放模式">
              <button
                type="button"
                class="fit-pill"
                class:active={previewFit === 'width'}
                aria-pressed={previewFit === 'width'}
                onclick={() => (previewFit = 'width')}
              >适宽</button>
              <button
                type="button"
                class="fit-pill"
                class:active={previewFit === 'contain'}
                aria-pressed={previewFit === 'contain'}
                onclick={() => (previewFit = 'contain')}
              >全览</button>
            </div>
            {#if actionError}
              <span class="share-status-err" role="alert">{actionError}</span>
            {:else if actionFeedback}
              <span class="share-status-ok" role="status">{@html icons.check} {actionFeedback}</span>
            {:else}
              <span class="share-status-meta tabular">
                {renderedSize.width * SHARE_CARD_SCALE} × {renderedSize.height * SHARE_CARD_SCALE} px · 高清 PNG
              </span>
            {/if}
          </div>

          <div class="share-foot-actions">
            <button
              type="button"
              class="btn-secondary"
              disabled={saving || loadingRange}
              onclick={() => void handleSavePng()}
            >
              {@html icons.download}
              <span>{saving ? '保存中…' : '保存 PNG'}</span>
            </button>
            <button
              type="button"
              class="btn-primary"
              disabled={copying || loadingRange}
              onclick={() => void handleCopyImage()}
            >
              {@html icons.copy}
              <span>{copying ? '复制中…' : '复制图片'}</span>
            </button>
          </div>
        </footer>
      </div>
    </div>
  </div>
</div>

<style>
  .share-modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1200;
    background: rgba(5, 7, 12, 0.62);
    backdrop-filter: blur(5px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 18px;
  }

  .share-modal-card {
    width: min(1140px, 100%);
    height: min(92vh, 840px);
    background: var(--bg-card);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .share-modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .share-modal-title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .share-modal-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    background: var(--brand-subtle);
    color: var(--brand-primary);
    flex-shrink: 0;
  }

  .share-modal-icon :global(svg) {
    width: 15px;
    height: 15px;
  }

  .share-modal-head h2 {
    margin: 0;
    font-size: 0.9375rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .share-modal-sub {
    margin: 1px 0 0;
    font-size: 0.71875rem;
    color: var(--text-muted);
  }

  .share-studio-body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 332px minmax(0, 1fr);
  }

  .share-controls-pane {
    overflow-y: auto;
    padding: 10px 13px 12px;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-sidebar);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .share-ctrl-group {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .share-ctrl-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 0.71875rem;
    font-weight: 700;
    color: var(--text-secondary);
  }

  .share-loading-pill {
    font-size: 0.65625rem;
    font-weight: 600;
    color: var(--brand-primary);
    background: var(--brand-subtle);
    padding: 2px 7px;
    border-radius: var(--radius-pill);
  }

  .share-chip-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .share-chip {
    padding: 4px 9px;
    border-radius: var(--radius-sm);
    font-size: 0.71875rem;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .share-chip:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .share-chip.active {
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    color: var(--brand-primary);
    font-weight: 600;
  }

  .share-custom-dates {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .share-custom-dates input[type='date'] {
    flex: 1;
    min-width: 108px;
    height: 28px;
    padding: 0 6px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--border-input);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 0.71875rem;
  }

  .share-custom-dates span {
    font-size: 0.71875rem;
    color: var(--text-muted);
  }

  .share-inline-error {
    margin: 0;
    font-size: 0.6875rem;
    color: var(--color-danger);
  }

  .share-theme-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 5px;
  }

  .share-theme-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 5px 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-card);
    font-size: 0.71875rem;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .share-theme-btn:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .share-theme-btn.active {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-primary);
    font-weight: 600;
  }

  .theme-swatch {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    border: 1.5px solid;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .theme-swatch-dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
  }

  .share-segmented {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 3px;
    padding: 3px;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }

  .share-seg-btn {
    padding: 4px 6px;
    border-radius: var(--radius-xs);
    font-size: 0.71875rem;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .share-seg-btn.active {
    background: var(--brand-subtle);
    color: var(--brand-primary);
    font-weight: 600;
  }

  .share-limit-pills {
    display: inline-flex;
    gap: 3px;
  }

  .limit-pill {
    padding: 2px 7px;
    border-radius: var(--radius-xs);
    font-size: 0.65625rem;
    font-weight: 600;
    color: var(--text-muted);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
  }

  .limit-pill.active {
    color: var(--brand-primary);
    border-color: var(--brand-border);
    background: var(--brand-subtle);
  }

  .share-toggle-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .share-check-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-card);
    font-size: 0.71875rem;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .share-check-pill input {
    margin: 0;
    accent-color: var(--brand-strong);
  }

  .share-check-pill.checked {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--text-primary);
    font-weight: 500;
  }

  .share-inputs {
    display: grid;
    grid-template-columns: 1.15fr 0.85fr;
    gap: 6px;
  }

  .share-input {
    width: 100%;
    height: 28px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-input);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 0.71875rem;
  }

  .share-preview-stage {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-canvas);
  }

  .share-preview-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px;
    display: flex;
    justify-content: center;
    align-items: flex-start;
  }

  .share-preview-scroll.fit-contain {
    overflow: hidden;
    align-items: center;
  }

  .share-canvas-frame {
    width: min(560px, 100%);
    border-radius: 16px;
    overflow: hidden;
    box-shadow: 0 18px 42px -12px rgba(0, 0, 0, 0.48);
    border: 1px solid var(--border-default);
    flex-shrink: 0;
  }

  .share-canvas-frame.is-bento {
    width: min(780px, 100%);
  }

  .share-canvas-frame.is-compact {
    width: min(520px, 100%);
  }

  .share-canvas-frame.fit-contain {
    width: auto;
    height: 100%;
    max-width: 100%;
    max-height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .share-preview-canvas {
    display: block;
    width: 100%;
    height: auto;
  }

  .share-canvas-frame.fit-contain .share-preview-canvas {
    width: auto;
    height: 100%;
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }

  .share-modal-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-card);
    flex-shrink: 0;
  }

  .share-foot-status {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    font-size: 0.75rem;
  }

  .share-fit-switch {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .fit-pill {
    padding: 3px 8px;
    border-radius: var(--radius-xs);
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .fit-pill.active {
    background: var(--bg-card);
    color: var(--brand-primary);
    font-weight: 600;
    box-shadow: var(--shadow-card);
  }

  .share-status-meta {
    color: var(--text-muted);
  }

  .share-status-ok {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--color-exact);
    font-weight: 600;
  }

  .share-status-ok :global(svg) {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  .share-status-err {
    color: var(--color-danger);
    font-weight: 500;
  }

  .share-foot-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .share-foot-actions :global(button) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 14px;
    border-radius: var(--radius-sm);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .share-foot-actions :global(svg) {
    width: 14px;
    height: 14px;
  }

  @media (max-width: 820px) {
    .share-studio-body {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
    }

    .share-controls-pane {
      max-height: 240px;
      border-right: none;
      border-bottom: 1px solid var(--border-subtle);
    }
  }
</style>
