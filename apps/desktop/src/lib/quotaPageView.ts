import { quotaIsStale } from './dashboardView';
import type { CodexQuota } from './types';

// The Agent refreshes once a minute. Only fall back to a direct query if the
// persisted observation stays stale, or no observation appears after opening.
const CODEX_FALLBACK_STALE_MS = 150_000;
const CODEX_VISIBILITY_GRACE_MS = 20_000;

export function codexQuotaFallbackDue(
  rows: readonly CodexQuota[],
  now: number,
  lastAttemptAt: number,
  visibleSince: number,
): boolean {
  if (now - visibleSince < CODEX_VISIBILITY_GRACE_MS) return false;
  if (lastAttemptAt > 0 && now - lastAttemptAt < CODEX_FALLBACK_STALE_MS) return false;
  const newest = rows.reduce((latest, row) => Math.max(latest, row.observed_at_ms), 0);
  return newest === 0 || now - newest >= CODEX_FALLBACK_STALE_MS;
}

export function filterActiveCodexQuotas(rows: readonly CodexQuota[]): CodexQuota[] {
  const poolKey = (row: CodexQuota) => JSON.stringify([row.source_id, row.pool_id]);
  const latest = new Map<string, number>();
  for (const row of rows) {
    const key = poolKey(row);
    latest.set(key, Math.max(latest.get(key) ?? 0, row.observed_at_ms));
  }
  return rows.filter((row) => row.observed_at_ms === latest.get(poolKey(row)));
}

export function groupUpcomingResets<T extends { reset_at_ms: number | null; observed_at_ms: number }>(
  rows: readonly T[],
  now: number,
) {
  const tomorrow = new Date(now);
  tomorrow.setHours(24, 0, 0, 0);
  const midnight = tomorrow.getTime();
  const upcoming = rows
    .flatMap((row) => {
      const resetAt = row.reset_at_ms;
      return resetAt !== null && resetAt > now && !quotaIsStale(row.observed_at_ms, now)
        ? [{ ...row, reset_at_ms: resetAt }]
        : [];
    })
    .sort((a, b) => a.reset_at_ms - b.reset_at_ms);

  return [
    { label: '今天', rows: upcoming.filter((row) => row.reset_at_ms < midnight) },
    { label: '之后', rows: upcoming.filter((row) => row.reset_at_ms >= midnight) },
  ].filter((group) => group.rows.length > 0);
}
