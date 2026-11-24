import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import '../../styles/shell-host.css';
import '../../styles/style-studio.css';
import '../../styles/obsidian-explorer.css';
import {
  canGoBack,
  canGoForward,
  computeScrollTopForGridIndex,
  computeScrollTopForListIndex,
  computeVirtualGridRange,
  computeVirtualListRange,
  defaultSortDirForField,
  formatFileDate,
  formatFileSize,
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
} from '../../lib/fileExplorerLogic';
import {
  activateTab,
  applyOpenLocationHandoff,
  applySelectionClick,
  closeTab,
  computeGridRowHeightForTileSize,
  computeMockFolderSize,
  computeMockSha256,
  cycleActiveTab,
  deriveTabLabel,
  getActiveTab,
  getMockDirectoryListing,
  getMockItemInspectorDetails,
  getMockSubfolders,
  getPaneState,
  hydrateWorkspaceFromConfig,
  isVirtualLocation,
  MOCK_DEFAULT_PATH,
  navigateTabInPane,
  normalizeLocationKey,
  openNewTab,
  pinFavorite,
  reopenLastClosedTab,
  reorderFavorites,
  reorderTabs,
  searchMockSubfolders,
  serializeWorkspaceToPatch,
  setActivePane,
  setTabViewMode,
  stepGridTileSize,
  switchActivePane,
  toggleDualPane,
  unpinFavorite,
  updateTabInPane,
  VIRTUAL_NETWORK_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
  type ExplorerPaneId,
  type ExplorerTabState,
  type ExplorerWorkspaceState,
} from '../../lib/explorerSessionLogic';
import {
  applyExplorerFilters,
  collectVisibleWatchedPaths,
  countActiveFilters,
  createMillerTrail,
  DEFAULT_EXPLORER_FILTER,
  doesWatcherEventAffectPath,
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
import { formatIpcError } from '../../lib/flyoutLogic';
import {
  consumePendingHandoff,
  ejectDrive,
  explorerCancelFolderSizes,
  explorerCancelSearch,
  explorerComputeFolderSizes,
  explorerSetWatchedPaths,
  explorerStartSearch,
  fsCancelSha256,
  fsComputeSha256,
  fsGetItemInspector,
  fsOpenInExplorer,
  fsOpenItem,
  getFileThumbnails,
  getShellWindowState,
  hideShellWindow,
  ipc,
  isTauri,
  listDirectory,
  listSubfolders,
  LruIconCache,
  minimizeShellWindow,
  onEvent,
  openStyleStudio,
  saveExplorerSession,
  startFramelessResize,
  toggleMaximizeShellWindow,
  type ExplorerFavorite,
  type ExplorerFsChangedEvent,
  type ExplorerSearchBatchEvent,
  type ExplorerSearchMatch,
  type FolderSizeUpdate,
  type ItemInspectorDetails,
  type OpenLocationHandoff,
  type ResizeEdge,
  type Sha256Result,
  type ShellWindowState,
  type TestBarConfig,
  type WindowVisibilityEvent,
} from '../../lib/ipc';
import { RESIZE_HANDLES, shouldApplyWindowVisibility } from '../../lib/shellHostLogic';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';
import {
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  ClockRecentIcon,
  CloseWindowIcon,
  DownloadIcon,
  DriveIcon,
  ExternalWindowIcon,
  EyeIcon,
  FileArchiveIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileExeIcon,
  FileImageIcon,
  FileSvg,
  FileVideoIcon,
  FolderSvg,
  GlobeSvg,
  HomeIcon,
  PaletteIcon,
  PlusIcon,
  RefreshIcon,
  SearchIcon,
  TrashIcon,
} from '../Icons';
import { FileInspector } from './FileInspector';
import { MillerColumnsView, type MillerColumnRecord } from './MillerColumnsView';
import { SearchFilterPopover } from './SearchFilterPopover';

const LIST_OVERSCAN = 6;
const GRID_CELL_GAP = 10;
const GRID_OVERSCAN = 2;
const VIEWPORT_PADDING_PX = 18;
const THUMB_CACHE_MAX = 400;
const THUMB_BATCH_LIMIT = 40;
const THUMB_DEBOUNCE_MS = 40;
const FAILED_THUMB_MAX = 800;
const SESSION_SAVE_DEBOUNCE_MS = 350;
const DRAG_THRESHOLD_PX = 5;
const SUBSEARCH_DEBOUNCE_MS = 140;

const VIEW_MODE_OPTIONS: ReadonlyArray<SegmentedOption<ExplorerStandaloneViewMode>> = [
  { value: 'list', label: 'Список', title: 'Табличный список' },
  { value: 'grid', label: 'Сетка', title: 'Сетка эскизов (Ctrl+Колесо — масштаб)' },
  { value: 'columns', label: 'Колонки', title: 'Колонки Miller Columns' },
];

interface TabListingRecord {
  listing: DirectoryListing | null;
  loading: boolean;
  error: string | null;
}

interface CrumbDropdownState {
  segmentPath: string;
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

function formatCountRu(count: number): string {
  const abs = Math.abs(count) % 100;
  const last = abs % 10;
  if (abs > 10 && abs < 20) return `${count} объектов`;
  if (last === 1) return `${count} объект`;
  if (last >= 2 && last <= 4) return `${count} объекта`;
  return `${count} объектов`;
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

function renderEntryIcon(entry: FileEntry, className: string): React.ReactNode {
  if (entry.isDir || entry.category === 'folder') {
    return <FolderSvg className={className} />;
  }
  switch (entry.category) {
    case 'image':
      return <FileImageIcon className={className} />;
    case 'video':
      return <FileVideoIcon className={className} />;
    case 'audio':
      return <FileAudioIcon className={className} />;
    case 'code':
      return <FileCodeIcon className={className} />;
    case 'archive':
      return <FileArchiveIcon className={className} />;
    case 'document':
      return <FileDocIcon className={className} />;
    case 'app':
      return <FileExeIcon className={className} />;
    default:
      return <FileSvg className={className} />;
  }
}

function renderQuickRootGlyph(kind: string): React.ReactNode {
  switch (kind) {
    case 'home':
      return <HomeIcon className="ic14" />;
    case 'downloads':
      return <DownloadIcon className="ic14" />;
    case 'documents':
      return <FileDocIcon className="ic14" />;
    case 'pictures':
      return <FileImageIcon className="ic14" />;
    case 'videos':
      return <FileVideoIcon className="ic14" />;
    default:
      return <FolderSvg className="ic14" />;
  }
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
  thumbMap: Record<string, string>;
  folderSizeMap: Record<string, FolderSizeUpdate>;
  showFolderSizes: boolean;
  pendingScrollTarget: { tabId: string; path: string; seq: number } | null;
  tabDrag: TabDragState | null;
  onActivatePane: (pane: ExplorerPaneId) => void;
  onActivateTab: (pane: ExplorerPaneId, tabId: string) => void;
  onCloseTab: (pane: ExplorerPaneId, tabId: string) => void;
  onNewTab: (pane: ExplorerPaneId) => void;
  onTabPointerDown: (pane: ExplorerPaneId, tabId: string, e: React.PointerEvent<HTMLButtonElement>) => void;
  onSelectEntry: (pane: ExplorerPaneId, tabId: string, entry: FileEntry, e: React.MouseEvent) => void;
  onOpenEntry: (pane: ExplorerPaneId, tabId: string, entry: FileEntry) => void;
  onMiddleOpenFolder: (pane: ExplorerPaneId, entry: FileEntry) => void;
  onSortColumn: (pane: ExplorerPaneId, tabId: string, field: ExplorerSortBy) => void;
  onScrollChange: (pane: ExplorerPaneId, tabId: string, scrollTop: number) => void;
  onGridWheelZoom: (deltaY: number) => void;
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
  onConsumePendingScroll: (seq: number) => void;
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
  thumbMap,
  folderSizeMap,
  showFolderSizes,
  pendingScrollTarget,
  tabDrag,
  onActivatePane,
  onActivateTab,
  onCloseTab,
  onNewTab,
  onTabPointerDown,
  onSelectEntry,
  onOpenEntry,
  onMiddleOpenFolder,
  onSortColumn,
  onScrollChange,
  onGridWheelZoom,
  onRetryLoad,
  onGoUpOrHome,
  onResetSearch,
  onSearchSubfolders,
  onCancelSubSearch,
  onVisibleEntriesChange,
  onConsumePendingScroll,
}) => {
  const viewportRef = useRef<HTMLDivElement>(null);
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>({
    width: 780,
    height: 520,
  });
  const [localScrollTop, setLocalScrollTop] = useState(activeTab.scrollTop);

  // Sync scrollTop cleanly when switching tabs
  useLayoutEffect(() => {
    const el = viewportRef.current;
    setLocalScrollTop(activeTab.scrollTop);
    if (el && Math.abs(el.scrollTop - activeTab.scrollTop) > 1) {
      el.scrollTop = activeTab.scrollTop;
    }
  }, [activeTab.id, activeTab.path]);

  // Measure viewport via ResizeObserver
  useLayoutEffect(() => {
    const el = viewportRef.current;
    if (!el) return;
    const measure = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      if (w > 0 || h > 0) {
        setViewportSize((prev) =>
          prev.width === w && prev.height === h ? prev : { width: w, height: h },
        );
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [activeTab.viewMode, isDual]);

  const entries = displayEntries;
  const selectedSet = useMemo(() => new Set(activeTab.selectedPaths), [activeTab.selectedPaths]);
  const gridRowHeight = useMemo(
    () => computeGridRowHeightForTileSize(gridTileSize),
    [gridTileSize],
  );
  const effectiveRenderMode = activeTab.viewMode === 'grid' ? 'grid' : 'list';

  const listRange = useMemo(
    () =>
      computeVirtualListRange({
        totalCount: entries.length,
        scrollTop: localScrollTop,
        viewportHeight: Math.max(0, viewportSize.height - VIEWPORT_PADDING_PX - 34),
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

  const thumbSize = effectiveRenderMode === 'grid' ? 96 : 32;

  useEffect(() => {
    const dirPath = tabRecord.listing?.currentPath;
    if (!dirPath || visibleEntries.length === 0) return;
    onVisibleEntriesChange(paneId, activeTab.id, dirPath, thumbSize, visibleEntries);
  }, [paneId, activeTab.id, tabRecord.listing?.currentPath, thumbSize, visibleEntries, onVisibleEntriesChange]);

  // Honor pending scroll-to-file requests (e.g. from open_location handoff or keyboard navigation)
  useEffect(() => {
    if (!pendingScrollTarget || pendingScrollTarget.tabId !== activeTab.id) return;
    const el = viewportRef.current;
    if (!el || entries.length === 0) return;
    const targetNorm = normalizeLocationKey(pendingScrollTarget.path);
    const idx = entries.findIndex((e) => normalizeLocationKey(e.path) === targetNorm);
    if (idx < 0) return;

    const viewH = Math.max(
      100,
      el.clientHeight - VIEWPORT_PADDING_PX - (effectiveRenderMode === 'list' ? 34 : 0),
    );
    const nextTop =
      effectiveRenderMode === 'grid'
        ? computeScrollTopForGridIndex(idx, gridRange.columns, el.scrollTop, viewH, gridRowHeight)
        : computeScrollTopForListIndex(idx, el.scrollTop, viewH, rowHeight);

    el.scrollTop = nextTop;
    setLocalScrollTop(nextTop);
    onScrollChange(paneId, activeTab.id, nextTop);
    onConsumePendingScroll(pendingScrollTarget.seq);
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

  const handleWheel = useCallback(
    (e: React.WheelEvent<HTMLDivElement>) => {
      if (e.ctrlKey && effectiveRenderMode === 'grid') {
        e.preventDefault();
        onGridWheelZoom(e.deltaY);
      }
    },
    [effectiveRenderMode, onGridWheelZoom],
  );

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

  return (
    <section
      className={`exp-pane${isActivePane ? ' is-active-pane' : ''}`}
      data-pane={paneId}
      aria-label={paneId === 'left' ? 'Левая панель проводника' : 'Правая панель проводника'}
      onMouseDown={() => onActivatePane(paneId)}
    >
      <div className="exp-pane-indicator" aria-hidden="true" />

      {isDual && (
        <div className="exp-pane-tabstrip" role="tablist" aria-label={`Вкладки панели (${paneId === 'left' ? 'левая' : 'правая'})`}>
          <div className="exp-tab-list">
            {paneTabs.map((tab) => {
              const isTabActive = tab.id === activeTab.id;
              const isDraggingThis = tabDrag?.active && tabDrag.pane === paneId && tabDrag.fromId === tab.id;
              const dragCls =
                tabDrag?.active && tabDrag.pane === paneId && tabDrag.overId === tab.id && tabDrag.fromId !== tab.id
                  ? tabDrag.position === 'after'
                    ? ' is-drag-after'
                    : ' is-drag-before'
                  : '';
              return (
                <div
                  key={tab.id}
                  className={`exp-tab-wrap${isDraggingThis ? ' is-dragging' : ''}${dragCls}`}
                  data-tab-drop-pane={paneId}
                  data-tab-drop-id={tab.id}
                >
                  <button
                    type="button"
                    role="tab"
                    aria-selected={isTabActive}
                    className={`exp-tab${isTabActive ? ' is-active' : ''}`}
                    title={tab.path}
                    onClick={() => onActivateTab(paneId, tab.id)}
                    onMouseDown={(e) => {
                      if (e.button === 1) {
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
                  >
                    <span className="exp-tab-title">{tab.label}</span>
                    <span
                      role="button"
                      tabIndex={-1}
                      className="exp-tab-close"
                      aria-label={`Закрыть вкладку ${tab.label}`}
                      title="Закрыть вкладку (Ctrl+W)"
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
            <button
              type="button"
              className="exp-icon-btn"
              title="Новая вкладка (Ctrl+T)"
              aria-label="Новая вкладка"
              onClick={() => onNewTab(paneId)}
            >
              <PlusIcon className="ic14" />
            </button>
          </div>
        </div>
      )}

      <div
        ref={viewportRef}
        className="exp-pane-viewport"
        data-view-mode={effectiveRenderMode}
        onScroll={(e) => {
          const top = e.currentTarget.scrollTop;
          setLocalScrollTop(top);
          onScrollChange(paneId, activeTab.id, top);
        }}
        onWheel={handleWheel}
        style={{ '--exp-row-h': `${rowHeight}px` } as React.CSSProperties}
      >
        {subSearchBanner && (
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
        )}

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
          <div className="exp-list-surface" role="grid" aria-label="Список файлов">
            <div className="exp-tbl-head" role="row">
              <button
                type="button"
                className={`exp-col-btn${activeTab.sortBy === 'name' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'name')}
              >
                <span>Имя</span>
                {sortIndicator('name')}
              </button>
              <button
                type="button"
                className={`exp-col-btn exp-col-date${activeTab.sortBy === 'date' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'date')}
              >
                <span>Изменён</span>
                {sortIndicator('date')}
              </button>
              <button
                type="button"
                className={`exp-col-btn exp-col-type${activeTab.sortBy === 'type' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'type')}
              >
                <span>Тип</span>
                {sortIndicator('type')}
              </button>
              <button
                type="button"
                className={`exp-col-btn is-right${activeTab.sortBy === 'size' ? ' is-sorted' : ''}`}
                onClick={() => onSortColumn(paneId, activeTab.id, 'size')}
              >
                <span>Размер</span>
                {sortIndicator('size')}
              </button>
            </div>

            {listRange.topSpacerPx > 0 && (
              <div style={{ height: `${listRange.topSpacerPx}px` }} aria-hidden="true" />
            )}

            {visibleEntries.map((entry) => {
              const isSelected = selectedSet.has(entry.path);
              const thumbUri = thumbMap[makeThumbKey(entry, thumbSize)];
              const relSubpath = relativeDirMap?.get(entry.path) ?? '';
              return (
                <div
                  key={entry.path}
                  role="row"
                  aria-selected={isSelected}
                  data-entry-path={entry.path}
                  className={`exp-file-row${isSelected ? ' is-selected' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}`}
                  onClick={(e) => onSelectEntry(paneId, activeTab.id, entry, e)}
                  onDoubleClick={() => onOpenEntry(paneId, activeTab.id, entry)}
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
                    ) : (
                      <span className={`exp-row-icon${entry.isDir ? ' is-folder' : ''}`} aria-hidden="true">
                        {renderEntryIcon(entry, 'ic16')}
                      </span>
                    )}
                    <div className="exp-row-name-stack">
                      <span className="exp-row-name" title={entry.name}>
                        {entry.name}
                      </span>
                      {relSubpath && (
                        <span className="exp-row-subpath" title={relSubpath}>
                          {relSubpath}
                        </span>
                      )}
                    </div>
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
          <div className="exp-grid-surface" role="grid" aria-label="Сетка файлов">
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
              {visibleEntries.map((entry) => {
                const isSelected = selectedSet.has(entry.path);
                const thumbUri = thumbMap[makeThumbKey(entry, thumbSize)];
                const relSubpath = relativeDirMap?.get(entry.path) ?? '';
                const dirSize =
                  entry.isDir && showFolderSizes
                    ? folderSizeMap[normalizeLocationKey(entry.path)]
                    : null;
                return (
                  <div
                    key={entry.path}
                    role="gridcell"
                    aria-selected={isSelected}
                    data-entry-path={entry.path}
                    className={`exp-tile${isSelected ? ' is-selected' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}`}
                    title={relSubpath ? `${entry.name} (${relSubpath})` : entry.name}
                    onClick={(e) => onSelectEntry(paneId, activeTab.id, entry, e)}
                    onDoubleClick={() => onOpenEntry(paneId, activeTab.id, entry)}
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
                    <div className={`exp-tile-thumb${entry.isDir ? ' is-folder' : ''}`}>
                      {thumbUri ? (
                        <img
                          src={thumbUri}
                          alt=""
                          className={entry.hasPreview ? undefined : 'is-icon'}
                          draggable={false}
                        />
                      ) : (
                        renderEntryIcon(entry, 'ic24')
                      )}
                    </div>
                    <div className="exp-tile-name" title={entry.name}>
                      {entry.name}
                    </div>
                    <div className="exp-tile-size">
                      {entry.isDir
                        ? dirSize && !dirSize.error
                          ? `${dirSize.truncated ? '> ' : ''}${formatFileSize(dirSize.sizeBytes, false)}`
                          : 'Папка'
                        : formatFileSize(entry.sizeBytes, false)}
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
    </section>
  );
};

export const ExplorerView: React.FC = () => {
  const tauriEnv = isTauri();
  const [workspace, setWorkspace] = useState<ExplorerWorkspaceState>(() =>
    hydrateWorkspaceFromConfig(
      null,
      tauriEnv ? '' : MOCK_DEFAULT_PATH,
    ),
  );
  const [hydrated, setHydrated] = useState(!tauriEnv);
  const [winState, setWinState] = useState<ShellWindowState>({
    label: 'explorer',
    visible: !tauriEnv,
    maximized: false,
    alwaysOnTop: false,
    idleSuspended: tauriEnv,
  });
  const [rowHeight, setRowHeight] = useState<number>(() => readDocumentRowHeight());

  // Directory listings keyed by tabId
  const [tabRecords, setTabRecords] = useState<Record<string, TabListingRecord>>({});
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
  const [crumbDropdown, setCrumbDropdown] = useState<CrumbDropdownState | null>(null);
  const [moreMenuPos, setMoreMenuPos] = useState<{ left: number; top: number } | null>(null);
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

  // Shared thumbnail LRU cache
  const thumbLruRef = useRef<LruIconCache>(new LruIconCache(THUMB_CACHE_MAX));
  const failedThumbsRef = useRef<Set<string>>(new Set());
  const inFlightThumbsRef = useRef<Set<string>>(new Set());
  const thumbTimersRef = useRef<Map<string, number>>(new Map());
  const [thumbMap, setThumbMap] = useState<Record<string, string>>({});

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
  const mountedRef = useRef(true);
  const globalGenRef = useRef(0);
  const tabSeqRef = useRef<Map<string, number>>(new Map());
  const millerSeqRef = useRef<Map<string, number>>(new Map());
  const pendingSelectByTabRef = useRef<Map<string, { dirKey: string; selectPath: string }>>(
    new Map(),
  );
  const scrollSeqRef = useRef(0);
  const saveTimerRef = useRef<number | null>(null);
  const dirtySessionRef = useRef(false);
  const toastTimerRef = useRef<number | null>(null);
  const lastHandoffSigRef = useRef<{ sig: string; at: number } | null>(null);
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
  const handleFsChangedRef = useRef<(ev: ExplorerFsChangedEvent) => void>(() => {});
  const activeDisplayEntriesRef = useRef<FileEntry[]>([]);

  const rootRef = useRef<HTMLDivElement>(null);
  const pathInputRef = useRef<HTMLInputElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const filterBtnRef = useRef<HTMLButtonElement>(null);
  const crumbsRef = useRef<HTMLDivElement>(null);
  const moreBtnRef = useRef<HTMLButtonElement>(null);

  const activePaneId = workspace.dualPane ? workspace.activePane : 'left';
  const leftActiveTab = getActiveTab(workspace, 'left');
  const rightActiveTab = workspace.dualPane ? getActiveTab(workspace, 'right') : null;
  const activeTab = getActiveTab(workspace, activePaneId);
  const activeRecord: TabListingRecord = tabRecords[activeTab.id] ?? {
    listing: null,
    loading: true,
    error: null,
  };
  const isMillerView = !workspace.dualPane && leftActiveTab.viewMode === 'columns';
  const activeSubSearchRootPath = isMillerView
    ? getMillerDeepestDir(millerTrail, leftActiveTab.path)
    : activeTab.path;
  const searchOrFilterActive = isSearchOrFilterActive(filter);
  const isSubfolderSearchMode =
    filter.scope === 'subfolders' &&
    searchOrFilterActive &&
    !isVirtualLocation(activeSubSearchRootPath);
  const activeFilterCount = countActiveFilters(filter);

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

  const flushSessionSave = useCallback(() => {
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = null;
    }
    if (!tauriEnv || !dirtySessionRef.current) return;
    dirtySessionRef.current = false;
    const patch = serializeWorkspaceToPatch(workspaceRef.current);
    void saveExplorerSession(patch).catch(() => {});
  }, [tauriEnv]);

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
        selectAfterLoad?: string | null;
      },
    ): Promise<DirectoryListing | null> => {
      const gen = globalGenRef.current;
      const nextSeq = (tabSeqRef.current.get(tabId) ?? 0) + 1;
      tabSeqRef.current.set(tabId, nextSeq);

      if (!opts.silent) {
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: {
            listing: prev[tabId]?.listing ?? null,
            loading: true,
            error: null,
          },
        }));
      }

      try {
        const res = tauriEnv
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

        setTabRecords((prev) => ({
          ...prev,
          [tabId]: { listing: res, loading: false, error: null },
        }));
        setSidebarMeta({ drives: res.drives, quickRoots: res.quickRoots });

        // Sync canonical path & label back to tab if initial empty path resolved (e.g. Home)
        if (normalizeLocationKey(res.currentPath) !== normalizeLocationKey(path) || !path.trim()) {
          updateWorkspace(
            (prev) =>
              updateTabInPane(prev, pane, tabId, (t) => ({
                ...t,
                path: res.currentPath,
                label: deriveTabLabel(res.currentPath),
                history:
                  t.history.entries.length === 0
                    ? { entries: [res.currentPath], index: 0 }
                    : t.history,
              })),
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
        setTabRecords((prev) => ({
          ...prev,
          [tabId]: { listing: null, loading: false, error: msg },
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
    [tauriEnv, updateWorkspace, showToast],
  );

  // Consume open-location handoffs with deduplication so mount + event never double-open tabs
  const handleOpenLocationHandoff = useCallback(
    (handoff: OpenLocationHandoff) => {
      const sig = `${normalizeLocationKey(handoff.path)}|${normalizeLocationKey(handoff.selectFile)}`;
      const now = Date.now();
      if (
        lastHandoffSigRef.current &&
        lastHandoffSigRef.current.sig === sig &&
        now - lastHandoffSigRef.current.at < 350
      ) {
        return;
      }
      lastHandoffSigRef.current = { sig, at: now };

      const applied = applyOpenLocationHandoff(
        workspaceRef.current,
        handoff.path,
        handoff.selectFile ?? null,
      );
      workspaceRef.current = applied.state;
      setWorkspace(applied.state);
      scheduleSessionSave();

      const targetTab = getActiveTab(applied.state, applied.pane);
      if (applied.selectPath) {
        pendingSelectByTabRef.current.set(applied.tabId, {
          dirKey: normalizeLocationKey(targetTab.path),
          selectPath: applied.selectPath,
        });
      } else {
        pendingSelectByTabRef.current.delete(applied.tabId);
      }
      void fetchListingForTab(applied.pane, applied.tabId, targetTab.path, {
        sortBy: targetTab.sortBy,
        sortDir: targetTab.sortDir,
        showHidden: applied.state.showHidden,
        selectAfterLoad: applied.selectPath,
      });
    },
    [fetchListingForTab, scheduleSessionSave],
  );

  const checkPendingHandoff = useCallback(async (): Promise<boolean> => {
    if (!tauriEnv) return false;
    try {
      const pending = await consumePendingHandoff('explorer');
      if (pending && pending.kind === 'open_location') {
        handleOpenLocationHandoff(pending);
        return true;
      }
    } catch {
      // ignore outside Tauri
    }
    return false;
  }, [tauriEnv, handleOpenLocationHandoff]);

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
          initialWs = hydrateWorkspaceFromConfig(cfg?.explorer ?? null, '');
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

        // Register all listeners BEFORE querying current visibility / pending handoffs so
        // no early Win+E or open_location event can be lost in a startup registration gap.
        await register<ShellWindowState>('shell-window-state', (payload) => {
          if (payload?.label === 'explorer') {
            sawLiveVisEvent = true;
            setWinState(payload);
            visibleRef.current = payload.visible;
          }
        });

        await register<OpenLocationHandoff>('explorer-open-location', (payload) => {
          if (payload?.kind === 'open_location' && payload.path) {
            void consumePendingHandoff('explorer').catch(() => {});
            handleOpenLocationHandoff(payload);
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
        });

        await register<WindowVisibilityEvent>('window-visibility', (payload) => {
          if (!shouldApplyWindowVisibility('explorer', payload)) return;
          sawLiveVisEvent = true;
          visibleRef.current = payload.visible;
          setWinState((prev) => ({
            ...prev,
            visible: payload.visible,
            idleSuspended: !payload.visible,
          }));
          if (!payload.visible) {
            // Hidden-window idle suspension (AD-9 §5): cancel async timers, workers, & flush session
            globalGenRef.current += 1;
            lastWatchedKeyRef.current = '';
            activeSearchIdRef.current = null;
            activeShaReqIdRef.current = null;
            activeInspectorFolderReqIdRef.current = null;
            if (searchDebounceRef.current !== null) {
              window.clearTimeout(searchDebounceRef.current);
              searchDebounceRef.current = null;
            }
            if (mockSearchTimerRef.current !== null) {
              window.clearTimeout(mockSearchTimerRef.current);
              mockSearchTimerRef.current = null;
            }
            cancelAllThumbnailTimers();
            flushSessionSave();
            setCrumbDropdown(null);
            setMoreMenuPos(null);
            setFilterPopoverPos(null);
            setPathEditing(false);
            setSha256Computing(false);
            setInspectorFolderSizeComputing(false);
            setSubSearch((prev) => (prev.active ? { ...prev, active: false } : prev));
          } else {
            globalGenRef.current += 1;
            lastWatchedKeyRef.current = '';
            void (async () => {
              const recentHandoff =
                lastHandoffSigRef.current !== null &&
                Date.now() - lastHandoffSigRef.current.at < 350;
              const consumed = await checkPendingHandoff();
              if (!consumed && !recentHandoff) {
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
                  });
                }
              }
            })();
          }
        });

        if (!active) return;

        // Reconcile state immediately after listener registration
        const ws = await getShellWindowState('explorer').catch(() => null);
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
    window.addEventListener('beforeunload', onBeforeUnload);

    return () => {
      active = false;
      mountedRef.current = false;
      cancelAllThumbnailTimers();
      if (searchDebounceRef.current !== null) window.clearTimeout(searchDebounceRef.current);
      if (mockSearchTimerRef.current !== null) window.clearTimeout(mockSearchTimerRef.current);
      if (mockShaTimerRef.current !== null) window.clearTimeout(mockShaTimerRef.current);
      if (mockFolderTimerRef.current !== null) window.clearTimeout(mockFolderTimerRef.current);
      if (tauriEnv) {
        void explorerSetWatchedPaths([]).catch(() => {});
        void explorerCancelSearch().catch(() => {});
        void explorerCancelFolderSizes().catch(() => {});
        void fsCancelSha256().catch(() => {});
      }
      flushSessionSave();
      window.removeEventListener('beforeunload', onBeforeUnload);
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      for (const fn of unlisteners) fn();
    };
  }, [
    tauriEnv,
    checkPendingHandoff,
    handleOpenLocationHandoff,
    fetchListingForTab,
    cancelAllThumbnailTimers,
    flushSessionSave,
  ]);

  // Ensure active visible tab(s) always have loaded listings when switching tabs/sort/hidden/dual-pane
  const leftLoadKey = `${leftActiveTab.id}|${leftActiveTab.path}|${leftActiveTab.sortBy}|${leftActiveTab.sortDir}|${workspace.showHidden}`;
  const rightLoadKey = rightActiveTab
    ? `${rightActiveTab.id}|${rightActiveTab.path}|${rightActiveTab.sortBy}|${rightActiveTab.sortDir}|${workspace.showHidden}`
    : '';

  useEffect(() => {
    if (!hydrated || (tauriEnv && !winState.visible)) return;
    const prevListing = tabRecordsRef.current[leftActiveTab.id]?.listing ?? null;
    void fetchListingForTab('left', leftActiveTab.id, leftActiveTab.path, {
      sortBy: leftActiveTab.sortBy,
      sortDir: leftActiveTab.sortDir,
      showHidden: workspace.showHidden,
      silent: Boolean(
        prevListing &&
          normalizeLocationKey(prevListing.currentPath) ===
            normalizeLocationKey(leftActiveTab.path),
      ),
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [leftLoadKey, hydrated, tauriEnv, winState.visible]);

  useEffect(() => {
    if (!hydrated || !rightActiveTab || (tauriEnv && !winState.visible)) return;
    const prevListing = tabRecordsRef.current[rightActiveTab.id]?.listing ?? null;
    void fetchListingForTab('right', rightActiveTab.id, rightActiveTab.path, {
      sortBy: rightActiveTab.sortBy,
      sortDir: rightActiveTab.sortDir,
      showHidden: workspace.showHidden,
      silent: Boolean(
        prevListing &&
          normalizeLocationKey(prevListing.currentPath) ===
            normalizeLocationKey(rightActiveTab.path),
      ),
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
        if (isVirtualLocation(entry.path)) continue;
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
                failedThumbsRef.current.add(key);
              }
            }
            if (updated > 0) {
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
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
        if (isVirtualLocation(entry.path)) continue;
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
                failedThumbsRef.current.add(key);
              }
            }
            if (updated > 0) {
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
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
    if (!leftActiveTab.path) return;
    setMillerTrail((prev) => syncMillerTrailToPath(prev, leftActiveTab.path));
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
      const sid = `exp-search-${searchSeqRef.current}`;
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
      const reqId = `list:${folderSizeSeqRef.current}`;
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

    // Fetch 128px preview thumbnail for images/media in Tauri
    if (tauriEnv && singleInspectedEntry.hasPreview && !isVirtualLocation(targetPath)) {
      const tKey = makeThumbKey(singleInspectedEntry, 128);
      if (
        thumbLruRef.current.get(tKey) === undefined &&
        !inFlightThumbsRef.current.has(tKey) &&
        !failedThumbsRef.current.has(tKey)
      ) {
        inFlightThumbsRef.current.add(tKey);
        void getFileThumbnails([targetPath], 128)
          .then((batch) => {
            const uri = batch?.[targetPath];
            if (mountedRef.current && typeof uri === 'string' && uri.length > 0) {
              thumbLruRef.current.set(tKey, uri);
              setThumbMap(Object.fromEntries(thumbLruRef.current.entries()));
            } else {
              failedThumbsRef.current.add(tKey);
            }
          })
          .catch(() => {
            failedThumbsRef.current.add(tKey);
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
    ? (thumbMap[makeThumbKey(singleInspectedEntry, 128)] ??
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
      const reqId = `sha-${shaSeqRef.current}`;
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
      const reqId = `inspector:${folderSizeSeqRef.current}`;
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

  // Close popovers on outside click
  useEffect(() => {
    if (!crumbDropdown && !moreMenuPos && !filterPopoverPos) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target?.closest(
          '.exp-popover, .exp-crumb-chevron, [data-more-trigger="true"], [data-filter-trigger="true"]',
        )
      ) {
        return;
      }
      setCrumbDropdown(null);
      setMoreMenuPos(null);
      setFilterPopoverPos(null);
    };
    window.addEventListener('pointerdown', onPointerDown);
    return () => window.removeEventListener('pointerdown', onPointerDown);
  }, [crumbDropdown, moreMenuPos, filterPopoverPos]);

  // Auto-scroll breadcrumb strip to end on path change
  const millerDeepestPath = isMillerView && !isSubfolderSearchMode
    ? getMillerDeepestDir(millerTrail, leftActiveTab.path)
    : activeTab.path;
  useEffect(() => {
    if (crumbsRef.current && !pathEditing) {
      crumbsRef.current.scrollLeft = crumbsRef.current.scrollWidth;
    }
  }, [activeTab.path, millerDeepestPath, pathEditing]);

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
    if (filterRef.current.scope !== 'folder') {
      setFilter((prev) => (prev.scope === 'folder' ? prev : { ...prev, scope: 'folder' }));
    }
  }, [cancelActiveSubSearch, cancelActiveListFolderSizes]);

  // Navigation & actions
  const navigatePaneTab = useCallback(
    (pane: ExplorerPaneId, tabId: string, targetPath: string) => {
      const clean = targetPath.trim();
      if (!clean) return;
      pendingSelectByTabRef.current.delete(tabId);
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setPathEditing(false);
      cancelSearchAndFolderWorkForNav();
      if (pane === 'left') {
        setMillerTrail((prev) => syncMillerTrailToPath(prev, clean));
      }
      updateWorkspace((prev) => navigateTabInPane(prev, pane, tabId, clean));
    },
    [updateWorkspace, cancelSearchAndFolderWorkForNav],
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

  const handleGoBack = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    const nav = navigateHistoryBack(tab.history);
    if (!nav.path) return;
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    cancelSearchAndFolderWorkForNav();
    updateWorkspace((prev) =>
      navigateTabInPane(prev, pane, tab.id, nav.path!, { nextHistory: nav.state }),
    );
  }, [updateWorkspace, cancelSearchAndFolderWorkForNav]);

  const handleGoForward = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    const nav = navigateHistoryForward(tab.history);
    if (!nav.path) return;
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    cancelSearchAndFolderWorkForNav();
    updateWorkspace((prev) =>
      navigateTabInPane(prev, pane, tab.id, nav.path!, { nextHistory: nav.state }),
    );
  }, [updateWorkspace, cancelSearchAndFolderWorkForNav]);

  const handleGoUp = useCallback(() => {
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    if (!ws.dualPane && tab.viewMode === 'columns' && millerTrailRef.current.columnPaths.length > 1) {
      const parentCol =
        millerTrailRef.current.columnPaths[millerTrailRef.current.columnPaths.length - 2];
      if (parentCol) {
        setMillerTrail((prev) => syncMillerTrailToPath(prev, parentCol));
        return;
      }
    }
    const parent = tabRecordsRef.current[tab.id]?.listing?.parentPath;
    if (!parent) return;
    navigatePaneTab(pane, tab.id, parent);
  }, [navigatePaneTab]);

  const handleRefreshActive = useCallback(() => {
    failedThumbsRef.current.clear();
    const ws = workspaceRef.current;
    const pane = ws.dualPane ? ws.activePane : 'left';
    const tab = getActiveTab(ws, pane);
    void fetchListingForTab(pane, tab.id, tab.path, {
      sortBy: tab.sortBy,
      sortDir: tab.sortDir,
      showHidden: ws.showHidden,
    });
    if (!ws.dualPane && tab.viewMode === 'columns') {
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
  }, [fetchListingForTab, fetchMillerColumn]);

  const handleToggleMaximize = useCallback(async () => {
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, maximized: !prev.maximized }));
      return;
    }
    try {
      const next = await toggleMaximizeShellWindow('explorer');
      setWinState(next);
    } catch {
      // ignore
    }
  }, [tauriEnv]);

  const handleMinimize = useCallback(() => {
    if (!tauriEnv) return;
    void minimizeShellWindow('explorer').catch(() => {});
  }, [tauriEnv]);

  const handleHideWindow = useCallback(() => {
    flushSessionSave();
    cancelActiveSubSearch(false);
    cancelActiveSha256();
    cancelActiveInspectorFolderSize();
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    setPathEditing(false);
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, visible: false, idleSuspended: true }));
      return;
    }
    void hideShellWindow('explorer').catch(() => {});
  }, [
    tauriEnv,
    flushSessionSave,
    cancelActiveSubSearch,
    cancelActiveSha256,
    cancelActiveInspectorFolderSize,
  ]);

  const handleResizeStart = useCallback(
    (edge: ResizeEdge, event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || winState.maximized) return;
      event.preventDefault();
      event.stopPropagation();
      if (tauriEnv) {
        void startFramelessResize('explorer', edge).catch(() => {});
      }
    },
    [tauriEnv, winState.maximized],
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

  const handleCloseTabAction = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      const result = closeTab(workspaceRef.current, pane, tabId);
      if (result.shouldHideWindow) {
        handleHideWindow();
        return;
      }
      workspaceRef.current = result.state;
      setWorkspace(result.state);
      scheduleSessionSave();
    },
    [handleHideWindow, scheduleSessionSave],
  );

  const handleNewTabAction = useCallback(
    (pane: ExplorerPaneId, path?: string) => {
      const ws = workspaceRef.current;
      const seedPath = path ?? getActiveTab(ws, pane).path;
      updateWorkspace((prev) => openNewTab(prev, pane, seedPath, { activate: true }));
    },
    [updateWorkspace],
  );

  const handleActivateTabAction = useCallback(
    (pane: ExplorerPaneId, tabId: string) => {
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      setPathEditing(false);
      cancelSearchAndFolderWorkForNav();
      updateWorkspace((prev) => activateTab(prev, pane, tabId));
    },
    [updateWorkspace, cancelSearchAndFolderWorkForNav],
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
    setCrumbDropdown(null);
    setFilterPopoverPos(null);
    updateWorkspace((prev) => toggleDualPane(prev));
  }, [updateWorkspace]);

  const handleViewModeChange = useCallback(
    (nextMode: ExplorerStandaloneViewMode) => {
      setCrumbDropdown(null);
      setFilterPopoverPos(null);
      const ws = workspaceRef.current;
      const pane = ws.dualPane ? ws.activePane : 'left';
      const tab = getActiveTab(ws, pane);
      updateWorkspace((prev) => setTabViewMode(prev, pane, tab.id, nextMode));
    },
    [updateWorkspace],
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

  const handlePinCurrentFolder = useCallback(() => {
    const targetPath = getEffectiveCurrentPath();
    const targetLabel = deriveTabLabel(targetPath);
    if (isVirtualLocation(targetPath)) {
      showToast('Виртуальные разделы уже закреплены в боковой панели');
      return;
    }
    const alreadyPinned = workspaceRef.current.favorites.some(
      (f) => normalizeLocationKey(f.path) === normalizeLocationKey(targetPath),
    );
    if (alreadyPinned) {
      showToast(`«${targetLabel}» уже в избранном`);
      return;
    }
    updateWorkspace((prev) => ({
      ...prev,
      favorites: pinFavorite(prev.favorites, targetPath, targetLabel),
    }));
    showToast(`Закреплено в избранном: ${targetLabel}`);
  }, [getEffectiveCurrentPath, updateWorkspace, showToast]);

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
          sidebarMetaRef.current.quickRoots.find((r) => r.kind === 'home')?.path ?? 'C:\\';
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
    async (segmentPath: string, buttonEl: HTMLButtonElement) => {
      if (crumbDropdown?.segmentPath === segmentPath) {
        setCrumbDropdown(null);
        return;
      }
      const rect = buttonEl.getBoundingClientRect();
      const clampedLeft = Math.max(8, Math.min(rect.left, window.innerWidth - 260));
      const clampedTop = Math.min(rect.bottom + 4, window.innerHeight - 160);
      setMoreMenuPos(null);
      setCrumbDropdown({
        segmentPath,
        anchorLeft: clampedLeft,
        anchorTop: clampedTop,
        loading: true,
        items: [],
      });
      try {
        const items = tauriEnv
          ? await listSubfolders(segmentPath, workspaceRef.current.showHidden)
          : getMockSubfolders(segmentPath, workspaceRef.current.showHidden);
        setCrumbDropdown((prev) =>
          prev && prev.segmentPath === segmentPath ? { ...prev, loading: false, items } : prev,
        );
      } catch (err) {
        setCrumbDropdown(null);
        showToast(formatIpcError(err));
      }
    },
    [crumbDropdown?.segmentPath, tauriEnv, showToast],
  );

  // Editable path submit (`Ctrl+L` / `Alt+D`)
  const startPathEdit = useCallback(() => {
    setCrumbDropdown(null);
    setMoreMenuPos(null);
    setFilterPopoverPos(null);
    setPathDraft(getEffectiveCurrentPath());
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

  // Pointer-event drag-reorder for tabs (AD-9 §4) — StrictMode-pure with ref mirror & non-committing cancel
  const handleTabPointerDown = useCallback(
    (pane: ExplorerPaneId, tabId: string, e: React.PointerEvent<HTMLButtonElement>) => {
      if (e.button !== 0) return;
      if ((e.target as HTMLElement | null)?.closest('.exp-tab-close')) return;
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
    [],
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
      if (cur?.active && cur.overId && cur.overId !== cur.fromId) {
        updateWorkspace((ws) => ({
          ...ws,
          favorites: reorderFavorites(ws.favorites, cur.fromId, cur.overId!, cur.position),
        }));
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
      updateWorkspace((prev) => openNewTab(prev, pane, entry.path, { activate: false }));
      showToast(`Открыто в новой вкладке: ${entry.name}`);
    },
    [updateWorkspace, showToast],
  );

  const handleSortColumn = useCallback(
    (pane: ExplorerPaneId, tabId: string, field: ExplorerSortBy) => {
      updateWorkspace((prev) =>
        updateTabInPane(prev, pane, tabId, (tab) => {
          const nextDir: ExplorerSortDir =
            tab.sortBy === field
              ? tab.sortDir === 'asc'
                ? 'desc'
                : 'asc'
              : defaultSortDirForField(field);
          return { ...tab, sortBy: field, sortDir: nextDir };
        }),
      );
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

  const handleGridWheelZoom = useCallback(
    (deltaY: number) => {
      updateWorkspace((prev) => {
        const nextSize = stepGridTileSize(prev.gridTileSize, deltaY);
        if (nextSize === prev.gridTileSize) return prev;
        return { ...prev, gridTileSize: nextSize };
      });
    },
    [updateWorkspace],
  );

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
        void fetchListingForTab(pane, tabId, '', {
          sortBy: tab.sortBy,
          sortDir: tab.sortDir,
          showHidden: ws.showHidden,
        });
      }
    },
    [navigatePaneTab, updateWorkspace, fetchListingForTab, tauriEnv],
  );

  const handleConsumePendingScroll = useCallback((seq: number) => {
    setPendingScroll((prev) => (prev && prev.seq === seq ? null : prev));
  }, []);

  // Global keyboard & mouse XButton1/2 navigation inside Explorer window
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const editing = isEditableTarget(e.target);

      // Ctrl+F -> focus inline search input
      if (e.ctrlKey && !e.altKey && e.code === 'KeyF') {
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

      // Ctrl+L / Alt+D -> focus path bar
      if ((e.ctrlKey && e.code === 'KeyL') || (e.altKey && e.code === 'KeyD')) {
        e.preventDefault();
        startPathEdit();
        return;
      }

      if (e.key === 'Escape') {
        if (crumbDropdown || moreMenuPos || filterPopoverPos) {
          e.preventDefault();
          setCrumbDropdown(null);
          setMoreMenuPos(null);
          setFilterPopoverPos(null);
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
        const inMillerEsc = !wsEsc.dualPane && cur.viewMode === 'columns';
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

      if (editing) return;

      if (e.key === 'F3') {
        e.preventDefault();
        handleToggleDualPane();
        return;
      }

      if (e.key === 'F5' || (e.ctrlKey && !e.shiftKey && e.code === 'KeyR')) {
        e.preventDefault();
        handleRefreshActive();
        return;
      }

      if (e.ctrlKey && !e.shiftKey && e.code === 'KeyT') {
        e.preventDefault();
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        handleNewTabAction(pane);
        return;
      }

      if (e.ctrlKey && e.shiftKey && e.code === 'KeyT') {
        e.preventDefault();
        updateWorkspace((prev) => reopenLastClosedTab(prev));
        return;
      }

      if (e.ctrlKey && !e.shiftKey && e.code === 'KeyW') {
        e.preventDefault();
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        const tab = getActiveTab(ws, pane);
        handleCloseTabAction(pane, tab.id);
        return;
      }

      if (e.ctrlKey && e.key === 'Tab') {
        e.preventDefault();
        const ws = workspaceRef.current;
        const pane = ws.dualPane ? ws.activePane : 'left';
        cancelSearchAndFolderWorkForNav();
        updateWorkspace((prev) => cycleActiveTab(prev, pane, e.shiftKey ? -1 : 1));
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
        if (entries.length > 0 && !(tab.viewMode === 'columns' && !ws.dualPane)) {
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
        !wsCur.dualPane &&
        leftTabCur.viewMode === 'columns' &&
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
      }
    };

    const onMouseUp = (e: MouseEvent) => {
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
    crumbDropdown,
    moreMenuPos,
    filterPopoverPos,
    pathEditing,
    startPathEdit,
    updateWorkspace,
    handleHideWindow,
    handleToggleDualPane,
    handleRefreshActive,
    handleNewTabAction,
    handleCloseTabAction,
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
  ]);

  // Status bar summary
  const activeRawEntries = activeRecord.listing?.entries ?? [];
  const selectedSummary = useMemo(() => {
    if (isMillerView && !isSubfolderSearchMode) {
      if (millerFocusedEntry) {
        return millerFocusedEntry.isDir
          ? `Папка: ${millerFocusedEntry.name}`
          : `${millerFocusedEntry.name} · ${formatFileSize(millerFocusedEntry.sizeBytes, false)}`;
      }
      const deepKey = normalizeLocationKey(getMillerDeepestDir(millerTrail, leftActiveTab.path));
      const deepEntries = millerRecords[deepKey]?.listing?.entries ?? activeRawEntries;
      return formatCountRu(deepEntries.length);
    }
    if (activeTab.selectedPaths.length === 0) {
      if (isSubfolderSearchMode) {
        return `Найдено: ${formatCountRu(activeDisplayEntries.length)}`;
      }
      if (searchOrFilterActive && activeDisplayEntries.length !== activeRawEntries.length) {
        return `Показано: ${activeDisplayEntries.length} из ${activeRawEntries.length}`;
      }
      return formatCountRu(activeDisplayEntries.length);
    }
    const selSet = new Set(activeTab.selectedPaths);
    let totalBytes = 0;
    let fileCount = 0;
    for (const entry of activeDisplayEntries) {
      if (selSet.has(entry.path) && !entry.isDir) {
        totalBytes += entry.sizeBytes;
        fileCount += 1;
      }
    }
    const base = `Выбрано: ${activeTab.selectedPaths.length}`;
    return fileCount > 0 ? `${base} · ${formatFileSize(totalBytes, false)}` : base;
  }, [
    isMillerView,
    isSubfolderSearchMode,
    millerFocusedEntry,
    millerTrail,
    millerRecords,
    activeRawEntries,
    activeDisplayEntries,
    activeTab.selectedPaths,
    searchOrFilterActive,
  ]);

  const activeDrive = useMemo(() => {
    const key = normalizeLocationKey(activeTab.path);
    return sidebarMeta.drives.find((d) => key.startsWith(normalizeLocationKey(d.path))) ?? null;
  }, [sidebarMeta.drives, activeTab.path]);

  const activePathKey = normalizeLocationKey(activeTab.path);

  const activeBreadcrumbs = useMemo<BreadcrumbPart[]>(() => {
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

  // Keep the deepest/current breadcrumb segment visible when drilling into deep folders or Miller Columns
  useEffect(() => {
    const el = crumbsRef.current;
    if (!el || pathEditing) return;
    el.scrollLeft = el.scrollWidth;
  }, [activeBreadcrumbs, pathEditing]);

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
            className="exp-sidebar-brand"
            onMouseDown={handleDragWindowMouseDown}
            onDoubleClick={handleChromeDoubleClick}
          >
            {!workspace.sidebarCollapsed && (
              <div className="exp-brand-title-wrap">
                <div className="exp-brand-mark" aria-hidden="true">
                  <FolderSvg className="ic14" />
                </div>
                <span className="exp-brand-name">Explorer</span>
              </div>
            )}
            <button
              type="button"
              className="exp-mini-icon-btn"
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
          </div>

          <div className="exp-sidebar-body">
            {/* ИЗБРАННОЕ */}
            <div className="exp-nav-section">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-head">
                  <span className="exp-nav-group-label">Избранное</span>
                  <button
                    type="button"
                    className="exp-mini-icon-btn"
                    title="Закрепить текущую папку в избранном"
                    aria-label="Закрепить текущую папку"
                    onClick={handlePinCurrentFolder}
                  >
                    <PlusIcon className="ic12" />
                  </button>
                </div>
              )}

              <div className="exp-nav-list">
                {workspace.favorites.map((fav: ExplorerFavorite) => {
                  const isActive = activePathKey === normalizeLocationKey(fav.path);
                  const isDraggingThis = favDrag?.active && favDrag.fromId === fav.id;
                  const dragCls =
                    favDrag?.active && favDrag.overId === fav.id && favDrag.fromId !== fav.id
                      ? favDrag.position === 'after'
                        ? ' is-drag-after'
                        : ' is-drag-before'
                      : '';
                  return (
                    <div
                      key={fav.id}
                      className={`exp-sidebar-item-wrap exp-fav-row${isDraggingThis ? ' is-dragging' : ''}${dragCls}`}
                      data-fav-drop-id={fav.id}
                    >
                      <button
                        type="button"
                        className={`exp-sidebar-btn${isActive ? ' is-active' : ''}`}
                        title={fav.path}
                        onClick={() => navigateActiveTo(fav.path)}
                        onPointerDown={(e) => handleFavPointerDown(fav.id, e)}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            handleNewTabAction(activePaneId, fav.path);
                          }
                        }}
                      >
                        <FolderSvg className="ic14" />
                        {!workspace.sidebarCollapsed && (
                          <span className="exp-sidebar-label">{fav.label}</span>
                        )}
                      </button>
                      {!workspace.sidebarCollapsed && (
                        <button
                          type="button"
                          className="exp-fav-unpin"
                          title={`Открепить «${fav.label}»`}
                          aria-label={`Открепить ${fav.label}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            updateWorkspace((prev) => ({
                              ...prev,
                              favorites: unpinFavorite(prev.favorites, fav.id),
                            }));
                          }}
                        >
                          <CloseWindowIcon className="ic12" />
                        </button>
                      )}
                    </div>
                  );
                })}

                <button
                  type="button"
                  className={`exp-sidebar-btn${activePathKey === VIRTUAL_RECENT_URI ? ' is-active' : ''}`}
                  title="Недавние файлы"
                  onClick={() => navigateActiveTo(VIRTUAL_RECENT_URI)}
                >
                  <ClockRecentIcon className="ic14" />
                  {!workspace.sidebarCollapsed && (
                    <span className="exp-sidebar-label">Недавние</span>
                  )}
                </button>

                {sidebarMeta.quickRoots.map((root) => {
                  const isActive = activePathKey === normalizeLocationKey(root.path);
                  return (
                    <button
                      key={root.id}
                      type="button"
                      className={`exp-sidebar-btn${isActive ? ' is-active' : ''}`}
                      title={root.path}
                      onClick={() => navigateActiveTo(root.path)}
                      onMouseDown={(e) => {
                        if (e.button === 1) e.preventDefault();
                      }}
                      onAuxClick={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                          handleNewTabAction(activePaneId, root.path);
                        }
                      }}
                    >
                      {renderQuickRootGlyph(root.kind)}
                      {!workspace.sidebarCollapsed && (
                        <span className="exp-sidebar-label">{root.label}</span>
                      )}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* ДИСКИ */}
            <div className="exp-nav-section">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-label">Диски</div>
              )}
              <div className="exp-nav-list">
                {sidebarMeta.drives.map((drive) => {
                  const isActive = activePathKey === normalizeLocationKey(drive.path);
                  const { ratio, usedBytes, levelClass } = driveUsageStats(drive);
                  const removable = Boolean(drive.isRemovable);
                  return (
                    <div key={drive.path} className="exp-drive-row">
                      <button
                        type="button"
                        className={`exp-drive-btn${isActive ? ' is-active' : ''}${removable && !workspace.sidebarCollapsed ? ' has-eject' : ''}`}
                        title={`${drive.letter} ${drive.label} — свободно ${formatGigabytes(drive.freeBytes)} из ${formatGigabytes(drive.totalBytes)}`}
                        onClick={() => navigateActiveTo(drive.path)}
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
                                {formatGigabytes(usedBytes)} / {formatGigabytes(drive.totalBytes)}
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

            {/* СИСТЕМА (Корзина & Сеть) */}
            <div className="exp-sidebar-bottom">
              {!workspace.sidebarCollapsed && (
                <div className="exp-nav-group-label">Система</div>
              )}
              <div className="exp-nav-list">
                <button
                  type="button"
                  className={`exp-sidebar-btn${activePathKey === VIRTUAL_TRASH_URI ? ' is-active' : ''}`}
                  title="Корзина"
                  onClick={() => navigateActiveTo(VIRTUAL_TRASH_URI)}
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
            {!workspace.dualPane ? (
              <div className="exp-tab-list" role="tablist" aria-label="Вкладки проводника">
                {workspace.left.tabs.map((tab) => {
                  const isTabActive = tab.id === leftActiveTab.id;
                  const isDraggingThis =
                    tabDrag?.active && tabDrag.pane === 'left' && tabDrag.fromId === tab.id;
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
                      className={`exp-tab-wrap${isDraggingThis ? ' is-dragging' : ''}${dragCls}`}
                      data-tab-drop-pane="left"
                      data-tab-drop-id={tab.id}
                    >
                      <button
                        type="button"
                        role="tab"
                        aria-selected={isTabActive}
                        className={`exp-tab${isTabActive ? ' is-active' : ''}`}
                        title={tab.path}
                        onClick={() => handleActivateTabAction('left', tab.id)}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            handleCloseTabAction('left', tab.id);
                          }
                        }}
                        onPointerDown={(e) => handleTabPointerDown('left', tab.id, e)}
                      >
                        <span className="exp-tab-title">{tab.label}</span>
                        <span
                          role="button"
                          tabIndex={-1}
                          className="exp-tab-close"
                          aria-label={`Закрыть вкладку ${tab.label}`}
                          title="Закрыть вкладку (Ctrl+W)"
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
                <button
                  type="button"
                  className="exp-icon-btn"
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
                  if (moreMenuPos) {
                    setMoreMenuPos(null);
                    return;
                  }
                  const rect = moreBtnRef.current?.getBoundingClientRect();
                  setMoreMenuPos({
                    left: Math.max(8, (rect?.right ?? window.innerWidth - 16) - 268),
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
                title="Обновить (F5)"
                aria-label="Обновить"
                onClick={handleRefreshActive}
              >
                <RefreshIcon className="ic14" />
              </button>

              <div className="exp-crumbs-wrap">
                {pathEditing ? (
                  <input
                    ref={pathInputRef}
                    type="text"
                    className="exp-path-edit"
                    aria-label="Путь к папке"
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
                  <div
                    ref={crumbsRef}
                    className="exp-crumbs"
                    role="navigation"
                    aria-label="Текущий путь"
                    onClick={(e) => {
                      if (e.target === e.currentTarget) {
                        startPathEdit();
                      }
                    }}
                  >
                    {activeBreadcrumbs.map((seg, idx) => {
                      const isLast = idx === activeBreadcrumbs.length - 1;
                      const isVirtual = isVirtualLocation(seg.path);
                      const isOpen = crumbDropdown?.segmentPath === seg.path;
                      return (
                        <span
                          key={seg.path}
                          className={`exp-crumb-unit${isLast ? ' is-current' : ''}`}
                        >
                          <button
                            type="button"
                            className={`exp-crumb-btn${isLast ? ' is-current' : ''}`}
                            title={seg.path}
                            onClick={() => navigateActiveTo(seg.path)}
                          >
                            {seg.name}
                          </button>
                          {!isVirtual && (
                            <button
                              type="button"
                              className={`exp-crumb-chevron${isOpen ? ' is-open' : ''}`}
                              title={`Подпапки «${seg.name}»`}
                              aria-label={`Показать подпапки ${seg.name}`}
                              aria-expanded={isOpen}
                              onClick={(e) => void handleToggleCrumbDropdown(seg.path, e.currentTarget)}
                            >
                              <ChevronRightIcon className="ic12" />
                            </button>
                          )}
                        </span>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>

            <div className="exp-topbar-right">
              <div className="exp-search-wrap">
                <div
                  className={`exp-search-box${searchOrFilterActive || filter.scope === 'subfolders' ? ' is-filtered' : ''}`}
                >
                  <span className="exp-search-icon" aria-hidden="true">
                    <SearchIcon className="ic13" />
                  </span>
                  <input
                    ref={searchInputRef}
                    type="text"
                    className="exp-search-input"
                    aria-label="Поиск файлов"
                    placeholder="Поиск… (Ctrl+F)"
                    value={filter.query}
                    onChange={(e) => {
                      const nextQuery = e.target.value;
                      setFilter((prev) => ({ ...prev, query: nextQuery }));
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
                    onClick={() => {
                      setCrumbDropdown(null);
                      setMoreMenuPos(null);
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

              <SegmentedControl
                compact
                className="exp-seg-view"
                ariaLabel="Режим отображения файлов"
                options={VIEW_MODE_OPTIONS}
                value={activeTab.viewMode}
                onChange={handleViewModeChange}
              />

              <button
                type="button"
                className={`exp-btn-subtle${workspace.dualPane ? ' is-active' : ''}`}
                aria-pressed={workspace.dualPane}
                title="Двухпанельный режим (F3)"
                onClick={handleToggleDualPane}
              >
                <DualPaneGlyph />
                <span className="exp-btn-label-collapsible">2 панели</span>
                <span className="exp-kbd-chip exp-topbar-kbd">F3</span>
              </button>

              <button
                type="button"
                className={`exp-btn-subtle${workspace.inspectorOpen ? ' is-active' : ''}`}
                aria-pressed={workspace.inspectorOpen}
                title="Боковая панель инспектора файлов"
                onClick={handleToggleInspector}
              >
                <InspectorPanelGlyph />
                <span className="exp-btn-label-collapsible">Инспектор</span>
              </button>
            </div>
          </header>

          {/* Panes / Miller Columns Workspace + Collapsible 292px File Inspector */}
          <div className="exp-work-body">
            {isMillerView && !isSubfolderSearchMode ? (
              <MillerColumnsView
                trail={millerTrail}
                columnRecords={filteredMillerRecords}
                rowHeight={rowHeight}
                thumbMap={thumbMap}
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
                onOpenEntry={handleOpenInspectedEntry}
                onFocusColumn={handleMillerFocusColumn}
                onRetryColumn={handleMillerRetryColumn}
                onComputeSha256={handleComputeSha256}
                onCancelSha256={cancelActiveSha256}
                onCopyText={handleCopyText}
                onComputeFolderSize={handleComputeInspectorFolderSize}
                onCancelFolderSize={cancelActiveInspectorFolderSize}
                onVisibleEntriesChange={handleMillerVisibleEntries}
                searchActive={searchOrFilterActive}
                filteredColIndex={millerFilterColIndex}
                onResetSearch={handleResetSearch}
                onSearchSubfolders={handleSearchSubfolders}
              />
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
                      tabRecords[leftActiveTab.id] ?? { listing: null, loading: true, error: null }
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
                    thumbMap={thumbMap}
                    folderSizeMap={folderSizeMap}
                    showFolderSizes={workspace.showFolderSizes}
                    pendingScrollTarget={pendingScroll}
                    tabDrag={tabDrag}
                    onActivatePane={handleActivatePaneAction}
                    onActivateTab={handleActivateTabAction}
                    onCloseTab={handleCloseTabAction}
                    onNewTab={(p) => handleNewTabAction(p)}
                    onTabPointerDown={handleTabPointerDown}
                    onSelectEntry={handleSelectEntry}
                    onOpenEntry={handleOpenEntry}
                    onMiddleOpenFolder={handleMiddleOpenFolder}
                    onSortColumn={handleSortColumn}
                    onScrollChange={handleScrollChange}
                    onGridWheelZoom={handleGridWheelZoom}
                    onRetryLoad={handleRetryLoad}
                    onGoUpOrHome={handleGoUpOrHome}
                    onResetSearch={handleResetSearch}
                    onSearchSubfolders={handleSearchSubfolders}
                    onCancelSubSearch={handleCancelSubSearch}
                    onVisibleEntriesChange={handleVisibleEntriesChange}
                    onConsumePendingScroll={handleConsumePendingScroll}
                  />

                  {workspace.dualPane && rightActiveTab && (
                    <ExplorerPaneSurface
                      paneId="right"
                      isDual={true}
                      isActivePane={activePaneId === 'right'}
                      paneTabs={workspace.right.tabs}
                      activeTab={rightActiveTab}
                      tabRecord={
                        tabRecords[rightActiveTab.id] ?? { listing: null, loading: true, error: null }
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
                      thumbMap={thumbMap}
                      folderSizeMap={folderSizeMap}
                      showFolderSizes={workspace.showFolderSizes}
                      pendingScrollTarget={pendingScroll}
                      tabDrag={tabDrag}
                      onActivatePane={handleActivatePaneAction}
                      onActivateTab={handleActivateTabAction}
                      onCloseTab={handleCloseTabAction}
                      onNewTab={(p) => handleNewTabAction(p)}
                      onTabPointerDown={handleTabPointerDown}
                      onSelectEntry={handleSelectEntry}
                      onOpenEntry={handleOpenEntry}
                      onMiddleOpenFolder={handleMiddleOpenFolder}
                      onSortColumn={handleSortColumn}
                      onScrollChange={handleScrollChange}
                      onGridWheelZoom={handleGridWheelZoom}
                      onRetryLoad={handleRetryLoad}
                      onGoUpOrHome={handleGoUpOrHome}
                      onResetSearch={handleResetSearch}
                      onSearchSubfolders={handleSearchSubfolders}
                      onCancelSubSearch={handleCancelSubSearch}
                      onVisibleEntriesChange={handleVisibleEntriesChange}
                      onConsumePendingScroll={handleConsumePendingScroll}
                    />
                  )}
                </div>

                {workspace.inspectorOpen && (
                  <FileInspector
                    variant="sidebar"
                    selectedEntries={inspectorSelectedEntries}
                    currentFolderPath={activeTab.path}
                    details={inspectorDetails}
                    detailsLoading={inspectorLoading}
                    detailsError={inspectorError}
                    previewThumbUri={inspectorThumbUri}
                    sha256={sha256Result}
                    sha256Computing={sha256Computing}
                    sha256Error={sha256Error}
                    folderSize={inspectorFolderSize}
                    folderSizeComputing={inspectorFolderSizeComputing}
                    onComputeSha256={handleComputeSha256}
                    onCancelSha256={cancelActiveSha256}
                    onCopyText={handleCopyText}
                    onComputeFolderSize={handleComputeInspectorFolderSize}
                    onCancelFolderSize={cancelActiveInspectorFolderSize}
                    onOpenEntry={handleOpenInspectedEntry}
                    onClose={() =>
                      updateWorkspace((prev) => ({ ...prev, inspectorOpen: false }))
                    }
                  />
                )}
              </>
            )}
          </div>

          {/* Clean Status Footer */}
          <footer className="exp-status-footer">
            <div className="exp-status-left">
              <span>{selectedSummary}</span>
              {workspace.showHidden && <span>· Скрытые показаны</span>}
              {workspace.showFolderSizes && <span>· Размеры папок</span>}
            </div>
            <div className="exp-status-right exp-mono">
              {activeTab.viewMode === 'grid' && <span>{workspace.gridTileSize}px</span>}
              {activeDrive && activeDrive.totalBytes > 0 && (
                <span>
                  Свободно {formatGigabytes(activeDrive.freeBytes)} из{' '}
                  {formatGigabytes(activeDrive.totalBytes)}
                </span>
              )}
            </div>
          </footer>
        </div>
      </div>

      {/* Search Filter Funnel Popover */}
      {filterPopoverPos && (
        <SearchFilterPopover
          anchorLeft={filterPopoverPos.left}
          anchorTop={filterPopoverPos.top}
          filter={filter}
          isVirtualRoot={isVirtualLocation(activeSubSearchRootPath)}
          onChange={setFilter}
          onReset={handleResetSearch}
        />
      )}

      {/* Breadcrumb Per-Segment Subfolder Dropdown Popover */}
      {crumbDropdown && (
        <div
          className="exp-popover"
          role="menu"
          aria-label="Подпапки сегмента пути"
          style={{ left: `${crumbDropdown.anchorLeft}px`, top: `${crumbDropdown.anchorTop}px` }}
        >
          {crumbDropdown.loading ? (
            <div className="exp-popover-empty">Загрузка папок…</div>
          ) : crumbDropdown.items.length === 0 ? (
            <div className="exp-popover-empty">Вложенных папок нет</div>
          ) : (
            crumbDropdown.items.map((sub) => (
              <button
                key={sub.path}
                type="button"
                role="menuitem"
                className="exp-popover-item"
                title={sub.path}
                onClick={() => navigateActiveTo(sub.path)}
              >
                <span className="exp-popover-item-left">
                  <FolderSvg className="ic14" />
                  <span className="exp-popover-item-label">{sub.name}</span>
                </span>
              </button>
            ))
          )}
        </div>
      )}

      {/* ⋯ Overflow Popover Menu */}
      {moreMenuPos && (
        <div
          className="exp-popover"
          role="menu"
          aria-label="Дополнительные параметры Проводника"
          style={{ left: `${moreMenuPos.left}px`, top: `${moreMenuPos.top}px`, width: '268px' }}
        >
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={workspace.showHidden}
            className="exp-popover-item"
            onClick={handleToggleHidden}
          >
            <span className="exp-popover-item-left">
              {workspace.showHidden ? <CheckIcon className="ic14" /> : <EyeIcon className="ic14" />}
              <span className="exp-popover-item-label">Показывать скрытые файлы</span>
            </span>
            <span className="exp-kbd-chip">Ctrl+H</span>
          </button>

          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={workspace.showFolderSizes}
            className="exp-popover-item"
            onClick={handleToggleFolderSizes}
          >
            <span className="exp-popover-item-left">
              {workspace.showFolderSizes ? <CheckIcon className="ic14" /> : <FolderSizeGlyph />}
              <span className="exp-popover-item-label">Показывать размер папок</span>
            </span>
          </button>

          <button
            type="button"
            role="menuitem"
            className="exp-popover-item"
            onClick={handleOpenStyleStudio}
          >
            <span className="exp-popover-item-left">
              <PaletteIcon className="ic14" />
              <span className="exp-popover-item-label">Студия стиля</span>
            </span>
          </button>

          <div className="exp-popover-sep" role="separator" />

          <button
            type="button"
            role="menuitem"
            className="exp-popover-item"
            onClick={handleOpenInNativeExplorer}
          >
            <span className="exp-popover-item-left">
              <ExternalWindowIcon className="ic14" />
              <span className="exp-popover-item-label">
                Открыть в штатном Проводнике Windows
              </span>
            </span>
          </button>
        </div>
      )}

      {toastMsg && (
        <div className="exp-toast" role="status" aria-live="polite">
          {toastMsg}
        </div>
      )}
    </div>
  );
};
