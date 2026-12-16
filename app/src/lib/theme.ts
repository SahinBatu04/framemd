export type ThemeMode = 'dark' | 'light';

export type ColorPaletteId =
  | 'pitwall_amber'
  | 'nordic_slate'
  | 'forest_emerald'
  | 'crimson_apex'
  | 'copper_forge'
  | 'cobalt_telemetry'
  | 'olive_tactical'
  | 'teal_horizon'
  | 'rose_graphite'
  | 'monochrome_ink';

export interface PaletteOption {
  id: ColorPaletteId;
  name_tr: string;
  name_en: string;
  swatchDark: string;
  swatchLight: string;
}

export const COLOR_PALETTES: PaletteOption[] = [
  {
    id: 'pitwall_amber',
    name_tr: 'Pit Duvarı Kehribarı',
    name_en: 'Pit Wall Amber',
    swatchDark: '#f0a630',
    swatchLight: '#b45309',
  },
  {
    id: 'nordic_slate',
    name_tr: 'İskandinav Arduvaz',
    name_en: 'Nordic Slate',
    swatchDark: '#64a3f4',
    swatchLight: '#1d4ed8',
  },
  {
    id: 'forest_emerald',
    name_tr: 'Orman Zümrüdü',
    name_en: 'Forest Emerald',
    swatchDark: '#38c793',
    swatchLight: '#047857',
  },
  {
    id: 'crimson_apex',
    name_tr: 'Apex Kırmızısı',
    name_en: 'Crimson Apex',
    swatchDark: '#ef6c6c',
    swatchLight: '#b91c1c',
  },
  {
    id: 'copper_forge',
    name_tr: 'Bakır Döküm',
    name_en: 'Copper Forge',
    swatchDark: '#eb8846',
    swatchLight: '#c2410c',
  },
  {
    id: 'cobalt_telemetry',
    name_tr: 'Kobalt Telemetri',
    name_en: 'Cobalt Telemetry',
    swatchDark: '#8792f5',
    swatchLight: '#3730a3',
  },
  {
    id: 'olive_tactical',
    name_tr: 'Taktik Zeytin',
    name_en: 'Olive Tactical',
    swatchDark: '#b2c450',
    swatchLight: '#4d6b18',
  },
  {
    id: 'teal_horizon',
    name_tr: 'Petrol Ufku',
    name_en: 'Teal Horizon',
    swatchDark: '#39bfb2',
    swatchLight: '#0f766e',
  },
  {
    id: 'rose_graphite',
    name_tr: 'Gül Grafit',
    name_en: 'Rose Graphite',
    swatchDark: '#e47c9b',
    swatchLight: '#9f1239',
  },
  {
    id: 'monochrome_ink',
    name_tr: 'Monokrom Mürekkep',
    name_en: 'Monochrome Ink',
    swatchDark: '#e5e7eb',
    swatchLight: '#1f232b',
  },
];

export function normalizeThemeMode(raw?: string): ThemeMode {
  return raw === 'light' ? 'light' : 'dark';
}

export function normalizePalette(raw?: string): ColorPaletteId {
  const valid = COLOR_PALETTES.find((p) => p.id === raw);
  return valid ? valid.id : 'pitwall_amber';
}

export function applyTheme(themeMode?: string, palette?: string): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = normalizeThemeMode(themeMode);
  root.dataset.palette = normalizePalette(palette);
}

export interface CanvasThemeColors {
  bg: string;
  surface: string;
  grid: string;
  axisText: string;
  ink: string;
  accent: string;
  accentFill: string;
  secondary: string;
  ok: string;
  critical: string;
  ping: string;
  gateway: string;
  bookmark: string;
}

/** Reads resolved CSS theme tokens for HTML5 Canvas charts so every chart adapts cleanly
 *  to both Dark/Light mode and all 10 palettes without hardcoded colors. */
export function readCanvasTheme(): CanvasThemeColors {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return {
      bg: '#14151a',
      surface: '#1c1e24',
      grid: '#2b2f3a',
      axisText: '#9aa0ad',
      ink: '#eceef2',
      accent: '#f0a630',
      accentFill: 'rgba(240, 166, 48, 0.14)',
      secondary: '#60a5fa',
      ok: '#4ade80',
      critical: '#ef4444',
      ping: '#38bdf8',
      gateway: '#a78bfa',
      bookmark: '#f59e0b',
    };
  }
  const s = getComputedStyle(document.documentElement);
  const v = (name: string, fb: string) => s.getPropertyValue(name).trim() || fb;
  return {
    bg: v('--chart-bg', '#14151a'),
    surface: v('--surface-1', '#1c1e24'),
    grid: v('--chart-grid', '#2b2f3a'),
    axisText: v('--chart-axis', '#9aa0ad'),
    ink: v('--ink', '#eceef2'),
    accent: v('--accent', '#f0a630'),
    accentFill: v('--accent-dim', 'rgba(240, 166, 48, 0.14)'),
    secondary: v('--chart-secondary', '#60a5fa'),
    ok: v('--ok', '#4ade80'),
    critical: v('--critical', '#ef4444'),
    ping: v('--chart-ping', '#38bdf8'),
    gateway: v('--chart-gateway', '#a78bfa'),
    bookmark: v('--chart-bookmark', '#f59e0b'),
  };
}
