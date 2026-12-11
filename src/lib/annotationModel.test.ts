import { describe, expect, it, vi } from 'vitest';
import {
  ANNOTATION_TOOLS,
  blurRadiusForBox,
  buildAnnotationSwatches,
  canRedoHistory,
  canUndoHistory,
  commitAnnotationHistory,
  computeLocalizedBlurGeometry,
  createAnnotationHistory,
  createDraftShape,
  createTextShape,
  findTopShapeAt,
  getNextCounterValue,
  getResizeHandles,
  getShapeBounds,
  hitTestResizeHandle,
  hitTestShape,
  isShapeMeaningful,
  readableCounterInk,
  redoAnnotationHistory,
  renderAnnotations,
  resizeShape,
  restyleShape,
  snapAngle15Deg,
  translateShape,
  undoAnnotationHistory,
  updateDraftShape,
  type AnnotationShape,
} from './annotationModel';

describe('annotationModel — 11 tools, geometry, 8-handle resize, Shift constraints, Undo/Redo', () => {
  it('exposes all 11 tools with expected digit shortcuts and dynamic theme accent swatch 0', () => {
    expect(ANNOTATION_TOOLS.map((t) => t.id)).toEqual([
      'select',
      'pencil',
      'arrow',
      'rect',
      'ellipse',
      'text',
      'highlighter',
      'line',
      'blur',
      'blurpen',
      'counter',
    ]);
    expect(ANNOTATION_TOOLS.find((t) => t.id === 'select')?.shortcut).toBe('1');
    expect(ANNOTATION_TOOLS.find((t) => t.id === 'counter')?.shortcut).toBe('0');
    expect(ANNOTATION_TOOLS.find((t) => t.id === 'blurpen')?.shortcut).toBeUndefined();

    const swatches = buildAnnotationSwatches('#38BDF8');
    expect(swatches).toHaveLength(8);
    expect(swatches[0]).toBe('#38bdf8');
    expect(buildAnnotationSwatches('rgb(217, 88, 38)')[0]).toBe('#d95826');
  });

  it('computes dark ink on bright counter badges and white ink on dark badges', () => {
    expect(readableCounterInk('#FFFFFF')).toBe('#101014');
    expect(readableCounterInk('#FFD60A')).toBe('#101014');
    expect(readableCounterInk('#101014')).toBe('#ffffff');
    expect(readableCounterInk('#d95826')).toBe('#ffffff');
    expect(readableCounterInk('#FF3B30')).toBe('#ffffff');
  });

  it('creates draft shapes for all drawing tools and respects Shift constraints', () => {
    expect(
      createDraftShape({ tool: 'select', x: 10, y: 10, color: '#fff', strokeWidth: 4, fill: false }),
    ).toBeNull();
    expect(
      createDraftShape({ tool: 'text', x: 10, y: 10, color: '#fff', strokeWidth: 4, fill: false }),
    ).toBeNull();

    // Square constraint for rect / ellipse / blur
    const rect = createDraftShape({
      tool: 'rect',
      x: 50,
      y: 60,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
      id: 'r1',
    })!;
    const sq = updateDraftShape(rect, 150, 90, true);
    expect(sq.kind === 'rect' && Math.abs(sq.w)).toBe(100);
    expect(sq.kind === 'rect' && Math.abs(sq.h)).toBe(100);

    // Negative drag quadrant keeps negative signs under Shift
    const ell = createDraftShape({
      tool: 'ellipse',
      x: 200,
      y: 200,
      color: '#fff',
      strokeWidth: 4,
      fill: true,
    })!;
    const circleNeg = updateDraftShape(ell, 140, 180, true);
    expect(circleNeg.kind === 'ellipse' && circleNeg.w).toBe(-60);
    expect(circleNeg.kind === 'ellipse' && circleNeg.h).toBe(-60);

    // 15-degree snapping for arrow & line
    const [sx, sy] = snapAngle15Deg(100, 10); // ~5.7° -> snaps to 0°
    expect(Math.round(sx)).toBe(Math.round(Math.hypot(100, 10)));
    expect(Math.abs(sy)).toBeLessThan(0.01);

    const arrow = createDraftShape({
      tool: 'arrow',
      x: 100,
      y: 100,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
    })!;
    const snappedArrow = updateDraftShape(arrow, 180, 175, true); // ~43° -> snaps to 45°
    expect(snappedArrow.kind).toBe('arrow');
    if (snappedArrow.kind === 'arrow') {
      expect(Math.abs((snappedArrow.x2 - 100) - (snappedArrow.y2 - 100))).toBeLessThanOrEqual(1);
    }

    // Freehand pencil / highlighter / blurpen point accumulation & meaningfulness
    const pen = createDraftShape({
      tool: 'pencil',
      x: 10,
      y: 10,
      color: '#fff',
      strokeWidth: 3,
      fill: false,
    })!;
    expect(isShapeMeaningful(pen)).toBe(false);
    const penMoved = updateDraftShape(updateDraftShape(pen, 10.5, 10.5), 25, 25);
    expect(penMoved.kind === 'pencil' && penMoved.points.length).toBe(2);
    expect(isShapeMeaningful(penMoved)).toBe(true);

    // Blurpen single click dot IS meaningful
    const bp = createDraftShape({
      tool: 'blurpen',
      x: 40,
      y: 40,
      color: '#fff',
      strokeWidth: 4,
      fill: false,
    })!;
    expect(bp.kind === 'blurpen' && bp.strokeWidth).toBe(16);
    expect(isShapeMeaningful(bp)).toBe(true);
  });

  it('hit-tests outlines vs filled shapes, segments, blur, text, counters, and topmost z-order', () => {
    const outlineRect: AnnotationShape = {
      id: 'r-out',
      kind: 'rect',
      x: 100,
      y: 100,
      w: 200,
      h: 120,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
    };
    expect(hitTestShape(outlineRect, 100, 150)).toBe(true); // on left border
    expect(hitTestShape(outlineRect, 200, 160)).toBe(false); // hollow center

    const filledRect = restyleShape(outlineRect, { fill: true });
    expect(hitTestShape(filledRect, 200, 160)).toBe(true);

    const outlineEllipse: AnnotationShape = {
      id: 'e-out',
      kind: 'ellipse',
      x: 50,
      y: 50,
      w: 100,
      h: 100,
      color: '#38bdf8',
      strokeWidth: 4,
      fill: false,
    };
    expect(hitTestShape(outlineEllipse, 100, 50)).toBe(true); // top edge
    expect(hitTestShape(outlineEllipse, 100, 100)).toBe(false); // center
    expect(hitTestShape(restyleShape(outlineEllipse, { fill: true }), 100, 100)).toBe(true);

    const line: AnnotationShape = {
      id: 'l1',
      kind: 'line',
      x1: 20,
      y1: 20,
      x2: 120,
      y2: 20,
      color: '#fff',
      strokeWidth: 3,
    };
    expect(hitTestShape(line, 70, 23)).toBe(true);
    expect(hitTestShape(line, 70, 50)).toBe(false);

    const counter: AnnotationShape = {
      id: 'c1',
      kind: 'counter',
      x: 300,
      y: 200,
      value: 1,
      color: '#d95826',
      size: 14,
    };
    expect(hitTestShape(counter, 305, 205)).toBe(true);
    expect(hitTestShape(counter, 330, 200)).toBe(false);

    const txt = createTextShape({ x: 10, y: 10, text: 'Строка 1\nСтрока 2', color: '#fff', fontSize: 20 });
    const tb = getShapeBounds(txt);
    expect(tb.h).toBeGreaterThan(50);
    expect(hitTestShape(txt, 25, 30)).toBe(true);

    // Topmost shape wins
    const shapes: AnnotationShape[] = [
      filledRect,
      { ...outlineRect, id: 'top', fill: true, color: '#34c759' },
    ];
    expect(findTopShapeAt(shapes, 200, 160)).toBe(1);
    expect(findTopShapeAt(shapes, 10, 10)).toBeNull();
  });

  it('provides 8 handles for box shapes, 2 for arrows/lines, and resizes accurately with Shift', () => {
    const rect: AnnotationShape = {
      id: 'r1',
      kind: 'rect',
      x: 100,
      y: 100,
      w: 100,
      h: 80,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
    };
    const handles = getResizeHandles(rect);
    expect(handles).toHaveLength(8);
    expect(handles.map((h) => h.kind)).toEqual(['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w']);

    const hitSe = hitTestResizeHandle(rect, 202, 181, 8);
    expect(hitSe?.kind).toBe('se');

    // Edge drag (east)
    const widened = resizeShape(rect, 'e', 260, 140, false);
    expect(widened.kind === 'rect' && widened.w).toBe(160);
    expect(widened.kind === 'rect' && widened.h).toBe(80);

    // Corner drag with Shift locks 1:1 aspect
    const squared = resizeShape(rect, 'se', 260, 130, true);
    expect(squared.kind === 'rect' && squared.w).toBe(160);
    expect(squared.kind === 'rect' && squared.h).toBe(160);

    // Arrow 2 handles
    const arrow: AnnotationShape = {
      id: 'a1',
      kind: 'arrow',
      x1: 10,
      y1: 20,
      x2: 110,
      y2: 20,
      color: '#fff',
      strokeWidth: 4,
    };
    expect(getResizeHandles(arrow)).toHaveLength(2);
    const movedEnd = resizeShape(arrow, 'end', 110, 120, false);
    expect(movedEnd.kind === 'arrow' && movedEnd.x2).toBe(110);
    expect(movedEnd.kind === 'arrow' && movedEnd.y2).toBe(120);

    // Translate immutably
    const shifted = translateShape(rect, 25, -15);
    expect(shifted.kind === 'rect' && shifted.x).toBe(125);
    expect(shifted.kind === 'rect' && shifted.y).toBe(85);
    expect(rect.x).toBe(100); // original untouched
  });

  it('tracks Undo/Redo stack and sequential next counter numbering cleanly', () => {
    let h = createAnnotationHistory();
    expect(canUndoHistory(h)).toBe(false);
    expect(canRedoHistory(h)).toBe(false);
    expect(getNextCounterValue(h.present)).toBe(1);

    const c1 = createDraftShape({
      tool: 'counter',
      x: 50,
      y: 50,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
      counterValue: getNextCounterValue(h.present),
    })!;
    h = commitAnnotationHistory(h, [...h.present, c1]);
    expect(getNextCounterValue(h.present)).toBe(2);

    const c2 = createDraftShape({
      tool: 'counter',
      x: 100,
      y: 50,
      color: '#d95826',
      strokeWidth: 4,
      fill: false,
      counterValue: getNextCounterValue(h.present),
    })!;
    h = commitAnnotationHistory(h, [...h.present, c2]);
    expect(h.present).toHaveLength(2);
    expect(getNextCounterValue(h.present)).toBe(3);

    // Undo restores counter 2 availability
    h = undoAnnotationHistory(h);
    expect(h.present).toHaveLength(1);
    expect(getNextCounterValue(h.present)).toBe(2);
    expect(canRedoHistory(h)).toBe(true);

    // Redo restores c2
    h = redoAnnotationHistory(h);
    expect(h.present).toHaveLength(2);
    expect(getNextCounterValue(h.present)).toBe(3);

    // Restyle + commit clears redo stack after undo
    h = undoAnnotationHistory(h);
    const recolored = restyleShape(h.present[0], { color: '#38bdf8' });
    h = commitAnnotationHistory(h, [recolored]);
    expect(canRedoHistory(h)).toBe(false);
    expect(h.present[0].kind === 'counter' && h.present[0].color).toBe('#38bdf8');
  });

  it('renders highlighter at 0.35 alpha / 4x stroke width and counter with contrast ink', () => {
    const ops: Array<{ op: string; args: unknown[] }> = [];
    let alphaWhenStroked = 1;
    let widthWhenStroked = 0;
    const fillStyles: string[] = [];

    let currentFillStyle = '';
    const mockCtx = {
      canvas: { width: 400, height: 300 },
      globalAlpha: 1,
      lineWidth: 1,
      lineCap: 'butt',
      lineJoin: 'miter',
      strokeStyle: '',
      get fillStyle() {
        return currentFillStyle;
      },
      set fillStyle(v: string) {
        currentFillStyle = v;
        fillStyles.push(v);
      },
      font: '',
      textAlign: 'left',
      textBaseline: 'alphabetic',
      save: vi.fn(),
      restore: vi.fn(),
      setTransform: vi.fn(),
      clearRect: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      closePath: vi.fn(),
      arc: vi.fn(),
      ellipse: vi.fn(),
      roundRect: vi.fn(),
      fill: vi.fn(),
      fillText: vi.fn((...args: unknown[]) => ops.push({ op: 'fillText', args })),
      stroke: vi.fn(() => {
        alphaWhenStroked = mockCtx.globalAlpha;
        widthWhenStroked = mockCtx.lineWidth;
      }),
    } as unknown as CanvasRenderingContext2D;

    const hi: AnnotationShape = {
      id: 'h1',
      kind: 'highlighter',
      points: [
        [10, 10],
        [40, 20],
        [80, 30],
      ],
      color: '#FFD60A',
      strokeWidth: 4.5,
    };
    const num: AnnotationShape = {
      id: 'n1',
      kind: 'counter',
      x: 120,
      y: 80,
      value: 7,
      color: '#FFFFFF',
      size: 14,
    };

    renderAnnotations(mockCtx, [hi, num], null, null, 400, 300);

    expect(alphaWhenStroked).toBeCloseTo(0.35, 3);
    expect(widthWhenStroked).toBeCloseTo(18, 3); // 4.5 * 4
    expect(fillStyles).toContain('#FFFFFF');
    expect(fillStyles).toContain('#101014'); // dark contrast ink on white counter
    expect(ops.some((o) => o.op === 'fillText' && o.args[0] === '7')).toBe(true);
  });

  it('clamp-extends edge strips and corners before blurring edge-touching blur boxes and blurpen strokes', () => {
    const topLeftGeo = computeLocalizedBlurGeometry({ x: 0, y: 0, w: 60, h: 40 }, 400, 300, 12);
    expect(topLeftGeo).not.toBeNull();
    expect(topLeftGeo!.pad).toBe(36);
    expect(topLeftGeo!.padL).toBe(36);
    expect(topLeftGeo!.padT).toBe(36);
    expect(topLeftGeo!.padR).toBe(0);
    expect(topLeftGeo!.padB).toBe(0);
    expect(topLeftGeo!.totalW).toBe(topLeftGeo!.visW + 72);
    expect(topLeftGeo!.totalH).toBe(topLeftGeo!.visH + 72);

    const bottomRightGeo = computeLocalizedBlurGeometry(
      { x: 340, y: 260, w: 60, h: 40 },
      400,
      300,
      12,
    );
    expect(bottomRightGeo).not.toBeNull();
    expect(bottomRightGeo!.padL).toBe(0);
    expect(bottomRightGeo!.padT).toBe(0);
    expect(bottomRightGeo!.padR).toBe(36);
    expect(bottomRightGeo!.padB).toBe(36);

    const interiorGeo = computeLocalizedBlurGeometry(
      { x: 150, y: 120, w: 60, h: 40 },
      400,
      300,
      12,
    );
    expect(interiorGeo).not.toBeNull();
    expect(interiorGeo!.padL).toBe(0);
    expect(interiorGeo!.padT).toBe(0);
    expect(interiorGeo!.padR).toBe(0);
    expect(interiorGeo!.padB).toBe(0);

    // Mock OffscreenCanvas to trace every drawImage call and verify 100% opaque coverage
    interface RecordedCanvas {
      width: number;
      height: number;
      draws: Array<{ filter: string; args: unknown[] }>;
      transforms: unknown[][];
      compositeOps: string[];
      imageSmoothingEnabled: boolean;
    }
    const createdCanvases: RecordedCanvas[] = [];
    const OriginalOffscreenCanvas = globalThis.OffscreenCanvas;

    class MockOffscreenCanvas {
      width: number;
      height: number;
      record: RecordedCanvas;
      constructor(w: number, h: number) {
        this.width = w;
        this.height = h;
        this.record = {
          width: w,
          height: h,
          draws: [],
          transforms: [],
          compositeOps: [],
          imageSmoothingEnabled: true,
        };
        createdCanvases.push(this.record);
      }
      getContext() {
        const rec = this.record;
        let filter = 'none';
        let gco = 'source-over';
        return {
          get filter() {
            return filter;
          },
          set filter(v: string) {
            filter = v;
          },
          get globalCompositeOperation() {
            return gco;
          },
          set globalCompositeOperation(v: string) {
            gco = v;
            rec.compositeOps.push(v);
          },
          get imageSmoothingEnabled() {
            return rec.imageSmoothingEnabled;
          },
          set imageSmoothingEnabled(v: boolean) {
            rec.imageSmoothingEnabled = v;
          },
          fillStyle: '',
          strokeStyle: '',
          lineWidth: 1,
          lineCap: 'butt',
          lineJoin: 'miter',
          setTransform: vi.fn((...args: unknown[]) => rec.transforms.push(args)),
          drawImage: vi.fn((...args: unknown[]) => rec.draws.push({ filter, args })),
          beginPath: vi.fn(),
          moveTo: vi.fn(),
          lineTo: vi.fn(),
          quadraticCurveTo: vi.fn(),
          closePath: vi.fn(),
          roundRect: vi.fn(),
          fill: vi.fn(),
          stroke: vi.fn(),
        };
      }
    }

    (globalThis as unknown as { OffscreenCanvas: unknown }).OffscreenCanvas = MockOffscreenCanvas;
    try {
      const mainDraws: unknown[][] = [];
      const mockMainCtx = {
        canvas: { width: 400, height: 300 },
        globalAlpha: 1,
        lineWidth: 1,
        lineCap: 'butt',
        lineJoin: 'miter',
        strokeStyle: '',
        fillStyle: '',
        save: vi.fn(),
        restore: vi.fn(),
        setTransform: vi.fn(),
        clearRect: vi.fn(),
        drawImage: vi.fn((...args: unknown[]) => mainDraws.push(args)),
      } as unknown as CanvasRenderingContext2D;
      const fakeSource = { __source: true } as unknown as CanvasImageSource;

      // 1. Edge-touching blur box at top-left (0, 0, 50, 40)
      const edgeBlur: AnnotationShape = {
        id: 'b-edge',
        kind: 'blur',
        x: 0,
        y: 0,
        w: 50,
        h: 40,
      };
      renderAnnotations(mockMainCtx, [edgeBlur], null, fakeSource, 400, 300);

      // Should allocate `off` and `padded` canvases
      expect(createdCanvases).toHaveLength(2);
      const [offCanvas, paddedCanvas] = createdCanvases;
      expect(paddedCanvas.imageSmoothingEnabled).toBe(false);
      // Center + left strip + top strip + top-left corner = 4 draws on paddedCanvas
      expect(paddedCanvas.draws).toHaveLength(4);
      // Verify full rectangle [0..totalW, 0..totalH] is covered by padded draws with zero gaps
      const covered = new Uint8Array(paddedCanvas.width * paddedCanvas.height);
      for (const d of paddedCanvas.draws) {
        const [, , , , , dx, dy, dw, dh] = d.args as [
          unknown,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
        ];
        for (let y = dy; y < dy + dh; y++) {
          for (let x = dx; x < dx + dw; x++) {
            covered[y * paddedCanvas.width + x] = 1;
          }
        }
      }
      expect(covered.every((v) => v === 1)).toBe(true);

      // Blur filter must run against the padded canvas, never raw out-of-bounds source
      expect(offCanvas.draws).toHaveLength(1);
      expect(offCanvas.draws[0].filter).toMatch(/^blur\(\d+(\.\d+)?px\)$/);
      expect((offCanvas.draws[0].args[0] as MockOffscreenCanvas).record).toBe(paddedCanvas);
      expect(offCanvas.compositeOps).toContain('destination-in');
      // Main canvas receives only the exact visible crop (pad, pad, visW, visH -> visX0, visY0)
      const expectedPad = Math.ceil(blurRadiusForBox(50, 40) * 3);
      expect(mainDraws).toHaveLength(1);
      expect(mainDraws[0].slice(1)).toEqual([
        expectedPad,
        expectedPad,
        51,
        41,
        0,
        0,
        51,
        41,
      ]);

      // 2. Interior blur box uses single-canvas fast path (no extra padded canvas)
      createdCanvases.length = 0;
      const interiorBlur: AnnotationShape = {
        id: 'b-mid',
        kind: 'blur',
        x: 160,
        y: 120,
        w: 50,
        h: 40,
      };
      renderAnnotations(mockMainCtx, [interiorBlur], null, fakeSource, 400, 300);
      expect(createdCanvases).toHaveLength(1);

      // 3. Edge-touching blurpen stroke touching bottom-right corner covers 100% of padded margin
      createdCanvases.length = 0;
      const edgeBlurPen: AnnotationShape = {
        id: 'bp-edge',
        kind: 'blurpen',
        points: [
          [385, 290],
          [399, 299],
        ],
        strokeWidth: 16,
      };
      renderAnnotations(mockMainCtx, [edgeBlurPen], null, fakeSource, 400, 300);
      expect(createdCanvases).toHaveLength(2);
      const paddedPen = createdCanvases[1];
      const coveredPen = new Uint8Array(paddedPen.width * paddedPen.height);
      for (const d of paddedPen.draws) {
        const [, , , , , dx, dy, dw, dh] = d.args as [
          unknown,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
        ];
        for (let y = dy; y < dy + dh; y++) {
          for (let x = dx; x < dx + dw; x++) {
            coveredPen[y * paddedPen.width + x] = 1;
          }
        }
      }
      expect(coveredPen.every((v) => v === 1)).toBe(true);

      // 4. Tiny screenshot where blur touches all 4 borders extends all 4 edges + all 4 corners (9 draws)
      createdCanvases.length = 0;
      const fullSmallBlur: AnnotationShape = {
        id: 'b-tiny',
        kind: 'blur',
        x: 0,
        y: 0,
        w: 12,
        h: 10,
      };
      renderAnnotations(mockMainCtx, [fullSmallBlur], null, fakeSource, 12, 10);
      expect(createdCanvases).toHaveLength(2);
      const paddedTiny = createdCanvases[1];
      expect(paddedTiny.draws).toHaveLength(9);
      const coveredTiny = new Uint8Array(paddedTiny.width * paddedTiny.height);
      for (const d of paddedTiny.draws) {
        const [, , , , , dx, dy, dw, dh] = d.args as [
          unknown,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
          number,
        ];
        for (let y = dy; y < dy + dh; y++) {
          for (let x = dx; x < dx + dw; x++) {
            coveredTiny[y * paddedTiny.width + x] = 1;
          }
        }
      }
      expect(coveredTiny.every((v) => v === 1)).toBe(true);
    } finally {
      (globalThis as unknown as { OffscreenCanvas: unknown }).OffscreenCanvas =
        OriginalOffscreenCanvas;
    }
  });
});
