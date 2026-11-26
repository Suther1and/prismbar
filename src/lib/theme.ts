export type ThemeBasePreset =
  | 'obsidian'
  | 'midnight'
  | 'espresso'
  | 'pine'
  | 'graphite'
  | 'oled'
  | 'basalt'
  | 'amethyst';

export type ThemeDepthPreset = 'matte' | 'light' | 'frosted' | 'liquid';
export type ThemeBackdropMode = 'none' | 'blur' | 'mica' | 'acrylic';
export type ThemeAccentMode = 'custom' | 'per_space';
export type ThemeSemanticPalette = 'standard' | 'muted' | 'high_contrast';
export type ThemeRadiusProfile = 'sharp' | 'standard' | 'soft';
export type ThemeDensity = 'compact' | 'comfortable' | 'spacious';
export type ThemeMotionPreset = 'fluid_spring' | 'snappy' | 'none';

export interface BaseFineTune {
  hueShift: number;
  tint: number;
  lightness: number;
  [key: string]: unknown;
}

export interface ThemePalette {
  basePreset: ThemeBasePreset;
  baseFineTune: BaseFineTune;
  surfaceContrast: number;
  borderStrength: number;
  surfaceGradients: boolean;
  gradientStrength: number;
  [key: string]: unknown;
}

export interface ThemeGlass {
  depthPreset: ThemeDepthPreset;
  opacity: number;
  backdropMode: ThemeBackdropMode;
  specularBevel: number;
  [key: string]: unknown;
}

export interface ThemeAccent {
  mode: ThemeAccentMode;
  hex: string;
  rgb: string;
  syncWindowsAccent: boolean;
  glowStrength: number;
  semanticPalette: ThemeSemanticPalette;
  [key: string]: unknown;
}

export interface ThemeGeometry {
  radiusProfile: ThemeRadiusProfile;
  density: ThemeDensity;
  fontScale: number;
  [key: string]: unknown;
}

export interface ThemeMotion {
  preset: ThemeMotionPreset;
  speedScale: number;
  tactilePress: boolean;
  [key: string]: unknown;
}

export interface ResolvedTokens {
  bgCanvas: string;
  bgRail: string;
  bgSurface1: string;
  bgSurface2: string;
  bgSurface3: string;
  bgElevated: string;
  surfaceScrim: string;
  scrimAlpha: number;
  scrimActive: boolean;
  surfaceRgbHi: string;
  surfaceRgbLo: string;
  borderHairline: string;
  borderStrong: string;
  inkPrimary: string;
  inkSecondary: string;
  inkMuted: string;
  inkDisabled: string;
  accentHex: string;
  accentRgb: string;
  accentBtnHex: string;
  accentBtnHoverHex: string;
  accentHoverHex: string;
  accentSoft: string;
  accentBorder: string;
  accentFocus: string;
  okHex: string;
  okInk: string;
  warnHex: string;
  warnInk: string;
  dangerHex: string;
  dangerInk: string;
  infoHex: string;
  infoInk: string;
  radiusXsPx: number;
  radiusSmPx: number;
  radiusMdPx: number;
  radiusLgPx: number;
  radiusXlPx: number;
  radiusModalPx: number;
  radiusChassisPx: number;
  rowHeightPx: number;
  densityScale: number;
  fontScale: number;
  motionDurationScale: number;
  taskbarHeightPx: number;
}

export interface ThemePresetRecord {
  id: string;
  name: string;
  updatedAt: string;
  palette: ThemePalette;
  glass: ThemeGlass;
  accent: ThemeAccent;
  geometry: ThemeGeometry;
  motion: ThemeMotion;
  [key: string]: unknown;
}

export interface ThemeProfile {
  schemaVersion: number;
  revision: number;
  updatedAt: string;
  activePresetId?: string | null;
  palette: ThemePalette;
  glass: ThemeGlass;
  accent: ThemeAccent;
  geometry: ThemeGeometry;
  motion: ThemeMotion;
  resolvedTokens: ResolvedTokens;
  presets: ThemePresetRecord[];
  [key: string]: unknown;
}

export interface ThemePatch {
  activePresetId?: string | null;
  palette?: Partial<Omit<ThemePalette, 'baseFineTune'>> & {
    baseFineTune?: Partial<BaseFineTune>;
  };
  glass?: Partial<ThemeGlass>;
  accent?: Partial<ThemeAccent>;
  geometry?: Partial<ThemeGeometry>;
  motion?: Partial<ThemeMotion>;
}

export interface ThemeRecoveryNotice {
  backupPath: string;
  backupFileName: string;
  message: string;
  reason: string;
}

export interface ThemeRootTarget {
  dataset: Record<string, string | undefined>;
  style: {
    setProperty: (name: string, value: string | null) => void;
  };
}

export interface CuratedDarkBase {
  id: ThemeBasePreset;
  label: string;
  canvas: string;
  surface1: string;
  character: string;
}

export interface CuratedAccentSwatch {
  id: string;
  label: string;
  hex: string;
  rgb: string;
}

export const LOCKED_TASKBAR_HEIGHT_PX = 58;
export const MIN_GLASS_OPACITY = 0.28;
export const SCRIM_THRESHOLD_OPACITY = 0.7;
export const DEFAULT_SCRIM_ALPHA = 0.22;
export const MAX_SCRIM_ALPHA = 0.38;

export function computeScrimAlpha(opacity: number): number {
  const op = Number.isFinite(opacity)
    ? Math.min(1.0, Math.max(MIN_GLASS_OPACITY, opacity))
    : 1.0;
  if (op >= SCRIM_THRESHOLD_OPACITY) {
    return DEFAULT_SCRIM_ALPHA;
  }
  const t = Math.min(
    1.0,
    Math.max(0.0, (SCRIM_THRESHOLD_OPACITY - op) / (SCRIM_THRESHOLD_OPACITY - MIN_GLASS_OPACITY)),
  );
  return Math.round((DEFAULT_SCRIM_ALPHA + t * (MAX_SCRIM_ALPHA - DEFAULT_SCRIM_ALPHA)) * 1000) / 1000;
}

export const CURATED_DARK_BASES: readonly CuratedDarkBase[] = [
  {
    id: 'obsidian',
    label: 'Обсидиан',
    canvas: '#0e0e11',
    surface1: '#17171c',
    character: 'Нейтральный обсидиан',
  },
  {
    id: 'midnight',
    label: 'Полночь',
    canvas: '#0b101b',
    surface1: '#131a29',
    character: 'Холодный ночной сланец',
  },
  {
    id: 'espresso',
    label: 'Эспрессо',
    canvas: '#130f0d',
    surface1: '#1d1714',
    character: 'Тёплый минеральный тёмный',
  },
  {
    id: 'pine',
    label: 'Хвоя',
    canvas: '#0b1310',
    surface1: '#131e19',
    character: 'Тихий хвойный графит',
  },
  {
    id: 'graphite',
    label: 'Графит',
    canvas: '#16161a',
    surface1: '#202026',
    character: 'Архитектурный графит',
  },
  {
    id: 'oled',
    label: 'OLED',
    canvas: '#050507',
    surface1: '#101014',
    character: 'Максимальный чёрный контраст',
  },
  {
    id: 'basalt',
    label: 'Базальт',
    canvas: '#111318',
    surface1: '#1a1d24',
    character: 'Вулканический сланец',
  },
  {
    id: 'amethyst',
    label: 'Аметист',
    canvas: '#13101a',
    surface1: '#1d1827',
    character: 'Приглушённый сумеречный фиолет',
  },
] as const;

export const CURATED_KAPSULA_ACCENTS: readonly CuratedAccentSwatch[] = [
  { id: 'terracotta', label: 'Терракота', hex: '#d95826', rgb: '217, 88, 38' },
  { id: 'cobalt', label: 'Кобальт', hex: '#4f86f7', rgb: '79, 134, 247' },
  { id: 'emerald', label: 'Изумруд', hex: '#2db57d', rgb: '45, 181, 125' },
  { id: 'amethyst', label: 'Аметист', hex: '#9a75f5', rgb: '154, 117, 245' },
  { id: 'amber', label: 'Янтарь', hex: '#e59f30', rgb: '229, 159, 48' },
  { id: 'garnet', label: 'Гранат', hex: '#e65d78', rgb: '230, 93, 120' },
] as const;

export const DEFAULT_RESOLVED_TOKENS: ResolvedTokens = {
  bgCanvas: '#0e0e11',
  bgRail: '#121216',
  bgSurface1: '#17171c',
  bgSurface2: '#1f1f26',
  bgSurface3: '#282831',
  bgElevated: 'rgba(24, 24, 30, 0.97)',
  surfaceScrim: '#09090c',
  scrimAlpha: DEFAULT_SCRIM_ALPHA,
  scrimActive: false,
  surfaceRgbHi: '23, 23, 28',
  surfaceRgbLo: '14, 14, 17',
  borderHairline: 'rgba(244, 244, 246, 0.075)',
  borderStrong: 'rgba(244, 244, 246, 0.155)',
  inkPrimary: '#f4f4f6',
  inkSecondary: '#a6a6b2',
  inkMuted: '#9494a3',
  inkDisabled: '#646473',
  accentHex: '#d95826',
  accentRgb: '217, 88, 38',
  accentBtnHex: '#bd461a',
  accentBtnHoverHex: '#a63a13',
  accentHoverHex: '#e56c3c',
  accentSoft: 'rgba(217, 88, 38, 0.14)',
  accentBorder: 'rgba(217, 88, 38, 0.36)',
  accentFocus: 'rgba(217, 88, 38, 0.64)',
  okHex: '#2ea06b',
  okInk: '#5cd49b',
  warnHex: '#d9912b',
  warnInk: '#f3b558',
  dangerHex: '#d95555',
  dangerInk: '#fca5a5',
  infoHex: '#38bdf8',
  infoInk: '#7dd3fc',
  radiusXsPx: 6,
  radiusSmPx: 8,
  radiusMdPx: 10,
  radiusLgPx: 12,
  radiusXlPx: 14,
  radiusModalPx: 16,
  radiusChassisPx: 20,
  rowHeightPx: 36,
  densityScale: 1.0,
  fontScale: 1.0,
  motionDurationScale: 1.0,
  taskbarHeightPx: LOCKED_TASKBAR_HEIGHT_PX,
};

export const DEFAULT_THEME_PROFILE: ThemeProfile = {
  schemaVersion: 1,
  revision: 1,
  updatedAt: '2026-11-24T00:00:00Z',
  activePresetId: 'architectural-obsidian',
  palette: {
    basePreset: 'obsidian',
    baseFineTune: { hueShift: 0, tint: 0, lightness: 0 },
    surfaceContrast: 1.0,
    borderStrength: 1.0,
    surfaceGradients: false,
    gradientStrength: 0.0,
  },
  glass: {
    depthPreset: 'matte',
    opacity: 1.0,
    backdropMode: 'none',
    specularBevel: 0.0,
  },
  accent: {
    mode: 'custom',
    hex: '#d95826',
    rgb: '217, 88, 38',
    syncWindowsAccent: false,
    glowStrength: 0.0,
    semanticPalette: 'standard',
  },
  geometry: {
    radiusProfile: 'standard',
    density: 'comfortable',
    fontScale: 1.0,
  },
  motion: {
    preset: 'fluid_spring',
    speedScale: 1.0,
    tactilePress: true,
  },
  resolvedTokens: { ...DEFAULT_RESOLVED_TOKENS },
  presets: [],
};

function hexToRgbTriplet(hex: string, fallback: string): string {
  const m = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!m) return fallback;
  return `${Number.parseInt(m[1], 16)}, ${Number.parseInt(m[2], 16)}, ${Number.parseInt(m[3], 16)}`;
}

function isValidRevision(rev: unknown): rev is number {
  return typeof rev === 'number' && Number.isSafeInteger(rev) && rev >= 0;
}

/**
 * Monotonic revision gate for live `theme-updated` broadcasts.
 * Drops stale revisions (`next.revision < prev.revision`) and duplicate unchanged revisions.
 */
export function shouldApplyThemeUpdate(
  prev: Pick<ThemeProfile, 'revision'> | null | undefined,
  next: Pick<ThemeProfile, 'revision'> | null | undefined,
): boolean {
  if (!next || !isValidRevision(next.revision)) {
    return false;
  }
  if (!prev || !isValidRevision(prev.revision)) {
    return true;
  }
  return next.revision > prev.revision;
}

export function normalizeThemeProfile(input?: Partial<ThemeProfile> | null): ThemeProfile {
  if (!input) {
    return {
      ...DEFAULT_THEME_PROFILE,
      palette: {
        ...DEFAULT_THEME_PROFILE.palette,
        baseFineTune: { ...DEFAULT_THEME_PROFILE.palette.baseFineTune },
      },
      glass: { ...DEFAULT_THEME_PROFILE.glass },
      accent: { ...DEFAULT_THEME_PROFILE.accent },
      geometry: { ...DEFAULT_THEME_PROFILE.geometry },
      motion: { ...DEFAULT_THEME_PROFILE.motion },
      resolvedTokens: { ...DEFAULT_RESOLVED_TOKENS },
      presets: [],
    };
  }

  const opacityRaw = input.glass?.opacity;
  const opacity =
    typeof opacityRaw === 'number' && Number.isFinite(opacityRaw)
      ? Math.min(1.0, Math.max(MIN_GLASS_OPACITY, opacityRaw))
      : DEFAULT_THEME_PROFILE.glass.opacity;

  const fontScaleRaw = input.geometry?.fontScale;
  const fontScale =
    typeof fontScaleRaw === 'number' && Number.isFinite(fontScaleRaw)
      ? Math.min(1.15, Math.max(0.9, fontScaleRaw))
      : DEFAULT_THEME_PROFILE.geometry.fontScale;

  const scrimAlpha =
    typeof input.resolvedTokens?.scrimAlpha === 'number' &&
    Number.isFinite(input.resolvedTokens.scrimAlpha)
      ? Math.min(MAX_SCRIM_ALPHA, Math.max(DEFAULT_SCRIM_ALPHA, input.resolvedTokens.scrimAlpha))
      : computeScrimAlpha(opacity);

  const mergedTokens: ResolvedTokens = {
    ...DEFAULT_RESOLVED_TOKENS,
    ...(input.resolvedTokens ?? {}),
    scrimAlpha,
    scrimActive:
      typeof input.resolvedTokens?.scrimActive === 'boolean'
        ? input.resolvedTokens.scrimActive
        : opacity < SCRIM_THRESHOLD_OPACITY,
    fontScale:
      typeof input.resolvedTokens?.fontScale === 'number' &&
      Number.isFinite(input.resolvedTokens.fontScale)
        ? Math.min(1.15, Math.max(0.9, input.resolvedTokens.fontScale))
        : fontScale,
    taskbarHeightPx: LOCKED_TASKBAR_HEIGHT_PX,
  };

  return {
    ...DEFAULT_THEME_PROFILE,
    ...input,
    schemaVersion: input.schemaVersion ?? DEFAULT_THEME_PROFILE.schemaVersion,
    revision: isValidRevision(input.revision) ? input.revision : DEFAULT_THEME_PROFILE.revision,
    palette: {
      ...DEFAULT_THEME_PROFILE.palette,
      ...(input.palette ?? {}),
      baseFineTune: {
        ...DEFAULT_THEME_PROFILE.palette.baseFineTune,
        ...(input.palette?.baseFineTune ?? {}),
      },
    },
    glass: {
      ...DEFAULT_THEME_PROFILE.glass,
      ...(input.glass ?? {}),
      opacity,
    },
    accent: {
      ...DEFAULT_THEME_PROFILE.accent,
      ...(input.accent ?? {}),
    },
    geometry: {
      ...DEFAULT_THEME_PROFILE.geometry,
      ...(input.geometry ?? {}),
      fontScale,
    },
    motion: {
      ...DEFAULT_THEME_PROFILE.motion,
      ...(input.motion ?? {}),
    },
    resolvedTokens: mergedTokens,
    presets: Array.isArray(input.presets) ? input.presets : [],
  };
}

/**
 * Applies the Ecosystem Theme Profile (`theme.json`) to `:root` (or a test target),
 * writing both canonical Architectural Obsidian CSS variables and legacy PrismBar bridge
 * variables so all open windows synchronize within `<= 150 ms`.
 */
export function applyThemeProfileToDocument(
  input?: Partial<ThemeProfile> | null,
  root?: ThemeRootTarget | null,
): ThemeProfile {
  const profile = normalizeThemeProfile(input);
  const target =
    root !== undefined
      ? root
      : typeof document !== 'undefined'
        ? document.documentElement
        : null;

  if (!target) {
    return profile;
  }

  const rt = profile.resolvedTokens;
  const opacity = profile.glass.opacity;
  const opacityLo = Math.max(0.24, Number((opacity - (opacity < 1 ? 0.04 : 0)).toFixed(3)));
  const isOpaque = opacity >= 0.999 || profile.glass.backdropMode === 'none';
  // Lift secondary/muted inks when translucent glass lets desktop wallpapers bleed through
  const effectiveInkSecondary = isOpaque ? rt.inkSecondary : '#e2e2ec';
  const effectiveInkMuted = isOpaque ? rt.inkMuted : '#d2d2e0';

  // Dataset hooks for CSS selectors
  target.dataset.theme = profile.palette.basePreset;
  target.dataset.glass = profile.glass.depthPreset;
  target.dataset.glassOpaque = isOpaque ? 'true' : 'false';
  target.dataset.backdropMode = profile.glass.backdropMode;
  target.dataset.accentMode = profile.accent.mode;
  target.dataset.scrimActive = rt.scrimActive ? 'true' : 'false';
  target.dataset.gradients = profile.palette.surfaceGradients ? 'on' : 'off';
  // AD-8 §2 & DESIGN.md: ambient aura blobs & cursor radial hover spotlights MUST NOT render
  target.dataset.hoverGlow = 'off';
  target.dataset.radius = profile.geometry.radiusProfile;
  target.dataset.density = profile.geometry.density;
  target.dataset.fontScale = String(Math.round(rt.fontScale * 100));
  target.dataset.tmCompactCols = rt.fontScale >= 1.099 ? 'true' : 'false';
  target.dataset.motion = profile.motion.preset;
  target.dataset.tactilePress = profile.motion.tactilePress ? 'on' : 'off';

  const set = (k: string, v: string) => target.style.setProperty(k, v);

  // Canonical Architectural Obsidian tokens
  set('--bg-canvas', rt.bgCanvas);
  set('--bg-rail', rt.bgRail);
  set('--bg-surface-1', rt.bgSurface1);
  set('--bg-surface-2', rt.bgSurface2);
  set('--bg-surface-3', rt.bgSurface3);
  set('--bg-elevated', rt.bgElevated);
  set('--surface-scrim', rt.surfaceScrim);
  set('--scrim-alpha', String(rt.scrimAlpha));
  set('--surface-rgb-hi', rt.surfaceRgbHi);
  set('--surface-rgb-lo', rt.surfaceRgbLo);
  set('--border-hairline', rt.borderHairline);
  set('--border-strong', rt.borderStrong);

  set('--ink-primary', rt.inkPrimary);
  set('--ink-secondary', effectiveInkSecondary);
  set('--ink-muted', effectiveInkMuted);
  set('--ink-disabled', rt.inkDisabled);

  set('--accent-btn', rt.accentBtnHex);
  set('--accent-btn-hover', rt.accentBtnHoverHex);
  set('--accent-hover', rt.accentHoverHex);
  set('--accent-soft', rt.accentSoft);
  set('--accent-border', rt.accentBorder);
  set('--accent-focus', rt.accentFocus);

  // Kapsula `--k-*` aliases (used by Style Studio & PrismBar 2.0 modules)
  set('--k-bg-canvas', rt.bgCanvas);
  set('--k-bg-rail', rt.bgRail);
  set('--k-bg-surface-1', rt.bgSurface1);
  set('--k-bg-surface-2', rt.bgSurface2);
  set('--k-bg-surface-3', rt.bgSurface3);
  set('--k-bg-elevated', rt.bgElevated);
  set('--k-border-hairline', rt.borderHairline);
  set('--k-border-strong', rt.borderStrong);
  set('--k-ink-primary', rt.inkPrimary);
  set('--k-ink-secondary', effectiveInkSecondary);
  set('--k-ink-muted', effectiveInkMuted);
  set('--k-ink-disabled', rt.inkDisabled);
  set('--k-accent', rt.accentHex);
  set('--k-accent-btn', rt.accentBtnHex);
  set('--k-accent-btn-hover', rt.accentBtnHoverHex);
  set('--k-accent-hover', rt.accentHoverHex);
  set('--k-accent-soft', rt.accentSoft);
  set('--k-accent-border', rt.accentBorder);
  set('--k-accent-focus', rt.accentFocus);

  // Semantic metric tokens
  set('--ok', rt.okHex);
  set('--ok-rgb', hexToRgbTriplet(rt.okHex, '46, 160, 107'));
  set('--ok-ink', rt.okInk);
  set('--warn', rt.warnHex);
  set('--warn-rgb', hexToRgbTriplet(rt.warnHex, '217, 145, 43'));
  set('--warn-ink', rt.warnInk);
  set('--danger', rt.dangerHex);
  set('--danger-rgb', hexToRgbTriplet(rt.dangerHex, '217, 85, 85'));
  set('--danger-ink', rt.dangerInk);
  set('--info', rt.infoHex);
  set('--info-rgb', hexToRgbTriplet(rt.infoHex, '56, 189, 248'));
  set('--info-ink', rt.infoInk);

  // Geometry, density, typography scale, motion & locked 58px taskbar
  set('--radius-xs', `${rt.radiusXsPx}px`);
  set('--radius-sm', `${rt.radiusSmPx}px`);
  set('--radius-md', `${rt.radiusMdPx}px`);
  set('--radius-lg', `${rt.radiusLgPx}px`);
  set('--radius-xl', `${rt.radiusXlPx}px`);
  set('--radius-modal', `${rt.radiusModalPx}px`);
  set('--radius-chassis', `${rt.radiusChassisPx}px`);
  set('--row-height', `${rt.rowHeightPx}px`);
  set('--density-scale', String(rt.densityScale));
  set('--font-scale', String(rt.fontScale));
  set('--motion-duration-scale', String(rt.motionDurationScale));
  set('--taskbar-height', `${LOCKED_TASKBAR_HEIGHT_PX}px`);

  // Glass & surface tuning parameters
  set('--glass-opacity', String(opacity));
  set('--specular-bevel', String(profile.glass.specularBevel));
  set('--accent-glow-strength', String(profile.accent.glowStrength));
  set('--gradient-strength', String(profile.palette.gradientStrength));

  // Legacy PrismBar bridge variables (live-updates all 4 existing shell windows immediately)
  set('--bg-solid', rt.bgCanvas);
  set('--theme-solid-hex', rt.bgCanvas);
  set('--theme-elevated-hex', rt.bgSurface1);
  set('--theme-rgb-hi', rt.surfaceRgbHi);
  set('--theme-rgb-lo', rt.surfaceRgbLo);
  set('--theme-dock-rgb-hi', rt.surfaceRgbHi);
  set('--theme-dock-rgb-lo', rt.surfaceRgbLo);
  set('--glass-alpha-hi', String(opacity));
  set('--glass-alpha-lo', String(opacityLo));
  set('--glass-fly-hi', String(opacity));
  set('--glass-fly-lo', String(opacityLo));
  set('--t1', rt.inkPrimary);
  set('--t2', effectiveInkSecondary);
  set('--t3', effectiveInkMuted);
  set('--t4', rt.inkDisabled);
  set('--stroke-subtle', rt.borderHairline);
  set('--stroke-hair', rt.borderHairline);
  set('--stroke-hi', rt.borderStrong);
  set('--global-accent', rt.accentHex);
  set('--global-accent-rgb', rt.accentRgb);
  set('--accent', rt.accentHex);
  set('--accent-rgb', rt.accentRgb);

  return profile;
}
