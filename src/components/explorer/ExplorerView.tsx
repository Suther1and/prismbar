import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { detectPlatform } from '../../lib/platform';
import {
  canGoBack,
  canGoForward,
  computeScrollTopForGridIndex,
  computeScrollTopForListIndex,
  computeVisibleBreadcrumbStartIndex,
  computeVirtualGridRange,
  computeVirtualListRange,
  defaultSortDirForField,
  formatFileDate,
  formatFileSize,
  formatObjectCountRu,
  formatRussianCount,
  getEntryTypeLabel,
  navigateHistoryBack,
  navigateHistoryForward,
  type BreadcrumbPart,
  type DirectoryListing,
  type DriveEntry,
  type ExplorerSortBy,
  type ExplorerSortDir,
  type ExplorerStandaloneViewMode,
  type FileEntry,
  type QuickRoot,
} from '../../lib/fileExplorerLogic';
import {
  activateTab,
  activateTabByIndex,
  addTagDef,
  applyOpenLocationHandoff,
  applySelectionClick,
  areExplorerColWidthsEqual,
  buildExplorerListGridTemplate,
  buildTagCountsMap,
  closeOtherTabs,
  closeTab,
  closeTabsToLeft,
  closeTabsToRight,
  computeGridRowHeightForTileSize,
  computeMockFolderSize,
  computeMockSha256,
  cycleActiveTab,
  DEFAULT_EXPLORER_COL_WIDTHS,
  deleteTagDef,
  deriveTabLabel,
  dismissVisitedFolder,
  duplicateTab,
  evaluateExplorerHandoffTx,
  getActiveTab,
  getMockDirectoryListing,
  getMockItemInspectorDetails,
  getMockRecentFiles,
  getMockSubfolders,
  getMockTaggedDirectoryListing,
  getMockVisitedFolders,
  getPaneState,
  getTagIdFromLocation,
  getTagsForPath,
  hydrateWorkspaceFromConfig,
  isNewTabLocation,
  isTagLocation,
  isVirtualLocation,
  loadExplorerColWidths,
  loadVisitedFolders,
  makeTagLocation,
  MOCK_DEFAULT_PATH,
  mockBatchRename,
  mockCancelTransfer,
  mockClearClipboardIfCut,
  mockCompressToZip,
  mockCreateFile,
  mockCreateFolder,
  mockDeletePermanent,
  mockExtractZip,
  mockGetClipboardFiles,
  mockGetContextMenuExtras,
  mockGetProperties,
  mockGetUndoStatus,
  mockPauseTransfer,
  mockQuickLookClose,
  mockQuickLookOpen,
  mockRenameItem,
  mockResolveTransferConflict,
  mockSetAttributes,
  mockSetClipboardFiles,
  mockStartTransfer,
  mockTrashItems,
  mockUndoLast,
  navigateTabInPane,
  normalizeLocationKey,
  openNewTab,
  defaultFavoriteIconForFile,
  pinFavorite,
  pinFavoritesAt,
  recordFolderVisit,
  removeFileTagsForPaths,
  reopenLastClosedTab,
  reorderFavorites,
  reorderTabs,
  resetWorkspaceTabsOnClose,
  resolveExplorerTabDisplay,
  resolveFolderSortPref,
  resolveFolderTagColor,
  resolvePendingSelectAfterHandoff,
  resizeExplorerColumn,
  restoreDefaultFavorites,
  rewriteFileTagsForRenames,
  saveExplorerColWidths,
  saveVisitedFolders,
  searchMockSubfolders,
  seedUnifiedFavorites,
  serializeWorkspaceToPatch,
  setActivePane,
  setTabSortAndPersist,
  setTabViewMode,
  stepGridTileSize,
  stepListZoomPct,
  consumeZoomWheel,
  GRID_TILE_DEFAULT_PX,
  LIST_ZOOM_DEFAULT_PCT,
  switchActivePane,
  toggleDualPane,
  toggleTagForPaths,
  unpinFavorite,
  updateFavoriteStyle,
  updateTabInPane,
  updateTagDef,
  VIRTUAL_NEWTAB_URI,
  VIRTUAL_NETWORK_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
  type ExplorerListDividerKey,
  type ExplorerListColumnWidths,
  type ExplorerPaneId,
  type ExplorerTabDisplay,
  type ExplorerTabState,
  type ExplorerWorkspaceState,
  type PendingExplorerHandoffTx,
  type PendingTabSelection,
  type PinFavoriteItemInput,
  type VisitedFolderEntry,
} from '../../lib/explorerSessionLogic';
import {
  applyExplorerFilters,
  collectVisibleWatchedPaths,
  countActiveFilters,
  createMillerTrail,
  DEFAULT_EXPLORER_FILTER,
  doesWatcherEventAffectPath,
  findTypeAheadMatchIndex,
  getMillerDeepestDir,
  hasActiveFilters,
  isPathWithinDir,
  isSearchOrFilterActive,
  millerSelectDirectory,
  millerSelectFile,
  reconcileSelectionAfterRefresh,
  syncMillerTrailToPath,
  type ExplorerFilterState,
  type MillerTrailState,
} from '../../lib/explorerSearchLogic';
import {
  computeRenameSelectionRange,
  isSameOrDescendantPath,
  nextUniqueMockName,
  normalizeDragHitTarget,
  validateWindowsFilenameClient,
  type DragDropTargetKind,
  type DragDropTargetResolution,
} from '../../lib/explorerFileOpsLogic';
import {
  isRealFsPath,
  type ContextMenuActionItem,
  type ContextMenuTargetKind,
} from '../../lib/explorerContextMenuLogic';
import { getQuickLookPosition, stepQuickLookNeighbor } from '../../lib/quickLookLogic';
import { formatIpcError } from '../../lib/flyoutLogic';
import {
  ackExplorerHandoff,
  consumePendingHandoff,
  ejectDrive,
  emptyRecycleBin,
  explorerCancelFolderSizes,
  explorerCancelSearch,
  explorerComputeFolderSizes,
  explorerSetWatchedPaths,
  explorerStartSearch,
  fsBatchRename,
  fsCancelSha256,
  fsCancelTransfer,
  fsClearClipboardIfCut,
  fsCompressToZip,
  fsComputeSha256,
  fsCreateFile,
  fsCreateFolder,
  fsDeletePermanent,
  fsExtractZip,
  fsGetClipboardFiles,
  fsGetContextMenuExtras,
  fsGetItemInspector,
  fsGetProperties,
  fsGetUndoStatus,
  fsInvokeShellVerb,
  fsOpenInExplorer,
  fsOpenItem,
  fsOpenNativeProperties,
  fsOpenWithApp,
  fsOpenWithDialog,
  fsPauseTransfer,
  fsRenameItem,
  fsResolveTransferConflict,
  fsRunAsAdmin,
  fsSetAttributes,
  fsSetClipboardFiles,
  fsShowNativeContextMenu,
  fsStartOutboundDrag,
  fsStartTransfer,
  fsTrashItems,
  fsUndoLast,
  getFileThumbnails,
  getShellWindowState,
  hideShellWindow,
  inspectLock,
  ipc,
  isTauri,
  listDirectory,
  listSubfolders,
  listTaggedEntries,
  LruIconCache,
  minimizeShellWindow,
  mutateExplorerSharedState,
  onEvent,
  openExternalUrl,
  openNewExplorerWindow,
  openStyleStudio,
  openTerminalAt,
  quicklookClose,
  quicklookOpen,
  saveExplorerSession,
  startFramelessResize,
  toggleMaximizeShellWindow,
  type BatchRenamePair,
  type ContextMenuExtras,
  type ExplorerFavorite,
  type ExplorerFsChangedEvent,
  type ExplorerSearchBatchEvent,
  type ExplorerSearchMatch,
  type ExplorerSharedMutation,
  type ExplorerTagDef,
  type ExplorerWindowLabel,
  type FolderSizeUpdate,
  type ItemInspectorDetails,
  type ItemPropertiesDetails,
  type OpenLocationHandoff,
  type QuickLookSession,
  type ResizeEdge,
  type Sha256Result,
  type ShellWindowState,
  type TestBarConfig,
  type TransferConflictAction,
  type TransferProgressEvent,
  type TransferRequest,
  type UndoStatus,
  type WindowVisibilityEvent,
} from '../../lib/ipc';
import { RESIZE_HANDLES, shouldApplyWindowVisibility } from '../../lib/shellHostLogic';
import { useAnimatedPresence, useRetainedValue } from '../../lib/useAnimatedPresence';
import { UnifiedContextMenu, type UnifiedContextEntry } from '../UnifiedContextMenu';
import {
  ArrowUpIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  CloseWindowIcon,
  CopyIcon,
  DriveIcon,
  ExternalWindowIcon,
  EyeIcon,
  FileCodeIcon,
  FileDocIcon,
  FileSvg,
  FolderPlusIcon,
  FolderSvg,
  GlobeSvg,
  HomeIcon,
  PaletteIcon,
  PlusIcon,
  RefreshIcon,
  RenameIcon,
  RestoreWindowsIcon,
  SearchIcon,
  TrashIcon,
} from '../Icons';
import {
  defaultFavoriteIconForKind,
  FAVORITE_COLOR_SWATCHES,
  FAVORITE_ICON_OPTIONS,
  formatGridExtensionBadge,
  renderExplorerTabIcon,
  renderFavoriteIcon,
  renderFileCategoryIcon,
  resolveFileIconKind,
} from './explorerIcons';
import { BatchRenameModal } from './BatchRenameModal';
import { ExplorerContextMenu } from './ExplorerContextMenu';
import { ExplorerNewTabHub } from './ExplorerNewTabHub';
import { FileInspector } from './FileInspector';
import { MillerColumnsView, type MillerColumnRecord } from './MillerColumnsView';
import { PermanentDeleteModal } from './PermanentDeleteModal';
import { PropertiesModal } from './PropertiesModal';
import { QuickLookModal } from './QuickLookModal';
import { SearchFilterPopover } from './SearchFilterPopover';
import { TransferProgressCard } from './TransferProgressCard';

const LIST_OVERSCAN = 6;
const GRID_CELL_GAP = 10;
const GRID_OVERSCAN = 2;
const VIEWPORT_PADDING_PX = 18;
const THUMB_CACHE_MAX = 400;
const THUMB_BATCH_LIMIT = 40;
const THUMB_DEBOUNCE_MS = 16;
const FAILED_THUMB_MAX = 800;
const SESSION_SAVE_DEBOUNCE_MS = 350;
const DRAG_THRESHOLD_PX = 5;
const SUBSEARCH_DEBOUNCE_MS = 140;
const HUB_RECENT_FILES_LIMIT = 120;

const VIEW_MODE_META: Record<
  ExplorerStandaloneViewMode,
  { label: string; hint: string; title: string }
> = {
  list: { label: 'Список', hint: 'Ctrl+1', title: 'Вид: Список (Ctrl+1)' },
  grid: { label: 'Сетка', hint: 'Ctrl+2', title: 'Вид: Сетка (Ctrl+2)' },
  columns: { label: 'Колонки', hint: 'Ctrl+3', title: 'Вид: Колонки (Ctrl+3)' },
};

const ListViewGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
    <line x1="8" y1="6" x2="20" y2="6" />
    <line x1="8" y1="12" x2="20" y2="12" />
    <line x1="8" y1="18" x2="20" y2="18" />
    <circle cx="4.5" cy="6" r="1" fill="currentColor" stroke="none" />
    <circle cx="4.5" cy="12" r="1" fill="currentColor" stroke="none" />
    <circle cx="4.5" cy="18" r="1" fill="currentColor" stroke="none" />
  </svg>
);

const GridViewGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <rect x="3.5" y="3.5" width="7" height="7" rx="1.5" />
    <rect x="13.5" y="3.5" width="7" height="7" rx="1.5" />
    <rect x="3.5" y="13.5" width="7" height="7" rx="1.5" />
    <rect x="13.5" y="13.5" width="7" height="7" rx="1.5" />
  </svg>
);

const ColumnsViewGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="9" y1="4" x2="9" y2="20" />
    <line x1="15" y1="4" x2="15" y2="20" />
  </svg>
);

function renderViewModeGlyph(mode: ExplorerStandaloneViewMode): React.ReactNode {
  if (mode === 'grid') return <GridViewGlyph />;
  if (mode === 'columns') return <ColumnsViewGlyph />;
  return <ListViewGlyph />;
}

interface TabListingRecord {
  listing: DirectoryListing | null;
  loading: boolean;
  error: string | null;
  fetchSeq?: number;
}

interface CrumbDropdownState {
  kind: 'subfolders' | 'ancestors';
  segmentPath: string;
  activeChildPath?: string;
  anchorLeft: number;
  anchorTop: number;
  loading: boolean;
  items: BreadcrumbPart[];
}

interface TabDragState {
  pane: ExplorerPaneId;
  fromId: string;
  startX: number;
  startY: number;
  active: boolean;
  overId: string | null;
  position: 'before' | 'after';
}

interface FavDragState {
  fromId: string;
  startY: number;
  active: boolean;
  overId: string | null;
  position: 'before' | 'after';
}

interface InlineRenameState {
  pane: ExplorerPaneId;
  tabId: string;
  path: string;
  originalName: string;
  isDir: boolean;
  draft: string;
  error: string | null;
  selectFull: boolean;
  committing: boolean;
}

interface FilePointerDragState {
  sourcePaths: string[];
  sourceItems: PinFavoriteItemInput[];
  primaryName: string;
  startX: number;
  startY: number;
  clientX: number;
  clientY: number;
  active: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  target: DragDropTargetResolution;
  targetPane: ExplorerPaneId | null;
  outboundTriggered: boolean;
}

interface ExplorerContextMenuState {
  anchorX: number;
  anchorY: number;
  pane: ExplorerPaneId;
  tabId: string;
  targetKind: ContextMenuTargetKind;
  dirPath: string;
  entries: FileEntry[];
  hasClipboardFiles: boolean;
  extras: ContextMenuExtras | null;
  extrasLoading: boolean;
}

const EMPTY_DROP_TARGET: DragDropTargetResolution = {
  kind: 'none',
  targetPath: null,
  label: '',
  valid: false,
  action: 'none',
};

function extractParentPathLocal(rawPath: string): string | null {
  const clean = rawPath.trim().replace(/\//g, '\\').replace(/\\+$/, '');
  if (!clean || /^[a-zA-Z]:$/.test(clean) || isVirtualLocation(clean)) return null;
  const idx = clean.lastIndexOf('\\');
  if (idx < 0) return null;
  if (idx === 2 && clean[1] === ':') return `${clean.slice(0, 2)}\\`;
  return clean.slice(0, idx);
}

function transferStatusPriority(status: TransferProgressEvent['status']): number {
  switch (status) {
    case 'conflict':
      return 5;
    case 'paused':
      return 4;
    case 'running':
      return 3;
    case 'error':
      return 2;
    case 'completed':
    case 'canceled':
    default:
      return 1;
  }
}

function selectTopVisibleTransfer(
  transfers: Record<string, TransferProgressEvent>,
): TransferProgressEvent | null {
  let best: TransferProgressEvent | null = null;
  let bestScore = -1;
  for (const job of Object.values(transfers)) {
    const score = transferStatusPriority(job.status);
    if (score > bestScore) {
      best = job;
      bestScore = score;
    }
  }
  return best;
}

function rewriteRenamedPathPrefix(
  candidatePath: string,
  oldKey: string,
  renamedPath: string,
): string {
  const norm = normalizeLocationKey(candidatePath);
  if (norm === oldKey) return renamedPath;
  const prefix = `${oldKey}\\`;
  if (norm.startsWith(prefix)) {
    const cleanCand = candidatePath.trim().replace(/\//g, '\\');
    return `${renamedPath}${cleanCand.slice(oldKey.length)}`;
  }
  return candidatePath;
}

const PropertiesInfoGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <line x1="12" y1="16" x2="12" y2="12" />
    <line x1="12" y1="8" x2="12.01" y2="8" />
  </svg>
);

const PaneInlineRenameInput: React.FC<{
  entry: FileEntry;
  draft: string;
  error: string | null;
  selectFull: boolean;
  onChange: (value: string) => void;
  onCommit: (fromBlur?: boolean) => void;
  onCancel: () => void;
}> = ({ entry, draft, error, selectFull, onChange, onCommit, onCancel }) => {
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const inp = inputRef.current;
    if (!inp) return;
    inp.focus();
    if (selectFull) {
      inp.setSelectionRange(0, inp.value.length);
    } else {
      const range = computeRenameSelectionRange(entry.name, entry.isDir);
      inp.setSelectionRange(range.start, range.end);
    }
  }, [entry.path, entry.name, entry.isDir, selectFull]);

  return (
    <div
      className="exp-rename-wrap"
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
    >
      <input
        ref={inputRef}
        type="text"
        className={`exp-rename-input${error ? ' is-invalid' : ''}`}
        aria-label={`Переименовать ${entry.name}`}
        aria-invalid={Boolean(error)}
        value={draft}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            e.stopPropagation();
            onCommit(false);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            e.stopPropagation();
            onCancel();
          }
        }}
        onBlur={() => onCommit(true)}
      />
      {error && (
        <div className="exp-rename-err" role="alert">
          {error}
        </div>
      )}
    </div>
  );
};

function isEditableTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable;
}

function makeThumbKey(entry: Pick<FileEntry, 'path' | 'modifiedMs'>, size: number): string {
  return `${entry.path}|${entry.modifiedMs}|${size}`;
}

function chunkList<T>(items: readonly T[], size: number): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < items.length; i += size) {
    out.push(items.slice(i, i + size));
  }
  return out;
}

function formatGigabytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 ГБ';
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1024) {
    const tb = gb / 1024;
    return `${tb >= 10 ? Math.round(tb) : tb.toFixed(1)} ТБ`;
  }
  return `${gb >= 100 ? Math.round(gb) : gb.toFixed(1)} ГБ`;
}

function formatDriveCapCompact(usedBytes: number, totalBytes: number): string {
  const used = formatGigabytes(usedBytes);
  const total = formatGigabytes(totalBytes);
  for (const suffix of [' ГБ', ' ТБ']) {
    if (used.endsWith(suffix) && total.endsWith(suffix)) {
      return `${used.slice(0, -suffix.length)}/${total}`;
    }
  }
  return `${used}/${total}`;
}

function driveUsageStats(drive: DriveEntry): {
  ratio: number;
  usedBytes: number;
  levelClass: string;
} {
  if (drive.totalBytes <= 0) {
    return { ratio: 0, usedBytes: 0, levelClass: '' };
  }
  const usedBytes = Math.max(0, drive.totalBytes - drive.freeBytes);
  const ratio = Math.min(1, Math.max(0, usedBytes / drive.totalBytes));
  const levelClass = ratio >= 0.92 ? 'is-danger' : ratio >= 0.8 ? 'is-warn' : '';
  return { ratio, usedBytes, levelClass };
}

const SidebarToggleGlyph: React.FC = () => (
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="9" y1="4" x2="9" y2="20" />
  </svg>
);

const DualPaneGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="12" y1="4" x2="12" y2="20" />
  </svg>
);

const InspectorPanelGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="15" y1="4" x2="15" y2="20" />
  </svg>
);

const FilterFunnelGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.85" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <polygon points="3 5 21 5 14 13 14 19 10 21 10 13 3 5" />
  </svg>
);

const FolderSizeGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
    <line x1="8" y1="14" x2="16" y2="14" />
    <line x1="12" y1="11" x2="12" y2="17" />
  </svg>
);

const MoreDotsGlyph: React.FC = () => (
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
    <circle cx="5" cy="12" r="1.2" fill="currentColor" />
    <circle cx="12" cy="12" r="1.2" fill="currentColor" />
    <circle cx="19" cy="12" r="1.2" fill="currentColor" />
  </svg>
);

const EjectGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <polygon points="12 5 5 14 19 14 12 5" />
    <line x1="5" y1="19" x2="19" y2="19" />
  </svg>
);

const MinimizeGlyph: React.FC = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M2 6.5H10" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
  </svg>
);

const MaximizeGlyph: React.FC<{ maximized: boolean }> = ({ maximized }) =>
  maximized ? (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="3.8" width="6" height="6" rx="1" stroke="currentColor" strokeWidth="1.3" />
      <path
        d="M4.2 3.8V2.8C4.2 2.47 4.47 2.2 4.8 2.2H9.2C9.53 2.2 9.8 2.47 9.8 2.8V7.2C9.8 7.53 9.53 7.8 9.2 7.8H8.2"
        stroke="currentColor"
        strokeWidth="1.3"
      />
    </svg>
  ) : (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="1.2" stroke="currentColor" strokeWidth="1.3" />
    </svg>
  );

function readDocumentRowHeight(): number {
  if (typeof document === 'undefined') return 36;
  return document.documentElement.dataset.density === 'compact' ? 30 : 36;
}

interface SubfolderSearchBannerState {
  active: boolean;
  totalMatched: number;
  scannedCount: number;
  truncated: boolean;
  error: string | null;
}

interface ClosingTabGhost {
  id: string;
  pane: ExplorerPaneId;
  index: number;
  display: ExplorerTabDisplay;
}

type TabStripRenderSlot =
  | { kind: 'live'; tab: ExplorerTabState }
  | { kind: 'ghost'; ghost: ClosingTabGhost };

function interleaveTabGhosts(
  tabs: readonly ExplorerTabState[],
  ghosts: readonly ClosingTabGhost[],
): TabStripRenderSlot[] {
  if (ghosts.length === 0) {
    return tabs.map((tab) => ({ kind: 'live', tab }));
  }
  const liveIds = new Set(tabs.map((t) => t.id));
  const sortedGhosts = [...ghosts]
    .filter((g) => !liveIds.has(g.id))
    .sort((a, b) => a.index - b.index);
  if (sortedGhosts.length === 0) {
    return tabs.map((tab) => ({ kind: 'live', tab }));
  }
  const slots: TabStripRenderSlot[] = [];
  let gi = 0;
  for (let i = 0; i <= tabs.length; i += 1) {
    while (gi < sortedGhosts.length && sortedGhosts[gi].index <= i) {
      slots.push({ kind: 'ghost', ghost: sortedGhosts[gi] });
      gi += 1;
    }
    if (i < tabs.length) {
      slots.push({ kind: 'live', tab: tabs[i] });
    }
  }
  while (gi < sortedGhosts.length) {
    slots.push({ kind: 'ghost', ghost: sortedGhosts[gi] });
    gi += 1;
  }
  return slots;
}

function isExplorerMotionDisabled(): boolean {
  if (typeof document !== 'undefined' && document.documentElement.dataset.motion === 'none') {
    return true;
  }
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }
  return false;
}

interface TabStripOverflowState {
  isCompact: boolean;
  fadeLeft: boolean;
  fadeRight: boolean;
}

function useTabStripOverflow(
  listRef: React.RefObject<HTMLDivElement | null>,
  tabCount: number,
  closingGhostCount: number,
  enabled: boolean,
): TabStripOverflowState {
  const [state, setState] = useState<TabStripOverflowState>(() => ({
    isCompact: tabCount > 6,
    fadeLeft: false,
    fadeRight: false,
  }));

  useEffect(() => {
    if (!enabled) {
      setState((prev) =>
        !prev.isCompact && !prev.fadeLeft && !prev.fadeRight
          ? prev
          : { isCompact: false, fadeLeft: false, fadeRight: false },
      );
      return;
    }
    const el = listRef.current;
    if (!el) {
      const nextCompact = tabCount > 6;
      setState((prev) =>
        prev.isCompact === nextCompact && !prev.fadeLeft && !prev.fadeRight
          ? prev
          : { isCompact: nextCompact, fadeLeft: false, fadeRight: false },
      );
      return;
    }

    const recompute = () => {
      const cw = el.clientWidth;
      const sw = el.scrollWidth;
      const avgWidth = tabCount > 0 && cw > 0 ? cw / tabCount : 176;
      const isCompact = tabCount > 6 || (tabCount > 1 && avgWidth < 114);
      // Never mask a single tab or a closing ghost transient: prevents stale blurred right-edge fades
      const hasOverflow = tabCount > 1 && sw - cw > 3;
      if (!hasOverflow && el.scrollLeft !== 0) {
        el.scrollLeft = 0;
      }
      const sl = el.scrollLeft;
      const fadeLeft = hasOverflow && sl > 2;
      const fadeRight = hasOverflow && sl + cw < sw - 2;
      setState((prev) =>
        prev.isCompact === isCompact &&
        prev.fadeLeft === fadeLeft &&
        prev.fadeRight === fadeRight
          ? prev
          : { isCompact, fadeLeft, fadeRight },
      );
    };

    recompute();
    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      recompute();
      raf2 = requestAnimationFrame(recompute);
    });
    el.addEventListener('scroll', recompute, { passive: true });
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      ro = new ResizeObserver(recompute);
      ro.observe(el);
    }
    return () => {
      cancelAnimationFrame(raf1);
      if (raf2) cancelAnimationFrame(raf2);
      el.removeEventListener('scroll', recompute);
      ro?.disconnect();
    };
  }, [listRef, tabCount, closingGhostCount, enabled]);

  return state;
}

interface ExplorerPaneSurfaceProps {
  paneId: ExplorerPaneId;
  isDual: boolean;
  isActivePane: boolean;
  paneTabs: ExplorerTabState[];
  activeTab: ExplorerTabState;
  tabRecord: TabListingRecord;
  displayEntries: FileEntry[];
  relativeDirMap: Map<string, string> | null;
  searchActive: boolean;
  subSearchBanner: SubfolderSearchBannerState | null;
  rowHeight: number;
  gridTileSize: number;
  listZoomPct: number;
  thumbMap: Record<string, string>;
  failedThumbKeys: ReadonlySet<string>;
  thumbsEnabled: boolean;
  fileTags: Record<string, string[]>;
  tagDefsMap: ReadonlyMap<string, ExplorerTagDef>;
  folderSizeMap: Record<string, FolderSizeUpdate>;
  showFolderSizes: boolean;
  pendingScrollTarget: { tabId: string; path: string; seq: number } | null;
  tabDrag: TabDragState | null;
  closingTabGhosts: readonly ClosingTabGhost[];
  viewModeTransitionTick: number;
  onActivatePane: (pane: ExplorerPaneId) => void;
  onActivateTab: (pane: ExplorerPaneId, tabId: string) => void;
  onCloseTab: (pane: ExplorerPaneId, tabId: string) => void;
  onNewTab: (pane: ExplorerPaneId) => void;
  onTabPointerDown: (pane: ExplorerPaneId, tabId: string, e: React.PointerEvent<HTMLButtonElement>) => void;
  onTabContextMenu: (pane: ExplorerPaneId, tab: ExplorerTabState, e: React.MouseEvent<HTMLButtonElement>) => void;
  onSelectEntry: (pane: ExplorerPaneId, tabId: string, entry: FileEntry, e: React.MouseEvent) => void;
  onClearSelection: (pane: ExplorerPaneId, tabId: string) => void;
  onOpenEntry: (pane: ExplorerPaneId, tabId: string, entry: FileEntry) => void;
  onMiddleOpenFolder: (pane: ExplorerPaneId, entry: FileEntry) => void;
  onSortColumn: (pane: ExplorerPaneId, tabId: string, field: ExplorerSortBy) => void;
  onScrollChange: (pane: ExplorerPaneId, tabId: string, scrollTop: number) => void;
  onWheelZoom: (viewMode: 'list' | 'grid', direction: -1 | 1) => void;
  onRetryLoad: (pane: ExplorerPaneId, tabId: string) => void;
  onGoUpOrHome: (pane: ExplorerPaneId, tabId: string) => void;
  onResetSearch: () => void;
  onSearchSubfolders: () => void;
  onCancelSubSearch: () => void;
  onVisibleEntriesChange: (
    paneId: ExplorerPaneId,
    tabId: string,
    path: string,
    thumbSize: number,
    entries: FileEntry[],
  ) => void;
  onEntryHoverChange: (entry: FileEntry | null) => void;
  onConsumePendingScroll: (seq: number) => void;
  cutPathSet: ReadonlySet<string>;
  renamingPath: string | null;
  renameDraft: string;
  renameError: string | null;
  renameSelectFull: boolean;
  onRenameDraftChange: (val: string) => void;
  onCommitRename: (fromBlur?: boolean) => void;
  onCancelRename: () => void;
  dropTargetPath: string | null;
  dropTargetKind: DragDropTargetKind;
  onItemPointerDown: (
    pane: ExplorerPaneId,
    tabId: string,
    entry: FileEntry,
    e: React.PointerEvent<HTMLElement>,
  ) => void;
  onCreateFolderInEmpty: (dirPath: string) => void;
  onItemContextMenu: (
    pane: ExplorerPaneId,
    tabId: string,
    entry: FileEntry,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
  onCanvasContextMenu: (
    pane: ExplorerPaneId,
    tabId: string,
    dirPath: string,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
  listColWidths: ExplorerListColumnWidths;
  onChangeListColWidths: (next: ExplorerListColumnWidths, persist?: boolean) => void;
  onResetListColWidths: () => void;
  drives: readonly DriveEntry[];
  quickRoots: readonly QuickRoot[];
  favorites: readonly ExplorerFavorite[];
  tagDefs: readonly ExplorerTagDef[];
  tagCountsMap: Record<string, number>;
  visitedFolders: readonly VisitedFolderEntry[];
  hubRecentFiles: readonly FileEntry[];
  onHubNavigate: (pane: ExplorerPaneId, tabId: string, path: string, inNewTab?: boolean) => void;
  onHubOpenFile: (entry: FileEntry) => void;
  onHubRevealFileFolder: (
    pane: ExplorerPaneId,
    tabId: string,
    entry: FileEntry,
    inNewTab?: boolean,
  ) => void;
  onDismissVisitedFolder: (path: string) => void;
}

const ExplorerPaneSurface: React.FC<ExplorerPaneSurfaceProps> = ({
  paneId,
  isDual,
  isActivePane,
  paneTabs,
  activeTab,
  tabRecord,
  displayEntries,
  relativeDirMap,
  searchActive,
  subSearchBanner,
  rowHeight,
  gridTileSize,
  listZoomPct,
  thumbMap,
  failedThumbKeys,
  thumbsEnabled,
  fileTags,
  tagDefsMap,
  folderSizeMap,
  showFolderSizes,
  pendingScrollTarget,
  tabDrag,
  closingTabGhosts,
  viewModeTransitionTick,
  onActivatePane,
  onActivateTab,
  onCloseTab,
  onNewTab,
  onTabPointerDown,
  onTabContextMenu,
  onSelectEntry,
  onClearSelection,
  onOpenEntry,
  onMiddleOpenFolder,
  onSortColumn,
  onScrollChange,
  onWheelZoom,
  onRetryLoad,
  onGoUpOrHome,
  onResetSearch,
  onSearchSubfolders,
  onCancelSubSearch,
  onVisibleEntriesChange,
  onEntryHoverChange,
  onConsumePendingScroll,
  cutPathSet,
  renamingPath,
  renameDraft,
  renameError,
  renameSelectFull,
  onRenameDraftChange,
  onCommitRename,
  onCancelRename,
  dropTargetPath,
  dropTargetKind,
  onItemPointerDown,
  onCreateFolderInEmpty,
  onItemContextMenu,
  onCanvasContextMenu,
  listColWidths,
  onChangeListColWidths,
  onResetListColWidths,
  drives,
  quickRoots,
  favorites,
  tagDefs,
  tagCountsMap,
  visitedFolders,
  hubRecentFiles,
  onHubNavigate,
  onHubOpenFile,
  onHubRevealFileFolder,
  onDismissVisitedFolder,
}) => {
  const viewportRef = useRef<HTMLDivElement>(null);
  const headRef = useRef<HTMLDivElement>(null);
  const paneTabListRef = useRef<HTMLDivElement>(null);
  const colResizeCleanupRef = useRef<(() => void) | null>(null);
  const [resizingCol, setResizingCol] = useState<ExplorerListDividerKey | null>(null);
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number; sbWidth: number }>({
    width: 780,
    height: 520,
    sbWidth: 0,
  });
  const [localScrollTop, setLocalScrollTop] = useState(activeTab.scrollTop);

  useEffect(
    () => () => {
      colResizeCleanupRef.current?.();
      colResizeCleanupRef.current = null;
    },
    [],
  );

  const listGridTemplate = useMemo(
    () => buildExplorerListGridTemplate(listColWidths),
    [listColWidths],
  );

  const handleColResizePointerDown = useCallback(
    (divider: ExplorerListDividerKey, e: React.PointerEvent<HTMLSpanElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      e.stopPropagation();
      colResizeCleanupRef.current?.();

      const headEl = headRef.current;
      const paneInnerWidth = headEl ? Math.max(0, headEl.clientWidth - 20) : undefined;
      const cells = headEl
        ? Array.from(headEl.querySelectorAll<HTMLElement>('.exp-col-cell'))
        : [];
      const zoom = listZoomPct / 100;
      const cellWidth = (idx: number) =>
        (cells[idx]?.getBoundingClientRect().width ?? 0) / zoom;
      const rendered = {
        name: cellWidth(0) || listColWidths.name || 240,
        date: cellWidth(1) || listColWidths.date,
        type: cellWidth(2) || listColWidths.type,
        size: cellWidth(3) || listColWidths.size,
      };

      const startX = e.clientX;
      const baseWidths: ExplorerListColumnWidths = { ...listColWidths };
      let latestWidths: ExplorerListColumnWidths = baseWidths;
      const handleEl = e.currentTarget;
      const pointerId = e.pointerId;
      try {
        handleEl.setPointerCapture(pointerId);
      } catch {
        // Ignore capture failures in synthetic environments
      }
      if (typeof document !== 'undefined') {
        document.body.classList.add('exp-col-resizing');
      }
      setResizingCol(divider);

      const finish = () => {
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', finish);
        window.removeEventListener('pointercancel', finish);
        window.removeEventListener('blur', finish);
        try {
          if (handleEl.hasPointerCapture(pointerId)) {
            handleEl.releasePointerCapture(pointerId);
          }
        } catch {
          // Ignore release failures
        }
        if (typeof document !== 'undefined') {
          document.body.classList.remove('exp-col-resizing');
        }
        setResizingCol(null);
        colResizeCleanupRef.current = null;
        if (!areExplorerColWidthsEqual(latestWidths, baseWidths)) {
          onChangeListColWidths(latestWidths, true);
        }
      };

      const onMove = (ev: PointerEvent) => {
        const next = resizeExplorerColumn(
          baseWidths,
          divider,
          rendered,
          (ev.clientX - startX) / zoom,
          paneInnerWidth,
        );
        if (!areExplorerColWidthsEqual(next, latestWidths)) {
          latestWidths = next;
          onChangeListColWidths(next, false);
        }
      };

      colResizeCleanupRef.current = finish;
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', finish);
      window.addEventListener('pointercancel', finish);
      window.addEventListener('blur', finish);
    },
    [listColWidths, listZoomPct, onChangeListColWidths],
  );

  // Sync scrollTop cleanly when switching tabs
  useLayoutEffect(() => {
    const el = viewportRef.current;
    setLocalScrollTop(activeTab.scrollTop);
    if (el && Math.abs(el.scrollTop - activeTab.scrollTop) > 1) {
      el.scrollTop = activeTab.scrollTop;
    }
  }, [activeTab.id, activeTab.path]);

  // Measure viewport & live scrollbar width via ResizeObserver (keeps header aligned to 0px drift)
  useLayoutEffect(() => {
    const el = viewportRef.current;
    if (!el) return;
    const measure = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      const sbWidth = Math.max(0, el.offsetWidth - el.clientWidth);
      if (w > 0 || h > 0) {
        setViewportSize((prev) =>
          prev.width === w && prev.height === h && prev.sbWidth === sbWidth
            ? prev
            : { width: w, height: h, sbWidth },
        );
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [activeTab.viewMode, isDual, displayEntries.length, rowHeight]);

  const entries = displayEntries;
  const selectedSet = useMemo(() => new Set(activeTab.selectedPaths), [activeTab.selectedPaths]);
  const gridRowHeight = useMemo(
    () => computeGridRowHeightForTileSize(gridTileSize),
    [gridTileSize],
  );
  const effectiveRenderMode = activeTab.viewMode === 'grid' ? 'grid' : 'list';
  // CSS zoom on the scroll container keeps scrollTop / clientHeight / row heights in unzoomed
  // units, so virtualization needs no scaling; only visual-pixel pointer math divides by it.
  const listZoom = effectiveRenderMode === 'list' ? listZoomPct / 100 : 1;

  const listRange = useMemo(
    () =>
      computeVirtualListRange({
        totalCount: entries.length,
        scrollTop: localScrollTop,
        viewportHeight: Math.max(0, viewportSize.height - VIEWPORT_PADDING_PX),
        rowHeight,
        overscan: LIST_OVERSCAN,
      }),
    [entries.length, localScrollTop, viewportSize.height, rowHeight],
  );

  const gridRange = useMemo(
    () =>
      computeVirtualGridRange({
        totalCount: entries.length,
        scrollTop: localScrollTop,
        viewportHeight: Math.max(0, viewportSize.height - VIEWPORT_PADDING_PX),
        containerWidth: Math.max(gridTileSize, viewportSize.width - 24),
        cellMinWidth: gridTileSize,
        cellGap: GRID_CELL_GAP,
        rowHeight: gridRowHeight,
        overscan: GRID_OVERSCAN,
      }),
    [entries.length, localScrollTop, viewportSize.height, viewportSize.width, gridTileSize, gridRowHeight],
  );

  const activeRange = effectiveRenderMode === 'grid' ? gridRange : listRange;
  const visibleEntries = useMemo(
    () => entries.slice(activeRange.startIndex, activeRange.endIndex),
    [entries, activeRange.startIndex, activeRange.endIndex],
  );

  // Large tiles need a larger shell thumbnail or previews turn soft.
  const thumbSize = effectiveRenderMode === 'grid' ? (gridTileSize > 156 ? 256 : 96) : 32;

  useEffect(() => {
    const dirPath = tabRecord.listing?.currentPath;
    if (!dirPath || visibleEntries.length === 0) return;
    onVisibleEntriesChange(paneId, activeTab.id, dirPath, thumbSize, visibleEntries);
  }, [paneId, activeTab.id, tabRecord.listing?.currentPath, thumbSize, visibleEntries, onVisibleEntriesChange]);

  // Honor pending scroll-to-file requests (e.g. from open_location handoff or keyboard navigation).
  // Wait until viewport has non-zero layout height during hidden->visible transitions before consuming,
  // scroll cleanly into view, and focus the viewport so keyboard navigation works immediately.
  useEffect(() => {
    if (!pendingScrollTarget || pendingScrollTarget.tabId !== activeTab.id) return;
    const el = viewportRef.current;
    if (!el || entries.length === 0) return;
    const targetNorm = normalizeLocationKey(pendingScrollTarget.path);
    const idx = entries.findIndex((e) => normalizeLocationKey(e.path) === targetNorm);
    if (idx < 0) return;

    let done = false;
    let rafId: number | null = null;
    let ro: ResizeObserver | null = null;
    let attempts = 0;
    const MAX_RAF_ATTEMPTS = 36;

    const tryApplyScrollAndFocus = (): boolean => {
      if (done) return true;
      const host = viewportRef.current;
      if (!host || host.clientHeight <= 0) return false;

      const viewH = Math.max(100, host.clientHeight - VIEWPORT_PADDING_PX);
      const itemStride = effectiveRenderMode === 'grid' ? gridRowHeight : rowHeight;
      const itemRow =
        effectiveRenderMode === 'grid' ? Math.floor(idx / Math.max(1, gridRange.columns)) : idx;
      const itemTop = itemRow * itemStride;
      const itemBottom = itemTop + itemStride;
      const farOutside =
        itemTop < host.scrollTop - itemStride || itemBottom > host.scrollTop + viewH + itemStride;

      const nextTop = farOutside
        ? Math.max(0, Math.round(itemTop - Math.max(0, viewH - itemStride) / 2))
        : effectiveRenderMode === 'grid'
          ? computeScrollTopForGridIndex(idx, gridRange.columns, host.scrollTop, viewH, gridRowHeight)
          : computeScrollTopForListIndex(idx, host.scrollTop, viewH, rowHeight);

      host.scrollTop = nextTop;
      setLocalScrollTop(nextTop);
      onScrollChange(paneId, activeTab.id, nextTop);

      if (typeof document !== 'undefined') {
        const activeEl = document.activeElement as HTMLElement | null;
        const inEditable =
          activeEl &&
          (activeEl.tagName === 'INPUT' ||
            activeEl.tagName === 'TEXTAREA' ||
            activeEl.tagName === 'SELECT' ||
            activeEl.isContentEditable);
        if (!inEditable && typeof host.focus === 'function') {
          host.focus({ preventScroll: true });
        }
      }

      done = true;
      onConsumePendingScroll(pendingScrollTarget.seq);
      return true;
    };

    if (tryApplyScrollAndFocus()) return;

    const scheduleFrame = () => {
      if (done || attempts >= MAX_RAF_ATTEMPTS) return;
      attempts += 1;
      rafId = requestAnimationFrame(() => {
        rafId = null;
        if (!tryApplyScrollAndFocus()) {
          scheduleFrame();
        }
      });
    };

    if (typeof ResizeObserver !== 'undefined') {
      ro = new ResizeObserver(() => {
        if (tryApplyScrollAndFocus()) {
          ro?.disconnect();
          ro = null;
        }
      });
      ro.observe(el);
    }
    scheduleFrame();

    return () => {
      done = true;
      if (rafId !== null) cancelAnimationFrame(rafId);
      ro?.disconnect();
    };
  }, [
    pendingScrollTarget,
    activeTab.id,
    effectiveRenderMode,
    entries,
    gridRange.columns,
    gridRowHeight,
    rowHeight,
    paneId,
    onScrollChange,
    onConsumePendingScroll,
  ]);

  const paneRef = useRef<HTMLElement>(null);
  const zoomWheelAccumRef = useRef(0);
  const zoomable = !isNewTabLocation(activeTab.path);
  // Native non-passive listener: React's onWheel is passive and cannot stop the scroll.
  useEffect(() => {
    const el = paneRef.current;
    if (!el || !zoomable) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      const next = consumeZoomWheel(zoomWheelAccumRef.current, e.deltaY);
      zoomWheelAccumRef.current = next.accumulated;
      if (next.step !== 0) onWheelZoom(effectiveRenderMode, next.step);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [zoomable, effectiveRenderMode, onWheelZoom]);

  const emptyMessage = useMemo(() => {
    const key = normalizeLocationKey(activeTab.path);
    if (key === VIRTUAL_RECENT_URI) return 'Недавних файлов пока нет';
    if (key === VIRTUAL_TRASH_URI) return 'Корзина пуста';
    if (key === VIRTUAL_NETWORK_URI) return 'Сетевые диски не подключены';
    return 'Папка пуста';
  }, [activeTab.path]);

  const sortIndicator = (field: ExplorerSortBy) => {
    if (activeTab.sortBy !== field) return null;
    return activeTab.sortDir === 'asc' ? (
      <ChevronUpIcon className="ic12" />
    ) : (
      <ChevronDownIcon className="ic12" />
    );
  };

  const renderSizeText = (entry: FileEntry): string => {
    if (!entry.isDir) return formatFileSize(entry.sizeBytes, false);
    if (!showFolderSizes) return '—';
    const fsInfo = folderSizeMap[normalizeLocationKey(entry.path)];
    if (!fsInfo || fsInfo.error) return '—';
    return `${fsInfo.truncated ? '> ' : ''}${formatFileSize(fsInfo.sizeBytes, false)}`;
  };

  const isVirtualTab = isVirtualLocation(activeTab.path);
  const isNewTab = isNewTabLocation(activeTab.path);
  const renamingKey = renamingPath ? normalizeLocationKey(renamingPath) : '';
  const isPaneDropTarget =
    dropTargetKind === 'pane' &&
    Boolean(dropTargetPath) &&
    normalizeLocationKey(dropTargetPath) === normalizeLocationKey(activeTab.path);

  const showListHeader =
    !isNewTab &&
    effectiveRenderMode === 'list' &&
    !(tabRecord.error && !subSearchBanner) &&
    !(entries.length === 0 && !tabRecord.loading && !subSearchBanner?.active);

  useEffect(() => {
    if (!showListHeader && colResizeCleanupRef.current) {
      colResizeCleanupRef.current();
    }
  }, [showListHeader]);

  const paneTabOverflow = useTabStripOverflow(
    paneTabListRef,
    paneTabs.length,
    closingTabGhosts.length,
    isDual,
  );

  // Keep active tab scrolled into view in dual-pane per-pane tab strips (only when truly overflowing)
  useEffect(() => {
    if (!isDual) return;
    const listEl = paneTabListRef.current;
    if (!listEl) return;
    if (listEl.scrollWidth <= listEl.clientWidth + 2) {
      if (listEl.scrollLeft !== 0) listEl.scrollLeft = 0;
      return;
    }
    const escaped =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(activeTab.id)
        : activeTab.id.replace(/["\\]/g, '\\$&');
    const activeEl = listEl.querySelector<HTMLElement>(`[data-tab-id="${escaped}"]`);
    if (activeEl && typeof activeEl.scrollIntoView === 'function') {
      activeEl.scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'nearest' });
    }
  }, [isDual, activeTab.id, paneTabs.length]);

  return (
    <section
      ref={paneRef}
      className={`exp-pane${isActivePane ? ' is-active-pane' : ''}`}
      data-pane={paneId}
      aria-label={paneId === 'left' ? 'Левая панель проводника' : 'Правая панель проводника'}
      style={
        {
          '--exp-list-cols': listGridTemplate,
          '--exp-sb-w': `${viewportSize.sbWidth}px`,
        } as React.CSSProperties
      }
      onMouseDown={() => onActivatePane(paneId)}
    >
      <div className="exp-pane-indicator" aria-hidden="true" />

      {isDual && (
        <div className="exp-pane-tabstrip">
          <div className="exp-tab-bar-group">
            <div
              ref={paneTabListRef}
              className={`exp-tab-list${paneTabOverflow.isCompact ? ' is-compact' : ''}${paneTabOverflow.fadeLeft ? ' has-fade-left' : ''}${paneTabOverflow.fadeRight ? ' has-fade-right' : ''}`}
              role="tablist"
              data-no-drag="true"
              aria-label={`Вкладки панели (${paneId === 'left' ? 'левая' : 'правая'})`}
              onWheel={(e) => {
                if (Math.abs(e.deltaY) > Math.abs(e.deltaX) && e.currentTarget.scrollWidth > e.currentTarget.clientWidth) {
                  e.currentTarget.scrollLeft += e.deltaY;
                }
              }}
            >
              {interleaveTabGhosts(paneTabs, closingTabGhosts).map((slot) => {
                if (slot.kind === 'ghost') {
                  const { ghost } = slot;
                  return (
                    <div
                      key={ghost.id}
                      className="exp-tab-wrap is-closing"
                      aria-hidden="true"
                    >
                      <div
                        className={`exp-tab${ghost.display.tagColor ? ' has-tag-color' : ''}`}
                        style={
                          ghost.display.tagColor
                            ? ({ '--exp-tab-tag': ghost.display.tagColor } as React.CSSProperties)
                            : undefined
                        }
                      >
                        <span className="exp-tab-icon" aria-hidden="true">
                          {renderExplorerTabIcon(
                            ghost.display.iconKind,
                            'ic13',
                            ghost.display.tagColor,
                            ghost.display.customIconId,
                          )}
                        </span>
                        <span className="exp-tab-title">{ghost.display.label}</span>
                      </div>
                    </div>
                  );
                }
                const tab = slot.tab;
                const isTabActive = tab.id === activeTab.id;
                const display = resolveExplorerTabDisplay({
                  path: tab.path,
                  quickRoots,
                  drives,
                  favorites,
                  tagDefs,
                  tagDefsMap,
                  fileTags,
                });
                const isDraggingThis = tabDrag?.active && tabDrag.pane === paneId && tabDrag.fromId === tab.id;
                const isTabDropTarget =
                  dropTargetKind === 'tab' &&
                  Boolean(dropTargetPath) &&
                  normalizeLocationKey(dropTargetPath) === normalizeLocationKey(tab.path);
                const dragCls =
                  tabDrag?.active && tabDrag.pane === paneId && tabDrag.overId === tab.id && tabDrag.fromId !== tab.id
                    ? tabDrag.position === 'after'
                      ? ' is-drag-after'
                      : ' is-drag-before'
                    : '';
                return (
                  <div
                    key={tab.id}
                    className={`exp-tab-wrap${isDraggingThis ? ' is-dragging' : ''}${dragCls}${isTabDropTarget ? ' is-drop-target' : ''}`}
                    data-tab-drop-pane={paneId}
                    data-tab-drop-id={tab.id}
                    data-tab-drop-path={tab.path}
                  >
                    <button
                      type="button"
                      role="tab"
                      aria-selected={isTabActive}
                      data-tab-id={tab.id}
                      data-tab-icon={display.iconKind}
                      className={`exp-tab${isTabActive ? ' is-active' : ''}${display.tagColor ? ' has-tag-color' : ''}`}
                      style={
                        display.tagColor
                          ? ({ '--exp-tab-tag': display.tagColor } as React.CSSProperties)
                          : undefined
                      }
                      title={display.tooltip}
                      onClick={() => {
                        if (!isTabActive || !isActivePane) {
                          onActivateTab(paneId, tab.id);
                        }
                      }}
                      onMouseDown={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                        } else if (
                          e.button === 0 &&
                          !(e.target as HTMLElement | null)?.closest('.exp-tab-close')
                        ) {
                          // Prevent mouse clicks from trapping keyboard focus on the tab button
                          e.preventDefault();
                        }
                      }}
                      onAuxClick={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                          onCloseTab(paneId, tab.id);
                        }
                      }}
                      onPointerDown={(e) => onTabPointerDown(paneId, tab.id, e)}
                      onContextMenu={(e) => onTabContextMenu(paneId, tab, e)}
                    >
                      <span className="exp-tab-icon" aria-hidden="true">
                        {renderExplorerTabIcon(
                          display.iconKind,
                          'ic13',
                          display.tagColor,
                          display.customIconId,
                        )}
                      </span>
                      <span className="exp-tab-title">{display.label}</span>
                      <span
                        role="button"
                        tabIndex={-1}
                        className="exp-tab-close"
                        aria-label={`Закрыть вкладку ${display.label}`}
                        title="Закрыть вкладку (Ctrl+W)"
                        onMouseDown={(e) => {
                          e.stopPropagation();
                          e.preventDefault();
                        }}
                        onPointerDown={(e) => {
                          e.stopPropagation();
                        }}
                        onClick={(e) => {
                          e.stopPropagation();
                          onCloseTab(paneId, tab.id);
                        }}
                      >
                        <CloseWindowIcon className="ic12" />
                      </span>
                    </button>
                  </div>
                );
              })}
            </div>
            <button
              type="button"
              className="exp-icon-btn exp-tab-add-btn"
              title="Новая вкладка (Ctrl+T)"
              aria-label="Новая вкладка"
              onClick={() => onNewTab(paneId)}
            >
              <PlusIcon className="ic14" />
            </button>
          </div>
        </div>
      )}

      {subSearchBanner && (
        <div className="exp-search-stream-wrap">
          <div className="exp-search-stream-bar" role="status" aria-live="polite">
            <div className="exp-search-stream-left">
              <span
                className={`exp-search-stream-dot${subSearchBanner.active ? ' is-pulsing' : ''}`}
                aria-hidden="true"
              />
              <span className="exp-search-stream-text">
                {subSearchBanner.error
                  ? subSearchBanner.error
                  : subSearchBanner.active
                    ? `Поиск в подпапках… Найдено: ${subSearchBanner.totalMatched}`
                    : `В подпапках найдено: ${subSearchBanner.totalMatched}${subSearchBanner.truncated ? ' (лимит 5 000)' : ''}`}
              </span>
            </div>
            <div className="exp-search-stream-actions">
              {subSearchBanner.active ? (
                <button
                  type="button"
                  className="exp-inline-link"
                  onClick={onCancelSubSearch}
                >
                  Отмена
                </button>
              ) : (
                <button
                  type="button"
                  className="exp-inline-link"
                  onClick={onResetSearch}
                >
                  Сбросить
                </button>
              )}
            </div>
          </div>
        </div>
      )}

      {showListHeader && (
        <div className="exp-tbl-head-wrap" style={{ zoom: listZoom }}>
          <div ref={headRef} className="exp-tbl-head" role="row">
            <div className="exp-col-cell" role="columnheader">
              <button
                type="button"
                className={`exp-col-btn${activeTab.sortBy === 'name' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'name')}
              >
                <span>Имя</span>
                {sortIndicator('name')}
              </button>
              <span
                role="separator"
                aria-orientation="vertical"
                aria-label="Изменить ширину колонки «Имя»"
                title="Потяните, чтобы изменить ширину (двойной клик — сбросить)"
                className={`exp-col-resizer${resizingCol === 'name' ? ' is-resizing' : ''}`}
                onPointerDown={(e) => handleColResizePointerDown('name', e)}
                onDoubleClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  onResetListColWidths();
                }}
              />
            </div>
            <div className="exp-col-cell exp-col-date" role="columnheader">
              <button
                type="button"
                className={`exp-col-btn${activeTab.sortBy === 'date' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'date')}
              >
                <span>Изменён</span>
                {sortIndicator('date')}
              </button>
              <span
                role="separator"
                aria-orientation="vertical"
                aria-label="Изменить ширину колонки «Изменён»"
                title="Потяните, чтобы изменить ширину (двойной клик — сбросить)"
                className={`exp-col-resizer${resizingCol === 'date' ? ' is-resizing' : ''}`}
                onPointerDown={(e) => handleColResizePointerDown('date', e)}
                onDoubleClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  onResetListColWidths();
                }}
              />
            </div>
            <div className="exp-col-cell exp-col-type" role="columnheader">
              <button
                type="button"
                className={`exp-col-btn${activeTab.sortBy === 'type' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'type')}
              >
                <span>Тип</span>
                {sortIndicator('type')}
              </button>
              <span
                role="separator"
                aria-orientation="vertical"
                aria-label="Изменить ширину между «Тип» и «Размер»"
                title="Потяните, чтобы изменить ширину (двойной клик — сбросить)"
                className={`exp-col-resizer${resizingCol === 'type' ? ' is-resizing' : ''}`}
                onPointerDown={(e) => handleColResizePointerDown('type', e)}
                onDoubleClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  onResetListColWidths();
                }}
              />
            </div>
            <div className="exp-col-cell is-right" role="columnheader">
              <button
                type="button"
                className={`exp-col-btn is-right${activeTab.sortBy === 'size' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'size')}
              >
                <span>Размер</span>
                {sortIndicator('size')}
              </button>
            </div>
          </div>
        </div>
      )}

      {isNewTab ? (
        <div className="exp-pane-hub-wrap">
          <ExplorerNewTabHub
            key={activeTab.id}
            paneId={paneId}
            activeTabId={activeTab.id}
            isActivePane={isActivePane}
            visitedFolders={visitedFolders}
            recentFiles={hubRecentFiles}
            drives={drives}
            quickRoots={quickRoots}
            favorites={favorites}
            tagDefs={tagDefs}
            tagDefsMap={tagDefsMap}
            tagCountsMap={tagCountsMap}
            fileTags={fileTags}
            onNavigate={(targetPath, inNewTab) =>
              onHubNavigate(paneId, activeTab.id, targetPath, inNewTab)
            }
            onOpenFile={onHubOpenFile}
            onRevealFileFolder={(entry, inNewTab) =>
              onHubRevealFileFolder(paneId, activeTab.id, entry, inNewTab)
            }
            onDismissVisitedFolder={onDismissVisitedFolder}
          />
        </div>
      ) : (
      <div
        ref={viewportRef}
        tabIndex={-1}
        className={`exp-pane-viewport${isPaneDropTarget ? ' is-drop-target' : ''}`}
        data-view-mode={effectiveRenderMode}
        data-drop-pane-path={activeTab.path}
        onMouseLeave={() => onEntryHoverChange(null)}
        onScroll={(e) => {
          const top = e.currentTarget.scrollTop;
          setLocalScrollTop(top);
          onScrollChange(paneId, activeTab.id, top);
        }}
        onContextMenu={(e) => onCanvasContextMenu(paneId, activeTab.id, activeTab.path, e)}
        onClick={(e) => {
          const target = e.target as HTMLElement | null;
          if (
            target?.closest(
              '[data-entry-path], button, input, a, [role="columnheader"], .exp-state-box',
            )
          ) {
            return;
          }
          onClearSelection(paneId, activeTab.id);
        }}
        style={{ '--exp-row-h': `${rowHeight}px`, zoom: listZoom } as React.CSSProperties}
      >

        {tabRecord.error && !subSearchBanner ? (
          <div className="exp-state-box" role="alert">
            <div className="exp-state-icon is-error" aria-hidden="true">
              <FolderSvg className="ic20" />
            </div>
            <div className="exp-state-title">Не удалось открыть папку</div>
            <div className="exp-state-sub">{tabRecord.error}</div>
            <div className="exp-state-actions">
              <button
                type="button"
                className="exp-btn-subtle"
                onClick={() => onRetryLoad(paneId, activeTab.id)}
              >
                <RefreshIcon className="ic14" />
                <span>Повторить</span>
              </button>
              <button
                type="button"
                className="exp-btn-subtle"
                onClick={() => onGoUpOrHome(paneId, activeTab.id)}
              >
                <HomeIcon className="ic14" />
                <span>Выше</span>
              </button>
            </div>
          </div>
        ) : tabRecord.loading && entries.length === 0 && !tabRecord.error && !subSearchBanner?.active ? (
          <div
            className="exp-loading-skeleton"
            aria-busy="true"
            aria-label="Загрузка содержимого папки"
            data-explorer-loading="true"
          >
            {[0, 1, 2, 3, 4, 5, 6].map((idx) => (
              <div key={idx} className="exp-skeleton-row">
                <span className="exp-skeleton-icon" aria-hidden="true" />
                <span className={`exp-skeleton-bar is-name is-w-${idx % 3}`} aria-hidden="true" />
                <span className="exp-skeleton-bar is-meta" aria-hidden="true" />
              </div>
            ))}
          </div>
        ) : entries.length === 0 && !tabRecord.loading && !subSearchBanner?.active ? (
          searchActive ? (
            <div className="exp-state-box" data-empty-search="true">
              <div className="exp-state-icon" aria-hidden="true">
                <SearchIcon className="ic20" />
              </div>
              <div className="exp-state-title">Ничего не найдено</div>
              <div className="exp-state-actions">
                <button
                  type="button"
                  className="exp-btn-subtle"
                  onClick={onResetSearch}
                >
                  <span>Сбросить поиск</span>
                </button>
                {!subSearchBanner && !isVirtualTab && (
                  <button
                    type="button"
                    className="exp-btn-subtle is-active"
                    onClick={onSearchSubfolders}
                  >
                    <span>Искать в подпапках</span>
                  </button>
                )}
              </div>
            </div>
          ) : (
            <div className="exp-state-box">
              <div className="exp-state-icon" aria-hidden="true">
                <FolderSvg className="ic20" />
              </div>
              <div className="exp-state-title">{emptyMessage}</div>
              <div className="exp-state-actions">
                {!isVirtualTab && (
                  <button
                    type="button"
                    className="exp-btn-subtle is-active"
                    onClick={() => onCreateFolderInEmpty(activeTab.path)}
                  >
                    <FolderPlusIcon className="ic14" />
                    <span>Создать папку</span>
                  </button>
                )}
                {tabRecord.listing?.parentPath && (
                  <button
                    type="button"
                    className="exp-btn-subtle"
                    onClick={() => onGoUpOrHome(paneId, activeTab.id)}
                  >
                    <span>На уровень выше</span>
                  </button>
                )}
                <button
                  type="button"
                  className="exp-btn-subtle"
                  onClick={() => onRetryLoad(paneId, activeTab.id)}
                >
                  <RefreshIcon className="ic14" />
                  <span>Обновить</span>
                </button>
              </div>
            </div>
          )
        ) : effectiveRenderMode === 'list' ? (
          <div
            key={viewModeTransitionTick > 0 ? `list-${viewModeTransitionTick}` : 'list'}
            className={`exp-list-surface${viewModeTransitionTick > 0 ? ' exp-view-transition-surface' : ''}`}
            role="grid"
            aria-label="Список файлов"
          >
            {listRange.topSpacerPx > 0 && (
              <div style={{ height: `${listRange.topSpacerPx}px` }} aria-hidden="true" />
            )}

            {visibleEntries.map((entry) => {
              const entryKey = normalizeLocationKey(entry.path);
              const isSelected = selectedSet.has(entry.path);
              const isCut = cutPathSet.has(entryKey);
              const isRenaming = Boolean(renamingKey) && entryKey === renamingKey;
              const isFolderDropTarget =
                entry.isDir &&
                dropTargetKind === 'folder' &&
                Boolean(dropTargetPath) &&
                normalizeLocationKey(dropTargetPath) === entryKey;
              const thumbKey = makeThumbKey(entry, thumbSize);
              const thumbUri = thumbMap[thumbKey];
              const isThumbPending =
                thumbsEnabled &&
                !entry.isDir &&
                entry.hasPreview &&
                !thumbUri &&
                !failedThumbKeys.has(thumbKey);
              const entryTagIds = fileTags[entryKey];
              const folderTagColor = entry.isDir
                ? resolveFolderTagColor(entryTagIds, tagDefsMap)
                : undefined;
              const relSubpath = relativeDirMap?.get(entry.path) ?? '';
              return (
                <div
                  key={entry.path}
                  role="row"
                  aria-selected={isSelected}
                  data-entry-path={entry.path}
                  data-drop-folder-path={entry.isDir ? entry.path : undefined}
                  className={`exp-file-row${isSelected ? ' is-selected' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}${isCut ? ' is-cut' : ''}${isRenaming ? ' is-renaming' : ''}${isFolderDropTarget ? ' is-drop-target' : ''}`}
                  onMouseEnter={() => {
                    if (!isRenaming) onEntryHoverChange(entry);
                  }}
                  onMouseLeave={() => onEntryHoverChange(null)}
                  onClick={(e) => {
                    if (!isRenaming) onSelectEntry(paneId, activeTab.id, entry, e);
                  }}
                  onDoubleClick={() => {
                    if (!isRenaming) onOpenEntry(paneId, activeTab.id, entry);
                  }}
                  onPointerDown={(e) => {
                    if (!isRenaming) {
                      viewportRef.current?.focus({ preventScroll: true });
                      onItemPointerDown(paneId, activeTab.id, entry, e);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.stopPropagation();
                    if (!isRenaming) {
                      onItemContextMenu(paneId, activeTab.id, entry, e);
                    }
                  }}
                  onMouseDown={(e) => {
                    if (e.button === 1 && entry.isDir) {
                      e.preventDefault();
                    }
                  }}
                  onAuxClick={(e) => {
                    if (e.button === 1 && entry.isDir) {
                      e.preventDefault();
                      onMiddleOpenFolder(paneId, entry);
                    }
                  }}
                >
                  <div className="exp-name-cell">
                    {thumbUri ? (
                      <img src={thumbUri} alt="" className="exp-row-thumb" draggable={false} />
                    ) : isThumbPending ? (
                      <span className="exp-thumb-pending is-row" aria-hidden="true" />
                    ) : (
                      <span
                        className={`exp-row-icon${entry.isDir ? ' is-folder' : ''}${folderTagColor ? ' has-tag-color' : ''}`}
                        style={
                          folderTagColor
                            ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                            : undefined
                        }
                        aria-hidden="true"
                      >
                        {renderFileCategoryIcon(
                          entry.category,
                          entry.isDir,
                          'ic16',
                          entry.extension || entry.name,
                        )}
                      </span>
                    )}
                    {isRenaming ? (
                      <PaneInlineRenameInput
                        entry={entry}
                        draft={renameDraft}
                        error={renameError}
                        selectFull={renameSelectFull}
                        onChange={onRenameDraftChange}
                        onCommit={onCommitRename}
                        onCancel={onCancelRename}
                      />
                    ) : (
                      <div className="exp-row-name-stack">
                        <div className="exp-row-name-line">
                          <span className="exp-row-name" title={entry.name}>
                            {entry.name}
                          </span>
                          {entryTagIds && entryTagIds.length > 0 && (
                            <span className="exp-entry-tags" aria-hidden="true">
                              {entryTagIds.map((tid) => {
                                const def = tagDefsMap.get(tid);
                                return def ? (
                                  <span
                                    key={tid}
                                    className="exp-entry-tag-dot"
                                    style={{ backgroundColor: def.color }}
                                    title={def.label}
                                  />
                                ) : null;
                              })}
                            </span>
                          )}
                        </div>
                        {relSubpath && (
                          <span className="exp-row-subpath" title={relSubpath}>
                            {relSubpath}
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                  <span className="exp-col-date">{formatFileDate(entry.modifiedMs)}</span>
                  <span className="exp-col-type">{getEntryTypeLabel(entry)}</span>
                  <span className="exp-col-size">{renderSizeText(entry)}</span>
                </div>
              );
            })}

            {listRange.bottomSpacerPx > 0 && (
              <div style={{ height: `${listRange.bottomSpacerPx}px` }} aria-hidden="true" />
            )}
          </div>
        ) : (
          <div
            key={viewModeTransitionTick > 0 ? `grid-${viewModeTransitionTick}` : 'grid'}
            className={`exp-grid-surface${viewModeTransitionTick > 0 ? ' exp-view-transition-surface' : ''}`}
            role="grid"
            aria-label="Сетка файлов"
            style={{ '--exp-tile-size': `${gridTileSize}px` } as React.CSSProperties}
          >
            {gridRange.topSpacerPx > 0 && (
              <div style={{ height: `${gridRange.topSpacerPx}px` }} aria-hidden="true" />
            )}
            <div
              className="exp-grid-slice"
              style={{
                gridTemplateColumns: `repeat(${gridRange.columns}, minmax(0, 1fr))`,
                gridAutoRows: `${gridRowHeight - GRID_CELL_GAP}px`,
              }}
            >
              {visibleEntries.map((entry, tileIdx) => {
                const entryKey = normalizeLocationKey(entry.path);
                const isSelected = selectedSet.has(entry.path);
                const isCut = cutPathSet.has(entryKey);
                const isRenaming = Boolean(renamingKey) && entryKey === renamingKey;
                const isFolderDropTarget =
                  entry.isDir &&
                  dropTargetKind === 'folder' &&
                  Boolean(dropTargetPath) &&
                  normalizeLocationKey(dropTargetPath) === entryKey;
                const thumbKey = makeThumbKey(entry, thumbSize);
                // Keep the smaller preview on screen while the larger one is still loading.
                const thumbUri = thumbMap[thumbKey] ?? thumbMap[makeThumbKey(entry, 96)];
                const isThumbPending =
                  thumbsEnabled &&
                  !entry.isDir &&
                  entry.hasPreview &&
                  !thumbUri &&
                  !failedThumbKeys.has(thumbKey);
                const entryTagIds = fileTags[entryKey];
                const folderTagColor = entry.isDir
                  ? resolveFolderTagColor(entryTagIds, tagDefsMap)
                  : undefined;
                const relSubpath = relativeDirMap?.get(entry.path) ?? '';
                const dirSize =
                  entry.isDir && showFolderSizes
                    ? folderSizeMap[entryKey]
                    : null;
                return (
                  <div
                    key={entry.path}
                    role="gridcell"
                    aria-selected={isSelected}
                    data-entry-path={entry.path}
                    data-drop-folder-path={entry.isDir ? entry.path : undefined}
                    className={`exp-tile${isSelected ? ' is-selected' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}${isCut ? ' is-cut' : ''}${isRenaming ? ' is-renaming' : ''}${isFolderDropTarget ? ' is-drop-target' : ''}`}
                    style={{ '--tile-idx': tileIdx } as React.CSSProperties}
                    title={relSubpath ? `${entry.name} (${relSubpath})` : entry.name}
                    onMouseEnter={() => {
                      if (!isRenaming) onEntryHoverChange(entry);
                    }}
                    onMouseLeave={() => onEntryHoverChange(null)}
                    onClick={(e) => {
                      if (!isRenaming) onSelectEntry(paneId, activeTab.id, entry, e);
                    }}
                    onDoubleClick={() => {
                      if (!isRenaming) onOpenEntry(paneId, activeTab.id, entry);
                    }}
                    onPointerDown={(e) => {
                      if (!isRenaming) {
                        viewportRef.current?.focus({ preventScroll: true });
                        onItemPointerDown(paneId, activeTab.id, entry, e);
                      }
                    }}
                    onContextMenu={(e) => {
                      e.stopPropagation();
                      if (!isRenaming) {
                        onItemContextMenu(paneId, activeTab.id, entry, e);
                      }
                    }}
                    onMouseDown={(e) => {
                      if (e.button === 1 && entry.isDir) {
                        e.preventDefault();
                      }
                    }}
                    onAuxClick={(e) => {
                      if (e.button === 1 && entry.isDir) {
                        e.preventDefault();
                        onMiddleOpenFolder(paneId, entry);
                      }
                    }}
                  >
                    <div
                      className={`exp-tile-thumb${entry.isDir ? ' is-folder' : ''}${folderTagColor ? ' has-tag-color' : ''}`}
                      style={
                        folderTagColor
                          ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                          : undefined
                      }
                    >
                      {thumbUri ? (
                        <img
                          src={thumbUri}
                          alt=""
                          className={entry.hasPreview ? undefined : 'is-icon'}
                          draggable={false}
                        />
                      ) : isThumbPending ? (
                        <div className="exp-thumb-pending is-grid" aria-hidden="true" />
                      ) : (
                        <>
                          {renderFileCategoryIcon(
                            entry.category,
                            entry.isDir,
                            'ic24',
                            entry.extension || entry.name,
                          )}
                          {(() => {
                            const badge = formatGridExtensionBadge(
                              entry.extension || entry.name,
                              entry.isDir,
                            );
                            if (!badge) return null;
                            const kind = resolveFileIconKind(
                              entry.category,
                              entry.isDir,
                              entry.extension || entry.name,
                            );
                            return (
                              <span
                                className="exp-tile-ext-badge"
                                data-file-kind={kind}
                                aria-hidden="true"
                              >
                                {badge}
                              </span>
                            );
                          })()}
                        </>
                      )}
                    </div>
                    {isRenaming ? (
                      <PaneInlineRenameInput
                        entry={entry}
                        draft={renameDraft}
                        error={renameError}
                        selectFull={renameSelectFull}
                        onChange={onRenameDraftChange}
                        onCommit={onCommitRename}
                        onCancel={onCancelRename}
                      />
                    ) : (
                      <div className="exp-tile-name" title={entry.name}>
                        {entry.name}
                      </div>
                    )}
                    <div className="exp-tile-foot">
                      <div className="exp-tile-size">
                        {entry.isDir
                          ? dirSize && !dirSize.error
                            ? `${dirSize.truncated ? '> ' : ''}${formatFileSize(dirSize.sizeBytes, false)}`
                            : 'Папка'
                          : formatFileSize(entry.sizeBytes, false)}
                      </div>
                      {entryTagIds && entryTagIds.length > 0 && (
                        <span className="exp-entry-tags" aria-hidden="true">
                          {entryTagIds.map((tid) => {
                            const def = tagDefsMap.get(tid);
                            return def ? (
                              <span
                                key={tid}
                                className="exp-entry-tag-dot"
                                style={{ backgroundColor: def.color }}
                                title={def.label}
                              />
                            ) : null;
                          })}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
            {gridRange.bottomSpacerPx > 0 && (
              <div style={{ height: `${gridRange.bottomSpacerPx}px` }} aria-hidden="true" />
            )}
          </div>
        )}
      </div>
      )}
    </section>
  );
};

interface ExplorerPreviewParams {
  mockHub: 'populated' | 'empty' | null;
  mockTabs: 'many' | null;
  mockDual: boolean;
}

function readExplorerPreviewParams(): ExplorerPreviewParams {
  if (typeof window === 'undefined') {
    return { mockHub: null, mockTabs: null, mockDual: false };
  }
  const sp = new URLSearchParams(window.location.search);
  const rawHub = sp.get('mockHub');
  const mockHub = rawHub === 'populated' || rawHub === 'empty' ? rawHub : null;
  const mockTabs = sp.get('mockTabs') === 'many' ? 'many' : null;
  const mockDual = sp.get('mockDual') === '1';
  return { mockHub, mockTabs, mockDual };
}

export const ExplorerView: React.FC = () => {
  const tauriEnv = isTauri();
  const previewParams = useMemo(() => readExplorerPreviewParams(), []);
  const [workspace, setWorkspace] = useState<ExplorerWorkspaceState>(() => {
    const startPath =
      !tauriEnv && previewParams.mockHub ? VIRTUAL_NEWTAB_URI : tauriEnv ? '' : MOCK_DEFAULT_PATH;
    let ws = hydrateWorkspaceFromConfig(null, startPath);
    if (!tauriEnv) {
      const initial = getMockDirectoryListing(MOCK_DEFAULT_PATH);
      ws = seedUnifiedFavorites(ws, initial.quickRoots);
      if (previewParams.mockHub === 'populated') {
        ws = {
          ...ws,
          fileTags: {
            'd:\\projects\\prismbar': ['orange'],
            'c:\\users\\artyom\\downloads': ['blue'],
            'd:\\archive': ['purple'],
            'd:\\projects\\prismbar\\explorerview.tsx': ['red'],
            'd:\\projects\\prismbar\\theme.json': ['green'],
          },
        };
      }
      if (previewParams.mockTabs === 'many') {
        ws = {
          ...ws,
          fileTags: {
            'd:\\projects\\prismbar': ['orange'],
            'd:\\projects\\prismbar\\src': ['blue'],
            'd:\\archive': ['purple'],
            'c:\\users\\artyom\\documents': ['green'],
          },
        };
        const samplePaths = [
          'C:\\Users\\Artyom\\Desktop',
          'C:\\Users\\Artyom\\Documents',
          'C:\\Users\\Artyom\\Downloads',
          'C:\\Users\\Artyom\\Pictures',
          'C:\\Users\\Artyom\\Music',
          'C:\\Users\\Artyom\\Videos',
          'C:\\Users\\Artyom',
          'C:\\',
          'D:\\',
          'D:\\Projects\\PrismBar\\src',
          'D:\\Archive',
          makeTagLocation('red'),
          VIRTUAL_RECENT_URI,
          VIRTUAL_NEWTAB_URI,
        ];
        for (const p of samplePaths) {
          ws = openNewTab(ws, 'left', p, { activate: false });
        }
        ws = activateTab(ws, 'left', ws.left.tabs[0].id);
      }
      if (previewParams.mockDual) {
        ws = toggleDualPane(ws, VIRTUAL_NEWTAB_URI);
        ws = openNewTab(ws, 'right', 'C:\\Users\\Artyom\\Downloads', { activate: false });
      }
    }
    return ws;
  });
  const windowLabel = useMemo<ExplorerWindowLabel>(() => {
    if (!tauriEnv) return 'explorer';
    try {
      const raw = getCurrentWebviewWindow().label || 'explorer';
      return (raw === 'explorer' || /^explorer-\d+$/.test(raw) ? raw : 'explorer') as ExplorerWindowLabel;
    } catch {
      return 'explorer';
    }
  }, [tauriEnv]);
  const isSecondaryWindow = windowLabel !== 'explorer';
  const [hydrated, setHydrated] = useState(!tauriEnv);
  const [winState, setWinState] = useState<ShellWindowState>({
    label: windowLabel,
    visible: !tauriEnv || isSecondaryWindow,
    maximized: false,
    alwaysOnTop: false,
    idleSuspended: tauriEnv && !isSecondaryWindow,
  });
  const [rowHeight, setRowHeight] = useState<number>(() => readDocumentRowHeight());
  const [listColWidths, setListColWidths] = useState<ExplorerListColumnWidths>(() =>
    loadExplorerColWidths(),
  );
  const handleChangeListColWidths = useCallback(
    (next: ExplorerListColumnWidths, persist = true) => {
      setListColWidths((prev) => (areExplorerColWidthsEqual(prev, next) ? prev : next));
      if (persist) {
        saveExplorerColWidths(next);
      }
    },
    [],
  );
  const handleResetListColWidths = useCallback(() => {
    setListColWidths(DEFAULT_EXPLORER_COL_WIDTHS);
    saveExplorerColWidths(DEFAULT_EXPLORER_COL_WIDTHS);
  }, []);

  // Directory listings keyed by tabId + path-level listing cache for zero-flicker new tabs
  const [tabRecords, setTabRecords] = useState<Record<string, TabListingRecord>>({});
  const dirListingCacheRef = useRef<Map<string, DirectoryListing>>(new Map());
  const [visitedFolders, setVisitedFolders] = useState<VisitedFolderEntry[]>(() => {
    if (tauriEnv) return loadVisitedFolders();
    if (previewParams.mockHub === 'empty') return [];
    const stored = loadVisitedFolders();
    return stored.length > 0 ? stored : getMockVisitedFolders();
  });
  const [hubRecentFiles, setHubRecentFiles] = useState<FileEntry[]>(() =>
    tauriEnv ? [] : previewParams.mockHub === 'empty' ? [] : getMockRecentFiles(),
  );
  const recentFetchedAtRef = useRef<number>(0);
  const lastVisitTrackRef = useRef<{ key: string; at: number } | null>(null);
  const [sidebarMeta, setSidebarMeta] = useState<{
    drives: DriveEntry[];
    quickRoots: DirectoryListing['quickRoots'];
  }>(() => {
    if (tauriEnv) return { drives: [], quickRoots: [] };
    const initial = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    return { drives: initial.drives, quickRoots: initial.quickRoots };
  });

  // Path editing, breadcrumb subfolder dropdown, ⋯ overflow, search/filter popover, toast
  const [pathEditing, setPathEditing] = useState(false);
  const [pathDraft, setPathDraft] = useState('');
  const [visibleCrumbStart, setVisibleCrumbStart] = useState(0);
  const [crumbDropdown, setCrumbDropdown] = useState<CrumbDropdownState | null>(null);
  const [moreMenuPos, setMoreMenuPos] = useState<{ left: number; top: number } | null>(null);
  const [favPlusMenuPos, setFavPlusMenuPos] = useState<{ left: number; top: number } | null>(null);
  const [favCtxMenu, setFavCtxMenu] = useState<{
    fav: ExplorerFavorite;
    anchorX: number;
    anchorY: number;
  } | null>(null);
  const [favStylePopover, setFavStylePopover] = useState<{
    favId: string;
    left: number;
    top: number;
  } | null>(null);
  const [viewModeMenuPos, setViewModeMenuPos] = useState<{ left: number; top: number } | null>(
    null,
  );
  const [tabCtxMenu, setTabCtxMenu] = useState<{
    pane: ExplorerPaneId;
    tab: ExplorerTabState;
    anchorX: number;
    anchorY: number;
  } | null>(null);
  const [driveCtxMenu, setDriveCtxMenu] = useState<{
    drive: DriveEntry;
    anchorX: number;
    anchorY: number;
  } | null>(null);
  const [systemCtxMenu, setSystemCtxMenu] = useState<{
    kind: 'trash' | 'network';
    anchorX: number;
    anchorY: number;
  } | null>(null);
  const [tagCtxMenu, setTagCtxMenu] = useState<{
    tag: ExplorerTagDef;
    anchorX: number;
    anchorY: number;
  } | null>(null);
  const [tagEditorPopover, setTagEditorPopover] = useState<{
    mode: 'create' | 'edit';
    tagId?: string;
    label: string;
    color: string;
    left: number;
    top: number;
  } | null>(null);
  const [emptyTrashConfirmOpen, setEmptyTrashConfirmOpen] = useState(false);
  const [emptyingTrash, setEmptyingTrash] = useState(false);
  const [typeAheadQuery, setTypeAheadQuery] = useState('');
  const [selectedFolderSizesComputing, setSelectedFolderSizesComputing] = useState(false);
  const [closingTabGhosts, setClosingTabGhosts] = useState<ClosingTabGhost[]>([]);
  const closingTabTimersRef = useRef<Map<string, number>>(new Map());
  const [viewModeTransitionTick, setViewModeTransitionTick] = useState(0);
  const [handoffTxTick, setHandoffTxTick] = useState(0);
  const [filter, setFilter] = useState<ExplorerFilterState>(DEFAULT_EXPLORER_FILTER);
  const [filterPopoverPos, setFilterPopoverPos] = useState<{ left: number; top: number } | null>(
    null,
  );
  const [subSearch, setSubSearch] = useState<{
    active: boolean;
    searchId: string | null;
    rootPath: string;
    matches: ExplorerSearchMatch[];
    totalMatched: number;
    scannedCount: number;
    truncated: boolean;
    error: string | null;
  }>({
    active: false,
    searchId: null,
    rootPath: '',
    matches: [],
    totalMatched: 0,
    scannedCount: 0,
    truncated: false,
    error: null,
  });

  // Miller Columns (Колонки) state
  const [millerTrail, setMillerTrail] = useState<MillerTrailState>(() =>
    createMillerTrail(tauriEnv ? '' : MOCK_DEFAULT_PATH),
  );
  const [millerRecords, setMillerRecords] = useState<Record<string, MillerColumnRecord>>({});

  // File Inspector, shared SHA-256, & optional folder-size state
  const [inspectorDetails, setInspectorDetails] = useState<ItemInspectorDetails | null>(null);
  const [inspectorLoading, setInspectorLoading] = useState(false);
  const [inspectorError, setInspectorError] = useState<string | null>(null);
  const [sha256Result, setSha256Result] = useState<Sha256Result | null>(null);
  const [sha256Computing, setSha256Computing] = useState(false);
  const [sha256Error, setSha256Error] = useState<string | null>(null);
  const [folderSizeMap, setFolderSizeMap] = useState<Record<string, FolderSizeUpdate>>({});
  const [inspectorFolderSizeComputing, setInspectorFolderSizeComputing] = useState(false);
  const [inspectorRefreshNonce, setInspectorRefreshNonce] = useState(0);

  const [ejectingDrive, setEjectingDrive] = useState<string | null>(null);
  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const [pendingScroll, setPendingScroll] = useState<{
    tabId: string;
    path: string;
    seq: number;
  } | null>(null);

  // Pointer-event drag-reorder state (NEVER HTML5 draggable — AD-9 §4)
  const [tabDrag, setTabDrag] = useState<TabDragState | null>(null);
  const [favDrag, setFavDrag] = useState<FavDragState | null>(null);
  const tabDragRef = useRef<TabDragState | null>(null);
  const favDragRef = useRef<FavDragState | null>(null);

  // Story 2.3: Creation menu, Cut clipboard visual state, Undo status, Inline/Batch Rename,
  // Permanent Delete, Properties modal, Transfer Progress Card, & 3-path Drag-and-Drop
  const [createMenuPos, setCreateMenuPos] = useState<{ left: number; top: number } | null>(null);
  const [contextMenu, setContextMenu] = useState<ExplorerContextMenuState | null>(null);
  const contextMenuRef = useRef<ExplorerContextMenuState | null>(null);
  contextMenuRef.current = contextMenu;
  const contextExtrasSeqRef = useRef(0);
  const contextExtrasCacheRef = useRef<Map<string, ContextMenuExtras>>(new Map());
  const clipboardHasFilesRef = useRef(false);
  const [cutPathSet, setCutPathSet] = useState<Set<string>>(() => new Set());
  const [undoStatus, setUndoStatus] = useState<UndoStatus>({
    canUndo: false,
    depth: 0,
    label: null,
  });
  const [renameState, setRenameState] = useState<InlineRenameState | null>(null);
  const renameStateRef = useRef<InlineRenameState | null>(null);
  renameStateRef.current = renameState;

  const [batchRenameEntries, setBatchRenameEntries] = useState<FileEntry[] | null>(null);
  const [batchRenameSubmitting, setBatchRenameSubmitting] = useState(false);
  const [batchRenameError, setBatchRenameError] = useState<string | null>(null);

  const [permanentDeleteEntries, setPermanentDeleteEntries] = useState<FileEntry[] | null>(null);
  const [permanentDeleteSubmitting, setPermanentDeleteSubmitting] = useState(false);
  const [permanentDeleteError, setPermanentDeleteError] = useState<string | null>(null);

  const [propertiesPaths, setPropertiesPaths] = useState<string[] | null>(null);
  const [propertiesDetails, setPropertiesDetails] = useState<ItemPropertiesDetails | null>(null);
  const [propertiesLoading, setPropertiesLoading] = useState(false);
  const [propertiesError, setPropertiesError] = useState<string | null>(null);
  const [propertiesAttrSaving, setPropertiesAttrSaving] = useState(false);
  const [propertiesSha256, setPropertiesSha256] = useState<Sha256Result | null>(null);
  const [propertiesShaComputing, setPropertiesShaComputing] = useState(false);
  const [propertiesShaError, setPropertiesShaError] = useState<string | null>(null);
  const [propertiesFolderSizeComputing, setPropertiesFolderSizeComputing] = useState(false);

  // Story 2.5: Instant 3D Spring QuickLook viewer state
  const [quickLookEntry, setQuickLookEntry] = useState<FileEntry | null>(null);
  const [quickLookSession, setQuickLookSession] = useState<QuickLookSession | null>(null);
  const [quickLookLoading, setQuickLookLoading] = useState(false);
  const [quickLookError, setQuickLookError] = useState<string | null>(null);
  const quickLookEntryRef = useRef<FileEntry | null>(null);
  quickLookEntryRef.current = quickLookEntry;
  const quickLookSeqRef = useRef(0);
  const quickLookTokenRef = useRef<string | null>(null);

  const [transfersById, setTransfersById] = useState<Record<string, TransferProgressEvent>>({});
  const [fileDrag, setFileDrag] = useState<FilePointerDragState | null>(null);
  const fileDragRef = useRef<FilePointerDragState | null>(null);
  const [osDropTarget, setOsDropTarget] = useState<{
    target: DragDropTargetResolution;
    pane: ExplorerPaneId | null;
  } | null>(null);
  const [osDragActive, setOsDragActive] = useState(false);
  const lastOsDragPathsRef = useRef<string[]>([]);
  const suppressFavClickUntilRef = useRef(0);

  const clearCutJobIdsRef = useRef<Set<string>>(new Set());
  const earlyCompletedTransferIdsRef = useRef<Set<string>>(new Set());
  const transferSourcesByIdRef = useRef<Map<string, string[]>>(new Map());
  const transferDismissTimersRef = useRef<Map<string, number>>(new Map());
  const propsSeqRef = useRef(0);
  const propsShaReqIdRef = useRef<string | null>(null);
  const propsMockShaTimerRef = useRef<number | null>(null);
  const propsFolderReqIdRef = useRef<string | null>(null);
  const propsMockFolderTimerRef = useRef<number | null>(null);
  const propertiesTargetPathRef = useRef<string | null>(null);
  const handleTransferEventRef = useRef<(ev: TransferProgressEvent) => void>(() => {});
  const syncClipboardRef = useRef<() => void>(() => {});
  const handleOsDragDropRef = useRef<
    (ev: {
      type: 'enter' | 'over' | 'drop' | 'leave';
      paths?: string[];
      position?: { x: number; y: number };
    }) => void
  >(() => {});

  // Shared thumbnail LRU cache
  const thumbLruRef = useRef<LruIconCache>(new LruIconCache(THUMB_CACHE_MAX));
  const failedThumbsRef = useRef<Set<string>>(new Set());
  const inFlightThumbsRef = useRef<Set<string>>(new Set());
  const thumbTimersRef = useRef<Map<string, number>>(new Map());
  const [thumbMap, setThumbMap] = useState<Record<string, string>>({});
  const [failedThumbKeys, setFailedThumbKeys] = useState<Set<string>>(() => new Set());
  const hoveredEntryRef = useRef<FileEntry | null>(null);

  // Lifecycle, generation & debounce refs
  const workspaceRef = useRef(workspace);
  workspaceRef.current = workspace;
  const tabRecordsRef = useRef(tabRecords);
  tabRecordsRef.current = tabRecords;
  const millerTrailRef = useRef(millerTrail);
  millerTrailRef.current = millerTrail;
  const millerRecordsRef = useRef(millerRecords);
  millerRecordsRef.current = millerRecords;
  const filterRef = useRef(filter);
  filterRef.current = filter;
  const folderSizeMapRef = useRef(folderSizeMap);
  folderSizeMapRef.current = folderSizeMap;
  const sidebarMetaRef = useRef(sidebarMeta);
  sidebarMetaRef.current = sidebarMeta;
  const visibleRef = useRef(winState.visible);
  visibleRef.current = winState.visible;
  const committedVisibleRef = useRef(winState.visible);
  const restoreTabsOnOpenRef = useRef(false);
  const ctrlHeldRef = useRef(false);
  const mountedRef = useRef(true);
  const globalGenRef = useRef(0);
  const tabSeqRef = useRef<Map<string, number>>(new Map());
  const millerSeqRef = useRef<Map<string, number>>(new Map());
  const pendingSelectByTabRef = useRef<Map<string, PendingTabSelection>>(new Map());
  const scrollSeqRef = useRef(0);
  const saveTimerRef = useRef<number | null>(null);
  const dirtySessionRef = useRef(false);
  const toastTimerRef = useRef<number | null>(null);
  const lastHandoffSigRef = useRef<{ sig: string; at: number } | null>(null);
  const handledHandoffRequestIdsRef = useRef<string[]>([]);
  const pendingHandoffTxsRef = useRef<Map<string, PendingExplorerHandoffTx>>(new Map());
  const fetchCommitSeqRef = useRef(0);
  const drainingHandoffsRef = useRef<Promise<boolean> | null>(null);
  const drainAgainRef = useRef(false);
  const lastWatchedKeyRef = useRef<string>('');
  const activeSearchIdRef = useRef<string | null>(null);
  const searchSeqRef = useRef(0);
  const searchDebounceRef = useRef<number | null>(null);
  const mockSearchTimerRef = useRef<number | null>(null);
  const mockShaTimerRef = useRef<number | null>(null);
  const mockFolderTimerRef = useRef<number | null>(null);
  const inspectorSeqRef = useRef(0);
  const inspectorTargetPathRef = useRef<string | null>(null);
  const shaSeqRef = useRef(0);
  const activeShaReqIdRef = useRef<string | null>(null);
  const folderSizeSeqRef = useRef(0);
  const activeInspectorFolderReqIdRef = useRef<string | null>(null);
  const activeListFolderReqIdRef = useRef<string | null>(null);
  const activeSelectedFolderReqIdRef = useRef<string | null>(null);
  const pendingSelectedFolderKeysRef = useRef<Set<string>>(new Set());
  const selectedFolderMockTimerRef = useRef<number | null>(null);
  const sharedMutationInFlightRef = useRef(0);
  const lastAppliedConfigRevRef = useRef(0);
  const latestPendingConfigRef = useRef<TestBarConfig | null>(null);
  const cancelSearchForNavRef = useRef<() => void>(() => {});
  const cancelActiveSubSearchRef = useRef<(clearMatches?: boolean) => void>(() => {});
  const typeAheadRef = useRef<{ buffer: string; lastAt: number; timer: number | null }>({
    buffer: '',
    lastAt: 0,
    timer: null,
  });
  const handleFsChangedRef = useRef<(ev: ExplorerFsChangedEvent) => void>(() => {});
  const activeDisplayEntriesRef = useRef<FileEntry[]>([]);

  const rootRef = useRef<HTMLDivElement>(null);
  const topTabListRef = useRef<HTMLDivElement>(null);
  const pathInputRef = useRef<HTMLInputElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const filterBtnRef = useRef<HTMLButtonElement>(null);
  const crumbsRef = useRef<HTMLDivElement>(null);
  const crumbsMeasureRef = useRef<HTMLDivElement>(null);
  const moreBtnRef = useRef<HTMLButtonElement>(null);
  const viewModeBtnRef = useRef<HTMLButtonElement>(null);
  const tagEditorInputRef = useRef<HTMLInputElement>(null);

  const activePaneId = workspace.dualPane ? workspace.activePane : 'left';
  const leftActiveTab = getActiveTab(workspace, 'left');
  const rightActiveTab = workspace.dualPane ? getActiveTab(workspace, 'right') : null;
  const activeTab = getActiveTab(workspace, activePaneId);
  const isLeftNewTab = isNewTabLocation(leftActiveTab.path);
  const isActiveNewTab = isNewTabLocation(activeTab.path);
  const activeRecord: TabListingRecord = tabRecords[activeTab.id] ?? {
    listing: null,
    loading: !isActiveNewTab,
    error: null,
  };
  const isTabInMillerMode = (
    ws: ExplorerWorkspaceState,
    tab: { path: string; viewMode: string },
  ): boolean =>
    !ws.dualPane &&
    tab.viewMode === 'columns' &&
    !isNewTabLocation(tab.path) &&
    !isTagLocation(tab.path);
  const isMillerView = isTabInMillerMode(workspace, leftActiveTab);
  const activeSubSearchRootPath = isMillerView
    ? getMillerDeepestDir(millerTrail, leftActiveTab.path)
    : activeTab.path;
  const searchOrFilterActive = isSearchOrFilterActive(filter);
  const isSubfolderSearchMode =
    filter.scope === 'subfolders' &&
    searchOrFilterActive &&
    !isVirtualLocation(activeSubSearchRootPath);
  const activeFilterCount = countActiveFilters(filter);

  const tagDefsMap = useMemo(
    () => new Map(workspace.tagDefs.map((t) => [t.id, t])),
    [workspace.tagDefs],
  );
  const tagCountsMap = useMemo(
    () => buildTagCountsMap(workspace.fileTags),
    [workspace.fileTags],
  );

  const handleEntryHoverChange = useCallback((entry: FileEntry | null) => {
    hoveredEntryRef.current = entry;
  }, []);

  useEffect(() => {
    committedVisibleRef.current = winState.visible;
  }, [winState.visible]);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    const onKeyDown = (e: KeyboardEvent) => {
      ctrlHeldRef.current = e.ctrlKey || e.metaKey;
    };
    const onKeyUp = (e: KeyboardEvent) => {
      ctrlHeldRef.current = e.ctrlKey || e.metaKey;
    };
    const onBlur = () => {
      ctrlHeldRef.current = false;
    };
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('keyup', onKeyUp, true);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('keyup', onKeyUp, true);
      window.removeEventListener('blur', onBlur);
    };
  }, []);

  useEffect(() => {
    hoveredEntryRef.current = null;
  }, [activeTab.id, activeTab.path, activeTab.viewMode, winState.visible]);

  const showToast = useCallback((msg: string) => {
    setToastMsg(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToastMsg(null);
      toastTimerRef.current = null;
    }, 3200);
  }, []);

  const cancelAllThumbnailTimers = useCallback(() => {
    for (const timer of thumbTimersRef.current.values()) {
      window.clearTimeout(timer);
    }
    thumbTimersRef.current.clear();
  }, []);

  const applySharedConfigSnapshot = useCallback((cfg: TestBarConfig | null | undefined) => {
    const expCfg = cfg?.explorer;
    if (!expCfg) return;
    const rev = typeof cfg.revision === 'number' ? cfg.revision : 0;
    if (rev < lastAppliedConfigRevRef.current) return;
    lastAppliedConfigRevRef.current = rev;
    const prevRestoreTabs = restoreTabsOnOpenRef.current;
    const nextRestoreTabs = Boolean(expCfg.restoreTabsOnOpen);
    restoreTabsOnOpenRef.current = nextRestoreTabs;
    if (!isSecondaryWindow && !prevRestoreTabs && nextRestoreTabs) {
      dirtySessionRef.current = true;
    }
    setWorkspace((prev) => {
      const nextTagDefs =
        Array.isArray(expCfg.tagDefs) && expCfg.tagDefs.length > 0
          ? expCfg.tagDefs
          : prev.tagDefs;
      const nextFileTags = expCfg.fileTags ?? prev.fileTags;
      const nextFavorites =
        Array.isArray(expCfg.favorites) && expCfg.favoritesSeeded
          ? expCfg.favorites
          : prev.favorites;
      const nextSeeded = Boolean(expCfg.favoritesSeeded) || prev.favoritesSeeded;
      if (
        nextSeeded === prev.favoritesSeeded &&
        JSON.stringify(nextTagDefs) === JSON.stringify(prev.tagDefs) &&
        JSON.stringify(nextFileTags) === JSON.stringify(prev.fileTags) &&
        JSON.stringify(nextFavorites) === JSON.stringify(prev.favorites)
      ) {
        return prev;
      }
      const next = {
        ...prev,
        favoritesSeeded: nextSeeded,
        tagDefs: nextTagDefs,
        fileTags: nextFileTags,
        favorites: nextFavorites,
      };
      workspaceRef.current = next;
      return next;
    });
  }, [isSecondaryWindow]);

  const recordCandidateSharedConfig = useCallback((cfg: TestBarConfig | null | undefined) => {
    if (!cfg?.explorer) return;
    const rev = typeof cfg.revision === 'number' ? cfg.revision : 0;
    if (rev < lastAppliedConfigRevRef.current) return;
    const existing = latestPendingConfigRef.current;
    const existingRev = existing && typeof existing.revision === 'number' ? existing.revision : -1;
    if (!existing || rev >= existingRev) {
      latestPendingConfigRef.current = cfg;
    }
  }, []);

  const flushPendingSharedConfig = useCallback(() => {
    if (!mountedRef.current || sharedMutationInFlightRef.current > 0) return;
    const pending = latestPendingConfigRef.current;
    latestPendingConfigRef.current = null;
    if (pending) {
      applySharedConfigSnapshot(pending);
    }
  }, [applySharedConfigSnapshot]);

  const commitSharedMutation = useCallback(
    (mutation: ExplorerSharedMutation) => {
      if (!tauriEnv) return;
      sharedMutationInFlightRef.current += 1;
      void mutateExplorerSharedState(mutation)
        .then((cfg) => {
          recordCandidateSharedConfig(cfg);
          sharedMutationInFlightRef.current = Math.max(0, sharedMutationInFlightRef.current - 1);
          flushPendingSharedConfig();
        })
        .catch(() => {
          sharedMutationInFlightRef.current = Math.max(0, sharedMutationInFlightRef.current - 1);
          if (!mountedRef.current || sharedMutationInFlightRef.current > 0) return;
          if (latestPendingConfigRef.current) {
            flushPendingSharedConfig();
          } else {
            void ipc<TestBarConfig>('get_config')
              .then((fresh) => {
                if (mountedRef.current && sharedMutationInFlightRef.current === 0) {
                  applySharedConfigSnapshot(fresh);
                }
              })
              .catch(() => {});
          }
        });
    },
    [tauriEnv, recordCandidateSharedConfig, flushPendingSharedConfig, applySharedConfigSnapshot],
  );

  /** Which zoom values this window changed since its last save. */
  const zoomDirtyRef = useRef({ grid: false, list: false });

  const flushSessionSave = useCallback(() => {
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    if (!tauriEnv || !dirtySessionRef.current) return;
    dirtySessionRef.current = false;
    const fullPatch = serializeWorkspaceToPatch(workspaceRef.current, {
      clearPersistedTabs: !isSecondaryWindow && !restoreTabsOnOpenRef.current,
    });
    // Shared collections (`favorites`, `tagDefs`, `fileTags`) are persisted exclusively via
    // atomic `mutateExplorerSharedState` commands (AD-4) so multi-window session flushes
    // never overwrite another window's tag or favorite edits.
    const {
      favorites: _favorites,
      favoritesSeeded: _favoritesSeeded,
      tagDefs: _tagDefs,
      fileTags: _fileTags,
      ...localPatch
    } = fullPatch;
    const patch = isSecondaryWindow
      ? {
          showHidden: localPatch.showHidden,
          gridTileSize: localPatch.gridTileSize,
          listZoomPct: localPatch.listZoomPct,
          inspectorOpen: localPatch.inspectorOpen,
          showFolderSizes: localPatch.showFolderSizes,
          folderSortPrefs: localPatch.folderSortPrefs,
        }
      : localPatch;
    // Another window may have zoomed since: only send what was zoomed here.
    const { gridTileSize, listZoomPct, ...rest } = patch;
    const zoomed = zoomDirtyRef.current;
    zoomDirtyRef.current = { grid: false, list: false };
    void saveExplorerSession({
      ...rest,
      ...(zoomed.grid ? { gridTileSize } : {}),
      ...(zoomed.list ? { listZoomPct } : {}),
    }).catch(() => {});
  }, [tauriEnv, isSecondaryWindow]);

  const resetTabsForCloseIfNeeded = useCallback(() => {
    if (isSecondaryWindow || restoreTabsOnOpenRef.current) return;
    const prevWs = workspaceRef.current;
    const resetWs = resetWorkspaceTabsOnClose(prevWs, VIRTUAL_NEWTAB_URI);
    if (resetWs !== prevWs) {
      const freshTab = resetWs.left.tabs[0];
      workspaceRef.current = resetWs;
      setWorkspace(resetWs);
      setTabRecords({
        [freshTab.id]: { listing: null, loading: false, error: null },
      });
      setMillerRecords({});
      millerRecordsRef.current = {};
      setMillerTrail(createMillerTrail(VIRTUAL_NEWTAB_URI));
      pendingSelectByTabRef.current.clear();
      setPendingScroll(null);
      dirtySessionRef.current = true;
    }
  }, [isSecondaryWindow]);

  const scheduleSessionSave = useCallback(() => {
    if (!tauriEnv || !hydrated) return;
    dirtySessionRef.current = true;
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
    }
    saveTimerRef.current = window.setTimeout(() => {
      saveTimerRef.current = null;
      flushSessionSave();
    }, SESSION_SAVE_DEBOUNCE_MS);
  }, [tauriEnv, hydrated, flushSessionSave]);

  const updateWorkspace = useCallback(
    (updater: (prev: ExplorerWorkspaceState) => ExplorerWorkspaceState, persist = true) => {
      setWorkspace((prev) => {
        const next = updater(prev);
        if (next === prev) return prev;
        workspaceRef.current = next;
        return next;
      });
      if (persist) {
        scheduleSessionSave();
      }
    },
    [scheduleSessionSave],
  );

  // Observe live `data-density` changes from Style Studio (`theme.json`)
  useEffect(() => {
    if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') return;
    const obs = new MutationObserver(() => {
      setRowHeight(readDocumentRowHeight());
    });
    obs.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-density'],
    });
    return () => obs.disconnect();
  }, []);

  const makeListingCacheKey = useCallback(
    (
      path: string,
      showHidden: boolean,
      sortBy: ExplorerSortBy,
      sortDir: ExplorerSortDir,
    ): string => {
      const norm = normalizeLocationKey(path);
      if (!norm) return '';
      return `${norm}|${showHidden ? '1' : '0'}|${sortBy}|${sortDir}`;
    },
    [],
  );

  const cacheDirectoryListing = useCallback(
    (
      listing: DirectoryListing,
      opts: { showHidden: boolean; sortBy: ExplorerSortBy; sortDir: ExplorerSortDir },
    ) => {
      const norm = normalizeLocationKey(listing.currentPath);
      if (!norm) return;
      if (norm === VIRTUAL_RECENT_URI) {
        const recentFiles = listing.entries
          .filter((e) => !e.isDir)
          .sort((a, b) => (b.modifiedMs || 0) - (a.modifiedMs || 0))
          .slice(0, HUB_RECENT_FILES_LIMIT);
        setHubRecentFiles(recentFiles);
        recentFetchedAtRef.current = Date.now();
        return;
      }
      if (isVirtualLocation(listing.currentPath)) return;
      const key = makeListingCacheKey(
        listing.currentPath,
        opts.showHidden,
        opts.sortBy,
        opts.sortDir,
      );
      if (!key) return;
      const cache = dirListingCacheRef.current;
      if (cache.has(key)) {
        cache.delete(key);
      }
      cache.set(key, listing);
      if (cache.size > 64) {
        const oldest = cache.keys().next().value;
        if (oldest !== undefined) cache.delete(oldest);
      }
    },
    [makeListingCacheKey],
  );

  const trackFolderVisit = useCallback((path: string) => {
    if (!path || isVirtualLocation(path)) return;
    const key = normalizeLocationKey(path);
    if (!key) return;
    const now = Date.now();
    if (
      lastVisitTrackRef.current &&
      lastVisitTrackRef.current.key === key &&
      now - lastVisitTrackRef.current.at < 1500
    ) {
      return;
    }
    lastVisitTrackRef.current = { key, at: now };
    setVisitedFolders((prev) => {
      const next = recordFolderVisit(prev, path, now);
      saveVisitedFolders(next);
      return next;
    });
  }, []);

  const handleDismissVisitedFolder = useCallback((path: string) => {
    setVisitedFolders((prev) => {
      const next = dismissVisitedFolder(prev, path);
      saveVisitedFolders(next);
      return next;
    });
  }, []);

  const refreshHubRecentFiles = useCallback(
    async (force = false) => {
      if (!tauriEnv) {
        if (force) {
          setHubRecentFiles(getMockRecentFiles());
        }
        return;
      }
      const now = Date.now();
      if (!force && recentFetchedAtRef.current > 0 && now - recentFetchedAtRef.current < 30_000) {
        return;
      }
      recentFetchedAtRef.current = now;
      try {
        const res = await listDirectory(VIRTUAL_RECENT_URI, {
          sortBy: 'date',
          sortDir: 'desc',
          showHidden: false,
        });
        if (!mountedRef.current) return;
        setHubRecentFiles(
          res.entries.filter((e) => !e.isDir).slice(0, HUB_RECENT_FILES_LIMIT),
        );
        if (res.drives.length > 0 || res.quickRoots.length > 0) {
          setSidebarMeta({ drives: res.drives, quickRoots: res.quickRoots });
          if (res.quickRoots.length > 0 && !workspaceRef.current.favoritesSeeded) {
            const seeded = seedUnifiedFavorites(workspaceRef.current, res.quickRoots);
            updateWorkspace((prev) => seedUnifiedFavorites(prev, res.quickRoots), false);
            commitSharedMutation({
              op: 'seedFavoritesIfUnseeded',
              favorites: seeded.favorites,
            });
          }
        }
      } catch {
        // Ignore background recent refresh failures cleanly
      }
    },
    [tauriEnv, updateWorkspace],
  );

  const fetchListingForTab = useCallback(
    async (
      pane: ExplorerPaneId,
      tabId: string,
      path: string,
      opts: {
        sortBy: ExplorerSortBy;
        sortDir: ExplorerSortDir;
        showHidden: boolean;
        silent?: boolean;
        recordVisit?: boolean;
        selectAfterLoad?: string | null;
      },
    ): Promise<DirectoryListing | null> => {
      if (isNewTabLocation(path)) {
        setTabRecords((prev) => {
          const cur = prev[tabId];
          if (cur && cur.listing === null && !cur.loading && cur.error === null) return prev;
          return { ...prev, [tabId]: { listing: null, loading: false, error: null } };
        });
        void refreshHubRecentFiles(false);
        return null;
      }

      const gen = globalGenRef.current;
      const nextSeq = (tabSeqRef.current.get(tabId) ?? 0) + 1;
      tabSeqRef.current.set(tabId, nextSeq);

      const cacheKey = makeListingCacheKey(path, opts.showHidden, opts.sortBy, opts.sortDir);
      const cachedForPath = (cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined) ?? null;
      if (!opts.silent) {
        setTabRecords((prev) => {
          const seedListing = prev[tabId]?.listing ?? cachedForPath;
          return {
            ...prev,
            [tabId]: {
              listing: seedListing,
              loading: seedListing === null,
              error: null,
              fetchSeq: prev[tabId]?.fetchSeq,
            },
          };
        });
      }

      try {
        const tagId = getTagIdFromLocation(path);
        const res = tagId
          ? await (async () => {
              const taggedPaths: string[] = [];
              for (const [normPath, tagIds] of Object.entries(workspaceRef.current.fileTags)) {
                if (tagIds.includes(tagId)) taggedPaths.push(normPath);
              }
              const tagDef = workspaceRef.current.tagDefs.find((t) => t.id === tagId);
              const tagLabel = tagDef ? `Тег: ${tagDef.label}` : 'Тег';
              if (tauriEnv) {
                const taggedRes = await listTaggedEntries(
                  taggedPaths,
                  opts.sortBy,
                  opts.sortDir,
                  tagLabel,
                  opts.showHidden,
                );
                const tagUri = makeTagLocation(tagId);
                return {
                  ...taggedRes,
                  currentPath: tagUri,
                  breadcrumbs: [{ name: tagLabel, path: tagUri }],
                };
              }
              return getMockTaggedDirectoryListing(tagId, workspaceRef.current.fileTags, {
                sortBy: opts.sortBy,
                sortDir: opts.sortDir,
                showHidden: opts.showHidden,
                tagDefs: workspaceRef.current.tagDefs,
              });
            })()
          : tauriEnv
            ? await listDirectory(path, {
                sortBy: opts.sortBy,
                sortDir: opts.sortDir,
                showHidden: opts.showHidden,
              })
            : getMockDirectoryListing(path, {
                sortBy: opts.sortBy,
                sortDir: opts.sortDir,
                showHidden: opts.showHidden,
              });

        if (
          !mountedRef.current ||
          globalGenRef.current !== gen ||
          tabSeqRef.current.get(tabId) !== nextSeq
        ) {
          return null;
        }

        fetchCommitSeqRef.current += 1;
        const commitSeq = fetchCommitSeqRef.current;
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: { listing: res, loading: false, error: null, fetchSeq: commitSeq },
        }));
        cacheDirectoryListing(res, opts);
        const shouldRecordVisit = opts.recordVisit ?? !opts.silent;
        if (shouldRecordVisit && !isVirtualLocation(res.currentPath)) {
          trackFolderVisit(res.currentPath);
        }
        if (res.drives.length > 0 || res.quickRoots.length > 0) {
          setSidebarMeta({ drives: res.drives, quickRoots: res.quickRoots });
        }
        if (res.quickRoots.length > 0 && !workspaceRef.current.favoritesSeeded) {
          const seeded = seedUnifiedFavorites(workspaceRef.current, res.quickRoots);
          updateWorkspace((prev) => seedUnifiedFavorites(prev, res.quickRoots), false);
          commitSharedMutation({
            op: 'seedFavoritesIfUnseeded',
            favorites: seeded.favorites,
          });
        }

        // Sync canonical path & label back to tab if initial empty path resolved (e.g. Home)
        if (normalizeLocationKey(res.currentPath) !== normalizeLocationKey(path) || !path.trim()) {
          updateWorkspace(
            (prev) => {
              const resolvedSort = !path.trim()
                ? resolveFolderSortPref(prev.folderSortPrefs, res.currentPath)
                : null;
              return updateTabInPane(prev, pane, tabId, (t) => ({
                ...t,
                path: res.currentPath,
                label: deriveTabLabel(res.currentPath, prev.tagDefs),
                ...(resolvedSort
                  ? { sortBy: resolvedSort.sortBy, sortDir: resolvedSort.sortDir }
                  : {}),
                history:
                  t.history.entries.length === 0
                    ? { entries: [res.currentPath], index: 0 }
                    : t.history,
              }));
            },
            true,
          );
        }

        const pendingSel = pendingSelectByTabRef.current.get(tabId);
        const pendingMatchesDir =
          Boolean(pendingSel) &&
          (normalizeLocationKey(res.currentPath) === pendingSel!.dirKey ||
            normalizeLocationKey(path) === pendingSel!.dirKey);
        const effectiveSelect =
          opts.selectAfterLoad ?? (pendingMatchesDir ? pendingSel!.selectPath : null);
        if (effectiveSelect) {
          if (pendingMatchesDir) {
            pendingSelectByTabRef.current.delete(tabId);
          }
          const targetKey = normalizeLocationKey(effectiveSelect);
          const matched = res.entries.find((e) => normalizeLocationKey(e.path) === targetKey);
          const selPath = matched ? matched.path : effectiveSelect;
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, pane, tabId, (t) => ({
                ...t,
                selectedPaths: [selPath],
                anchorPath: selPath,
              })),
            false,
          );
          if (pane === 'left') {
            const wsNow = workspaceRef.current;
            const leftTabNow = getActiveTab(wsNow, 'left');
            if (leftTabNow.id === tabId && isTabInMillerMode(wsNow, leftTabNow)) {
              const resKey = normalizeLocationKey(res.currentPath);
              if (resKey) {
                setMillerRecords((prev) => ({
                  ...prev,
                  [resKey]: { listing: res, loading: false, error: null },
                }));
              }
              setMillerTrail((prev) => {
                const base =
                  prev.columnPaths.length > 0 &&
                  normalizeLocationKey(prev.columnPaths[0]) === resKey
                    ? prev
                    : createMillerTrail(res.currentPath);
                const colIdx = base.columnPaths.findIndex(
                  (p) => normalizeLocationKey(p) === resKey,
                );
                const targetCol = colIdx >= 0 ? colIdx : 0;
                return matched?.isDir
                  ? millerSelectDirectory(base, targetCol, selPath)
                  : millerSelectFile(base, targetCol, selPath);
              });
            }
          }
          scrollSeqRef.current += 1;
          setPendingScroll({ tabId, path: selPath, seq: scrollSeqRef.current });
        } else if (opts.silent) {
          // Preserve surviving selection across live watcher refreshes without resetting scrollTop
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, pane, tabId, (t) => {
                if (t.selectedPaths.length === 0) return t;
                const reconciled = reconcileSelectionAfterRefresh(
                  t.selectedPaths,
                  t.anchorPath,
                  res.entries,
                );
                if (
                  reconciled.selectedPaths.length === t.selectedPaths.length &&
                  reconciled.anchorPath === t.anchorPath &&
                  reconciled.selectedPaths.every((p, idx) => p === t.selectedPaths[idx])
                ) {
                  return t;
                }
                return {
                  ...t,
                  selectedPaths: reconciled.selectedPaths,
                  anchorPath: reconciled.anchorPath,
                };
              }),
            false,
          );
        }

        return res;
      } catch (err) {
        if (
          !mountedRef.current ||
          globalGenRef.current !== gen ||
          tabSeqRef.current.get(tabId) !== nextSeq
        ) {
          return null;
        }
        const msg = formatIpcError(err);
        fetchCommitSeqRef.current += 1;
        const errCommitSeq = fetchCommitSeqRef.current;
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: { listing: null, loading: false, error: msg, fetchSeq: errCommitSeq },
        }));
        if (tauriEnv && sidebarMetaRef.current.drives.length === 0 && path.trim().length > 0) {
          void listDirectory('', { sortBy: 'name', sortDir: 'asc', showHidden: false })
            .then((homeRes) => {
              if (mountedRef.current && sidebarMetaRef.current.drives.length === 0) {
                setSidebarMeta({ drives: homeRes.drives, quickRoots: homeRes.quickRoots });
              }
            })
            .catch(() => {});
        }
        showToast(msg);
        return null;
      }
    },
    [
      tauriEnv,
      updateWorkspace,
      showToast,
      makeListingCacheKey,
      cacheDirectoryListing,
      trackFolderVisit,
      refreshHubRecentFiles,
    ],
  );

  const settleHandoffTx = useCallback(
    (reqId: string, ok: boolean) => {
      pendingHandoffTxsRef.current.delete(reqId);
      if (tauriEnv) {
        void ackExplorerHandoff(reqId, ok).catch(() => {});
      }
    },
    [tauriEnv],
  );

  const rejectAllPendingHandoffTxs = useCallback(() => {
    if (pendingHandoffTxsRef.current.size === 0) return;
    const ids = Array.from(pendingHandoffTxsRef.current.keys());
    pendingHandoffTxsRef.current.clear();
    if (tauriEnv) {
      for (const reqId of ids) {
        void ackExplorerHandoff(reqId, false).catch(() => {});
      }
    }
  }, [tauriEnv]);

  // Consume open-location handoffs with strict requestId deduplication, tab-cap rejection (H1),
  // single-fetch coordination without self-cancellation (H2), and commit-time ACK verification (H3).
  const handleOpenLocationHandoff = useCallback(
    (handoff: OpenLocationHandoff) => {
      const reqId =
        typeof handoff.requestId === 'string' && handoff.requestId.trim()
          ? handoff.requestId.trim()
          : null;
      const sig = `${normalizeLocationKey(handoff.path)}|${normalizeLocationKey(handoff.selectFile)}`;
      const now = Date.now();
      if (reqId) {
        if (handledHandoffRequestIdsRef.current.includes(reqId)) {
          return;
        }
        handledHandoffRequestIdsRef.current.push(reqId);
        if (handledHandoffRequestIdsRef.current.length > 64) {
          handledHandoffRequestIdsRef.current.shift();
        }
      } else if (
        lastHandoffSigRef.current &&
        lastHandoffSigRef.current.sig === sig &&
        now - lastHandoffSigRef.current.at < 350
      ) {
        return;
      }
      lastHandoffSigRef.current = { sig, at: now };

      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setPathEditing(false);
      contextExtrasSeqRef.current += 1;
      setContextMenu(null);
      setRenameState(null);
      setPropertiesPaths(null);
      quickLookSeqRef.current += 1;
      quickLookTokenRef.current = null;
      if (tauriEnv) {
        void quicklookClose().catch(() => {});
      } else {
        mockQuickLookClose();
      }
      setQuickLookEntry(null);
      setQuickLookSession(null);
      setQuickLookLoading(false);
      setQuickLookError(null);
      cancelSearchForNavRef.current();

      const prevWs = workspaceRef.current;
      const applied = applyOpenLocationHandoff(
        prevWs,
        handoff.path,
        handoff.selectFile ?? null,
      );
      const isInterceptTx = Boolean(reqId && reqId.startsWith('intercept-'));
      if (!applied.applied) {
        // Tab cap reached or invalid target -> immediately fail transaction so native Explorer stays open.
        if (isInterceptTx && reqId) {
          settleHandoffTx(reqId, false);
        }
        return;
      }

      const prevActiveInPane = getActiveTab(prevWs, applied.pane);
      const prevLoadKey = `${prevActiveInPane.id}|${prevActiveInPane.path}|${prevActiveInPane.sortBy}|${prevActiveInPane.sortDir}|${prevWs.showHidden}`;

      const targetTab = getActiveTab(applied.state, applied.pane);
      const targetDirKey = normalizeLocationKey(targetTab.path);
      const nextLoadKey = `${targetTab.id}|${targetTab.path}|${targetTab.sortBy}|${targetTab.sortDir}|${applied.state.showHidden}`;
      const nextPendingSel = resolvePendingSelectAfterHandoff(
        pendingSelectByTabRef.current.get(applied.tabId),
        targetDirKey,
        applied.selectPath,
        now,
      );
      if (nextPendingSel) {
        pendingSelectByTabRef.current.set(applied.tabId, nextPendingSel);
      } else {
        pendingSelectByTabRef.current.delete(applied.tabId);
      }
      const effectiveSelectPath = nextPendingSel?.selectPath ?? applied.selectPath;
      // Preserve an active same-dir reveal target within the 1500ms grace window when a fallback
      // null handoff arrives immediately after a selectFile reveal.
      const resolvedState =
        effectiveSelectPath && !applied.selectPath
          ? updateTabInPane(applied.state, applied.pane, applied.tabId, (t) => ({
              ...t,
              selectedPaths: [effectiveSelectPath],
              anchorPath: effectiveSelectPath,
            }))
          : applied.state;

      workspaceRef.current = resolvedState;
      setWorkspace(resolvedState);
      scheduleSessionSave();

      if (applied.pane === 'left') {
        const cachedMillerEntries = millerRecordsRef.current[targetDirKey]?.listing?.entries ?? null;
        setMillerTrail((prev) => {
          const synced = syncMillerTrailToPath(prev, targetTab.path);
          if (!effectiveSelectPath) return synced;
          const matchedEntry = cachedMillerEntries?.find(
            (e) => normalizeLocationKey(e.path) === normalizeLocationKey(effectiveSelectPath),
          );
          if (!matchedEntry) return synced;
          const colIdx = Math.max(0, synced.columnPaths.length - 1);
          return matchedEntry.isDir
            ? millerSelectDirectory(synced, colIdx, matchedEntry.path)
            : millerSelectFile(synced, colIdx, matchedEntry.path);
        });
      }

      const isTargetNewTab = isNewTabLocation(targetTab.path);
      if (isInterceptTx && reqId) {
        pendingHandoffTxsRef.current.set(reqId, {
          requestId: reqId,
          pane: applied.pane,
          tabId: applied.tabId,
          expectedDirKey: targetDirKey,
          isNewTab: isTargetNewTab,
          selectPath: effectiveSelectPath,
          // Use the monotonic commit counter so any earlier fetch already queued into React state
          // (not yet painted) cannot satisfy `fetchSeq > afterFetchSeq` ahead of our fresh fetch.
          afterFetchSeq: fetchCommitSeqRef.current,
        });
        setHandoffTxTick((n) => n + 1);
      }

      // Only trigger a direct fetch when the active-tab effect will NOT run (same active tab/path/sort
      // while window visibility is ALREADY committed in React state); otherwise the single active-tab
      // effect owns the fetch and consumes `pendingSelectByTabRef` without self-cancellation.
      const windowAlreadyCommittedVisible = !tauriEnv || committedVisibleRef.current;
      if (prevLoadKey === nextLoadKey && windowAlreadyCommittedVisible) {
        void fetchListingForTab(applied.pane, applied.tabId, targetTab.path, {
          sortBy: targetTab.sortBy,
          sortDir: targetTab.sortDir,
          showHidden: applied.state.showHidden,
          selectAfterLoad: effectiveSelectPath,
        });
      }
    },
    [tauriEnv, fetchListingForTab, scheduleSessionSave, settleHandoffTx],
  );

  // Single serialized FIFO queue drainer (drains all <= 16 coordinator slots in strict FIFO order).
  const checkPendingHandoff = useCallback(async (): Promise<boolean> => {
    if (!tauriEnv) return false;
    if (drainingHandoffsRef.current) {
      drainAgainRef.current = true;
      return drainingHandoffsRef.current;
    }
    const runDrain = (async (): Promise<boolean> => {
      let consumedAny = false;
      try {
        do {
          drainAgainRef.current = false;
          for (let i = 0; i < 32; i += 1) {
            const pending = await consumePendingHandoff(windowLabel);
            if (!pending) break;
            if (pending.kind === 'open_location') {
              handleOpenLocationHandoff(pending);
              consumedAny = true;
            }
          }
        } while (drainAgainRef.current && mountedRef.current);
      } catch {
        // ignore outside Tauri
      } finally {
        drainingHandoffsRef.current = null;
      }
      return consumedAny;
    })();
    drainingHandoffsRef.current = runDrain;
    return runDrain;
  }, [tauriEnv, windowLabel, handleOpenLocationHandoff]);

  // Initial config hydration & Tauri listeners
  useEffect(() => {
    mountedRef.current = true;
    let active = true;
    let sawLiveVisEvent = false;
    const unlisteners: Array<() => void> = [];

    const boot = async () => {
      if (tauriEnv) {
        let initialWs = workspaceRef.current;
        try {
          const cfg = await ipc<TestBarConfig>('get_config');
          if (!active) return;
          if (typeof cfg?.revision === 'number') {
            lastAppliedConfigRevRef.current = Math.max(lastAppliedConfigRevRef.current, cfg.revision);
          }
          const restoreTabs = Boolean(cfg?.explorer?.restoreTabsOnOpen);
          restoreTabsOnOpenRef.current = restoreTabs;
          initialWs = hydrateWorkspaceFromConfig(cfg?.explorer ?? null, '');
          if (isSecondaryWindow || !restoreTabs) {
            initialWs = resetWorkspaceTabsOnClose(initialWs, VIRTUAL_NEWTAB_URI);
          }
          workspaceRef.current = initialWs;
          setWorkspace(initialWs);
        } catch {
          // fall back to empty default workspace (resolves Home)
        }
        if (!active) return;
        setHydrated(true);

        const register = async <T,>(ev: string, fn: (p: T) => void) => {
          const unlisten = await onEvent<T>(ev, fn);
          if (!active) {
            unlisten();
          } else {
            unlisteners.push(unlisten);
          }
        };

        // Keep shared Explorer state (tags, fileTags, favorites) in sync across multiple windows
        // by always tracking the highest config revision and applying it once in-flight writes settle.
        await register<TestBarConfig>('config-updated', (cfg) => {
          if (sharedMutationInFlightRef.current > 0) {
            recordCandidateSharedConfig(cfg);
            return;
          }
          applySharedConfigSnapshot(cfg);
        });

        // Register all listeners BEFORE querying current visibility / pending handoffs so
        // no early Win+E or open_location event can be lost in a startup registration gap.
        await register<ShellWindowState>('shell-window-state', (payload) => {
          if (payload?.label === windowLabel) {
            sawLiveVisEvent = true;
            setWinState(payload);
            visibleRef.current = payload.visible;
          }
        });

        await register<OpenLocationHandoff>('explorer-open-location', (payload) => {
          if (payload?.kind === 'open_location' && payload.path) {
            // Always drain the FIFO queue FIRST so older queued handoffs run before newer events.
            // If payload was already consumed from the queue, requestId dedup makes the call a no-op.
            void checkPendingHandoff().then(() => {
              if (mountedRef.current) {
                handleOpenLocationHandoff(payload);
              }
            });
          }
        });

        await register<ExplorerFsChangedEvent>('explorer-fs-changed', (payload) => {
          if (payload && Array.isArray(payload.paths) && payload.paths.length > 0) {
            handleFsChangedRef.current(payload);
          }
        });

        await register<ExplorerSearchBatchEvent>('explorer-search-batch', (batch) => {
          if (!batch || batch.searchId !== activeSearchIdRef.current) return;
          setSubSearch((prev) => {
            if (prev.searchId !== batch.searchId) return prev;
            const merged =
              batch.matches.length > 0 ? [...prev.matches, ...batch.matches] : prev.matches;
            return {
              ...prev,
              active: !batch.done,
              matches: merged,
              totalMatched: batch.totalMatched,
              scannedCount: batch.scannedCount,
              truncated: batch.truncated,
              error: batch.error,
            };
          });
        });

        await register<FolderSizeUpdate>('explorer-folder-size', (update) => {
          if (!update?.path) return;
          const key = normalizeLocationKey(update.path);
          setFolderSizeMap((prev) => ({ ...prev, [key]: update }));
          if (update.requestId === activeInspectorFolderReqIdRef.current && update.done) {
            setInspectorFolderSizeComputing(false);
            activeInspectorFolderReqIdRef.current = null;
          }
          if (update.requestId === activeSelectedFolderReqIdRef.current && update.done) {
            pendingSelectedFolderKeysRef.current.delete(key);
            if (pendingSelectedFolderKeysRef.current.size === 0) {
              setSelectedFolderSizesComputing(false);
              activeSelectedFolderReqIdRef.current = null;
            }
          }
          if (update.requestId === propsFolderReqIdRef.current && update.done) {
            setPropertiesFolderSizeComputing(false);
            propsFolderReqIdRef.current = null;
          }
        });

        await register<TransferProgressEvent>('explorer-transfer-progress', (payload) => {
          if (payload?.jobId) {
            handleTransferEventRef.current(payload);
          }
        });

        try {
          const unlistenDrop = await getCurrentWebviewWindow().onDragDropEvent((event) => {
            const p = event.payload;
            if (p.type === 'enter') {
              handleOsDragDropRef.current({ type: 'enter', paths: p.paths, position: p.position });
            } else if (p.type === 'over') {
              handleOsDragDropRef.current({ type: 'over', position: p.position });
            } else if (p.type === 'drop') {
              handleOsDragDropRef.current({ type: 'drop', paths: p.paths, position: p.position });
            } else {
              handleOsDragDropRef.current({ type: 'leave' });
            }
          });
          if (!active) {
            unlistenDrop();
          } else {
            unlisteners.push(unlistenDrop);
          }
        } catch {
          // ignore outside Tauri webview
        }

        await register<WindowVisibilityEvent>('window-visibility', (payload) => {
          if (!shouldApplyWindowVisibility(windowLabel, payload)) return;
          sawLiveVisEvent = true;
          visibleRef.current = payload.visible;
          setWinState((prev) => ({
            ...prev,
            visible: payload.visible,
            idleSuspended: !payload.visible,
          }));
          if (!payload.visible) {
            // Hidden-window idle suspension (AD-9 §5): cancel async timers, workers, & flush session
            rejectAllPendingHandoffTxs();
            for (const timer of closingTabTimersRef.current.values()) {
              window.clearTimeout(timer);
            }
            closingTabTimersRef.current.clear();
            setClosingTabGhosts([]);
            globalGenRef.current += 1;
            lastWatchedKeyRef.current = '';
            cancelActiveSubSearchRef.current(true);
            setFilter(DEFAULT_EXPLORER_FILTER);
            activeSearchIdRef.current = null;
            activeShaReqIdRef.current = null;
            activeInspectorFolderReqIdRef.current = null;
            propsShaReqIdRef.current = null;
            propsFolderReqIdRef.current = null;
            if (searchDebounceRef.current !== null) {
              window.clearTimeout(searchDebounceRef.current);
              searchDebounceRef.current = null;
            }
            if (mockSearchTimerRef.current !== null) {
              window.clearTimeout(mockSearchTimerRef.current);
              mockSearchTimerRef.current = null;
            }
            if (propsMockShaTimerRef.current !== null) {
              window.clearTimeout(propsMockShaTimerRef.current);
              propsMockShaTimerRef.current = null;
            }
            if (propsMockFolderTimerRef.current !== null) {
              window.clearTimeout(propsMockFolderTimerRef.current);
              propsMockFolderTimerRef.current = null;
            }
            cancelAllThumbnailTimers();
            resetTabsForCloseIfNeeded();
            flushSessionSave();
            setCrumbDropdown(null);
            setMoreMenuPos(null);
            setFilterPopoverPos(null);
            setCreateMenuPos(null);
            setViewModeMenuPos(null);
            setTabCtxMenu(null);
            setDriveCtxMenu(null);
            setSystemCtxMenu(null);
            setTagCtxMenu(null);
            setTagEditorPopover(null);
            setEmptyTrashConfirmOpen(false);
            if (typeAheadRef.current.timer !== null) {
              window.clearTimeout(typeAheadRef.current.timer);
              typeAheadRef.current.timer = null;
            }
            typeAheadRef.current.buffer = '';
            setTypeAheadQuery('');
            if (selectedFolderMockTimerRef.current !== null) {
              window.clearTimeout(selectedFolderMockTimerRef.current);
              selectedFolderMockTimerRef.current = null;
            }
            activeSelectedFolderReqIdRef.current = null;
            setSelectedFolderSizesComputing(false);
            contextExtrasSeqRef.current += 1;
            setContextMenu(null);
            quickLookSeqRef.current += 1;
            quickLookTokenRef.current = null;
            if (!tauriEnv) mockQuickLookClose();
            setQuickLookEntry(null);
            setQuickLookSession(null);
            setQuickLookLoading(false);
            setQuickLookError(null);
            setRenameState(null);
            setPropertiesPaths(null);
            setOsDragActive(false);
            setOsDropTarget(null);
            setPathEditing(false);
            setSha256Computing(false);
            setInspectorFolderSizeComputing(false);
            setPropertiesShaComputing(false);
            setPropertiesFolderSizeComputing(false);
          } else {
            lastWatchedKeyRef.current = '';
            syncClipboardRef.current();
            void (async () => {
              const recentHandoff =
                lastHandoffSigRef.current !== null &&
                Date.now() - lastHandoffSigRef.current.at < 800;
              const consumed = await checkPendingHandoff();
              const hasPendingSelection = pendingSelectByTabRef.current.size > 0;
              if (!consumed && !recentHandoff && !hasPendingSelection) {
                const wsNow = workspaceRef.current;
                const left = getActiveTab(wsNow, 'left');
                const leftPrev = tabRecordsRef.current[left.id]?.listing ?? null;
                void fetchListingForTab('left', left.id, left.path, {
                  sortBy: left.sortBy,
                  sortDir: left.sortDir,
                  showHidden: wsNow.showHidden,
                  silent: Boolean(
                    leftPrev &&
                      normalizeLocationKey(leftPrev.currentPath) ===
                        normalizeLocationKey(left.path),
                  ),
                  recordVisit: false,
                });
                if (wsNow.dualPane && wsNow.right.tabs.length > 0) {
                  const right = getActiveTab(wsNow, 'right');
                  const rightPrev = tabRecordsRef.current[right.id]?.listing ?? null;
                  void fetchListingForTab('right', right.id, right.path, {
                    sortBy: right.sortBy,
                    sortDir: right.sortDir,
                    showHidden: wsNow.showHidden,
                    silent: Boolean(
                      rightPrev &&
                        normalizeLocationKey(rightPrev.currentPath) ===
                          normalizeLocationKey(right.path),
                    ),
                    recordVisit: false,
                  });
                }
              }
            })();
          }
        });

        if (!active) return;

        // Reconcile state immediately after listener registration
        const ws = await getShellWindowState(windowLabel).catch(() => null);
        if (!active) return;
        if (ws && !sawLiveVisEvent) {
          setWinState(ws);
          visibleRef.current = ws.visible;
        } else if (ws) {
          setWinState((prev) => ({
            ...prev,
            maximized: ws.maximized,
            alwaysOnTop: ws.alwaysOnTop,
          }));
        }

        const hadHandoff = await checkPendingHandoff();
        if (!active) return;
        const isNowVisible = visibleRef.current || Boolean(ws?.visible);
        if (!hadHandoff && isNowVisible) {
          const wsNow = workspaceRef.current;
          const left = getActiveTab(wsNow, 'left');
          void fetchListingForTab('left', left.id, left.path, {
            sortBy: left.sortBy,
            sortDir: left.sortDir,
            showHidden: wsNow.showHidden,
          });
          if (wsNow.dualPane && wsNow.right.tabs.length > 0) {
            const right = getActiveTab(wsNow, 'right');
            void fetchListingForTab('right', right.id, right.path, {
              sortBy: right.sortBy,
              sortDir: right.sortDir,
              showHidden: wsNow.showHidden,
            });
          }
        }
      } else {
        // Browser preview mode: load mock default directory immediately
        const left = getActiveTab(workspaceRef.current, 'left');
        void fetchListingForTab('left', left.id, left.path, {
          sortBy: left.sortBy,
          sortDir: left.sortDir,
          showHidden: workspaceRef.current.showHidden,
        });
      }
    };

    void boot();

    const onBeforeUnload = () => flushSessionSave();
    const onWindowFocus = () => syncClipboardRef.current();
    window.addEventListener('beforeunload', onBeforeUnload);
    window.addEventListener('focus', onWindowFocus);

    return () => {
      active = false;
      mountedRef.current = false;
      cancelAllThumbnailTimers();
      if (searchDebounceRef.current !== null) window.clearTimeout(searchDebounceRef.current);
      if (mockSearchTimerRef.current !== null) window.clearTimeout(mockSearchTimerRef.current);
      if (mockShaTimerRef.current !== null) window.clearTimeout(mockShaTimerRef.current);
      if (mockFolderTimerRef.current !== null) window.clearTimeout(mockFolderTimerRef.current);
      if (selectedFolderMockTimerRef.current !== null) {
        window.clearTimeout(selectedFolderMockTimerRef.current);
      }
      if (typeAheadRef.current.timer !== null) {
        window.clearTimeout(typeAheadRef.current.timer);
      }
      if (propsMockShaTimerRef.current !== null) window.clearTimeout(propsMockShaTimerRef.current);
      if (propsMockFolderTimerRef.current !== null) window.clearTimeout(propsMockFolderTimerRef.current);
      for (const timer of transferDismissTimersRef.current.values()) {
        window.clearTimeout(timer);
      }
      transferDismissTimersRef.current.clear();
      for (const timer of closingTabTimersRef.current.values()) {
        window.clearTimeout(timer);
      }
      closingTabTimersRef.current.clear();
      rejectAllPendingHandoffTxs();
      if (tauriEnv) {
        void explorerSetWatchedPaths([]).catch(() => {});
        void explorerCancelSearch().catch(() => {});
        void explorerCancelFolderSizes().catch(() => {});
        void fsCancelSha256().catch(() => {});
      }
      flushSessionSave();
      window.removeEventListener('beforeunload', onBeforeUnload);
      window.removeEventListener('focus', onWindowFocus);
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      for (const fn of unlisteners) fn();
    };
  }, [
    tauriEnv,
    checkPendingHandoff,
    handleOpenLocationHandoff,
    fetchListingForTab,
    cancelAllThumbnailTimers,
    resetTabsForCloseIfNeeded,
    flushSessionSave,
    rejectAllPendingHandoffTxs,
  ]);

  // Commit-time transactional handoff ACK evaluator (H2/H3): settles each pending request strictly
  // AFTER React commits the active target tab, visibility, fresh listing, and requested selection.
  useEffect(() => {
    if (!hydrated || pendingHandoffTxsRef.current.size === 0) return;
    const isWindowVisible = !tauriEnv || winState.visible;
    const entries = Array.from(pendingHandoffTxsRef.current.entries());
    for (const [reqId, tx] of entries) {
      const verdict = evaluateExplorerHandoffTx(
        tx,
        workspace,
        tabRecords[tx.tabId],
        isWindowVisible,
      );
      if (verdict === 'ack_ok') {
        settleHandoffTx(reqId, true);
      } else if (verdict === 'ack_fail') {
        settleHandoffTx(reqId, false);
      }
    }
  }, [workspace, tabRecords, winState.visible, hydrated, tauriEnv, handoffTxTick, settleHandoffTx]);

  // Ensure active visible tab(s) always have loaded listings when switching tabs/sort/hidden/dual-pane
  const lastRecordedNavRef = useRef<{ left: string; right: string }>({ left: '', right: '' });
  const leftLoadKey = `${leftActiveTab.id}|${leftActiveTab.path}|${leftActiveTab.sortBy}|${leftActiveTab.sortDir}|${workspace.showHidden}`;
  const rightLoadKey = rightActiveTab
    ? `${rightActiveTab.id}|${rightActiveTab.path}|${rightActiveTab.sortBy}|${rightActiveTab.sortDir}|${workspace.showHidden}`
    : '';

  useEffect(() => {
    if (!hydrated || (tauriEnv && !winState.visible)) return;
    if (isNewTabLocation(leftActiveTab.path)) {
      lastRecordedNavRef.current.left = `${leftActiveTab.id}|${VIRTUAL_NEWTAB_URI}`;
      setTabRecords((prev) => {
        const cur = prev[leftActiveTab.id];
        if (cur && cur.listing === null && !cur.loading && cur.error === null) return prev;
        return { ...prev, [leftActiveTab.id]: { listing: null, loading: false, error: null } };
      });
      void refreshHubRecentFiles(false);
      return;
    }
    const leftNavSig = `${leftActiveTab.id}|${normalizeLocationKey(leftActiveTab.path)}`;
    const shouldRecordLeftVisit = lastRecordedNavRef.current.left !== leftNavSig;
    if (shouldRecordLeftVisit) {
      lastRecordedNavRef.current.left = leftNavSig;
    }
    const prevListing = tabRecordsRef.current[leftActiveTab.id]?.listing ?? null;
    const leftCacheKey = makeListingCacheKey(
      leftActiveTab.path,
      workspace.showHidden,
      leftActiveTab.sortBy,
      leftActiveTab.sortDir,
    );
    const cachedListing = (leftCacheKey ? dirListingCacheRef.current.get(leftCacheKey) : undefined) ?? null;
    if (cachedListing) {
      setTabRecords((prev) => ({
        ...prev,
        [leftActiveTab.id]: {
          listing: cachedListing,
          loading: false,
          error: null,
          fetchSeq: prev[leftActiveTab.id]?.fetchSeq,
        },
      }));
    }
    void fetchListingForTab('left', leftActiveTab.id, leftActiveTab.path, {
      sortBy: leftActiveTab.sortBy,
      sortDir: leftActiveTab.sortDir,
      showHidden: workspace.showHidden,
      silent: Boolean(
        cachedListing ||
          (prevListing &&
            normalizeLocationKey(prevListing.currentPath) ===
              normalizeLocationKey(leftActiveTab.path)),
      ),
      recordVisit: shouldRecordLeftVisit,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [leftLoadKey, hydrated, tauriEnv, winState.visible]);

  useEffect(() => {
    if (!hydrated || !rightActiveTab || (tauriEnv && !winState.visible)) return;
    if (isNewTabLocation(rightActiveTab.path)) {
      lastRecordedNavRef.current.right = `${rightActiveTab.id}|${VIRTUAL_NEWTAB_URI}`;
      setTabRecords((prev) => {
        const cur = prev[rightActiveTab.id];
        if (cur && cur.listing === null && !cur.loading && cur.error === null) return prev;
        return { ...prev, [rightActiveTab.id]: { listing: null, loading: false, error: null } };
      });
      void refreshHubRecentFiles(false);
      return;
    }
    const rightNavSig = `${rightActiveTab.id}|${normalizeLocationKey(rightActiveTab.path)}`;
    const shouldRecordRightVisit = lastRecordedNavRef.current.right !== rightNavSig;
    if (shouldRecordRightVisit) {
      lastRecordedNavRef.current.right = rightNavSig;
    }
    const prevListing = tabRecordsRef.current[rightActiveTab.id]?.listing ?? null;
    const rightCacheKey = makeListingCacheKey(
      rightActiveTab.path,
      workspace.showHidden,
      rightActiveTab.sortBy,
      rightActiveTab.sortDir,
    );
    const cachedListing = (rightCacheKey ? dirListingCacheRef.current.get(rightCacheKey) : undefined) ?? null;
    if (cachedListing) {
      setTabRecords((prev) => ({
        ...prev,
        [rightActiveTab.id]: {
          listing: cachedListing,
          loading: false,
          error: null,
          fetchSeq: prev[rightActiveTab.id]?.fetchSeq,
        },
      }));
    }
    void fetchListingForTab('right', rightActiveTab.id, rightActiveTab.path, {
      sortBy: rightActiveTab.sortBy,
      sortDir: rightActiveTab.sortDir,
      showHidden: workspace.showHidden,
      silent: Boolean(
        cachedListing ||
          (prevListing &&
            normalizeLocationKey(prevListing.currentPath) ===
              normalizeLocationKey(rightActiveTab.path)),
      ),
      recordVisit: shouldRecordRightVisit,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rightLoadKey, hydrated, tauriEnv, winState.visible]);

  // Debounced batched shell thumbnail loader sharing Rust's THUMBNAIL_CACHE
  const handleVisibleEntriesChange = useCallback(
    (
      paneId: ExplorerPaneId,
      tabId: string,
      dirPath: string,
      thumbSize: number,
      visibleEntries: FileEntry[],
    ) => {
      if (!tauriEnv || !visibleRef.current || visibleEntries.length === 0) return;

      const missing: FileEntry[] = [];
      const seen = new Set<string>();
      const cache = thumbLruRef.current;

      for (const entry of visibleEntries) {
        if (
          isVirtualLocation(entry.path) ||
          entry.isDir ||
          (!entry.hasPreview && entry.category !== 'app')
        ) {
          continue;
        }
        const key = makeThumbKey(entry, thumbSize);
        if (seen.has(key)) continue;
        seen.add(key);
        if (
          cache.get(key) !== undefined ||
          failedThumbsRef.current.has(key) ||
          inFlightThumbsRef.current.has(key)
        ) {
          continue;
        }
        missing.push(entry);
      }

      if (missing.length === 0) return;

      const timerKey = `${paneId}:${tabId}`;
      const existing = thumbTimersRef.current.get(timerKey);
      if (existing !== undefined) {
        window.clearTimeout(existing);
      }

      const genAtSchedule = globalGenRef.current;
      const timerId = window.setTimeout(() => {
        thumbTimersRef.current.delete(timerKey);
        const chunks = chunkList(missing, THUMB_BATCH_LIMIT);
        void (async () => {
          for (const chunk of chunks) {
            if (!mountedRef.current || !visibleRef.current || globalGenRef.current !== genAtSchedule) {
              return;
            }
            const curTab = getActiveTab(workspaceRef.current, paneId);
            if (curTab.id !== tabId || normalizeLocationKey(curTab.path) !== normalizeLocationKey(dirPath)) {
              return;
            }
            const keys = chunk.map((e) => makeThumbKey(e, thumbSize));
            keys.forEach((k) => inFlightThumbsRef.current.add(k));
            let batch: Record<string, string> = {};
            try {
              batch = (await getFileThumbnails(chunk.map((e) => e.path), thumbSize)) ?? {};
            } catch {
              batch = {};
            } finally {
              keys.forEach((k) => inFlightThumbsRef.current.delete(k));
            }
            if (!mountedRef.current || !visibleRef.current || globalGenRef.current !== genAtSchedule) {
              return;
            }
            let updated = 0;
            let failedAdded = false;
            for (const entry of chunk) {
              const key = makeThumbKey(entry, thumbSize);
              const uri = batch[entry.path];
              if (typeof uri === 'string' && uri.length > 0) {
                thumbLruRef.current.set(key, uri);
                updated += 1;
              } else {
                if (failedThumbsRef.current.size >= FAILED_THUMB_MAX) {
                  failedThumbsRef.current.clear();
                }
                if (!failedThumbsRef.current.has(key)) {
                  failedThumbsRef.current.add(key);
                  failedAdded = true;
                }
              }
            }
            if (updated > 0) {
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
            }
            if (failedAdded) {
              setFailedThumbKeys(new Set(failedThumbsRef.current));
            }
          }
        })();
      }, THUMB_DEBOUNCE_MS);

      thumbTimersRef.current.set(timerKey, timerId);
    },
    [tauriEnv],
  );

  const handleMillerVisibleEntries = useCallback(
    (dirPath: string, visibleEntries: FileEntry[]) => {
      if (!tauriEnv || !visibleRef.current || visibleEntries.length === 0) return;
      const missing: FileEntry[] = [];
      const seen = new Set<string>();
      const cache = thumbLruRef.current;
      for (const entry of visibleEntries) {
        if (
          isVirtualLocation(entry.path) ||
          entry.isDir ||
          (!entry.hasPreview && entry.category !== 'app')
        ) {
          continue;
        }
        const key = makeThumbKey(entry, 32);
        if (seen.has(key)) continue;
        seen.add(key);
        if (
          cache.get(key) !== undefined ||
          failedThumbsRef.current.has(key) ||
          inFlightThumbsRef.current.has(key)
        ) {
          continue;
        }
        missing.push(entry);
      }
      if (missing.length === 0) return;
      const timerKey = `miller:${normalizeLocationKey(dirPath)}`;
      const existing = thumbTimersRef.current.get(timerKey);
      if (existing !== undefined) window.clearTimeout(existing);
      const genAtSchedule = globalGenRef.current;
      const timerId = window.setTimeout(() => {
        thumbTimersRef.current.delete(timerKey);
        const chunks = chunkList(missing, THUMB_BATCH_LIMIT);
        void (async () => {
          for (const chunk of chunks) {
            if (!mountedRef.current || !visibleRef.current || globalGenRef.current !== genAtSchedule) {
              return;
            }
            const keys = chunk.map((e) => makeThumbKey(e, 32));
            keys.forEach((k) => inFlightThumbsRef.current.add(k));
            let batch: Record<string, string> = {};
            try {
              batch = (await getFileThumbnails(chunk.map((e) => e.path), 32)) ?? {};
            } catch {
              batch = {};
            } finally {
              keys.forEach((k) => inFlightThumbsRef.current.delete(k));
            }
            if (!mountedRef.current || !visibleRef.current || globalGenRef.current !== genAtSchedule) {
              return;
            }
            let updated = 0;
            let failedAdded = false;
            for (const entry of chunk) {
              const key = makeThumbKey(entry, 32);
              const uri = batch[entry.path];
              if (typeof uri === 'string' && uri.length > 0) {
                thumbLruRef.current.set(key, uri);
                updated += 1;
              } else {
                if (failedThumbsRef.current.size >= FAILED_THUMB_MAX) {
                  failedThumbsRef.current.clear();
                }
                if (!failedThumbsRef.current.has(key)) {
                  failedThumbsRef.current.add(key);
                  failedAdded = true;
                }
              }
            }
            if (updated > 0) {
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
            }
            if (failedAdded) {
              setFailedThumbKeys(new Set(failedThumbsRef.current));
            }
          }
        })();
      }, THUMB_DEBOUNCE_MS);
      thumbTimersRef.current.set(timerKey, timerId);
    },
    [tauriEnv],
  );

  // Miller Columns fetching & trail synchronization
  const fetchMillerColumn = useCallback(
    async (
      dirPath: string,
      opts: {
        sortBy: ExplorerSortBy;
        sortDir: ExplorerSortDir;
        showHidden: boolean;
        silent?: boolean;
      },
    ) => {
      const key = normalizeLocationKey(dirPath);
      if (!key) return;
      const gen = globalGenRef.current;
      const nextSeq = (millerSeqRef.current.get(key) ?? 0) + 1;
      millerSeqRef.current.set(key, nextSeq);

      if (!opts.silent) {
        setMillerRecords((prev) => ({
          ...prev,
          [key]: { listing: prev[key]?.listing ?? null, loading: true, error: null },
        }));
      }
      try {
        const res = tauriEnv
          ? await listDirectory(dirPath, {
              sortBy: opts.sortBy,
              sortDir: opts.sortDir,
              showHidden: opts.showHidden,
            })
          : getMockDirectoryListing(dirPath, {
              sortBy: opts.sortBy,
              sortDir: opts.sortDir,
              showHidden: opts.showHidden,
            });
        if (
          !mountedRef.current ||
          globalGenRef.current !== gen ||
          millerSeqRef.current.get(key) !== nextSeq
        ) {
          return;
        }
        setMillerRecords((prev) => ({
          ...prev,
          [key]: { listing: res, loading: false, error: null },
        }));
        // Reconcile Miller trail so deleted child columns or focused leaves never linger after live refreshes
        setMillerTrail((prev) => {
          const colIdx = prev.columnPaths.findIndex((p) => normalizeLocationKey(p) === key);
          if (colIdx < 0) return prev;
          const entryKeys = new Set(res.entries.map((e) => normalizeLocationKey(e.path)));
          let nextCols = prev.columnPaths;
          let nextSelected = { ...prev.selectedByCol };
          let nextActive = prev.activeColIndex;
          let nextFocused = prev.focusedEntryPath;
          let nextFocusedIsFile = prev.focusedIsFile;
          let changed = false;

          if (colIdx + 1 < nextCols.length) {
            const childKey = normalizeLocationKey(nextCols[colIdx + 1]);
            if (!entryKeys.has(childKey)) {
              nextCols = nextCols.slice(0, colIdx + 1);
              for (const kStr of Object.keys(nextSelected)) {
                if (Number(kStr) >= colIdx) delete nextSelected[Number(kStr)];
              }
              nextActive = Math.min(nextActive, nextCols.length - 1);
              if (nextFocused && isPathWithinDir(normalizeLocationKey(nextFocused), childKey)) {
                nextFocused = null;
                nextFocusedIsFile = false;
              }
              changed = true;
            }
          }

          const selAtCol = nextSelected[colIdx];
          if (selAtCol && !entryKeys.has(normalizeLocationKey(selAtCol))) {
            delete nextSelected[colIdx];
            if (
              nextFocused &&
              normalizeLocationKey(nextFocused) === normalizeLocationKey(selAtCol)
            ) {
              nextFocused = null;
              nextFocusedIsFile = false;
            }
            changed = true;
          }

          if (!changed) return prev;
          return {
            columnPaths: nextCols,
            activeColIndex: nextActive,
            selectedByCol: nextSelected,
            focusedEntryPath: nextFocused,
            focusedIsFile: nextFocusedIsFile,
          };
        });
      } catch (err) {
        if (
          !mountedRef.current ||
          globalGenRef.current !== gen ||
          millerSeqRef.current.get(key) !== nextSeq
        ) {
          return;
        }
        const msg = formatIpcError(err);
        setMillerRecords((prev) => ({
          ...prev,
          [key]: { listing: null, loading: false, error: msg },
        }));
      }
    },
    [tauriEnv],
  );

  // Sync Miller trail whenever active left tab path changes or switching into Columns view
  useEffect(() => {
    if (!leftActiveTab.path || !isMillerView) return;
    setMillerTrail((prev) => {
      const targetKey = normalizeLocationKey(leftActiveTab.path);
      if (
        prev.columnPaths.length > 0 &&
        normalizeLocationKey(prev.columnPaths[0]) === targetKey
      ) {
        return prev;
      }
      return syncMillerTrailToPath(prev, leftActiveTab.path);
    });
  }, [leftActiveTab.path, isMillerView]);

  const millerColsSig = millerTrail.columnPaths.map(normalizeLocationKey).join('|');
  useEffect(() => {
    if (!hydrated || !isMillerView || isSubfolderSearchMode || (tauriEnv && !winState.visible)) {
      return;
    }
    const cols = millerTrailRef.current.columnPaths;
    for (const colPath of cols) {
      if (!colPath) continue;
      const key = normalizeLocationKey(colPath);
      const existing = millerRecordsRef.current[key];
      void fetchMillerColumn(colPath, {
        sortBy: leftActiveTab.sortBy,
        sortDir: leftActiveTab.sortDir,
        showHidden: workspace.showHidden,
        silent: Boolean(existing?.listing),
      });
    }
  }, [
    hydrated,
    isMillerView,
    isSubfolderSearchMode,
    tauriEnv,
    winState.visible,
    millerColsSig,
    leftActiveTab.sortBy,
    leftActiveTab.sortDir,
    workspace.showHidden,
    fetchMillerColumn,
  ]);

  // Visible-path-scoped live filesystem watcher (AD-9 §5: 0 paths when hidden)
  const watchedPaths = useMemo(
    () =>
      tauriEnv && !winState.visible
        ? []
        : collectVisibleWatchedPaths(
            workspace,
            isMillerView && !isSubfolderSearchMode ? millerTrail : null,
          ),
    [
      tauriEnv,
      winState.visible,
      workspace,
      isMillerView,
      isSubfolderSearchMode,
      millerTrail,
    ],
  );
  const watchedPathsKey = watchedPaths.join('|');

  useEffect(() => {
    if (!tauriEnv || !hydrated) return;
    if (watchedPathsKey === lastWatchedKeyRef.current) return;
    lastWatchedKeyRef.current = watchedPathsKey;
    void explorerSetWatchedPaths(watchedPaths).catch(() => {});
  }, [tauriEnv, hydrated, watchedPathsKey, watchedPaths]);

  // Live `explorer-fs-changed` handler: invalidate folder sizes + silently refresh visible views
  handleFsChangedRef.current = (ev: ExplorerFsChangedEvent) => {
    if (!visibleRef.current) return;
    const changedKeys = new Set(ev.paths.map(normalizeLocationKey).filter(Boolean));
    if (changedKeys.size === 0) return;

    // Evict cached folder sizes for mutated directories & their ancestors
    setFolderSizeMap((prev) => {
      let mutated = false;
      const next: Record<string, FolderSizeUpdate> = {};
      for (const [k, v] of Object.entries(prev)) {
        let invalidated = false;
        for (const ck of changedKeys) {
          if (isPathWithinDir(ck, k) || isPathWithinDir(k, ck)) {
            invalidated = true;
            break;
          }
        }
        if (invalidated) {
          mutated = true;
        } else {
          next[k] = v;
        }
      }
      return mutated ? next : prev;
    });
    failedThumbsRef.current.clear();

    const wsNow = workspaceRef.current;
    const leftTab = getActiveTab(wsNow, 'left');
    if (doesWatcherEventAffectPath(ev.paths, leftTab.path)) {
      void fetchListingForTab('left', leftTab.id, leftTab.path, {
        sortBy: leftTab.sortBy,
        sortDir: leftTab.sortDir,
        showHidden: wsNow.showHidden,
        silent: true,
        recordVisit: false,
      });
    }
    if (wsNow.dualPane && wsNow.right.tabs.length > 0) {
      const rightTab = getActiveTab(wsNow, 'right');
      if (doesWatcherEventAffectPath(ev.paths, rightTab.path)) {
        void fetchListingForTab('right', rightTab.id, rightTab.path, {
          sortBy: rightTab.sortBy,
          sortDir: rightTab.sortDir,
          showHidden: wsNow.showHidden,
          silent: true,
          recordVisit: false,
        });
      }
    }
    if (!wsNow.dualPane && leftTab.viewMode === 'columns') {
      for (const colPath of millerTrailRef.current.columnPaths) {
        if (doesWatcherEventAffectPath(ev.paths, colPath)) {
          void fetchMillerColumn(colPath, {
            sortBy: leftTab.sortBy,
            sortDir: leftTab.sortDir,
            showHidden: wsNow.showHidden,
            silent: true,
          });
        }
      }
    }
    if (inspectorTargetPathRef.current) {
      const targetKey = normalizeLocationKey(inspectorTargetPathRef.current);
      for (const ck of changedKeys) {
        if (isPathWithinDir(targetKey, ck)) {
          setInspectorRefreshNonce((n) => n + 1);
          break;
        }
      }
    }
  };

  // Search / filter cancellation helper
  const cancelActiveSubSearch = useCallback(
    (clearMatches = false) => {
      if (searchDebounceRef.current !== null) {
        window.clearTimeout(searchDebounceRef.current);
        searchDebounceRef.current = null;
      }
      if (mockSearchTimerRef.current !== null) {
        window.clearTimeout(mockSearchTimerRef.current);
        mockSearchTimerRef.current = null;
      }
      if (activeSearchIdRef.current) {
        const sid = activeSearchIdRef.current;
        activeSearchIdRef.current = null;
        if (tauriEnv) {
          void explorerCancelSearch(sid).catch(() => {});
        }
      }
      setSubSearch((prev) =>
        clearMatches
          ? {
              active: false,
              searchId: null,
              rootPath: '',
              matches: [],
              totalMatched: 0,
              scannedCount: 0,
              truncated: false,
              error: null,
            }
          : prev.active
            ? { ...prev, active: false }
            : prev,
      );
    },
    [tauriEnv],
  );
  cancelActiveSubSearchRef.current = cancelActiveSubSearch;

  // Debounced parallel streaming subfolder search
  useEffect(() => {
    if (!hydrated || !isSubfolderSearchMode || (tauriEnv && !winState.visible)) {
      cancelActiveSubSearch(true);
      return;
    }

    // Abort any prior in-flight Rust search immediately when query/filters/root change
    cancelActiveSubSearch(false);

    const rootPath = activeSubSearchRootPath;
    const filterSnapshot: ExplorerFilterState = { ...filter };
    const showHiddenSnap = workspace.showHidden;

    searchDebounceRef.current = window.setTimeout(() => {
      searchDebounceRef.current = null;
      if (!mountedRef.current || (tauriEnv && !visibleRef.current)) return;

      searchSeqRef.current += 1;
      const sid = `${windowLabel}:search-${searchSeqRef.current}`;
      activeSearchIdRef.current = sid;
      setSubSearch({
        active: true,
        searchId: sid,
        rootPath,
        matches: [],
        totalMatched: 0,
        scannedCount: 0,
        truncated: false,
        error: null,
      });

      const ipcSearchFilter = {
        query: filterSnapshot.query,
        category: filterSnapshot.category === 'all' ? null : filterSnapshot.category,
        sizePreset: filterSnapshot.sizePreset === 'any' ? null : filterSnapshot.sizePreset,
        datePreset: filterSnapshot.datePreset === 'any' ? null : filterSnapshot.datePreset,
        showHidden: showHiddenSnap,
      };

      if (tauriEnv) {
        void explorerStartSearch(rootPath, ipcSearchFilter, sid).catch((err) => {
          if (activeSearchIdRef.current !== sid || !mountedRef.current) return;
          setSubSearch((prev) =>
            prev.searchId === sid
              ? { ...prev, active: false, error: formatIpcError(err) }
              : prev,
          );
        });
      } else {
        // Browser preview: simulate chunked streaming results so live banner + relative subpaths are real
        const allMatches = searchMockSubfolders(rootPath, ipcSearchFilter);
        const mid = Math.ceil(allMatches.length / 2);
        mockSearchTimerRef.current = window.setTimeout(() => {
          if (activeSearchIdRef.current !== sid || !mountedRef.current) return;
          setSubSearch({
            active: allMatches.length > mid,
            searchId: sid,
            rootPath,
            matches: allMatches.slice(0, mid),
            totalMatched: mid,
            scannedCount: Math.max(24, mid * 3),
            truncated: false,
            error: null,
          });
          if (allMatches.length > mid) {
            mockSearchTimerRef.current = window.setTimeout(() => {
              mockSearchTimerRef.current = null;
              if (activeSearchIdRef.current !== sid || !mountedRef.current) return;
              setSubSearch({
                active: false,
                searchId: sid,
                rootPath,
                matches: allMatches,
                totalMatched: allMatches.length,
                scannedCount: Math.max(48, allMatches.length * 4),
                truncated: false,
                error: null,
              });
            }, 90);
          } else {
            mockSearchTimerRef.current = null;
          }
        }, 70);
      }
    }, SUBSEARCH_DEBOUNCE_MS);

    return () => {
      cancelActiveSubSearch(false);
    };
  }, [
    hydrated,
    isSubfolderSearchMode,
    tauriEnv,
    winState.visible,
    activeSubSearchRootPath,
    filter.query,
    filter.category,
    filter.sizePreset,
    filter.datePreset,
    workspace.showHidden,
    cancelActiveSubSearch,
  ]);

  // Filtered entries for left & right panes (<= 16 ms in-memory for 10,500 items)
  const leftRawEntries = tabRecords[leftActiveTab.id]?.listing?.entries ?? [];
  const rightRawEntries = rightActiveTab
    ? (tabRecords[rightActiveTab.id]?.listing?.entries ?? [])
    : [];

  const subSearchMatchesEntries = useMemo(
    () => subSearch.matches.map((m) => m.entry),
    [subSearch.matches],
  );
  const subSearchMatchesCurrentRoot =
    normalizeLocationKey(subSearch.rootPath) === normalizeLocationKey(activeSubSearchRootPath);
  const subSearchRelativeDirMap = useMemo(() => {
    const map = new Map<string, string>();
    if (!subSearchMatchesCurrentRoot) return map;
    for (const m of subSearch.matches) {
      map.set(m.entry.path, m.relativeDir);
    }
    return map;
  }, [subSearch.matches, subSearchMatchesCurrentRoot]);

  const leftDisplayEntries = useMemo(() => {
    if (activePaneId !== 'left') return leftRawEntries;
    if (isSubfolderSearchMode) {
      return subSearchMatchesCurrentRoot ? subSearchMatchesEntries : [];
    }
    if (searchOrFilterActive) return applyExplorerFilters(leftRawEntries, filter);
    return leftRawEntries;
  }, [
    activePaneId,
    leftRawEntries,
    isSubfolderSearchMode,
    subSearchMatchesCurrentRoot,
    subSearchMatchesEntries,
    searchOrFilterActive,
    filter,
  ]);

  const rightDisplayEntries = useMemo(() => {
    if (!rightActiveTab) return [];
    if (activePaneId !== 'right') return rightRawEntries;
    if (isSubfolderSearchMode) {
      return subSearchMatchesCurrentRoot ? subSearchMatchesEntries : [];
    }
    if (searchOrFilterActive) return applyExplorerFilters(rightRawEntries, filter);
    return rightRawEntries;
  }, [
    rightActiveTab,
    activePaneId,
    rightRawEntries,
    isSubfolderSearchMode,
    subSearchMatchesCurrentRoot,
    subSearchMatchesEntries,
    searchOrFilterActive,
    filter,
  ]);

  const activeDisplayEntries = activePaneId === 'left' ? leftDisplayEntries : rightDisplayEntries;
  activeDisplayEntriesRef.current = activeDisplayEntries;

  const activeSubSearchBanner: SubfolderSearchBannerState | null = isSubfolderSearchMode
    ? {
        active: subSearch.active,
        totalMatched: subSearchMatchesCurrentRoot ? subSearch.totalMatched : 0,
        scannedCount: subSearchMatchesCurrentRoot ? subSearch.scannedCount : 0,
        truncated: subSearchMatchesCurrentRoot ? subSearch.truncated : false,
        error: subSearchMatchesCurrentRoot ? subSearch.error : null,
      }
    : null;

  // Filtered Miller Column records when local search/filter is active in Columns mode:
  // filter the deepest open folder column cleanly so drilling down searches the visible destination folder.
  const millerFilterColIndex = Math.max(0, millerTrail.columnPaths.length - 1);
  const filteredMillerRecords = useMemo(() => {
    if (!isMillerView || !searchOrFilterActive || isSubfolderSearchMode) {
      return millerRecords;
    }
    const targetColPath = millerTrail.columnPaths[millerFilterColIndex];
    if (!targetColPath) return millerRecords;
    const key = normalizeLocationKey(targetColPath);
    const rec = millerRecords[key];
    if (!rec?.listing) return millerRecords;
    return {
      ...millerRecords,
      [key]: {
        ...rec,
        listing: {
          ...rec.listing,
          entries: applyExplorerFilters(rec.listing.entries, filter),
        },
      },
    };
  }, [
    isMillerView,
    searchOrFilterActive,
    isSubfolderSearchMode,
    millerRecords,
    millerTrail.columnPaths,
    millerFilterColIndex,
    filter,
  ]);

  // Optional automatic folder sizes when `workspace.showFolderSizes` is enabled
  const visibleDirPathsForSizing = useMemo(() => {
    if (!workspace.showFolderSizes) return [] as string[];
    const seen = new Set<string>();
    const dirs: string[] = [];
    const pushDirs = (entries: FileEntry[]) => {
      for (const e of entries) {
        if (!e.isDir || isVirtualLocation(e.path)) continue;
        const key = normalizeLocationKey(e.path);
        if (seen.has(key)) continue;
        seen.add(key);
        dirs.push(e.path);
        if (dirs.length >= 64) return;
      }
    };
    if (isMillerView && !isSubfolderSearchMode) {
      for (const colPath of millerTrail.columnPaths) {
        const rec = millerRecords[normalizeLocationKey(colPath)];
        if (rec?.listing) pushDirs(rec.listing.entries);
      }
    } else {
      pushDirs(leftDisplayEntries);
      if (workspace.dualPane) pushDirs(rightDisplayEntries);
    }
    return dirs;
  }, [
    workspace.showFolderSizes,
    workspace.dualPane,
    isMillerView,
    isSubfolderSearchMode,
    millerTrail.columnPaths,
    millerRecords,
    leftDisplayEntries,
    rightDisplayEntries,
  ]);
  const visibleDirPathsKey = visibleDirPathsForSizing.map(normalizeLocationKey).join('|');

  const cancelActiveListFolderSizes = useCallback(() => {
    if (activeListFolderReqIdRef.current) {
      const reqId = activeListFolderReqIdRef.current;
      activeListFolderReqIdRef.current = null;
      if (tauriEnv) {
        void explorerCancelFolderSizes(reqId).catch(() => {});
      }
    }
  }, [tauriEnv]);

  useEffect(() => {
    if (!hydrated || !workspace.showFolderSizes || (tauriEnv && !winState.visible)) {
      cancelActiveListFolderSizes();
      return;
    }
    const missing = visibleDirPathsForSizing.filter(
      (p) => !folderSizeMapRef.current[normalizeLocationKey(p)],
    );
    if (missing.length === 0) {
      cancelActiveListFolderSizes();
      return;
    }

    if (tauriEnv) {
      folderSizeSeqRef.current += 1;
      const reqId = `${windowLabel}:list:${folderSizeSeqRef.current}`;
      activeListFolderReqIdRef.current = reqId;
      void explorerComputeFolderSizes(missing, reqId).catch(() => {});
    } else {
      const computed: Record<string, FolderSizeUpdate> = {};
      for (const p of missing) {
        computed[normalizeLocationKey(p)] = computeMockFolderSize(p);
      }
      setFolderSizeMap((prev) => ({ ...prev, ...computed }));
    }
  }, [
    hydrated,
    workspace.showFolderSizes,
    tauriEnv,
    winState.visible,
    visibleDirPathsKey,
    visibleDirPathsForSizing,
    cancelActiveListFolderSizes,
  ]);

  // Automatically calculate sizes of selected real folders so Status Bar & Inspector
  // ALWAYS show true combined total size when 1+ folders are selected.
  const selectedRealDirPaths = useMemo(() => {
    if (isActiveNewTab) return [] as string[];
    const seen = new Set<string>();
    const dirs: string[] = [];
    const selectedSet = new Set(activeTab.selectedPaths.map(normalizeLocationKey));
    if (selectedSet.size === 0) return dirs;
    for (const entry of activeDisplayEntries) {
      if (!entry.isDir || isVirtualLocation(entry.path)) continue;
      const key = normalizeLocationKey(entry.path);
      if (!selectedSet.has(key) || seen.has(key)) continue;
      seen.add(key);
      dirs.push(entry.path);
      if (dirs.length >= 24) break;
    }
    return dirs;
  }, [isActiveNewTab, activeTab.selectedPaths, activeDisplayEntries]);
  const selectedRealDirPathsKey = selectedRealDirPaths.map(normalizeLocationKey).join('|');

  useEffect(() => {
    if (selectedFolderMockTimerRef.current !== null) {
      window.clearTimeout(selectedFolderMockTimerRef.current);
      selectedFolderMockTimerRef.current = null;
    }
    if (!hydrated || (tauriEnv && !winState.visible) || selectedRealDirPaths.length === 0) {
      if (activeSelectedFolderReqIdRef.current && tauriEnv) {
        void explorerCancelFolderSizes(activeSelectedFolderReqIdRef.current).catch(() => {});
      }
      activeSelectedFolderReqIdRef.current = null;
      pendingSelectedFolderKeysRef.current.clear();
      setSelectedFolderSizesComputing(false);
      return;
    }
    const missing = selectedRealDirPaths.filter(
      (p) => !folderSizeMapRef.current[normalizeLocationKey(p)],
    );
    if (missing.length === 0) {
      pendingSelectedFolderKeysRef.current.clear();
      setSelectedFolderSizesComputing(false);
      return;
    }
    if (tauriEnv) {
      if (activeSelectedFolderReqIdRef.current) {
        void explorerCancelFolderSizes(activeSelectedFolderReqIdRef.current).catch(() => {});
      }
      folderSizeSeqRef.current += 1;
      const reqId = `${windowLabel}:sel:${folderSizeSeqRef.current}`;
      activeSelectedFolderReqIdRef.current = reqId;
      pendingSelectedFolderKeysRef.current = new Set(missing.map(normalizeLocationKey));
      setSelectedFolderSizesComputing(true);
      void explorerComputeFolderSizes(missing, reqId).catch(() => {
        if (activeSelectedFolderReqIdRef.current === reqId) {
          activeSelectedFolderReqIdRef.current = null;
          pendingSelectedFolderKeysRef.current.clear();
          setSelectedFolderSizesComputing(false);
        }
      });
    } else {
      setSelectedFolderSizesComputing(true);
      selectedFolderMockTimerRef.current = window.setTimeout(() => {
        selectedFolderMockTimerRef.current = null;
        if (!mountedRef.current) return;
        const computed: Record<string, FolderSizeUpdate> = {};
        for (const p of missing) {
          computed[normalizeLocationKey(p)] = computeMockFolderSize(p);
        }
        setFolderSizeMap((prev) => ({ ...prev, ...computed }));
        setSelectedFolderSizesComputing(false);
      }, 60);
    }
  }, [hydrated, tauriEnv, winState.visible, selectedRealDirPathsKey, selectedRealDirPaths]);

  // Resolve inspected item(s) for FileInspector (sidebar or Miller rightmost column)
  const millerFocusedEntry = useMemo<FileEntry | null>(() => {
    if (!isMillerView || isSubfolderSearchMode || !millerTrail.focusedEntryPath) return null;
    const targetKey = normalizeLocationKey(millerTrail.focusedEntryPath);
    for (const colPath of millerTrail.columnPaths) {
      const entries = millerRecords[normalizeLocationKey(colPath)]?.listing?.entries;
      if (!entries) continue;
      const found = entries.find((e) => normalizeLocationKey(e.path) === targetKey);
      if (found) return found;
    }
    return null;
  }, [isMillerView, isSubfolderSearchMode, millerTrail.focusedEntryPath, millerTrail.columnPaths, millerRecords]);

  const inspectorSelectedEntries = useMemo<FileEntry[]>(() => {
    if (isMillerView && !isSubfolderSearchMode) {
      return millerFocusedEntry ? [millerFocusedEntry] : [];
    }
    if (activeTab.selectedPaths.length === 0) return [];
    const byKey = new Map<string, FileEntry>();
    for (const e of activeDisplayEntries) byKey.set(normalizeLocationKey(e.path), e);
    for (const e of activeRecord.listing?.entries ?? []) {
      const k = normalizeLocationKey(e.path);
      if (!byKey.has(k)) byKey.set(k, e);
    }
    const resolved: FileEntry[] = [];
    for (const p of activeTab.selectedPaths) {
      const match = byKey.get(normalizeLocationKey(p));
      if (match) resolved.push(match);
    }
    return resolved;
  }, [
    isMillerView,
    isSubfolderSearchMode,
    millerFocusedEntry,
    activeTab.selectedPaths,
    activeDisplayEntries,
    activeRecord.listing,
  ]);

  const singleInspectedEntry =
    inspectorSelectedEntries.length === 1 ? inspectorSelectedEntries[0] : null;
  const inspectorSurfaceActive =
    (workspace.inspectorOpen || (isMillerView && !isSubfolderSearchMode)) &&
    (!tauriEnv || winState.visible);

  const cancelActiveSha256 = useCallback(() => {
    if (mockShaTimerRef.current !== null) {
      window.clearTimeout(mockShaTimerRef.current);
      mockShaTimerRef.current = null;
    }
    if (activeShaReqIdRef.current) {
      const reqId = activeShaReqIdRef.current;
      activeShaReqIdRef.current = null;
      if (tauriEnv) {
        void fsCancelSha256(reqId).catch(() => {});
      }
    }
    setSha256Computing(false);
  }, [tauriEnv]);

  const cancelActiveInspectorFolderSize = useCallback(() => {
    if (mockFolderTimerRef.current !== null) {
      window.clearTimeout(mockFolderTimerRef.current);
      mockFolderTimerRef.current = null;
    }
    if (activeInspectorFolderReqIdRef.current) {
      const reqId = activeInspectorFolderReqIdRef.current;
      activeInspectorFolderReqIdRef.current = null;
      if (tauriEnv) {
        void explorerCancelFolderSizes(reqId).catch(() => {});
      }
    }
    setInspectorFolderSizeComputing(false);
  }, [tauriEnv]);

  // Load Inspector metadata & 128px thumbnail on single selection change
  useEffect(() => {
    cancelActiveSha256();
    cancelActiveInspectorFolderSize();
    setSha256Error(null);

    if (!inspectorSurfaceActive || !singleInspectedEntry) {
      inspectorTargetPathRef.current = null;
      setInspectorDetails(null);
      setInspectorError(null);
      setInspectorLoading(false);
      setSha256Result(null);
      return;
    }

    const targetPath = singleInspectedEntry.path;
    inspectorTargetPathRef.current = targetPath;
    inspectorSeqRef.current += 1;
    const seq = inspectorSeqRef.current;

    setInspectorDetails(null);
    setInspectorLoading(true);
    setInspectorError(null);
    setSha256Result(null);

    void (async () => {
      try {
        const details = tauriEnv
          ? await fsGetItemInspector(targetPath)
          : getMockItemInspectorDetails(targetPath);
        if (!mountedRef.current || inspectorSeqRef.current !== seq) return;
        setInspectorDetails(details);
        setInspectorLoading(false);
        setSha256Result(details.cachedSha256 ?? null);
        if (details.isDir && details.cachedFolderSize) {
          const k = normalizeLocationKey(details.path);
          const cachedSize = details.cachedFolderSize;
          setFolderSizeMap((prev) => ({
            ...prev,
            [k]: cachedSize,
          }));
        }
      } catch (err) {
        if (!mountedRef.current || inspectorSeqRef.current !== seq) return;
        setInspectorDetails(null);
        setInspectorLoading(false);
        setInspectorError(formatIpcError(err));
      }
    })();

    // Fetch crisp 256px preview thumbnail for images/media in Tauri Inspector (1.5× preview box)
    if (tauriEnv && singleInspectedEntry.hasPreview && !isVirtualLocation(targetPath)) {
      const tKey = makeThumbKey(singleInspectedEntry, 256);
      if (
        thumbLruRef.current.get(tKey) === undefined &&
        !inFlightThumbsRef.current.has(tKey) &&
        !failedThumbsRef.current.has(tKey)
      ) {
        inFlightThumbsRef.current.add(tKey);
        void getFileThumbnails([targetPath], 256)
          .then((batch) => {
            const uri = batch?.[targetPath];
            if (mountedRef.current && typeof uri === 'string' && uri.length > 0) {
              thumbLruRef.current.set(tKey, uri);
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
            } else if (!failedThumbsRef.current.has(tKey)) {
              failedThumbsRef.current.add(tKey);
              setFailedThumbKeys(new Set(failedThumbsRef.current));
            }
          })
          .catch(() => {
            if (!failedThumbsRef.current.has(tKey)) {
              failedThumbsRef.current.add(tKey);
              setFailedThumbKeys(new Set(failedThumbsRef.current));
            }
          })
          .finally(() => {
            inFlightThumbsRef.current.delete(tKey);
          });
      }
    }
  }, [
    inspectorSurfaceActive,
    singleInspectedEntry?.path,
    singleInspectedEntry?.modifiedMs,
    singleInspectedEntry?.sizeBytes,
    inspectorRefreshNonce,
    tauriEnv,
    cancelActiveSha256,
    cancelActiveInspectorFolderSize,
  ]);

  const inspectorThumbUri = singleInspectedEntry
    ? (thumbMap[makeThumbKey(singleInspectedEntry, 256)] ??
        thumbMap[makeThumbKey(singleInspectedEntry, 128)] ??
        thumbMap[makeThumbKey(singleInspectedEntry, 32)] ??
        null)
    : null;
  const inspectorFolderSize = singleInspectedEntry?.isDir
    ? (folderSizeMap[normalizeLocationKey(singleInspectedEntry.path)] ?? null)
    : null;

  const handleComputeSha256 = useCallback(
    (path: string) => {
      cancelActiveSha256();
      shaSeqRef.current += 1;
      const reqId = `${windowLabel}:sha:${shaSeqRef.current}`;
      activeShaReqIdRef.current = reqId;
      setSha256Computing(true);
      setSha256Error(null);

      if (tauriEnv) {
        void fsComputeSha256(path, reqId)
          .then((res) => {
            if (!mountedRef.current || activeShaReqIdRef.current !== reqId) return;
            activeShaReqIdRef.current = null;
            setSha256Computing(false);
            if (
              normalizeLocationKey(inspectorTargetPathRef.current) !==
                normalizeLocationKey(path) &&
              normalizeLocationKey(quickLookEntryRef.current?.path ?? '') !==
                normalizeLocationKey(path)
            ) {
              return;
            }
            setSha256Result(res);
          })
          .catch((err) => {
            if (!mountedRef.current || activeShaReqIdRef.current !== reqId) return;
            activeShaReqIdRef.current = null;
            setSha256Computing(false);
            const msg = formatIpcError(err);
            if (!msg.toLowerCase().includes('отменено')) {
              setSha256Error(msg);
            }
          });
      } else {
        mockShaTimerRef.current = window.setTimeout(() => {
          mockShaTimerRef.current = null;
          if (!mountedRef.current || activeShaReqIdRef.current !== reqId) return;
          activeShaReqIdRef.current = null;
          setSha256Computing(false);
          if (
            normalizeLocationKey(inspectorTargetPathRef.current) !==
              normalizeLocationKey(path) &&
            normalizeLocationKey(quickLookEntryRef.current?.path ?? '') !==
              normalizeLocationKey(path)
          ) {
            return;
          }
          setSha256Result(computeMockSha256(path));
        }, 120);
      }
    },
    [tauriEnv, cancelActiveSha256],
  );

  const handleComputeInspectorFolderSize = useCallback(
    (path: string) => {
      cancelActiveInspectorFolderSize();
      folderSizeSeqRef.current += 1;
      const reqId = `${windowLabel}:inspector:${folderSizeSeqRef.current}`;
      activeInspectorFolderReqIdRef.current = reqId;
      setInspectorFolderSizeComputing(true);

      if (tauriEnv) {
        void explorerComputeFolderSizes([path], reqId).catch((err) => {
          if (!mountedRef.current || activeInspectorFolderReqIdRef.current !== reqId) return;
          activeInspectorFolderReqIdRef.current = null;
          setInspectorFolderSizeComputing(false);
          showToast(formatIpcError(err));
        });
      } else {
        mockFolderTimerRef.current = window.setTimeout(() => {
          mockFolderTimerRef.current = null;
          if (!mountedRef.current || activeInspectorFolderReqIdRef.current !== reqId) return;
          activeInspectorFolderReqIdRef.current = null;
          setInspectorFolderSizeComputing(false);
          const result = computeMockFolderSize(path);
          setFolderSizeMap((prev) => ({
            ...prev,
            [normalizeLocationKey(path)]: result,
          }));
        }, 110);
      }
    },
    [tauriEnv, cancelActiveInspectorFolderSize, showToast],
  );

  const handleCopyText = useCallback(
    (text: string, label: string) => {
      void (async () => {
        try {
          if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
            await navigator.clipboard.writeText(text);
          } else if (tauriEnv) {
            await ipc('copy_to_clipboard', { text });
          }
          showToast(`Скопировано: ${label}`);
        } catch {
          if (tauriEnv) {
            try {
              await ipc('copy_to_clipboard', { text });
              showToast(`Скопировано: ${label}`);
              return;
            } catch {
              // ignore
            }
          }
          showToast(`Не удалось скопировать ${label}`);
        }
      })();
    },
    [tauriEnv, showToast],
  );

  // Miller Columns selection & focus handlers
  const handleMillerSelectItem = useCallback(
    (colIndex: number, entry: FileEntry) => {
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      if (entry.isDir) {
        cancelSearchForNavRef.current();
      }
      setMillerTrail((prev) =>
        entry.isDir
          ? millerSelectDirectory(prev, colIndex, entry.path)
          : millerSelectFile(prev, colIndex, entry.path),
      );
      updateWorkspace(
        (prev) =>
          updateTabInPane(prev, 'left', getActiveTab(prev, 'left').id, (t) =>
            colIndex === 0
              ? {
                  ...t,
                  selectedPaths: [entry.path],
                  anchorPath: entry.path,
                }
              : t.selectedPaths.length > 0 || t.anchorPath !== null
                ? {
                    ...t,
                    selectedPaths: [],
                    anchorPath: null,
                  }
                : t,
          ),
        false,
      );
    },
    [updateWorkspace],
  );

  const handleMillerFocusColumn = useCallback((colIndex: number) => {
    setMillerTrail((prev) => {
      const clamped = Math.max(0, Math.min(colIndex, prev.columnPaths.length - 1));
      if (prev.activeColIndex === clamped) return prev;
      const selInCol = prev.selectedByCol[clamped] ?? null;
      const isDirSelected =
        selInCol !== null &&
        clamped + 1 < prev.columnPaths.length &&
        normalizeLocationKey(prev.columnPaths[clamped + 1]) === normalizeLocationKey(selInCol);
      return {
        ...prev,
        activeColIndex: clamped,
        focusedEntryPath: selInCol,
        focusedIsFile: selInCol !== null && !isDirSelected,
      };
    });
  }, []);

  const handleMillerRetryColumn = useCallback(
    (dirPath: string) => {
      const ws = workspaceRef.current;
      const left = getActiveTab(ws, 'left');
      void fetchMillerColumn(dirPath, {
        sortBy: left.sortBy,
        sortDir: left.sortDir,
        showHidden: ws.showHidden,
      });
    },
    [fetchMillerColumn],
  );

  const handleMillerClearSelection = useCallback(
    (colIndex: number) => {
      setMillerTrail((prev) => {
        const nextCols = prev.columnPaths.slice(0, colIndex + 1);
        const nextSelected: Record<number, string> = {};
        for (const [kStr, val] of Object.entries(prev.selectedByCol)) {
          const idx = Number(kStr);
          if (idx < colIndex) nextSelected[idx] = val;
        }
        return {
          columnPaths: nextCols,
          activeColIndex: colIndex,
          selectedByCol: nextSelected,
          focusedEntryPath: null,
          focusedIsFile: false,
        };
      });
      const ws = workspaceRef.current;
      const leftTab = getActiveTab(ws, 'left');
      if (leftTab.selectedPaths.length > 0 || leftTab.anchorPath !== null) {
        updateWorkspace(
          (prev) =>
            updateTabInPane(prev, 'left', leftTab.id, (t) => ({
              ...t,
              selectedPaths: [],
              anchorPath: null,
            })),
          false,
        );
      }
    },
    [updateWorkspace],
  );

  const clearTypeAhead = useCallback(() => {
    if (typeAheadRef.current.timer !== null) {
      window.clearTimeout(typeAheadRef.current.timer);
      typeAheadRef.current.timer = null;
    }
    typeAheadRef.current.buffer = '';
    typeAheadRef.current.lastAt = 0;
    setTypeAheadQuery('');
  }, []);

  const closeContextMenu = useCallback(() => {
    contextExtrasSeqRef.current += 1;
    setContextMenu(null);
  }, []);

  const closeAllAuxMenus = useCallback(() => {
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    setCreateMenuPos(null);
    setViewModeMenuPos(null);
    setFavPlusMenuPos(null);
    setFavCtxMenu(null);
    setFavStylePopover(null);
    setTabCtxMenu(null);
    setDriveCtxMenu(null);
    setSystemCtxMenu(null);
    setTagCtxMenu(null);
    setTagEditorPopover(null);
  }, []);

  // Close popovers & 1-level context menu on outside click / pane scroll
  useEffect(() => {
    if (
      !crumbDropdown &&
      !moreMenuPos &&
      !filterPopoverPos &&
      !createMenuPos &&
      !viewModeMenuPos &&
      !contextMenu &&
      !favPlusMenuPos &&
      !favCtxMenu &&
      !favStylePopover &&
      !tabCtxMenu &&
      !driveCtxMenu &&
      !systemCtxMenu &&
      !tagCtxMenu &&
      !tagEditorPopover
    ) {
      return;
    }
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target?.closest(
          '.exp-popover, .ucm-root:not(.exp-ctx-menu), .exp-crumb-chevron, .exp-crumb-overflow-btn, [data-more-trigger="true"], [data-filter-trigger="true"], [data-view-mode-trigger="true"], [data-fav-plus-trigger="true"], [data-tag-add-trigger="true"]',
        )
      ) {
        if (contextMenuRef.current) {
          closeContextMenu();
        }
        return;
      }
      if (target?.closest('.exp-ctx-menu')) {
        return;
      }
      closeAllAuxMenus();
      if (contextMenuRef.current) {
        closeContextMenu();
      }
    };
    const onScrollCapture = (e: Event) => {
      if (!contextMenuRef.current) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest?.('.exp-ctx-menu, .ucm-root')) return;
      closeContextMenu();
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('scroll', onScrollCapture, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('scroll', onScrollCapture, true);
    };
  }, [
    crumbDropdown,
    moreMenuPos,
    filterPopoverPos,
    createMenuPos,
    viewModeMenuPos,
    contextMenu,
    favPlusMenuPos,
    favCtxMenu,
    favStylePopover,
    tabCtxMenu,
    driveCtxMenu,
    systemCtxMenu,
    tagCtxMenu,
    tagEditorPopover,
    closeAllAuxMenus,
    closeContextMenu,
  ]);

  const millerDeepestPath = isMillerView && !isSubfolderSearchMode
    ? getMillerDeepestDir(millerTrail, leftActiveTab.path)
    : activeTab.path;

  const getEffectiveCurrentPath = useCallback((): string => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    if (!ws.dualPane && tab.viewMode === 'columns') {
      return getMillerDeepestDir(millerTrailRef.current, tab.path);
    }
    return tab.path;
  }, []);

  const cancelSearchAndFolderWorkForNav = useCallback(() => {
    cancelActiveSubSearch(true);
    cancelActiveListFolderSizes();
    clearTypeAhead();
    if (
      isSearchOrFilterActive(filterRef.current) ||
      filterRef.current.scope !== 'folder'
    ) {
      setFilter(DEFAULT_EXPLORER_FILTER);
    }
    setFilterPopoverPos(null);
    if (typeof document !== 'undefined' && document.activeElement === searchInputRef.current) {
      searchInputRef.current?.blur();
    }
  }, [cancelActiveSubSearch, cancelActiveListFolderSizes, clearTypeAhead]);
  cancelSearchForNavRef.current = cancelSearchAndFolderWorkForNav;

  // Navigation & actions
  const navigatePaneTab = useCallback(
    (
      pane: ExplorerPaneId,
      tabId: string,
      targetPath: string,
      opts?: { selectPath?: string | null },
    ) => {
      const clean = targetPath.trim();
      if (!clean) return;
      pendingSelectByTabRef.current.delete(tabId);
      if (opts?.selectPath) {
        pendingSelectByTabRef.current.set(tabId, {
          dirKey: normalizeLocationKey(clean),
          selectPath: opts.selectPath,
          at: Date.now(),
        });
      }
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setPathEditing(false);
      cancelSearchAndFolderWorkForNav();
      if (pane === 'left') {
        setMillerTrail((prev) => syncMillerTrailToPath(prev, clean));
      }
      const wsNow = workspaceRef.current;
      const curTab = getPaneState(wsNow, pane).tabs.find((t) => t.id === tabId);
      const resolvedSort = resolveFolderSortPref(wsNow.folderSortPrefs, clean);
      const sortBy = resolvedSort?.sortBy ?? curTab?.sortBy ?? 'name';
      const sortDir = resolvedSort?.sortDir ?? curTab?.sortDir ?? 'asc';
      const cacheKey = makeListingCacheKey(clean, wsNow.showHidden, sortBy, sortDir);
      const cached = cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined;
      if (isNewTabLocation(clean)) {
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: {
            listing: null,
            loading: false,
            error: null,
            fetchSeq: prev[tabId]?.fetchSeq,
          },
        }));
      } else if (cached) {
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: {
            listing: cached,
            loading: false,
            error: null,
            fetchSeq: prev[tabId]?.fetchSeq,
          },
        }));
      } else {
        const leavingNewTab = isNewTabLocation(curTab?.path ?? '');
        setTabRecords((prev) => {
          const cur = prev[tabId];
          const keepListing = Boolean(cur?.listing) && !cur?.error && !leavingNewTab;
          return {
            ...prev,
            [tabId]: {
              listing: keepListing ? cur!.listing : null,
              loading: true,
              error: null,
              fetchSeq: cur?.fetchSeq,
            },
          };
        });
      }
      updateWorkspace((prev) => navigateTabInPane(prev, pane, tabId, clean));
    },
    [updateWorkspace, cancelSearchAndFolderWorkForNav, makeListingCacheKey],
  );

  const navigateActiveTo = useCallback(
    (targetPath: string) => {
      const ws = workspaceRef.current;
      const pane = ws.dualPane ? ws.activePane : 'left';
      const tab = getActiveTab(ws, pane);
      navigatePaneTab(pane, tab.id, targetPath);
    },
    [navigatePaneTab],
  );

  const seedHistoryTabRecord = useCallback(
    (
      ws: ExplorerWorkspaceState,
      tab: { id: string; path: string; sortBy: ExplorerSortBy; sortDir: ExplorerSortDir },
      nextPath: string,
    ) => {
      if (isNewTabLocation(nextPath)) {
        setTabRecords((prev) => ({
          ...prev,
          [tab.id]: {
            listing: null,
            loading: false,
            error: null,
            fetchSeq: prev[tab.id]?.fetchSeq,
          },
        }));
        return;
      }
      const resolvedSort = resolveFolderSortPref(ws.folderSortPrefs, nextPath);
      const sortBy = resolvedSort?.sortBy ?? tab.sortBy;
      const sortDir = resolvedSort?.sortDir ?? tab.sortDir;
      const cacheKey = makeListingCacheKey(nextPath, ws.showHidden, sortBy, sortDir);
      const cached = cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined;
      if (cached) {
        setTabRecords((prev) => ({
          ...prev,
          [tab.id]: {
            listing: cached,
            loading: false,
            error: null,
            fetchSeq: prev[tab.id]?.fetchSeq,
          },
        }));
        return;
      }
      const leavingNewTab = isNewTabLocation(tab.path);
      setTabRecords((prev) => {
        const cur = prev[tab.id];
        const keepListing = Boolean(cur?.listing) && !cur?.error && !leavingNewTab;
        return {
          ...prev,
          [tab.id]: {
            listing: keepListing ? cur!.listing : null,
            loading: true,
            error: null,
            fetchSeq: cur?.fetchSeq,
          },
        };
      });
    },
    [makeListingCacheKey],
  );

  const handleGoBack = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    const nav = navigateHistoryBack(tab.history);
    if (!nav.path) return;
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    cancelSearchAndFolderWorkForNav();
    seedHistoryTabRecord(ws, tab, nav.path);
    updateWorkspace((prev) =>
      navigateTabInPane(prev, pane, tab.id, nav.path!, { nextHistory: nav.state }),
    );
  }, [updateWorkspace, cancelSearchAndFolderWorkForNav, seedHistoryTabRecord]);

  const handleGoForward = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    const nav = navigateHistoryForward(tab.history);
    if (!nav.path) return;
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    cancelSearchAndFolderWorkForNav();
    seedHistoryTabRecord(ws, tab, nav.path);
    updateWorkspace((prev) =>
      navigateTabInPane(prev, pane, tab.id, nav.path!, { nextHistory: nav.state }),
    );
  }, [updateWorkspace, cancelSearchAndFolderWorkForNav, seedHistoryTabRecord]);

  const handleGoUp = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    if (isTabInMillerMode(ws, tab) && millerTrailRef.current.columnPaths.length > 1) {
      const parentCol =
        millerTrailRef.current.columnPaths[millerTrailRef.current.columnPaths.length - 2];
      if (parentCol) {
        setCrumbDropdown(null);
        cancelSearchAndFolderWorkForNav();
        setMillerTrail((prev) => syncMillerTrailToPath(prev, parentCol));
        return;
      }
    }
    const parent = tabRecordsRef.current[tab.id]?.listing?.parentPath;
    if (!parent) return;
    navigatePaneTab(pane, tab.id, parent);
  }, [navigatePaneTab, cancelSearchAndFolderWorkForNav]);

  const handleRefreshActive = useCallback(() => {
    failedThumbsRef.current.clear();
    setFailedThumbKeys(new Set());
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    if (isNewTabLocation(tab.path)) {
      void refreshHubRecentFiles(true);
      return;
    }
    void fetchListingForTab(pane, tab.id, tab.path, {
      sortBy: tab.sortBy,
      sortDir: tab.sortDir,
      showHidden: ws.showHidden,
    });
    if (isTabInMillerMode(ws, tab)) {
      for (const colPath of millerTrailRef.current.columnPaths) {
        void fetchMillerColumn(colPath, {
          sortBy: tab.sortBy,
          sortDir: tab.sortDir,
          showHidden: ws.showHidden,
          silent: true,
        });
      }
    }
    setInspectorRefreshNonce((n) => n + 1);
  }, [fetchListingForTab, fetchMillerColumn, refreshHubRecentFiles]);

  const handleToggleMaximize = useCallback(async () => {
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, maximized: !prev.maximized }));
      return;
    }
    try {
      const next = await toggleMaximizeShellWindow(windowLabel);
      setWinState(next);
    } catch {
      // ignore
    }
  }, [tauriEnv, windowLabel]);

  const handleMinimize = useCallback(() => {
    if (!tauriEnv) return;
    void minimizeShellWindow(windowLabel).catch(() => {});
  }, [tauriEnv, windowLabel]);

  const handleHideWindow = useCallback(() => {
    resetTabsForCloseIfNeeded();
    flushSessionSave();
    cancelActiveSubSearch(true);
    setFilter(DEFAULT_EXPLORER_FILTER);
    cancelActiveSha256();
    cancelActiveInspectorFolderSize();
    if (propsMockShaTimerRef.current !== null) {
      window.clearTimeout(propsMockShaTimerRef.current);
      propsMockShaTimerRef.current = null;
    }
    if (propsMockFolderTimerRef.current !== null) {
      window.clearTimeout(propsMockFolderTimerRef.current);
      propsMockFolderTimerRef.current = null;
    }
    if (propsShaReqIdRef.current) {
      const reqId = propsShaReqIdRef.current;
      propsShaReqIdRef.current = null;
      if (tauriEnv) void fsCancelSha256(reqId).catch(() => {});
    }
    if (propsFolderReqIdRef.current) {
      const reqId = propsFolderReqIdRef.current;
      propsFolderReqIdRef.current = null;
      if (tauriEnv) void explorerCancelFolderSizes(reqId).catch(() => {});
    }
    setPropertiesShaComputing(false);
    setPropertiesFolderSizeComputing(false);
    setPropertiesPaths(null);
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    setCreateMenuPos(null);
    closeContextMenu();
    quickLookSeqRef.current += 1;
    quickLookTokenRef.current = null;
    if (tauriEnv) {
      void quicklookClose().catch(() => {});
    } else {
      mockQuickLookClose();
    }
    setQuickLookEntry(null);
    setQuickLookSession(null);
    setQuickLookLoading(false);
    setQuickLookError(null);
    setRenameState(null);
    setOsDragActive(false);
    setOsDropTarget(null);
    fileDragRef.current = null;
    setFileDrag(null);
    setPathEditing(false);
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, visible: false, idleSuspended: true }));
      return;
    }
    void hideShellWindow(windowLabel).catch(() => {});
  }, [
    tauriEnv,
    windowLabel,
    resetTabsForCloseIfNeeded,
    flushSessionSave,
    cancelActiveSubSearch,
    cancelActiveSha256,
    cancelActiveInspectorFolderSize,
    closeContextMenu,
  ]);

  const handleResizeStart = useCallback(
    (edge: ResizeEdge, event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || winState.maximized) return;
      event.preventDefault();
      event.stopPropagation();
      if (tauriEnv) {
        void startFramelessResize(windowLabel, edge).catch(() => {});
      }
    },
    [tauriEnv, windowLabel, winState.maximized],
  );

  const handleDragWindowMouseDown = useCallback(
    (event: React.MouseEvent<HTMLElement>) => {
      if (event.button !== 0 || event.detail > 1 || winState.maximized) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('button, input, select, textarea, a, [role="tab"], [data-no-drag="true"]')) {
        return;
      }
      if (tauriEnv) {
        try {
          void getCurrentWebviewWindow().startDragging().catch(() => {});
        } catch {
          // ignore outside Tauri
        }
      }
    },
    [tauriEnv, winState.maximized],
  );

  const handleChromeDoubleClick = useCallback(
    (event: React.MouseEvent<HTMLElement>) => {
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          'button, input, select, textarea, a, [role="tab"], [role="button"], [data-no-drag="true"]',
        )
      ) {
        return;
      }
      void handleToggleMaximize();
    },
    [handleToggleMaximize],
  );

  const clearClosingTabGhosts = useCallback(() => {
    for (const timer of closingTabTimersRef.current.values()) {
      window.clearTimeout(timer);
    }
    closingTabTimersRef.current.clear();
    setClosingTabGhosts([]);
  }, []);

  const handleCloseTabAction = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      closeContextMenu();
      setCreateMenuPos(null);
      setCrumbDropdown(null);
      setMoreMenuPos(null);
      setFilterPopoverPos(null);

      const wsNow = workspaceRef.current;
      const paneState = getPaneState(wsNow, pane);
      const closingIdx = paneState.tabs.findIndex((t) => t.id === tabId);
      if (closingIdx < 0) return;
      const closingTab = paneState.tabs[closingIdx];

      if (paneState.activeTabId === tabId) {
        cancelSearchAndFolderWorkForNav();
      }

      // Remove the tab from logical workspace state IMMEDIATELY on frame 0 (M6):
      // Ctrl+Tab, open-location handoffs, and dual-pane promotion can never see or reuse a dying tab.
      const res = closeTab(wsNow, pane, tabId);
      if (res.shouldHideWindow) {
        clearClosingTabGhosts();
        handleHideWindow();
        return;
      }

      const dualPaneCollapsed = wsNow.dualPane && !res.state.dualPane;
      workspaceRef.current = res.state;
      setWorkspace(res.state);
      scheduleSessionSave();

      if (dualPaneCollapsed) {
        clearClosingTabGhosts();
        return;
      }

      // Skip visual collapse ghost & timer completely under reduced-motion / no-motion (L2).
      if (isExplorerMotionDisabled()) {
        return;
      }

      const display = resolveExplorerTabDisplay({
        path: closingTab.path,
        quickRoots: sidebarMetaRef.current.quickRoots,
        drives: sidebarMetaRef.current.drives,
        favorites: wsNow.favorites,
        tagDefs: wsNow.tagDefs,
        tagDefsMap,
        fileTags: wsNow.fileTags,
      });

      const existingTimer = closingTabTimersRef.current.get(tabId);
      if (existingTimer !== undefined) {
        window.clearTimeout(existingTimer);
      }

      setClosingTabGhosts((prev) => [
        ...prev.filter((g) => g.id !== tabId),
        { id: tabId, pane, index: closingIdx, display },
      ]);

      const timer = window.setTimeout(() => {
        closingTabTimersRef.current.delete(tabId);
        if (!mountedRef.current) return;
        setClosingTabGhosts((prev) => prev.filter((g) => g.id !== tabId));
      }, 185);
      closingTabTimersRef.current.set(tabId, timer);
    },
    [
      closeContextMenu,
      handleHideWindow,
      cancelSearchAndFolderWorkForNav,
      scheduleSessionSave,
      clearClosingTabGhosts,
      tagDefsMap,
    ],
  );

  const handleNewTabAction = useCallback(
    (pane: ExplorerPaneId, path?: string) => {
      closeContextMenu();
      closeAllAuxMenus();
      cancelSearchAndFolderWorkForNav();
      const ws = workspaceRef.current;
      const seedPath = path?.trim() || VIRTUAL_NEWTAB_URI;
      const nextWs = openNewTab(ws, pane, seedPath, { activate: true });
      if (nextWs === ws) return;
      const newTab = getActiveTab(nextWs, pane);
      if (isNewTabLocation(seedPath)) {
        setPathEditing(false);
        if (typeof document !== 'undefined') {
          const activeEl = document.activeElement as HTMLElement | null;
          if (
            activeEl &&
            (activeEl === pathInputRef.current ||
              activeEl === searchInputRef.current ||
              Boolean(activeEl.closest('.exp-toolbar, .exp-path-bar, .exp-hub-jump-box')))
          ) {
            activeEl.blur();
          }
        }
        setTabRecords((prev) => ({
          ...prev,
          [newTab.id]: { listing: null, loading: false, error: null },
        }));
      } else {
        const cacheKey = makeListingCacheKey(
          seedPath,
          nextWs.showHidden,
          newTab.sortBy,
          newTab.sortDir,
        );
        const cached = cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined;
        setTabRecords((prev) => ({
          ...prev,
          [newTab.id]: cached
            ? { listing: cached, loading: false, error: null }
            : { listing: null, loading: true, error: null },
        }));
      }
      workspaceRef.current = nextWs;
      setWorkspace(nextWs);
      scheduleSessionSave();
    },
    [closeContextMenu, closeAllAuxMenus, cancelSearchAndFolderWorkForNav, makeListingCacheKey, scheduleSessionSave],
  );

  const blurStaleTabChromeFocus = useCallback(() => {
    if (typeof document === 'undefined') return;
    const activeEl = document.activeElement as HTMLElement | null;
    if (!activeEl) return;
    if (
      activeEl === pathInputRef.current ||
      activeEl === searchInputRef.current ||
      Boolean(
        activeEl.closest(
          '.exp-tab, .exp-tab-strip, .exp-pane-tabstrip, .exp-toolbar, .exp-path-bar, .exp-hub-jump-box',
        ),
      )
    ) {
      activeEl.blur();
    }
  }, []);

  const handleActivateTabAction = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      const wsNow = workspaceRef.current;
      const targetPane = getPaneState(wsNow, pane);
      const effectiveActivePane: ExplorerPaneId = wsNow.dualPane ? wsNow.activePane : 'left';
      const alreadyActive =
        targetPane.activeTabId === tabId && effectiveActivePane === pane;

      closeContextMenu();
      setCreateMenuPos(null);
      setCrumbDropdown(null);
      setMoreMenuPos(null);
      setFilterPopoverPos(null);
      setPathEditing(false);
      blurStaleTabChromeFocus();
      if (alreadyActive) return;
      cancelSearchAndFolderWorkForNav();
      updateWorkspace((prev) => activateTab(prev, pane, tabId));
    },
    [closeContextMenu, blurStaleTabChromeFocus, updateWorkspace, cancelSearchAndFolderWorkForNav],
  );

  const handleActivatePaneAction = useCallback(
    (pane: ExplorerPaneId) => {
      if (workspaceRef.current.activePane !== pane) {
        cancelSearchAndFolderWorkForNav();
      }
      updateWorkspace((prev) => setActivePane(prev, pane), false);
    },
    [updateWorkspace, cancelSearchAndFolderWorkForNav],
  );

  const handleToggleDualPane = useCallback(() => {
    closeContextMenu();
    setCreateMenuPos(null);
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    clearClosingTabGhosts();
    updateWorkspace((prev) => toggleDualPane(prev));
  }, [closeContextMenu, clearClosingTabGhosts, updateWorkspace]);

  const handleViewModeChange = useCallback(
    (nextMode: ExplorerStandaloneViewMode) => {
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      const ws = workspaceRef.current;
      const pane = ws.dualPane ? ws.activePane : 'left';
      const tab = getActiveTab(ws, pane);
      if (tab.viewMode !== nextMode) {
        setViewModeTransitionTick((n) => n + 1);
      }
      if (nextMode === 'columns' && ws.dualPane) {
        clearClosingTabGhosts();
      }
      updateWorkspace((prev) => setTabViewMode(prev, pane, tab.id, nextMode));
    },
    [clearClosingTabGhosts, updateWorkspace],
  );

  const handleToggleInspector = useCallback(() => {
    setFilterPopoverPos(null);
    updateWorkspace((prev) => ({ ...prev, inspectorOpen: !prev.inspectorOpen }));
  }, [updateWorkspace]);

  const handleToggleFolderSizes = useCallback(() => {
    setMoreMenuPos(null);
    updateWorkspace((prev) => ({ ...prev, showFolderSizes: !prev.showFolderSizes }));
  }, [updateWorkspace]);

  const handleResetSearch = useCallback(() => {
    cancelActiveSubSearch(true);
    setFilter(DEFAULT_EXPLORER_FILTER);
    setFilterPopoverPos(null);
  }, [cancelActiveSubSearch]);

  const handleSearchSubfolders = useCallback(() => {
    const targetPath = getEffectiveCurrentPath();
    if (isVirtualLocation(targetPath)) {
      showToast('Поиск по подпапкам недоступен в виртуальном разделе');
      return;
    }
    setFilter((prev) => ({ ...prev, scope: 'subfolders' }));
  }, [getEffectiveCurrentPath, showToast]);

  const handleCancelSubSearch = useCallback(() => {
    cancelActiveSubSearch(false);
  }, [cancelActiveSubSearch]);

  const handleToggleHidden = useCallback(() => {
    setMoreMenuPos(null);
    updateWorkspace((prev) => ({ ...prev, showHidden: !prev.showHidden }));
  }, [updateWorkspace]);

  const handleOpenInNativeExplorer = useCallback(() => {
    setMoreMenuPos(null);
    const target = getEffectiveCurrentPath();
    if (!tauriEnv) {
      showToast(`Штатный Проводник: ${target}`);
      return;
    }
    void fsOpenInExplorer(target).catch((err) => showToast(formatIpcError(err)));
  }, [tauriEnv, getEffectiveCurrentPath, showToast]);

  const handleOpenStyleStudio = useCallback(() => {
    setMoreMenuPos(null);
    if (!tauriEnv) {
      showToast('Открытие Студии стиля');
      return;
    }
    void openStyleStudio('explorer').catch((err) => showToast(formatIpcError(err)));
  }, [tauriEnv, showToast]);

  const handleInspectLock = useCallback(
    (pathOrPaths: string | string[]) => {
      const candidate = Array.isArray(pathOrPaths) ? pathOrPaths[0] ?? '' : pathOrPaths;
      const targetPath = candidate.trim();
      if (!targetPath || isVirtualLocation(targetPath)) {
        return;
      }
      if (!tauriEnv) {
        showToast(`Инспектор блокировок: ${targetPath}`);
        return;
      }
      void inspectLock({ targetKind: 'path', value: targetPath }).catch((err) =>
        showToast(formatIpcError(err)),
      );
    },
    [tauriEnv, showToast],
  );

  const handlePinCurrentFolder = useCallback(() => {
    const targetPath = getEffectiveCurrentPath();
    const targetLabel = deriveTabLabel(targetPath, workspaceRef.current.tagDefs);
    if (isVirtualLocation(targetPath)) {
      showToast('Виртуальные разделы нельзя закрепить повторно');
      return;
    }
    const alreadyPinned = workspaceRef.current.favorites.some(
      (f) => normalizeLocationKey(f.path) === normalizeLocationKey(targetPath),
    );
    if (alreadyPinned) {
      showToast(`«${targetLabel}» уже в избранном`);
      return;
    }
    const nextFavs = pinFavorite(workspaceRef.current.favorites, targetPath, targetLabel);
    const addedItem = nextFavs[nextFavs.length - 1];
    updateWorkspace(
      (prev) => ({
        ...prev,
        favorites: pinFavorite(prev.favorites, targetPath, targetLabel),
        favoritesSeeded: true,
      }),
      false,
    );
    if (addedItem) {
      commitSharedMutation({ op: 'pinFavorites', items: [addedItem] });
    }
    showToast(`Закреплено в избранном: ${targetLabel}`);
  }, [getEffectiveCurrentPath, updateWorkspace, commitSharedMutation, showToast]);

  const handleRestoreDefaultFavorites = useCallback(() => {
    setFavPlusMenuPos(null);
    const defaultOnly = seedUnifiedFavorites(
      { ...workspaceRef.current, favorites: [], favoritesSeeded: false },
      sidebarMetaRef.current.quickRoots,
    ).favorites;
    updateWorkspace(
      (prev) => restoreDefaultFavorites(prev, sidebarMetaRef.current.quickRoots),
      false,
    );
    commitSharedMutation({ op: 'restoreDefaultFavorites', favorites: defaultOnly });
    showToast('Стандартные разделы избранного восстановлены');
  }, [updateWorkspace, commitSharedMutation, showToast]);

  const handleToggleFavPlusMenu = useCallback(
    (buttonEl: HTMLButtonElement) => {
      if (favPlusMenuPos) {
        setFavPlusMenuPos(null);
        return;
      }
      const rect = buttonEl.getBoundingClientRect();
      setContextMenu(null);
      setFavCtxMenu(null);
      setFavStylePopover(null);
      setCreateMenuPos(null);
      setMoreMenuPos(null);
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setFavPlusMenuPos({
        left: Math.round(rect.left),
        top: Math.round(rect.bottom + 6),
      });
    },
    [favPlusMenuPos],
  );

  const handleEjectDrive = useCallback(
    async (drive: DriveEntry, e: React.MouseEvent) => {
      e.stopPropagation();
      if (ejectingDrive) return;
      setEjectingDrive(drive.path);
      try {
        if (tauriEnv) {
          await ejectDrive(drive.path);
        }
        showToast(`Диск ${drive.letter} безопасно извлечён`);
        // Move any open tab pointing at the ejected drive safely back to Home synchronously
        // so subsequent refreshes never read stale paths on the ejected drive.
        const drivePrefix = normalizeLocationKey(drive.path);
        const fallbackHome =
          sidebarMetaRef.current.quickRoots.find((r) => r.kind === 'home')?.path ??
          (detectPlatform() === 'macos' ? '/' : 'C:\\');
        const prevWs = workspaceRef.current;
        const rewritePane = (p: ExplorerWorkspaceState['left']) => ({
          ...p,
          tabs: p.tabs.map((t) =>
            normalizeLocationKey(t.path).startsWith(drivePrefix)
              ? {
                  ...t,
                  path: fallbackHome,
                  label: deriveTabLabel(fallbackHome),
                  selectedPaths: [],
                  anchorPath: null,
                }
              : t,
          ),
        });
        const nextWs: ExplorerWorkspaceState = {
          ...prevWs,
          left: rewritePane(prevWs.left),
          right: rewritePane(prevWs.right),
        };
        workspaceRef.current = nextWs;
        setWorkspace(nextWs);
        scheduleSessionSave();
        if (!tauriEnv) {
          setSidebarMeta((prev) => ({
            ...prev,
            drives: prev.drives.filter((d) => d.path !== drive.path),
          }));
        } else {
          handleRefreshActive();
        }
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        setEjectingDrive(null);
      }
    },
    [ejectingDrive, tauriEnv, scheduleSessionSave, handleRefreshActive, showToast],
  );

  // Breadcrumb per-segment subfolder dropdown (`list_subfolders`)
  const handleToggleCrumbDropdown = useCallback(
    async (segmentPath: string, buttonEl: HTMLButtonElement, activeChildPath?: string) => {
      if (crumbDropdown?.kind === 'subfolders' && crumbDropdown.segmentPath === segmentPath) {
        setCrumbDropdown(null);
        return;
      }
      const rect = buttonEl.getBoundingClientRect();
      setMoreMenuPos(null);
      setCreateMenuPos(null);
      setFilterPopoverPos(null);
      setFavPlusMenuPos(null);
      setFavCtxMenu(null);
      setFavStylePopover(null);
      setContextMenu(null);
      setCrumbDropdown({
        kind: 'subfolders',
        segmentPath,
        activeChildPath,
        anchorLeft: Math.round(rect.left),
        anchorTop: Math.round(rect.bottom + 4),
        loading: true,
        items: [],
      });
      try {
        const items = tauriEnv
          ? await listSubfolders(segmentPath, workspaceRef.current.showHidden)
          : getMockSubfolders(segmentPath, workspaceRef.current.showHidden);
        setCrumbDropdown((prev) =>
          prev && prev.kind === 'subfolders' && prev.segmentPath === segmentPath
            ? { ...prev, loading: false, items }
            : prev,
        );
      } catch (err) {
        setCrumbDropdown(null);
        showToast(formatIpcError(err));
      }
    },
    [crumbDropdown?.kind, crumbDropdown?.segmentPath, tauriEnv, showToast],
  );

  // Collapsed breadcrumb overflow (`…`) dropdown showing hidden ancestor folders above (nearest parent first)
  const handleToggleAncestorsDropdown = useCallback(
    (ancestors: readonly BreadcrumbPart[], buttonEl: HTMLButtonElement) => {
      if (crumbDropdown?.kind === 'ancestors') {
        setCrumbDropdown(null);
        return;
      }
      const rect = buttonEl.getBoundingClientRect();
      setMoreMenuPos(null);
      setCreateMenuPos(null);
      setFilterPopoverPos(null);
      setFavPlusMenuPos(null);
      setFavCtxMenu(null);
      setFavStylePopover(null);
      setContextMenu(null);
      setCrumbDropdown({
        kind: 'ancestors',
        segmentPath: '__ancestors__',
        anchorLeft: Math.round(rect.left),
        anchorTop: Math.round(rect.bottom + 4),
        loading: false,
        items: [...ancestors].reverse(),
      });
    },
    [crumbDropdown?.kind],
  );

  // Editable path submit (`Ctrl+L` / `Alt+D`)
  const startPathEdit = useCallback(() => {
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    const curPath = getEffectiveCurrentPath();
    setPathDraft(isNewTabLocation(curPath) ? '' : curPath);
    setPathEditing(true);
    requestAnimationFrame(() => {
      const inp = pathInputRef.current;
      if (inp) {
        inp.focus();
        inp.select();
      }
    });
  }, [getEffectiveCurrentPath]);

  const commitPathEdit = useCallback(async () => {
    const target = pathDraft.trim();
    if (!target) {
      setPathEditing(false);
      return;
    }
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    if (normalizeLocationKey(target) === normalizeLocationKey(getEffectiveCurrentPath())) {
      setPathEditing(false);
      return;
    }
    // Validate path before replacing current listing so invalid typed paths preserve current listing!
    try {
      const res = tauriEnv
        ? await listDirectory(target, {
            sortBy: tab.sortBy,
            sortDir: tab.sortDir,
            showHidden: ws.showHidden,
          })
        : getMockDirectoryListing(target, {
            sortBy: tab.sortBy,
            sortDir: tab.sortDir,
            showHidden: ws.showHidden,
          });
      setTabRecords((prev) => ({
        ...prev,
        [tab.id]: { listing: res, loading: false, error: null },
      }));
      setSidebarMeta({ drives: res.drives, quickRoots: res.quickRoots });
      setPathEditing(false);
      cancelSearchAndFolderWorkForNav();
      if (pane === 'left') {
        setMillerTrail((prev) => syncMillerTrailToPath(prev, res.currentPath));
      }
      updateWorkspace((prev) => navigateTabInPane(prev, pane, tab.id, res.currentPath));
    } catch (err) {
      showToast(formatIpcError(err));
      setPathEditing(false);
    }
  }, [pathDraft, tauriEnv, getEffectiveCurrentPath, cancelSearchAndFolderWorkForNav, updateWorkspace, showToast]);

  // Pointer-event drag-reorder for tabs (AD-9 §4) — StrictMode-pure with ref mirror & non-committing cancel.
  // Also activates the pressed tab immediately on left-button down so rapid clicks with slight mouse drift are never swallowed.
  const handleTabPointerDown = useCallback(
    (pane: ExplorerPaneId, tabId: string, e: React.PointerEvent<HTMLButtonElement>) => {
      if (e.button !== 0) return;
      if ((e.target as HTMLElement | null)?.closest('.exp-tab-close')) return;
      handleActivateTabAction(pane, tabId);
      const initial: TabDragState = {
        pane,
        fromId: tabId,
        startX: e.clientX,
        startY: e.clientY,
        active: false,
        overId: null,
        position: 'before',
      };
      tabDragRef.current = initial;
      setTabDrag(initial);
    },
    [handleActivateTabAction],
  );

  const isTabDragging = tabDrag !== null;
  useEffect(() => {
    if (!isTabDragging) return;
    const onPointerMove = (e: PointerEvent) => {
      const prev = tabDragRef.current;
      if (!prev) return;
      const dist = Math.hypot(e.clientX - prev.startX, e.clientY - prev.startY);
      const active = prev.active || dist >= DRAG_THRESHOLD_PX;
      if (!active) return;
      const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
      const dropEl = el?.closest<HTMLElement>('[data-tab-drop-id]');
      let next: TabDragState;
      if (dropEl && dropEl.dataset.tabDropPane === prev.pane) {
        const rect = dropEl.getBoundingClientRect();
        const pos: 'before' | 'after' = e.clientX > rect.left + rect.width / 2 ? 'after' : 'before';
        next = {
          ...prev,
          active: true,
          overId: dropEl.dataset.tabDropId ?? null,
          position: pos,
        };
      } else {
        next = { ...prev, active: true, overId: null };
      }
      if (
        next.active !== prev.active ||
        next.overId !== prev.overId ||
        next.position !== prev.position
      ) {
        tabDragRef.current = next;
        setTabDrag(next);
      }
    };
    const onPointerUp = () => {
      const cur = tabDragRef.current;
      tabDragRef.current = null;
      setTabDrag(null);
      if (cur?.active && cur.overId && cur.overId !== cur.fromId) {
        updateWorkspace((ws) =>
          reorderTabs(ws, cur.pane, cur.fromId, cur.overId!, cur.position),
        );
      }
    };
    const onPointerCancel = () => {
      tabDragRef.current = null;
      setTabDrag(null);
    };
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    window.addEventListener('pointercancel', onPointerCancel);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerCancel);
    };
  }, [isTabDragging, updateWorkspace]);

  // Pointer-event drag-reorder for sidebar favorites (AD-9 §4) — StrictMode-pure with ref mirror & non-committing cancel
  const handleFavPointerDown = useCallback(
    (favId: string, e: React.PointerEvent<HTMLButtonElement>) => {
      if (e.button !== 0) return;
      if ((e.target as HTMLElement | null)?.closest('.exp-fav-unpin')) return;
      const initial: FavDragState = {
        fromId: favId,
        startY: e.clientY,
        active: false,
        overId: null,
        position: 'before',
      };
      favDragRef.current = initial;
      setFavDrag(initial);
    },
    [],
  );

  const isFavDragging = favDrag !== null;
  useEffect(() => {
    if (!isFavDragging) return;
    const onPointerMove = (e: PointerEvent) => {
      const prev = favDragRef.current;
      if (!prev) return;
      const active = prev.active || Math.abs(e.clientY - prev.startY) >= DRAG_THRESHOLD_PX;
      if (!active) return;
      const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
      const dropEl = el?.closest<HTMLElement>('[data-fav-drop-id]');
      let next: FavDragState;
      if (dropEl) {
        const rect = dropEl.getBoundingClientRect();
        const pos: 'before' | 'after' = e.clientY > rect.top + rect.height / 2 ? 'after' : 'before';
        next = {
          ...prev,
          active: true,
          overId: dropEl.dataset.favDropId ?? null,
          position: pos,
        };
      } else {
        next = { ...prev, active: true, overId: null };
      }
      if (
        next.active !== prev.active ||
        next.overId !== prev.overId ||
        next.position !== prev.position
      ) {
        favDragRef.current = next;
        setFavDrag(next);
      }
    };
    const onPointerUp = () => {
      const cur = favDragRef.current;
      favDragRef.current = null;
      setFavDrag(null);
      if (cur?.active) {
        suppressFavClickUntilRef.current =
          typeof performance !== 'undefined' ? performance.now() + 260 : Date.now() + 260;
        if (cur.overId && cur.overId !== cur.fromId) {
          const fromId = cur.fromId;
          const overId = cur.overId;
          const pos = cur.position;
          updateWorkspace(
            (ws) => ({
              ...ws,
              favorites: reorderFavorites(ws.favorites, fromId, overId, pos),
            }),
            false,
          );
          commitSharedMutation({ op: 'reorderFavorites', fromId, overId, position: pos });
        }
      }
    };
    const onPointerCancel = () => {
      favDragRef.current = null;
      setFavDrag(null);
    };
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    window.addEventListener('pointercancel', onPointerCancel);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerCancel);
    };
  }, [isFavDragging, updateWorkspace]);

  // Pane entry callbacks
  const handleSelectEntry = useCallback(
    (pane: ExplorerPaneId, tabId: string, entry: FileEntry, e: React.MouseEvent) => {
      const ws = workspaceRef.current;
      const curActivePane = ws.dualPane ? ws.activePane : 'left';
      const entries =
        pane === curActivePane
          ? activeDisplayEntriesRef.current
          : (tabRecordsRef.current[tabId]?.listing?.entries ?? []);
      updateWorkspace(
        (prev) => {
          const tab = getPaneState(prev, pane).tabs.find((t) => t.id === tabId);
          if (!tab) return prev;
          const nextSel = applySelectionClick(
            entries,
            tab.selectedPaths,
            tab.anchorPath,
            entry.path,
            { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey },
          );
          return updateTabInPane(setActivePane(prev, pane), pane, tabId, (t) => ({
            ...t,
            selectedPaths: nextSel.selectedPaths,
            anchorPath: nextSel.anchorPath,
          }));
        },
        false,
      );
    },
    [updateWorkspace],
  );

  const handleClearSelection = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      clearTypeAhead();
      updateWorkspace(
        (prev) => {
          const tab = getPaneState(prev, pane).tabs.find((t) => t.id === tabId);
          if (!tab || (tab.selectedPaths.length === 0 && tab.anchorPath === null)) {
            return prev;
          }
          return updateTabInPane(prev, pane, tabId, (t) => ({
            ...t,
            selectedPaths: [],
            anchorPath: null,
          }));
        },
        false,
      );
    },
    [clearTypeAhead, updateWorkspace],
  );

  const handleOpenTabContextMenu = useCallback(
    (pane: ExplorerPaneId, tab: ExplorerTabState, e: React.MouseEvent<HTMLButtonElement>) => {
      e.preventDefault();
      e.stopPropagation();
      closeContextMenu();
      closeAllAuxMenus();
      setTabCtxMenu({ pane, tab, anchorX: e.clientX, anchorY: e.clientY });
    },
    [closeContextMenu, closeAllAuxMenus],
  );

  const handleOpenInNewExplorerWindow = useCallback(
    (targetPath?: string | null) => {
      const clean = targetPath && !isNewTabLocation(targetPath) ? targetPath : null;
      if (tauriEnv) {
        void openNewExplorerWindow(clean).catch((err) => showToast(formatIpcError(err)));
      } else {
        showToast(clean ? `Новое окно: ${deriveTabLabel(clean)}` : 'Новое окно Obsidian Explorer');
      }
    },
    [tauriEnv, showToast],
  );

  const handleOpenTagEditor = useCallback(
    (opts: { mode: 'create' | 'edit'; tag?: ExplorerTagDef; anchorX: number; anchorY: number }) => {
      closeContextMenu();
      closeAllAuxMenus();
      const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
      const vh = typeof window !== 'undefined' ? window.innerHeight : 800;
      setTagEditorPopover({
        mode: opts.mode,
        tagId: opts.tag?.id,
        label: opts.tag?.label ?? '',
        color: opts.tag?.color ?? FAVORITE_COLOR_SWATCHES[0].color,
        left: Math.max(8, Math.min(opts.anchorX, vw - 294)),
        top: Math.max(8, Math.min(opts.anchorY, vh - 262)),
      });
      requestAnimationFrame(() => {
        tagEditorInputRef.current?.focus();
        tagEditorInputRef.current?.select();
      });
    },
    [closeContextMenu, closeAllAuxMenus],
  );

  const handleSaveTagEditor = useCallback(() => {
    setTagEditorPopover((cur) => {
      if (!cur) return null;
      const cleanLabel = cur.label.trim();
      if (!cleanLabel) return cur;
      if (cur.mode === 'create') {
        const preview = addTagDef(workspaceRef.current.tagDefs, cleanLabel, cur.color);
        if (!preview.created) {
          showToast('Достигнут лимит тегов (32)');
          return null;
        }
        const createdTag = preview.created;
        updateWorkspace((prev) => {
          const added = addTagDef(prev.tagDefs, cleanLabel, cur.color);
          return added.created ? { ...prev, tagDefs: added.tagDefs } : prev;
        }, false);
        commitSharedMutation({ op: 'addTagDef', tag: createdTag });
        showToast(`Тег «${cleanLabel}» создан`);
      } else if (cur.tagId) {
        const editId = cur.tagId;
        updateWorkspace((prev) => {
          const nextTagDefs = updateTagDef(prev.tagDefs, editId, {
            label: cleanLabel,
            color: cur.color,
          });
          const refreshPaneLabels = (pane: ExplorerWorkspaceState['left']) => ({
            ...pane,
            tabs: pane.tabs.map((t) =>
              isTagLocation(t.path)
                ? { ...t, label: deriveTabLabel(t.path, nextTagDefs) }
                : t,
            ),
          });
          return {
            ...prev,
            tagDefs: nextTagDefs,
            left: refreshPaneLabels(prev.left),
            right: refreshPaneLabels(prev.right),
          };
        }, false);
        commitSharedMutation({
          op: 'updateTagDef',
          tagId: editId,
          label: cleanLabel,
          color: cur.color,
        });
        showToast(`Тег «${cleanLabel}» обновлён`);
      }
      return null;
    });
  }, [updateWorkspace, commitSharedMutation, showToast]);

  const handleDeleteTag = useCallback(
    (tag: ExplorerTagDef) => {
      if (workspaceRef.current.tagDefs.length <= 1) {
        showToast('Нельзя удалить последний тег');
        return;
      }
      updateWorkspace((prev) => deleteTagDef(prev, tag.id), false);
      commitSharedMutation({ op: 'deleteTagDef', tagId: tag.id });
      showToast(`Тег «${tag.label}» удалён`);
    },
    [updateWorkspace, commitSharedMutation, showToast],
  );

  const handleConfirmEmptyTrash = useCallback(() => {
    if (emptyingTrash) return;
    setEmptyingTrash(true);
    void (async () => {
      try {
        if (tauriEnv) {
          await emptyRecycleBin();
        }
        if (!mountedRef.current) return;
        setEmptyTrashConfirmOpen(false);
        showToast('Корзина очищена');
        const ws = workspaceRef.current;
        const leftTab = getActiveTab(ws, 'left');
        if (normalizeLocationKey(leftTab.path) === VIRTUAL_TRASH_URI) {
          void fetchListingForTab('left', leftTab.id, leftTab.path, {
            sortBy: leftTab.sortBy,
            sortDir: leftTab.sortDir,
            showHidden: ws.showHidden,
          });
        }
        if (ws.dualPane && ws.right.tabs.length > 0) {
          const rightTab = getActiveTab(ws, 'right');
          if (normalizeLocationKey(rightTab.path) === VIRTUAL_TRASH_URI) {
            void fetchListingForTab('right', rightTab.id, rightTab.path, {
              sortBy: rightTab.sortBy,
              sortDir: rightTab.sortDir,
              showHidden: ws.showHidden,
            });
          }
        }
      } catch (err) {
        if (mountedRef.current) {
          showToast(formatIpcError(err));
        }
      } finally {
        if (mountedRef.current) {
          setEmptyingTrash(false);
        }
      }
    })();
  }, [emptyingTrash, tauriEnv, showToast, fetchListingForTab]);

  const handleOpenEntry = useCallback(
    (pane: ExplorerPaneId, tabId: string, entry: FileEntry) => {
      if (entry.isDir) {
        navigatePaneTab(pane, tabId, entry.path);
      } else if (tauriEnv) {
        void fsOpenItem(entry.path).catch((err) => showToast(formatIpcError(err)));
      } else {
        showToast(`Открытие файла: ${entry.name}`);
      }
    },
    [navigatePaneTab, tauriEnv, showToast],
  );

  const handleOpenInspectedEntry = useCallback(
    (entry: FileEntry) => {
      const ws = workspaceRef.current;
      const pane = ws.dualPane ? ws.activePane : 'left';
      const tab = getActiveTab(ws, pane);
      handleOpenEntry(pane, tab.id, entry);
    },
    [handleOpenEntry],
  );

  const handleMiddleOpenFolder = useCallback(
    (pane: ExplorerPaneId, entry: FileEntry) => {
      if (!entry.isDir) return;
      const ws = workspaceRef.current;
      const nextWs = openNewTab(ws, pane, entry.path, { activate: false });
      if (nextWs === ws) return;
      const nextPane = getPaneState(nextWs, pane);
      const created = nextPane.tabs[nextPane.tabs.length - 1];
      if (created) {
        const cacheKey = makeListingCacheKey(
          entry.path,
          nextWs.showHidden,
          created.sortBy,
          created.sortDir,
        );
        const cached = cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined;
        setTabRecords((prev) => ({
          ...prev,
          [created.id]: cached
            ? { listing: cached, loading: false, error: null }
            : { listing: null, loading: true, error: null },
        }));
      }
      workspaceRef.current = nextWs;
      setWorkspace(nextWs);
      scheduleSessionSave();
      showToast(`Открыто в новой вкладке: ${entry.name}`);
    },
    [makeListingCacheKey, scheduleSessionSave, showToast],
  );

  const handleHubNavigate = useCallback(
    (pane: ExplorerPaneId, tabId: string, targetPath: string, inNewTab = false) => {
      const clean = targetPath.trim();
      if (!clean) return;
      if (inNewTab) {
        handleNewTabAction(pane, clean);
        return;
      }
      navigatePaneTab(pane, tabId, clean);
    },
    [handleNewTabAction, navigatePaneTab],
  );

  const handleHubOpenFile = useCallback(
    (entry: FileEntry) => {
      if (tauriEnv) {
        void fsOpenItem(entry.path).catch((err) => showToast(formatIpcError(err)));
      } else {
        showToast(`Открытие файла: ${entry.name}`);
      }
    },
    [tauriEnv, showToast],
  );

  const handleHubRevealFileFolder = useCallback(
    (pane: ExplorerPaneId, tabId: string, entry: FileEntry, inNewTab = false) => {
      const parent = extractParentPathLocal(entry.path);
      if (!parent) return;
      if (inNewTab) {
        closeContextMenu();
        cancelSearchAndFolderWorkForNav();
        const ws = workspaceRef.current;
        const nextWs = openNewTab(ws, pane, parent, { activate: true });
        if (nextWs === ws) return;
        const newTab = getActiveTab(nextWs, pane);
        pendingSelectByTabRef.current.set(newTab.id, {
          dirKey: normalizeLocationKey(parent),
          selectPath: entry.path,
          at: Date.now(),
        });
        const cacheKey = makeListingCacheKey(
          parent,
          nextWs.showHidden,
          newTab.sortBy,
          newTab.sortDir,
        );
        const cached = cacheKey ? dirListingCacheRef.current.get(cacheKey) : undefined;
        setTabRecords((prev) => ({
          ...prev,
          [newTab.id]: cached
            ? { listing: cached, loading: false, error: null }
            : { listing: null, loading: true, error: null },
        }));
        workspaceRef.current = nextWs;
        setWorkspace(nextWs);
        scheduleSessionSave();
        return;
      }
      navigatePaneTab(pane, tabId, parent, { selectPath: entry.path });
    },
    [
      closeContextMenu,
      cancelSearchAndFolderWorkForNav,
      makeListingCacheKey,
      navigatePaneTab,
      scheduleSessionSave,
    ],
  );

  const handleSortColumn = useCallback(
    (pane: ExplorerPaneId, tabId: string, field: ExplorerSortBy) => {
      updateWorkspace((prev) => {
        const tab = getPaneState(prev, pane).tabs.find((t) => t.id === tabId);
        if (!tab) return prev;
        const nextDir: ExplorerSortDir =
          tab.sortBy === field
            ? tab.sortDir === 'asc'
              ? 'desc'
              : 'asc'
            : defaultSortDirForField(field);
        return setTabSortAndPersist(prev, pane, tabId, field, nextDir);
      });
    },
    [updateWorkspace],
  );

  const handleScrollChange = useCallback(
    (pane: ExplorerPaneId, tabId: string, scrollTop: number) => {
      setWorkspace((prev) => {
        const next = updateTabInPane(prev, pane, tabId, (t) =>
          Math.abs(t.scrollTop - scrollTop) < 1 ? t : { ...t, scrollTop },
        );
        workspaceRef.current = next;
        return next;
      });
    },
    [],
  );

  // `direction` follows the wheel: -1 (up) enlarges, 1 (down) shrinks.
  const handleWheelZoom = useCallback(
    (viewMode: 'list' | 'grid' | 'columns', direction: -1 | 1) => {
      updateWorkspace((prev) => {
        if (viewMode === 'grid') {
          const nextSize = stepGridTileSize(prev.gridTileSize, direction);
          if (nextSize === prev.gridTileSize) return prev;
          zoomDirtyRef.current.grid = true;
          return { ...prev, gridTileSize: nextSize };
        }
        const nextPct = stepListZoomPct(prev.listZoomPct, direction);
        if (nextPct === prev.listZoomPct) return prev;
        zoomDirtyRef.current.list = true;
        return { ...prev, listZoomPct: nextPct };
      });
    },
    [updateWorkspace],
  );

  const handleResetZoom = useCallback(() => {
    updateWorkspace((prev) => {
      // Read the view from the workspace itself: the keyboard listener holds an older callback.
      const tab = getActiveTab(prev, prev.dualPane ? prev.activePane : 'left');
      const grid = tab.viewMode === 'grid';
      const key = grid ? 'gridTileSize' : 'listZoomPct';
      const value = grid ? GRID_TILE_DEFAULT_PX : LIST_ZOOM_DEFAULT_PCT;
      if (prev[key] === value) return prev;
      zoomDirtyRef.current[grid ? 'grid' : 'list'] = true;
      return { ...prev, [key]: value };
    });
  }, [updateWorkspace]);

  const handleRetryLoad = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      const ws = workspaceRef.current;
      const tab = getPaneState(ws, pane).tabs.find((t) => t.id === tabId);
      if (!tab) return;
      void fetchListingForTab(pane, tab.id, tab.path, {
        sortBy: tab.sortBy,
        sortDir: tab.sortDir,
        showHidden: ws.showHidden,
      });
    },
    [fetchListingForTab],
  );

  const handleGoUpOrHome = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      const ws = workspaceRef.current;
      const tab = getPaneState(ws, pane).tabs.find((t) => t.id === tabId);
      const rec = tabRecordsRef.current[tabId];
      const parent =
        !rec?.error &&
        rec?.listing &&
        tab &&
        normalizeLocationKey(rec.listing.currentPath) === normalizeLocationKey(tab.path)
          ? rec.listing.parentPath
          : null;
      if (parent) {
        navigatePaneTab(pane, tabId, parent);
        return;
      }
      if (tab && canGoBack(tab.history)) {
        const nav = navigateHistoryBack(tab.history);
        if (nav.path && normalizeLocationKey(nav.path) !== normalizeLocationKey(tab.path)) {
          pendingSelectByTabRef.current.delete(tabId);
          setCrumbDropdown(null);
          setPathEditing(false);
          cancelSearchAndFolderWorkForNav();
          updateWorkspace((prev) =>
            navigateTabInPane(prev, pane, tabId, nav.path!, { nextHistory: nav.state }),
          );
          return;
        }
      }
      const fallbackHome =
        sidebarMetaRef.current.quickRoots.find((r) => r.kind === 'home')?.path ??
        (tauriEnv ? '' : MOCK_DEFAULT_PATH);
      if (fallbackHome) {
        navigatePaneTab(pane, tabId, fallbackHome);
        return;
      }
      if (tauriEnv && tab) {
        pendingSelectByTabRef.current.delete(tabId);
        setCrumbDropdown(null);
        setPathEditing(false);
        cancelSearchAndFolderWorkForNav();
        void fetchListingForTab(pane, tabId, '', {
          sortBy: tab.sortBy,
          sortDir: tab.sortDir,
          showHidden: ws.showHidden,
        });
      }
    },
    [
      navigatePaneTab,
      cancelSearchAndFolderWorkForNav,
      updateWorkspace,
      fetchListingForTab,
      tauriEnv,
    ],
  );

  const handleConsumePendingScroll = useCallback((seq: number) => {
    setPendingScroll((prev) => (prev && prev.seq === seq ? null : prev));
  }, []);

  // ======================= STORY 2.3: FILE OPS, UNDO, TRANSFERS, PROPERTIES & 3-PATH DND =======================

  const inspectorSelectedEntriesRef = useRef<FileEntry[]>([]);
  inspectorSelectedEntriesRef.current = inspectorSelectedEntries;

  const refreshUndoStatus = useCallback(() => {
    if (tauriEnv) {
      void fsGetUndoStatus()
        .then((st) => {
          if (mountedRef.current) setUndoStatus(st);
        })
        .catch(() => {});
    } else {
      setUndoStatus(mockGetUndoStatus());
    }
  }, [tauriEnv]);

  const syncCutClipboardState = useCallback(() => {
    if (tauriEnv) {
      void fsGetClipboardFiles()
        .then((clip) => {
          if (!mountedRef.current) return;
          clipboardHasFilesRef.current = clip.paths.length > 0 && clip.operation !== 'none';
          if (clip.operation === 'cut' && clip.paths.length > 0) {
            setCutPathSet(new Set(clip.paths.map(normalizeLocationKey)));
          } else {
            setCutPathSet((prev) => (prev.size === 0 ? prev : new Set()));
          }
        })
        .catch(() => {});
    } else {
      const clip = mockGetClipboardFiles();
      clipboardHasFilesRef.current = clip.paths.length > 0 && clip.operation !== 'none';
      if (clip.operation === 'cut' && clip.paths.length > 0) {
        setCutPathSet(new Set(clip.paths.map(normalizeLocationKey)));
      } else {
        setCutPathSet((prev) => (prev.size === 0 ? prev : new Set()));
      }
    }
  }, [tauriEnv]);

  syncClipboardRef.current = syncCutClipboardState;

  useEffect(() => {
    if (!hydrated) return;
    refreshUndoStatus();
    syncCutClipboardState();
  }, [hydrated, refreshUndoStatus, syncCutClipboardState]);

  const refreshDirectoriesAfterMutation = useCallback(
    async (
      dirs: readonly string[],
      opts?: {
        selectPaths?: string[] | null;
        targetDirForSelect?: string | null;
      },
    ) => {
      const dirKeys = new Set(dirs.map(normalizeLocationKey).filter(Boolean));
      const refreshAll = dirKeys.size === 0;

      setFolderSizeMap((prev) => {
        if (refreshAll) return {};
        let mutated = false;
        const next: Record<string, FolderSizeUpdate> = {};
        for (const [k, v] of Object.entries(prev)) {
          let hit = false;
          for (const dk of dirKeys) {
            if (isPathWithinDir(dk, k) || isPathWithinDir(k, dk)) {
              hit = true;
              break;
            }
          }
          if (hit) mutated = true;
          else next[k] = v;
        }
        return mutated ? next : prev;
      });
      failedThumbsRef.current.clear();
      setFailedThumbKeys(new Set());

      const wsNow = workspaceRef.current;
      const tasks: Array<Promise<unknown>> = [];
      const selectList = opts?.selectPaths?.filter(Boolean) ?? [];
      const selectTargetKey = opts?.targetDirForSelect
        ? normalizeLocationKey(opts.targetDirForSelect)
        : selectList[0]
          ? normalizeLocationKey(extractParentPathLocal(selectList[0]) ?? '')
          : '';

      const leftTab = getActiveTab(wsNow, 'left');
      const leftKey = normalizeLocationKey(leftTab.path);
      if (refreshAll || dirKeys.has(leftKey) || Boolean(getTagIdFromLocation(leftTab.path))) {
        tasks.push(
          fetchListingForTab('left', leftTab.id, leftTab.path, {
            sortBy: leftTab.sortBy,
            sortDir: leftTab.sortDir,
            showHidden: wsNow.showHidden,
            silent: true,
            recordVisit: false,
            selectAfterLoad:
              selectList.length === 1 && selectTargetKey === leftKey ? selectList[0] : null,
          }),
        );
      }

      if (wsNow.dualPane && wsNow.right.tabs.length > 0) {
        const rightTab = getActiveTab(wsNow, 'right');
        const rightKey = normalizeLocationKey(rightTab.path);
        if (refreshAll || dirKeys.has(rightKey) || Boolean(getTagIdFromLocation(rightTab.path))) {
          tasks.push(
            fetchListingForTab('right', rightTab.id, rightTab.path, {
              sortBy: rightTab.sortBy,
              sortDir: rightTab.sortDir,
              showHidden: wsNow.showHidden,
              silent: true,
              recordVisit: false,
              selectAfterLoad:
                selectList.length === 1 && selectTargetKey === rightKey ? selectList[0] : null,
            }),
          );
        }
      }

      if (isTabInMillerMode(wsNow, leftTab)) {
        for (const colPath of millerTrailRef.current.columnPaths) {
          const ck = normalizeLocationKey(colPath);
          if (refreshAll || dirKeys.has(ck)) {
            tasks.push(
              fetchMillerColumn(colPath, {
                sortBy: leftTab.sortBy,
                sortDir: leftTab.sortDir,
                showHidden: wsNow.showHidden,
                silent: true,
              }),
            );
          }
        }
      }

      await Promise.all(tasks);
      if (!mountedRef.current) return;

      // Restore multi-item selection after batch rename / paste / undo
      if (selectList.length > 1 && selectTargetKey) {
        const wsAfter = workspaceRef.current;
        const activePane = wsAfter.dualPane ? wsAfter.activePane : 'left';
        const curTab = getActiveTab(wsAfter, activePane);
        if (normalizeLocationKey(curTab.path) === selectTargetKey) {
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, activePane, curTab.id, (t) => ({
                ...t,
                selectedPaths: selectList,
                anchorPath: selectList[0],
              })),
            false,
          );
          scrollSeqRef.current += 1;
          setPendingScroll({ tabId: curTab.id, path: selectList[0], seq: scrollSeqRef.current });
        }
      }

      setInspectorRefreshNonce((n) => n + 1);
      refreshUndoStatus();
    },
    [fetchListingForTab, fetchMillerColumn, updateWorkspace, refreshUndoStatus],
  );

  const getExistingNamesInDir = useCallback((dirPath: string): string[] => {
    const key = normalizeLocationKey(dirPath);
    const millerRec = millerRecordsRef.current[key];
    if (millerRec?.listing) {
      return millerRec.listing.entries.map((e) => e.name);
    }
    for (const rec of Object.values(tabRecordsRef.current)) {
      if (rec?.listing && normalizeLocationKey(rec.listing.currentPath) === key) {
        return rec.listing.entries.map((e) => e.name);
      }
    }
    return [];
  }, []);

  const startSingleRename = useCallback((entry: FileEntry, selectFull = false) => {
    if (isVirtualLocation(entry.path)) {
      showToast('Нельзя переименовать виртуальный раздел');
      return;
    }
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    setCreateMenuPos(null);
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    setRenameState({
      pane,
      tabId: tab.id,
      path: entry.path,
      originalName: entry.name,
      isDir: entry.isDir,
      draft: entry.name,
      error: null,
      selectFull,
      committing: false,
    });
  }, [showToast]);

  const cancelInlineRename = useCallback(() => {
    setRenameState(null);
  }, []);

  const handleRenameDraftChange = useCallback((value: string) => {
    setRenameState((prev) => {
      if (!prev) return null;
      const check = validateWindowsFilenameClient(value);
      return {
        ...prev,
        draft: value,
        error: value === prev.originalName ? null : check.error,
      };
    });
  }, []);

  const commitInlineRename = useCallback(
    (fromBlur = false) => {
      const cur = renameStateRef.current;
      if (!cur || cur.committing) return;
      const trimmed = cur.draft.trim();
      if (!trimmed || trimmed === cur.originalName) {
        setRenameState(null);
        return;
      }
      const check = validateWindowsFilenameClient(trimmed);
      if (!check.valid) {
        if (fromBlur) {
          setRenameState(null);
          return;
        }
        setRenameState((prev) => (prev ? { ...prev, error: check.error } : null));
        return;
      }

      setRenameState((prev) => (prev ? { ...prev, committing: true, error: null } : null));
      void (async () => {
        try {
          const renamed = tauriEnv
            ? await fsRenameItem(cur.path, check.trimmed)
            : mockRenameItem(cur.path, check.trimmed);
          if (!mountedRef.current) return;
          setRenameState(null);
          updateWorkspace(
            (prev) => ({
              ...prev,
              fileTags: rewriteFileTagsForRenames(prev.fileTags, [
                { oldPath: cur.path, newPath: renamed.path },
              ]),
            }),
            false,
          );
          commitSharedMutation({
            op: 'rewriteFileTagsForRenames',
            renames: [[cur.path, renamed.path]],
          });
          const parentDir = extractParentPathLocal(renamed.path);

          // Update Miller trail (including descendant column paths when renaming a drilled-open folder)
          const wsNow = workspaceRef.current;
          const leftTab = getActiveTab(wsNow, 'left');
          if (!wsNow.dualPane && leftTab.viewMode === 'columns') {
            setMillerTrail((prev) => {
              const oldKey = normalizeLocationKey(cur.path);
              const nextCols = prev.columnPaths.map((cp) =>
                rewriteRenamedPathPrefix(cp, oldKey, renamed.path),
              );
              const nextSel: Record<number, string> = {};
              for (const [k, v] of Object.entries(prev.selectedByCol)) {
                nextSel[Number(k)] = rewriteRenamedPathPrefix(v, oldKey, renamed.path);
              }
              return {
                ...prev,
                columnPaths: nextCols,
                selectedByCol: nextSel,
                focusedEntryPath: prev.focusedEntryPath
                  ? rewriteRenamedPathPrefix(prev.focusedEntryPath, oldKey, renamed.path)
                  : prev.focusedEntryPath,
              };
            });
          }

          await refreshDirectoriesAfterMutation(parentDir ? [parentDir] : [], {
            selectPaths: [renamed.path],
            targetDirForSelect: parentDir,
          });
        } catch (err) {
          if (!mountedRef.current) return;
          const msg = formatIpcError(err);
          if (fromBlur) {
            setRenameState(null);
            showToast(msg);
          } else {
            setRenameState((prev) => (prev ? { ...prev, committing: false, error: msg } : null));
          }
        }
      })();
    },
    [tauriEnv, updateWorkspace, refreshDirectoriesAfterMutation, showToast],
  );

  const handleCreateItem = useCallback(
    (kind: 'folder' | 'txt' | 'md' | 'custom', explicitDir?: string) => {
      setCreateMenuPos(null);
      setCrumbDropdown(null);
      setMoreMenuPos(null);
      setFilterPopoverPos(null);

      const targetDir = explicitDir ?? getEffectiveCurrentPath();
      if (!targetDir || isVirtualLocation(targetDir)) {
        showToast('Создание недоступно в виртуальном разделе');
        return;
      }

      const isDir = kind === 'folder';
      const baseName =
        kind === 'folder'
          ? 'Новая папка'
          : kind === 'md'
            ? 'Заметка.md'
            : kind === 'custom'
              ? 'Новый файл.txt'
              : 'Новый документ.txt';

      const existing = getExistingNamesInDir(targetDir);
      let candidate = nextUniqueMockName(existing, baseName, isDir, 'create');

      void (async () => {
        try {
          let created: FileEntry | null = null;
          let lastErr: unknown = null;
          for (let attempt = 0; attempt < 16; attempt += 1) {
            try {
              if (tauriEnv) {
                created = isDir
                  ? await fsCreateFolder(targetDir, candidate)
                  : await fsCreateFile(targetDir, candidate, '');
              } else {
                created = isDir
                  ? mockCreateFolder(targetDir, candidate)
                  : mockCreateFile(targetDir, candidate, '');
              }
              break;
            } catch (err) {
              lastErr = err;
              const msg = formatIpcError(err).toLowerCase();
              if (msg.includes('уже существует') || msg.includes('already exists')) {
                existing.push(candidate);
                candidate = nextUniqueMockName(existing, baseName, isDir, 'create');
                continue;
              }
              throw err;
            }
          }
          if (!created) {
            throw lastErr ?? new Error('Не удалось создать объект');
          }
          if (!mountedRef.current) return;

          // Clear local search filter if it would hide the freshly created item
          if (isSearchOrFilterActive(filterRef.current)) {
            handleResetSearch();
          }

          await refreshDirectoriesAfterMutation([targetDir], {
            selectPaths: [created.path],
            targetDirForSelect: targetDir,
          });
          if (!mountedRef.current) return;

          const wsNow = workspaceRef.current;
          const leftTab = getActiveTab(wsNow, 'left');
          if (!wsNow.dualPane && leftTab.viewMode === 'columns') {
            const targetKey = normalizeLocationKey(targetDir);
            const colIdx = millerTrailRef.current.columnPaths.findIndex(
              (cp) => normalizeLocationKey(cp) === targetKey,
            );
            if (colIdx >= 0) {
              setMillerTrail((prev) => ({
                ...prev,
                activeColIndex: colIdx,
                selectedByCol: { ...prev.selectedByCol, [colIdx]: created!.path },
                focusedEntryPath: created!.path,
                focusedIsFile: !created!.isDir,
              }));
            }
          }

          startSingleRename(created, kind === 'custom');
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [
      getEffectiveCurrentPath,
      getExistingNamesInDir,
      tauriEnv,
      handleResetSearch,
      refreshDirectoriesAfterMutation,
      startSingleRename,
      showToast,
    ],
  );

  const handleTriggerRename = useCallback(() => {
    const selected = inspectorSelectedEntriesRef.current.filter(
      (e) => !isVirtualLocation(e.path),
    );
    if (selected.length === 0) return;
    if (selected.length === 1) {
      startSingleRename(selected[0], false);
    } else {
      setCreateMenuPos(null);
      setMoreMenuPos(null);
      setBatchRenameError(null);
      setBatchRenameEntries(selected);
    }
  }, [startSingleRename]);

  const handleSubmitBatchRename = useCallback(
    (pairs: BatchRenamePair[]) => {
      if (pairs.length === 0 || batchRenameSubmitting) return;
      setBatchRenameSubmitting(true);
      setBatchRenameError(null);
      void (async () => {
        try {
          const result = tauriEnv ? await fsBatchRename(pairs) : mockBatchRename(pairs);
          if (!mountedRef.current) return;
          setBatchRenameSubmitting(false);
          setBatchRenameEntries(null);
          if (result.oldPaths.length === result.newPaths.length && result.oldPaths.length > 0) {
            const renamePairs: Array<[string, string]> = result.oldPaths.map((oldPath, idx) => [
              oldPath,
              result.newPaths[idx],
            ]);
            updateWorkspace(
              (prev) => ({
                ...prev,
                fileTags: rewriteFileTagsForRenames(
                  prev.fileTags,
                  result.oldPaths.map((oldPath, idx) => ({
                    oldPath,
                    newPath: result.newPaths[idx],
                  })),
                ),
              }),
              false,
            );
            commitSharedMutation({ op: 'rewriteFileTagsForRenames', renames: renamePairs });
          }
          const parentDirs = new Set<string>();
          for (const p of [...result.oldPaths, ...result.newPaths]) {
            const par = extractParentPathLocal(p);
            if (par) parentDirs.add(par);
          }
          const primaryParent = result.newPaths[0]
            ? extractParentPathLocal(result.newPaths[0])
            : null;
          await refreshDirectoriesAfterMutation(Array.from(parentDirs), {
            selectPaths: result.newPaths,
            targetDirForSelect: primaryParent,
          });
          showToast(`Переименовано объектов: ${result.renamed.length} (Ctrl+Z — отменить)`);
        } catch (err) {
          if (!mountedRef.current) return;
          setBatchRenameSubmitting(false);
          setBatchRenameError(formatIpcError(err));
        }
      })();
    },
    [batchRenameSubmitting, tauriEnv, updateWorkspace, refreshDirectoriesAfterMutation, showToast],
  );

  const clearTransferDismissTimer = useCallback((jobId: string) => {
    const existing = transferDismissTimersRef.current.get(jobId);
    if (existing !== undefined) {
      window.clearTimeout(existing);
      transferDismissTimersRef.current.delete(jobId);
    }
  }, []);

  const handleDismissTransfer = useCallback(
    (jobId: string) => {
      clearTransferDismissTimer(jobId);
      setTransfersById((prev) => {
        if (!(jobId in prev)) return prev;
        const next = { ...prev };
        delete next[jobId];
        return next;
      });
    },
    [clearTransferDismissTimer],
  );

  const pruneCutPaths = useCallback((pathsToRemove: readonly string[]) => {
    if (pathsToRemove.length === 0) return;
    const removeKeys = new Set(pathsToRemove.map(normalizeLocationKey));
    setCutPathSet((prev) => {
      if (prev.size === 0) return prev;
      let changed = false;
      const next = new Set<string>();
      for (const k of prev) {
        if (removeKeys.has(k)) changed = true;
        else next.add(k);
      }
      return changed ? next : prev;
    });
  }, []);

  const clearCutClipboardAndState = useCallback(() => {
    setCutPathSet(new Set());
    clipboardHasFilesRef.current = false;
    if (tauriEnv) {
      void fsClearClipboardIfCut().catch(() => {});
    } else {
      mockClearClipboardIfCut();
    }
  }, [tauriEnv]);

  const handleTransferEvent = useCallback(
    (ev: TransferProgressEvent) => {
      if (!mountedRef.current) return;
      clearTransferDismissTimer(ev.jobId);

      const isTerminal =
        ev.status === 'completed' || ev.status === 'canceled' || ev.status === 'error';

      if (isTerminal) {
        const wasCutJob = clearCutJobIdsRef.current.delete(ev.jobId);
        const jobSources = transferSourcesByIdRef.current.get(ev.jobId);
        transferSourcesByIdRef.current.delete(ev.jobId);

        if (ev.status === 'completed') {
          if (
            ev.operation === 'move' &&
            jobSources &&
            ev.completedPaths.length === jobSources.length &&
            jobSources.length > 0
          ) {
            const movePairs: Array<[string, string]> = jobSources.map((oldPath, idx) => [
              oldPath,
              ev.completedPaths[idx],
            ]);
            updateWorkspace(
              (prev) => ({
                ...prev,
                fileTags: rewriteFileTagsForRenames(
                  prev.fileTags,
                  jobSources.map((oldPath, idx) => ({
                    oldPath,
                    newPath: ev.completedPaths[idx],
                  })),
                ),
              }),
              false,
            );
            commitSharedMutation({ op: 'rewriteFileTagsForRenames', renames: movePairs });
          }
          if (wasCutJob) {
            clearCutClipboardAndState();
          } else {
            // Track early-completed job IDs in case startExplorerTransfer resolves after fast completion
            if (earlyCompletedTransferIdsRef.current.size >= 64) {
              const oldest = earlyCompletedTransferIdsRef.current.values().next().value;
              if (oldest !== undefined) earlyCompletedTransferIdsRef.current.delete(oldest);
            }
            earlyCompletedTransferIdsRef.current.add(ev.jobId);
            // For unrelated moves (e.g. drag-and-drop), preserve OS cut clipboard and only prune moved source items
            if (ev.operation === 'move' && jobSources && jobSources.length > 0) {
              pruneCutPaths(jobSources);
            }
          }
        }

        const dirs =
          ev.affectedDirs.length > 0
            ? ev.affectedDirs
            : [ev.targetDir, ev.sourceDir].filter(Boolean);
        void refreshDirectoriesAfterMutation(dirs, {
          selectPaths: ev.status === 'completed' ? ev.completedPaths : null,
          targetDirForSelect: ev.targetDir,
        });

        if (ev.visible || ev.status === 'error') {
          setTransfersById((prev) => ({ ...prev, [ev.jobId]: ev }));
          if (ev.status === 'completed' || ev.status === 'canceled') {
            const timerId = window.setTimeout(() => {
              transferDismissTimersRef.current.delete(ev.jobId);
              setTransfersById((prev) => {
                if (!(ev.jobId in prev)) return prev;
                const next = { ...prev };
                delete next[ev.jobId];
                return next;
              });
            }, 1800);
            transferDismissTimersRef.current.set(ev.jobId, timerId);
          }
        } else {
          setTransfersById((prev) => {
            if (!(ev.jobId in prev)) return prev;
            const next = { ...prev };
            delete next[ev.jobId];
            return next;
          });
          if (ev.status === 'completed' && ev.completedPaths.length > 0) {
            if (ev.operation === 'zip') {
              const name = ev.completedPaths[0]?.split(/[\\/]/).filter(Boolean).pop() || 'архив';
              showToast(`Архив создан: ${name}`);
            } else if (ev.operation === 'unzip') {
              const folderName = ev.completedPaths[0]?.split(/[\\/]/).filter(Boolean).pop();
              if (ev.completedPaths.length === 1 && folderName) {
                showToast(`Архив распакован в папку «${folderName}»`);
              } else {
                showToast(`Архив распакован: ${formatObjectCountRu(ev.completedPaths.length)}`);
              }
            } else {
              const verb = ev.operation === 'move' ? 'Перемещено' : 'Скопировано';
              showToast(`${verb}: ${formatObjectCountRu(ev.completedPaths.length)}`);
            }
          }
        }
        return;
      }

      if (ev.visible || ev.status === 'conflict' || ev.status === 'paused') {
        setTransfersById((prev) => ({ ...prev, [ev.jobId]: ev }));
      }
    },
    [
      clearTransferDismissTimer,
      clearCutClipboardAndState,
      pruneCutPaths,
      updateWorkspace,
      refreshDirectoriesAfterMutation,
      showToast,
    ],
  );

  handleTransferEventRef.current = handleTransferEvent;

  const activeTransfer = useMemo(
    () => selectTopVisibleTransfer(transfersById),
    [transfersById],
  );

  const startExplorerTransfer = useCallback(
    (req: TransferRequest, clearCutOnSuccess = false) => {
      if (req.sources.length === 0) return;
      if (isVirtualLocation(req.targetDir)) {
        showToast('Перенос в виртуальный раздел недоступен');
        return;
      }
      void (async () => {
        try {
          const jobId = tauriEnv
            ? await fsStartTransfer(req)
            : mockStartTransfer(req, (ev) => {
                handleTransferEventRef.current(ev);
              });
          const alreadyCompleted = earlyCompletedTransferIdsRef.current.delete(jobId);
          if (alreadyCompleted) {
            if (clearCutOnSuccess) {
              clearCutClipboardAndState();
            } else if (req.mode === 'move') {
              pruneCutPaths(req.sources);
            }
          } else {
            transferSourcesByIdRef.current.set(jobId, req.sources);
            if (clearCutOnSuccess) {
              clearCutJobIdsRef.current.add(jobId);
            }
          }
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, clearCutClipboardAndState, pruneCutPaths, showToast],
  );

  const handleTogglePauseTransfer = useCallback(
    (jobId: string, paused: boolean) => {
      if (tauriEnv) {
        void fsPauseTransfer(jobId, paused).catch((err) => showToast(formatIpcError(err)));
      } else {
        mockPauseTransfer(jobId, paused);
      }
    },
    [tauriEnv, showToast],
  );

  const handleCancelTransfer = useCallback(
    (jobId: string) => {
      if (tauriEnv) {
        void fsCancelTransfer(jobId).catch((err) => showToast(formatIpcError(err)));
      } else {
        mockCancelTransfer(jobId);
      }
    },
    [tauriEnv, showToast],
  );

  const handleResolveTransferConflict = useCallback(
    (jobId: string, action: TransferConflictAction, applyToAll: boolean) => {
      if (tauriEnv) {
        void fsResolveTransferConflict(jobId, action, applyToAll).catch((err) =>
          showToast(formatIpcError(err)),
        );
      } else {
        mockResolveTransferConflict(jobId, action, applyToAll);
      }
    },
    [tauriEnv, showToast],
  );

  const handleClipboardCopyOrCut = useCallback(
    (operation: 'copy' | 'cut') => {
      const selected = inspectorSelectedEntriesRef.current.filter(
        (e) => !isVirtualLocation(e.path),
      );
      if (selected.length === 0) return;
      const paths = selected.map((e) => e.path);
      void (async () => {
        try {
          if (tauriEnv) {
            await fsSetClipboardFiles(paths, operation);
          } else {
            mockSetClipboardFiles(paths, operation);
          }
          if (!mountedRef.current) return;
          clipboardHasFilesRef.current = true;
          if (operation === 'cut') {
            setCutPathSet(new Set(paths.map(normalizeLocationKey)));
            showToast(`Вырезано: ${formatObjectCountRu(paths.length)}`);
          } else {
            setCutPathSet(new Set());
            showToast(`Скопировано в буфер: ${formatObjectCountRu(paths.length)}`);
          }
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, showToast],
  );

  const handleClipboardPaste = useCallback(() => {
    const targetDir = getEffectiveCurrentPath();
    if (!targetDir || isVirtualLocation(targetDir)) {
      showToast('Вставка недоступна в виртуальном разделе');
      return;
    }
    void (async () => {
      try {
        const clip = tauriEnv ? await fsGetClipboardFiles() : mockGetClipboardFiles();
        if (!mountedRef.current) return;
        if (clip.paths.length === 0 || clip.operation === 'none') {
          return;
        }
        startExplorerTransfer(
          {
            sources: clip.paths,
            targetDir,
            mode: clip.operation === 'cut' ? 'move' : 'copy',
          },
          clip.operation === 'cut',
        );
      } catch (err) {
        showToast(formatIpcError(err));
      }
    })();
  }, [getEffectiveCurrentPath, tauriEnv, startExplorerTransfer, showToast]);

  const trashPaths = useCallback(
    (paths: string[]) => {
      const clean = paths.filter((p) => !isVirtualLocation(p));
      if (clean.length === 0) return;
      void (async () => {
        try {
          const count = tauriEnv ? await fsTrashItems(clean) : mockTrashItems(clean);
          if (!mountedRef.current) return;
          updateWorkspace(
            (prev) => ({
              ...prev,
              fileTags: removeFileTagsForPaths(prev.fileTags, clean),
            }),
            false,
          );
          commitSharedMutation({ op: 'removeFileTagsForPaths', paths: clean });
          const parentDirs = new Set<string>([VIRTUAL_TRASH_URI]);
          for (const p of clean) {
            const par = extractParentPathLocal(p);
            if (par) parentDirs.add(par);
          }
          // Remove deleted items from cut highlight set if any
          const deletedKeys = new Set(clean.map(normalizeLocationKey));
          setCutPathSet((prev) => {
            if (prev.size === 0) return prev;
            const next = new Set(prev);
            for (const k of deletedKeys) next.delete(k);
            return next.size === prev.size ? prev : next;
          });
          await refreshDirectoriesAfterMutation(Array.from(parentDirs));
          showToast(`Перемещено в корзину: ${formatObjectCountRu(count)} (Ctrl+Z — отменить)`);
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, updateWorkspace, refreshDirectoriesAfterMutation, showToast],
  );

  const handleTrashSelected = useCallback(() => {
    const selected = inspectorSelectedEntriesRef.current.filter(
      (e) => !isVirtualLocation(e.path),
    );
    if (selected.length === 0) return;
    trashPaths(selected.map((e) => e.path));
  }, [trashPaths]);

  const handleRequestPermanentDelete = useCallback(() => {
    const selected = inspectorSelectedEntriesRef.current.filter(
      (e) => !isVirtualLocation(e.path),
    );
    if (selected.length === 0) return;
    setCreateMenuPos(null);
    setMoreMenuPos(null);
    setPermanentDeleteError(null);
    setPermanentDeleteEntries(selected);
  }, []);

  const handleConfirmPermanentDelete = useCallback(() => {
    if (!permanentDeleteEntries || permanentDeleteSubmitting) return;
    const paths = permanentDeleteEntries.map((e) => e.path);
    setPermanentDeleteSubmitting(true);
    setPermanentDeleteError(null);
    void (async () => {
      try {
        const count = tauriEnv
          ? await fsDeletePermanent(paths, true)
          : mockDeletePermanent(paths, true);
        if (!mountedRef.current) return;
        setPermanentDeleteSubmitting(false);
        setPermanentDeleteEntries(null);
        updateWorkspace(
          (prev) => ({
            ...prev,
            fileTags: removeFileTagsForPaths(prev.fileTags, paths),
          }),
          false,
        );
        commitSharedMutation({ op: 'removeFileTagsForPaths', paths });
        const parentDirs = new Set<string>([VIRTUAL_TRASH_URI, VIRTUAL_RECENT_URI]);
        for (const p of paths) {
          const par = extractParentPathLocal(p);
          if (par) parentDirs.add(par);
        }
        await refreshDirectoriesAfterMutation(Array.from(parentDirs));
        showToast(`Удалено безвозвратно: ${formatObjectCountRu(count)}`);
      } catch (err) {
        if (!mountedRef.current) return;
        setPermanentDeleteSubmitting(false);
        setPermanentDeleteError(formatIpcError(err));
      }
    })();
  }, [permanentDeleteEntries, permanentDeleteSubmitting, tauriEnv, updateWorkspace, refreshDirectoriesAfterMutation, showToast]);

  const handleUndoLast = useCallback(() => {
    setMoreMenuPos(null);
    void (async () => {
      try {
        const res = tauriEnv ? await fsUndoLast() : mockUndoLast();
        if (!mountedRef.current) return;
        if (!res.undone) {
          refreshUndoStatus();
          showToast('Нечего отменять');
          return;
        }
        const primaryParent = res.restoredPaths[0]
          ? extractParentPathLocal(res.restoredPaths[0])
          : null;
        await refreshDirectoriesAfterMutation(res.affectedDirs, {
          selectPaths: res.restoredPaths,
          targetDirForSelect: primaryParent,
        });
        showToast(`Отменено: ${res.label ?? 'последнее действие'}`);
      } catch (err) {
        showToast(formatIpcError(err));
        refreshUndoStatus();
      }
    })();
  }, [tauriEnv, refreshDirectoriesAfterMutation, refreshUndoStatus, showToast]);

  // Properties modal (Alt+Enter) sharing Rust/mock SHA-256 LRU cache & folder-size manager
  const cancelPropertiesSha256 = useCallback(() => {
    if (propsMockShaTimerRef.current !== null) {
      window.clearTimeout(propsMockShaTimerRef.current);
      propsMockShaTimerRef.current = null;
    }
    if (propsShaReqIdRef.current) {
      const reqId = propsShaReqIdRef.current;
      propsShaReqIdRef.current = null;
      if (tauriEnv) {
        void fsCancelSha256(reqId).catch(() => {});
      }
    }
    setPropertiesShaComputing(false);
  }, [tauriEnv]);

  const cancelPropertiesFolderSize = useCallback(() => {
    if (propsMockFolderTimerRef.current !== null) {
      window.clearTimeout(propsMockFolderTimerRef.current);
      propsMockFolderTimerRef.current = null;
    }
    if (propsFolderReqIdRef.current) {
      const reqId = propsFolderReqIdRef.current;
      propsFolderReqIdRef.current = null;
      if (tauriEnv) {
        void explorerCancelFolderSizes(reqId).catch(() => {});
      }
    }
    setPropertiesFolderSizeComputing(false);
  }, [tauriEnv]);

  const closePropertiesModal = useCallback(() => {
    propsSeqRef.current += 1;
    cancelPropertiesSha256();
    cancelPropertiesFolderSize();
    propertiesTargetPathRef.current = null;
    setPropertiesPaths(null);
    setPropertiesDetails(null);
    setPropertiesError(null);
    setPropertiesSha256(null);
    setPropertiesShaError(null);
    setPropertiesAttrSaving(false);
  }, [cancelPropertiesSha256, cancelPropertiesFolderSize]);

  const loadPropertiesForPaths = useCallback(
    (paths: string[]) => {
      if (paths.length === 0) return;
      cancelPropertiesSha256();
      cancelPropertiesFolderSize();
      propsSeqRef.current += 1;
      const seq = propsSeqRef.current;
      propertiesTargetPathRef.current = paths.length === 1 ? paths[0] : null;
      setPropertiesPaths(paths);
      setPropertiesLoading(true);
      setPropertiesError(null);
      setPropertiesShaError(null);

      void (async () => {
        try {
          const details = tauriEnv ? await fsGetProperties(paths) : mockGetProperties(paths);
          if (!mountedRef.current || propsSeqRef.current !== seq) return;
          setPropertiesDetails(details);
          setPropertiesLoading(false);
          setPropertiesSha256(details.cachedSha256 ?? null);
          if (!details.isMulti && details.isDir && details.cachedFolderSize && details.paths[0]) {
            const k = normalizeLocationKey(details.paths[0]);
            const cachedFs = details.cachedFolderSize;
            setFolderSizeMap((prev) => ({ ...prev, [k]: cachedFs }));
          }
        } catch (err) {
          if (!mountedRef.current || propsSeqRef.current !== seq) return;
          setPropertiesLoading(false);
          setPropertiesError(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, cancelPropertiesSha256, cancelPropertiesFolderSize],
  );

  const openPropertiesForCurrent = useCallback(() => {
    setCreateMenuPos(null);
    setMoreMenuPos(null);
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    const selected = inspectorSelectedEntriesRef.current;
    const paths =
      selected.length > 0
        ? selected.map((e) => e.path)
        : [getEffectiveCurrentPath()].filter(Boolean);
    if (paths.length === 0) return;
    loadPropertiesForPaths(paths);
  }, [getEffectiveCurrentPath, loadPropertiesForPaths]);

  const handleTogglePropertiesAttr = useCallback(
    (attr: 'hidden' | 'readonly', nextVal: boolean) => {
      if (!propertiesDetails || propertiesDetails.isVirtual || propertiesAttrSaving) return;
      const targetPaths = propertiesDetails.paths;
      const seq = propsSeqRef.current;
      setPropertiesAttrSaving(true);
      void (async () => {
        try {
          if (tauriEnv) {
            await fsSetAttributes(
              targetPaths,
              attr === 'hidden' ? nextVal : null,
              attr === 'readonly' ? nextVal : null,
            );
          } else {
            mockSetAttributes(
              targetPaths,
              attr === 'hidden' ? nextVal : null,
              attr === 'readonly' ? nextVal : null,
            );
          }
          if (!mountedRef.current) return;
          const parentDirs = new Set<string>();
          for (const p of targetPaths) {
            const par = extractParentPathLocal(p);
            if (par) parentDirs.add(par);
          }
          if (propsSeqRef.current === seq) {
            const refreshed = tauriEnv
              ? await fsGetProperties(targetPaths)
              : mockGetProperties(targetPaths);
            if (mountedRef.current && propsSeqRef.current === seq) {
              setPropertiesDetails(refreshed);
              setPropertiesAttrSaving(false);
            }
          }
          await refreshDirectoriesAfterMutation(Array.from(parentDirs));
        } catch (err) {
          if (!mountedRef.current) return;
          if (propsSeqRef.current === seq) {
            setPropertiesAttrSaving(false);
          }
          showToast(formatIpcError(err));
        }
      })();
    },
    [propertiesDetails, propertiesAttrSaving, tauriEnv, refreshDirectoriesAfterMutation, showToast],
  );

  const handleComputePropertiesSha256 = useCallback(
    (path: string) => {
      cancelPropertiesSha256();
      shaSeqRef.current += 1;
      const reqId = `${windowLabel}:props-sha:${shaSeqRef.current}`;
      propsShaReqIdRef.current = reqId;
      setPropertiesShaComputing(true);
      setPropertiesShaError(null);

      const applyResult = (res: Sha256Result) => {
        setPropertiesSha256(res);
        // Mirror into FileInspector if viewing the exact same file
        if (
          inspectorTargetPathRef.current &&
          normalizeLocationKey(inspectorTargetPathRef.current) === normalizeLocationKey(path)
        ) {
          setSha256Result(res);
        }
      };

      if (tauriEnv) {
        void fsComputeSha256(path, reqId)
          .then((res) => {
            if (!mountedRef.current || propsShaReqIdRef.current !== reqId) return;
            propsShaReqIdRef.current = null;
            setPropertiesShaComputing(false);
            if (
              !propertiesTargetPathRef.current ||
              normalizeLocationKey(propertiesTargetPathRef.current) !== normalizeLocationKey(path)
            ) {
              return;
            }
            applyResult(res);
          })
          .catch((err) => {
            if (!mountedRef.current || propsShaReqIdRef.current !== reqId) return;
            propsShaReqIdRef.current = null;
            setPropertiesShaComputing(false);
            const msg = formatIpcError(err);
            if (!msg.toLowerCase().includes('отменено')) {
              setPropertiesShaError(msg);
            }
          });
      } else {
        propsMockShaTimerRef.current = window.setTimeout(() => {
          propsMockShaTimerRef.current = null;
          if (!mountedRef.current || propsShaReqIdRef.current !== reqId) return;
          propsShaReqIdRef.current = null;
          setPropertiesShaComputing(false);
          if (
            !propertiesTargetPathRef.current ||
            normalizeLocationKey(propertiesTargetPathRef.current) !== normalizeLocationKey(path)
          ) {
            return;
          }
          applyResult(computeMockSha256(path));
        }, 120);
      }
    },
    [tauriEnv, cancelPropertiesSha256],
  );

  const handleComputePropertiesFolderSize = useCallback(
    (path: string) => {
      cancelPropertiesFolderSize();
      folderSizeSeqRef.current += 1;
      const reqId = `${windowLabel}:props:${folderSizeSeqRef.current}`;
      propsFolderReqIdRef.current = reqId;
      setPropertiesFolderSizeComputing(true);

      if (tauriEnv) {
        void explorerComputeFolderSizes([path], reqId).catch((err) => {
          if (!mountedRef.current || propsFolderReqIdRef.current !== reqId) return;
          propsFolderReqIdRef.current = null;
          setPropertiesFolderSizeComputing(false);
          showToast(formatIpcError(err));
        });
      } else {
        propsMockFolderTimerRef.current = window.setTimeout(() => {
          propsMockFolderTimerRef.current = null;
          if (!mountedRef.current || propsFolderReqIdRef.current !== reqId) return;
          propsFolderReqIdRef.current = null;
          setPropertiesFolderSizeComputing(false);
          const result = computeMockFolderSize(path);
          setFolderSizeMap((prev) => ({
            ...prev,
            [normalizeLocationKey(path)]: result,
          }));
        }, 110);
      }
    },
    [tauriEnv, cancelPropertiesFolderSize, showToast],
  );

  const handleOpenNativeProperties = useCallback(
    (paths: string[]) => {
      if (!tauriEnv) {
        showToast('Системные свойства Windows доступны в настольном приложении PrismBar');
        return;
      }
      void fsOpenNativeProperties(paths).catch((err) => showToast(formatIpcError(err)));
    },
    [tauriEnv, showToast],
  );

  // ======================= STORY 2.4: 1-LEVEL CONTEXT MENU, WINDOWS VERBS & ZIP ACTIONS =======================

  const startZipCompress = useCallback(
    (sources: string[], targetDir?: string | null) => {
      const clean = sources.filter((p) => isRealFsPath(p));
      if (clean.length === 0) {
        showToast('Сжатие в ZIP недоступно для виртуальных разделов');
        return;
      }
      void (async () => {
        try {
          if (tauriEnv) {
            await fsCompressToZip({ sources: clean, targetDir: targetDir ?? null });
          } else {
            mockCompressToZip({ sources: clean, targetDir: targetDir ?? null }, (ev) => {
              handleTransferEventRef.current(ev);
            });
          }
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, showToast],
  );

  const startZipExtract = useCallback(
    (archivePath: string, targetDir?: string | null) => {
      if (!isRealFsPath(archivePath)) {
        showToast('Распаковка недоступна для виртуального раздела');
        return;
      }
      void (async () => {
        try {
          if (tauriEnv) {
            await fsExtractZip({ archivePath, targetDir: targetDir ?? null });
          } else {
            mockExtractZip({ archivePath, targetDir: targetDir ?? null }, (ev) => {
              handleTransferEventRef.current(ev);
            });
          }
        } catch (err) {
          showToast(formatIpcError(err));
        }
      })();
    },
    [tauriEnv, showToast],
  );

  const openNativeShellContextMenu = useCallback(
    (paths: string[], dirPath: string, clientX?: number, clientY?: number) => {
      closeContextMenu();
      const realPaths = paths.filter((p) => isRealFsPath(p));
      const realDir = isRealFsPath(dirPath) ? dirPath : (extractParentPathLocal(realPaths[0] ?? '') ?? '');
      if (realPaths.length === 0 && !realDir) {
        showToast('Системное меню Windows недоступно для виртуального раздела');
        return;
      }
      if (!tauriEnv) {
        showToast('Системное меню Windows (Shift+ПКМ) доступно в настольном приложении PrismBar');
        return;
      }
      const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
      void fsShowNativeContextMenu({
        paths: realPaths,
        dirPath: realDir,
        x: typeof clientX === 'number' ? Math.round(clientX * dpr) : null,
        y: typeof clientY === 'number' ? Math.round(clientY * dpr) : null,
        extended: true,
      })
        .then((res) => {
          if (mountedRef.current && res.invoked && realDir) {
            void refreshDirectoriesAfterMutation([realDir]);
          }
        })
        .catch((err) => showToast(formatIpcError(err)));
    },
    [closeContextMenu, tauriEnv, refreshDirectoriesAfterMutation, showToast],
  );

  const openExplorerContextMenu = useCallback(
    (params: {
      anchorX: number;
      anchorY: number;
      pane: ExplorerPaneId;
      tabId: string;
      targetKind: ContextMenuTargetKind;
      dirPath: string;
      entries: FileEntry[];
    }) => {
      setCreateMenuPos(null);
      setMoreMenuPos(null);
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setFavPlusMenuPos(null);
      setFavCtxMenu(null);
      setFavStylePopover(null);
      setPathEditing(false);

      const realPaths = params.entries.filter((it) => isRealFsPath(it.path)).map((it) => it.path);
      const canHydrate =
        params.targetKind === 'item' ? realPaths.length > 0 : isRealFsPath(params.dirPath);
      const initialClipHasFiles = tauriEnv
        ? clipboardHasFilesRef.current
        : mockGetClipboardFiles().paths.length > 0 && mockGetClipboardFiles().operation !== 'none';

      contextExtrasSeqRef.current += 1;
      const seq = contextExtrasSeqRef.current;

      const singleTarget = params.targetKind === 'item' && params.entries.length === 1 ? params.entries[0] : null;
      const extrasCacheKey =
        params.targetKind === 'canvas'
          ? 'canvas'
          : singleTarget
            ? singleTarget.isDir
              ? 'dir'
              : `ext:${(singleTarget.extension || '').trim().toLowerCase() || 'none'}`
            : 'multi';
      const cachedExtras = canHydrate ? (contextExtrasCacheRef.current.get(extrasCacheKey) ?? null) : null;

      const openWithExtras = (initialExtras: ContextMenuExtras | null) => {
        if (!mountedRef.current || contextExtrasSeqRef.current !== seq) return;
        setContextMenu({
          anchorX: params.anchorX,
          anchorY: params.anchorY,
          pane: params.pane,
          tabId: params.tabId,
          targetKind: params.targetKind,
          dirPath: params.dirPath,
          entries: params.entries,
          hasClipboardFiles: initialClipHasFiles,
          extras: initialExtras,
          extrasLoading: false,
        });
      };

      if (tauriEnv) {
        void fsGetClipboardFiles()
          .then((clip) => {
            const has = clip.paths.length > 0 && clip.operation !== 'none';
            clipboardHasFilesRef.current = has;
            if (!mountedRef.current || contextExtrasSeqRef.current !== seq) return;
            setContextMenu((prev) =>
              prev && prev.hasClipboardFiles !== has ? { ...prev, hasClipboardFiles: has } : prev,
            );
          })
          .catch(() => {});
      }

      if (!canHydrate || cachedExtras) {
        openWithExtras(cachedExtras);
        return;
      }

      const reqPaths = params.targetKind === 'item' ? realPaths : [];
      const reqDir = isRealFsPath(params.dirPath) ? params.dirPath : null;

      // Avoid rewriting an open root menu 500ms later: wait briefly (<= 95ms) for fast shell verbs;
      // if slower, open stable menu immediately and only hydrate the hidden Open With sub-panel while caching full extras for next open.
      let menuOpened = false;
      let openTimer = 0;
      const cleanupPendingOpen = () => {
        window.clearTimeout(openTimer);
        window.removeEventListener('pointerdown', onEarlyPointerDown, true);
        window.removeEventListener('keydown', onEarlyKeyDown, true);
      };
      const onEarlyPointerDown = (ev: PointerEvent) => {
        if (ev.button === 2) return;
        contextExtrasSeqRef.current += 1;
        cleanupPendingOpen();
      };
      const onEarlyKeyDown = (ev: KeyboardEvent) => {
        if (ev.key !== 'Escape') return;
        contextExtrasSeqRef.current += 1;
        cleanupPendingOpen();
      };
      window.addEventListener('pointerdown', onEarlyPointerDown, true);
      window.addEventListener('keydown', onEarlyKeyDown, true);

      openTimer = window.setTimeout(() => {
        cleanupPendingOpen();
        if (menuOpened || !mountedRef.current || contextExtrasSeqRef.current !== seq) return;
        menuOpened = true;
        openWithExtras(null);
      }, 95);

      void (async () => {
        try {
          const extras = tauriEnv
            ? await fsGetContextMenuExtras(reqPaths, reqDir)
            : await Promise.resolve(mockGetContextMenuExtras(reqPaths, reqDir));
          cleanupPendingOpen();
          contextExtrasCacheRef.current.set(extrasCacheKey, extras);
          if (!mountedRef.current || contextExtrasSeqRef.current !== seq) return;
          if (!menuOpened) {
            menuOpened = true;
            openWithExtras(extras);
          } else {
            // Freeze root rows (editors/shellVerbs) on the already-visible menu so items never jump under the cursor
            setContextMenu((prev) =>
              prev
                ? {
                    ...prev,
                    extras: {
                      openWith: extras.openWith,
                      editors: prev.extras?.editors ?? [],
                      shellVerbs: prev.extras?.shellVerbs ?? [],
                      fromCache: extras.fromCache,
                    },
                    extrasLoading: false,
                  }
                : null,
            );
          }
        } catch {
          cleanupPendingOpen();
          if (!mountedRef.current || contextExtrasSeqRef.current !== seq) return;
          if (!menuOpened) {
            menuOpened = true;
            openWithExtras(null);
          }
        }
      })();
    },
    [tauriEnv],
  );

  const handlePaneItemContextMenu = useCallback(
    (
      pane: ExplorerPaneId,
      tabId: string,
      entry: FileEntry,
      e: React.MouseEvent<HTMLElement>,
    ) => {
      e.preventDefault();
      const ws = workspaceRef.current;
      const tab = getPaneState(ws, pane).tabs.find((t) => t.id === tabId);
      if (!tab) return;

      const paneEntries =
        (ws.dualPane ? ws.activePane : 'left') === pane
          ? activeDisplayEntriesRef.current
          : (tabRecordsRef.current[tabId]?.listing?.entries ?? []);

      const clickedKey = normalizeLocationKey(entry.path);
      const alreadySelected = tab.selectedPaths.some(
        (p) => normalizeLocationKey(p) === clickedKey,
      );

      let targetEntries: FileEntry[];
      if (alreadySelected && tab.selectedPaths.length > 0) {
        const selKeys = new Set(tab.selectedPaths.map(normalizeLocationKey));
        const matched = paneEntries.filter((it) => selKeys.has(normalizeLocationKey(it.path)));
        targetEntries = matched.length > 0 ? matched : [entry];
        if (ws.activePane !== pane) {
          updateWorkspace((prev) => setActivePane(prev, pane), false);
        }
      } else {
        targetEntries = [entry];
        updateWorkspace(
          (prev) =>
            updateTabInPane(setActivePane(prev, pane), pane, tabId, (t) => ({
              ...t,
              selectedPaths: [entry.path],
              anchorPath: entry.path,
            })),
          false,
        );
      }

      if (e.shiftKey) {
        openNativeShellContextMenu(
          targetEntries.map((it) => it.path),
          tab.path,
          e.clientX,
          e.clientY,
        );
        return;
      }

      openExplorerContextMenu({
        anchorX: e.clientX,
        anchorY: e.clientY,
        pane,
        tabId,
        targetKind: 'item',
        dirPath: tab.path,
        entries: targetEntries,
      });
    },
    [updateWorkspace, openNativeShellContextMenu, openExplorerContextMenu],
  );

  const handlePaneCanvasContextMenu = useCallback(
    (
      pane: ExplorerPaneId,
      tabId: string,
      dirPath: string,
      e: React.MouseEvent<HTMLElement>,
    ) => {
      e.preventDefault();
      if (workspaceRef.current.activePane !== pane) {
        updateWorkspace((prev) => setActivePane(prev, pane), false);
      }
      if (e.shiftKey) {
        openNativeShellContextMenu([], dirPath, e.clientX, e.clientY);
        return;
      }
      openExplorerContextMenu({
        anchorX: e.clientX,
        anchorY: e.clientY,
        pane,
        tabId,
        targetKind: 'canvas',
        dirPath,
        entries: [],
      });
    },
    [updateWorkspace, openNativeShellContextMenu, openExplorerContextMenu],
  );

  const handleMillerItemContextMenu = useCallback(
    (
      colIndex: number,
      dirPath: string,
      entry: FileEntry,
      e: React.MouseEvent<HTMLElement>,
    ) => {
      e.preventDefault();
      handleMillerSelectItem(colIndex, entry);
      if (e.shiftKey) {
        openNativeShellContextMenu([entry.path], dirPath, e.clientX, e.clientY);
        return;
      }
      const leftTab = getActiveTab(workspaceRef.current, 'left');
      openExplorerContextMenu({
        anchorX: e.clientX,
        anchorY: e.clientY,
        pane: 'left',
        tabId: leftTab.id,
        targetKind: 'item',
        dirPath,
        entries: [entry],
      });
    },
    [handleMillerSelectItem, openNativeShellContextMenu, openExplorerContextMenu],
  );

  const handleMillerColumnContextMenu = useCallback(
    (colIndex: number, dirPath: string, e: React.MouseEvent<HTMLElement>) => {
      e.preventDefault();
      handleMillerFocusColumn(colIndex);
      if (e.shiftKey) {
        openNativeShellContextMenu([], dirPath, e.clientX, e.clientY);
        return;
      }
      const leftTab = getActiveTab(workspaceRef.current, 'left');
      openExplorerContextMenu({
        anchorX: e.clientX,
        anchorY: e.clientY,
        pane: 'left',
        tabId: leftTab.id,
        targetKind: 'canvas',
        dirPath,
        entries: [],
      });
    },
    [handleMillerFocusColumn, openNativeShellContextMenu, openExplorerContextMenu],
  );

  const openContextMenuFromKeyboard = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    const selected = inspectorSelectedEntriesRef.current;
    const isItem = selected.length > 0;
    const dirPath = getEffectiveCurrentPath();

    let anchorX = Math.round(window.innerWidth * 0.44);
    let anchorY = Math.round(window.innerHeight * 0.36);

    if (isItem && typeof document !== 'undefined') {
      const targetKey = normalizeLocationKey(selected[0].path);
      const candidates = document.querySelectorAll<HTMLElement>('[data-entry-path]');
      for (const el of candidates) {
        if (normalizeLocationKey(el.dataset.entryPath ?? '') === targetKey) {
          const rect = el.getBoundingClientRect();
          if (rect.width > 0 && rect.height > 0) {
            anchorX = Math.round(rect.left + Math.min(rect.width * 0.5, 160));
            anchorY = Math.round(rect.bottom + 4);
            break;
          }
        }
      }
    }

    openExplorerContextMenu({
      anchorX,
      anchorY,
      pane,
      tabId: tab.id,
      targetKind: isItem ? 'item' : 'canvas',
      dirPath,
      entries: isItem ? [...selected] : [],
    });
  }, [getEffectiveCurrentPath, openExplorerContextMenu]);

  const handleTogglePinFolderPath = useCallback(
    (
      itemPath: string,
      opts?: { isFile?: boolean; category?: string | null; label?: string },
    ) => {
      if (!isRealFsPath(itemPath)) {
        showToast('Виртуальные разделы уже закреплены в боковой панели');
        return;
      }
      const key = normalizeLocationKey(itemPath);
      const existing = workspaceRef.current.favorites.find(
        (f) => normalizeLocationKey(f.path) === key,
      );
      const label = opts?.label?.trim() || deriveTabLabel(itemPath);
      if (existing) {
        updateWorkspace(
          (prev) => ({
            ...prev,
            favorites: unpinFavorite(prev.favorites, existing.id),
          }),
          false,
        );
        commitSharedMutation({ op: 'unpinFavorite', favId: existing.id });
        showToast(`Откреплено из избранного: ${existing.label}`);
      } else {
        const isFile = Boolean(opts?.isFile);
        const icon = isFile ? defaultFavoriteIconForFile(itemPath, opts?.category) : undefined;
        const previewFavs = pinFavorite(workspaceRef.current.favorites, itemPath, label, {
          isFile,
          icon,
        });
        const addedFav = previewFavs[previewFavs.length - 1];
        updateWorkspace(
          (prev) => ({
            ...prev,
            favorites: pinFavorite(prev.favorites, itemPath, label, { isFile, icon }),
          }),
          false,
        );
        if (addedFav) {
          commitSharedMutation({ op: 'pinFavorites', items: [addedFav] });
        }
        showToast(`Закреплено в избранном: ${label}`);
      }
    },
    [updateWorkspace, commitSharedMutation, showToast],
  );

  const handleOpenExternalUrl = useCallback(
    (url: string) => {
      if (tauriEnv) {
        void openExternalUrl(url).catch((err) => showToast(formatIpcError(err)));
      } else {
        handleCopyText(url, 'ссылку');
      }
    },
    [tauriEnv, showToast, handleCopyText],
  );

  const handlePinDraggedItems = useCallback(
    (
      items: readonly PinFavoriteItemInput[],
      insertAt?: { targetId: string; position: 'before' | 'after' } | null,
    ) => {
      if (items.length === 0) return;
      const preview = pinFavoritesAt(workspaceRef.current.favorites, items, insertAt);
      if (preview.addedCount === 0) {
        if (preview.alreadyPinnedCount > 0) {
          showToast('Уже закреплено в избранном');
        }
        return;
      }
      updateWorkspace((prev) => {
        const res = pinFavoritesAt(prev.favorites, items, insertAt);
        return res.addedCount === 0 ? prev : { ...prev, favorites: res.favorites };
      }, false);
      commitSharedMutation({
        op: 'pinFavorites',
        items: preview.addedItems,
        overId: insertAt?.targetId ?? null,
        position: insertAt?.position ?? null,
      });
      if (preview.addedCount === 1) {
        const added = preview.addedItems[0];
        showToast(`Закреплено в избранном: ${added?.label || deriveTabLabel(added?.path ?? '')}`);
      } else {
        showToast(`Закреплено в избранном: ${formatObjectCountRu(preview.addedCount)}`);
      }
    },
    [updateWorkspace, showToast],
  );

  const handleCopySelectedOrCurrentPath = useCallback(() => {
    const selected = inspectorSelectedEntriesRef.current;
    if (selected.length > 0) {
      const text = selected.map((e) => e.path).join('\n');
      handleCopyText(text, selected.length > 1 ? `пути (${selected.length})` : 'путь');
      return;
    }
    const cur = getEffectiveCurrentPath();
    if (cur) {
      handleCopyText(cur, 'путь папки');
    }
  }, [getEffectiveCurrentPath, handleCopyText]);

  const handleContextMenuAction = useCallback(
    (item: ContextMenuActionItem) => {
      const menu = contextMenuRef.current;
      if (!menu) return;
      closeContextMenu();

      const entries = menu.entries;
      const single = entries.length === 1 ? entries[0] : null;
      const paths = entries.map((e) => e.path);

      if (item.appPayload && single) {
        const app = item.appPayload;
        if (!tauriEnv) {
          showToast(`Открытие в «${app.name}»: ${single.name}`);
          return;
        }
        void fsOpenWithApp({
          path: single.path,
          appId: app.id,
          exePath: app.exePath,
        }).catch((err) => showToast(formatIpcError(err)));
        return;
      }

      if (item.verbPayload) {
        const verb = item.verbPayload;
        if (!tauriEnv) {
          showToast(`Команда выполнена: ${verb.label}`);
          return;
        }
        void fsInvokeShellVerb({
          paths: menu.targetKind === 'item' ? paths : [],
          dirPath: isRealFsPath(menu.dirPath) ? menu.dirPath : null,
          source: verb.source,
          verb: verb.verb,
          command: verb.command,
          label: verb.label,
        })
          .then(() => {
            if (mountedRef.current && isRealFsPath(menu.dirPath)) {
              void refreshDirectoriesAfterMutation([menu.dirPath]);
            }
          })
          .catch((err) => showToast(formatIpcError(err)));
        return;
      }

      switch (item.id) {
        case 'open': {
          if (single) {
            handleOpenEntry(menu.pane, menu.tabId, single);
          } else {
            for (const entry of entries) {
              if (!entry.isDir) {
                handleOpenEntry(menu.pane, menu.tabId, entry);
              }
            }
          }
          return;
        }
        case 'open-new-tab': {
          if (single?.isDir) {
            handleNewTabAction(menu.pane, single.path);
          }
          return;
        }
        case 'open-new-window': {
          if (single?.isDir) {
            handleOpenInNewExplorerWindow(single.path);
          }
          return;
        }
        case 'open-location': {
          if (single && isRealFsPath(single.path)) {
            handleHubRevealFileFolder(menu.pane, menu.tabId, single, ctrlHeldRef.current);
          }
          return;
        }
        case 'run-as-admin': {
          if (!single) return;
          if (!tauriEnv) {
            showToast(`Запуск от имени администратора: ${single.name}`);
            return;
          }
          void fsRunAsAdmin(single.path).catch((err) => showToast(formatIpcError(err)));
          return;
        }
        case 'open-with-dialog': {
          if (!single) return;
          if (!tauriEnv) {
            showToast(`Системный выбор приложения для «${single.name}» доступен в приложении PrismBar`);
            return;
          }
          void fsOpenWithDialog(single.path).catch((err) => showToast(formatIpcError(err)));
          return;
        }
        case 'cut':
        case 'copy': {
          const op: 'copy' | 'cut' = item.id;
          const clean = paths.filter((p) => isRealFsPath(p));
          if (clean.length === 0) return;
          void (async () => {
            try {
              if (tauriEnv) {
                await fsSetClipboardFiles(clean, op);
              } else {
                mockSetClipboardFiles(clean, op);
              }
              if (!mountedRef.current) return;
              clipboardHasFilesRef.current = true;
              if (op === 'cut') {
                setCutPathSet(new Set(clean.map(normalizeLocationKey)));
                showToast(`Вырезано: ${formatObjectCountRu(clean.length)}`);
              } else {
                setCutPathSet(new Set());
                showToast(`Скопировано в буфер: ${formatObjectCountRu(clean.length)}`);
              }
            } catch (err) {
              showToast(formatIpcError(err));
            }
          })();
          return;
        }
        case 'paste':
        case 'paste-into': {
          const targetDir = item.id === 'paste-into' && single?.isDir ? single.path : menu.dirPath;
          if (!isRealFsPath(targetDir)) {
            showToast('Вставка недоступна в виртуальном разделе');
            return;
          }
          void (async () => {
            try {
              const clip = tauriEnv ? await fsGetClipboardFiles() : mockGetClipboardFiles();
              if (!mountedRef.current || clip.paths.length === 0 || clip.operation === 'none') {
                return;
              }
              startExplorerTransfer(
                {
                  sources: clip.paths,
                  targetDir,
                  mode: clip.operation === 'cut' ? 'move' : 'copy',
                },
                clip.operation === 'cut',
              );
            } catch (err) {
              showToast(formatIpcError(err));
            }
          })();
          return;
        }
        case 'rename': {
          if (entries.length === 1) {
            startSingleRename(entries[0], false);
          } else if (entries.length > 1) {
            const realEntries = entries.filter((e) => isRealFsPath(e.path));
            if (realEntries.length >= 2) {
              setBatchRenameError(null);
              setBatchRenameEntries(realEntries);
            }
          }
          return;
        }
        case 'zip-compress': {
          startZipCompress(paths);
          return;
        }
        case 'zip-extract': {
          if (single) {
            startZipExtract(single.path, null);
          }
          return;
        }
        case 'copy-path': {
          const text = paths.join('\n');
          handleCopyText(text, paths.length > 1 ? `пути (${paths.length})` : 'путь');
          return;
        }
        case 'copy-dir-path': {
          handleCopyText(menu.dirPath, 'путь папки');
          return;
        }
        case 'open-terminal': {
          const targetDir = menu.targetKind === 'item' && single?.isDir ? single.path : menu.dirPath;
          if (!isRealFsPath(targetDir)) return;
          if (!tauriEnv) {
            showToast(`Терминал открыт в: ${targetDir}`);
            return;
          }
          void openTerminalAt(targetDir).catch((err) => showToast(formatIpcError(err)));
          return;
        }
        case 'toggle-pin': {
          if (single) {
            handleTogglePinFolderPath(single.path, {
              isFile: !single.isDir,
              category: single.category,
              label: single.name,
            });
          }
          return;
        }
        case 'toggle-pin-dir': {
          handleTogglePinFolderPath(menu.dirPath);
          return;
        }
        case 'copy-to-other-pane': {
          const ws = workspaceRef.current;
          if (!ws.dualPane) return;
          const otherPane: ExplorerPaneId = menu.pane === 'left' ? 'right' : 'left';
          const otherTab = getActiveTab(ws, otherPane);
          if (!isRealFsPath(otherTab.path)) {
            showToast('Вторая панель открыта на виртуальном разделе');
            return;
          }
          startExplorerTransfer({
            sources: paths,
            targetDir: otherTab.path,
            mode: 'copy',
          });
          return;
        }
        case 'properties': {
          loadPropertiesForPaths(paths);
          return;
        }
        case 'dir-properties': {
          loadPropertiesForPaths([menu.dirPath]);
          return;
        }
        case 'trash': {
          trashPaths(paths);
          return;
        }
        case 'native-shell': {
          openNativeShellContextMenu(
            menu.targetKind === 'item' ? paths : [],
            menu.dirPath,
            menu.anchorX,
            menu.anchorY,
          );
          return;
        }
        case 'create-folder': {
          handleCreateItem('folder', menu.dirPath);
          return;
        }
        case 'create-file-txt': {
          handleCreateItem('txt', menu.dirPath);
          return;
        }
        case 'create-file-md': {
          handleCreateItem('md', menu.dirPath);
          return;
        }
        case 'create-file-custom': {
          handleCreateItem('custom', menu.dirPath);
          return;
        }
        case 'refresh': {
          handleRefreshActive();
          return;
        }
        case 'sort-name':
        case 'sort-date':
        case 'sort-type':
        case 'sort-size': {
          const field = item.id.slice(5) as ExplorerSortBy;
          updateWorkspace((prev) => {
            const cur = getPaneState(prev, menu.pane).tabs.find((t) => t.id === menu.tabId);
            if (!cur) return prev;
            const nextDir = cur.sortBy === field ? cur.sortDir : defaultSortDirForField(field);
            return setTabSortAndPersist(prev, menu.pane, menu.tabId, field, nextDir);
          });
          return;
        }
        case 'sort-asc':
        case 'sort-desc': {
          const dir: ExplorerSortDir = item.id === 'sort-asc' ? 'asc' : 'desc';
          updateWorkspace((prev) => {
            const cur = getPaneState(prev, menu.pane).tabs.find((t) => t.id === menu.tabId);
            if (!cur) return prev;
            return setTabSortAndPersist(prev, menu.pane, menu.tabId, cur.sortBy, dir);
          });
          return;
        }
        case 'view-list': {
          handleViewModeChange('list');
          return;
        }
        case 'view-grid': {
          handleViewModeChange('grid');
          return;
        }
        case 'view-columns': {
          handleViewModeChange('columns');
          return;
        }
        case 'toggle-hidden': {
          handleToggleHidden();
          return;
        }
        case 'open-in-explorer': {
          if (!tauriEnv) {
            showToast(`Штатный Проводник: ${menu.dirPath}`);
            return;
          }
          void fsOpenInExplorer(menu.dirPath).catch((err) => showToast(formatIpcError(err)));
          return;
        }
        default:
          return;
      }
    },
    [
      closeContextMenu,
      tauriEnv,
      showToast,
      refreshDirectoriesAfterMutation,
      handleOpenEntry,
      handleNewTabAction,
      handleOpenInNewExplorerWindow,
      handleHubRevealFileFolder,
      startExplorerTransfer,
      startSingleRename,
      startZipCompress,
      startZipExtract,
      handleCopyText,
      handleTogglePinFolderPath,
      loadPropertiesForPaths,
      trashPaths,
      openNativeShellContextMenu,
      handleCreateItem,
      handleRefreshActive,
      updateWorkspace,
      handleViewModeChange,
      handleToggleHidden,
    ],
  );

  const handleToggleTagForPaths = useCallback(
    (paths: string[], tagId: string) => {
      const realPaths = paths.filter((p) => Boolean(p) && !isVirtualLocation(p));
      if (realPaths.length === 0) return;
      const preview = toggleTagForPaths(workspaceRef.current.fileTags, realPaths, tagId);
      updateWorkspace((prev) => {
        const toggled = toggleTagForPaths(prev.fileTags, realPaths, tagId);
        return { ...prev, fileTags: toggled.fileTags };
      }, false);
      commitSharedMutation({
        op: 'toggleFileTag',
        paths: realPaths,
        tagId,
        assign: preview.applied,
      });
      const tagDef = workspaceRef.current.tagDefs.find((t) => t.id === tagId);
      showToast(
        preview.applied
          ? `Тег «${tagDef?.label ?? tagId}» назначен`
          : `Тег «${tagDef?.label ?? tagId}» снят`,
      );
      void refreshDirectoriesAfterMutation([makeTagLocation(tagId)]);
    },
    [updateWorkspace, showToast, refreshDirectoriesAfterMutation],
  );

  const handleToggleContextMenuTag = useCallback(
    (tagId: string) => {
      const menu = contextMenuRef.current;
      if (!menu) return;
      handleToggleTagForPaths(
        menu.entries.map((e) => e.path),
        tagId,
      );
    },
    [handleToggleTagForPaths],
  );

  // Interruptible enter/exit presence states for all Explorer menus, popovers, drawers, modals & toast
  const inspectorPresence = useAnimatedPresence(workspace.inspectorOpen, 235);
  const viewModePresence = useAnimatedPresence(Boolean(viewModeMenuPos), 115);
  const retainedViewMode = useRetainedValue(viewModeMenuPos, viewModePresence.mounted);
  const tabCtxPresence = useAnimatedPresence(Boolean(tabCtxMenu), 115);
  const retainedTabCtx = useRetainedValue(tabCtxMenu, tabCtxPresence.mounted);
  const driveCtxPresence = useAnimatedPresence(Boolean(driveCtxMenu), 115);
  const retainedDriveCtx = useRetainedValue(driveCtxMenu, driveCtxPresence.mounted);
  const systemCtxPresence = useAnimatedPresence(Boolean(systemCtxMenu), 115);
  const retainedSystemCtx = useRetainedValue(systemCtxMenu, systemCtxPresence.mounted);
  const tagCtxPresence = useAnimatedPresence(Boolean(tagCtxMenu), 115);
  const retainedTagCtx = useRetainedValue(tagCtxMenu, tagCtxPresence.mounted);
  const tagEditorPresence = useAnimatedPresence(Boolean(tagEditorPopover), 115);
  const retainedTagEditor = useRetainedValue(tagEditorPopover, tagEditorPresence.mounted);
  const emptyTrashPresence = useAnimatedPresence(emptyTrashConfirmOpen, 120);
  const createMenuPresence = useAnimatedPresence(Boolean(createMenuPos), 115);
  const retainedCreateMenu = useRetainedValue(createMenuPos, createMenuPresence.mounted);
  const filterPopoverPresence = useAnimatedPresence(Boolean(filterPopoverPos), 115);
  const retainedFilterPopover = useRetainedValue(filterPopoverPos, filterPopoverPresence.mounted);
  const crumbPresence = useAnimatedPresence(Boolean(crumbDropdown), 115);
  const retainedCrumb = useRetainedValue(crumbDropdown, crumbPresence.mounted);
  const morePresence = useAnimatedPresence(Boolean(moreMenuPos), 115);
  const retainedMore = useRetainedValue(moreMenuPos, morePresence.mounted);
  const contextMenuPresence = useAnimatedPresence(Boolean(contextMenu), 115);
  const retainedContextMenu = useRetainedValue(contextMenu, contextMenuPresence.mounted);
  const favPlusPresence = useAnimatedPresence(Boolean(favPlusMenuPos), 115);
  const retainedFavPlus = useRetainedValue(favPlusMenuPos, favPlusPresence.mounted);
  const favCtxPresence = useAnimatedPresence(Boolean(favCtxMenu), 115);
  const retainedFavCtx = useRetainedValue(favCtxMenu, favCtxPresence.mounted);
  const favStylePresence = useAnimatedPresence(Boolean(favStylePopover), 115);
  const retainedFavStyle = useRetainedValue(favStylePopover, favStylePresence.mounted);
  const batchRenamePresence = useAnimatedPresence(Boolean(batchRenameEntries), 120);
  const retainedBatchRename = useRetainedValue(batchRenameEntries, batchRenamePresence.mounted);
  const propertiesPresence = useAnimatedPresence(Boolean(propertiesPaths), 120);
  const retainedPropertiesPaths = useRetainedValue(propertiesPaths, propertiesPresence.mounted);
  const retainedPropertiesDetails = useRetainedValue(propertiesDetails, propertiesPresence.mounted);
  const permDelPresence = useAnimatedPresence(Boolean(permanentDeleteEntries), 120);
  const retainedPermDel = useRetainedValue(permanentDeleteEntries, permDelPresence.mounted);
  const quickLookPresence = useAnimatedPresence(Boolean(quickLookEntry), 140);
  const retainedQuickLookEntry = useRetainedValue(quickLookEntry, quickLookPresence.mounted);
  const retainedQuickLookSession = useRetainedValue(quickLookSession, quickLookPresence.mounted);
  const transferPresence = useAnimatedPresence(Boolean(activeTransfer), 130);
  const retainedTransfer = useRetainedValue(activeTransfer, transferPresence.mounted);
  const toastPresence = useAnimatedPresence(Boolean(toastMsg), 130);
  const retainedToast = useRetainedValue(toastMsg, toastPresence.mounted);

  const contextMenuTagState = useMemo(() => {
    const activeMenu = contextMenu ?? retainedContextMenu;
    if (!activeMenu || activeMenu.targetKind !== 'item') {
      return {
        supportsTags: false,
        selectedTagIds: new Set<string>(),
        mixedTagIds: new Set<string>(),
      };
    }
    const realPaths = activeMenu.entries
      .map((e) => e.path)
      .filter((p) => !isVirtualLocation(p));
    if (realPaths.length === 0) {
      return {
        supportsTags: false,
        selectedTagIds: new Set<string>(),
        mixedTagIds: new Set<string>(),
      };
    }
    const selectedTagIds = new Set<string>();
    const mixedTagIds = new Set<string>();
    for (const tag of workspace.tagDefs) {
      let hitCount = 0;
      for (const p of realPaths) {
        if (getTagsForPath(workspace.fileTags, p).includes(tag.id)) {
          hitCount += 1;
        }
      }
      if (hitCount === realPaths.length) {
        selectedTagIds.add(tag.id);
      } else if (hitCount > 0) {
        mixedTagIds.add(tag.id);
      }
    }
    return {
      supportsTags: true,
      selectedTagIds,
      mixedTagIds,
    };
  }, [contextMenu, retainedContextMenu, workspace.tagDefs, workspace.fileTags]);

  // Three-Path Drag-and-Drop (AD-9 §4): shared DOM hit-tester for Pointer Events & OS Inbound Drops
  const hitTestDropTargetAt = useCallback(
    (
      clientX: number,
      clientY: number,
      sourcePaths: readonly string[],
      mods: { ctrlKey: boolean; shiftKey: boolean },
    ): {
      target: DragDropTargetResolution;
      pane: ExplorerPaneId | null;
      explicitContainer: {
        kind: DragDropTargetKind;
        targetPath: string | null;
        isTrash: boolean;
        favInsertOverId?: string | null;
        favInsertPosition?: 'before' | 'after' | 'end';
      } | null;
    } => {
      if (typeof document === 'undefined' || sourcePaths.length === 0) {
        return { target: EMPTY_DROP_TARGET, pane: null, explicitContainer: null };
      }
      const el = document.elementFromPoint(clientX, clientY) as HTMLElement | null;
      if (!el) return { target: EMPTY_DROP_TARGET, pane: null, explicitContainer: null };
      const paneAttr = el.closest<HTMLElement>('[data-pane]')?.dataset.pane;
      const pane: ExplorerPaneId | null =
        paneAttr === 'left' || paneAttr === 'right' ? paneAttr : null;

      const favPinZoneEl = el.closest<HTMLElement>('[data-fav-pin-zone]');
      if (favPinZoneEl) {
        return {
          target: normalizeDragHitTarget(
            { pinFavorites: { overId: null, position: 'end' } },
            sourcePaths,
            mods,
          ),
          pane: null,
          explicitContainer: {
            kind: 'pin-favorites',
            targetPath: null,
            isTrash: false,
            favInsertOverId: null,
            favInsertPosition: 'end',
          },
        };
      }

      const favRowEl = el.closest<HTMLElement>('[data-fav-drop-id]');
      if (favRowEl?.dataset.favDropId) {
        const favId = favRowEl.dataset.favDropId;
        const rect = favRowEl.getBoundingClientRect();
        const ratio = rect.height > 0 ? (clientY - rect.top) / rect.height : 0.5;
        const isRealFolderRow = favRowEl.dataset.favRealFolder === 'true';
        const onEdge = ratio <= 0.28 || ratio >= 0.72;
        if (!isRealFolderRow || onEdge) {
          const pos: 'before' | 'after' = ratio < 0.5 ? 'before' : 'after';
          return {
            target: normalizeDragHitTarget(
              { pinFavorites: { overId: favId, position: pos } },
              sourcePaths,
              mods,
            ),
            pane: null,
            explicitContainer: {
              kind: 'pin-favorites',
              targetPath: null,
              isTrash: false,
              favInsertOverId: favId,
              favInsertPosition: pos,
            },
          };
        }
      }

      const trashEl = el.closest<HTMLElement>('[data-drop-trash="true"]');
      if (trashEl) {
        return {
          target: normalizeDragHitTarget({ isTrash: true }, sourcePaths, mods),
          pane: null,
          explicitContainer: { kind: 'trash', targetPath: VIRTUAL_TRASH_URI, isTrash: true },
        };
      }
      const folderEl = el.closest<HTMLElement>('[data-drop-folder-path]');
      if (folderEl?.dataset.dropFolderPath) {
        const p = folderEl.dataset.dropFolderPath;
        return {
          target: normalizeDragHitTarget(
            { folderPath: p, label: folderEl.getAttribute('title') ?? undefined },
            sourcePaths,
            mods,
          ),
          pane,
          explicitContainer: { kind: 'folder', targetPath: p, isTrash: false },
        };
      }
      const sidebarEl = el.closest<HTMLElement>('[data-drop-sidebar-path]');
      if (sidebarEl?.dataset.dropSidebarPath) {
        const p = sidebarEl.dataset.dropSidebarPath;
        return {
          target: normalizeDragHitTarget(
            { sidebarPath: p, label: sidebarEl.dataset.dropLabel ?? undefined },
            sourcePaths,
            mods,
          ),
          pane: null,
          explicitContainer: {
            kind: 'sidebar',
            targetPath: p,
            isTrash: normalizeLocationKey(p) === VIRTUAL_TRASH_URI,
          },
        };
      }
      const tabEl = el.closest<HTMLElement>('[data-tab-drop-path]');
      if (tabEl?.dataset.tabDropPath) {
        const p = tabEl.dataset.tabDropPath;
        return {
          target: normalizeDragHitTarget({ tabPath: p }, sourcePaths, mods),
          pane,
          explicitContainer: {
            kind: 'tab',
            targetPath: p,
            isTrash: normalizeLocationKey(p) === VIRTUAL_TRASH_URI,
          },
        };
      }
      const colEl = el.closest<HTMLElement>('[data-drop-col-path]');
      if (colEl?.dataset.dropColPath) {
        const p = colEl.dataset.dropColPath;
        return {
          target: normalizeDragHitTarget({ millerColPath: p }, sourcePaths, mods),
          pane,
          explicitContainer: {
            kind: 'miller-col',
            targetPath: p,
            isTrash: normalizeLocationKey(p) === VIRTUAL_TRASH_URI,
          },
        };
      }
      const paneEl = el.closest<HTMLElement>('[data-drop-pane-path]');
      if (paneEl?.dataset.dropPanePath) {
        const p = paneEl.dataset.dropPanePath;
        return {
          target: normalizeDragHitTarget({ panePath: p }, sourcePaths, mods),
          pane,
          explicitContainer: {
            kind: 'pane',
            targetPath: p,
            isTrash: normalizeLocationKey(p) === VIRTUAL_TRASH_URI,
          },
        };
      }
      return { target: EMPTY_DROP_TARGET, pane: null, explicitContainer: null };
    },
    [],
  );

  // Path 1: Inbound OS external drops (`onDragDropEvent` physical coords -> CSS coords via DPR)
  handleOsDragDropRef.current = (ev) => {
    if (ev.type === 'leave') {
      lastOsDragPathsRef.current = [];
      setOsDragActive(false);
      setOsDropTarget(null);
      return;
    }
    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    const cssX = (ev.position?.x ?? 0) / dpr;
    const cssY = (ev.position?.y ?? 0) / dpr;

    if (ev.type === 'enter') {
      const incoming = ev.paths ?? [];
      lastOsDragPathsRef.current = incoming;
      setOsDragActive(true);
      const hitRes = hitTestDropTargetAt(
        cssX,
        cssY,
        incoming.length > 0
          ? incoming
          : [detectPlatform() === 'macos' ? '/__external__' : 'C:\\__external__'],
        { ctrlKey: true, shiftKey: false },
      );
      setOsDropTarget(hitRes.target.valid ? { target: hitRes.target, pane: hitRes.pane } : null);
      return;
    }
    if (ev.type === 'over') {
      setOsDragActive(true);
      const paths =
        lastOsDragPathsRef.current.length > 0
          ? lastOsDragPathsRef.current
          : [detectPlatform() === 'macos' ? '/__external__' : 'C:\\__external__'];
      const hitRes = hitTestDropTargetAt(cssX, cssY, paths, { ctrlKey: true, shiftKey: false });
      setOsDropTarget(hitRes.target.valid ? { target: hitRes.target, pane: hitRes.pane } : null);
      return;
    }
    if (ev.type === 'drop') {
      const droppedPaths = ev.paths && ev.paths.length > 0 ? ev.paths : lastOsDragPathsRef.current;
      lastOsDragPathsRef.current = [];
      setOsDragActive(false);
      setOsDropTarget(null);
      if (droppedPaths.length === 0) return;

      const { explicitContainer } = hitTestDropTargetAt(cssX, cssY, droppedPaths, {
        ctrlKey: true,
        shiftKey: false,
      });

      if (explicitContainer) {
        // Explicit drop container hit: never redirect silently to active tab
        if (explicitContainer.kind === 'pin-favorites') {
          const insertAt =
            explicitContainer.favInsertOverId &&
            (explicitContainer.favInsertPosition === 'before' ||
              explicitContainer.favInsertPosition === 'after')
              ? {
                  targetId: explicitContainer.favInsertOverId,
                  position: explicitContainer.favInsertPosition,
                }
              : null;
          if (tauriEnv) {
            void Promise.all(
              droppedPaths.map(async (p) => {
                try {
                  const info = await fsGetItemInspector(p);
                  return {
                    path: p,
                    label: info.name || deriveTabLabel(p),
                    isFile: !info.isDir,
                    category: info.category,
                  } as PinFavoriteItemInput;
                } catch {
                  const name = deriveTabLabel(p);
                  const looksLikeFile = /\.[a-z0-9]{1,8}$/i.test(name);
                  return {
                    path: p,
                    label: name,
                    isFile: looksLikeFile,
                  } as PinFavoriteItemInput;
                }
              }),
            ).then((resolved) => {
              if (!mountedRef.current) return;
              handlePinDraggedItems(resolved, insertAt);
            });
          } else {
            handlePinDraggedItems(
              droppedPaths.map((p) => {
                const name = deriveTabLabel(p);
                return { path: p, label: name, isFile: /\.[a-z0-9]{1,8}$/i.test(name) };
              }),
              insertAt,
            );
          }
          return;
        }
        if (explicitContainer.isTrash) {
          trashPaths(droppedPaths);
          return;
        }
        const targetDir = explicitContainer.targetPath;
        if (!targetDir || isVirtualLocation(targetDir)) {
          showToast('Перенос в виртуальный раздел недоступен');
          return;
        }
        for (const src of droppedPaths) {
          if (isSameOrDescendantPath(src, targetDir)) {
            showToast('Нельзя перенести папку саму в себя');
            return;
          }
        }
        // Forward same-parent & cross-dir real folders to Rust `mode: 'auto'` so live VK_CONTROL/VK_SHIFT decides Copy vs Move
        startExplorerTransfer({
          sources: droppedPaths,
          targetDir,
          mode: 'auto',
        });
        return;
      }

      // Neutral window chrome fallback: drop into active folder
      const fallbackDir = getEffectiveCurrentPath();
      if (!fallbackDir || isVirtualLocation(fallbackDir)) {
        showToast('Перенос в виртуальный раздел недоступен');
        return;
      }
      for (const src of droppedPaths) {
        if (isSameOrDescendantPath(src, fallbackDir)) {
          showToast('Нельзя перенести папку саму в себя');
          return;
        }
      }
      startExplorerTransfer({
        sources: droppedPaths,
        targetDir: fallbackDir,
        mode: 'auto',
      });
    }
  };

  // Path 2 & 3: Intra-window Pointer Events + Outbound Win32 OLE DoDragDrop handoff
  const beginFilePointerDrag = useCallback(
    (
      sourcePaths: string[],
      sourceItems: PinFavoriteItemInput[],
      primaryName: string,
      e: React.PointerEvent<HTMLElement>,
    ) => {
      if (e.button !== 0 || renameStateRef.current) return;
      const cleanPaths = sourcePaths.filter((p) => !isVirtualLocation(p));
      if (cleanPaths.length === 0) return;
      const cleanItems = sourceItems.filter((it) => !isVirtualLocation(it.path));
      const initial: FilePointerDragState = {
        sourcePaths: cleanPaths,
        sourceItems:
          cleanItems.length > 0
            ? cleanItems
            : cleanPaths.map((p) => ({ path: p, label: deriveTabLabel(p) })),
        primaryName,
        startX: e.clientX,
        startY: e.clientY,
        clientX: e.clientX,
        clientY: e.clientY,
        active: false,
        ctrlKey: e.ctrlKey,
        shiftKey: e.shiftKey,
        target: EMPTY_DROP_TARGET,
        targetPane: null,
        outboundTriggered: false,
      };
      fileDragRef.current = initial;
      setFileDrag(initial);
    },
    [],
  );

  const handlePaneItemPointerDown = useCallback(
    (
      pane: ExplorerPaneId,
      tabId: string,
      entry: FileEntry,
      e: React.PointerEvent<HTMLElement>,
    ) => {
      if (e.button !== 0 || isVirtualLocation(entry.path)) return;
      const tab = getPaneState(workspaceRef.current, pane).tabs.find((t) => t.id === tabId);
      const isAlreadySelected =
        tab?.selectedPaths.some(
          (p) => normalizeLocationKey(p) === normalizeLocationKey(entry.path),
        ) ?? false;
      const paths =
        isAlreadySelected && tab && tab.selectedPaths.length > 0
          ? tab.selectedPaths
          : [entry.path];
      const entryByKey = new Map<string, FileEntry>();
      for (const item of tabRecordsRef.current[tabId]?.listing?.entries ?? []) {
        entryByKey.set(normalizeLocationKey(item.path), item);
      }
      for (const item of activeDisplayEntriesRef.current) {
        entryByKey.set(normalizeLocationKey(item.path), item);
      }
      entryByKey.set(normalizeLocationKey(entry.path), entry);
      const sourceItems: PinFavoriteItemInput[] = paths.map((p) => {
        const matched = entryByKey.get(normalizeLocationKey(p));
        return {
          path: p,
          label: matched?.name || deriveTabLabel(p),
          isFile: matched ? !matched.isDir : false,
          category: matched?.category,
        };
      });
      beginFilePointerDrag(paths, sourceItems, entry.name, e);
    },
    [beginFilePointerDrag],
  );

  const handleMillerItemPointerDown = useCallback(
    (entry: FileEntry, e: React.PointerEvent<HTMLElement>) => {
      if (e.button !== 0 || isVirtualLocation(entry.path)) return;
      beginFilePointerDrag(
        [entry.path],
        [
          {
            path: entry.path,
            label: entry.name,
            isFile: !entry.isDir,
            category: entry.category,
          },
        ],
        entry.name,
        e,
      );
    },
    [beginFilePointerDrag],
  );

  const triggerOutboundOleDrag = useCallback(
    (paths: string[]) => {
      if (!tauriEnv || paths.length === 0) return;
      void fsStartOutboundDrag(paths)
        .then((effect) => {
          if (!mountedRef.current) return;
          if (effect === 'move') {
            const parents = new Set<string>();
            for (const p of paths) {
              const par = extractParentPathLocal(p);
              if (par) parents.add(par);
            }
            void refreshDirectoriesAfterMutation(Array.from(parents));
          }
        })
        .catch(() => {});
    },
    [tauriEnv, refreshDirectoriesAfterMutation],
  );

  const isFileDragging = fileDrag !== null;
  useEffect(() => {
    if (!isFileDragging) return;

    const handleOutboundHandoff = (cur: FilePointerDragState) => {
      if (!tauriEnv || cur.outboundTriggered) return;
      cur.outboundTriggered = true;
      fileDragRef.current = null;
      setFileDrag(null);
      triggerOutboundOleDrag(cur.sourcePaths);
    };

    const onPointerMove = (e: PointerEvent) => {
      const prev = fileDragRef.current;
      if (!prev) return;
      const dist = Math.hypot(e.clientX - prev.startX, e.clientY - prev.startY);
      const active = prev.active || dist >= 6;
      if (!active) return;

      // Path 3: Crossing outside Explorer window bounds while holding left mouse button hands off to STA OLE DoDragDrop
      const nearEdge =
        e.clientX <= 2 ||
        e.clientY <= 2 ||
        e.clientX >= window.innerWidth - 2 ||
        e.clientY >= window.innerHeight - 2;
      if (tauriEnv && nearEdge && (e.buttons & 1) === 1) {
        handleOutboundHandoff(prev);
        return;
      }

      const { target, pane: targetPane } = hitTestDropTargetAt(
        e.clientX,
        e.clientY,
        prev.sourcePaths,
        {
          ctrlKey: e.ctrlKey,
          shiftKey: e.shiftKey,
        },
      );
      const next: FilePointerDragState = {
        ...prev,
        active: true,
        clientX: e.clientX,
        clientY: e.clientY,
        ctrlKey: e.ctrlKey,
        shiftKey: e.shiftKey,
        target,
        targetPane,
      };
      fileDragRef.current = next;
      setFileDrag(next);
    };

    const onDocPointerLeave = (e: PointerEvent) => {
      const prev = fileDragRef.current;
      if (!prev || !prev.active) return;
      if (tauriEnv && (e.buttons & 1) === 1) {
        handleOutboundHandoff(prev);
      }
    };

    const onModKeyChange = (e: KeyboardEvent) => {
      if (e.key !== 'Control' && e.key !== 'Shift') return;
      const prev = fileDragRef.current;
      if (!prev || !prev.active) return;
      const { target, pane: targetPane } = hitTestDropTargetAt(
        prev.clientX,
        prev.clientY,
        prev.sourcePaths,
        {
          ctrlKey: e.ctrlKey,
          shiftKey: e.shiftKey,
        },
      );
      const next: FilePointerDragState = {
        ...prev,
        ctrlKey: e.ctrlKey,
        shiftKey: e.shiftKey,
        target,
        targetPane,
      };
      fileDragRef.current = next;
      setFileDrag(next);
    };

    const onPointerUp = () => {
      const cur = fileDragRef.current;
      fileDragRef.current = null;
      setFileDrag(null);
      if (!cur || !cur.active || cur.outboundTriggered || !cur.target.valid) return;
      if (cur.target.action === 'pin') {
        const insertAt =
          cur.target.favInsertOverId &&
          (cur.target.favInsertPosition === 'before' || cur.target.favInsertPosition === 'after')
            ? {
                targetId: cur.target.favInsertOverId,
                position: cur.target.favInsertPosition,
              }
            : null;
        handlePinDraggedItems(cur.sourceItems, insertAt);
      } else if (cur.target.action === 'trash') {
        trashPaths(cur.sourcePaths);
      } else if (
        cur.target.targetPath &&
        (cur.target.action === 'copy' || cur.target.action === 'move')
      ) {
        startExplorerTransfer({
          sources: cur.sourcePaths,
          targetDir: cur.target.targetPath,
          mode: cur.target.action,
        });
      }
    };

    const onPointerCancel = () => {
      fileDragRef.current = null;
      setFileDrag(null);
    };

    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    window.addEventListener('pointercancel', onPointerCancel);
    window.addEventListener('keydown', onModKeyChange);
    window.addEventListener('keyup', onModKeyChange);
    document.documentElement.addEventListener('pointerleave', onDocPointerLeave);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerUp);
      window.removeEventListener('pointercancel', onPointerCancel);
      window.removeEventListener('keydown', onModKeyChange);
      window.removeEventListener('keyup', onModKeyChange);
      document.documentElement.removeEventListener('pointerleave', onDocPointerLeave);
    };
  }, [
    isFileDragging,
    tauriEnv,
    hitTestDropTargetAt,
    triggerOutboundOleDrag,
    handlePinDraggedItems,
    trashPaths,
    startExplorerTransfer,
  ]);

  const activeDropTarget = fileDrag?.active ? fileDrag.target : (osDropTarget?.target ?? null);
  const activeDropPane: ExplorerPaneId | null = fileDrag?.active
    ? fileDrag.targetPane
    : (osDropTarget?.pane ?? null);
  const activeDropTargetPath = activeDropTarget?.valid ? activeDropTarget.targetPath : null;
  const activeDropTargetKind: DragDropTargetKind = activeDropTarget?.valid
    ? activeDropTarget.kind
    : 'none';

  const batchRenameExistingNames = useMemo(() => {
    const byParent = new Map<string, Set<string>>();
    if (!batchRenameEntries || batchRenameEntries.length === 0) {
      return byParent;
    }
    const seenParents = new Set<string>();
    for (const entry of batchRenameEntries) {
      const par = extractParentPathLocal(entry.path);
      if (!par) continue;
      const normPar = normalizeLocationKey(par);
      if (seenParents.has(normPar)) continue;
      seenParents.add(normPar);
      byParent.set(normPar, new Set(getExistingNamesInDir(par)));
    }
    return byParent;
  }, [batchRenameEntries, getExistingNamesInDir]);

  const propertiesModalFolderSize =
    propertiesDetails && !propertiesDetails.isMulti && propertiesDetails.isDir && propertiesDetails.paths[0]
      ? (folderSizeMap[normalizeLocationKey(propertiesDetails.paths[0])] ??
          propertiesDetails.cachedFolderSize ??
          null)
      : null;

  // Story 2.5: QuickLook lifecycle, single-round-trip hydration & neighbor cycling
  const closeQuickLook = useCallback(() => {
    quickLookSeqRef.current += 1;
    quickLookTokenRef.current = null;
    if (tauriEnv) {
      void quicklookClose().catch(() => {});
    } else {
      mockQuickLookClose();
    }
    setQuickLookEntry(null);
    setQuickLookSession(null);
    setQuickLookLoading(false);
    setQuickLookError(null);
  }, [tauriEnv]);

  useEffect(() => {
    return () => {
      if (quickLookTokenRef.current) {
        if (tauriEnv) {
          void quicklookClose().catch(() => {});
        } else {
          mockQuickLookClose();
        }
        quickLookTokenRef.current = null;
      }
    };
  }, [tauriEnv]);

  const openQuickLookForEntry = useCallback(
    (entry: FileEntry) => {
      closeContextMenu();
      setCrumbDropdown(null);
      setMoreMenuPos(null);
      setFilterPopoverPos(null);
      setCreateMenuPos(null);
      cancelActiveSha256();
      cancelActiveInspectorFolderSize();
      setSha256Error(null);

      // Immediate <16ms visual mount with already-known FileEntry metadata
      setQuickLookEntry(entry);
      setQuickLookError(null);
      setQuickLookLoading(true);
      quickLookSeqRef.current += 1;
      const seq = quickLookSeqRef.current;

      void (async () => {
        try {
          const nextSess = tauriEnv
            ? await quicklookOpen(entry.path)
            : mockQuickLookOpen(entry.path);
          if (!mountedRef.current || quickLookSeqRef.current !== seq) {
            if (nextSess.token) {
              if (tauriEnv) {
                void quicklookClose(nextSess.token).catch(() => {});
              } else {
                mockQuickLookClose(nextSess.token);
              }
            }
            return;
          }
          const prevTok = quickLookTokenRef.current;
          if (prevTok && prevTok !== nextSess.token) {
            if (tauriEnv) {
              void quicklookClose(prevTok).catch(() => {});
            } else {
              mockQuickLookClose(prevTok);
            }
          }
          quickLookTokenRef.current = nextSess.token;
          setQuickLookSession(nextSess);
          setQuickLookLoading(false);
          if (nextSess.cachedSha256) {
            setSha256Result(nextSess.cachedSha256);
          }
          if (nextSess.isDir && nextSess.cachedFolderSize) {
            const k = normalizeLocationKey(nextSess.path);
            const cachedSize = nextSess.cachedFolderSize;
            setFolderSizeMap((prev) => ({
              ...prev,
              [k]: cachedSize,
            }));
          }
        } catch (err) {
          if (!mountedRef.current || quickLookSeqRef.current !== seq) return;
          setQuickLookLoading(false);
          setQuickLookError(formatIpcError(err));
        }
      })();
    },
    [
      tauriEnv,
      closeContextMenu,
      cancelActiveSha256,
      cancelActiveInspectorFolderSize,
    ],
  );

  const quickLookNeighborEntries = useMemo<FileEntry[]>(() => {
    if (isMillerView && !isSubfolderSearchMode) {
      const colPath = millerTrail.columnPaths[millerTrail.activeColIndex];
      if (!colPath) return [];
      const colKey = normalizeLocationKey(colPath);
      return filteredMillerRecords[colKey]?.listing?.entries ?? [];
    }
    return activeDisplayEntries;
  }, [
    isMillerView,
    isSubfolderSearchMode,
    millerTrail.columnPaths,
    millerTrail.activeColIndex,
    filteredMillerRecords,
    activeDisplayEntries,
  ]);
  const quickLookNeighborEntriesRef = useRef<FileEntry[]>(quickLookNeighborEntries);
  quickLookNeighborEntriesRef.current = quickLookNeighborEntries;

  const quickLookPosition = useMemo(
    () =>
      quickLookEntry
        ? getQuickLookPosition(quickLookNeighborEntries, quickLookEntry.path)
        : { index: -1, total: 0, canStep: false },
    [quickLookEntry, quickLookNeighborEntries],
  );

  const stepQuickLook = useCallback(
    (delta: 1 | -1) => {
      const current = quickLookEntryRef.current;
      if (!current) return;
      const entries = quickLookNeighborEntriesRef.current;
      const nextEntry = stepQuickLookNeighbor(entries, current.path, delta);
      if (!nextEntry) return;

      const ws = workspaceRef.current;
      const curLeft = getActiveTab(ws, 'left');
      const deepest = getMillerDeepestDir(millerTrailRef.current, curLeft.path);
      const inMillerNow =
        isTabInMillerMode(ws, curLeft) &&
        !(
          filterRef.current.scope === 'subfolders' &&
          isSearchOrFilterActive(filterRef.current) &&
          !isVirtualLocation(deepest)
        );

      if (inMillerNow) {
        handleMillerSelectItem(millerTrailRef.current.activeColIndex, nextEntry);
      } else {
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        updateWorkspace(
          (prev) =>
            updateTabInPane(prev, pane, tab.id, (t) => ({
              ...t,
              selectedPaths: [nextEntry.path],
              anchorPath: nextEntry.path,
            })),
          false,
        );
        scrollSeqRef.current += 1;
        setPendingScroll({
          tabId: tab.id,
          path: nextEntry.path,
          seq: scrollSeqRef.current,
        });
      }

      openQuickLookForEntry(nextEntry);
    },
    [handleMillerSelectItem, updateWorkspace, openQuickLookForEntry],
  );

  const handleToggleQuickLook = useCallback(() => {
    if (quickLookEntryRef.current) {
      closeQuickLook();
      return;
    }
    const target = inspectorSelectedEntriesRef.current[0] ?? null;
    if (target) {
      openQuickLookForEntry(target);
    }
  }, [closeQuickLook, openQuickLookForEntry]);

  const handleQuickLookOpenEntry = useCallback(
    (entry: FileEntry) => {
      if (!quickLookEntryRef.current) return;
      closeQuickLook();
      handleOpenInspectedEntry(entry);
    },
    [closeQuickLook, handleOpenInspectedEntry],
  );

  const quickLookThumbUri = quickLookEntry
    ? (thumbMap[makeThumbKey(quickLookEntry, 128)] ??
        thumbMap[makeThumbKey(quickLookEntry, 32)] ??
        null)
    : null;
  const retainedQuickLookThumbUri = useRetainedValue(quickLookThumbUri, quickLookPresence.mounted);
  const quickLookFolderSize = quickLookEntry?.isDir
    ? (folderSizeMap[normalizeLocationKey(quickLookEntry.path)] ?? null)
    : null;

  // Global keyboard & mouse XButton1/2 navigation inside Explorer window
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const editing = isEditableTarget(e.target);
      const hasModalOpen = Boolean(
        quickLookEntry ||
          permanentDeleteEntries ||
          batchRenameEntries ||
          propertiesPaths ||
          emptyTrashConfirmOpen,
      );

      // Ctrl+F -> focus inline search input (blocked while any Story 2.3/2.5 modal is open)
      if (!hasModalOpen && e.ctrlKey && !e.altKey && e.code === 'KeyF') {
        e.preventDefault();
        setCrumbDropdown(null);
        setMoreMenuPos(null);
        setPathEditing(false);
        const inp = searchInputRef.current;
        if (inp) {
          inp.focus();
          inp.select();
        }
        return;
      }

      // Ctrl+L / Alt+D -> focus path bar (blocked while any Story 2.3/2.5 modal is open)
      if (
        !hasModalOpen &&
        ((e.ctrlKey && e.code === 'KeyL') || (e.altKey && e.code === 'KeyD'))
      ) {
        e.preventDefault();
        startPathEdit();
        return;
      }

      if (e.key === 'Escape') {
        if (quickLookEntry) {
          e.preventDefault();
          closeQuickLook();
          return;
        }
        if (permanentDeleteEntries) {
          e.preventDefault();
          if (!permanentDeleteSubmitting) setPermanentDeleteEntries(null);
          return;
        }
        if (batchRenameEntries) {
          e.preventDefault();
          if (!batchRenameSubmitting) setBatchRenameEntries(null);
          return;
        }
        if (propertiesPaths) {
          e.preventDefault();
          closePropertiesModal();
          return;
        }
        if (renameStateRef.current) {
          e.preventDefault();
          cancelInlineRename();
          return;
        }
        if (fileDragRef.current?.active) {
          e.preventDefault();
          fileDragRef.current = null;
          setFileDrag(null);
          return;
        }
        if (contextMenuRef.current) {
          e.preventDefault();
          closeContextMenu();
          return;
        }
        if (emptyTrashConfirmOpen) {
          e.preventDefault();
          if (!emptyingTrash) setEmptyTrashConfirmOpen(false);
          return;
        }
        if (
          createMenuPos ||
          crumbDropdown ||
          moreMenuPos ||
          filterPopoverPos ||
          viewModeMenuPos ||
          favCtxMenu ||
          favStylePopover ||
          favPlusMenuPos ||
          tabCtxMenu ||
          driveCtxMenu ||
          systemCtxMenu ||
          tagCtxMenu ||
          tagEditorPopover
        ) {
          e.preventDefault();
          closeAllAuxMenus();
          return;
        }
        if (typeAheadRef.current.buffer) {
          e.preventDefault();
          clearTypeAhead();
          return;
        }
        if (pathEditing) {
          e.preventDefault();
          setPathEditing(false);
          return;
        }
        if (isSearchOrFilterActive(filterRef.current) || filterRef.current.scope !== 'folder') {
          e.preventDefault();
          handleResetSearch();
          return;
        }
        if (document.activeElement === searchInputRef.current) {
          e.preventDefault();
          searchInputRef.current?.blur();
          return;
        }
        const wsEsc = workspaceRef.current;
        const cur = getActiveTab(wsEsc);
        const inMillerEsc = isTabInMillerMode(wsEsc, cur);
        const trailEsc = millerTrailRef.current;
        if (
          inMillerEsc &&
          (trailEsc.focusedEntryPath !== null || Object.keys(trailEsc.selectedByCol).length > 0)
        ) {
          e.preventDefault();
          setMillerTrail((prev) => ({
            ...prev,
            selectedByCol: {},
            focusedEntryPath: null,
            focusedIsFile: false,
          }));
          if (cur.selectedPaths.length > 0) {
            updateWorkspace(
              (prev) =>
                updateTabInPane(prev, 'left', cur.id, (t) => ({
                  ...t,
                  selectedPaths: [],
                  anchorPath: null,
                })),
              false,
            );
          }
          return;
        }
        if (cur.selectedPaths.length > 0) {
          e.preventDefault();
          const p = wsEsc.dualPane ? wsEsc.activePane : 'left';
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, p, cur.id, (t) => ({
                ...t,
                selectedPaths: [],
                anchorPath: null,
              })),
            false,
          );
          return;
        }
        e.preventDefault();
        handleHideWindow();
        return;
      }

      // Tab & dual-pane shortcuts (`F3`, `Ctrl+T`, `Ctrl+Shift+T`, `Ctrl+W`, `Ctrl+Tab`) stay
      // responsive even while the Smart New Tab Hub jump bar or search input has focus
      // (blocked while any modal, rename, or menu popover is open).
      if (
        !hasModalOpen &&
        !renameStateRef.current &&
        !contextMenuRef.current &&
        !createMenuPos &&
        !crumbDropdown &&
        !moreMenuPos &&
        !filterPopoverPos &&
        !viewModeMenuPos &&
        !favCtxMenu &&
        !favStylePopover &&
        !favPlusMenuPos &&
        !tabCtxMenu &&
        !driveCtxMenu &&
        !systemCtxMenu &&
        !tagCtxMenu &&
        !tagEditorPopover
      ) {
        if (e.key === 'F3' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
          e.preventDefault();
          handleToggleDualPane();
          return;
        }

        if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyN') {
          e.preventDefault();
          const curPath = getEffectiveCurrentPath();
          if (tauriEnv) {
            void openNewExplorerWindow(curPath || null).catch((err) =>
              showToast(formatIpcError(err)),
            );
          } else {
            showToast('Новое окно Obsidian Explorer');
          }
          return;
        }

        if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyT') {
          e.preventDefault();
          const ws = workspaceRef.current;
          const pane = ws.dualPane ? ws.activePane : 'left';
          handleNewTabAction(pane);
          return;
        }

        if (e.ctrlKey && e.shiftKey && !e.altKey && e.code === 'KeyT') {
          e.preventDefault();
          closeContextMenu();
          setCreateMenuPos(null);
          setCrumbDropdown(null);
          setMoreMenuPos(null);
          setFilterPopoverPos(null);
          setPathEditing(false);
          blurStaleTabChromeFocus();
          updateWorkspace((prev) => reopenLastClosedTab(prev));
          return;
        }

        if (
          e.ctrlKey &&
          !e.shiftKey &&
          !e.altKey &&
          (e.code === 'KeyW' || e.key === 'F4')
        ) {
          e.preventDefault();
          blurStaleTabChromeFocus();
          const ws = workspaceRef.current;
          const pane = ws.dualPane ? ws.activePane : 'left';
          const tab = getActiveTab(ws, pane);
          handleCloseTabAction(pane, tab.id);
          return;
        }

        if (
          e.ctrlKey &&
          !e.altKey &&
          (e.key === 'Tab' || e.key === 'PageDown' || e.key === 'PageUp')
        ) {
          e.preventDefault();
          closeContextMenu();
          setCreateMenuPos(null);
          setCrumbDropdown(null);
          setMoreMenuPos(null);
          setFilterPopoverPos(null);
          setPathEditing(false);
          blurStaleTabChromeFocus();
          const ws = workspaceRef.current;
          const pane = ws.dualPane ? ws.activePane : 'left';
          const delta: 1 | -1 =
            e.key === 'PageUp' || (e.key === 'Tab' && e.shiftKey) ? -1 : 1;
          cancelSearchAndFolderWorkForNav();
          updateWorkspace((prev) => cycleActiveTab(prev, pane, delta));
          return;
        }

        if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey) {
          const digitMatch = /^(?:Digit|Numpad)([1-9])$/.exec(e.code);
          if (digitMatch) {
            const num = Number(digitMatch[1]);
            e.preventDefault();
            closeContextMenu();
            setCreateMenuPos(null);
            setCrumbDropdown(null);
            setMoreMenuPos(null);
            setFilterPopoverPos(null);
            setPathEditing(false);
            blurStaleTabChromeFocus();
            const ws = workspaceRef.current;
            const pane = ws.dualPane ? ws.activePane : 'left';
            cancelSearchAndFolderWorkForNav();
            updateWorkspace((prev) =>
              activateTabByIndex(prev, pane, num - 1, num === 9),
            );
            return;
          }
        }
      }

      if (editing) return;
      if (quickLookEntry || permanentDeleteEntries || batchRenameEntries || propertiesPaths) return;
      if (contextMenuRef.current) return;

      // Story 2.5: Space opens QuickLook on hovered entry or active selected item
      if (
        e.code === 'Space' &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey &&
        !favCtxMenu &&
        !favStylePopover &&
        !favPlusMenuPos
      ) {
        const spaceTarget = e.target instanceof Element ? e.target : null;
        const onSelectableItem = Boolean(
          spaceTarget?.closest('.exp-miller-item, .exp-file-row, .exp-tile'),
        );
        const onInteractiveChrome =
          !onSelectableItem &&
          Boolean(
            spaceTarget?.closest(
              'button, a, [role="tab"], [role="radio"], [role="radiogroup"], [role="menu"], [role="menuitem"], [role="menuitemcheckbox"], [role="slider"]',
            ),
          );
        if (!onInteractiveChrome) {
          const target = hoveredEntryRef.current ?? inspectorSelectedEntriesRef.current[0] ?? null;
          if (target) {
            e.preventDefault();
            openQuickLookForEntry(target);
            return;
          }
        }
      }

      // Story 2.3 keyboard shortcuts: Ctrl+Shift+N, F2, Ctrl+C/X/V, Ctrl+Z, Del/Shift+Del, Alt+Enter
      if (e.ctrlKey && e.shiftKey && !e.altKey && e.code === 'KeyN') {
        e.preventDefault();
        handleCreateItem('folder');
        return;
      }

      if (e.key === 'F2' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        e.preventDefault();
        handleTriggerRename();
        return;
      }

      if (e.ctrlKey && e.shiftKey && !e.altKey && e.code === 'KeyC') {
        e.preventDefault();
        handleCopySelectedOrCurrentPath();
        return;
      }

      if (
        (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) &&
        !e.ctrlKey &&
        !e.altKey
      ) {
        e.preventDefault();
        openContextMenuFromKeyboard();
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && (e.code === 'Digit0' || e.code === 'Numpad0')) {
        e.preventDefault();
        handleResetZoom();
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'Digit1') {
        e.preventDefault();
        handleViewModeChange('list');
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'Digit2') {
        e.preventDefault();
        handleViewModeChange('grid');
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'Digit3') {
        e.preventDefault();
        handleViewModeChange('columns');
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyC') {
        e.preventDefault();
        handleClipboardCopyOrCut('copy');
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyX') {
        e.preventDefault();
        handleClipboardCopyOrCut('cut');
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyV') {
        e.preventDefault();
        handleClipboardPaste();
        return;
      }

      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.code === 'KeyZ') {
        e.preventDefault();
        handleUndoLast();
        return;
      }

      if (e.key === 'Delete' && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        if (e.shiftKey) {
          handleRequestPermanentDelete();
        } else {
          handleTrashSelected();
        }
        return;
      }

      if (e.altKey && !e.ctrlKey && !e.shiftKey && e.key === 'Enter') {
        e.preventDefault();
        openPropertiesForCurrent();
        return;
      }

      if (e.key === 'F5' || (e.ctrlKey && !e.shiftKey && e.code === 'KeyR')) {
        e.preventDefault();
        handleRefreshActive();
        return;
      }

      if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && workspaceRef.current.dualPane) {
        e.preventDefault();
        cancelSearchAndFolderWorkForNav();
        updateWorkspace((prev) => switchActivePane(prev));
        return;
      }

      if (e.ctrlKey && !e.shiftKey && e.code === 'KeyH') {
        e.preventDefault();
        handleToggleHidden();
        return;
      }

      if (e.altKey && e.key === 'ArrowLeft') {
        e.preventDefault();
        handleGoBack();
        return;
      }

      if (e.altKey && e.key === 'ArrowRight') {
        e.preventDefault();
        handleGoForward();
        return;
      }

      if (e.altKey && e.key === 'ArrowUp') {
        e.preventDefault();
        handleGoUp();
        return;
      }

      if (e.ctrlKey && e.code === 'KeyA') {
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        const entries = activeDisplayEntriesRef.current;
        if (entries.length > 0 && !isTabInMillerMode(ws, tab)) {
          e.preventDefault();
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, pane, tab.id, (t) => ({
                ...t,
                selectedPaths: entries.map((item) => item.path),
                anchorPath: entries[0].path,
              })),
            false,
          );
        }
        return;
      }

      // Preserve native keyboard activation for focused buttons, tabs, menus, and SegmentedControl,
      // while allowing focused Miller Columns items (`.exp-miller-item`) to handle arrow/Home/End/Enter keys.
      const targetEl = e.target as HTMLElement | null;
      const isMillerItemFocus = Boolean(targetEl?.closest('.exp-miller-item'));
      if (
        e.defaultPrevented ||
        (!isMillerItemFocus &&
          targetEl?.closest(
            'button, a, [role="tab"], [role="radio"], [role="radiogroup"], [role="menu"], [role="menuitem"], [role="menuitemcheckbox"]',
          ))
      ) {
        return;
      }

      // Miller Columns keyboard navigation (↑ / ↓ / ← / → / Home / End / Enter)
      const wsCur = workspaceRef.current;
      const leftTabCur = getActiveTab(wsCur, 'left');
      const deepestCur = getMillerDeepestDir(millerTrailRef.current, leftTabCur.path);
      const inMillerNow =
        isTabInMillerMode(wsCur, leftTabCur) &&
        !(
          filterRef.current.scope === 'subfolders' &&
          isSearchOrFilterActive(filterRef.current) &&
          !isVirtualLocation(deepestCur)
        );
      if (
        inMillerNow &&
        (e.key === 'ArrowDown' ||
          e.key === 'ArrowUp' ||
          e.key === 'ArrowLeft' ||
          e.key === 'ArrowRight' ||
          e.key === 'Home' ||
          e.key === 'End' ||
          e.key === 'Enter')
      ) {
        const trail = millerTrailRef.current;
        const colIdx = trail.activeColIndex;
        const colPath = trail.columnPaths[colIdx];
        if (!colPath) return;
        const colKey = normalizeLocationKey(colPath);
        const rawColEntries = millerRecordsRef.current[colKey]?.listing?.entries ?? [];
        const filterColIdx = Math.max(0, trail.columnPaths.length - 1);
        const colEntries =
          isSearchOrFilterActive(filterRef.current) && colIdx === filterColIdx
            ? applyExplorerFilters(rawColEntries, filterRef.current)
            : rawColEntries;

        if (e.key === 'ArrowLeft') {
          if (colIdx > 0) {
            e.preventDefault();
            handleMillerFocusColumn(colIdx - 1);
          }
          return;
        }
        if (e.key === 'ArrowRight') {
          if (colIdx + 1 < trail.columnPaths.length) {
            e.preventDefault();
            const nextColIdx = colIdx + 1;
            handleMillerFocusColumn(nextColIdx);
            const nextKey = normalizeLocationKey(trail.columnPaths[nextColIdx]);
            const nextEntries = millerRecordsRef.current[nextKey]?.listing?.entries ?? [];
            if (nextEntries.length > 0) {
              handleMillerSelectItem(nextColIdx, nextEntries[0]);
            }
          }
          return;
        }
        if (e.key === 'Enter') {
          const focusedKey = normalizeLocationKey(trail.focusedEntryPath ?? '');
          const focused = colEntries.find((it) => normalizeLocationKey(it.path) === focusedKey);
          if (focused) {
            e.preventDefault();
            handleOpenInspectedEntry(focused);
          }
          return;
        }
        if (colEntries.length === 0) return;
        e.preventDefault();
        const curSelKey = normalizeLocationKey(
          colIdx + 1 < trail.columnPaths.length
            ? trail.columnPaths[colIdx + 1]
            : (trail.focusedEntryPath ?? ''),
        );
        const curIdx = curSelKey
          ? colEntries.findIndex((it) => normalizeLocationKey(it.path) === curSelKey)
          : -1;
        let nextIdx = 0;
        if (e.key === 'Home') nextIdx = 0;
        else if (e.key === 'End') nextIdx = colEntries.length - 1;
        else if (e.key === 'ArrowDown') nextIdx = curIdx < 0 ? 0 : Math.min(colEntries.length - 1, curIdx + 1);
        else if (e.key === 'ArrowUp') nextIdx = curIdx <= 0 ? 0 : curIdx - 1;
        const nextEntry = colEntries[nextIdx];
        if (nextEntry) {
          handleMillerSelectItem(colIdx, nextEntry);
        }
        return;
      }

      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        const entries = activeDisplayEntriesRef.current;
        if (entries.length === 0) return;
        e.preventDefault();
        const curSel = tab.selectedPaths[tab.selectedPaths.length - 1] ?? null;
        const curIdx = curSel ? entries.findIndex((item) => item.path === curSel) : -1;
        let nextIdx = 0;
        if (e.key === 'Home') nextIdx = 0;
        else if (e.key === 'End') nextIdx = entries.length - 1;
        else if (e.key === 'ArrowDown') nextIdx = curIdx < 0 ? 0 : Math.min(entries.length - 1, curIdx + 1);
        else if (e.key === 'ArrowUp') nextIdx = curIdx <= 0 ? 0 : curIdx - 1;

        const targetEntry = entries[nextIdx];
        if (!targetEntry) return;
        updateWorkspace(
          (prev) =>
            updateTabInPane(prev, pane, tab.id, (t) => ({
              ...t,
              selectedPaths: [targetEntry.path],
              anchorPath: targetEntry.path,
            })),
          false,
        );
        scrollSeqRef.current += 1;
        setPendingScroll({ tabId: tab.id, path: targetEntry.path, seq: scrollSeqRef.current });
        return;
      }

      if (e.key === 'Enter') {
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        const entries = activeDisplayEntriesRef.current;
        const sel = tab.selectedPaths[0];
        if (!sel) return;
        const target = entries.find((item) => item.path === sel);
        if (target) {
          e.preventDefault();
          handleOpenEntry(pane, tab.id, target);
        }
        return;
      }

      // Windows-style in-folder type-ahead jump (typing letters/digits selects matching file/folder)
      if (
        !e.ctrlKey &&
        !e.altKey &&
        !e.metaKey &&
        e.key.length === 1 &&
        /^[\p{L}\p{N}._\-]$/u.test(e.key) &&
        !createMenuPos &&
        !crumbDropdown &&
        !moreMenuPos &&
        !filterPopoverPos &&
        !viewModeMenuPos &&
        !favCtxMenu &&
        !favStylePopover &&
        !favPlusMenuPos &&
        !tabCtxMenu &&
        !driveCtxMenu &&
        !systemCtxMenu &&
        !tagCtxMenu &&
        !tagEditorPopover
      ) {
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        if (isNewTabLocation(tab.path)) return;

        const now = Date.now();
        const prevBuf = now - typeAheadRef.current.lastAt > 900 ? '' : typeAheadRef.current.buffer;
        const chLow = e.key.toLowerCase();
        const isRepeatSingle = prevBuf.length === 1 && prevBuf === chLow;
        const nextBuf = isRepeatSingle ? chLow : `${prevBuf}${chLow}`;

        const commitTypeAhead = (matchedBuf: string) => {
          typeAheadRef.current.buffer = matchedBuf;
          typeAheadRef.current.lastAt = now;
          if (typeAheadRef.current.timer !== null) {
            window.clearTimeout(typeAheadRef.current.timer);
          }
          setTypeAheadQuery(matchedBuf);
          typeAheadRef.current.timer = window.setTimeout(() => {
            typeAheadRef.current.buffer = '';
            typeAheadRef.current.timer = null;
            setTypeAheadQuery('');
          }, 950);
        };

        if (inMillerNow) {
          const trail = millerTrailRef.current;
          const colIdx = trail.activeColIndex;
          const colPath = trail.columnPaths[colIdx];
          if (!colPath) return;
          const colKey = normalizeLocationKey(colPath);
          const rawColEntries = millerRecordsRef.current[colKey]?.listing?.entries ?? [];
          const filterColIdx = Math.max(0, trail.columnPaths.length - 1);
          const colEntries =
            isSearchOrFilterActive(filterRef.current) && colIdx === filterColIdx
              ? applyExplorerFilters(rawColEntries, filterRef.current)
              : rawColEntries;
          if (colEntries.length === 0) return;

          const curSelKey = normalizeLocationKey(
            colIdx + 1 < trail.columnPaths.length
              ? trail.columnPaths[colIdx + 1]
              : (trail.focusedEntryPath ?? ''),
          );
          const curIdx = curSelKey
            ? colEntries.findIndex((it) => normalizeLocationKey(it.path) === curSelKey)
            : -1;

          let matchIdx = findTypeAheadMatchIndex(colEntries, nextBuf, curIdx, isRepeatSingle);
          let appliedBuf = nextBuf;
          if (matchIdx < 0 && prevBuf.length > 0) {
            matchIdx = findTypeAheadMatchIndex(colEntries, chLow, curIdx, true);
            appliedBuf = chLow;
          }
          if (matchIdx >= 0) {
            e.preventDefault();
            commitTypeAhead(appliedBuf);
            handleMillerSelectItem(colIdx, colEntries[matchIdx]);
          }
          return;
        }

        const entries = activeDisplayEntriesRef.current;
        if (entries.length === 0) return;
        const curSel = tab.selectedPaths[tab.selectedPaths.length - 1] ?? null;
        const curIdx = curSel ? entries.findIndex((item) => item.path === curSel) : -1;

        let matchIdx = findTypeAheadMatchIndex(entries, nextBuf, curIdx, isRepeatSingle);
        let appliedBuf = nextBuf;
        if (matchIdx < 0 && prevBuf.length > 0) {
          matchIdx = findTypeAheadMatchIndex(entries, chLow, curIdx, true);
          appliedBuf = chLow;
        }
        if (matchIdx >= 0) {
          const matchedEntry = entries[matchIdx];
          e.preventDefault();
          commitTypeAhead(appliedBuf);
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, pane, tab.id, (t) => ({
                ...t,
                selectedPaths: [matchedEntry.path],
                anchorPath: matchedEntry.path,
              })),
            false,
          );
          scrollSeqRef.current += 1;
          setPendingScroll({ tabId: tab.id, path: matchedEntry.path, seq: scrollSeqRef.current });
        }
      }
    };

    const onMouseUp = (e: MouseEvent) => {
      if (
        quickLookEntry ||
        permanentDeleteEntries ||
        batchRenameEntries ||
        propertiesPaths ||
        contextMenuRef.current
      ) {
        return;
      }
      if (e.button === 3) {
        e.preventDefault();
        handleGoBack();
      } else if (e.button === 4) {
        e.preventDefault();
        handleGoForward();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('mouseup', onMouseUp);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('mouseup', onMouseUp);
    };
  }, [
    createMenuPos,
    crumbDropdown,
    moreMenuPos,
    filterPopoverPos,
    viewModeMenuPos,
    favCtxMenu,
    favStylePopover,
    favPlusMenuPos,
    tabCtxMenu,
    driveCtxMenu,
    systemCtxMenu,
    tagCtxMenu,
    tagEditorPopover,
    emptyTrashConfirmOpen,
    emptyingTrash,
    closeAllAuxMenus,
    clearTypeAhead,
    pathEditing,
    permanentDeleteEntries,
    permanentDeleteSubmitting,
    batchRenameEntries,
    batchRenameSubmitting,
    propertiesPaths,
    quickLookEntry,
    closeQuickLook,
    openQuickLookForEntry,
    closePropertiesModal,
    cancelInlineRename,
    startPathEdit,
    updateWorkspace,
    handleHideWindow,
    handleToggleDualPane,
    handleRefreshActive,
    handleNewTabAction,
    handleCloseTabAction,
    blurStaleTabChromeFocus,
    handleToggleHidden,
    handleGoBack,
    handleGoForward,
    handleGoUp,
    handleOpenEntry,
    handleOpenInspectedEntry,
    handleResetSearch,
    cancelSearchAndFolderWorkForNav,
    handleMillerFocusColumn,
    handleMillerSelectItem,
    handleCreateItem,
    handleTriggerRename,
    handleClipboardCopyOrCut,
    handleClipboardPaste,
    handleUndoLast,
    handleTrashSelected,
    handleRequestPermanentDelete,
    openPropertiesForCurrent,
    closeContextMenu,
    handleCopySelectedOrCurrentPath,
    openContextMenuFromKeyboard,
    handleViewModeChange,
  ]);

  // Status bar summary — always shows folder info when unselected, and combined total size
  // (including selected folders!) when 1 or multiple items are selected.
  const activeRawEntries = activeRecord.listing?.entries ?? [];
  const selectedSummary = useMemo(() => {
    if (isActiveNewTab) {
      return 'Новая вкладка';
    }
    if (isMillerView && !isSubfolderSearchMode) {
      if (millerFocusedEntry) {
        if (millerFocusedEntry.isDir) {
          const fInfo = folderSizeMap[normalizeLocationKey(millerFocusedEntry.path)];
          if (fInfo && !fInfo.error) {
            return `Папка: ${millerFocusedEntry.name} · ${fInfo.truncated ? '> ' : ''}${formatFileSize(fInfo.sizeBytes, false)}`;
          }
          return `Папка: ${millerFocusedEntry.name}`;
        }
        return `${millerFocusedEntry.name} · ${formatFileSize(millerFocusedEntry.sizeBytes, false)}`;
      }
      const deepDir = getMillerDeepestDir(millerTrail, leftActiveTab.path);
      const deepKey = normalizeLocationKey(deepDir);
      const deepEntries = millerRecords[deepKey]?.listing?.entries ?? activeRawEntries;
      let fCount = 0;
      let dCount = 0;
      let directBytes = 0;
      for (const e of deepEntries) {
        if (e.isDir) dCount += 1;
        else {
          fCount += 1;
          directBytes += Math.max(0, e.sizeBytes || 0);
        }
      }
      const base = formatObjectCountRu(deepEntries.length);
      if (dCount === 0 && fCount > 0) {
        return `${base} · ${formatFileSize(directBytes, false)}`;
      }
      return base;
    }

    if (activeTab.selectedPaths.length === 0) {
      if (isSubfolderSearchMode) {
        return `Найдено: ${formatObjectCountRu(activeDisplayEntries.length)}`;
      }
      let folderCount = 0;
      let fileCount = 0;
      let totalBytes = 0;
      let knownDirs = 0;
      let truncated = false;
      for (const entry of activeDisplayEntries) {
        if (entry.isDir) {
          folderCount += 1;
          const info = folderSizeMap[normalizeLocationKey(entry.path)];
          if (info && !info.error) {
            totalBytes += info.sizeBytes;
            knownDirs += 1;
            if (info.truncated) truncated = true;
          }
        } else {
          fileCount += 1;
          totalBytes += Math.max(0, entry.sizeBytes || 0);
        }
      }

      const selfFolderInfo = folderSizeMap[normalizeLocationKey(activeTab.path)];
      if (selfFolderInfo && !selfFolderInfo.error && !searchOrFilterActive) {
        totalBytes = selfFolderInfo.sizeBytes;
        knownDirs = folderCount;
        truncated = selfFolderInfo.truncated;
      }

      const prefix =
        searchOrFilterActive && activeDisplayEntries.length !== activeRawEntries.length
          ? `Показано: ${activeDisplayEntries.length} из ${activeRawEntries.length}`
          : formatObjectCountRu(activeDisplayEntries.length);

      const parts: string[] = [];
      if (folderCount > 0) {
        parts.push(formatRussianCount(folderCount, 'папка', 'папки', 'папок'));
      }
      if (fileCount > 0) {
        parts.push(formatRussianCount(fileCount, 'файл', 'файла', 'файлов'));
      }
      const breakdown = folderCount > 0 && fileCount > 0 ? ` (${parts.join(', ')})` : '';
      const hasKnownSize = fileCount > 0 || knownDirs > 0;
      const sizeSuffix = hasKnownSize
        ? ` · ${truncated ? '> ' : ''}${formatFileSize(totalBytes, false)}`
        : '';
      return `${prefix}${breakdown}${sizeSuffix}`;
    }

    const selSet = new Set(activeTab.selectedPaths.map(normalizeLocationKey));
    let totalBytes = 0;
    let folderCount = 0;
    let fileCount = 0;
    let unknownFolders = 0;
    let truncated = false;

    for (const entry of activeDisplayEntries) {
      const key = normalizeLocationKey(entry.path);
      if (!selSet.has(key)) continue;
      if (entry.isDir) {
        folderCount += 1;
        const info = folderSizeMap[key];
        if (info && !info.error) {
          totalBytes += info.sizeBytes;
          if (info.truncated) truncated = true;
        } else {
          unknownFolders += 1;
        }
      } else {
        fileCount += 1;
        totalBytes += Math.max(0, entry.sizeBytes || 0);
      }
    }

    const selCount = activeTab.selectedPaths.length;
    const base =
      selCount === 1
        ? `Выбран 1 из ${activeDisplayEntries.length}`
        : `Выбрано: ${selCount} из ${activeDisplayEntries.length}`;

    if (unknownFolders > 0 && selectedFolderSizesComputing && fileCount === 0 && folderCount === unknownFolders) {
      return `${base} · Подсчёт размера…`;
    }
    if (unknownFolders > 0 && selectedFolderSizesComputing) {
      return `${base} · ${truncated ? '> ' : '≥ '}${formatFileSize(totalBytes, false)}…`;
    }
    if (unknownFolders > 0 && (fileCount > 0 || folderCount > unknownFolders)) {
      return `${base} · ${truncated ? '> ' : '≥ '}${formatFileSize(totalBytes, false)} (частично)`;
    }
    if (fileCount > 0 || folderCount > unknownFolders) {
      return `${base} · ${truncated ? '> ' : ''}${formatFileSize(totalBytes, false)}`;
    }
    return base;
  }, [
    isActiveNewTab,
    isMillerView,
    isSubfolderSearchMode,
    millerFocusedEntry,
    millerTrail,
    leftActiveTab.path,
    millerRecords,
    activeTab.path,
    activeRawEntries,
    activeDisplayEntries,
    activeTab.selectedPaths,
    searchOrFilterActive,
    folderSizeMap,
    selectedFolderSizesComputing,
  ]);

  const activeDrive = useMemo(() => {
    const key = normalizeLocationKey(activeTab.path);
    return sidebarMeta.drives.find((d) => key.startsWith(normalizeLocationKey(d.path))) ?? null;
  }, [sidebarMeta.drives, activeTab.path]);

  const activePathKey = normalizeLocationKey(activeTab.path);

  const activeBreadcrumbs = useMemo<BreadcrumbPart[]>(() => {
    if (isActiveNewTab) {
      return [{ name: 'Новая вкладка', path: VIRTUAL_NEWTAB_URI }];
    }
    if (isMillerView && !isSubfolderSearchMode) {
      const deepDir = getMillerDeepestDir(millerTrail, leftActiveTab.path);
      const deepRec = millerRecords[normalizeLocationKey(deepDir)];
      if (deepRec?.listing && deepRec.listing.breadcrumbs.length > 0) {
        return deepRec.listing.breadcrumbs;
      }
    }
    if (
      !activeRecord.error &&
      activeRecord.listing &&
      activeRecord.listing.breadcrumbs.length > 0 &&
      normalizeLocationKey(activeRecord.listing.currentPath) === activePathKey
    ) {
      return activeRecord.listing.breadcrumbs;
    }
    return [{ name: activeTab.label, path: activeTab.path }];
  }, [
    isMillerView,
    isSubfolderSearchMode,
    millerTrail,
    millerRecords,
    activeRecord.error,
    activeRecord.listing,
    activePathKey,
    activeTab.label,
    activeTab.path,
  ]);

  const canNavigateBack = canGoBack(activeTab.history);
  const canNavigateForward = canGoForward(activeTab.history);
  const canNavigateUp = useMemo(() => {
    if (isMillerView && !isSubfolderSearchMode && millerTrail.columnPaths.length > 1) {
      return true;
    }
    if (
      !activeRecord.error &&
      activeRecord.listing &&
      normalizeLocationKey(activeRecord.listing.currentPath) === activePathKey
    ) {
      return Boolean(activeRecord.listing.parentPath);
    }
    return activeBreadcrumbs.length > 1;
  }, [
    isMillerView,
    isSubfolderSearchMode,
    millerTrail.columnPaths.length,
    activeRecord.error,
    activeRecord.listing,
    activePathKey,
    activeBreadcrumbs.length,
  ]);

  const effectiveVisibleCrumbStart = Math.min(
    visibleCrumbStart,
    Math.max(0, activeBreadcrumbs.length - 1),
  );
  const hiddenAncestorBreadcrumbs = useMemo(
    () => activeBreadcrumbs.slice(0, effectiveVisibleCrumbStart),
    [activeBreadcrumbs, effectiveVisibleCrumbStart],
  );
  const visibleBreadcrumbs = useMemo(
    () => activeBreadcrumbs.slice(effectiveVisibleCrumbStart),
    [activeBreadcrumbs, effectiveVisibleCrumbStart],
  );

  // Dynamically fold leading ancestor segments into `…` only when breadcrumbs actually exceed bar width
  useLayoutEffect(() => {
    if (pathEditing) return;
    const crumbsEl = crumbsRef.current;
    const measureEl = crumbsMeasureRef.current;
    if (!crumbsEl || !measureEl) return;

    const recompute = () => {
      const cs = window.getComputedStyle(crumbsEl);
      const padX = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0);
      const gapPx = parseFloat(cs.columnGap || cs.gap) || 1;
      const available = Math.floor(crumbsEl.clientWidth - padX);
      if (available <= 0) return;

      const segNodes = measureEl.querySelectorAll<HTMLElement>('[data-crumb-measure-idx]');
      const widths: number[] = [];
      segNodes.forEach((node) => {
        widths.push(Math.ceil(node.getBoundingClientRect().width));
      });
      const overflowNode = measureEl.querySelector<HTMLElement>('[data-crumb-measure-overflow]');
      const overflowWidth = overflowNode
        ? Math.ceil(overflowNode.getBoundingClientRect().width)
        : 44;

      const nextStart = computeVisibleBreadcrumbStartIndex(widths, available, overflowWidth, gapPx);
      setVisibleCrumbStart((prev) => (prev === nextStart ? prev : nextStart));
    };

    recompute();

    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      recompute();
    });
    observer.observe(crumbsEl);
    observer.observe(measureEl);
    return () => observer.disconnect();
  }, [activeBreadcrumbs, pathEditing]);

  useEffect(() => {
    if (crumbDropdown?.kind === 'ancestors' && effectiveVisibleCrumbStart === 0) {
      setCrumbDropdown(null);
    }
  }, [crumbDropdown?.kind, effectiveVisibleCrumbStart]);

  const leftClosingGhostCount = useMemo(
    () => closingTabGhosts.filter((g) => g.pane === 'left').length,
    [closingTabGhosts],
  );

  const topTabOverflow = useTabStripOverflow(
    topTabListRef,
    workspace.left.tabs.length,
    leftClosingGhostCount,
    !workspace.dualPane,
  );

  // Keep the active tab scrolled into view when opening or cycling many tabs in single-pane mode
  // (strictly gated on genuine horizontal overflow so closing a tab never leaves fractional scrollLeft).
  useEffect(() => {
    if (workspace.dualPane) return;
    const listEl = topTabListRef.current;
    if (!listEl) return;
    if (listEl.scrollWidth <= listEl.clientWidth + 2) {
      if (listEl.scrollLeft !== 0) listEl.scrollLeft = 0;
      return;
    }
    const escaped =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(leftActiveTab.id)
        : leftActiveTab.id.replace(/["\\]/g, '\\$&');
    const activeEl = listEl.querySelector<HTMLElement>(`[data-tab-id="${escaped}"]`);
    if (activeEl && typeof activeEl.scrollIntoView === 'function') {
      activeEl.scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'nearest' });
    }
  }, [workspace.dualPane, leftActiveTab.id, workspace.left.tabs.length, leftClosingGhostCount]);

  // Clean, deterministic focus transfer whenever the active tab changes (click, Ctrl+Tab, Alt+1..9, Ctrl+W, Ctrl+T):
  // never leaves focus trapped on a tab button (which would block Arrow/Space/Enter/type-ahead) or stale inputs.
  const prevActiveTabFocusKeyRef = useRef<string>(`${activePaneId}:${activeTab.id}`);
  useEffect(() => {
    const nextKey = `${activePaneId}:${activeTab.id}`;
    if (prevActiveTabFocusKeyRef.current === nextKey) return;
    prevActiveTabFocusKeyRef.current = nextKey;

    if (typeof document === 'undefined' || !winState.visible) return;
    if (
      quickLookEntry ||
      permanentDeleteEntries ||
      batchRenameEntries ||
      propertiesPaths ||
      emptyTrashConfirmOpen ||
      renameStateRef.current ||
      contextMenuRef.current ||
      pathEditing
    ) {
      return;
    }

    blurStaleTabChromeFocus();
    const targetPane = activePaneId;
    const targetIsNewTab = isNewTabLocation(activeTab.path);
    const raf = requestAnimationFrame(() => {
      const rootEl = rootRef.current;
      if (!rootEl) return;
      if (document.querySelector('[role="dialog"], [role="menu"], [data-explorer-context-menu="true"]')) {
        return;
      }
      if (targetIsNewTab) {
        const hubInput = rootEl.querySelector<HTMLInputElement>(
          `.exp-pane[data-pane="${targetPane}"] .exp-hub-jump-input`,
        );
        hubInput?.focus({ preventScroll: true });
      } else {
        const surface =
          rootEl.querySelector<HTMLElement>(
            `.exp-pane[data-pane="${targetPane}"] .exp-pane-viewport`,
          ) ?? rootEl.querySelector<HTMLElement>('.exp-miller-wrap');
        surface?.focus({ preventScroll: true });
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [
    activePaneId,
    activeTab.id,
    activeTab.path,
    winState.visible,
    quickLookEntry,
    permanentDeleteEntries,
    batchRenameEntries,
    propertiesPaths,
    emptyTrashConfirmOpen,
    pathEditing,
    blurStaleTabChromeFocus,
  ]);

  return (
    <div ref={rootRef} className="exp-root" data-shell-window="explorer" tabIndex={-1}>
      {!winState.maximized &&
        RESIZE_HANDLES.map((handle) => (
          <div
            key={handle.edge}
            className="shell-resize-handle"
            data-edge={handle.edge}
            role="presentation"
            aria-label={handle.ariaLabel}
            onMouseDown={(event) => handleResizeStart(handle.edge, event)}
          />
        ))}

      <div
        className="exp-chassis"
        data-maximized={winState.maximized ? 'true' : 'false'}
        data-dual-pane={workspace.dualPane ? 'true' : 'false'}
      >
        {/* ======================== LEFT SIDEBAR RAIL (#121216) ======================== */}
        <aside
          className={`exp-sidebar${workspace.sidebarCollapsed ? ' is-collapsed' : ''}`}
          aria-label="Навигация проводника"
        >
          <div
            className="exp-sidebar-body"
            onMouseDown={(e) => {
              if (e.target === e.currentTarget) handleDragWindowMouseDown(e);
            }}
          >
            {/* ИЗБРАННОЕ */}
            <div className="exp-nav-section">
              {!workspace.sidebarCollapsed && (
                <div
                  className={`exp-nav-group-head${
                    activeDropTargetKind === 'pin-favorites' &&
                    activeDropTarget?.favInsertPosition === 'end'
                      ? ' is-pin-target'
                      : ''
                  }`}
                  data-fav-pin-zone="end"
                  onMouseDown={handleDragWindowMouseDown}
                  onDoubleClick={handleChromeDoubleClick}
                >
                  <span className="exp-nav-group-label">Избранное</span>
                  <button
                    type="button"
                    data-fav-plus-trigger="true"
                    className="exp-mini-icon-btn"
                    title="Управление избранным"
                    aria-label="Управление избранным"
                    aria-expanded={Boolean(favPlusMenuPos)}
                    onClick={(e) => handleToggleFavPlusMenu(e.currentTarget)}
                  >
                    <PlusIcon className="ic12" />
                  </button>
                </div>
              )}

              <div className="exp-nav-list">
                {workspace.favorites.map((fav: ExplorerFavorite) => {
                  const favKey = normalizeLocationKey(fav.path);
                  const isRealFav = !isVirtualLocation(fav.path);
                  const isRealFolderFav = isRealFav && !fav.isFile;
                  const isActive = !fav.isFile && activePathKey === favKey;
                  const isSidebarDropTarget =
                    isRealFolderFav &&
                    activeDropTargetKind === 'sidebar' &&
                    Boolean(activeDropTargetPath) &&
                    normalizeLocationKey(activeDropTargetPath) === favKey;
                  const isDraggingThis = favDrag?.active && favDrag.fromId === fav.id;
                  const isFilePinBefore =
                    activeDropTargetKind === 'pin-favorites' &&
                    activeDropTarget?.favInsertOverId === fav.id &&
                    activeDropTarget.favInsertPosition === 'before';
                  const isFilePinAfter =
                    activeDropTargetKind === 'pin-favorites' &&
                    activeDropTarget?.favInsertOverId === fav.id &&
                    activeDropTarget.favInsertPosition === 'after';
                  const dragCls =
                    favDrag?.active && favDrag.overId === fav.id && favDrag.fromId !== fav.id
                      ? favDrag.position === 'after'
                        ? ' is-drag-after'
                        : ' is-drag-before'
                      : isFilePinAfter
                        ? ' is-drag-after'
                        : isFilePinBefore
                          ? ' is-drag-before'
                          : '';
                  const matchingQuickRoot = sidebarMeta.quickRoots.find(
                    (r) => normalizeLocationKey(r.path) === favKey,
                  );
                  const resolvedIcon =
                    fav.icon ||
                    (fav.isFile
                      ? defaultFavoriteIconForFile(fav.path)
                      : favKey === VIRTUAL_RECENT_URI
                        ? 'clock'
                        : defaultFavoriteIconForKind(matchingQuickRoot?.kind));
                  const favTagColor =
                    isRealFolderFav && resolvedIcon === 'folder'
                      ? resolveFolderTagColor(workspace.fileTags[favKey], tagDefsMap)
                      : undefined;
                  return (
                    <div
                      key={fav.id}
                      className={`exp-sidebar-item-wrap exp-fav-row${isDraggingThis ? ' is-dragging' : ''}${dragCls}`}
                      data-fav-drop-id={fav.id}
                      data-fav-real-folder={isRealFolderFav ? 'true' : undefined}
                    >
                      <button
                        type="button"
                        data-drop-sidebar-path={isRealFolderFav ? fav.path : undefined}
                        data-drop-label={isRealFolderFav ? fav.label : undefined}
                        className={`exp-sidebar-btn${isActive ? ' is-active' : ''}${isSidebarDropTarget ? ' is-drop-target' : ''}`}
                        title={fav.path}
                        onClick={() => {
                          const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
                          if (now < suppressFavClickUntilRef.current) return;
                          if (fav.isFile) {
                            if (tauriEnv) {
                              void fsOpenItem(fav.path).catch((err) =>
                                showToast(formatIpcError(err)),
                              );
                            } else {
                              showToast(`Открытие файла: ${fav.label}`);
                            }
                          } else {
                            navigateActiveTo(fav.path);
                          }
                        }}
                        onPointerDown={(e) => handleFavPointerDown(fav.id, e)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          closeContextMenu();
                          closeAllAuxMenus();
                          setFavCtxMenu({ fav, anchorX: e.clientX, anchorY: e.clientY });
                        }}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            if (fav.isFile) {
                              const parent = extractParentPathLocal(fav.path);
                              if (parent) {
                                handleNewTabAction(activePaneId, parent);
                              }
                            } else {
                              handleNewTabAction(activePaneId, fav.path);
                            }
                          }
                        }}
                      >
                        {renderFavoriteIcon(resolvedIcon, 'ic14', fav.color || favTagColor)}
                        {!workspace.sidebarCollapsed && (
                          <span className="exp-sidebar-label">{fav.label}</span>
                        )}
                      </button>
                      {!workspace.sidebarCollapsed && (
                        <button
                          type="button"
                          className="exp-fav-unpin"
                          title={`Удалить «${fav.label}» из избранного`}
                          aria-label={`Удалить ${fav.label} из избранного`}
                          onClick={(e) => {
                            e.stopPropagation();
                            updateWorkspace(
                              (prev) => ({
                                ...prev,
                                favorites: unpinFavorite(prev.favorites, fav.id),
                              }),
                              false,
                            );
                            commitSharedMutation({ op: 'unpinFavorite', favId: fav.id });
                          }}
                        >
                          <CloseWindowIcon className="ic12" />
                        </button>
                      )}
                    </div>
                  );
                })}
                {(fileDrag?.active || osDragActive) && (
                  <div
                    className={`exp-fav-drop-slot${
                      activeDropTargetKind === 'pin-favorites' &&
                      activeDropTarget?.favInsertPosition === 'end'
                        ? ' is-active'
                        : ''
                    }`}
                    data-fav-pin-zone="end"
                  >
                    <PlusIcon className="ic12" />
                    {!workspace.sidebarCollapsed && <span>В избранное</span>}
                  </div>
                )}
              </div>
            </div>

            {/* ДИСКИ */}
            <div className="exp-nav-section">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-label">Диски</div>
              )}
              <div className="exp-nav-list">
                {sidebarMeta.drives.map((drive) => {
                  const driveKey = normalizeLocationKey(drive.path);
                  const isActive = activePathKey === driveKey;
                  const isDriveDropTarget =
                    activeDropTargetKind === 'sidebar' &&
                    Boolean(activeDropTargetPath) &&
                    normalizeLocationKey(activeDropTargetPath) === driveKey;
                  const { ratio, usedBytes, levelClass } = driveUsageStats(drive);
                  const removable = Boolean(drive.isRemovable);
                  return (
                    <div key={drive.path} className="exp-drive-row">
                      <button
                        type="button"
                        data-drop-sidebar-path={drive.path}
                        data-drop-label={`${drive.letter} ${drive.label}`}
                        className={`exp-drive-btn${isActive ? ' is-active' : ''}${removable && !workspace.sidebarCollapsed ? ' has-eject' : ''}${isDriveDropTarget ? ' is-drop-target' : ''}`}
                        title={`${drive.letter} ${drive.label} — свободно ${formatGigabytes(drive.freeBytes)} из ${formatGigabytes(drive.totalBytes)}`}
                        onClick={() => navigateActiveTo(drive.path)}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            handleNewTabAction(activePaneId, drive.path);
                          }
                        }}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          closeContextMenu();
                          closeAllAuxMenus();
                          setDriveCtxMenu({ drive, anchorX: e.clientX, anchorY: e.clientY });
                        }}
                      >
                        {workspace.sidebarCollapsed ? (
                          <DriveIcon className="ic16" />
                        ) : (
                          <>
                            <div className="exp-drive-top">
                              <span className="exp-drive-name">
                                {drive.letter} {drive.label}
                              </span>
                              <span className="exp-drive-cap">
                                {formatDriveCapCompact(usedBytes, drive.totalBytes)}
                              </span>
                            </div>
                            <div className="exp-drive-bar" aria-hidden="true">
                              <div
                                className={`exp-drive-fill${levelClass ? ` ${levelClass}` : ''}`}
                                style={{ transform: `scaleX(${ratio.toFixed(4)})` }}
                              />
                            </div>
                          </>
                        )}
                      </button>

                      {removable && !workspace.sidebarCollapsed && (
                        <button
                          type="button"
                          className="exp-drive-eject-btn"
                          title={`Безопасное извлечение ${drive.letter}`}
                          aria-label={`Безопасное извлечение диска ${drive.letter}`}
                          disabled={ejectingDrive === drive.path}
                          onClick={(e) => void handleEjectDrive(drive, e)}
                        >
                          <EjectGlyph />
                        </button>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>

            {/* ТЕГИ */}
            <div className="exp-nav-section" data-sidebar-tags="true">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-head">
                  <span className="exp-nav-group-label">Теги</span>
                  <button
                    type="button"
                    data-tag-add-trigger="true"
                    className="exp-mini-icon-btn"
                    title="Создать новый тег"
                    aria-label="Создать новый тег"
                    onClick={(e) => {
                      const rect = e.currentTarget.getBoundingClientRect();
                      handleOpenTagEditor({
                        mode: 'create',
                        anchorX: Math.round(rect.left),
                        anchorY: Math.round(rect.bottom + 6),
                      });
                    }}
                  >
                    <PlusIcon className="ic12" />
                  </button>
                </div>
              )}
              <div className="exp-nav-list">
                {workspace.tagDefs.map((tag) => {
                  const tagUri = makeTagLocation(tag.id);
                  const isActive = activePathKey === tagUri;
                  const count = tagCountsMap[tag.id] ?? 0;
                  return (
                    <button
                      key={tag.id}
                      type="button"
                      className={`exp-sidebar-btn exp-tag-nav-btn${isActive ? ' is-active' : ''}`}
                      title={count > 0 ? `${tag.label} (${count})` : tag.label}
                      onClick={() => navigateActiveTo(tagUri)}
                      onMouseDown={(e) => {
                        if (e.button === 1) e.preventDefault();
                      }}
                      onAuxClick={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                          handleNewTabAction(activePaneId, tagUri);
                        }
                      }}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        closeContextMenu();
                        closeAllAuxMenus();
                        setTagCtxMenu({ tag, anchorX: e.clientX, anchorY: e.clientY });
                      }}
                    >
                      <span
                        className="exp-sidebar-tag-dot"
                        style={{ backgroundColor: tag.color }}
                        aria-hidden="true"
                      />
                      {!workspace.sidebarCollapsed && (
                        <>
                          <span className="exp-sidebar-label">{tag.label}</span>
                          {count > 0 && (
                            <span className="exp-sidebar-tag-count exp-mono">{count}</span>
                          )}
                        </>
                      )}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* СИСТЕМА (Корзина & Сеть) */}
            <div className="exp-sidebar-bottom">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-label">Система</div>
              )}
              <div className="exp-nav-list">
                <button
                  type="button"
                  data-drop-trash="true"
                  className={`exp-sidebar-btn${activePathKey === VIRTUAL_TRASH_URI ? ' is-active' : ''}${activeDropTargetKind === 'trash' ? ' is-drop-target' : ''}`}
                  title="Корзина"
                  onClick={() => navigateActiveTo(VIRTUAL_TRASH_URI)}
                  onMouseDown={(e) => {
                    if (e.button === 1) e.preventDefault();
                  }}
                  onAuxClick={(e) => {
                    if (e.button === 1) {
                      e.preventDefault();
                      handleNewTabAction(activePaneId, VIRTUAL_TRASH_URI);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    closeContextMenu();
                    closeAllAuxMenus();
                    setSystemCtxMenu({ kind: 'trash', anchorX: e.clientX, anchorY: e.clientY });
                  }}
                >
                  <TrashIcon className="ic14" />
                  {!workspace.sidebarCollapsed && (
                    <span className="exp-sidebar-label">Корзина</span>
                  )}
                </button>
                <button
                  type="button"
                  className={`exp-sidebar-btn${activePathKey === VIRTUAL_NETWORK_URI ? ' is-active' : ''}`}
                  title="Сеть"
                  onClick={() => navigateActiveTo(VIRTUAL_NETWORK_URI)}
                  onMouseDown={(e) => {
                    if (e.button === 1) e.preventDefault();
                  }}
                  onAuxClick={(e) => {
                    if (e.button === 1) {
                      e.preventDefault();
                      handleNewTabAction(activePaneId, VIRTUAL_NETWORK_URI);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    closeContextMenu();
                    closeAllAuxMenus();
                    setSystemCtxMenu({ kind: 'network', anchorX: e.clientX, anchorY: e.clientY });
                  }}
                >
                  <GlobeSvg className="ic14" />
                  {!workspace.sidebarCollapsed && (
                    <span className="exp-sidebar-label">Сеть</span>
                  )}
                </button>
              </div>
            </div>
          </div>
        </aside>

        {/* ======================== MAIN WORKSPACE COLUMN ======================== */}
        <div className="exp-main-col">
          {/* Top 40px Slim Tab Strip + Integrated Drag & Window Controls */}
          <div
            className="exp-tab-strip"
            onMouseDown={handleDragWindowMouseDown}
            onDoubleClick={handleChromeDoubleClick}
          >
            <button
              type="button"
              className="exp-icon-btn exp-sidebar-toggle-btn"
              title={workspace.sidebarCollapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'}
              aria-label={workspace.sidebarCollapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'}
              aria-expanded={!workspace.sidebarCollapsed}
              onClick={() =>
                updateWorkspace((prev) => ({
                  ...prev,
                  sidebarCollapsed: !prev.sidebarCollapsed,
                }))
              }
            >
              <SidebarToggleGlyph />
            </button>
            {!workspace.dualPane ? (
              <div className="exp-tab-bar-group">
                <div
                  ref={topTabListRef}
                  className={`exp-tab-list${topTabOverflow.isCompact ? ' is-compact' : ''}${topTabOverflow.fadeLeft ? ' has-fade-left' : ''}${topTabOverflow.fadeRight ? ' has-fade-right' : ''}`}
                  role="tablist"
                  data-no-drag="true"
                  aria-label="Вкладки проводника"
                  onWheel={(e) => {
                    if (
                      Math.abs(e.deltaY) > Math.abs(e.deltaX) &&
                      e.currentTarget.scrollWidth > e.currentTarget.clientWidth
                    ) {
                      e.currentTarget.scrollLeft += e.deltaY;
                    }
                  }}
                >
                  {interleaveTabGhosts(
                    workspace.left.tabs,
                    closingTabGhosts.filter((g) => g.pane === 'left'),
                  ).map((slot) => {
                    if (slot.kind === 'ghost') {
                      const { ghost } = slot;
                      return (
                        <div
                          key={ghost.id}
                          className="exp-tab-wrap is-closing"
                          aria-hidden="true"
                        >
                          <div
                            className={`exp-tab${ghost.display.tagColor ? ' has-tag-color' : ''}`}
                            style={
                              ghost.display.tagColor
                                ? ({ '--exp-tab-tag': ghost.display.tagColor } as React.CSSProperties)
                                : undefined
                            }
                          >
                            <span className="exp-tab-icon" aria-hidden="true">
                              {renderExplorerTabIcon(
                                ghost.display.iconKind,
                                'ic13',
                                ghost.display.tagColor,
                                ghost.display.customIconId,
                              )}
                            </span>
                            <span className="exp-tab-title">{ghost.display.label}</span>
                          </div>
                        </div>
                      );
                    }
                    const tab = slot.tab;
                    const isTabActive = tab.id === leftActiveTab.id;
                    const display = resolveExplorerTabDisplay({
                      path: tab.path,
                      quickRoots: sidebarMeta.quickRoots,
                      drives: sidebarMeta.drives,
                      favorites: workspace.favorites,
                      tagDefs: workspace.tagDefs,
                      tagDefsMap,
                      fileTags: workspace.fileTags,
                    });
                    const isDraggingThis =
                      tabDrag?.active && tabDrag.pane === 'left' && tabDrag.fromId === tab.id;
                    const isTabDropTarget =
                      activeDropTargetKind === 'tab' &&
                      Boolean(activeDropTargetPath) &&
                      normalizeLocationKey(activeDropTargetPath) === normalizeLocationKey(tab.path);
                    const dragCls =
                      tabDrag?.active &&
                      tabDrag.pane === 'left' &&
                      tabDrag.overId === tab.id &&
                      tabDrag.fromId !== tab.id
                        ? tabDrag.position === 'after'
                          ? ' is-drag-after'
                          : ' is-drag-before'
                        : '';
                    return (
                      <div
                        key={tab.id}
                        className={`exp-tab-wrap${isDraggingThis ? ' is-dragging' : ''}${dragCls}${isTabDropTarget ? ' is-drop-target' : ''}`}
                        data-tab-drop-pane="left"
                        data-tab-drop-id={tab.id}
                        data-tab-drop-path={tab.path}
                      >
                        <button
                          type="button"
                          role="tab"
                          aria-selected={isTabActive}
                          data-tab-id={tab.id}
                          data-tab-icon={display.iconKind}
                          className={`exp-tab${isTabActive ? ' is-active' : ''}${display.tagColor ? ' has-tag-color' : ''}`}
                          style={
                            display.tagColor
                              ? ({ '--exp-tab-tag': display.tagColor } as React.CSSProperties)
                              : undefined
                          }
                          title={display.tooltip}
                          onClick={() => {
                            if (!isTabActive) {
                              handleActivateTabAction('left', tab.id);
                            }
                          }}
                          onMouseDown={(e) => {
                            if (e.button === 1) {
                              e.preventDefault();
                            } else if (
                              e.button === 0 &&
                              !(e.target as HTMLElement | null)?.closest('.exp-tab-close')
                            ) {
                              // Keep keyboard focus out of the tab button on mouse click so Arrow/Space/Enter work immediately
                              e.preventDefault();
                            }
                          }}
                          onAuxClick={(e) => {
                            if (e.button === 1) {
                              e.preventDefault();
                              handleCloseTabAction('left', tab.id);
                            }
                          }}
                          onPointerDown={(e) => handleTabPointerDown('left', tab.id, e)}
                          onContextMenu={(e) => handleOpenTabContextMenu('left', tab, e)}
                        >
                          <span className="exp-tab-icon" aria-hidden="true">
                            {renderExplorerTabIcon(
                              display.iconKind,
                              'ic13',
                              display.tagColor,
                              display.customIconId,
                            )}
                          </span>
                          <span className="exp-tab-title">{display.label}</span>
                          <span
                            role="button"
                            tabIndex={-1}
                            className="exp-tab-close"
                            aria-label={`Закрыть вкладку ${display.label}`}
                            title="Закрыть вкладку (Ctrl+W)"
                            onMouseDown={(e) => {
                              e.stopPropagation();
                              e.preventDefault();
                            }}
                            onPointerDown={(e) => {
                              e.stopPropagation();
                            }}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleCloseTabAction('left', tab.id);
                            }}
                          >
                            <CloseWindowIcon className="ic12" />
                          </span>
                        </button>
                      </div>
                    );
                  })}
                </div>
                <button
                  type="button"
                  className="exp-icon-btn exp-tab-add-btn"
                  title="Новая вкладка (Ctrl+T)"
                  aria-label="Новая вкладка"
                  onClick={() => handleNewTabAction('left')}
                >
                  <PlusIcon className="ic14" />
                </button>
              </div>
            ) : (
              <div className="exp-dual-banner">
                <span className="exp-dual-pill">
                  <span className="exp-dual-dot" aria-hidden="true" />
                  <span>{activePaneId === 'left' ? 'Левая панель' : 'Правая панель'}</span>
                </span>
              </div>
            )}

            <div className="exp-drag-spacer" aria-hidden="true" />

            <div className="exp-strip-right">
              <button
                ref={moreBtnRef}
                type="button"
                data-more-trigger="true"
                className={`exp-icon-btn${moreMenuPos ? ' is-active' : ''}`}
                title="Дополнительные действия"
                aria-label="Дополнительные действия"
                aria-expanded={Boolean(moreMenuPos)}
                onClick={() => {
                  setCrumbDropdown(null);
                  setFilterPopoverPos(null);
                  setCreateMenuPos(null);
                  setFavPlusMenuPos(null);
                  setFavCtxMenu(null);
                  setFavStylePopover(null);
                  setContextMenu(null);
                  if (moreMenuPos) {
                    setMoreMenuPos(null);
                    return;
                  }
                  const rect = moreBtnRef.current?.getBoundingClientRect();
                  setMoreMenuPos({
                    left: rect?.right ?? window.innerWidth - 16,
                    top: (rect?.bottom ?? 40) + 6,
                  });
                }}
              >
                <MoreDotsGlyph />
              </button>

              <span className="exp-win-sep" aria-hidden="true" />

              <button
                type="button"
                className="exp-icon-btn"
                title="Свернуть"
                aria-label="Свернуть окно"
                onClick={handleMinimize}
              >
                <MinimizeGlyph />
              </button>
              <button
                type="button"
                className="exp-icon-btn"
                title={winState.maximized ? 'Восстановить размер' : 'Развернуть'}
                aria-label={winState.maximized ? 'Восстановить размер' : 'Развернуть окно'}
                onClick={() => void handleToggleMaximize()}
              >
                <MaximizeGlyph maximized={winState.maximized} />
              </button>
              <button
                type="button"
                className="exp-icon-btn is-close"
                title="Скрыть окно"
                aria-label="Скрыть окно"
                onClick={handleHideWindow}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>
          </div>

          {/* ONE Unified 46px Header Bar (Zero Stacked Toolbars, Zero Placeholders) */}
          <header className="exp-topbar">
            <div className="exp-nav-crumb-group">
              <button
                type="button"
                className="exp-icon-btn"
                title="Назад (Alt+←)"
                aria-label="Назад"
                disabled={!canNavigateBack}
                onClick={handleGoBack}
              >
                <ChevronLeftIcon className="ic14" />
              </button>
              <button
                type="button"
                className="exp-icon-btn"
                title="Вперёд (Alt+→)"
                aria-label="Вперёд"
                disabled={!canNavigateForward}
                onClick={handleGoForward}
              >
                <ChevronRightIcon className="ic14" />
              </button>
              <button
                type="button"
                className="exp-icon-btn"
                title="На уровень вверх (Alt+↑)"
                aria-label="На уровень вверх"
                disabled={!canNavigateUp}
                onClick={handleGoUp}
              >
                <ArrowUpIcon className="ic14" />
              </button>
              <button
                type="button"
                className="exp-icon-btn"
                title="Обновить (F5)"
                aria-label="Обновить"
                onClick={handleRefreshActive}
              >
                <RefreshIcon className="ic14" />
              </button>

              <div
                className={`exp-crumbs-wrap${pathEditing ? ' is-editing' : ''}`}
                onClick={(e) => {
                  if (!pathEditing && e.target === e.currentTarget) {
                    startPathEdit();
                  }
                }}
              >
                {pathEditing ? (
                  <input
                    ref={pathInputRef}
                    type="text"
                    className="exp-path-edit"
                    aria-label="Путь к папке"
                    placeholder="Введите или вставьте путь…"
                    value={pathDraft}
                    onChange={(e) => setPathDraft(e.target.value)}
                    onBlur={() => setPathEditing(false)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        void commitPathEdit();
                      } else if (e.key === 'Escape') {
                        e.preventDefault();
                        setPathEditing(false);
                      }
                    }}
                  />
                ) : (
                  <>
                    <div
                      ref={crumbsMeasureRef}
                      className="exp-crumbs-measure"
                      aria-hidden="true"
                    >
                      <span
                        className="exp-crumb-overflow-unit"
                        data-crumb-measure-overflow="true"
                      >
                        <span className="exp-crumb-btn exp-crumb-overflow-btn">
                          <svg className="ic14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                            <circle cx="5.5" cy="12" r="1.65" />
                            <circle cx="12" cy="12" r="1.65" />
                            <circle cx="18.5" cy="12" r="1.65" />
                          </svg>
                        </span>
                        <span className="exp-crumb-chevron">
                          <ChevronRightIcon className="ic12" />
                        </span>
                      </span>
                      {activeBreadcrumbs.map((seg, idx) => {
                        const isLast = idx === activeBreadcrumbs.length - 1;
                        const isVirtual = isVirtualLocation(seg.path);
                        return (
                          <span
                            key={`measure:${seg.path}`}
                            data-crumb-measure-idx={idx}
                            className={`exp-crumb-unit${isLast ? ' is-current' : ''}`}
                          >
                            <span className={`exp-crumb-btn${isLast ? ' is-current' : ''}`}>
                              {seg.name}
                            </span>
                            {!isVirtual && !isLast && (
                              <span className="exp-crumb-chevron">
                                <ChevronRightIcon className="ic12" />
                              </span>
                            )}
                          </span>
                        );
                      })}
                    </div>
                    <div
                      ref={crumbsRef}
                      className="exp-crumbs"
                      role="navigation"
                      aria-label="Текущий путь"
                      title="Нажмите по адресной строке, чтобы скопировать или вставить путь (Ctrl+L)"
                      onClick={(e) => {
                        if (e.target === e.currentTarget) {
                          startPathEdit();
                        }
                      }}
                    >
                      {hiddenAncestorBreadcrumbs.length > 0 && (() => {
                        const lastHiddenParent =
                          hiddenAncestorBreadcrumbs[hiddenAncestorBreadcrumbs.length - 1];
                        const firstVisibleSeg = visibleBreadcrumbs[0];
                        const isAncestorsOpen = crumbDropdown?.kind === 'ancestors';
                        const isHiddenSiblingsOpen =
                          crumbDropdown?.kind === 'subfolders' &&
                          crumbDropdown.segmentPath === lastHiddenParent.path;
                        return (
                          <span className="exp-crumb-overflow-unit">
                            <button
                              type="button"
                              className={`exp-crumb-btn exp-crumb-overflow-btn${isAncestorsOpen ? ' is-open' : ''}`}
                              title="Папки выше"
                              aria-label="Показать папки выше"
                              aria-expanded={isAncestorsOpen}
                              onClick={(e) =>
                                handleToggleAncestorsDropdown(
                                  hiddenAncestorBreadcrumbs,
                                  e.currentTarget,
                                )
                              }
                            >
                              <svg className="ic14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                                <circle cx="5.5" cy="12" r="1.65" />
                                <circle cx="12" cy="12" r="1.65" />
                                <circle cx="18.5" cy="12" r="1.65" />
                              </svg>
                            </button>
                            {!isVirtualLocation(lastHiddenParent.path) && (
                              <button
                                type="button"
                                className={`exp-crumb-chevron${isHiddenSiblingsOpen ? ' is-open' : ''}`}
                                title={`Подпапки «${lastHiddenParent.name}»`}
                                aria-label={`Показать подпапки ${lastHiddenParent.name}`}
                                aria-expanded={isHiddenSiblingsOpen}
                                onClick={(e) =>
                                  void handleToggleCrumbDropdown(
                                    lastHiddenParent.path,
                                    e.currentTarget,
                                    firstVisibleSeg?.path,
                                  )
                                }
                              >
                                <ChevronRightIcon className="ic12" />
                              </button>
                            )}
                          </span>
                        );
                      })()}
                      {visibleBreadcrumbs.map((seg, visIdx) => {
                        const realIdx = effectiveVisibleCrumbStart + visIdx;
                        const isLast = realIdx === activeBreadcrumbs.length - 1;
                        const nextSeg = !isLast ? activeBreadcrumbs[realIdx + 1] : undefined;
                        const isVirtual = isVirtualLocation(seg.path);
                        const isOpen =
                          crumbDropdown?.kind === 'subfolders' &&
                          crumbDropdown.segmentPath === seg.path;
                        return (
                          <span
                            key={seg.path}
                            className={`exp-crumb-unit${isLast ? ' is-current' : ''}`}
                          >
                            <button
                              type="button"
                              className={`exp-crumb-btn${isLast ? ' is-current' : ''}`}
                              title={
                                isLast
                                  ? `${seg.path} — нажмите, чтобы скопировать или вставить путь (Ctrl+L)`
                                  : seg.path
                              }
                              onClick={() => {
                                if (isLast) {
                                  startPathEdit();
                                } else {
                                  navigateActiveTo(seg.path);
                                }
                              }}
                            >
                              {seg.name}
                            </button>
                            {!isVirtual && !isLast && (
                              <button
                                type="button"
                                className={`exp-crumb-chevron${isOpen ? ' is-open' : ''}`}
                                title={`Подпапки «${seg.name}»`}
                                aria-label={`Показать подпапки ${seg.name}`}
                                aria-expanded={isOpen}
                                onClick={(e) =>
                                  void handleToggleCrumbDropdown(
                                    seg.path,
                                    e.currentTarget,
                                    nextSeg?.path,
                                  )
                                }
                              >
                                <ChevronRightIcon className="ic12" />
                              </button>
                            )}
                          </span>
                        );
                      })}
                    </div>
                    {!isVirtualLocation(millerDeepestPath) && millerDeepestPath && (
                      <div className="exp-path-actions">
                        <button
                          type="button"
                          className="exp-path-action-btn"
                          title="Скопировать путь папки (Ctrl+Shift+C)"
                          aria-label="Скопировать путь папки"
                          onClick={(e) => {
                            e.stopPropagation();
                            handleCopyText(getEffectiveCurrentPath(), 'путь папки');
                          }}
                        >
                          <CopyIcon className="ic12" />
                        </button>
                      </div>
                    )}
                  </>
                )}
              </div>
            </div>

            <div className="exp-topbar-right">
              <div className="exp-search-wrap">
                <div
                  className={`exp-search-box${searchOrFilterActive || filter.scope === 'subfolders' ? ' is-filtered' : ''}${isActiveNewTab ? ' is-disabled' : ''}`}
                >
                  <span className="exp-search-icon" aria-hidden="true">
                    <SearchIcon className="ic14" />
                  </span>
                  <input
                    ref={searchInputRef}
                    type="text"
                    className="exp-search-input"
                    aria-label="Поиск файлов (Ctrl+F)"
                    title="Поиск в текущей папке (Ctrl+F)"
                    placeholder={isActiveNewTab ? 'Поиск…' : 'Фильтр в папке…'}
                    disabled={isActiveNewTab}
                    value={filter.query}
                    onChange={(e) => {
                      const nextQuery = e.target.value;
                      clearTypeAhead();
                      setFilter((prev) => ({ ...prev, query: nextQuery }));
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Escape') {
                        e.preventDefault();
                        e.stopPropagation();
                        handleResetSearch();
                        searchInputRef.current?.blur();
                        return;
                      }
                      if (e.key === 'Enter' || e.key === 'ArrowDown') {
                        const first = activeDisplayEntriesRef.current[0];
                        if (first && !isMillerView) {
                          e.preventDefault();
                          e.stopPropagation();
                          const ws = workspaceRef.current;
                          const pane = ws.dualPane ? ws.activePane : 'left';
                          const tab = getActiveTab(ws, pane);
                          updateWorkspace(
                            (prev) =>
                              updateTabInPane(prev, pane, tab.id, (t) => ({
                                ...t,
                                selectedPaths: [first.path],
                                anchorPath: first.path,
                              })),
                            false,
                          );
                          scrollSeqRef.current += 1;
                          setPendingScroll({
                            tabId: tab.id,
                            path: first.path,
                            seq: scrollSeqRef.current,
                          });
                          searchInputRef.current?.blur();
                        }
                      }
                    }}
                  />
                  {filter.query.length > 0 && (
                    <button
                      type="button"
                      className="exp-search-clear-btn"
                      title="Очистить поиск (Esc)"
                      aria-label="Очистить поиск"
                      onClick={() => setFilter((prev) => ({ ...prev, query: '' }))}
                    >
                      <CloseWindowIcon className="ic10" />
                    </button>
                  )}
                  <button
                    ref={filterBtnRef}
                    type="button"
                    data-filter-trigger="true"
                    className={`exp-filter-trigger${filterPopoverPos || hasActiveFilters(filter) || filter.scope === 'subfolders' ? ' is-active' : ''}`}
                    title="Фильтры поиска (область, тип, размер, дата)"
                    aria-label="Фильтры поиска"
                    aria-expanded={Boolean(filterPopoverPos)}
                    disabled={isActiveNewTab}
                    onClick={() => {
                      closeAllAuxMenus();
                      setContextMenu(null);
                      if (filterPopoverPos) {
                        setFilterPopoverPos(null);
                        return;
                      }
                      const rect = filterBtnRef.current?.getBoundingClientRect();
                      setFilterPopoverPos({
                        left: Math.max(
                          8,
                          Math.min((rect?.right ?? window.innerWidth - 16) - 304, window.innerWidth - 312),
                        ),
                        top: Math.max(
                          8,
                          Math.min((rect?.bottom ?? 86) + 6, Math.max(8, window.innerHeight - 360)),
                        ),
                      });
                    }}
                  >
                    <FilterFunnelGlyph />
                    {(activeFilterCount > 0 || filter.scope === 'subfolders') && (
                      <span className="exp-filter-count">
                        {activeFilterCount > 0 ? activeFilterCount : '↓'}
                      </span>
                    )}
                  </button>
                </div>
              </div>

              <button
                ref={viewModeBtnRef}
                type="button"
                data-view-mode-trigger="true"
                className={`exp-btn-subtle exp-view-mode-btn${viewModeMenuPos ? ' is-active' : ''}`}
                title={VIEW_MODE_META[activeTab.viewMode].title}
                aria-label={VIEW_MODE_META[activeTab.viewMode].title}
                aria-haspopup="menu"
                aria-expanded={Boolean(viewModeMenuPos)}
                onClick={() => {
                  closeContextMenu();
                  if (viewModeMenuPos) {
                    setViewModeMenuPos(null);
                    return;
                  }
                  closeAllAuxMenus();
                  const rect = viewModeBtnRef.current?.getBoundingClientRect();
                  setViewModeMenuPos({
                    left: Math.round((rect?.right ?? window.innerWidth - 56) - 184),
                    top: Math.round((rect?.bottom ?? 86) + 6),
                  });
                }}
              >
                {renderViewModeGlyph(activeTab.viewMode)}
                <ChevronDownIcon className="ic12 exp-view-mode-caret" />
              </button>

              <button
                type="button"
                className={`exp-btn-subtle exp-insp-toggle-btn${workspace.inspectorOpen ? ' is-active' : ''}`}
                aria-label="Сведения о файле"
                aria-pressed={workspace.inspectorOpen}
                title="Сведения о файле"
                onClick={handleToggleInspector}
              >
                <InspectorPanelGlyph />
              </button>
            </div>
          </header>

          {/* Panes / Miller Columns Workspace + Collapsible 292px File Inspector */}
          <div className="exp-work-body">
            {isMillerView && !isSubfolderSearchMode ? (
              <div
                key={viewModeTransitionTick > 0 ? `miller-${viewModeTransitionTick}` : 'miller'}
                className={viewModeTransitionTick > 0 ? 'exp-view-transition-surface' : undefined}
                style={{ flex: 1, minWidth: 0, minHeight: 0, display: 'flex' }}
              >
              <MillerColumnsView
                trail={millerTrail}
                columnRecords={filteredMillerRecords}
                rowHeight={rowHeight}
                zoomPct={workspace.listZoomPct}
                onWheelZoom={handleWheelZoom}
                thumbMap={thumbMap}
                failedThumbKeys={failedThumbKeys}
                thumbsEnabled={tauriEnv}
                fileTags={workspace.fileTags}
                tagDefs={workspace.tagDefs}
                tagDefsMap={tagDefsMap}
                folderSizeMap={folderSizeMap}
                showFolderSizes={workspace.showFolderSizes}
                focusedEntry={millerFocusedEntry}
                inspectorDetails={inspectorDetails}
                inspectorLoading={inspectorLoading}
                inspectorError={inspectorError}
                inspectorThumbUri={inspectorThumbUri}
                sha256={sha256Result}
                sha256Computing={sha256Computing}
                sha256Error={sha256Error}
                folderSizeComputing={inspectorFolderSizeComputing}
                onSelectItem={handleMillerSelectItem}
                onClearSelection={handleMillerClearSelection}
                onToggleTag={handleToggleTagForPaths}
                onOpenEntry={handleOpenInspectedEntry}
                onOpenQuickLook={openQuickLookForEntry}
                onInspectLock={
                  detectPlatform() === 'macos' || isVirtualLocation(activeTab.path)
                    ? undefined
                    : handleInspectLock
                }
                onOpenExternalUrl={handleOpenExternalUrl}
                onFocusColumn={handleMillerFocusColumn}
                onRetryColumn={handleMillerRetryColumn}
                onComputeSha256={handleComputeSha256}
                onCancelSha256={cancelActiveSha256}
                onCopyText={handleCopyText}
                onComputeFolderSize={handleComputeInspectorFolderSize}
                onCancelFolderSize={cancelActiveInspectorFolderSize}
                onVisibleEntriesChange={handleMillerVisibleEntries}
                onItemHoverChange={handleEntryHoverChange}
                searchActive={searchOrFilterActive}
                filteredColIndex={millerFilterColIndex}
                onResetSearch={handleResetSearch}
                onSearchSubfolders={handleSearchSubfolders}
                cutPathSet={cutPathSet}
                renamingPath={renameState?.path ?? null}
                renameDraft={renameState?.draft ?? ''}
                renameError={renameState?.error ?? null}
                renameSelectFull={renameState?.selectFull ?? false}
                onRenameDraftChange={handleRenameDraftChange}
                onCommitRename={commitInlineRename}
                onCancelRename={cancelInlineRename}
                dropTargetPath={activeDropTargetPath}
                dropTargetKind={activeDropTargetKind}
                onItemPointerDown={handleMillerItemPointerDown}
                onItemContextMenu={handleMillerItemContextMenu}
                onColumnContextMenu={handleMillerColumnContextMenu}
              />
              </div>
            ) : (
              <>
                <div className={`exp-panes-wrap${workspace.dualPane ? ' is-dual' : ''}`}>
                  <ExplorerPaneSurface
                    paneId="left"
                    isDual={workspace.dualPane}
                    isActivePane={!workspace.dualPane || activePaneId === 'left'}
                    paneTabs={workspace.left.tabs}
                    activeTab={leftActiveTab}
                    tabRecord={
                      tabRecords[leftActiveTab.id] ?? {
                        listing: null,
                        loading: !isLeftNewTab,
                        error: null,
                      }
                    }
                    displayEntries={leftDisplayEntries}
                    relativeDirMap={
                      activePaneId === 'left' && isSubfolderSearchMode
                        ? subSearchRelativeDirMap
                        : null
                    }
                    searchActive={activePaneId === 'left' && searchOrFilterActive}
                    subSearchBanner={activePaneId === 'left' ? activeSubSearchBanner : null}
                    rowHeight={rowHeight}
                    gridTileSize={workspace.gridTileSize}
                    listZoomPct={workspace.listZoomPct}
                    thumbMap={thumbMap}
                    failedThumbKeys={failedThumbKeys}
                    thumbsEnabled={tauriEnv}
                    fileTags={workspace.fileTags}
                    tagDefsMap={tagDefsMap}
                    folderSizeMap={folderSizeMap}
                    showFolderSizes={workspace.showFolderSizes}
                    pendingScrollTarget={pendingScroll}
                    tabDrag={tabDrag}
                    closingTabGhosts={closingTabGhosts.filter((g) => g.pane === 'left')}
                    viewModeTransitionTick={viewModeTransitionTick}
                    onActivatePane={handleActivatePaneAction}
                    onActivateTab={handleActivateTabAction}
                    onCloseTab={handleCloseTabAction}
                    onNewTab={(p) => handleNewTabAction(p)}
                    onTabPointerDown={handleTabPointerDown}
                    onTabContextMenu={handleOpenTabContextMenu}
                    onSelectEntry={handleSelectEntry}
                    onClearSelection={handleClearSelection}
                    onOpenEntry={handleOpenEntry}
                    onMiddleOpenFolder={handleMiddleOpenFolder}
                    onSortColumn={handleSortColumn}
                    onScrollChange={handleScrollChange}
                    onWheelZoom={handleWheelZoom}
                    onRetryLoad={handleRetryLoad}
                    onGoUpOrHome={handleGoUpOrHome}
                    onResetSearch={handleResetSearch}
                    onSearchSubfolders={handleSearchSubfolders}
                    onCancelSubSearch={handleCancelSubSearch}
                    onVisibleEntriesChange={handleVisibleEntriesChange}
                    onEntryHoverChange={handleEntryHoverChange}
                    onConsumePendingScroll={handleConsumePendingScroll}
                    cutPathSet={cutPathSet}
                    renamingPath={renameState?.pane === 'left' ? renameState.path : null}
                    renameDraft={renameState?.draft ?? ''}
                    renameError={renameState?.error ?? null}
                    renameSelectFull={renameState?.selectFull ?? false}
                    onRenameDraftChange={handleRenameDraftChange}
                    onCommitRename={commitInlineRename}
                    onCancelRename={cancelInlineRename}
                    dropTargetPath={
                      activeDropPane === null || activeDropPane === 'left'
                        ? activeDropTargetPath
                        : null
                    }
                    dropTargetKind={
                      activeDropPane === null || activeDropPane === 'left'
                        ? activeDropTargetKind
                        : 'none'
                    }
                    onItemPointerDown={handlePaneItemPointerDown}
                    onCreateFolderInEmpty={(dir) => handleCreateItem('folder', dir)}
                    onItemContextMenu={handlePaneItemContextMenu}
                    onCanvasContextMenu={handlePaneCanvasContextMenu}
                    listColWidths={listColWidths}
                    onChangeListColWidths={handleChangeListColWidths}
                    onResetListColWidths={handleResetListColWidths}
                    drives={sidebarMeta.drives}
                    quickRoots={sidebarMeta.quickRoots}
                    favorites={workspace.favorites}
                    tagDefs={workspace.tagDefs}
                    tagCountsMap={tagCountsMap}
                    visitedFolders={visitedFolders}
                    hubRecentFiles={hubRecentFiles}
                    onHubNavigate={handleHubNavigate}
                    onHubOpenFile={handleHubOpenFile}
                    onHubRevealFileFolder={handleHubRevealFileFolder}
                    onDismissVisitedFolder={handleDismissVisitedFolder}
                  />

                  {workspace.dualPane && rightActiveTab && (
                    <ExplorerPaneSurface
                      paneId="right"
                      isDual={true}
                      isActivePane={activePaneId === 'right'}
                      paneTabs={workspace.right.tabs}
                      activeTab={rightActiveTab}
                      tabRecord={
                        tabRecords[rightActiveTab.id] ?? {
                          listing: null,
                          loading: !isNewTabLocation(rightActiveTab.path),
                          error: null,
                        }
                      }
                      displayEntries={rightDisplayEntries}
                      relativeDirMap={
                        activePaneId === 'right' && isSubfolderSearchMode
                          ? subSearchRelativeDirMap
                          : null
                      }
                      searchActive={activePaneId === 'right' && searchOrFilterActive}
                      subSearchBanner={activePaneId === 'right' ? activeSubSearchBanner : null}
                      rowHeight={rowHeight}
                      gridTileSize={workspace.gridTileSize}
                      listZoomPct={workspace.listZoomPct}
                      thumbMap={thumbMap}
                      failedThumbKeys={failedThumbKeys}
                      thumbsEnabled={tauriEnv}
                      fileTags={workspace.fileTags}
                      tagDefsMap={tagDefsMap}
                      folderSizeMap={folderSizeMap}
                      showFolderSizes={workspace.showFolderSizes}
                      pendingScrollTarget={pendingScroll}
                      tabDrag={tabDrag}
                      closingTabGhosts={closingTabGhosts.filter((g) => g.pane === 'right')}
                      viewModeTransitionTick={viewModeTransitionTick}
                      onActivatePane={handleActivatePaneAction}
                      onActivateTab={handleActivateTabAction}
                      onCloseTab={handleCloseTabAction}
                      onNewTab={(p) => handleNewTabAction(p)}
                      onTabPointerDown={handleTabPointerDown}
                      onTabContextMenu={handleOpenTabContextMenu}
                      onSelectEntry={handleSelectEntry}
                      onClearSelection={handleClearSelection}
                      onOpenEntry={handleOpenEntry}
                      onMiddleOpenFolder={handleMiddleOpenFolder}
                      onSortColumn={handleSortColumn}
                      onScrollChange={handleScrollChange}
                      onWheelZoom={handleWheelZoom}
                      onRetryLoad={handleRetryLoad}
                      onGoUpOrHome={handleGoUpOrHome}
                      onResetSearch={handleResetSearch}
                      onSearchSubfolders={handleSearchSubfolders}
                      onCancelSubSearch={handleCancelSubSearch}
                      onVisibleEntriesChange={handleVisibleEntriesChange}
                      onEntryHoverChange={handleEntryHoverChange}
                      onConsumePendingScroll={handleConsumePendingScroll}
                      cutPathSet={cutPathSet}
                      renamingPath={renameState?.pane === 'right' ? renameState.path : null}
                      renameDraft={renameState?.draft ?? ''}
                      renameError={renameState?.error ?? null}
                      renameSelectFull={renameState?.selectFull ?? false}
                      onRenameDraftChange={handleRenameDraftChange}
                      onCommitRename={commitInlineRename}
                      onCancelRename={cancelInlineRename}
                      dropTargetPath={
                        activeDropPane === null || activeDropPane === 'right'
                          ? activeDropTargetPath
                          : null
                      }
                      dropTargetKind={
                        activeDropPane === null || activeDropPane === 'right'
                          ? activeDropTargetKind
                          : 'none'
                      }
                      onItemPointerDown={handlePaneItemPointerDown}
                      onCreateFolderInEmpty={(dir) => handleCreateItem('folder', dir)}
                      onItemContextMenu={handlePaneItemContextMenu}
                      onCanvasContextMenu={handlePaneCanvasContextMenu}
                      listColWidths={listColWidths}
                      onChangeListColWidths={handleChangeListColWidths}
                      onResetListColWidths={handleResetListColWidths}
                      drives={sidebarMeta.drives}
                      quickRoots={sidebarMeta.quickRoots}
                      favorites={workspace.favorites}
                      tagDefs={workspace.tagDefs}
                      tagCountsMap={tagCountsMap}
                      visitedFolders={visitedFolders}
                      hubRecentFiles={hubRecentFiles}
                      onHubNavigate={handleHubNavigate}
                      onHubOpenFile={handleHubOpenFile}
                      onHubRevealFileFolder={handleHubRevealFileFolder}
                      onDismissVisitedFolder={handleDismissVisitedFolder}
                    />
                  )}
                </div>

                {inspectorPresence.mounted && (
                  <div className="exp-inspector-slot" data-phase={inspectorPresence.phase}>
                    <div className="exp-inspector-slot-inner">
                      <FileInspector
                        variant="sidebar"
                        phase={inspectorPresence.phase}
                        selectedEntries={inspectorSelectedEntries}
                        currentFolderPath={activeTab.path}
                        currentFolderEntries={activeDisplayEntries}
                        folderSizeMap={folderSizeMap}
                        selectedFolderSizesComputing={selectedFolderSizesComputing}
                        details={inspectorDetails}
                        detailsLoading={inspectorLoading}
                        detailsError={inspectorError}
                        previewThumbUri={inspectorThumbUri}
                        sha256={sha256Result}
                        sha256Computing={sha256Computing}
                        sha256Error={sha256Error}
                        folderSize={inspectorFolderSize}
                        folderSizeComputing={inspectorFolderSizeComputing}
                        folderTagColor={
                          inspectorSelectedEntries.length === 1 && inspectorSelectedEntries[0]?.isDir
                            ? resolveFolderTagColor(
                                workspace.fileTags[
                                  normalizeLocationKey(inspectorSelectedEntries[0].path)
                                ],
                                tagDefsMap,
                              )
                            : undefined
                        }
                        tagDefs={workspace.tagDefs}
                        fileTags={workspace.fileTags}
                        onToggleTag={handleToggleTagForPaths}
                        onComputeSha256={handleComputeSha256}
                        onCancelSha256={cancelActiveSha256}
                        onCopyText={handleCopyText}
                        onComputeFolderSize={handleComputeInspectorFolderSize}
                        onCancelFolderSize={cancelActiveInspectorFolderSize}
                        onOpenExternalUrl={handleOpenExternalUrl}
                        onClose={() =>
                          updateWorkspace((prev) => ({ ...prev, inspectorOpen: false }))
                        }
                      />
                    </div>
                  </div>
                )}
              </>
            )}

            {typeAheadQuery.length > 0 && (
              <div className="exp-typeahead-pill" role="status" aria-live="polite">
                <SearchIcon className="ic12" />
                <span className="exp-mono">{typeAheadQuery}</span>
              </div>
            )}
          </div>

          {/* Clean Status Footer (Zero Hidden/FolderSize/Free-Space Clutter) */}
          <footer className="exp-status-footer">
            <div className="exp-status-left">
              <span>{selectedSummary}</span>
            </div>
            <div className="exp-status-right exp-mono">
              {searchOrFilterActive && (
                <button
                  type="button"
                  className="exp-status-reset-btn"
                  onClick={handleResetSearch}
                >
                  Сбросить фильтр
                </button>
              )}
              {(() => {
                if (isNewTabLocation(activeTab.path)) return null;
                const isGrid = activeTab.viewMode === 'grid';
                const pct = isGrid
                  ? Math.round((workspace.gridTileSize / GRID_TILE_DEFAULT_PX) * 100)
                  : workspace.listZoomPct;
                if (pct === 100) return null;
                return (
                  <button
                    type="button"
                    className="exp-status-reset-btn"
                    title="Сбросить масштаб (Ctrl+0)"
                    aria-label={`Масштаб ${pct}%, сбросить`}
                    data-zoom-readout="true"
                    onClick={handleResetZoom}
                  >
                    {pct}%
                  </button>
                );
              })()}
            </div>
          </footer>
        </div>
      </div>

      {/* + Создать Popover Menu (UnifiedContextMenu) */}
      {createMenuPresence.mounted && retainedCreateMenu && (
        <UnifiedContextMenu
          mode="floating"
          phase={createMenuPresence.phase}
          keyboardEnabled={Boolean(createMenuPos)}
          slidingTrack
          anchorX={retainedCreateMenu.left}
          anchorY={retainedCreateMenu.top}
          viewportBottomInset={36}
          menuWidth={244}
          className="exp-ucm-popover"
          ariaLabel="Создать объект"
          rootDataAttrs={{ 'data-create-menu': 'true' }}
          resetKey={`create:${retainedCreateMenu.left}:${retainedCreateMenu.top}`}
          onClose={() => setCreateMenuPos(null)}
          entries={[
            {
              kind: 'item',
              id: 'create-folder',
              label: 'Новая папка',
              icon: <FolderPlusIcon className="ic14" />,
              hint: 'Ctrl+Shift+N',
              onSelect: () => handleCreateItem('folder'),
            },
            {
              kind: 'item',
              id: 'create-txt',
              label: 'Текстовый файл (.txt)',
              icon: <FileDocIcon className="ic14" />,
              onSelect: () => handleCreateItem('txt'),
            },
            {
              kind: 'item',
              id: 'create-md',
              label: 'Markdown-документ (.md)',
              icon: <FileCodeIcon className="ic14" />,
              onSelect: () => handleCreateItem('md'),
            },
            {
              kind: 'item',
              id: 'create-custom',
              label: 'Новый файл…',
              icon: <FileSvg className="ic14" />,
              onSelect: () => handleCreateItem('custom'),
            },
          ]}
        />
      )}

      {/* Search Filter Funnel Popover */}
      {filterPopoverPresence.mounted && retainedFilterPopover && (
        <SearchFilterPopover
          anchorLeft={retainedFilterPopover.left}
          anchorTop={retainedFilterPopover.top}
          filter={filter}
          isVirtualRoot={isVirtualLocation(activeSubSearchRootPath)}
          phase={filterPopoverPresence.phase}
          onChange={setFilter}
          onReset={handleResetSearch}
        />
      )}

      {/* Breadcrumb Per-Segment Subfolder / Collapsed Ancestors Dropdown Popover (UnifiedContextMenu) */}
      {crumbPresence.mounted && retainedCrumb && (
        <UnifiedContextMenu
          mode="floating"
          phase={crumbPresence.phase}
          keyboardEnabled={Boolean(crumbDropdown)}
          slidingTrack
          anchorX={retainedCrumb.anchorLeft}
          anchorY={retainedCrumb.anchorTop}
          viewportBottomInset={36}
          menuWidth={256}
          className="exp-ucm-popover"
          header={retainedCrumb.kind === 'ancestors' ? 'Папки выше' : undefined}
          ariaLabel={
            retainedCrumb.kind === 'ancestors' ? 'Родительские папки' : 'Подпапки сегмента пути'
          }
          resetKey={`crumb:${retainedCrumb.kind}:${retainedCrumb.segmentPath}`}
          onClose={() => setCrumbDropdown(null)}
          entries={
            retainedCrumb.loading
              ? [
                  {
                    kind: 'custom',
                    id: 'crumb-loading',
                    render: () => <div className="exp-popover-empty">Загрузка папок…</div>,
                  },
                ]
              : retainedCrumb.items.length === 0
                ? [
                    {
                      kind: 'custom',
                      id: 'crumb-empty',
                      render: () => <div className="exp-popover-empty">Вложенных папок нет</div>,
                    },
                  ]
                : retainedCrumb.items.map<UnifiedContextEntry>((sub) => {
                    const isDriveRoot = /^[a-zA-Z]:\\?$/.test(sub.path.trim());
                    const isActiveBranch =
                      retainedCrumb.kind === 'subfolders' &&
                      Boolean(retainedCrumb.activeChildPath) &&
                      normalizeLocationKey(sub.path) ===
                        normalizeLocationKey(retainedCrumb.activeChildPath!);
                    return {
                      kind: 'item',
                      id: sub.path,
                      label: sub.name,
                      title: sub.path,
                      active: isActiveBranch,
                      icon: isDriveRoot ? (
                        <DriveIcon className="ic14" />
                      ) : (
                        <FolderSvg className="ic14" />
                      ),
                      onSelect: () => {
                        setCrumbDropdown(null);
                        navigateActiveTo(sub.path);
                      },
                    };
                  })
          }
        />
      )}

      {/* ⋯ Overflow Popover Menu (UnifiedContextMenu) */}
      {morePresence.mounted && retainedMore && (
        <UnifiedContextMenu
          mode="floating"
          phase={morePresence.phase}
          keyboardEnabled={Boolean(moreMenuPos)}
          slidingTrack
          anchorX={retainedMore.left}
          anchorY={retainedMore.top}
          viewportBottomInset={36}
          menuWidth={268}
          className="exp-ucm-popover"
          ariaLabel="Дополнительные параметры Проводника"
          resetKey={`more:${retainedMore.left}:${retainedMore.top}`}
          onClose={() => setMoreMenuPos(null)}
          entries={[
            {
              kind: 'item',
              id: 'more-new-window',
              label: 'Новое окно',
              icon: <ExternalWindowIcon className="ic14" />,
              hint: 'Ctrl+N',
              onSelect: () => {
                setMoreMenuPos(null);
                handleOpenInNewExplorerWindow(getEffectiveCurrentPath());
              },
            },
            {
              kind: 'item',
              id: 'more-dual-pane',
              label: 'Двухпанельный режим',
              icon: workspace.dualPane ? <CheckIcon className="ic14" /> : <DualPaneGlyph />,
              hint: 'F3',
              checked: workspace.dualPane,
              onSelect: handleToggleDualPane,
            },
            { kind: 'separator', id: 'more-sep-0' },
            {
              kind: 'item',
              id: 'more-undo',
              label: undoStatus.label ? `Отменить: ${undoStatus.label}` : 'Отменить действие',
              icon: <RestoreWindowsIcon className="ic14" />,
              hint: 'Ctrl+Z',
              disabled: !undoStatus.canUndo,
              onSelect: handleUndoLast,
            },
            {
              kind: 'item',
              id: 'more-properties',
              label: 'Свойства',
              icon: <PropertiesInfoGlyph />,
              hint: 'Alt+Enter',
              onSelect: openPropertiesForCurrent,
            },
            ...(inspectorSelectedEntries.length >= 2
              ? [
                  {
                    kind: 'item' as const,
                    id: 'more-batch-rename',
                    label: 'Пакетное переименование',
                    icon: <RenameIcon className="ic14" />,
                    hint: 'F2',
                    onSelect: handleTriggerRename,
                  },
                ]
              : []),
            { kind: 'separator', id: 'more-sep-1' },
            {
              kind: 'item',
              id: 'more-hidden',
              label: 'Показывать скрытые файлы',
              icon: workspace.showHidden ? <CheckIcon className="ic14" /> : <EyeIcon className="ic14" />,
              hint: 'Ctrl+H',
              checked: workspace.showHidden,
              onSelect: handleToggleHidden,
            },
            {
              kind: 'item',
              id: 'more-folder-sizes',
              label: 'Показывать размер папок',
              icon: workspace.showFolderSizes ? (
                <CheckIcon className="ic14" />
              ) : (
                <FolderSizeGlyph />
              ),
              checked: workspace.showFolderSizes,
              onSelect: handleToggleFolderSizes,
            },
            {
              kind: 'item',
              id: 'more-style-studio',
              label: 'Студия стиля',
              icon: <PaletteIcon className="ic14" />,
              onSelect: handleOpenStyleStudio,
            },
            { kind: 'separator', id: 'more-sep-2' },
            {
              kind: 'item',
              id: 'more-native-explorer',
              label: 'Открыть в штатном Проводнике Windows',
              icon: <ExternalWindowIcon className="ic14" />,
              onSelect: handleOpenInNativeExplorer,
            },
          ]}
        />
      )}

      {/* 1-Level Sliding-Track Context Menu (Story 2.4 -> UnifiedContextMenu) */}
      {contextMenuPresence.mounted && retainedContextMenu && (
        <ExplorerContextMenu
          anchorX={retainedContextMenu.anchorX}
          anchorY={retainedContextMenu.anchorY}
          targetKind={retainedContextMenu.targetKind}
          dirPath={retainedContextMenu.dirPath}
          entries={retainedContextMenu.entries}
          hasClipboardFiles={retainedContextMenu.hasClipboardFiles}
          dualPane={workspace.dualPane}
          isPinnedFolder={workspace.favorites.some(
            (f) =>
              normalizeLocationKey(f.path) ===
              normalizeLocationKey(
                retainedContextMenu.targetKind === 'item' && retainedContextMenu.entries.length === 1
                  ? retainedContextMenu.entries[0].path
                  : retainedContextMenu.dirPath,
              ),
          )}
          showHidden={workspace.showHidden}
          sortBy={
            (getPaneState(workspace, retainedContextMenu.pane).tabs.find((t) => t.id === retainedContextMenu.tabId) ??
              activeTab).sortBy
          }
          sortDir={
            (getPaneState(workspace, retainedContextMenu.pane).tabs.find((t) => t.id === retainedContextMenu.tabId) ??
              activeTab).sortDir
          }
          viewMode={
            (getPaneState(workspace, retainedContextMenu.pane).tabs.find((t) => t.id === retainedContextMenu.tabId) ??
              activeTab).viewMode
          }
          extras={retainedContextMenu.extras}
          extrasLoading={retainedContextMenu.extrasLoading}
          phase={contextMenuPresence.phase}
          keyboardEnabled={Boolean(contextMenu)}
          onAction={handleContextMenuAction}
          onQuickLook={openQuickLookForEntry}
          onInspectLock={
            detectPlatform() === 'macos' || isVirtualLocation(retainedContextMenu.dirPath)
              ? undefined
              : handleInspectLock
          }
          tagDefs={contextMenuTagState.supportsTags ? workspace.tagDefs : undefined}
          selectedTagIds={contextMenuTagState.selectedTagIds}
          mixedTagIds={contextMenuTagState.mixedTagIds}
          onToggleTag={contextMenuTagState.supportsTags ? handleToggleContextMenuTag : undefined}
          onClose={closeContextMenu}
        />
      )}

      {/* Favorites Header + Actions Popover (UnifiedContextMenu) */}
      {favPlusPresence.mounted && retainedFavPlus && (
        <UnifiedContextMenu
          mode="floating"
          phase={favPlusPresence.phase}
          keyboardEnabled={Boolean(favPlusMenuPos)}
          slidingTrack
          anchorX={retainedFavPlus.left}
          anchorY={retainedFavPlus.top}
          viewportBottomInset={36}
          menuWidth={256}
          className="exp-ucm-popover"
          ariaLabel="Управление избранным"
          resetKey={`favplus:${retainedFavPlus.left}:${retainedFavPlus.top}`}
          onClose={() => setFavPlusMenuPos(null)}
          entries={[
            {
              kind: 'item',
              id: 'fav-pin-current',
              label: 'Закрепить текущую папку',
              icon: <PlusIcon className="ic14" />,
              disabled: isVirtualLocation(getEffectiveCurrentPath()),
              onSelect: () => {
                setFavPlusMenuPos(null);
                handlePinCurrentFolder();
              },
            },
            {
              kind: 'item',
              id: 'fav-restore-defaults',
              label: 'Восстановить стандартные разделы',
              icon: <RefreshIcon className="ic14" />,
              onSelect: handleRestoreDefaultFavorites,
            },
          ]}
        />
      )}

      {/* Favorites Sidebar Item Right-Click Menu (UnifiedContextMenu) */}
      {favCtxPresence.mounted && retainedFavCtx && (() => {
        const fav = retainedFavCtx.fav;
        const isRealFav = !isVirtualLocation(fav.path);
        const favAppliedTags = isRealFav ? new Set(getTagsForPath(workspace.fileTags, fav.path)) : new Set<string>();
        const favNativeTarget = fav.isFile
          ? extractParentPathLocal(fav.path) ?? fav.path
          : fav.path;
        return (
          <UnifiedContextMenu
            mode="floating"
            phase={favCtxPresence.phase}
            keyboardEnabled={Boolean(favCtxMenu)}
            slidingTrack
            anchorX={retainedFavCtx.anchorX}
            anchorY={retainedFavCtx.anchorY}
            viewportBottomInset={36}
            menuWidth={262}
            className="exp-ucm-popover"
            ariaLabel={`Действия для «${fav.label}»`}
            resetKey={`favctx:${fav.id}:${retainedFavCtx.anchorX}:${retainedFavCtx.anchorY}`}
            onClose={() => setFavCtxMenu(null)}
            entries={[
              ...(fav.isFile
                ? [
                    {
                      kind: 'item' as const,
                      id: 'fav-open-file',
                      label: 'Открыть файл',
                      icon: <ExternalWindowIcon className="ic14" />,
                      onSelect: () => {
                        if (!favCtxMenu) return;
                        setFavCtxMenu(null);
                        if (tauriEnv) {
                          void fsOpenItem(fav.path).catch((err) => showToast(formatIpcError(err)));
                        } else {
                          showToast(`Открытие файла: ${fav.label}`);
                        }
                      },
                    },
                    {
                      kind: 'item' as const,
                      id: 'fav-reveal-parent',
                      label: 'Показать в папке',
                      icon: <FolderSvg className="ic14" />,
                      onSelect: () => {
                        if (!favCtxMenu) return;
                        const parent = extractParentPathLocal(fav.path);
                        setFavCtxMenu(null);
                        if (parent) {
                          navigateActiveTo(parent);
                        }
                      },
                    },
                  ]
                : [
                    {
                      kind: 'item' as const,
                      id: 'fav-open-new-tab',
                      label: 'Открыть в новой вкладке',
                      icon: <FolderSvg className="ic14" />,
                      onSelect: () => {
                        if (!favCtxMenu) return;
                        setFavCtxMenu(null);
                        handleNewTabAction(activePaneId, fav.path);
                      },
                    },
                    {
                      kind: 'item' as const,
                      id: 'fav-open-new-window',
                      label: 'Открыть в новом окне',
                      icon: <ExternalWindowIcon className="ic14" />,
                      onSelect: () => {
                        if (!favCtxMenu) return;
                        setFavCtxMenu(null);
                        handleOpenInNewExplorerWindow(fav.path);
                      },
                    },
                  ]),
              ...(isRealFav && workspace.tagDefs.length > 0
                ? [
                    { kind: 'separator' as const, id: 'fav-sep-tags' },
                    {
                      kind: 'custom' as const,
                      id: 'fav-tags-row',
                      render: () => (
                        <div className="exp-ctx-tags-row" role="group" aria-label="Теги">
                          <span className="exp-ctx-tags-label">Теги</span>
                          <div className="exp-ctx-tags-dots">
                            {workspace.tagDefs.map((tag) => {
                              const isApplied = favAppliedTags.has(tag.id);
                              return (
                                <button
                                  key={tag.id}
                                  type="button"
                                  className={`exp-ctx-tag-btn${isApplied ? ' is-applied' : ''}`}
                                  title={
                                    isApplied
                                      ? `Снять тег «${tag.label}»`
                                      : `Назначить тег «${tag.label}»`
                                  }
                                  aria-label={tag.label}
                                  aria-pressed={isApplied}
                                  onClick={() => handleToggleTagForPaths([fav.path], tag.id)}
                                >
                                  <span
                                    className="exp-ctx-tag-dot"
                                    style={{ backgroundColor: tag.color }}
                                    aria-hidden="true"
                                  />
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      ),
                    },
                  ]
                : []),
              { kind: 'separator', id: 'fav-sep-style' },
              {
                kind: 'item',
                id: 'fav-style',
                label: 'Настроить иконку и цвет…',
                icon: <PaletteIcon className="ic14" />,
                onSelect: () => {
                  if (!favCtxMenu) return;
                  const anchorX = retainedFavCtx.anchorX;
                  const anchorY = retainedFavCtx.anchorY;
                  setFavCtxMenu(null);
                  setFavStylePopover({
                    favId: fav.id,
                    left: Math.max(
                      8,
                      Math.min(anchorX + 6, (typeof window !== 'undefined' ? window.innerWidth : 1280) - 276),
                    ),
                    top: Math.max(
                      8,
                      Math.min(anchorY, (typeof window !== 'undefined' ? window.innerHeight : 800) - 310),
                    ),
                  });
                },
              },
              ...(isRealFav
                ? [
                    {
                      kind: 'item' as const,
                      id: 'fav-copy-path',
                      label: 'Копировать путь',
                      icon: <CopyIcon className="ic14" />,
                      onSelect: () => {
                        setFavCtxMenu(null);
                        handleCopyText(fav.path, 'путь');
                      },
                    },
                    {
                      kind: 'item' as const,
                      id: 'fav-properties',
                      label: 'Свойства',
                      icon: <PropertiesInfoGlyph />,
                      onSelect: () => {
                        setFavCtxMenu(null);
                        loadPropertiesForPaths([fav.path]);
                      },
                    },
                    {
                      kind: 'item' as const,
                      id: 'fav-native-explorer',
                      label: 'Открыть в штатном Проводнике',
                      icon: <ExternalWindowIcon className="ic14" />,
                      onSelect: () => {
                        setFavCtxMenu(null);
                        if (!tauriEnv) {
                          showToast(`Штатный Проводник: ${favNativeTarget}`);
                          return;
                        }
                        void fsOpenInExplorer(favNativeTarget).catch((err) =>
                          showToast(formatIpcError(err)),
                        );
                      },
                    },
                  ]
                : []),
              { kind: 'separator', id: 'fav-sep-danger' },
              {
                kind: 'item',
                id: 'fav-unpin',
                label: 'Удалить из избранного',
                icon: <CloseWindowIcon className="ic14" />,
                danger: true,
                onSelect: () => {
                  if (!favCtxMenu) return;
                  setFavCtxMenu(null);
                  updateWorkspace(
                    (prev) => ({
                      ...prev,
                      favorites: unpinFavorite(prev.favorites, fav.id),
                    }),
                    false,
                  );
                  commitSharedMutation({ op: 'unpinFavorite', favId: fav.id });
                },
              },
            ]}
          />
        );
      })()}

      {/* Compact View Mode Dropdown Popover (Список / Сетка / Колонки) */}
      {viewModePresence.mounted && retainedViewMode && (
        <UnifiedContextMenu
          mode="floating"
          phase={viewModePresence.phase}
          keyboardEnabled={Boolean(viewModeMenuPos)}
          slidingTrack
          anchorX={retainedViewMode.left}
          anchorY={retainedViewMode.top}
          viewportBottomInset={36}
          menuWidth={192}
          className="exp-ucm-popover"
          ariaLabel="Режим отображения файлов"
          resetKey={`viewmode:${retainedViewMode.left}:${retainedViewMode.top}`}
          onClose={() => setViewModeMenuPos(null)}
          entries={(['list', 'grid', 'columns'] as ExplorerStandaloneViewMode[]).map((mode) => ({
            kind: 'item' as const,
            id: `vm-${mode}`,
            label: VIEW_MODE_META[mode].label,
            icon: activeTab.viewMode === mode ? <CheckIcon className="ic14" /> : renderViewModeGlyph(mode),
            hint: VIEW_MODE_META[mode].hint,
            checked: activeTab.viewMode === mode,
            onSelect: () => {
              setViewModeMenuPos(null);
              handleViewModeChange(mode);
            },
          }))}
        />
      )}

      {/* Tab Bar Right-Click Menu */}
      {tabCtxPresence.mounted && retainedTabCtx && (() => {
        const { pane, tab } = retainedTabCtx;
        const paneTabs = getPaneState(workspace, pane).tabs;
        const tabIdx = paneTabs.findIndex((t) => t.id === tab.id);
        const hasLeft = tabIdx > 0;
        const hasRight = tabIdx >= 0 && tabIdx < paneTabs.length - 1;
        const hasOther = paneTabs.length > 1;
        return (
          <UnifiedContextMenu
            mode="floating"
            phase={tabCtxPresence.phase}
            keyboardEnabled={Boolean(tabCtxMenu)}
            slidingTrack
            anchorX={retainedTabCtx.anchorX}
            anchorY={retainedTabCtx.anchorY}
            viewportBottomInset={36}
            menuWidth={248}
            className="exp-ucm-popover"
            ariaLabel={`Действия для вкладки «${tab.label}»`}
            resetKey={`tabctx:${pane}:${tab.id}:${retainedTabCtx.anchorX}:${retainedTabCtx.anchorY}`}
            onClose={() => setTabCtxMenu(null)}
            entries={[
              {
                kind: 'item',
                id: 'tab-new',
                label: 'Новая вкладка',
                icon: <PlusIcon className="ic14" />,
                hint: 'Ctrl+T',
                onSelect: () => {
                  setTabCtxMenu(null);
                  handleNewTabAction(pane);
                },
              },
              {
                kind: 'item',
                id: 'tab-dup',
                label: 'Дублировать вкладку',
                icon: <CopyIcon className="ic14" />,
                onSelect: () => {
                  setTabCtxMenu(null);
                  updateWorkspace((prev) => duplicateTab(prev, pane, tab.id));
                },
              },
              {
                kind: 'item',
                id: 'tab-new-win',
                label: 'Открыть в новом окне',
                icon: <ExternalWindowIcon className="ic14" />,
                onSelect: () => {
                  setTabCtxMenu(null);
                  handleOpenInNewExplorerWindow(tab.path);
                },
              },
              { kind: 'separator', id: 'tab-sep-close' },
              {
                kind: 'item',
                id: 'tab-close',
                label: 'Закрыть вкладку',
                icon: <CloseWindowIcon className="ic14" />,
                hint: 'Ctrl+W',
                onSelect: () => {
                  setTabCtxMenu(null);
                  handleCloseTabAction(pane, tab.id);
                },
              },
              {
                kind: 'item',
                id: 'tab-close-others',
                label: 'Закрыть другие вкладки',
                disabled: !hasOther,
                onSelect: () => {
                  setTabCtxMenu(null);
                  clearClosingTabGhosts();
                  updateWorkspace((prev) => closeOtherTabs(prev, pane, tab.id));
                },
              },
              {
                kind: 'item',
                id: 'tab-close-left',
                label: 'Закрыть вкладки слева',
                disabled: !hasLeft,
                onSelect: () => {
                  setTabCtxMenu(null);
                  clearClosingTabGhosts();
                  updateWorkspace((prev) => closeTabsToLeft(prev, pane, tab.id));
                },
              },
              {
                kind: 'item',
                id: 'tab-close-right',
                label: 'Закрыть вкладки справа',
                disabled: !hasRight,
                onSelect: () => {
                  setTabCtxMenu(null);
                  clearClosingTabGhosts();
                  updateWorkspace((prev) => closeTabsToRight(prev, pane, tab.id));
                },
              },
            ]}
          />
        );
      })()}

      {/* Drive Sidebar Right-Click Menu */}
      {driveCtxPresence.mounted && retainedDriveCtx && (() => {
        const drive = retainedDriveCtx.drive;
        return (
          <UnifiedContextMenu
            mode="floating"
            phase={driveCtxPresence.phase}
            keyboardEnabled={Boolean(driveCtxMenu)}
            slidingTrack
            anchorX={retainedDriveCtx.anchorX}
            anchorY={retainedDriveCtx.anchorY}
            viewportBottomInset={36}
            menuWidth={256}
            className="exp-ucm-popover"
            ariaLabel={`Действия для диска ${drive.letter}`}
            resetKey={`drivectx:${drive.path}:${retainedDriveCtx.anchorX}:${retainedDriveCtx.anchorY}`}
            onClose={() => setDriveCtxMenu(null)}
            entries={[
              {
                kind: 'item',
                id: 'drive-open-tab',
                label: 'Открыть в новой вкладке',
                icon: <FolderSvg className="ic14" />,
                onSelect: () => {
                  setDriveCtxMenu(null);
                  handleNewTabAction(activePaneId, drive.path);
                },
              },
              {
                kind: 'item',
                id: 'drive-open-win',
                label: 'Открыть в новом окне',
                icon: <ExternalWindowIcon className="ic14" />,
                onSelect: () => {
                  setDriveCtxMenu(null);
                  handleOpenInNewExplorerWindow(drive.path);
                },
              },
              { kind: 'separator', id: 'drive-sep-1' },
              {
                kind: 'item',
                id: 'drive-copy-path',
                label: 'Копировать путь',
                icon: <CopyIcon className="ic14" />,
                onSelect: () => {
                  setDriveCtxMenu(null);
                  handleCopyText(drive.path, 'путь диска');
                },
              },
              {
                kind: 'item',
                id: 'drive-props',
                label: 'Свойства',
                icon: <PropertiesInfoGlyph />,
                onSelect: () => {
                  setDriveCtxMenu(null);
                  loadPropertiesForPaths([drive.path]);
                },
              },
              ...(drive.isRemovable
                ? [
                    {
                      kind: 'item' as const,
                      id: 'drive-eject',
                      label: `Безопасное извлечение ${drive.letter}`,
                      icon: <EjectGlyph />,
                      disabled: ejectingDrive === drive.path,
                      onSelect: () => {
                        setDriveCtxMenu(null);
                        void handleEjectDrive(drive, {
                          stopPropagation: () => {},
                        } as React.MouseEvent);
                      },
                    },
                  ]
                : []),
              { kind: 'separator', id: 'drive-sep-2' },
              {
                kind: 'item',
                id: 'drive-native',
                label: 'Открыть в штатном Проводнике',
                icon: <ExternalWindowIcon className="ic14" />,
                onSelect: () => {
                  setDriveCtxMenu(null);
                  if (!tauriEnv) {
                    showToast(`Штатный Проводник: ${drive.path}`);
                    return;
                  }
                  void fsOpenInExplorer(drive.path).catch((err) => showToast(formatIpcError(err)));
                },
              },
            ]}
          />
        );
      })()}

      {/* System Sidebar Right-Click Menu (Корзина & Сеть) */}
      {systemCtxPresence.mounted && retainedSystemCtx && (() => {
        const isTrash = retainedSystemCtx.kind === 'trash';
        const targetUri = isTrash ? VIRTUAL_TRASH_URI : VIRTUAL_NETWORK_URI;
        return (
          <UnifiedContextMenu
            mode="floating"
            phase={systemCtxPresence.phase}
            keyboardEnabled={Boolean(systemCtxMenu)}
            slidingTrack
            anchorX={retainedSystemCtx.anchorX}
            anchorY={retainedSystemCtx.anchorY}
            viewportBottomInset={36}
            menuWidth={236}
            className="exp-ucm-popover"
            ariaLabel={isTrash ? 'Действия для Корзины' : 'Действия для Сети'}
            resetKey={`sysctx:${retainedSystemCtx.kind}:${retainedSystemCtx.anchorX}:${retainedSystemCtx.anchorY}`}
            onClose={() => setSystemCtxMenu(null)}
            entries={[
              {
                kind: 'item',
                id: 'sys-open',
                label: 'Открыть',
                icon: isTrash ? <TrashIcon className="ic14" /> : <GlobeSvg className="ic14" />,
                onSelect: () => {
                  setSystemCtxMenu(null);
                  navigateActiveTo(targetUri);
                },
              },
              {
                kind: 'item',
                id: 'sys-open-tab',
                label: 'Открыть в новой вкладке',
                icon: <FolderSvg className="ic14" />,
                onSelect: () => {
                  setSystemCtxMenu(null);
                  handleNewTabAction(activePaneId, targetUri);
                },
              },
              {
                kind: 'item',
                id: 'sys-open-win',
                label: 'Открыть в новом окне',
                icon: <ExternalWindowIcon className="ic14" />,
                onSelect: () => {
                  setSystemCtxMenu(null);
                  handleOpenInNewExplorerWindow(targetUri);
                },
              },
              ...(isTrash
                ? [
                    { kind: 'separator' as const, id: 'sys-sep-trash' },
                    {
                      kind: 'item' as const,
                      id: 'sys-empty-trash',
                      label: 'Очистить корзину…',
                      icon: <TrashIcon className="ic14" />,
                      danger: true,
                      onSelect: () => {
                        setSystemCtxMenu(null);
                        setEmptyTrashConfirmOpen(true);
                      },
                    },
                  ]
                : []),
            ]}
          />
        );
      })()}

      {/* Tag Sidebar Right-Click Menu */}
      {tagCtxPresence.mounted && retainedTagCtx && (() => {
        const tag = retainedTagCtx.tag;
        const tagUri = makeTagLocation(tag.id);
        return (
          <UnifiedContextMenu
            mode="floating"
            phase={tagCtxPresence.phase}
            keyboardEnabled={Boolean(tagCtxMenu)}
            slidingTrack
            anchorX={retainedTagCtx.anchorX}
            anchorY={retainedTagCtx.anchorY}
            viewportBottomInset={36}
            menuWidth={256}
            className="exp-ucm-popover"
            ariaLabel={`Действия для тега «${tag.label}»`}
            resetKey={`tagctx:${tag.id}:${retainedTagCtx.anchorX}:${retainedTagCtx.anchorY}`}
            onClose={() => setTagCtxMenu(null)}
            entries={[
              {
                kind: 'item',
                id: 'tag-open-tab',
                label: 'Открыть в новой вкладке',
                icon: <FolderSvg className="ic14" />,
                onSelect: () => {
                  setTagCtxMenu(null);
                  handleNewTabAction(activePaneId, tagUri);
                },
              },
              {
                kind: 'item',
                id: 'tag-open-win',
                label: 'Открыть в новом окне',
                icon: <ExternalWindowIcon className="ic14" />,
                onSelect: () => {
                  setTagCtxMenu(null);
                  handleOpenInNewExplorerWindow(tagUri);
                },
              },
              { kind: 'separator', id: 'tag-sep-edit' },
              {
                kind: 'item',
                id: 'tag-edit',
                label: 'Переименовать и изменить цвет…',
                icon: <RenameIcon className="ic14" />,
                onSelect: () => {
                  const ax = retainedTagCtx.anchorX + 6;
                  const ay = retainedTagCtx.anchorY;
                  setTagCtxMenu(null);
                  handleOpenTagEditor({ mode: 'edit', tag, anchorX: ax, anchorY: ay });
                },
              },
              {
                kind: 'item',
                id: 'tag-create',
                label: 'Новый тег…',
                icon: <PlusIcon className="ic14" />,
                onSelect: () => {
                  const ax = retainedTagCtx.anchorX + 6;
                  const ay = retainedTagCtx.anchorY;
                  setTagCtxMenu(null);
                  handleOpenTagEditor({ mode: 'create', anchorX: ax, anchorY: ay });
                },
              },
              { kind: 'separator', id: 'tag-sep-danger' },
              {
                kind: 'item',
                id: 'tag-delete',
                label: 'Удалить тег',
                icon: <TrashIcon className="ic14" />,
                danger: true,
                disabled: workspace.tagDefs.length <= 1,
                onSelect: () => {
                  setTagCtxMenu(null);
                  handleDeleteTag(tag);
                },
              },
            ]}
          />
        );
      })()}

      {/* Tag Create / Rename & Recolor Popover */}
      {tagEditorPresence.mounted && retainedTagEditor && (() => {
        const isClosing =
          !tagEditorPopover ||
          tagEditorPresence.phase === 'closing' ||
          tagEditorPresence.phase === 'hidden';
        const cur = tagEditorPopover ?? retainedTagEditor;
        return (
          <div
            className="exp-popover exp-tag-editor-popover"
            data-phase={tagEditorPresence.phase}
            inert={isClosing || undefined}
            role="dialog"
            aria-label={cur.mode === 'create' ? 'Новый тег' : 'Изменить тег'}
            style={{ left: `${cur.left}px`, top: `${cur.top}px` }}
          >
            <div className="exp-fav-style-head">
              <span className="exp-fav-style-title">
                {cur.mode === 'create' ? 'Новый тег' : 'Изменить тег'}
              </span>
              <button
                type="button"
                className="exp-mini-icon-btn"
                aria-label="Закрыть"
                disabled={isClosing}
                onClick={() => setTagEditorPopover(null)}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>

            <div className="exp-fav-style-section">
              <div className="exp-fav-style-label">Название</div>
              <input
                ref={tagEditorInputRef}
                type="text"
                className="exp-tag-editor-input"
                maxLength={32}
                placeholder="Например: Проекты"
                value={cur.label}
                disabled={isClosing}
                onChange={(e) => {
                  const val = e.target.value;
                  setTagEditorPopover((prev) => (prev ? { ...prev, label: val } : prev));
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handleSaveTagEditor();
                  } else if (e.key === 'Escape') {
                    e.preventDefault();
                    e.stopPropagation();
                    setTagEditorPopover(null);
                  }
                }}
              />
            </div>

            <div className="exp-fav-style-section">
              <div className="exp-fav-style-label">Цвет</div>
              <div className="exp-fav-color-row">
                {FAVORITE_COLOR_SWATCHES.map((swatch) => (
                  <button
                    key={swatch.id}
                    type="button"
                    className={`exp-fav-color-dot${cur.color.toLowerCase() === swatch.color.toLowerCase() ? ' is-active' : ''}`}
                    style={{ backgroundColor: swatch.color }}
                    title={swatch.label}
                    aria-label={swatch.label}
                    aria-pressed={cur.color.toLowerCase() === swatch.color.toLowerCase()}
                    disabled={isClosing}
                    onClick={() =>
                      setTagEditorPopover((prev) =>
                        prev ? { ...prev, color: swatch.color } : prev,
                      )
                    }
                  />
                ))}
              </div>
            </div>

            <div className="exp-tag-editor-foot">
              <button
                type="button"
                className="exp-btn-subtle"
                disabled={isClosing}
                onClick={() => setTagEditorPopover(null)}
              >
                Отмена
              </button>
              <button
                type="button"
                className="exp-btn-primary"
                disabled={isClosing || cur.label.trim().length === 0}
                onClick={handleSaveTagEditor}
              >
                {cur.mode === 'create' ? 'Создать' : 'Сохранить'}
              </button>
            </div>
          </div>
        );
      })()}

      {/* Empty Recycle Bin Confirmation Modal */}
      {emptyTrashPresence.mounted && (
        <div
          className="exp-modal-backdrop"
          data-phase={emptyTrashPresence.phase}
          role="presentation"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget && !emptyingTrash) {
              setEmptyTrashConfirmOpen(false);
            }
          }}
        >
          <div
            className="exp-modal-card exp-confirm-trash-modal"
            role="alertdialog"
            aria-modal="true"
            aria-label="Очистить корзину"
          >
            <div className="exp-modal-head">
              <div className="exp-modal-title">Очистить корзину?</div>
              <button
                type="button"
                className="exp-mini-icon-btn"
                aria-label="Закрыть"
                disabled={emptyingTrash}
                onClick={() => setEmptyTrashConfirmOpen(false)}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>
            <div className="exp-modal-body">
              <p className="exp-modal-desc">
                Все файлы и папки в корзине будут удалены безвозвратно.
              </p>
            </div>
            <div className="exp-modal-foot">
              <button
                type="button"
                className="exp-btn-subtle"
                autoFocus
                disabled={emptyingTrash}
                onClick={() => setEmptyTrashConfirmOpen(false)}
              >
                Отмена
              </button>
              <button
                type="button"
                className="exp-btn-danger"
                disabled={emptyingTrash}
                onClick={handleConfirmEmptyTrash}
              >
                {emptyingTrash ? 'Очистка…' : 'Очистить корзину'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Favorites Icon & Color Customizer Popover */}
      {favStylePresence.mounted && retainedFavStyle && (() => {
        const editingFav = workspace.favorites.find((f) => f.id === retainedFavStyle.favId);
        if (!editingFav) return null;
        const favKey = normalizeLocationKey(editingFav.path);
        const matchingRoot = sidebarMeta.quickRoots.find(
          (r) => normalizeLocationKey(r.path) === favKey,
        );
        const fallbackIcon =
          editingFav.isFile
            ? defaultFavoriteIconForFile(editingFav.path)
            : favKey === VIRTUAL_RECENT_URI
              ? 'clock'
              : defaultFavoriteIconForKind(matchingRoot?.kind);
        const activeIconId = editingFav.icon || fallbackIcon;
        const activeColor = editingFav.color ?? null;
        const isFavStyleClosing =
          !favStylePopover ||
          favStylePresence.phase === 'closing' ||
          favStylePresence.phase === 'hidden';
        return (
          <div
            className="exp-popover exp-fav-style-popover"
            data-phase={favStylePresence.phase}
            inert={isFavStyleClosing || undefined}
            role="dialog"
            aria-label={`Оформление «${editingFav.label}»`}
            style={{ left: `${retainedFavStyle.left}px`, top: `${retainedFavStyle.top}px` }}
          >
            <div className="exp-fav-style-head">
              <span className="exp-fav-style-title">{editingFav.label}</span>
              <button
                type="button"
                className="exp-mini-icon-btn"
                aria-label="Закрыть настройку"
                disabled={isFavStyleClosing}
                onClick={() => {
                  if (!favStylePopover) return;
                  setFavStylePopover(null);
                }}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>

            <div className="exp-fav-style-section">
              <div className="exp-fav-style-label">Цвет</div>
              <div className="exp-fav-color-row">
                <button
                  type="button"
                  className={`exp-fav-color-reset${activeColor === null ? ' is-active' : ''}`}
                  title="По умолчанию"
                  aria-label="По умолчанию"
                  disabled={isFavStyleClosing}
                  onClick={() => {
                    if (!favStylePopover) return;
                    updateWorkspace(
                      (prev) => ({
                        ...prev,
                        favorites: updateFavoriteStyle(prev.favorites, editingFav.id, {
                          color: null,
                        }),
                      }),
                      false,
                    );
                    commitSharedMutation({
                      op: 'updateFavoriteStyle',
                      favId: editingFav.id,
                      clearColor: true,
                    });
                  }}
                >
                  Авто
                </button>
                {FAVORITE_COLOR_SWATCHES.map((swatch) => (
                  <button
                    key={swatch.id}
                    type="button"
                    className={`exp-fav-color-dot${activeColor === swatch.color ? ' is-active' : ''}`}
                    style={{ backgroundColor: swatch.color }}
                    title={swatch.label}
                    aria-label={swatch.label}
                    aria-pressed={activeColor === swatch.color}
                    disabled={isFavStyleClosing}
                    onClick={() => {
                      if (!favStylePopover) return;
                      updateWorkspace(
                        (prev) => ({
                          ...prev,
                          favorites: updateFavoriteStyle(prev.favorites, editingFav.id, {
                            color: swatch.color,
                          }),
                        }),
                        false,
                      );
                      commitSharedMutation({
                        op: 'updateFavoriteStyle',
                        favId: editingFav.id,
                        color: swatch.color,
                      });
                    }}
                  />
                ))}
              </div>
            </div>

            <div className="exp-fav-style-section">
              <div className="exp-fav-style-label">Иконка</div>
              <div className="exp-fav-icon-grid">
                {FAVORITE_ICON_OPTIONS.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`exp-fav-icon-btn${activeIconId === opt.id ? ' is-active' : ''}`}
                    title={opt.label}
                    aria-label={opt.label}
                    aria-pressed={activeIconId === opt.id}
                    disabled={isFavStyleClosing}
                    onClick={() => {
                      if (!favStylePopover) return;
                      updateWorkspace(
                        (prev) => ({
                          ...prev,
                          favorites: updateFavoriteStyle(prev.favorites, editingFav.id, {
                            icon: opt.id,
                          }),
                        }),
                        false,
                      );
                      commitSharedMutation({
                        op: 'updateFavoriteStyle',
                        favId: editingFav.id,
                        icon: opt.id,
                      });
                    }}
                  >
                    {renderFavoriteIcon(opt.id, 'ic14', activeColor)}
                  </button>
                ))}
              </div>
            </div>

            <div className="exp-fav-style-foot">
              <button
                type="button"
                className="exp-btn-subtle"
                disabled={isFavStyleClosing}
                onClick={() => {
                  if (!favStylePopover) return;
                  updateWorkspace(
                    (prev) => ({
                      ...prev,
                      favorites: updateFavoriteStyle(prev.favorites, editingFav.id, {
                        icon: null,
                        color: null,
                      }),
                    }),
                    false,
                  );
                  commitSharedMutation({
                    op: 'updateFavoriteStyle',
                    favId: editingFav.id,
                    clearIcon: true,
                    clearColor: true,
                  });
                }}
              >
                Сбросить оформление
              </button>
            </div>
          </div>
        );
      })()}

      {/* Compact Bottom-Right Non-Blocking Transfer Progress & Conflict Card */}
      {transferPresence.mounted && retainedTransfer && (
        <TransferProgressCard
          transfer={retainedTransfer}
          phase={transferPresence.phase}
          onTogglePause={handleTogglePauseTransfer}
          onCancel={handleCancelTransfer}
          onResolveConflict={handleResolveTransferConflict}
          onDismiss={() => handleDismissTransfer(retainedTransfer.jobId)}
        />
      )}

      {/* Multi-File Batch Rename Modal (F2 with 2+ selected) */}
      {batchRenamePresence.mounted && retainedBatchRename && (
        <BatchRenameModal
          entries={retainedBatchRename}
          existingSiblingNames={batchRenameExistingNames}
          submitting={batchRenameSubmitting}
          submitError={batchRenameError}
          phase={batchRenamePresence.phase}
          onSubmit={(pairs) => {
            if (!batchRenameEntries || batchRenamePresence.phase === 'closing') return;
            handleSubmitBatchRename(pairs);
          }}
          onClose={() => {
            if (!batchRenameSubmitting) setBatchRenameEntries(null);
          }}
        />
      )}

      {/* Properties & Attributes Modal (Alt+Enter) */}
      {propertiesPresence.mounted && retainedPropertiesPaths && (
        <PropertiesModal
          details={propertiesPaths === null ? retainedPropertiesDetails : propertiesDetails}
          loading={propertiesPaths !== null && propertiesLoading}
          error={propertiesPaths !== null ? propertiesError : null}
          attrSaving={propertiesAttrSaving}
          sha256={propertiesSha256}
          sha256Computing={propertiesShaComputing}
          sha256Error={propertiesShaError}
          folderSize={propertiesModalFolderSize}
          folderSizeComputing={propertiesFolderSizeComputing}
          phase={propertiesPresence.phase}
          onToggleHidden={(next) => {
            if (!propertiesPaths) return;
            handleTogglePropertiesAttr('hidden', next);
          }}
          onToggleReadonly={(next) => {
            if (!propertiesPaths) return;
            handleTogglePropertiesAttr('readonly', next);
          }}
          onComputeSha256={(path) => {
            if (!propertiesPaths) return;
            handleComputePropertiesSha256(path);
          }}
          onCancelSha256={() => {
            if (!propertiesPaths) return;
            cancelPropertiesSha256();
          }}
          onComputeFolderSize={(path) => {
            if (!propertiesPaths) return;
            handleComputePropertiesFolderSize(path);
          }}
          onCancelFolderSize={() => {
            if (!propertiesPaths) return;
            cancelPropertiesFolderSize();
          }}
          onCopyText={handleCopyText}
          onOpenNativeProperties={(paths) => {
            if (!propertiesPaths) return;
            handleOpenNativeProperties(paths);
          }}
          onClose={closePropertiesModal}
        />
      )}

      {/* Permanent Delete Confirmation Modal (Shift+Del, default focus on Отмена) */}
      {permDelPresence.mounted && retainedPermDel && (
        <PermanentDeleteModal
          entries={retainedPermDel}
          submitting={permanentDeleteSubmitting}
          error={permanentDeleteError}
          phase={permDelPresence.phase}
          onConfirm={() => {
            if (!permanentDeleteEntries || permDelPresence.phase === 'closing') return;
            handleConfirmPermanentDelete();
          }}
          onCancel={() => {
            if (!permanentDeleteSubmitting) setPermanentDeleteEntries(null);
          }}
        />
      )}

      {/* Instant 3D Spring QuickLook Viewer (Space / Header / Inspector / Context Menu) */}
      {quickLookPresence.mounted && retainedQuickLookEntry && (
        <QuickLookModal
          entry={retainedQuickLookEntry}
          session={quickLookEntry === null ? retainedQuickLookSession : quickLookSession}
          loading={quickLookEntry !== null && quickLookLoading}
          error={quickLookEntry !== null ? quickLookError : null}
          position={quickLookPosition}
          previewThumbUri={quickLookEntry === null ? retainedQuickLookThumbUri : quickLookThumbUri}
          sha256={sha256Result}
          sha256Computing={sha256Computing}
          sha256Error={sha256Error}
          folderSize={quickLookFolderSize}
          folderSizeComputing={inspectorFolderSizeComputing}
          phase={quickLookPresence.phase}
          folderTagColor={
            retainedQuickLookEntry.isDir
              ? resolveFolderTagColor(
                  workspace.fileTags[normalizeLocationKey(retainedQuickLookEntry.path)],
                  tagDefsMap,
                )
              : undefined
          }
          onPrev={() => stepQuickLook(-1)}
          onNext={() => stepQuickLook(1)}
          onClose={closeQuickLook}
          onOpenEntry={handleQuickLookOpenEntry}
          onComputeSha256={handleComputeSha256}
          onCancelSha256={cancelActiveSha256}
          onComputeFolderSize={handleComputeInspectorFolderSize}
          onCancelFolderSize={cancelActiveInspectorFolderSize}
          onCopyText={handleCopyText}
          onOpenExternalUrl={handleOpenExternalUrl}
        />
      )}

      {/* Intra-Window Pointer Drag Ghost (NEVER HTML5 draggable — AD-9 §4) */}
      {fileDrag?.active && (
        <div
          className="exp-drag-ghost"
          data-drag-ghost="true"
          style={{
            transform: `translate3d(${Math.round(fileDrag.clientX + 14)}px, ${Math.round(fileDrag.clientY + 14)}px, 0)`,
          }}
          aria-hidden="true"
        >
          <span className="exp-drag-ghost-name">
            {fileDrag.sourcePaths.length > 1
              ? formatObjectCountRu(fileDrag.sourcePaths.length)
              : fileDrag.primaryName}
          </span>
          {fileDrag.target.valid && (
            <span className={`exp-drag-ghost-badge is-${fileDrag.target.action}`}>
              {fileDrag.target.action === 'pin'
                ? 'Закрепить в Избранном'
                : fileDrag.target.action === 'trash'
                  ? 'В корзину'
                  : fileDrag.target.action === 'copy'
                    ? `Копировать в ${fileDrag.target.label}`
                    : `Переместить в ${fileDrag.target.label}`}
            </span>
          )}
        </div>
      )}

      {toastPresence.mounted && retainedToast && (
        <div className="exp-toast" data-phase={toastPresence.phase} role="status" aria-live="polite">
          {retainedToast}
        </div>
      )}
    </div>
  );
};
