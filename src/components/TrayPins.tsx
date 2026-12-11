import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  fetchIconsBatch,
  iconCache,
  ipc,
  isCacheIconKey,
  isTauri,
  onEvent,
  openTrayAppNativeMenu,
  pinTrayIcon,
  unpinTrayIcon,
  type TrayAppItem,
} from '../lib/ipc';
import { splitTrayApps, trayInsertionIndex, trayOrderWithKeyAt, trayPinKey } from '../lib/trayPinLogic';
import { FallbackAppIcon } from './Icons';

export const TRAY_PIN_DRAG_THRESHOLD_PX = 10;

/**
 * Requires explicit horizontal reorder intent (`|dx| >= 10px && |dx| > |dy|`) OR dragging
 * straight upward off the taskbar (`curY < 0 && startY - curY >= 10px`) before entering tray
 * pin drag mode, preventing normal icon clicks with slight mouse slip from being swallowed.
 */
export function hasExceededTrayPinDragThreshold(
  startX: number,
  startY: number,
  curX: number,
  curY: number,
  thresholdPx = TRAY_PIN_DRAG_THRESHOLD_PX,
): boolean {
  const dx = Math.abs(curX - startX);
  const dy = Math.abs(curY - startY);
  if (dx >= thresholdPx && dx > dy) return true;
  if (curY < 0 && startY - curY >= thresholdPx) return true;
  return false;
}

export function consumeTrayPinSuppressedClick(
  suppressUntil: number,
  now: number,
): { suppressed: boolean; nextUntil: number } {
  if (suppressUntil > 0 && now < suppressUntil) {
    return { suppressed: true, nextUntil: 0 };
  }
  return { suppressed: false, nextUntil: 0 };
}

interface TrayDragEvent {
  key: string;
  phase: 'hover' | 'drop' | 'cancel';
  over: boolean;
  /** Cursor offset from the left edge of the panel window, in physical pixels. */
  x: number;
}

export interface TrayPinsProps {
  pinnedKeys?: string[];
  unpinnedKeys?: string[];
  /** Dropping a pinned icon onto the `^` chevron sends it back behind it. */
  chevronRef: React.RefObject<HTMLElement | null>;
}

const MOCK_TRAY_APPS: TrayAppItem[] = [
  { id: 'steam.exe', pid: 1, allPids: [1], name: 'Steam', exePath: 'C:\\Steam\\steam.exe', promoted: true },
  { id: 'discord.exe', pid: 2, allPids: [2], name: 'Discord', exePath: 'C:\\Discord\\discord.exe', promoted: true },
];

function sameOrder(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((key, i) => key === b[i]);
}

/** Tray icons the user keeps on the panel, right after the `^` chevron. */
export const TrayPins: React.FC<TrayPinsProps> = ({
  pinnedKeys,
  unpinnedKeys,
  chevronRef,
}) => {
  const [apps, setApps] = useState<TrayAppItem[]>(() => (isTauri() ? [] : MOCK_TRAY_APPS));
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [dragKey, setDragKey] = useState<string | null>(null);
  const [unpinIntent, setUnpinIntent] = useState(false);
  /** Gap where the dragged icon would land, or null when nothing is being dropped. */
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const dragCleanupRef = useRef<(() => void) | null>(null);
  const suppressClickUntilRef = useRef(0);

  const pinned = useMemo(
    () => splitTrayApps(apps, pinnedKeys, unpinnedKeys).pinned,
    [apps, pinnedKeys, unpinnedKeys],
  );
  const visibleKeysRef = useRef<string[]>([]);
  visibleKeysRef.current = pinned.map(trayPinKey);
  const slotKeys = [...new Set(visibleKeysRef.current)];

  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    ipc<TrayAppItem[]>('get_tray_apps')
      .then((items) => alive && Array.isArray(items) && setApps(items))
      .catch(() => {});
    const sub = onEvent<TrayAppItem[]>('tray-updated', (items) => {
      if (Array.isArray(items)) setApps(items);
    });
    return () => {
      alive = false;
      sub.then((off) => off()).catch(() => {});
    };
  }, []);

  useEffect(() => {
    const wanted = pinned.map((a) => a.iconKey).filter((k): k is string => isCacheIconKey(k));
    const cached: Record<string, string> = {};
    const missing: string[] = [];
    for (const key of wanted) {
      const hit = iconCache.get(key);
      if (hit) cached[key] = hit;
      else missing.push(key);
    }
    // Live icon keys change over time, so drop whatever is no longer shown.
    setIcons((prev) => {
      const next: Record<string, string> = {};
      for (const key of wanted) {
        const uri = cached[key] ?? prev[key];
        if (uri) next[key] = uri;
      }
      return next;
    });
    if (!missing.length) return;
    let alive = true;
    fetchIconsBatch(missing)
      .then((fetched) => alive && setIcons((prev) => ({ ...prev, ...fetched })))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [pinned]);

  // One slot per program: icons sharing a pin move as one block.
  const slotRects = useCallback(() => {
    const slots = new Map<string, { left: number; right: number }>();
    rootRef.current?.querySelectorAll<HTMLElement>('[data-tray-key]').forEach((el) => {
      const key = el.dataset.trayKey ?? '';
      const rect = el.getBoundingClientRect();
      const slot = slots.get(key);
      slots.set(key, {
        left: slot ? Math.min(slot.left, rect.left) : rect.left,
        right: slot ? Math.max(slot.right, rect.right) : rect.right,
      });
    });
    return Array.from(slots.values());
  }, []);

  const commitOrder = useCallback((key: string, index: number) => {
    const current = [...new Set(visibleKeysRef.current)];
    const next = trayOrderWithKeyAt(current, key, index);
    if (!sameOrder(current, next)) pinTrayIcon(key, next).catch(() => {});
  }, []);

  // Icons dragged out of the `^` window arrive here: that window owns the pointer.
  useEffect(() => {
    if (!isTauri()) return;
    const sub = onEvent<TrayDragEvent>('tray-drag', (ev) => {
      if (ev.phase === 'cancel' || !ev.over) {
        setDropIndex(null);
        return;
      }
      const index = trayInsertionIndex(slotRects(), ev.x / (window.devicePixelRatio || 1));
      if (ev.phase === 'hover') {
        setDropIndex(index);
      } else {
        setDropIndex(null);
        commitOrder(ev.key, index);
      }
    });
    return () => {
      sub.then((off) => off()).catch(() => {});
    };
  }, [slotRects, commitOrder]);

  useEffect(() => () => dragCleanupRef.current?.(), []);

  const handlePointerDown = (e: React.PointerEvent<HTMLButtonElement>, key: string) => {
    if (e.button !== 0) return;
    dragCleanupRef.current?.();
    const button = e.currentTarget;
    const pointerId = e.pointerId;
    const startX = e.clientX;
    const startY = e.clientY;
    const sourceRect = button.getBoundingClientRect();
    let active = false;
    let movedOutOfSource = false;
    let unpin = false;
    let index = 0;

    const track = (ev: PointerEvent) => {
      const chevron = chevronRef.current?.getBoundingClientRect();
      const overChevron = Boolean(
        chevron && ev.clientX >= chevron.left && ev.clientX < chevron.right,
      );
      // Pulling the icon up off the panel, or onto the chevron, takes it off.
      unpin = ev.clientY < 0 || overChevron;
      index = trayInsertionIndex(slotRects(), ev.clientX);
      const outsideSource =
        ev.clientX < sourceRect.left ||
        ev.clientX > sourceRect.right ||
        ev.clientY < sourceRect.top ||
        ev.clientY > sourceRect.bottom;
      const current = [...new Set(visibleKeysRef.current)];
      const wouldReorder = !sameOrder(current, trayOrderWithKeyAt(current, key, index));
      if (unpin || outsideSource || wouldReorder) {
        movedOutOfSource = true;
      }
    };
    const onMove = (ev: PointerEvent) => {
      if ((ev.buttons & 1) === 0) {
        finish(false);
        return;
      }
      if (!active) {
        if (!hasExceededTrayPinDragThreshold(startX, startY, ev.clientX, ev.clientY)) return;
        active = true;
        try {
          button.setPointerCapture?.(pointerId);
        } catch {
          // Capture is an enhancement; window listeners still follow the pointer.
        }
        setDragKey(key);
        document.body.classList.add('is-reordering-pins');
      }
      track(ev);
      setUnpinIntent(unpin);
      setDropIndex(unpin ? null : index);
    };
    const finish = (commit: boolean) => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onCancel);
      window.removeEventListener('keydown', onKey);
      button.removeEventListener('lostpointercapture', onCancel);
      dragCleanupRef.current = null;
      try {
        if (button.hasPointerCapture?.(pointerId)) button.releasePointerCapture(pointerId);
      } catch {
        // Already released.
      }
      if (!active) return;
      if (movedOutOfSource) {
        suppressClickUntilRef.current = performance.now() + 240;
      }
      setDragKey(null);
      document.body.classList.remove('is-reordering-pins');
      setUnpinIntent(false);
      setDropIndex(null);
      if (!commit) return;
      if (unpin) unpinTrayIcon(key).catch(() => {});
      else commitOrder(key, index);
    };
    const onUp = (ev: PointerEvent) => {
      if (active) track(ev);
      finish(true);
    };
    const onCancel = () => finish(false);
    const onKey = (ev: KeyboardEvent) => ev.key === 'Escape' && finish(false);

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onCancel);
    window.addEventListener('keydown', onKey);
    button.addEventListener('lostpointercapture', onCancel);
    dragCleanupRef.current = () => finish(false);
  };

  const activate = (app: TrayAppItem, doubleClick: boolean) => {
    const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const clickGuard = consumeTrayPinSuppressedClick(suppressClickUntilRef.current, now);
    suppressClickUntilRef.current = clickGuard.nextUntil;
    if (clickGuard.suppressed) return;
    ipc('activate_tray_app', {
      hwnd: app.hwnd ?? null,
      exePath: app.exePath,
      trayIconId: app.trayIconId ?? null,
      pid: app.pid ?? 0,
      name: app.name,
      doubleClick,
    }).catch(() => {});
  };

  const openMenu = async (app: TrayAppItem) => {
    try {
      await openTrayAppNativeMenu({
        name: app.name,
        initialTooltip: app.initialTooltip ?? null,
        exePath: app.exePath ?? '',
        pid: app.pid ?? 0,
        trayIconId: app.trayIconId ?? null,
      });
    } catch {
      // Native tray menu only — never open a fallback PrismBar context menu.
    }
  };

  return (
    <div
      ref={rootRef}
      className={`tb-tray-pins${dragKey ? ' is-reordering' : ''}`}
      data-empty={pinned.length === 0 ? 'true' : 'false'}
    >
      {pinned.map((app, i) => {
        const key = trayPinKey(app);
        const uri = (app.iconKey ? icons[app.iconKey] : undefined) ?? app.iconData ?? null;
        const classes = ['tb-tray-btn', 'tb-tray-pin'];
        if (dragKey === key) classes.push(unpinIntent ? 'is-unpinning' : 'is-dragging');
        const slot = slotKeys.indexOf(key);
        if (dropIndex === slot && pinned.findIndex((a) => trayPinKey(a) === key) === i) {
          classes.push('drop-before');
        }
        if (dropIndex === slotKeys.length && i === pinned.length - 1) classes.push('drop-after');
        return (
          <button
            key={app.id}
            type="button"
            className={classes.join(' ')}
            data-tray-key={key}
            aria-label={app.name}
            onPointerDown={(e) => handlePointerDown(e, key)}
            onClick={() => activate(app, false)}
            onDoubleClick={() => activate(app, true)}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              void openMenu(app);
            }}
          >
            {uri ? (
              <img src={uri} alt="" className="native-ic-sm" draggable={false} />
            ) : (
              <FallbackAppIcon iconKey={app.name} size={18} />
            )}
          </button>
        );
      })}
      {pinned.length === 0 && dropIndex !== null && (
        <span className="tb-tray-drop-slot" aria-hidden="true" />
      )}
    </div>
  );
};
