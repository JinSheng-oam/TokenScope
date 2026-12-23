import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import {
  DEFAULT_DASHBOARD_CARDS,
  STORAGE_KEY,
  cardWidthToGridClass,
  cardWidthToSpan,
  cardWidthToFraction,
  formatCardWidthPercent,
  fractionToCardWidth,
  dashboardLayoutPrefs,
  loadDashboardLayout,
  packCardsIntoRows,
  buildRowGridColumns,
  refreshDashboardLayoutPrefs,
  saveDashboardLayout,
  saveDashboardCardGap,
  saveDashboardCardRows,
  spanToCardWidth,
  widthPxToCardSpan,
  collectRowSeamFracs,
  snapResizeWidth,
  resetDashboardLayout,
  reorderCards,
  updateCardWidth,
  updateCardWidths,
  setCardVisibility,
} from './dashboardLayout';

describe('dashboardLayout', () => {
  const store = new Map<string, string>();

  beforeEach(() => {
    store.clear();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => store.set(key, value),
      removeItem: (key: string) => store.delete(key),
      clear: () => store.clear(),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('loads default cards when storage is empty', () => {
    const layout = loadDashboardLayout();
    expect(layout.length).toBe(DEFAULT_DASHBOARD_CARDS.length);
    expect(layout.find((c) => c.id === 'trend')?.width).toBe('2/3');
    expect(layout.find((c) => c.id === 'models')?.visible).toBe(true);
    expect(layout.find((c) => c.id === 'models')?.width).toBe('1/3');
    expect(layout.find((c) => c.id === 'sessions')?.visible).toBe(true);
    expect(layout.find((c) => c.id === 'sources')?.visible).toBe(true);
    expect(layout.find((c) => c.id === 'budget')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'integrity')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'projects')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'quotas')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'cost')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'efficiency')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'devices')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'activity')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'resets')?.visible).toBe(false);
    expect(layout.find((c) => c.id === 'subscription_roi')?.visible).toBe(false);
  });

  it('loads saved layout from storage and preserves custom order and size', () => {
    const custom = [
      { id: 'models', visible: true, width: 'full' },
      { id: 'trend', visible: true, width: '1/2' },
      { id: 'tools', visible: false, width: '1/3' },
    ];
    store.set(STORAGE_KEY, JSON.stringify(custom));

    const loaded = loadDashboardLayout();
    expect(loaded[0].id).toBe('models');
    expect(loaded[0].width).toBe('full');
    expect(loaded[1].id).toBe('trend');
    expect(loaded[1].width).toBe('1/2');
    expect(loaded[2].id).toBe('tools');
    expect(loaded[2].visible).toBe(false);

    // Missing cards from catalog should be appended
    expect(loaded.find((c) => c.id === 'metrics')).toBeDefined();
    expect(loaded.find((c) => c.id === 'sessions')).toBeDefined();
    expect(loaded.find((c) => c.id === 'quotas')).toBeDefined();
  });

  it('falls back to default on corrupted storage data', () => {
    store.set(STORAGE_KEY, '{ invalid json');
    const loaded = loadDashboardLayout();
    expect(loaded.length).toBe(DEFAULT_DASHBOARD_CARDS.length);
    expect(loaded[0].id).toBe('metrics');
  });

  it('saves dashboard layout to storage', () => {
    const cards = [
      { id: 'models' as const, visible: true, width: 'full' as const },
    ];
    saveDashboardLayout(cards);
    expect(store.get(STORAGE_KEY)).toBe(JSON.stringify(cards));
  });

  it('resets layout to defaults and clears storage', () => {
    store.set(STORAGE_KEY, JSON.stringify([{ id: 'trend', visible: true, width: 'full' }]));
    const reset = resetDashboardLayout();
    expect(store.has(STORAGE_KEY)).toBe(false);
    expect(reset.length).toBe(DEFAULT_DASHBOARD_CARDS.length);
    expect(reset[0].id).toBe('metrics');
  });

  it('reorders cards correctly', () => {
    const initial = loadDashboardLayout();
    const firstId = initial[0].id;
    const secondId = initial[1].id;

    const reordered = reorderCards(initial, 0, 1);
    expect(reordered[0].id).toBe(secondId);
    expect(reordered[1].id).toBe(firstId);

    // Out of bound handles gracefully
    expect(reorderCards(initial, -1, 2)).toEqual(initial);
    expect(reorderCards(initial, 0, 99)).toEqual(initial);
    expect(reorderCards(initial, 2, 2)).toEqual(initial);
  });

  it('updates card width for resizable cards and ignores fixed cards', () => {
    const initial = loadDashboardLayout();

    // 'trend' is resizable
    const updatedTrend = updateCardWidth(initial, 'trend', 'full');
    expect(updatedTrend.find((c) => c.id === 'trend')?.width).toBe('full');

    // 'metrics' is non-resizable, width should not change
    const updatedMetrics = updateCardWidth(initial, 'metrics', '1/3');
    expect(updatedMetrics.find((c) => c.id === 'metrics')?.width).toBe('full');
  });

  it('updates card visibility', () => {
    const initial = loadDashboardLayout();
    const updated = setCardVisibility(initial, 'tools', false);
    expect(updated.find((c) => c.id === 'tools')?.visible).toBe(false);

    const reShown = setCardVisibility(updated, 'tools', true);
    expect(reShown.find((c) => c.id === 'tools')?.visible).toBe(true);
  });

  it('maps card width to grid span classes and syncs dashboardLayoutPrefs store', () => {
    expect(cardWidthToGridClass('1/3')).toBe('col-span-4');
    expect(cardWidthToGridClass('1/2')).toBe('col-span-6');
    expect(cardWidthToGridClass('2/3')).toBe('col-span-8');
    expect(cardWidthToGridClass('full')).toBe('col-span-12');

    let snapshot: { gap: number; defaultRows: number; cards: { id: string }[] } | undefined;
    const unsubscribe = dashboardLayoutPrefs.subscribe((val) => {
      snapshot = val;
    });

    saveDashboardCardGap(22);
    saveDashboardCardRows(12);
    saveDashboardLayout([{ id: 'quotas', visible: true, width: '1/2', rows: 7 }]);
    expect(snapshot?.gap).toBe(22);
    expect(snapshot?.defaultRows).toBe(12);
    expect(snapshot?.cards).toEqual([{ id: 'quotas', visible: true, width: '1/2', rows: 7 }]);

    resetDashboardLayout();
    refreshDashboardLayoutPrefs();
    expect(snapshot?.gap).toBe(14);
    expect(snapshot?.defaultRows).toBe(5);
    expect(snapshot?.cards.length).toBe(DEFAULT_DASHBOARD_CARDS.length);
    unsubscribe();
  });

  it('supports free 24-column custom widths, clamping, and pixel conversion', () => {
    expect(cardWidthToSpan('1/3')).toBe(8);
    expect(cardWidthToSpan('1/2')).toBe(12);
    expect(cardWidthToSpan('2/3')).toBe(16);
    expect(cardWidthToSpan('full')).toBe(24);
    expect(cardWidthToSpan('10/24')).toBe(10);

    expect(spanToCardWidth(8)).toBe('1/3');
    expect(spanToCardWidth(12)).toBe('1/2');
    expect(spanToCardWidth(16)).toBe('2/3');
    expect(spanToCardWidth(24)).toBe('full');
    expect(spanToCardWidth(10)).toBe('10/24');
    expect(spanToCardWidth(2)).toBe('6/24');
    expect(spanToCardWidth(99)).toBe('full');

    expect(formatCardWidthPercent('1/3')).toBe('33%');
    expect(formatCardWidthPercent('1/2')).toBe('50%');
    expect(formatCardWidthPercent('10/24')).toBe('42%');
    expect(formatCardWidthPercent('full')).toBe('100%');

    expect(widthPxToCardSpan(593, 1200, 14)).toBe(12);
    expect(widthPxToCardSpan(391, 1200, 14)).toBe(8);
    expect(widthPxToCardSpan(1200, 1200, 14)).toBe(24);
    expect(widthPxToCardSpan(100, 1200, 14)).toBe(6);

    store.set(STORAGE_KEY, JSON.stringify([
      { id: 'trend', visible: true, width: '14/24' },
      { id: 'models', visible: true, width: '3/24' }, // below min -> falls back to default
    ]));
    const loaded = loadDashboardLayout();
    expect(loaded.find((c) => c.id === 'trend')?.width).toBe('14/24');
    expect(loaded.find((c) => c.id === 'models')?.width).toBe('1/3');
  });

  it('supports high-precision percentage widths and row packing for smooth split resizing', () => {
    expect(fractionToCardWidth(1 / 3)).toBe('1/3');
    expect(fractionToCardWidth(0.5)).toBe('1/2');
    expect(fractionToCardWidth(2 / 3)).toBe('2/3');
    expect(fractionToCardWidth(1)).toBe('full');
    expect(fractionToCardWidth(0.583)).toBe('58.3%');
    expect(fractionToCardWidth(0.1)).toBe('20%');
    expect(cardWidthToFraction('58.3%')).toBeCloseTo(0.583, 3);
    expect(formatCardWidthPercent('58.3%')).toBe('58%');

    const rows = packCardsIntoRows([
      { id: 'metrics', visible: true, width: 'full' },
      { id: 'trend', visible: true, width: '58.3%' },
      { id: 'models', visible: true, width: '41.7%' },
      { id: 'sessions', visible: true, width: '2/3' },
      { id: 'sources', visible: true, width: '1/3' },
    ]);
    expect(rows.map((r) => r.map((c) => c.id))).toEqual([
      ['metrics'],
      ['trend', 'models'],
      ['sessions', 'sources'],
    ]);
    expect(buildRowGridColumns(rows[1])).toBe('minmax(0, 0.5830fr) minmax(0, 0.4170fr)');

    const updated = updateCardWidths(rows.flat(), { trend: '62%', models: '38%' });
    expect(updated.find((c) => c.id === 'trend')?.width).toBe('62%');
    expect(updated.find((c) => c.id === 'models')?.width).toBe('38%');
  });

  it('snaps resizing to canonical ratios and adjacent-row seams', () => {
    const snappedHalf = snapResizeWidth(0.492, 0, 0.2, 0.8);
    expect(snappedHalf.leftFrac).toBeCloseTo(0.5, 4);
    expect(snappedHalf.snappedEdgeFrac).toBeCloseTo(0.5, 4);

    const snappedThird = snapResizeWidth(0.34, 0, 0.2, 0.8);
    expect(snappedThird.leftFrac).toBeCloseTo(1 / 3, 4);
    expect(snappedThird.snappedEdgeFrac).toBeCloseTo(1 / 3, 4);

    const free = snapResizeWidth(0.43, 0, 0.2, 0.8);
    expect(free.leftFrac).toBeCloseTo(0.43, 4);
    expect(free.snappedEdgeFrac).toBeNull();

    const rows = packCardsIntoRows([
      { id: 'trend', visible: true, width: '58.3%' },
      { id: 'models', visible: true, width: '41.7%' },
      { id: 'sessions', visible: true, width: '2/3' },
      { id: 'sources', visible: true, width: '1/3' },
    ]);
    const crossRowEdges = collectRowSeamFracs(rows, rows[1]);
    expect(crossRowEdges).toHaveLength(1);
    expect(crossRowEdges[0]).toBeCloseTo(0.583, 3);

    const aligned = snapResizeWidth(0.576, 0, 0.2, 0.8, crossRowEdges);
    expect(aligned.leftFrac).toBeCloseTo(0.583, 3);
    expect(aligned.snappedEdgeFrac).toBeCloseTo(0.583, 3);
  });
});
