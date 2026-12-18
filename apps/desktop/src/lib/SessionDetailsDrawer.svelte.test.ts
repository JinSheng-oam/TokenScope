// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import SessionDetailsDrawer from './SessionDetailsDrawer.svelte';
import type { SessionUsage } from './types';

describe('SessionDetailsDrawer copy feedback', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('copies the full session id when clicking the session id pill', async () => {
    vi.spyOn(HTMLDialogElement.prototype, 'showModal').mockImplementation(function (this: HTMLDialogElement) {
      this.setAttribute('open', '');
    });
    vi.spyOn(HTMLDialogElement.prototype, 'close').mockImplementation(function (this: HTMLDialogElement) {
      this.removeAttribute('open');
    });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const session: SessionUsage = {
      session_id: 'session-1234567890',
      tool_id: 'codex',
      total_tokens: 1000,
      usage_record_count: 1,
      exact_records: 1,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
      untimed_records: 0,
      model_count: 1,
      known_response_count: 1,
      unknown_response_count: 0,
      last_event_at_ms: 1700000000000,
      activity_observed_at_ms: null,
      display_name: '测试会话',
      project_ids: [],
      models: [{ model_id: 'gpt-6.1', total_tokens: 1000, record_count: 1 }],
    };

    const { getByRole } = render(SessionDetailsDrawer, {
      props: {
        session,
        projects: [],
        rangeLabel: '近 7 天',
        historyLabel: null,
        actionError: '',
        confirming: false,
        deleting: false,
        deleteDisabled: false,
        onClose: vi.fn(),
        onHistory: vi.fn(),
        onRequestDelete: vi.fn(),
        onCancelDelete: vi.fn(),
        onConfirmDelete: vi.fn(),
      },
    });

    const idBtn = getByRole('button', { name: '复制会话 ID' });
    expect(idBtn.textContent).toContain('34567890');
    await fireEvent.click(idBtn);
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('session-1234567890'));
    await waitFor(() => expect(idBtn.textContent).toContain('已复制'));
  });
});
