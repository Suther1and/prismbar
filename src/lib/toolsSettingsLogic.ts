import type { AppWindowGroup } from './ipc';
import type {
  CompanionStatus,
  HotkeyBinding,
  ImportPreview,
  ScreenshotSettings,
  ScreenshotStatus,
  SnapPreset,
  ToolId,
  WindowSnapSettings,
  WindowSnapStatus,
} from './toolsIpc';

export const SNAP_GAP_MIN_PX = 0;
export const SNAP_GAP_MAX_PX = 40;
export const SNAP_BP_MAX = 10_000;

export const SCREENSHOT_HISTORY_LIMIT_MIN = 10;
export const SCREENSHOT_HISTORY_LIMIT_MAX = 5_000;
export const SCREENSHOT_HISTORY_LIMIT_DEFAULT = 500;

export const SCREENSHOT_HISTORY_DAYS_MIN = 0;
export const SCREENSHOT_HISTORY_DAYS_MAX = 3_650;
export const SCREENSHOT_HISTORY_DAYS_DEFAULT = 30;

export interface HotkeyValidationResult {
  ok: boolean;
  error?: string;
}

export interface HotkeyPresetItem {
  id: string;
  label: string;
  binding: HotkeyBinding;
}

export const SCREENSHOT_HOTKEY_PRESETS: readonly HotkeyPresetItem[] = [
  {
    id: 'home',
    label: 'Home',
    binding: { vk: 0x24, ctrl: false, alt: false, shift: false, win: false },
  },
  {
    id: 'printscreen',
    label: 'PrintScreen',
    binding: { vk: 0x2c, ctrl: false, alt: false, shift: false, win: false },
  },
  {
    id: 'f6',
    label: 'F6',
    binding: { vk: 0x75, ctrl: false, alt: false, shift: false, win: false },
  },
  {
    id: 'alt_s',
    label: 'Alt+S',
    binding: { vk: 0x53, ctrl: false, alt: true, shift: false, win: false },
  },
];

export type ToolStatusTone = 'active' | 'disabled' | 'conflict' | 'warn' | 'error';

export interface ToolStatusPill {
  label: string;
  tone: ToolStatusTone;
  needsHelper: boolean;
}

export interface ExclusionCandidate {
  key: string;
  displayName: string;
  exeBasename: string;
  iconKey?: string | null;
  iconData?: string | null;
}

export interface HandoffStatEntry {
  id: string;
  label: string;
  value: string;
}

const BARE_MODIFIER_VKS = new Set<number>([
  0x10, // VK_SHIFT
  0x11, // VK_CONTROL
  0x12, // VK_MENU
  0x5b, // VK_LWIN
  0x5c, // VK_RWIN
  0xa0, // VK_LSHIFT
  0xa1, // VK_RSHIFT
  0xa2, // VK_LCONTROL
  0xa3, // VK_RCONTROL
  0xa4, // VK_LMENU
  0xa5, // VK_RMENU
]);

const SPECIAL_VK_LABELS: Record<number, string> = {
  0x08: 'Backspace',
  0x09: 'Tab',
  0x0d: 'Enter',
  0x13: 'Pause',
  0x14: 'CapsLock',
  0x1b: 'Esc',
  0x20: 'Space',
  0x21: 'PageUp',
  0x22: 'PageDown',
  0x23: 'End',
  0x24: 'Home',
  0x25: 'Left',
  0x26: 'Up',
  0x27: 'Right',
  0x28: 'Down',
  0x2c: 'PrintScreen',
  0x2d: 'Insert',
  0x2e: 'Delete',
  0x6a: 'Num *',
  0x6b: 'Num +',
  0x6d: 'Num -',
  0x6e: 'Num .',
  0x6f: 'Num /',
  0x90: 'NumLock',
  0x91: 'ScrollLock',
  0xba: ';',
  0xbb: '=',
  0xbc: ',',
  0xbd: '-',
  0xbe: '.',
  0xbf: '/',
  0xc0: '`',
  0xdb: '[',
  0xdc: '\\',
  0xdd: ']',
  0xde: "'",
};

const DOM_CODE_TO_VK: Record<string, number> = {
  Backspace: 0x08,
  Tab: 0x09,
  Enter: 0x0d,
  NumpadEnter: 0x0d,
  Pause: 0x13,
  CapsLock: 0x14,
  Escape: 0x1b,
  Space: 0x20,
  PageUp: 0x21,
  PageDown: 0x22,
  End: 0x23,
  Home: 0x24,
  ArrowLeft: 0x25,
  ArrowUp: 0x26,
  ArrowRight: 0x27,
  ArrowDown: 0x28,
  PrintScreen: 0x2c,
  Insert: 0x2d,
  Delete: 0x2e,
  NumpadMultiply: 0x6a,
  NumpadAdd: 0x6b,
  NumpadSubtract: 0x6d,
  NumpadDecimal: 0x6e,
  NumpadDivide: 0x6f,
  NumLock: 0x90,
  ScrollLock: 0x91,
  Semicolon: 0xba,
  Equal: 0xbb,
  Comma: 0xbc,
  Minus: 0xbd,
  Period: 0xbe,
  Slash: 0xbf,
  Backquote: 0xc0,
  BracketLeft: 0xdb,
  Backslash: 0xdc,
  BracketRight: 0xdd,
  Quote: 0xde,
  ShiftLeft: 0x10,
  ShiftRight: 0x10,
  ControlLeft: 0x11,
  ControlRight: 0x11,
  AltLeft: 0x12,
  AltRight: 0x12,
  MetaLeft: 0x5b,
  MetaRight: 0x5c,
  OSLeft: 0x5b,
  OSRight: 0x5c,
};

export function isBareModifierVk(vk: number): boolean {
  return BARE_MODIFIER_VKS.has(vk);
}

export function isAllowedWithoutModifiersVk(vk: number): boolean {
  if (vk === 0x13 || vk === 0x2c || vk === 0x91) return true;
  if (vk >= 0x21 && vk <= 0x24) return true;
  if (vk >= 0x2d && vk <= 0x2e) return true;
  if (vk >= 0x70 && vk <= 0x87) return true;
  return false;
}

export function vkToDisplayLabel(vk: number): string {
  if (!Number.isInteger(vk) || vk <= 0 || vk > 0xfe) {
    return 'Неизвестно';
  }
  const special = SPECIAL_VK_LABELS[vk];
  if (special) return special;
  if (vk >= 0x30 && vk <= 0x39) {
    return String.fromCharCode(vk);
  }
  if (vk >= 0x41 && vk <= 0x5a) {
    return String.fromCharCode(vk);
  }
  if (vk >= 0x60 && vk <= 0x69) {
    return `Num ${vk - 0x60}`;
  }
  if (vk >= 0x70 && vk <= 0x87) {
    return `F${vk - 0x6f}`;
  }
  return `VK 0x${vk.toString(16).toUpperCase().padStart(2, '0')}`;
}

export function formatHotkeyBinding(binding: HotkeyBinding | null | undefined): string {
  if (!binding || !Number.isInteger(binding.vk) || binding.vk <= 0) {
    return 'Не назначена';
  }
  const parts: string[] = [];
  if (binding.ctrl) parts.push('Ctrl');
  if (binding.alt) parts.push('Alt');
  if (binding.shift) parts.push('Shift');
  if (binding.win) parts.push('Win');
  parts.push(vkToDisplayLabel(binding.vk));
  return parts.join('+');
}

export function hotkeyBindingsEqual(
  a: HotkeyBinding | null | undefined,
  b: HotkeyBinding | null | undefined,
): boolean {
  if (!a || !b) return false;
  return (
    a.vk === b.vk &&
    Boolean(a.ctrl) === Boolean(b.ctrl) &&
    Boolean(a.alt) === Boolean(b.alt) &&
    Boolean(a.shift) === Boolean(b.shift) &&
    Boolean(a.win) === Boolean(b.win)
  );
}

/**
 * Resolves a DOM KeyboardEvent (`code` preferred so Russian/non-Latin layouts map
 * cleanly to physical Win32 VK codes, with `key` fallback for PrintScreen/F-keys).
 */
export function domKeyEventToWin32Vk(
  code: string | undefined,
  key?: string | undefined,
): number | null {
  const c = (code ?? '').trim();
  if (c) {
    if (c in DOM_CODE_TO_VK) {
      return DOM_CODE_TO_VK[c];
    }
    const letterMatch = /^Key([A-Z])$/.exec(c);
    if (letterMatch) {
      return letterMatch[1].charCodeAt(0);
    }
    const digitMatch = /^Digit([0-9])$/.exec(c);
    if (digitMatch) {
      return 0x30 + Number(digitMatch[1]);
    }
    const numpadMatch = /^Numpad([0-9])$/.exec(c);
    if (numpadMatch) {
      return 0x60 + Number(numpadMatch[1]);
    }
    const fnMatch = /^F([1-9]|1[0-9]|2[0-4])$/.exec(c);
    if (fnMatch) {
      return 0x6f + Number(fnMatch[1]);
    }
  }

  const k = (key ?? '').trim();
  if (!k) return null;
  if (k === 'PrintScreen') return 0x2c;
  if (k === 'Home') return 0x24;
  if (k === 'End') return 0x23;
  if (k === 'PageUp') return 0x21;
  if (k === 'PageDown') return 0x22;
  if (k === 'Insert') return 0x2d;
  if (k === 'Delete') return 0x2e;
  if (k === 'Pause') return 0x13;
  if (k === 'ScrollLock') return 0x91;
  if (k === 'Escape') return 0x1b;
  if (k === 'Tab') return 0x09;
  if (k === ' ') return 0x20;
  if (k === 'Control') return 0x11;
  if (k === 'Shift') return 0x10;
  if (k === 'Alt') return 0x12;
  if (k === 'Meta' || k === 'OS') return 0x5b;

  const keyFn = /^F([1-9]|1[0-9]|2[0-4])$/.exec(k);
  if (keyFn) {
    return 0x6f + Number(keyFn[1]);
  }
  if (/^[a-zA-Z]$/.test(k)) {
    return k.toUpperCase().charCodeAt(0);
  }
  if (/^[0-9]$/.test(k)) {
    return k.charCodeAt(0);
  }
  return null;
}

export interface KeyCaptureEventLike {
  code?: string;
  key?: string;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  metaKey?: boolean;
}

export function keyboardEventToHotkeyBinding(
  ev: KeyCaptureEventLike,
): HotkeyBinding | null {
  const vk = domKeyEventToWin32Vk(ev.code, ev.key);
  if (vk === null) return null;
  return {
    vk,
    ctrl: Boolean(ev.ctrlKey),
    alt: Boolean(ev.altKey),
    shift: Boolean(ev.shiftKey),
    win: Boolean(ev.metaKey),
  };
}

/**
 * Mirrors Rust `tools_config::validate_hotkey_binding` exactly (`AD-3`, `AD-11`, §3.8).
 */
export function validateHotkeyBinding(binding: HotkeyBinding): HotkeyValidationResult {
  const vk = binding.vk;
  if (!Number.isInteger(vk) || vk <= 0 || vk > 0xfe) {
    return { ok: false, error: 'Некорректный код клавиши' };
  }
  if (vk >= 0x01 && vk <= 0x06) {
    return { ok: false, error: 'Кнопки мыши нельзя назначить горячей клавишей' };
  }
  if (isBareModifierVk(vk)) {
    return {
      ok: false,
      error: 'Нельзя назначить только клавишу-модификатор без основной клавиши',
    };
  }

  const ctrl = Boolean(binding.ctrl);
  const alt = Boolean(binding.alt);
  const shift = Boolean(binding.shift);
  const win = Boolean(binding.win);

  // Emergency native taskbar restore (AD-2)
  if (vk === 0x1b && ctrl && alt && shift) {
    return {
      ok: false,
      error: 'Ctrl+Alt+Shift+Esc зарезервировано для аварийного возврата панели',
    };
  }
  // Task Manager (PrismBar router)
  if (vk === 0x1b && ctrl && shift && !alt && !win) {
    return {
      ok: false,
      error: 'Ctrl+Shift+Esc зарезервировано для диспетчера задач',
    };
  }
  // Alt+Tab / Alt+Shift+Tab (PrismBar router)
  if (vk === 0x09 && alt && !ctrl && !win) {
    return {
      ok: false,
      error: 'Alt+Tab зарезервировано для переключателя окон',
    };
  }
  // Ctrl+Alt+Delete (Windows SAS)
  if (vk === 0x2e && ctrl && alt) {
    return {
      ok: false,
      error: 'Ctrl+Alt+Delete зарезервировано Windows',
    };
  }
  // Router-owned Win chords: Win+E, Win+X, Win+V, Win+L, Win+Space
  if (win && !ctrl && !alt && !shift) {
    if (vk === 0x45) {
      return { ok: false, error: 'Win+E зарезервировано для проводника PrismBar' };
    }
    if (vk === 0x58) {
      return { ok: false, error: 'Win+X зарезервировано для системного меню PrismBar' };
    }
    if (vk === 0x56) {
      return { ok: false, error: 'Win+V зарезервировано для истории буфера обмена' };
    }
    if (vk === 0x4c) {
      return { ok: false, error: 'Win+L зарезервировано для блокировки Windows' };
    }
    if (vk === 0x20) {
      return { ok: false, error: 'Win+Space зарезервировано для смены раскладки' };
    }
  }

  const hasAnyModifier = ctrl || alt || shift || win;
  if (!hasAnyModifier && !isAllowedWithoutModifiersVk(vk)) {
    return {
      ok: false,
      error:
        'Для обычных клавиш требуется модификатор (Ctrl, Alt, Shift или Win); без модификаторов доступны Home, PrintScreen, F1–F24 и навигационные клавиши',
    };
  }

  return { ok: true };
}

function formatBasisPointPercent(bp: number): string {
  const safe = Number.isFinite(bp) ? Math.max(0, Math.min(SNAP_BP_MAX, bp)) : 0;
  const pct = Math.round((safe / 100) * 10) / 10;
  return Number.isInteger(pct) ? `${pct}%` : `${pct.toFixed(1)}%`;
}

/**
 * Formats basis-point width/height (`0..10000`) into clean percentage dimensions,
 * e.g. `7000, 9000` -> `"70% × 90%"`, `6250, 10000` -> `"62.5% × 100%"`.
 */
export function formatPresetDimensions(wBp: number, hBp: number): string {
  return `${formatBasisPointPercent(wBp)} × ${formatBasisPointPercent(hBp)}`;
}

export function hasStandaloneRunning(status: CompanionStatus | null | undefined): boolean {
  return Boolean(status && Array.isArray(status.runningPids) && status.runningPids.length > 0);
}

export function hasStandaloneAutostart(status: CompanionStatus | null | undefined): boolean {
  return Boolean(
    status &&
      Array.isArray(status.autostart) &&
      status.autostart.some((entry) => Boolean(entry.enabled)),
  );
}

export function hasImportablePreviewData(preview: ImportPreview | null | undefined): boolean {
  if (!preview) return false;
  return (
    preview.presets > 0 ||
    preview.exclusions > 0 ||
    preview.learned > 0 ||
    preview.historyItems > 0 ||
    Boolean(preview.hotkey && preview.hotkey.vk > 0)
  );
}

/**
 * Determines whether flipping a tool ON should display `CompanionHandoffModal`
 * instead of toggling directly (`D2`, §1.8).
 */
export function shouldPromptCompanionHandoff(
  status: CompanionStatus | null | undefined,
): boolean {
  if (!status) return false;
  return (
    hasStandaloneRunning(status) ||
    hasStandaloneAutostart(status) ||
    Boolean(status.dataFound) ||
    hasImportablePreviewData(status.preview)
  );
}

export function resolveWindowSnapStatusPill(
  status: WindowSnapStatus | null | undefined,
  settings: Pick<WindowSnapSettings, 'enabled' | 'elevatedWindows'>,
): ToolStatusPill {
  if (!settings.enabled) {
    return { label: 'Выключена', tone: 'disabled', needsHelper: false };
  }
  if (status?.state === 'conflict' || hasStandaloneRunning(status?.standalone)) {
    return { label: 'Конфликт', tone: 'conflict', needsHelper: false };
  }
  if (status?.state === 'error') {
    return { label: 'Ошибка', tone: 'error', needsHelper: false };
  }
  if (settings.elevatedWindows && status && !status.helperReady) {
    return { label: 'Нужен помощник', tone: 'warn', needsHelper: true };
  }
  return { label: 'Активна', tone: 'active', needsHelper: false };
}

export function resolveScreenshotStatusPill(
  status: ScreenshotStatus | null | undefined,
  settings: Pick<ScreenshotSettings, 'enabled'>,
): ToolStatusPill {
  if (!settings.enabled) {
    return { label: 'Выключены', tone: 'disabled', needsHelper: false };
  }
  if (status?.state === 'conflict' || hasStandaloneRunning(status?.standalone)) {
    return { label: 'Конфликт', tone: 'conflict', needsHelper: false };
  }
  if (status?.state === 'error') {
    return { label: 'Ошибка', tone: 'error', needsHelper: false };
  }
  return {
    label: 'Активны',
    tone: 'active',
    needsHelper: Boolean(status && !status.helperReady),
  };
}

export function buildHandoffStats(
  tool: ToolId,
  status: CompanionStatus,
): HandoffStatEntry[] {
  const entries: HandoffStatEntry[] = [];
  const { preview } = status;

  if (tool === 'window_snap') {
    entries.push({
      id: 'presets',
      label: 'Варианты',
      value: String(preview.presets),
    });
    entries.push({
      id: 'exclusions',
      label: 'Исключения',
      value: String(preview.exclusions),
    });
    entries.push({
      id: 'learned',
      label: 'Размеры',
      value: String(preview.learned),
    });
  } else {
    entries.push({
      id: 'hotkey',
      label: 'Клавиша',
      value: preview.hotkey ? formatHotkeyBinding(preview.hotkey) : 'По умолчанию',
    });
    entries.push({
      id: 'history',
      label: 'История',
      value: String(preview.historyItems),
    });
    entries.push({
      id: 'settings',
      label: 'Настройки',
      value: status.dataFound ? 'Найдены' : 'Нет',
    });
  }

  return entries;
}

export function clampSnapGapPx(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(SNAP_GAP_MIN_PX, Math.min(SNAP_GAP_MAX_PX, Math.round(value)));
}

export function clampHistoryLimit(value: number): number {
  if (!Number.isFinite(value)) return SCREENSHOT_HISTORY_LIMIT_DEFAULT;
  return Math.max(
    SCREENSHOT_HISTORY_LIMIT_MIN,
    Math.min(SCREENSHOT_HISTORY_LIMIT_MAX, Math.round(value)),
  );
}

export function clampHistoryDays(value: number): number {
  if (!Number.isFinite(value)) return SCREENSHOT_HISTORY_DAYS_DEFAULT;
  return Math.max(
    SCREENSHOT_HISTORY_DAYS_MIN,
    Math.min(SCREENSHOT_HISTORY_DAYS_MAX, Math.round(value)),
  );
}

export function extractExeBasename(rawPath: string | null | undefined): string {
  const norm = (rawPath ?? '').trim().replace(/\//g, '\\').toLowerCase();
  if (!norm || norm.endsWith('\\')) return '';
  const idx = norm.lastIndexOf('\\');
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

export function deriveCanonicalAppKey(
  group: Pick<AppWindowGroup, 'key' | 'aumid' | 'exePath' | 'name'>,
): { key: string; displayName: string; exeBasename: string } {
  const aumid = (group.aumid ?? '').trim().toLowerCase();
  const exeBasename = extractExeBasename(group.exePath);
  let key = '';
  if (aumid) {
    key = aumid.startsWith('aumid:') ? aumid : `aumid:${aumid}`;
  } else if (exeBasename) {
    key = `exe:${exeBasename}`;
  } else {
    const rawKey = (group.key ?? '').trim().toLowerCase();
    if (rawKey.includes(':')) {
      key = rawKey;
    } else if (rawKey) {
      const base = extractExeBasename(rawKey) || rawKey;
      key = base.endsWith('.exe') ? `exe:${base}` : rawKey;
    }
  }
  const fallbackName = exeBasename ? exeBasename.replace(/\.exe$/i, '') : key;
  const displayName = (group.name ?? '').trim() || fallbackName || 'Приложение';
  return { key, displayName, exeBasename };
}

export function buildExclusionCandidates(
  openGroups: readonly AppWindowGroup[],
  existingExclusions: Record<string, string>,
): ExclusionCandidate[] {
  const excludedKeys = new Set<string>(
    Object.keys(existingExclusions).map((k) => k.trim().toLowerCase()),
  );
  const seen = new Set<string>();
  const out: ExclusionCandidate[] = [];

  for (const group of openGroups) {
    const { key, displayName, exeBasename } = deriveCanonicalAppKey(group);
    if (!key) continue;
    if (exeBasename === 'testbar.exe' || exeBasename === 'prismbar.exe') continue;
    if (excludedKeys.has(key) || (exeBasename && excludedKeys.has(`exe:${exeBasename}`))) {
      continue;
    }
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({
      key,
      displayName,
      exeBasename,
      iconKey: group.iconKey ?? null,
      iconData: group.iconData ?? null,
    });
  }

  return out.sort((a, b) => a.displayName.localeCompare(b.displayName, 'ru'));
}

export function sortSnapPresets(
  presets: Record<string, SnapPreset> | null | undefined,
): Array<{ key: string; preset: SnapPreset }> {
  if (!presets) return [];
  return Object.entries(presets)
    .map(([key, preset]) => ({ key, preset }))
    .sort((a, b) =>
      (a.preset.displayName || a.key).localeCompare(b.preset.displayName || b.key, 'ru'),
    );
}

export function sortExclusions(
  exclusions: Record<string, string> | null | undefined,
): Array<{ key: string; displayName: string }> {
  if (!exclusions) return [];
  return Object.entries(exclusions)
    .map(([key, displayName]) => ({
      key,
      displayName: displayName?.trim() || key,
    }))
    .sort((a, b) => a.displayName.localeCompare(b.displayName, 'ru'));
}
