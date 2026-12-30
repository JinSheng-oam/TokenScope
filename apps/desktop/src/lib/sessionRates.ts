import { invoke } from '@tauri-apps/api/core';
import { writable } from 'svelte/store';
import { formatCompactTokens } from './dashboardView';
import type { SessionActivity, SessionUsage } from './types';

type SessionKey = Pick<SessionUsage, 'tool_id' | 'session_id'>;
type OutputSpeed = NonNullable<SessionActivity['output_speed']>;
const sessionKey = (session: SessionKey) => `${session.tool_id}:${session.session_id}`;

export type SessionRates = ReadonlyMap<string, OutputSpeed>;
export type SpeedRateMode = 'decode' | 'total';

export const SPEED_RATE_MODE_STORAGE_KEY = 'tokenscope.speedRateMode';

function readStoredSpeedRateMode(): SpeedRateMode {
  try {
    if (typeof localStorage === 'undefined') return 'decode';
    return localStorage.getItem(SPEED_RATE_MODE_STORAGE_KEY) === 'total' ? 'total' : 'decode';
  } catch {
    return 'decode';
  }
}

export const speedRateMode = writable<SpeedRateMode>(readStoredSpeedRateMode());

let speedModeSyncTimer: ReturnType<typeof setTimeout> | undefined;
if (typeof window !== 'undefined') {
  speedRateMode.subscribe((mode) => {
    if (!('__TAURI_INTERNALS__' in window)) return;
    if (speedModeSyncTimer !== undefined) clearTimeout(speedModeSyncTimer);
    speedModeSyncTimer = setTimeout(() => {
      void invoke('sync_widget_speed_mode', { includeTtft: mode === 'total' }).catch(() => {});
    }, 100);
  });
}

export function setSpeedRateMode(mode: SpeedRateMode): void {
  const next: SpeedRateMode = mode === 'total' ? 'total' : 'decode';
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(SPEED_RATE_MODE_STORAGE_KEY, next);
    }
  } catch {
    // Keep in-memory preference when storage is unavailable.
  }
  speedRateMode.set(next);
}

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

function hasSeparateTtft(speed: OutputSpeed): boolean {
  return speed.ttft_ms != null && speed.ttft_ms > 0 && speed.kind !== 'live_turn_est' && speed.kind !== 'request_est';
}

function effectiveDurationMs(speed: OutputSpeed, mode: SpeedRateMode): number {
  if (mode === 'total' && hasSeparateTtft(speed)) {
    return speed.generation_ms + (speed.ttft_ms ?? 0);
  }
  return speed.generation_ms;
}

export function sessionRateTitle(
  rates: SessionRates | null,
  session: SessionKey,
  nowMs?: number,
  mode: SpeedRateMode = 'decode'
): string {
  const speed = rates?.get(sessionKey(session));
  const reqSuffix = speed?.request_count && speed.request_count > 1 ? `（共 ${speed.request_count} 次请求）` : '';
  const includeTtft = mode === 'total' && speed != null && hasSeparateTtft(speed);
  const ttftSuffix =
    speed?.ttft_ms != null && speed.ttft_ms >= 0
      ? includeTtft
        ? `（TTFT ${(speed.ttft_ms / 1000).toFixed(1)}s · 解码 ${(speed.generation_ms / 1000).toFixed(1)}s · 总计 ${((speed.ttft_ms + speed.generation_ms) / 1000).toFixed(1)}s）`
        : `（TTFT ${(speed.ttft_ms / 1000).toFixed(1)}s · 解码 ${(speed.generation_ms / 1000).toFixed(1)}s）`
      : '';
  const historySuffix =
    nowMs != null && speed && speed.kind !== 'live_turn_est' && nowMs - speed.completed_at_ms > HISTORICAL_RATE_AGE_MS
      ? '（已保存历史快照）'
      : '';
  switch (speed?.kind) {
    case 'ag_decode':
      if (includeTtft) {
        return speed.request_count && speed.request_count > 1
          ? `Antigravity 近 ${speed.request_count} 次有效响应（解码 ≥1s，已过滤缓冲异常）端到端速度：输出 Token（含推理）÷（完成时间 − 发起时间，含首字等待）${ttftSuffix}${historySuffix}。`
          : `Antigravity 最近一次有效响应（解码 ≥1s）端到端速度：输出 Token（含推理）÷（完成时间 − 发起时间，含首字等待）${ttftSuffix}${historySuffix}。`;
      }
      if (speed.request_count && speed.request_count > 1) {
        return `Antigravity 近 ${speed.request_count} 次有效响应（解码 ≥1s，已过滤缓冲异常）纯解码速度中位数：输出 Token（含推理）÷（完成时间 − 首字到达时间）${ttftSuffix}${historySuffix}。`;
      }
      return `Antigravity 最近一次有效响应（解码 ≥1s）纯解码速度：输出 Token（含推理）÷（完成时间 − 首字到达时间）${ttftSuffix}${historySuffix}。`;
    case 'claude_decode':
      return includeTtft
        ? `Claude Code 最近一次响应端到端速度：输出 Token ÷（生成耗时 + 首字等待）${ttftSuffix}${historySuffix}。`
        : `Claude Code 最近一次响应生成速度：输出 Token ÷（由思考/工具流式耗时拆分的生成耗时）${ttftSuffix}${historySuffix}。`;
    case 'dsh_decode':
      return includeTtft
        ? `DeepSeek Harness 最近一次响应端到端速度：输出 Token ÷（生成耗时 + 首字等待）${ttftSuffix}${historySuffix}。`
        : `DeepSeek Harness 最近一次响应生成速度：输出 Token ÷（首个流式分块到完成的时间）${ttftSuffix}${historySuffix}。`;
    case 'live_turn_est':
      return `Codex 进行中实时估算速度${reqSuffix}：本轮已生成输出 Token ÷（最近响应时间 − 回合开始 − 工具执行并集时间）。`;
    case 'turn_est':
      return includeTtft
        ? `Codex 回合端到端估算速度${reqSuffix}：回合输出 Token（含推理）÷（总耗时 − 工具执行并集时间，含首字等待）${ttftSuffix}${historySuffix}。`
        : `Codex 回合估算输出速度${reqSuffix}：回合输出 Token（含推理）÷（总耗时 − 首字等待 − 工具执行并集时间）${historySuffix}。`;
    case 'request_est':
      if (session.tool_id === 'claude') {
        return `Claude Code 最近一次请求估算输出速度：输出 Token ÷ 请求总耗时（含首字等待）${historySuffix}。`;
      }
      if (session.tool_id === 'deepseek-harness') {
        return `DeepSeek Harness 最近一次请求估算输出速度：输出 Token ÷ 请求总耗时（含首字等待）${historySuffix}。`;
      }
      return `Pi Agent 最近一次请求估算输出速度：输出 Token ÷ 请求总耗时 durationMs（含首字等待）${historySuffix}。`;
    case 'decode':
    default:
      return includeTtft
        ? `Codex 单次端到端速度：模型输出 Token（含推理）÷ 回合总耗时（含首字等待）${ttftSuffix}${historySuffix}。`
        : `Codex 单次纯输出速度：模型输出 Token（含推理）÷ 首个 Token 到回合结束的时间${historySuffix}。`;
  }
}

export function sessionRateLabel(
  rates: SessionRates | null,
  session: SessionKey,
  nowMs: number,
  mode: SpeedRateMode = 'decode'
): string | null {
  const speed = getFreshSpeed(rates, session, nowMs);
  if (!speed) return null;
  const includeTtft = mode === 'total' && hasSeparateTtft(speed);
  const perSecond = (speed.output_tokens * 1000) / effectiveDurationMs(speed, mode);
  const display = perSecond < 1 ? '<1' : perSecond < 100 ? perSecond.toFixed(1) : formatCompactTokens(perSecond);
  switch (speed.kind) {
    case 'ag_decode':
    case 'claude_decode':
    case 'dsh_decode':
      return includeTtft ? `端到端 ≈ ${display} Token/s` : `输出 ≈ ${display} Token/s`;
    case 'live_turn_est':
      return `实时 ≈ ${display} Token/s`;
    case 'turn_est':
      return includeTtft ? `回合端到端 ≈ ${display} Token/s` : `回合 ≈ ${display} Token/s`;
    case 'request_est':
      return `请求 ≈ ${display} Token/s`;
    case 'decode':
    default:
      return includeTtft ? `上次端到端 ≈ ${display} Token/s` : `上次输出 ≈ ${display} Token/s`;
  }
}
