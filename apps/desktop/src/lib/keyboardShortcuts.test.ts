// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { matchGlobalShortcut } from './keyboardShortcuts';

function makeEvent(overrides: Partial<KeyboardEvent> = {}): KeyboardEvent {
  return {
    key: '',
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    defaultPrevented: false,
    isComposing: false,
    target: document.body,
    ...overrides,
  } as KeyboardEvent;
}

describe('matchGlobalShortcut', () => {
  it('focuses current page search on / when not typing in an input, and on Ctrl+K', () => {
    expect(matchGlobalShortcut(makeEvent({ key: '/' }), { modalOpen: false, hasPageSearch: true })).toBe('focus-search');
    expect(matchGlobalShortcut(makeEvent({ key: '/' }), { modalOpen: false, hasPageSearch: false })).toBeNull();

    const input = document.createElement('input');
    expect(matchGlobalShortcut(makeEvent({ key: '/', target: input }), { modalOpen: false, hasPageSearch: true })).toBeNull();

    expect(matchGlobalShortcut(makeEvent({ key: 'k', ctrlKey: true, target: input }), { modalOpen: false, hasPageSearch: true })).toBe('focus-search');
    expect(matchGlobalShortcut(makeEvent({ key: 'k', metaKey: true }), { modalOpen: false, hasPageSearch: false })).toBe('open-sessions-search');
  });

  it('maps Ctrl+R and F5 to smooth refresh while ignoring Shift hard reloads and open modals', () => {
    expect(matchGlobalShortcut(makeEvent({ key: 'r', ctrlKey: true }), { modalOpen: false, hasPageSearch: false })).toBe('refresh');
    expect(matchGlobalShortcut(makeEvent({ key: 'F5' }), { modalOpen: false, hasPageSearch: true })).toBe('refresh');
    expect(matchGlobalShortcut(makeEvent({ key: 'r', ctrlKey: true, shiftKey: true }), { modalOpen: false, hasPageSearch: false })).toBeNull();
    expect(matchGlobalShortcut(makeEvent({ key: 'k', ctrlKey: true }), { modalOpen: true, hasPageSearch: true })).toBeNull();
  });
});
