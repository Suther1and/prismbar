import type {
  AltTabCssRect,
  AltTabSessionPayload,
  AltTabSettings,
  AltTabSettingsPatch,
  AltTabThumbSyncResult,
  AltTabWindowItem,
} from './ipc';

export type AltTabDirection = 'left' | 'right' | 'up' | 'down';

export const DEFAULT_ALTTAB_SETTINGS: AltTabSettings = {
  currentMonitorOnly: false,
  compactMode: false,
};

export interface SvgCutoutHole {
  hwnd: number;
  x: number;
  y: number;
  width: number;
  height: number;
  rx: number;
}

export interface LocalRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export function normalizeAltTabSettings(
  raw: Partial<AltTabSettings> | null | undefined,
): AltTabSettings {
  return {
    currentMonitorOnly: raw?.currentMonitorOnly ?? DEFAULT_ALTTAB_SETTINGS.currentMonitorOnly,
    compactMode: raw?.compactMode ?? DEFAULT_ALTTAB_SETTINGS.compactMode,
  };
}

export function mergeAltTabSettings(
  current: Partial<AltTabSettings> | null | undefined,
  patch: AltTabSettingsPatch,
): AltTabSettings {
  const base = normalizeAltTabSettings(current);
  return {
    currentMonitorOnly: patch.currentMonitorOnly ?? base.currentMonitorOnly,
    compactMode: patch.compactMode ?? base.compactMode,
  };
}

/**
 * Mirrors Rust `coordinator::compute_alttab_grid_columns` for predictable grid/compact layout.
 */
export function computeAltTabColumns(
  itemCount: number,
  compactMode: boolean,
  maxColsFit = 4,
): number {
  if (compactMode || itemCount <= 0) return 1;
  const maxCols = Math.max(1, Math.min(5, Math.floor(maxColsFit)));
  if (itemCount <= 4) return Math.max(1, Math.min(itemCount, maxCols));
  if (itemCount <= 6) return Math.max(1, Math.min(3, maxCols));
  if (itemCount <= 8) return Math.max(1, Math.min(4, maxCols));
  return maxCols;
}

/**
 * Computes initial selection index on opening the switcher:
 * forward -> index 1, reverse -> len - 1, single window -> 0, empty -> null.
 */
export function computeInitialAltTabIndex(itemCount: number, reverse: boolean): number | null {
  if (itemCount <= 0) return null;
  if (itemCount === 1) return 0;
  return reverse ? itemCount - 1 : 1;
}

/**
 * Steps selection forward (`Tab`) or reverse (`Shift+Tab`) with wrap-around.
 */
export function stepAltTabSelection(
  itemCount: number,
  selectedIndex: number | null,
  reverse: boolean,
): number | null {
  if (itemCount <= 0) return null;
  if (itemCount === 1) return 0;
  const cur = Math.max(0, Math.min(itemCount - 1, selectedIndex ?? 0));
  return reverse ? (cur + itemCount - 1) % itemCount : (cur + 1) % itemCount;
}

/**
 * Navigates a multi-column grid or 1-column compact list cleanly with wrap-around.
 */
export function navigateAltTabGrid(
  itemCount: number,
  selectedIndex: number | null,
  columns: number,
  direction: AltTabDirection,
): number | null {
  if (itemCount <= 0) return null;
  if (itemCount === 1) return 0;

  const cur = Math.max(0, Math.min(itemCount - 1, selectedIndex ?? 0));
  const cols = Math.max(1, Math.floor(columns));

  switch (direction) {
    case 'left':
      return (cur + itemCount - 1) % itemCount;
    case 'right':
      return (cur + 1) % itemCount;
    case 'up': {
      if (cols <= 1) return (cur + itemCount - 1) % itemCount;
      if (cur >= cols) return cur - cols;
      const lastRow = Math.floor((itemCount - 1) / cols);
      const col = cur % cols;
      const candidate = lastRow * cols + col;
      return candidate < itemCount ? candidate : itemCount - 1;
    }
    case 'down': {
      if (cols <= 1) return (cur + 1) % itemCount;
      if (cur + cols < itemCount) return cur + cols;
      const curRow = Math.floor(cur / cols);
      const lastRow = Math.floor((itemCount - 1) / cols);
      if (curRow < lastRow) return itemCount - 1;
      return cur % cols;
    }
  }
}

/**
 * Mouse wheel selection stepping: scroll up (`deltaY < 0`) selects previous,
 * scroll down (`deltaY > 0`) selects next, zero delta keeps selection unchanged.
 */
export function stepAltTabWheel(
  itemCount: number,
  selectedIndex: number | null,
  deltaY: number,
): number | null {
  if (itemCount <= 0) return null;
  if (!Number.isFinite(deltaY) || deltaY === 0) {
    return Math.max(0, Math.min(itemCount - 1, selectedIndex ?? 0));
  }
  return stepAltTabSelection(itemCount, selectedIndex, deltaY < 0);
}

/**
 * Removes a closed window from `items` and clamps selection to its nearest neighbor.
 */
export function removeAltTabItem(
  items: ReadonlyArray<AltTabWindowItem>,
  selectedIndex: number | null,
  targetHwnd: number,
): {
  items: AltTabWindowItem[];
  selectedIndex: number | null;
  selectedHwnd: number | null;
} {
  const pos = items.findIndex((item) => item.hwnd === targetHwnd);
  if (pos < 0) {
    const validIdx =
      items.length === 0 ? null : Math.max(0, Math.min(items.length - 1, selectedIndex ?? 0));
    return {
      items: [...items],
      selectedIndex: validIdx,
      selectedHwnd: validIdx != null ? items[validIdx].hwnd : null,
    };
  }

  const nextItems = [...items.slice(0, pos), ...items.slice(pos + 1)];
  if (nextItems.length === 0) {
    return { items: [], selectedIndex: null, selectedHwnd: null };
  }

  let nextIdx = selectedIndex ?? 0;
  if (pos < nextIdx) {
    nextIdx -= 1;
  } else if (pos === nextIdx) {
    nextIdx = Math.min(nextIdx, nextItems.length - 1);
  }
  nextIdx = Math.max(0, Math.min(nextItems.length - 1, nextIdx));

  return {
    items: nextItems,
    selectedIndex: nextIdx,
    selectedHwnd: nextItems[nextIdx].hwnd,
  };
}

/**
 * Intersects a slot rectangle with the visible scroll viewport so scrolled-out cards
 * never project live DWM thumbnails over the shell header or outside the scroll area.
 */
export function clipRectToViewport(
  rect: AltTabCssRect,
  clipBounds: AltTabCssRect,
): AltTabCssRect | null {
  const left = Math.max(rect.x, clipBounds.x);
  const top = Math.max(rect.y, clipBounds.y);
  const right = Math.min(rect.x + rect.width, clipBounds.x + clipBounds.width);
  const bottom = Math.min(rect.y + rect.height, clipBounds.y + clipBounds.height);
  const width = right - left;
  const height = bottom - top;
  if (!Number.isFinite(width) || !Number.isFinite(height) || width < 4 || height < 4) {
    return null;
  }
  return { x: left, y: top, width, height };
}

/**
 * Converts Rust-returned live DWM destination rectangles (in CSS viewport space) into
 * shell-padding-box-relative SVG `<mask>` alpha=0 cutout holes (`AD-12`), optionally
 * intersecting against `scrollClip` (padding-box-relative `.alttab-scroll` bounds) so
 * scrolled cards never punch cutouts over the shell header.
 * Minimized or failed slots (`fallback === true` or `destRect == null`) are strictly omitted
 * so their cards remain 100% opaque matte surfaces.
 */
export function computeSvgCutoutHoles(
  shellRect: LocalRect,
  syncResults: ReadonlyArray<AltTabThumbSyncResult>,
  cornerRadiusPx: number,
  scrollClip?: LocalRect | null,
): SvgCutoutHole[] {
  if (
    !Number.isFinite(shellRect.width) ||
    !Number.isFinite(shellRect.height) ||
    shellRect.width <= 0 ||
    shellRect.height <= 0
  ) {
    return [];
  }

  const clipMinX =
    scrollClip && Number.isFinite(scrollClip.x) ? Math.max(0, scrollClip.x) : 0;
  const clipMinY =
    scrollClip && Number.isFinite(scrollClip.y) ? Math.max(0, scrollClip.y) : 0;
  const clipMaxX =
    scrollClip && Number.isFinite(scrollClip.width) && scrollClip.width > 0
      ? Math.min(shellRect.width, scrollClip.x + scrollClip.width)
      : shellRect.width;
  const clipMaxY =
    scrollClip && Number.isFinite(scrollClip.height) && scrollClip.height > 0
      ? Math.min(shellRect.height, scrollClip.y + scrollClip.height)
      : shellRect.height;

  const baseRx = Number.isFinite(cornerRadiusPx) && cornerRadiusPx > 0 ? cornerRadiusPx : 0;
  const holes: SvgCutoutHole[] = [];

  for (const res of syncResults) {
    if (res.fallback || !res.destRect) continue;
    const { x, y, width, height } = res.destRect;
    if (
      !Number.isFinite(x) ||
      !Number.isFinite(y) ||
      !Number.isFinite(width) ||
      !Number.isFinite(height) ||
      width < 2 ||
      height < 2
    ) {
      continue;
    }

    const relLeft = Math.max(clipMinX, x - shellRect.x);
    const relTop = Math.max(clipMinY, y - shellRect.y);
    const relRight = Math.min(clipMaxX, x + width - shellRect.x);
    const relBottom = Math.min(clipMaxY, y + height - shellRect.y);
    const relW = relRight - relLeft;
    const relH = relBottom - relTop;
    if (relW < 2 || relH < 2) continue;

    holes.push({
      hwnd: res.hwnd,
      x: relLeft,
      y: relTop,
      width: relW,
      height: relH,
      rx: Math.min(baseRx, relW * 0.5, relH * 0.5),
    });
  }

  return holes;
}

/**
 * Computes a clean 1–2 letter uppercase monogram fallback for apps lacking an extracted icon
 * (strictly alphanumeric, zero emoji).
 */
export function getFallbackInitials(appName: string, title: string): string {
  const source = (appName || title || 'W').trim();
  const words = source
    .split(/[\s\-_.:/\\]+/)
    .map((w) => w.replace(/[^0-9A-Za-zА-Яа-яЁё]/g, ''))
    .filter(Boolean);
  if (words.length >= 2) {
    return (words[0][0] + words[1][0]).toUpperCase();
  }
  if (words.length === 1) {
    return words[0].slice(0, 2).toUpperCase();
  }
  return 'W';
}

export const MOCK_ALTTAB_PREVIEW_ITEMS: AltTabWindowItem[] = [
  {
    hwnd: 1001,
    pid: 4100,
    title: 'Kapsula — Архитектурные заметки',
    appName: 'Kapsula',
    exePath: 'C:\\Program Files\\Kapsula\\Kapsula.exe',
    monitorId: '\\\\.\\DISPLAY1',
    isActive: true,
    isMinimized: false,
    isOwnDesktop: false,
  },
  {
    hwnd: 1002,
    pid: 4200,
    title: 'Obsidian Explorer · D:\\Projects\\PrismBar',
    appName: 'Obsidian Explorer',
    exePath: 'prismbar:explorer',
    monitorId: '\\\\.\\DISPLAY1',
    isActive: false,
    isMinimized: false,
    isOwnDesktop: true,
    ownLabel: 'explorer',
  },
  {
    hwnd: 1003,
    pid: 4300,
    title: 'Obsidian Task Manager · 142 процесса',
    appName: 'Obsidian Task Manager',
    exePath: 'prismbar:task_manager',
    monitorId: '\\\\.\\DISPLAY1',
    isActive: false,
    isMinimized: false,
    isOwnDesktop: true,
    ownLabel: 'task_manager',
  },
  {
    hwnd: 1004,
    pid: 4400,
    title: 'VS Code — dwm_thumbs.rs',
    appName: 'VS Code',
    exePath: 'C:\\Users\\User\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
    monitorId: '\\\\.\\DISPLAY1',
    isActive: false,
    isMinimized: false,
    isOwnDesktop: false,
  },
  {
    hwnd: 1005,
    pid: 4500,
    title: 'Windows Terminal — cargo test',
    appName: 'Терминал',
    exePath: 'C:\\Program Files\\WindowsApps\\WindowsTerminal.exe',
    monitorId: '\\\\.\\DISPLAY2',
    isActive: false,
    isMinimized: false,
    isOwnDesktop: false,
  },
  {
    hwnd: 1006,
    pid: 4600,
    title: 'Telegram — Свёрнутое окно',
    appName: 'Telegram',
    exePath: 'C:\\Users\\User\\AppData\\Roaming\\Telegram Desktop\\Telegram.exe',
    monitorId: '\\\\.\\DISPLAY1',
    isActive: false,
    isMinimized: true,
    isOwnDesktop: false,
  },
];

export function createBrowserPreviewAltTabSession(search = ''): AltTabSessionPayload {
  const params = new URLSearchParams(search);
  const mode = params.get('mode')?.trim().toLowerCase() ?? 'grid';
  const currentMonitorOnly = params.get('monitor') === 'current';
  const compactMode = mode === 'compact';

  if (mode === 'empty') {
    return {
      active: true,
      sessionId: 1,
      items: [],
      selectedIndex: null,
      selectedHwnd: null,
      columns: 1,
      compactMode,
      currentMonitorOnly,
      activeMonitorId: '\\\\.\\DISPLAY1',
    };
  }

  const items = currentMonitorOnly
    ? MOCK_ALTTAB_PREVIEW_ITEMS.filter((w) => w.monitorId === '\\\\.\\DISPLAY1')
    : [...MOCK_ALTTAB_PREVIEW_ITEMS];
  const selectedIndex = computeInitialAltTabIndex(items.length, false);
  return {
    active: true,
    sessionId: 1,
    items,
    selectedIndex,
    selectedHwnd: selectedIndex != null ? items[selectedIndex].hwnd : null,
    columns: computeAltTabColumns(items.length, compactMode, 4),
    compactMode,
    currentMonitorOnly,
    activeMonitorId: '\\\\.\\DISPLAY1',
  };
}
