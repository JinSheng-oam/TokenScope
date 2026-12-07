// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest';
import {
  buildModelsReport,
  buildOverviewReport,
  buildProjectsReport,
  buildSessionsReport,
  escapeCsvField,
  exportReportFile,
  formatReportAsCsv,
  formatReportAsJson,
  formatReportAsMarkdown,
} from './reportExport';
import { maskDeviceName, maskProjectName, maskSessionTitle } from './privacyMode';
import type { SessionUsage, UsageBreakdown, UsageTotals } from './types';

vi.mock('./api', () => ({
  saveExportFile: vi.fn(async (filename: string, content: string) => ({
    path: `Downloads/${filename}`,
    bytes: content.length,
  })),
}));

import { saveExportFile } from './api';

describe('reportExport', () => {
  it('escapes RFC-4180 CSV fields and prepends UTF-8 BOM', () => {
    expect(escapeCsvField('plain')).toBe('plain');
    expect(escapeCsvField('a,b')).toBe('"a,b"');
    expect(escapeCsvField('say "hi"')).toBe('"say ""hi"""');
    expect(escapeCsvField('line1\nline2')).toBe('"line1\nline2"');

    const report = buildModelsReport({
      range: '7d',
      rangeLabel: '7 天',
      deviceScopeLabel: '本机 · WorkPC',
      models: [
        {
          key: 'anthropic/claude, "sonnet"',
          label: 'anthropic/claude, "sonnet"',
          total_tokens: 1500,
          record_count: 3,
          estimated_cost_microusd: 1_250_000,
          exact_records: 3,
          aggregate_records: 0,
          estimated_records: 0,
          unknown_precision_records: 0,
          untimed_records: 0,
        },
      ],
      exportedAtMs: Date.UTC(2026, 11, 7, 10, 0, 0),
    });

    const csv = formatReportAsCsv(report);
    expect(csv.startsWith('\uFEFF')).toBe(true);
    expect(csv).toContain('"claude, ""sonnet"""');
    expect(csv).toContain('$1.25');
  });

  it('formats structured JSON and aligned GFM Markdown', () => {
    const local: UsageTotals = {
      total_tokens: 1000,
      input_tokens: 400,
      cache_read_tokens: 500,
      cache_write_tokens: 0,
      output_tokens: 100,
      unclassified_tokens: 0,
      reasoning_tokens: 20,
      reasoning_known_records: 1,
      record_count: 2,
      estimated_cost_microusd: 2_500_000,
      estimated_cache_savings_microusd: null,
      priced_records: 2,
      unpriced_records: 0,
      exact_records: 2,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
    };

    const report = buildOverviewReport({
      range: '30d',
      rangeLabel: '30 天',
      deviceScopeLabel: '全部设备',
      local,
      daily: [{ date: '2026-12-06', total_tokens: 1000, input_tokens: 400, output_tokens: 100, cache_read_tokens: 500, cache_write_tokens: 0, estimated_cost_microusd: 2_500_000 }],
      exportedAtMs: Date.UTC(2026, 11, 7, 10, 0, 0),
    });

    const json = JSON.parse(formatReportAsJson(report));
    expect(json.reportType).toBe('overview');
    expect(json.currency).toBe('USD');
    expect(json.summary.find((s: { label: string }) => s.label === '缓存节省估算').value).toBe('暂无费率');
    expect(json.rows).toHaveLength(1);

    const md = formatReportAsMarkdown(report);
    expect(md).toContain('# TokenScope 使用总览报告');
    expect(md).toContain('| 日期');
    expect(md).toContain('---:');
    expect(md).toContain('2026-12-06');
  });

  it('applies privacyMode masking to projects, sessions, and device scope', () => {
    const projects: UsageBreakdown[] = [
      {
        key: 'prj_secret',
        label: 'SecretRepo',
        total_tokens: 2000,
        record_count: 4,
        estimated_cost_microusd: null,
        exact_records: 4,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
      },
    ];

    const prjReport = buildProjectsReport({
      range: 'all',
      rangeLabel: '全部',
      deviceScopeLabel: '本机 · SecretWorkstation',
      privacyMode: true,
      projects,
      exportedAtMs: Date.UTC(2026, 11, 7, 10, 0, 0),
    });
    expect(prjReport.deviceScopeLabel).toBe(`本机 · ${maskDeviceName('本机 · SecretWorkstation', 'local', true)}`);
    expect(prjReport.rows[0].project).toBe(maskProjectName('SecretRepo', 'prj_secret'));
    expect(JSON.stringify(prjReport)).not.toContain('SecretRepo');
    expect(JSON.stringify(prjReport)).not.toContain('SecretWorkstation');

    const session: SessionUsage = {
      session_id: 'sess-secret-999',
      tool_id: 'claude',
      total_tokens: 500,
      usage_record_count: 1,
      exact_records: 1,
      aggregate_records: 0,
      estimated_records: 0,
      unknown_precision_records: 0,
      untimed_records: 0,
      model_count: 1,
      known_response_count: 2,
      unknown_response_count: 0,
      last_event_at_ms: null,
      activity_observed_at_ms: null,
      display_name: 'Confidential Launch Plan',
      project_ids: ['prj_secret'],
      models: [{ model_id: 'claude-sonnet-4', total_tokens: 500, record_count: 1 }],
    };

    const sessReport = buildSessionsReport({
      range: '7d',
      rangeLabel: '7 天',
      deviceScopeLabel: '本机 · SecretWorkstation',
      privacyMode: true,
      sessions: [session],
      getProjectLabel: () => 'SecretRepo',
      exportedAtMs: Date.UTC(2026, 11, 7, 10, 0, 0),
    });
    expect(sessReport.rows[0].title).toBe(maskSessionTitle('Confidential Launch Plan', 'sess-secret-999'));
    expect(sessReport.rows[0].project).toBe(maskProjectName('SecretRepo', 'prj_secret'));
    expect(JSON.stringify(sessReport)).not.toContain('Confidential Launch Plan');
    expect(JSON.stringify(sessReport)).not.toContain('SecretRepo');
  });

  it('delegates file saving through saveExportFile', async () => {
    const report = buildModelsReport({
      range: 'all',
      rangeLabel: '全部',
      deviceScopeLabel: '全部设备',
      models: [],
      exportedAtMs: Date.UTC(2026, 11, 7, 10, 0, 0),
    });
    const res = await exportReportFile(report, 'json');
    expect(saveExportFile).toHaveBeenCalledWith('tokenscope-models-2026-12-07.json', expect.any(String));
    expect(res.path).toBe('Downloads/tokenscope-models-2026-12-07.json');
  });
});
