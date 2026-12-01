export const UI_FONT_OPTIONS = [
  { key: 'default', label: '默认' },
  { key: 'system', label: '系统界面字体' },
  { key: 'yahei', label: '微软雅黑' },
  { key: 'noto', label: '思源黑体 / Noto Sans CJK' },
  { key: 'serif', label: '宋体 / Noto Serif CJK' },
] as const;

export const UI_FONT_SCALES = [90, 100, 110, 120, 130] as const;
export type Typography = {
  font: (typeof UI_FONT_OPTIONS)[number]['key'];
  scale: (typeof UI_FONT_SCALES)[number];
};

const STORAGE_KEY = 'tokenscope.typography';
export const DEFAULT_TYPOGRAPHY: Typography = { font: 'default', scale: 100 };

function isTypography(value: unknown): value is Typography {
  if (!value || typeof value !== 'object' || !('font' in value) || !('scale' in value)) return false;
  return UI_FONT_OPTIONS.some(({ key }) => key === value.font)
    && UI_FONT_SCALES.some((scale) => scale === value.scale);
}

export function readTypography(): Typography {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
    return isTypography(saved) ? saved : DEFAULT_TYPOGRAPHY;
  } catch {
    return DEFAULT_TYPOGRAPHY;
  }
}

export function applyTypography(value: Typography): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.uiFont = value.font;
  document.documentElement.style.fontSize = `${value.scale}%`;
}

export function saveTypography(value: Typography): boolean {
  if (!isTypography(value)) return false;
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(value));
  } catch {
    // The preference still applies for this window if storage is unavailable.
  }
  applyTypography(value);
  return true;
}
