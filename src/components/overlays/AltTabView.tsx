import React, { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  alttabCancel,
  alttabCloseWindow,
  alttabCommit,
  alttabSelect,
  fetchIconsBatch,
  getAltTabState,
  isTauri,
  subscribeWindowEvents,
  syncAltTabThumbnails,
  type AltTabSessionPayload,
  type AltTabThumbSlot,
  type AltTabThumbSyncResult,
  type AltTabWindowItem,
} from '../../lib/ipc';
import {
  clipRectToViewport,
  computeAltTabColumns,
  computeSvgCutoutHoles,
  createBrowserPreviewAltTabSession,
  getFallbackInitials,
  navigateAltTabGrid,
  removeAltTabItem,
  stepAltTabSelection,
  stepAltTabWheel,
  type AltTabDirection,
  type LocalRect,
  type SvgCutoutHole,
} from '../../lib/altTabLogic';
import { CloseWindowIcon } from '../Icons';

export interface AltTabViewProps {
  /** Optional deterministic session override (used in tests and story verification). */
  initialSession?: AltTabSessionPayload;
}

interface MeasuredBoxRect extends LocalRect {
  hwnd: number;
}

interface MeasuredRadii {
  shell: number;
  card: number;
  thumb: number;
}

function readComputedPx(styles: CSSStyleDeclaration, name: string, fallback: number): number {
  const raw = styles.getPropertyValue(name).trim();
  const parsed = Number.parseFloat(raw);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : fallback;
}

function readActiveRadii(): MeasuredRadii {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return { shell: 16, card: 12, thumb: 8 };
  }
  const styles = window.getComputedStyle(document.documentElement);
  return {
    shell: readComputedPx(styles, '--radius-modal', 16),
    card: readComputedPx(styles, '--radius-lg', 12),
    thumb: readComputedPx(styles, '--radius-sm', 8),
  };
}

const EmptyWindowsGlyph: React.FC = () => (
  <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
    <rect
      x="2.5"
      y="4"
      width="15"
      height="12"
      rx="2.5"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <path d="M2.5 8H17.5" stroke="currentColor" strokeWidth="1.4" />
  </svg>
);

const WindowIconBadge: React.FC<{ item: AltTabWindowItem; resolvedIcon?: string | null }> = ({
  item,
  resolvedIcon,
}) => {
  const src = item.iconData || resolvedIcon || null;
  if (src) {
    return <img className="alttab-app-icon" src={src} alt="" draggable={false} />;
  }
  return (
    <span className="alttab-app-icon-fallback" aria-hidden="true">
      {getFallbackInitials(item.appName, item.title)}
    </span>
  );
};

export const AltTabView: React.FC<AltTabViewProps> = ({ initialSession }) => {
  const tauriEnv = isTauri();
  const uid = useId().replace(/[^a-zA-Z0-9_-]/g, '');
  const maskId = `alttab-cutout-mask-${uid}`;
  const scrollClipId = `alttab-scroll-clip-${uid}`;

  const [session, setSession] = useState<AltTabSessionPayload>(() => {
    if (initialSession) return initialSession;
    if (!tauriEnv) {
      const search = typeof window !== 'undefined' ? window.location.search : '';
      return createBrowserPreviewAltTabSession(search);
    }
    return {
      active: false,
      sessionId: 0,
      items: [],
      selectedIndex: null,
      selectedHwnd: null,
      columns: 1,
      compactMode: false,
      currentMonitorOnly: false,
      activeMonitorId: '',
    };
  });

  const [hoveredHwnd, setHoveredHwnd] = useState<number | null>(null);
  const [closingHwnds, setClosingHwnds] = useState<Record<number, boolean>>({});
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [syncState, setSyncState] = useState<{
    results: AltTabThumbSyncResult[];
    scrollTop: number;
  }>({ results: [], scrollTop: 0 });
  const [measuredScrollTop, setMeasuredScrollTop] = useState(0);
  const [hydratedIcons, setHydratedIcons] = useState<Record<string, string>>({});
  const [shellRect, setShellRect] = useState<LocalRect>({ x: 0, y: 0, width: 0, height: 0 });
  const [scrollClipRect, setScrollClipRect] = useState<LocalRect | null>(null);
  const [cardRects, setCardRects] = useState<MeasuredBoxRect[]>([]);
  const [slotRects, setSlotRects] = useState<MeasuredBoxRect[]>([]);
  const [radii, setRadii] = useState<MeasuredRadii>(() => readActiveRadii());

  const mountedRef = useRef(true);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const shellRef = useRef<HTMLDivElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const cardRefs = useRef<Map<number, HTMLDivElement>>(new Map());
  const slotRefs = useRef<Map<number, HTMLDivElement>>(new Map());
  const pointerMovedRef = useRef(false);
  const lastPointerPosRef = useRef<{ x: number; y: number } | null>(null);
  const underPointerHwndRef = useRef<number | null>(null);
  const syncSeqRef = useRef(0);
  const measureRafRef = useRef<number | null>(null);
  const measureTimerRef = useRef<number | null>(null);
  const errorTimerRef = useRef<number | null>(null);
  const activeSessionRef = useRef<{
    active: boolean;
    sessionId: number;
    selectedHwnd: number | null;
  }>({
    active: session.active,
    sessionId: session.sessionId,
    selectedHwnd: session.selectedHwnd,
  });
  activeSessionRef.current = {
    active: session.active,
    sessionId: session.sessionId,
    selectedHwnd: session.selectedHwnd,
  };
  const sessionItemsRef = useRef<AltTabWindowItem[]>(session.items);
  sessionItemsRef.current = session.items;
  const hydratedIconsRef = useRef<Record<string, string>>(hydratedIcons);
  hydratedIconsRef.current = hydratedIcons;
  const requestedIconKeysRef = useRef<Set<string>>(new Set());

  const cancelScheduledMeasure = useCallback(() => {
    if (typeof window === 'undefined') return;
    if (measureRafRef.current != null) {
      window.cancelAnimationFrame(measureRafRef.current);
      measureRafRef.current = null;
    }
    if (measureTimerRef.current != null) {
      window.clearTimeout(measureTimerRef.current);
      measureTimerRef.current = null;
    }
  }, []);

  // Stable key representing only layout/slot identity (`hwnd` + `isMinimized`), intentionally
  // excluding `selectedIndex`/`selectedHwnd` so Tab stepping via Rust `alttab-show` events never
  // re-invokes `syncAltTabThumbnails`.
  const itemsLayoutKey = useMemo(
    () => session.items.map((w) => `${w.hwnd}:${w.isMinimized ? 1 : 0}`).join(','),
    [session.items],
  );

  const showTransientError = useCallback((message: string) => {
    setErrorBanner(message);
    if (errorTimerRef.current != null && typeof window !== 'undefined') {
      window.clearTimeout(errorTimerRef.current);
    }
    if (typeof window !== 'undefined') {
      errorTimerRef.current = window.setTimeout(() => {
        setErrorBanner(null);
        errorTimerRef.current = null;
      }, 3200);
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      cancelScheduledMeasure();
      if (errorTimerRef.current != null && typeof window !== 'undefined') {
        window.clearTimeout(errorTimerRef.current);
      }
    };
  }, [cancelScheduledMeasure]);

  // Hydrate and subscribe to authoritative Rust Alt+Tab events
  useEffect(() => {
    if (!tauriEnv || initialSession) return;
    let active = true;

    const applyIncoming = (next: AltTabSessionPayload) => {
      if (!active || !next) return;
      const prevSessionId = activeSessionRef.current.sessionId;
      const prevSelectedHwnd = activeSessionRef.current.selectedHwnd;
      if (prevSessionId !== next.sessionId) {
        pointerMovedRef.current = false;
        lastPointerPosRef.current = null;
        underPointerHwndRef.current = null;
        setHoveredHwnd(null);
        setClosingHwnds({});
        setErrorBanner(null);
        setSyncState({ results: [], scrollTop: 0 });
        setMeasuredScrollTop(0);
      } else if (prevSelectedHwnd !== next.selectedHwnd) {
        // Keyboard navigation updated selection: disarm pointer hover until pointer physically moves > 2px
        // so `scrollIntoView` firing `mouseenter` under a stationary cursor cannot hijack selection.
        pointerMovedRef.current = false;
      }
      activeSessionRef.current = {
        active: next.active,
        sessionId: next.sessionId,
        selectedHwnd: next.selectedHwnd,
      };
      setSession(next);
    };

    void getAltTabState()
      .then((snap) => {
        if (active && snap && snap.active) {
          applyIncoming(snap);
        }
      })
      .catch(() => {});

    const unlistenAll = subscribeWindowEvents([
      {
        event: 'alttab-show',
        handler: (payload) => applyIncoming(payload as AltTabSessionPayload),
      },
      {
        event: 'alttab-hide',
        handler: () => {
          cancelScheduledMeasure();
          syncSeqRef.current += 1;
          pointerMovedRef.current = false;
          lastPointerPosRef.current = null;
          underPointerHwndRef.current = null;
          activeSessionRef.current = {
            active: false,
            sessionId: activeSessionRef.current.sessionId,
            selectedHwnd: null,
          };
          setHoveredHwnd(null);
          setClosingHwnds({});
          setErrorBanner(null);
          setSyncState({ results: [], scrollTop: 0 });
          setMeasuredScrollTop(0);
          setSession((prev) => ({
            ...prev,
            active: false,
            items: [],
            selectedIndex: null,
            selectedHwnd: null,
          }));
        },
      },
      {
        event: 'theme-updated',
        handler: () => {
          window.requestAnimationFrame(() => {
            if (active) setRadii(readActiveRadii());
          });
        },
      },
    ]);

    return () => {
      active = false;
      unlistenAll();
    };
  }, [tauriEnv, initialSession, cancelScheduledMeasure]);

  // Asynchronously hydrate any cache-missed iconKeys via `get_icons` after first paint
  // (keeps Rust `Alt+Tab` open path strictly cache-only and <= 40ms).
  // Applies resolved icons whenever the component remains mounted (even if `alttab` hid
  // mid-flight) and drops unresolved/failed keys from `requestedIconKeysRef` so future opens retry.
  useEffect(() => {
    if (!tauriEnv || !session.active || sessionItemsRef.current.length === 0) return;
    const missingKeys: string[] = [];
    for (const item of sessionItemsRef.current) {
      if (
        !item.iconData &&
        item.iconKey &&
        !hydratedIconsRef.current[item.iconKey] &&
        !requestedIconKeysRef.current.has(item.iconKey)
      ) {
        requestedIconKeysRef.current.add(item.iconKey);
        missingKeys.push(item.iconKey);
      }
    }
    if (missingKeys.length === 0) return;

    void fetchIconsBatch(missingKeys)
      .then((resolved) => {
        const resolvedMap = resolved ?? {};
        const entries: Array<[string, string]> = [];
        for (const key of missingKeys) {
          const val = resolvedMap[key];
          if (val) {
            entries.push([key, val]);
          } else {
            requestedIconKeysRef.current.delete(key);
          }
        }
        if (!mountedRef.current || entries.length === 0) return;
        setHydratedIcons((prev) => {
          const next = { ...prev };
          for (const [k, v] of entries) {
            next[k] = v;
          }
          return next;
        });
      })
      .catch(() => {
        for (const k of missingKeys) {
          requestedIconKeysRef.current.delete(k);
        }
      });
  }, [tauriEnv, session.active, session.sessionId, itemsLayoutKey]);

  const syncByHwnd = useMemo(() => {
    const map = new Map<number, AltTabThumbSyncResult>();
    for (const item of syncState.results) {
      map.set(item.hwnd, item);
    }
    return map;
  }, [syncState.results]);

  // Measure shell padding box, card/slot boxes, and `.alttab-scroll` clip rect, then synchronize
  // live DWM thumbnails with `alttab-thumbs`. Strictly decoupled from `selectedIndex`/`hoveredHwnd`
  // so hovering or keyboard stepping never re-invokes `syncAltTabThumbnails`.
  const measureAndSyncThumbnails = useCallback(() => {
    const shellEl = shellRef.current;
    if (!shellEl) return;

    const sRect = shellEl.getBoundingClientRect();
    // `.alttab-backdrop-svg` sits inside `.alttab-shell`'s padding box (`inset: 0`, inside the 1px border).
    const padLeft = sRect.left + shellEl.clientLeft;
    const padTop = sRect.top + shellEl.clientTop;
    const padWidth = shellEl.clientWidth;
    const padHeight = shellEl.clientHeight;
    const nextShell: LocalRect = {
      x: padLeft,
      y: padTop,
      width: padWidth,
      height: padHeight,
    };
    setShellRect(nextShell);
    setRadii(readActiveRadii());

    const currentItems = sessionItemsRef.current;
    if (!session.active || session.compactMode || currentItems.length === 0) {
      setScrollClipRect(null);
      setCardRects([]);
      setSlotRects([]);
      setSyncState({ results: [], scrollTop: 0 });
      setMeasuredScrollTop(0);
      return;
    }

    const scrollEl = scrollRef.current;
    const currentScrollTop = scrollEl ? scrollEl.scrollTop : 0;
    setMeasuredScrollTop(currentScrollTop);

    const viewportClipBounds: LocalRect = scrollEl
      ? (() => {
          const r = scrollEl.getBoundingClientRect();
          return { x: r.left, y: r.top, width: r.width, height: r.height };
        })()
      : nextShell;

    const nextScrollClip: LocalRect = {
      x: Math.max(0, viewportClipBounds.x - padLeft),
      y: Math.max(0, viewportClipBounds.y - padTop),
      width: Math.max(0, Math.min(padWidth, viewportClipBounds.x + viewportClipBounds.width - padLeft) - Math.max(0, viewportClipBounds.x - padLeft)),
      height: Math.max(0, Math.min(padHeight, viewportClipBounds.y + viewportClipBounds.height - padTop) - Math.max(0, viewportClipBounds.y - padTop)),
    };
    setScrollClipRect(nextScrollClip);

    const measuredCards: MeasuredBoxRect[] = [];
    const measuredSlots: MeasuredBoxRect[] = [];
    const ipcSlots: AltTabThumbSlot[] = [];

    for (let idx = 0; idx < currentItems.length; idx++) {
      const item = currentItems[idx];
      const cardEl = cardRefs.current.get(item.hwnd);
      if (cardEl) {
        const cr = cardEl.getBoundingClientRect();
        measuredCards.push({
          hwnd: item.hwnd,
          x: cr.left - padLeft,
          y: cr.top - padTop,
          width: cr.width,
          height: cr.height,
        });
      }

      const slotEl = slotRefs.current.get(item.hwnd);
      if (slotEl) {
        const sr = slotEl.getBoundingClientRect();
        measuredSlots.push({
          hwnd: item.hwnd,
          x: sr.left - padLeft,
          y: sr.top - padTop,
          width: sr.width,
          height: sr.height,
        });
        const visiblePart = clipRectToViewport(
          { x: sr.left, y: sr.top, width: sr.width, height: sr.height },
          viewportClipBounds,
        );
        if (visiblePart) {
          // Send full unclipped slot + scroll viewport `clipRect` so Rust crops proportionally
          // via `DWM_TNP_RECTSOURCE` instead of shrinking partially scrolled thumbnails.
          ipcSlots.push({
            hwnd: item.hwnd,
            x: sr.left,
            y: sr.top,
            width: sr.width,
            height: sr.height,
            clipRect: viewportClipBounds,
          });
        }
      }
    }

    setCardRects(measuredCards);
    setSlotRects(measuredSlots);

    if (!tauriEnv) return;

    const seq = ++syncSeqRef.current;
    const currentSessionId = session.sessionId;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    void syncAltTabThumbnails(currentSessionId, vw, vh, ipcSlots)
      .then((res) => {
        if (!mountedRef.current || syncSeqRef.current !== seq) return;
        setSyncState({
          results: Array.isArray(res) ? res : [],
          scrollTop: currentScrollTop,
        });
      })
      .catch(() => {
        if (!mountedRef.current || syncSeqRef.current !== seq) return;
        setSyncState({ results: [], scrollTop: currentScrollTop });
      });
  }, [session.active, session.compactMode, itemsLayoutKey, session.sessionId, tauriEnv]);

  // Coalesce measurement triggers via both `requestAnimationFrame` and a `0ms` macrotask
  // fallback so DWM thumbnail pre-binding executes immediately even while hidden (`SW_HIDE`)
  // during the 110ms Alt+Tab quick-switch reveal delay (`rAF` is throttled on hidden HWNDs).
  const scheduleMeasureAndSync = useCallback(() => {
    if (typeof window === 'undefined') return;
    if (measureRafRef.current != null || measureTimerRef.current != null) return;
    const flush = () => {
      cancelScheduledMeasure();
      measureAndSyncThumbnails();
    };
    measureRafRef.current = window.requestAnimationFrame(flush);
    measureTimerRef.current = window.setTimeout(flush, 0);
  }, [cancelScheduledMeasure, measureAndSyncThumbnails]);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    cancelScheduledMeasure();
    scheduleMeasureAndSync();
    return () => cancelScheduledMeasure();
  }, [scheduleMeasureAndSync, cancelScheduledMeasure]);

  const hasScrollArea = session.items.length > 0;

  useEffect(() => {
    if (typeof window === 'undefined' || typeof ResizeObserver === 'undefined') return;
    const shellEl = shellRef.current;
    const scrollEl = scrollRef.current;
    if (!shellEl && !scrollEl) return;
    const observer = new ResizeObserver(() => {
      scheduleMeasureAndSync();
    });
    if (shellEl) observer.observe(shellEl);
    if (scrollEl) observer.observe(scrollEl);
    window.addEventListener('resize', scheduleMeasureAndSync);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', scheduleMeasureAndSync);
    };
  }, [scheduleMeasureAndSync, hasScrollArea]);

  // Re-measure and sync DWM thumbnails whenever `.alttab-error-banner` appears or dismisses,
  // shifting `.alttab-scroll` and card slot positions vertically.
  useEffect(() => {
    scheduleMeasureAndSync();
  }, [errorBanner, scheduleMeasureAndSync]);

  // Keep selected card/row visible when navigating via Tab / arrows / scroll wheel
  useEffect(() => {
    if (session.selectedHwnd == null) return;
    const el = cardRefs.current.get(session.selectedHwnd);
    if (el && typeof el.scrollIntoView === 'function') {
      el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }, [session.selectedHwnd]);

  const cutoutHoles: SvgCutoutHole[] = useMemo(() => {
    if (!tauriEnv || session.compactMode || !session.active || syncState.results.length === 0) {
      return [];
    }
    // Adjust lagged async `syncResults` vertically by scroll delta and clamp strictly to each
    // card's current measured `.alttab-thumb-slot` + `.alttab-scroll` bounds so holes never
    // bleed onto card titles/borders while scrolling.
    const scrollDeltaY = syncState.scrollTop - measuredScrollTop;
    const adjustedResults =
      scrollDeltaY === 0
        ? syncState.results
        : syncState.results.map((r) =>
            r.destRect
              ? {
                  ...r,
                  destRect: { ...r.destRect, y: r.destRect.y + scrollDeltaY },
                }
              : r,
          );
    const baseHoles = computeSvgCutoutHoles(
      shellRect,
      adjustedResults,
      radii.thumb,
      scrollClipRect,
    );
    if (baseHoles.length === 0) return [];
    const slotByHwnd = new Map<number, MeasuredBoxRect>();
    for (const sr of slotRects) {
      slotByHwnd.set(sr.hwnd, sr);
    }
    const clamped: SvgCutoutHole[] = [];
    for (const hole of baseHoles) {
      const slot = slotByHwnd.get(hole.hwnd);
      if (!slot) continue;
      const left = Math.max(hole.x, slot.x);
      const top = Math.max(hole.y, slot.y);
      const right = Math.min(hole.x + hole.width, slot.x + slot.width);
      const bottom = Math.min(hole.y + hole.height, slot.y + slot.height);
      const width = right - left;
      const height = bottom - top;
      if (width < 2 || height < 2) continue;
      clamped.push({
        hwnd: hole.hwnd,
        x: left,
        y: top,
        width,
        height,
        rx: Math.min(radii.thumb, width * 0.5, height * 0.5),
      });
    }
    return clamped;
  }, [
    tauriEnv,
    session.compactMode,
    session.active,
    shellRect,
    syncState,
    measuredScrollTop,
    radii.thumb,
    scrollClipRect,
    slotRects,
  ]);

  const hasLiveCutouts =
    tauriEnv &&
    !session.compactMode &&
    cutoutHoles.length > 0 &&
    shellRect.width > 0 &&
    shellRect.height > 0;

  const selectItem = useCallback(
    (hwnd: number) => {
      setSession((prev) => {
        const idx = prev.items.findIndex((w) => w.hwnd === hwnd);
        if (idx < 0 || idx === prev.selectedIndex) return prev;
        return { ...prev, selectedIndex: idx, selectedHwnd: hwnd };
      });
      if (tauriEnv) {
        void alttabSelect(hwnd).catch(() => {});
      }
    },
    [tauriEnv],
  );

  const commitItem = useCallback(
    (hwnd: number | null) => {
      if (hwnd == null) return;
      if (tauriEnv) {
        void alttabCommit(hwnd).catch(() => {});
      } else {
        selectItem(hwnd);
      }
    },
    [tauriEnv, selectItem],
  );

  const closeItem = useCallback(
    async (hwnd: number) => {
      if (closingHwnds[hwnd]) return;
      setClosingHwnds((prev) => ({ ...prev, [hwnd]: true }));
      if (!tauriEnv) {
        setSession((prev) => {
          const next = removeAltTabItem(prev.items, prev.selectedIndex, hwnd);
          return {
            ...prev,
            items: next.items,
            selectedIndex: next.selectedIndex,
            selectedHwnd: next.selectedHwnd,
            columns: computeAltTabColumns(next.items.length, prev.compactMode, 4),
          };
        });
        setClosingHwnds((prev) => {
          const copy = { ...prev };
          delete copy[hwnd];
          return copy;
        });
        return;
      }

      const expectedSessionId = activeSessionRef.current.sessionId;
      try {
        const result = await alttabCloseWindow(hwnd);
        if (
          !mountedRef.current ||
          !activeSessionRef.current.active ||
          activeSessionRef.current.sessionId !== expectedSessionId
        ) {
          return;
        }
        if (result.error) {
          showTransientError(result.error);
        }
        if (result.session) {
          setSession(result.session);
        }
      } catch (err) {
        if (
          !mountedRef.current ||
          !activeSessionRef.current.active ||
          activeSessionRef.current.sessionId !== expectedSessionId
        ) {
          return;
        }
        const msg = err instanceof Error ? err.message : String(err);
        showTransientError(msg || 'Не удалось закрыть окно');
      } finally {
        if (mountedRef.current) {
          setClosingHwnds((prev) => {
            const copy = { ...prev };
            delete copy[hwnd];
            return copy;
          });
        }
      }
    },
    [closingHwnds, tauriEnv, showTransientError],
  );

  const handlePointerMoveRoot = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const targetEl = event.target instanceof Element ? event.target : null;
      const closestCard = targetEl?.closest<HTMLElement>('[data-hwnd]') ?? null;
      const rawHwnd = closestCard?.dataset.hwnd;
      const parsedHwnd = rawHwnd != null ? Number(rawHwnd) : Number.NaN;
      const resolvedHwnd = Number.isFinite(parsedHwnd) ? parsedHwnd : underPointerHwndRef.current;
      if (Number.isFinite(parsedHwnd)) {
        underPointerHwndRef.current = parsedHwnd;
      }

      const prev = lastPointerPosRef.current;
      if (!prev) {
        lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
        return;
      }
      if (!pointerMovedRef.current) {
        if (Math.abs(event.clientX - prev.x) > 2 || Math.abs(event.clientY - prev.y) > 2) {
          pointerMovedRef.current = true;
          lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
          if (resolvedHwnd != null) {
            setHoveredHwnd(resolvedHwnd);
            selectItem(resolvedHwnd);
          }
        }
      } else {
        lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
      }
    },
    [selectItem],
  );

  // Native non-passive `wheel` listener so `event.preventDefault()` prevents Chromium passive
  // warnings and stops `.alttab-scroll` from fighting `stepAltTabWheel`.
  useEffect(() => {
    const rootEl = rootRef.current;
    if (!rootEl) return;
    const onWheel = (event: WheelEvent) => {
      if (session.items.length <= 1 || event.deltaY === 0) return;
      event.preventDefault();
      const nextIdx = stepAltTabWheel(session.items.length, session.selectedIndex, event.deltaY);
      if (nextIdx == null) return;
      const target = session.items[nextIdx];
      if (target) {
        // Keep `lastPointerPosRef` anchored and disarm stationary-cursor `mouseenter` while scrolling.
        pointerMovedRef.current = false;
        selectItem(target.hwnd);
      }
    };
    rootEl.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      rootEl.removeEventListener('wheel', onWheel);
    };
  }, [session.items, session.selectedIndex, selectItem]);

  // Keyboard handling inside WebView (Enter commit, Esc cancel, plus full navigation in browser preview)
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        if (tauriEnv) {
          void alttabCancel().catch(() => {});
        }
        return;
      }
      if (event.key === 'Enter' && session.selectedHwnd != null) {
        if (event.target instanceof Element && event.target.closest('button')) return;
        event.preventDefault();
        commitItem(session.selectedHwnd);
        return;
      }

      // In Tauri, WH_KEYBOARD_LL owns Tab / Arrows; in browser preview handle directly
      if (!tauriEnv && session.items.length > 0) {
        if (event.key === 'Tab') {
          event.preventDefault();
          const nextIdx = stepAltTabSelection(
            session.items.length,
            session.selectedIndex,
            event.shiftKey,
          );
          if (nextIdx != null && session.items[nextIdx]) {
            pointerMovedRef.current = false;
            selectItem(session.items[nextIdx].hwnd);
          }
          return;
        }
        const dirMap: Record<string, AltTabDirection> = {
          ArrowLeft: 'left',
          ArrowRight: 'right',
          ArrowUp: 'up',
          ArrowDown: 'down',
        };
        const dir = dirMap[event.key];
        if (dir) {
          event.preventDefault();
          const nextIdx = navigateAltTabGrid(
            session.items.length,
            session.selectedIndex,
            session.compactMode ? 1 : session.columns,
            dir,
          );
          if (nextIdx != null && session.items[nextIdx]) {
            pointerMovedRef.current = false;
            selectItem(session.items[nextIdx].hwnd);
          }
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    tauriEnv,
    session.items,
    session.selectedIndex,
    session.selectedHwnd,
    session.columns,
    session.compactMode,
    commitItem,
    selectItem,
  ]);

  const counterText =
    session.items.length > 0 && session.selectedIndex != null
      ? `${session.selectedIndex + 1} / ${session.items.length}`
      : '0';

  const gridCols = session.compactMode
    ? 1
    : Math.max(1, session.columns || computeAltTabColumns(session.items.length, false, 4));

  const shellInnerRadius = Math.max(0, radii.shell - 1);

  return (
    <div
      ref={rootRef}
      className="alttab-root"
      data-shell-window="alttab"
      data-compact={session.compactMode ? 'true' : 'false'}
      onPointerMove={handlePointerMoveRoot}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && tauriEnv) {
          event.preventDefault();
          void alttabCancel().catch(() => {});
        }
      }}
    >
      <div
        ref={shellRef}
        className={`alttab-shell${hasLiveCutouts ? ' has-live-cutouts' : ''}${session.compactMode ? ' is-compact' : ''}`}
        role="dialog"
        aria-label="Переключатель окон"
      >
        {hasLiveCutouts && (
          <svg
            className="alttab-backdrop-svg"
            width={shellRect.width}
            height={shellRect.height}
            viewBox={`0 0 ${shellRect.width} ${shellRect.height}`}
            aria-hidden="true"
          >
            <defs>
              <mask id={maskId}>
                <rect x="0" y="0" width={shellRect.width} height={shellRect.height} fill="white" />
                {cutoutHoles.map((hole) => (
                  <rect
                    key={hole.hwnd}
                    x={hole.x}
                    y={hole.y}
                    width={hole.width}
                    height={hole.height}
                    rx={hole.rx}
                    ry={hole.rx}
                    fill="black"
                  />
                ))}
              </mask>
              {scrollClipRect && scrollClipRect.width > 0 && scrollClipRect.height > 0 && (
                <clipPath id={scrollClipId}>
                  <rect
                    x={scrollClipRect.x}
                    y={scrollClipRect.y}
                    width={scrollClipRect.width}
                    height={scrollClipRect.height}
                  />
                </clipPath>
              )}
            </defs>
            <g mask={`url(#${maskId})`}>
              <rect
                x="0"
                y="0"
                width={shellRect.width}
                height={shellRect.height}
                rx={shellInnerRadius}
                ry={shellInnerRadius}
                fill="var(--bg-elevated, rgba(24, 24, 30, 0.97))"
              />
              <g
                clipPath={
                  scrollClipRect && scrollClipRect.width > 0 && scrollClipRect.height > 0
                    ? `url(#${scrollClipId})`
                    : undefined
                }
              >
                {cardRects.map((cr) => {
                  const highlighted = cr.hwnd === session.selectedHwnd || cr.hwnd === hoveredHwnd;
                  return (
                    <rect
                      key={cr.hwnd}
                      x={cr.x}
                      y={cr.y}
                      width={cr.width}
                      height={cr.height}
                      rx={radii.card}
                      ry={radii.card}
                      fill={
                        highlighted
                          ? 'var(--bg-surface-2, #1f1f26)'
                          : 'var(--bg-surface-1, #17171c)'
                      }
                    />
                  );
                })}
                {slotRects.map((sr) => (
                  <rect
                    key={sr.hwnd}
                    x={sr.x}
                    y={sr.y}
                    width={sr.width}
                    height={sr.height}
                    rx={radii.thumb}
                    ry={radii.thumb}
                    fill="var(--bg-canvas, #0e0e11)"
                  />
                ))}
              </g>
            </g>
          </svg>
        )}

        <div className="alttab-content">
          <header className="alttab-header">
            <div className="alttab-header-left">
              <span className="alttab-title">Переключатель окон</span>
              <span className="alttab-kbd">Alt+Tab</span>
            </div>
            <div className="alttab-header-right">
              {session.currentMonitorOnly && (
                <span className="alttab-scope-pill">Текущий монитор</span>
              )}
              <span className="alttab-counter">{counterText}</span>
            </div>
          </header>

          {errorBanner && (
            <div className="alttab-error-banner" role="alert">
              {errorBanner}
            </div>
          )}

          {session.items.length === 0 ? (
            <div className="alttab-empty" role="status">
              <span className="alttab-empty-icon">
                <EmptyWindowsGlyph />
              </span>
              <span className="alttab-empty-label">
                {session.currentMonitorOnly
                  ? 'На этом мониторе нет открытых окон'
                  : 'Нет открытых окон'}
              </span>
            </div>
          ) : (
            <div
              ref={scrollRef}
              className="alttab-scroll"
              onScroll={scheduleMeasureAndSync}
            >
              {session.compactMode ? (
                <div className="alttab-compact-list" role="listbox" aria-label="Открытые окна">
                  {session.items.map((item, idx) => {
                    const isSelected = idx === session.selectedIndex;
                    const resolvedIcon =
                      item.iconData || (item.iconKey ? hydratedIcons[item.iconKey] : null);
                    return (
                      <div
                        key={item.hwnd}
                        ref={(node) => {
                          if (node) cardRefs.current.set(item.hwnd, node);
                          else cardRefs.current.delete(item.hwnd);
                        }}
                        role="option"
                        aria-selected={isSelected}
                        tabIndex={isSelected ? 0 : -1}
                        className={`alttab-compact-row${isSelected ? ' is-active' : ''}`}
                        data-hwnd={item.hwnd}
                        onMouseEnter={() => {
                          underPointerHwndRef.current = item.hwnd;
                          if (pointerMovedRef.current) {
                            setHoveredHwnd(item.hwnd);
                            selectItem(item.hwnd);
                          }
                        }}
                        onMouseLeave={() => {
                          if (underPointerHwndRef.current === item.hwnd) {
                            underPointerHwndRef.current = null;
                          }
                          setHoveredHwnd((cur) => (cur === item.hwnd ? null : cur));
                        }}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onClick={() => commitItem(item.hwnd)}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            void closeItem(item.hwnd);
                          }
                        }}
                      >
                        <WindowIconBadge item={item} resolvedIcon={resolvedIcon} />
                        <div className="alttab-compact-meta">
                          <span className="alttab-compact-title">{item.title}</span>
                          {item.appName && item.appName !== item.title && (
                            <span className="alttab-compact-app">{item.appName}</span>
                          )}
                        </div>
                        {item.isMinimized && <span className="alttab-min-badge">Свёрнуто</span>}
                        <button
                          type="button"
                          className="alttab-close-btn"
                          title={`Закрыть ${item.title}`}
                          aria-label={`Закрыть ${item.title}`}
                          disabled={Boolean(closingHwnds[item.hwnd])}
                          onClick={(e) => {
                            e.stopPropagation();
                            void closeItem(item.hwnd);
                          }}
                        >
                          <CloseWindowIcon className="ic12" />
                        </button>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div
                  className="alttab-grid"
                  role="listbox"
                  aria-label="Открытые окна"
                  style={{ gridTemplateColumns: `repeat(${gridCols}, minmax(0, 1fr))` }}
                >
                  {session.items.map((item, idx) => {
                    const isSelected = idx === session.selectedIndex;
                    const syncInfo = syncByHwnd.get(item.hwnd);
                    const isLiveHole =
                      tauriEnv &&
                      !item.isMinimized &&
                      Boolean(syncInfo && !syncInfo.fallback && syncInfo.destRect);
                    const fallbackImg = syncInfo?.fallbackImage ?? null;
                    const resolvedIcon =
                      item.iconData || (item.iconKey ? hydratedIcons[item.iconKey] : null);
                    const showFallbackCard =
                      item.isMinimized || Boolean(syncInfo?.fallback) || tauriEnv;

                    return (
                      <div
                        key={item.hwnd}
                        ref={(node) => {
                          if (node) cardRefs.current.set(item.hwnd, node);
                          else cardRefs.current.delete(item.hwnd);
                        }}
                        role="option"
                        aria-selected={isSelected}
                        tabIndex={isSelected ? 0 : -1}
                        className={`alttab-card${isSelected ? ' is-active' : ''}`}
                        data-hwnd={item.hwnd}
                        data-minimized={item.isMinimized ? 'true' : 'false'}
                        onMouseEnter={() => {
                          underPointerHwndRef.current = item.hwnd;
                          if (pointerMovedRef.current) {
                            setHoveredHwnd(item.hwnd);
                            selectItem(item.hwnd);
                          }
                        }}
                        onMouseLeave={() => {
                          if (underPointerHwndRef.current === item.hwnd) {
                            underPointerHwndRef.current = null;
                          }
                          setHoveredHwnd((cur) => (cur === item.hwnd ? null : cur));
                        }}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onClick={() => commitItem(item.hwnd)}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            void closeItem(item.hwnd);
                          }
                        }}
                      >
                        <button
                          type="button"
                          className="alttab-close-btn"
                          title={`Закрыть ${item.title}`}
                          aria-label={`Закрыть ${item.title}`}
                          disabled={Boolean(closingHwnds[item.hwnd])}
                          onClick={(e) => {
                            e.stopPropagation();
                            void closeItem(item.hwnd);
                          }}
                        >
                          <CloseWindowIcon className="ic12" />
                        </button>

                        <div
                          ref={(node) => {
                            if (node) slotRefs.current.set(item.hwnd, node);
                            else slotRefs.current.delete(item.hwnd);
                          }}
                          className={`alttab-thumb-slot${isLiveHole ? ' is-live-hole' : ''}`}
                          data-thumb-live={isLiveHole ? 'true' : 'false'}
                        >
                          {isLiveHole ? null : fallbackImg ? (
                            <img
                              className="alttab-fallback-img"
                              src={fallbackImg}
                              alt=""
                              draggable={false}
                            />
                          ) : showFallbackCard ? (
                            <div className="alttab-fallback-matte">
                              {resolvedIcon ? (
                                <img
                                  className="alttab-fallback-icon"
                                  src={resolvedIcon}
                                  alt=""
                                  draggable={false}
                                />
                              ) : (
                                <span className="alttab-fallback-monogram">
                                  {getFallbackInitials(item.appName, item.title)}
                                </span>
                              )}
                              {item.isMinimized && (
                                <span className="alttab-min-badge">Свёрнуто</span>
                              )}
                            </div>
                          ) : (
                            <div className="alttab-preview-wire" aria-hidden="true">
                              <div className="alttab-preview-wire-top">
                                <span className="alttab-preview-wire-app">{item.appName}</span>
                                <span className="alttab-preview-wire-pill" />
                              </div>
                              <div className="alttab-preview-wire-body">
                                <div className="alttab-preview-wire-rail" />
                                <div className="alttab-preview-wire-main">
                                  <div
                                    className="alttab-preview-wire-bar"
                                    style={{ width: `${38 + ((idx * 17) % 36)}%` }}
                                  />
                                  <div
                                    className="alttab-preview-wire-bar is-accent"
                                    style={{ width: `${46 + ((idx * 19) % 38)}%` }}
                                  />
                                </div>
                              </div>
                            </div>
                          )}
                        </div>

                        <div className="alttab-card-foot">
                          <WindowIconBadge item={item} resolvedIcon={resolvedIcon} />
                          <span className="alttab-card-title">{item.title}</span>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
