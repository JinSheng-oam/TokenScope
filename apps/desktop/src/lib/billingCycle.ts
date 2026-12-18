import { writable } from 'svelte/store';

const STORAGE_KEY = 'tokenscope.billingCycleDay.v1';
const DAY_MS = 86_400_000;

export type BillingCycleInfo = {
  billingDay: number;
  startDate: string;
  endDate: string;
  totalDays: number;
  elapsedDays: number;
  remainingDays: number;
};

export type BillingCycleRangeMatch = {
  kind: 'current' | 'previous';
  startDate: string;
  endDate: string;
  totalDays: number;
  elapsedDays: number;
  remainingDays: number;
};

export function normalizeBillingDay(raw: unknown): number {
  const num = Number(raw);
  if (!Number.isFinite(num)) return 1;
  return Math.min(31, Math.max(1, Math.round(num)));
}

function daysInMonth(year: number, month1to12: number): number {
  return new Date(Date.UTC(year, month1to12, 0)).getUTCDate();
}

function parseIsoParts(iso: string): { year: number; month: number; day: number } | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (month < 1 || month > 12 || day < 1 || day > 31) return null;
  return { year, month, day };
}

function formatUtcIso(date: Date): string {
  const y = date.getUTCFullYear();
  const m = String(date.getUTCMonth() + 1).padStart(2, '0');
  const d = String(date.getUTCDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function shiftMonthAnchor(year: number, month1to12: number, deltaMonths: number, billingDay: number): Date {
  const totalMonths = year * 12 + (month1to12 - 1) + deltaMonths;
  const targetYear = Math.floor(totalMonths / 12);
  const targetMonth = ((totalMonths % 12) + 12) % 12 + 1;
  const day = Math.min(normalizeBillingDay(billingDay), daysInMonth(targetYear, targetMonth));
  return new Date(Date.UTC(targetYear, targetMonth - 1, day));
}

function diffDaysInclusive(startUtc: Date, endUtc: Date): number {
  return Math.max(1, Math.round((endUtc.getTime() - startUtc.getTime()) / DAY_MS) + 1);
}

export function resolveBillingCycle(todayIso: string, billingDay = 1): BillingCycleInfo {
  const day = normalizeBillingDay(billingDay);
  const parts = parseIsoParts(todayIso);
  const todayUtc = parts
    ? new Date(Date.UTC(parts.year, parts.month - 1, parts.day))
    : (() => {
        const now = new Date();
        return new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()));
      })();
  const year = todayUtc.getUTCFullYear();
  const month = todayUtc.getUTCMonth() + 1;
  const anchor = shiftMonthAnchor(year, month, 0, day);

  let startUtc: Date;
  let nextAnchorUtc: Date;
  if (todayUtc.getTime() >= anchor.getTime()) {
    startUtc = anchor;
    nextAnchorUtc = shiftMonthAnchor(year, month, 1, day);
  } else {
    startUtc = shiftMonthAnchor(year, month, -1, day);
    nextAnchorUtc = anchor;
  }
  const endUtc = new Date(nextAnchorUtc.getTime() - DAY_MS);
  const totalDays = diffDaysInclusive(startUtc, endUtc);
  const elapsedDays = Math.min(
    totalDays,
    Math.max(1, Math.round((todayUtc.getTime() - startUtc.getTime()) / DAY_MS) + 1),
  );
  const remainingDays = Math.max(0, Math.round((endUtc.getTime() - todayUtc.getTime()) / DAY_MS));

  return {
    billingDay: day,
    startDate: formatUtcIso(startUtc),
    endDate: formatUtcIso(endUtc),
    totalDays,
    elapsedDays,
    remainingDays,
  };
}

export function resolvePreviousBillingCycle(todayIso: string, billingDay = 1): BillingCycleInfo {
  const current = resolveBillingCycle(todayIso, billingDay);
  const startParts = parseIsoParts(current.startDate)!;
  const prevEndUtc = new Date(Date.UTC(startParts.year, startParts.month - 1, startParts.day) - DAY_MS);
  const prev = resolveBillingCycle(formatUtcIso(prevEndUtc), billingDay);
  return { ...prev, elapsedDays: prev.totalDays, remainingDays: 0 };
}

export function resolveBillingCycleWindowForRange(
  startDate: string,
  endDate: string,
  todayIso: string,
  billingDay = 1,
): BillingCycleRangeMatch | null {
  if (!startDate || !endDate || !todayIso) return null;
  const current = resolveBillingCycle(todayIso, billingDay);
  const currentEffectiveEnd = todayIso < current.endDate ? todayIso : current.endDate;
  if (startDate === current.startDate && endDate === currentEffectiveEnd) {
    return {
      kind: 'current',
      startDate: current.startDate,
      endDate: current.endDate,
      totalDays: current.totalDays,
      elapsedDays: current.elapsedDays,
      remainingDays: current.remainingDays,
    };
  }
  const previous = resolvePreviousBillingCycle(todayIso, billingDay);
  if (startDate === previous.startDate && endDate === previous.endDate) {
    return {
      kind: 'previous',
      startDate: previous.startDate,
      endDate: previous.endDate,
      totalDays: previous.totalDays,
      elapsedDays: previous.totalDays,
      remainingDays: 0,
    };
  }
  return null;
}

function readStoredBillingDay(): number {
  try {
    if (typeof localStorage === 'undefined') return 1;
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? normalizeBillingDay(raw) : 1;
  } catch {
    return 1;
  }
}

export const billingCycleDayStore = writable<number>(readStoredBillingDay());

export function setBillingCycleDay(day: unknown): number {
  const normalized = normalizeBillingDay(day);
  billingCycleDayStore.set(normalized);
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(STORAGE_KEY, String(normalized));
  } catch {
    // Best-effort persistence.
  }
  return normalized;
}
