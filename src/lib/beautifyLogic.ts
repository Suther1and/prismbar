import type { BeautifyPrefs } from './toolsIpc';
import { DEFAULT_ACCENT_HEX, normalizeHexColor } from './annotationModel';

/**
 * Pure Beautify backdrop presets, layout geometry, and full-res Canvas2D compositor
 * for PrismBar Screenshot Editor (Blueprint §3.7).
 *
 * Preset 0 ("Obsidian") dynamically derives its gradient stops from `--accent`
 * and `--bg-canvas` in `theme.json`.
 */

export interface BeautifyState extends BeautifyPrefs {
  enabled: boolean;
}

export interface BeautifyPreset {
  id: string;
  nameRu: string;
  nameEn: string;
  angle: number;
  stops: readonly [number, string][];
  css: string;
}

export interface BeautifyLayout {
  outWidth: number;
  outHeight: number;
  padPx: number;
  contentX: number;
  contentY: number;
  cornerRadius: number;
}

export const BEAUTIFY_PADDING_STEPS = [28, 52, 84] as const;
export const BEAUTIFY_PADDING_LABELS = ['S', 'M', 'L'] as const;
export const BEAUTIFY_PRESET_COUNT = 7;

export const DEFAULT_BEAUTIFY_STATE: BeautifyState = {
  enabled: false,
  preset: 0,
  padding: 1,
  rounded: true,
  shadow: true,
};

function parseRgb(hex: string): [number, number, number] {
  const norm = normalizeHexColor(hex) ?? '#0e0e11';
  const n = parseInt(norm.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${clamp(r).toString(16).padStart(2, '0')}${clamp(g).toString(16).padStart(2, '0')}${clamp(b).toString(16).padStart(2, '0')}`;
}

export function mixHexColors(baseHex: string, tintHex: string, weight: number): string {
  const t = Math.max(0, Math.min(1, weight));
  const [br, bg, bb] = parseRgb(baseHex);
  const [tr, tg, tb] = parseRgb(tintHex);
  return rgbToHex(br + (tr - br) * t, bg + (tg - bg) * t, bb + (tb - bb) * t);
}

/**
 * Builds Preset 0 ("Obsidian") dynamically from the active PrismBar theme tokens.
 */
export function buildObsidianPreset(
  accentHex: string = DEFAULT_ACCENT_HEX,
  baseCanvasHex = '#0e0e11',
): BeautifyPreset {
  const accent = normalizeHexColor(accentHex) ?? DEFAULT_ACCENT_HEX;
  const base = normalizeHexColor(baseCanvasHex) ?? '#0e0e11';

  const stop0 = mixHexColors(base, accent, 0.24);
  const stopMid = mixHexColors(base, '#1f1f28', 0.65);
  const stopEnd = mixHexColors(base, accent, 0.44);

  const stops: [number, string][] = [
    [0, stop0],
    [0.52, stopMid],
    [1, stopEnd],
  ];

  return {
    id: 'obsidian',
    nameRu: 'Обсидиан',
    nameEn: 'Obsidian',
    angle: 135,
    stops,
    css: `linear-gradient(135deg, ${stop0} 0%, ${stopMid} 52%, ${stopEnd} 100%)`,
  };
}

const STATIC_BEAUTIFY_PRESETS: readonly BeautifyPreset[] = [
  {
    id: 'sequoia',
    nameRu: 'Закат',
    nameEn: 'Sequoia',
    angle: 135,
    stops: [
      [0, '#FF6A88'],
      [0.52, '#FF99AC'],
      [1, '#7F53AC'],
    ],
    css: 'linear-gradient(135deg, #FF6A88 0%, #FF99AC 52%, #7F53AC 100%)',
  },
  {
    id: 'sonoma',
    nameRu: 'Океан',
    nameEn: 'Sonoma',
    angle: 135,
    stops: [
      [0, '#0F4C81'],
      [0.5, '#1E88E5'],
      [1, '#38BDF8'],
    ],
    css: 'linear-gradient(135deg, #0F4C81 0%, #1E88E5 50%, #38BDF8 100%)',
  },
  {
    id: 'midnight',
    nameRu: 'Полночь',
    nameEn: 'Midnight',
    angle: 140,
    stops: [
      [0, '#0F172A'],
      [0.55, '#1E293B'],
      [1, '#334155'],
    ],
    css: 'linear-gradient(140deg, #0F172A 0%, #1E293B 55%, #334155 100%)',
  },
  {
    id: 'aurora',
    nameRu: 'Аврора',
    nameEn: 'Aurora',
    angle: 135,
    stops: [
      [0, '#0D9488'],
      [0.5, '#10B981'],
      [1, '#6366F1'],
    ],
    css: 'linear-gradient(135deg, #0D9488 0%, #10B981 50%, #6366F1 100%)',
  },
  {
    id: 'amber',
    nameRu: 'Янтарь',
    nameEn: 'Amber',
    angle: 135,
    stops: [
      [0, '#F59E0B'],
      [0.5, '#EF4444'],
      [1, '#EC4899'],
    ],
    css: 'linear-gradient(135deg, #F59E0B 0%, #EF4444 50%, #EC4899 100%)',
  },
  {
    id: 'paper',
    nameRu: 'Бумага',
    nameEn: 'Paper',
    angle: 145,
    stops: [
      [0, '#F3F4F6'],
      [1, '#D1D5DB'],
    ],
    css: 'linear-gradient(145deg, #F3F4F6 0%, #D1D5DB 100%)',
  },
];

export function getBeautifyPresets(
  accentHex: string = DEFAULT_ACCENT_HEX,
  baseCanvasHex = '#0e0e11',
): BeautifyPreset[] {
  return [buildObsidianPreset(accentHex, baseCanvasHex), ...STATIC_BEAUTIFY_PRESETS];
}

export function getBeautifyPreset(
  index: number,
  accentHex: string = DEFAULT_ACCENT_HEX,
  baseCanvasHex = '#0e0e11',
): BeautifyPreset {
  const presets = getBeautifyPresets(accentHex, baseCanvasHex);
  const safe = ((Math.trunc(index) % presets.length) + presets.length) % presets.length;
  return presets[safe];
}

export function getBeautifyPaddingPx(paddingIndex: number): number {
  const clamped = Math.max(
    0,
    Math.min(BEAUTIFY_PADDING_STEPS.length - 1, Math.round(paddingIndex)),
  );
  return BEAUTIFY_PADDING_STEPS[clamped];
}

export function normalizeBeautifyPrefs(prefs?: Partial<BeautifyPrefs> | null): BeautifyPrefs {
  const presetRaw = typeof prefs?.preset === 'number' && Number.isFinite(prefs.preset) ? prefs.preset : 0;
  const padRaw = typeof prefs?.padding === 'number' && Number.isFinite(prefs.padding) ? prefs.padding : 1;
  return {
    preset: ((Math.trunc(presetRaw) % BEAUTIFY_PRESET_COUNT) + BEAUTIFY_PRESET_COUNT) % BEAUTIFY_PRESET_COUNT,
    padding: Math.max(0, Math.min(BEAUTIFY_PADDING_STEPS.length - 1, Math.round(padRaw))),
    rounded: typeof prefs?.rounded === 'boolean' ? prefs.rounded : true,
    shadow: typeof prefs?.shadow === 'boolean' ? prefs.shadow : true,
  };
}

/**
 * Computes exact output pixel dimensions and inner screenshot frame placement.
 */
export function computeBeautifyLayout(params: {
  contentWidth: number;
  contentHeight: number;
  state: BeautifyState;
  scale?: number;
}): BeautifyLayout {
  const contentWidth = Math.max(1, Math.round(params.contentWidth));
  const contentHeight = Math.max(1, Math.round(params.contentHeight));
  const scale = params.scale && params.scale > 0 ? params.scale : 1;

  if (!params.state.enabled) {
    return {
      outWidth: contentWidth,
      outHeight: contentHeight,
      padPx: 0,
      contentX: 0,
      contentY: 0,
      cornerRadius: 0,
    };
  }

  const padPx = Math.round(getBeautifyPaddingPx(params.state.padding) * scale);
  const outWidth = Math.max(1, contentWidth + padPx * 2);
  const outHeight = Math.max(1, contentHeight + padPx * 2);
  const cornerRadius = params.state.rounded
    ? Math.round(Math.min(18 * scale, Math.min(contentWidth, contentHeight) * 0.14))
    : 0;

  return {
    outWidth,
    outHeight,
    padPx,
    contentX: padPx,
    contentY: padPx,
    cornerRadius,
  };
}

function traceRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const cr = Math.max(0, Math.min(r, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + cr, y);
  ctx.arcTo(x + w, y, x + w, y + h, cr);
  ctx.arcTo(x + w, y + h, x, y + h, cr);
  ctx.arcTo(x, y + h, x, y, cr);
  ctx.arcTo(x, y, x + w, y, cr);
  ctx.closePath();
}

export interface RenderBeautifiedParams {
  source: CanvasImageSource;
  sourceWidth: number;
  sourceHeight: number;
  annotationsCanvas?: HTMLCanvasElement | null;
  state: BeautifyState;
  scale?: number;
  accentHex?: string;
  baseCanvasHex?: string;
  targetCanvas?: HTMLCanvasElement;
}

/**
 * Full-resolution Canvas2D compositor: renders backdrop gradient, dual-layer soft shadow,
 * clipped rounded card with source + annotations, and subtle rim highlight.
 */
export function renderBeautifiedCanvas(params: RenderBeautifiedParams): HTMLCanvasElement {
  const {
    source,
    sourceWidth,
    sourceHeight,
    annotationsCanvas,
    state,
    scale = 1,
    accentHex = DEFAULT_ACCENT_HEX,
    baseCanvasHex = '#0e0e11',
  } = params;

  const layout = computeBeautifyLayout({
    contentWidth: sourceWidth,
    contentHeight: sourceHeight,
    state,
    scale,
  });

  const canvas = params.targetCanvas ?? document.createElement('canvas');
  if (canvas.width !== layout.outWidth || canvas.height !== layout.outHeight) {
    canvas.width = layout.outWidth;
    canvas.height = layout.outHeight;
  }

  const g = canvas.getContext('2d');
  if (!g) {
    throw new Error('Canvas 2D context unavailable');
  }

  g.setTransform(1, 0, 0, 1, 0, 0);
  g.clearRect(0, 0, layout.outWidth, layout.outHeight);

  if (!state.enabled) {
    g.drawImage(source, 0, 0, sourceWidth, sourceHeight);
    if (annotationsCanvas && annotationsCanvas.width > 0 && annotationsCanvas.height > 0) {
      g.drawImage(annotationsCanvas, 0, 0, sourceWidth, sourceHeight);
    }
    return canvas;
  }

  const preset = getBeautifyPreset(state.preset, accentHex, baseCanvasHex);
  const rad = ((preset.angle - 90) * Math.PI) / 180;
  const cx = layout.outWidth / 2;
  const cy = layout.outHeight / 2;
  const span = Math.abs(layout.outWidth * Math.cos(rad)) + Math.abs(layout.outHeight * Math.sin(rad));
  const dx = (Math.cos(rad) * span) / 2;
  const dy = (Math.sin(rad) * span) / 2;
  const grad = g.createLinearGradient(cx - dx, cy - dy, cx + dx, cy + dy);
  for (const [offset, color] of preset.stops) {
    grad.addColorStop(offset, color);
  }
  g.fillStyle = grad;
  g.fillRect(0, 0, layout.outWidth, layout.outHeight);

  const { padPx, cornerRadius } = layout;

  if (state.shadow) {
    // Primary deep ambient drop shadow
    g.save();
    traceRoundedRect(g, padPx, padPx, sourceWidth, sourceHeight, cornerRadius);
    g.shadowColor = 'rgba(0, 0, 0, 0.44)';
    g.shadowBlur = Math.round(44 * scale);
    g.shadowOffsetX = 0;
    g.shadowOffsetY = Math.round(18 * scale);
    g.fillStyle = '#000000';
    g.fill();
    g.restore();

    // Secondary crisp contact shadow
    g.save();
    traceRoundedRect(g, padPx, padPx, sourceWidth, sourceHeight, cornerRadius);
    g.shadowColor = 'rgba(0, 0, 0, 0.24)';
    g.shadowBlur = Math.round(12 * scale);
    g.shadowOffsetX = 0;
    g.shadowOffsetY = Math.round(4 * scale);
    g.fillStyle = '#000000';
    g.fill();
    g.restore();
  }

  // Clipped screenshot + annotation composite
  g.save();
  traceRoundedRect(g, padPx, padPx, sourceWidth, sourceHeight, cornerRadius);
  g.clip();
  g.drawImage(source, padPx, padPx, sourceWidth, sourceHeight);
  if (annotationsCanvas && annotationsCanvas.width > 0 && annotationsCanvas.height > 0) {
    g.drawImage(annotationsCanvas, padPx, padPx, sourceWidth, sourceHeight);
  }
  g.restore();

  // Subtle top/edge rim highlight for tactile obsidian framing
  if (cornerRadius > 0) {
    g.save();
    traceRoundedRect(
      g,
      padPx + 0.5,
      padPx + 0.5,
      Math.max(1, sourceWidth - 1),
      Math.max(1, sourceHeight - 1),
      Math.max(0, cornerRadius - 0.5),
    );
    g.strokeStyle = 'rgba(255, 255, 255, 0.22)';
    g.lineWidth = Math.max(1, Math.round(scale * 0.75));
    g.stroke();
    g.restore();
  }

  return canvas;
}

/**
 * Extracts raw RGBA byte buffer from a composited canvas for zero-base64 IPC export (`D7`).
 */
export function extractCanvasRgba(canvas: HTMLCanvasElement): {
  width: number;
  height: number;
  rgba: Uint8ClampedArray;
} {
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('Canvas 2D context unavailable');
  }
  const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
  return {
    width: canvas.width,
    height: canvas.height,
    rgba: img.data,
  };
}
