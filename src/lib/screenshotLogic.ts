import type { AnnotationTool } from './annotationModel';
import type { DecodedScreenshotPixels, ScreenshotExportAction } from './toolsIpc';

/**
 * Pure viewport, shortcut, PBSH pixel validation/mock fixture, and Gallery formatting logic
 * for PrismBar Screenshot Editor & Gallery (`D6`, `D7`, Blueprint §3.6 & §3.7).
 */

export type ScreenshotEditorTab = 'editor' | 'gallery';

export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 4.0;

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Number(zoom.toFixed(4))));
}

/**
 * Computes fit-to-viewport zoom so the full screenshot is comfortably framed without upscaling past 100%.
 */
export function computeFitZoom(
  contentWidth: number,
  contentHeight: number,
  viewportWidth: number,
  viewportHeight: number,
  paddingPx = 48,
): number {
  const availW = Math.max(64, viewportWidth - paddingPx * 2);
  const availH = Math.max(64, viewportHeight - paddingPx * 2);
  const cw = Math.max(1, contentWidth);
  const ch = Math.max(1, contentHeight);
  const fit = Math.min(availW / cw, availH / ch, 1);
  return clampZoom(fit);
}

/**
 * Smooth multiplicative zoom step for `Ctrl+Wheel`.
 */
export function stepZoomFromWheel(currentZoom: number, deltaY: number): number {
  if (deltaY === 0) return clampZoom(currentZoom);
  const factor = deltaY < 0 ? 1.12 : 1 / 1.12;
  return clampZoom(currentZoom * factor);
}

export function stepZoomByButton(currentZoom: number, direction: 1 | -1): number {
  const factor = direction > 0 ? 1.25 : 1 / 1.25;
  return clampZoom(currentZoom * factor);
}

export function formatZoomPercent(zoom: number): string {
  return `${Math.round(clampZoom(zoom) * 100)}%`;
}

export interface PanClampParams {
  panX: number;
  panY: number;
  contentWidth: number;
  contentHeight: number;
  zoom: number;
  viewportWidth: number;
  viewportHeight: number;
  minVisiblePx?: number;
}

/**
 * Clamps canvas viewport pan offset so the screenshot can never be dragged completely out of view.
 */
export function clampPanOffset(params: PanClampParams): { panX: number; panY: number } {
  const {
    panX,
    panY,
    contentWidth,
    contentHeight,
    zoom,
    viewportWidth,
    viewportHeight,
    minVisiblePx = 80,
  } = params;
  const scaledW = Math.max(1, contentWidth * clampZoom(zoom));
  const scaledH = Math.max(1, contentHeight * clampZoom(zoom));
  const marginX = Math.min(minVisiblePx, scaledW * 0.5);
  const marginY = Math.min(minVisiblePx, scaledH * 0.5);

  const maxPanX = Math.max(0, (viewportWidth + scaledW) / 2 - marginX);
  const maxPanY = Math.max(0, (viewportHeight + scaledH) / 2 - marginY);

  return {
    panX: Math.max(-maxPanX, Math.min(maxPanX, Number.isFinite(panX) ? panX : 0)),
    panY: Math.max(-maxPanY, Math.min(maxPanY, Number.isFinite(panY) ? panY : 0)),
  };
}

// ======================= KEYBOARD SHORTCUT RESOLVER =======================

export interface ShortcutInput {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey?: boolean;
  shiftKey: boolean;
  altKey: boolean;
  activeTab: ScreenshotEditorTab;
  isTextEditing: boolean;
  hasSelection: boolean;
  hasOpenPopover: boolean;
  hasConfirmModal: boolean;
  hasSession: boolean;
}

export type EditorShortcutAction =
  | { type: 'tool'; tool: AnnotationTool }
  | { type: 'undo' }
  | { type: 'redo' }
  | { type: 'export'; action: ScreenshotExportAction }
  | { type: 'ocr' }
  | { type: 'toggle_beautify' }
  | { type: 'delete_selected' }
  | { type: 'commit_text' }
  | { type: 'close_popover' }
  | { type: 'close_modal' }
  | { type: 'deselect' }
  | { type: 'close_editor' }
  | { type: 'zoom_in' }
  | { type: 'zoom_out' }
  | { type: 'zoom_fit' };

const DIGIT_TOOL_MAP: Readonly<Record<string, AnnotationTool>> = {
  Digit1: 'select',
  Digit2: 'pencil',
  Digit3: 'arrow',
  Digit4: 'rect',
  Digit5: 'ellipse',
  Digit6: 'text',
  Digit7: 'highlighter',
  Digit8: 'line',
  Digit9: 'blur',
  Digit0: 'counter',
  '1': 'select',
  '2': 'pencil',
  '3': 'arrow',
  '4': 'rect',
  '5': 'ellipse',
  '6': 'text',
  '7': 'highlighter',
  '8': 'line',
  '9': 'blur',
  '0': 'counter',
};

function matchesLetter(key: string, code: string | undefined, letter: string): boolean {
  const upper = letter.toUpperCase();
  if (code && code === `Key${upper}`) return true;
  return key.toUpperCase() === upper;
}

/**
 * Pure keyboard shortcut resolver supporting both Latin & Cyrillic Windows keyboard layouts via `e.code`.
 */
export function resolveEditorShortcut(input: ShortcutInput): EditorShortcutAction | null {
  const mod = Boolean(input.ctrlKey || input.metaKey);
  const { key, code, shiftKey, altKey } = input;

  if (input.hasConfirmModal) {
    if (key === 'Escape') return { type: 'close_modal' };
    return null;
  }

  if (input.isTextEditing) {
    if (key === 'Escape' || (mod && key === 'Enter')) {
      return { type: 'commit_text' };
    }
    return null;
  }

  if (input.activeTab === 'gallery') {
    if (key === 'Escape') {
      return { type: 'close_editor' };
    }
    return null;
  }

  // Escape chain: close popover -> deselect shape -> close editor window
  if (key === 'Escape') {
    if (input.hasOpenPopover) return { type: 'close_popover' };
    if (input.hasSelection) return { type: 'deselect' };
    return { type: 'close_editor' };
  }

  if (!input.hasSession) {
    return null;
  }

  if ((key === 'Delete' || key === 'Backspace') && input.hasSelection && !mod && !altKey) {
    return { type: 'delete_selected' };
  }

  if (mod && !altKey) {
    if (matchesLetter(key, code, 'z')) {
      return shiftKey ? { type: 'redo' } : { type: 'undo' };
    }
    if (matchesLetter(key, code, 'y') && !shiftKey) {
      return { type: 'redo' };
    }
    if (matchesLetter(key, code, 'c') && !shiftKey) {
      return { type: 'export', action: 'copy' };
    }
    if (matchesLetter(key, code, 's')) {
      return { type: 'export', action: shiftKey ? 'save_as' : 'save' };
    }
    if (matchesLetter(key, code, 't') && !shiftKey) {
      return { type: 'ocr' };
    }
    if (matchesLetter(key, code, 'l') && !shiftKey) {
      return { type: 'export', action: 'upload' };
    }
    if (key === '0' || code === 'Digit0') {
      return { type: 'zoom_fit' };
    }
    if (key === '=' || key === '+' || code === 'Equal' || code === 'NumpadAdd') {
      return { type: 'zoom_in' };
    }
    if (key === '-' || code === 'Minus' || code === 'NumpadSubtract') {
      return { type: 'zoom_out' };
    }
    return null;
  }

  if (!mod && !altKey && !shiftKey) {
    if (key === 'Enter') {
      return { type: 'export', action: 'copy_close' };
    }
    if (matchesLetter(key, code, 'b')) {
      return { type: 'toggle_beautify' };
    }
    const tool = (code ? DIGIT_TOOL_MAP[code] : undefined) ?? DIGIT_TOOL_MAP[key];
    if (tool) {
      return { type: 'tool', tool };
    }
  }

  return null;
}

// ======================= PBSH PACKET VALIDATION & MOCK FIXTURE =======================

export const PBSH_MAGIC = [0x50, 0x42, 0x53, 0x48] as const; // 'P','B','S','H'

export type PbshHeaderValidation =
  | { ok: true; width: number; height: number; stride: number; byteLength: number }
  | { ok: false; error: string };

/**
 * Validates a 16-byte `PBSH` header + RGBA payload buffer (`D7`).
 */
export function validatePbshHeader(raw: ArrayBuffer | Uint8Array): PbshHeaderValidation {
  const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  if (bytes.byteLength < 16) {
    return { ok: false, error: 'Пакет PBSH повреждён: слишком короткий заголовок' };
  }
  for (let i = 0; i < 4; i++) {
    if (bytes[i] !== PBSH_MAGIC[i]) {
      return { ok: false, error: 'Неверная сигнатура пакета PBSH' };
    }
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(4, true);
  const height = view.getUint32(8, true);
  const stride = view.getUint32(12, true);
  if (width === 0 || height === 0) {
    return { ok: false, error: 'Некорректные размеры кадра PBSH' };
  }
  if (stride < width * 4) {
    return { ok: false, error: 'Некорректный шаг строки PBSH' };
  }
  const needed = 16 + stride * height;
  if (bytes.byteLength < needed) {
    return { ok: false, error: 'Недостаточно данных пикселей PBSH' };
  }
  return { ok: true, width, height, stride, byteLength: bytes.byteLength };
}

/**
 * Encodes an RGBA frame into a 16-byte `PBSH` binary IPC packet (little-endian).
 */
export function encodePbshPacket(
  width: number,
  height: number,
  rgba: Uint8Array | Uint8ClampedArray,
  stride = width * 4,
): Uint8Array {
  const payloadLen = stride * height;
  if (rgba.byteLength < payloadLen) {
    throw new Error('RGBA buffer is smaller than stride * height');
  }
  const out = new Uint8Array(16 + payloadLen);
  out[0] = PBSH_MAGIC[0];
  out[1] = PBSH_MAGIC[1];
  out[2] = PBSH_MAGIC[2];
  out[3] = PBSH_MAGIC[3];
  const view = new DataView(out.buffer);
  view.setUint32(4, width, true);
  view.setUint32(8, height, true);
  view.setUint32(12, stride, true);
  out.set(rgba.subarray(0, payloadLen), 16);
  return out;
}

/**
 * Generates a clean synthetic dark Obsidian desktop scene fixture (pure RGBA bytes)
 * so browser/Playwright mock mode renders a realistic, inspectable screenshot without Tauri.
 */
export function createSyntheticDarkCanvasFixture(
  width = 960,
  height = 580,
): DecodedScreenshotPixels {
  const w = Math.max(64, Math.round(width));
  const h = Math.max(64, Math.round(height));
  const rgba = new Uint8ClampedArray(w * h * 4);

  const fillRect = (
    rx: number,
    ry: number,
    rw: number,
    rh: number,
    r: number,
    g: number,
    b: number,
  ) => {
    const x0 = Math.max(0, Math.floor(rx));
    const y0 = Math.max(0, Math.floor(ry));
    const x1 = Math.min(w, Math.ceil(rx + rw));
    const y1 = Math.min(h, Math.ceil(ry + rh));
    for (let y = y0; y < y1; y++) {
      let idx = (y * w + x0) * 4;
      for (let x = x0; x < x1; x++) {
        rgba[idx] = r;
        rgba[idx + 1] = g;
        rgba[idx + 2] = b;
        rgba[idx + 3] = 255;
        idx += 4;
      }
    }
  };

  // Base obsidian surface
  fillRect(0, 0, w, h, 16, 16, 21);

  // Subtle architectural dot grid
  for (let y = 24; y < h; y += 24) {
    for (let x = 24; x < w; x += 24) {
      const idx = (y * w + x) * 4;
      rgba[idx] = 44;
      rgba[idx + 1] = 44;
      rgba[idx + 2] = 56;
    }
  }

  // Simulated top header bar
  const topH = Math.min(44, Math.round(h * 0.1));
  fillRect(0, 0, w, topH, 22, 22, 29);
  fillRect(0, topH - 1, w, 1, 46, 46, 58);

  // Header accent badge & window dots
  fillRect(18, Math.round(topH / 2) - 5, 10, 10, 217, 88, 38);
  fillRect(38, Math.round(topH / 2) - 3, 96, 6, 152, 152, 168);
  fillRect(w - 64, Math.round(topH / 2) - 4, 18, 8, 52, 52, 66);
  fillRect(w - 36, Math.round(topH / 2) - 4, 18, 8, 72, 40, 44);

  // Simulated left sidebar rail
  const railW = Math.min(188, Math.round(w * 0.22));
  fillRect(0, topH, railW, h - topH, 19, 19, 25);
  fillRect(railW - 1, topH, 1, h - topH, 42, 42, 54);
  for (let i = 0; i < 6; i++) {
    const iy = topH + 20 + i * 32;
    if (iy + 18 >= h) break;
    const isActive = i === 1;
    fillRect(
      14,
      iy,
      railW - 28,
      20,
      isActive ? 42 : 27,
      isActive ? 28 : 27,
      isActive ? 24 : 35,
    );
    fillRect(
      24,
      iy + 7,
      Math.max(36, railW - 72 - (i % 3) * 16),
      6,
      isActive ? 236 : 118,
      isActive ? 140 : 118,
      isActive ? 104 : 134,
    );
  }

  // Simulated content metric cards
  const contentX = railW + 24;
  const contentW = Math.max(80, w - contentX - 24);
  const cardGap = 14;
  const cardW = Math.floor((contentW - cardGap * 2) / 3);
  const cardY = topH + 22;
  const cardH = Math.min(92, Math.round((h - topH) * 0.22));
  const accentColors: [number, number, number][] = [
    [217, 88, 38],
    [56, 189, 248],
    [46, 160, 107],
  ];
  for (let c = 0; c < 3; c++) {
    const cx = contentX + c * (cardW + cardGap);
    fillRect(cx, cardY, cardW, cardH, 26, 26, 34);
    fillRect(cx, cardY, cardW, 1, 56, 56, 70);
    fillRect(cx + 14, cardY + 14, Math.min(62, cardW - 28), 6, 128, 128, 144);
    const [ar, ag, ab] = accentColors[c];
    fillRect(cx + 14, cardY + 34, Math.min(88, cardW - 28), 14, ar, ag, ab);
    fillRect(cx + 14, cardY + cardH - 18, Math.max(20, cardW - 28), 5, 42, 42, 54);
    fillRect(cx + 14, cardY + cardH - 18, Math.round((cardW - 28) * (0.45 + c * 0.18)), 5, ar, ag, ab);
  }

  // Simulated code / log panel below cards
  const panelY = cardY + cardH + 20;
  const panelH = Math.max(40, h - panelY - 22);
  fillRect(contentX, panelY, contentW, panelH, 23, 23, 30);
  fillRect(contentX, panelY, contentW, 1, 52, 52, 66);

  const lineLens = [0.62, 0.44, 0.78, 0.35, 0.68, 0.52, 0.81, 0.4, 0.58];
  for (let i = 0; i < lineLens.length; i++) {
    const ly = panelY + 20 + i * 24;
    if (ly + 10 >= panelY + panelH - 10) break;
    // Line number stub
    fillRect(contentX + 16, ly, 16, 6, 76, 76, 92);
    // Tokenized pseudo-code bars
    const barW = Math.max(40, Math.round((contentW - 76) * lineLens[i]));
    const prefixW = Math.min(48, Math.round(barW * 0.25));
    fillRect(contentX + 46, ly, prefixW, 6, i % 3 === 0 ? 217 : 104, i % 3 === 0 ? 112 : 168, i % 3 === 0 ? 74 : 232);
    fillRect(contentX + 46 + prefixW + 10, ly, Math.max(18, barW - prefixW - 10), 6, 178, 180, 196);
  }

  return { width: w, height: h, stride: w * 4, rgba };
}

/**
 * Converts decoded raw PBSH RGBA pixels into an offscreen HTMLCanvasElement (zero base64).
 */
export function pixelsToOffscreenCanvas(pixels: DecodedScreenshotPixels): HTMLCanvasElement {
  const { width, height, stride, rgba } = pixels;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('Canvas 2D context unavailable');
  }

  const rowBytes = width * 4;
  const expectedLen = rowBytes * height;
  let packed: Uint8ClampedArray<ArrayBuffer>;
  if (
    stride === rowBytes &&
    rgba.buffer instanceof ArrayBuffer &&
    rgba.byteLength >= expectedLen
  ) {
    // Zero-copy view directly over the PBSH payload buffer (avoids a 24-54MB copy on 4K shots)
    packed = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, expectedLen);
  } else if (stride === rowBytes) {
    packed = new Uint8ClampedArray(expectedLen);
    packed.set(rgba.subarray(0, expectedLen));
  } else {
    packed = new Uint8ClampedArray(expectedLen);
    for (let y = 0; y < height; y++) {
      const srcOffset = y * stride;
      packed.set(rgba.subarray(srcOffset, srcOffset + rowBytes), y * rowBytes);
    }
  }

  const imageData = new ImageData(packed, width, height);
  ctx.putImageData(imageData, 0, 0);
  return canvas;
}

/**
 * Extracts `sessionId` from either string or object payloads of `screenshot-open` events.
 */
export function extractSessionIdFromEvent(payload: unknown): string | null {
  if (typeof payload === 'string') {
    const trimmed = payload.trim();
    return trimmed.length > 0 ? trimmed : null;
  }
  if (payload && typeof payload === 'object') {
    const record = payload as Record<string, unknown>;
    const raw = record.sessionId ?? record.session_id;
    if (typeof raw === 'string' && raw.trim().length > 0) {
      return raw.trim();
    }
  }
  return null;
}

// ======================= HISTORY FORMATTING =======================

const RU_SHORT_MONTHS = [
  'янв.',
  'фев.',
  'мар.',
  'апр.',
  'мая',
  'июн.',
  'июл.',
  'авг.',
  'сен.',
  'окт.',
  'ноя.',
  'дек.',
] as const;

export function formatHistoryBytesRu(bytes: number): string {
  const safe = Math.max(0, Number.isFinite(bytes) ? bytes : 0);
  if (safe < 1024) return `${Math.round(safe)} Б`;
  if (safe < 1024 * 1024) return `${Math.max(1, Math.round(safe / 1024))} КБ`;
  return `${(safe / (1024 * 1024)).toFixed(1).replace('.', ',')} МБ`;
}

export function formatHistoryDimensions(width: number, height: number): string {
  if (!width || !height) return '—';
  return `${Math.round(width)} × ${Math.round(height)}`;
}

export function formatHistoryDateRu(createdMs: number, nowMs = Date.now()): string {
  if (!Number.isFinite(createdMs) || createdMs <= 0) return '—';
  const d = new Date(createdMs);
  const now = new Date(nowMs);
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const timeStr = `${hh}:${mm}`;

  const startOfDay = (dt: Date) => new Date(dt.getFullYear(), dt.getMonth(), dt.getDate()).getTime();
  const dayDiff = Math.round((startOfDay(now) - startOfDay(d)) / 86_400_000);

  if (dayDiff === 0) return `Сегодня, ${timeStr}`;
  if (dayDiff === 1) return `Вчера, ${timeStr}`;
  if (d.getFullYear() === now.getFullYear()) {
    return `${d.getDate()} ${RU_SHORT_MONTHS[d.getMonth()]}, ${timeStr}`;
  }
  const dd = String(d.getDate()).padStart(2, '0');
  const mo = String(d.getMonth() + 1).padStart(2, '0');
  return `${dd}.${mo}.${d.getFullYear()}, ${timeStr}`;
}

export function formatHistoryCountRu(count: number): string {
  const n = Math.abs(Math.trunc(count));
  const mod100 = n % 100;
  const mod10 = n % 10;
  if (mod100 >= 11 && mod100 <= 14) return `${n} снимков`;
  if (mod10 === 1) return `${n} снимок`;
  if (mod10 >= 2 && mod10 <= 4) return `${n} снимка`;
  return `${n} снимков`;
}

export function extractBaseFileName(fullPath?: string | null): string {
  if (!fullPath) return '';
  const parts = fullPath.split(/[\\/]/);
  return parts[parts.length - 1] || fullPath;
}
