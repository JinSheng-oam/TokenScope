// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import App from './App.svelte';

describe('local date rollover', () => {
  afterEach(() => vi.useRealTimers());

  it('updates custom date presets at midnight and after the window regains focus', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 7, 23, 59, 59));
    const { getByRole } = render(App);
    await vi.advanceTimersByTimeAsync(2000);
    await fireEvent.click(getByRole('button', { name: '自定义' }));
    const picker = getByRole('dialog', { name: '选择自定义日期范围' });
    await fireEvent.click(within(picker).getByRole('button', { name: '今天' }));
    expect((within(picker).getByLabelText('结束日期') as HTMLInputElement).value).toBe('2026-12-08');

    vi.setSystemTime(new Date(2026, 11, 9, 10));
    window.dispatchEvent(new Event('focus'));
    await tick();
    await fireEvent.click(within(picker).getByRole('button', { name: '今天' }));
    expect((within(picker).getByLabelText('结束日期') as HTMLInputElement).value).toBe('2026-12-09');
  });
});
