import { formatCompactTokens } from './dashboardView';
import type { SessionActivity, SessionUsage } from './types';

type SessionKey = Pick<SessionUsage, 'tool_id' | 'session_id'>;
type OutputSpeed = NonNullable<SessionActivity['output_speed']>;
const sessionKey = (session: SessionKey) => `${session.tool_id}:${session.session_id}`;

export type SessionRates = ReadonlyMap<string, OutputSpeed>;

const HISTORICAL_RATE_AGE_MS = 30 * 60_000;
const LIVE_RATE_TTL_MS = 20 * 60_000;

export function buildSessionRates(sessions: SessionActivity[]): SessionRates {
  const rates = new Map<string, OutputSpeed>();
  for (const session of sessions) {
    if (session.output_speed) rates.set(sessionKey(session), session.output_speed);
  }
  return rates;
}

export function mergeSessionRates(
  sessions: SessionActivity[],
  history: Record<string, OutputSpeed>
): SessionRates {
  const rates = new Map<string, OutputSpeed>();
  for (const [key, speed] of Object.entries(history)) {
    if (speed.generation_ms > 0 && speed.output_tokens > 0 && speed.kind !== 'live_turn_est') {
      rates.set(key, speed);
    }
  }
  for (const session of sessions) {
    const speed = session.output_speed;
    if (!speed || speed.generation_ms <= 0 || speed.output_tokens <= 0) continue;
    const key = sessionKey(session);
    const existing = rates.get(key);
    if (!existing || speed.kind === 'live_turn_est' || speed.completed_at_ms >= existing.completed_at_ms) {
      rates.set(key, speed);
    }
  }
  return rates;
}

function getFreshSpeed(rates: SessionRates | null, session: SessionKey, nowMs: number): OutputSpeed | null {
  const speed = rates?.get(sessionKey(session));
  if (!speed || speed.generation_ms <= 0 || speed.output_tokens <= 0) return null;
  if (speed.kind === 'live_turn_est' && nowMs - speed.completed_at_ms > LIVE_RATE_TTL_MS) return null;
  return speed;
}

export function isLiveSessionRate(rates: SessionRates | null, session: SessionKey, nowMs: number): boolean {
  return getFreshSpeed(rates, session, nowMs)?.kind === 'live_turn_est';
}

export function isHistoricalSessionRate(rates: SessionRates | null, session: SessionKey, nowMs: number): boolean {
  const speed = getFreshSpeed(rates, session, nowMs);
  if (!speed || speed.kind === 'live_turn_est') return false;
  return nowMs - speed.completed_at_ms > HISTORICAL_RATE_AGE_MS;
}

export function sessionRateTitle(rates: SessionRates | null, session: SessionKey, nowMs?: number): string {
  const speed = rates?.get(sessionKey(session));
  const reqSuffix = speed?.request_count && speed.request_count > 1 ? `（共 ${speed.request_count} 次请求）` : '';
  const ttftSuffix =
    speed?.ttft_ms != null && speed.ttft_ms >= 0
      ? `（TTFT ${(speed.ttft_ms / 1000).toFixed(1)}s · 解码 ${(speed.generation_ms / 1000).toFixed(1)}s）`
      : '';
  const historySuffix =
    nowMs != null && speed && speed.kind !== 'live_turn_est' && nowMs - speed.completed_at_ms > HISTORICAL_RATE_AGE_MS
      ? '（已保存历史快照）'
      : '';
  switch (speed?.kind) {
    case 'ag_decode':
      if (speed.request_count && speed.request_count > 1) {
        return `Antigravity 近 ${speed.request_count} 次有效响应（解码 ≥1s，已过滤缓冲异常）纯解码速度中位数：输出 Token（含推理）÷（完成时间 − 首字到达时间）${ttftSuffix}${historySuffix}。`;
      }
      return `Antigravity 最近一次有效响应（解码 ≥1s）纯解码速度：输出 Token（含推理）÷（完成时间 − 首字到达时间）${ttftSuffix}${historySuffix}。`;
    case 'live_turn_est':
      return `Codex 进行中实时估算速度${reqSuffix}：本轮已生成输出 Token ÷（最近响应时间 − 回合开始 − 工具执行并集时间）。`;
    case 'turn_est':
      return `Codex 回合估算输出速度${reqSuffix}：回合输出 Token（含推理）÷（总耗时 − 首字等待 − 工具执行并集时间）${historySuffix}。`;
    case 'request_est':
      return `Pi Agent 最近一次请求估算输出速度：输出 Token ÷ 请求总耗时 durationMs（含首字等待）${historySuffix}。`;
    case 'decode':
    default:
      return `Codex 单次纯输出速度：模型输出 Token（含推理）÷ 首个 Token 到回合结束的时间${historySuffix}。`;
  }
}

export function sessionRateLabel(rates: SessionRates | null, session: SessionKey, nowMs: number): string | null {
  const speed = getFreshSpeed(rates, session, nowMs);
  if (!speed) return null;
  const perSecond = (speed.output_tokens * 1000) / speed.generation_ms;
  const display = perSecond < 1 ? '<1' : perSecond < 100 ? perSecond.toFixed(1) : formatCompactTokens(perSecond);
  switch (speed.kind) {
    case 'ag_decode':
      return `输出 ≈ ${display} Token/s`;
    case 'live_turn_est':
      return `实时 ≈ ${display} Token/s`;
    case 'turn_est':
      return `回合 ≈ ${display} Token/s`;
    case 'request_est':
      return `请求 ≈ ${display} Token/s`;
    case 'decode':
    default:
      return `上次输出 ≈ ${display} Token/s`;
  }
}
