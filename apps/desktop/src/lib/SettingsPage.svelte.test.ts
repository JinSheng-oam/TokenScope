// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import SettingsPage from './SettingsPage.svelte';
import { setDisplayCurrency } from './displayCurrency';

vi.mock('./api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./api')>();
  return {
    ...actual,
    getBudgetAlertConfig: vi.fn().mockResolvedValue({
      quotaAlertsEnabled: true,
      quotaWarningPercent: 20,
      quotaResetNotifyEnabled: true,
      budgetAlertsEnabled: true,
      rules: [],
    }),
    saveBudgetAlertConfig: vi.fn(async (config) => config),
    getBudgetStatus: vi.fn().mockResolvedValue({
      generatedAtMs: Date.now(),
      timeZone: 'Asia/Shanghai',
      rules: [],
    }),
    getLowMemoryMode: vi.fn().mockResolvedValue(true),
    setLowMemoryMode: vi.fn(async (enabled: boolean) => enabled),
    sendTestNotification: vi.fn().mockResolvedValue(undefined),
  };
});

import { saveBudgetAlertConfig, sendTestNotification, setLowMemoryMode } from './api';

describe('SettingsPage.svelte', () => {
  afterEach(() => {
    vi.clearAllMocks();
    setDisplayCurrency('USD');
  });

  const baseProps = {
    currentTheme: 'dark' as const,
    typography: { font: 'default' as const, scale: 100 as const },
    onSetTypography: vi.fn(),
    autostartEnabled: false,
    autostartLoaded: true,
    autostartBusy: false,
    autostartError: '',
    runtimeAvailable: true,
    agent: null,
    onSwitchTheme: vi.fn(),
    onToggleAutostart: vi.fn(async () => {}),
    onRefreshAutostart: vi.fn(async () => {}),
    onRunDiagnostics: vi.fn(),
  };

  it('triggers toolbox toggle, test notification, and saves new budget rule in microUSD', async () => {
    const onToggleAgentToolbox = vi.fn();
    const { getByRole, getByPlaceholderText, getByText } = render(SettingsPage, {
      props: {
        ...baseProps,
        showAgentToolbox: true,
        onToggleAgentToolbox,
      },
    });

    const toolboxSwitch = getByRole('switch', { name: '显示 Agent 配置工具箱' });
    expect(toolboxSwitch.getAttribute('aria-checked')).toBe('true');
    await fireEvent.click(toolboxSwitch);
    expect(onToggleAgentToolbox).toHaveBeenCalledTimes(1);

    await fireEvent.click(getByRole('button', { name: '发送测试通知' }));
    await waitFor(() => expect(sendTestNotification).toHaveBeenCalledTimes(1));
    expect(getByText('已发送桌面测试通知')).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '添加预算规则' }));
    await fireEvent.input(getByPlaceholderText('例如：月度总预算'), { target: { value: '测试月预算' } });
    await fireEvent.input(getByRole('spinbutton', { name: /预算上限/ }), { target: { value: '25' } });
    await fireEvent.click(getByRole('button', { name: '确认添加' }));

    await waitFor(() =>
      expect(saveBudgetAlertConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          rules: [
            expect.objectContaining({
              label: '测试月预算',
              period: 'monthly',
              limitMicrousd: 25_000_000,
              enabled: true,
            }),
          ],
        }),
      ),
    );

    await fireEvent.click(getByRole('combobox', { name: '账单周期起始日' }));
    await fireEvent.click(getByRole('option', { name: '每月 15 日' }));
    await waitFor(() =>
      expect(saveBudgetAlertConfig).toHaveBeenLastCalledWith(
        expect.objectContaining({
          billingCycleDay: 15,
        }),
      ),
    );
  });

  it('toggles low memory mode switch', async () => {
    const { findByRole } = render(SettingsPage, { props: baseProps });
    const lowMemSwitch = await findByRole('switch', { name: '低内存模式' });
    await waitFor(() => expect((lowMemSwitch as HTMLButtonElement).disabled).toBe(false));
    expect(lowMemSwitch.getAttribute('aria-checked')).toBe('true');

    await fireEvent.click(lowMemSwitch);
    await waitFor(() => expect(setLowMemoryMode).toHaveBeenCalledWith(false));
  });
});
