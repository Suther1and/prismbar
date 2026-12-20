import {
  type ExplorerSortBy,
  type ExplorerSortDir,
  type ExplorerStandaloneViewMode,
} from './fileExplorerLogic';
import { isVirtualLocation, normalizeLocationKey } from './explorerSessionLogic';
import type { ContextMenuExtras, ContextShellVerb, FileEntry, OpenWithApp } from './ipc';

export type ContextMenuTargetKind = 'item' | 'canvas';
export type ContextMenuPanelId = 'root' | 'open-with' | 'create-file' | 'sort' | 'view';

export type ContextMenuIconId =
  | 'open'
  | 'tab'
  | 'admin'
  | 'open-with'
  | 'code'
  | 'shell'
  | 'cut'
  | 'copy'
  | 'paste'
  | 'rename'
  | 'zip'
  | 'unzip'
  | 'path'
  | 'terminal'
  | 'pin'
  | 'unpin'
  | 'pane'
  | 'properties'
  | 'trash'
  | 'native'
  | 'folder-plus'
  | 'file-plus'
  | 'refresh'
  | 'sort'
  | 'view'
  | 'hidden'
  | 'explorer'
  | 'eye'
  | 'lock'
  | 'check'
  | 'back';

export interface ContextMenuSeparator {
  kind: 'separator';
  id: string;
}

export interface ContextMenuTagsRowItem {
  kind: 'tags';
  id: 'tags-picker';
}

export interface ContextMenuActionItem {
  kind: 'action';
  id: string;
  label: string;
  icon?: ContextMenuIconId;
  iconData?: string | null;
  shortcut?: string;
  tone?: 'default' | 'danger' | 'muted';
  disabled?: boolean;
  checked?: boolean;
  submenu?: Exclude<ContextMenuPanelId, 'root'>;
  badge?: string;
  verbPayload?: ContextShellVerb;
  appPayload?: OpenWithApp;
}

export type ContextMenuItem =
  | ContextMenuSeparator
  | ContextMenuActionItem
  | ContextMenuTagsRowItem;

export interface ExplorerContextMenuBuildContext {
  targetKind: ContextMenuTargetKind;
  dirPath: string;
  entries: readonly FileEntry[];
  hasClipboardFiles: boolean;
  dualPane: boolean;
  isPinnedFolder: boolean;
  showHidden: boolean;
  sortBy: ExplorerSortBy;
  sortDir: ExplorerSortDir;
  viewMode: ExplorerStandaloneViewMode;
  extras: ContextMenuExtras | null;
  extrasLoading: boolean;
  panel: ContextMenuPanelId;
  /** Optional Story 2.5 extension slot — strictly omitted unless provided. */
  supportsQuickLook?: boolean;
  /** Optional Story 3.4 extension slot — strictly omitted unless provided. */
  supportsLockInspector?: boolean;
  /** Optional Finder-style colored tag picker row — strictly omitted unless opted in. */
  supportsTags?: boolean;
  /** True when the active listing is an aggregated subfolder search result set. */
  isSearchResults?: boolean;
}

export interface ClampMenuInput {
  anchorX: number;
  anchorY: number;
  menuWidth: number;
  menuHeight: number;
  viewportWidth: number;
  viewportHeight: number;
  margin?: number;
}

export interface ClampedMenuPosition {
  x: number;
  y: number;
  flippedX: boolean;
  flippedY: boolean;
}

const EXECUTABLE_EXTENSIONS = new Set(['exe', 'msi', 'bat', 'cmd', 'ps1', 'lnk']);
const CODE_OR_TEXT_EXTENSIONS = new Set([
  'txt',
  'md',
  'markdown',
  'json',
  'jsonc',
  'toml',
  'yaml',
  'yml',
  'xml',
  'csv',
  'log',
  'ini',
  'cfg',
  'env',
  'conf',
  'css',
  'scss',
  'less',
  'html',
  'htm',
  'svg',
  'js',
  'jsx',
  'mjs',
  'cjs',
  'ts',
  'tsx',
  'rs',
  'py',
  'sh',
  'ps1',
  'bat',
  'cmd',
  'sql',
  'c',
  'h',
  'cpp',
  'hpp',
  'go',
  'java',
  'cs',
  'kt',
  'swift',
  'rb',
  'php',
]);

export const MAX_HYDRATED_CONTEXT_VERBS = 6;

export function isRealFsPath(path: string | null | undefined): boolean {
  const clean = (path ?? '').trim();
  if (!clean) return false;
  return !isVirtualLocation(clean);
}

export function isDriveRootPath(path: string | null | undefined): boolean {
  const clean = (path ?? '').trim();
  return /^[a-zA-Z]:\\?$/.test(clean) || clean === '/';
}

export function getParentDir(path: string | null | undefined): string | null {
  const raw = (path ?? '').trim();
  if (!raw || isVirtualLocation(raw) || isDriveRootPath(raw)) return null;
  if (raw.startsWith('\\\\') || raw.includes('\\') || /^[a-zA-Z]:/.test(raw)) {
    const clean = raw.replace(/\//g, '\\').replace(/\\+$/, '');
    if (/^[a-zA-Z]:$/.test(clean)) return null;
    if (clean.startsWith('\\\\')) {
      const parts = clean.slice(2).split('\\').filter(Boolean);
      if (parts.length <= 2) return null;
      return `\\\\${parts.slice(0, -1).join('\\')}`;
    }
    const idx = clean.lastIndexOf('\\');
    if (idx <= 0) return null;
    const parent = clean.slice(0, idx);
    return /^[a-zA-Z]:$/.test(parent) ? `${parent}\\` : parent;
  }
  const cleanPosix = raw.replace(/\/+$/, '');
  if (!cleanPosix || cleanPosix === '/') return null;
  const idx = cleanPosix.lastIndexOf('/');
  if (idx < 0) return null;
  return idx === 0 ? '/' : cleanPosix.slice(0, idx);
}

function resolveExtension(entry: Pick<FileEntry, 'extension' | 'name'>): string {
  const ext = (entry.extension ?? '').trim().toLowerCase().replace(/^\./, '');
  if (ext) return ext;
  const dot = entry.name.lastIndexOf('.');
  if (dot <= 0 || dot >= entry.name.length - 1) return '';
  return entry.name.slice(dot + 1).toLowerCase();
}

const EXTRACTABLE_ARCHIVE_COMPOUND_SUFFIXES = [
  '.tar.gz',
  '.tar.bz2',
  '.tar.xz',
  '.tar.zst',
  '.tar.lz',
  '.tar.lzma',
  '.tar.br',
] as const;

const EXTRACTABLE_ARCHIVE_EXTENSIONS = new Set([
  'zip',
  '7z',
  'rar',
  'tar',
  'tgz',
  'tbz',
  'tbz2',
  'txz',
  'tzst',
  'cbz',
  'jar',
  'whl',
]);

export function isZipFile(entry: Pick<FileEntry, 'isDir' | 'extension' | 'name'>): boolean {
  if (entry.isDir) return false;
  return resolveExtension(entry) === 'zip';
}

export function isExtractableArchive(
  entry: Pick<FileEntry, 'isDir' | 'extension' | 'name'>,
): boolean {
  if (entry.isDir) return false;
  const lowName = entry.name.trim().toLowerCase();
  if (EXTRACTABLE_ARCHIVE_COMPOUND_SUFFIXES.some((s) => lowName.endsWith(s))) {
    return true;
  }
  return EXTRACTABLE_ARCHIVE_EXTENSIONS.has(resolveExtension(entry));
}

export function getArchiveExtractFolderName(archiveName: string): string {
  const trimmed = archiveName.trim();
  const low = trimmed.toLowerCase();
  let stripped = trimmed;

  let matchedCompound = false;
  for (const suffix of EXTRACTABLE_ARCHIVE_COMPOUND_SUFFIXES) {
    if (low.endsWith(suffix)) {
      stripped = trimmed.slice(0, trimmed.length - suffix.length);
      matchedCompound = true;
      break;
    }
  }
  if (!matchedCompound) {
    for (const ext of EXTRACTABLE_ARCHIVE_EXTENSIONS) {
      const suffix = `.${ext}`;
      if (low.endsWith(suffix)) {
        stripped = trimmed.slice(0, trimmed.length - suffix.length);
        break;
      }
    }
  }

  const cleaned = stripped.trim().replace(/[. ]+$/, '');
  return cleaned || 'Архив';
}

export function isExecutableOrScript(
  entry: Pick<FileEntry, 'isDir' | 'extension' | 'name'>,
): boolean {
  if (entry.isDir) return false;
  return EXECUTABLE_EXTENSIONS.has(resolveExtension(entry));
}

export function isCodeOrTextFile(
  entry: Pick<FileEntry, 'isDir' | 'extension' | 'name' | 'category'>,
): boolean {
  if (entry.isDir) return false;
  if (entry.category === 'code') return true;
  return CODE_OR_TEXT_EXTENSIONS.has(resolveExtension(entry));
}

function pushSeparator(items: ContextMenuItem[], id: string): void {
  if (items.length === 0) return;
  if (items[items.length - 1].kind === 'separator') return;
  items.push({ kind: 'separator', id });
}

function trimTrailingSeparator(items: ContextMenuItem[]): ContextMenuItem[] {
  while (items.length > 0 && items[items.length - 1].kind === 'separator') {
    items.pop();
  }
  return items;
}

export function getContextMenuPanelTitle(panel: Exclude<ContextMenuPanelId, 'root'>): string {
  switch (panel) {
    case 'open-with':
      return 'Открыть с помощью';
    case 'create-file':
      return 'Создать файл';
    case 'sort':
      return 'Сортировка';
    case 'view':
      return 'Вид';
  }
}

export function buildExplorerContextMenuItems(
  ctx: ExplorerContextMenuBuildContext,
): ContextMenuItem[] {
  if (ctx.panel === 'open-with') {
    const items: ContextMenuItem[] = [];
    const apps = ctx.extras?.openWith ?? [];
    if (apps.length > 0) {
      for (const app of apps) {
        items.push({
          kind: 'action',
          id: `open-with-app:${app.id}`,
          label: app.name,
          icon: 'open-with',
          iconData: app.iconData,
          badge: app.recommended ? 'Рекомендуется' : undefined,
          appPayload: app,
        });
      }
    } else if (ctx.extrasLoading) {
      items.push({
        kind: 'action',
        id: 'open-with-loading',
        label: 'Поиск приложений…',
        icon: 'open-with',
        tone: 'muted',
        disabled: true,
      });
    } else {
      items.push({
        kind: 'action',
        id: 'open-with-empty',
        label: 'Нет зарегистрированных приложений',
        icon: 'open-with',
        tone: 'muted',
        disabled: true,
      });
    }
    pushSeparator(items, 'sep-open-with-dialog');
    items.push({
      kind: 'action',
      id: 'open-with-dialog',
      label: 'Выбрать другое приложение…',
      icon: 'native',
    });
    return trimTrailingSeparator(items);
  }

  if (ctx.panel === 'create-file') {
    return [
      {
        kind: 'action',
        id: 'create-file-txt',
        label: 'Текстовый документ (.txt)',
        icon: 'file-plus',
      },
      {
        kind: 'action',
        id: 'create-file-md',
        label: 'Markdown (.md)',
        icon: 'file-plus',
      },
      {
        kind: 'action',
        id: 'create-file-custom',
        label: 'Файл с произвольным именем…',
        icon: 'rename',
      },
    ];
  }

  if (ctx.panel === 'sort') {
    return [
      {
        kind: 'action',
        id: 'sort-name',
        label: 'По имени',
        checked: ctx.sortBy === 'name',
      },
      {
        kind: 'action',
        id: 'sort-date',
        label: 'По дате изменения',
        checked: ctx.sortBy === 'date',
      },
      {
        kind: 'action',
        id: 'sort-type',
        label: 'По типу',
        checked: ctx.sortBy === 'type',
      },
      {
        kind: 'action',
        id: 'sort-size',
        label: 'По размеру',
        checked: ctx.sortBy === 'size',
      },
      { kind: 'separator', id: 'sep-sort-dir' },
      {
        kind: 'action',
        id: 'sort-asc',
        label: 'По возрастанию',
        checked: ctx.sortDir === 'asc',
      },
      {
        kind: 'action',
        id: 'sort-desc',
        label: 'По убыванию',
        checked: ctx.sortDir === 'desc',
      },
    ];
  }

  if (ctx.panel === 'view') {
    return [
      {
        kind: 'action',
        id: 'view-list',
        label: 'Таблица',
        shortcut: 'Ctrl+1',
        checked: ctx.viewMode === 'list',
      },
      {
        kind: 'action',
        id: 'view-grid',
        label: 'Сетка',
        shortcut: 'Ctrl+2',
        checked: ctx.viewMode === 'grid',
      },
      {
        kind: 'action',
        id: 'view-columns',
        label: 'Колонки (Miller)',
        shortcut: 'Ctrl+3',
        checked: ctx.viewMode === 'columns',
      },
    ];
  }

  // ================= ROOT PANEL =================
  const items: ContextMenuItem[] = [];

  if (ctx.targetKind === 'canvas') {
    const realDir = isRealFsPath(ctx.dirPath);
    items.push({
      kind: 'action',
      id: 'create-folder',
      label: 'Создать папку',
      icon: 'folder-plus',
      shortcut: 'Ctrl+Shift+N',
      disabled: !realDir,
    });
    items.push({
      kind: 'action',
      id: 'create-file',
      label: 'Создать файл',
      icon: 'file-plus',
      submenu: 'create-file',
      disabled: !realDir,
    });
    items.push({
      kind: 'action',
      id: 'paste',
      label: 'Вставить сюда',
      icon: 'paste',
      shortcut: 'Ctrl+V',
      disabled: !realDir || !ctx.hasClipboardFiles,
    });
    items.push({
      kind: 'action',
      id: 'refresh',
      label: 'Обновить',
      icon: 'refresh',
      shortcut: 'F5',
    });

    pushSeparator(items, 'sep-canvas-view');
    items.push({
      kind: 'action',
      id: 'sort',
      label: 'Сортировка',
      icon: 'sort',
      submenu: 'sort',
    });
    items.push({
      kind: 'action',
      id: 'view',
      label: 'Вид',
      icon: 'view',
      submenu: 'view',
    });
    items.push({
      kind: 'action',
      id: 'toggle-hidden',
      label: 'Показывать скрытые файлы',
      icon: 'hidden',
      shortcut: 'Ctrl+H',
      checked: ctx.showHidden,
    });

    if (realDir) {
      pushSeparator(items, 'sep-canvas-utils');
      items.push({
        kind: 'action',
        id: 'open-terminal',
        label: 'Открыть терминал здесь',
        icon: 'terminal',
      });
      items.push({
        kind: 'action',
        id: 'copy-dir-path',
        label: 'Копировать путь папки',
        icon: 'path',
        shortcut: 'Ctrl+Shift+C',
      });
      items.push({
        kind: 'action',
        id: 'toggle-pin-dir',
        label: ctx.isPinnedFolder ? 'Открепить из избранного' : 'Закрепить в избранном',
        icon: ctx.isPinnedFolder ? 'unpin' : 'pin',
      });

      const hydratedCanvasVerbs = collectHydratedVerbs(ctx.extras, true, false, 4);
      for (const verb of hydratedCanvasVerbs) {
        items.push({
          kind: 'action',
          id: `shell-verb:${verb.id}`,
          label: verb.label,
          icon: verb.source === 'editor' ? 'code' : 'shell',
          iconData: verb.iconData,
          badge: verb.source === 'editor' ? undefined : 'Shell',
          verbPayload: verb,
        });
      }

      items.push({
        kind: 'action',
        id: 'open-in-explorer',
        label: 'Открыть в штатном Проводнике Windows',
        icon: 'explorer',
      });
      items.push({
        kind: 'action',
        id: 'dir-properties',
        label: 'Свойства папки',
        icon: 'properties',
        shortcut: 'Alt+Enter',
      });

      pushSeparator(items, 'sep-canvas-native');
      items.push({
        kind: 'action',
        id: 'native-shell',
        label: 'Системное меню Windows…',
        icon: 'native',
        shortcut: 'Shift+ПКМ',
        tone: 'muted',
      });
    }

    return trimTrailingSeparator(items);
  }

  // ================= ITEM ROOT PANEL =================
  const entries = ctx.entries;
  const single = entries.length === 1 ? entries[0] : null;
  const isMulti = entries.length > 1;
  const allReal = entries.length > 0 && entries.every((e) => isRealFsPath(e.path));
  const anyDriveRoot = entries.some((e) => isDriveRootPath(e.path));
  const isSingleDir = Boolean(single && single.isDir);
  const isSingleFile = Boolean(single && !single.isDir);
  const isSingleArchive = Boolean(single && isExtractableArchive(single));
  const isSingleExe = Boolean(single && isExecutableOrScript(single));
  const isSingleCode = Boolean(single && isCodeOrTextFile(single));

  items.push({
    kind: 'action',
    id: 'open',
    label: 'Открыть',
    icon: 'open',
    shortcut: 'Enter',
    disabled: entries.length === 0,
  });

  if (isSingleDir) {
    items.push({
      kind: 'action',
      id: 'open-new-tab',
      label: 'Открыть в новой вкладке',
      icon: 'tab',
    });
    items.push({
      kind: 'action',
      id: 'open-new-window',
      label: 'Открыть в новом окне',
      icon: 'open',
    });
  }

  const singleParentDir = single ? getParentDir(single.path) : null;
  const isAggregatedParentMismatch = Boolean(
    singleParentDir &&
      isRealFsPath(ctx.dirPath) &&
      normalizeLocationKey(singleParentDir) !== normalizeLocationKey(ctx.dirPath),
  );
  if (
    entries.length === 1 &&
    allReal &&
    Boolean(singleParentDir) &&
    (isVirtualLocation(ctx.dirPath) || Boolean(ctx.isSearchResults) || isAggregatedParentMismatch)
  ) {
    items.push({
      kind: 'action',
      id: 'open-location',
      label: 'Открыть расположение',
      icon: 'tab',
    });
  }

  if (ctx.supportsQuickLook && single) {
    items.push({
      kind: 'action',
      id: 'quick-look',
      label: 'Быстрый просмотр',
      icon: 'eye',
      shortcut: 'Пробел',
    });
  }

  if (isSingleExe && allReal) {
    items.push({
      kind: 'action',
      id: 'run-as-admin',
      label: 'Запустить от имени администратора',
      icon: 'admin',
    });
  }

  if (isSingleFile && allReal) {
    items.push({
      kind: 'action',
      id: 'open-with',
      label: 'Открыть с помощью…',
      icon: 'open-with',
      submenu: 'open-with',
    });
  }

  if (allReal) {
    const showEditors = isSingleDir || isSingleCode;
    const hydratedVerbs = collectHydratedVerbs(
      ctx.extras,
      showEditors,
      isSingleCode,
      MAX_HYDRATED_CONTEXT_VERBS,
    );
    for (const verb of hydratedVerbs) {
      items.push({
        kind: 'action',
        id: `shell-verb:${verb.id}`,
        label: verb.label,
        icon: verb.source === 'editor' ? 'code' : 'shell',
        iconData: verb.iconData,
        badge: verb.source === 'editor' ? undefined : 'Shell',
        verbPayload: verb,
      });
    }
  }

  pushSeparator(items, 'sep-item-fileops');

  items.push({
    kind: 'action',
    id: 'cut',
    label: 'Вырезать',
    icon: 'cut',
    shortcut: 'Ctrl+X',
    disabled: !allReal || anyDriveRoot,
  });
  items.push({
    kind: 'action',
    id: 'copy',
    label: 'Копировать',
    icon: 'copy',
    shortcut: 'Ctrl+C',
    disabled: !allReal || anyDriveRoot,
  });

  if (isSingleDir && allReal) {
    items.push({
      kind: 'action',
      id: 'paste-into',
      label: 'Вставить в папку',
      icon: 'paste',
      shortcut: 'Ctrl+V',
      disabled: !ctx.hasClipboardFiles,
    });
  }

  items.push({
    kind: 'action',
    id: 'rename',
    label: isMulti ? 'Пакетное переименование…' : 'Переименовать',
    icon: 'rename',
    shortcut: 'F2',
    disabled: !allReal || anyDriveRoot,
  });

  if (allReal && !anyDriveRoot) {
    items.push({
      kind: 'action',
      id: 'zip-compress',
      label: 'Сжать в ZIP-архив',
      icon: 'zip',
    });
    if (isSingleArchive) {
      items.push({
        kind: 'action',
        id: 'zip-extract',
        label: 'Распаковать в папку',
        icon: 'unzip',
      });
    }
  }

  pushSeparator(items, 'sep-item-utils');

  items.push({
    kind: 'action',
    id: 'copy-path',
    label: 'Копировать путь',
    icon: 'path',
    shortcut: 'Ctrl+Shift+C',
    disabled: entries.length === 0,
  });

  if (isSingleDir && allReal) {
    items.push({
      kind: 'action',
      id: 'open-terminal',
      label: 'Открыть терминал здесь',
      icon: 'terminal',
    });
  }

  if (entries.length === 1 && allReal) {
    items.push({
      kind: 'action',
      id: 'toggle-pin',
      label: ctx.isPinnedFolder ? 'Открепить из избранного' : 'Закрепить в избранном',
      icon: ctx.isPinnedFolder ? 'unpin' : 'pin',
    });
  }

  if (ctx.dualPane && allReal && !anyDriveRoot) {
    items.push({
      kind: 'action',
      id: 'copy-to-other-pane',
      label: 'Копировать во вторую панель',
      icon: 'pane',
    });
  }

  if (ctx.supportsLockInspector && allReal && !isVirtualLocation(ctx.dirPath)) {
    items.push({
      kind: 'action',
      id: 'inspect-lock',
      label: 'Кто держит файл?',
      icon: 'lock',
      shortcut: 'Ctrl+L',
    });
  }

  items.push({
    kind: 'action',
    id: 'properties',
    label: 'Свойства',
    icon: 'properties',
    shortcut: 'Alt+Enter',
    disabled: entries.length === 0,
  });

  if (ctx.supportsTags && allReal && entries.length > 0) {
    pushSeparator(items, 'sep-item-tags');
    items.push({
      kind: 'tags',
      id: 'tags-picker',
    });
  }

  pushSeparator(items, 'sep-item-danger');

  items.push({
    kind: 'action',
    id: 'trash',
    label: 'Удалить в корзину',
    icon: 'trash',
    shortcut: 'Del',
    tone: 'danger',
    disabled: !allReal || anyDriveRoot,
  });

  if (allReal) {
    items.push({
      kind: 'action',
      id: 'native-shell',
      label: 'Другие расширения Windows…',
      icon: 'native',
      shortcut: 'Shift+ПКМ',
      tone: 'muted',
    });
  }

  return trimTrailingSeparator(items);
}

function collectHydratedVerbs(
  extras: ContextMenuExtras | null,
  includeEditors: boolean,
  includeNotepadForText: boolean,
  cap: number,
): ContextShellVerb[] {
  if (!extras || cap <= 0) return [];
  const out: ContextShellVerb[] = [];
  const seenLabels = new Set<string>();

  if (includeEditors) {
    const editorCap = includeNotepadForText ? 3 : 2;
    let addedEditors = 0;
    for (const ed of extras.editors) {
      if (out.length >= cap || addedEditors >= editorCap) break;
      if (!includeNotepadForText && ed.id === 'editor:notepad') continue;
      const key = ed.label.trim().toLowerCase();
      if (!key || seenLabels.has(key)) continue;
      seenLabels.add(key);
      out.push(ed);
      addedEditors += 1;
    }
  }

  for (const verb of extras.shellVerbs) {
    if (out.length >= cap) break;
    const key = verb.label.trim().toLowerCase();
    if (!key || seenLabels.has(key)) continue;
    seenLabels.add(key);
    out.push(verb);
  }

  return out;
}

/**
 * Pure viewport-clamping geometry for 1-level context menus.
 * Flips left/up when overflowing the right/bottom edges and guarantees all 4 edges stay inside
 * `[margin, viewport - margin]` (integer-rounded to prevent subpixel blur).
 */
export function clampContextMenuPosition(input: ClampMenuInput): ClampedMenuPosition {
  const margin = Math.max(0, Math.round(input.margin ?? 8));
  const vw = Math.max(margin * 2 + 1, Math.round(input.viewportWidth));
  const vh = Math.max(margin * 2 + 1, Math.round(input.viewportHeight));
  const mw = Math.max(1, Math.round(input.menuWidth));
  const mh = Math.max(1, Math.round(input.menuHeight));

  let x = Math.round(input.anchorX);
  let y = Math.round(input.anchorY);
  let flippedX = false;
  let flippedY = false;

  if (x + mw > vw - margin) {
    const candidateX = Math.round(input.anchorX - mw);
    if (candidateX >= margin) {
      x = candidateX;
      flippedX = true;
    } else {
      x = Math.max(margin, vw - mw - margin);
      flippedX = x < Math.round(input.anchorX);
    }
  }
  if (x < margin) {
    x = margin;
  }

  if (y + mh > vh - margin) {
    const candidateY = Math.round(input.anchorY - mh);
    if (candidateY >= margin) {
      y = candidateY;
      flippedY = true;
    } else {
      y = Math.max(margin, vh - mh - margin);
      flippedY = y < Math.round(input.anchorY);
    }
  }
  if (y < margin) {
    y = margin;
  }

  return { x, y, flippedX, flippedY };
}

/** Integer-snapped vertical transform offset for the single sliding highlight track. */
export function computeSlidingTrackOffset(itemTopPx: number): number {
  if (!Number.isFinite(itemTopPx)) return 0;
  return Math.round(itemTopPx);
}

export function isFocusableMenuItem(item: ContextMenuItem | undefined): item is ContextMenuActionItem {
  return Boolean(item && item.kind === 'action' && !item.disabled);
}

export function firstEnabledMenuIndex(items: readonly ContextMenuItem[]): number {
  for (let i = 0; i < items.length; i += 1) {
    if (isFocusableMenuItem(items[i])) return i;
  }
  return -1;
}

export function lastEnabledMenuIndex(items: readonly ContextMenuItem[]): number {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (isFocusableMenuItem(items[i])) return i;
  }
  return -1;
}

export function stepMenuHighlightIndex(
  items: readonly ContextMenuItem[],
  currentIndex: number,
  delta: 1 | -1,
): number {
  const len = items.length;
  if (len === 0) return -1;

  let cursor = currentIndex;
  if (cursor < 0 || cursor >= len) {
    return delta > 0 ? firstEnabledMenuIndex(items) : lastEnabledMenuIndex(items);
  }

  for (let step = 0; step < len; step += 1) {
    cursor = (cursor + delta + len) % len;
    if (isFocusableMenuItem(items[cursor])) {
      return cursor;
    }
  }
  return -1;
}
