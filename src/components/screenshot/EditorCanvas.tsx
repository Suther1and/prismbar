import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  ANNOTATION_FONT,
  createDraftShape,
  findTopShapeAt,
  getNextCounterValue,
  getResizeHandles,
  hitTestResizeHandle,
  isShapeMeaningful,
  renderAnnotations,
  renderSelectionOverlay,
  resizeShape,
  translateShape,
  updateDraftShape,
  type AnnotationShape,
  type AnnotationTool,
  type ResizeHandleKind,
} from '../../lib/annotationModel';
import {
  computeBeautifyLayout,
  renderBeautifiedCanvas,
  type BeautifyState,
} from '../../lib/beautifyLogic';
import {
  clampPanOffset,
  computeFitZoom,
  stepZoomFromWheel,
} from '../../lib/screenshotLogic';

const useIsomorphicLayoutEffect = typeof window !== 'undefined' ? useLayoutEffect : useEffect;

export interface InlineTextDraft {
  x: number;
  y: number;
  value: string;
  color: string;
  fontSize: number;
  editingShapeId?: string;
}

export interface EditorCanvasProps {
  sessionId: string;
  sourceCanvas: HTMLCanvasElement;
  sourceWidth: number;
  sourceHeight: number;
  shapes: readonly AnnotationShape[];
  selectedIndex: number | null;
  tool: AnnotationTool;
  color: string;
  strokeWidth: number;
  fill: boolean;
  beautify: BeautifyState;
  accentHex: string;
  baseCanvasHex: string;
  zoom: number;
  pan: { panX: number; panY: number };
  textDraft: InlineTextDraft | null;
  onZoomChange: (zoom: number) => void;
  onPanChange: (pan: { panX: number; panY: number }) => void;
  onSelectShape: (index: number | null) => void;
  onReplaceShapes: (shapes: AnnotationShape[]) => void;
  onCommitShapes: (nextShapes: AnnotationShape[], snapshotBefore?: readonly AnnotationShape[]) => void;
  onCycleStrokeWidth: (delta: 1 | -1) => void;
  onOpenTextDraft: (draft: InlineTextDraft) => void;
  onChangeTextDraft: (value: string) => void;
  onCommitTextDraft: () => void;
  onDismissPopovers: () => void;
  onViewportSizeChange?: (size: { width: number; height: number }) => void;
}

type PointerDragState =
  | {
      kind: 'pan';
      startClientX: number;
      startClientY: number;
      startPanX: number;
      startPanY: number;
    }
  | {
      kind: 'draw';
      draft: AnnotationShape;
    }
  | {
      kind: 'move';
      index: number;
      lastImgX: number;
      lastImgY: number;
      beforeShapes: readonly AnnotationShape[];
      currentShapes: AnnotationShape[];
      moved: boolean;
    }
  | {
      kind: 'resize';
      index: number;
      handleKind: ResizeHandleKind;
      beforeShapes: readonly AnnotationShape[];
      currentShapes: AnnotationShape[];
      moved: boolean;
    };

export const EditorCanvas: React.FC<EditorCanvasProps> = ({
  sessionId,
  sourceCanvas,
  sourceWidth,
  sourceHeight,
  shapes,
  selectedIndex,
  tool,
  color,
  strokeWidth,
  fill,
  beautify,
  accentHex,
  baseCanvasHex,
  zoom,
  pan,
  textDraft,
  onZoomChange,
  onPanChange,
  onSelectShape,
  onReplaceShapes,
  onCommitShapes,
  onCycleStrokeWidth,
  onOpenTextDraft,
  onChangeTextDraft,
  onCommitTextDraft,
  onDismissPopovers,
  onViewportSizeChange,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const displayCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const inkCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const textAreaRef = useRef<HTMLTextAreaElement | null>(null);

  const dragRef = useRef<PointerDragState | null>(null);
  const draftShapeRef = useRef<AnnotationShape | null>(null);
  const wheelAccRef = useRef<number>(0);
  const wheelResetTimerRef = useRef<number | null>(null);
  const lastFittedSessionRef = useRef<string>('');

  const [viewportSize, setViewportSize] = useState<{ width: number; height: number } | null>(null);
  const [spacePressed, setSpacePressed] = useState(false);
  const [isPanDragging, setIsPanDragging] = useState(false);
  const [hoverCursor, setHoverCursor] = useState<string>('default');
  const [renderTick, setRenderTick] = useState(0);
  const userZoomedRef = useRef<boolean>(false);
  const zoomRef = useRef<number>(zoom);
  zoomRef.current = zoom;
  const panRef = useRef(pan);
  panRef.current = pan;

  const layout = useMemo(
    () =>
      computeBeautifyLayout({
        contentWidth: sourceWidth,
        contentHeight: sourceHeight,
        state: beautify,
        scale: 1,
      }),
    [sourceWidth, sourceHeight, beautify],
  );

  // Measure stage viewport synchronously before first paint & auto-fit newly loaded screenshot sessions
  useIsomorphicLayoutEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;

    const updateSize = () => {
      const rect = stage.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        const nextW = Math.round(rect.width);
        const nextH = Math.round(rect.height);
        setViewportSize((prev) =>
          prev && prev.width === nextW && prev.height === nextH
            ? prev
            : { width: nextW, height: nextH },
        );
        onViewportSizeChange?.({ width: nextW, height: nextH });
      }
    };

    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(stage);
    return () => ro.disconnect();
  }, [onViewportSizeChange]);

  useIsomorphicLayoutEffect(() => {
    if (!sessionId || !viewportSize) return;
    if (viewportSize.width < 64 || viewportSize.height < 64) return;
    const sessionChanged = lastFittedSessionRef.current !== sessionId;
    if (sessionChanged) {
      lastFittedSessionRef.current = sessionId;
      userZoomedRef.current = false;
    }
    if (sessionChanged || !userZoomedRef.current) {
      const fit = computeFitZoom(
        layout.outWidth,
        layout.outHeight,
        viewportSize.width,
        viewportSize.height,
        36,
      );
      if (Math.abs(fit - zoomRef.current) > 0.0005) {
        onZoomChange(fit);
      }
      if (panRef.current.panX !== 0 || panRef.current.panY !== 0) {
        onPanChange({ panX: 0, panY: 0 });
      }
    }
  }, [sessionId, layout.outWidth, layout.outHeight, viewportSize, onZoomChange, onPanChange]);

  // Track Spacebar for viewport panning when not typing inside textarea
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (textDraft) return;
      if (e.code === 'Space' && !e.repeat) {
        const active = document.activeElement;
        if (active && (active.tagName === 'TEXTAREA' || active.tagName === 'INPUT')) return;
        setSpacePressed(true);
        e.preventDefault();
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === 'Space') {
        setSpacePressed(false);
      }
    };
    const onBlur = () => setSpacePressed(false);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', onKeyUp);
      window.removeEventListener('blur', onBlur);
    };
  }, [textDraft]);

  // Auto-focus inline multiline textarea when opened
  useEffect(() => {
    if (!textDraft) return;
    const el = textAreaRef.current;
    if (!el) return;
    el.focus();
    const len = el.value.length;
    el.setSelectionRange(len, len);
  }, [Boolean(textDraft), textDraft?.x, textDraft?.y, textDraft?.editingShapeId]);

  // Render live composite: source + vector annotations + localized blur + Beautify + selection chrome
  const paintCanvas = useCallback(() => {
    const displayCanvas = displayCanvasRef.current;
    if (!displayCanvas) return;

    if (!inkCanvasRef.current) {
      inkCanvasRef.current = document.createElement('canvas');
    }
    const inkCanvas = inkCanvasRef.current;
    if (inkCanvas.width !== sourceWidth || inkCanvas.height !== sourceHeight) {
      inkCanvas.width = sourceWidth;
      inkCanvas.height = sourceHeight;
    }

    const inkCtx = inkCanvas.getContext('2d');
    if (inkCtx) {
      const visibleShapes = textDraft?.editingShapeId
        ? shapes.filter((s) => s.id !== textDraft.editingShapeId)
        : shapes;
      renderAnnotations(
        inkCtx,
        visibleShapes,
        draftShapeRef.current,
        sourceCanvas,
        sourceWidth,
        sourceHeight,
      );
    }

    renderBeautifiedCanvas({
      source: sourceCanvas,
      sourceWidth,
      sourceHeight,
      annotationsCanvas: inkCanvas,
      state: beautify,
      scale: 1,
      accentHex,
      baseCanvasHex,
      targetCanvas: displayCanvas,
    });

    if (selectedIndex !== null && shapes[selectedIndex]) {
      const ctx = displayCanvas.getContext('2d');
      if (ctx) {
        ctx.save();
        ctx.translate(layout.contentX, layout.contentY);
        renderSelectionOverlay(ctx, shapes[selectedIndex], zoom, accentHex);
        ctx.restore();
      }
    }
  }, [
    sourceCanvas,
    sourceWidth,
    sourceHeight,
    shapes,
    selectedIndex,
    beautify,
    accentHex,
    baseCanvasHex,
    layout.contentX,
    layout.contentY,
    zoom,
    textDraft?.editingShapeId,
  ]);

  useIsomorphicLayoutEffect(() => {
    paintCanvas();
  }, [paintCanvas, renderTick]);

  useEffect(() => {
    return () => {
      inkCanvasRef.current = null;
    };
  }, []);

  // Convert pointer client coords -> source screenshot pixel coords
  const clientToImageCoords = useCallback(
    (clientX: number, clientY: number): [number, number] | null => {
      const canvas = displayCanvasRef.current;
      if (!canvas) return null;
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return null;
      const canvasX = ((clientX - rect.left) * layout.outWidth) / rect.width;
      const canvasY = ((clientY - rect.top) * layout.outHeight) / rect.height;
      return [canvasX - layout.contentX, canvasY - layout.contentY];
    },
    [layout.outWidth, layout.outHeight, layout.contentX, layout.contentY],
  );

  const clampToImage = useCallback(
    (x: number, y: number): [number, number] => [
      Math.max(0, Math.min(sourceWidth, x)),
      Math.max(0, Math.min(sourceHeight, y)),
    ],
    [sourceWidth, sourceHeight],
  );

  const isInsideImage = useCallback(
    (x: number, y: number): boolean =>
      x >= 0 && y >= 0 && x <= sourceWidth && y <= sourceHeight,
    [sourceWidth, sourceHeight],
  );

  // Wheel handler: Ctrl+Wheel zooms (25%..400%), plain Wheel cycles stroke width (3 sizes)
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;

    const onWheel = (e: WheelEvent) => {
      if (textDraft) return;
      e.preventDefault();

      if (e.ctrlKey || e.metaKey) {
        userZoomedRef.current = true;
        const nextZoom = stepZoomFromWheel(zoom, e.deltaY);
        onZoomChange(nextZoom);
        onPanChange(
          clampPanOffset({
            panX: pan.panX,
            panY: pan.panY,
            contentWidth: layout.outWidth,
            contentHeight: layout.outHeight,
            zoom: nextZoom,
            viewportWidth: viewportSize?.width ?? 960,
            viewportHeight: viewportSize?.height ?? 600,
          }),
        );
        return;
      }

      // Accumulate gentle trackpad / mouse wheel deltas for stroke cycling
      const dy = Math.abs(e.deltaY) >= 40 ? e.deltaY : ((wheelAccRef.current += e.deltaY), 0);
      if (wheelResetTimerRef.current !== null) {
        window.clearTimeout(wheelResetTimerRef.current);
      }
      wheelResetTimerRef.current = window.setTimeout(() => {
        wheelAccRef.current = 0;
      }, 180);

      let dir: 1 | -1 | 0 = 0;
      if (dy !== 0) {
        dir = dy < 0 ? 1 : -1;
        wheelAccRef.current = 0;
      } else if (Math.abs(wheelAccRef.current) >= 36) {
        dir = wheelAccRef.current < 0 ? 1 : -1;
        wheelAccRef.current = 0;
      }
      if (dir !== 0) {
        onCycleStrokeWidth(dir);
      }
    };

    stage.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      stage.removeEventListener('wheel', onWheel);
      if (wheelResetTimerRef.current !== null) {
        window.clearTimeout(wheelResetTimerRef.current);
      }
    };
  }, [
    textDraft,
    zoom,
    pan.panX,
    pan.panY,
    layout.outWidth,
    layout.outHeight,
    viewportSize,
    onZoomChange,
    onPanChange,
    onCycleStrokeWidth,
  ]);

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if ((e.target as HTMLElement).closest('textarea')) return;
    onDismissPopovers();

    if (textDraft) {
      onCommitTextDraft();
    }

    // Middle button or Space + LMB pans viewport
    if (e.button === 1 || (e.button === 0 && spacePressed)) {
      e.preventDefault();
      e.currentTarget.setPointerCapture(e.pointerId);
      dragRef.current = {
        kind: 'pan',
        startClientX: e.clientX,
        startClientY: e.clientY,
        startPanX: pan.panX,
        startPanY: pan.panY,
      };
      setIsPanDragging(true);
      return;
    }

    if (e.button !== 0) return;

    const coords = clientToImageCoords(e.clientX, e.clientY);
    if (!coords) {
      onSelectShape(null);
      return;
    }
    const [rawX, rawY] = coords;
    const measureCtx = inkCanvasRef.current?.getContext('2d') ?? null;

    if (tool === 'select') {
      // Check resize handle on currently selected shape first
      if (selectedIndex !== null && shapes[selectedIndex]) {
        const handleHit = hitTestResizeHandle(
          shapes[selectedIndex],
          rawX,
          rawY,
          Math.max(8, 10 / Math.max(0.25, zoom)),
        );
        if (handleHit) {
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          dragRef.current = {
            kind: 'resize',
            index: selectedIndex,
            handleKind: handleHit.kind,
            beforeShapes: shapes,
            currentShapes: [...shapes],
            moved: false,
          };
          return;
        }
      }

      const hitIdx = findTopShapeAt(shapes, rawX, rawY, measureCtx);
      if (hitIdx !== null) {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        onSelectShape(hitIdx);
        dragRef.current = {
          kind: 'move',
          index: hitIdx,
          lastImgX: rawX,
          lastImgY: rawY,
          beforeShapes: shapes,
          currentShapes: [...shapes],
          moved: false,
        };
        return;
      }

      onSelectShape(null);
      return;
    }

    if (!isInsideImage(rawX, rawY)) {
      onSelectShape(null);
      return;
    }

    const [ix, iy] = clampToImage(rawX, rawY);

    if (tool === 'text') {
      e.preventDefault();
      onSelectShape(null);
      onOpenTextDraft({
        x: Math.round(ix),
        y: Math.round(iy),
        value: '',
        color,
        fontSize: Math.round(16 + strokeWidth * 1.4),
      });
      return;
    }

    if (tool === 'counter') {
      e.preventDefault();
      const nextCounter = createDraftShape({
        tool: 'counter',
        x: Math.round(ix),
        y: Math.round(iy),
        color,
        strokeWidth,
        fill,
        counterValue: getNextCounterValue(shapes),
        counterSize: Math.round(11 + strokeWidth * 0.9),
      });
      if (nextCounter) {
        onSelectShape(null);
        onCommitShapes([...shapes, nextCounter]);
      }
      return;
    }

    const draft = createDraftShape({
      tool,
      x: Math.round(ix),
      y: Math.round(iy),
      color,
      strokeWidth,
      fill,
    });
    if (!draft) return;

    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    onSelectShape(null);
    draftShapeRef.current = draft;
    dragRef.current = { kind: 'draw', draft };
    setRenderTick((t) => t + 1);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;

    if (!drag) {
      // Hover cursor feedback in select mode
      if (tool !== 'select') {
        const nextCursor = tool === 'text' ? 'text' : 'crosshair';
        if (hoverCursor !== nextCursor) setHoverCursor(nextCursor);
        return;
      }
      const coords = clientToImageCoords(e.clientX, e.clientY);
      if (!coords) {
        if (hoverCursor !== 'default') setHoverCursor('default');
        return;
      }
      const [rx, ry] = coords;
      if (selectedIndex !== null && shapes[selectedIndex]) {
        const h = hitTestResizeHandle(
          shapes[selectedIndex],
          rx,
          ry,
          Math.max(8, 10 / Math.max(0.25, zoom)),
        );
        if (h) {
          if (hoverCursor !== h.cursor) setHoverCursor(h.cursor);
          return;
        }
      }
      const measureCtx = inkCanvasRef.current?.getContext('2d') ?? null;
      const hitIdx = findTopShapeAt(shapes, rx, ry, measureCtx);
      const nextCursor = hitIdx !== null ? 'move' : 'default';
      if (hoverCursor !== nextCursor) setHoverCursor(nextCursor);
      return;
    }

    if (drag.kind === 'pan') {
      const next = clampPanOffset({
        panX: drag.startPanX + (e.clientX - drag.startClientX),
        panY: drag.startPanY + (e.clientY - drag.startClientY),
        contentWidth: layout.outWidth,
        contentHeight: layout.outHeight,
        zoom,
        viewportWidth: viewportSize?.width ?? 960,
        viewportHeight: viewportSize?.height ?? 600,
      });
      onPanChange(next);
      return;
    }

    const coords = clientToImageCoords(e.clientX, e.clientY);
    if (!coords) return;
    const [ix, iy] = clampToImage(coords[0], coords[1]);

    if (drag.kind === 'draw') {
      const updated = updateDraftShape(drag.draft, ix, iy, e.shiftKey);
      drag.draft = updated;
      draftShapeRef.current = updated;
      paintCanvas();
      return;
    }

    if (drag.kind === 'move') {
      const dx = coords[0] - drag.lastImgX;
      const dy = coords[1] - drag.lastImgY;
      if (Math.abs(dx) < 0.05 && Math.abs(dy) < 0.05) return;
      drag.lastImgX = coords[0];
      drag.lastImgY = coords[1];
      const nextList = [...drag.currentShapes];
      if (nextList[drag.index]) {
        nextList[drag.index] = translateShape(nextList[drag.index], dx, dy);
        drag.currentShapes = nextList;
        drag.moved = true;
        onReplaceShapes(nextList);
      }
      return;
    }

    if (drag.kind === 'resize') {
      const nextList = [...drag.currentShapes];
      if (nextList[drag.index]) {
        nextList[drag.index] = resizeShape(
          nextList[drag.index],
          drag.handleKind,
          ix,
          iy,
          e.shiftKey,
        );
        drag.currentShapes = nextList;
        drag.moved = true;
        onReplaceShapes(nextList);
      }
    }
  };

  const finishPointerDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    dragRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }

    if (drag.kind === 'pan') {
      setIsPanDragging(false);
      return;
    }

    if (drag.kind === 'draw') {
      const finished = drag.draft;
      draftShapeRef.current = null;
      if (isShapeMeaningful(finished)) {
        onCommitShapes([...shapes, finished]);
      } else {
        paintCanvas();
      }
      return;
    }

    if ((drag.kind === 'move' || drag.kind === 'resize') && drag.moved) {
      onCommitShapes(drag.currentShapes, drag.beforeShapes);
    }
  };

  const handleDoubleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (tool !== 'select') return;
    const coords = clientToImageCoords(e.clientX, e.clientY);
    if (!coords) return;
    const measureCtx = inkCanvasRef.current?.getContext('2d') ?? null;
    const hitIdx = findTopShapeAt(shapes, coords[0], coords[1], measureCtx);
    if (hitIdx === null) return;
    const target = shapes[hitIdx];
    if (target.kind === 'text') {
      onSelectShape(null);
      onOpenTextDraft({
        x: target.x,
        y: target.y,
        value: target.text,
        color: target.color,
        fontSize: target.fontSize,
        editingShapeId: target.id,
      });
    }
  };

  const displayCssW = Math.round(layout.outWidth * zoom);
  const displayCssH = Math.round(layout.outHeight * zoom);
  const selectedHandlesCount =
    selectedIndex !== null && shapes[selectedIndex]
      ? getResizeHandles(shapes[selectedIndex]).length
      : 0;

  const textOverlayStyle = useMemo<React.CSSProperties | undefined>(() => {
    if (!textDraft) return undefined;
    const left = (layout.contentX + textDraft.x) * zoom;
    const top = (layout.contentY + textDraft.y) * zoom;
    const maxW = Math.max(120, Math.min(380, (sourceWidth - textDraft.x) * zoom - 8));
    const lines = Math.max(1, textDraft.value.split('\n').length);
    const scaledFont = Math.max(11, textDraft.fontSize * zoom);
    return {
      left: `${Math.round(left)}px`,
      top: `${Math.round(top)}px`,
      width: `${Math.round(maxW)}px`,
      height: `${Math.round(lines * scaledFont * 1.25 + 14)}px`,
      color: textDraft.color,
      fontSize: `${scaledFont}px`,
      fontFamily: ANNOTATION_FONT,
    };
  }, [textDraft, layout.contentX, layout.contentY, zoom, sourceWidth]);

  return (
    <div
      ref={stageRef}
      className={`se-stage${spacePressed ? ' is-panning' : ''}${isPanDragging ? ' is-panning-active' : ''}`}
      style={{ cursor: isPanDragging ? 'grabbing' : spacePressed ? 'grab' : hoverCursor }}
      data-testid="editor-canvas-stage"
      data-selected-handles={selectedHandlesCount}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={finishPointerDrag}
      onPointerCancel={finishPointerDrag}
      onDoubleClick={handleDoubleClick}
    >
      <div
        className={`se-canvas-frame${beautify.enabled ? ' is-beautified' : ''}`}
        style={{
          width: `${displayCssW}px`,
          height: `${displayCssH}px`,
          transform: `translate3d(${Math.round(pan.panX)}px, ${Math.round(pan.panY)}px, 0)`,
        }}
      >
        <canvas
          ref={displayCanvasRef}
          className="se-canvas"
          data-testid="editor-display-canvas"
          style={{ width: `${displayCssW}px`, height: `${displayCssH}px` }}
        />

        {textDraft && (
          <textarea
            ref={textAreaRef}
            className="se-text-overlay"
            data-testid="editor-text-overlay"
            aria-label="Ввод текста аннотации"
            style={textOverlayStyle}
            value={textDraft.value}
            rows={Math.max(1, textDraft.value.split('\n').length)}
            onChange={(e) => onChangeTextDraft(e.target.value)}
            onMouseDown={(e) => e.stopPropagation()}
            onPointerDown={(e) => e.stopPropagation()}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === 'Escape' || (e.key === 'Enter' && (e.ctrlKey || e.metaKey))) {
                e.preventDefault();
                onCommitTextDraft();
              }
            }}
            onBlur={() => onCommitTextDraft()}
          />
        )}
      </div>
    </div>
  );
};
