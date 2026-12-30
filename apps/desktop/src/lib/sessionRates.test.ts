import { get } from 'svelte/store';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  buildSessionRates,
  isHistoricalSessionRate,
  isLiveSessionRate,
  mergeSessionRates,
  sessionRateLabel,
  sessionRateTitle,
  setSpeedRateMode,
  SPEED_RATE_MODE_STORAGE_KEY,
  speedRateMode,
} from './sessionRates';
import type { SessionActivity } from './types';

describe('sessionRates', () => {
  const now = 1_800_000_000_000;

  it('formats decode, multi-tool turn, live turn, and Pi request speeds honestly', () => {
    const activities: SessionActivity[] = [
      {
        tool_id: 'codex',
        session_id: 's-decode',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 120, generation_ms: 3000, completed_at_ms: now - 10_000, kind: 'decode', request_count: 1 },
      },
      {
        tool_id: 'codex',
        session_id: 's-turn',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 350, generation_ms: 10_000, completed_at_ms: now - 10 * 60_000, kind: 'turn_est', request_count: 4 },
      },
      {
        tool_id: 'codex',
        session_id: 's-live',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 160, generation_ms: 4000, completed_at_ms: now - 5_000, kind: 'live_turn_est', request_count: 2 },
      },
      {
        tool_id: 'antigravity',
        session_id: 's-ag',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 1576, generation_ms: 4489, completed_at_ms: now - 5_000, kind: 'ag_decode', request_count: 1, ttft_ms: 11_627 },
      },
      {
        tool_id: 'claude',
        session_id: 's-claude-decode',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 933, generation_ms: 6_268, completed_at_ms: now - 5_000, kind: 'claude_decode', request_count: 1, ttft_ms: 1_811 },
      },
      {
        tool_id: 'claude',
        session_id: 's-claude-req',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 520, generation_ms: 16_093, completed_at_ms: now - 15 * 60_000, kind: 'request_est', request_count: 1 },
      },
      {
        tool_id: 'deepseek-harness',
        session_id: 's-dsh-decode',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 663, generation_ms: 5_529, completed_at_ms: now - 5_000, kind: 'dsh_decode', request_count: 1, ttft_ms: 3_760 },
      },
      {
        tool_id: 'pi',
        session_id: 's-pi',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 328, generation_ms: 12_000, completed_at_ms: now - 15 * 60_000, kind: 'request_est', request_count: 1 },
      },
    ];
    const rates = buildSessionRates(activities);

    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-decode' }, now)).toBe('上次输出 ≈ 40.0 Token/s');
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-turn' }, now)).toBe('回合 ≈ 35.0 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'codex', session_id: 's-turn' })).toContain('共 4 次请求');
    expect(sessionRateLabel(rates, { tool_id: 'antigravity', session_id: 's-ag' }, now)).toBe('输出 ≈ 351 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'antigravity', session_id: 's-ag' })).toContain('TTFT 11.6s');
    const agMedianRates = buildSessionRates([
      {
        tool_id: 'antigravity',
        session_id: 's-ag-med',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 15948, generation_ms: 47033, completed_at_ms: now - 5_000, kind: 'ag_decode', request_count: 7, ttft_ms: 6_838 },
      },
    ]);
    expect(sessionRateLabel(agMedianRates, { tool_id: 'antigravity', session_id: 's-ag-med' }, now)).toBe('输出 ≈ 339 Token/s');
    expect(sessionRateTitle(agMedianRates, { tool_id: 'antigravity', session_id: 's-ag-med' })).toContain('近 7 次有效响应');
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-live' }, now)).toBe('实时 ≈ 40.0 Token/s');
    expect(isLiveSessionRate(rates, { tool_id: 'codex', session_id: 's-live' }, now)).toBe(true);
    expect(isLiveSessionRate(rates, { tool_id: 'codex', session_id: 's-turn' }, now)).toBe(false);
    expect(sessionRateLabel(rates, { tool_id: 'claude', session_id: 's-claude-decode' }, now)).toBe('输出 ≈ 149 Token/s');
    expect(sessionRateLabel(rates, { tool_id: 'claude', session_id: 's-claude-decode' }, now, 'total')).toBe('端到端 ≈ 115 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'claude', session_id: 's-claude-decode' })).toContain('Claude Code');
    expect(sessionRateLabel(rates, { tool_id: 'claude', session_id: 's-claude-req' }, now)).toBe('请求 ≈ 32.3 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'claude', session_id: 's-claude-req' })).toContain('Claude Code');
    expect(sessionRateLabel(rates, { tool_id: 'deepseek-harness', session_id: 's-dsh-decode' }, now)).toBe('输出 ≈ 120 Token/s');
    expect(sessionRateLabel(rates, { tool_id: 'deepseek-harness', session_id: 's-dsh-decode' }, now, 'total')).toBe('端到端 ≈ 71.4 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'deepseek-harness', session_id: 's-dsh-decode' })).toContain('DeepSeek Harness');
    expect(sessionRateLabel(rates, { tool_id: 'pi', session_id: 's-pi' }, now)).toBe('请求 ≈ 27.3 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'pi', session_id: 's-pi' })).toContain('durationMs');
  });

  it('retains completed historical speeds past 30 minutes while expiring stale live speeds', () => {
    const rates = buildSessionRates([
      {
        tool_id: 'codex',
        session_id: 's-old',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 100, generation_ms: 2000, completed_at_ms: now - 31 * 60_000, kind: 'turn_est' },
      },
      {
        tool_id: 'codex',
        session_id: 's-stale-live',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 100, generation_ms: 2000, completed_at_ms: now - 21 * 60_000, kind: 'live_turn_est' },
      },
    ]);
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-old' }, now)).toBe('回合 ≈ 50.0 Token/s');
    expect(isHistoricalSessionRate(rates, { tool_id: 'codex', session_id: 's-old' }, now)).toBe(true);
    expect(sessionRateTitle(rates, { tool_id: 'codex', session_id: 's-old' }, now)).toContain('已保存历史快照');
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-stale-live' }, now)).toBeNull();
  });

  it('merges saved history with live activity using recency precedence', () => {
    const merged = mergeSessionRates(
      [
        {
          tool_id: 'codex',
          session_id: 's-active',
          state: 'generating',
          observed_at_ms: now,
          display_name: null,
          model_id: null,
          output_speed: { output_tokens: 160, generation_ms: 4000, completed_at_ms: now - 5_000, kind: 'live_turn_est' },
        },
        {
          tool_id: 'codex',
          session_id: 's-older',
          state: 'recent',
          observed_at_ms: now,
          display_name: null,
          model_id: null,
          output_speed: { output_tokens: 100, generation_ms: 5000, completed_at_ms: now - 60_000, kind: 'decode' },
        },
      ],
      {
        'codex:s-active': { output_tokens: 200, generation_ms: 4000, completed_at_ms: now - 120_000, kind: 'decode' },
        'codex:s-older': { output_tokens: 300, generation_ms: 5000, completed_at_ms: now - 10_000, kind: 'turn_est' },
        'codex:s-saved': { output_tokens: 400, generation_ms: 8000, completed_at_ms: now - 3 * 3600_000, kind: 'decode' },
      }
    );
    expect(sessionRateLabel(merged, { tool_id: 'codex', session_id: 's-active' }, now)).toBe('实时 ≈ 40.0 Token/s');
    expect(sessionRateLabel(merged, { tool_id: 'codex', session_id: 's-older' }, now)).toBe('回合 ≈ 60.0 Token/s');
    expect(sessionRateLabel(merged, { tool_id: 'codex', session_id: 's-saved' }, now)).toBe('上次输出 ≈ 50.0 Token/s');
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('includes TTFT in end-to-end mode and persists the selected preference', () => {
    const store = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => { store.set(key, value); },
      removeItem: (key: string) => { store.delete(key); },
    });
    const rates = buildSessionRates([
      {
        tool_id: 'antigravity',
        session_id: 's-ag',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 15_948, generation_ms: 47_033, completed_at_ms: now - 5_000, kind: 'ag_decode', request_count: 7, ttft_ms: 6_838 },
      },
      {
        tool_id: 'codex',
        session_id: 's-codex',
        state: 'recent',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 120, generation_ms: 3_000, completed_at_ms: now - 5_000, kind: 'decode', request_count: 1, ttft_ms: 3_000 },
      },
      {
        tool_id: 'codex',
        session_id: 's-live',
        state: 'generating',
        observed_at_ms: now,
        display_name: null,
        model_id: null,
        output_speed: { output_tokens: 160, generation_ms: 4_000, completed_at_ms: now - 5_000, kind: 'live_turn_est', request_count: 2 },
      },
    ]);
    expect(sessionRateLabel(rates, { tool_id: 'antigravity', session_id: 's-ag' }, now, 'total')).toBe('端到端 ≈ 296 Token/s');
    expect(sessionRateTitle(rates, { tool_id: 'antigravity', session_id: 's-ag' }, now, 'total')).toContain('总计 53.9s');
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-codex' }, now, 'total')).toBe('上次端到端 ≈ 20.0 Token/s');
    expect(sessionRateLabel(rates, { tool_id: 'codex', session_id: 's-live' }, now, 'total')).toBe('实时 ≈ 40.0 Token/s');

    setSpeedRateMode('total');
    expect(get(speedRateMode)).toBe('total');
    expect(localStorage.getItem(SPEED_RATE_MODE_STORAGE_KEY)).toBe('total');
    setSpeedRateMode('decode');
    expect(get(speedRateMode)).toBe('decode');
    expect(localStorage.getItem(SPEED_RATE_MODE_STORAGE_KEY)).toBe('decode');
  });
});
