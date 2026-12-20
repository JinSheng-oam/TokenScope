<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";

  let isMaximized = false;

  const isWindows =
    typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  const hasTauriWindow =
    typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

  async function syncMaximizedState() {
    if (!isWindows || !hasTauriWindow) return;
    try {
      isMaximized = await getCurrentWindow().isMaximized();
    } catch {
      // Ignore in non-Tauri preview environments.
    }
  }

  async function minimizeWindow() {
    if (!hasTauriWindow) return;
    try {
      await getCurrentWindow().minimize();
    } catch {
      // Ignore window action errors outside desktop runtime.
    }
  }

  async function toggleMaximizeWindow() {
    if (!hasTauriWindow) return;
    try {
      const win = getCurrentWindow();
      await win.toggleMaximize();
      isMaximized = await win.isMaximized();
    } catch {
      // Ignore window action errors outside desktop runtime.
    }
  }

  async function closeWindow() {
    if (!hasTauriWindow) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore window action errors outside desktop runtime.
    }
  }

  onMount(() => {
    if (!isWindows || !hasTauriWindow) return;
    let unlisten: (() => void) | undefined;
    void syncMaximizedState();
    try {
      getCurrentWindow()
        .onResized(() => {
          void syncMaximizedState();
        })
        .then((fn) => {
          unlisten = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore listener setup errors outside desktop runtime.
    }
    return () => {
      unlisten?.();
    };
  });
</script>

{#if isWindows}
  <div class="window-controls" role="group" aria-label="窗口控制">
    <button
      type="button"
      class="window-ctrl-btn"
      aria-label="最小化"
      title="最小化"
      onclick={() => void minimizeWindow()}
    >
      <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round">
        <line x1="2" y1="6" x2="10" y2="6" />
      </svg>
    </button>
    <button
      type="button"
      class="window-ctrl-btn"
      aria-label={isMaximized ? "还原窗口" : "最大化"}
      title={isMaximized ? "还原窗口" : "最大化"}
      onclick={() => void toggleMaximizeWindow()}
    >
      {#if isMaximized}
        <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.15" stroke-linejoin="round">
          <rect x="2.2" y="3.8" width="6" height="6" rx="0.8" />
          <path d="M3.8 3.8V2.6a.8.8 0 0 1 .8-.8h4.8a.8.8 0 0 1 .8.8v4.8a.8.8 0 0 1-.8.8H8.2" />
        </svg>
      {:else}
        <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.15" stroke-linejoin="round">
          <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="0.9" />
        </svg>
      {/if}
    </button>
    <button
      type="button"
      class="window-ctrl-btn close"
      aria-label="关闭窗口"
      title="关闭窗口"
      onclick={() => void closeWindow()}
    >
      <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round">
        <line x1="2.6" y1="2.6" x2="9.4" y2="9.4" />
        <line x1="9.4" y1="2.6" x2="2.6" y2="9.4" />
      </svg>
    </button>
  </div>
{/if}
