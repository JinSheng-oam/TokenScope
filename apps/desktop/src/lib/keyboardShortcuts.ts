export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

export function hasOpenModal(root: Pick<Document, 'querySelector'> = document): boolean {
  return Boolean(root.querySelector('dialog[open], [role="dialog"][aria-modal="true"]'));
}

export function findVisiblePageSearchInput(root: Pick<Document, 'querySelectorAll'> = document): HTMLInputElement | null {
  const candidates = root.querySelectorAll<HTMLInputElement>('input[data-page-search]');
  for (const input of candidates) {
    if (!input.disabled && !input.closest('[hidden]')) return input;
  }
  return null;
}

export type GlobalShortcutAction = 'focus-search' | 'open-sessions-search' | 'refresh' | null;

export function matchGlobalShortcut(
  event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey' | 'defaultPrevented' | 'isComposing' | 'target'>,
  options: { modalOpen: boolean; hasPageSearch: boolean },
): GlobalShortcutAction {
  if (event.defaultPrevented || event.isComposing || options.modalOpen) return null;

  const key = event.key.toLowerCase();
  const mod = event.ctrlKey || event.metaKey;

  if (mod && !event.altKey && !event.shiftKey && key === 'k') {
    return options.hasPageSearch ? 'focus-search' : 'open-sessions-search';
  }

  if (!mod && !event.altKey && !event.shiftKey && event.key === '/' && !isEditableTarget(event.target)) {
    return options.hasPageSearch ? 'focus-search' : null;
  }

  if (
    (mod && !event.altKey && !event.shiftKey && key === 'r') ||
    (!mod && !event.altKey && !event.shiftKey && event.key === 'F5')
  ) {
    return 'refresh';
  }

  return null;
}
