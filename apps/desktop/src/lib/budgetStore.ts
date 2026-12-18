import { writable } from 'svelte/store';
import { getBudgetAlertConfig, getBudgetStatus, saveBudgetAlertConfig } from './api';
import { setBillingCycleDay } from './billingCycle';
import type { BudgetAlertConfig, BudgetStatusSnapshot } from './types';

export const EMPTY_BUDGET_CONFIG: BudgetAlertConfig = {
  quotaAlertsEnabled: true,
  quotaWarningPercent: 20,
  quotaResetNotifyEnabled: true,
  budgetAlertsEnabled: true,
  billingCycleDay: 1,
  rules: [],
};

export const budgetConfigStore = writable<BudgetAlertConfig>(EMPTY_BUDGET_CONFIG);
export const budgetStatusStore = writable<BudgetStatusSnapshot | null>(null);

export async function refreshBudgetStatus(): Promise<BudgetStatusSnapshot | null> {
  try {
    const status = await getBudgetStatus();
    budgetStatusStore.set(status);
    return status;
  } catch {
    return null;
  }
}

export async function loadBudgetAlertConfigAndStatus(): Promise<{
  config: BudgetAlertConfig;
  status: BudgetStatusSnapshot | null;
}> {
  const config = await getBudgetAlertConfig();
  budgetConfigStore.set(config);
  setBillingCycleDay(config.billingCycleDay ?? 1);
  const status = await refreshBudgetStatus();
  return { config, status };
}

export async function updateBudgetAlertConfig(
  next: BudgetAlertConfig,
): Promise<{ config: BudgetAlertConfig; status: BudgetStatusSnapshot | null }> {
  const saved = await saveBudgetAlertConfig(next);
  budgetConfigStore.set(saved);
  setBillingCycleDay(saved.billingCycleDay ?? 1);
  const status = await refreshBudgetStatus();
  return { config: saved, status };
}
