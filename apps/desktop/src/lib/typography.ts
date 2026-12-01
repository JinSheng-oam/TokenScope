export const UI_FONT_OPTIONS = [
  { key: 'default', label: '默认' },
  { key: 'system', label: '系统界面字体' },
  { key: 'inter', label: 'Inter' },
  { key: 'source-sans', label: 'Source Sans 3' },
  { key: 'plex-sans', label: 'IBM Plex Sans' },
  { key: 'yahei', label: '微软雅黑' },
  { key: 'noto', label: '思源黑体 / Noto Sans CJK' },
  { key: 'dengxian', label: '等线' },
] as const;

export const UI_FONT_SCALES = [90, 100, 110, 120, 130] as const;
export const UI_FONT_SCALE_OPTIONS = UI_FONT_SCALES.map((scale) => ({
  key: String(scale),
  label: scale === 100 ? '100%（默认）' : `${scale}%`,
}));
export type Typography = {
  font: (typeof UI_FONT_OPTIONS)[number]['key'];
  scale: (typeof UI_FONT_SCALES)[number];
};

const STORAGE_KEY = 'tokenscope.typography';
export const DEFAULT_TYPOGRAPHY: Typography = { font: 'default', scale: 100 };

export function readTypography(): Typography {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
    if (!saved || typeof saved !== 'object') return DEFAULT_TYPOGRAPHY;
    const savedFont = 'font' in saved ? saved.font : undefined;
    const savedScale = 'scale' in saved ? saved.scale : undefined;
    return {
      font: UI_FONT_OPTIONS.find(({ key }) => key === savedFont)?.key ?? DEFAULT_TYPOGRAPHY.font,
      scale: UI_FONT_SCALES.find((scale) => scale === savedScale) ?? DEFAULT_TYPOGRAPHY.scale,
    };
  } catch {
    return DEFAULT_TYPOGRAPHY;
  }
}

export function applyTypography(value: Typography): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.uiFont = value.font;
  document.documentElement.style.fontSize = `${value.scale}%`;
}

export function saveTypography(value: Typography): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(value));
  } catch {
    // The preference still applies for this window if storage is unavailable.
  }
  applyTypography(value);
}
