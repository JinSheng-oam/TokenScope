// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
import { getDashboardSnapshot, startAgent, getAgentStatus } from './api';
import { createDashboardLoader } from './dashboardLoader';
import { dashboardRequestKey } from './dashboardRequests';
import { saveDashboardSnapshot } from './dashboardSnapshotStorage';
import type { AgentStatus, DashboardRange, DashboardSnapshot } from './types';

vi.mock('./api', () => ({
  startAgent: vi.fn(),
  getAgentStatus: vi.fn(),
  getDashboardSnapshot: vi.fn(),
}));

it('keeps the latest selection and rejects older snapshots from requests and events', async () => {
  const ready = { running: true, databaseReady: true } as AgentStatus;
  vi.mocked(startAgent).mockResolvedValue(ready);
  vi.mocked(getAgentStatus).mockResolvedValue(ready);
  let range: DashboardRange = 'all';
  let finishOld!: (snapshot: DashboardSnapshot) => void;
  const oldRequest = new Promise<DashboardSnapshot>((resolve) => { finishOld = resolve; });
  const current = { range: '7d', generated_at_ms: 200 } as DashboardSnapshot;
  vi.mocked(getDashboardSnapshot).mockReturnValueOnce(oldRequest).mockResolvedValueOnce(current);
  const snapshotChanged = vi.fn();
  const snapshotLoaded = vi.fn();
  const loader = createDashboardLoader({
    runtimeAvailable: () => true,
    selection: () => ({ range, start: '', end: '' }),
    agentChanged: vi.fn(),
    loadingChanged: vi.fn(),
    refreshingChanged: vi.fn(),
    errorChanged: vi.fn(),
    snapshotCleared: vi.fn(),
    snapshotChanged,
    snapshotLoaded,
  });

  const first = loader.load();
  await vi.waitFor(() => expect(getDashboardSnapshot).toHaveBeenCalledTimes(1));
  expect(loader.load(false)).toBe(first);
  expect(loader.load()).toBe(first);
  range = '7d';
  expect(await loader.load()).toBe(true);
  finishOld({ range: 'all', generated_at_ms: 300 } as DashboardSnapshot);
  expect(await first).toBe(false);
  loader.acceptSnapshot({ ...current, generated_at_ms: 100 }, dashboardRequestKey('7d'));
  expect(snapshotChanged.mock.calls).toEqual([[current]]);
  expect(snapshotLoaded.mock.calls).toEqual([[current]]);
  loader.dispose();
});

it('renders the saved range before the Agent is ready and replaces it after refresh', async () => {
  vi.clearAllMocks();
  const cached = { range: 'all', generated_at_ms: Date.now(), identity: { device_id: 'local' } } as DashboardSnapshot;
  const fresh = { ...cached, generated_at_ms: cached.generated_at_ms + 1 };
  saveDashboardSnapshot('all', dashboardRequestKey('all'), cached);
  let finishStartup!: (status: AgentStatus) => void;
  vi.mocked(startAgent).mockReturnValueOnce(new Promise((resolve) => { finishStartup = resolve; }));
  vi.mocked(getDashboardSnapshot).mockResolvedValueOnce(fresh);
  const snapshotChanged = vi.fn();
  const cachedSnapshotChanged = vi.fn();
  const loader = createDashboardLoader({
    runtimeAvailable: () => true,
    selection: () => ({ range: 'all', start: '', end: '' }),
    agentChanged: vi.fn(),
    loadingChanged: vi.fn(),
    refreshingChanged: vi.fn(),
    errorChanged: vi.fn(),
    snapshotCleared: vi.fn(),
    snapshotChanged,
    snapshotLoaded: vi.fn(),
    cachedSnapshotChanged,
  });

  try {
    const refresh = loader.load();
    expect(snapshotChanged.mock.calls).toEqual([[cached]]);
    expect(cachedSnapshotChanged.mock.calls).toEqual([[true]]);
    expect(getDashboardSnapshot).not.toHaveBeenCalled();
    finishStartup({ running: true, databaseReady: true } as AgentStatus);
    await refresh;
    expect(snapshotChanged.mock.calls).toEqual([[cached], [fresh]]);
    expect(cachedSnapshotChanged.mock.calls).toEqual([[true], [false]]);
  } finally {
    loader.dispose();
    localStorage.clear();
  }
});

it('shows loading for an uncached range and clears old data if the query fails', async () => {
  vi.clearAllMocks();
  localStorage.clear();
  const ready = { running: true, databaseReady: true } as AgentStatus;
  vi.mocked(startAgent).mockResolvedValue(ready);
  vi.mocked(getAgentStatus).mockResolvedValue(ready);
  let range: DashboardRange = 'all';
  const initial = { range, generated_at_ms: Date.now(), identity: { device_id: 'local' } } as DashboardSnapshot;
  let finishToday!: (snapshot: DashboardSnapshot) => void;
  const todayRequest = new Promise<DashboardSnapshot>((resolve) => { finishToday = resolve; });
  vi.mocked(getDashboardSnapshot)
    .mockResolvedValueOnce(initial)
    .mockReturnValueOnce(todayRequest)
    .mockRejectedValueOnce(new Error('查询失败'));

  let displayed: DashboardSnapshot | null = null;
  let loading = false;
  const errorChanged = vi.fn();
  const loader = createDashboardLoader({
    runtimeAvailable: () => true,
    selection: () => ({ range, start: '', end: '' }),
    agentChanged: vi.fn(),
    loadingChanged: (value) => { loading = value; },
    refreshingChanged: vi.fn(),
    errorChanged,
    snapshotCleared: () => { displayed = null; },
    snapshotChanged: (snapshot) => { displayed = snapshot; },
    snapshotLoaded: vi.fn(),
  });

  try {
    expect(await loader.load()).toBe(true);
    expect(displayed).toBe(initial);
    range = 'today';
    const pending = loader.load();
    expect(loading).toBe(true);
    expect(displayed).toBeNull();
    const today = { ...initial, range: 'today' } as DashboardSnapshot;
    finishToday(today);
    expect(await pending).toBe(true);
    expect(displayed).toBe(today);
    expect(loading).toBe(false);

    range = '7d';
    expect(await loader.load()).toBe(false);
    expect(displayed).toBeNull();
    expect(loading).toBe(false);
    expect(errorChanged).toHaveBeenLastCalledWith('查询失败');
  } finally {
    loader.dispose();
    localStorage.clear();
  }
});

it.each([
  { running: false, databaseReady: false, message: '采集服务未启动' },
  { running: true, databaseReady: false, message: '' },
])('does not report success while the Agent is unavailable or initializing', async (status) => {
  vi.clearAllMocks();
  vi.mocked(startAgent).mockResolvedValue(status as AgentStatus);
  const errorChanged = vi.fn();
  const loader = createDashboardLoader({
    runtimeAvailable: () => true,
    selection: () => ({ range: 'all', start: '', end: '' }),
    agentChanged: vi.fn(),
    loadingChanged: vi.fn(),
    refreshingChanged: vi.fn(),
    errorChanged,
    snapshotCleared: vi.fn(),
    snapshotChanged: vi.fn(),
    snapshotLoaded: vi.fn(),
  });
  try {
    expect(await loader.load()).toBe(false);
    expect(getDashboardSnapshot).not.toHaveBeenCalled();
    expect(errorChanged).toHaveBeenLastCalledWith(expect.stringMatching(/未启动|初始化/));
  } finally {
    loader.dispose();
  }
});

it('discards a previous-day request even when its range key is unchanged', async () => {
  vi.clearAllMocks();
  localStorage.clear();
  vi.mocked(startAgent).mockResolvedValue({ running: true, databaseReady: true } as AgentStatus);
  vi.mocked(getAgentStatus).mockResolvedValue({ running: true, databaseReady: true } as AgentStatus);
  let finishOld!: (snapshot: DashboardSnapshot) => void;
  const old = new Promise<DashboardSnapshot>((resolve) => { finishOld = resolve; });
  const fresh = { range: 'today', generated_at_ms: Date.now() } as DashboardSnapshot;
  vi.mocked(getDashboardSnapshot).mockReturnValueOnce(old).mockResolvedValueOnce(fresh);
  const snapshotChanged = vi.fn();
  const loader = createDashboardLoader({
    runtimeAvailable: () => true,
    selection: () => ({ range: 'today', start: '', end: '' }),
    agentChanged: vi.fn(), loadingChanged: vi.fn(), refreshingChanged: vi.fn(), errorChanged: vi.fn(),
    snapshotCleared: vi.fn(), snapshotChanged, snapshotLoaded: vi.fn(),
  });
  try {
    const previousDay = loader.load();
    await vi.waitFor(() => expect(getDashboardSnapshot).toHaveBeenCalledTimes(1));
    loader.resetForLocalDateChange();
    expect(await loader.load()).toBe(true);
    finishOld({ ...fresh, generated_at_ms: fresh.generated_at_ms - 1000 });
    expect(await previousDay).toBe(false);
    expect(snapshotChanged).toHaveBeenLastCalledWith(fresh);
  } finally {
    loader.dispose();
    localStorage.clear();
  }
});
