<script lang="ts">
  import OperationToast from './OperationToast.svelte';
  import ContentSkeleton from './ContentSkeleton.svelte';
  import { onDestroy, onMount } from 'svelte';
  import ProjectAbout from './ProjectAbout.svelte';
  import WidgetsSettingsSection from './WidgetsSettingsSection.svelte';
  import { pendingProjectUpdate } from './projectUpdateState';
  import CustomSelect from './CustomSelect.svelte';
  import { formatCost, formatNumber, formatToolLabel } from '../lib/format';
  import type { ThemeMode } from '../lib/theme';
  import { icons } from '../lib/icons';
  import { displayCurrency } from '../lib/displayCurrency';
  import { setSpeedRateMode, speedRateMode } from '../lib/sessionRates';
  import { getLowMemoryMode, sendTestNotification, setLowMemoryMode } from '../lib/api';
  import {
    budgetConfigStore,
    budgetStatusStore,
    loadBudgetAlertConfigAndStatus,
    updateBudgetAlertConfig,
  } from '../lib/budgetStore';
  import { normalizeBillingDay, resolveBillingCycle } from '../lib/billingCycle';
  import type {
    AgentStatus,
    BudgetAlertConfig,
    BudgetPeriod,
    BudgetRule,
    DiagnosticReport,
    DiagnosticSeverity,
  } from '../lib/types';
  import { REFRESH_INTERVAL_OPTIONS, type CardStyleMode, type NavLayoutMode } from './settingsController';
  import { UI_FONT_OPTIONS, UI_FONT_SCALES, UI_FONT_SCALE_OPTIONS, type Typography } from './typography';

  export let currentTheme: ThemeMode;
  export let typography: Typography;
  export let onSetTypography: (value: Typography) => void;
  export let autostartEnabled: boolean;
  export let autostartLoaded: boolean;
  export let autostartBusy: boolean;
  export let autostartError: string;
  export let runtimeAvailable: boolean;
  export let agent: AgentStatus | null;
  export let onSwitchTheme: (mode: ThemeMode) => void;
  export let onToggleAutostart: () => Promise<void>;
  export let onRefreshAutostart: () => Promise<void>;
  export let rollingNumbersEnabled = true;
  export let onToggleRollingNumbers: () => void = () => {};
  export let showAgentToolbox = true;
  export let onToggleAgentToolbox: () => void = () => {};
  export let navLayout: NavLayoutMode = 'sidebar';
  export let onSetNavLayout: (layout: NavLayoutMode) => void = () => {};
  export let cardStyle: CardStyleMode = 'visual';
  export let onSetCardStyle: (style: CardStyleMode) => void = () => {};
  export let refreshIntervalMs = 300_000;
  export let onSetRefreshInterval: (intervalMs: number) => void = () => {};
  export let onRunDiagnostics: () => Promise<DiagnosticReport>;

  const BUDGET_TOOLS = [
    { key: '', label: '全部工具（全局）' },
    { key: 'codex', label: 'Codex' },
    { key: 'claude', label: 'Claude' },
    { key: 'antigravity', label: 'Antigravity' },
    { key: 'deepseek-harness', label: 'DeepSeek Harness' },
    { key: 'pi', label: 'Pi Agent' },
  ];
  const BUDGET_PERIODS: { key: BudgetPeriod; label: string }[] = [
    { key: 'daily', label: '每日' },
    { key: 'weekly', label: '每周' },
    { key: 'monthly', label: '每月' },
  ];
  const BILLING_DAY_OPTIONS = Array.from({ length: 31 }, (_, idx) => {
    const day = idx + 1;
    return {
      key: String(day),
      label: day === 1 ? '每月 1 日（自然月）' : day === 31 ? '每月 31 日（月末对齐）' : `每月 ${day} 日`,
    };
  });

  function localTodayIso(): string {
    const now = new Date();
    return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  }

  let budgetLoading = false;
  let budgetSaving = false;
  let testNotifyBusy = false;
  let budgetToastMsg = '';
  let budgetToastRev = 0;
  let budgetError = '';
  let budgetConfig: BudgetAlertConfig = $budgetConfigStore;
  $: activeBillingDay = normalizeBillingDay(budgetConfig.billingCycleDay);
  $: activeBillingCycle = resolveBillingCycle(localTodayIso(), activeBillingDay);

  let ruleFormOpen = false;
  let editingRuleId: string | null = null;
  let ruleLabel = '';
  let ruleToolId = '';
  let rulePeriod: BudgetPeriod = 'monthly';
  let ruleAmountInput = '';
  let ruleEnabled = true;

  let lowMemoryEnabled = true;
  let lowMemoryLoaded = false;
  let lowMemoryBusy = false;
  let lowMemoryError = '';

  onMount(() => {
    void onRefreshAutostart();
    void loadLowMemoryMode();
    void loadBudgetSection();
  });

  async function loadLowMemoryMode() {
    if (!runtimeAvailable) {
      lowMemoryLoaded = true;
      return;
    }
    lowMemoryError = '';
    try {
      lowMemoryEnabled = await getLowMemoryMode();
    } catch (err) {
      lowMemoryError = err instanceof Error ? err.message : String(err);
    } finally {
      lowMemoryLoaded = true;
    }
  }

  async function handleToggleLowMemoryMode() {
    if (lowMemoryBusy || !runtimeAvailable) return;
    lowMemoryBusy = true;
    lowMemoryError = '';
    try {
      lowMemoryEnabled = await setLowMemoryMode(!lowMemoryEnabled);
    } catch (err) {
      lowMemoryError = err instanceof Error ? err.message : String(err);
    } finally {
      lowMemoryBusy = false;
    }
  }

  async function loadBudgetSection() {
    budgetLoading = true;
    budgetError = '';
    try {
      const { config } = await loadBudgetAlertConfigAndStatus();
      budgetConfig = config;
    } catch (error) {
      budgetError = error instanceof Error ? error.message : String(error);
    } finally {
      budgetLoading = false;
    }
  }

  function showBudgetFeedback(msg: string) {
    budgetError = '';
    budgetToastMsg = msg;
    budgetToastRev += 1;
  }

  async function persistBudgetConfig(next: BudgetAlertConfig, feedback: string) {
    if (budgetSaving) return;
    budgetSaving = true;
    budgetError = '';
    try {
      const { config } = await updateBudgetAlertConfig(next);
      budgetConfig = config;
      showBudgetFeedback(feedback);
    } catch (error) {
      budgetError = error instanceof Error ? error.message : String(error);
    } finally {
      budgetSaving = false;
    }
  }

  function clampQuotaPercent(raw: number): number {
    if (!Number.isFinite(raw)) return 20;
    return Math.min(50, Math.max(5, Math.round(raw)));
  }

  function formatRuleInputAmount(limitMicrousd: number): string {
    const amount = (limitMicrousd / 1_000_000) * $displayCurrency.multiplier;
    return Number(amount.toFixed(Math.max(2, $displayCurrency.costDecimalPlaces))).toString();
  }

  function openNewRuleForm() {
    editingRuleId = null;
    ruleLabel = '';
    ruleToolId = '';
    rulePeriod = 'monthly';
    ruleAmountInput = $displayCurrency.code === 'CNY' ? '100' : '20';
    ruleEnabled = true;
    ruleFormOpen = true;
    budgetError = '';
  }

  function openEditRuleForm(rule: BudgetRule) {
    editingRuleId = rule.id;
    ruleLabel = rule.label;
    ruleToolId = rule.toolId ?? '';
    rulePeriod = rule.period;
    ruleAmountInput = formatRuleInputAmount(rule.limitMicrousd);
    ruleEnabled = rule.enabled;
    ruleFormOpen = true;
    budgetError = '';
  }

  async function submitBudgetRule() {
    const trimmedLabel = ruleLabel.trim();
    if (!trimmedLabel) {
      budgetError = '请输入预算规则名称';
      return;
    }
    const parsedAmount = Number(ruleAmountInput);
    if (!Number.isFinite(parsedAmount) || parsedAmount <= 0) {
      budgetError = '请输入大于 0 的有效预算金额';
      return;
    }
    const limitMicrousd = Math.max(1, Math.round((parsedAmount / $displayCurrency.multiplier) * 1_000_000));
    const nextRule: BudgetRule = {
      id: editingRuleId ?? `rule_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      label: trimmedLabel,
      toolId: ruleToolId || null,
      period: rulePeriod,
      limitMicrousd,
      enabled: ruleEnabled,
    };
    const nextRules = editingRuleId
      ? budgetConfig.rules.map((r) => (r.id === editingRuleId ? nextRule : r))
      : [...budgetConfig.rules, nextRule];
    await persistBudgetConfig({ ...budgetConfig, rules: nextRules }, editingRuleId ? '已更新预算规则' : '已添加预算规则');
    if (!budgetError) {
      ruleFormOpen = false;
      editingRuleId = null;
    }
  }

  async function toggleRuleEnabled(ruleId: string) {
    const nextRules = budgetConfig.rules.map((r) =>
      r.id === ruleId ? { ...r, enabled: !r.enabled } : r,
    );
    await persistBudgetConfig({ ...budgetConfig, rules: nextRules }, '已更新规则启用状态');
  }

  async function deleteBudgetRule(ruleId: string) {
    const nextRules = budgetConfig.rules.filter((r) => r.id !== ruleId);
    await persistBudgetConfig({ ...budgetConfig, rules: nextRules }, '已删除预算规则');
  }

  async function handleSendTestNotification() {
    if (testNotifyBusy) return;
    testNotifyBusy = true;
    budgetError = '';
    try {
      await sendTestNotification();
      showBudgetFeedback(runtimeAvailable ? '已发送桌面测试通知' : '当前为浏览器预览模式（桌面端将触发系统原生通知）');
    } catch (error) {
      budgetError = error instanceof Error ? error.message : String(error);
    } finally {
      testNotifyBusy = false;
    }
  }

  let diagnostics: DiagnosticReport | null = null;
  let diagnosticsBusy = false;
  let diagnosticsError = '';
  let diagnosticsCopied = false;
  let diagnosticsCopyTimer: ReturnType<typeof setTimeout> | undefined;
  let projectAbout: HTMLDivElement;

  onDestroy(() => {
    if (diagnosticsCopyTimer !== undefined) clearTimeout(diagnosticsCopyTimer);
  });

  const refreshOptions = REFRESH_INTERVAL_OPTIONS.map((value) => ({
    value,
    label:
      value === 0
        ? '仅事件推送'
        : value < 60_000
          ? `${value / 1000} 秒`
          : `${value / 60_000} 分钟`,
  }));

  async function runDiagnostics() {
    if (diagnosticsBusy || !runtimeAvailable) return;
    diagnosticsBusy = true;
    diagnosticsError = '';
    try {
      diagnostics = await onRunDiagnostics();
      diagnosticsCopied = false;
    } catch (error) {
      diagnosticsError = error instanceof Error ? error.message : String(error);
    } finally {
      diagnosticsBusy = false;
    }
  }

  async function copyDiagnostics() {
    if (!diagnostics) return;
    try {
      await navigator.clipboard.writeText(JSON.stringify(diagnostics, null, 2));
      diagnosticsCopied = true;
      if (diagnosticsCopyTimer !== undefined) clearTimeout(diagnosticsCopyTimer);
      diagnosticsCopyTimer = setTimeout(() => {
        diagnosticsCopied = false;
        diagnosticsCopyTimer = undefined;
      }, 1800);
    } catch (error) {
      diagnosticsError = `复制诊断报告失败：${error instanceof Error ? error.message : String(error)}`;
    }
  }

  function severityLabel(severity: DiagnosticSeverity): string {
    if (severity === 'error') return '错误';
    if (severity === 'warning') return '警告';
    if (severity === 'info') return '提示';
    return '正常';
  }

  function formatBytes(value: number | null | undefined): string {
    const bytes = value ?? 0;
    if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
    if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${bytes} B`;
  }

  function formatTime(value: number | null | undefined): string {
    return value ? new Date(value).toLocaleString('zh-CN', { hour12: false }) : '暂无';
  }

  function shortDeviceId(value: string | null | undefined): string {
    if (!value) return '未建立';
    return value.length > 14 ? `${value.slice(0, 8)}…${value.slice(-4)}` : value;
  }

  function refreshLabel(intervalMs: number): string {
    if (intervalMs <= 0) return '仅事件推送';
    return intervalMs < 60_000 ? `${intervalMs / 1000} 秒` : `${intervalMs / 60_000} 分钟`;
  }
</script>

<div class="settings-page">
  <div class="page-header settings-header">
    <h1>系统设置</h1>
    {#if $pendingProjectUpdate}
      <button type="button" class="btn-secondary" onclick={() => projectAbout?.scrollIntoView({ block: 'start' })}>发现 v{$pendingProjectUpdate} · 查看更新</button>
    {/if}
  </div>

  <div class="settings-preferences">
    <section class="panel-card settings-card">
      <div class="panel-head">
        <div>
          <h2>外观与显示</h2>
        </div>
      </div>
      <div class="theme-options" role="group" aria-label="应用主题">
        <button type="button"
          class="theme-option"
          class:selected={currentTheme === 'dark'}
          aria-pressed={currentTheme === 'dark'}
          onclick={() => onSwitchTheme('dark')}
        >
          {@html icons.moon}
          <span><strong>深色</strong><small>Obsidian</small></span>
        </button>
        <button type="button"
          class="theme-option"
          class:selected={currentTheme === 'light'}
          aria-pressed={currentTheme === 'light'}
          onclick={() => onSwitchTheme('light')}
        >
          {@html icons.sun}
          <span><strong>浅色</strong><small>Soft Zinc</small></span>
        </button>
        <button type="button"
          class="theme-option"
          class:selected={currentTheme === 'system'}
          aria-pressed={currentTheme === 'system'}
          onclick={() => onSwitchTheme('system')}
        >
          {@html icons.laptop}
          <span><strong>跟随系统</strong><small>自动切换</small></span>
        </button>
      </div>
      <div class="typography-options">
        <div class="typography-field">
          <span>界面字体</span>
          <CustomSelect value={typography.font} options={UI_FONT_OPTIONS} ariaLabel="界面字体" onChange={(value) => {
            const option = UI_FONT_OPTIONS.find(({ key }) => key === value);
            if (option) onSetTypography({ ...typography, font: option.key });
          }} />
        </div>
        <div class="typography-field">
          <span>字号</span>
          <CustomSelect value={String(typography.scale)} options={UI_FONT_SCALE_OPTIONS} ariaLabel="字号" onChange={(value) => {
            const scale = UI_FONT_SCALES.find((option) => String(option) === value);
            if (scale !== undefined) onSetTypography({ ...typography, scale });
          }} />
        </div>
      </div>
      <div class="setting-row rolling-setting">
        <div>
          <strong>核心指标数字滚动动效</strong>
          <p>数值更新时显示平滑过渡动画。</p>
        </div>
        <button type="button"
          class="btn-secondary"
          class:selected={rollingNumbersEnabled}
          aria-pressed={rollingNumbersEnabled}
          onclick={onToggleRollingNumbers}
        >
          {rollingNumbersEnabled ? '已开启' : '已关闭'}
        </button>
      </div>
      <div class="setting-row rolling-setting">
        <div>
          <strong>导航栏布局</strong>
          <p>选择左侧垂直导航栏或顶部横向胶囊导航栏。</p>
        </div>
        <div class="range-capsule" role="group" aria-label="导航栏布局">
          <button
            type="button"
            class="range-btn"
            class:selected={navLayout === 'sidebar'}
            aria-pressed={navLayout === 'sidebar'}
            onclick={() => onSetNavLayout('sidebar')}
          >侧边栏</button>
          <button
            type="button"
            class="range-btn"
            class:selected={navLayout === 'top'}
            aria-pressed={navLayout === 'top'}
            onclick={() => onSetNavLayout('top')}
          >顶部横向</button>
        </div>
      </div>
      <div class="setting-row rolling-setting">
        <div>
          <strong>组件风格</strong>
          <p>切换卡片与统计模块为经典简约风格或数据图表增强风格。</p>
        </div>
        <div class="range-capsule" role="group" aria-label="组件风格">
          <button
            type="button"
            class="range-btn"
            class:selected={cardStyle === 'classic'}
            aria-pressed={cardStyle === 'classic'}
            onclick={() => onSetCardStyle('classic')}
          >经典简约</button>
          <button
            type="button"
            class="range-btn"
            class:selected={cardStyle === 'visual'}
            aria-pressed={cardStyle === 'visual'}
            onclick={() => onSetCardStyle('visual')}
          >数据图表</button>
        </div>
      </div>
      <div class="setting-row rolling-setting">
        <div>
          <strong>Token 速率口径</strong>
          <p>选择纯解码速度（不含首字等待）或端到端速度（含首字等待）。</p>
        </div>
        <div class="range-capsule" role="group" aria-label="Token 速率口径">
          <button
            type="button"
            class="range-btn"
            class:selected={$speedRateMode === 'decode'}
            aria-pressed={$speedRateMode === 'decode'}
            onclick={() => setSpeedRateMode('decode')}
          >纯解码</button>
          <button
            type="button"
            class="range-btn"
            class:selected={$speedRateMode === 'total'}
            aria-pressed={$speedRateMode === 'total'}
            onclick={() => setSpeedRateMode('total')}
          >含首字</button>
        </div>
      </div>
      <div class="setting-row rolling-setting">
        <div>
          <strong>显示 Agent 配置工具箱</strong>
          <p>在侧边栏显示技能库、指令文件、MCP 配置与模型定价入口。</p>
        </div>
        <button
          type="button"
          class="autostart-switch"
          role="switch"
          aria-label="显示 Agent 配置工具箱"
          aria-checked={showAgentToolbox}
          onclick={onToggleAgentToolbox}
        ><span></span></button>
      </div>
    </section>

    <section class="panel-card settings-card">
      <div class="panel-head">
        <div>
          <h2>数据更新</h2>
          <p>设置仪表盘自动拉取数据的频率。</p>
        </div>
        <span class="precision-chip aggregate">{refreshLabel(refreshIntervalMs)}</span>
      </div>
      <div class="refresh-options" role="group" aria-label="数据更新速率">
        {#each refreshOptions as option}
          <button type="button"
            class="btn-secondary"
            class:selected={refreshIntervalMs === option.value}
            aria-pressed={refreshIntervalMs === option.value}
            onclick={() => onSetRefreshInterval(option.value)}
          >
            {option.label}
          </button>
        {/each}
      </div>
      <p class="setting-note">仅事件推送模式下，数据只会在收到更新通知时刷新。</p>
    </section>
  </div>

  <section class="panel-card settings-card settings-section">
    <div class="autostart-row">
      <div class="autostart-copy">
        <h2>开机自启动</h2>
        <p>登录系统后在后台启动采集器，默认不显示窗口。</p>
      </div>
      <div class="autostart-control">
        <span id="autostart-status" class="autostart-status" aria-live="polite">
          {!runtimeAvailable ? '仅桌面端可用' : autostartBusy ? '处理中…' : !autostartLoaded ? '状态未知' : autostartEnabled ? '已开启' : '已关闭'}
        </span>
        {#if autostartError}
          <button type="button" class="btn-secondary" onclick={() => void onRefreshAutostart()}>重新读取</button>
        {:else}
          <button
            type="button"
            class="autostart-switch"
            role="switch"
            aria-label="开机自启动"
            aria-describedby="autostart-status"
            aria-checked={autostartEnabled}
            disabled={autostartBusy || !autostartLoaded || !runtimeAvailable}
            onclick={() => void onToggleAutostart()}
          ><span></span></button>
        {/if}
      </div>
    </div>
    <OperationToast error={autostartError} />
    <div class="autostart-row autostart-row-divider">
      <div class="autostart-copy">
        <h2>低内存模式</h2>
        <p>关闭窗口收到托盘时销毁界面以释放内存；关闭后仅隐藏窗口，重开更快。</p>
      </div>
      <div class="autostart-control">
        <span id="low-memory-status" class="autostart-status" aria-live="polite">
          {!runtimeAvailable ? '仅桌面端可用' : lowMemoryBusy ? '处理中…' : !lowMemoryLoaded ? '状态未知' : lowMemoryEnabled ? '已开启' : '已关闭'}
        </span>
        <button
          type="button"
          class="autostart-switch"
          role="switch"
          aria-label="低内存模式"
          aria-describedby="low-memory-status"
          aria-checked={lowMemoryEnabled}
          disabled={lowMemoryBusy || !lowMemoryLoaded || !runtimeAvailable}
          onclick={() => void handleToggleLowMemoryMode()}
        ><span></span></button>
      </div>
    </div>
    <OperationToast error={lowMemoryError} />
  </section>

  <WidgetsSettingsSection {runtimeAvailable} />

  <section id="budget-settings" class="panel-card settings-card settings-section" aria-busy={budgetLoading || budgetSaving}>
    <div class="panel-head">
      <div>
        <h2>预算与桌面通知</h2>
        <p>配置配额水位预警、预算超额提醒与日/周/月消费上限。</p>
      </div>
      <div class="budget-head-actions">
        <button
          type="button"
          class="btn-secondary btn-sm"
          disabled={testNotifyBusy}
          onclick={() => void handleSendTestNotification()}
        >
          {@html icons.bell}
          <span>{testNotifyBusy ? '发送中…' : '发送测试通知'}</span>
        </button>
        <button
          type="button"
          class="btn-primary btn-sm"
          disabled={budgetSaving}
          onclick={openNewRuleForm}
        >
          {@html icons.plus}
          <span>添加预算规则</span>
        </button>
      </div>
    </div>

    <div class="budget-notify-grid">
      <div class="budget-notify-item">
        <div>
          <strong>配额告警通知</strong>
          <p>剩余额度低于设定阈值时触发系统通知。</p>
        </div>
        <div class="budget-notify-controls">
          <label class="quota-threshold-wrap" title="低水位阈值（5% - 50%）">
            <span>低于</span>
            <input
              type="number"
              class="field-input quota-threshold-input tabular"
              min="5"
              max="50"
              step="1"
              value={budgetConfig.quotaWarningPercent}
              aria-label="配额低水位阈值"
              onchange={(e) => {
                const nextPct = clampQuotaPercent(e.currentTarget.valueAsNumber);
                e.currentTarget.value = String(nextPct);
                void persistBudgetConfig({ ...budgetConfig, quotaWarningPercent: nextPct }, '已更新配额告警阈值');
              }}
            />
            <span>%</span>
          </label>
          <button
            type="button"
            class="autostart-switch"
            role="switch"
            aria-label="配额告警通知"
            aria-checked={budgetConfig.quotaAlertsEnabled}
            disabled={budgetSaving}
            onclick={() => void persistBudgetConfig({ ...budgetConfig, quotaAlertsEnabled: !budgetConfig.quotaAlertsEnabled }, '已更新配额告警开关')}
          ><span></span></button>
        </div>
      </div>

      <div class="budget-notify-item">
        <div>
          <strong>配额重置恢复通知</strong>
          <p>额度池自动重置恢复可用时发出提醒。</p>
        </div>
        <button
          type="button"
          class="autostart-switch"
          role="switch"
          aria-label="配额重置恢复通知"
          aria-checked={budgetConfig.quotaResetNotifyEnabled}
          disabled={budgetSaving}
          onclick={() => void persistBudgetConfig({ ...budgetConfig, quotaResetNotifyEnabled: !budgetConfig.quotaResetNotifyEnabled }, '已更新配额重置通知开关')}
        ><span></span></button>
      </div>

      <div class="budget-notify-item">
        <div>
          <strong>预算超额通知</strong>
          <p>预算达到 80% 预警或 100% 超额时发出提醒。</p>
        </div>
        <button
          type="button"
          class="autostart-switch"
          role="switch"
          aria-label="预算超额通知"
          aria-checked={budgetConfig.budgetAlertsEnabled}
          disabled={budgetSaving}
          onclick={() => void persistBudgetConfig({ ...budgetConfig, budgetAlertsEnabled: !budgetConfig.budgetAlertsEnabled }, '已更新预算超额通知开关')}
        ><span></span></button>
      </div>

      <div class="budget-notify-item">
        <div>
          <strong>账单周期起始日</strong>
          <p class="tabular">当前周期 {activeBillingCycle.startDate.slice(5)} ~ {activeBillingCycle.endDate.slice(5)} · 余 {activeBillingCycle.remainingDays} 天</p>
        </div>
        <div class="billing-day-select-wrap">
          <CustomSelect
            value={String(activeBillingDay)}
            options={BILLING_DAY_OPTIONS}
            align="right"
            ariaLabel="账单周期起始日"
            disabled={budgetSaving}
            onChange={(val) =>
              void persistBudgetConfig(
                { ...budgetConfig, billingCycleDay: normalizeBillingDay(val) },
                '已更新账单周期起始日',
              )}
          />
        </div>
      </div>
    </div>

    {#if ruleFormOpen}
      <form
        class="budget-rule-form"
        onsubmit={(e) => {
          e.preventDefault();
          void submitBudgetRule();
        }}
      >
        <div class="budget-rule-form-grid">
          <label class="field-label">
            <span>规则名称</span>
            <input
              type="text"
              class="field-input"
              bind:value={ruleLabel}
              placeholder="例如：月度总预算"
              maxlength="48"
            />
          </label>
          <div class="field-label">
            <span>适用工具</span>
            <CustomSelect
              value={ruleToolId}
              options={BUDGET_TOOLS}
              ariaLabel="预算适用工具"
              onChange={(val) => (ruleToolId = val)}
            />
          </div>
          <div class="field-label">
            <span>统计周期</span>
            <CustomSelect
              value={rulePeriod}
              options={BUDGET_PERIODS}
              ariaLabel="预算统计周期"
              onChange={(val) => (rulePeriod = val as BudgetPeriod)}
            />
          </div>
          <label class="field-label">
            <span>预算上限 ({$displayCurrency.code})</span>
            <input
              type="number"
              class="field-input tabular"
              min="0.01"
              step="any"
              bind:value={ruleAmountInput}
              placeholder={$displayCurrency.code === 'CNY' ? '100' : '20'}
            />
          </label>
        </div>
        <div class="budget-rule-form-foot">
          <label class="matching-pill">
            <input type="checkbox" bind:checked={ruleEnabled} />
            <span>启用此规则</span>
          </label>
          <div class="budget-rule-form-actions">
            <button type="button" class="btn-secondary btn-sm" onclick={() => (ruleFormOpen = false)}>取消</button>
            <button type="submit" class="btn-primary btn-sm" disabled={budgetSaving}>
              {budgetSaving ? '保存中…' : editingRuleId ? '保存修改' : '确认添加'}
            </button>
          </div>
        </div>
      </form>
    {/if}

    {#if budgetConfig.rules.length > 0}
      <div class="budget-rule-list">
        {#each budgetConfig.rules as rule (rule.id)}
          {@const status = $budgetStatusStore?.rules.find((s) => s.ruleId === rule.id)}
          <div class="budget-rule-row" class:disabled={!rule.enabled}>
            <div class="budget-rule-main">
              <div class="budget-rule-title">
                <strong>{rule.label}</strong>
                <span class="budget-tag">{rule.toolId ? formatToolLabel(rule.toolId) : '全局'}</span>
                <span class="budget-tag">{BUDGET_PERIODS.find((p) => p.key === rule.period)?.label ?? rule.period}</span>
                <span class="budget-limit tabular">上限 {formatCost(rule.limitMicrousd, $displayCurrency)}</span>
              </div>
              {#if status}
                <div class="budget-rule-status tabular">
                  已用 {formatCost(status.spentMicrousd, $displayCurrency)}（{status.percentUsed.toFixed(1)}%）{#if status.periodStartDate && status.periodEndDate && rule.period !== 'daily'} · 周期 {status.periodStartDate.slice(5)} ~ {status.periodEndDate.slice(5)}{/if}
                </div>
              {/if}
            </div>
            <div class="budget-rule-actions">
              <button
                type="button"
                class="autostart-switch"
                role="switch"
                aria-label={`启用预算规则 ${rule.label}`}
                aria-checked={rule.enabled}
                disabled={budgetSaving}
                onclick={() => void toggleRuleEnabled(rule.id)}
              ><span></span></button>
              <button type="button" class="btn-secondary btn-compact" disabled={budgetSaving} onclick={() => openEditRuleForm(rule)}>编辑</button>
              <button type="button" class="btn-danger-ghost btn-compact" disabled={budgetSaving} onclick={() => void deleteBudgetRule(rule.id)}>删除</button>
            </div>
          </div>
        {/each}
      </div>
    {:else if !ruleFormOpen}
      <div class="empty-box budget-empty-box">暂无预算规则，点击右上角「添加预算规则」设置消费限额。</div>
    {/if}

    <OperationToast message={budgetToastMsg} revision={budgetToastRev} error={budgetError} />
  </section>

  <section class="panel-card settings-card settings-section">
    <div class="panel-head">
      <div>
        <h2>采集状态</h2>
        <p>本机采集器及其依赖组件的运行情况。</p>
      </div>
      <span class="precision-chip" class:exact={agent?.running} class:danger={!agent?.running}>
        {agent?.running ? '运行中' : '已停止'}
      </span>
    </div>
    <div class="device-summary-strip settings-status-grid">
      <div class="summary-pill-card">
        <span class="summary-label">守护进程</span>
        <div class="status-value">
          <span class="source-status-dot" class:complete={agent?.running} class:degraded={!agent?.running}></span>
          <strong>{agent?.running ? '正常运行中' : '未连接'}</strong>
        </div>
      </div>
      <div class="summary-pill-card">
        <span class="summary-label">采集组件</span>
        <strong>{agent?.binaryFound ? '已部署' : '未找到'}</strong>
      </div>
      <div class="summary-pill-card">
        <span class="summary-label">本地数据库</span>
        <strong>{agent?.databaseReady ? '就绪（WAL 模式）' : '初始化中'}</strong>
      </div>
    </div>
  </section>

  <!-- Full Health Diagnostics -->
  <section class="panel-card diagnostic-panel settings-card settings-section" aria-busy={diagnosticsBusy}>
    <div class="panel-head">
      <div>
        <h2>系统诊断</h2>
        <p>检查数据库、磁盘空间和采集组件，并生成可复制的诊断报告。</p>
      </div>
      <button type="button"
        class="btn-primary"
        disabled={diagnosticsBusy || !runtimeAvailable}
        onclick={() => void runDiagnostics()}
      >
        {diagnosticsBusy ? '诊断中…' : diagnostics ? '重新诊断' : '运行诊断'}
      </button>
    </div>

    <OperationToast error={diagnosticsError} />

            {#if diagnostics}
              <div class="diagnostic-summary">
                <span class="diagnostic-badge {diagnostics.overall}">{severityLabel(diagnostics.overall)}</span>
                <span>{diagnostics.checks.length} 项检查 · 生成于 {formatTime(diagnostics.generated_at_ms)}</span>
                <button type="button" class="btn-secondary diagnostic-copy" onclick={() => void copyDiagnostics()}>
                  {diagnosticsCopied ? '已复制' : '复制报告'}
                </button>
              </div>

              <div class="diagnostic-facts">
                <div class="wide">
                  <span>数据库路径</span>
                  <strong title={diagnostics.facts.database_path}>{diagnostics.facts.database_path}</strong>
                </div>
                <div><span>数据库大小</span><strong>{formatBytes(diagnostics.facts.database_bytes)}</strong></div>
                <div><span>WAL</span><strong>{formatBytes(diagnostics.facts.wal_bytes)}</strong></div>
                <div><span>Schema</span><strong>v{diagnostics.facts.schema_version ?? '—'} / v{diagnostics.facts.expected_schema_version}</strong></div>
                <div><span>设备 ID</span><strong class="mono" title={diagnostics.facts.device_id ?? ''}>{shortDeviceId(diagnostics.facts.device_id)}</strong></div>
                <div><span>有效记录</span><strong>{formatNumber(diagnostics.facts.record_count)}</strong></div>
                <div><span>累计 Token</span><strong>{formatNumber(diagnostics.facts.total_tokens)}</strong></div>
                <div><span>来源检查点</span><strong>{formatNumber(diagnostics.facts.source_count)}</strong></div>
                <div><span>最近用量</span><strong>{formatTime(diagnostics.facts.last_event_at_ms)}</strong></div>
                <div><span>磁盘剩余</span><strong>{diagnostics.facts.free_disk_bytes == null ? '未知' : formatBytes(diagnostics.facts.free_disk_bytes)}</strong></div>
                <div><span>Agent</span><strong>{diagnostics.facts.agent_running ? '运行中' : '未运行'}</strong></div>
              </div>

              <div class="diagnostic-check-list">
                {#each diagnostics.checks as check}
                  <div class="diagnostic-check {check.severity}">
                    <span class="diagnostic-dot"></span>
                    <div class="diagnostic-check-main">
                      <div class="diagnostic-check-title">
                        <strong>{check.title}</strong>
                        <span class="diagnostic-severity {check.severity}">{severityLabel(check.severity)}</span>
                      </div>
                      <p>{check.detail}</p>
                      {#if check.action}
                        <p class="diagnostic-action">建议：{check.action}</p>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            {:else if diagnosticsBusy}
              <ContentSkeleton variant="list" label="正在运行系统诊断" rows={3} />
            {:else if diagnosticsError}
              <div class="empty-box">诊断未完成，请重试。</div>
            {:else}
              <div class="empty-box">尚未运行诊断。升级后、发现统计异常或采集器停止时，建议先运行一次。</div>
            {/if}
          </section>
  <div bind:this={projectAbout}><ProjectAbout {runtimeAvailable} /></div>
</div>

<style>
  .settings-page {
    display: flex;
    flex-direction: column;
    gap: var(--page-heading-gap);
  }

  .settings-header {
    margin-bottom: 0;
  }

  .settings-preferences {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 24rem), 1fr));
    gap: 14px;
  }

  .typography-options {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 10rem), 1fr));
    gap: 8px 12px;
    margin-top: 14px;
  }

  .typography-field {
    display: grid;
    gap: 5px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .settings-card {
    min-width: 0;
    margin: 0;
  }

  .settings-card .panel-head {
    margin-bottom: 12px;
  }

  .theme-options {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }

  .theme-option {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    min-height: 54px;
    padding: 8px 10px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    text-align: left;
    transition: border-color var(--transition-fast), background-color var(--transition-fast), color var(--transition-fast);
  }

  .theme-option:hover {
    border-color: var(--border-strong);
    background: var(--bg-card-hover);
  }

  .theme-option.selected {
    border-color: var(--brand-border);
    background: var(--brand-subtle);
    color: var(--brand-primary);
  }

  .theme-option :global(svg) {
    width: 17px;
    height: 17px;
    flex: 0 0 auto;
  }

  .theme-option span {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 2px;
  }

  .theme-option strong {
    color: var(--text-primary);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .theme-option small {
    color: var(--text-muted);
    font-size: 0.625rem;
    overflow-wrap: anywhere;
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .setting-row > div:first-child {
    flex: 1;
    min-width: 0;
  }

  .setting-row .range-capsule {
    flex-shrink: 0;
    flex-wrap: nowrap;
  }

  .setting-row .range-btn,
  .setting-row .autostart-switch,
  .setting-row .btn-secondary {
    flex-shrink: 0;
    white-space: nowrap;
  }

  .rolling-setting {
    margin-top: 14px;
    padding-top: 13px;
    border-top: 1px solid var(--border-subtle);
  }

  .setting-row strong {
    color: var(--text-primary);
    font-size: 0.78125rem;
  }

  .setting-row p,
  .setting-note {
    margin: 4px 0 0;
    color: var(--text-muted);
    font-size: 0.6875rem;
    line-height: 1.45;
  }

  .setting-row .btn-secondary {
    min-width: 76px;
  }

  .setting-note {
    margin-top: 11px;
  }

  .settings-status-grid {
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    margin: 0;
  }

  .settings-status-grid .summary-pill-card {
    padding: 12px 14px;
    box-shadow: none;
    background: var(--bg-secondary);
  }

  .settings-status-grid .summary-pill-card strong {
    margin-top: 6px;
    font-size: 0.875rem;
  }

  .settings-status-grid .status-value {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-top: 6px;
  }

  .settings-status-grid .status-value strong {
    margin: 0;
  }

  .autostart-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px 20px;
  }

  .autostart-row-divider {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .autostart-copy h2 {
    margin: 0;
  }

  .autostart-copy p {
    margin: 5px 0 0;
    color: var(--text-muted);
    font-size: 0.75rem;
  }

  .autostart-control {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .autostart-status {
    color: var(--text-secondary);
    font-size: 0.75rem;
  }

  .autostart-switch {
    display: flex;
    align-items: center;
    width: 42px;
    height: 24px;
    padding: 2px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--bg-secondary);
    cursor: pointer;
  }

  .autostart-switch span {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--text-muted);
    transition: transform 150ms ease, background-color 150ms ease;
  }

  .autostart-switch[aria-checked='true'] {
    border-color: var(--brand-strong);
    background: var(--brand-strong);
  }

  .autostart-switch[aria-checked='true'] span {
    background: #fff;
    transform: translateX(18px);
  }

  .autostart-switch:focus-visible {
    outline: 2px solid var(--brand-primary);
    outline-offset: 3px;
  }

  .autostart-switch:disabled {
    cursor: not-allowed;
    opacity: 0.6;
  }

  @media (prefers-reduced-motion: reduce) {
    .autostart-switch span { transition: none; }
  }
  .refresh-options {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .refresh-options .btn-secondary {
    min-width: 76px;
  }

  .diagnostic-panel {
    margin-top: 0;
  }

  @media (max-width: 520px) {
    .theme-options {
      grid-template-columns: 1fr;
    }

    .theme-option {
      min-height: 46px;
    }

    .settings-card {
      padding: 14px;
    }
  }

  .diagnostic-summary {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    padding: 10px 0 12px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.75rem;
  }

  .diagnostic-badge,
  .diagnostic-severity {
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-pill);
    font-size: 0.6875rem;
    font-weight: 600;
    line-height: 1;
    padding: 4px 8px;
    white-space: nowrap;
  }

  .diagnostic-badge.ok,
  .diagnostic-severity.ok {
    color: var(--color-exact);
    background: var(--color-exact-bg);
    border: 1px solid var(--color-exact-border);
  }

  .diagnostic-badge.info,
  .diagnostic-severity.info {
    color: var(--color-quota);
    background: var(--color-quota-bg);
    border: 1px solid var(--color-quota-border);
  }

  .diagnostic-badge.warning,
  .diagnostic-severity.warning {
    color: var(--color-estimated);
    background: var(--color-estimated-bg);
    border: 1px solid var(--color-estimated-border);
  }

  .diagnostic-badge.error,
  .diagnostic-severity.error {
    color: var(--color-danger);
    background: var(--color-danger-bg);
    border: 1px solid var(--color-danger-border);
  }

  .diagnostic-copy {
    margin-left: auto;
    min-height: 28px;
    padding: 0 10px;
  }

  .diagnostic-facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px 16px;
    padding: 12px 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .diagnostic-facts .wide {
    grid-column: 1 / -1;
  }

  .diagnostic-facts > div {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .diagnostic-facts span {
    color: var(--text-muted);
    font-size: 0.6875rem;
  }

  .diagnostic-facts strong {
    color: var(--text-primary);
    font-size: 0.78125rem;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .diagnostic-facts .mono {
    font-family: var(--font-mono);
  }

  .diagnostic-check-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 12px;
  }

  .diagnostic-check {
    display: flex;
    gap: 9px;
    padding: 9px 11px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
  }

  .diagnostic-dot {
    width: 7px;
    height: 7px;
    margin-top: 5px;
    border-radius: 50%;
    background: var(--color-exact);
    flex-shrink: 0;
  }

  .diagnostic-check.info .diagnostic-dot {
    background: var(--color-quota);
  }

  .diagnostic-check.warning .diagnostic-dot {
    background: var(--color-estimated);
  }

  .diagnostic-check.error .diagnostic-dot {
    background: var(--color-danger);
  }

  .diagnostic-check-main {
    min-width: 0;
  }

  .diagnostic-check-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .diagnostic-check-title strong {
    color: var(--text-primary);
    font-size: 0.78125rem;
  }

  .diagnostic-check-main p {
    margin: 4px 0 0;
    color: var(--text-secondary);
    font-size: 0.75rem;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }

  .diagnostic-check-main .diagnostic-action {
    color: var(--text-muted);
    font-size: 0.71875rem;
  }

  .budget-head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .budget-notify-grid {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .budget-notify-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .budget-notify-item strong {
    font-size: 0.78125rem;
    color: var(--text-primary);
  }

  .budget-notify-item p {
    margin: 2px 0 0;
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .budget-notify-controls {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .quota-threshold-wrap {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.71875rem;
    color: var(--text-secondary);
  }

  .quota-threshold-input {
    width: 58px;
    min-height: 28px;
    height: 28px;
    padding: 0 6px;
    text-align: right;
  }

  .budget-rule-form {
    margin-top: 12px;
    padding: 12px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .budget-rule-form-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
  }

  .budget-rule-form-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .budget-rule-form-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .budget-rule-form .matching-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }

  .budget-rule-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 12px;
  }

  .budget-rule-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 11px;
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    border: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .budget-rule-row.disabled {
    opacity: 0.65;
  }

  .budget-rule-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .budget-rule-title {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 0.78125rem;
  }

  .budget-tag {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.625rem;
    font-weight: 600;
  }

  .budget-limit {
    font-size: 0.71875rem;
    color: var(--text-secondary);
  }

  .budget-rule-status {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .budget-rule-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .budget-empty-box {
    padding: 18px 12px;
  }

  .billing-day-select-wrap {
    min-width: 158px;
    flex-shrink: 0;
  }
</style>
