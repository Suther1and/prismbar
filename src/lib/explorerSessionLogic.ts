import {
  createHistoryState,
  normalizeHistoryPath,
  pushHistoryPath,
  type BreadcrumbPart,
  type DirectoryListing,
  type DriveEntry,
  type ExplorerHistoryState,
  type ExplorerSortBy,
  type ExplorerSortDir,
  type ExplorerStandaloneViewMode,
  type FileEntry,
  type QuickRoot,
} from './fileExplorerLogic';
import { swapLayout } from './layoutMap';
import type {
  BatchRenamePair,
  BatchRenameResult,
  ContextMenuExtras,
  ContextShellVerb,
  ExplorerFavorite,
  ExplorerPaneSession,
  ExplorerSearchFilter,
  ExplorerSearchMatch,
  ExplorerSessionConfig,
  ExplorerSessionPatch,
  ExplorerTabSession,
  ExplorerTagDef,
  FileClipboardState,
  FolderSizeUpdate,
  FolderSortPref,
  ItemInspectorDetails,
  ItemPropertiesDetails,
  OpenWithApp,
  QuickLookKind,
  QuickLookSession,
  Sha256Result,
  TransferConflictAction,
  TransferConflictInfo,
  TransferProgressEvent,
  TransferRequest,
  UndoResult,
  UndoStatus,
  ZipCompressRequest,
  ZipExtractRequest,
} from './ipc';
import {
  isSameOrDescendantPath,
  nextUniqueMockName,
  resolveDropMode,
  validateWindowsFilenameClient,
} from './explorerFileOpsLogic';

export const VIRTUAL_NEWTAB_URI = 'explorer://newtab';
export const VIRTUAL_RECENT_URI = 'explorer://recent';
export const VIRTUAL_TRASH_URI = 'explorer://trash';
export const VIRTUAL_NETWORK_URI = 'explorer://network';
export const VIRTUAL_TAG_PREFIX = 'tag:';

export const GRID_TILE_MIN_PX = 92;
export const GRID_TILE_MAX_PX = 252;
export const GRID_TILE_DEFAULT_PX = 124;
export const GRID_TILE_STEP_PX = 16;
/** Ctrl+Wheel content zoom for the List and Columns views (percent). */
export const LIST_ZOOM_STEPS_PCT: readonly number[] = [80, 90, 100, 115, 130, 150, 175, 200];
export const LIST_ZOOM_DEFAULT_PCT = 100;
/** A mouse notch reports ~100; touchpad pinch reports single digits that must add up. */
export const ZOOM_WHEEL_THRESHOLD = 40;
export const MAX_CLOSED_TAB_STACK = 24;
export const MAX_TABS_PER_PANE = 64;
export const MAX_FAVORITES = 64;
export const MAX_FOLDER_SORT_PREFS = 250;
export const MAX_TAG_DEFS = 32;
export const MAX_FILE_TAGS = 5_000;

export const DEFAULT_EXPLORER_TAGS: readonly ExplorerTagDef[] = [
  { id: 'red', label: 'Красный', color: '#e05252' },
  { id: 'orange', label: 'Оранжевый', color: '#d95826' },
  { id: 'yellow', label: 'Жёлтый', color: '#d9a42b' },
  { id: 'green', label: 'Зелёный', color: '#2ea06b' },
  { id: 'blue', label: 'Синий', color: '#38bdf8' },
  { id: 'purple', label: 'Фиолетовый', color: '#9b7bf7' },
  { id: 'gray', label: 'Серый', color: '#8b8b9b' },
];

export const MOCK_DEFAULT_PATH = 'D:\\Projects\\PrismBar';
export const MOCK_STRESS_10K_PATH = 'D:\\Archive\\Stress10k';
export const MOCK_EMPTY_PATH = 'D:\\Archive\\EmptyFolder';

export type ExplorerPaneId = 'left' | 'right';

export interface ExplorerTabState {
  id: string;
  path: string;
  label: string;
  history: ExplorerHistoryState;
  viewMode: ExplorerStandaloneViewMode;
  sortBy: ExplorerSortBy;
  sortDir: ExplorerSortDir;
  scrollTop: number;
  selectedPaths: string[];
  anchorPath: string | null;
}

export interface ClosedTabRecord {
  pane: ExplorerPaneId;
  index: number;
  tab: ExplorerTabState;
}

export interface ExplorerPaneState {
  tabs: ExplorerTabState[];
  activeTabId: string;
}

export interface ExplorerWorkspaceState {
  left: ExplorerPaneState;
  right: ExplorerPaneState;
  dualPane: boolean;
  activePane: ExplorerPaneId;
  sidebarCollapsed: boolean;
  showHidden: boolean;
  gridTileSize: number;
  listZoomPct: number;
  inspectorOpen: boolean;
  showFolderSizes: boolean;
  favorites: ExplorerFavorite[];
  favoritesSeeded: boolean;
  folderSortPrefs: Record<string, FolderSortPref>;
  tagDefs: ExplorerTagDef[];
  fileTags: Record<string, string[]>;
  closedTabs: ClosedTabRecord[];
}

export interface CloseTabResult {
  state: ExplorerWorkspaceState;
  shouldHideWindow: boolean;
}

export interface OpenLocationApplyResult {
  state: ExplorerWorkspaceState;
  pane: ExplorerPaneId;
  tabId: string;
  selectPath: string | null;
  reusedTab: boolean;
  applied: boolean;
}

export interface PendingExplorerHandoffTx {
  requestId: string;
  pane: ExplorerPaneId;
  tabId: string;
  expectedDirKey: string;
  isNewTab: boolean;
  selectPath: string | null;
  afterFetchSeq?: number;
}

export interface PendingTabSelection {
  dirKey: string;
  selectPath: string;
  at: number;
}

export const SAME_DIR_PENDING_SELECT_GRACE_MS = 1500;

/**
 * Resolves the next pending reveal-selection record for a tab on `open_location` handoff:
 * - A non-empty `selectPath` replaces any prior pending selection.
 * - A null/empty `selectPath` preserves an active pending selection for the exact same normalized
 *   directory within `graceMs` (1500ms) so late/fallback null handoffs never wipe a reveal target.
 */
export function resolvePendingSelectAfterHandoff(
  existing: PendingTabSelection | undefined,
  targetDirKey: string,
  selectPath: string | null,
  nowMs = Date.now(),
  graceMs = SAME_DIR_PENDING_SELECT_GRACE_MS,
): PendingTabSelection | null {
  const cleanSel = selectPath?.trim() || null;
  if (cleanSel) {
    return {
      dirKey: targetDirKey,
      selectPath: cleanSel,
      at: nowMs,
    };
  }
  if (
    existing &&
    existing.dirKey === targetDirKey &&
    nowMs >= existing.at &&
    nowMs - existing.at <= graceMs
  ) {
    return existing;
  }
  return null;
}

export type ExplorerHandoffTxVerdict = 'pending' | 'ack_ok' | 'ack_fail';

let tabIdCounter = 1;

function nextId(prefix: string): string {
  tabIdCounter += 1;
  return `${prefix}-${Date.now().toString(36)}-${tabIdCounter.toString(36)}`;
}

export function isTagLocation(path: string | null | undefined): boolean {
  if (!path) return false;
  return path.trim().toLowerCase().startsWith(VIRTUAL_TAG_PREFIX);
}

export function getTagIdFromLocation(path: string | null | undefined): string | null {
  if (!isTagLocation(path)) return null;
  const tagId = path!.trim().slice(VIRTUAL_TAG_PREFIX.length).trim().toLowerCase();
  return tagId || null;
}

export function makeTagLocation(tagId: string): string {
  return `${VIRTUAL_TAG_PREFIX}${tagId.trim().toLowerCase()}`;
}

export function isNewTabLocation(path: string | null | undefined): boolean {
  if (!path) return false;
  return path.trim().toLowerCase().replace(/\/+$/, '') === VIRTUAL_NEWTAB_URI;
}

export function isVirtualLocation(path: string | null | undefined): boolean {
  if (!path) return false;
  const low = path.trim().toLowerCase();
  return low.startsWith('explorer://') || low.startsWith(VIRTUAL_TAG_PREFIX);
}

export function normalizeLocationKey(path: string | null | undefined): string {
  const trimmed = path?.trim() ?? '';
  if (!trimmed) return '';
  if (isTagLocation(trimmed)) {
    const tagId = getTagIdFromLocation(trimmed);
    return tagId ? makeTagLocation(tagId) : '';
  }
  if (trimmed.toLowerCase().startsWith('explorer://')) {
    return trimmed.toLowerCase().replace(/\/+$/, '');
  }
  return normalizeHistoryPath(trimmed);
}

export function deriveTabLabel(path: string, tagDefs?: readonly ExplorerTagDef[]): string {
  const trimmed = path.trim();
  const tagId = getTagIdFromLocation(trimmed);
  if (tagId) {
    const found = (tagDefs ?? DEFAULT_EXPLORER_TAGS).find((t) => t.id === tagId);
    return found ? `Тег: ${found.label}` : 'Тег';
  }
  const low = trimmed.toLowerCase().replace(/\/+$/, '');
  if (low === VIRTUAL_NEWTAB_URI) return 'Новая вкладка';
  if (low === VIRTUAL_RECENT_URI) return 'Недавние';
  if (low === VIRTUAL_TRASH_URI) return 'Корзина';
  if (low === VIRTUAL_NETWORK_URI) return 'Сеть';
  if (!trimmed) return 'Проводник';

  const normalized = trimmed.replace(/\//g, '\\');
  if (/^[a-zA-Z]:\\?$/.test(normalized)) {
    return `Диск ${normalized[0].toUpperCase()}:`;
  }
  const parts = normalized.split('\\').filter(Boolean);
  return parts[parts.length - 1] || trimmed;
}

export type ExplorerTabIconKind =
  | 'newtab'
  | 'desktop'
  | 'downloads'
  | 'documents'
  | 'pictures'
  | 'music'
  | 'videos'
  | 'home'
  | 'drive'
  | 'recent'
  | 'trash'
  | 'network'
  | 'tag'
  | 'folder';

export interface ExplorerTabDisplay {
  label: string;
  iconKind: ExplorerTabIconKind;
  customIconId?: string;
  tagColor?: string;
  tagColors: string[];
  tooltip: string;
  isNewTab: boolean;
}

export interface ResolveExplorerTabDisplayInput {
  path: string;
  quickRoots?: readonly QuickRoot[];
  drives?: readonly DriveEntry[];
  favorites?: readonly ExplorerFavorite[];
  tagDefs?: readonly ExplorerTagDef[];
  tagDefsMap?: ReadonlyMap<string, ExplorerTagDef>;
  fileTags?: Record<string, string[]>;
}

const KNOWN_USER_SUBFOLDER_DISPLAY: Record<
  string,
  { label: string; iconKind: ExplorerTabIconKind }
> = {
  desktop: { label: 'Рабочий стол', iconKind: 'desktop' },
  downloads: { label: 'Загрузки', iconKind: 'downloads' },
  documents: { label: 'Документы', iconKind: 'documents' },
  pictures: { label: 'Изображения', iconKind: 'pictures' },
  music: { label: 'Музыка', iconKind: 'music' },
  videos: { label: 'Видео', iconKind: 'videos' },
};

function mapQuickRootKindToTabDisplay(
  kind: string | null | undefined,
  fallbackLabel?: string,
): { label: string; iconKind: ExplorerTabIconKind } | null {
  switch (kind?.trim().toLowerCase()) {
    case 'desktop':
      return { label: fallbackLabel?.trim() || 'Рабочий стол', iconKind: 'desktop' };
    case 'downloads':
      return { label: fallbackLabel?.trim() || 'Загрузки', iconKind: 'downloads' };
    case 'documents':
      return { label: fallbackLabel?.trim() || 'Документы', iconKind: 'documents' };
    case 'pictures':
      return { label: fallbackLabel?.trim() || 'Изображения', iconKind: 'pictures' };
    case 'music':
      return { label: fallbackLabel?.trim() || 'Музыка', iconKind: 'music' };
    case 'videos':
      return { label: fallbackLabel?.trim() || 'Видео', iconKind: 'videos' };
    case 'home':
      return { label: 'Профиль', iconKind: 'home' };
    default:
      return null;
  }
}

/**
 * Resolves rich display metadata for an Explorer tab or Smart Hub card:
 * localized Russian name, crisp outline icon kind, tag/favorite accent colors, and tooltip.
 */
export function resolveExplorerTabDisplay(
  input: ResolveExplorerTabDisplayInput,
): ExplorerTabDisplay {
  const trimmed = (input.path ?? '').trim();
  const defsList = input.tagDefs ?? DEFAULT_EXPLORER_TAGS;
  const defsMap =
    input.tagDefsMap ?? new Map<string, ExplorerTagDef>(defsList.map((t) => [t.id, t]));

  if (isNewTabLocation(trimmed)) {
    return {
      label: 'Новая вкладка',
      iconKind: 'newtab',
      tagColors: [],
      tooltip: 'Новая вкладка',
      isNewTab: true,
    };
  }

  const tagId = getTagIdFromLocation(trimmed);
  if (tagId) {
    const found = defsMap.get(tagId) ?? defsList.find((t) => t.id === tagId);
    const label = found ? `Тег: ${found.label}` : 'Тег';
    return {
      label,
      iconKind: 'tag',
      tagColor: found?.color,
      tagColors: found?.color ? [found.color] : [],
      tooltip: label,
      isNewTab: false,
    };
  }

  const low = trimmed.toLowerCase().replace(/\/+$/, '');
  if (low === VIRTUAL_RECENT_URI) {
    return {
      label: 'Недавние',
      iconKind: 'recent',
      tagColors: [],
      tooltip: 'Недавние файлы',
      isNewTab: false,
    };
  }
  if (low === VIRTUAL_TRASH_URI) {
    return {
      label: 'Корзина',
      iconKind: 'trash',
      tagColors: [],
      tooltip: 'Корзина',
      isNewTab: false,
    };
  }
  if (low === VIRTUAL_NETWORK_URI) {
    return {
      label: 'Сеть',
      iconKind: 'network',
      tagColors: [],
      tooltip: 'Сеть',
      isNewTab: false,
    };
  }

  if (!trimmed) {
    return {
      label: 'Проводник',
      iconKind: 'folder',
      tagColors: [],
      tooltip: 'Проводник',
      isNewTab: false,
    };
  }

  const normKey = normalizeLocationKey(trimmed);
  const tagIds = getTagsForPath(input.fileTags, trimmed);
  const tagColors: string[] = [];
  for (const id of tagIds) {
    const c = defsMap.get(id)?.color;
    if (c && !tagColors.includes(c)) tagColors.push(c);
  }
  const matchedFavorite = input.favorites?.find((f) => normalizeLocationKey(f.path) === normKey);
  const resolvedTagColor =
    resolveFolderTagColor(tagIds, defsMap) ?? matchedFavorite?.color ?? undefined;
  const effectiveColors =
    tagColors.length > 0 ? tagColors : resolvedTagColor ? [resolvedTagColor] : [];

  const normalized = trimmed.replace(/\//g, '\\');
  if (/^[a-zA-Z]:\\?$/.test(normalized)) {
    const letter = `${normalized[0].toUpperCase()}:`;
    const canonicalDrivePath = `${letter}\\`;
    const matchedDrive = input.drives?.find(
      (d) =>
        d.letter.trim().toUpperCase() === letter ||
        normalizeLocationKey(d.path) === normalizeLocationKey(canonicalDrivePath),
    );
    const volLabel = matchedDrive?.label?.trim();
    const label = volLabel
      ? volLabel.toUpperCase().includes(letter)
        ? volLabel
        : `${volLabel} (${letter})`
      : `Диск ${letter}`;
    return {
      label,
      iconKind: 'drive',
      ...(resolvedTagColor ? { tagColor: resolvedTagColor } : {}),
      tagColors: effectiveColors,
      tooltip: volLabel ? `${volLabel} (${canonicalDrivePath})` : `Диск ${canonicalDrivePath}`,
      isNewTab: false,
    };
  }

  const matchedRoot = input.quickRoots?.find((qr) => normalizeLocationKey(qr.path) === normKey);
  if (matchedRoot) {
    const mapped = mapQuickRootKindToTabDisplay(matchedRoot.kind, matchedRoot.label);
    if (mapped) {
      return {
        label: mapped.label,
        iconKind: mapped.iconKind,
        ...(resolvedTagColor ? { tagColor: resolvedTagColor } : {}),
        tagColors: effectiveColors,
        tooltip: trimmed,
        isNewTab: false,
      };
    }
  }

  const cleanNoTrailing = normalized.replace(/\\+$/, '');
  if (/^[a-zA-Z]:\\users\\[^\\]+$/i.test(cleanNoTrailing)) {
    return {
      label: 'Профиль',
      iconKind: 'home',
      ...(resolvedTagColor ? { tagColor: resolvedTagColor } : {}),
      tagColors: effectiveColors,
      tooltip: trimmed,
      isNewTab: false,
    };
  }

  const knownSubMatch = cleanNoTrailing.match(
    /^[a-zA-Z]:\\users\\[^\\]+(?:\\onedrive)?\\(desktop|downloads|documents|pictures|music|videos)$/i,
  );
  if (knownSubMatch) {
    const known = KNOWN_USER_SUBFOLDER_DISPLAY[knownSubMatch[1].toLowerCase()];
    if (known) {
      return {
        label: known.label,
        iconKind: known.iconKind,
        ...(resolvedTagColor ? { tagColor: resolvedTagColor } : {}),
        tagColors: effectiveColors,
        tooltip: trimmed,
        isNewTab: false,
      };
    }
  }

  const customIconId =
    matchedFavorite?.icon && matchedFavorite.icon !== 'folder' ? matchedFavorite.icon : undefined;
  return {
    label: deriveTabLabel(trimmed, defsList),
    iconKind: 'folder',
    ...(customIconId ? { customIconId } : {}),
    ...(resolvedTagColor ? { tagColor: resolvedTagColor } : {}),
    tagColors: effectiveColors,
    tooltip: trimmed,
    isNewTab: false,
  };
}

// ======================= SMART NEW TAB HUB FRECENCY HISTORY =======================

export const EXPLORER_FOLDER_VISITS_STORAGE_KEY = 'prismbar:explorer:folder-visits:v1';
export const MAX_VISITED_FOLDERS = 48;

export interface VisitedFolderEntry {
  path: string;
  visits: number;
  lastVisitedMs: number;
}

export interface SmartFolderSuggestion {
  path: string;
  visits: number;
  lastVisitedMs: number;
  score: number;
  source: 'visited' | 'favorite' | 'quickroot';
}

export function computeFolderFrecencyScore(
  entry: Pick<VisitedFolderEntry, 'visits' | 'lastVisitedMs'>,
  nowMs = Date.now(),
): number {
  const safeVisits = Number.isFinite(entry.visits) ? Math.max(1, entry.visits) : 1;
  const ageMs = Math.max(0, nowMs - (Number.isFinite(entry.lastVisitedMs) ? entry.lastVisitedMs : 0));
  const ageDays = ageMs / (24 * 60 * 60 * 1000);
  // 7-day half-life decay + mild recency boost for visits within the last 24h
  const decay = Math.pow(0.5, ageDays / 7);
  const recencyBoost = ageDays < 1 ? 1.5 * (1 - ageDays) : 0;
  return safeVisits * decay + recencyBoost;
}

export function sanitizeVisitedFolders(
  raw: unknown,
  nowMs = Date.now(),
): VisitedFolderEntry[] {
  if (!Array.isArray(raw)) return [];
  const byKey = new Map<string, VisitedFolderEntry>();
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue;
    const obj = item as Partial<VisitedFolderEntry>;
    const cleanPath = typeof obj.path === 'string' ? obj.path.trim() : '';
    if (!cleanPath || isVirtualLocation(cleanPath)) continue;
    const key = normalizeLocationKey(cleanPath);
    if (!key) continue;
    const visits =
      typeof obj.visits === 'number' && Number.isFinite(obj.visits)
        ? Math.max(1, Math.min(100_000, Math.floor(obj.visits)))
        : 1;
    const lastVisitedMs =
      typeof obj.lastVisitedMs === 'number' && Number.isFinite(obj.lastVisitedMs) && obj.lastVisitedMs > 0
        ? Math.floor(obj.lastVisitedMs)
        : nowMs;
    const prev = byKey.get(key);
    if (!prev) {
      byKey.set(key, { path: cleanPath, visits, lastVisitedMs });
    } else {
      byKey.set(key, {
        path: lastVisitedMs >= prev.lastVisitedMs ? cleanPath : prev.path,
        visits: Math.max(prev.visits, visits),
        lastVisitedMs: Math.max(prev.lastVisitedMs, lastVisitedMs),
      });
    }
  }
  return Array.from(byKey.values())
    .sort((a, b) => computeFolderFrecencyScore(b, nowMs) - computeFolderFrecencyScore(a, nowMs))
    .slice(0, MAX_VISITED_FOLDERS);
}

export function recordFolderVisit(
  entries: readonly VisitedFolderEntry[],
  path: string,
  nowMs = Date.now(),
): VisitedFolderEntry[] {
  const cleanPath = (path ?? '').trim();
  if (!cleanPath || isVirtualLocation(cleanPath)) return [...entries];
  const key = normalizeLocationKey(cleanPath);
  if (!key) return [...entries];

  let found = false;
  const next: VisitedFolderEntry[] = entries.map((item) => {
    if (normalizeLocationKey(item.path) !== key) return item;
    found = true;
    return {
      path: cleanPath,
      visits: Math.min(100_000, Math.max(1, item.visits) + 1),
      lastVisitedMs: Math.max(nowMs, item.lastVisitedMs),
    };
  });
  if (!found) {
    next.push({ path: cleanPath, visits: 1, lastVisitedMs: nowMs });
  }
  return next
    .sort(
      (a, b) =>
        computeFolderFrecencyScore(b, nowMs) - computeFolderFrecencyScore(a, nowMs) ||
        b.lastVisitedMs - a.lastVisitedMs,
    )
    .slice(0, MAX_VISITED_FOLDERS);
}

export function dismissVisitedFolder(
  entries: readonly VisitedFolderEntry[],
  path: string,
): VisitedFolderEntry[] {
  const key = normalizeLocationKey(path);
  if (!key) return [...entries];
  return entries.filter((item) => normalizeLocationKey(item.path) !== key);
}

export function getSmartFolderSuggestions(input: {
  visits: readonly VisitedFolderEntry[];
  quickRoots?: readonly QuickRoot[];
  favorites?: readonly ExplorerFavorite[];
  limit?: number;
  nowMs?: number;
}): SmartFolderSuggestion[] {
  const limit = Math.max(1, Math.min(24, Math.floor(input.limit ?? 8)));
  const nowMs = input.nowMs ?? Date.now();
  const out: SmartFolderSuggestion[] = [];
  const seen = new Set<string>();

  const rankedVisits = [...input.visits]
    .filter((v) => Boolean(v.path?.trim()) && !isVirtualLocation(v.path))
    .map((v) => ({
      entry: v,
      score: computeFolderFrecencyScore(v, nowMs),
    }))
    .sort(
      (a, b) => b.score - a.score || b.entry.lastVisitedMs - a.entry.lastVisitedMs,
    );

  for (const { entry, score } of rankedVisits) {
    const key = normalizeLocationKey(entry.path);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push({
      path: entry.path,
      visits: entry.visits,
      lastVisitedMs: entry.lastVisitedMs,
      score,
      source: 'visited',
    });
    if (out.length >= limit) return out;
  }

  for (const fav of input.favorites ?? []) {
    if (fav.isFile || isVirtualLocation(fav.path)) continue;
    const key = normalizeLocationKey(fav.path);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push({
      path: fav.path,
      visits: 0,
      lastVisitedMs: 0,
      score: 0,
      source: 'favorite',
    });
    if (out.length >= limit) return out;
  }

  for (const qr of input.quickRoots ?? []) {
    if (isVirtualLocation(qr.path)) continue;
    const key = normalizeLocationKey(qr.path);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push({
      path: qr.path,
      visits: 0,
      lastVisitedMs: 0,
      score: 0,
      source: 'quickroot',
    });
    if (out.length >= limit) return out;
  }

  return out;
}

export function loadVisitedFolders(): VisitedFolderEntry[] {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return [];
    const raw = window.localStorage.getItem(EXPLORER_FOLDER_VISITS_STORAGE_KEY);
    if (!raw) return [];
    return sanitizeVisitedFolders(JSON.parse(raw));
  } catch {
    return [];
  }
}

export function saveVisitedFolders(entries: readonly VisitedFolderEntry[]): void {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return;
    window.localStorage.setItem(
      EXPLORER_FOLDER_VISITS_STORAGE_KEY,
      JSON.stringify(sanitizeVisitedFolders(entries)),
    );
  } catch {
    // Ignore storage quota or restricted-context failures
  }
}

export function clampGridTileSize(px: number): number {
  if (!Number.isFinite(px)) return GRID_TILE_DEFAULT_PX;
  return Math.max(GRID_TILE_MIN_PX, Math.min(GRID_TILE_MAX_PX, Math.round(px)));
}

export function stepGridTileSize(currentPx: number, wheelDeltaY: number): number {
  if (!Number.isFinite(wheelDeltaY) || wheelDeltaY === 0) {
    return clampGridTileSize(currentPx);
  }
  const delta = wheelDeltaY < 0 ? GRID_TILE_STEP_PX : -GRID_TILE_STEP_PX;
  return clampGridTileSize(currentPx + delta);
}

export function clampListZoomPct(pct: number): number {
  if (!Number.isFinite(pct)) return LIST_ZOOM_DEFAULT_PCT;
  const min = LIST_ZOOM_STEPS_PCT[0];
  const max = LIST_ZOOM_STEPS_PCT[LIST_ZOOM_STEPS_PCT.length - 1];
  return Math.max(min, Math.min(max, Math.round(pct)));
}

/** Next zoom stop in the wheel direction; scrolling up (negative delta) enlarges. */
export function stepListZoomPct(currentPct: number, wheelDeltaY: number): number {
  const current = clampListZoomPct(currentPct);
  if (!Number.isFinite(wheelDeltaY) || wheelDeltaY === 0) return current;
  if (wheelDeltaY < 0) {
    return LIST_ZOOM_STEPS_PCT.find((s) => s > current) ?? current;
  }
  return [...LIST_ZOOM_STEPS_PCT].reverse().find((s) => s < current) ?? current;
}

/** Turns raw wheel deltas into at most one zoom step per event. */
export function consumeZoomWheel(
  accumulated: number,
  deltaY: number,
): { step: -1 | 0 | 1; accumulated: number } {
  if (!Number.isFinite(deltaY) || deltaY === 0) return { step: 0, accumulated };
  // A direction change starts over so the first reversed notch reacts at once.
  const base = Math.sign(accumulated) === -Math.sign(deltaY) ? 0 : accumulated;
  const total = base + deltaY;
  if (Math.abs(total) < ZOOM_WHEEL_THRESHOLD) return { step: 0, accumulated: total };
  return { step: total < 0 ? -1 : 1, accumulated: 0 };
}

export function computeGridRowHeightForTileSize(tileWidthPx: number): number {
  const clamped = clampGridTileSize(tileWidthPx);
  // 16:10 thumbnail preview height + 2-line title + tabular size + vertical card padding + grid gap
  const thumbHeight = Math.round(clamped * 0.625);
  return thumbHeight + 78;
}

function sanitizeViewMode(raw: unknown): ExplorerStandaloneViewMode {
  if (raw === 'grid') return 'grid';
  if (raw === 'columns') return 'columns';
  return 'list';
}

function sanitizeSortBy(raw: unknown): ExplorerSortBy {
  if (raw === 'date' || raw === 'size' || raw === 'type') return raw;
  return 'name';
}

function sanitizeSortDir(raw: unknown): ExplorerSortDir {
  return raw === 'desc' ? 'desc' : 'asc';
}

export function sanitizeFolderSortPrefs(
  raw: Record<string, FolderSortPref> | null | undefined,
): Record<string, FolderSortPref> {
  if (!raw || typeof raw !== 'object') return {};
  const entries: Array<[string, FolderSortPref]> = [];
  const seen = new Set<string>();
  for (const [rawKey, pref] of Object.entries(raw)) {
    const key = normalizeLocationKey(rawKey);
    if (!key || seen.has(key) || !pref || typeof pref !== 'object') continue;
    seen.add(key);
    entries.push([
      key,
      {
        sortBy: sanitizeSortBy(pref.sortBy),
        sortDir: sanitizeSortDir(pref.sortDir),
        updatedAtMs: Number.isFinite(pref.updatedAtMs) ? Number(pref.updatedAtMs) : 0,
      },
    ]);
  }
  entries.sort((a, b) => (b[1].updatedAtMs ?? 0) - (a[1].updatedAtMs ?? 0));
  const out: Record<string, FolderSortPref> = {};
  for (const [k, v] of entries.slice(0, MAX_FOLDER_SORT_PREFS)) {
    out[k] = v;
  }
  return out;
}

export function resolveFolderSortPref(
  prefs: Record<string, FolderSortPref> | null | undefined,
  path: string | null | undefined,
): { sortBy: ExplorerSortBy; sortDir: ExplorerSortDir } {
  const key = normalizeLocationKey(path);
  const found = key && prefs ? prefs[key] : undefined;
  if (!found) {
    return { sortBy: 'name', sortDir: 'asc' };
  }
  return {
    sortBy: sanitizeSortBy(found.sortBy),
    sortDir: sanitizeSortDir(found.sortDir),
  };
}

export function upsertFolderSortPref(
  prefs: Record<string, FolderSortPref>,
  path: string,
  sortBy: ExplorerSortBy,
  sortDir: ExplorerSortDir,
  nowMs = Date.now(),
): Record<string, FolderSortPref> {
  const key = normalizeLocationKey(path);
  if (!key) return prefs;
  const next: Record<string, FolderSortPref> = {
    ...prefs,
    [key]: {
      sortBy: sanitizeSortBy(sortBy),
      sortDir: sanitizeSortDir(sortDir),
      updatedAtMs: nowMs,
    },
  };
  const keys = Object.keys(next);
  if (keys.length <= MAX_FOLDER_SORT_PREFS) return next;
  return sanitizeFolderSortPrefs(next);
}

export function setTabSortAndPersist(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
  sortBy: ExplorerSortBy,
  sortDir: ExplorerSortDir,
  nowMs = Date.now(),
): ExplorerWorkspaceState {
  const cleanSortBy = sanitizeSortBy(sortBy);
  const cleanSortDir = sanitizeSortDir(sortDir);
  const targetTab = getPaneState(state, pane).tabs.find((t) => t.id === tabId);
  const nextWorkspace = updateTabInPane(state, pane, tabId, (tab) =>
    tab.sortBy === cleanSortBy && tab.sortDir === cleanSortDir
      ? tab
      : { ...tab, sortBy: cleanSortBy, sortDir: cleanSortDir },
  );
  if (!targetTab?.path) return nextWorkspace;
  return {
    ...nextWorkspace,
    folderSortPrefs: upsertFolderSortPref(
      nextWorkspace.folderSortPrefs,
      targetTab.path,
      cleanSortBy,
      cleanSortDir,
      nowMs,
    ),
  };
}

export function sanitizeTagDefs(raw?: readonly ExplorerTagDef[] | null): ExplorerTagDef[] {
  const out: ExplorerTagDef[] = [];
  const seen = new Set<string>();
  for (const item of raw ?? []) {
    const id = item?.id?.trim().toLowerCase();
    const label = item?.label?.trim();
    const color = item?.color?.trim();
    if (!id || !label || !color || seen.has(id)) continue;
    seen.add(id);
    out.push({ id, label, color });
    if (out.length >= MAX_TAG_DEFS) break;
  }
  return out.length > 0 ? out : DEFAULT_EXPLORER_TAGS.map((t) => ({ ...t }));
}

export function sanitizeFileTags(
  raw: Record<string, string[]> | null | undefined,
  validTagIds: ReadonlySet<string>,
): Record<string, string[]> {
  if (!raw || typeof raw !== 'object') return {};
  const out: Record<string, string[]> = {};
  let count = 0;
  for (const [rawPath, tagList] of Object.entries(raw)) {
    const key = normalizeLocationKey(rawPath);
    if (!key || !Array.isArray(tagList) || isVirtualLocation(key)) continue;
    const cleanIds: string[] = [];
    for (const rawId of tagList) {
      const id = String(rawId ?? '').trim().toLowerCase();
      if (!id || !validTagIds.has(id) || cleanIds.includes(id)) continue;
      cleanIds.push(id);
    }
    if (cleanIds.length === 0) continue;
    out[key] = cleanIds;
    count += 1;
    if (count >= MAX_FILE_TAGS) break;
  }
  return out;
}

export function createExplorerTab(
  path: string,
  opts?: Partial<Pick<ExplorerTabState, 'id' | 'viewMode' | 'sortBy' | 'sortDir'>>,
  tagDefs?: readonly ExplorerTagDef[],
): ExplorerTabState {
  const cleanPath = path.trim();
  return {
    id: opts?.id?.trim() || nextId('tab'),
    path: cleanPath,
    label: deriveTabLabel(cleanPath, tagDefs),
    history: createHistoryState(cleanPath),
    viewMode: sanitizeViewMode(opts?.viewMode),
    sortBy: sanitizeSortBy(opts?.sortBy),
    sortDir: sanitizeSortDir(opts?.sortDir),
    scrollTop: 0,
    selectedPaths: [],
    anchorPath: null,
  };
}

function hydratePane(
  rawPane: ExplorerPaneSession | undefined,
  fallbackPath: string,
  ensureAtLeastOne: boolean,
  folderSortPrefs: Record<string, FolderSortPref>,
  tagDefs: readonly ExplorerTagDef[],
): ExplorerPaneState {
  const tabs: ExplorerTabState[] = [];
  const seenIds = new Set<string>();
  for (const raw of rawPane?.tabs ?? []) {
    const cleanPath = raw?.path?.trim();
    if (!cleanPath) continue;
    let id = raw.id?.trim() || nextId('tab');
    while (seenIds.has(id)) {
      id = nextId('tab');
    }
    seenIds.add(id);
    tabs.push(
      createExplorerTab(
        cleanPath,
        {
          id,
          viewMode: sanitizeViewMode(raw.viewMode),
          sortBy: sanitizeSortBy(raw.sortBy),
          sortDir: sanitizeSortDir(raw.sortDir),
        },
        tagDefs,
      ),
    );
    if (tabs.length >= MAX_TABS_PER_PANE) break;
  }

  if (tabs.length === 0 && ensureAtLeastOne) {
    const pref = resolveFolderSortPref(folderSortPrefs, fallbackPath);
    tabs.push(
      createExplorerTab(
        fallbackPath,
        { sortBy: pref.sortBy, sortDir: pref.sortDir },
        tagDefs,
      ),
    );
  }

  const wantedActive = rawPane?.activeTabId?.trim() ?? '';
  const activeTabId = tabs.some((t) => t.id === wantedActive)
    ? wantedActive
    : (tabs[0]?.id ?? '');

  return { tabs, activeTabId };
}

export function hydrateWorkspaceFromConfig(
  configSession: ExplorerSessionConfig | null | undefined,
  defaultPath: string,
): ExplorerWorkspaceState {
  const fallbackPath = defaultPath.trim();
  const dualPane = Boolean(configSession?.dualPane);
  const folderSortPrefs = sanitizeFolderSortPrefs(configSession?.folderSortPrefs);
  const tagDefs = sanitizeTagDefs(configSession?.tagDefs);
  const validTagIds = new Set(tagDefs.map((t) => t.id));
  const fileTags = sanitizeFileTags(configSession?.fileTags, validTagIds);
  const left = hydratePane(configSession?.leftPane, fallbackPath, true, folderSortPrefs, tagDefs);
  const right = hydratePane(
    configSession?.rightPane,
    left.tabs[0]?.path ?? fallbackPath,
    dualPane,
    folderSortPrefs,
    tagDefs,
  );
  // Dual-pane and Miller Columns are mutually exclusive; sanitize any mixed hydrated config
  const normalizedLeft: ExplorerPaneState = dualPane
    ? {
        ...left,
        tabs: left.tabs.map((t) => (t.viewMode === 'columns' ? { ...t, viewMode: 'list' } : t)),
      }
    : left;
  const normalizedRight: ExplorerPaneState = dualPane
    ? {
        ...right,
        tabs: right.tabs.map((t) => (t.viewMode === 'columns' ? { ...t, viewMode: 'list' } : t)),
      }
    : right;
  const activePane: ExplorerPaneId =
    dualPane && configSession?.activePane === 'right' ? 'right' : 'left';

  const favorites: ExplorerFavorite[] = [];
  const seenFavPaths = new Set<string>();
  const seenFavIds = new Set<string>();
  for (const raw of configSession?.favorites ?? []) {
    const cleanPath = raw?.path?.trim();
    if (!cleanPath) continue;
    const key = normalizeLocationKey(cleanPath);
    if (!key || seenFavPaths.has(key)) continue;
    seenFavPaths.add(key);
    let id = raw.id?.trim() || nextId('fav');
    while (seenFavIds.has(id)) {
      id = nextId('fav');
    }
    seenFavIds.add(id);
    const icon = raw.icon?.trim() || undefined;
    const color = raw.color?.trim() || undefined;
    const isFile = Boolean(raw.isFile);
    favorites.push({
      id,
      label: raw.label?.trim() || deriveTabLabel(cleanPath, tagDefs),
      path: cleanPath,
      ...(icon ? { icon } : {}),
      ...(color ? { color } : {}),
      ...(isFile ? { isFile: true } : {}),
    });
    if (favorites.length >= MAX_FAVORITES) break;
  }

  return {
    left: normalizedLeft,
    right: normalizedRight,
    dualPane,
    activePane,
    sidebarCollapsed: Boolean(configSession?.sidebarCollapsed),
    showHidden: Boolean(configSession?.showHidden),
    gridTileSize: clampGridTileSize(configSession?.gridTileSize ?? GRID_TILE_DEFAULT_PX),
    listZoomPct: clampListZoomPct(configSession?.listZoomPct ?? LIST_ZOOM_DEFAULT_PCT),
    inspectorOpen: Boolean(configSession?.inspectorOpen),
    showFolderSizes: Boolean(configSession?.showFolderSizes),
    favorites,
    favoritesSeeded: Boolean(configSession?.favoritesSeeded),
    folderSortPrefs,
    tagDefs,
    fileTags,
    closedTabs: [],
  };
}

function serializePane(pane: ExplorerPaneState): ExplorerPaneSession {
  const tabs: ExplorerTabSession[] = pane.tabs.slice(0, MAX_TABS_PER_PANE).map((t) => ({
    id: t.id,
    path: t.path,
    viewMode: t.viewMode,
    sortBy: t.sortBy,
    sortDir: t.sortDir,
  }));
  return {
    tabs,
    activeTabId: pane.activeTabId,
  };
}

export function serializeWorkspaceToPatch(
  state: ExplorerWorkspaceState,
  opts?: { clearPersistedTabs?: boolean },
): ExplorerSessionPatch {
  const clearTabs = Boolean(opts?.clearPersistedTabs);
  return {
    leftPane: clearTabs ? { tabs: [], activeTabId: '' } : serializePane(state.left),
    rightPane: clearTabs ? { tabs: [], activeTabId: '' } : serializePane(state.right),
    dualPane: clearTabs ? false : state.dualPane,
    activePane: clearTabs ? 'left' : state.dualPane ? state.activePane : 'left',
    sidebarCollapsed: state.sidebarCollapsed,
    showHidden: state.showHidden,
    gridTileSize: clampGridTileSize(state.gridTileSize),
    listZoomPct: clampListZoomPct(state.listZoomPct),
    inspectorOpen: state.inspectorOpen,
    showFolderSizes: state.showFolderSizes,
    favorites: state.favorites.slice(0, MAX_FAVORITES).map((f) => ({
      id: f.id,
      label: f.label,
      path: f.path,
      ...(f.icon ? { icon: f.icon } : {}),
      ...(f.color ? { color: f.color } : {}),
      ...(f.isFile ? { isFile: true } : {}),
    })),
    favoritesSeeded: state.favoritesSeeded,
    folderSortPrefs: state.folderSortPrefs,
    tagDefs: state.tagDefs,
    fileTags: state.fileTags,
  };
}

/**
 * Resets open workspace tabs & dual-pane back to a single clean tab when the primary Explorer
 * window closes with `restoreTabsOnOpen === false`, while preserving all user preferences
 * (`favorites`, `tagDefs`, `fileTags`, `folderSortPrefs`, `showHidden`, zoom, inspector, sidebar).
 */
export function resetWorkspaceTabsOnClose(
  state: ExplorerWorkspaceState,
  freshPath = VIRTUAL_NEWTAB_URI,
): ExplorerWorkspaceState {
  const cleanFresh = freshPath.trim() || VIRTUAL_NEWTAB_URI;
  const targetKey = normalizeLocationKey(cleanFresh);
  if (
    !state.dualPane &&
    state.activePane === 'left' &&
    state.left.tabs.length === 1 &&
    state.right.tabs.length === 0 &&
    state.closedTabs.length === 0 &&
    normalizeLocationKey(state.left.tabs[0].path) === targetKey &&
    state.left.tabs[0].selectedPaths.length === 0 &&
    state.left.tabs[0].history.entries.length <= 1
  ) {
    return state;
  }
  const activeTab = getActiveTab(state, state.activePane);
  const preservedViewMode: ExplorerStandaloneViewMode =
    state.dualPane && activeTab?.viewMode === 'columns'
      ? 'list'
      : (activeTab?.viewMode ?? 'list');
  const sortPref = resolveFolderSortPref(state.folderSortPrefs, cleanFresh);
  const freshTab = createExplorerTab(
    cleanFresh,
    {
      viewMode: preservedViewMode,
      sortBy: sortPref.sortBy,
      sortDir: sortPref.sortDir,
    },
    state.tagDefs,
  );
  return {
    ...state,
    left: {
      tabs: [freshTab],
      activeTabId: freshTab.id,
    },
    right: {
      tabs: [],
      activeTabId: '',
    },
    dualPane: false,
    activePane: 'left',
    closedTabs: [],
  };
}

export function getPaneState(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
): ExplorerPaneState {
  return pane === 'right' ? state.right : state.left;
}

export function getActiveTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId = state.activePane,
): ExplorerTabState {
  const targetPane = getPaneState(state, pane);
  return (
    targetPane.tabs.find((t) => t.id === targetPane.activeTabId) ??
    targetPane.tabs[0] ??
    state.left.tabs[0]
  );
}

function withPane(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  nextPane: ExplorerPaneState,
): ExplorerWorkspaceState {
  return pane === 'right' ? { ...state, right: nextPane } : { ...state, left: nextPane };
}

export function openNewTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  path: string,
  opts?: { activate?: boolean; inheritFromActive?: boolean },
): ExplorerWorkspaceState {
  const currentPane = getPaneState(state, pane);
  if (currentPane.tabs.length >= MAX_TABS_PER_PANE) {
    return state;
  }
  const sourceTab = opts?.inheritFromActive !== false ? getActiveTab(state, pane) : undefined;
  const folderSort = resolveFolderSortPref(state.folderSortPrefs, path);
  const newTab = createExplorerTab(
    path,
    {
      viewMode: sourceTab?.viewMode ?? 'list',
      sortBy: folderSort.sortBy,
      sortDir: folderSort.sortDir,
    },
    state.tagDefs,
  );
  const activate = opts?.activate !== false;
  const nextPane: ExplorerPaneState = {
    tabs: [...currentPane.tabs, newTab],
    activeTabId: activate ? newTab.id : currentPane.activeTabId || newTab.id,
  };
  return {
    ...withPane(state, pane, nextPane),
    activePane: activate ? pane : state.activePane,
  };
}

export function closeTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
): CloseTabResult {
  const targetPane = getPaneState(state, pane);
  const idx = targetPane.tabs.findIndex((t) => t.id === tabId);
  if (idx < 0) {
    return { state, shouldHideWindow: false };
  }

  const closedTab = targetPane.tabs[idx];

  // Closing the last tab in a pane:
  if (targetPane.tabs.length <= 1) {
    if (state.dualPane) {
      if (pane === 'right') {
        // Exit dual-pane cleanly, keeping closed tab in undo stack
        const closedTabs = [
          { pane: 'right' as const, index: 0, tab: closedTab },
          ...state.closedTabs,
        ].slice(0, MAX_CLOSED_TAB_STACK);
        return {
          state: {
            ...state,
            right: { tabs: [], activeTabId: '' },
            dualPane: false,
            activePane: 'left',
            closedTabs,
          },
          shouldHideWindow: false,
        };
      }
      // Closing last tab of left pane while dual-pane is open: promote right pane to left & exit dual-pane
      if (state.right.tabs.length > 0) {
        const closedTabs = [
          { pane: 'left' as const, index: 0, tab: closedTab },
          ...state.closedTabs,
        ].slice(0, MAX_CLOSED_TAB_STACK);
        return {
          state: {
            ...state,
            left: state.right,
            right: { tabs: [], activeTabId: '' },
            dualPane: false,
            activePane: 'left',
            closedTabs,
          },
          shouldHideWindow: false,
        };
      }
    }
    // Single-pane last tab: hide window preserving that tab intact!
    return { state, shouldHideWindow: true };
  }

  const nextTabs = targetPane.tabs.filter((t) => t.id !== tabId);
  const nextActiveId =
    targetPane.activeTabId === tabId
      ? (nextTabs[Math.min(idx, nextTabs.length - 1)]?.id ?? nextTabs[0].id)
      : targetPane.activeTabId;

  const closedTabs = [{ pane, index: idx, tab: closedTab }, ...state.closedTabs].slice(
    0,
    MAX_CLOSED_TAB_STACK,
  );

  return {
    state: {
      ...withPane(state, pane, { tabs: nextTabs, activeTabId: nextActiveId }),
      closedTabs,
    },
    shouldHideWindow: false,
  };
}

export function duplicateTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  sourceTabId: string,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  if (targetPane.tabs.length >= MAX_TABS_PER_PANE) return state;
  const idx = targetPane.tabs.findIndex((t) => t.id === sourceTabId);
  if (idx < 0) return state;
  const src = targetPane.tabs[idx];
  const copy = createExplorerTab(
    src.path,
    {
      viewMode: src.viewMode,
      sortBy: src.sortBy,
      sortDir: src.sortDir,
    },
    state.tagDefs,
  );
  const nextTabs = [
    ...targetPane.tabs.slice(0, idx + 1),
    copy,
    ...targetPane.tabs.slice(idx + 1),
  ];
  return {
    ...withPane(state, pane, { tabs: nextTabs, activeTabId: copy.id }),
    activePane: pane,
  };
}

export function closeOtherTabs(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  keepTabId: string,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  const keepTab = targetPane.tabs.find((t) => t.id === keepTabId);
  if (!keepTab || targetPane.tabs.length <= 1) return state;
  const removed = targetPane.tabs
    .map((tab, index) => ({ pane, index, tab }))
    .filter((r) => r.tab.id !== keepTabId)
    .reverse();
  const closedTabs = [...removed, ...state.closedTabs].slice(0, MAX_CLOSED_TAB_STACK);
  return {
    ...withPane(state, pane, { tabs: [keepTab], activeTabId: keepTab.id }),
    closedTabs,
  };
}

export function closeTabsToLeft(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  anchorTabId: string,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  const idx = targetPane.tabs.findIndex((t) => t.id === anchorTabId);
  if (idx <= 0) return state;
  const removed = targetPane.tabs
    .slice(0, idx)
    .map((tab, index) => ({ pane, index, tab }))
    .reverse();
  const nextTabs = targetPane.tabs.slice(idx);
  const nextActiveId = nextTabs.some((t) => t.id === targetPane.activeTabId)
    ? targetPane.activeTabId
    : anchorTabId;
  const closedTabs = [...removed, ...state.closedTabs].slice(0, MAX_CLOSED_TAB_STACK);
  return {
    ...withPane(state, pane, { tabs: nextTabs, activeTabId: nextActiveId }),
    closedTabs,
  };
}

export function closeTabsToRight(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  anchorTabId: string,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  const idx = targetPane.tabs.findIndex((t) => t.id === anchorTabId);
  if (idx < 0 || idx >= targetPane.tabs.length - 1) return state;
  const removed = targetPane.tabs
    .slice(idx + 1)
    .map((tab, offset) => ({ pane, index: idx + 1 + offset, tab }))
    .reverse();
  const nextTabs = targetPane.tabs.slice(0, idx + 1);
  const nextActiveId = nextTabs.some((t) => t.id === targetPane.activeTabId)
    ? targetPane.activeTabId
    : anchorTabId;
  const closedTabs = [...removed, ...state.closedTabs].slice(0, MAX_CLOSED_TAB_STACK);
  return {
    ...withPane(state, pane, { tabs: nextTabs, activeTabId: nextActiveId }),
    closedTabs,
  };
}

export function reopenLastClosedTab(state: ExplorerWorkspaceState): ExplorerWorkspaceState {
  if (state.closedTabs.length === 0) return state;
  const [record, ...rest] = state.closedTabs;
  const targetPaneId: ExplorerPaneId = state.dualPane ? record.pane : 'left';
  const targetPane = getPaneState(state, targetPaneId);
  if (targetPane.tabs.length >= MAX_TABS_PER_PANE) return state;

  const restoredId = targetPane.tabs.some((t) => t.id === record.tab.id)
    ? nextId('tab')
    : record.tab.id;
  const restoredTab: ExplorerTabState = {
    ...record.tab,
    id: restoredId,
  };
  const insertAt = Math.max(0, Math.min(record.index, targetPane.tabs.length));
  const nextTabs = [
    ...targetPane.tabs.slice(0, insertAt),
    restoredTab,
    ...targetPane.tabs.slice(insertAt),
  ];

  return {
    ...withPane(state, targetPaneId, { tabs: nextTabs, activeTabId: restoredTab.id }),
    activePane: targetPaneId,
    closedTabs: rest,
  };
}

export function activateTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  if (!targetPane.tabs.some((t) => t.id === tabId)) return state;
  return {
    ...withPane(state, pane, { ...targetPane, activeTabId: tabId }),
    activePane: state.dualPane ? pane : 'left',
  };
}

export function cycleActiveTab(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  delta: 1 | -1,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  if (targetPane.tabs.length <= 1) return state;
  const idx = targetPane.tabs.findIndex((t) => t.id === targetPane.activeTabId);
  const currentIdx = idx >= 0 ? idx : 0;
  const nextIdx = (currentIdx + delta + targetPane.tabs.length) % targetPane.tabs.length;
  return withPane(state, pane, {
    ...targetPane,
    activeTabId: targetPane.tabs[nextIdx].id,
  });
}

/**
 * Jumps directly to a 0-based tab index (`Alt+1..8`), or to the last tab when `jumpToLast` is true (`Alt+9`).
 */
export function activateTabByIndex(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  index: number,
  jumpToLast = false,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  if (targetPane.tabs.length === 0) return state;
  const targetIdx = jumpToLast
    ? targetPane.tabs.length - 1
    : Math.trunc(index);
  if (targetIdx < 0 || targetIdx >= targetPane.tabs.length) return state;
  const targetTab = targetPane.tabs[targetIdx];
  if (!targetTab || targetPane.activeTabId === targetTab.id) {
    return {
      ...state,
      activePane: state.dualPane ? pane : 'left',
    };
  }
  return {
    ...withPane(state, pane, { ...targetPane, activeTabId: targetTab.id }),
    activePane: state.dualPane ? pane : 'left',
  };
}

export function reorderTabs(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  fromId: string,
  toId: string,
  position: 'before' | 'after' = 'before',
): ExplorerWorkspaceState {
  if (fromId === toId) return state;
  const targetPane = getPaneState(state, pane);
  const fromIdx = targetPane.tabs.findIndex((t) => t.id === fromId);
  const toIdx = targetPane.tabs.findIndex((t) => t.id === toId);
  if (fromIdx < 0 || toIdx < 0) return state;

  const moved = targetPane.tabs[fromIdx];
  const remaining = targetPane.tabs.filter((t) => t.id !== fromId);
  const targetIndexInRemaining = remaining.findIndex((t) => t.id === toId);
  if (targetIndexInRemaining < 0) return state;
  const insertAt = position === 'after' ? targetIndexInRemaining + 1 : targetIndexInRemaining;
  const nextTabs = [
    ...remaining.slice(0, insertAt),
    moved,
    ...remaining.slice(insertAt),
  ];
  return withPane(state, pane, { ...targetPane, tabs: nextTabs });
}

export function toggleDualPane(
  state: ExplorerWorkspaceState,
  fallbackRightPath?: string,
): ExplorerWorkspaceState {
  if (state.dualPane) {
    return {
      ...state,
      dualPane: false,
      activePane: 'left',
    };
  }
  // Enabling F3 dual-pane exits Miller Columns cleanly into List mode on both panes
  const left: ExplorerPaneState = {
    ...state.left,
    tabs: state.left.tabs.map((t) => (t.viewMode === 'columns' ? { ...t, viewMode: 'list' } : t)),
  };
  const activeLeft =
    left.tabs.find((t) => t.id === left.activeTabId) ?? left.tabs[0];
  let right = state.right;
  if (right.tabs.length === 0) {
    const seedPath = fallbackRightPath?.trim() || activeLeft.path;
    const rightSort = resolveFolderSortPref(state.folderSortPrefs, seedPath);
    const rightTab = createExplorerTab(
      seedPath,
      {
        viewMode: activeLeft.viewMode === 'grid' ? 'grid' : 'list',
        sortBy: rightSort.sortBy,
        sortDir: rightSort.sortDir,
      },
      state.tagDefs,
    );
    right = { tabs: [rightTab], activeTabId: rightTab.id };
  } else {
    right = {
      ...right,
      tabs: right.tabs.map((t) => (t.viewMode === 'columns' ? { ...t, viewMode: 'list' } : t)),
    };
  }
  return {
    ...state,
    left,
    right,
    dualPane: true,
  };
}

/**
 * Sets the view mode for `tabId` inside `pane`, coordinating Miller Columns (`columns`)
 * and `F3` dual-pane mutual exclusivity cleanly (switching to `columns` exits `dualPane`,
 * preserving the focused pane's tabs on the left so the user stays in the same directory).
 */
export function setTabViewMode(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
  viewMode: ExplorerStandaloneViewMode,
): ExplorerWorkspaceState {
  if (viewMode === 'columns' && state.dualPane) {
    if (pane === 'right' && state.right.tabs.length > 0) {
      const promotedLeft: ExplorerPaneState = {
        ...state.right,
        tabs: state.right.tabs.map((t) => (t.id === tabId ? { ...t, viewMode: 'columns' } : t)),
      };
      return {
        ...state,
        left: promotedLeft,
        right: state.left,
        dualPane: false,
        activePane: 'left',
      };
    }
    const nextLeft: ExplorerPaneState = {
      ...state.left,
      tabs: state.left.tabs.map((t) => (t.id === tabId ? { ...t, viewMode: 'columns' } : t)),
    };
    return {
      ...state,
      left: nextLeft,
      dualPane: false,
      activePane: 'left',
    };
  }
  return updateTabInPane(state, pane, tabId, (tab) =>
    tab.viewMode === viewMode ? tab : { ...tab, viewMode },
  );
}

export function setActivePane(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
): ExplorerWorkspaceState {
  if (!state.dualPane && pane === 'right') return state;
  if (state.activePane === pane) return state;
  return { ...state, activePane: pane };
}

export function switchActivePane(state: ExplorerWorkspaceState): ExplorerWorkspaceState {
  if (!state.dualPane) return state;
  return {
    ...state,
    activePane: state.activePane === 'left' ? 'right' : 'left',
  };
}

export function updateTabInPane(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
  updater: (tab: ExplorerTabState) => ExplorerTabState,
): ExplorerWorkspaceState {
  const targetPane = getPaneState(state, pane);
  let changed = false;
  const nextTabs = targetPane.tabs.map((tab) => {
    if (tab.id !== tabId) return tab;
    const updated = updater(tab);
    if (updated !== tab) changed = true;
    return updated;
  });
  if (!changed) return state;
  return withPane(state, pane, { ...targetPane, tabs: nextTabs });
}

export function navigateTabInPane(
  state: ExplorerWorkspaceState,
  pane: ExplorerPaneId,
  tabId: string,
  nextPath: string,
  opts?: {
    pushHistory?: boolean;
    nextHistory?: ExplorerHistoryState;
    selectedPaths?: string[];
  },
): ExplorerWorkspaceState {
  const clean = nextPath.trim();
  if (!clean) return state;
  const resolvedSort = resolveFolderSortPref(state.folderSortPrefs, clean);
  return updateTabInPane(state, pane, tabId, (tab) => {
    const history = opts?.nextHistory
      ? opts.nextHistory
      : opts?.pushHistory === false
        ? tab.history
        : pushHistoryPath(tab.history, clean);
    const nextSel = opts?.selectedPaths ?? [];
    return {
      ...tab,
      path: clean,
      label: deriveTabLabel(clean, state.tagDefs),
      history,
      sortBy: resolvedSort.sortBy,
      sortDir: resolvedSort.sortDir,
      scrollTop: 0,
      selectedPaths: nextSel,
      anchorPath: nextSel[0] ?? null,
    };
  });
}

/**
 * Resolves `open-location(targetDir, selectFile)` against open panes/tabs (`AD-15` §1):
 * activates an already-open tab matching `targetDir` (preferring active pane), or opens a new tab
 * in the active pane, selects `selectFile`, and returns routing metadata for scroll-into-view.
 */
export function applyOpenLocationHandoff(
  state: ExplorerWorkspaceState,
  targetDir: string,
  selectFile?: string | null,
): OpenLocationApplyResult {
  const cleanDir = targetDir.trim();
  const cleanSelect = selectFile?.trim() || null;
  const targetPaneId: ExplorerPaneId = state.dualPane ? state.activePane : 'left';
  if (!cleanDir) {
    return {
      state,
      pane: targetPaneId,
      tabId: getActiveTab(state, targetPaneId).id,
      selectPath: null,
      reusedTab: false,
      applied: false,
    };
  }
  const targetKey = normalizeLocationKey(cleanDir);
  const panesToSearch: ExplorerPaneId[] = state.dualPane
    ? [state.activePane, state.activePane === 'left' ? 'right' : 'left']
    : ['left'];

  for (const paneId of panesToSearch) {
    const pane = getPaneState(state, paneId);
    const match = pane.tabs.find((t) => normalizeLocationKey(t.path) === targetKey);
    if (match) {
      const nextSel = cleanSelect ? [cleanSelect] : [];
      const nextState = updateTabInPane(
        activateTab(state, paneId, match.id),
        paneId,
        match.id,
        (t) => ({
          ...t,
          path: cleanDir,
          label: deriveTabLabel(cleanDir, state.tagDefs),
          selectedPaths: nextSel,
          anchorPath: cleanSelect,
        }),
      );
      return {
        state: nextState,
        pane: paneId,
        tabId: match.id,
        selectPath: cleanSelect,
        reusedTab: true,
        applied: true,
      };
    }
  }

  // Replace a sole clean `explorer://newtab` tab in-place so external reveals never leave a
  // dangling empty New Tab beside the opened folder.
  const targetPane = getPaneState(state, targetPaneId);
  if (
    !state.dualPane &&
    targetPane.tabs.length === 1 &&
    isNewTabLocation(targetPane.tabs[0].path) &&
    !isNewTabLocation(cleanDir)
  ) {
    const soleTab = targetPane.tabs[0];
    const folderSort = resolveFolderSortPref(state.folderSortPrefs, cleanDir);
    const nextState = updateTabInPane(state, targetPaneId, soleTab.id, (t) => ({
      ...t,
      path: cleanDir,
      label: deriveTabLabel(cleanDir, state.tagDefs),
      history: createHistoryState(cleanDir),
      sortBy: folderSort.sortBy,
      sortDir: folderSort.sortDir,
      scrollTop: 0,
      selectedPaths: cleanSelect ? [cleanSelect] : [],
      anchorPath: cleanSelect,
    }));
    return {
      state: nextState,
      pane: targetPaneId,
      tabId: soleTab.id,
      selectPath: cleanSelect,
      reusedTab: false,
      applied: true,
    };
  }

  const opened = openNewTab(state, targetPaneId, cleanDir, {
    activate: true,
    inheritFromActive: true,
  });
  if (opened === state) {
    // Tab cap (MAX_TABS_PER_PANE) reached -> do NOT pretend an unrelated active tab is the target!
    return {
      state,
      pane: targetPaneId,
      tabId: getActiveTab(state, targetPaneId).id,
      selectPath: null,
      reusedTab: false,
      applied: false,
    };
  }
  const activeNew = getActiveTab(opened, targetPaneId);
  if (normalizeLocationKey(activeNew.path) !== targetKey) {
    return {
      state,
      pane: targetPaneId,
      tabId: getActiveTab(state, targetPaneId).id,
      selectPath: null,
      reusedTab: false,
      applied: false,
    };
  }
  const finalState = cleanSelect
    ? updateTabInPane(opened, targetPaneId, activeNew.id, (t) => ({
        ...t,
        selectedPaths: [cleanSelect],
        anchorPath: cleanSelect,
      }))
    : opened;

  return {
    state: finalState,
    pane: targetPaneId,
    tabId: activeNew.id,
    selectPath: cleanSelect,
    reusedTab: false,
    applied: true,
  };
}

/**
 * Pure commit-time verifier for transactional Explorer handoff ACKs (`H2`/`H3`):
 * returns `'ack_ok'` strictly when the target tab still exists, is the active tab of the active
 * pane, points to `expectedDirKey`, the window is visible, and the committed listing (plus any
 * requested selection present in that listing) matches without error.
 */
export function evaluateExplorerHandoffTx(
  tx: PendingExplorerHandoffTx,
  workspace: ExplorerWorkspaceState,
  tabRecord:
    | { listing: DirectoryListing | null; loading: boolean; error: string | null; fetchSeq?: number }
    | undefined,
  isWindowVisible: boolean,
): ExplorerHandoffTxVerdict {
  const pane = getPaneState(workspace, tx.pane);
  const tab = pane.tabs.find((t) => t.id === tx.tabId);
  if (!tab) {
    return 'ack_fail';
  }
  const activePaneMatches = workspace.dualPane ? workspace.activePane === tx.pane : tx.pane === 'left';
  if (!activePaneMatches || pane.activeTabId !== tx.tabId) {
    return 'ack_fail';
  }
  if (normalizeLocationKey(tab.path) !== tx.expectedDirKey) {
    return 'ack_fail';
  }
  if (!isWindowVisible) {
    return 'pending';
  }
  if (tx.isNewTab) {
    return 'ack_ok';
  }
  // Check committed record's atomic fetchSeq BEFORE inspecting error or listing so neither a stale
  // cached listing nor a stale error from an earlier inactive fetch can settle this transaction.
  if (typeof tx.afterFetchSeq === 'number' && (tabRecord?.fetchSeq ?? 0) <= tx.afterFetchSeq) {
    return 'pending';
  }
  if (tabRecord?.error) {
    return 'ack_fail';
  }
  if (!tabRecord || tabRecord.loading || !tabRecord.listing) {
    return 'pending';
  }
  if (normalizeLocationKey(tabRecord.listing.currentPath) !== tx.expectedDirKey) {
    return 'pending';
  }
  if (tx.selectPath) {
    const selKey = normalizeLocationKey(tx.selectPath);
    const existsInListing = tabRecord.listing.entries.some(
      (e) => normalizeLocationKey(e.path) === selKey,
    );
    if (
      existsInListing &&
      !tab.selectedPaths.some((p) => normalizeLocationKey(p) === selKey)
    ) {
      return 'pending';
    }
  }
  return 'ack_ok';
}

export function applySelectionClick(
  entries: readonly FileEntry[],
  currentSelected: readonly string[],
  anchorPath: string | null,
  clickedPath: string,
  mods: { ctrl: boolean; shift: boolean },
): { selectedPaths: string[]; anchorPath: string | null } {
  const clickedIdx = entries.findIndex((e) => e.path === clickedPath);
  if (clickedIdx < 0) {
    return { selectedPaths: [...currentSelected], anchorPath };
  }

  if (mods.shift) {
    const anchorIdx = anchorPath ? entries.findIndex((e) => e.path === anchorPath) : -1;
    const start = anchorIdx >= 0 ? Math.min(anchorIdx, clickedIdx) : clickedIdx;
    const end = anchorIdx >= 0 ? Math.max(anchorIdx, clickedIdx) : clickedIdx;
    const rangePaths = entries.slice(start, end + 1).map((e) => e.path);
    if (mods.ctrl) {
      const merged = new Set(currentSelected);
      for (const p of rangePaths) merged.add(p);
      return { selectedPaths: Array.from(merged), anchorPath: anchorPath ?? clickedPath };
    }
    return { selectedPaths: rangePaths, anchorPath: anchorPath ?? clickedPath };
  }

  if (mods.ctrl) {
    const exists = currentSelected.includes(clickedPath);
    const next = exists
      ? currentSelected.filter((p) => p !== clickedPath)
      : [...currentSelected, clickedPath];
    return { selectedPaths: next, anchorPath: clickedPath };
  }

  return { selectedPaths: [clickedPath], anchorPath: clickedPath };
}

export function defaultFavoriteIconForFile(path: string, category?: string | null): string {
  const cat = (category ?? '').trim().toLowerCase();
  if (cat === 'image') return 'image';
  if (cat === 'video') return 'video';
  if (cat === 'audio') return 'music';
  if (cat === 'archive') return 'archive';
  if (cat === 'code') return 'code';
  if (cat === 'app' || cat === 'executable') return 'terminal';
  if (cat === 'document' || cat === 'text') return 'doc';

  const clean = path.trim().replace(/\//g, '\\');
  const name = clean.split('\\').pop() ?? clean;
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 && dot < name.length - 1 ? name.slice(dot + 1).toLowerCase() : '';
  switch (ext) {
    case 'png':
    case 'jpg':
    case 'jpeg':
    case 'gif':
    case 'webp':
    case 'bmp':
    case 'svg':
    case 'ico':
    case 'avif':
      return 'image';
    case 'mp4':
    case 'mkv':
    case 'webm':
    case 'mov':
    case 'avi':
      return 'video';
    case 'mp3':
    case 'wav':
    case 'flac':
    case 'ogg':
    case 'm4a':
    case 'aac':
      return 'music';
    case 'zip':
    case '7z':
    case 'rar':
    case 'tar':
    case 'gz':
      return 'archive';
    case 'ts':
    case 'tsx':
    case 'js':
    case 'jsx':
    case 'rs':
    case 'py':
    case 'go':
    case 'json':
    case 'toml':
    case 'yaml':
    case 'yml':
    case 'css':
    case 'html':
    case 'xml':
    case 'sql':
      return 'code';
    case 'exe':
    case 'msi':
    case 'bat':
    case 'cmd':
    case 'ps1':
    case 'sh':
      return 'terminal';
    default:
      return 'doc';
  }
}

export function pinFavorite(
  favorites: readonly ExplorerFavorite[],
  path: string,
  label?: string,
  opts?: { id?: string; icon?: string | null; color?: string | null; isFile?: boolean },
): ExplorerFavorite[] {
  const cleanPath = path.trim();
  if (!cleanPath || favorites.length >= MAX_FAVORITES) return [...favorites];
  const key = normalizeLocationKey(cleanPath);
  if (!key || favorites.some((f) => normalizeLocationKey(f.path) === key)) {
    return [...favorites];
  }
  const isFile = Boolean(opts?.isFile);
  const icon = opts?.icon?.trim() || (isFile ? defaultFavoriteIconForFile(cleanPath) : undefined);
  const color = opts?.color?.trim() || undefined;
  return [
    ...favorites,
    {
      id: opts?.id?.trim() || nextId('fav'),
      label: label?.trim() || deriveTabLabel(cleanPath),
      path: cleanPath,
      ...(icon ? { icon } : {}),
      ...(color ? { color } : {}),
      ...(isFile ? { isFile: true } : {}),
    },
  ];
}

export interface PinFavoriteItemInput {
  path: string;
  label?: string;
  isFile?: boolean;
  category?: string | null;
  icon?: string | null;
  color?: string | null;
}

export function pinFavoritesAt(
  favorites: readonly ExplorerFavorite[],
  items: readonly PinFavoriteItemInput[],
  insertAt?: { targetId: string; position: 'before' | 'after' } | null,
): {
  favorites: ExplorerFavorite[];
  addedItems: ExplorerFavorite[];
  addedCount: number;
  alreadyPinnedCount: number;
} {
  const existingKeys = new Set(favorites.map((f) => normalizeLocationKey(f.path)));
  const toInsert: ExplorerFavorite[] = [];
  let alreadyPinnedCount = 0;

  for (const item of items) {
    const cleanPath = item.path?.trim();
    if (!cleanPath || isVirtualLocation(cleanPath)) continue;
    const key = normalizeLocationKey(cleanPath);
    if (!key) continue;
    if (existingKeys.has(key)) {
      alreadyPinnedCount += 1;
      continue;
    }
    if (favorites.length + toInsert.length >= MAX_FAVORITES) break;
    existingKeys.add(key);
    const isFile = Boolean(item.isFile);
    const icon =
      item.icon?.trim() ||
      (isFile ? defaultFavoriteIconForFile(cleanPath, item.category) : 'folder');
    const color = item.color?.trim() || undefined;
    toInsert.push({
      id: nextId('fav'),
      label: item.label?.trim() || deriveTabLabel(cleanPath),
      path: cleanPath,
      ...(icon ? { icon } : {}),
      ...(color ? { color } : {}),
      ...(isFile ? { isFile: true } : {}),
    });
  }

  if (toInsert.length === 0) {
    return { favorites: [...favorites], addedItems: [], addedCount: 0, alreadyPinnedCount };
  }

  if (insertAt?.targetId) {
    const idx = favorites.findIndex((f) => f.id === insertAt.targetId);
    if (idx >= 0) {
      const pos = insertAt.position === 'after' ? idx + 1 : idx;
      return {
        favorites: [...favorites.slice(0, pos), ...toInsert, ...favorites.slice(pos)],
        addedItems: toInsert,
        addedCount: toInsert.length,
        alreadyPinnedCount,
      };
    }
  }

  return {
    favorites: [...favorites, ...toInsert],
    addedItems: toInsert,
    addedCount: toInsert.length,
    alreadyPinnedCount,
  };
}

export function unpinFavorite(
  favorites: readonly ExplorerFavorite[],
  idOrPath: string,
): ExplorerFavorite[] {
  const normKey = normalizeLocationKey(idOrPath);
  return favorites.filter(
    (f) => f.id !== idOrPath && normalizeLocationKey(f.path) !== normKey,
  );
}

export function reorderFavorites(
  favorites: readonly ExplorerFavorite[],
  fromId: string,
  toId: string,
  position: 'before' | 'after' = 'before',
): ExplorerFavorite[] {
  if (fromId === toId) return [...favorites];
  const fromIdx = favorites.findIndex((f) => f.id === fromId);
  const toIdx = favorites.findIndex((f) => f.id === toId);
  if (fromIdx < 0 || toIdx < 0) return [...favorites];

  const moved = favorites[fromIdx];
  const remaining = favorites.filter((f) => f.id !== fromId);
  const targetIdx = remaining.findIndex((f) => f.id === toId);
  if (targetIdx < 0) return [...favorites];
  const insertAt = position === 'after' ? targetIdx + 1 : targetIdx;
  return [...remaining.slice(0, insertAt), moved, ...remaining.slice(insertAt)];
}

export function defaultFavoriteIconForQuickRootKind(kind?: string | null): string {
  switch (kind?.toLowerCase()) {
    case 'recent':
      return 'clock';
    case 'desktop':
      return 'desktop';
    case 'downloads':
      return 'download';
    case 'documents':
      return 'doc';
    case 'pictures':
      return 'image';
    case 'videos':
      return 'video';
    case 'home':
      return 'home';
    default:
      return 'folder';
  }
}

export function buildDefaultFavorites(
  quickRoots: readonly QuickRoot[],
  existingFavorites: readonly ExplorerFavorite[] = [],
): ExplorerFavorite[] {
  const out: ExplorerFavorite[] = [];
  const seen = new Set<string>();
  const existingByKey = new Map<string, ExplorerFavorite>();
  for (const fav of existingFavorites) {
    const k = normalizeLocationKey(fav.path);
    if (k && !existingByKey.has(k)) {
      existingByKey.set(k, fav);
    }
  }

  const pushUnique = (item: ExplorerFavorite) => {
    const k = normalizeLocationKey(item.path);
    if (!k || seen.has(k) || out.length >= MAX_FAVORITES) return;
    seen.add(k);
    const prev = existingByKey.get(k);
    out.push(prev ? { ...item, id: prev.id, label: prev.label, icon: prev.icon ?? item.icon, color: prev.color ?? item.color } : item);
  };

  pushUnique({
    id: 'fav-recent',
    label: 'Недавние',
    path: VIRTUAL_RECENT_URI,
    icon: 'clock',
  });

  for (const qr of quickRoots) {
    pushUnique({
      id: `fav-root-${qr.id}`,
      label: qr.label,
      path: qr.path,
      icon: defaultFavoriteIconForQuickRootKind(qr.kind),
    });
  }

  for (const fav of existingFavorites) {
    pushUnique(fav);
  }
  return out;
}

export function seedUnifiedFavorites(
  state: ExplorerWorkspaceState,
  quickRoots: readonly QuickRoot[],
): ExplorerWorkspaceState {
  if (state.favoritesSeeded) return state;
  return {
    ...state,
    favorites: buildDefaultFavorites(quickRoots, state.favorites),
    favoritesSeeded: true,
  };
}

export function restoreDefaultFavorites(
  state: ExplorerWorkspaceState,
  quickRoots: readonly QuickRoot[],
): ExplorerWorkspaceState {
  return {
    ...state,
    favorites: buildDefaultFavorites(quickRoots, state.favorites),
    favoritesSeeded: true,
  };
}

export function updateFavoriteStyle(
  favorites: readonly ExplorerFavorite[],
  id: string,
  patch: { icon?: string | null; color?: string | null },
): ExplorerFavorite[] {
  return favorites.map((fav) => {
    if (fav.id !== id) return fav;
    const nextIcon = patch.icon === undefined ? fav.icon : patch.icon?.trim() || undefined;
    const nextColor = patch.color === undefined ? fav.color : patch.color?.trim() || undefined;
    const { icon: _oldI, color: _oldC, ...base } = fav;
    return {
      ...base,
      ...(nextIcon ? { icon: nextIcon } : {}),
      ...(nextColor ? { color: nextColor } : {}),
    };
  });
}

export function getTagsForPath(
  fileTags: Record<string, string[]> | null | undefined,
  path: string | null | undefined,
): string[] {
  const key = normalizeLocationKey(path);
  if (!key || !fileTags) return [];
  return fileTags[key] ?? [];
}

export function resolveFolderTagColor(
  tagIds: readonly string[] | null | undefined,
  tagDefsMap: ReadonlyMap<string, ExplorerTagDef> | null | undefined,
): string | undefined {
  if (!tagIds || tagIds.length === 0 || !tagDefsMap) return undefined;
  // Most recently applied valid tag drives the folder icon tint so tagging gives immediate visual feedback.
  for (let i = tagIds.length - 1; i >= 0; i -= 1) {
    const def = tagDefsMap.get(tagIds[i]);
    if (def?.color) return def.color;
  }
  return undefined;
}

export function setTagsForPaths(
  fileTags: Record<string, string[]>,
  paths: readonly string[],
  tagId: string,
  apply: boolean,
): Record<string, string[]> {
  const cleanTag = tagId.trim().toLowerCase();
  if (!cleanTag || paths.length === 0) return fileTags;
  const next: Record<string, string[]> = { ...fileTags };
  for (const p of paths) {
    if (isVirtualLocation(p)) continue;
    const key = normalizeLocationKey(p);
    if (!key) continue;
    const cur = next[key] ?? [];
    if (apply) {
      if (!cur.includes(cleanTag)) {
        next[key] = [...cur, cleanTag];
      }
    } else if (cur.includes(cleanTag)) {
      const filtered = cur.filter((id) => id !== cleanTag);
      if (filtered.length > 0) {
        next[key] = filtered;
      } else {
        delete next[key];
      }
    }
  }
  return next;
}

export function toggleTagForPaths(
  fileTags: Record<string, string[]>,
  paths: readonly string[],
  tagId: string,
): { fileTags: Record<string, string[]>; applied: boolean } {
  const realPaths = paths.filter((p) => Boolean(normalizeLocationKey(p)) && !isVirtualLocation(p));
  if (realPaths.length === 0) return { fileTags, applied: false };
  const cleanTag = tagId.trim().toLowerCase();
  const allHave = realPaths.every((p) => getTagsForPath(fileTags, p).includes(cleanTag));
  const apply = !allHave;
  return {
    fileTags: setTagsForPaths(fileTags, realPaths, cleanTag, apply),
    applied: apply,
  };
}

export function rewriteFileTagsForRenames(
  fileTags: Record<string, string[]>,
  pairs: ReadonlyArray<{ oldPath: string; newPath: string }>,
): Record<string, string[]> {
  if (pairs.length === 0 || Object.keys(fileTags).length === 0) return fileTags;
  let next: Record<string, string[]> | null = null;
  for (const { oldPath, newPath } of pairs) {
    const oldKey = normalizeLocationKey(oldPath);
    const newKey = normalizeLocationKey(newPath);
    if (!oldKey || !newKey || oldKey === newKey) continue;
    const oldPrefix = `${oldKey}\\`;
    const sourceMap = next ?? fileTags;
    const updates: Array<[string, string, string[]]> = [];
    for (const [k, tags] of Object.entries(sourceMap)) {
      if (k === oldKey) {
        updates.push([k, newKey, tags]);
      } else if (k.startsWith(oldPrefix)) {
        updates.push([k, `${newKey}${k.slice(oldKey.length)}`, tags]);
      }
    }
    if (updates.length > 0) {
      if (!next) next = { ...fileTags };
      for (const [fromK] of updates) {
        delete next[fromK];
      }
      for (const [, toK, tags] of updates) {
        next[toK] = tags;
      }
    }
  }
  return next ?? fileTags;
}

export function removeFileTagsForPaths(
  fileTags: Record<string, string[]>,
  deletedPaths: readonly string[],
): Record<string, string[]> {
  if (deletedPaths.length === 0 || Object.keys(fileTags).length === 0) return fileTags;
  const deletedKeys = deletedPaths.map((p) => normalizeLocationKey(p)).filter(Boolean);
  if (deletedKeys.length === 0) return fileTags;
  let changed = false;
  const next: Record<string, string[]> = {};
  for (const [k, tags] of Object.entries(fileTags)) {
    const isRemoved = deletedKeys.some((dk) => k === dk || k.startsWith(`${dk}\\`));
    if (isRemoved) {
      changed = true;
    } else {
      next[k] = tags;
    }
  }
  return changed ? next : fileTags;
}

export function buildTagCountsMap(
  fileTags: Record<string, string[]> | null | undefined,
): Record<string, number> {
  const counts: Record<string, number> = {};
  if (!fileTags) return counts;
  for (const tags of Object.values(fileTags)) {
    for (const id of tags) {
      counts[id] = (counts[id] ?? 0) + 1;
    }
  }
  return counts;
}

export const MAX_EXPLORER_TAG_DEFS = 32;

export function addTagDef(
  tagDefs: readonly ExplorerTagDef[],
  rawLabel: string,
  rawColor: string,
): { tagDefs: ExplorerTagDef[]; created: ExplorerTagDef | null } {
  const label = rawLabel.trim();
  const color = rawColor.trim().toLowerCase();
  if (!label || !/^#[0-9a-f]{6}$/.test(color) || tagDefs.length >= MAX_EXPLORER_TAG_DEFS) {
    return { tagDefs: [...tagDefs], created: null };
  }
  const existingIds = new Set(tagDefs.map((t) => t.id.toLowerCase()));
  const slug = label
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 18);
  const base = slug ? `tag-${slug}` : 'tag';
  let candidate = base;
  let seq = 2;
  while (existingIds.has(candidate)) {
    candidate = `${base}-${seq}`;
    seq += 1;
  }
  const created: ExplorerTagDef = { id: candidate, label, color };
  return { tagDefs: [...tagDefs, created], created };
}

export function updateTagDef(
  tagDefs: readonly ExplorerTagDef[],
  tagId: string,
  patch: { label?: string; color?: string },
): ExplorerTagDef[] {
  const targetId = tagId.trim().toLowerCase();
  let changed = false;
  const next = tagDefs.map((tag) => {
    if (tag.id.toLowerCase() !== targetId) return tag;
    const nextLabel = patch.label !== undefined ? patch.label.trim() : tag.label;
    const rawColor = patch.color !== undefined ? patch.color.trim().toLowerCase() : tag.color;
    const nextColor = /^#[0-9a-f]{6}$/.test(rawColor) ? rawColor : tag.color;
    if (!nextLabel || (nextLabel === tag.label && nextColor === tag.color)) {
      return tag;
    }
    changed = true;
    return { ...tag, label: nextLabel, color: nextColor };
  });
  return changed ? next : [...tagDefs];
}

export function deleteTagDef(
  state: ExplorerWorkspaceState,
  tagId: string,
): ExplorerWorkspaceState {
  const targetId = tagId.trim().toLowerCase();
  if (state.tagDefs.length <= 1) return state;
  const nextTagDefs = state.tagDefs.filter((t) => t.id.toLowerCase() !== targetId);
  if (nextTagDefs.length === state.tagDefs.length) return state;

  const nextFileTags: Record<string, string[]> = {};
  for (const [k, list] of Object.entries(state.fileTags)) {
    const filtered = list.filter((id) => id.toLowerCase() !== targetId);
    if (filtered.length > 0) {
      nextFileTags[k] = filtered;
    }
  }

  const deletedUri = makeTagLocation(targetId);
  const sanitizePane = (pane: ExplorerPaneState): ExplorerPaneState => ({
    ...pane,
    tabs: pane.tabs.map((tab) =>
      normalizeLocationKey(tab.path) === deletedUri
        ? {
            ...tab,
            path: VIRTUAL_NEWTAB_URI,
            label: 'Новая вкладка',
            selectedPaths: [],
            anchorPath: null,
          }
        : tab,
    ),
  });

  return {
    ...state,
    tagDefs: nextTagDefs,
    fileTags: nextFileTags,
    left: sanitizePane(state.left),
    right: sanitizePane(state.right),
  };
}

export function getMockTaggedDirectoryListing(
  tagId: string,
  fileTags: Record<string, string[]>,
  opts?: {
    sortBy?: ExplorerSortBy;
    sortDir?: ExplorerSortDir;
    showHidden?: boolean;
    tagDefs?: readonly ExplorerTagDef[];
  },
): DirectoryListing {
  const cleanId = tagId.trim().toLowerCase();
  const tagUri = makeTagLocation(cleanId);
  const tagDef = (opts?.tagDefs ?? DEFAULT_EXPLORER_TAGS).find((t) => t.id === cleanId);
  const tagLabel = tagDef ? `Тег: ${tagDef.label}` : 'Тег';
  const sortBy = opts?.sortBy ?? 'name';
  const sortDir = opts?.sortDir ?? 'asc';
  const showHidden = opts?.showHidden ?? false;
  const overlay = ensureMockOverlay();

  const matchingPaths = new Set<string>();
  for (const [pathKey, tags] of Object.entries(fileTags)) {
    if (tags.includes(cleanId)) {
      matchingPaths.add(pathKey);
    }
  }

  const found: FileEntry[] = [];
  const seen = new Set<string>();
  for (const list of overlay.values()) {
    for (const entry of list) {
      const k = normalizeLocationKey(entry.path);
      if (!matchingPaths.has(k) || seen.has(k)) continue;
      if (!showHidden && entry.isHidden) continue;
      seen.add(k);
      found.push({ ...entry });
    }
  }

  const entries = sortMockEntries(found, sortBy, sortDir);
  return {
    currentPath: tagUri,
    parentPath: null,
    breadcrumbs: [{ name: tagLabel, path: tagUri }],
    entries,
    totalCount: entries.length,
    drives: MOCK_DRIVES,
    quickRoots: MOCK_QUICK_ROOTS,
  };
}

// ======================= DETERMINISTIC BROWSER-PREVIEW MOCK FS =======================

const MOCK_NOW_MS = Date.now();

const MOCK_DRIVES: DriveEntry[] = [
  {
    letter: 'C:',
    path: 'C:\\',
    label: 'Система',
    totalBytes: 500 * 1024 * 1024 * 1024,
    freeBytes: 282 * 1024 * 1024 * 1024,
    driveType: 'fixed',
    isRemovable: false,
  },
  {
    letter: 'D:',
    path: 'D:\\',
    label: 'Проекты',
    totalBytes: 1000 * 1024 * 1024 * 1024,
    freeBytes: 160 * 1024 * 1024 * 1024,
    driveType: 'fixed',
    isRemovable: false,
  },
  {
    letter: 'E:',
    path: 'E:\\',
    label: 'Flash USB',
    totalBytes: 128 * 1024 * 1024 * 1024,
    freeBytes: 7 * 1024 * 1024 * 1024,
    driveType: 'removable',
    isRemovable: true,
  },
];

const MOCK_QUICK_ROOTS: QuickRoot[] = [
  { id: 'desktop', label: 'Рабочий стол', path: 'C:\\Users\\Artyom\\Desktop', kind: 'desktop' },
  { id: 'downloads', label: 'Загрузки', path: 'C:\\Users\\Artyom\\Downloads', kind: 'downloads' },
  { id: 'documents', label: 'Документы', path: 'C:\\Users\\Artyom\\Documents', kind: 'documents' },
  { id: 'pictures', label: 'Изображения', path: 'C:\\Users\\Artyom\\Pictures', kind: 'pictures' },
  { id: 'videos', label: 'Видео', path: 'C:\\Users\\Artyom\\Videos', kind: 'videos' },
  { id: 'home', label: 'Домашняя папка', path: 'C:\\Users\\Artyom', kind: 'home' },
];

function mkMockEntry(
  parent: string,
  name: string,
  opts: Partial<FileEntry> & { isDir?: boolean; category?: string; extension?: string },
): FileEntry {
  const isDir = opts.isDir ?? false;
  const sep = parent.endsWith('\\') ? '' : '\\';
  return {
    name,
    path: opts.path ?? `${parent}${sep}${name}`,
    isDir,
    isHidden: opts.isHidden ?? false,
    sizeBytes: isDir ? 0 : (opts.sizeBytes ?? 14_320),
    modifiedMs: opts.modifiedMs ?? MOCK_NOW_MS - 3_600_000,
    extension: isDir ? '' : (opts.extension ?? name.split('.').pop()?.toLowerCase() ?? ''),
    category: opts.category ?? (isDir ? 'folder' : 'file'),
    hasPreview: opts.hasPreview ?? false,
  };
}

let cachedStressEntries: FileEntry[] | null = null;
function getMockStress10kEntries(): FileEntry[] {
  if (cachedStressEntries) return cachedStressEntries;
  const exts: Array<[string, string]> = [
    ['ts', 'code'],
    ['rs', 'code'],
    ['png', 'image'],
    ['md', 'document'],
    ['mp4', 'video'],
    ['zip', 'archive'],
  ];
  const out: FileEntry[] = [];
  for (let i = 1; i <= 10_500; i += 1) {
    const [ext, cat] = exts[i % exts.length];
    const name = `asset_${String(i).padStart(5, '0')}.${ext}`;
    out.push({
      name,
      path: `${MOCK_STRESS_10K_PATH}\\${name}`,
      isDir: false,
      isHidden: false,
      sizeBytes: 4_096 + ((i * 7_919) % 4_200_000),
      modifiedMs: MOCK_NOW_MS - i * 45_000,
      extension: ext,
      category: cat,
      hasPreview: cat === 'image' || cat === 'video',
    });
  }
  cachedStressEntries = out;
  return out;
}

const MOCK_FOLDERS: Record<string, FileEntry[]> = {
  'd:\\projects\\prismbar': [
    mkMockEntry('D:\\Projects\\PrismBar', 'src', { isDir: true, modifiedMs: MOCK_NOW_MS - 120_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'src-tauri', { isDir: true, modifiedMs: MOCK_NOW_MS - 300_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'assets', { isDir: true, modifiedMs: MOCK_NOW_MS - 900_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', '.git', { isDir: true, isHidden: true, modifiedMs: MOCK_NOW_MS - 600_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'ExplorerView.tsx', { category: 'code', extension: 'tsx', sizeBytes: 42_180, modifiedMs: MOCK_NOW_MS - 180_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'file_explorer.rs', { category: 'code', extension: 'rs', sizeBytes: 68_420, modifiedMs: MOCK_NOW_MS - 420_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'theme.json', { category: 'code', extension: 'json', sizeBytes: 3_840, modifiedMs: MOCK_NOW_MS - 1_200_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'obsidian-preview.png', { category: 'image', extension: 'png', sizeBytes: 1_845_200, hasPreview: true, modifiedMs: MOCK_NOW_MS - 2_800_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'release-demo.mp4', { category: 'video', extension: 'mp4', sizeBytes: 48_234_496, hasPreview: true, modifiedMs: MOCK_NOW_MS - 86_400_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'PrismBar-2.0-spec.pdf', { category: 'document', extension: 'pdf', sizeBytes: 2_614_000, hasPreview: false, modifiedMs: MOCK_NOW_MS - 95_000_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'PrismBar-portable.zip', { category: 'archive', extension: 'zip', sizeBytes: 19_480_100, modifiedMs: MOCK_NOW_MS - 180_000_000 }),
    mkMockEntry('D:\\Projects\\PrismBar', 'PrismBar.exe', { category: 'app', extension: 'exe', sizeBytes: 14_200_000, modifiedMs: MOCK_NOW_MS - 240_000_000 }),
  ],
  'd:\\projects\\prismbar\\src': [
    mkMockEntry('D:\\Projects\\PrismBar\\src', 'components', { isDir: true, modifiedMs: MOCK_NOW_MS - 140_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src', 'lib', { isDir: true, modifiedMs: MOCK_NOW_MS - 220_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src', 'styles', { isDir: true, modifiedMs: MOCK_NOW_MS - 310_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src', 'main.tsx', { category: 'code', extension: 'tsx', sizeBytes: 4_120, modifiedMs: MOCK_NOW_MS - 160_000 }),
  ],
  'd:\\projects\\prismbar\\src\\components': [
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components', 'explorer', { isDir: true, modifiedMs: MOCK_NOW_MS - 110_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components', 'studio', { isDir: true, modifiedMs: MOCK_NOW_MS - 480_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components', 'SegmentedControl.tsx', { category: 'code', extension: 'tsx', sizeBytes: 5_240, modifiedMs: MOCK_NOW_MS - 540_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components', 'Icons.tsx', { category: 'code', extension: 'tsx', sizeBytes: 24_180, modifiedMs: MOCK_NOW_MS - 820_000 }),
  ],
  'd:\\projects\\prismbar\\src\\components\\explorer': [
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components\\explorer', 'ExplorerView.tsx', { category: 'code', extension: 'tsx', sizeBytes: 54_820, modifiedMs: MOCK_NOW_MS - 90_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components\\explorer', 'MillerColumnsView.tsx', { category: 'code', extension: 'tsx', sizeBytes: 14_320, modifiedMs: MOCK_NOW_MS - 60_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components\\explorer', 'FileInspector.tsx', { category: 'code', extension: 'tsx', sizeBytes: 11_940, modifiedMs: MOCK_NOW_MS - 75_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components\\explorer', 'SearchFilterPopover.tsx', { category: 'code', extension: 'tsx', sizeBytes: 7_410, modifiedMs: MOCK_NOW_MS - 80_000 }),
  ],
  'd:\\projects\\prismbar\\src\\components\\studio': [
    mkMockEntry('D:\\Projects\\PrismBar\\src\\components\\studio', 'StyleStudio.tsx', { category: 'code', extension: 'tsx', sizeBytes: 31_400, modifiedMs: MOCK_NOW_MS - 1_400_000 }),
  ],
  'd:\\projects\\prismbar\\src\\lib': [
    mkMockEntry('D:\\Projects\\PrismBar\\src\\lib', 'explorerSearchLogic.ts', { category: 'code', extension: 'ts', sizeBytes: 10_640, modifiedMs: MOCK_NOW_MS - 100_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\lib', 'explorerSessionLogic.ts', { category: 'code', extension: 'ts', sizeBytes: 28_920, modifiedMs: MOCK_NOW_MS - 200_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\lib', 'fileExplorerLogic.ts', { category: 'code', extension: 'ts', sizeBytes: 12_480, modifiedMs: MOCK_NOW_MS - 420_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\lib', 'layoutMap.ts', { category: 'code', extension: 'ts', sizeBytes: 2_890, modifiedMs: MOCK_NOW_MS - 900_000 }),
  ],
  'd:\\projects\\prismbar\\src\\styles': [
    mkMockEntry('D:\\Projects\\PrismBar\\src\\styles', 'obsidian-explorer.css', { category: 'code', extension: 'css', sizeBytes: 32_150, modifiedMs: MOCK_NOW_MS - 115_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\styles', 'themes.css', { category: 'code', extension: 'css', sizeBytes: 15_680, modifiedMs: MOCK_NOW_MS - 350_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src\\styles', 'tokens.css', { category: 'code', extension: 'css', sizeBytes: 8_210, modifiedMs: MOCK_NOW_MS - 720_000 }),
  ],
  'd:\\projects\\prismbar\\assets': [
    mkMockEntry('D:\\Projects\\PrismBar\\assets', 'hero-obsidian-dark.png', { category: 'image', extension: 'png', sizeBytes: 1_920_400, hasPreview: true, modifiedMs: MOCK_NOW_MS - 1_500_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\assets', 'palette-swatch.svg', { category: 'image', extension: 'svg', sizeBytes: 4_820, hasPreview: true, modifiedMs: MOCK_NOW_MS - 2_400_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\assets', 'demo-scroll-240hz.mp4', { category: 'video', extension: 'mp4', sizeBytes: 62_400_000, hasPreview: true, modifiedMs: MOCK_NOW_MS - 120_000_000 }),
  ],
  'd:\\projects\\prismbar\\src-tauri': [
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri', 'src', { isDir: true, modifiedMs: MOCK_NOW_MS - 180_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri', 'Cargo.toml', { category: 'code', extension: 'toml', sizeBytes: 2_980, modifiedMs: MOCK_NOW_MS - 240_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri', 'tauri.conf.json', { category: 'code', extension: 'json', sizeBytes: 4_410, modifiedMs: MOCK_NOW_MS - 500_000 }),
  ],
  'd:\\projects\\prismbar\\src-tauri\\src': [
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri\\src', 'file_explorer.rs', { category: 'code', extension: 'rs', sizeBytes: 94_120, modifiedMs: MOCK_NOW_MS - 95_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri\\src', 'lib.rs', { category: 'code', extension: 'rs', sizeBytes: 318_400, modifiedMs: MOCK_NOW_MS - 180_000 }),
    mkMockEntry('D:\\Projects\\PrismBar\\src-tauri\\src', 'config.rs', { category: 'code', extension: 'rs', sizeBytes: 215_900, modifiedMs: MOCK_NOW_MS - 290_000 }),
  ],
  'd:\\projects': [
    mkMockEntry('D:\\Projects', 'PrismBar', { isDir: true }),
    mkMockEntry('D:\\Projects', 'Kapsula', { isDir: true }),
    mkMockEntry('D:\\Projects', 'Screenshotter', { isDir: true }),
  ],
  'd:\\': [
    mkMockEntry('D:\\', 'Projects', { isDir: true }),
    mkMockEntry('D:\\', 'Archive', { isDir: true }),
    mkMockEntry('D:\\', 'Media', { isDir: true }),
  ],
  'd:\\archive': [
    mkMockEntry('D:\\Archive', 'Stress10k', { isDir: true }),
    mkMockEntry('D:\\Archive', 'EmptyFolder', { isDir: true }),
    mkMockEntry('D:\\Archive', 'backup-2026.zip', { category: 'archive', extension: 'zip', sizeBytes: 312_000_000 }),
  ],
  'd:\\archive\\emptyfolder': [],
  'c:\\users\\artyom\\downloads': [
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'Installers', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'Manrope-Cyrillic.woff2', { category: 'file', extension: 'woff2', sizeBytes: 94_200, modifiedMs: MOCK_NOW_MS - 700_000 }),
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'wall-obsidian-4k.webp', { category: 'image', extension: 'webp', sizeBytes: 3_420_000, hasPreview: true, modifiedMs: MOCK_NOW_MS - 3_200_000 }),
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'report-q4.pdf', { category: 'document', extension: 'pdf', sizeBytes: 1_240_500, hasPreview: false, modifiedMs: MOCK_NOW_MS - 86_400_000 }),
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'ambient-synth.flac', { category: 'audio', extension: 'flac', sizeBytes: 34_800_000, modifiedMs: MOCK_NOW_MS - 190_000_000 }),
  ],
  'c:\\users\\artyom\\desktop': [
    mkMockEntry('C:\\Users\\Artyom\\Desktop', 'PrismBar.lnk', { category: 'app', extension: 'lnk', sizeBytes: 2_048 }),
    mkMockEntry('C:\\Users\\Artyom\\Desktop', 'notes-sprint.md', { category: 'document', extension: 'md', sizeBytes: 6_420 }),
  ],
  'c:\\users\\artyom\\documents': [
    mkMockEntry('C:\\Users\\Artyom\\Documents', 'Architecture', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom\\Documents', 'roadmap-2026.md', { category: 'document', extension: 'md', sizeBytes: 18_900 }),
  ],
  'c:\\users\\artyom\\pictures': [
    mkMockEntry('C:\\Users\\Artyom\\Pictures', 'Screenshots', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom\\Pictures', 'hero-obsidian.png', { category: 'image', extension: 'png', sizeBytes: 2_190_000, hasPreview: true }),
  ],
  'c:\\users\\artyom\\videos': [
    mkMockEntry('C:\\Users\\Artyom\\Videos', 'Captures', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom\\Videos', 'explorer-60fps.mp4', { category: 'video', extension: 'mp4', sizeBytes: 64_100_000, hasPreview: true }),
  ],
  'c:\\users\\artyom\\music': [
    mkMockEntry('C:\\Users\\Artyom\\Music', 'ambient-focus.flac', { category: 'audio', extension: 'flac', sizeBytes: 41_200_000 }),
  ],
  'c:\\users\\artyom': [
    mkMockEntry('C:\\Users\\Artyom', 'Desktop', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Downloads', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Documents', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Pictures', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Music', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Videos', { isDir: true }),
  ],
  'c:\\': [
    mkMockEntry('C:\\', 'Users', { isDir: true }),
    mkMockEntry('C:\\', 'Program Files', { isDir: true }),
    mkMockEntry('C:\\', 'Windows', { isDir: true }),
  ],
  'e:\\': [
    mkMockEntry('E:\\', 'Backups', { isDir: true }),
    mkMockEntry('E:\\', 'drivers-pack.zip', { category: 'archive', extension: 'zip', sizeBytes: 512_000_000 }),
  ],
};

function buildMockBreadcrumbs(normPath: string): BreadcrumbPart[] {
  const low = normPath.toLowerCase();
  if (low === VIRTUAL_NEWTAB_URI) return [{ name: 'Новая вкладка', path: VIRTUAL_NEWTAB_URI }];
  if (low === VIRTUAL_RECENT_URI) return [{ name: 'Недавние', path: VIRTUAL_RECENT_URI }];
  if (low === VIRTUAL_TRASH_URI) return [{ name: 'Корзина', path: VIRTUAL_TRASH_URI }];
  if (low === VIRTUAL_NETWORK_URI) return [{ name: 'Сеть', path: VIRTUAL_NETWORK_URI }];
  const clean = normPath.replace(/\//g, '\\');
  if (/^[a-zA-Z]:\\/.test(clean)) {
    const drive = clean.slice(0, 2).toUpperCase();
    const out: BreadcrumbPart[] = [{ name: drive, path: `${drive}\\` }];
    let acc = `${drive}\\`;
    for (const seg of clean.slice(3).split('\\').filter(Boolean)) {
      acc = acc.endsWith('\\') ? `${acc}${seg}` : `${acc}\\${seg}`;
      out.push({ name: seg, path: acc });
    }
    return out;
  }
  return [{ name: normPath, path: normPath }];
}

function sortMockEntries(
  entries: FileEntry[],
  sortBy: ExplorerSortBy,
  sortDir: ExplorerSortDir,
): FileEntry[] {
  const copy = [...entries];
  const mul = sortDir === 'desc' ? -1 : 1;
  copy.sort((a, b) => {
    if (sortBy !== 'date' && a.isDir !== b.isDir) {
      return a.isDir ? -1 : 1;
    }
    let cmp = 0;
    if (sortBy === 'date') cmp = a.modifiedMs - b.modifiedMs;
    else if (sortBy === 'size') cmp = a.sizeBytes - b.sizeBytes;
    else if (sortBy === 'type') cmp = a.extension.localeCompare(b.extension);
    else cmp = a.name.localeCompare(b.name, 'ru', { numeric: true, sensitivity: 'base' });
    return cmp !== 0 ? cmp * mul : a.name.localeCompare(b.name, 'ru', { numeric: true });
  });
  return copy;
}

// Mutable in-memory mock FS overlay preserving immutable MOCK_FOLDERS seed fixtures
let mockFolderOverlay: Map<string, FileEntry[]> | null = null;
let mockTrashList: FileEntry[] | null = null;
const mockReadonlySet = new Set<string>();
let mockClipboard: FileClipboardState = { paths: [], operation: 'none' };

type MockUndoRecord =
  | { kind: 'rename'; label: string; pairs: Array<{ oldPath: string; newPath: string }> }
  | { kind: 'move'; label: string; pairs: Array<{ fromPath: string; toPath: string; entry: FileEntry }> }
  | { kind: 'trash'; label: string; items: Array<{ parentKey: string; entry: FileEntry; trashPath: string }> };

let mockUndoStack: MockUndoRecord[] = [];
let mockTransferSeq = 0;

interface MockTransferHandle {
  jobId: string;
  paused: boolean;
  canceled: boolean;
  applyAll: TransferConflictAction | null;
  pendingConflictResolve: ((decision: { action: TransferConflictAction; applyToAll: boolean }) => void) | null;
  resumeWaiters: Array<() => void>;
}

const mockActiveTransfers = new Map<string, MockTransferHandle>();

function ensureMockOverlay(): Map<string, FileEntry[]> {
  if (!mockFolderOverlay) {
    mockFolderOverlay = new Map();
    for (const [k, list] of Object.entries(MOCK_FOLDERS)) {
      mockFolderOverlay.set(
        k,
        list.map((e) => ({ ...e })),
      );
    }
  }
  return mockFolderOverlay;
}

function ensureMockTrash(): FileEntry[] {
  if (!mockTrashList) {
    mockTrashList = [
      mkMockEntry('C:\\$Recycle.Bin', 'old-draft.md', {
        category: 'document',
        extension: 'md',
        sizeBytes: 12_400,
      }),
      mkMockEntry('C:\\$Recycle.Bin', 'temp-capture.png', {
        category: 'image',
        extension: 'png',
        sizeBytes: 840_200,
        hasPreview: true,
      }),
    ];
  }
  return mockTrashList;
}

/** Resets the in-memory browser-preview mock filesystem, clipboard, attributes, and undo stack cleanly. */
export function resetMockFileSystem(): void {
  mockFolderOverlay = null;
  mockTrashList = null;
  mockReadonlySet.clear();
  mockClipboard = { paths: [], operation: 'none' };
  mockUndoStack = [];
  mockShaCache.clear();
  mockFolderSizeCache.clear();
  mockQuickLookTokens.clear();
  for (const h of mockActiveTransfers.values()) {
    h.canceled = true;
    h.pendingConflictResolve?.({ action: 'cancel', applyToAll: false });
    h.resumeWaiters.splice(0).forEach((fn) => fn());
  }
  mockActiveTransfers.clear();
}

function classifyMockExt(ext: string): { category: string; hasPreview: boolean } {
  const e = ext.toLowerCase();
  if (['png', 'jpg', 'jpeg', 'webp', 'gif', 'svg', 'bmp', 'ico', 'avif'].includes(e)) {
    return { category: 'image', hasPreview: true };
  }
  if (['mp4', 'mkv', 'webm', 'mov', 'avi'].includes(e)) {
    return { category: 'video', hasPreview: true };
  }
  if (['mp3', 'wav', 'flac', 'ogg', 'm4a'].includes(e)) {
    return { category: 'audio', hasPreview: false };
  }
  if (['zip', 'rar', '7z', 'tar', 'gz'].includes(e)) {
    return { category: 'archive', hasPreview: false };
  }
  if (e === 'pdf') return { category: 'document', hasPreview: false };
  if (['txt', 'md', 'doc', 'docx', 'csv', 'rtf'].includes(e)) {
    return { category: 'document', hasPreview: false };
  }
  if (['exe', 'msi', 'bat', 'cmd', 'lnk', 'ps1'].includes(e)) {
    return { category: 'app', hasPreview: false };
  }
  if (['ts', 'tsx', 'js', 'jsx', 'rs', 'json', 'toml', 'css', 'html', 'py', 'yml', 'yaml'].includes(e)) {
    return { category: 'code', hasPreview: false };
  }
  return { category: 'file', hasPreview: false };
}

function mockParentOf(path: string): string | null {
  const crumbs = buildMockBreadcrumbs(path);
  return crumbs.length > 1 ? crumbs[crumbs.length - 2].path : null;
}

function mockJoinPath(parent: string, name: string): string {
  const clean = parent.replace(/\//g, '\\');
  return clean.endsWith('\\') ? `${clean}${name}` : `${clean}\\${name}`;
}

function mockRewriteSubtreePaths(
  overlay: Map<string, FileEntry[]>,
  oldDirPath: string,
  newDirPath: string,
): void {
  const oldKey = normalizeLocationKey(oldDirPath);
  const oldPrefix = `${oldKey}\\`;
  const entriesToMove: Array<[string, FileEntry[]]> = [];
  for (const [k, list] of overlay.entries()) {
    if (k === oldKey || k.startsWith(oldPrefix)) {
      entriesToMove.push([k, list]);
    }
  }
  for (const [k] of entriesToMove) {
    overlay.delete(k);
  }
  for (const [k, list] of entriesToMove) {
    const suffix = k === oldKey ? '' : k.slice(oldKey.length);
    const nextDirRaw = `${newDirPath}${suffix}`;
    const nextKey = normalizeLocationKey(nextDirRaw);
    const updated = list.map((e) => ({
      ...e,
      path: mockJoinPath(nextDirRaw, e.name),
    }));
    overlay.set(nextKey, updated);
  }
}

function mockCloneSubtree(
  overlay: Map<string, FileEntry[]>,
  oldDirPath: string,
  newDirPath: string,
): void {
  const oldKey = normalizeLocationKey(oldDirPath);
  const oldPrefix = `${oldKey}\\`;
  const snapshot: Array<[string, FileEntry[]]> = [];
  for (const [k, list] of overlay.entries()) {
    if (k === oldKey || k.startsWith(oldPrefix)) {
      snapshot.push([k, list]);
    }
  }
  if (snapshot.length === 0) {
    overlay.set(normalizeLocationKey(newDirPath), []);
    return;
  }
  for (const [k, list] of snapshot) {
    const suffix = k === oldKey ? '' : k.slice(oldKey.length);
    const nextDirRaw = `${newDirPath}${suffix}`;
    const nextKey = normalizeLocationKey(nextDirRaw);
    overlay.set(
      nextKey,
      list.map((e) => ({ ...e, path: mockJoinPath(nextDirRaw, e.name) })),
    );
  }
}

function mockDeleteSubtree(overlay: Map<string, FileEntry[]>, dirPath: string): void {
  const key = normalizeLocationKey(dirPath);
  const prefix = `${key}\\`;
  for (const k of Array.from(overlay.keys())) {
    if (k === key || k.startsWith(prefix)) {
      overlay.delete(k);
    }
  }
}

export function getMockDirectoryListing(
  path: string,
  opts?: { sortBy?: ExplorerSortBy; sortDir?: ExplorerSortDir; showHidden?: boolean },
): DirectoryListing {
  const raw = path.trim() || MOCK_DEFAULT_PATH;
  const key = normalizeLocationKey(raw);
  const sortBy = opts?.sortBy ?? 'name';
  const sortDir = opts?.sortDir ?? 'asc';
  const showHidden = opts?.showHidden ?? false;
  const overlay = ensureMockOverlay();

  if (key === VIRTUAL_NEWTAB_URI) {
    return {
      currentPath: VIRTUAL_NEWTAB_URI,
      parentPath: null,
      breadcrumbs: buildMockBreadcrumbs(VIRTUAL_NEWTAB_URI),
      entries: [],
      totalCount: 0,
      drives: MOCK_DRIVES,
      quickRoots: MOCK_QUICK_ROOTS,
    };
  }

  if (key === VIRTUAL_RECENT_URI) {
    const proj = overlay.get('d:\\projects\\prismbar') ?? [];
    const dl = overlay.get('c:\\users\\artyom\\downloads') ?? [];
    const picks = [proj[4], proj[5], dl[2], proj[9]].filter(Boolean);
    const entries = sortMockEntries(picks, sortBy, sortDir);
    return {
      currentPath: VIRTUAL_RECENT_URI,
      parentPath: null,
      breadcrumbs: buildMockBreadcrumbs(VIRTUAL_RECENT_URI),
      entries,
      totalCount: entries.length,
      drives: MOCK_DRIVES,
      quickRoots: MOCK_QUICK_ROOTS,
    };
  }

  if (key === VIRTUAL_TRASH_URI) {
    const entries = sortMockEntries(ensureMockTrash(), sortBy, sortDir);
    return {
      currentPath: VIRTUAL_TRASH_URI,
      parentPath: null,
      breadcrumbs: buildMockBreadcrumbs(VIRTUAL_TRASH_URI),
      entries,
      totalCount: entries.length,
      drives: MOCK_DRIVES,
      quickRoots: MOCK_QUICK_ROOTS,
    };
  }

  if (key === VIRTUAL_NETWORK_URI) {
    const entries: FileEntry[] = [
      mkMockEntry('\\\\NAS-STUDIO', 'MediaShare (Z:)', {
        path: '\\\\NAS-STUDIO\\MediaShare',
        isDir: true,
        category: 'folder',
      }),
    ];
    return {
      currentPath: VIRTUAL_NETWORK_URI,
      parentPath: null,
      breadcrumbs: buildMockBreadcrumbs(VIRTUAL_NETWORK_URI),
      entries,
      totalCount: entries.length,
      drives: MOCK_DRIVES,
      quickRoots: MOCK_QUICK_ROOTS,
    };
  }

  if (key === normalizeLocationKey(MOCK_STRESS_10K_PATH)) {
    const entries = sortMockEntries(getMockStress10kEntries(), sortBy, sortDir);
    return {
      currentPath: MOCK_STRESS_10K_PATH,
      parentPath: 'D:\\Archive',
      breadcrumbs: buildMockBreadcrumbs(MOCK_STRESS_10K_PATH),
      entries,
      totalCount: entries.length,
      drives: MOCK_DRIVES,
      quickRoots: MOCK_QUICK_ROOTS,
    };
  }

  const found = overlay.get(key);
  if (!found) {
    throw new Error(`Папка не найдена: ${raw}`);
  }
  const canonicalPath =
    MOCK_QUICK_ROOTS.find((q) => normalizeLocationKey(q.path) === key)?.path ??
    MOCK_DRIVES.find((d) => normalizeLocationKey(d.path) === key)?.path ??
    raw.replace(/\//g, '\\');

  const filtered = showHidden ? found : found.filter((e) => !e.isHidden);
  const sorted = sortMockEntries(filtered, sortBy, sortDir);
  const crumbs = buildMockBreadcrumbs(canonicalPath);
  const parentPath = crumbs.length > 1 ? crumbs[crumbs.length - 2].path : null;

  return {
    currentPath: canonicalPath,
    parentPath,
    breadcrumbs: crumbs,
    entries: sorted,
    totalCount: sorted.length,
    drives: MOCK_DRIVES,
    quickRoots: MOCK_QUICK_ROOTS,
  };
}

export function getMockVisitedFolders(): VisitedFolderEntry[] {
  return [
    { path: 'D:\\Projects\\PrismBar', visits: 18, lastVisitedMs: MOCK_NOW_MS - 120_000 },
    { path: 'C:\\Users\\Artyom\\Downloads', visits: 12, lastVisitedMs: MOCK_NOW_MS - 600_000 },
    { path: 'D:\\Projects\\PrismBar\\src\\components\\explorer', visits: 9, lastVisitedMs: MOCK_NOW_MS - 1_500_000 },
    { path: 'C:\\Users\\Artyom\\Desktop', visits: 7, lastVisitedMs: MOCK_NOW_MS - 3_600_000 },
    { path: 'C:\\Users\\Artyom\\Documents', visits: 5, lastVisitedMs: MOCK_NOW_MS - 18_000_000 },
    { path: 'D:\\Archive', visits: 4, lastVisitedMs: MOCK_NOW_MS - 86_400_000 },
  ];
}

export function getMockRecentFiles(): FileEntry[] {
  const overlay = ensureMockOverlay();
  const proj = overlay.get('d:\\projects\\prismbar') ?? [];
  const dl = overlay.get('c:\\users\\artyom\\downloads') ?? [];
  const docs = overlay.get('c:\\users\\artyom\\documents') ?? [];
  const pics = overlay.get('c:\\users\\artyom\\pictures') ?? [];
  const picks = [proj[4], proj[5], dl[2], proj[9], docs[1], pics[1]].filter(Boolean);
  return sortMockEntries(picks, 'date', 'desc');
}

export function getMockSubfolders(path: string, showHidden = false): BreadcrumbPart[] {
  if (isVirtualLocation(path)) return [];
  const listing = getMockDirectoryListing(path, { sortBy: 'name', sortDir: 'asc', showHidden });
  return listing.entries
    .filter((e) => e.isDir)
    .map((e) => ({ name: e.name, path: e.path }));
}

export function mockCreateFolder(parentPath: string, name: string): FileEntry {
  if (isVirtualLocation(parentPath)) {
    throw new Error('Нельзя создавать папки в виртуальном разделе');
  }
  const check = validateWindowsFilenameClient(name);
  if (!check.valid) throw new Error(check.error ?? 'Недопустимое имя');
  const overlay = ensureMockOverlay();
  const key = normalizeLocationKey(parentPath);
  const list = overlay.get(key);
  if (!list) throw new Error(`Родительская папка не найдена: ${parentPath}`);
  if (list.some((e) => e.name.toLowerCase() === check.trimmed.toLowerCase())) {
    throw new Error(`Элемент «${check.trimmed}» уже существует`);
  }
  const fullPath = mockJoinPath(parentPath, check.trimmed);
  const entry = mkMockEntry(parentPath, check.trimmed, {
    path: fullPath,
    isDir: true,
    modifiedMs: Date.now(),
  });
  list.push(entry);
  overlay.set(normalizeLocationKey(fullPath), []);
  mockFolderSizeCache.delete(key);
  return { ...entry };
}

export function mockCreateFile(parentPath: string, name: string, content?: string | null): FileEntry {
  if (isVirtualLocation(parentPath)) {
    throw new Error('Нельзя создавать файлы в виртуальном разделе');
  }
  const check = validateWindowsFilenameClient(name);
  if (!check.valid) throw new Error(check.error ?? 'Недопустимое имя');
  const overlay = ensureMockOverlay();
  const key = normalizeLocationKey(parentPath);
  const list = overlay.get(key);
  if (!list) throw new Error(`Родительская папка не найдена: ${parentPath}`);
  if (list.some((e) => e.name.toLowerCase() === check.trimmed.toLowerCase())) {
    throw new Error(`Элемент «${check.trimmed}» уже существует`);
  }
  const ext = check.trimmed.includes('.') ? check.trimmed.split('.').pop()?.toLowerCase() ?? '' : '';
  const { category, hasPreview } = classifyMockExt(ext);
  const fullPath = mockJoinPath(parentPath, check.trimmed);
  const entry = mkMockEntry(parentPath, check.trimmed, {
    path: fullPath,
    isDir: false,
    sizeBytes: content ? content.length : 0,
    modifiedMs: Date.now(),
    extension: ext,
    category,
    hasPreview,
  });
  list.push(entry);
  mockFolderSizeCache.delete(key);
  return { ...entry };
}

export function mockRenameItem(path: string, newName: string, recordUndo = true): FileEntry {
  if (isVirtualLocation(path)) throw new Error('Нельзя переименовать виртуальный раздел');
  const check = validateWindowsFilenameClient(newName);
  if (!check.valid) throw new Error(check.error ?? 'Недопустимое имя');
  const overlay = ensureMockOverlay();
  const parent = mockParentOf(path);
  if (!parent) throw new Error('Нельзя переименовать корневой диск');
  const parentKey = normalizeLocationKey(parent);
  const list = overlay.get(parentKey);
  if (!list) throw new Error(`Элемент не найден: ${path}`);
  const idx = list.findIndex((e) => normalizeLocationKey(e.path) === normalizeLocationKey(path));
  if (idx < 0) throw new Error(`Элемент не найден: ${path}`);
  const existing = list[idx];
  if (existing.name === check.trimmed) return { ...existing };

  const caseOnly = existing.name.toLowerCase() === check.trimmed.toLowerCase();
  if (
    !caseOnly &&
    list.some((e, i) => i !== idx && e.name.toLowerCase() === check.trimmed.toLowerCase())
  ) {
    throw new Error(`Элемент «${check.trimmed}» уже существует`);
  }

  const nextPath = mockJoinPath(parent, check.trimmed);
  const ext = existing.isDir
    ? ''
    : check.trimmed.includes('.')
      ? check.trimmed.split('.').pop()?.toLowerCase() ?? ''
      : '';
  const { category, hasPreview } = existing.isDir
    ? { category: 'folder', hasPreview: false }
    : classifyMockExt(ext);

  const updated: FileEntry = {
    ...existing,
    name: check.trimmed,
    path: nextPath,
    extension: ext,
    category,
    hasPreview,
  };
  list[idx] = updated;
  if (existing.isDir) {
    mockRewriteSubtreePaths(overlay, existing.path, nextPath);
  }
  const oldKey = normalizeLocationKey(existing.path);
  if (mockReadonlySet.delete(oldKey)) {
    mockReadonlySet.add(normalizeLocationKey(nextPath));
  }
  if (recordUndo) {
    mockUndoStack.push({
      kind: 'rename',
      label: `Переименование «${check.trimmed}»`,
      pairs: [{ oldPath: existing.path, newPath: nextPath }],
    });
  }
  return { ...updated };
}

export function mockBatchRename(pairs: BatchRenamePair[]): BatchRenameResult {
  if (pairs.length === 0) throw new Error('Список элементов для переименования пуст');
  const overlay = ensureMockOverlay();

  // Validate all pairs upfront
  const planned: Array<{
    parentKey: string;
    parent: string;
    oldPath: string;
    newPath: string;
    newName: string;
    entry: FileEntry;
  }> = [];
  const seenOld = new Set<string>();
  const seenNew = new Set<string>();
  const participatingOld = new Set<string>();

  for (const pair of pairs) {
    const check = validateWindowsFilenameClient(pair.newName);
    if (!check.valid) throw new Error(check.error ?? 'Недопустимое имя');
    const parent = mockParentOf(pair.oldPath);
    if (!parent) throw new Error('Нельзя переименовать корневой диск');
    const parentKey = normalizeLocationKey(parent);
    const list = overlay.get(parentKey);
    const entry = list?.find(
      (e) => normalizeLocationKey(e.path) === normalizeLocationKey(pair.oldPath),
    );
    if (!entry) throw new Error(`Элемент не найден: ${pair.oldPath}`);
    const oldLow = normalizeLocationKey(entry.path);
    const newPath = mockJoinPath(parent, check.trimmed);
    const newLow = normalizeLocationKey(newPath);
    if (seenOld.has(oldLow)) throw new Error(`Дублирующийся исходный путь: ${entry.path}`);
    if (seenNew.has(newLow)) throw new Error(`Конфликт имён в пакете: «${check.trimmed}»`);
    seenOld.add(oldLow);
    seenNew.add(newLow);
    participatingOld.add(oldLow);
    planned.push({
      parentKey,
      parent,
      oldPath: entry.path,
      newPath,
      newName: check.trimmed,
      entry,
    });
  }

  for (const item of planned) {
    if (item.oldPath === item.newPath) continue;
    const list = overlay.get(item.parentKey) ?? [];
    const newLow = normalizeLocationKey(item.newPath);
    if (
      !participatingOld.has(newLow) &&
      list.some((e) => normalizeLocationKey(e.path) === newLow)
    ) {
      throw new Error(`Элемент «${item.newName}» уже существует`);
    }
  }

  const active = planned.filter((p) => p.oldPath !== p.newPath);
  const renamed: FileEntry[] = [];
  const oldPaths: string[] = [];
  const newPaths: string[] = [];

  for (const item of active) {
    const ext = item.entry.isDir
      ? ''
      : item.newName.includes('.')
        ? item.newName.split('.').pop()?.toLowerCase() ?? ''
        : '';
    const { category, hasPreview } = item.entry.isDir
      ? { category: 'folder', hasPreview: false }
      : classifyMockExt(ext);
    const prevPath = item.entry.path;
    item.entry.name = item.newName;
    item.entry.path = item.newPath;
    item.entry.extension = ext;
    item.entry.category = category;
    item.entry.hasPreview = hasPreview;
    if (item.entry.isDir) {
      mockRewriteSubtreePaths(overlay, prevPath, item.newPath);
    }
    renamed.push({ ...item.entry });
    oldPaths.push(item.oldPath);
    newPaths.push(item.newPath);
  }

  if (oldPaths.length > 0) {
    mockUndoStack.push({
      kind: 'rename',
      label: `Пакетное переименование (${oldPaths.length})`,
      pairs: oldPaths.map((oldPath, i) => ({ oldPath, newPath: newPaths[i] })),
    });
  }

  return { renamed, oldPaths, newPaths };
}

export function mockSetClipboardFiles(
  paths: string[],
  operation: 'copy' | 'cut',
): FileClipboardState {
  if (paths.length === 0) throw new Error('Не выбраны файлы для буфера обмена');
  mockClipboard = { paths: [...paths], operation };
  return { paths: [...mockClipboard.paths], operation: mockClipboard.operation };
}

export function mockGetClipboardFiles(): FileClipboardState {
  return { paths: [...mockClipboard.paths], operation: mockClipboard.operation };
}

export function mockClearClipboardIfCut(): boolean {
  if (mockClipboard.operation === 'cut') {
    mockClipboard = { paths: [], operation: 'none' };
    return true;
  }
  return false;
}

export function mockTrashItems(paths: string[]): number {
  if (paths.length === 0) throw new Error('Не выбраны элементы для удаления');
  const overlay = ensureMockOverlay();
  const trash = ensureMockTrash();
  const undoItems: Array<{ parentKey: string; entry: FileEntry; trashPath: string }> = [];

  for (const p of paths) {
    if (isVirtualLocation(p)) throw new Error('Нельзя удалить виртуальный раздел');
    const parent = mockParentOf(p);
    if (!parent) throw new Error(`Нельзя удалить корневой диск: ${p}`);
    const parentKey = normalizeLocationKey(parent);
    const list = overlay.get(parentKey);
    if (!list) throw new Error(`Элемент не найден: ${p}`);
    const idx = list.findIndex((e) => normalizeLocationKey(e.path) === normalizeLocationKey(p));
    if (idx < 0) throw new Error(`Элемент не найден: ${p}`);
    const [removed] = list.splice(idx, 1);
    const trashPath = `C:\\$Recycle.Bin\\${removed.name}`;
    trash.unshift({ ...removed, path: trashPath });
    undoItems.push({ parentKey, entry: removed, trashPath });
    mockFolderSizeCache.delete(parentKey);
  }

  if (undoItems.length > 0) {
    mockUndoStack.push({
      kind: 'trash',
      label:
        undoItems.length === 1
          ? `Удаление «${undoItems[0].entry.name}»`
          : `Удаление (${undoItems.length})`,
      items: undoItems,
    });
  }
  return undoItems.length;
}

export function mockDeletePermanent(paths: string[], confirmed: boolean): number {
  if (!confirmed) {
    throw new Error('Необратимое удаление требует явного подтверждения пользователя');
  }
  if (paths.length === 0) throw new Error('Не выбраны элементы для удаления');
  const overlay = ensureMockOverlay();
  const trash = ensureMockTrash();
  let deleted = 0;
  for (const p of paths) {
    if (isVirtualLocation(p)) throw new Error('Нельзя удалить виртуальный раздел');
    const normP = normalizeLocationKey(p);
    const parent = mockParentOf(p);
    const parentKey = parent ? normalizeLocationKey(parent) : '';
    const list = parentKey ? overlay.get(parentKey) : undefined;
    const idx = list ? list.findIndex((e) => normalizeLocationKey(e.path) === normP) : -1;
    if (list && idx >= 0) {
      const [removed] = list.splice(idx, 1);
      if (removed.isDir) {
        mockDeleteSubtree(overlay, removed.path);
      }
      mockReadonlySet.delete(normalizeLocationKey(removed.path));
      mockFolderSizeCache.delete(parentKey);
      deleted += 1;
      continue;
    }
    const trashIdx = trash.findIndex((e) => normalizeLocationKey(e.path) === normP);
    if (trashIdx >= 0) {
      trash.splice(trashIdx, 1);
      deleted += 1;
      continue;
    }
    if (!parent) throw new Error(`Нельзя удалить корневой диск: ${p}`);
    throw new Error(`Элемент не найден: ${p}`);
  }
  return deleted;
}

export function mockGetUndoStatus(): UndoStatus {
  const top = mockUndoStack[mockUndoStack.length - 1] ?? null;
  return {
    canUndo: mockUndoStack.length > 0,
    depth: mockUndoStack.length,
    label: top?.label ?? null,
  };
}

export function mockUndoLast(): UndoResult {
  const top = mockUndoStack.pop();
  if (!top) {
    return {
      undone: false,
      label: null,
      restoredPaths: [],
      affectedDirs: [],
      remaining: 0,
    };
  }

  const overlay = ensureMockOverlay();
  const restoredPaths: string[] = [];
  const affectedSet = new Set<string>();

  if (top.kind === 'rename') {
    const revPairs: BatchRenamePair[] = top.pairs.map((p) => ({
      oldPath: p.newPath,
      newName: p.oldPath.split('\\').pop() ?? p.oldPath,
    }));
    const prevLen = mockUndoStack.length;
    const res = mockBatchRename(revPairs);
    // Remove auto-pushed undo entry from mockBatchRename
    if (mockUndoStack.length > prevLen) mockUndoStack.pop();
    for (const np of res.newPaths) {
      restoredPaths.push(np);
      const par = mockParentOf(np);
      if (par) affectedSet.add(par);
    }
  } else if (top.kind === 'move') {
    for (const pair of top.pairs) {
      const fromParent = mockParentOf(pair.fromPath);
      const toParent = mockParentOf(pair.toPath);
      if (!fromParent || !toParent) continue;
      const fromList = overlay.get(normalizeLocationKey(fromParent));
      const toList = overlay.get(normalizeLocationKey(toParent));
      if (!fromList || !toList) throw new Error('Исходная папка недоступна');
      if (fromList.some((e) => normalizeLocationKey(e.path) === normalizeLocationKey(pair.fromPath))) {
        throw new Error(`Путь уже занят: ${pair.fromPath}`);
      }
      const idx = toList.findIndex(
        (e) => normalizeLocationKey(e.path) === normalizeLocationKey(pair.toPath),
      );
      if (idx < 0) throw new Error(`Элемент не найден: ${pair.toPath}`);
      const [movedBack] = toList.splice(idx, 1);
      movedBack.path = pair.fromPath;
      movedBack.name = pair.fromPath.split('\\').pop() ?? movedBack.name;
      fromList.push(movedBack);
      if (movedBack.isDir) {
        mockRewriteSubtreePaths(overlay, pair.toPath, pair.fromPath);
      }
      restoredPaths.push(pair.fromPath);
      affectedSet.add(fromParent);
      affectedSet.add(toParent);
    }
  } else if (top.kind === 'trash') {
    const trash = ensureMockTrash();
    for (const item of top.items) {
      const list = overlay.get(item.parentKey);
      if (!list) throw new Error('Исходная папка больше не существует');
      if (list.some((e) => normalizeLocationKey(e.path) === normalizeLocationKey(item.entry.path))) {
        throw new Error(`Элемент уже существует: ${item.entry.path}`);
      }
      list.push({ ...item.entry });
      const tIdx = trash.findIndex((t) => t.path === item.trashPath);
      if (tIdx >= 0) trash.splice(tIdx, 1);
      restoredPaths.push(item.entry.path);
      const par = mockParentOf(item.entry.path);
      if (par) affectedSet.add(par);
    }
    affectedSet.add(VIRTUAL_TRASH_URI);
  }

  return {
    undone: true,
    label: top.label,
    restoredPaths,
    affectedDirs: Array.from(affectedSet),
    remaining: mockUndoStack.length,
  };
}

export function mockGetProperties(paths: string[]): ItemPropertiesDetails {
  if (paths.length === 0) throw new Error('Не выбраны элементы для просмотра свойств');
  if (paths.length === 1 && isVirtualLocation(paths[0])) {
    const key = normalizeLocationKey(paths[0]);
    return {
      paths: [key],
      isMulti: false,
      isVirtual: true,
      name: deriveTabLabel(key),
      parentPath: null,
      isDir: true,
      itemCount: 1,
      fileCount: 0,
      folderCount: 1,
      totalSizeBytes: 0,
      createdMs: 0,
      modifiedMs: 0,
      accessedMs: 0,
      extension: '',
      category: 'folder',
      isHidden: false,
      isHiddenMixed: false,
      isReadonly: true,
      isReadonlyMixed: false,
      isSystem: false,
      isArchive: false,
      cachedSha256: null,
      cachedFolderSize: null,
    };
  }
  if (paths.length === 1) {
    const details = getMockItemInspectorDetails(paths[0]);
    const key = normalizeLocationKey(details.path);
    return {
      paths: [details.path],
      isMulti: false,
      isVirtual: false,
      name: details.name,
      parentPath: details.parentPath,
      isDir: details.isDir,
      itemCount: 1,
      fileCount: details.isDir ? 0 : 1,
      folderCount: details.isDir ? 1 : 0,
      totalSizeBytes: details.sizeBytes,
      createdMs: details.createdMs,
      modifiedMs: details.modifiedMs,
      accessedMs: details.modifiedMs,
      extension: details.extension,
      category: details.category,
      isHidden: details.isHidden,
      isHiddenMixed: false,
      isReadonly: mockReadonlySet.has(key),
      isReadonlyMixed: false,
      isSystem: false,
      isArchive: true,
      cachedSha256: details.cachedSha256,
      cachedFolderSize: details.cachedFolderSize,
    };
  }

  let fileCount = 0;
  let folderCount = 0;
  let totalSizeBytes = 0;
  let latestMod = 0;
  let hiddenT = 0;
  let hiddenF = 0;
  let roT = 0;
  let roF = 0;
  let commonParent: string | null = null;
  let parentOk = true;

  for (const p of paths) {
    const entry = findMockEntryByPath(p);
    if (!entry) throw new Error(`Элемент не найден: ${p}`);
    if (entry.isDir) folderCount += 1;
    else {
      fileCount += 1;
      totalSizeBytes += entry.sizeBytes;
    }
    latestMod = Math.max(latestMod, entry.modifiedMs);
    if (entry.isHidden) hiddenT += 1;
    else hiddenF += 1;
    if (mockReadonlySet.has(normalizeLocationKey(entry.path))) roT += 1;
    else roF += 1;
    const par = mockParentOf(entry.path);
    if (parentOk) {
      if (commonParent === null) commonParent = par;
      else if (par && normalizeLocationKey(commonParent) !== normalizeLocationKey(par)) {
        commonParent = null;
        parentOk = false;
      }
    }
  }

  return {
    paths: [...paths],
    isMulti: true,
    isVirtual: false,
    name: `Выбрано объектов: ${paths.length}`,
    parentPath: commonParent,
    isDir: fileCount === 0 && folderCount > 0,
    itemCount: paths.length,
    fileCount,
    folderCount,
    totalSizeBytes,
    createdMs: 0,
    modifiedMs: latestMod,
    accessedMs: latestMod,
    extension: '',
    category: 'multi',
    isHidden: hiddenT > 0 && hiddenF === 0,
    isHiddenMixed: hiddenT > 0 && hiddenF > 0,
    isReadonly: roT > 0 && roF === 0,
    isReadonlyMixed: roT > 0 && roF > 0,
    isSystem: false,
    isArchive: true,
    cachedSha256: null,
    cachedFolderSize: null,
  };
}

export function mockSetAttributes(
  paths: string[],
  hidden?: boolean | null,
  readonly?: boolean | null,
): number {
  let updated = 0;
  for (const p of paths) {
    if (isVirtualLocation(p)) throw new Error('Нельзя изменять атрибуты виртуального раздела');
    const entry = findMockEntryByPath(p);
    if (!entry) throw new Error(`Элемент не найден: ${p}`);
    if (hidden !== undefined && hidden !== null) {
      entry.isHidden = hidden;
    }
    if (readonly !== undefined && readonly !== null) {
      const k = normalizeLocationKey(entry.path);
      if (readonly) mockReadonlySet.add(k);
      else mockReadonlySet.delete(k);
    }
    updated += 1;
  }
  return updated;
}

export function mockPauseTransfer(jobId: string, paused: boolean): void {
  const h = mockActiveTransfers.get(jobId);
  if (!h) return;
  h.paused = paused;
  if (!paused) {
    h.resumeWaiters.splice(0).forEach((fn) => fn());
  }
}

export function mockCancelTransfer(jobId: string): void {
  const h = mockActiveTransfers.get(jobId);
  if (!h) return;
  h.canceled = true;
  h.paused = false;
  h.pendingConflictResolve?.({ action: 'cancel', applyToAll: false });
  h.pendingConflictResolve = null;
  h.resumeWaiters.splice(0).forEach((fn) => fn());
}

export function mockResolveTransferConflict(
  jobId: string,
  action: TransferConflictAction,
  applyToAll: boolean,
): void {
  const h = mockActiveTransfers.get(jobId);
  if (!h) return;
  if (action === 'cancel') {
    mockCancelTransfer(jobId);
    return;
  }
  if (applyToAll) h.applyAll = action;
  const resolve = h.pendingConflictResolve;
  h.pendingConflictResolve = null;
  resolve?.({ action, applyToAll });
}

/**
 * Browser-preview transfer simulator supporting real mutable mock FS copy/move,
 * same-directory copy deduplication (`— копия`), `> 400 ms` progress card for large files
 * (`>= 10 MiB` or `forceSlowMs`), Pause/Resume, Cancel, and interactive Conflict resolution.
 */
export function mockStartTransfer(
  req: TransferRequest,
  onProgress: (ev: TransferProgressEvent) => void,
  opts?: { stepDelayMs?: number },
): string {
  if (req.sources.length === 0) throw new Error('Не выбраны объекты для переноса');
  if (isVirtualLocation(req.targetDir)) {
    throw new Error('Нельзя вставлять или переносить файлы в виртуальный раздел');
  }
  const overlay = ensureMockOverlay();
  const targetKey = normalizeLocationKey(req.targetDir);
  if (!overlay.has(targetKey)) {
    throw new Error(`Папка назначения не найдена: ${req.targetDir}`);
  }
  for (const s of req.sources) {
    if (isSameOrDescendantPath(s, req.targetDir)) {
      throw new Error('Нельзя скопировать или переместить папку саму в себя');
    }
  }
  const operation: 'copy' | 'move' =
    req.mode === 'auto'
      ? resolveDropMode(req.sources, req.targetDir, false, false)
      : req.mode;

  if (operation === 'move') {
    const allSame = req.sources.every((s) => {
      const p = mockParentOf(s);
      return p !== null && normalizeLocationKey(p) === targetKey;
    });
    if (allSame) throw new Error('Элементы уже находятся в этой папке');
  }

  mockTransferSeq += 1;
  const jobId = `mock-xfer-${mockTransferSeq}`;
  const handle: MockTransferHandle = {
    jobId,
    paused: false,
    canceled: false,
    applyAll: null,
    pendingConflictResolve: null,
    resumeWaiters: [],
  };
  mockActiveTransfers.set(jobId, handle);

  const sourceEntries = req.sources
    .map((s) => findMockEntryByPath(s))
    .filter((e): e is FileEntry => e !== null);
  const totalBytes = sourceEntries.reduce(
    (acc, e) => acc + (e.isDir ? 4_096 : Math.max(1, e.sizeBytes)),
    0,
  );
  const sourceDir = mockParentOf(req.sources[0]) ?? '';
  const isSlowTransfer =
    totalBytes >= 10 * 1024 * 1024 || (opts?.stepDelayMs !== undefined && opts.stepDelayMs > 0);
  const stepDelay = opts?.stepDelayMs ?? (isSlowTransfer ? 220 : 0);

  const waitDelay = (ms: number) =>
    ms <= 0 ? Promise.resolve() : new Promise<void>((res) => setTimeout(res, ms));

  const waitWhilePaused = async (emitPaused: () => void, emitResumed: () => void) => {
    if (!handle.paused || handle.canceled) return;
    emitPaused();
    while (handle.paused && !handle.canceled) {
      await new Promise<void>((res) => handle.resumeWaiters.push(res));
    }
    if (!handle.canceled) emitResumed();
  };

  void (async () => {
    // Yield one microtask so `mockStartTransfer` always returns `jobId` before any `onProgress` event fires
    await Promise.resolve();
    const completedPaths: string[] = [];
    const movedUndo: Array<{ fromPath: string; toPath: string; entry: FileEntry }> = [];
    const affected = new Set<string>([req.targetDir]);
    let transferredBytes = 0;
    let completedItems = 0;
    let visible = false;
    const startMs = Date.now();

    const makeEvent = (
      status: TransferProgressEvent['status'],
      currentItem: string,
      conflict: TransferConflictInfo | null,
      error: string | null = null,
    ): TransferProgressEvent => {
      if (Date.now() - startMs >= 400 || status === 'conflict' || status === 'paused') {
        visible = true;
      }
      const elapsedSec = Math.max(0.15, (Date.now() - startMs) / 1000);
      const speed = transferredBytes > 0 ? Math.round(transferredBytes / elapsedSec) : 0;
      const remBytes = Math.max(0, totalBytes - transferredBytes);
      const eta = speed > 0 ? Math.ceil(remBytes / speed) : null;
      return {
        jobId,
        operation,
        status,
        visible,
        currentItem,
        sourceDir,
        targetDir: req.targetDir,
        totalItems: req.sources.length,
        completedItems,
        totalBytes,
        transferredBytes,
        speedBytesPerSec: speed,
        etaSeconds: eta,
        conflict,
        completedPaths: [...completedPaths],
        affectedDirs: Array.from(affected),
        error,
      };
    };

    try {
      for (let i = 0; i < req.sources.length; i += 1) {
        if (handle.canceled) break;
        const srcPath = req.sources[i];
        const srcParent = mockParentOf(srcPath);
        if (!srcParent) continue;
        const srcParentKey = normalizeLocationKey(srcParent);
        const srcList = overlay.get(srcParentKey);
        const dstList = overlay.get(targetKey);
        if (!srcList || !dstList) continue;
        const srcIdx = srcList.findIndex(
          (e) => normalizeLocationKey(e.path) === normalizeLocationKey(srcPath),
        );
        if (srcIdx < 0) continue;
        const srcEntry = srcList[srcIdx];
        affected.add(srcParent);

        const sameDir = srcParentKey === targetKey;
        if (operation === 'move' && sameDir) {
          completedItems += 1;
          continue;
        }

        let targetName = sameDir
          ? nextUniqueMockName(
              dstList.map((e) => e.name),
              srcEntry.name,
              srcEntry.isDir,
              'copy',
            )
          : srcEntry.name;

        const existingIdx = dstList.findIndex(
          (e) => e.name.toLowerCase() === targetName.toLowerCase(),
        );
        let replaceExisting = false;

        if (existingIdx >= 0) {
          const existing = dstList[existingIdx];
          let decision = handle.applyAll;
          if (!decision) {
            visible = true;
            const conflictInfo: TransferConflictInfo = {
              sourcePath: srcEntry.path,
              targetPath: existing.path,
              itemName: srcEntry.name,
              isDir: srcEntry.isDir,
              sourceSize: srcEntry.sizeBytes,
              targetSize: existing.sizeBytes,
              sourceModifiedMs: srcEntry.modifiedMs,
              targetModifiedMs: existing.modifiedMs,
              remainingItems: req.sources.length - i,
            };
            const conflictPromise = new Promise<{
              action: TransferConflictAction;
              applyToAll: boolean;
            }>((resolve) => {
              handle.pendingConflictResolve = resolve;
            });
            onProgress(makeEvent('conflict', srcEntry.name, conflictInfo));
            const res = await conflictPromise;
            if (handle.canceled || res.action === 'cancel') {
              handle.canceled = true;
              break;
            }
            decision = res.action;
          }

          if (decision === 'skip') {
            transferredBytes += srcEntry.isDir ? 4_096 : Math.max(1, srcEntry.sizeBytes);
            completedItems += 1;
            onProgress(makeEvent('running', srcEntry.name, null));
            continue;
          }
          if (decision === 'keep_both') {
            targetName = nextUniqueMockName(
              dstList.map((e) => e.name),
              srcEntry.name,
              srcEntry.isDir,
              'create',
            );
          } else if (decision === 'replace') {
            replaceExisting = true;
          }
        }

        const itemBytes = srcEntry.isDir ? 4_096 : Math.max(1, srcEntry.sizeBytes);
        const steps = isSlowTransfer ? 4 : 1;
        for (let s = 1; s <= steps; s += 1) {
          await waitWhilePaused(
            () => onProgress(makeEvent('paused', srcEntry.name, null)),
            () => onProgress(makeEvent('running', srcEntry.name, null)),
          );
          if (handle.canceled) break;
          if (stepDelay > 0) {
            await waitDelay(stepDelay);
          }
          transferredBytes = Math.min(
            totalBytes,
            transferredBytes + Math.ceil(itemBytes / steps),
          );
          if (s < steps || Date.now() - startMs >= 400) {
            onProgress(makeEvent('running', srcEntry.name, null));
          }
        }
        if (handle.canceled) break;

        const targetPath = mockJoinPath(req.targetDir, targetName);
        if (replaceExisting) {
          const rIdx = dstList.findIndex(
            (e) => e.name.toLowerCase() === targetName.toLowerCase(),
          );
          if (rIdx >= 0) {
            const [old] = dstList.splice(rIdx, 1);
            if (old.isDir) mockDeleteSubtree(overlay, old.path);
          }
        }

        if (operation === 'move') {
          const freshIdx = srcList.findIndex(
            (e) => normalizeLocationKey(e.path) === normalizeLocationKey(srcPath),
          );
          if (freshIdx >= 0) {
            const [moved] = srcList.splice(freshIdx, 1);
            const fromPath = moved.path;
            moved.name = targetName;
            moved.path = targetPath;
            dstList.push(moved);
            if (moved.isDir) {
              mockRewriteSubtreePaths(overlay, fromPath, targetPath);
            }
            movedUndo.push({ fromPath, toPath: targetPath, entry: { ...moved } });
          }
        } else {
          const cloned: FileEntry = {
            ...srcEntry,
            name: targetName,
            path: targetPath,
            modifiedMs: Date.now(),
          };
          dstList.push(cloned);
          if (cloned.isDir) {
            mockCloneSubtree(overlay, srcEntry.path, targetPath);
          }
        }

        completedPaths.push(targetPath);
        completedItems += 1;
      }

      if (movedUndo.length > 0) {
        mockUndoStack.push({
          kind: 'move',
          label:
            movedUndo.length === 1
              ? `Перемещение «${movedUndo[0].entry.name}»`
              : `Перемещение (${movedUndo.length})`,
          pairs: movedUndo,
        });
      }

      onProgress(
        makeEvent(
          handle.canceled ? 'canceled' : 'completed',
          sourceEntries[sourceEntries.length - 1]?.name ?? '',
          null,
        ),
      );
    } catch (err) {
      onProgress(
        makeEvent(
          'error',
          '',
          null,
          err instanceof Error ? err.message : String(err),
        ),
      );
    } finally {
      mockActiveTransfers.delete(jobId);
    }
  })();

  return jobId;
}

const MOCK_NOTES_SPRINT_MD = [
  '# PrismBar 2.0 — QuickLook Verification',
  '',
  '> [!NOTE]',
  '> Быстрый просмотр и инспектор рендерят Markdown по умолчанию, без raw-разметки.',
  '',
  '- [x] `Space` открывает 3D-окно просмотра (`<= 60 ms`)',
  '- [x] `ArrowLeft` / `ArrowRight` листает соседние файлы без закрытия',
  '- [ ] Проверка `http://prismql.localhost/<token>` на Range `<= 2 MiB`',
  '',
  '| Модуль | Режим | Статус |',
  '| --- | --- | --- |',
  '| Explorer | Список / Сетка / Колонки | Готово |',
  '| QuickLook | Markdown / Код / Медиа | Готово |',
  '',
  '```json',
  '{ "protocol": "prismql", "maxTokens": 8, "maxRangeChunk": 2097152 }',
  '```',
].join('\n');

const MOCK_TEXT_SNIPPETS: Record<string, string> = {
  'notes-sprint.md': MOCK_NOTES_SPRINT_MD,
  'explorerview.tsx': [
    "import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';",
    "import { MillerColumnsView } from './MillerColumnsView';",
    "import { FileInspector } from './FileInspector';",
    "import { SearchFilterPopover } from './SearchFilterPopover';",
    '',
    'export const ExplorerView: React.FC = () => {',
    '  // Architectural Obsidian single-bar file workspace',
    '  const activePane = workspace.dualPane ? workspace.activePane : "left";',
    '  return <div className="exp-root" data-shell-window="explorer" />;',
    '};',
  ].join('\n'),
  'file_explorer.rs': [
    'pub struct ExplorerRuntimeServices {',
    '    sha256_cache: Mutex<Sha256LruCache>,',
    '    pub watcher: ExplorerWatcherManager,',
    '    pub search: ExplorerSearchManager,',
    '    pub folder_sizes: Arc<ExplorerFolderSizeManager>,',
    '}',
    '',
    'impl ExplorerRuntimeServices {',
    '    pub fn suspend_all(&self) {',
    '        self.watcher.clear();',
    '        self.search.cancel_all();',
    '        self.folder_sizes.cancel_all();',
    '    }',
    '}',
  ].join('\n'),
  'theme.json': JSON.stringify(
    {
      schemaVersion: 1,
      activePresetId: 'architectural-obsidian',
      palette: { basePreset: 'obsidian', surfaceContrast: 1.0 },
      glass: { depthPreset: 'matte', opacity: 1.0, backdropMode: 'none' },
      accent: { mode: 'custom', hex: '#d95826', rgb: '217, 88, 38' },
    },
    null,
    2,
  ),
  'millercolumnsview.tsx': [
    'export const MillerColumnsView: React.FC<MillerColumnsViewProps> = (props) => {',
    '  // Virtualized 248px horizontal columns + live rightmost Inspector preview',
    '  return <div className="exp-miller-wrap" />;',
    '};',
  ].join('\n'),
  'cargo.toml': [
    '[package]',
    'name = "prismbar"',
    'version = "3.3.2"',
    'edition = "2021"',
    '',
    '[dependencies]',
    'notify = "9.0.0"',
    'sha2 = "0.11"',
    'ignore = "0.4"',
  ].join('\n'),
};

const mockShaCache = new Map<string, Sha256Result>();
const mockFolderSizeCache = new Map<string, FolderSizeUpdate>();

function findMockEntryByPath(targetPath: string): FileEntry | null {
  const key = normalizeLocationKey(targetPath);
  const overlay = ensureMockOverlay();
  for (const list of overlay.values()) {
    for (const entry of list) {
      if (normalizeLocationKey(entry.path) === key) {
        return entry;
      }
    }
  }
  return null;
}

function deterministicMockHex64(seed: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  const parts: string[] = [];
  for (let round = 0; round < 8; round += 1) {
    for (let i = 0; i < seed.length; i += 1) {
      const code = seed.charCodeAt(i) ^ (round * 31 + i);
      h1 = Math.imul(h1 ^ code, 0x01000193) >>> 0;
      h2 = Math.imul(h2 ^ ((code << 5) | (code >>> 3)), 0x85ebca6b) >>> 0;
    }
    parts.push(((h1 ^ h2) >>> 0).toString(16).padStart(8, '0'));
  }
  return parts.join('');
}

export function computeMockSha256(path: string): Sha256Result {
  const entry = findMockEntryByPath(path);
  if (!entry) {
    throw new Error(`Файл не найден: ${path}`);
  }
  if (entry.isDir) {
    throw new Error('SHA-256 вычисляется только для файлов, не для папок');
  }
  const cacheKey = `${normalizeLocationKey(entry.path)}|${entry.sizeBytes}|${entry.modifiedMs}`;
  const existing = mockShaCache.get(cacheKey);
  if (existing) {
    return { ...existing, cached: true };
  }
  const result: Sha256Result = {
    path: entry.path,
    hash: deterministicMockHex64(cacheKey),
    sizeBytes: entry.sizeBytes,
    modifiedMs: entry.modifiedMs,
    cached: false,
  };
  mockShaCache.set(cacheKey, result);
  return result;
}

export function computeMockFolderSize(path: string, requestId = 'mock'): FolderSizeUpdate {
  const key = normalizeLocationKey(path);
  const cached = mockFolderSizeCache.get(key);
  if (cached) {
    return { ...cached, requestId, cached: true };
  }
  let sizeBytes = 0;
  let itemCount = 0;
  const overlay = ensureMockOverlay();
  const stack = [key];
  const visited = new Set<string>();
  while (stack.length > 0) {
    const cur = stack.pop()!;
    if (visited.has(cur)) continue;
    visited.add(cur);
    const entries =
      cur === normalizeLocationKey(MOCK_STRESS_10K_PATH)
        ? getMockStress10kEntries()
        : (overlay.get(cur) ?? []);
    for (const entry of entries) {
      itemCount += 1;
      if (entry.isDir) {
        stack.push(normalizeLocationKey(entry.path));
      } else {
        sizeBytes += entry.sizeBytes;
      }
    }
  }
  const res: FolderSizeUpdate = {
    requestId,
    path,
    sizeBytes,
    itemCount,
    truncated: false,
    cached: false,
    done: true,
    error: null,
  };
  mockFolderSizeCache.set(key, res);
  return res;
}

export function getMockItemInspectorDetails(path: string): ItemInspectorDetails {
  const entry = findMockEntryByPath(path);
  const key = normalizeLocationKey(path);
  const crumbs = buildMockBreadcrumbs(path);
  const parentPath = crumbs.length > 1 ? crumbs[crumbs.length - 2].path : null;

  const overlay = ensureMockOverlay();
  if (!entry) {
    const children = overlay.get(key);
    if (children) {
      return {
        name: deriveTabLabel(path),
        path,
        parentPath,
        isDir: true,
        isHidden: false,
        isReadonly: mockReadonlySet.has(key),
        sizeBytes: 0,
        createdMs: MOCK_NOW_MS - 86_400_000 * 14,
        modifiedMs: MOCK_NOW_MS - 120_000,
        extension: '',
        category: 'folder',
        hasPreview: false,
        directChildCount: children.length,
        textPreview: null,
        textTruncated: false,
        isBinary: false,
        cachedSha256: null,
        cachedFolderSize: mockFolderSizeCache.get(key) ?? null,
      };
    }
    throw new Error(`Элемент не найден: ${path}`);
  }

  if (entry.isDir) {
    const childList =
      key === normalizeLocationKey(MOCK_STRESS_10K_PATH)
        ? getMockStress10kEntries()
        : (overlay.get(key) ?? []);
    return {
      name: entry.name,
      path: entry.path,
      parentPath,
      isDir: true,
      isHidden: entry.isHidden,
      isReadonly: mockReadonlySet.has(key),
      sizeBytes: 0,
      createdMs: entry.modifiedMs - 86_400_000 * 7,
      modifiedMs: entry.modifiedMs,
      extension: '',
      category: 'folder',
      hasPreview: false,
      directChildCount: childList.length,
      textPreview: null,
      textTruncated: false,
      isBinary: false,
      cachedSha256: null,
      cachedFolderSize: mockFolderSizeCache.get(key) ?? null,
    };
  }

  const shaKey = `${key}|${entry.sizeBytes}|${entry.modifiedMs}`;
  const cachedSha = mockShaCache.get(shaKey) ?? null;
  const snippet =
    MOCK_TEXT_SNIPPETS[entry.name.toLowerCase()] ??
    (entry.extension === 'md' || entry.extension === 'markdown'
      ? `# ${entry.name.replace(/\.(md|markdown)$/i, '')}\n\n- **Статус:** готово к проверке\n- Быстрый просмотр и инспектор рендерят \`Markdown\` в читаемом виде\n`
      : entry.category === 'code' || entry.extension === 'txt'
        ? `// ${entry.name}\n// Architectural Obsidian preview snippet\nexport const modulePath = "${entry.path.replace(/\\/g, '\\\\')}";\n`
        : null);
  const isBinary = snippet === null;

  return {
    name: entry.name,
    path: entry.path,
    parentPath,
    isDir: false,
    isHidden: entry.isHidden,
    isReadonly: mockReadonlySet.has(key),
    sizeBytes: entry.sizeBytes,
    createdMs: entry.modifiedMs - 86_400_000 * 3,
    modifiedMs: entry.modifiedMs,
    extension: entry.extension,
    category: entry.category,
    hasPreview: entry.hasPreview,
    directChildCount: null,
    textPreview: snippet,
    textTruncated: snippet !== null && entry.sizeBytes > 4096,
    isBinary,
    cachedSha256: cachedSha ? { ...cachedSha, cached: true } : null,
    cachedFolderSize: null,
  };
}

export function searchMockSubfolders(
  rootPath: string,
  filter: ExplorerSearchFilter,
  nowMs: number = MOCK_NOW_MS,
): ExplorerSearchMatch[] {
  const rootKey = normalizeLocationKey(rootPath);
  const terms = filter.query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .map((low) => {
      const sw = swapLayout(low);
      return { low, sw: sw !== low ? sw : null };
    });
  const cat = filter.category && filter.category !== 'all' ? filter.category : null;
  const size = filter.sizePreset && filter.sizePreset !== 'any' ? filter.sizePreset : null;
  const date = filter.datePreset && filter.datePreset !== 'any' ? filter.datePreset : null;
  const minMod =
    date === 'today'
      ? nowMs - 86_400_000
      : date === 'week'
        ? nowMs - 7 * 86_400_000
        : date === 'month'
          ? nowMs - 30 * 86_400_000
          : date === 'year'
            ? nowMs - 365 * 86_400_000
            : 0;

  const overlay = ensureMockOverlay();
  const out: ExplorerSearchMatch[] = [];
  const stack: Array<{ dirKey: string; relDir: string }> = [{ dirKey: rootKey, relDir: '' }];
  const visited = new Set<string>();

  while (stack.length > 0 && out.length < 5_000) {
    const { dirKey, relDir } = stack.pop()!;
    if (visited.has(dirKey)) continue;
    visited.add(dirKey);
    const list =
      dirKey === normalizeLocationKey(MOCK_STRESS_10K_PATH)
        ? getMockStress10kEntries()
        : (overlay.get(dirKey) ?? []);

    for (const entry of list) {
      if (!filter.showHidden && entry.isHidden) continue;
      if (entry.isDir) {
        const nextRel = relDir ? `${relDir}\\${entry.name}` : entry.name;
        stack.push({ dirKey: normalizeLocationKey(entry.path), relDir: nextRel });
      }
      if (cat) {
        if (cat === 'folder' && !entry.isDir) continue;
        if (cat !== 'folder' && (entry.isDir || entry.category !== cat)) continue;
      }
      if (size) {
        if (entry.isDir) continue;
        const sz = entry.sizeBytes;
        if (size === 'tiny' && sz >= 100 * 1024) continue;
        if (size === 'small' && (sz < 100 * 1024 || sz >= 1024 * 1024)) continue;
        if (size === 'medium' && (sz < 1024 * 1024 || sz >= 50 * 1024 * 1024)) continue;
        if (size === 'large' && sz < 50 * 1024 * 1024) continue;
      }
      if (minMod > 0 && entry.modifiedMs < minMod) continue;
      if (terms.length > 0) {
        const nameLow = entry.name.toLowerCase();
        const ok = terms.every(
          (t) =>
            nameLow.includes(t.low) ||
            entry.extension.includes(t.low) ||
            (t.sw !== null && (nameLow.includes(t.sw) || entry.extension.includes(t.sw))),
        );
        if (!ok) continue;
      }
      out.push({ entry, relativeDir: relDir });
    }
  }
  return out;
}

// ======================= STORY 2.4: MOCK ZIP & CONTEXT MENU EXTRAS =======================

export function mockCompressToZip(
  req: ZipCompressRequest,
  onProgress: (ev: TransferProgressEvent) => void,
): string {
  if (!req.sources || req.sources.length === 0) {
    throw new Error('Не выбраны объекты для сжатия в ZIP');
  }
  for (const s of req.sources) {
    if (isVirtualLocation(s)) {
      throw new Error('Сжатие в ZIP недоступно для виртуальных разделов');
    }
    if (/^[a-zA-Z]:\\?$/.test(s.trim())) {
      throw new Error('Нельзя сжать корневой диск целиком');
    }
  }

  const overlay = ensureMockOverlay();
  const firstParent = req.targetDir?.trim() || mockParentOf(req.sources[0]);
  if (!firstParent || isVirtualLocation(firstParent)) {
    throw new Error('Не удалось определить папку назначения для ZIP-архива');
  }
  const targetKey = normalizeLocationKey(firstParent);
  const dstList = overlay.get(targetKey);
  if (!dstList) {
    throw new Error(`Папка назначения не найдена: ${firstParent}`);
  }

  const resolvedSources = req.sources
    .map((p) => findMockEntryByPath(p))
    .filter((e): e is FileEntry => e !== null);
  if (resolvedSources.length === 0) {
    throw new Error('Исходные объекты не найдены');
  }

  const requestedBase = req.archiveName?.trim();
  let baseName: string;
  if (requestedBase) {
    baseName = requestedBase.toLowerCase().endsWith('.zip') ? requestedBase : `${requestedBase}.zip`;
  } else if (resolvedSources.length === 1) {
    const only = resolvedSources[0];
    const dot = !only.isDir ? only.name.lastIndexOf('.') : -1;
    const stem = dot > 0 ? only.name.slice(0, dot) : only.name;
    baseName = `${stem}.zip`;
  } else {
    const parentLabel = deriveTabLabel(firstParent).replace(/[\\/:*?"<>|]/g, '_') || 'archive';
    baseName = `${parentLabel}.zip`;
  }

  const finalName = dstList.some((e) => e.name.toLowerCase() === baseName.toLowerCase())
    ? nextUniqueMockName(
        dstList.map((e) => e.name),
        baseName,
        false,
        'create',
      )
    : baseName;
  const finalPath = mockJoinPath(firstParent, finalName);
  const totalBytes = Math.max(
    1024,
    resolvedSources.reduce((acc, e) => acc + (e.isDir ? 32_768 : Math.max(512, e.sizeBytes)), 0),
  );

  mockTransferSeq += 1;
  const jobId = `mock-zip-${mockTransferSeq}`;

  void (async () => {
    await Promise.resolve();
    const archiveEntry: FileEntry = {
      name: finalName,
      path: finalPath,
      isDir: false,
      isHidden: false,
      sizeBytes: Math.max(1024, Math.round(totalBytes * 0.62)),
      modifiedMs: Date.now(),
      extension: 'zip',
      category: 'archive',
      hasPreview: false,
    };
    dstList.push(archiveEntry);
    onProgress({
      jobId,
      operation: 'zip',
      status: 'completed',
      visible: false,
      currentItem: finalName,
      sourceDir: firstParent,
      targetDir: firstParent,
      totalItems: resolvedSources.length,
      completedItems: resolvedSources.length,
      totalBytes,
      transferredBytes: totalBytes,
      speedBytesPerSec: totalBytes,
      etaSeconds: 0,
      conflict: null,
      completedPaths: [finalPath],
      affectedDirs: [firstParent],
      error: null,
    });
  })();

  return jobId;
}

function extractMockArchiveStem(fileName: string): string {
  const trimmed = fileName.trim();
  const low = trimmed.toLowerCase();
  const compound = ['.tar.gz', '.tar.bz2', '.tar.xz', '.tar.zst', '.tar.lz', '.tar.lzma', '.tar.br'];
  for (const suffix of compound) {
    if (low.endsWith(suffix)) {
      return trimmed.slice(0, trimmed.length - suffix.length).trim().replace(/[. ]+$/, '') || 'Архив';
    }
  }
  const single = ['.zip', '.7z', '.rar', '.tar', '.tgz', '.tbz', '.tbz2', '.txz', '.tzst', '.cbz', '.jar', '.whl'];
  for (const suffix of single) {
    if (low.endsWith(suffix)) {
      return trimmed.slice(0, trimmed.length - suffix.length).trim().replace(/[. ]+$/, '') || 'Архив';
    }
  }
  return trimmed || 'Архив';
}

function isMockExtractableArchiveName(fileName: string): boolean {
  const low = fileName.trim().toLowerCase();
  return [
    '.tar.gz',
    '.tar.bz2',
    '.tar.xz',
    '.tar.zst',
    '.tar.lz',
    '.tar.lzma',
    '.tar.br',
    '.zip',
    '.7z',
    '.rar',
    '.tar',
    '.tgz',
    '.tbz',
    '.tbz2',
    '.txz',
    '.tzst',
    '.cbz',
    '.jar',
    '.whl',
  ].some((suffix) => low.endsWith(suffix));
}

export function mockExtractZip(
  req: ZipExtractRequest,
  onProgress: (ev: TransferProgressEvent) => void,
): string {
  if (!req.archivePath || isVirtualLocation(req.archivePath)) {
    throw new Error('Распаковка недоступна для виртуального раздела');
  }
  const archiveEntry = findMockEntryByPath(req.archivePath);
  if (!archiveEntry || archiveEntry.isDir || !isMockExtractableArchiveName(archiveEntry.name)) {
    throw new Error('Выбранный файл не является поддерживаемым архивом');
  }

  const overlay = ensureMockOverlay();
  const targetDir = req.targetDir?.trim() || mockParentOf(req.archivePath);
  if (!targetDir || isVirtualLocation(targetDir)) {
    throw new Error('Не удалось определить папку распаковки');
  }
  const targetKey = normalizeLocationKey(targetDir);
  const dstList = overlay.get(targetKey);
  if (!dstList) {
    throw new Error(`Папка назначения не найдена: ${targetDir}`);
  }

  const stem = extractMockArchiveStem(archiveEntry.name);
  mockTransferSeq += 1;
  const jobId = `mock-unzip-${mockTransferSeq}`;
  const handle: MockTransferHandle = {
    jobId,
    paused: false,
    canceled: false,
    applyAll: null,
    pendingConflictResolve: null,
    resumeWaiters: [],
  };
  mockActiveTransfers.set(jobId, handle);

  void (async () => {
    await Promise.resolve();
    try {
      let folderName = stem;
      const existingIdx = dstList.findIndex(
        (e) => e.name.toLowerCase() === folderName.toLowerCase(),
      );
      if (existingIdx >= 0) {
        const existing = dstList[existingIdx];
        const resolvedDecision = await new Promise<{
          action: TransferConflictAction;
          applyToAll: boolean;
        }>((res) => {
          handle.pendingConflictResolve = res;
          onProgress({
            jobId,
            operation: 'unzip',
            status: 'conflict',
            visible: true,
            currentItem: folderName,
            sourceDir: targetDir,
            targetDir,
            totalItems: 3,
            completedItems: 0,
            totalBytes: archiveEntry.sizeBytes,
            transferredBytes: 0,
            speedBytesPerSec: 0,
            etaSeconds: null,
            conflict: {
              sourcePath: `${archiveEntry.path}\\${folderName}`,
              targetPath: existing.path,
              itemName: folderName,
              isDir: existing.isDir,
              sourceSize: archiveEntry.sizeBytes,
              targetSize: existing.sizeBytes,
              sourceModifiedMs: archiveEntry.modifiedMs,
              targetModifiedMs: existing.modifiedMs,
              remainingItems: 1,
            },
            completedPaths: [],
            affectedDirs: [targetDir],
            error: null,
          });
        });
        const decision = resolvedDecision.action;

        if (handle.canceled || decision === 'cancel') {
          onProgress({
            jobId,
            operation: 'unzip',
            status: 'canceled',
            visible: true,
            currentItem: folderName,
            sourceDir: targetDir,
            targetDir,
            totalItems: 3,
            completedItems: 0,
            totalBytes: archiveEntry.sizeBytes,
            transferredBytes: 0,
            speedBytesPerSec: 0,
            etaSeconds: null,
            conflict: null,
            completedPaths: [],
            affectedDirs: [targetDir],
            error: null,
          });
          return;
        }
        if (decision === 'skip') {
          onProgress({
            jobId,
            operation: 'unzip',
            status: 'completed',
            visible: false,
            currentItem: folderName,
            sourceDir: targetDir,
            targetDir,
            totalItems: 3,
            completedItems: 3,
            totalBytes: archiveEntry.sizeBytes,
            transferredBytes: archiveEntry.sizeBytes,
            speedBytesPerSec: archiveEntry.sizeBytes,
            etaSeconds: 0,
            conflict: null,
            completedPaths: [],
            affectedDirs: [targetDir],
            error: null,
          });
          return;
        }
        if (decision === 'keep_both') {
          folderName = nextUniqueMockName(
            dstList.map((e) => e.name),
            stem,
            true,
            'create',
          );
        } else if (decision === 'replace') {
          const [old] = dstList.splice(existingIdx, 1);
          if (old.isDir) mockDeleteSubtree(overlay, old.path);
        }
      }

      const folderPath = mockJoinPath(targetDir, folderName);
      const now = Date.now();
      dstList.push({
        name: folderName,
        path: folderPath,
        isDir: true,
        isHidden: false,
        sizeBytes: 0,
        modifiedMs: now,
        extension: '',
        category: 'folder',
        hasPreview: false,
      });
      overlay.set(normalizeLocationKey(folderPath), [
        mkMockEntry(folderPath, 'README.md', {
          category: 'document',
          extension: 'md',
          sizeBytes: 2_480,
          modifiedMs: now,
        }),
        mkMockEntry(folderPath, 'manifest.json', {
          category: 'code',
          extension: 'json',
          sizeBytes: 1_120,
          modifiedMs: now,
        }),
        mkMockEntry(folderPath, 'payload.bin', {
          category: 'file',
          extension: 'bin',
          sizeBytes: Math.max(4_096, Math.round(archiveEntry.sizeBytes * 0.7)),
          modifiedMs: now,
        }),
      ]);

      onProgress({
        jobId,
        operation: 'unzip',
        status: 'completed',
        visible: false,
        currentItem: folderName,
        sourceDir: targetDir,
        targetDir,
        totalItems: 3,
        completedItems: 3,
        totalBytes: archiveEntry.sizeBytes,
        transferredBytes: archiveEntry.sizeBytes,
        speedBytesPerSec: archiveEntry.sizeBytes,
        etaSeconds: 0,
        conflict: null,
        completedPaths: [folderPath],
        affectedDirs: [targetDir],
        error: null,
      });
    } catch (err) {
      onProgress({
        jobId,
        operation: 'unzip',
        status: 'error',
        visible: true,
        currentItem: stem,
        sourceDir: targetDir,
        targetDir,
        totalItems: 1,
        completedItems: 0,
        totalBytes: 0,
        transferredBytes: 0,
        speedBytesPerSec: 0,
        etaSeconds: null,
        conflict: null,
        completedPaths: [],
        affectedDirs: [targetDir],
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      mockActiveTransfers.delete(jobId);
    }
  })();

  return jobId;
}

export function mockGetContextMenuExtras(
  paths: readonly string[],
  dirPath?: string | null,
): ContextMenuExtras {
  const defaultEditors: ContextShellVerb[] = [
    {
      id: 'editor:vscode',
      label: 'Открыть в VS Code',
      verb: 'vscode',
      command: 'C:\\Users\\Artyom\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
      source: 'editor',
      iconData: null,
    },
    {
      id: 'editor:cursor',
      label: 'Открыть в Cursor',
      verb: 'cursor',
      command: 'C:\\Users\\Artyom\\AppData\\Local\\Programs\\cursor\\Cursor.exe',
      source: 'editor',
      iconData: null,
    },
    {
      id: 'editor:notepad',
      label: 'Открыть в Блокноте',
      verb: 'notepad',
      command: 'C:\\Windows\\System32\\notepad.exe',
      source: 'editor',
      iconData: null,
    },
  ];

  // Empty canvas (directory background)
  if (paths.length === 0) {
    if (!dirPath || isVirtualLocation(dirPath)) {
      return { openWith: [], editors: [], shellVerbs: [], fromCache: false };
    }
    return {
      openWith: [],
      editors: defaultEditors.slice(0, 2),
      shellVerbs: [
        {
          id: 'reg:git_bash',
          label: 'Git Bash Here',
          verb: 'git_shell',
          command: 'C:\\Program Files\\Git\\git-bash.exe',
          source: 'registry',
          iconData: null,
        },
      ],
      fromCache: false,
    };
  }

  if (paths.some((p) => isVirtualLocation(p))) {
    return { openWith: [], editors: [], shellVerbs: [], fromCache: false };
  }

  if (paths.length > 1) {
    return {
      openWith: [],
      editors: [],
      shellVerbs: [
        {
          id: 'shell:7zip-add',
          label: '7-Zip — Добавить в архив…',
          verb: '7zip.add',
          command: null,
          source: 'shell',
          iconData: null,
        },
      ],
      fromCache: false,
    };
  }

  const singlePath = paths[0];
  const entry = findMockEntryByPath(singlePath);
  const isDir = entry ? entry.isDir : !singlePath.includes('.');
  if (isDir) {
    return {
      openWith: [],
      editors: defaultEditors.slice(0, 2),
      shellVerbs: [
        {
          id: 'reg:git_bash',
          label: 'Git Bash Here',
          verb: 'git_shell',
          command: 'C:\\Program Files\\Git\\git-bash.exe',
          source: 'registry',
          iconData: null,
        },
      ],
      fromCache: false,
    };
  }

  const dot = singlePath.lastIndexOf('.');
  const ext = dot > 0 ? singlePath.slice(dot + 1).toLowerCase() : '';

  const openWithByExt: Record<string, OpenWithApp[]> = {
    pdf: [
      {
        id: 'app:pdfelement',
        name: 'Wondershare PDFelement',
        exePath: 'C:\\Program Files\\Wondershare\\PDFelement\\PDFelement.exe',
        iconData: null,
        recommended: true,
      },
      {
        id: 'app:edge',
        name: 'Microsoft Edge',
        exePath: 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
        iconData: null,
        recommended: true,
      },
      {
        id: 'app:acrobat',
        name: 'Adobe Acrobat Reader',
        exePath: 'C:\\Program Files\\Adobe\\Acrobat\\Acrobat.exe',
        iconData: null,
        recommended: false,
      },
    ],
    zip: [
      {
        id: 'app:7zip',
        name: '7-Zip File Manager',
        exePath: 'C:\\Program Files\\7-Zip\\7zFM.exe',
        iconData: null,
        recommended: true,
      },
      {
        id: 'app:explorer',
        name: 'Проводник Windows',
        exePath: 'C:\\Windows\\explorer.exe',
        iconData: null,
        recommended: false,
      },
    ],
    png: [
      {
        id: 'app:photos',
        name: 'Фотографии Windows',
        exePath: null,
        iconData: null,
        recommended: true,
      },
      {
        id: 'app:paint',
        name: 'Paint',
        exePath: 'C:\\Windows\\System32\\mspaint.exe',
        iconData: null,
        recommended: false,
      },
    ],
    mp4: [
      {
        id: 'app:vlc',
        name: 'VLC media player',
        exePath: 'C:\\Program Files\\VideoLAN\\VLC\\vlc.exe',
        iconData: null,
        recommended: true,
      },
      {
        id: 'app:media',
        name: 'Медиаплеер Windows',
        exePath: null,
        iconData: null,
        recommended: false,
      },
    ],
  };

  const defaultOpenWith: OpenWithApp[] = [
    {
      id: 'app:vscode',
      name: 'Visual Studio Code',
      exePath: 'C:\\Users\\Artyom\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
      iconData: null,
      recommended: true,
    },
    {
      id: 'app:cursor',
      name: 'Cursor',
      exePath: 'C:\\Users\\Artyom\\AppData\\Local\\Programs\\cursor\\Cursor.exe',
      iconData: null,
      recommended: true,
    },
    {
      id: 'app:notepadpp',
      name: 'Notepad++',
      exePath: 'C:\\Program Files\\Notepad++\\notepad++.exe',
      iconData: null,
      recommended: false,
    },
    {
      id: 'app:notepad',
      name: 'Блокнот',
      exePath: 'C:\\Windows\\System32\\notepad.exe',
      iconData: null,
      recommended: false,
    },
  ];

  const shellVerbs: ContextShellVerb[] = [];
  if (ext === 'pdf') {
    shellVerbs.push(
      {
        id: 'shell:pdfelement-edit',
        label: 'Редактировать в Wondershare PDFelement',
        verb: 'pdfelement.edit',
        command: null,
        source: 'shell',
        iconData: null,
      },
      {
        id: 'shell:pdfelement-convert',
        label: 'Конвертировать PDF в Word',
        verb: 'pdfelement.convert',
        command: null,
        source: 'shell',
        iconData: null,
      },
    );
  } else if (ext === 'zip') {
    shellVerbs.push({
      id: 'shell:7zip-test',
      label: '7-Zip — Проверить архив',
      verb: '7zip.test',
      command: null,
      source: 'shell',
      iconData: null,
    });
  } else if (ext === 'png' || ext === 'webp' || ext === 'jpg') {
    shellVerbs.push({
      id: 'shell:set-wallpaper',
      label: 'Сделать фоновым изображением рабочего стола',
      verb: 'setdesktopwallpaper',
      command: null,
      source: 'shell',
      iconData: null,
    });
  }

  return {
    openWith: openWithByExt[ext] ?? defaultOpenWith,
    editors: defaultEditors,
    shellVerbs,
    fromCache: false,
  };
}

// ======================= STORY 2.5: MOCK QUICKLOOK SESSIONS (5 CATEGORIES) =======================

const MOCK_QUICKLOOK_MAX_TOKENS = 8;
const MOCK_QUICKLOOK_TEXT_CAP_BYTES = 2 * 1024 * 1024;
const mockQuickLookTokens = new Set<string>();
let mockQuickLookSeq = 0;

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  if (typeof btoa === 'function') {
    return btoa(binary);
  }
  // Node / Vitest fallback
  const g = globalThis as unknown as {
    Buffer?: { from(input: Uint8Array): { toString(enc: string): string } };
  };
  return g.Buffer ? g.Buffer.from(bytes).toString('base64') : '';
}

function utf8ToBase64(text: string): string {
  return bytesToBase64(new TextEncoder().encode(text));
}

function mintMockQuickLookToken(): string {
  mockQuickLookSeq += 1;
  while (mockQuickLookTokens.size >= MOCK_QUICKLOOK_MAX_TOKENS) {
    const oldest = mockQuickLookTokens.values().next().value;
    if (oldest) mockQuickLookTokens.delete(oldest);
    else break;
  }
  const token = `mockql_${mockQuickLookSeq.toString(36).padStart(6, '0')}_obsidian01`;
  mockQuickLookTokens.add(token);
  return token;
}

export function getMockQuickLookActiveTokenCount(): number {
  return mockQuickLookTokens.size;
}

export function mockQuickLookClose(token?: string | null): void {
  const trimmed = token?.trim();
  if (trimmed) {
    mockQuickLookTokens.delete(trimmed);
  } else {
    mockQuickLookTokens.clear();
  }
}

function escapeSvgText(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function buildMockImageDataUri(name: string, ext: string): string {
  const safeName = escapeSvgText(name);
  const safeExt = escapeSvgText((ext || 'IMG').toUpperCase());
  const isSvgFile = ext === 'svg';
  const w = isSvgFile ? 800 : 960;
  const h = isSvgFile ? 520 : 600;
  const svg = isSvgFile
    ? [
        `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">`,
        `<rect width="${w}" height="${h}" fill="#0e0e11"/>`,
        `<rect x="44" y="44" width="712" height="432" rx="18" fill="#17171c" stroke="#2c2c38" stroke-width="1.5"/>`,
        `<text x="84" y="108" fill="#f4f4f6" font-family="sans-serif" font-size="22" font-weight="600">Architectural Obsidian Swatches</text>`,
        `<text x="84" y="136" fill="#9494a3" font-family="monospace" font-size="13">${safeName} · SVG Vector</text>`,
        `<rect x="84" y="176" width="144" height="196" rx="12" fill="#0e0e11" stroke="#30303d"/><text x="100" y="346" fill="#a6a6b2" font-family="monospace" font-size="12">#0E0E11</text>`,
        `<rect x="246" y="176" width="144" height="196" rx="12" fill="#17171c" stroke="#30303d"/><text x="262" y="346" fill="#a6a6b2" font-family="monospace" font-size="12">#17171C</text>`,
        `<rect x="408" y="176" width="144" height="196" rx="12" fill="#1f1f26" stroke="#30303d"/><text x="424" y="346" fill="#a6a6b2" font-family="monospace" font-size="12">#1F1F26</text>`,
        `<rect x="570" y="176" width="144" height="196" rx="12" fill="#d95826"/><text x="586" y="346" fill="#f4f4f6" font-family="monospace" font-size="12">#D95826</text>`,
        `<text x="84" y="424" fill="#9494a3" font-family="monospace" font-size="12">PrismBar 2.0 · Unified Theme Profile v1</text>`,
        `</svg>`,
      ].join('')
    : [
        `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">`,
        `<rect width="${w}" height="${h}" fill="#0e0e11"/>`,
        `<rect x="36" y="36" width="888" height="528" rx="20" fill="#121216" stroke="#2c2c38" stroke-width="1.5"/>`,
        `<rect x="36" y="36" width="208" height="528" rx="20" fill="#17171c"/>`,
        `<rect x="244" y="36" width="1" height="528" fill="#272732"/>`,
        `<rect x="64" y="76" width="148" height="14" rx="7" fill="#282831"/>`,
        `<rect x="64" y="114" width="152" height="34" rx="8" fill="#2a1914" stroke="#6c311b"/>`,
        `<rect x="64" y="124" width="4" height="14" rx="2" fill="#d95826"/>`,
        `<rect x="82" y="126" width="92" height="10" rx="5" fill="#f4f4f6" opacity="0.86"/>`,
        `<rect x="64" y="162" width="136" height="10" rx="5" fill="#3a3a47"/>`,
        `<rect x="64" y="188" width="118" height="10" rx="5" fill="#32323d"/>`,
        `<rect x="280" y="72" width="604" height="44" rx="10" fill="#17171c" stroke="#282834"/>`,
        `<rect x="298" y="88" width="160" height="12" rx="6" fill="#f4f4f6" opacity="0.82"/>`,
        `<rect x="752" y="82" width="114" height="24" rx="6" fill="#d95826"/>`,
        `<rect x="280" y="140" width="290" height="180" rx="14" fill="#17171c" stroke="#282834"/>`,
        `<polyline points="304,284 352,256 396,266 442,224 492,232 546,184" fill="none" stroke="#d95826" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>`,
        `<rect x="594" y="140" width="290" height="180" rx="14" fill="#17171c" stroke="#282834"/>`,
        `<rect x="618" y="172" width="242" height="18" rx="6" fill="#24242e"/>`,
        `<rect x="618" y="204" width="196" height="14" rx="5" fill="#1f1f26"/>`,
        `<rect x="618" y="232" width="224" height="14" rx="5" fill="#1f1f26"/>`,
        `<rect x="618" y="268" width="144" height="22" rx="6" fill="#2ea06b" opacity="0.88"/>`,
        `<rect x="280" y="344" width="604" height="184" rx="14" fill="#17171c" stroke="#282834"/>`,
        `<text x="308" y="396" fill="#f4f4f6" font-family="sans-serif" font-size="22" font-weight="600">${safeName}</text>`,
        `<text x="308" y="428" fill="#a6a6b2" font-family="monospace" font-size="14">${safeExt} · ${w} x ${h} px · Architectural Obsidian</text>`,
        `<rect x="308" y="458" width="220" height="10" rx="5" fill="#282831"/>`,
        `<rect x="308" y="458" width="154" height="10" rx="5" fill="#d95826"/>`,
        `</svg>`,
      ].join('');
  return `data:image/svg+xml;base64,${utf8ToBase64(svg)}`;
}

let cachedMockWavDataUri: string | null = null;
function getMockWavDataUri(): string {
  if (cachedMockWavDataUri) return cachedMockWavDataUri;
  const sampleRate = 8000;
  const durationSec = 2.4;
  const numSamples = Math.floor(sampleRate * durationSec);
  const dataSize = numSamples;
  const buf = new Uint8Array(44 + dataSize);
  const dv = new DataView(buf.buffer);
  const writeStr = (off: number, s: string) => {
    for (let i = 0; i < s.length; i += 1) buf[off + i] = s.charCodeAt(i);
  };
  writeStr(0, 'RIFF');
  dv.setUint32(4, 36 + dataSize, true);
  writeStr(8, 'WAVE');
  writeStr(12, 'fmt ');
  dv.setUint32(16, 16, true); // PCM chunk size
  dv.setUint16(20, 1, true); // PCM format
  dv.setUint16(22, 1, true); // mono
  dv.setUint32(24, sampleRate, true);
  dv.setUint32(28, sampleRate, true); // byte rate
  dv.setUint16(32, 1, true); // block align
  dv.setUint16(34, 8, true); // 8-bit unsigned PCM
  writeStr(36, 'data');
  dv.setUint32(40, dataSize, true);
  for (let i = 0; i < numSamples; i += 1) {
    const t = i / sampleRate;
    const env = Math.min(1, t * 5) * Math.min(1, (durationSec - t) * 4);
    const wave =
      0.5 * Math.sin(2 * Math.PI * 220 * t) +
      0.3 * Math.sin(2 * Math.PI * 330 * t) +
      0.2 * Math.sin(2 * Math.PI * 440 * t);
    buf[44 + i] = Math.max(0, Math.min(255, Math.round(128 + wave * env * 44)));
  }
  cachedMockWavDataUri = `data:audio/wav;base64,${bytesToBase64(buf)}`;
  return cachedMockWavDataUri;
}

function sanitizePdfAscii(text: string): string {
  return text
    .replace(/[^\x20-\x7e]/g, ' ')
    .replace(/\\/g, '\\\\')
    .replace(/\(/g, '\\(')
    .replace(/\)/g, '\\)');
}

/**
 * Generates a genuine, spec-compliant 2-page `%PDF-1.4` binary with exact dynamic `xref` offsets
 * and standard Type1 `/Helvetica` font so bundled `pdfjs-dist` renders real multi-page canvases
 * in browser preview and Vitest without any external network requests.
 */
export function buildMockPdfBytes(title: string, subtitle: string): Uint8Array {
  const safeTitle = sanitizePdfAscii(title).slice(0, 56);
  const safeSub = sanitizePdfAscii(subtitle).slice(0, 72);

  const page1Stream = [
    '0.075 0.075 0.094 rg 0 0 595 842 re f',
    '0.106 0.106 0.133 rg 42 42 511 758 re f',
    '0.851 0.345 0.149 rg 42 752 511 48 re f',
    '0.957 0.957 0.965 rg BT /F1 18 Tf 64 770 Td (PrismBar 2.0 - QuickLook PDF) Tj ET',
    '0.957 0.957 0.965 rg BT /F1 22 Tf 64 696 Td (' + safeTitle + ') Tj ET',
    '0.651 0.651 0.698 rg BT /F1 12 Tf 64 668 Td (' + safeSub + ') Tj ET',
    '0.145 0.145 0.180 rg 64 460 467 176 re f',
    '0.851 0.345 0.149 rg 84 584 180 10 re f',
    '0.240 0.240 0.290 rg 84 554 390 8 re f',
    '0.240 0.240 0.290 rg 84 532 340 8 re f',
    '0.180 0.627 0.420 rg 84 492 220 14 re f',
    '0.957 0.957 0.965 rg BT /F1 13 Tf 64 410 Td (Page 1 of 2 - Architectural Obsidian Range Streaming) Tj ET',
    '0.651 0.651 0.698 rg BT /F1 11 Tf 64 384 Td (Rendered locally via bundled pdfjs-dist canvas engine under AD-10 CSP.) Tj ET',
  ].join('\n');

  const page2Stream = [
    '0.075 0.075 0.094 rg 0 0 595 842 re f',
    '0.106 0.106 0.133 rg 42 42 511 758 re f',
    '0.180 0.627 0.420 rg 42 752 511 48 re f',
    '0.957 0.957 0.965 rg BT /F1 18 Tf 64 770 Td (Page 2 - Security & Range Protocol) Tj ET',
    '0.957 0.957 0.965 rg BT /F1 16 Tf 64 694 Td (AD-10 Token-Gated prismql:// Verification) Tj ET',
    '0.651 0.651 0.698 rg BT /F1 12 Tf 64 664 Td (128-bit CSPRNG tokens, max 8 active, 2 MiB hard 206 chunk cap.) Tj ET',
    '0.145 0.145 0.180 rg 64 490 467 140 re f',
    '0.851 0.345 0.149 rg 84 590 260 12 re f',
    '0.240 0.240 0.290 rg 84 558 410 8 re f',
    '0.240 0.240 0.290 rg 84 536 370 8 re f',
    '0.957 0.957 0.965 rg BT /F1 13 Tf 64 432 Td (Page 2 of 2 - Zero External Origins) Tj ET',
  ].join('\n');

  const objects: string[] = [
    '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n',
    '2 0 obj\n<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>\nendobj\n',
    '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n',
    '4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n',
    `5 0 obj\n<< /Length ${page1Stream.length} >>\nstream\n${page1Stream}\nendstream\nendobj\n`,
    '6 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 7 0 R >>\nendobj\n',
    `7 0 obj\n<< /Length ${page2Stream.length} >>\nstream\n${page2Stream}\nendstream\nendobj\n`,
  ];

  let out = '%PDF-1.4\n';
  const offsets: number[] = [0];
  for (const obj of objects) {
    offsets.push(out.length);
    out += obj;
  }
  const xrefOffset = out.length;
  out += `xref\n0 ${objects.length + 1}\n`;
  out += '0000000000 65535 f \n';
  for (let i = 1; i <= objects.length; i += 1) {
    out += `${String(offsets[i]).padStart(10, '0')} 00000 n \n`;
  }
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`;

  const bytes = new Uint8Array(out.length);
  for (let i = 0; i < out.length; i += 1) {
    bytes[i] = out.charCodeAt(i) & 0xff;
  }
  return bytes;
}

const MOCK_QUICKLOOK_CODE_SAMPLES: Record<string, string> = {
  'explorerview.tsx': [
    "import React, { useCallback, useEffect, useMemo, useState } from 'react';",
    "import { quicklookOpen, quicklookClose, type QuickLookSession } from '../../lib/ipc';",
    "import { QuickLookModal } from './QuickLookModal';",
    '',
    '/** Architectural Obsidian Explorer — Instant Space QuickLook Controller */',
    'export function useQuickLookController(activeEntries: readonly FileEntry[]) {',
    '  const [activeEntry, setActiveEntry] = useState<FileEntry | null>(null);',
    '  const [session, setSession] = useState<QuickLookSession | null>(null);',
    '',
    '  const openEntry = useCallback(async (entry: FileEntry) => {',
    '    setActiveEntry(entry); // Immediate <16ms 3D spring frame mount',
    '    const next = await quicklookOpen(entry.path);',
    '    setSession(next);',
    '  }, []);',
    '',
    '  const close = useCallback(() => {',
    '    setActiveEntry(null);',
    '    setSession(null);',
    '    void quicklookClose();',
    '  }, []);',
    '',
    '  return { activeEntry, session, openEntry, close };',
    '}',
  ].join('\n'),
  'file_explorer.rs': [
    '//! Token-gated `prismql` Range streaming protocol (AD-10)',
    'pub const PRISMQL_MAX_ACTIVE_TOKENS: usize = 8;',
    'pub const PRISMQL_MAX_RANGE_CHUNK: u64 = 2 * 1024 * 1024;',
    '',
    'pub fn parse_single_http_range(',
    '    range_header: &str,',
    '    total_len: u64,',
    '    max_chunk: u64,',
    ') -> Result<(u64, u64), HttpRangeError> {',
    '    let spec = range_header.trim().strip_prefix("bytes=")',
    '        .ok_or(HttpRangeError::Malformed)?;',
    '    let (start_s, end_s) = spec.split_once(\'-\').ok_or(HttpRangeError::Malformed)?;',
    '    let start: u64 = start_s.parse().map_err(|_| HttpRangeError::Malformed)?;',
    '    if start >= total_len {',
    '        return Err(HttpRangeError::Unsatisfiable);',
    '    }',
    '    let raw_end = if end_s.is_empty() { total_len - 1 } else { end_s.parse().unwrap_or(total_len - 1) };',
    '    Ok((start, raw_end.min(start + max_chunk - 1).min(total_len - 1)))',
    '}',
  ].join('\n'),
  'notes-sprint.md': MOCK_NOTES_SPRINT_MD,
};

function classifyMockQuickLook(
  isDir: boolean,
  ext: string,
): { kind: QuickLookKind; mime: string; language: string | null } {
  if (isDir) return { kind: 'folder', mime: 'inode/directory', language: null };
  const e = ext.toLowerCase();
  if (['png', 'jpg', 'jpeg', 'webp', 'gif', 'svg', 'bmp', 'ico', 'avif'].includes(e)) {
    const mimeMap: Record<string, string> = {
      png: 'image/png',
      jpg: 'image/jpeg',
      jpeg: 'image/jpeg',
      webp: 'image/webp',
      gif: 'image/gif',
      svg: 'image/svg+xml',
      bmp: 'image/bmp',
      ico: 'image/x-icon',
      avif: 'image/avif',
    };
    return { kind: 'image', mime: mimeMap[e] ?? 'image/png', language: null };
  }
  if (['mp4', 'm4v', 'webm', 'mkv', 'mov'].includes(e)) {
    const mimeMap: Record<string, string> = {
      mp4: 'video/mp4',
      m4v: 'video/mp4',
      webm: 'video/webm',
      mkv: 'video/x-matroska',
      mov: 'video/quicktime',
    };
    return { kind: 'video', mime: mimeMap[e] ?? 'video/mp4', language: null };
  }
  if (['mp3', 'wav', 'flac', 'ogg', 'opus', 'm4a', 'aac'].includes(e)) {
    const mimeMap: Record<string, string> = {
      mp3: 'audio/mpeg',
      wav: 'audio/wav',
      flac: 'audio/flac',
      ogg: 'audio/ogg',
      opus: 'audio/ogg',
      m4a: 'audio/mp4',
      aac: 'audio/mp4',
    };
    return { kind: 'audio', mime: mimeMap[e] ?? 'audio/wav', language: null };
  }
  if (e === 'pdf') {
    return { kind: 'pdf', mime: 'application/pdf', language: null };
  }
  const langMap: Record<string, string> = {
    rs: 'rust',
    ts: 'typescript',
    tsx: 'tsx',
    js: 'javascript',
    jsx: 'jsx',
    json: 'json',
    toml: 'toml',
    yaml: 'yaml',
    yml: 'yaml',
    css: 'css',
    html: 'html',
    xml: 'html',
    md: 'markdown',
    txt: 'plaintext',
    py: 'python',
    sh: 'shell',
    ps1: 'powershell',
    ini: 'ini',
    cfg: 'ini',
    conf: 'ini',
    env: 'ini',
  };
  if (langMap[e]) {
    return { kind: 'text', mime: 'text/plain; charset=utf-8', language: langMap[e] };
  }
  return { kind: 'binary', mime: 'application/octet-stream', language: null };
}

export function mockQuickLookOpen(path: string): QuickLookSession {
  const trimmed = path.trim();
  if (isVirtualLocation(trimmed)) {
    const low = normalizeLocationKey(trimmed);
    return {
      token: null,
      url: null,
      kind: 'folder',
      mime: 'inode/directory',
      name: deriveTabLabel(trimmed),
      path: low,
      parentPath: null,
      isDir: true,
      isHidden: false,
      isReadonly: true,
      isVirtual: true,
      extension: '',
      category: 'folder',
      sizeBytes: 0,
      createdMs: 0,
      modifiedMs: 0,
      directChildCount: null,
      language: null,
      textContent: null,
      textTruncated: false,
      textBytesRead: 0,
      cachedSha256: null,
      cachedFolderSize: null,
    };
  }

  const key = normalizeLocationKey(trimmed);
  const overlay = ensureMockOverlay();
  const entry = findMockEntryByPath(trimmed);
  const crumbs = buildMockBreadcrumbs(trimmed);
  const parentPath = crumbs.length > 1 ? crumbs[crumbs.length - 2].path : null;

  if (!entry) {
    const children = overlay.get(key);
    if (children) {
      return {
        token: null,
        url: null,
        kind: 'folder',
        mime: 'inode/directory',
        name: deriveTabLabel(trimmed),
        path: trimmed,
        parentPath,
        isDir: true,
        isHidden: false,
        isReadonly: mockReadonlySet.has(key),
        isVirtual: false,
        extension: '',
        category: 'folder',
        sizeBytes: 0,
        createdMs: MOCK_NOW_MS - 86_400_000 * 14,
        modifiedMs: MOCK_NOW_MS - 120_000,
        directChildCount: children.length,
        language: null,
        textContent: null,
        textTruncated: false,
        textBytesRead: 0,
        cachedSha256: null,
        cachedFolderSize: mockFolderSizeCache.get(key) ?? null,
      };
    }
    throw new Error(`Элемент не найден: ${trimmed}`);
  }

  const { kind, mime, language } = classifyMockQuickLook(entry.isDir, entry.extension);
  const shaKey = `${key}|${entry.sizeBytes}|${entry.modifiedMs}`;
  const cachedSha = mockShaCache.get(shaKey) ?? null;

  if (kind === 'folder') {
    const childList =
      key === normalizeLocationKey(MOCK_STRESS_10K_PATH)
        ? getMockStress10kEntries()
        : (overlay.get(key) ?? []);
    return {
      token: null,
      url: null,
      kind: 'folder',
      mime,
      name: entry.name,
      path: entry.path,
      parentPath,
      isDir: true,
      isHidden: entry.isHidden,
      isReadonly: mockReadonlySet.has(key),
      isVirtual: false,
      extension: '',
      category: 'folder',
      sizeBytes: 0,
      createdMs: entry.modifiedMs - 86_400_000 * 7,
      modifiedMs: entry.modifiedMs,
      directChildCount: childList.length,
      language: null,
      textContent: null,
      textTruncated: false,
      textBytesRead: 0,
      cachedSha256: null,
      cachedFolderSize: mockFolderSizeCache.get(key) ?? null,
    };
  }

  if (kind === 'text') {
    const baseText =
      MOCK_QUICKLOOK_CODE_SAMPLES[entry.name.toLowerCase()] ??
      MOCK_TEXT_SNIPPETS[entry.name.toLowerCase()] ??
      `// ${entry.name}\n// Architectural Obsidian QuickLook preview\nexport const filePath = "${entry.path.replace(/\\/g, '\\\\')}";\n`;
    const truncated = entry.sizeBytes > MOCK_QUICKLOOK_TEXT_CAP_BYTES;
    const bytesRead = truncated
      ? MOCK_QUICKLOOK_TEXT_CAP_BYTES
      : Math.min(entry.sizeBytes || baseText.length, new TextEncoder().encode(baseText).length);
    return {
      token: null,
      url: null,
      kind: 'text',
      mime,
      name: entry.name,
      path: entry.path,
      parentPath,
      isDir: false,
      isHidden: entry.isHidden,
      isReadonly: mockReadonlySet.has(key),
      isVirtual: false,
      extension: entry.extension,
      category: entry.category,
      sizeBytes: entry.sizeBytes,
      createdMs: entry.modifiedMs - 86_400_000 * 3,
      modifiedMs: entry.modifiedMs,
      directChildCount: null,
      language,
      textContent: baseText,
      textTruncated: truncated,
      textBytesRead: bytesRead,
      cachedSha256: cachedSha ? { ...cachedSha, cached: true } : null,
      cachedFolderSize: null,
    };
  }

  if (kind === 'image' || kind === 'video' || kind === 'audio' || kind === 'pdf') {
    const token = mintMockQuickLookToken();
    let url: string;
    if (kind === 'image') {
      url = buildMockImageDataUri(entry.name, entry.extension);
    } else if (kind === 'pdf') {
      const pdfBytes = buildMockPdfBytes(
        entry.name,
        `${entry.path} (${Math.round(entry.sizeBytes / 1024)} KB)`,
      );
      url = `data:application/pdf;base64,${bytesToBase64(pdfBytes)}`;
    } else {
      // Synthesized valid 2.4s PCM WAV plays cleanly inside both <audio> and <video> in browser preview
      url = getMockWavDataUri();
    }
    return {
      token,
      url,
      kind,
      mime,
      name: entry.name,
      path: entry.path,
      parentPath,
      isDir: false,
      isHidden: entry.isHidden,
      isReadonly: mockReadonlySet.has(key),
      isVirtual: false,
      extension: entry.extension,
      category: entry.category,
      sizeBytes: entry.sizeBytes,
      createdMs: entry.modifiedMs - 86_400_000 * 3,
      modifiedMs: entry.modifiedMs,
      directChildCount: null,
      language: null,
      textContent: null,
      textTruncated: false,
      textBytesRead: 0,
      cachedSha256: cachedSha ? { ...cachedSha, cached: true } : null,
      cachedFolderSize: null,
    };
  }

  return {
    token: null,
    url: null,
    kind: 'binary',
    mime,
    name: entry.name,
    path: entry.path,
    parentPath,
    isDir: false,
    isHidden: entry.isHidden,
    isReadonly: mockReadonlySet.has(key),
    isVirtual: false,
    extension: entry.extension,
    category: entry.category,
    sizeBytes: entry.sizeBytes,
    createdMs: entry.modifiedMs - 86_400_000 * 3,
    modifiedMs: entry.modifiedMs,
    directChildCount: null,
    language: null,
    textContent: null,
    textTruncated: false,
    textBytesRead: 0,
    cachedSha256: cachedSha ? { ...cachedSha, cached: true } : null,
    cachedFolderSize: null,
  };
}

// ======================== EXPLORER LIST COLUMN RESIZING ========================

export type ExplorerListColumnKey = 'name' | 'date' | 'type' | 'size';
export type ExplorerListDividerKey = 'name' | 'date' | 'type';

export interface ExplorerListColumnWidths {
  /** `null` means auto-fill remaining pane width (`minmax(150px, 1fr)`). */
  name: number | null;
  date: number;
  type: number;
  size: number;
}

export interface ExplorerRenderedColumnWidths {
  name: number;
  date: number;
  type: number;
  size: number;
}

export const EXPLORER_COL_WIDTHS_STORAGE_KEY = 'prismbar:explorer:col-widths:v2';

export const DEFAULT_EXPLORER_COL_WIDTHS: ExplorerListColumnWidths = {
  name: null,
  date: 142,
  type: 124,
  size: 92,
};

export const EXPLORER_COL_BOUNDS: Record<ExplorerListColumnKey, { min: number; max: number }> = {
  name: { min: 130, max: 3200 },
  date: { min: 104, max: 260 },
  type: { min: 80, max: 280 },
  size: { min: 72, max: 180 },
};

const EXPLORER_COL_ORDER: readonly ExplorerListColumnKey[] = ['name', 'date', 'type', 'size'];

function clampColPx(val: number, col: ExplorerListColumnKey): number {
  const { min, max } = EXPLORER_COL_BOUNDS[col];
  return Math.round(Math.max(min, Math.min(max, val)));
}

export function areExplorerColWidthsEqual(
  a: ExplorerListColumnWidths,
  b: ExplorerListColumnWidths,
): boolean {
  return a.name === b.name && a.date === b.date && a.type === b.type && a.size === b.size;
}

export function normalizeExplorerColWidths(raw: unknown): ExplorerListColumnWidths {
  if (!raw || typeof raw !== 'object') {
    return { ...DEFAULT_EXPLORER_COL_WIDTHS };
  }
  const obj = raw as Record<string, unknown>;
  const nameRaw = obj.name;
  const name =
    typeof nameRaw === 'number' && Number.isFinite(nameRaw)
      ? clampColPx(nameRaw, 'name')
      : null;
  const date =
    typeof obj.date === 'number' && Number.isFinite(obj.date)
      ? clampColPx(obj.date, 'date')
      : DEFAULT_EXPLORER_COL_WIDTHS.date;
  const type =
    typeof obj.type === 'number' && Number.isFinite(obj.type)
      ? clampColPx(obj.type, 'type')
      : DEFAULT_EXPLORER_COL_WIDTHS.type;
  const size =
    typeof obj.size === 'number' && Number.isFinite(obj.size)
      ? clampColPx(obj.size, 'size')
      : DEFAULT_EXPLORER_COL_WIDTHS.size;
  return { name, date, type, size };
}

export function buildExplorerListGridTemplate(widths: ExplorerListColumnWidths): string {
  const nameTrack =
    widths.name === null
      ? 'minmax(150px, 1fr)'
      : `minmax(${EXPLORER_COL_BOUNDS.name.min}px, ${clampColPx(widths.name, 'name')}px)`;
  const dateTrack = `minmax(${EXPLORER_COL_BOUNDS.date.min}px, ${clampColPx(widths.date, 'date')}px)`;
  const typeTrack = `minmax(${EXPLORER_COL_BOUNDS.type.min}px, ${clampColPx(widths.type, 'type')}px)`;
  const sizeTrack = `minmax(${EXPLORER_COL_BOUNDS.size.min}px, ${clampColPx(widths.size, 'size')}px)`;
  return `${nameTrack} ${dateTrack} ${typeTrack} ${sizeTrack}`;
}

/**
 * Unified left-to-right column resize (Windows Explorer feel + zero horizontal overflow):
 * - Every divider (`name` | `date` | `type`) controls the right edge of its left column.
 * - Dragging LEFT shrinks that column down to its min and pulls all trailing columns LEFT 1:1.
 * - Dragging RIGHT widens that column: first pushes trailing columns into available pane slack,
 *   then borrows excess width from trailing columns (nearest neighbor first, down to their mins)
 *   so widening "Имя" right into empty space inside "Изменён" is never blocked.
 * - When dragging right fills the full pane edge-to-edge, snaps `name` back to `null` (`1fr`).
 */
export function resizeExplorerColumn(
  _current: ExplorerListColumnWidths,
  divider: ExplorerListDividerKey,
  rendered: ExplorerRenderedColumnWidths,
  deltaX: number,
  paneInnerWidthPx?: number,
): ExplorerListColumnWidths {
  const d = Math.round(deltaX);
  const widths: [number, number, number, number] = [
    clampColPx(rendered.name, 'name'),
    clampColPx(rendered.date, 'date'),
    clampColPx(rendered.type, 'type'),
    clampColPx(rendered.size, 'size'),
  ];
  const idx = EXPLORER_COL_ORDER.indexOf(divider);
  if (idx < 0 || idx > 2) {
    return { name: widths[0], date: widths[1], type: widths[2], size: widths[3] };
  }

  const innerW =
    typeof paneInnerWidthPx === 'number' && Number.isFinite(paneInnerWidthPx) && paneInnerWidthPx > 0
      ? Math.floor(paneInnerWidthPx)
      : null;
  const colBounds = EXPLORER_COL_BOUNDS[EXPLORER_COL_ORDER[idx]];

  if (d < 0) {
    widths[idx] = Math.max(colBounds.min, widths[idx] + d);
    return {
      name: widths[0],
      date: widths[1],
      type: widths[2],
      size: widths[3],
    };
  }

  if (d > 0) {
    const maxOwnGrow = Math.max(0, colBounds.max - widths[idx]);
    const totalBefore = widths[0] + widths[1] + widths[2] + widths[3];
    const slack = innerW !== null ? Math.max(0, innerW - totalBefore) : Number.POSITIVE_INFINITY;
    let borrowable = 0;
    for (let j = idx + 1; j < 4; j++) {
      const b = EXPLORER_COL_BOUNDS[EXPLORER_COL_ORDER[j]];
      borrowable += Math.max(0, widths[j] - b.min);
    }
    const maxAllowedGrow = innerW !== null ? Math.min(maxOwnGrow, slack + borrowable) : maxOwnGrow;
    const grow = Math.min(d, maxAllowedGrow);
    widths[idx] += grow;

    if (innerW !== null && grow > slack) {
      let need = grow - slack;
      for (let j = idx + 1; j < 4 && need > 0; j++) {
        const b = EXPLORER_COL_BOUNDS[EXPLORER_COL_ORDER[j]];
        const canGive = Math.max(0, widths[j] - b.min);
        const take = Math.min(canGive, need);
        widths[j] -= take;
        need -= take;
      }
    }
  }

  const totalAfter = widths[0] + widths[1] + widths[2] + widths[3];
  const snapFull = innerW !== null && d >= 0 && totalAfter >= innerW - 2 && widths[0] >= 150;
  return {
    name: snapFull ? null : widths[0],
    date: widths[1],
    type: widths[2],
    size: widths[3],
  };
}

export function loadExplorerColWidths(): ExplorerListColumnWidths {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return { ...DEFAULT_EXPLORER_COL_WIDTHS };
    }
    const raw = window.localStorage.getItem(EXPLORER_COL_WIDTHS_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_EXPLORER_COL_WIDTHS };
    return normalizeExplorerColWidths(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_EXPLORER_COL_WIDTHS };
  }
}

export function saveExplorerColWidths(widths: ExplorerListColumnWidths): void {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return;
    window.localStorage.setItem(
      EXPLORER_COL_WIDTHS_STORAGE_KEY,
      JSON.stringify(normalizeExplorerColWidths(widths)),
    );
  } catch {
    // Ignore storage quota or restricted-context failures
  }
}
