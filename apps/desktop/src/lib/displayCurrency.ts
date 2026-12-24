import { invoke } from '@tauri-apps/api/core';
import { derived, get, writable } from 'svelte/store';

export type Currency = 'USD' | 'CNY';
export const COST_DECIMAL_PLACES = [0, 1, 2, 3, 4, 5, 6] as const;
type CostDecimalPlaces = (typeof COST_DECIMAL_PLACES)[number];
const DEFAULT_COST_DECIMAL_PLACES: CostDecimalPlaces = 2;
export type DisplayCurrency = { code: Currency; multiplier: number; costDecimalPlaces: CostDecimalPlaces };
type RateMode = 'manual' | 'online';
type ExchangeRateQuote = {
  rate: number;
  quote_at_ms: number;
  stale: boolean;
  market_closed: boolean;
};
type CachedQuote = ExchangeRateQuote & { checkedAt: number };
type Preference = {
  currency: Currency;
  exchangeRate?: number;
  costDecimalPlaces: CostDecimalPlaces;
  rateMode?: RateMode;
  onlineQuote?: CachedQuote;
};
const key = 'tokenscope.priceCurrency';
const ONLINE_REFRESH_MS = 5 * 60_000;
export const DEFAULT_EXCHANGE_RATE = 7.25;
export const USD_DISPLAY: DisplayCurrency = { code: 'USD', multiplier: 1, costDecimalPlaces: DEFAULT_COST_DECIMAL_PLACES };

function validRate(rate: number | undefined): rate is number {
  return rate !== undefined && Number.isFinite(rate) && rate >= 0.000001 && rate <= 1000;
}

function readStored(): Record<string, unknown> {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? '{}');
    return value && typeof value === 'object' && !Array.isArray(value) ? value : {};
  } catch { return {}; }
}

export function resolveDisplayCurrency(preference: Preference): DisplayCurrency {
  const exchangeRate = preference.rateMode === 'online'
    ? preference.onlineQuote?.rate ?? (validRate(preference.exchangeRate) ? preference.exchangeRate : DEFAULT_EXCHANGE_RATE)
    : preference.exchangeRate;
  return preference.currency === 'CNY' && validRate(exchangeRate)
    ? { code: 'CNY', multiplier: exchangeRate, costDecimalPlaces: preference.costDecimalPlaces }
    : { ...USD_DISPLAY, costDecimalPlaces: preference.costDecimalPlaces };
}

function isQuote(value: unknown): value is ExchangeRateQuote {
  if (!value || typeof value !== 'object') return false;
  const quote = value as Partial<ExchangeRateQuote>;
  return typeof quote.rate === 'number' && validRate(quote.rate)
    && typeof quote.quote_at_ms === 'number' && quote.quote_at_ms > 0 && quote.quote_at_ms <= 8.64e15
    && typeof quote.stale === 'boolean' && typeof quote.market_closed === 'boolean';
}

function readQuote(value: unknown): CachedQuote | undefined {
  if (!isQuote(value) || !('checkedAt' in value) || typeof value.checkedAt !== 'number') return;
  if (value.checkedAt > 0 && value.checkedAt <= Date.now()) return { ...value, checkedAt: value.checkedAt };
}

const saved = readStored();
const preferences = writable<Preference>({
  currency: saved.currency === 'CNY' ? 'CNY' : 'USD',
  exchangeRate: typeof saved.exchangeRate === 'number' && validRate(saved.exchangeRate) ? saved.exchangeRate : DEFAULT_EXCHANGE_RATE,
  costDecimalPlaces: COST_DECIMAL_PLACES.find((places) => places === saved.costDecimalPlaces) ?? DEFAULT_COST_DECIMAL_PLACES,
  rateMode: saved.rateMode === 'online' ? 'online' : 'manual',
  onlineQuote: readQuote(saved.onlineQuote),
});

function update(change: (current: Preference) => Preference) {
  preferences.update((current) => {
    const next = change(current);
    try { localStorage.setItem(key, JSON.stringify({ ...readStored(), ...next })); } catch { /* Keep the in-memory setting. */ }
    return next;
  });
}

export const currencyPreference = { subscribe: preferences.subscribe };
export const displayCurrency = derived(preferences, resolveDisplayCurrency);

let currencySyncTimer: ReturnType<typeof setTimeout> | undefined;
if (typeof window !== 'undefined') {
  displayCurrency.subscribe((value) => {
    if (!('__TAURI_INTERNALS__' in window)) return;
    if (currencySyncTimer !== undefined) clearTimeout(currencySyncTimer);
    currencySyncTimer = setTimeout(() => {
      void invoke('sync_widget_currency', {
        code: value.code,
        exchangeRate: value.multiplier,
        decimalPlaces: value.costDecimalPlaces,
      }).catch(() => {});
    }, 200);
  });
}
const onlineStatus = writable({ refreshing: false, error: '' });
export const exchangeRateStatus = { subscribe: onlineStatus.subscribe };
let pendingQuote: Promise<void> | undefined;
let lastAttempt = 0;

export function setExchangeRateMode(rateMode: RateMode) {
  update((current) => ({ ...current, rateMode }));
}

function onlineRefreshDelay(preference: Preference, now: number): number {
  const lastChecked = Math.max(preference.onlineQuote?.checkedAt ?? 0, lastAttempt);
  return lastChecked <= now ? Math.max(0, ONLINE_REFRESH_MS - (now - lastChecked)) : 0;
}

export async function refreshOnlineExchangeRate(force = false): Promise<void> {
  const preference = get(preferences);
  if (preference.currency !== 'CNY' || preference.rateMode !== 'online') return;
  if (pendingQuote) return pendingQuote;
  const now = Date.now();
  if (!force && onlineRefreshDelay(preference, now) > 0) return;
  lastAttempt = now;
  onlineStatus.set({ refreshing: true, error: '' });

  pendingQuote = invoke<ExchangeRateQuote>('fetch_usd_cny_exchange_rate')
    .then((quote) => {
      if (!isQuote(quote)) throw new Error('在线汇率报价无效');
      update((current) => {
        const previous = current.onlineQuote;
        const latest = previous && previous.quote_at_ms > quote.quote_at_ms ? previous : quote;
        return { ...current, onlineQuote: { ...latest, checkedAt: now } };
      });
      onlineStatus.set({ refreshing: false, error: '' });
    })
    .catch((reason) => {
      onlineStatus.set({ refreshing: false, error: reason instanceof Error ? reason.message : String(reason) });
    })
    .finally(() => { pendingQuote = undefined; });
  return pendingQuote;
}

export function startOnlineExchangeRateRefresh() {
  let timer: number | undefined;
  const schedule = () => {
    const delay = onlineRefreshDelay(get(preferences), Date.now());
    timer = window.setTimeout(schedule, delay || ONLINE_REFRESH_MS);
    if (delay === 0) void refreshOnlineExchangeRate();
  };
  const sync = (preference: Preference) => {
    const active = document.visibilityState === 'visible'
      && preference.currency === 'CNY' && preference.rateMode === 'online';
    if (active && timer === undefined) {
      schedule();
    } else if (!active && timer !== undefined) {
      window.clearTimeout(timer);
      timer = undefined;
    }
  };
  const checkVisibility = () => sync(get(preferences));
  const unsubscribe = preferences.subscribe(sync);
  document.addEventListener('visibilitychange', checkVisibility);
  return () => {
    unsubscribe();
    document.removeEventListener('visibilitychange', checkVisibility);
    window.clearTimeout(timer);
  };
}

export function setDisplayCurrency(currency: Currency) {
  update((current) => ({ ...current, currency, exchangeRate: validRate(current.exchangeRate) ? current.exchangeRate : DEFAULT_EXCHANGE_RATE }));
}

export function setDisplayExchangeRate(exchangeRate: number | undefined) {
  update((current) => ({ ...current, exchangeRate }));
}

export function setCostDecimalPlaces(value: number) {
  const costDecimalPlaces = COST_DECIMAL_PLACES.find((places) => places === value);
  if (costDecimalPlaces !== undefined) update((current) => ({ ...current, costDecimalPlaces }));
}
