import type { TrayAppItem } from './ipc';

/**
 * Tray icons pinned to the panel. A pin follows the executable name, because window handles and
 * live icon ids change on every app restart.
 */
export function trayPinKey(item: Pick<TrayAppItem, 'exePath'>): string {
  const path = (item.exePath ?? '').trim().replace(/\//g, '\\');
  return path.slice(path.lastIndexOf('\\') + 1).toLowerCase();
}

/** The panel never grows past this many tray icons, so the clock and controls stay on screen. */
export const MAX_PANEL_TRAY_PINS = 12;

export interface SplitTrayApps {
  /** Shown on the panel, in panel order. */
  pinned: TrayAppItem[];
  /** Left behind the `^` chevron. */
  overflow: TrayAppItem[];
}

/**
 * Icons Windows already shows next to its clock start out pinned; the user's own pin and unpin
 * choices always win over that.
 */
export function splitTrayApps(
  items: readonly TrayAppItem[],
  pinnedKeys: readonly string[] = [],
  unpinnedKeys: readonly string[] = [],
): SplitTrayApps {
  const order = new Map(pinnedKeys.map((key, index) => [key, index]));
  const removed = new Set(unpinnedKeys);
  const pinned: TrayAppItem[] = [];
  const overflow: TrayAppItem[] = [];
  for (const item of items) {
    const key = trayPinKey(item);
    const isPinned = key !== '' && (order.has(key) || (Boolean(item.promoted) && !removed.has(key)));
    (isPinned ? pinned : overflow).push(item);
  }
  // Windows-promoted icons without an explicit position keep their incoming order at the end.
  const rank = (item: TrayAppItem) => order.get(trayPinKey(item)) ?? pinnedKeys.length;
  // Several icons of one program share a pin, so they stay next to each other.
  const firstSeen = new Map<string, number>();
  pinned.forEach((item, i) => {
    const key = trayPinKey(item);
    if (!firstSeen.has(key)) firstSeen.set(key, i);
  });
  pinned.sort(
    (a, b) => rank(a) - rank(b) || firstSeen.get(trayPinKey(a))! - firstSeen.get(trayPinKey(b))!,
  );
  overflow.push(...pinned.splice(MAX_PANEL_TRAY_PINS));
  return { pinned, overflow };
}

export interface TraySlotRect {
  left: number;
  right: number;
}

/** Gap index (0..n) the pointer is over, judged by each icon's midpoint. */
export function trayInsertionIndex(slots: readonly TraySlotRect[], clientX: number): number {
  const index = slots.findIndex((slot) => clientX < (slot.left + slot.right) / 2);
  return index === -1 ? slots.length : index;
}

/** New panel order after dropping `key` into gap `index` of the currently visible order. */
export function trayOrderWithKeyAt(
  visibleKeys: readonly string[],
  key: string,
  index: number,
): string[] {
  const unique = [...new Set(visibleKeys)];
  const from = unique.indexOf(key);
  const without = unique.filter((k) => k !== key);
  const shifted = from !== -1 && from < index ? index - 1 : index;
  // On a full panel the dropped icon still lands on it and the last one moves behind the chevron.
  const at = Math.max(0, Math.min(without.length, shifted, MAX_PANEL_TRAY_PINS - 1));
  return [...without.slice(0, at), key, ...without.slice(at)];
}
