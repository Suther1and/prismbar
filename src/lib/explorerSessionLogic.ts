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
  ExplorerFavorite,
  ExplorerPaneSession,
  ExplorerSearchFilter,
  ExplorerSearchMatch,
  ExplorerSessionConfig,
  ExplorerSessionPatch,
  ExplorerTabSession,
  FolderSizeUpdate,
  ItemInspectorDetails,
  Sha256Result,
} from './ipc';

export const VIRTUAL_RECENT_URI = 'explorer://recent';
export const VIRTUAL_TRASH_URI = 'explorer://trash';
export const VIRTUAL_NETWORK_URI = 'explorer://network';

export const GRID_TILE_MIN_PX = 92;
export const GRID_TILE_MAX_PX = 156;
export const GRID_TILE_DEFAULT_PX = 124;
export const GRID_TILE_STEP_PX = 8;
export const MAX_CLOSED_TAB_STACK = 24;
export const MAX_TABS_PER_PANE = 64;
export const MAX_FAVORITES = 64;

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
  inspectorOpen: boolean;
  showFolderSizes: boolean;
  favorites: ExplorerFavorite[];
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
}

let tabIdCounter = 1;

function nextId(prefix: string): string {
  tabIdCounter += 1;
  return `${prefix}-${Date.now().toString(36)}-${tabIdCounter.toString(36)}`;
}

export function isVirtualLocation(path: string | null | undefined): boolean {
  if (!path) return false;
  return path.trim().toLowerCase().startsWith('explorer://');
}

export function normalizeLocationKey(path: string | null | undefined): string {
  const trimmed = path?.trim() ?? '';
  if (!trimmed) return '';
  if (isVirtualLocation(trimmed)) {
    return trimmed.toLowerCase().replace(/\/+$/, '');
  }
  return normalizeHistoryPath(trimmed);
}

export function deriveTabLabel(path: string): string {
  const trimmed = path.trim();
  const low = trimmed.toLowerCase().replace(/\/+$/, '');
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

export function createExplorerTab(
  path: string,
  opts?: Partial<Pick<ExplorerTabState, 'id' | 'viewMode' | 'sortBy' | 'sortDir'>>,
): ExplorerTabState {
  const cleanPath = path.trim();
  return {
    id: opts?.id?.trim() || nextId('tab'),
    path: cleanPath,
    label: deriveTabLabel(cleanPath),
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
      createExplorerTab(cleanPath, {
        id,
        viewMode: sanitizeViewMode(raw.viewMode),
        sortBy: sanitizeSortBy(raw.sortBy),
        sortDir: sanitizeSortDir(raw.sortDir),
      }),
    );
    if (tabs.length >= MAX_TABS_PER_PANE) break;
  }

  if (tabs.length === 0 && ensureAtLeastOne) {
    tabs.push(createExplorerTab(fallbackPath));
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
  const left = hydratePane(configSession?.leftPane, fallbackPath, true);
  const right = hydratePane(
    configSession?.rightPane,
    left.tabs[0]?.path ?? fallbackPath,
    dualPane,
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
    favorites.push({
      id,
      label: raw.label?.trim() || deriveTabLabel(cleanPath),
      path: cleanPath,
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
    inspectorOpen: Boolean(configSession?.inspectorOpen),
    showFolderSizes: Boolean(configSession?.showFolderSizes),
    favorites,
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

export function serializeWorkspaceToPatch(state: ExplorerWorkspaceState): ExplorerSessionPatch {
  return {
    leftPane: serializePane(state.left),
    rightPane: serializePane(state.right),
    dualPane: state.dualPane,
    activePane: state.dualPane ? state.activePane : 'left',
    sidebarCollapsed: state.sidebarCollapsed,
    showHidden: state.showHidden,
    gridTileSize: clampGridTileSize(state.gridTileSize),
    inspectorOpen: state.inspectorOpen,
    showFolderSizes: state.showFolderSizes,
    favorites: state.favorites.slice(0, MAX_FAVORITES).map((f) => ({
      id: f.id,
      label: f.label,
      path: f.path,
    })),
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
  const newTab = createExplorerTab(path, {
    viewMode: sourceTab?.viewMode ?? 'list',
    sortBy: sourceTab?.sortBy ?? 'name',
    sortDir: sourceTab?.sortDir ?? 'asc',
  });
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
    const rightTab = createExplorerTab(seedPath, {
      viewMode: activeLeft.viewMode === 'grid' ? 'grid' : 'list',
      sortBy: activeLeft.sortBy,
      sortDir: activeLeft.sortDir,
    });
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
      label: deriveTabLabel(clean),
      history,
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
  const targetKey = normalizeLocationKey(cleanDir);
  const panesToSearch: ExplorerPaneId[] = state.dualPane
    ? [state.activePane, state.activePane === 'left' ? 'right' : 'left']
    : ['left'];

  for (const paneId of panesToSearch) {
    const pane = getPaneState(state, paneId);
    const match = pane.tabs.find((t) => normalizeLocationKey(t.path) === targetKey);
    if (match) {
      const nextSel = cleanSelect ? [cleanSelect] : match.selectedPaths;
      const nextState = updateTabInPane(
        activateTab(state, paneId, match.id),
        paneId,
        match.id,
        (t) => ({
          ...t,
          path: cleanDir,
          label: deriveTabLabel(cleanDir),
          selectedPaths: nextSel,
          anchorPath: cleanSelect ?? t.anchorPath,
        }),
      );
      return {
        state: nextState,
        pane: paneId,
        tabId: match.id,
        selectPath: cleanSelect,
        reusedTab: true,
      };
    }
  }

  const targetPaneId: ExplorerPaneId = state.dualPane ? state.activePane : 'left';
  const opened = openNewTab(state, targetPaneId, cleanDir, {
    activate: true,
    inheritFromActive: true,
  });
  const activeNew = getActiveTab(opened, targetPaneId);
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
  };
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

export function pinFavorite(
  favorites: readonly ExplorerFavorite[],
  path: string,
  label?: string,
): ExplorerFavorite[] {
  const cleanPath = path.trim();
  if (!cleanPath || favorites.length >= MAX_FAVORITES) return [...favorites];
  const key = normalizeLocationKey(cleanPath);
  if (!key || favorites.some((f) => normalizeLocationKey(f.path) === key)) {
    return [...favorites];
  }
  return [
    ...favorites,
    {
      id: nextId('fav'),
      label: label?.trim() || deriveTabLabel(cleanPath),
      path: cleanPath,
    },
  ];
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

// ======================= DETERMINISTIC BROWSER-PREVIEW MOCK FS =======================

const MOCK_NOW_MS = new Date(2026, 10, 24, 21, 30, 0).getTime();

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
    mkMockEntry('D:\\Projects\\PrismBar', 'PrismBar-2.0-spec.pdf', { category: 'document', extension: 'pdf', sizeBytes: 2_614_000, hasPreview: true, modifiedMs: MOCK_NOW_MS - 95_000_000 }),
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
    mkMockEntry('C:\\Users\\Artyom\\Downloads', 'report-q4.pdf', { category: 'document', extension: 'pdf', sizeBytes: 1_240_500, hasPreview: true, modifiedMs: MOCK_NOW_MS - 86_400_000 }),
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
  'c:\\users\\artyom': [
    mkMockEntry('C:\\Users\\Artyom', 'Desktop', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Downloads', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Documents', { isDir: true }),
    mkMockEntry('C:\\Users\\Artyom', 'Pictures', { isDir: true }),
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

export function getMockDirectoryListing(
  path: string,
  opts?: { sortBy?: ExplorerSortBy; sortDir?: ExplorerSortDir; showHidden?: boolean },
): DirectoryListing {
  const raw = path.trim() || MOCK_DEFAULT_PATH;
  const key = normalizeLocationKey(raw);
  const sortBy = opts?.sortBy ?? 'name';
  const sortDir = opts?.sortDir ?? 'asc';
  const showHidden = opts?.showHidden ?? false;

  if (key === VIRTUAL_RECENT_URI) {
    const entries = sortMockEntries(
      [
        MOCK_FOLDERS['d:\\projects\\prismbar'][4],
        MOCK_FOLDERS['d:\\projects\\prismbar'][5],
        MOCK_FOLDERS['c:\\users\\artyom\\downloads'][2],
        MOCK_FOLDERS['d:\\projects\\prismbar'][9],
      ],
      sortBy,
      sortDir,
    );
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
    const entries = sortMockEntries(
      [
        mkMockEntry('C:\\$Recycle.Bin', 'old-draft.md', { category: 'document', extension: 'md', sizeBytes: 12_400 }),
        mkMockEntry('C:\\$Recycle.Bin', 'temp-capture.png', { category: 'image', extension: 'png', sizeBytes: 840_200, hasPreview: true }),
      ],
      sortBy,
      sortDir,
    );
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

  const found = MOCK_FOLDERS[key];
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

export function getMockSubfolders(path: string, showHidden = false): BreadcrumbPart[] {
  if (isVirtualLocation(path)) return [];
  const listing = getMockDirectoryListing(path, { sortBy: 'name', sortDir: 'asc', showHidden });
  return listing.entries
    .filter((e) => e.isDir)
    .map((e) => ({ name: e.name, path: e.path }));
}

const MOCK_TEXT_SNIPPETS: Record<string, string> = {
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
  for (const list of Object.values(MOCK_FOLDERS)) {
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
  const stack = [key];
  const visited = new Set<string>();
  while (stack.length > 0) {
    const cur = stack.pop()!;
    if (visited.has(cur)) continue;
    visited.add(cur);
    const entries =
      cur === normalizeLocationKey(MOCK_STRESS_10K_PATH)
        ? getMockStress10kEntries()
        : (MOCK_FOLDERS[cur] ?? []);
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

  if (!entry) {
    const children = MOCK_FOLDERS[key];
    if (children) {
      return {
        name: deriveTabLabel(path),
        path,
        parentPath,
        isDir: true,
        isHidden: false,
        isReadonly: false,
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
        : (MOCK_FOLDERS[key] ?? []);
    return {
      name: entry.name,
      path: entry.path,
      parentPath,
      isDir: true,
      isHidden: entry.isHidden,
      isReadonly: false,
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
    (entry.category === 'code' || entry.extension === 'md' || entry.extension === 'txt'
      ? `// ${entry.name}\n// Architectural Obsidian preview snippet\nexport const modulePath = "${entry.path.replace(/\\/g, '\\\\')}";\n`
      : null);
  const isBinary = snippet === null;

  return {
    name: entry.name,
    path: entry.path,
    parentPath,
    isDir: false,
    isHidden: entry.isHidden,
    isReadonly: false,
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
        : (MOCK_FOLDERS[dirKey] ?? []);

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
