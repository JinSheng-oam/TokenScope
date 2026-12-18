// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import SessionsPage from './SessionsPage.svelte';
import type { SessionFilterOptions, SessionUsage, SessionUsagePage } from './types';

function makeSession(id = 'sess-1'): SessionUsage {
  return {
    session_id: id,
    tool_id: 'codex',
    total_tokens: 1200,
    usage_record_count: 3,
    exact_records: 3,
    aggregate_records: 0,
    estimated_records: 0,
    unknown_precision_records: 0,
    untimed_records: 0,
    model_count: 1,
    known_response_count: 2,
    unknown_response_count: 0,
    last_event_at_ms: 1700000000000,
    activity_observed_at_ms: null,
    display_name: '测试会话',
    project_ids: [],
    models: [{ model_id: 'gpt-6.1', total_tokens: 1200, record_count: 3 }],
  };
}

function baseProps(overrides: Record<string, unknown> = {}) {
  const sessionPage: SessionUsagePage = {
    sessions: [makeSession()],
    total: 1,
    offset: 0,
    limit: 7,
  };
  const sessionFilterOptions: SessionFilterOptions = {
    tools: [{ key: 'codex', label: 'Codex', session_count: 1 }],
    models: [{ key: 'gpt-6.1', label: 'gpt-6.1', session_count: 1 }],
    projects: [],
  };
  return {
    sessionPage,
    sessionPageStart: 1,
    sessionPageEnd: 1,
    range: '7d' as const,
    rangeLabel: '近 7 天',
    timeZone: 'UTC',
    sessionSearch: 'bug',
    sessionToolFilter: 'codex',
    sessionModelFilter: '',
    sessionProjectFilter: '',
    sessionLoading: false,
    sessionError: '',
    sessionOffset: 0,
    pendingSessionDeleteKey: '',
    deletingSessionKey: '',
    sessionActionMessage: '',
    sessionActionError: '',
    sessionFilterOptions,
    hasSessionFilters: true,
    refreshing: false,
    sessionActionKey: (s: Pick<SessionUsage, 'tool_id' | 'session_id'>) => `${s.tool_id}:${s.session_id}`,
    onScheduleSessionAnalysis: vi.fn(),
    onClearSessionFilters: vi.fn(),
    onSessionPage: vi.fn(async () => {}),
    getSessionProjectLabel: () => '',
    onRequestSessionDelete: vi.fn(),
    onCancelSessionDelete: vi.fn(),
    onConfirmSessionDelete: vi.fn(async () => {}),
    onShowAllDates: vi.fn(),
    onLoadSessionAnalysis: vi.fn(async () => {}),
    ...overrides,
  };
}

describe('SessionsPage UX polish', () => {
  afterEach(() => {
    sessionStorage.clear();
  });

  it('supports inline search clearing and removing individual active filter pills', async () => {
    const props = baseProps();
    const { getByRole, queryByRole } = render(SessionsPage, { props });

    const activeRegion = getByRole('region', { name: '当前筛选条件' });
    expect(within(activeRegion).getByRole('button', { name: /关键词：bug/ })).toBeTruthy();
    expect(within(activeRegion).getByRole('button', { name: /工具：Codex/ })).toBeTruthy();

    await fireEvent.click(within(activeRegion).getByRole('button', { name: /工具：Codex/ }));
    expect(props.onScheduleSessionAnalysis).toHaveBeenCalledTimes(1);
    expect(queryByRole('button', { name: /工具：Codex/ })).toBeNull();

    const clearSearchBtn = getByRole('button', { name: '清空搜索' });
    await fireEvent.click(clearSearchBtn);
    expect(props.onScheduleSessionAnalysis).toHaveBeenCalledTimes(2);
    expect((getByRole('searchbox') as HTMLInputElement).value).toBe('');
  });

  it('preserves session sort field and direction across remounts', async () => {
    const props = baseProps({ hasSessionFilters: false, sessionSearch: '', sessionToolFilter: '' });
    const first = render(SessionsPage, { props });
    const sortBar = first.getByRole('group', { name: '会话排序，仅对本页生效' });
    const tokensSort = within(sortBar).getByRole('button', { name: /Token/ });
    await fireEvent.click(tokensSort);
    await fireEvent.click(tokensSort);
    expect(tokensSort.getAttribute('aria-pressed')).toBe('true');
    expect(tokensSort.textContent).toContain('↑');
    first.unmount();

    const second = render(SessionsPage, { props });
    const restoredSort = within(second.getByRole('group', { name: '会话排序，仅对本页生效' })).getByRole('button', { name: /Token/ });
    expect(restoredSort.getAttribute('aria-pressed')).toBe('true');
    expect(restoredSort.textContent).toContain('↑');
  });
});
