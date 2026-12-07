import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  createSettingsController,
  DEFAULT_REFRESH_INTERVAL_MS,
  type SettingsControllerState,
} from './settingsController';

function state(controller: ReturnType<typeof createSettingsController>): SettingsControllerState {
  let result = undefined as SettingsControllerState | undefined;
  controller.state.subscribe((value) => { result = value; })();
  return result!;
}

describe('settings controller', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('loads autostart without blocking and persists the toggled value', async () => {
    const api = {
      getAutostartEnabled: vi.fn().mockResolvedValue(true),
      setAutostartEnabled: vi.fn().mockResolvedValue(false),
    };
    const settings = createSettingsController(() => true, {
      api,
      initialTheme: () => 'system',
      initThemeListener: () => () => {},
    });
    settings.mount();
    await vi.waitFor(() => expect(state(settings).autostartEnabled).toBe(true));

    await settings.toggleAutostart();

    expect(api.setAutostartEnabled).toHaveBeenCalledWith(false);
    expect(state(settings)).toMatchObject({
      theme: 'system',
      autostartEnabled: false,
      autostartBusy: false,
      autostartError: '',
    });
  });

  it('waits for the actual startup state before allowing a change', async () => {
    let resolveRead!: (enabled: boolean) => void;
    const api = {
      getAutostartEnabled: vi.fn(() => new Promise<boolean>((resolve) => { resolveRead = resolve; })),
      setAutostartEnabled: vi.fn().mockResolvedValue(false),
    };
    const settings = createSettingsController(() => true, {
      api, initialTheme: () => 'system', initThemeListener: () => () => {},
    });
    settings.mount();
    expect(state(settings)).toMatchObject({ autostartLoaded: false, autostartBusy: true });
    await settings.toggleAutostart();
    expect(api.setAutostartEnabled).not.toHaveBeenCalled();

    resolveRead(true);
    await vi.waitFor(() => expect(state(settings)).toMatchObject({ autostartLoaded: true, autostartEnabled: true, autostartBusy: false }));
    await settings.toggleAutostart();
    expect(api.setAutostartEnabled).toHaveBeenCalledWith(false);
  });

  it('reports an unknown state on failure and can reload the system setting', async () => {
    const api = {
      getAutostartEnabled: vi.fn().mockRejectedValueOnce(new Error('读取失败')).mockResolvedValue(true),
      setAutostartEnabled: vi.fn().mockRejectedValue(new Error('写入失败')),
    };
    const settings = createSettingsController(() => true, {
      api, initialTheme: () => 'dark', initThemeListener: () => () => {},
    });
    settings.mount();
    await vi.waitFor(() => expect(state(settings)).toMatchObject({ autostartLoaded: false, autostartError: '读取失败' }));
    await settings.toggleAutostart();
    expect(api.setAutostartEnabled).not.toHaveBeenCalled();
    await settings.refreshAutostart();
    expect(state(settings)).toMatchObject({ autostartLoaded: true, autostartEnabled: true, autostartError: '' });
    await settings.toggleAutostart();
    expect(state(settings)).toMatchObject({ autostartLoaded: false, autostartError: '写入失败' });
    await settings.refreshAutostart();
    expect(state(settings)).toMatchObject({ autostartLoaded: true, autostartEnabled: true, autostartError: '' });
  });

  it('persists a supported refresh interval and ignores unknown values', () => {
    const values = new Map<string, string>();
    vi.stubGlobal('window', {
      localStorage: {
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
      },
    });
    const settings = createSettingsController(() => false, {
      api: {
        getAutostartEnabled: vi.fn().mockResolvedValue(false),
        setAutostartEnabled: vi.fn().mockResolvedValue(false),
      },
      initialTheme: () => 'dark',
      initThemeListener: () => () => {},
    });

    expect(state(settings).refreshIntervalMs).toBe(DEFAULT_REFRESH_INTERVAL_MS);
    settings.setRefreshInterval(15_000);
    expect(state(settings).refreshIntervalMs).toBe(15_000);
    expect(values.get('tokenscope.refreshIntervalMs')).toBe('15000');

    settings.setRefreshInterval(12_345);
    expect(state(settings).refreshIntervalMs).toBe(15_000);
  });

  it('syncs theme preference to desktop backend on mount and change', () => {
    const api = {
      getAutostartEnabled: vi.fn().mockResolvedValue(false),
      setAutostartEnabled: vi.fn().mockResolvedValue(false),
      setThemePreference: vi.fn().mockResolvedValue(undefined),
    };
    const settings = createSettingsController(() => true, {
      api,
      initialTheme: () => 'light',
      initThemeListener: () => () => {},
    });

    settings.mount();
    expect(api.setThemePreference).toHaveBeenCalledWith('light');

    settings.setTheme('system');
    expect(api.setThemePreference).toHaveBeenCalledWith('system');
  });

  it('preserves the saved scale after removing the serif font and applies changes immediately', () => {
    let preference = '{"font":"serif","scale":120}';
    const root = { dataset: { uiFont: '' }, style: { fontSize: '' }, setAttribute: vi.fn() };
    const localStorage = {
      getItem: () => preference,
      setItem: (key: string, value: string) => {
        if (key === 'tokenscope.typography') preference = value;
      },
    };
    vi.stubGlobal('localStorage', localStorage);
    vi.stubGlobal('window', { localStorage });
    vi.stubGlobal('document', { documentElement: root });
    const runtime = {
      api: { getAutostartEnabled: vi.fn(), setAutostartEnabled: vi.fn() },
      initialTheme: () => 'dark' as const,
      initThemeListener: () => () => {},
    };
    const settings = createSettingsController(() => false, runtime);
    settings.mount();
    expect(root.style.fontSize).toBe('120%');
    expect(root.dataset.uiFont).toBe('default');

    settings.setTypography({ font: 'yahei', scale: 130 });
    expect(root.style.fontSize).toBe('130%');
    expect(root.dataset.uiFont).toBe('yahei');

    const reopened = createSettingsController(() => false, runtime);
    expect(state(reopened).typography).toEqual({ font: 'yahei', scale: 130 });
  });

  it('persists showAgentToolbox flag in localStorage with true default', () => {
    const values = new Map<string, string>();
    vi.stubGlobal('window', {
      localStorage: {
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
      },
    });
    const settings = createSettingsController(() => false, {
      api: {
        getAutostartEnabled: vi.fn().mockResolvedValue(false),
        setAutostartEnabled: vi.fn().mockResolvedValue(false),
      },
      initialTheme: () => 'dark',
      initThemeListener: () => () => {},
    });

    expect(state(settings).showAgentToolbox).toBe(true);
    settings.toggleShowAgentToolbox();
    expect(state(settings).showAgentToolbox).toBe(false);
    expect(values.get('tokenscope.showAgentToolbox')).toBe('false');
  });
});
