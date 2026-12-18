// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor } from '@testing-library/svelte';
import ExportMenu from './ExportMenu.svelte';
import type { StructuredReport } from './reportExport';

vi.mock('./api', () => ({
  saveExportFile: vi.fn(async (filename: string, content: string) => ({
    path: `/tmp/${filename}`,
    bytes: content.length,
  })),
}));

import { saveExportFile } from './api';

describe('ExportMenu.svelte', () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  const sampleReport = (): StructuredReport => ({
    reportType: 'models',
    title: '模型报告',
    fileStem: 'tokenscope-models',
    exportedAtIso: '2026-12-07T09:00:00.000Z',
    range: '7d',
    rangeLabel: '7 天',
    deviceScopeLabel: '本机',
    currencyCode: 'USD',
    privacyMode: false,
    summary: [{ label: '模型数', value: '1' }],
    columns: [
      { key: 'model', label: '模型', align: 'left' },
      { key: 'tokens', label: 'Token', align: 'right' },
    ],
    rows: [{ model: 'claude-sonnet-4', tokens: 1200 }],
  });

  it('exports CSV and copies Markdown to clipboard', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const { getByRole, getByText } = render(ExportMenu, {
      props: { buildReport: sampleReport },
    });

    await fireEvent.click(getByRole('button', { name: '导出' }));
    await fireEvent.click(getByRole('menuitem', { name: /导出 CSV/ }));

    await waitFor(() =>
      expect(saveExportFile).toHaveBeenCalledWith(
        'tokenscope-models-2026-12-07.csv',
        expect.stringContaining('\uFEFF模型,Token'),
      ),
    );
    expect(getByText(/已导出 \/tmp\/tokenscope-models-2026-12-07\.csv/)).toBeTruthy();

    await fireEvent.click(getByRole('button', { name: '导出' }));
    await fireEvent.click(getByRole('menuitem', { name: /复制 Markdown/ }));

    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(expect.stringContaining('# 模型报告')),
    );
    expect(getByText('已复制 Markdown 报表')).toBeTruthy();
  });

  it('triggers optional share callback from export menu', async () => {
    const onShare = vi.fn();
    const { getByRole } = render(ExportMenu, {
      props: { buildReport: sampleReport, onShare },
    });

    await fireEvent.click(getByRole('button', { name: '导出' }));
    await fireEvent.click(getByRole('menuitem', { name: /生成分享图/ }));
    expect(onShare).toHaveBeenCalledTimes(1);
  });
});
