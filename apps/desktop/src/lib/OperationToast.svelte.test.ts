// @vitest-environment happy-dom
import { fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { expect, it, vi } from 'vitest';
import OperationToast from './OperationToast.svelte';

it('stacks feedback outside the page and clears it on timeout, dismiss or navigation', async () => {
  vi.useFakeTimers();
  const stack = document.createElement('div');
  stack.id = 'operation-toast-stack';
  document.body.append(stack);
  const success = render(OperationToast, { message: 'AI 助手配置已保存。' });
  const failed = render(OperationToast, { error: '同步失败' });
  try {
    await tick();
    expect(stack.querySelector('[role="status"]')?.textContent).toContain('AI 助手配置已保存。');
    expect(stack.querySelector('[role="alert"]')?.textContent).toBe('同步失败');
    expect(success.container.querySelector('.operation-toast')).toBeNull();

    await vi.advanceTimersByTimeAsync(4000);
    await tick();
    expect(stack.textContent).not.toContain('AI 助手配置已保存。');
    expect(stack.querySelector('[role="alert"]')?.textContent).toBe('同步失败');

    await fireEvent.click(failed.getByRole('button', { name: '关闭错误提示' }));
    expect(stack.querySelector('[role="alert"]')).toBeNull();
    success.unmount();
    failed.unmount();
    expect(stack.childElementCount).toBe(0);
  } finally {
    vi.useRealTimers();
    stack.remove();
  }
});

it('keeps history feedback inside its native dialog', async () => {
  const stack = document.createElement('div');
  stack.id = 'operation-toast-stack';
  const dialog = document.createElement('dialog');
  document.body.append(stack, dialog);
  const toast = render(OperationToast, { target: dialog, props: { error: '无法写回会话' } });
  try {
    await tick();
    expect(dialog.querySelector('[role="alert"]')?.textContent).toBe('无法写回会话');
    expect(stack.childElementCount).toBe(0);
  } finally {
    toast.unmount();
    dialog.remove();
    stack.remove();
  }
});

it('allows a dismissible success message to be closed immediately', async () => {
  const toast = render(OperationToast, { message: '应用完成', dismissible: true });
  await fireEvent.click(toast.getByRole('button', { name: '关闭通知' }));
  expect(toast.queryByText('应用完成')).toBeNull();
});
