import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';

export interface ObsidianSliderProps {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  wheelStep?: number;
  /** Allow mouse wheel / trackpad scroll to mutate the slider value (default `true`; set `false` inside scrollable mixers). */
  allowWheel?: boolean;
  /** Allow `Home`/`End` keys to jump to `min`/`max` (default `true`; set `false` on audio sliders so global `Home` hotkeys never slam volume to 0%). */
  allowHomeEnd?: boolean;
  muted?: boolean;
  /** Optional live audio peak level (0..1) rendered as a subtle GPU live energy overlay bar. */
  peak?: number;
  /** Soft magnetic detent stops in value units (default `[0, 50, 100]` when range is `0..100`). */
  magneticDetents?: number[];
  /** Magnetic snap radius in percent of total span (default `2` -> ±2%). */
  detentThresholdPct?: number;
  /** Show subtle notch tick(s) for interior magnetic detents (default `true`). */
  showCenterNotch?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
  /** Optional drag lifecycle callback so callers can suppress incoming IPC echo updates mid-drag. */
  onDragStateChange?: (dragging: boolean) => void;
  /** Optional callback fired whenever an active drag finishes or is aborted cleanly. */
  onDragEnd?: () => void;
  /** Disable fill/thumb CSS transitions (used during initial surface open/hydration to prevent flying thumbs). */
  noTransition?: boolean;
  /** Optional default value restored on double-click (`EXPERIENCE.md` obsidian-slider). */
  defaultValue?: number;
  /** Optional callback fired after double-click reset. */
  onReset?: () => void;
  disabled?: boolean;
  ariaLabel: string;
  className?: string;
}

const DEFAULT_DETENTS: number[] = [0, 50, 100];
export const SLIDER_WHEEL_THRESHOLD_PX = 100;
export const SLIDER_WHEEL_RESET_MS = 350;

function clamp(v: number, lo: number, hi: number): number {
  if (!Number.isFinite(v)) return lo;
  return Math.min(hi, Math.max(lo, v));
}

function quantizeStep(v: number, min: number, max: number, step: number): number {
  if (!Number.isFinite(step) || step <= 0) return clamp(v, min, max);
  const snapped = Math.round((v - min) / step) * step + min;
  // Avoid IEEE-754 trailing decimals when step is fractional (e.g. 0.1)
  const precision = step < 1 ? Math.min(6, Math.ceil(-Math.log10(step))) : 0;
  const rounded = precision > 0 ? Number(snapped.toFixed(precision)) : Math.round(snapped);
  return clamp(rounded, min, max);
}

/** Returns true iff the primary pointer button (`buttons & 1`) is currently held down. */
export function isPrimaryPointerButtonHeld(buttons: number): boolean {
  return (buttons & 1) !== 0;
}

/**
 * Pure decision helper for `pointermove` during an active slider drag.
 * Returns `'abort'` if the primary button is no longer held (`buttons === 0`) or the slider
 * became disabled so a stuck drag NEVER drags volume to 0% on casual hover.
 */
export function evaluateSliderPointerMove(
  isDragging: boolean,
  activePointerId: number | null,
  eventPointerId: number,
  buttons: number,
  disabled: boolean,
): 'move' | 'abort' | 'ignore' {
  if (!isDragging) return 'ignore';
  if (disabled) return 'abort';
  if (activePointerId !== null && eventPointerId !== activePointerId) return 'ignore';
  if (!isPrimaryPointerButtonHeld(buttons)) return 'abort';
  return 'move';
}

export interface SliderWheelAccumInput {
  allowWheel: boolean;
  disabled: boolean;
  deltaY: number;
  deltaMode?: number;
  accumPx: number;
  lastEventMs: number;
  nowMs: number;
}

export interface SliderWheelAccumResult {
  consumed: boolean;
  /** `+1` increments by `wheelStep`, `-1` decrements by `wheelStep`, `0` waits for more delta. */
  stepDir: -1 | 0 | 1;
  nextAccumPx: number;
  nextEventMs: number;
}

/**
 * Accumulates wheel `deltaY` until at least `SLIDER_WHEEL_THRESHOLD_PX` (100px) per step
 * and caps each individual event to at most 1 step so smooth-scroll trackpad/mouse flicks
 * never drain a slider from 100% to 0%.
 */
export function accumulateSliderWheelStep(input: SliderWheelAccumInput): SliderWheelAccumResult {
  const { allowWheel, disabled, deltaY, deltaMode = 0, accumPx, lastEventMs, nowMs } = input;
  if (!allowWheel || disabled || !Number.isFinite(deltaY) || deltaY === 0) {
    return { consumed: false, stepDir: 0, nextAccumPx: accumPx, nextEventMs: lastEventMs };
  }

  const normalizedPx =
    deltaMode === 1 ? deltaY * 40 : deltaMode === 2 ? deltaY * SLIDER_WHEEL_THRESHOLD_PX : deltaY;

  const timedOut = lastEventMs > 0 && nowMs - lastEventMs > SLIDER_WHEEL_RESET_MS;
  const reversed = accumPx !== 0 && Math.sign(accumPx) !== Math.sign(normalizedPx);
  const baseAccum = timedOut || reversed ? 0 : accumPx;
  const sumPx = baseAccum + normalizedPx;

  if (Math.abs(sumPx) < SLIDER_WHEEL_THRESHOLD_PX) {
    return { consumed: true, stepDir: 0, nextAccumPx: sumPx, nextEventMs: nowMs };
  }

  // Negative deltaY scrolls up (increase); positive deltaY scrolls down (decrease).
  const stepDir: -1 | 1 = sumPx < 0 ? 1 : -1;
  // Discrete wheel notches (>= 100px) reset cleanly to 0; fractional trackpad ticks keep small remainder (< 100px).
  const remainder =
    Math.abs(normalizedPx) >= SLIDER_WHEEL_THRESHOLD_PX
      ? 0
      : sumPx - Math.sign(sumPx) * SLIDER_WHEEL_THRESHOLD_PX;
  const clampedRemainder =
    Math.abs(remainder) >= SLIDER_WHEEL_THRESHOLD_PX ? 0 : remainder;

  return {
    consumed: true,
    stepDir,
    nextAccumPx: clampedRemainder,
    nextEventMs: nowMs,
  };
}

export interface SliderKeyActionInput {
  key: string;
  shiftKey?: boolean;
  disabled: boolean;
  allowHomeEnd: boolean;
  clampedValue: number;
  min: number;
  max: number;
  step: number;
}

export function resolveSliderKeyValue(input: SliderKeyActionInput): number | null {
  const { key, shiftKey = false, disabled, allowHomeEnd, clampedValue, min, max, step } = input;
  if (disabled) return null;
  const span = Math.max(1e-6, max - min);
  const fineStep = shiftKey ? step * 5 : step;
  const pageStep = Math.max(step, Math.round(span * 0.1));

  switch (key) {
    case 'ArrowRight':
    case 'ArrowUp':
      return quantizeStep(clampedValue + fineStep, min, max, step);
    case 'ArrowLeft':
    case 'ArrowDown':
      return quantizeStep(clampedValue - fineStep, min, max, step);
    case 'PageUp':
      return quantizeStep(clampedValue + pageStep, min, max, step);
    case 'PageDown':
      return quantizeStep(clampedValue - pageStep, min, max, step);
    case 'Home':
      return allowHomeEnd ? min : null;
    case 'End':
      return allowHomeEnd ? max : null;
    default:
      return null;
  }
}

export interface SliderDragSessionCallbacks {
  onCommit: (value: number) => void;
  onDragStateChange: (dragging: boolean) => void;
  onDragEnd: () => void;
  onReleaseCapture: (pointerId: number | null) => void;
  onDetachWindowListeners: () => void;
  onUiEnd: () => void;
}

/**
 * Synchronous ref-backed drag lifecycle controller shared by `ObsidianSlider` and unit tests.
 * Prevents stale React state from ever leaving `dragging` stuck true across rapid pointerdown+up,
 * lost pointer capture, window blur, document visibility hide, or buttons === 0 hover.
 */
export class ObsidianSliderDragController {
  dragging = false;
  activePointerId: number | null = null;
  lastEmitted: number;

  constructor(initialValue: number) {
    this.lastEmitted = initialValue;
  }

  start(pointerId: number, initialValue: number): void {
    this.dragging = true;
    this.activePointerId = pointerId;
    this.lastEmitted = initialValue;
  }

  /** Finishes a normal pointerup drag and commits `lastEmitted`. Returns true iff an active drag ended. */
  finish(pointerId: number, cb: SliderDragSessionCallbacks): boolean {
    if (!this.dragging) return false;
    if (this.activePointerId !== null && pointerId !== this.activePointerId) return false;
    const pid = this.activePointerId;
    this.dragging = false;
    this.activePointerId = null;
    cb.onDetachWindowListeners();
    cb.onReleaseCapture(pid);
    cb.onUiEnd();
    cb.onCommit(this.lastEmitted);
    cb.onDragStateChange(false);
    cb.onDragEnd();
    return true;
  }

  /**
   * Unconditionally aborts an active drag (e.g. `buttons === 0`, `lostpointercapture`, `blur`,
   * `visibilitychange`, `pointercancel`, unmount) WITHOUT emitting `onChange` or `onCommit`.
   */
  abort(cb: SliderDragSessionCallbacks, pointerId?: number): boolean {
    if (!this.dragging) return false;
    if (
      typeof pointerId === 'number' &&
      this.activePointerId !== null &&
      pointerId !== this.activePointerId
    ) {
      return false;
    }
    const pid = this.activePointerId;
    this.dragging = false;
    this.activePointerId = null;
    cb.onDetachWindowListeners();
    cb.onReleaseCapture(pid);
    cb.onUiEnd();
    cb.onDragStateChange(false);
    cb.onDragEnd();
    return true;
  }
}

export const ObsidianSlider: React.FC<ObsidianSliderProps> = ({
  value,
  min = 0,
  max = 100,
  step = 1,
  wheelStep = 4,
  allowWheel = true,
  allowHomeEnd = true,
  muted = false,
  peak,
  magneticDetents,
  detentThresholdPct = 2,
  showCenterNotch = true,
  onChange,
  onCommit,
  onDragStateChange,
  onDragEnd,
  noTransition = false,
  defaultValue,
  onReset,
  disabled = false,
  ariaLabel,
  className = '',
}) => {
  const span = Math.max(1e-6, max - min);
  const clampedValue = clamp(value, min, max);
  // Preserve stored level visually when muted (rendered in dimmed danger tint via CSS)
  const pct = clamp((clampedValue - min) / span, 0, 1);
  const peakNorm = typeof peak === 'number' && Number.isFinite(peak) ? clamp(peak, 0, 1) : null;

  const detents = useMemo<number[]>(() => {
    if (magneticDetents !== undefined) return magneticDetents;
    if (min === 0 && max === 100) return DEFAULT_DETENTS;
    return [min, min + span / 2, max];
  }, [magneticDetents, min, max, span]);

  const interiorNotchPcts = useMemo<number[]>(() => {
    if (!showCenterNotch || detents.length === 0) return [];
    return detents
      .filter((d) => d > min && d < max)
      .map((d) => clamp((d - min) / span, 0, 1));
  }, [showCenterNotch, detents, min, max, span]);

  const rootRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const dragRectRef = useRef<DOMRect | null>(null);
  const draggingRef = useRef(false);
  const activePointerIdRef = useRef<number | null>(null);
  const lastEmittedRef = useRef<number>(clampedValue);
  const dragCtrlRef = useRef<ObsidianSliderDragController | null>(null);
  if (!dragCtrlRef.current) {
    dragCtrlRef.current = new ObsidianSliderDragController(clampedValue);
  }
  const wheelAccumPxRef = useRef(0);
  const wheelLastMsRef = useRef(0);
  const dragListenersCleanupRef = useRef<(() => void) | null>(null);
  const callbacksRef = useRef({
    onChange,
    onCommit,
    onDragStateChange,
    onDragEnd,
  });
  callbacksRef.current = {
    onChange,
    onCommit,
    onDragStateChange,
    onDragEnd,
  };
  const wheelStateRef = useRef({
    allowWheel,
    disabled,
    wheelStep,
    clampedValue,
    min,
    max,
    step,
    muted,
    onChange,
    onCommit,
  });
  wheelStateRef.current = {
    allowWheel,
    disabled,
    wheelStep,
    clampedValue,
    min,
    max,
    step,
    muted,
    onChange,
    onCommit,
  };

  useEffect(() => {
    const el = rootRef.current;
    if (!el || !allowWheel) return;
    const onNativeWheel = (e: WheelEvent) => {
      const s = wheelStateRef.current;
      const nowMs = typeof performance !== 'undefined' ? performance.now() : Date.now();
      const acc = accumulateSliderWheelStep({
        allowWheel: s.allowWheel,
        disabled: s.disabled,
        deltaY: e.deltaY,
        deltaMode: e.deltaMode,
        accumPx: wheelAccumPxRef.current,
        lastEventMs: wheelLastMsRef.current,
        nowMs,
      });
      wheelAccumPxRef.current = acc.nextAccumPx;
      wheelLastMsRef.current = acc.nextEventMs;
      if (!acc.consumed) return;
      e.preventDefault();
      e.stopPropagation();
      if (acc.stepDir === 0) return;
      const delta = acc.stepDir * s.wheelStep;
      const next = quantizeStep(s.clampedValue + delta, s.min, s.max, s.step);
      if (next !== s.clampedValue || s.muted) {
        lastEmittedRef.current = next;
        if (dragCtrlRef.current) dragCtrlRef.current.lastEmitted = next;
        s.onChange(next);
        s.onCommit?.(next);
      }
    };
    el.addEventListener('wheel', onNativeWheel, { passive: false });
    return () => {
      el.removeEventListener('wheel', onNativeWheel);
    };
  }, [allowWheel]);

  const [dragging, setDragging] = useState(false);
  const [detentHit, setDetentHit] = useState(false);

  const detachDragWindowListeners = useCallback(() => {
    const fn = dragListenersCleanupRef.current;
    dragListenersCleanupRef.current = null;
    fn?.();
  }, []);

  const releaseCaptureSafe = useCallback((pointerId: number | null) => {
    const el = rootRef.current;
    if (!el || pointerId === null) return;
    try {
      if (el.hasPointerCapture?.(pointerId)) {
        el.releasePointerCapture(pointerId);
      }
    } catch {
      // Safe no-op in non-capturing environments
    }
  }, []);

  const resolveFromClientX = useCallback(
    (clientX: number, rect: DOMRect, applyMagnet: boolean): { next: number; snappedDetent: boolean } => {
      if (rect.width <= 0) {
        return { next: clampedValue, snappedDetent: false };
      }
      const ratio = clamp((clientX - rect.left) / rect.width, 0, 1);
      const raw = min + ratio * span;

      if (applyMagnet && detents.length > 0 && detentThresholdPct > 0) {
        const thresholdVal = (detentThresholdPct / 100) * span;
        for (const stop of detents) {
          if (Math.abs(raw - stop) <= thresholdVal) {
            return { next: clamp(stop, min, max), snappedDetent: true };
          }
        }
      }

      return { next: quantizeStep(raw, min, max, step), snappedDetent: false };
    },
    [clampedValue, min, max, span, detents, detentThresholdPct, step],
  );

  // Normal pointerup completion (commits lastEmitted before releasing drag state)
  const finishDrag = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      const ctrl = dragCtrlRef.current;
      if (!ctrl || !draggingRef.current) return;
      if (activePointerIdRef.current !== null && e.pointerId !== activePointerIdRef.current) return;

      ctrl.lastEmitted = lastEmittedRef.current;
      const ended = ctrl.finish(e.pointerId, {
        onDetachWindowListeners: detachDragWindowListeners,
        onReleaseCapture: releaseCaptureSafe,
        onUiEnd: () => {
          draggingRef.current = false;
          activePointerIdRef.current = null;
          dragRectRef.current = null;
          setDragging(false);
          setDetentHit(false);
        },
        onCommit: () => {
          onCommit?.(lastEmittedRef.current);
        },
        onDragStateChange: () => {
          onDragStateChange?.(false);
        },
        onDragEnd: () => {
          onDragEnd?.();
        },
      });
      if (!ended) return;
    },
    [detachDragWindowListeners, releaseCaptureSafe, onCommit, onDragStateChange, onDragEnd],
  );

  // Unconditional abort without emitting value changes (buttons === 0, lostpointercapture, blur, visibilitychange, unmount)
  const abortDrag = useCallback(
    (pointerId?: number) => {
      const ctrl = dragCtrlRef.current;
      if (!ctrl || !draggingRef.current) return;
      ctrl.abort(
        {
          onDetachWindowListeners: detachDragWindowListeners,
          onReleaseCapture: releaseCaptureSafe,
          onUiEnd: () => {
            draggingRef.current = false;
            activePointerIdRef.current = null;
            dragRectRef.current = null;
            setDragging(false);
            setDetentHit(false);
          },
          onCommit: () => {
            // Aborted drags NEVER emit value commits
          },
          onDragStateChange: (nextDragging) => {
            callbacksRef.current.onDragStateChange?.(nextDragging);
          },
          onDragEnd: () => {
            callbacksRef.current.onDragEnd?.();
          },
        },
        pointerId,
      );
    },
    [detachDragWindowListeners, releaseCaptureSafe],
  );

  // Abort any active drag if the slider becomes disabled or unmounts mid-drag
  useEffect(() => {
    if (disabled && draggingRef.current) {
      abortDrag();
    }
  }, [disabled, abortDrag]);

  useEffect(() => {
    return () => {
      abortDrag();
    };
  }, [abortDrag]);

  const attachDragWindowListeners = useCallback(() => {
    detachDragWindowListeners();
    if (typeof window === 'undefined' || typeof document === 'undefined') return;
    const onWindowBlur = () => abortDrag();
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden' || document.hidden) {
        abortDrag();
      }
    };
    window.addEventListener('blur', onWindowBlur);
    document.addEventListener('visibilitychange', onVisibilityChange);
    dragListenersCleanupRef.current = () => {
      window.removeEventListener('blur', onWindowBlur);
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [detachDragWindowListeners, abortDrag]);

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (disabled || e.button !== 0) return;
    const track = trackRef.current;
    if (!track) return;

    e.preventDefault();
    e.currentTarget.focus({ preventScroll: true });
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // Ignore synthetic events in tests without active pointer IDs
    }

    const rect = track.getBoundingClientRect();
    const { next, snappedDetent } = resolveFromClientX(e.clientX, rect, true);
    dragRectRef.current = rect;
    activePointerIdRef.current = e.pointerId;
    draggingRef.current = true;
    lastEmittedRef.current = next;
    dragCtrlRef.current?.start(e.pointerId, next);
    attachDragWindowListeners();
    setDragging(true);
    setDetentHit(snappedDetent);
    onDragStateChange?.(true);
    onChange(next);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const decision = evaluateSliderPointerMove(
      draggingRef.current,
      activePointerIdRef.current,
      e.pointerId,
      e.buttons,
      disabled,
    );
    if (decision === 'ignore') return;
    if (decision === 'abort') {
      abortDrag(e.pointerId);
      return;
    }

    const rect = dragRectRef.current ?? trackRef.current?.getBoundingClientRect();
    if (!rect) return;

    const { next, snappedDetent } = resolveFromClientX(e.clientX, rect, true);
    setDetentHit(snappedDetent);
    if (next !== lastEmittedRef.current) {
      lastEmittedRef.current = next;
      if (dragCtrlRef.current) dragCtrlRef.current.lastEmitted = next;
      onChange(next);
    }
  };

  const handlePointerCancelOrLostCapture = (e: React.PointerEvent<HTMLDivElement>) => {
    abortDrag(e.pointerId);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const next = resolveSliderKeyValue({
      key: e.key,
      shiftKey: e.shiftKey,
      disabled,
      allowHomeEnd,
      clampedValue,
      min,
      max,
      step,
    });
    if (next === null) return;

    e.preventDefault();
    lastEmittedRef.current = next;
    if (dragCtrlRef.current) dragCtrlRef.current.lastEmitted = next;
    onChange(next);
    onCommit?.(next);
  };

  const handleDoubleClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (disabled) return;
    if (typeof defaultValue !== 'number' && !onReset) return;
    e.preventDefault();
    if (onReset) {
      onReset();
      return;
    }
    if (typeof defaultValue === 'number') {
      const target = quantizeStep(clamp(defaultValue, min, max), min, max, step);
      lastEmittedRef.current = target;
      if (dragCtrlRef.current) dragCtrlRef.current.lastEmitted = target;
      onChange(target);
      onCommit?.(target);
    }
  };

  const rootCls = className ? `obs-slider ${className}` : 'obs-slider';

  const effectivePeak = muted ? 0 : (peakNorm ?? 0);
  const hasActivePeak = !muted && peakNorm !== null && peakNorm > 0.005;

  return (
    <div
      ref={rootRef}
      role="slider"
      tabIndex={disabled ? -1 : 0}
      aria-label={ariaLabel}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={clampedValue}
      aria-disabled={disabled || undefined}
      data-dragging={dragging ? 'true' : 'false'}
      data-no-transition={noTransition ? 'true' : 'false'}
      data-muted={muted ? 'true' : 'false'}
      data-detent={detentHit ? 'true' : 'false'}
      data-disabled={disabled ? 'true' : 'false'}
      data-has-peak={hasActivePeak ? 'true' : 'false'}
      className={rootCls}
      style={
        {
          ['--slider-pct' as string]: pct,
          ['--slider-peak' as string]: effectivePeak,
        } as React.CSSProperties
      }
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={finishDrag}
      onPointerCancel={handlePointerCancelOrLostCapture}
      onLostPointerCapture={handlePointerCancelOrLostCapture}
      onDoubleClick={handleDoubleClick}
      onKeyDown={handleKeyDown}
    >
      <div ref={trackRef} className="obs-slider-track-wrap">
        <div className="obs-slider-track">
          <div className="obs-slider-fill" aria-hidden="true" />
          {peakNorm !== null && <div className="obs-slider-peak" aria-hidden="true" />}
        </div>
        {interiorNotchPcts.map((notchPct, idx) => (
          <span
            key={idx}
            className="obs-slider-notch"
            aria-hidden="true"
            style={{ left: `${notchPct * 100}%` }}
          />
        ))}
        <div className="obs-slider-thumb-rail" aria-hidden="true">
          <span className="obs-slider-thumb" />
        </div>
      </div>
    </div>
  );
};
