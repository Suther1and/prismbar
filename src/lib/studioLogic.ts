import {
  computeScrimAlpha,
  CURATED_DARK_BASES,
  DEFAULT_RESOLVED_TOKENS,
  DEFAULT_THEME_PROFILE,
  LOCKED_TASKBAR_HEIGHT_PX,
  MIN_GLASS_OPACITY,
  normalizeThemeProfile,
  SCRIM_THRESHOLD_OPACITY,
  type ResolvedTokens,
  type ThemeBackdropMode,
  type ThemeBasePreset,
  type ThemeDensity,
  type ThemeDepthPreset,
  type ThemeMotionPreset,
  type ThemePatch,
  type ThemePresetRecord,
  type ThemeProfile,
  type ThemeRadiusProfile,
  type ThemeSemanticPalette,
} from './theme';

export interface BuiltinStylePreset {
  id: 'architectural-obsidian' | 'night-oled' | 'frosted-basalt';
  name: string;
  dotHex: string;
  basePreset: ThemeBasePreset;
  depthPreset: ThemeDepthPreset;
  opacity: number;
  backdropMode: ThemeBackdropMode;
  accentHex: string;
  accentRgb: string;
  radiusProfile: ThemeRadiusProfile;
  density: ThemeDensity;
  motionPreset: ThemeMotionPreset;
}

export const BUILTIN_STYLE_PRESETS: readonly BuiltinStylePreset[] = [
  {
    id: 'architectural-obsidian',
    name: 'Обсидиан',
    dotHex: '#d95826',
    basePreset: 'obsidian',
    depthPreset: 'matte',
    opacity: 1.0,
    backdropMode: 'none',
    accentHex: '#d95826',
    accentRgb: '217, 88, 38',
    radiusProfile: 'standard',
    density: 'comfortable',
    motionPreset: 'fluid_spring',
  },
  {
    id: 'night-oled',
    name: 'Ночной OLED',
    dotHex: '#4f86f7',
    basePreset: 'oled',
    depthPreset: 'matte',
    opacity: 1.0,
    backdropMode: 'none',
    accentHex: '#4f86f7',
    accentRgb: '79, 134, 247',
    radiusProfile: 'standard',
    density: 'comfortable',
    motionPreset: 'snappy',
  },
  {
    id: 'frosted-basalt',
    name: 'Матовое стекло',
    dotHex: '#2db57d',
    basePreset: 'basalt',
    depthPreset: 'frosted',
    opacity: 0.76,
    backdropMode: 'blur',
    accentHex: '#2db57d',
    accentRgb: '45, 181, 125',
    radiusProfile: 'standard',
    density: 'comfortable',
    motionPreset: 'fluid_spring',
  },
] as const;

export const BUILTIN_PRESET_ID_SET = new Set<string>(BUILTIN_STYLE_PRESETS.map((p) => p.id));

export const GLASS_DEPTH_PRESETS: ReadonlyArray<{
  value: ThemeDepthPreset;
  label: string;
  defaultOpacity: number;
  defaultBackdrop: ThemeBackdropMode;
}> = [
  { value: 'matte', label: 'Матовый', defaultOpacity: 1.0, defaultBackdrop: 'none' },
  { value: 'light', label: 'Лёгкое', defaultOpacity: 0.78, defaultBackdrop: 'blur' },
  { value: 'frosted', label: 'Стекло', defaultOpacity: 0.56, defaultBackdrop: 'blur' },
  { value: 'liquid', label: 'Жидкое', defaultOpacity: 0.36, defaultBackdrop: 'blur' },
];

export const NATIVE_BACKDROP_OPTIONS: ReadonlyArray<{
  value: Exclude<ThemeBackdropMode, 'none'>;
  label: string;
}> = [
  { value: 'blur', label: 'Размытие' },
  { value: 'mica', label: 'Mica' },
  { value: 'acrylic', label: 'Acrylic' },
];

export const RADIUS_PROFILE_OPTIONS: ReadonlyArray<{
  value: ThemeRadiusProfile;
  label: string;
  title: string;
}> = [
  { value: 'sharp', label: 'Чёткий', title: 'Чёткий · 6px' },
  { value: 'standard', label: 'Стандарт', title: 'Стандарт · 10px' },
  { value: 'soft', label: 'Мягкий', title: 'Мягкий · 14px' },
];

export const DENSITY_OPTIONS: ReadonlyArray<{
  value: ThemeDensity;
  label: string;
  title: string;
}> = [
  { value: 'compact', label: 'Компакт', title: 'Компактная · 30px' },
  { value: 'comfortable', label: 'Комфорт', title: 'Комфортная · 36px' },
  { value: 'spacious', label: 'Простор', title: 'Просторная · 42px' },
];

export const MOTION_PRESET_OPTIONS: ReadonlyArray<{
  value: ThemeMotionPreset;
  label: string;
  title: string;
}> = [
  { value: 'fluid_spring', label: 'Пружина', title: 'Плавная пружина' },
  { value: 'snappy', label: 'Быстрый', title: 'Быстрый отклик' },
  { value: 'none', label: 'Без аним.', title: 'Без анимаций' },
];

export const SEMANTIC_PALETTE_OPTIONS: ReadonlyArray<{
  value: ThemeSemanticPalette;
  label: string;
  title: string;
}> = [
  { value: 'standard', label: 'Стандарт', title: 'Стандартная палитра статусов' },
  { value: 'muted', label: 'Приглуш.', title: 'Приглушённая палитра статусов' },
  { value: 'high_contrast', label: 'Контраст', title: 'Высокий контраст статусов' },
];

interface BasePaletteSpec {
  canvas: string;
  rail: string;
  s1: string;
  s2: string;
  s3: string;
  elevatedRgb: [number, number, number];
  scrim: string;
}

const BASE_PALETTE_SPECS: Record<ThemeBasePreset, BasePaletteSpec> = {
  obsidian: {
    canvas: '#0e0e11',
    rail: '#121216',
    s1: '#17171c',
    s2: '#1f1f26',
    s3: '#282831',
    elevatedRgb: [24, 24, 30],
    scrim: '#09090c',
  },
  midnight: {
    canvas: '#0b101b',
    rail: '#0e1422',
    s1: '#131a29',
    s2: '#1b2438',
    s3: '#24304a',
    elevatedRgb: [19, 26, 41],
    scrim: '#070b13',
  },
  espresso: {
    canvas: '#130f0d',
    rail: '#171210',
    s1: '#1d1714',
    s2: '#271f1b',
    s3: '#332924',
    elevatedRgb: [29, 23, 20],
    scrim: '#0c0908',
  },
  pine: {
    canvas: '#0b1310',
    rail: '#0e1714',
    s1: '#131e19',
    s2: '#1a2822',
    s3: '#23342c',
    elevatedRgb: [19, 30, 25],
    scrim: '#070d0b',
  },
  graphite: {
    canvas: '#16161a',
    rail: '#1a1a20',
    s1: '#202026',
    s2: '#292932',
    s3: '#33333e',
    elevatedRgb: [32, 32, 38],
    scrim: '#0d0d10',
  },
  oled: {
    canvas: '#050507',
    rail: '#0a0a0d',
    s1: '#101014',
    s2: '#18181f',
    s3: '#21212b',
    elevatedRgb: [16, 16, 20],
    scrim: '#030305',
  },
  basalt: {
    canvas: '#111318',
    rail: '#14171d',
    s1: '#1a1d24',
    s2: '#222630',
    s3: '#2c313d',
    elevatedRgb: [26, 29, 36],
    scrim: '#0a0c10',
  },
  amethyst: {
    canvas: '#13101a',
    rail: '#16131f',
    s1: '#1d1827',
    s2: '#272034',
    s3: '#322942',
    elevatedRgb: [29, 24, 39],
    scrim: '#0b0910',
  },
};

function clampNum(v: number, fallback: number, min: number, max: number): number {
  if (!Number.isFinite(v)) return fallback;
  return Math.min(max, Math.max(min, v));
}

export function parseHexRgb(raw: string): [number, number, number] | null {
  const trimmed = raw.trim();
  const body = trimmed.startsWith('#') ? trimmed.slice(1) : trimmed;
  if (/^[0-9a-f]{6}$/i.test(body)) {
    return [
      Number.parseInt(body.slice(0, 2), 16),
      Number.parseInt(body.slice(2, 4), 16),
      Number.parseInt(body.slice(4, 6), 16),
    ];
  }
  if (/^[0-9a-f]{3}$/i.test(body)) {
    return [
      Number.parseInt(body[0] + body[0], 16),
      Number.parseInt(body[1] + body[1], 16),
      Number.parseInt(body[2] + body[2], 16),
    ];
  }
  return null;
}

export function formatHex(r: number, g: number, b: number): string {
  const to2 = (n: number) => Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, '0');
  return `#${to2(r)}${to2(g)}${to2(b)}`;
}

export function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rf = r / 255;
  const gf = g / 255;
  const bf = b / 255;
  const max = Math.max(rf, gf, bf);
  const min = Math.min(rf, gf, bf);
  const l = (max + min) * 0.5;
  if (Math.abs(max - min) < 1e-9) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h =
    Math.abs(max - rf) < 1e-9
      ? (gf - bf) / d + (gf < bf ? 6 : 0)
      : Math.abs(max - gf) < 1e-9
        ? (bf - rf) / d + 2
        : (rf - gf) / d + 4;
  h *= 60;
  return [((h % 360) + 360) % 360, s, l];
}

export function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const hn = ((h % 360) + 360) % 360;
  const sn = clampNum(s, 0, 0, 1);
  const ln = clampNum(l, 0, 0, 1);
  const c = (1 - Math.abs(2 * ln - 1)) * sn;
  const x = c * (1 - Math.abs(((hn / 60) % 2) - 1));
  const m = ln - c * 0.5;
  let r1 = 0;
  let g1 = 0;
  let b1 = 0;
  if (hn < 60) [r1, g1, b1] = [c, x, 0];
  else if (hn < 120) [r1, g1, b1] = [x, c, 0];
  else if (hn < 180) [r1, g1, b1] = [0, c, x];
  else if (hn < 240) [r1, g1, b1] = [0, x, c];
  else if (hn < 300) [r1, g1, b1] = [x, 0, c];
  else [r1, g1, b1] = [c, 0, x];
  return [
    Math.round(clampNum(r1 + m, 0, 0, 1) * 255),
    Math.round(clampNum(g1 + m, 0, 0, 1) * 255),
    Math.round(clampNum(b1 + m, 0, 0, 1) * 255),
  ];
}

export function accentHueFromHex(hex: string): number {
  const rgb = parseHexRgb(hex);
  if (!rgb) return 17;
  const [h] = rgbToHsl(rgb[0], rgb[1], rgb[2]);
  return Math.round(h) % 360;
}

export function accentHexFromHue(hue: number): string {
  const [r, g, b] = hslToRgb(hue, 0.72, 0.54);
  return formatHex(r, g, b);
}

export function relativeLuminance(rgb: [number, number, number]): number {
  const lin = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2]);
}

export function wcagContrastRatioHex(fgHex: string, bgHex: string): number {
  const fg = parseHexRgb(fgHex) ?? [217, 88, 38];
  const bg = parseHexRgb(bgHex) ?? [14, 14, 17];
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

function adjustDarkSurfaceRgb(
  baseRgb: [number, number, number],
  hueShift: number,
  tint: number,
  lightness: number,
  contrastDelta: number,
  maxL: number,
): [number, number, number] {
  const [h, s, l] = rgbToHsl(baseRgb[0], baseRgb[1], baseRgb[2]);
  const nh = (((h + hueShift) % 360) + 360) % 360;
  const ns =
    tint >= 0
      ? clampNum(s + tint * 0.28, s, 0, 0.55)
      : clampNum(s * (1 + tint), s, 0, 0.55);
  const nl = clampNum(l + lightness * 0.45 + contrastDelta, l, 0.015, maxL);
  return hslToRgb(nh, ns, nl);
}

function deriveAccentVariants(hex: string): [string, string, string] {
  if (hex.toLowerCase() === '#d95826') {
    return ['#bd461a', '#a63a13', '#e56c3c'];
  }
  const rgb = parseHexRgb(hex) ?? [217, 88, 38];
  const [h, s, l] = rgbToHsl(rgb[0], rgb[1], rgb[2]);
  const white: [number, number, number] = [244, 244, 246];
  let btnL = clampNum(l - 0.06, 0.36, 0.18, 0.48);
  let btnRgb = hslToRgb(h, clampNum(s * 1.04, s, 0, 1), btnL);
  for (let i = 0; i < 24; i += 1) {
    const l1 = relativeLuminance(white);
    const l2 = relativeLuminance(btnRgb);
    const ratio = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    if (ratio >= 4.5 || btnL <= 0.16) break;
    btnL = Math.max(0.16, btnL - 0.02);
    btnRgb = hslToRgb(h, clampNum(s * 1.04, s, 0, 1), btnL);
  }
  const btnHoverRgb = hslToRgb(h, clampNum(s * 1.06, s, 0, 1), Math.max(0.12, btnL - 0.05));
  const hoverRgb = hslToRgb(h, clampNum(s * 0.98, s, 0, 1), Math.min(0.72, l + 0.07));
  return [
    formatHex(btnRgb[0], btnRgb[1], btnRgb[2]),
    formatHex(btnHoverRgb[0], btnHoverRgb[1], btnHoverRgb[2]),
    formatHex(hoverRgb[0], hoverRgb[1], hoverRgb[2]),
  ];
}

function formatAlpha3(alpha: number): string {
  const rounded = Math.round(clampNum(alpha, 0, 0, 1) * 1000) / 1000;
  const s = rounded.toFixed(3).replace(/0+$/, '');
  return s.endsWith('.') ? `${s}0` : s;
}

function ensureMutedInkContrast(bgSurface3Hex: string, minRatio = 4.5): string {
  const baseHex = DEFAULT_RESOLVED_TOKENS.inkMuted;
  if (wcagContrastRatioHex(baseHex, bgSurface3Hex) >= minRatio) {
    return baseHex;
  }
  const baseRgb = parseHexRgb(baseHex) ?? [148, 148, 163];
  const [h, s, startL] = rgbToHsl(baseRgb[0], baseRgb[1], baseRgb[2]);
  let candidate = baseHex;
  for (let l = startL + 0.004; l <= 0.85; l += 0.004) {
    const [r, g, b] = hslToRgb(h, s, l);
    candidate = formatHex(r, g, b);
    if (wcagContrastRatioHex(candidate, bgSurface3Hex) >= minRatio) {
      return candidate;
    }
  }
  return candidate;
}

/**
 * Pure TypeScript mirror of `theme_profile.rs::compute_resolved_tokens` for synchronous
 * `< 16 ms` live slider preview without waiting on disk I/O.
 */
export function computeClientResolvedTokens(
  profile: ThemeProfile,
  osAccentHex?: string | null,
): ResolvedTokens {
  const spec = BASE_PALETTE_SPECS[profile.palette.basePreset] ?? BASE_PALETTE_SPECS.obsidian;
  const hueShift = clampNum(profile.palette.baseFineTune.hueShift, 0, -180, 180);
  const tint = clampNum(profile.palette.baseFineTune.tint, 0, -1, 1);
  const lightness = clampNum(profile.palette.baseFineTune.lightness, 0, -0.12, 0.12);
  const surfaceContrast = clampNum(profile.palette.surfaceContrast, 1.0, 0.8, 1.4);
  const borderMult = clampNum(profile.palette.borderStrength, 1.0, 0, 2.0);

  const fineIsDefault =
    Math.abs(hueShift) < 1e-6 &&
    Math.abs(tint) < 1e-6 &&
    Math.abs(lightness) < 1e-6 &&
    Math.abs(surfaceContrast - 1.0) < 1e-6;

  let canvasRgb = parseHexRgb(spec.canvas) ?? [14, 14, 17];
  let railRgb = parseHexRgb(spec.rail) ?? [18, 18, 22];
  let s1Rgb = parseHexRgb(spec.s1) ?? [23, 23, 28];
  let s2Rgb = parseHexRgb(spec.s2) ?? [31, 31, 38];
  let s3Rgb = parseHexRgb(spec.s3) ?? [40, 40, 49];
  let elevRgb: [number, number, number] = [...spec.elevatedRgb];
  let scrimHex = spec.scrim;

  if (!fineIsDefault) {
    const cSpread = (surfaceContrast - 1.0) * 0.035;
    canvasRgb = adjustDarkSurfaceRgb(canvasRgb, hueShift, tint, lightness, -cSpread * 0.5, 0.12);
    railRgb = adjustDarkSurfaceRgb(railRgb, hueShift, tint, lightness, 0, 0.14);
    s1Rgb = adjustDarkSurfaceRgb(s1Rgb, hueShift, tint, lightness, cSpread * 0.4, 0.16);
    s2Rgb = adjustDarkSurfaceRgb(s2Rgb, hueShift, tint, lightness, cSpread * 0.8, 0.19);
    s3Rgb = adjustDarkSurfaceRgb(s3Rgb, hueShift, tint, lightness, cSpread * 1.1, 0.22);
    elevRgb = adjustDarkSurfaceRgb(elevRgb, hueShift, tint, lightness, 0, 0.17);
    const scrimRgb = adjustDarkSurfaceRgb(
      parseHexRgb(spec.scrim) ?? [9, 9, 12],
      hueShift,
      tint,
      lightness,
      -0.01,
      0.08,
    );
    scrimHex = formatHex(scrimRgb[0], scrimRgb[1], scrimRgb[2]);
  }

  const hairlineAlpha = clampNum(0.075 * borderMult, 0.075, 0, 0.4);
  const strongAlpha = clampNum(0.155 * borderMult, 0.155, 0, 0.55);

  const effectiveAccentSrc =
    profile.accent.syncWindowsAccent && osAccentHex ? osAccentHex : profile.accent.hex;
  const accentParsed = parseHexRgb(effectiveAccentSrc) ?? [217, 88, 38];
  const accentHex = formatHex(accentParsed[0], accentParsed[1], accentParsed[2]);
  const accentRgb = `${accentParsed[0]}, ${accentParsed[1]}, ${accentParsed[2]}`;
  const [accentBtnHex, accentBtnHoverHex, accentHoverHex] = deriveAccentVariants(accentHex);

  const sem =
    profile.accent.semanticPalette === 'muted'
      ? {
          okHex: '#429972',
          okInk: '#6ec29c',
          warnHex: '#bf8c40',
          warnInk: '#dcb16d',
          dangerHex: '#c46268',
          dangerInk: '#e0959a',
          infoHex: '#4ea3c8',
          infoInk: '#88c8e4',
        }
      : profile.accent.semanticPalette === 'high_contrast'
        ? {
            okHex: '#4ade80',
            okInk: '#86efac',
            warnHex: '#fbbf24',
            warnInk: '#fde68a',
            dangerHex: '#f87171',
            dangerInk: '#fecaca',
            infoHex: '#38bdf8',
            infoInk: '#bae6fd',
          }
        : {
            okHex: '#2ea06b',
            okInk: '#5cd49b',
            warnHex: '#d9912b',
            warnInk: '#f3b558',
            dangerHex: '#d95555',
            dangerInk: '#fca5a5',
            infoHex: '#38bdf8',
            infoInk: '#7dd3fc',
          };

  const radii =
    profile.geometry.radiusProfile === 'sharp'
      ? [4, 6, 6, 8, 10, 10, 14]
      : profile.geometry.radiusProfile === 'soft'
        ? [8, 10, 14, 16, 18, 20, 24]
        : [6, 8, 10, 12, 14, 16, 20];

  const [rowHeightPx, densityScale] =
    profile.geometry.density === 'compact'
      ? [30, 0.85]
      : profile.geometry.density === 'spacious'
        ? [42, 1.15]
        : [36, 1.0];

  const fontScale = clampNum(profile.geometry.fontScale, 1.0, 0.9, 1.15);
  const speedScale = clampNum(profile.motion.speedScale, 1.0, 0.5, 2.0);
  const motionDurationScale =
    profile.motion.preset === 'none'
      ? 0
      : profile.motion.preset === 'snappy'
        ? Math.round((0.65 / speedScale) * 100) / 100
        : Math.round((1.0 / speedScale) * 100) / 100;

  const opacity = clampNum(profile.glass.opacity, 1.0, MIN_GLASS_OPACITY, 1.0);
  const bgSurface3 = formatHex(s3Rgb[0], s3Rgb[1], s3Rgb[2]);
  const inkMuted = ensureMutedInkContrast(bgSurface3);

  return {
    ...DEFAULT_RESOLVED_TOKENS,
    bgCanvas: formatHex(canvasRgb[0], canvasRgb[1], canvasRgb[2]),
    bgRail: formatHex(railRgb[0], railRgb[1], railRgb[2]),
    bgSurface1: formatHex(s1Rgb[0], s1Rgb[1], s1Rgb[2]),
    bgSurface2: formatHex(s2Rgb[0], s2Rgb[1], s2Rgb[2]),
    bgSurface3,
    bgElevated: `rgba(${elevRgb[0]}, ${elevRgb[1]}, ${elevRgb[2]}, 0.97)`,
    surfaceScrim: scrimHex,
    scrimAlpha: computeScrimAlpha(opacity),
    scrimActive: opacity < SCRIM_THRESHOLD_OPACITY,
    surfaceRgbHi: `${s1Rgb[0]}, ${s1Rgb[1]}, ${s1Rgb[2]}`,
    surfaceRgbLo: `${canvasRgb[0]}, ${canvasRgb[1]}, ${canvasRgb[2]}`,
    borderHairline: `rgba(244, 244, 246, ${formatAlpha3(hairlineAlpha)})`,
    borderStrong: `rgba(244, 244, 246, ${formatAlpha3(strongAlpha)})`,
    inkMuted,
    accentHex,
    accentRgb,
    accentBtnHex,
    accentBtnHoverHex,
    accentHoverHex,
    accentSoft: `rgba(${accentRgb}, 0.14)`,
    accentBorder: `rgba(${accentRgb}, 0.36)`,
    accentFocus: `rgba(${accentRgb}, 0.64)`,
    ...sem,
    radiusXsPx: radii[0],
    radiusSmPx: radii[1],
    radiusMdPx: radii[2],
    radiusLgPx: radii[3],
    radiusXlPx: radii[4],
    radiusModalPx: radii[5],
    radiusChassisPx: radii[6],
    rowHeightPx,
    densityScale,
    fontScale,
    motionDurationScale,
    taskbarHeightPx: LOCKED_TASKBAR_HEIGHT_PX,
  };
}

export function applyPatchToProfileClient(
  prev: ThemeProfile,
  patch: ThemePatch,
): ThemeProfile {
  const base = normalizeThemeProfile(prev);
  const nextPalette = {
    ...base.palette,
    ...(patch.palette ?? {}),
    baseFineTune: {
      ...base.palette.baseFineTune,
      ...(patch.palette?.baseFineTune ?? {}),
    },
  };
  nextPalette.baseFineTune.hueShift = clampNum(nextPalette.baseFineTune.hueShift, 0, -180, 180);
  nextPalette.baseFineTune.tint = clampNum(nextPalette.baseFineTune.tint, 0, -1, 1);
  nextPalette.baseFineTune.lightness = clampNum(nextPalette.baseFineTune.lightness, 0, -0.12, 0.12);
  nextPalette.surfaceContrast = clampNum(nextPalette.surfaceContrast, 1.0, 0.8, 1.4);
  nextPalette.borderStrength = clampNum(nextPalette.borderStrength, 1.0, 0, 2.0);
  nextPalette.gradientStrength = nextPalette.surfaceGradients
    ? clampNum(nextPalette.gradientStrength, 0, 0, 1)
    : 0;

  const nextGlass = {
    ...base.glass,
    ...(patch.glass ?? {}),
  };
  nextGlass.opacity = clampNum(nextGlass.opacity, 1.0, MIN_GLASS_OPACITY, 1.0);
  nextGlass.specularBevel = clampNum(nextGlass.specularBevel, 0, 0, 1);

  const nextAccent = {
    ...base.accent,
    ...(patch.accent ?? {}),
  };
  if (patch.accent?.hex) {
    const parsed = parseHexRgb(patch.accent.hex);
    if (parsed) {
      nextAccent.hex = formatHex(parsed[0], parsed[1], parsed[2]);
      nextAccent.rgb = `${parsed[0]}, ${parsed[1]}, ${parsed[2]}`;
    }
  }
  nextAccent.glowStrength = clampNum(nextAccent.glowStrength, 0, 0, 1);

  const nextGeometry = {
    ...base.geometry,
    ...(patch.geometry ?? {}),
  };
  nextGeometry.fontScale = clampNum(nextGeometry.fontScale, 1.0, 0.9, 1.15);

  const nextMotion = {
    ...base.motion,
    ...(patch.motion ?? {}),
  };
  nextMotion.speedScale = clampNum(nextMotion.speedScale, 1.0, 0.5, 2.0);

  const nextActivePresetId =
    patch.activePresetId !== undefined ? patch.activePresetId : base.activePresetId;

  const draft: ThemeProfile = {
    ...base,
    activePresetId: nextActivePresetId,
    palette: nextPalette,
    glass: nextGlass,
    accent: nextAccent,
    geometry: nextGeometry,
    motion: nextMotion,
  };
  const preservedOsAccent =
    nextAccent.syncWindowsAccent && base.accent.syncWindowsAccent
      ? base.resolvedTokens.accentHex
      : null;
  draft.resolvedTokens = computeClientResolvedTokens(draft, preservedOsAccent);
  return draft;
}

export function profileToFullPatch(profile: ThemeProfile): ThemePatch {
  return {
    activePresetId: profile.activePresetId ?? null,
    palette: {
      basePreset: profile.palette.basePreset,
      baseFineTune: {
        hueShift: profile.palette.baseFineTune.hueShift,
        tint: profile.palette.baseFineTune.tint,
        lightness: profile.palette.baseFineTune.lightness,
      },
      surfaceContrast: profile.palette.surfaceContrast,
      borderStrength: profile.palette.borderStrength,
      surfaceGradients: profile.palette.surfaceGradients,
      gradientStrength: profile.palette.gradientStrength,
    },
    glass: {
      depthPreset: profile.glass.depthPreset,
      opacity: profile.glass.opacity,
      backdropMode: profile.glass.backdropMode,
      specularBevel: profile.glass.specularBevel,
    },
    accent: {
      mode: profile.accent.mode,
      hex: profile.accent.hex,
      rgb: profile.accent.rgb,
      syncWindowsAccent: profile.accent.syncWindowsAccent,
      glowStrength: profile.accent.glowStrength,
      semanticPalette: profile.accent.semanticPalette,
    },
    geometry: {
      radiusProfile: profile.geometry.radiusProfile,
      density: profile.geometry.density,
      fontScale: profile.geometry.fontScale,
    },
    motion: {
      preset: profile.motion.preset,
      speedScale: profile.motion.speedScale,
      tactilePress: profile.motion.tactilePress,
    },
  };
}

export function applyPresetClientFallback(
  prev: ThemeProfile,
  presetId: string,
): ThemeProfile | null {
  const builtin = BUILTIN_STYLE_PRESETS.find((p) => p.id === presetId);
  if (builtin) {
    const next = applyPatchToProfileClient(prev, {
      activePresetId: builtin.id,
      palette: {
        basePreset: builtin.basePreset,
        baseFineTune: { hueShift: 0, tint: 0, lightness: 0 },
        surfaceContrast: 1.0,
        borderStrength: 1.0,
        surfaceGradients: false,
        gradientStrength: 0,
      },
      glass: {
        depthPreset: builtin.depthPreset,
        opacity: builtin.opacity,
        backdropMode: builtin.backdropMode,
        specularBevel: 0,
      },
      accent: {
        mode: 'custom',
        hex: builtin.accentHex,
        rgb: builtin.accentRgb,
        syncWindowsAccent: false,
        glowStrength: 0,
        semanticPalette: 'standard',
      },
      geometry: {
        radiusProfile: builtin.radiusProfile,
        density: builtin.density,
        fontScale: 1.0,
      },
      motion: {
        preset: builtin.motionPreset,
        speedScale: 1.0,
        tactilePress: true,
      },
    });
    return { ...next, revision: prev.revision + 1, updatedAt: new Date().toISOString() };
  }
  const custom = prev.presets.find((p) => p.id === presetId);
  if (!custom) return null;
  const next = applyPatchToProfileClient(prev, {
    activePresetId: custom.id,
    palette: custom.palette,
    glass: custom.glass,
    accent: custom.accent,
    geometry: custom.geometry,
    motion: custom.motion,
  });
  return { ...next, revision: prev.revision + 1, updatedAt: new Date().toISOString() };
}

export function savePresetClientFallback(
  prev: ThemeProfile,
  name: string,
): { ok: true; profile: ThemeProfile } | { ok: false; error: string } {
  const cleanName = name.trim().slice(0, 48);
  if (!cleanName) return { ok: false, error: 'Введите название пресета' };
  if (prev.presets.length >= 64) {
    return { ok: false, error: 'Достигнут лимит пользовательских пресетов (64)' };
  }
  const now = new Date().toISOString();
  const id = `preset-${Date.now()}-${prev.presets.length + 1}`;
  const rec: ThemePresetRecord = {
    id,
    name: cleanName,
    updatedAt: now,
    palette: {
      ...prev.palette,
      baseFineTune: { ...prev.palette.baseFineTune },
    },
    glass: { ...prev.glass },
    accent: { ...prev.accent },
    geometry: { ...prev.geometry },
    motion: { ...prev.motion },
  };
  return {
    ok: true,
    profile: {
      ...prev,
      revision: prev.revision + 1,
      updatedAt: now,
      activePresetId: id,
      presets: [...prev.presets, rec],
    },
  };
}

export function validateAndParseThemeJsonClient(
  raw: string,
  prevRevision: number,
): { ok: true; profile: ThemeProfile } | { ok: false; error: string } {
  const trimmed = raw.replace(/^\uFEFF/, '').trim();
  if (!trimmed) {
    return { ok: false, error: 'Пустой JSON профиля темы' };
  }
  if (trimmed.length > 2 * 1024 * 1024) {
    return { ok: false, error: 'Файл профиля темы превышает лимит 2 МБ' };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return { ok: false, error: 'Неверный формат JSON профиля темы' };
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { ok: false, error: 'Профиль темы должен быть JSON-объектом' };
  }
  const normalized = normalizeThemeProfile(parsed as Partial<ThemeProfile>);
  const resolved = computeClientResolvedTokens(normalized);
  return {
    ok: true,
    profile: {
      ...normalized,
      revision: Math.max(prevRevision + 1, 1),
      updatedAt: new Date().toISOString(),
      resolvedTokens: resolved,
    },
  };
}

export function getBasePresetLabel(baseId: ThemeBasePreset): string {
  return CURATED_DARK_BASES.find((b) => b.id === baseId)?.label ?? 'Обсидиан';
}

export function getGlassDepthLabel(depth: ThemeDepthPreset): string {
  return GLASS_DEPTH_PRESETS.find((g) => g.value === depth)?.label ?? 'Матовый';
}

export function hasCustomBaseFineTune(profile: ThemeProfile): boolean {
  const ft = profile.palette.baseFineTune;
  return (
    Math.abs(ft.hueShift) > 0.5 ||
    Math.abs(ft.tint) > 0.01 ||
    Math.abs(ft.lightness) > 0.005
  );
}

export function cloneProfileForUndo(profile: ThemeProfile): ThemeProfile {
  return {
    ...DEFAULT_THEME_PROFILE,
    ...profile,
    palette: {
      ...profile.palette,
      baseFineTune: { ...profile.palette.baseFineTune },
    },
    glass: { ...profile.glass },
    accent: { ...profile.accent },
    geometry: { ...profile.geometry },
    motion: { ...profile.motion },
    resolvedTokens: { ...profile.resolvedTokens },
    presets: profile.presets.map((p) => ({
      ...p,
      palette: { ...p.palette, baseFineTune: { ...p.palette.baseFineTune } },
      glass: { ...p.glass },
      accent: { ...p.accent },
      geometry: { ...p.geometry },
      motion: { ...p.motion },
    })),
  };
}
