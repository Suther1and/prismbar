import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import {
  accumulateSliderWheelStep,
  evaluateSliderPointerMove,
  isPrimaryPointerButtonHeld,
  ObsidianSlider,
  ObsidianSliderDragController,
  resolveSliderKeyValue,
  SLIDER_WHEEL_RESET_MS,
  SLIDER_WHEEL_THRESHOLD_PX,
  type SliderDragSessionCallbacks,
} from './ObsidianSlider';
import {
  consumeSuppressedClick,
  hasExceededHorizontalReorderThreshold,
  isPointerOutsideRect,
  TASKBAR_REORDER_DRAG_THRESHOLD_PX,
} from './TaskbarView';
import {
  consumeTrayPinSuppressedClick,
  hasExceededTrayPinDragThreshold,
  TRAY_PIN_DRAG_THRESHOLD_PX,
} from './TrayPins';
import flyoutViewSrc from './FlyoutView.tsx?raw';
import obsidianSliderSrc from './ObsidianSlider.tsx?raw';
import startSpacesSrc from './start/StartSpaces.tsx?raw';
import taskbarViewSrc from './TaskbarView.tsx?raw';
import trayPinsSrc from './TrayPins.tsx?raw';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

function makeCallbacks() {
  const order: string[] = [];
  const cb: SliderDragSessionCallbacks = {
    onCommit: vi.fn((v: number) => order.push(`commit:${v}`)),
    onDragStateChange: vi.fn((d: boolean) => order.push(`drag:${d}`)),
    onDragEnd: vi.fn(() => order.push('dragEnd')),
    onReleaseCapture: vi.fn((pid: number | null) => order.push(`release:${pid}`)),
    onDetachWindowListeners: vi.fn(() => order.push('detach')),
    onUiEnd: vi.fn(() => order.push('uiEnd')),
  };
  return { cb, order };
}

describe('ObsidianSlider stuck-drag, wheel, and keyboard safeguards (c66db8a3)', () => {
  it('detects primary pointer button bit and aborts hover pointermove when buttons === 0', () => {
    expect(isPrimaryPointerButtonHeld(1)).toBe(true);
    expect(isPrimaryPointerButtonHeld(3)).toBe(true);
    expect(isPrimaryPointerButtonHeld(0)).toBe(false);
    expect(isPrimaryPointerButtonHeld(2)).toBe(false);

    // Active drag with primary button held -> continue dragging
    expect(evaluateSliderPointerMove(true, 1, 1, 1, false)).toBe('move');
    // Stuck drag where mouse button was released outside window -> abort without emitting value
    expect(evaluateSliderPointerMove(true, 1, 1, 0, false)).toBe('abort');
    // Only right-button held (buttons === 2) -> abort
    expect(evaluateSliderPointerMove(true, 1, 1, 2, false)).toBe('abort');
    // Disabled mid-drag -> abort
    expect(evaluateSliderPointerMove(true, 1, 1, 1, true)).toBe('abort');
    // Unrelated pointerId or idle slider -> ignore
    expect(evaluateSliderPointerMove(true, 1, 2, 0, false)).toBe('ignore');
    expect(evaluateSliderPointerMove(false, null, 1, 0, false)).toBe('ignore');
  });

  it('ends synchronous pointerdown+pointerup cleanly without stale React state and ignores trailing lostpointercapture', () => {
    const ctrl = new ObsidianSliderDragController(70);
    const { cb, order } = makeCallbacks();

    // Rapid pointerdown -> pointerup before React commits dragging state
    ctrl.start(1, 55);
    expect(ctrl.dragging).toBe(true);
    expect(ctrl.activePointerId).toBe(1);

    const finished = ctrl.finish(1, cb);
    expect(finished).toBe(true);
    expect(ctrl.dragging).toBe(false);
    expect(ctrl.activePointerId).toBe(null);
    // Commit MUST fire before releasing drag state so echo locks stay consistent
    expect(order).toEqual(['detach', 'release:1', 'uiEnd', 'commit:55', 'drag:false', 'dragEnd']);

    // Subsequent lostpointercapture fired by releasePointerCapture MUST be an idempotent no-op
    expect(ctrl.abort(cb, 1)).toBe(false);
    expect(cb.onDragEnd).toHaveBeenCalledTimes(1);
    expect(cb.onCommit).toHaveBeenCalledTimes(1);
  });

  it('aborts stuck drags on buttons===0 / lostpointercapture / blur / visibilitychange without emitting onCommit', () => {
    const ctrl = new ObsidianSliderDragController(80);
    const { cb, order } = makeCallbacks();

    ctrl.start(1, 80);
    // Unconditional abort (window blur / visibilitychange hidden)
    const aborted = ctrl.abort(cb);
    expect(aborted).toBe(true);
    expect(ctrl.dragging).toBe(false);
    expect(ctrl.activePointerId).toBe(null);
    expect(cb.onCommit).not.toHaveBeenCalled();
    expect(cb.onDragStateChange).toHaveBeenCalledWith(false);
    expect(cb.onDragEnd).toHaveBeenCalledTimes(1);
    expect(order).toEqual(['detach', 'release:1', 'uiEnd', 'drag:false', 'dragEnd']);

    // Pointer-scoped abort (lostpointercapture / pointercancel) ignores other pointer IDs
    const ctrl2 = new ObsidianSliderDragController(65);
    const second = makeCallbacks();
    ctrl2.start(7, 65);
    expect(ctrl2.abort(second.cb, 99)).toBe(false);
    expect(ctrl2.dragging).toBe(true);
    expect(ctrl2.abort(second.cb, 7)).toBe(true);
    expect(ctrl2.dragging).toBe(false);
    expect(second.cb.onCommit).not.toHaveBeenCalled();
    expect(second.cb.onDragEnd).toHaveBeenCalledTimes(1);
  });

  it('ignores wheel completely when allowWheel is false and accumulates >= 100px per step when true', () => {
    expect(SLIDER_WHEEL_THRESHOLD_PX).toBe(100);

    // Scrollable audio mixer: allowWheel={false} must never consume or mutate value
    const blocked = accumulateSliderWheelStep({
      allowWheel: false,
      disabled: false,
      deltaY: 120,
      accumPx: 0,
      lastEventMs: 0,
      nowMs: 1000,
    });
    expect(blocked).toEqual({ consumed: false, stepDir: 0, nextAccumPx: 0, nextEventMs: 0 });

    // Smooth trackpad flick: 4 small ticks of 20px (= 80px) must NOT emit a step yet
    let accum = 0;
    let lastMs = 0;
    for (let i = 0; i < 4; i++) {
      const r = accumulateSliderWheelStep({
        allowWheel: true,
        disabled: false,
        deltaY: 20,
        accumPx: accum,
        lastEventMs: lastMs,
        nowMs: 1000 + i * 16,
      });
      expect(r.consumed).toBe(true);
      expect(r.stepDir).toBe(0);
      accum = r.nextAccumPx;
      lastMs = r.nextEventMs;
    }
    expect(accum).toBe(80);

    // 5th tick (+25px -> 105px >= 100px) emits exactly 1 decrement step with 5px remainder
    const fifth = accumulateSliderWheelStep({
      allowWheel: true,
      disabled: false,
      deltaY: 25,
      accumPx: accum,
      lastEventMs: lastMs,
      nowMs: 1080,
    });
    expect(fifth.stepDir).toBe(-1);
    expect(fifth.nextAccumPx).toBe(5);

    // Giant single smooth-scroll flick (deltaY = 800px) caps to a single step and resets remainder
    const giant = accumulateSliderWheelStep({
      allowWheel: true,
      disabled: false,
      deltaY: 800,
      accumPx: 0,
      lastEventMs: 0,
      nowMs: 2000,
    });
    expect(giant.stepDir).toBe(-1);
    expect(giant.nextAccumPx).toBe(0);

    // Direction reversal resets prior accumulator before applying opposite delta
    const reversed = accumulateSliderWheelStep({
      allowWheel: true,
      disabled: false,
      deltaY: -40,
      accumPx: 85,
      lastEventMs: 2010,
      nowMs: 2020,
    });
    expect(reversed.stepDir).toBe(0);
    expect(reversed.nextAccumPx).toBe(-40);

    // Idle timeout (> 350ms) resets stale accumulator
    const timedOut = accumulateSliderWheelStep({
      allowWheel: true,
      disabled: false,
      deltaY: 30,
      accumPx: 90,
      lastEventMs: 2000,
      nowMs: 2000 + SLIDER_WHEEL_RESET_MS + 50,
    });
    expect(timedOut.stepDir).toBe(0);
    expect(timedOut.nextAccumPx).toBe(30);

    // Line-mode wheel notch (deltaMode = 1, deltaY = -3 lines -> -120px) increments by 1 step
    const lineMode = accumulateSliderWheelStep({
      allowWheel: true,
      disabled: false,
      deltaY: -3,
      deltaMode: 1,
      accumPx: 0,
      lastEventMs: 0,
      nowMs: 3000,
    });
    expect(lineMode.stepDir).toBe(1);
    expect(lineMode.nextAccumPx).toBe(0);
  });

  it('blocks Home/End when allowHomeEnd is false while keeping Arrow and Page keys working', () => {
    expect(
      resolveSliderKeyValue({
        key: 'Home',
        disabled: false,
        allowHomeEnd: false,
        clampedValue: 64,
        min: 0,
        max: 100,
        step: 1,
      }),
    ).toBeNull();
    expect(
      resolveSliderKeyValue({
        key: 'End',
        disabled: false,
        allowHomeEnd: false,
        clampedValue: 64,
        min: 0,
        max: 100,
        step: 1,
      }),
    ).toBeNull();
    expect(
      resolveSliderKeyValue({
        key: 'ArrowUp',
        disabled: false,
        allowHomeEnd: false,
        clampedValue: 64,
        min: 0,
        max: 100,
        step: 1,
      }),
    ).toBe(65);
    expect(
      resolveSliderKeyValue({
        key: 'Home',
        disabled: false,
        allowHomeEnd: true,
        clampedValue: 64,
        min: 0,
        max: 100,
        step: 1,
      }),
    ).toBe(0);
    expect(
      resolveSliderKeyValue({
        key: 'End',
        disabled: false,
        allowHomeEnd: true,
        clampedValue: 64,
        min: 0,
        max: 100,
        step: 1,
      }),
    ).toBe(100);
  });

  it('renders ObsidianSlider cleanly and wires all audio mixer & media-source guards across Flyout and Start', async () => {
    const tokensCssSrc = await readTextAsset('../styles/tokens.css');
    const html = renderToStaticMarkup(
      createElement(ObsidianSlider, {
        value: 72,
        allowWheel: false,
        allowHomeEnd: false,
        ariaLabel: 'Громкость Яндекс Музыка',
        onChange: () => {},
      }),
    );
    expect(html).toContain('role="slider"');
    expect(html).toContain('aria-valuenow="72"');
    expect(html).toContain('data-dragging="false"');

    // ObsidianSlider wires lostpointercapture + window blur + document visibilitychange
    expect(obsidianSliderSrc).toContain('onLostPointerCapture={handlePointerCancelOrLostCapture}');
    expect(obsidianSliderSrc).toContain("window.addEventListener('blur'");
    expect(obsidianSliderSrc).toContain("document.addEventListener('visibilitychange'");

    // FlyoutView & StartSpaces disable wheel & Home/End on audio sliders, guard null audio, blur on hide, and wire ignoreMediaApp
    expect(flyoutViewSrc).toContain('allowWheel={false}');
    expect(flyoutViewSrc).toContain('allowHomeEnd={false}');
    expect(flyoutViewSrc).toContain('if (!audio) return;');
    expect(flyoutViewSrc).toContain('blurFocusedSlider()');
    expect(flyoutViewSrc).toContain("onEvent<WindowVisibilityEvent>('window-visibility'");
    expect(flyoutViewSrc).toContain('ignoreMediaApp(');
    expect(flyoutViewSrc).toContain('Скрыть источник');
    // MEDIUM-1 / VISUAL DEFECT-1 / LOW-5: sessionId separate from appId, 216px width override + 18px viewportMargin, scrub allowWheel=false
    expect(flyoutViewSrc).toContain('dismissMediaSession(activeMediaCtx.sessionId || media?.activeSessionId)');
    expect(flyoutViewSrc).toContain('style={{ zIndex: 96, width: 216, minWidth: 216 }}');
    expect(flyoutViewSrc).toContain('viewportMargin={18}');
    expect(flyoutViewSrc).toMatch(/className="media-scrub-slider"[\s\S]*?allowWheel=\{false\}/);
    // VISUAL DEFECT-2: .ic10 defined so Flyout media close icon renders crisply at 10x10
    expect(tokensCssSrc).toContain('.ic10 { width: 10px; height: 10px; display: block; flex-shrink: 0; }');

    expect(startSpacesSrc).toContain('allowWheel={false}');
    expect(startSpacesSrc).toContain('allowHomeEnd={false}');
    expect(startSpacesSrc).toContain('blurFocusedSlider()');
    expect(startSpacesSrc).toContain("onEvent<WindowVisibilityEvent>('window-visibility'");
    expect(startSpacesSrc).toContain('ignoreMediaApp(');
    expect(startSpacesSrc).toContain('Скрыть источник');
    // MEDIUM-1 / LOW-3 / VISUAL DEFECT-1: sessionId for dismiss, stripped #N suffix for ignoreMediaApp, 216px menu width
    expect(startSpacesSrc).toContain('const targetSessionId = activeMediaCtx.sessionId || media?.activeSessionId;');
    expect(startSpacesSrc).toContain(".replace(/#\\d+$/, '')");
    expect(startSpacesSrc).toContain('style={{ zIndex: 96, width: 216, minWidth: 216 }}');
  });
});

describe('Taskbar & TrayPins drag threshold, click-suppression, and RMB hygiene (145ff4bb, c2016a4e.#8)', () => {
  it('requires horizontal |dx| >= 10px with horizontal intent for Taskbar reorder drag', () => {
    expect(TASKBAR_REORDER_DRAG_THRESHOLD_PX).toBe(10);
    // Small mouse slip during normal click must NOT enter drag mode
    expect(hasExceededHorizontalReorderThreshold(100, 20, 106, 20)).toBe(false);
    expect(hasExceededHorizontalReorderThreshold(100, 20, 109, 20)).toBe(false);
    // Vertical or equal-diagonal motion must NOT trigger horizontal reorder
    expect(hasExceededHorizontalReorderThreshold(100, 20, 110, 30)).toBe(false);
    expect(hasExceededHorizontalReorderThreshold(100, 20, 112, 36)).toBe(false);
    // Clear horizontal reorder drag activates
    expect(hasExceededHorizontalReorderThreshold(100, 20, 110, 22)).toBe(true);
    expect(hasExceededHorizontalReorderThreshold(100, 20, 88, 24)).toBe(true);
  });

  it('requires horizontal >= 10px or upward pull off taskbar for TrayPins drag', () => {
    expect(TRAY_PIN_DRAG_THRESHOLD_PX).toBe(10);
    expect(hasExceededTrayPinDragThreshold(200, 20, 207, 20)).toBe(false);
    expect(hasExceededTrayPinDragThreshold(200, 20, 210, 31)).toBe(false);
    // Horizontal reorder across tray pins
    expect(hasExceededTrayPinDragThreshold(200, 20, 212, 22)).toBe(true);
    // Pulling icon upward off top of taskbar (curY < 0 and dy >= 10) to unpin
    expect(hasExceededTrayPinDragThreshold(200, 16, 201, -4)).toBe(true);
    // Slight upward motion still inside taskbar (curY >= 0) does NOT drag
    expect(hasExceededTrayPinDragThreshold(200, 24, 201, 10)).toBe(false);
  });

  it('consumes at most one synthetic click after a real drag and clears suppression immediately', () => {
    const first = consumeSuppressedClick(1240, 1010);
    expect(first).toEqual({ suppressed: true, nextUntil: 0 });
    // Immediate follow-up user click 30ms later is NEVER eaten
    const second = consumeSuppressedClick(first.nextUntil, 1040);
    expect(second).toEqual({ suppressed: false, nextUntil: 0 });
    // Expired suppression window does not suppress
    expect(consumeSuppressedClick(1240, 1250)).toEqual({ suppressed: false, nextUntil: 0 });

    const trayFirst = consumeTrayPinSuppressedClick(2240, 2020);
    expect(trayFirst).toEqual({ suppressed: true, nextUntil: 0 });
    expect(consumeTrayPinSuppressedClick(trayFirst.nextUntil, 2050)).toEqual({
      suppressed: false,
      nextUntil: 0,
    });
  });

  it('tracks pointer leaving source rect and closes unrelated flyouts on TrayPins RMB', () => {
    const rect = { left: 100, right: 144, top: 4, bottom: 44 };
    expect(isPointerOutsideRect(120, 24, rect)).toBe(false);
    expect(isPointerOutsideRect(145, 24, rect)).toBe(true);
    expect(isPointerOutsideRect(99, 24, rect)).toBe(true);
    expect(isPointerOutsideRect(120, -1, rect)).toBe(true);

    // TaskbarView only suppresses click if targetId or movedOutOfSource, and aborts on buttons===0 BEFORE drag threshold
    expect(taskbarViewSrc).toContain('if (targetId || movedOutOfSource)');
    expect(taskbarViewSrc.indexOf('if ((ev.buttons & 1) === 0)')).toBeLessThan(
      taskbarViewSrc.indexOf('if (!hasExceededHorizontalReorderThreshold('),
    );
    // TrayPins aborts on buttons===0 BEFORE drag threshold, avoids pre-emptive dismissOverlays()
    // flicker before native menu, and never opens a PrismBar fallback tray context menu.
    expect(trayPinsSrc.indexOf('if ((ev.buttons & 1) === 0)')).toBeLessThan(
      trayPinsSrc.indexOf('if (!hasExceededTrayPinDragThreshold('),
    );
    expect(trayPinsSrc).not.toContain('await dismissOverlays();');
    expect(trayPinsSrc).toContain('openTrayAppNativeMenu(');
    expect(trayPinsSrc).not.toContain('forceOwnMenu');
    expect(trayPinsSrc).not.toContain('onOpenSheet');
    // Flyout & StartSpaces clear pending 36ms audio throttle timers on hide and slider drag abort
    expect(flyoutViewSrc).toContain('clearPendingAudioThrottle(');
    expect(startSpacesSrc).toContain('clearPendingAudioThrottle(');
    // Tray overflow (`^`) RMB keeps the tray window open beneath the native menu (no close/reopen flicker),
    // passes exact local icon rect for Shell_NotifyIconGetRect, and NEVER renders a fallback PrismBar menu.
    expect(flyoutViewSrc).not.toContain('openFallbackSheet');
    expect(flyoutViewSrc).not.toContain('tray-ctx-overlay');
    expect(flyoutViewSrc).toContain('iconLocalRect');
    expect(flyoutViewSrc).toContain("req.kind === 'tray'");
    expect(flyoutViewSrc).toContain('triggerNativeTrayMenu(t, e.currentTarget)');
  });
});
