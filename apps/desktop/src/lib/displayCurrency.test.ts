import { get } from 'svelte/store';
import { expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  displayCurrency, exchangeRateStatus, refreshOnlineExchangeRate, setCostDecimalPlaces,
  setDisplayCurrency, setDisplayExchangeRate, setExchangeRateMode,
} from './displayCurrency';
import { formatCost } from './format';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

it('uses the same live currency and rate for all cost displays', () => {
  try {
    setDisplayCurrency('CNY');
    setDisplayExchangeRate(7.2);
    const cny = get(displayCurrency);
    expect(cny).toEqual({ code: 'CNY', multiplier: 7.2, costDecimalPlaces: 2 });
    expect(formatCost(1_250_000, cny)).toMatch(/[¥￥]9\.00/);
    expect(formatCost(0, cny)).toMatch(/[¥￥]0/);
    expect(formatCost(null, cny)).toBe('暂无价格数据');

    setDisplayExchangeRate(7.4);
    expect(formatCost(1_250_000, get(displayCurrency))).toMatch(/[¥￥]9\.25/);
    setCostDecimalPlaces(0);
    expect(formatCost(1_250_000, get(displayCurrency))).toMatch(/^[¥￥]9$/);
    setDisplayCurrency('USD');
    expect(formatCost(1_250_000, get(displayCurrency))).toBe('$1');
    expect(formatCost(1_000, get(displayCurrency))).toBe('< $1');
    setCostDecimalPlaces(2);
    expect(formatCost(1_250_000, get(displayCurrency))).toBe('$1.25');
  } finally {
    setCostDecimalPlaces(2);
    setDisplayCurrency('USD');
    setDisplayExchangeRate(7.25);
  }
});

it('applies online quotes separately from the manual rate and preserves the quote on failure', async () => {
  const quote = { rate: 6.8, quote_at_ms: Date.now(), market_closed: false, stale: false };
  const getRate = vi.mocked(invoke);
  getRate.mockResolvedValueOnce(quote).mockRejectedValueOnce('网络断开');

  try {
    setDisplayCurrency('CNY');
    setDisplayExchangeRate(7.1);
    await refreshOnlineExchangeRate(true);
    expect(getRate).not.toHaveBeenCalled();
    setExchangeRateMode('online');
    expect(get(displayCurrency).multiplier).toBe(7.1);

    await Promise.all([refreshOnlineExchangeRate(true), refreshOnlineExchangeRate(true)]);
    expect(getRate).toHaveBeenCalledTimes(1);
    expect(get(displayCurrency).multiplier).toBe(6.8);
    await refreshOnlineExchangeRate();
    expect(getRate).toHaveBeenCalledTimes(1);

    await refreshOnlineExchangeRate(true);
    expect(get(exchangeRateStatus).error).toBe('网络断开');
    expect(get(displayCurrency).multiplier).toBe(6.8);
    setExchangeRateMode('manual');
    expect(get(displayCurrency).multiplier).toBe(7.1);
  } finally {
    setExchangeRateMode('manual');
    setDisplayCurrency('USD');
    setDisplayExchangeRate(7.25);
  }
});
