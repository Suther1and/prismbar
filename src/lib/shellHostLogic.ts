import type {
  DesktopWindowLabel,
  HotkeySettings,
  HotkeySettingsPatch,
  ResizeEdge,
  ShellViewKind,
  WindowVisibilityEvent,
} from './ipc';

export const BORDERLESS_RESIZE_EDGE_PX = 6;
export const BORDERLESS_RESIZE_CORNER_PX = 10;

export const RESIZE_HANDLES: ReadonlyArray<{
  edge: ResizeEdge;
  cursor: string;
  ariaLabel: string;
}> = [
  { edge: 'n', cursor: 'ns-resize', ariaLabel: 'Изменить высоту сверху' },
  { edge: 's', cursor: 'ns-resize', ariaLabel: 'Изменить высоту снизу' },
  { edge: 'e', cursor: 'ew-resize', ariaLabel: 'Изменить ширину справа' },
  { edge: 'w', cursor: 'ew-resize', ariaLabel: 'Изменить ширину слева' },
  { edge: 'nw', cursor: 'nwse-resize', ariaLabel: 'Изменить размер с верхнего левого угла' },
  { edge: 'ne', cursor: 'nesw-resize', ariaLabel: 'Изменить размер с верхнего правого угла' },
  { edge: 'sw', cursor: 'nesw-resize', ariaLabel: 'Изменить размер с нижнего левого угла' },
  { edge: 'se', cursor: 'nwse-resize', ariaLabel: 'Изменить размер с нижнего правого угла' },
];

export const DEFAULT_HOTKEY_SETTINGS: HotkeySettings = {
  winStart: true,
  winX: true,
  winE: true,
  ctrlShiftEsc: true,
  altTab: true,
  winV: true,
};

export interface DesktopHostMeta {
  label: DesktopWindowLabel;
  title: string;
  subtitle: string;
  hotkeyHint: string;
  supportsAlwaysOnTop: boolean;
  moduleStage: string;
}

export const DESKTOP_HOST_META: Record<DesktopWindowLabel, DesktopHostMeta> = {
  explorer: {
    label: 'explorer',
    title: 'Obsidian Explorer',
    subtitle: 'Двухпанельный файловый проводник и быстрый просмотр',
    hotkeyHint: 'Win+E',
    supportsAlwaysOnTop: false,
    moduleStage: 'Окно хоста готово · модуль проводника подключается в Эпике 2',
  },
  task_manager: {
    label: 'task_manager',
    title: 'Obsidian Task Manager',
    subtitle: 'Процессы, датчики, инспектор блокировок и автозагрузка',
    hotkeyHint: 'Ctrl+Shift+Esc',
    supportsAlwaysOnTop: true,
    moduleStage: 'Окно хоста готово · телеметрия и процессы подключаются в Эпике 3',
  },
  screenshot_editor: {
    label: 'screenshot_editor',
    title: 'Скриншоты',
    subtitle: 'Редактор снимков экрана и локальная галерея',
    hotkeyHint: 'Home',
    supportsAlwaysOnTop: false,
    moduleStage: 'Редактор и галерея скриншотов',
  },
  settings: {
    label: 'settings',
    title: 'Настройки PrismBar',
    subtitle: 'Внешний вид, панель задач, инструменты и параметры системы',
    hotkeyHint: '',
    supportsAlwaysOnTop: false,
    moduleStage: 'Настройки PrismBar',
  },
};

export const SHELL_VIEW_KINDS: ReadonlyArray<ShellViewKind> = [
  'taskbar',
  'start',
  'flyout',
  'explorer',
  'task_manager',
  'screenshot_editor',
  'settings',
  'alttab',
  'osd',
  'clipboard',
];

/**
 * Resolves the active window view from `window.location.search` (`?view=...`).
 * Unknown or missing query values fall back to `'taskbar'`.
 */
export function resolveShellView(search: string): ShellViewKind {
  const raw = new URLSearchParams(search).get('view')?.trim().toLowerCase() ?? '';
  switch (raw) {
    case 'start':
    case 'flyout':
    case 'explorer':
    case 'task_manager':
    case 'screenshot_editor':
    case 'settings':
    case 'alttab':
    case 'osd':
    case 'clipboard':
      return raw;
    default:
      return 'taskbar';
  }
}

export function isDesktopWindowView(
  view: ShellViewKind,
): view is 'explorer' | 'task_manager' | 'screenshot_editor' | 'settings' {
  return (
    view === 'explorer' ||
    view === 'task_manager' ||
    view === 'screenshot_editor' ||
    view === 'settings'
  );
}

/**
 * Determines the initial `data-window-hidden` flag on boot (AD-9 §5).
 * In Tauri runtime, all pre-warmed hidden windows start paused until Rust emits
 * `window-visibility` (`visible: true`); dynamically spawned secondary Explorer
 * windows (`explorer-2..8`) are created visible on-demand and start active immediately.
 */
export function initialWindowHiddenForView(
  view: ShellViewKind,
  tauriEnv: boolean,
  windowLabel?: string,
): boolean {
  if (!tauriEnv) return false;
  if (windowLabel && /^explorer-\d+$/.test(windowLabel)) return false;
  if (view === 'settings' || view === 'screenshot_editor') return false;
  return view !== 'taskbar';
}

/**
 * Returns whether a `window-visibility` event targets the current window label.
 */
export function shouldApplyWindowVisibility(
  currentLabel: string,
  payload: WindowVisibilityEvent | null | undefined,
): boolean {
  if (!payload || typeof payload.label !== 'string') return false;
  const target = payload.label.trim().toLowerCase();
  const current = currentLabel.trim().toLowerCase();
  return Boolean(target) && target === current;
}

/**
 * Classifies a pointer coordinate `(x, y)` inside a frameless desktop window
 * `(width x height)` into one of 8 borderless resize hit zones (`6px` edges, `10px` corners),
 * or `null` inside the interactive client interior (AD-9 §1).
 */
export function classifyResizeEdge(
  x: number,
  y: number,
  width: number,
  height: number,
): ResizeEdge | null {
  if (
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return null;
  }

  const nearTopCorner = y >= 0 && y < BORDERLESS_RESIZE_CORNER_PX;
  const nearBottomCorner = y <= height && y > height - BORDERLESS_RESIZE_CORNER_PX;
  const nearLeftCorner = x >= 0 && x < BORDERLESS_RESIZE_CORNER_PX;
  const nearRightCorner = x <= width && x > width - BORDERLESS_RESIZE_CORNER_PX;

  if (nearTopCorner && nearLeftCorner) return 'nw';
  if (nearTopCorner && nearRightCorner) return 'ne';
  if (nearBottomCorner && nearLeftCorner) return 'sw';
  if (nearBottomCorner && nearRightCorner) return 'se';

  const onTop = y >= 0 && y < BORDERLESS_RESIZE_EDGE_PX;
  const onBottom = y <= height && y > height - BORDERLESS_RESIZE_EDGE_PX;
  const onLeft = x >= 0 && x < BORDERLESS_RESIZE_EDGE_PX;
  const onRight = x <= width && x > width - BORDERLESS_RESIZE_EDGE_PX;

  if (onTop) return 'n';
  if (onBottom) return 's';
  if (onLeft) return 'w';
  if (onRight) return 'e';
  return null;
}

export function normalizeHotkeySettings(
  raw: Partial<HotkeySettings> | null | undefined,
): HotkeySettings {
  return {
    winStart: raw?.winStart ?? DEFAULT_HOTKEY_SETTINGS.winStart,
    winX: raw?.winX ?? DEFAULT_HOTKEY_SETTINGS.winX,
    winE: raw?.winE ?? DEFAULT_HOTKEY_SETTINGS.winE,
    ctrlShiftEsc: raw?.ctrlShiftEsc ?? DEFAULT_HOTKEY_SETTINGS.ctrlShiftEsc,
    altTab: raw?.altTab ?? DEFAULT_HOTKEY_SETTINGS.altTab,
    winV: raw?.winV ?? DEFAULT_HOTKEY_SETTINGS.winV,
  };
}

export function mergeHotkeySettings(
  current: Partial<HotkeySettings> | null | undefined,
  patch: HotkeySettingsPatch,
): HotkeySettings {
  const base = normalizeHotkeySettings(current);
  return {
    winStart: patch.winStart ?? base.winStart,
    winX: patch.winX ?? base.winX,
    winE: patch.winE ?? base.winE,
    ctrlShiftEsc: patch.ctrlShiftEsc ?? base.ctrlShiftEsc,
    altTab: patch.altTab ?? base.altTab,
    winV: patch.winV ?? base.winV,
  };
}
