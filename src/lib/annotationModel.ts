/**
 * Pure vector annotation model, hit-testing, 8-handle geometry, Shift constraints,
 * immutable Undo/Redo history, and Canvas2D rendering (+ localized offscreen blur)
 * for PrismBar Screenshot Editor (`D6`, `D7`, Blueprint §3.7).
 *
 * All coordinates are stored in source screenshot pixel space `(0..width, 0..height)`.
 */

export type AnnotationTool =
  | 'select'
  | 'pencil'
  | 'arrow'
  | 'rect'
  | 'ellipse'
  | 'text'
  | 'highlighter'
  | 'line'
  | 'blur'
  | 'blurpen'
  | 'counter';

export type Point = [number, number];

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type ResizeHandleKind =
  | 'nw'
  | 'n'
  | 'ne'
  | 'e'
  | 'se'
  | 's'
  | 'sw'
  | 'w'
  | 'start'
  | 'end';

export interface ResizeHandle {
  index: number;
  kind: ResizeHandleKind;
  x: number;
  y: number;
  cursor: string;
}

export type AnnotationShape =
  | {
      id: string;
      kind: 'rect';
      x: number;
      y: number;
      w: number;
      h: number;
      color: string;
      strokeWidth: number;
      fill: boolean;
    }
  | {
      id: string;
      kind: 'ellipse';
      x: number;
      y: number;
      w: number;
      h: number;
      color: string;
      strokeWidth: number;
      fill: boolean;
    }
  | {
      id: string;
      kind: 'arrow';
      x1: number;
      y1: number;
      x2: number;
      y2: number;
      color: string;
      strokeWidth: number;
    }
  | {
      id: string;
      kind: 'line';
      x1: number;
      y1: number;
      x2: number;
      y2: number;
      color: string;
      strokeWidth: number;
    }
  | {
      id: string;
      kind: 'pencil';
      points: Point[];
      color: string;
      strokeWidth: number;
    }
  | {
      id: string;
      kind: 'highlighter';
      points: Point[];
      color: string;
      strokeWidth: number;
    }
  | {
      id: string;
      kind: 'text';
      x: number;
      y: number;
      text: string;
      color: string;
      fontSize: number;
    }
  | {
      id: string;
      kind: 'blur';
      x: number;
      y: number;
      w: number;
      h: number;
    }
  | {
      id: string;
      kind: 'blurpen';
      points: Point[];
      strokeWidth: number;
    }
  | {
      id: string;
      kind: 'counter';
      x: number;
      y: number;
      value: number;
      color: string;
      size: number;
    };

export interface ShapeStylePatch {
  color?: string;
  strokeWidth?: number;
  fill?: boolean;
  fontSize?: number;
}

export interface AnnotationHistory {
  past: AnnotationShape[][];
  present: AnnotationShape[];
  future: AnnotationShape[][];
}

export interface ToolDescriptor {
  id: AnnotationTool;
  label: string;
  shortcut?: string;
}

export const ANNOTATION_TOOLS: readonly ToolDescriptor[] = [
  { id: 'select', label: 'Выделение', shortcut: '1' },
  { id: 'pencil', label: 'Карандаш', shortcut: '2' },
  { id: 'arrow', label: 'Стрелка', shortcut: '3' },
  { id: 'rect', label: 'Прямоугольник', shortcut: '4' },
  { id: 'ellipse', label: 'Овал', shortcut: '5' },
  { id: 'text', label: 'Текст', shortcut: '6' },
  { id: 'highlighter', label: 'Маркер', shortcut: '7' },
  { id: 'line', label: 'Линия', shortcut: '8' },
  { id: 'blur', label: 'Размытие', shortcut: '9' },
  { id: 'blurpen', label: 'Кисть размытия' },
  { id: 'counter', label: 'Счётчик', shortcut: '0' },
] as const;

export const DEFAULT_ACCENT_HEX = '#d95826';

export const STATIC_ANNOTATION_COLORS = [
  '#FF3B30',
  '#FF9500',
  '#FFD60A',
  '#34C759',
  '#38BDF8',
  '#101014',
  '#FFFFFF',
] as const;

/**
 * Builds the 8 toolbar color swatches with swatch 0 bound dynamically to `--accent`.
 */
export function buildAnnotationSwatches(accentHex?: string | null): string[] {
  const accent = normalizeHexColor(accentHex) ?? DEFAULT_ACCENT_HEX;
  return [accent, ...STATIC_ANNOTATION_COLORS];
}

export const STROKE_WIDTH_STEPS = [2.5, 4.5, 8] as const;
export type StrokeWidthStep = 0 | 1 | 2;

export const ANNOTATION_FONT =
  "'Manrope', 'Segoe UI Variable Text', system-ui, -apple-system, sans-serif";

const MAX_HISTORY_DEPTH = 100;
let shapeIdSeq = 0;

export function nextShapeId(prefix = 'sh'): string {
  shapeIdSeq += 1;
  return `${prefix}-${shapeIdSeq}`;
}

export function normalizeHexColor(raw?: string | null): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  const hexMatch = /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.exec(trimmed);
  if (hexMatch) {
    const body = hexMatch[1];
    if (body.length === 3) {
      return `#${body[0]}${body[0]}${body[1]}${body[1]}${body[2]}${body[2]}`.toLowerCase();
    }
    return `#${body}`.toLowerCase();
  }
  const rgbMatch = /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})/.exec(trimmed);
  if (rgbMatch) {
    const toHex = (v: string) =>
      Math.max(0, Math.min(255, Number(v)))
        .toString(16)
        .padStart(2, '0');
    return `#${toHex(rgbMatch[1])}${toHex(rgbMatch[2])}${toHex(rgbMatch[3])}`;
  }
  return null;
}

/**
 * Returns dark ink (`#101014`) on bright counter badges and `#ffffff` on dark badges.
 */
export function readableCounterInk(color: string): '#101014' | '#ffffff' {
  const hex = normalizeHexColor(color);
  if (!hex) return '#ffffff';
  const n = parseInt(hex.slice(1), 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  const lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return lum > 0.62 ? '#101014' : '#ffffff';
}

export function normalizeRect(x: number, y: number, w: number, h: number): Box {
  return {
    x: w < 0 ? x + w : x,
    y: h < 0 ? y + h : y,
    w: Math.abs(w),
    h: Math.abs(h),
  };
}

export function blurRadiusForBox(w: number, h: number): number {
  return Math.max(6, Math.min(w, h) / 8);
}

export function blurCornerForBox(w: number, h: number): number {
  return Math.min(26, Math.max(5, Math.min(w, h) / 7));
}

export function pointsBoundingBox(pts: readonly Point[], pad: number): Box {
  if (pts.length === 0) {
    return { x: 0, y: 0, w: 0, h: 0 };
  }
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const [x, y] of pts) {
    if (x < x0) x0 = x;
    if (y < y0) y0 = y;
    if (x > x1) x1 = x;
    if (y > y1) y1 = y;
  }
  return {
    x: x0 - pad,
    y: y0 - pad,
    w: x1 - x0 + pad * 2,
    h: y1 - y0 + pad * 2,
  };
}

export function cloneShape(shape: AnnotationShape): AnnotationShape {
  if (shape.kind === 'pencil' || shape.kind === 'highlighter' || shape.kind === 'blurpen') {
    return {
      ...shape,
      points: shape.points.map(([x, y]) => [x, y] as Point),
    };
  }
  return { ...shape };
}

export function cloneShapes(shapes: readonly AnnotationShape[]): AnnotationShape[] {
  return shapes.map(cloneShape);
}

/**
 * Computes the next sequential counter value (`1, 2, 3...`) from existing shapes.
 */
export function getNextCounterValue(shapes: readonly AnnotationShape[]): number {
  let maxVal = 0;
  for (const s of shapes) {
    if (s.kind === 'counter' && s.value > maxVal) {
      maxVal = s.value;
    }
  }
  return maxVal + 1;
}

/**
 * Creates an initial draft shape at pointer down. Returns `null` for `select` and `text`.
 */
export function createDraftShape(params: {
  tool: AnnotationTool;
  x: number;
  y: number;
  color: string;
  strokeWidth: number;
  fill: boolean;
  counterValue?: number;
  counterSize?: number;
  id?: string;
}): AnnotationShape | null {
  const { tool, x, y, color, strokeWidth, fill } = params;
  const id = params.id ?? nextShapeId();
  switch (tool) {
    case 'select':
    case 'text':
      return null;
    case 'rect':
      return { id, kind: 'rect', x, y, w: 0, h: 0, color, strokeWidth, fill };
    case 'ellipse':
      return { id, kind: 'ellipse', x, y, w: 0, h: 0, color, strokeWidth, fill };
    case 'arrow':
      return { id, kind: 'arrow', x1: x, y1: y, x2: x, y2: y, color, strokeWidth };
    case 'line':
      return { id, kind: 'line', x1: x, y1: y, x2: x, y2: y, color, strokeWidth };
    case 'pencil':
      return { id, kind: 'pencil', points: [[x, y]], color, strokeWidth };
    case 'highlighter':
      return { id, kind: 'highlighter', points: [[x, y]], color, strokeWidth };
    case 'blur':
      return { id, kind: 'blur', x, y, w: 0, h: 0 };
    case 'blurpen':
      return { id, kind: 'blurpen', points: [[x, y]], strokeWidth: Math.max(12, strokeWidth * 4) };
    case 'counter':
      return {
        id,
        kind: 'counter',
        x,
        y,
        value: params.counterValue ?? 1,
        color,
        size: params.counterSize ?? 14,
      };
  }
}

export function createTextShape(params: {
  x: number;
  y: number;
  text: string;
  color: string;
  fontSize?: number;
  id?: string;
}): AnnotationShape {
  return {
    id: params.id ?? nextShapeId('txt'),
    kind: 'text',
    x: params.x,
    y: params.y,
    text: params.text,
    color: params.color,
    fontSize: params.fontSize ?? 20,
  };
}

/**
 * Snaps vector `(dx, dy)` to the nearest 15-degree (`PI / 12`) angle increment.
 */
export function snapAngle15Deg(dx: number, dy: number): [number, number] {
  const len = Math.hypot(dx, dy);
  if (len === 0) return [0, 0];
  const step = Math.PI / 12;
  const snapped = Math.round(Math.atan2(dy, dx) / step) * step;
  return [Math.cos(snapped) * len, Math.sin(snapped) * len];
}

/**
 * Immutably updates an in-progress draft shape as the pointer moves.
 * Supports `Shift` constraints: square/circle for box shapes and 15° snap for arrow/line.
 */
export function updateDraftShape(
  shape: AnnotationShape,
  x: number,
  y: number,
  shift = false,
): AnnotationShape {
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
    case 'blur': {
      let w = x - shape.x;
      let h = y - shape.y;
      if (shift) {
        const m = Math.max(Math.abs(w), Math.abs(h));
        w = Math.sign(w || 1) * m;
        h = Math.sign(h || 1) * m;
      }
      return { ...shape, w, h };
    }
    case 'arrow':
    case 'line': {
      let dx = x - shape.x1;
      let dy = y - shape.y1;
      if (shift) {
        [dx, dy] = snapAngle15Deg(dx, dy);
      }
      return {
        ...shape,
        x2: Math.round(shape.x1 + dx),
        y2: Math.round(shape.y1 + dy),
      };
    }
    case 'pencil':
    case 'highlighter':
    case 'blurpen': {
      const last = shape.points[shape.points.length - 1];
      if (!last || Math.hypot(x - last[0], y - last[1]) > 1.5) {
        return {
          ...shape,
          points: [...shape.points, [x, y]],
        };
      }
      return shape;
    }
    default:
      return shape;
  }
}

/**
 * Determines whether a finished draft shape is large/meaningful enough to commit.
 */
export function isShapeMeaningful(shape: AnnotationShape): boolean {
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
    case 'blur':
      return Math.abs(shape.w) > 3 && Math.abs(shape.h) > 3;
    case 'arrow':
    case 'line':
      return Math.hypot(shape.x2 - shape.x1, shape.y2 - shape.y1) > 5;
    case 'pencil':
    case 'highlighter':
      return shape.points.length > 1;
    case 'blurpen':
      return shape.points.length >= 1;
    case 'text':
      return shape.text.trim().length > 0;
    case 'counter':
      return true;
  }
}

export type TextWidthMeasurer = (line: string, fontSize: number) => number;

function defaultMeasureTextLine(line: string, fontSize: number): number {
  return Math.max(fontSize * 0.6, line.length * fontSize * 0.58);
}

/**
 * Computes axis-aligned bounding box for selection frame & hit-testing.
 */
export function getShapeBounds(
  shape: AnnotationShape,
  measureLine?: TextWidthMeasurer | CanvasRenderingContext2D | null,
): Box {
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
    case 'blur': {
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      const pad = shape.kind === 'blur' ? 0 : shape.strokeWidth / 2;
      return { x: r.x - pad, y: r.y - pad, w: r.w + pad * 2, h: r.h + pad * 2 };
    }
    case 'arrow':
    case 'line':
      return pointsBoundingBox(
        [
          [shape.x1, shape.y1],
          [shape.x2, shape.y2],
        ],
        shape.strokeWidth * 2,
      );
    case 'pencil':
    case 'blurpen':
      return pointsBoundingBox(shape.points, shape.strokeWidth);
    case 'highlighter':
      return pointsBoundingBox(shape.points, shape.strokeWidth * 2);
    case 'counter':
      return {
        x: shape.x - shape.size,
        y: shape.y - shape.size,
        w: shape.size * 2,
        h: shape.size * 2,
      };
    case 'text': {
      const lines = shape.text.split('\n');
      let maxW = 0;
      if (measureLine && typeof measureLine === 'function') {
        for (const ln of lines) maxW = Math.max(maxW, measureLine(ln, shape.fontSize));
      } else if (measureLine && typeof (measureLine as CanvasRenderingContext2D).measureText === 'function') {
        const ctx = measureLine as CanvasRenderingContext2D;
        ctx.save();
        ctx.font = `600 ${shape.fontSize}px ${ANNOTATION_FONT}`;
        for (const ln of lines) maxW = Math.max(maxW, ctx.measureText(ln).width);
        ctx.restore();
      } else {
        for (const ln of lines) maxW = Math.max(maxW, defaultMeasureTextLine(ln, shape.fontSize));
      }
      return {
        x: shape.x - 2,
        y: shape.y - 2,
        w: Math.max(12, maxW) + 4,
        h: Math.max(1, lines.length) * shape.fontSize * 1.25 + 4,
      };
    }
  }
}

export function distanceToSegment(
  px: number,
  py: number,
  ax: number,
  ay: number,
  bx: number,
  by: number,
): number {
  const dx = bx - ax;
  const dy = by - ay;
  const len2 = dx * dx + dy * dy;
  const t = len2 > 0 ? Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / len2)) : 0;
  return Math.hypot(px - (ax + dx * t), py - (ay + dy * t));
}

/**
 * Accurate hit-test: tests contour proximity for outlined shapes and full interior for filled/blur/text/counter.
 */
export function hitTestShape(
  shape: AnnotationShape,
  x: number,
  y: number,
  measureLine?: TextWidthMeasurer | CanvasRenderingContext2D | null,
): boolean {
  const b = getShapeBounds(shape, measureLine);
  const inBox = x >= b.x && y >= b.y && x <= b.x + b.w && y <= b.y + b.h;

  switch (shape.kind) {
    case 'blur':
    case 'text':
      return inBox;
    case 'rect': {
      if (!inBox) return false;
      if (shape.fill) return true;
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      const tol = shape.strokeWidth + 5;
      const strictlyInside =
        x > r.x + tol && y > r.y + tol && x < r.x + r.w - tol && y < r.y + r.h - tol;
      return !strictlyInside;
    }
    case 'ellipse': {
      if (!inBox) return false;
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      const rx = r.w / 2;
      const ry = r.h / 2;
      if (rx < 0.5 || ry < 0.5) return inBox;
      const cx = r.x + rx;
      const cy = r.y + ry;
      const d = Math.hypot((x - cx) / rx, (y - cy) / ry);
      if (shape.fill) return d <= 1.04;
      const tol = (shape.strokeWidth + 6) / Math.max(r.w, r.h, 1);
      return Math.abs(d - 1) <= tol * 2;
    }
    case 'arrow':
    case 'line':
      return distanceToSegment(x, y, shape.x1, shape.y1, shape.x2, shape.y2) <= shape.strokeWidth * 2 + 5;
    case 'pencil':
    case 'blurpen':
    case 'highlighter': {
      const tol = (shape.kind === 'highlighter' ? shape.strokeWidth * 2 : shape.strokeWidth) + 5;
      if (shape.points.length === 1) {
        return Math.hypot(x - shape.points[0][0], y - shape.points[0][1]) <= tol;
      }
      for (let i = 1; i < shape.points.length; i++) {
        const a = shape.points[i - 1];
        const c = shape.points[i];
        if (distanceToSegment(x, y, a[0], a[1], c[0], c[1]) <= tol) {
          return true;
        }
      }
      return false;
    }
    case 'counter':
      return Math.hypot(x - shape.x, y - shape.y) <= shape.size;
  }
}

/**
 * Finds the topmost shape at `(x, y)` (last painted wins).
 */
export function findTopShapeAt(
  shapes: readonly AnnotationShape[],
  x: number,
  y: number,
  measureLine?: TextWidthMeasurer | CanvasRenderingContext2D | null,
): number | null {
  for (let i = shapes.length - 1; i >= 0; i--) {
    if (hitTestShape(shapes[i], x, y, measureLine)) {
      return i;
    }
  }
  return null;
}

/**
 * Returns resize handles for a selected shape:
 * - 8 handles (`nw, n, ne, e, se, s, sw, w`) for box shapes (`rect`, `ellipse`, `blur`)
 * - 2 endpoint handles (`start, end`) for `arrow` and `line`
 * - empty list for drag-only shapes (`pencil`, `highlighter`, `blurpen`, `text`, `counter`)
 */
export function getResizeHandles(shape: AnnotationShape): ResizeHandle[] {
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
    case 'blur': {
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      const midX = r.x + r.w / 2;
      const midY = r.y + r.h / 2;
      const x2 = r.x + r.w;
      const y2 = r.y + r.h;
      return [
        { index: 0, kind: 'nw', x: r.x, y: r.y, cursor: 'nwse-resize' },
        { index: 1, kind: 'n', x: midX, y: r.y, cursor: 'ns-resize' },
        { index: 2, kind: 'ne', x: x2, y: r.y, cursor: 'nesw-resize' },
        { index: 3, kind: 'e', x: x2, y: midY, cursor: 'ew-resize' },
        { index: 4, kind: 'se', x: x2, y: y2, cursor: 'nwse-resize' },
        { index: 5, kind: 's', x: midX, y: y2, cursor: 'ns-resize' },
        { index: 6, kind: 'sw', x: r.x, y: y2, cursor: 'nesw-resize' },
        { index: 7, kind: 'w', x: r.x, y: midY, cursor: 'ew-resize' },
      ];
    }
    case 'arrow':
    case 'line':
      return [
        { index: 0, kind: 'start', x: shape.x1, y: shape.y1, cursor: 'crosshair' },
        { index: 1, kind: 'end', x: shape.x2, y: shape.y2, cursor: 'crosshair' },
      ];
    default:
      return [];
  }
}

export function hitTestResizeHandle(
  shape: AnnotationShape,
  x: number,
  y: number,
  hitRadiusPx = 9,
): ResizeHandle | null {
  const handles = getResizeHandles(shape);
  for (const h of handles) {
    if (Math.hypot(x - h.x, y - h.y) <= hitRadiusPx) {
      return h;
    }
  }
  return null;
}

/**
 * Immutably translates a shape by `(dx, dy)`.
 */
export function translateShape(shape: AnnotationShape, dx: number, dy: number): AnnotationShape {
  if (dx === 0 && dy === 0) return shape;
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
    case 'blur':
    case 'text':
    case 'counter':
      return { ...shape, x: shape.x + dx, y: shape.y + dy };
    case 'arrow':
    case 'line':
      return {
        ...shape,
        x1: shape.x1 + dx,
        y1: shape.y1 + dy,
        x2: shape.x2 + dx,
        y2: shape.y2 + dy,
      };
    case 'pencil':
    case 'highlighter':
    case 'blurpen':
      return {
        ...shape,
        points: shape.points.map(([px, py]) => [px + dx, py + dy] as Point),
      };
  }
}

/**
 * Immutably resizes a shape using one of its handles (`nw..w` or `start/end`).
 * Supports `Shift` constraint (square corners, 15° line/arrow snapping).
 */
export function resizeShape(
  shape: AnnotationShape,
  handleKind: ResizeHandleKind,
  x: number,
  y: number,
  shift = false,
): AnnotationShape {
  if (shape.kind === 'rect' || shape.kind === 'ellipse' || shape.kind === 'blur') {
    const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
    let left = r.x;
    let right = r.x + r.w;
    let top = r.y;
    let bottom = r.y + r.h;

    const isCorner =
      handleKind === 'nw' || handleKind === 'ne' || handleKind === 'se' || handleKind === 'sw';

    if (isCorner) {
      const anchorX = handleKind === 'nw' || handleKind === 'sw' ? right : left;
      const anchorY = handleKind === 'nw' || handleKind === 'ne' ? bottom : top;
      let targetX = x;
      let targetY = y;
      if (shift) {
        const dx = targetX - anchorX;
        const dy = targetY - anchorY;
        const m = Math.max(Math.abs(dx), Math.abs(dy));
        targetX = anchorX + Math.sign(dx || 1) * m;
        targetY = anchorY + Math.sign(dy || 1) * m;
      }
      left = Math.min(anchorX, targetX);
      right = Math.max(anchorX, targetX);
      top = Math.min(anchorY, targetY);
      bottom = Math.max(anchorY, targetY);
    } else if (handleKind === 'n') {
      top = Math.min(y, bottom);
      bottom = Math.max(y, bottom);
    } else if (handleKind === 's') {
      bottom = Math.max(y, top);
      top = Math.min(y, top);
    } else if (handleKind === 'w') {
      left = Math.min(x, right);
      right = Math.max(x, right);
    } else if (handleKind === 'e') {
      right = Math.max(x, left);
      left = Math.min(x, left);
    }

    return {
      ...shape,
      x: left,
      y: top,
      w: Math.max(2, right - left),
      h: Math.max(2, bottom - top),
    };
  }

  if (shape.kind === 'arrow' || shape.kind === 'line') {
    if (handleKind === 'start') {
      let dx = x - shape.x2;
      let dy = y - shape.y2;
      if (shift) [dx, dy] = snapAngle15Deg(dx, dy);
      return {
        ...shape,
        x1: Math.round(shape.x2 + dx),
        y1: Math.round(shape.y2 + dy),
      };
    }
    if (handleKind === 'end') {
      let dx = x - shape.x1;
      let dy = y - shape.y1;
      if (shift) [dx, dy] = snapAngle15Deg(dx, dy);
      return {
        ...shape,
        x2: Math.round(shape.x1 + dx),
        y2: Math.round(shape.y1 + dy),
      };
    }
  }

  return shape;
}

/**
 * Immutably applies style updates (`color`, `strokeWidth`, `fill`, `fontSize`) to a shape.
 */
export function restyleShape(shape: AnnotationShape, patch: ShapeStylePatch): AnnotationShape {
  switch (shape.kind) {
    case 'rect':
    case 'ellipse':
      return {
        ...shape,
        color: patch.color ?? shape.color,
        strokeWidth: patch.strokeWidth ?? shape.strokeWidth,
        fill: patch.fill !== undefined ? patch.fill : shape.fill,
      };
    case 'arrow':
    case 'line':
    case 'pencil':
    case 'highlighter':
      return {
        ...shape,
        color: patch.color ?? shape.color,
        strokeWidth: patch.strokeWidth ?? shape.strokeWidth,
      };
    case 'text':
      return {
        ...shape,
        color: patch.color ?? shape.color,
        fontSize: patch.fontSize ?? shape.fontSize,
      };
    case 'counter':
      return {
        ...shape,
        color: patch.color ?? shape.color,
      };
    case 'blurpen':
      return {
        ...shape,
        strokeWidth:
          patch.strokeWidth !== undefined
            ? Math.max(12, patch.strokeWidth * 4)
            : shape.strokeWidth,
      };
    case 'blur':
      return shape;
  }
}

// ======================= IMMUTABLE UNDO / REDO STACK =======================

export function createAnnotationHistory(initial: readonly AnnotationShape[] = []): AnnotationHistory {
  return {
    past: [],
    present: cloneShapes(initial),
    future: [],
  };
}

export function commitAnnotationHistory(
  history: AnnotationHistory,
  nextPresent: readonly AnnotationShape[],
): AnnotationHistory {
  const nextPast = [...history.past, cloneShapes(history.present)];
  if (nextPast.length > MAX_HISTORY_DEPTH) {
    nextPast.splice(0, nextPast.length - MAX_HISTORY_DEPTH);
  }
  return {
    past: nextPast,
    present: cloneShapes(nextPresent),
    future: [],
  };
}

export function replaceAnnotationPresent(
  history: AnnotationHistory,
  nextPresent: readonly AnnotationShape[],
): AnnotationHistory {
  return {
    ...history,
    present: cloneShapes(nextPresent),
  };
}

export function undoAnnotationHistory(history: AnnotationHistory): AnnotationHistory {
  if (history.past.length === 0) return history;
  const previous = history.past[history.past.length - 1];
  return {
    past: history.past.slice(0, -1),
    present: cloneShapes(previous),
    future: [cloneShapes(history.present), ...history.future],
  };
}

export function redoAnnotationHistory(history: AnnotationHistory): AnnotationHistory {
  if (history.future.length === 0) return history;
  const next = history.future[0];
  return {
    past: [...history.past, cloneShapes(history.present)],
    present: cloneShapes(next),
    future: history.future.slice(1),
  };
}

export function canUndoHistory(history: AnnotationHistory): boolean {
  return history.past.length > 0;
}

export function canRedoHistory(history: AnnotationHistory): boolean {
  return history.future.length > 0;
}

// ======================= CANVAS2D VECTOR & BLUR RENDERER =======================

function drawRoundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const cr = Math.max(0, Math.min(r, w / 2, h / 2));
  if (typeof ctx.roundRect === 'function') {
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, cr);
    return;
  }
  ctx.beginPath();
  ctx.moveTo(x + cr, y);
  ctx.arcTo(x + w, y, x + w, y + h, cr);
  ctx.arcTo(x + w, y + h, x, y + h, cr);
  ctx.arcTo(x, y + h, x, y, cr);
  ctx.arcTo(x, y, x + w, y, cr);
  ctx.closePath();
}

function drawTaperedArrow(
  ctx: CanvasRenderingContext2D,
  s: Extract<AnnotationShape, { kind: 'arrow' }>,
): void {
  const dx = s.x2 - s.x1;
  const dy = s.y2 - s.y1;
  const len = Math.hypot(dx, dy);
  if (len < 2) return;

  const ux = dx / len;
  const uy = dy / len;
  const nx = -uy;
  const ny = ux;

  const hl = Math.min(len * 0.45, s.strokeWidth * 5);
  const hw = s.strokeWidth * 3.2;
  const bw = s.strokeWidth * 1.1;
  const tw = s.strokeWidth * 0.35;
  const bx = s.x2 - ux * hl;
  const by = s.y2 - uy * hl;

  const offset = (px: number, py: number, dist: number): Point => [px + nx * dist, py + ny * dist];
  const pts: Point[] = [
    offset(s.x1, s.y1, tw),
    offset(bx, by, bw),
    offset(bx, by, hw),
    [s.x2, s.y2],
    offset(bx, by, -hw),
    offset(bx, by, -bw),
    offset(s.x1, s.y1, -tw),
  ];

  ctx.beginPath();
  ctx.moveTo(pts[0][0], pts[0][1]);
  for (let i = 1; i < pts.length; i++) {
    ctx.lineTo(pts[i][0], pts[i][1]);
  }
  ctx.closePath();
  ctx.fill();
}

function drawQuadraticPolyline(ctx: CanvasRenderingContext2D, pts: readonly Point[]): void {
  if (pts.length === 0) return;
  ctx.beginPath();
  ctx.moveTo(pts[0][0], pts[0][1]);
  if (pts.length === 1) {
    ctx.lineTo(pts[0][0] + 0.01, pts[0][1]);
  } else {
    for (let i = 1; i < pts.length - 1; i++) {
      const mx = (pts[i][0] + pts[i + 1][0]) / 2;
      const my = (pts[i][1] + pts[i + 1][1]) / 2;
      ctx.quadraticCurveTo(pts[i][0], pts[i][1], mx, my);
    }
    const last = pts[pts.length - 1];
    ctx.lineTo(last[0], last[1]);
  }
  ctx.stroke();
}

function createTempCanvas(width: number, height: number): HTMLCanvasElement | OffscreenCanvas | null {
  if (typeof OffscreenCanvas !== 'undefined') {
    return new OffscreenCanvas(width, height);
  }
  if (typeof document !== 'undefined') {
    const el = document.createElement('canvas');
    el.width = width;
    el.height = height;
    return el;
  }
  return null;
}

export interface LocalizedBlurGeometry {
  pad: number;
  visX0: number;
  visY0: number;
  visW: number;
  visH: number;
  reqX0: number;
  reqY0: number;
  sx0: number;
  sy0: number;
  sw: number;
  sh: number;
  padL: number;
  padT: number;
  padR: number;
  padB: number;
  totalW: number;
  totalH: number;
}

/**
 * Computes source crop + out-of-bounds clamp padding (`3 * radius`) so Gaussian blur
 * touching any screenshot edge never samples transparent out-of-bounds pixels.
 */
export function computeLocalizedBlurGeometry(
  box: Box,
  sourceW: number,
  sourceH: number,
  radius: number,
): LocalizedBlurGeometry | null {
  if (sourceW < 1 || sourceH < 1) return null;
  const visX0 = Math.max(0, Math.floor(box.x) - 1);
  const visY0 = Math.max(0, Math.floor(box.y) - 1);
  const visX1 = Math.min(sourceW, Math.ceil(box.x + box.w) + 1);
  const visY1 = Math.min(sourceH, Math.ceil(box.y + box.h) + 1);
  const visW = visX1 - visX0;
  const visH = visY1 - visY0;
  if (visW < 1 || visH < 1) return null;

  const pad = Math.max(1, Math.ceil(radius * 3));
  const reqX0 = visX0 - pad;
  const reqY0 = visY0 - pad;
  const reqX1 = visX1 + pad;
  const reqY1 = visY1 + pad;

  const sx0 = Math.max(0, reqX0);
  const sy0 = Math.max(0, reqY0);
  const sx1 = Math.min(sourceW, reqX1);
  const sy1 = Math.min(sourceH, reqY1);
  const sw = sx1 - sx0;
  const sh = sy1 - sy0;
  if (sw < 1 || sh < 1) return null;

  const padL = sx0 - reqX0;
  const padT = sy0 - reqY0;
  const padR = reqX1 - sx1;
  const padB = reqY1 - sy1;

  return {
    pad,
    visX0,
    visY0,
    visW,
    visH,
    reqX0,
    reqY0,
    sx0,
    sy0,
    sw,
    sh,
    padL,
    padT,
    padR,
    padB,
    totalW: padL + sw + padR,
    totalH: padT + sh + padB,
  };
}

/**
 * Localized offscreen blur pass: blurs only the needed bounding box (+ 3*radius padding),
 * clamp-extending edge strips/corners whenever the region touches an image border so blurred
 * redactions stay 100% opaque with zero sharp bleed-through, then clips to the vector mask.
 */
function paintLocalizedBlur(
  ctx: CanvasRenderingContext2D,
  source: CanvasImageSource,
  sourceW: number,
  sourceH: number,
  box: Box,
  radius: number,
  mask: (maskCtx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D) => void,
): void {
  const geo = computeLocalizedBlurGeometry(box, sourceW, sourceH, radius);
  if (!geo) return;

  const {
    pad,
    visX0,
    visY0,
    visW,
    visH,
    reqX0,
    reqY0,
    sx0,
    sy0,
    sw,
    sh,
    padL,
    padT,
    padR,
    padB,
    totalW,
    totalH,
  } = geo;

  const off = createTempCanvas(totalW, totalH);
  if (!off) return;
  const oc = off.getContext('2d') as
    | CanvasRenderingContext2D
    | OffscreenCanvasRenderingContext2D
    | null;
  if (!oc) return;

  const needsEdgeClamp = padL > 0 || padT > 0 || padR > 0 || padB > 0;
  if (needsEdgeClamp) {
    const padded = createTempCanvas(totalW, totalH);
    const pc = padded?.getContext('2d') as
      | CanvasRenderingContext2D
      | OffscreenCanvasRenderingContext2D
      | null;
    if (padded && pc) {
      const sxLast = sx0 + sw - 1;
      const syLast = sy0 + sh - 1;
      pc.imageSmoothingEnabled = false;
      pc.drawImage(source, sx0, sy0, sw, sh, padL, padT, sw, sh);
      if (padL > 0) {
        pc.drawImage(source, sx0, sy0, 1, sh, 0, padT, padL, sh);
      }
      if (padR > 0) {
        pc.drawImage(source, sxLast, sy0, 1, sh, padL + sw, padT, padR, sh);
      }
      if (padT > 0) {
        pc.drawImage(source, sx0, sy0, sw, 1, padL, 0, sw, padT);
      }
      if (padB > 0) {
        pc.drawImage(source, sx0, syLast, sw, 1, padL, padT + sh, sw, padB);
      }
      if (padL > 0 && padT > 0) {
        pc.drawImage(source, sx0, sy0, 1, 1, 0, 0, padL, padT);
      }
      if (padR > 0 && padT > 0) {
        pc.drawImage(source, sxLast, sy0, 1, 1, padL + sw, 0, padR, padT);
      }
      if (padL > 0 && padB > 0) {
        pc.drawImage(source, sx0, syLast, 1, 1, 0, padT + sh, padL, padB);
      }
      if (padR > 0 && padB > 0) {
        pc.drawImage(source, sxLast, syLast, 1, 1, padL + sw, padT + sh, padR, padB);
      }

      oc.filter = `blur(${radius}px)`;
      oc.drawImage(padded as CanvasImageSource, 0, 0);
      oc.filter = 'none';
    } else {
      oc.filter = `blur(${radius}px)`;
      oc.drawImage(source, sx0, sy0, sw, sh, padL, padT, sw, sh);
      oc.filter = 'none';
    }
  } else {
    oc.filter = `blur(${radius}px)`;
    oc.drawImage(source, sx0, sy0, sw, sh, 0, 0, sw, sh);
    oc.filter = 'none';
  }

  oc.globalCompositeOperation = 'destination-in';
  oc.setTransform(1, 0, 0, 1, -reqX0, -reqY0);
  oc.fillStyle = '#000000';
  oc.strokeStyle = '#000000';
  oc.lineCap = 'round';
  oc.lineJoin = 'round';
  mask(oc);

  ctx.drawImage(off as CanvasImageSource, pad, pad, visW, visH, visX0, visY0, visW, visH);
}

export function drawAnnotationShape(
  ctx: CanvasRenderingContext2D,
  shape: AnnotationShape,
  source: CanvasImageSource | null,
  sourceW: number,
  sourceH: number,
): void {
  ctx.save();
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';

  switch (shape.kind) {
    case 'rect': {
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      const rad = Math.min(shape.strokeWidth * 1.2, r.w / 2, r.h / 2);
      drawRoundedRectPath(ctx, r.x, r.y, r.w, r.h, rad);
      if (shape.fill) {
        ctx.fillStyle = shape.color;
        ctx.fill();
      } else {
        ctx.strokeStyle = shape.color;
        ctx.lineWidth = shape.strokeWidth;
        ctx.stroke();
      }
      break;
    }
    case 'ellipse': {
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      if (r.w > 0 && r.h > 0) {
        ctx.beginPath();
        ctx.ellipse(r.x + r.w / 2, r.y + r.h / 2, r.w / 2, r.h / 2, 0, 0, Math.PI * 2);
        if (shape.fill) {
          ctx.fillStyle = shape.color;
          ctx.fill();
        } else {
          ctx.strokeStyle = shape.color;
          ctx.lineWidth = shape.strokeWidth;
          ctx.stroke();
        }
      }
      break;
    }
    case 'arrow': {
      ctx.fillStyle = shape.color;
      drawTaperedArrow(ctx, shape);
      break;
    }
    case 'line': {
      ctx.strokeStyle = shape.color;
      ctx.lineWidth = shape.strokeWidth;
      ctx.beginPath();
      ctx.moveTo(shape.x1, shape.y1);
      ctx.lineTo(shape.x2, shape.y2);
      ctx.stroke();
      break;
    }
    case 'pencil': {
      ctx.strokeStyle = shape.color;
      ctx.lineWidth = shape.strokeWidth;
      drawQuadraticPolyline(ctx, shape.points);
      break;
    }
    case 'highlighter': {
      ctx.globalAlpha = 0.35;
      ctx.strokeStyle = shape.color;
      ctx.lineWidth = shape.strokeWidth * 4;
      drawQuadraticPolyline(ctx, shape.points);
      break;
    }
    case 'text': {
      ctx.fillStyle = shape.color;
      ctx.font = `600 ${shape.fontSize}px ${ANNOTATION_FONT}`;
      ctx.textBaseline = 'top';
      const lines = shape.text.split('\n');
      const lineHeight = shape.fontSize * 1.25;
      lines.forEach((ln, i) => {
        ctx.fillText(ln, shape.x, shape.y + i * lineHeight);
      });
      break;
    }
    case 'counter': {
      const r = shape.size * 0.9;
      ctx.fillStyle = shape.color;
      ctx.beginPath();
      ctx.arc(shape.x, shape.y, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = readableCounterInk(shape.color);
      ctx.font = `700 ${Math.round(shape.size * 1.05)}px ${ANNOTATION_FONT}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(shape.value), shape.x, shape.y + shape.size * 0.05);
      break;
    }
    case 'blur': {
      if (!source) break;
      const r = normalizeRect(shape.x, shape.y, shape.w, shape.h);
      if (r.w < 1 || r.h < 1) break;
      paintLocalizedBlur(ctx, source, sourceW, sourceH, r, blurRadiusForBox(r.w, r.h), (mc) => {
        drawRoundedRectPath(
          mc as CanvasRenderingContext2D,
          r.x,
          r.y,
          r.w,
          r.h,
          blurCornerForBox(r.w, r.h),
        );
        mc.fill();
      });
      break;
    }
    case 'blurpen': {
      if (!source || shape.points.length === 0) break;
      const box = pointsBoundingBox(shape.points, shape.strokeWidth);
      paintLocalizedBlur(
        ctx,
        source,
        sourceW,
        sourceH,
        box,
        Math.max(8, shape.strokeWidth / 2),
        (mc) => {
          mc.lineWidth = shape.strokeWidth;
          drawQuadraticPolyline(mc as CanvasRenderingContext2D, shape.points);
        },
      );
      break;
    }
  }

  ctx.restore();
}

/**
 * Renders all committed annotations plus an optional active draft onto `ctx`.
 */
export function renderAnnotations(
  ctx: CanvasRenderingContext2D,
  shapes: readonly AnnotationShape[],
  draft: AnnotationShape | null,
  source: CanvasImageSource | null,
  sourceW: number,
  sourceH: number,
  clear = true,
): void {
  if (clear) {
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
    ctx.restore();
  }
  for (const s of shapes) {
    drawAnnotationShape(ctx, s, source, sourceW, sourceH);
  }
  if (draft) {
    drawAnnotationShape(ctx, draft, source, sourceW, sourceH);
  }
}

/**
 * Draws the selection bounding box and 8/2 resize handles (never included in exports).
 */
export function renderSelectionOverlay(
  ctx: CanvasRenderingContext2D,
  shape: AnnotationShape,
  zoom: number,
  accentHex = DEFAULT_ACCENT_HEX,
): void {
  const b = getShapeBounds(shape, ctx);
  const inv = 1 / Math.max(0.25, zoom);
  const pad = 4 * inv;

  ctx.save();
  // Dark under-stroke for visibility over bright screenshots
  ctx.lineWidth = 2.2 * inv;
  ctx.setLineDash([5 * inv, 4 * inv]);
  ctx.strokeStyle = 'rgba(0, 0, 0, 0.55)';
  ctx.strokeRect(b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2);

  // Crisp bright dashed outline
  ctx.lineWidth = 1.2 * inv;
  ctx.strokeStyle = 'rgba(244, 244, 246, 0.94)';
  ctx.strokeRect(b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2);
  ctx.setLineDash([]);

  const handleR = 4.5 * inv;
  for (const h of getResizeHandles(shape)) {
    ctx.beginPath();
    ctx.arc(h.x, h.y, handleR, 0, Math.PI * 2);
    ctx.fillStyle = '#f4f4f6';
    ctx.fill();
    ctx.lineWidth = 1.5 * inv;
    ctx.strokeStyle = accentHex;
    ctx.stroke();
  }
  ctx.restore();
}
