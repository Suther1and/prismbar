import { matchesQuery } from './layoutMap';

export type FileCategory =
  | 'folder'
  | 'image'
  | 'video'
  | 'audio'
  | 'code'
  | 'archive'
  | 'document'
  | 'app'
  | 'file';

export type ExplorerSortBy = 'name' | 'date' | 'size' | 'type';
export type ExplorerSortDir = 'asc' | 'desc';
export type ExplorerViewMode = 'grid' | 'list';
export type ExplorerStandaloneViewMode = 'list' | 'grid' | 'columns';

export interface BreadcrumbPart {
  name: string;
  path: string;
}

export interface DriveEntry {
  letter: string;
  path: string;
  label: string;
  totalBytes: number;
  freeBytes: number;
  driveType?: 'fixed' | 'removable' | 'network' | 'optical' | 'ramdisk' | 'unknown' | string;
  isRemovable?: boolean;
}

export interface QuickRoot {
  id: string;
  label: string;
  path: string;
  kind: string;
}

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  isHidden: boolean;
  sizeBytes: number;
  modifiedMs: number;
  extension: string;
  category: FileCategory | string;
  hasPreview: boolean;
}

export interface DirectoryListing {
  currentPath: string;
  parentPath: string | null;
  breadcrumbs: BreadcrumbPart[];
  entries: FileEntry[];
  totalCount: number;
  drives: DriveEntry[];
  quickRoots: QuickRoot[];
}

export interface VirtualListRangeParams {
  totalCount: number;
  scrollTop: number;
  viewportHeight: number;
  rowHeight: number;
  overscan?: number;
}

export interface VirtualListRange {
  startIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
  totalHeightPx: number;
}

export interface VirtualGridRangeParams {
  totalCount: number;
  scrollTop: number;
  viewportHeight: number;
  containerWidth: number;
  cellMinWidth: number;
  cellGap: number;
  rowHeight: number;
  overscan?: number;
}

export interface VirtualGridRange {
  columns: number;
  startIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
  totalHeightPx: number;
}

export interface ExplorerHistoryState {
  entries: string[];
  index: number;
}

export interface HistoryNavigationResult {
  state: ExplorerHistoryState;
  path: string | null;
}

const MAX_HISTORY_ENTRIES = 100;

function sanitizeNonNegInt(value: number, fallback = 0): number {
  if (!Number.isFinite(value)) return fallback;
  return Math.max(0, Math.floor(value));
}

function sanitizePositive(value: number, fallback = 1): number {
  if (!Number.isFinite(value) || value <= 0) return fallback;
  return value;
}

function sanitizeNonNeg(value: number, fallback = 0): number {
  if (!Number.isFinite(value) || value < 0) return fallback;
  return value;
}

/**
 * Computes the visible `[startIndex, endIndex)` slice and spacer heights for a virtualized
 * vertical list. Preserves `topSpacerPx + renderedRows * rowHeight + bottomSpacerPx === totalHeightPx`.
 */
export function computeVirtualListRange(params: VirtualListRangeParams): VirtualListRange {
  const totalCount = sanitizeNonNegInt(params.totalCount, 0);
  const rowHeight = sanitizePositive(params.rowHeight, 1);
  const viewportHeight = sanitizeNonNeg(params.viewportHeight, 0);
  const scrollTop = sanitizeNonNeg(params.scrollTop, 0);
  const overscan = sanitizeNonNegInt(params.overscan ?? 4, 4);

  if (totalCount === 0) {
    return {
      startIndex: 0,
      endIndex: 0,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx: 0,
    };
  }

  const totalHeightPx = totalCount * rowHeight;
  const maxScroll = Math.max(0, totalHeightPx - viewportHeight);
  const effectiveScroll = Math.min(scrollTop, maxScroll);

  const firstVisibleRow = Math.floor(effectiveScroll / rowHeight);
  const lastVisibleRowExcl =
    viewportHeight > 0 ? Math.ceil((effectiveScroll + viewportHeight) / rowHeight) : firstVisibleRow;

  const startIndex = Math.max(0, Math.min(totalCount, firstVisibleRow - overscan));
  const endIndex = Math.max(startIndex, Math.min(totalCount, lastVisibleRowExcl + overscan));

  const topSpacerPx = startIndex * rowHeight;
  const bottomSpacerPx = Math.max(0, (totalCount - endIndex) * rowHeight);

  return {
    startIndex,
    endIndex,
    topSpacerPx,
    bottomSpacerPx,
    totalHeightPx,
  };
}

/**
 * Computes responsive column count, visible `[startIndex, endIndex)` item slice (row-aligned),
 * and spacer heights for a virtualized icon/thumbnail grid.
 */
export function computeVirtualGridRange(params: VirtualGridRangeParams): VirtualGridRange {
  const totalCount = sanitizeNonNegInt(params.totalCount, 0);
  const rowHeight = sanitizePositive(params.rowHeight, 1);
  const viewportHeight = sanitizeNonNeg(params.viewportHeight, 0);
  const scrollTop = sanitizeNonNeg(params.scrollTop, 0);
  const cellMinWidth = sanitizePositive(params.cellMinWidth, 96);
  const cellGap = sanitizeNonNeg(params.cellGap, 0);
  const containerWidth = sanitizePositive(params.containerWidth, cellMinWidth);
  const overscan = sanitizeNonNegInt(params.overscan ?? 2, 2);

  const columns = Math.max(1, Math.floor((containerWidth + cellGap) / (cellMinWidth + cellGap)));

  if (totalCount === 0) {
    return {
      columns,
      startIndex: 0,
      endIndex: 0,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx: 0,
    };
  }

  const totalRows = Math.ceil(totalCount / columns);
  const totalHeightPx = totalRows * rowHeight;
  const maxScroll = Math.max(0, totalHeightPx - viewportHeight);
  const effectiveScroll = Math.min(scrollTop, maxScroll);

  const firstVisibleRow = Math.floor(effectiveScroll / rowHeight);
  const lastVisibleRowExcl =
    viewportHeight > 0 ? Math.ceil((effectiveScroll + viewportHeight) / rowHeight) : firstVisibleRow;

  const startRow = Math.max(0, Math.min(totalRows, firstVisibleRow - overscan));
  const endRow = Math.max(startRow, Math.min(totalRows, lastVisibleRowExcl + overscan));

  const startIndex = Math.min(totalCount, startRow * columns);
  const endIndex = Math.min(totalCount, endRow * columns);

  const topSpacerPx = startRow * rowHeight;
  const bottomSpacerPx = Math.max(0, (totalRows - endRow) * rowHeight);

  return {
    columns,
    startIndex,
    endIndex,
    topSpacerPx,
    bottomSpacerPx,
    totalHeightPx,
  };
}

export function normalizeHistoryPath(path: string): string {
  const trimmed = path.trim();
  if (!trimmed) return '';
  if (trimmed.startsWith('/')) {
    let norm = trimmed.replace(/\/+/g, '/');
    while (norm.length > 1 && norm.endsWith('/')) {
      norm = norm.slice(0, -1);
    }
    return norm;
  }
  let norm = trimmed.replace(/\//g, '\\').toLowerCase();
  while (norm.length > 3 && norm.endsWith('\\')) {
    norm = norm.slice(0, -1);
  }
  return norm;
}

export function createHistoryState(initialPath?: string): ExplorerHistoryState {
  const trimmed = initialPath?.trim() ?? '';
  if (!trimmed) {
    return { entries: [], index: -1 };
  }
  return { entries: [trimmed], index: 0 };
}

export function canGoBack(state: ExplorerHistoryState): boolean {
  return state.index > 0 && state.index < state.entries.length;
}

export function canGoForward(state: ExplorerHistoryState): boolean {
  return state.index >= 0 && state.index < state.entries.length - 1;
}

export function pushHistoryPath(
  state: ExplorerHistoryState,
  path: string,
): ExplorerHistoryState {
  const trimmed = path.trim();
  if (!trimmed) return state;

  const current = state.index >= 0 ? state.entries[state.index] : undefined;
  if (current !== undefined && normalizeHistoryPath(current) === normalizeHistoryPath(trimmed)) {
    return state;
  }

  const head = state.index >= 0 ? state.entries.slice(0, state.index + 1) : [];
  let nextEntries = [...head, trimmed];
  if (nextEntries.length > MAX_HISTORY_ENTRIES) {
    nextEntries = nextEntries.slice(nextEntries.length - MAX_HISTORY_ENTRIES);
  }

  return {
    entries: nextEntries,
    index: nextEntries.length - 1,
  };
}

export function navigateHistoryBack(state: ExplorerHistoryState): HistoryNavigationResult {
  if (!canGoBack(state)) {
    return { state, path: null };
  }
  const nextIndex = state.index - 1;
  return {
    state: {
      entries: state.entries,
      index: nextIndex,
    },
    path: state.entries[nextIndex] ?? null,
  };
}

export function navigateHistoryForward(state: ExplorerHistoryState): HistoryNavigationResult {
  if (!canGoForward(state)) {
    return { state, path: null };
  }
  const nextIndex = state.index + 1;
  return {
    state: {
      entries: state.entries,
      index: nextIndex,
    },
    path: state.entries[nextIndex] ?? null,
  };
}

const CATEGORY_LABELS_RU: Record<string, string> = {
  folder: 'Папка',
  image: 'Изображение',
  video: 'Видео',
  audio: 'Аудио',
  code: 'Код',
  archive: 'Архив',
  document: 'Документ',
  app: 'Приложение',
  file: 'Файл',
};

export function getEntryTypeLabel(
  entry: Pick<FileEntry, 'isDir' | 'category' | 'extension'>,
): string {
  if (entry.isDir || entry.category === 'folder') {
    return 'Папка';
  }
  const base = CATEGORY_LABELS_RU[entry.category] ?? 'Файл';
  const ext = entry.extension.trim().replace(/^\./, '').toUpperCase();
  return ext ? `${base} ${ext}` : base;
}

/**
 * Filters directory entries client-side using `matchesQuery` (`src/lib/layoutMap.ts`)
 * so wrong-keyboard-layout RU↔EN queries match seamlessly across name, extension, and type label.
 */
export function filterDirectoryEntries(entries: FileEntry[], rawQuery: string): FileEntry[] {
  const trimmed = rawQuery.trim();
  if (!trimmed || entries.length === 0) {
    return entries;
  }

  const terms = trimmed.split(/\s+/).filter(Boolean);

  return entries.filter((entry) => {
    const typeLabel = getEntryTypeLabel(entry);
    if (matchesQuery(trimmed, entry.name, entry.extension, typeLabel).matched) {
      return true;
    }
    if (terms.length > 1) {
      return terms.every(
        (term) => matchesQuery(term, entry.name, entry.extension, typeLabel).matched,
      );
    }
    return false;
  });
}

function formatScaledUnit(value: number): string {
  const rounded = Math.round(value * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

export interface FolderSizeSummary {
  sizeBytes: number;
  itemCount: number;
  truncated: boolean;
}

export function formatRussianCount(
  count: number,
  one: string,
  few: string,
  many: string,
): string {
  const safe = sanitizeNonNegInt(count, 0);
  const mod100 = safe % 100;
  const mod10 = mod100 % 10;
  if (mod100 >= 11 && mod100 <= 19) return `${safe} ${many}`;
  if (mod10 === 1) return `${safe} ${one}`;
  if (mod10 >= 2 && mod10 <= 4) return `${safe} ${few}`;
  return `${safe} ${many}`;
}

export function formatItemCountRu(count: number): string {
  return formatRussianCount(count, 'элемент', 'элемента', 'элементов');
}

export function formatObjectCountRu(count: number): string {
  return formatRussianCount(count, 'объект', 'объекта', 'объектов');
}

export function formatFolderSizeLabel(summary: FolderSizeSummary): string {
  const base = formatFileSize(summary.sizeBytes, false);
  const prefix = summary.truncated ? '> ' : '';
  return `${prefix}${base} · ${formatItemCountRu(summary.itemCount)}`;
}

export function formatFileSize(bytes: number, isDir = false): string {
  if (isDir) return '—';
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 Б';
  if (bytes < 1024) return `${Math.floor(bytes)} Б`;

  const kb = bytes / 1024;
  if (kb < 1024) return `${formatScaledUnit(kb)} КБ`;

  const mb = kb / 1024;
  if (mb < 1024) return `${formatScaledUnit(mb)} МБ`;

  const gb = mb / 1024;
  if (gb < 1024) return `${formatScaledUnit(gb)} ГБ`;

  const tb = gb / 1024;
  return `${formatScaledUnit(tb)} ТБ`;
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function isSameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

export function formatFileDate(modifiedMs: number, nowMs: number = Date.now()): string {
  if (!Number.isFinite(modifiedMs) || modifiedMs <= 0) {
    return '—';
  }
  const date = new Date(modifiedMs);
  if (Number.isNaN(date.getTime())) {
    return '—';
  }

  const hhmm = `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
  const now = new Date(nowMs);
  if (!Number.isNaN(now.getTime())) {
    if (isSameDay(date, now)) {
      return `Сегодня, ${hhmm}`;
    }
    const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
    if (isSameDay(date, yesterday)) {
      return `Вчера, ${hhmm}`;
    }
  }

  return `${pad2(date.getDate())}.${pad2(date.getMonth() + 1)}.${date.getFullYear()} ${hhmm}`;
}

export function defaultSortDirForField(field: ExplorerSortBy): ExplorerSortDir {
  return field === 'date' || field === 'size' ? 'desc' : 'asc';
}

/**
 * Computes the minimal target `scrollTop` that brings a virtualized list item at `index`
 * cleanly into view (or returns `currentScrollTop` unchanged when already visible).
 */
export function computeScrollTopForListIndex(
  index: number,
  currentScrollTop: number,
  viewportHeight: number,
  rowHeight: number,
): number {
  const safeIdx = sanitizeNonNegInt(index, 0);
  const safeRow = sanitizePositive(rowHeight, 1);
  const safeView = sanitizeNonNeg(viewportHeight, 0);
  const safeScroll = sanitizeNonNeg(currentScrollTop, 0);
  const itemTop = safeIdx * safeRow;
  const itemBottom = itemTop + safeRow;
  if (safeView <= 0) return itemTop;
  if (itemTop < safeScroll) return itemTop;
  if (itemBottom > safeScroll + safeView) {
    return Math.max(0, itemBottom - safeView);
  }
  return safeScroll;
}

/**
 * Computes the minimal target `scrollTop` that brings a virtualized grid item at `index`
 * cleanly into view for a given `columns` count and `rowHeight`.
 */
export function computeScrollTopForGridIndex(
  index: number,
  columns: number,
  currentScrollTop: number,
  viewportHeight: number,
  rowHeight: number,
): number {
  const safeCols = Math.max(1, sanitizeNonNegInt(columns, 1));
  const rowIndex = Math.floor(sanitizeNonNegInt(index, 0) / safeCols);
  return computeScrollTopForListIndex(rowIndex, currentScrollTop, viewportHeight, rowHeight);
}

/**
 * Computes the index of the first breadcrumb segment that fits inside `availableWidth`
 * without clipping the current (last) folder segment.
 *
 * - Returns `0` when all segments fit (no overflow button needed).
 * - Otherwise reserves `overflowTriggerWidth + gapPx` on the left for the collapsed-ancestors
 *   trigger (`… >`) and keeps as many trailing parent segments + the current folder as fit.
 * - Always returns at most `segmentWidths.length - 1` so the current folder stays visible
 *   (truncating via CSS ellipsis if even the single current folder exceeds `availableWidth`).
 */
export function computeVisibleBreadcrumbStartIndex(
  segmentWidths: readonly number[],
  availableWidth: number,
  overflowTriggerWidth: number,
  gapPx = 1,
): number {
  const count = segmentWidths.length;
  if (count <= 1) return 0;

  const safeAvailable = sanitizeNonNeg(availableWidth, 0);
  if (safeAvailable <= 0) return 0;

  const safeGap = sanitizeNonNeg(gapPx, 0);
  const safeOverflow = sanitizeNonNeg(overflowTriggerWidth, 0);

  let totalWidth = 0;
  for (let i = 0; i < count; i += 1) {
    totalWidth += sanitizeNonNeg(segmentWidths[i] ?? 0, 0);
  }
  totalWidth += Math.max(0, count - 1) * safeGap;

  if (totalWidth <= safeAvailable) {
    return 0;
  }

  const budget = Math.max(0, safeAvailable - safeOverflow - safeGap);
  let start = count - 1;
  let used = sanitizeNonNeg(segmentWidths[count - 1] ?? 0, 0);

  for (let i = count - 2; i >= 1; i -= 1) {
    const segWidth = sanitizeNonNeg(segmentWidths[i] ?? 0, 0);
    if (used + safeGap + segWidth <= budget) {
      used += safeGap + segWidth;
      start = i;
    } else {
      break;
    }
  }

  return start;
}
