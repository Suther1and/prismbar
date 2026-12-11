import type { FileEntry } from './fileExplorerLogic';
import type { BatchRenamePair } from './ipc';

export type BatchCaseMode = 'keep' | 'lower' | 'upper' | 'title';
export type BatchNumberingPosition = 'prefix' | 'suffix';

export interface BatchRenameOptions {
  find: string;
  replace: string;
  useRegex: boolean;
  caseSensitive: boolean;
  preserveExtension: boolean;
  prefix: string;
  suffix: string;
  numberingEnabled: boolean;
  numberingStart: number;
  numberingStep: number;
  numberingPad: number;
  numberingPosition: BatchNumberingPosition;
  caseMode: BatchCaseMode;
}

export const DEFAULT_BATCH_RENAME_OPTIONS: BatchRenameOptions = {
  find: '',
  replace: '',
  useRegex: false,
  caseSensitive: false,
  preserveExtension: true,
  prefix: '',
  suffix: '',
  numberingEnabled: false,
  numberingStart: 1,
  numberingStep: 1,
  numberingPad: 2,
  numberingPosition: 'suffix',
  caseMode: 'keep',
};

export interface BatchRenamePreviewRow {
  oldPath: string;
  oldName: string;
  newName: string;
  isDir: boolean;
  changed: boolean;
  error: string | null;
}

export interface BatchRenamePlan {
  rows: BatchRenamePreviewRow[];
  regexError: string | null;
  hasErrors: boolean;
  changedCount: number;
  validPairs: BatchRenamePair[];
}

const RESERVED_DOS_NAMES = new Set([
  'CON',
  'PRN',
  'AUX',
  'NUL',
  'COM1',
  'COM2',
  'COM3',
  'COM4',
  'COM5',
  'COM6',
  'COM7',
  'COM8',
  'COM9',
  'LPT1',
  'LPT2',
  'LPT3',
  'LPT4',
  'LPT5',
  'LPT6',
  'LPT7',
  'LPT8',
  'LPT9',
]);

/**
 * Splits a filename into `{ stem, ext }` (where `ext` includes the leading `.`).
 * Directories and leading-dot dotfiles without a secondary extension (e.g. `.gitignore`) keep `ext = ''`.
 */
export function splitFilenameStemExt(
  name: string,
  isDir: boolean,
): { stem: string; ext: string } {
  if (isDir) {
    return { stem: name, ext: '' };
  }
  const lastDot = name.lastIndexOf('.');
  if (lastDot > 0 && lastDot < name.length - 1) {
    return {
      stem: name.slice(0, lastDot),
      ext: name.slice(lastDot),
    };
  }
  return { stem: name, ext: '' };
}

/**
 * Computes the `[start, end)` auto-selection range for `F2` inline rename:
 * files auto-select only the stem (excluding `.ext`); folders and dotfiles select the full name.
 */
export function computeRenameSelectionRange(
  name: string,
  isDir: boolean,
): { start: number; end: number } {
  if (!name) return { start: 0, end: 0 };
  const { stem } = splitFilenameStemExt(name, isDir);
  return { start: 0, end: stem.length };
}

/**
 * Client-side mirror of Rust's `validate_windows_filename` for instant inline feedback.
 */
export function validateWindowsFilenameClient(raw: string): {
  valid: boolean;
  trimmed: string;
  error: string | null;
} {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { valid: false, trimmed, error: 'Имя не может быть пустым' };
  }
  if (trimmed === '.' || trimmed === '..') {
    return { valid: false, trimmed, error: 'Недопустимое имя файла или папки' };
  }
  if (trimmed.endsWith('.') || trimmed.endsWith(' ')) {
    return {
      valid: false,
      trimmed,
      error: 'Имя не может заканчиваться точкой или пробелом',
    };
  }
  if (trimmed.length > 255) {
    return {
      valid: false,
      trimmed,
      error: 'Имя слишком длинное (максимум 255 символов)',
    };
  }
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code < 0x20) {
      return {
        valid: false,
        trimmed,
        error: 'Имя содержит недопустимые управляющие символы',
      };
    }
    const ch = trimmed[i];
    if ('/\\<>:"|?*'.includes(ch)) {
      return {
        valid: false,
        trimmed,
        error: `Имя содержит запрещённый символ «${ch}»`,
      };
    }
  }
  const stem = (trimmed.split('.')[0] ?? '').replace(/ +$/g, '').toUpperCase();
  if (RESERVED_DOS_NAMES.has(stem)) {
    return {
      valid: false,
      trimmed,
      error: `Имя «${trimmed}» зарезервировано системой Windows`,
    };
  }
  return { valid: true, trimmed, error: null };
}

function applyCaseTransform(input: string, mode: BatchCaseMode): string {
  switch (mode) {
    case 'lower':
      return input.toLocaleLowerCase('ru-RU');
    case 'upper':
      return input.toLocaleUpperCase('ru-RU');
    case 'title':
      return input.replace(
        /(^|[\s\-_.,()[\]])([^\s\-_.,()[\]])/g,
        (_m, sep: string, first: string) => `${sep}${first.toLocaleUpperCase('ru-RU')}`,
      );
    case 'keep':
    default:
      return input;
  }
}

function escapeRegExpLiteral(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Pure Batch Rename preview & validation engine supporting Find/Replace (plain & regex),
 * Prefix/Suffix, zero-padded Numbering, Case transforms, intra-batch collision detection,
 * and existing non-participating sibling collision checks.
 */
export function computeBatchRenamePlan(
  entries: readonly FileEntry[],
  opts: BatchRenameOptions,
  existingSiblingNames?: ReadonlyMap<string, ReadonlySet<string>> | ReadonlySet<string>,
): BatchRenamePlan {
  let compiledFind: RegExp | null = null;
  let regexError: string | null = null;

  if (opts.find.length > 0) {
    const flags = opts.caseSensitive ? 'g' : 'gi';
    if (opts.useRegex) {
      try {
        compiledFind = new RegExp(opts.find, flags);
      } catch (err) {
        regexError = err instanceof Error ? err.message : 'Некорректное регулярное выражение';
      }
    } else {
      compiledFind = new RegExp(escapeRegExpLiteral(opts.find), flags);
    }
  }

  const parentKeys = entries.map((e) => extractParentDir(e.path));
  const participatingOldScoped = new Set(
    entries.map((e, i) => `${parentKeys[i]}\0${e.name.toLowerCase()}`),
  );

  // Support both per-parent Map<parentDir, Set<name>> (cross-folder safe) and legacy flat Set<name>
  let existingFlatLower: Set<string> | null = null;
  let existingByParentLower: Map<string, Set<string>> | null = null;
  if (existingSiblingNames && 'get' in existingSiblingNames) {
    existingByParentLower = new Map();
    for (const [dir, names] of existingSiblingNames.entries()) {
      const normDir = normalizePathForCompare(dir);
      const set = existingByParentLower.get(normDir) ?? new Set<string>();
      for (const s of names) set.add(s.toLowerCase());
      existingByParentLower.set(normDir, set);
    }
  } else if (existingSiblingNames) {
    existingFlatLower = new Set<string>();
    for (const s of existingSiblingNames) {
      existingFlatLower.add(s.toLowerCase());
    }
  }

  const startNum = Number.isFinite(opts.numberingStart) ? Math.trunc(opts.numberingStart) : 1;
  const stepNum =
    Number.isFinite(opts.numberingStep) && Math.trunc(opts.numberingStep) !== 0
      ? Math.trunc(opts.numberingStep)
      : 1;
  const padDigits = Math.max(1, Math.min(8, Math.trunc(opts.numberingPad || 1)));

  const draftNames: string[] = entries.map((entry, index) => {
    const { stem, ext } = splitFilenameStemExt(entry.name, entry.isDir);
    const keepExt = opts.preserveExtension && !entry.isDir && ext.length > 0;
    let body = keepExt ? stem : entry.name;

    if (compiledFind) {
      body = body.replace(compiledFind, opts.replace);
    }

    if (opts.prefix) {
      body = `${opts.prefix}${body}`;
    }
    if (opts.suffix) {
      body = `${body}${opts.suffix}`;
    }

    if (opts.numberingEnabled) {
      const value = startNum + index * stepNum;
      const sign = value < 0 ? '-' : '';
      const numStr = `${sign}${String(Math.abs(value)).padStart(padDigits, '0')}`;
      body = opts.numberingPosition === 'prefix' ? `${numStr}_${body}` : `${body}_${numStr}`;
    }

    body = applyCaseTransform(body, opts.caseMode);

    if (keepExt) {
      return `${body}${ext}`;
    }
    return body;
  });

  // Count case-insensitive target name occurrences scoped per parent directory
  const targetCounts = new Map<string, number>();
  for (let i = 0; i < draftNames.length; i += 1) {
    const k = draftNames[i].trim().toLowerCase();
    if (k) {
      const scopedKey = `${parentKeys[i]}\0${k}`;
      targetCounts.set(scopedKey, (targetCounts.get(scopedKey) ?? 0) + 1);
    }
  }

  let hasErrors = Boolean(regexError);
  let changedCount = 0;
  const validPairs: BatchRenamePair[] = [];

  const rows: BatchRenamePreviewRow[] = entries.map((entry, idx) => {
    const rawNew = draftNames[idx];
    const check = validateWindowsFilenameClient(rawNew);
    const finalName = check.valid ? check.trimmed : rawNew;
    const changed = finalName !== entry.name;
    let error: string | null = regexError ? null : check.error;

    if (!error && !regexError) {
      const low = finalName.toLowerCase();
      const parentKey = parentKeys[idx];
      const scopedKey = `${parentKey}\0${low}`;
      const siblingHit = existingByParentLower
        ? (existingByParentLower.get(parentKey)?.has(low) ?? false)
        : (existingFlatLower?.has(low) ?? false);

      if ((targetCounts.get(scopedKey) ?? 0) > 1) {
        error = `Дублирующееся имя «${finalName}»`;
      } else if (changed && siblingHit && !participatingOldScoped.has(scopedKey)) {
        error = `«${finalName}» уже существует в папке`;
      }
    }

    if (error) {
      hasErrors = true;
    }
    if (changed) {
      changedCount += 1;
      if (!error && !regexError) {
        validPairs.push({ oldPath: entry.path, newName: finalName });
      }
    }

    return {
      oldPath: entry.path,
      oldName: entry.name,
      newName: finalName,
      isDir: entry.isDir,
      changed,
      error,
    };
  });

  return {
    rows,
    regexError,
    hasErrors,
    changedCount,
    validPairs: hasErrors ? [] : validPairs,
  };
}

function isPosixPath(raw: string): boolean {
  const trimmed = raw.trim();
  return trimmed.startsWith('/') && !trimmed.startsWith('//');
}

function normalizePathForCompare(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (isPosixPath(trimmed)) {
    const collapsed = trimmed.replace(/\/+/g, '/');
    if (collapsed === '/') return '/';
    return collapsed.replace(/\/+$/, '').toLowerCase();
  }
  const s = trimmed.replace(/\//g, '\\').toLowerCase();
  if (/^[a-z]:\\+$/.test(s)) return `${s[0]}:\\`;
  return s.replace(/\\+$/, '');
}

function extractParentDir(raw: string): string {
  const norm = normalizePathForCompare(raw);
  if (!norm || norm === '/' || /^[a-z]:\\$/.test(norm)) return '';
  if (norm.startsWith('/')) {
    const idx = norm.lastIndexOf('/');
    if (idx <= 0) return '/';
    return norm.slice(0, idx);
  }
  const idx = norm.lastIndexOf('\\');
  if (idx < 0) return '';
  if (idx === 2 && norm[1] === ':') return `${norm.slice(0, 2)}\\`;
  return norm.slice(0, idx);
}

function extractDriveRoot(raw: string): string {
  const norm = normalizePathForCompare(raw);
  if (!norm) return '';
  if (norm.startsWith('/')) {
    if (norm.startsWith('/volumes/')) {
      const parts = norm.slice('/volumes/'.length).split('/').filter(Boolean);
      if (parts.length >= 1) return `/volumes/${parts[0]}`;
    }
    return '/';
  }
  if (/^[a-z]:/.test(norm)) return norm.slice(0, 2);
  if (norm.startsWith('\\\\')) {
    const parts = norm.slice(2).split('\\').filter(Boolean);
    if (parts.length >= 2) return `\\\\${parts[0]}\\${parts[1]}`;
  }
  return '';
}

/**
 * Returns `true` if `targetDir` is identical to `sourcePath` or a descendant of `sourcePath`.
 */
export function isSameOrDescendantPath(sourcePath: string, targetDir: string): boolean {
  const src = normalizePathForCompare(sourcePath);
  const dst = normalizePathForCompare(targetDir);
  if (!src || !dst) return false;
  if (src === dst) return true;
  if (src.startsWith('/')) {
    const prefix = src === '/' ? '/' : `${src}/`;
    return dst.startsWith(prefix);
  }
  const prefix = src.endsWith('\\') ? src : `${src}\\`;
  return dst.startsWith(prefix);
}

/**
 * Resolves drop transfer mode (`copy` vs `move`) matching Windows Explorer modifier & drive semantics:
 * `Ctrl` forces Copy, `Shift` forces Move, otherwise same drive = Move and cross-drive = Copy.
 */
export function resolveDropMode(
  sourcePaths: readonly string[],
  targetDir: string,
  ctrlKey: boolean,
  shiftKey: boolean,
): 'copy' | 'move' {
  if (ctrlKey) return 'copy';
  if (shiftKey) return 'move';
  const first = sourcePaths[0];
  if (!first) return 'copy';
  const srcDrive = extractDriveRoot(first);
  const dstDrive = extractDriveRoot(targetDir);
  if (srcDrive && dstDrive && srcDrive === dstDrive) {
    return 'move';
  }
  return 'copy';
}

export type DragDropTargetKind =
  | 'folder'
  | 'tab'
  | 'pane'
  | 'miller-col'
  | 'sidebar'
  | 'pin-favorites'
  | 'trash'
  | 'none';

export interface DragDropTargetResolution {
  kind: DragDropTargetKind;
  targetPath: string | null;
  label: string;
  valid: boolean;
  action: 'copy' | 'move' | 'trash' | 'pin' | 'none';
  favInsertOverId?: string | null;
  favInsertPosition?: 'before' | 'after' | 'end';
}

export interface RawHitTargetInput {
  folderPath?: string | null;
  tabPath?: string | null;
  panePath?: string | null;
  millerColPath?: string | null;
  sidebarPath?: string | null;
  pinFavorites?: { overId?: string | null; position: 'before' | 'after' | 'end' } | null;
  isTrash?: boolean;
  label?: string | null;
}

/**
 * Classifies and validates a hovered pointer/OS drop target against dragged `sourcePaths`.
 */
export function normalizeDragHitTarget(
  hit: RawHitTargetInput | null | undefined,
  sourcePaths: readonly string[],
  mods: { ctrlKey: boolean; shiftKey: boolean },
): DragDropTargetResolution {
  if (!hit || sourcePaths.length === 0) {
    return { kind: 'none', targetPath: null, label: '', valid: false, action: 'none' };
  }

  if (hit.pinFavorites) {
    const hasRealSource = sourcePaths.some((p) => {
      const low = p.trim().toLowerCase();
      return Boolean(low) && !low.startsWith('explorer://') && !low.startsWith('tag:');
    });
    return {
      kind: 'pin-favorites',
      targetPath: null,
      label: 'Избранное',
      valid: hasRealSource,
      action: hasRealSource ? 'pin' : 'none',
      favInsertOverId: hit.pinFavorites.overId ?? null,
      favInsertPosition: hit.pinFavorites.position,
    };
  }

  if (hit.isTrash) {
    const anyVirtual = sourcePaths.some((p) => p.trim().toLowerCase().startsWith('explorer://'));
    return {
      kind: 'trash',
      targetPath: 'explorer://trash',
      label: 'Корзина',
      valid: !anyVirtual,
      action: anyVirtual ? 'none' : 'trash',
    };
  }

  let kind: DragDropTargetKind = 'none';
  let targetPath: string | null = null;
  if (hit.folderPath) {
    kind = 'folder';
    targetPath = hit.folderPath;
  } else if (hit.sidebarPath) {
    kind = 'sidebar';
    targetPath = hit.sidebarPath;
  } else if (hit.tabPath) {
    kind = 'tab';
    targetPath = hit.tabPath;
  } else if (hit.millerColPath) {
    kind = 'miller-col';
    targetPath = hit.millerColPath;
  } else if (hit.panePath) {
    kind = 'pane';
    targetPath = hit.panePath;
  }

  if (!targetPath || kind === 'none') {
    return { kind: 'none', targetPath: null, label: '', valid: false, action: 'none' };
  }

  const lowTarget = targetPath.trim().toLowerCase();
  if (lowTarget === 'explorer://trash') {
    return {
      kind: 'trash',
      targetPath: 'explorer://trash',
      label: 'Корзина',
      valid: true,
      action: 'trash',
    };
  }
  if (lowTarget.startsWith('explorer://')) {
    return { kind, targetPath, label: hit.label ?? '', valid: false, action: 'none' };
  }

  // Reject dropping a folder onto itself or any descendant
  for (const src of sourcePaths) {
    if (isSameOrDescendantPath(src, targetPath)) {
      return { kind, targetPath, label: hit.label ?? '', valid: false, action: 'none' };
    }
  }

  const mode = resolveDropMode(sourcePaths, targetPath, mods.ctrlKey, mods.shiftKey);
  const normTarget = normalizePathForCompare(targetPath);

  // Reject moving items into the exact directory they already occupy (unless Ctrl copy)
  if (mode === 'move') {
    const allAlreadyInside = sourcePaths.every((src) => extractParentDir(src) === normTarget);
    if (allAlreadyInside) {
      return { kind, targetPath, label: hit.label ?? '', valid: false, action: 'none' };
    }
  }

  const fallbackLabel =
    hit.label?.trim() ||
    targetPath.replace(/\\+$/, '').split('\\').filter(Boolean).pop() ||
    targetPath;

  return {
    kind,
    targetPath,
    label: fallbackLabel,
    valid: true,
    action: mode,
  };
}

/**
 * Formats tabular Russian transfer throughput (`Б/с`, `КБ/с`, `МБ/с`, `ГБ/с`).
 */
export function formatTransferSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return '0 Б/с';
  if (bytesPerSec < 1024) return `${Math.round(bytesPerSec)} Б/с`;
  const kb = bytesPerSec / 1024;
  if (kb < 1024) return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} КБ/с`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb >= 100 ? Math.round(mb) : mb.toFixed(1)} МБ/с`;
  const gb = mb / 1024;
  return `${gb.toFixed(2)} ГБ/с`;
}

/**
 * Formats remaining transfer ETA cleanly in Russian (`< 1 с`, `18 с`, `2 мин 05 с`, `1 ч 12 мин`, `—`).
 */
export function formatTransferEta(etaSeconds: number | null | undefined): string {
  if (etaSeconds === null || etaSeconds === undefined || !Number.isFinite(etaSeconds) || etaSeconds < 0) {
    return '—';
  }
  const secs = Math.ceil(etaSeconds);
  if (secs <= 0) return '< 1 с';
  if (secs < 60) return `${secs} с`;
  const mins = Math.floor(secs / 60);
  const remSecs = secs % 60;
  if (mins < 60) {
    return remSecs > 0 ? `${mins} мин ${String(remSecs).padStart(2, '0')} с` : `${mins} мин`;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hours} ч ${String(remMins).padStart(2, '0')} мин`;
}

/**
 * Generates a unique sibling name in mock/client helpers (`"Новая папка (2)"` or `"Файл — копия.txt"`).
 */
export function nextUniqueMockName(
  existingNames: readonly string[],
  desiredName: string,
  isDir: boolean,
  mode: 'create' | 'copy' = 'create',
): string {
  const existingLow = new Set(existingNames.map((n) => n.toLowerCase()));
  const { stem, ext } = splitFilenameStemExt(desiredName, isDir);

  if (mode === 'copy') {
    const first = `${stem} — копия${ext}`;
    if (!existingLow.has(first.toLowerCase())) return first;
    for (let i = 2; i <= 10_000; i += 1) {
      const cand = `${stem} — копия (${i})${ext}`;
      if (!existingLow.has(cand.toLowerCase())) return cand;
    }
    return first;
  }

  if (!existingLow.has(desiredName.toLowerCase())) return desiredName;
  for (let i = 2; i <= 10_000; i += 1) {
    const cand = `${stem} (${i})${ext}`;
    if (!existingLow.has(cand.toLowerCase())) return cand;
  }
  return desiredName;
}
