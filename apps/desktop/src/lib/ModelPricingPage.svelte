<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import CustomSelect from './CustomSelect.svelte';
  import {
    COST_DECIMAL_PLACES, DEFAULT_EXCHANGE_RATE, currencyPreference, displayCurrency, exchangeRateStatus,
    refreshOnlineExchangeRate, setCostDecimalPlaces, setDisplayCurrency, setDisplayExchangeRate, setExchangeRateMode,
  } from './displayCurrency';
  import { formatCost, formatNumber, formatToolLabel } from './format';
  import { icons } from './icons';
  import ManualModelPrice from './ManualModelPrice.svelte';
  import { filterPrices, indexPrices, priceKey, rateColumns as columns, sortPrices, type Catalog, type PriceEntry, type PriceSortField, type PricingPreferences } from './modelPricing';
  import { SUBSCRIPTION_PRESETS, type SubscriptionPreset } from './subscriptionRoi';
  import { billingCycleDayStore, normalizeBillingDay, resolveBillingCycle } from './billingCycle';
  import { loadSubscriptionPlans, subscriptionPlansStore, updateSubscriptionPlans } from './subscriptionStore';
  import type { SubscriptionPlan } from './types';

  export let runtimeAvailable: boolean;

  const PAGE_SIZES = [10, 15, 25, 50, 100] as const;
  const pageSizeOptions = PAGE_SIZES.map((n) => ({
    key: String(n),
    label: `${n} 条 / 页`,
  }));
  const costDecimalOptions = COST_DECIMAL_PLACES.map((places) => ({
    key: String(places),
    label: places === 0 ? '整数' : `${places} 位`,
  }));

  const rateFormat = new Intl.NumberFormat('en-US', { maximumFractionDigits: 9 });
  const dateFormat = new Intl.DateTimeFormat('zh-CN', { dateStyle: 'medium', timeStyle: 'short' });
  const shortDateFormat = new Intl.DateTimeFormat('zh-CN', {
    month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit',
  });

  let catalog: Catalog | null = null;
  let search = '';
  let provider = '';
  let pageSize = 10;
  let page = 1;
  let loading = false;
  let refreshing = false;
  let error = '';
  let pageSizeReady = false;
  let saving = false;
  let formOpen = false;
  let editing: PriceEntry | null = null;
  let manualOnly = false;

  let sortBy: PriceSortField = 'model';
  let sortDir: 'asc' | 'desc' = 'asc';

  const SUBSCRIPTION_TOOLS = [
    { key: '', label: '通用 / 全部工具' },
    { key: 'claude', label: 'Claude' },
    { key: 'codex', label: 'Codex / OpenAI' },
    { key: 'antigravity', label: 'Antigravity' },
    { key: 'deepseek-harness', label: 'DeepSeek Harness' },
    { key: 'pi', label: 'Pi Agent' },
  ];

  let subscriptionPlans: SubscriptionPlan[] = $subscriptionPlansStore;
  let subSaving = false;
  let subFormOpen = false;
  let subEditingId: string | null = null;
  let subName = '';
  let subToolId = '';
  let subPriceInput = '';
  let subBillingDay = '';
  let subEnabled = true;
  let subError = '';
  let subNotice = '';
  let subNoticeRev = 0;

  $: globalBillingDay = normalizeBillingDay($billingCycleDayStore);
  $: subscriptionBillingDayOptions = [
    { key: '', label: `跟随全局（每月 ${globalBillingDay} 日）` },
    ...Array.from({ length: 31 }, (_, idx) => ({
      key: String(idx + 1),
      label: `每月 ${idx + 1} 日`,
    })),
  ];
  function currentCycleHint(billingDay?: number | null): string {
    const now = new Date();
    const todayIso = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
    const cycle = resolveBillingCycle(todayIso, billingDay ?? globalBillingDay);
    return `${cycle.startDate.slice(5)} ~ ${cycle.endDate.slice(5)}（余 ${cycle.remainingDays} 天）`;
  }

  function toggleSort(field: PriceSortField) {
    if (sortBy === field) {
      sortDir = sortDir === 'asc' ? 'desc' : 'asc';
    } else {
      sortBy = field;
      sortDir = field === 'model' || field === 'provider' ? 'asc' : 'desc';
    }
    page = 1;
  }

  $: manual = catalog?.preferences.manual_entries ?? [];
  $: manualKeys = new Set(manual.map(priceKey));
  $: entries = [...manual, ...(catalog?.entries ?? []).filter((entry) => !manualKeys.has(priceKey(entry)))];
  $: multiplier = $displayCurrency.multiplier;
  $: shownCurrency = $displayCurrency.code;
  $: currencySymbol = shownCurrency === 'CNY' ? '¥' : '$';
  $: quote = $currencyPreference.onlineQuote;
  $: quoteLabel = $exchangeRateStatus.refreshing ? '刷新中…'
    : $exchangeRateStatus.error ? (quote ? '刷新失败 · 上次报价' : '刷新失败 · 手动汇率')
    : quote?.market_closed ? '休市'
    : quote?.stale ? '上次报价'
    : quote ? 'biquote' : '等待报价';
  $: quoteStatus = quote && !$exchangeRateStatus.refreshing && !$exchangeRateStatus.error
    ? `${quoteLabel} · ${shortDateFormat.format(quote.quote_at_ms)}` : quoteLabel;
  $: quoteDetails = [
    $exchangeRateStatus.error,
    quote ? `biquote 市场参考报价 · ${dateFormat.format(quote.quote_at_ms)}` : '在线取价前使用手动汇率',
  ].filter(Boolean).join('\n');

  function changeRateMode(mode: 'manual' | 'online') {
    setExchangeRateMode(mode);
    if (runtimeAvailable && mode === 'online') void refreshOnlineExchangeRate();
  }

  $: if (pageSizeReady) {
    try { localStorage.setItem('tokenscope.pricePageSize.v3', String(pageSize)); } catch { /* Keep the in-memory page size. */ }
  }

  $: providerCounts = entries.reduce((acc, entry) => {
    acc.set(entry.provider_id, (acc.get(entry.provider_id) ?? 0) + 1);
    return acc;
  }, new Map<string, number>());

  $: providerOptions = [
    { key: '', label: '全部厂商' },
    ...Array.from(providerCounts.entries())
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([id, count]) => ({ key: id, label: id, count })),
  ];

  $: hasFilters = Boolean(search.trim() || provider || manualOnly);
  $: terms = search.trim().toLowerCase().split(/\s+/).filter(Boolean);
  $: indexedEntries = indexPrices(entries, manualKeys);
  $: orderedEntries = sortPrices(indexedEntries, sortBy, sortDir);
  $: sorted = filterPrices(orderedEntries, terms, provider, manualOnly);

  $: pages = Math.max(1, Math.ceil(sorted.length / pageSize));
  $: currentPage = Math.min(page, pages);
  $: offset = (currentPage - 1) * pageSize;
  $: visible = sorted.slice(offset, offset + pageSize);

  function clearFilters() {
    search = '';
    provider = '';
    manualOnly = false;
    page = 1;
  }

  async function load() {
    if (!runtimeAvailable || loading) return;
    loading = true;
    error = '';
    try {
      catalog = await invoke<Catalog>('get_model_price_catalog');
      if (provider && ![...catalog.entries, ...catalog.preferences.manual_entries].some((entry) => entry.provider_id === provider)) provider = '';
      page = 1;
    } catch {
      error = '读取价格目录失败，请重试。';
    } finally {
      loading = false;
    }
  }

  async function refreshCatalog() {
    if (!runtimeAvailable || refreshing || loading) return;
    refreshing = true;
    error = '';
    try {
      await invoke('refresh_model_price_catalog');
      await load();
    } catch (reason) {
      error = String(reason);
      try {
        catalog = await invoke<Catalog>('get_model_price_catalog');
      } catch {
        /* Preserve existing catalog state. */
      }
    } finally {
      refreshing = false;
    }
  }

  async function savePreferences(preferences: PricingPreferences) {
    if (saving || !catalog) return false;
    saving = true;
    error = '';
    try {
      await invoke('save_model_pricing_preferences', { preferences });
      catalog = { ...catalog, preferences };
      return true;
    } catch (reason) {
      error = '无法保存定价设置：' + String(reason);
      return false;
    } finally {
      saving = false;
    }
  }

  async function toggleMatching(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    if (catalog && !(await savePreferences({ ...catalog.preferences, keyword_matching: input.checked }))) {
      input.checked = catalog.preferences.keyword_matching;
    }
  }

  async function saveManual(entry: PriceEntry) {
    if (!catalog) return;
    const manual_entries = [entry, ...manual.filter((item) => priceKey(item) !== priceKey(entry))];
    if (await savePreferences({ ...catalog.preferences, manual_entries })) {
      formOpen = false;
      editing = null;
      page = 1;
      search = '';
      provider = '';
    }
  }

  async function removeManual(entry: PriceEntry) {
    if (!catalog) return;
    const manual_entries = manual.filter((item) => priceKey(item) !== priceKey(entry));
    if (await savePreferences({ ...catalog.preferences, manual_entries })) formOpen = false;
  }

  function displayRate(rate: number | null, factor: number) {
    return rate === null ? '—' : rateFormat.format((rate / 1_000_000_000) * factor);
  }

  onMount(() => {
    try {
      const savedPageSize = Number(localStorage.getItem('tokenscope.pricePageSize.v3'));
      if ((PAGE_SIZES as readonly number[]).includes(savedPageSize)) pageSize = savedPageSize;
    } catch {
      /* Ignore malformed display preferences. */
    }
    pageSizeReady = true;
    void load();
    void loadSubscriptionSection();
  });

  async function loadSubscriptionSection() {
    subscriptionPlans = await loadSubscriptionPlans();
  }

  function formatSubInputPrice(microUsd: number): string {
    const amount = (microUsd / 1_000_000) * $displayCurrency.multiplier;
    return Number(amount.toFixed(Math.max(2, $displayCurrency.costDecimalPlaces))).toString();
  }

  function openNewSubscriptionForm() {
    subEditingId = null;
    subName = '';
    subToolId = '';
    subPriceInput = $displayCurrency.code === 'CNY' ? '145' : '20';
    subBillingDay = '';
    subEnabled = true;
    subFormOpen = true;
    subError = '';
  }

  function applySubscriptionPreset(preset: SubscriptionPreset) {
    subEditingId = null;
    subName = preset.planName;
    subToolId = preset.toolId ?? '';
    subPriceInput = formatSubInputPrice(preset.monthlyPriceMicrousd);
    subBillingDay = '';
    subEnabled = true;
    subFormOpen = true;
    subError = '';
  }

  function openEditSubscriptionForm(plan: SubscriptionPlan) {
    subEditingId = plan.id;
    subName = plan.planName;
    subToolId = plan.toolId ?? '';
    subPriceInput = formatSubInputPrice(plan.monthlyPriceMicrousd);
    subBillingDay = plan.billingDay ? String(plan.billingDay) : '';
    subEnabled = plan.enabled;
    subFormOpen = true;
    subError = '';
  }

  async function persistSubscriptions(next: SubscriptionPlan[], feedback: string) {
    if (subSaving) return;
    subSaving = true;
    subError = '';
    try {
      subscriptionPlans = await updateSubscriptionPlans(next);
      subNotice = feedback;
      subNoticeRev += 1;
    } catch (reason) {
      subError = reason instanceof Error ? reason.message : String(reason);
    } finally {
      subSaving = false;
    }
  }

  async function submitSubscriptionPlan() {
    const name = subName.trim();
    if (!name) {
      subError = '请输入订阅名称';
      return;
    }
    const parsedPrice = Number(subPriceInput);
    if (!Number.isFinite(parsedPrice) || parsedPrice <= 0) {
      subError = '请输入大于 0 的月费金额';
      return;
    }
    const monthlyPriceMicrousd = Math.max(1, Math.round((parsedPrice / $displayCurrency.multiplier) * 1_000_000));
    const parsedBillingDay = subBillingDay ? normalizeBillingDay(subBillingDay) : null;
    const nextPlan: SubscriptionPlan = {
      id: subEditingId ?? `sub_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      toolId: subToolId || null,
      planName: name,
      monthlyPriceMicrousd,
      billingDay: parsedBillingDay,
      enabled: subEnabled,
    };
    const nextList = subEditingId
      ? subscriptionPlans.map((p) => (p.id === subEditingId ? nextPlan : p))
      : [...subscriptionPlans, nextPlan];
    await persistSubscriptions(nextList, subEditingId ? '已更新订阅计划' : '已添加订阅计划');
    if (!subError) {
      subFormOpen = false;
      subEditingId = null;
    }
  }

  async function toggleSubscriptionEnabled(id: string) {
    const nextList = subscriptionPlans.map((p) => (p.id === id ? { ...p, enabled: !p.enabled } : p));
    await persistSubscriptions(nextList, '已更新订阅状态');
  }

  async function deleteSubscriptionPlan(id: string) {
    const nextList = subscriptionPlans.filter((p) => p.id !== id);
    await persistSubscriptions(nextList, '已移除订阅计划');
  }
</script>

<div class="page-header">
  <h1>模型定价</h1>
</div>

{#if !runtimeAvailable}
  <div class="empty-box">请在 TokenScope 桌面端查看价格目录。</div>
{:else}
  <section class="panel-card pricing-panel" aria-label="模型价格目录" aria-busy={loading}>
    <div class="panel-head pricing-panel-head">
      <div class="catalog-summary">
        <h2>模型费率目录</h2>
        <p>
          {#if catalog}
            <strong>{formatNumber(entries.length)}</strong> 个模型 · <strong>{formatNumber(providerCounts.size)}</strong> 家厂商{#if manual.length > 0} · <strong>{formatNumber(manual.length)}</strong> 条手动报价{/if}
          {:else if loading}
            正在读取目录…
          {:else}
            按每百万 Token 计费
          {/if}
        </p>
        <p class="catalog-source" title="基础 API 费用估算，未计入时段、长上下文等阶梯费率">
          Models.dev 基础费率 · 不含阶梯价{#if catalog?.updated_at_ms} · {dateFormat.format(catalog.updated_at_ms)}更新{/if}
        </p>
      </div>
      <button type="button" class="btn-secondary btn-refresh-catalog" disabled={refreshing || loading}
        onclick={refreshCatalog} title="从 Models.dev 更新公开模型费率">
        {@html icons.refresh}
        <span>{refreshing ? '更新中…' : '更新目录'}</span>
      </button>
    </div>

    <div class="pricing-head-controls">
      <div class="currency-controls">
        <div class="pricing-segment" role="group" aria-label="显示币种">
          <button
            type="button"
            class="seg-btn"
            class:active={$currencyPreference.currency === 'USD'}
            aria-pressed={$currencyPreference.currency === 'USD'}
            onclick={() => setDisplayCurrency('USD')}
          >
            $ USD
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={$currencyPreference.currency === 'CNY'}
            aria-pressed={$currencyPreference.currency === 'CNY'}
            onclick={() => setDisplayCurrency('CNY')}
          >
            ¥ CNY
          </button>
        </div>

        {#if $currencyPreference.currency === 'CNY'}
          <div class="exchange-controls">
            <div class="pricing-segment" role="group" aria-label="人民币汇率来源">
              <button type="button" class="seg-btn"
                class:active={$currencyPreference.rateMode !== 'online'}
                aria-pressed={$currencyPreference.rateMode !== 'online'}
                onclick={() => changeRateMode('manual')}>手动</button>
              <button type="button" class="seg-btn"
                class:active={$currencyPreference.rateMode === 'online'}
                aria-pressed={$currencyPreference.rateMode === 'online'}
                onclick={() => changeRateMode('online')}>在线</button>
            </div>
            {#if $currencyPreference.rateMode === 'online'}
              <div class="rate-inline-box online-rate">
                <div class="quote-readout" title={quoteDetails}>
                  <span>1 USD = <strong>{rateFormat.format(multiplier)}</strong> CNY</span>
                  <small role="status">{quoteStatus}</small>
                </div>
                <button type="button" class="rate-refresh"
                  aria-label="立即刷新汇率" title="立即刷新汇率"
                  disabled={!runtimeAvailable || $exchangeRateStatus.refreshing}
                  onclick={() => void refreshOnlineExchangeRate(true)}>
                  {@html icons.refresh}
                </button>
              </div>
            {:else}
              <label class="rate-inline-box" title="1 美元折合人民币汇率">
                <span>1 USD =</span>
                <input type="number" class="exchange-rate" min="0.000001" max="1000" step="any"
                  value={$currencyPreference.exchangeRate}
                  oninput={(event) => setDisplayExchangeRate(event.currentTarget.value === '' ? undefined : event.currentTarget.valueAsNumber)}
                  placeholder={String(DEFAULT_EXCHANGE_RATE)} aria-label="1 美元折合人民币" />
                <span>CNY</span>
              </label>
            {/if}
          </div>
        {/if}
      </div>

      <div class="pricing-options">
        <div class="pricing-cost-precision">
          <span class="page-size-label" title="控制估算费用的小数位，目录费率保留原有精度">费用小数位</span>
          <div class="precision-select">
            <CustomSelect
              value={String($currencyPreference.costDecimalPlaces)}
              options={costDecimalOptions}
              align="right"
              ariaLabel="费用小数位"
              onChange={(value) => setCostDecimalPlaces(Number(value))}
            />
          </div>
        </div>

        <label class="matching-pill" title="自动匹配模型费率；已计价的历史记录保留原估算">
          <input
            type="checkbox"
            checked={catalog?.preferences.keyword_matching ?? true}
            onchange={toggleMatching}
            disabled={!catalog || loading || saving}
          />
          <span>关键词匹配</span>
        </label>

      </div>
    </div>

    <div class="pricing-filter-bar">
      <div class="pricing-search-wrap">
        <svg class="search-icon" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="11" cy="11" r="6" /><path d="m16 16 4 4" />
        </svg>
        <input
          type="search"
          data-page-search
          class:has-query={Boolean(search)}
          bind:value={search}
          oninput={() => (page = 1)}
          placeholder="搜索模型或厂商"
          title="可用空格分隔多个关键词"
          aria-label="搜索模型或厂商"
        />
        {#if search}
          <button type="button" class="search-clear" onclick={() => { search = ''; page = 1; }} aria-label="清除搜索">✕</button>
        {/if}
      </div>

      <div class="pricing-provider-select">
        <CustomSelect
          value={provider}
          options={providerOptions}
          ariaLabel="按厂商筛选"
          onChange={(val) => {
            provider = val;
            page = 1;
          }}
        />
      </div>

      <button
        type="button"
        class="filter-toggle-chip"
        class:active={manualOnly}
        aria-pressed={manualOnly}
        onclick={() => {
          manualOnly = !manualOnly;
          page = 1;
        }}
      >
        <span>仅手动报价</span>
        {#if manual.length > 0}
          <span class="chip-count">{manual.length}</span>
        {/if}
      </button>

      {#if hasFilters}
        <button type="button" class="btn-secondary btn-clear-filter" onclick={clearFilters}>清除筛选</button>
      {/if}

      <div class="pricing-toolbar-actions">
        <button type="button" class="btn-secondary btn-reload-catalog"
          aria-label="重载本机目录" title="重载本机目录" disabled={loading || saving} onclick={load}>
          <span class:spin={loading}>{@html icons.refresh}</span>
        </button>
        <button
          type="button"
          class="btn-primary"
          disabled={!catalog || saving || loading}
          onclick={() => {
            formOpen = !formOpen || editing !== null;
            editing = null;
          }}
        >
          <span class="action-icon" aria-hidden="true">{@html icons.plus}</span>
          添加报价
        </button>
      </div>
    </div>

    {#if formOpen}
      {#key editing}
        <ManualModelPrice entry={editing} busy={saving} onSave={saveManual} onCancel={() => { formOpen = false; editing = null; }} />
      {/key}
    {/if}

    <OperationToast {error} />

    {#if visible.length}
      <div class="table-wrap pricing-table-wrap" class:is-refreshing={loading}>
        {#if loading}
          <div class="session-table-progress" aria-hidden="true"></div>
        {/if}
        <table class="pricing-table" aria-label={shownCurrency + ' / 百万 Token'}>
          <thead>
            <tr>
              <th scope="col" class="col-model">
                <button type="button" class="th-sort" class:active={sortBy === 'model'} onclick={() => toggleSort('model')}>
                  模型
                  <span class="sort-arrow">{sortBy === 'model' ? (sortDir === 'asc' ? '↑' : '↓') : '↕'}</span>
                </button>
              </th>
              <th scope="col" class="col-provider">
                <button type="button" class="th-sort" class:active={sortBy === 'provider'} onclick={() => toggleSort('provider')}>
                  厂商
                  <span class="sort-arrow">{sortBy === 'provider' ? (sortDir === 'asc' ? '↑' : '↓') : '↕'}</span>
                </button>
              </th>
              {#each columns as column}
                <th scope="col" class="col-rate tabular">
                  <button type="button" class="th-sort" class:active={sortBy === column.key} onclick={() => toggleSort(column.key)}>
                    {column.label}
                    <span class="sort-arrow">{sortBy === column.key ? (sortDir === 'asc' ? '↑' : '↓') : '↕'}</span>
                  </button>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each visible as entry (priceKey(entry))}
              {@const isManual = manualKeys.has(priceKey(entry))}
              <tr class:is-manual-row={isManual}>
                <td class="col-model">
                  <div class="model-cell-inner">
                    <span class="model-name" title={entry.model_id}>{entry.model_id}</span>
                    {#if isManual}
                      <span class="manual-badge">手动</span>
                      <div class="manual-actions">
                        <button
                          type="button"
                          class="btn-row-action"
                          disabled={saving || loading}
                          onclick={() => {
                            editing = entry;
                            formOpen = true;
                          }}
                        >
                          编辑
                        </button>
                        <button
                          type="button"
                          class="btn-row-action danger"
                          disabled={saving || loading}
                          onclick={() => removeManual(entry)}
                        >
                          移除
                        </button>
                      </div>
                    {/if}
                  </div>
                </td>
                <td class="col-provider">
                  <button
                    type="button"
                    class="provider-pill"
                    class:active={provider === entry.provider_id}
                    title={`筛选厂商 ${entry.provider_id}`}
                    onclick={() => {
                      provider = provider === entry.provider_id ? '' : entry.provider_id;
                      page = 1;
                    }}
                  >
                    <span class="provider-pill-text">{entry.provider_id}</span>
                  </button>
                </td>
                {#each columns as column}
                  {@const rawRate = entry[column.key]}
                  <td
                    class="col-rate tabular"
                    class:missing={rawRate === null}
                    title={rawRate === null ? '未提供费率' : `${shownCurrency} ${displayRate(rawRate, multiplier)} / 百万 Token`}
                  >
                    {#if rawRate === null}
                      <span class="rate-empty">—</span>
                    {:else}
                      <span class="rate-sym">{currencySymbol}</span><span class="rate-val">{displayRate(rawRate, multiplier)}</span>
                    {/if}
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <div class="data-pagination">
        <span class="data-pagination-info tabular" role="status">
          显示 <strong>{formatNumber(offset + 1)}–{formatNumber(offset + visible.length)}</strong> / 共 <strong>{formatNumber(sorted.length)}</strong> 条报价（单位：{shownCurrency} / 百万 Token）
        </span>
        <div class="data-pagination-controls">
          <div class="data-page-size">
            <span>每页</span>
            <CustomSelect
              value={String(pageSize)}
              options={pageSizeOptions}
              align="right"
              ariaLabel="设置每页显示模型数量"
              onChange={(val) => {
                pageSize = Number(val);
                page = 1;
              }}
            />
          </div>
          <div class="data-page-nav" role="group" aria-label="报价分页">
            <button type="button" class="btn-secondary btn-page" disabled={currentPage <= 1} onclick={() => (page = 1)} title="第一页">首页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentPage <= 1} onclick={() => (page = currentPage - 1)}>上一页</button>
            <span class="data-page-indicator tabular">第 <strong>{currentPage}</strong> / {pages} 页</span>
            <button type="button" class="btn-secondary btn-page" disabled={currentPage >= pages} onclick={() => (page = currentPage + 1)}>下一页</button>
            <button type="button" class="btn-secondary btn-page" disabled={currentPage >= pages} onclick={() => (page = pages)} title="最后一页">末页</button>
          </div>
        </div>
      </div>
    {:else if loading}
      <div class="table-wrap is-skeleton-table" role="status" aria-live="polite">
        <div class="session-table-progress"></div>
        <table class="pricing-table" aria-hidden="true">
          <thead>
            <tr>
              <th class="col-model">模型</th>
              <th class="col-provider">厂商</th>
              {#each columns as column}
                <th class="col-rate tabular">{column.label}</th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each ['52%', '44%', '62%', '38%', '56%', '48%', '50%', '42%', '54%', '46%'] as w, idx}
              <tr style={`--delay: ${idx * 55}ms`}>
                <td class="col-model"><span class="sk-bone" style={`width: ${w}; height: 13px; --delay: ${idx * 55}ms`}></span></td>
                <td class="col-provider"><span class="sk-bone" style={`width: ${['88px', '72px', '108px', '64px', '96px', '80px', '100px', '76px', '92px', '68px'][idx]}; height: 20px; border-radius: 6px; --delay: ${idx * 55 + 30}ms`}></span></td>
                {#each columns as _, cIdx}
                  <td class="col-rate tabular">
                    <span class="sk-bone" style={`width: ${cIdx < 2 ? '44px' : '32px'}; height: 12px; margin-left: auto; --delay: ${idx * 55 + cIdx * 20}ms`}></span>
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if !error}
      <div class="session-empty-state">
        <strong>{entries.length ? '没有匹配的模型报价' : 'Agent 尚未下载价格目录'}</strong>
        {#if entries.length && hasFilters}
          <p>请尝试调整搜索词或清除筛选条件。</p>
          <button type="button" class="btn-secondary" onclick={clearFilters}>清除筛选</button>
        {:else if !entries.length}
          {#if catalog?.last_error}
            <p class="pricing-empty-error">{catalog.last_error}</p>
          {/if}
          <button type="button" class="btn-secondary" disabled={refreshing} onclick={refreshCatalog}>
            {refreshing ? '正在拉取价格目录…' : '立即拉取价格目录'}
          </button>
        {/if}
      </div>
    {/if}
  </section>

  <section class="panel-card subscription-panel" aria-label="订阅月费与 ROI 配置">
    <div class="panel-head subscription-head">
      <div>
        <h2>订阅月费与 ROI</h2>
        <p class="tabular">设置包月订阅费用与账单周期，对比等效 API 消耗与回本倍率；当前全局周期 {currentCycleHint(globalBillingDay)}。</p>
      </div>
      <div class="subscription-head-actions">
        <div class="subscription-presets" role="group" aria-label="快捷订阅预设">
          {#each SUBSCRIPTION_PRESETS as preset (preset.key)}
            <button
              type="button"
              class="preset-chip"
              onclick={() => applySubscriptionPreset(preset)}
            >
              {preset.planName} ({formatCost(preset.monthlyPriceMicrousd, $displayCurrency)}/月)
            </button>
          {/each}
        </div>
        <button
          type="button"
          class="btn-primary btn-sm"
          disabled={subSaving}
          onclick={openNewSubscriptionForm}
        >
          {@html icons.plus}
          <span>添加订阅</span>
        </button>
      </div>
    </div>

    {#if subFormOpen}
      <form
        class="subscription-form"
        onsubmit={(e) => {
          e.preventDefault();
          void submitSubscriptionPlan();
        }}
      >
        <div class="subscription-form-grid">
          <label class="field-label">
            <span>计划名称</span>
            <input type="text" class="field-input" bind:value={subName} placeholder="例如：Claude Pro" maxlength="48" />
          </label>
          <div class="field-label">
            <span>关联工具</span>
            <CustomSelect
              value={subToolId}
              options={SUBSCRIPTION_TOOLS}
              ariaLabel="订阅关联工具"
              onChange={(val) => (subToolId = val)}
            />
          </div>
          <label class="field-label">
            <span>月费金额 ({shownCurrency})</span>
            <input type="number" class="field-input tabular" min="0.01" step="any" bind:value={subPriceInput} placeholder="20" />
          </label>
          <div class="field-label">
            <span>账单扣费日</span>
            <CustomSelect
              value={subBillingDay}
              options={subscriptionBillingDayOptions}
              ariaLabel="订阅账单扣费日"
              onChange={(val) => (subBillingDay = val)}
            />
          </div>
        </div>
        <div class="subscription-form-foot">
          <label class="matching-pill">
            <input type="checkbox" bind:checked={subEnabled} />
            <span>启用此订阅</span>
          </label>
          <div class="subscription-form-actions">
            <button type="button" class="btn-secondary btn-sm" onclick={() => (subFormOpen = false)}>取消</button>
            <button type="submit" class="btn-primary btn-sm" disabled={subSaving}>
              {subSaving ? '保存中…' : subEditingId ? '保存修改' : '确认添加'}
            </button>
          </div>
        </div>
      </form>
    {/if}

    {#if subscriptionPlans.length > 0}
      <div class="subscription-list">
        {#each subscriptionPlans as plan (plan.id)}
          <div class="subscription-row" class:disabled={!plan.enabled}>
            <div class="subscription-row-info">
              <strong>{plan.planName}</strong>
              <span class="sub-tool-chip">{plan.toolId ? formatToolLabel(plan.toolId) : '通用'}</span>
              <span class="sub-price tabular">{formatCost(plan.monthlyPriceMicrousd, $displayCurrency)} / 月</span>
              <span class="sub-tool-chip tabular" title={`当前周期：${currentCycleHint(plan.billingDay)}`}>
                {plan.billingDay ? `每月 ${plan.billingDay} 日续费` : `随全局 ${globalBillingDay} 日`}
              </span>
            </div>
            <div class="subscription-row-actions">
              <button
                type="button"
                class="btn-secondary btn-compact"
                class:selected={plan.enabled}
                aria-pressed={plan.enabled}
                disabled={subSaving}
                onclick={() => void toggleSubscriptionEnabled(plan.id)}
              >
                {plan.enabled ? '已启用' : '已停用'}
              </button>
              <button type="button" class="btn-secondary btn-compact" disabled={subSaving} onclick={() => openEditSubscriptionForm(plan)}>编辑</button>
              <button type="button" class="btn-danger-ghost btn-compact" disabled={subSaving} onclick={() => void deleteSubscriptionPlan(plan.id)}>删除</button>
            </div>
          </div>
        {/each}
      </div>
    {:else if !subFormOpen}
      <div class="empty-box subscription-empty">暂无订阅计划，可点击上方快捷预设或「添加订阅」开始对比 ROI。</div>
    {/if}

    <OperationToast message={subNotice} revision={subNoticeRev} error={subError} />
  </section>
{/if}

<style>
  .pricing-panel {
    flex: 1 1 0;
    min-width: 0;
    min-height: 360px;
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    container-type: inline-size;
  }

  .pricing-panel-head {
    flex-shrink: 0;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 12px;
    margin-bottom: 10px;
  }

  .catalog-summary {
    flex: 1 1 230px;
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 3px 10px;
    min-width: 0;
  }

  .catalog-summary :is(h2, p) { margin: 0; }

  .catalog-summary .catalog-source {
    flex: 1 1 100%;
    color: var(--text-secondary);
  }

  .pricing-panel :global(.table-wrap) {
    flex: 1 1 0;
    min-height: 8rem;
    overflow: auto;
  }

  .pricing-panel :global(.pricing-table thead th) {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--bg-card);
  }

  .pricing-panel :global(.data-pagination) {
    flex-shrink: 0;
  }

  .pricing-panel-head p strong {
    color: var(--text-primary);
    font-weight: 600;
  }

  .pricing-head-controls {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    margin-bottom: 10px;
  }

  .currency-controls,
  .pricing-options {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .btn-refresh-catalog {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    font-size: 0.75rem;
    flex-shrink: 0;
  }

  .btn-refresh-catalog :global(svg) {
    width: 13px;
    height: 13px;
  }

  .pricing-empty-error {
    color: var(--color-danger);
    font-size: 0.75rem;
    max-width: 520px;
    word-break: break-word;
  }

  .pricing-segment {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    height: 34px;
    box-sizing: border-box;
  }

  .seg-btn {
    height: 28px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--transition-fast), color var(--transition-fast), border-color var(--transition-fast), box-shadow var(--transition-fast);
  }

  .seg-btn:hover {
    color: var(--text-primary);
  }

  .seg-btn:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 1px;
  }

  .seg-btn.active {
    background: var(--bg-card);
    color: var(--brand-primary);
    border-color: var(--border-subtle);
    box-shadow: var(--shadow-card);
    font-weight: 600;
  }

  .rate-inline-box {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 34px;
    padding: 0 8px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    font-size: 0.71875rem;
    color: var(--text-secondary);
    box-sizing: border-box;
  }

  .exchange-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .rate-inline-box strong { color: var(--text-primary); font-variant-numeric: tabular-nums; }

  .online-rate {
    gap: 6px;
    padding-inline-end: 3px;
    max-width: 100%;
  }

  .quote-readout {
    display: grid;
    gap: 1px;
    min-inline-size: max-content;
    line-height: 1.35;
    white-space: nowrap;
  }

  .quote-readout small {
    contain: inline-size;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.4;
    padding-bottom: 1px;
    color: var(--text-secondary);
    font-size: 0.625rem;
    font-variant-numeric: tabular-nums;
  }

  .rate-refresh {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    flex: none;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .rate-refresh:hover:not(:disabled) { background: var(--bg-card); color: var(--text-primary); }
  .rate-refresh:focus-visible { outline: 2px solid var(--brand-primary); outline-offset: -1px; }
  .rate-refresh:disabled { opacity: 0.55; cursor: default; }
  .rate-refresh :global(svg) { width: 15px; height: 15px; }

  .rate-inline-box .exchange-rate {
    width: 68px;
    height: 24px;
    padding: 0 6px;
    font: inherit;
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    background: var(--bg-card);
    border: 1px solid var(--border-input);
    border-radius: 4px;
  }

  .matching-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 10px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    font-size: 0.75rem;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
    box-sizing: border-box;
  }

  .matching-pill input {
    margin: 0;
    accent-color: var(--brand-strong);
  }

  .pricing-cost-precision {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .precision-select { width: 76px; }

  .page-size-label {
    font-size: 0.71875rem;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .pricing-filter-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 7px 8px;
    margin-bottom: 10px;
    background: color-mix(in srgb, var(--bg-secondary) 72%, var(--bg-card));
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }

  .pricing-search-wrap {
    position: relative;
    flex: 1 1 220px;
    min-width: min(100%, 170px);
  }

  .pricing-search-wrap .search-icon {
    position: absolute;
    left: 10px;
    top: 50%;
    transform: translateY(-50%);
    width: 14px;
    height: 14px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .pricing-search-wrap input {
    width: 100%;
    height: 34px;
    padding: 0 10px 0 30px;
    font: inherit;
    font-size: 0.75rem;
    color: var(--text-primary);
    background: var(--bg-input);
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    transition: border-color var(--transition-fast);
  }

  .pricing-search-wrap input.has-query { padding-right: 28px; }

  .pricing-search-wrap input:focus {
    outline: none;
    border-color: var(--brand-primary);
    background: var(--bg-card);
  }

  .search-clear {
    position: absolute;
    right: 6px;
    top: 50%;
    transform: translateY(-50%);
    width: 20px;
    height: 20px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-muted);
    font-size: 0.6875rem;
    cursor: pointer;
  }

  .search-clear:hover {
    color: var(--text-primary);
    background: var(--bg-secondary);
  }

  .pricing-provider-select {
    flex: 0 1 160px;
    min-width: min(100%, 128px);
  }

  .filter-toggle-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 11px;
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .filter-toggle-chip:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .filter-toggle-chip.active {
    color: var(--brand-primary);
    background: var(--brand-subtle);
    border-color: var(--brand-border);
    font-weight: 600;
  }

  .chip-count {
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-secondary);
    font-size: 0.65625rem;
    font-variant-numeric: tabular-nums;
  }

  .btn-clear-filter {
    height: 34px;
    padding: 0 10px;
    font-size: 0.71875rem;
  }

  .pricing-toolbar-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
  }

  .btn-reload-catalog {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    padding: 0;
  }

  .btn-reload-catalog span,
  .action-icon {
    display: inline-flex;
    width: 14px;
    height: 14px;
  }

  .pricing-toolbar-actions .btn-primary { gap: 5px; white-space: nowrap; }

  @container (max-width: 600px) {
    .pricing-search-wrap { flex-basis: 110px; min-width: min(100%, 108px); }
    .pricing-provider-select { flex-basis: 116px; min-width: min(100%, 112px); }
  }

  .pricing-table {
    width: 100%;
    table-layout: fixed;
    min-width: 720px;
  }

  .pricing-table th,
  .pricing-table td {
    padding: 7px 10px;
  }

  .pricing-table th:first-child,
  .pricing-table td:first-child {
    padding-left: 14px;
  }

  .pricing-table th:last-child,
  .pricing-table td:last-child {
    padding-right: 14px;
  }

  .pricing-table .col-model {
    width: 32%;
  }

  .pricing-table .col-provider {
    width: 20%;
  }

  .pricing-table .col-rate {
    width: 9.6%;
    text-align: right;
  }

  .pricing-table th.col-rate .th-sort {
    justify-content: flex-end;
    width: 100%;
  }

  .model-cell-inner {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }

  .model-name {
    color: var(--text-primary);
    font-weight: 600;
    font-size: 0.78125rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
    max-width: 100%;
  }

  .manual-badge {
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--brand-subtle);
    border: 1px solid var(--brand-border);
    color: var(--brand-primary);
    font-size: 0.65625rem;
    font-weight: 600;
  }

  .manual-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: auto;
  }

  .btn-row-action {
    height: 22px;
    padding: 0 7px;
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    background: var(--bg-card);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.6875rem;
    cursor: pointer;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .btn-row-action:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .btn-row-action.danger:hover {
    color: var(--color-danger);
    border-color: var(--color-danger-border);
    background: var(--color-danger-bg);
  }

  .provider-pill {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font: inherit;
    font-size: 0.71875rem;
    font-weight: 500;
    cursor: pointer;
    box-sizing: border-box;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .provider-pill:hover {
    color: var(--brand-primary);
    border-color: var(--brand-border);
    background: var(--brand-subtle);
  }

  .provider-pill.active {
    color: var(--brand-primary);
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    font-weight: 600;
  }

  .provider-pill-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-block: 2px;
    margin-block: -2px;
    min-width: 0;
  }

  .rate-sym {
    color: var(--text-muted);
    font-size: 0.6875rem;
    margin-right: 1px;
  }

  .rate-val {
    color: var(--text-primary);
    font-weight: 500;
  }

  .rate-empty {
    color: var(--text-muted);
    opacity: 0.55;
  }

  .is-manual-row td {
    background: color-mix(in srgb, var(--brand-subtle) 32%, transparent);
  }

  .subscription-panel {
    flex-shrink: 0;
    margin-top: var(--page-heading-gap, 14px);
    padding: 14px 16px;
  }

  .subscription-head {
    align-items: flex-start;
    flex-wrap: wrap;
    gap: 10px 14px;
    margin-bottom: 10px;
  }

  .subscription-head-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-left: auto;
  }

  .subscription-presets {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .preset-chip {
    min-height: 28px;
    padding: 0 9px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.6875rem;
    font-weight: 500;
    transition: background-color var(--transition-fast), border-color var(--transition-fast), color var(--transition-fast), box-shadow var(--transition-fast), opacity var(--transition-fast), transform var(--transition-fast);
  }

  .preset-chip:hover {
    color: var(--brand-primary);
    border-color: var(--brand-border);
    background: var(--brand-subtle);
  }

  .subscription-form {
    padding: 12px;
    margin-bottom: 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .subscription-form-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: 10px;
  }

  .subscription-form-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .subscription-form-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .subscription-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 8px;
  }

  .subscription-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
  }

  .subscription-row.disabled {
    opacity: 0.65;
  }

  .subscription-row-info {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
    font-size: 0.78125rem;
  }

  .sub-tool-chip {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.625rem;
    font-weight: 600;
  }

  .sub-price {
    color: var(--text-secondary);
    font-size: 0.71875rem;
  }

  .subscription-row-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .subscription-empty {
    padding: 16px 12px;
  }
</style>
