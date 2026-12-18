export async function copyToClipboard(text: string): Promise<boolean> {
  if (!text || typeof navigator === 'undefined' || !navigator.clipboard?.writeText) return false;
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function createCopyState(onChange: (copiedId: string) => void, durationMs = 1600) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let activeId = '';

  return {
    async copy(id: string, text: string = id): Promise<boolean> {
      const ok = await copyToClipboard(text);
      if (!ok) return false;
      activeId = id;
      onChange(id);
      if (timer !== undefined) clearTimeout(timer);
      timer = setTimeout(() => {
        if (activeId === id) {
          activeId = '';
          onChange('');
        }
        timer = undefined;
      }, durationMs);
      return true;
    },
    dispose() {
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      activeId = '';
    },
  };
}
