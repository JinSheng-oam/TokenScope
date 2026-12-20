import { get, writable } from 'svelte/store';
import { getAutostartEnabled, setAutostartEnabled, setThemePreference } from './api';
import { applyTheme, getInitialTheme, initThemeListener, type ThemeMode } from './theme';
import { applyTypography, readTypography, saveTypography, type Typography } from './typography';

const ROLLING_STORAGE_KEY = 'tokenscope.rollingNumbers';
const REFRESH_INTERVAL_STORAGE_KEY = 'tokenscope.refreshIntervalMs';
export const SHOW_AGENT_TOOLBOX_STORAGE_KEY = 'tokenscope.showAgentToolbox';
export const NAV_LAYOUT_STORAGE_KEY = 'tokenscope.navLayout';
export const CARD_STYLE_STORAGE_KEY = 'tokenscope.cardStyle';
export type NavLayoutMode = 'sidebar' | 'top';
export type CardStyleMode = 'classic' | 'visual';
export const DEFAULT_REFRESH_INTERVAL_MS = 300_000;
export const REFRESH_INTERVAL_OPTIONS = [15_000, 30_000, 60_000, 300_000, 900_000, 0] as const;
export type RefreshIntervalMs = (typeof REFRESH_INTERVAL_OPTIONS)[number];

function isRefreshIntervalMs(value: number): value is RefreshIntervalMs {
  return (REFRESH_INTERVAL_OPTIONS as readonly number[]).includes(value);
}

function readRefreshIntervalMs(): RefreshIntervalMs {
  if (typeof window === 'undefined') return DEFAULT_REFRESH_INTERVAL_MS;
  try {
    const raw = window.localStorage.getItem(REFRESH_INTERVAL_STORAGE_KEY);
    const parsed = raw === null ? Number.NaN : Number(raw);
    return isRefreshIntervalMs(parsed) ? parsed : DEFAULT_REFRESH_INTERVAL_MS;
  } catch {
    return DEFAULT_REFRESH_INTERVAL_MS;
  }
}

function writeRefreshIntervalMs(intervalMs: RefreshIntervalMs): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(REFRESH_INTERVAL_STORAGE_KEY, String(intervalMs));
  } catch {
    // Ignore storage write failures in restricted environments.
  }
}

function readRollingNumbersEnabled(): boolean {
  if (typeof window === 'undefined') return true;
  try {
    const raw = window.localStorage.getItem(ROLLING_STORAGE_KEY);
    return raw === null ? true : raw !== 'false';
  } catch {
    return true;
  }
}

function writeRollingNumbersEnabled(enabled: boolean): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(ROLLING_STORAGE_KEY, String(enabled));
  } catch {
    // Ignore storage write failures in restricted environments.
  }
}

function readShowAgentToolbox(): boolean {
  if (typeof window === 'undefined') return true;
  try {
    const raw = window.localStorage.getItem(SHOW_AGENT_TOOLBOX_STORAGE_KEY);
    if (raw === null) return true;
    return raw !== 'false' && raw !== '0';
  } catch {
    return true;
  }
}

function writeShowAgentToolbox(enabled: boolean): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(SHOW_AGENT_TOOLBOX_STORAGE_KEY, String(enabled));
  } catch {
    // Ignore storage write failures in restricted environments.
  }
}

function readNavLayout(): NavLayoutMode {
  if (typeof window === 'undefined') return 'sidebar';
  try {
    return window.localStorage.getItem(NAV_LAYOUT_STORAGE_KEY) === 'top' ? 'top' : 'sidebar';
  } catch {
    return 'sidebar';
  }
}

function writeNavLayout(layout: NavLayoutMode): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(NAV_LAYOUT_STORAGE_KEY, layout);
  } catch {
    // Ignore storage write failures in restricted environments.
  }
}

function readCardStyle(): CardStyleMode {
  if (typeof window === 'undefined') return 'classic';
  try {
    return window.localStorage.getItem(CARD_STYLE_STORAGE_KEY) === 'visual' ? 'visual' : 'classic';
  } catch {
    return 'classic';
  }
}

function writeCardStyle(style: CardStyleMode): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(CARD_STYLE_STORAGE_KEY, style);
  } catch {
    // Ignore storage write failures in restricted environments.
  }
}

function applyCardStyle(style: CardStyleMode): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.cardStyle = style;
}

export type SettingsApi = {
  getAutostartEnabled: typeof getAutostartEnabled;
  setAutostartEnabled: typeof setAutostartEnabled;
  setThemePreference?: typeof setThemePreference;
};

export type SettingsRuntime = {
  api: SettingsApi;
  initialTheme: () => ThemeMode;
  initThemeListener: typeof initThemeListener;
};

export type SettingsControllerState = {
  theme: ThemeMode;
  typography: Typography;
  autostartEnabled: boolean;
  autostartLoaded: boolean;
  autostartBusy: boolean;
  autostartError: string;
  rollingNumbersEnabled: boolean;
  refreshIntervalMs: RefreshIntervalMs;
  showAgentToolbox: boolean;
  navLayout: NavLayoutMode;
  cardStyle: CardStyleMode;
};

export function createSettingsController(
  isRuntimeAvailable: () => boolean,
  runtime: SettingsRuntime = {
    api: { getAutostartEnabled, setAutostartEnabled, setThemePreference },
    initialTheme: getInitialTheme,
    initThemeListener,
  },
) {
  const state = writable<SettingsControllerState>({
    theme: 'dark',
    typography: readTypography(),
    autostartEnabled: false,
    autostartLoaded: false,
    autostartBusy: false,
    autostartError: '',
    rollingNumbersEnabled: readRollingNumbersEnabled(),
    refreshIntervalMs: readRefreshIntervalMs(),
    showAgentToolbox: readShowAgentToolbox(),
    navLayout: readNavLayout(),
    cardStyle: readCardStyle(),
  });

  function update(patch: Partial<SettingsControllerState>) {
    state.update((current) => ({ ...current, ...patch }));
  }

  function setTheme(theme: ThemeMode) {
    applyTheme(theme);
    update({ theme });
    if (isRuntimeAvailable()) {
      void runtime.api.setThemePreference?.(theme).catch(() => {});
    }
  }

  function toggleRollingNumbers() {
    const next = !get(state).rollingNumbersEnabled;
    writeRollingNumbersEnabled(next);
    update({ rollingNumbersEnabled: next });
  }

  function setShowAgentToolbox(enabled: boolean) {
    writeShowAgentToolbox(enabled);
    update({ showAgentToolbox: enabled });
  }

  function toggleShowAgentToolbox() {
    setShowAgentToolbox(!get(state).showAgentToolbox);
  }

  function setNavLayout(layout: NavLayoutMode) {
    writeNavLayout(layout);
    update({ navLayout: layout });
  }

  function setCardStyle(style: CardStyleMode) {
    writeCardStyle(style);
    applyCardStyle(style);
    update({ cardStyle: style });
  }

  function setTypography(typography: Typography) {
    saveTypography(typography);
    update({ typography });
  }

  function setRefreshInterval(intervalMs: number) {
    if (!isRefreshIntervalMs(intervalMs)) return;
    writeRefreshIntervalMs(intervalMs);
    update({ refreshIntervalMs: intervalMs });
  }

  async function toggleAutostart() {
    const current = get(state);
    if (current.autostartBusy || !current.autostartLoaded || !isRuntimeAvailable()) return;
    update({ autostartBusy: true, autostartError: '' });
    try {
      update({ autostartEnabled: await runtime.api.setAutostartEnabled(!current.autostartEnabled) });
    } catch (error) {
      update({ autostartLoaded: false, autostartError: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ autostartBusy: false });
    }
  }

  async function refreshAutostart() {
    if (get(state).autostartBusy || !isRuntimeAvailable()) return;
    update({ autostartBusy: true, autostartError: '' });
    try {
      update({ autostartEnabled: await runtime.api.getAutostartEnabled(), autostartLoaded: true });
    } catch (error) {
      update({ autostartLoaded: false, autostartError: error instanceof Error ? error.message : String(error) });
    } finally {
      update({ autostartBusy: false });
    }
  }

  function mount() {
    setTheme(runtime.initialTheme());
    applyTypography(get(state).typography);
    const initialCardStyle = readCardStyle();
    applyCardStyle(initialCardStyle);
    update({
      rollingNumbersEnabled: readRollingNumbersEnabled(),
      refreshIntervalMs: readRefreshIntervalMs(),
      showAgentToolbox: readShowAgentToolbox(),
      navLayout: readNavLayout(),
      cardStyle: initialCardStyle,
    });
    const unlisten = runtime.initThemeListener(() => {});
    if (isRuntimeAvailable()) {
      void refreshAutostart();
    }
    return unlisten;
  }

  return { state, setTheme, setTypography, toggleRollingNumbers, setShowAgentToolbox, toggleShowAgentToolbox, setNavLayout, setCardStyle, setRefreshInterval, toggleAutostart, refreshAutostart, mount };
}
