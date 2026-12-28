// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import WidgetsSettingsSection from './WidgetsSettingsSection.svelte';
import * as api from './api';
import type { WidgetsConfig } from './types';

vi.mock('./api', () => ({
  isWidgetsSupported: vi.fn(),
  getWidgetsRuntimeStatus: vi.fn().mockResolvedValue({ taskbarMode: 'off' }),
  getWidgetsConfig: vi.fn(),
  saveWidgetsConfig: vi.fn(),
  resetFloatingWidgetPosition: vi.fn(),
}));

const sampleConfig: WidgetsConfig = {
  version: 1,
  refreshIntervalSec: 3,
  includeTtft: false,
  taskbar: {
    enabled: false,
    metrics: ['today_tokens'],
    anchor: 'tray_left',
    offsetX: 0,
    offsetY: 0,
    scale: 1,
    theme: 'system_taskbar',
    accent: 'indigo',
    opacity: 0.96,
    cornerRadius: 9,
    showLabels: true,
    showDots: true,
    showBorder: true,
    blurBackground: false,
    backdrop: 'none',
    clickAction: 'open_app',
    autoHideFullscreen: true,
    embedInTaskbar: false,
    embedGdiChild: false,
  },
  floating: {
    enabled: false,
    layout: 'standard',
    metrics: ['today_tokens', 'today_cost'],
    title: '',
    theme: 'follow_app',
    accent: 'indigo',
    opacity: 0.94,
    scale: 1,
    cornerRadius: 14,
    showHeader: true,
    showBorder: true,
    showShadow: true,
    blurBackground: false,
    backdrop: 'none',
    snapToEdges: true,
    autoHideFullscreen: false,
    clickAction: 'open_app',
    alwaysOnTop: true,
    pinToDesktop: false,
    clickThrough: false,
    locked: false,
    x: 100,
    y: 120,
  },
  currency: { code: 'USD', exchangeRate: 7.25, decimalPlaces: 2 },
};

describe('WidgetsSettingsSection', () => {
  it('toggles taskbar widget and keeps at least one metric enabled', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(true);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);
    vi.mocked(api.saveWidgetsConfig).mockImplementation(async (cfg) => cfg);

    render(WidgetsSettingsSection, { runtimeAvailable: true });

    const taskbarSwitch = await screen.findByRole('switch', { name: '任务栏监控条' });
    await waitFor(() => expect((taskbarSwitch as HTMLButtonElement).disabled).toBe(false));

    await fireEvent.click(taskbarSwitch);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({ taskbar: expect.objectContaining({ enabled: true }) })
      )
    );

    const callsBefore = vi.mocked(api.saveWidgetsConfig).mock.calls.length;
    const onlyMetric = screen.getAllByRole('button', { name: '今日 Token' })[0];
    await fireEvent.click(onlyMetric);
    expect(vi.mocked(api.saveWidgetsConfig).mock.calls.length).toBe(callsBefore);
  });

  it('shows unsupported notice and disables controls on non-Windows runtime', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(false);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);

    render(WidgetsSettingsSection, { runtimeAvailable: true });

    expect(await screen.findByText('当前版本仅支持 Windows')).toBeTruthy();
    expect((screen.getByRole('switch', { name: '桌面悬浮小面板' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('resets floating position and clears click-through', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(true);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);
    vi.mocked(api.resetFloatingWidgetPosition).mockResolvedValue({
      ...sampleConfig,
      floating: { ...sampleConfig.floating, x: null, y: null, clickThrough: false, locked: false },
    });

    render(WidgetsSettingsSection, { runtimeAvailable: true });
    await fireEvent.click(await screen.findByRole('tab', { name: /桌面悬浮小面板/ }));
    const resetBtn = await screen.findByRole('button', { name: '重置位置' });
    await waitFor(() => expect((resetBtn as HTMLButtonElement).disabled).toBe(false));

    await fireEvent.click(resetBtn);
    await waitFor(() => expect(api.resetFloatingWidgetPosition).toHaveBeenCalledTimes(1));
  });

  it('persists refresh interval, accent color, and floating display options', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(true);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);
    vi.mocked(api.saveWidgetsConfig).mockImplementation(async (cfg) => cfg);

    render(WidgetsSettingsSection, { runtimeAvailable: true });

    const refreshBtn = await screen.findByRole('button', { name: '10s' });
    await waitFor(() => expect((refreshBtn as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(refreshBtn);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({ refreshIntervalSec: 10 })
      )
    );

    const labelsSwitch = screen.getByRole('switch', { name: '任务栏显示标签' });
    await fireEvent.click(labelsSwitch);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({ taskbar: expect.objectContaining({ showLabels: false }) })
      )
    );

    await fireEvent.click(screen.getByRole('tab', { name: /桌面悬浮小面板/ }));
    const accentBtn = screen.getByRole('button', { name: '悬浮面板强调色 翡翠' });
    await fireEvent.click(accentBtn);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({ floating: expect.objectContaining({ accent: 'emerald' }) })
      )
    );
  });

  it('toggles pinToDesktop and turns off alwaysOnTop when enabled', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(true);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);
    vi.mocked(api.saveWidgetsConfig).mockImplementation(async (cfg) => cfg);

    render(WidgetsSettingsSection, { runtimeAvailable: true });

    await fireEvent.click(await screen.findByRole('tab', { name: /桌面悬浮小面板/ }));
    const pinSwitch = await screen.findByRole('switch', { name: '固定在桌面' });
    await waitFor(() => expect((pinSwitch as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(pinSwitch);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          floating: expect.objectContaining({ pinToDesktop: true, alwaysOnTop: false }),
        })
      )
    );
  });

  it('switches backdrop modes on taskbar and floating widgets', async () => {
    vi.mocked(api.isWidgetsSupported).mockResolvedValue(true);
    vi.mocked(api.getWidgetsConfig).mockResolvedValue(sampleConfig);
    vi.mocked(api.saveWidgetsConfig).mockImplementation(async (cfg) => cfg);

    render(WidgetsSettingsSection, { runtimeAvailable: true });

    const taskbarAcrylic = await screen.findByRole('button', { name: '亚克力' });
    await waitFor(() => expect((taskbarAcrylic as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(taskbarAcrylic);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          taskbar: expect.objectContaining({
            backdrop: 'acrylic',
            blurBackground: true,
            opacity: 0.72,
          }),
        })
      )
    );

    await fireEvent.click(screen.getByRole('tab', { name: /桌面悬浮小面板/ }));
    const floatingMicaAlt = screen.getByRole('button', { name: '云母Alt' });
    await fireEvent.click(floatingMicaAlt);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          floating: expect.objectContaining({
            backdrop: 'mica_alt',
            blurBackground: true,
            opacity: 0.72,
          }),
        })
      )
    );

    const floatingSmallCorner = screen.getByRole('button', { name: '小圆角' });
    await fireEvent.click(floatingSmallCorner);
    await waitFor(() =>
      expect(api.saveWidgetsConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          floating: expect.objectContaining({ cornerRadius: 4 }),
        })
      )
    );
  });
});
