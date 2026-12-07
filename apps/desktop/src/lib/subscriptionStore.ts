import { writable } from 'svelte/store';
import { getSubscriptionPlans, saveSubscriptionPlans } from './api';
import type { SubscriptionPlan } from './types';

export const subscriptionPlansStore = writable<SubscriptionPlan[]>([]);

export async function loadSubscriptionPlans(): Promise<SubscriptionPlan[]> {
  try {
    const plans = await getSubscriptionPlans();
    subscriptionPlansStore.set(plans);
    return plans;
  } catch {
    return [];
  }
}

export async function updateSubscriptionPlans(plans: SubscriptionPlan[]): Promise<SubscriptionPlan[]> {
  const saved = await saveSubscriptionPlans(plans);
  subscriptionPlansStore.set(saved);
  return saved;
}
