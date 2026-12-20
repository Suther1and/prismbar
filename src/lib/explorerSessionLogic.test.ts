/// <reference types="vite/client" />
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import mainSrc from '../main.tsx?raw';
import { computeVirtualGridRange, computeVirtualListRange } from './fileExplorerLogic';
import {
  clampListZoomPct,
  consumeZoomWheel,
  stepListZoomPct,
  activateTab,
  activateTabByIndex,
  addTagDef,
  applyOpenLocationHandoff,
  applySelectionClick,
  buildExplorerListGridTemplate,
  buildTagCountsMap,
  clampGridTileSize,
  closeOtherTabs,
  closeTab,
  closeTabsToLeft,
  closeTabsToRight,
  computeFolderFrecencyScore,
  computeGridRowHeightForTileSize,
  createExplorerTab,
  cycleActiveTab,
  DEFAULT_EXPLORER_COL_WIDTHS,
  DEFAULT_EXPLORER_TAGS,
  deleteTagDef,
  deriveTabLabel,
  dismissVisitedFolder,
  duplicateTab,
  evaluateExplorerHandoffTx,
  getActiveTab,
  getMockDirectoryListing,
  getMockRecentFiles,
  getMockSubfolders,
  getMockTaggedDirectoryListing,
  getMockVisitedFolders,
  getSmartFolderSuggestions,
  getTagIdFromLocation,
  GRID_TILE_DEFAULT_PX,
  GRID_TILE_MAX_PX,
  GRID_TILE_MIN_PX,
  hydrateWorkspaceFromConfig,
  isNewTabLocation,
  isTagLocation,
  isVirtualLocation,
  makeTagLocation,
  MOCK_DEFAULT_PATH,
  MOCK_EMPTY_PATH,
  MOCK_STRESS_10K_PATH,
  navigateTabInPane,
  normalizeExplorerColWidths,
  openNewTab,
  pinFavorite,
  pinFavoritesAt,
  recordFolderVisit,
  removeFileTagsForPaths,
  reopenLastClosedTab,
  reorderFavorites,
  reorderTabs,
  resetWorkspaceTabsOnClose,
  resizeExplorerColumn,
  resolveExplorerTabDisplay,
  resolveFolderSortPref,
  resolveFolderTagColor,
  resolvePendingSelectAfterHandoff,
  restoreDefaultFavorites,
  rewriteFileTagsForRenames,
  seedUnifiedFavorites,
  serializeWorkspaceToPatch,
  setTabSortAndPersist,
  setTabViewMode,
  stepGridTileSize,
  switchActivePane,
  toggleDualPane,
  toggleTagForPaths,
  unpinFavorite,
  updateFavoriteStyle,
  updateTagDef,
  VIRTUAL_NEWTAB_URI,
  VIRTUAL_NETWORK_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
  type ExplorerTabIconKind,
} from './explorerSessionLogic';
import { RESIZE_HANDLES } from './shellHostLogic';
import { ExplorerNewTabHub } from '../components/explorer/ExplorerNewTabHub';
import { ExplorerView } from '../components/explorer/ExplorerView';
import {
  formatGridExtensionBadge,
  renderExplorerTabIcon,
  renderFileCategoryIcon,
  resolveFileIconKind,
} from '../components/explorer/explorerIcons';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

describe('Obsidian Explorer session state engine (Story 2.1)', () => {
  it('hydrates and serializes multi-pane tabs, favorites, and clamped gridTileSize cleanly', () => {
    const ws = hydrateWorkspaceFromConfig(
      {
        leftPane: {
          tabs: [
            { id: 'l1', path: 'D:\\Projects\\PrismBar', viewMode: 'list', sortBy: 'name', sortDir: 'asc' },
            { id: 'l2', path: 'C:\\Users\\Artyom\\Downloads', viewMode: 'grid', sortBy: 'date', sortDir: 'desc' },
          ],
          activeTabId: 'l2',
        },
        rightPane: {
          tabs: [
            { id: 'r1', path: 'D:\\Archive', viewMode: 'list', sortBy: 'size', sortDir: 'desc' },
          ],
          activeTabId: 'r1',
        },
        dualPane: true,
        activePane: 'right',
        sidebarCollapsed: true,
        showHidden: true,
        gridTileSize: 999,
        favorites: [
          { id: 'f1', label: 'PrismBar', path: 'D:\\Projects\\PrismBar' },
          { id: 'f2', label: 'Dup', path: 'd:/projects/prismbar/' },
          { id: 'f3', label: 'Архив', path: 'D:\\Archive' },
        ],
      },
      MOCK_DEFAULT_PATH,
    );

    expect(ws.dualPane).toBe(true);
    expect(ws.activePane).toBe('right');
    expect(ws.sidebarCollapsed).toBe(true);
    expect(ws.showHidden).toBe(true);
    expect(ws.gridTileSize).toBe(GRID_TILE_MAX_PX);
    expect(ws.left.tabs).toHaveLength(2);
    expect(ws.left.activeTabId).toBe('l2');
    expect(ws.right.tabs).toHaveLength(1);
    expect(ws.favorites).toHaveLength(2);
    expect(ws.favorites.map((f) => f.label)).toEqual(['PrismBar', 'Архив']);

    const patch = serializeWorkspaceToPatch(ws);
    expect(patch.dualPane).toBe(true);
    expect(patch.activePane).toBe('right');
    expect(patch.gridTileSize).toBe(GRID_TILE_MAX_PX);
    expect(patch.leftPane?.tabs).toHaveLength(2);
    expect(patch.rightPane?.tabs).toHaveLength(1);
    expect(patch.favorites).toHaveLength(2);

    // First-run Tauri hydration preserves empty defaultPath '' so Rust list_directory("") resolves real Home
    const firstRunTauri = hydrateWorkspaceFromConfig(null, '');
    expect(firstRunTauri.left.tabs).toHaveLength(1);
    expect(firstRunTauri.left.tabs[0].path).toBe('');
    expect(firstRunTauri.left.tabs[0].path).not.toBe(MOCK_DEFAULT_PATH);
    expect(createExplorerTab('').path).toBe('');
  });

  it('handles full tab lifecycle: Ctrl+T open, Ctrl+Tab cycle, Pointer reorder, Ctrl+W close, Ctrl+Shift+T reopen', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    expect(ws.left.tabs).toHaveLength(1);
    const firstId = ws.left.tabs[0].id;

    // Ctrl+T opens second & third tabs inheriting view/sort
    ws = openNewTab(ws, 'left', 'C:\\Users\\Artyom\\Downloads');
    const secondId = ws.left.activeTabId;
    ws = openNewTab(ws, 'left', 'D:\\Archive');
    const thirdId = ws.left.activeTabId;
    expect(ws.left.tabs.map((t) => t.id)).toEqual([firstId, secondId, thirdId]);

    // Ctrl+Tab cycles forward and Ctrl+Shift+Tab cycles backward with wrap-around
    ws = cycleActiveTab(ws, 'left', 1);
    expect(ws.left.activeTabId).toBe(firstId);
    ws = cycleActiveTab(ws, 'left', -1);
    expect(ws.left.activeTabId).toBe(thirdId);

    // Pointer-drag reorder moves third tab before first
    ws = reorderTabs(ws, 'left', thirdId, firstId, 'before');
    expect(ws.left.tabs.map((t) => t.id)).toEqual([thirdId, firstId, secondId]);

    // Close active tab -> activates adjacent and pushes onto undo stack
    const close1 = closeTab(ws, 'left', thirdId);
    expect(close1.shouldHideWindow).toBe(false);
    ws = close1.state;
    expect(ws.left.tabs.map((t) => t.id)).toEqual([firstId, secondId]);
    expect(ws.left.activeTabId).toBe(firstId);
    expect(ws.closedTabs).toHaveLength(1);

    // Ctrl+Shift+T reopens last closed tab at its original position
    ws = reopenLastClosedTab(ws);
    expect(ws.left.tabs.map((t) => t.id)).toEqual([thirdId, firstId, secondId]);
    expect(ws.left.activeTabId).toBe(thirdId);
    expect(ws.closedTabs).toHaveLength(0);

    // Close down to 1 tab, then closing the final single-pane tab hides window & preserves tab
    ws = closeTab(ws, 'left', thirdId).state;
    ws = closeTab(ws, 'left', secondId).state;
    expect(ws.left.tabs).toHaveLength(1);
    const closeLast = closeTab(ws, 'left', firstId);
    expect(closeLast.shouldHideWindow).toBe(true);
    expect(closeLast.state.left.tabs).toHaveLength(1);
    expect(closeLast.state.left.tabs[0].id).toBe(firstId);
  });

  it('supports F3 dual-pane independent tabs, pane switching, and closing last tab of left or right pane', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    expect(ws.dualPane).toBe(false);

    // F3 activates dual pane seeding right pane independently
    ws = toggleDualPane(ws, 'C:\\Users\\Artyom\\Downloads');
    expect(ws.dualPane).toBe(true);
    expect(ws.right.tabs).toHaveLength(1);
    expect(ws.right.tabs[0].path).toBe('C:\\Users\\Artyom\\Downloads');
    expect(ws.activePane).toBe('left');

    // Tab switches active pane cleanly
    ws = switchActivePane(ws);
    expect(ws.activePane).toBe('right');
    ws = openNewTab(ws, 'right', 'D:\\Archive');
    expect(ws.right.tabs).toHaveLength(2);
    expect(ws.left.tabs).toHaveLength(1);

    // Closing last tab in right pane exits dual-pane cleanly instead of hiding window
    ws = closeTab(ws, 'right', ws.right.tabs[1].id).state;
    const exitRight = closeTab(ws, 'right', ws.right.tabs[0].id);
    expect(exitRight.shouldHideWindow).toBe(false);
    expect(exitRight.state.dualPane).toBe(false);
    expect(exitRight.state.activePane).toBe('left');

    // Re-enter dual-pane and close last tab in LEFT pane -> promotes right pane to left & exits dual-pane
    let ws2 = toggleDualPane(exitRight.state, 'D:\\Archive');
    const rightTabId = ws2.right.tabs[0].id;
    const closeLeftLast = closeTab(ws2, 'left', ws2.left.tabs[0].id);
    expect(closeLeftLast.shouldHideWindow).toBe(false);
    expect(closeLeftLast.state.dualPane).toBe(false);
    expect(closeLeftLast.state.left.tabs[0].id).toBe(rightTabId);
    expect(closeLeftLast.state.left.tabs[0].path).toBe('D:\\Archive');
  });

  it('routes open-location handoffs by reusing existing matching tabs or opening a new tab with selection', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    ws = openNewTab(ws, 'left', 'C:\\Users\\Artyom\\Downloads');
    const downloadsId = ws.left.activeTabId;
    ws = activateTab(ws, 'left', ws.left.tabs[0].id);

    // Matching folder (case/slash normalized) activates existing tab and selects target file
    const reused = applyOpenLocationHandoff(
      ws,
      'c:/users/artyom/downloads/',
      'C:\\Users\\Artyom\\Downloads\\report-q4.pdf',
    );
    expect(reused.reusedTab).toBe(true);
    expect(reused.tabId).toBe(downloadsId);
    expect(reused.state.left.activeTabId).toBe(downloadsId);
    expect(getActiveTab(reused.state, 'left').selectedPaths).toEqual([
      'C:\\Users\\Artyom\\Downloads\\report-q4.pdf',
    ]);

    // Unseen folder opens a new tab and selects file
    const opened = applyOpenLocationHandoff(
      reused.state,
      'D:\\Archive',
      'D:\\Archive\\backup-2026.zip',
    );
    expect(opened.reusedTab).toBe(false);
    expect(opened.state.left.tabs).toHaveLength(3);
    expect(getActiveTab(opened.state, 'left').path).toBe('D:\\Archive');
    expect(getActiveTab(opened.state, 'left').selectedPaths).toEqual([
      'D:\\Archive\\backup-2026.zip',
    ]);

    // Plain folder open (`selectFile: null`) reusing an existing tab with stale selection MUST clear
    // selectedPaths & anchorPath so an unrelated old file is never highlighted
    const plainReopen = applyOpenLocationHandoff(opened.state, 'C:\\Users\\Artyom\\Downloads', null);
    expect(plainReopen.reusedTab).toBe(true);
    expect(plainReopen.tabId).toBe(downloadsId);
    expect(plainReopen.selectPath).toBeNull();
    expect(getActiveTab(plainReopen.state, 'left').selectedPaths).toEqual([]);
    expect(getActiveTab(plainReopen.state, 'left').anchorPath).toBeNull();
  });

  it('supports single, Ctrl-toggle, and Shift-range selection semantics cleanly', () => {
    const entries = getMockDirectoryListing(MOCK_DEFAULT_PATH).entries;
    const p0 = entries[0].path;
    const p2 = entries[2].path;
    const p4 = entries[4].path;

    let sel = applySelectionClick(entries, [], null, p0, { ctrl: false, shift: false });
    expect(sel.selectedPaths).toEqual([p0]);
    expect(sel.anchorPath).toBe(p0);

    sel = applySelectionClick(entries, sel.selectedPaths, sel.anchorPath, p2, {
      ctrl: true,
      shift: false,
    });
    expect(sel.selectedPaths).toEqual([p0, p2]);

    // Ctrl-clicking already-selected item removes it
    sel = applySelectionClick(entries, sel.selectedPaths, sel.anchorPath, p0, {
      ctrl: true,
      shift: false,
    });
    expect(sel.selectedPaths).toEqual([p2]);

    // Shift-clicking selects contiguous range from anchor (p0 or p2 -> p4)
    sel = applySelectionClick(entries, sel.selectedPaths, p2, p4, { ctrl: false, shift: true });
    expect(sel.selectedPaths).toEqual(entries.slice(2, 5).map((e) => e.path));
  });

  it('pins, deduplicates, unpins, and pointer-reorders sidebar favorites', () => {
    let favs = pinFavorite([], 'D:\\Projects\\PrismBar', 'PrismBar');
    favs = pinFavorite(favs, 'd:/projects/prismbar/', 'Duplicate');
    favs = pinFavorite(favs, 'D:\\Archive');
    favs = pinFavorite(favs, 'C:\\Users\\Artyom\\Downloads', 'Загрузки');
    expect(favs).toHaveLength(3);
    expect(favs.map((f) => f.label)).toEqual(['PrismBar', 'Archive', 'Загрузки']);

    favs = reorderFavorites(favs, favs[2].id, favs[0].id, 'before');
    expect(favs.map((f) => f.label)).toEqual(['Загрузки', 'PrismBar', 'Archive']);

    favs = unpinFavorite(favs, favs[1].id);
    expect(favs.map((f) => f.label)).toEqual(['Загрузки', 'Archive']);
  });

  it('clamps Ctrl+Wheel grid zoom strictly within 92..=252px and computes consistent row heights', () => {
    expect(clampGridTileSize(50)).toBe(GRID_TILE_MIN_PX);
    expect(clampGridTileSize(400)).toBe(GRID_TILE_MAX_PX);
    expect(clampGridTileSize(Number.NaN)).toBe(GRID_TILE_DEFAULT_PX);

    const zoomedIn = stepGridTileSize(124, -120);
    expect(zoomedIn).toBe(140);
    const zoomedOut = stepGridTileSize(124, 120);
    expect(zoomedOut).toBe(108);
    expect(stepGridTileSize(GRID_TILE_MIN_PX, 120)).toBe(GRID_TILE_MIN_PX);
    expect(stepGridTileSize(GRID_TILE_MAX_PX, -120)).toBe(GRID_TILE_MAX_PX);
    expect(computeGridRowHeightForTileSize(92)).toBe(Math.round(92 * 0.625) + 78);
    expect(computeGridRowHeightForTileSize(124)).toBe(Math.round(124 * 0.625) + 78);
    expect(computeGridRowHeightForTileSize(156)).toBe(Math.round(156 * 0.625) + 78);
  });

  it('steps list/columns content zoom through fixed stops and collects small touchpad deltas', () => {
    expect(stepListZoomPct(100, -1)).toBe(115);
    expect(stepListZoomPct(100, 1)).toBe(90);
    expect(stepListZoomPct(80, 1)).toBe(80);
    expect(stepListZoomPct(200, -1)).toBe(200);
    expect(clampListZoomPct(Number.NaN)).toBe(100);
    expect(clampListZoomPct(1000)).toBe(200);

    // One mouse notch is one step.
    expect(consumeZoomWheel(0, -100)).toEqual({ step: -1, accumulated: 0 });
    // A pinch gesture has to add up before it moves.
    expect(consumeZoomWheel(0, 15)).toEqual({ step: 0, accumulated: 15 });
    expect(consumeZoomWheel(30, 15)).toEqual({ step: 1, accumulated: 0 });
    // Reversing direction discards the leftover.
    expect(consumeZoomWheel(30, -15)).toEqual({ step: 0, accumulated: -15 });

    const hydrated = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    expect(hydrated.listZoomPct).toBe(100);
    expect(serializeWorkspaceToPatch({ ...hydrated, listZoomPct: 150 }).listZoomPct).toBe(150);
  });

  it('handles virtual locations, mock subfolders, empty folder, and 10,500-item virtualized stress slice', () => {
    expect(isVirtualLocation(VIRTUAL_RECENT_URI)).toBe(true);
    expect(isVirtualLocation(VIRTUAL_TRASH_URI)).toBe(true);
    expect(isVirtualLocation(VIRTUAL_NETWORK_URI)).toBe(true);
    expect(isVirtualLocation(MOCK_DEFAULT_PATH)).toBe(false);
    expect(deriveTabLabel(VIRTUAL_RECENT_URI)).toBe('Недавние');
    expect(deriveTabLabel(VIRTUAL_TRASH_URI)).toBe('Корзина');
    expect(deriveTabLabel(VIRTUAL_NETWORK_URI)).toBe('Сеть');

    expect(getMockDirectoryListing(VIRTUAL_RECENT_URI).entries.length).toBeGreaterThan(0);
    expect(getMockDirectoryListing(VIRTUAL_TRASH_URI).entries.length).toBeGreaterThan(0);
    expect(getMockDirectoryListing(VIRTUAL_NETWORK_URI).entries.length).toBeGreaterThan(0);
    expect(getMockDirectoryListing(MOCK_EMPTY_PATH).entries).toHaveLength(0);
    expect(getMockSubfolders('D:\\Projects')).toHaveLength(3);
    expect(getMockSubfolders(VIRTUAL_RECENT_URI)).toEqual([]);

    // 10,500-item stress folder keeps rendered virtual slices strictly bounded
    const stress = getMockDirectoryListing(MOCK_STRESS_10K_PATH);
    expect(stress.totalCount).toBe(10_500);
    const listSlice = computeVirtualListRange({
      totalCount: stress.totalCount,
      scrollTop: 34 * 5200,
      viewportHeight: 640,
      rowHeight: 34,
      overscan: 8,
    });
    expect(listSlice.endIndex - listSlice.startIndex).toBeLessThan(50);

    const gridSlice = computeVirtualGridRange({
      totalCount: stress.totalCount,
      scrollTop: 144 * 600,
      viewportHeight: 640,
      containerWidth: 920,
      cellMinWidth: 124,
      cellGap: 10,
      rowHeight: 144,
      overscan: 2,
    });
    expect(gridSlice.endIndex - gridSlice.startIndex).toBeLessThan(80);
  });

  it('tracks navigation history inside pane tabs cleanly', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    const tabId = ws.left.activeTabId;
    ws = navigateTabInPane(ws, 'left', tabId, 'D:\\Projects');
    const tab = getActiveTab(ws, 'left');
    expect(tab.path).toBe('D:\\Projects');
    expect(tab.history.entries).toEqual([MOCK_DEFAULT_PATH, 'D:\\Projects']);
    expect(tab.history.index).toBe(1);
  });
});

describe('Obsidian Explorer view & Architectural Obsidian anti-slop invariants', () => {
  it('mounts ExplorerView on ?view=explorer with 8 resize zones, unified header, zero placeholders, zero draggable, zero emoji', async () => {
    const explorerCss = await readTextAsset('../styles/obsidian-explorer.css');
    const themesCss = await readTextAsset('../styles/themes.css');
    const emojiRe = /\p{Extended_Pictographic}/u;

    expect(mainSrc).toContain("case 'explorer':");
    expect(mainSrc).toContain('<ExplorerView />');

    const html = renderToStaticMarkup(React.createElement(ExplorerView));
    expect(html).not.toMatch(emojiRe);
    expect(html).not.toContain('draggable="true"');

    // All 8 borderless resize handles preserved
    for (const h of RESIZE_HANDLES) {
      expect(html).toContain(`data-edge="${h.edge}"`);
    }

    // Core Story 2.1 + 2.2 navigation surfaces present & cleaned toolbar chrome (zero brand/inspector/2-pane/create clutter)
    expect(html).toContain('Избранное');
    expect(html).toContain('Недавние');
    expect(html).toContain('Диски');
    expect(html).toContain('Корзина');
    expect(html).toContain('Сеть');
    expect(html).toContain('data-view-mode-trigger="true"');
    expect(html).toContain('data-tag-add-trigger="true"');
    expect(html).not.toContain('>Explorer<');
    expect(html).not.toContain('>Инспектор<');
    expect(html).not.toContain('2 панели');
    expect(html).not.toContain('data-quicklook-trigger="true"');
    expect(html).not.toContain('Кто держит файл?');

    // CSS invariants: @container <560px narrow folding, <70% WCAG scrim, Architectural Obsidian surfaces, zero vertical hover jump
    expect(explorerCss).toContain('@container (max-width: 560px)');
    expect(explorerCss).toContain('container-type: inline-size');
    expect(explorerCss).not.toContain('translateY(-');
    expect(themesCss).toContain('.exp-pane-viewport');
    expect(explorerCss).toContain('.exp-list-surface');
    expect(explorerCss).toContain('.exp-grid-surface');
    expect(themesCss).toContain('.exp-miller-wrap');
    expect(themesCss).toContain('.exp-inspector');
  });

  it('persists columns viewMode, inspectorOpen, showFolderSizes, and enforces columns <-> dualPane exclusivity', () => {
    const ws = hydrateWorkspaceFromConfig(
      {
        leftPane: {
          tabs: [
            { id: 'c1', path: MOCK_DEFAULT_PATH, viewMode: 'columns', sortBy: 'name', sortDir: 'asc' },
          ],
          activeTabId: 'c1',
        },
        rightPane: {
          tabs: [],
          activeTabId: '',
        },
        dualPane: false,
        activePane: 'left',
        sidebarCollapsed: false,
        showHidden: false,
        gridTileSize: GRID_TILE_DEFAULT_PX,
        favorites: [],
        inspectorOpen: true,
        showFolderSizes: true,
      },
      MOCK_DEFAULT_PATH,
    );
    expect(ws.left.tabs[0].viewMode).toBe('columns');
    expect(ws.inspectorOpen).toBe(true);
    expect(ws.showFolderSizes).toBe(true);

    const patch = serializeWorkspaceToPatch(ws);
    expect(patch.inspectorOpen).toBe(true);
    expect(patch.showFolderSizes).toBe(true);
    expect(patch.leftPane?.tabs[0].viewMode).toBe('columns');

    // Enabling F3 dualPane coerces columns -> list cleanly
    const dual = toggleDualPane(ws, 'D:\\Archive');
    expect(dual.dualPane).toBe(true);
    expect(dual.left.tabs[0].viewMode).toBe('list');

    // Switching back to columns exits dualPane cleanly
    const backToCols = setTabViewMode(dual, 'left', dual.left.tabs[0].id, 'columns');
    expect(backToCols.dualPane).toBe(false);
    expect(backToCols.activePane).toBe('left');
    expect(backToCols.left.tabs[0].viewMode).toBe('columns');
  });

  it('locks vite.config.ts view-explorer chunking, shared category icon rendering, and obsidian-explorer.css DESIGN.md hygiene', async () => {
    const viteCfg = await readTextAsset('../../vite.config.ts');
    const explorerCss = await readTextAsset('../styles/obsidian-explorer.css');

    // Vite chunking preserves cssCodeSplit: false and keeps .css guard before view-explorer split
    expect(viteCfg).toContain('cssCodeSplit: false');
    const cssGuardIdx = viteCfg.indexOf("normalized.endsWith('.css')");
    const explorerChunkIdx = viteCfg.indexOf("normalized.includes('/src/components/explorer/')");
    expect(cssGuardIdx).toBeGreaterThan(-1);
    expect(explorerChunkIdx).toBeGreaterThan(cssGuardIdx);
    expect(viteCfg).toContain("return 'view-explorer'");
    expect(viteCfg).toContain("return 'vendor-pdfjs'");

    // Cascade order: main.tsx imports fonts -> tokens -> themes -> obsidian-explorer.css
    // (and ExplorerView in split view-explorer chunk does not pull CSS ahead of base sheets)
    const fontsIdx = mainSrc.indexOf("import './styles/fonts.css'");
    const tokensIdx = mainSrc.indexOf("import './styles/tokens.css'");
    const themesIdx = mainSrc.indexOf("import './styles/themes.css'");
    const expCssIdx = mainSrc.indexOf("import './styles/obsidian-explorer.css'");
    expect(fontsIdx).toBeGreaterThan(-1);
    expect(tokensIdx).toBeGreaterThan(fontsIdx);
    expect(themesIdx).toBeGreaterThan(tokensIdx);
    expect(expCssIdx).toBeGreaterThan(themesIdx);
    const explorerViewSrc = await readTextAsset('../components/explorer/ExplorerView.tsx');
    expect(explorerViewSrc).not.toMatch(/import\s+['"][^'"]+\.css['"]/);

    // Shared renderFileCategoryIcon renders crisp SVG across all 9 categories and directory override
    const categories = [
      'folder',
      'image',
      'video',
      'audio',
      'code',
      'archive',
      'document',
      'app',
      'file',
    ] as const;
    for (const cat of categories) {
      const svg = renderToStaticMarkup(
        React.createElement(React.Fragment, null, renderFileCategoryIcon(cat, cat === 'folder', 'ic16')),
      );
      expect(svg).toContain('<svg');
      expect(svg).toContain('class="ic16"');
    }
    const dirOverrideSvg = renderToStaticMarkup(
      React.createElement(React.Fragment, null, renderFileCategoryIcon('file', true, 'ic24')),
    );
    const folderSvg = renderToStaticMarkup(
      React.createElement(React.Fragment, null, renderFileCategoryIcon('folder', true, 'ic24')),
    );
    expect(dirOverrideSvg).toBe(folderSvg);

    // Distinct architectural duotone SVG glyphs for document subtypes (PDF, TXT, MD, XLSX, CSV, DOCX, PPTX, JSON)
    const distinctFormats: Array<[string, string, string]> = [
      ['document', 'pdf', 'pdf'],
      ['document', 'txt', 'text'],
      ['document', 'md', 'markdown'],
      ['document', 'xlsx', 'spreadsheet'],
      ['document', 'csv', 'csv'],
      ['document', 'docx', 'word'],
      ['document', 'pptx', 'presentation'],
      ['code', 'json', 'data'],
      ['code', 'ts', 'code'],
    ];
    const renderedSet = new Set<string>();
    for (const [cat, ext, expectedKind] of distinctFormats) {
      expect(resolveFileIconKind(cat, false, ext)).toBe(expectedKind);
      expect(resolveFileIconKind(cat, false, `Report.${ext.toUpperCase()}`)).toBe(expectedKind);
      const markup = renderToStaticMarkup(
        React.createElement(React.Fragment, null, renderFileCategoryIcon(cat, false, 'ic16', ext)),
      );
      expect(markup).toContain(`data-file-kind="${expectedKind}"`);
      expect(markup).toContain('class="ic16"');
      renderedSet.add(markup);
    }
    expect(renderedSet.size).toBe(distinctFormats.length);
    expect(formatGridExtensionBadge('xlsx', false)).toBe('XLSX');
    expect(formatGridExtensionBadge('README.md', false)).toBe('MD');
    expect(formatGridExtensionBadge('folder', true)).toBeNull();

    // obsidian-explorer.css enforces >= 11px typography floor
    const fontSizes = [...explorerCss.matchAll(/font-size:\s*([0-9.]+)px/g)].map((m) =>
      Number(m[1]),
    );
    expect(fontSizes.length).toBeGreaterThan(0);
    for (const px of fontSizes) {
      expect(px).toBeGreaterThanOrEqual(11);
    }

    // Canonical DESIGN.md fallback tokens (zero drifted fallbacks)
    const canonicalFallbacks: Record<string, string> = {
      '--border-hairline': 'rgba(244, 244, 246, 0.075)',
      '--border-strong': 'rgba(244, 244, 246, 0.155)',
      '--accent-soft': 'rgba(217, 88, 38, 0.14)',
      '--accent-border': 'rgba(217, 88, 38, 0.36)',
      '--accent-focus': 'rgba(217, 88, 38, 0.64)',
      '--bg-elevated': 'rgba(24, 24, 30, 0.97)',
      '--bg-surface-2': '#1f1f26',
      '--radius-xs': '6px',
      '--radius-sm': '8px',
      '--k-ease-out': 'cubic-bezier(0.23, 1, 0.32, 1)',
    };
    for (const [token, expectedFallback] of Object.entries(canonicalFallbacks)) {
      const re = new RegExp(`var\\(${token},\\s*((?:[^()]|\\([^()]*\\))+)\\)`, 'g');
      const matches = [...explorerCss.matchAll(re)];
      expect(matches.length).toBeGreaterThan(0);
      for (const m of matches) {
        expect(m[1].trim()).toBe(expectedFallback);
      }
    }

    // Drop-target rules use .exp-chassis specificity with zero !important hacks
    const dropTargetBlock = explorerCss.match(
      /\.exp-chassis \.exp-file-row\.is-drop-target[\s\S]*?\}/,
    );
    expect(dropTargetBlock).not.toBeNull();
    expect(dropTargetBlock?.[0]).not.toContain('!important');
    expect(explorerCss).not.toMatch(/is-drop-target[\s\S]{0,300}!important/);

    // Context menu back-link uses WCAG AA --accent-hover (#e56c3c, >= 4.5:1 on --bg-elevated)
    const subheadBack = explorerCss.match(/\.exp-ctx-subhead-back\s*\{([^}]*)\}/);
    expect(subheadBack).not.toBeNull();
    expect(subheadBack?.[1]).toContain('color: var(--accent-hover, #e56c3c)');
  });

  it('persists per-folder sort preferences, unified customizable favorites, and Finder-style colored tags cleanly', () => {
    // 1. Per-folder sort persistence across navigation & tabs
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    const leftTabId = ws.left.activeTabId;
    ws = setTabSortAndPersist(ws, 'left', leftTabId, 'date', 'desc', 100);
    expect(getActiveTab(ws, 'left').sortBy).toBe('date');
    expect(getActiveTab(ws, 'left').sortDir).toBe('desc');
    expect(resolveFolderSortPref(ws.folderSortPrefs, MOCK_DEFAULT_PATH)).toEqual({
      sortBy: 'date',
      sortDir: 'desc',
    });

    // Navigate to Downloads (no saved pref -> falls back to default name/asc) and back (restores date/desc)
    ws = navigateTabInPane(ws, 'left', leftTabId, 'C:\\Users\\Artyom\\Downloads');
    expect(getActiveTab(ws, 'left').sortBy).toBe('name');
    expect(getActiveTab(ws, 'left').sortDir).toBe('asc');
    ws = navigateTabInPane(ws, 'left', leftTabId, MOCK_DEFAULT_PATH);
    expect(getActiveTab(ws, 'left').sortBy).toBe('date');
    expect(getActiveTab(ws, 'left').sortDir).toBe('desc');

    // New tab inherits folder's remembered sort
    ws = openNewTab(ws, 'left', 'D:\\Projects\\PrismBar');
    expect(getActiveTab(ws, 'left').sortBy).toBe('date');
    expect(getActiveTab(ws, 'left').sortDir).toBe('desc');

    // 2. Unified seeded favorites + custom icon/color + reorder + restore defaults
    const quickRoots = getMockDirectoryListing(MOCK_DEFAULT_PATH).quickRoots;
    ws = seedUnifiedFavorites(ws, quickRoots);
    expect(ws.favoritesSeeded).toBe(true);
    expect(ws.favorites[0].path).toBe(VIRTUAL_RECENT_URI);
    const dlFav = ws.favorites.find((f) => f.label === 'Загрузки');
    expect(dlFav).toBeDefined();
    ws = {
      ...ws,
      favorites: updateFavoriteStyle(ws.favorites, dlFav!.id, {
        icon: 'star',
        color: '#d95826',
      }),
    };
    expect(ws.favorites.find((f) => f.id === dlFav!.id)?.icon).toBe('star');
    expect(ws.favorites.find((f) => f.id === dlFav!.id)?.color).toBe('#d95826');

    ws = {
      ...ws,
      favorites: unpinFavorite(ws.favorites, dlFav!.id),
    };
    // seedUnifiedFavorites does not overwrite user edits once favoritesSeeded is true
    expect(seedUnifiedFavorites(ws, quickRoots).favorites.some((f) => f.id === dlFav!.id)).toBe(false);
    // restoreDefaultFavorites explicitly brings defaults back
    ws = restoreDefaultFavorites(ws, quickRoots);
    expect(ws.favorites.some((f) => f.label === 'Загрузки')).toBe(true);

    // 3. Finder-style tags, tag:<id> virtual listing, path rewrites & deletion cleanup
    const fileA = 'D:\\Projects\\PrismBar\\ExplorerView.tsx';
    const fileB = 'D:\\Projects\\PrismBar\\assets\\palette-swatch.svg';
    const toggledA = toggleTagForPaths({}, [fileA, fileB], 'red');
    expect(toggledA.applied).toBe(true);
    expect(buildTagCountsMap(toggledA.fileTags).red).toBe(2);

    const toggledAll = toggleTagForPaths(toggledA.fileTags, [fileA], 'red');
    expect(toggledAll.applied).toBe(false);
    expect(buildTagCountsMap(toggledAll.fileTags).red).toBe(1);

    const tagged = getMockTaggedDirectoryListing('red', toggledAll.fileTags, {
      tagDefs: DEFAULT_EXPLORER_TAGS,
    });
    expect(isTagLocation(tagged.currentPath)).toBe(true);
    expect(getTagIdFromLocation(tagged.currentPath)).toBe('red');
    expect(tagged.entries.map((e) => e.path)).toEqual([fileB]);
    expect(deriveTabLabel(makeTagLocation('red'), DEFAULT_EXPLORER_TAGS)).toBe('Тег: Красный');

    const rewritten = rewriteFileTagsForRenames(toggledAll.fileTags, [
      { oldPath: 'D:\\Projects\\PrismBar\\assets', newPath: 'D:\\Projects\\PrismBar\\media' },
    ]);
    expect(rewritten['d:\\projects\\prismbar\\media\\palette-swatch.svg']).toEqual(['red']);
    expect(rewritten['d:\\projects\\prismbar\\assets\\palette-swatch.svg']).toBeUndefined();

    const cleaned = removeFileTagsForPaths(rewritten, ['D:\\Projects\\PrismBar\\media']);
    expect(Object.keys(cleaned)).toHaveLength(0);

    const explorerHtml = renderToStaticMarkup(React.createElement(ExplorerView));
    expect(explorerHtml).toContain('data-sidebar-tags="true"');
    expect(explorerHtml).toContain('Красный');
    expect(explorerHtml).toContain('data-fav-plus-trigger="true"');
    expect(explorerHtml).toContain('data-fav-pin-zone="end"');
  });

  it('pins dragged folders and files at exact insertion positions in Favorites and round-trips isFile', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    const quickRoots = getMockDirectoryListing(MOCK_DEFAULT_PATH).quickRoots;
    ws = seedUnifiedFavorites(ws, quickRoots);
    const desktopFav = ws.favorites.find((f) => f.label === 'Рабочий стол')!;

    // Drag a folder + markdown file right before Desktop
    const pinRes = pinFavoritesAt(
      ws.favorites,
      [
        { path: 'D:\\Projects\\PrismBar', label: 'PrismBar', isFile: false },
        { path: 'D:\\Projects\\PrismBar\\README.md', label: 'README.md', isFile: true, category: 'document' },
      ],
      { targetId: desktopFav.id, position: 'before' },
    );
    expect(pinRes.addedCount).toBe(2);
    expect(pinRes.alreadyPinnedCount).toBe(0);
    const deskIdx = pinRes.favorites.findIndex((f) => f.id === desktopFav.id);
    expect(pinRes.favorites[deskIdx - 2].path).toBe('D:\\Projects\\PrismBar');
    expect(pinRes.favorites[deskIdx - 2].isFile).toBeUndefined();
    expect(pinRes.favorites[deskIdx - 1].path).toBe('D:\\Projects\\PrismBar\\README.md');
    expect(pinRes.favorites[deskIdx - 1].isFile).toBe(true);
    expect(pinRes.favorites[deskIdx - 1].icon).toBe('doc');

    // Duplicate drag is cleanly deduplicated
    const dupRes = pinFavoritesAt(pinRes.favorites, [
      { path: 'd:/projects/prismbar/readme.md', isFile: true },
    ]);
    expect(dupRes.addedCount).toBe(0);
    expect(dupRes.alreadyPinnedCount).toBe(1);

    // Serialize -> hydrate preserves isFile cleanly
    ws = { ...ws, favorites: pinRes.favorites };
    const patch = serializeWorkspaceToPatch(ws);
    const rehydrated = hydrateWorkspaceFromConfig(
      {
        ...patch,
        leftPane: patch.leftPane!,
        rightPane: patch.rightPane!,
        dualPane: patch.dualPane!,
        activePane: patch.activePane!,
        sidebarCollapsed: patch.sidebarCollapsed!,
        showHidden: patch.showHidden!,
        gridTileSize: patch.gridTileSize!,
        favorites: patch.favorites!,
      },
      MOCK_DEFAULT_PATH,
    );
    const rehydratedMd = rehydrated.favorites.find((f) => f.label === 'README.md');
    expect(rehydratedMd?.isFile).toBe(true);
    expect(rehydratedMd?.icon).toBe('doc');
  });

  it('resolveFolderTagColor picks the most recently applied valid tag color and falls back cleanly', () => {
    const tagMap = new Map(DEFAULT_EXPLORER_TAGS.map((t) => [t.id, t]));
    expect(resolveFolderTagColor(undefined, tagMap)).toBeUndefined();
    expect(resolveFolderTagColor([], tagMap)).toBeUndefined();
    expect(resolveFolderTagColor(['unknown'], tagMap)).toBeUndefined();
    expect(resolveFolderTagColor(['red'], tagMap)).toBe('#e05252');
    // Multiple tags: most recently appended tag wins so toggling a new tag updates folder color immediately
    expect(resolveFolderTagColor(['blue', 'red'], tagMap)).toBe('#e05252');
    expect(resolveFolderTagColor(['blue', 'unknown'], tagMap)).toBe('#38bdf8');

    // End-to-end with toggleTagForPaths
    let tags: Record<string, string[]> = {};
    const folder = 'D:\\Projects\\PrismBar\\src';
    tags = toggleTagForPaths(tags, [folder], 'blue').fileTags;
    expect(resolveFolderTagColor(tags[folder.toLowerCase()], tagMap)).toBe('#38bdf8');
    tags = toggleTagForPaths(tags, [folder], 'red').fileTags;
    expect(resolveFolderTagColor(tags[folder.toLowerCase()], tagMap)).toBe('#e05252');
    tags = toggleTagForPaths(tags, [folder], 'red').fileTags;
    expect(resolveFolderTagColor(tags[folder.toLowerCase()], tagMap)).toBe('#38bdf8');
    tags = toggleTagForPaths(tags, [folder], 'blue').fileTags;
    expect(resolveFolderTagColor(tags[folder.toLowerCase()], tagMap)).toBeUndefined();
  });

  it('resizes Explorer list columns 1:1 with pointer, borrows from trailing columns on right drag, handles 4K panes, never clips, and keeps header transparent without WebView2 blur box', async () => {
    expect(buildExplorerListGridTemplate(DEFAULT_EXPLORER_COL_WIDTHS)).toBe(
      'minmax(150px, 1fr) minmax(104px, 142px) minmax(80px, 124px) minmax(72px, 92px)',
    );

    const renderedDefault = { name: 576, date: 142, type: 124, size: 92 };
    // Dragging "Имя | Изменён" left narrows "Имя" and pulls "Изменён / Тип / Размер" left together
    const narrower = resizeExplorerColumn(DEFAULT_EXPLORER_COL_WIDTHS, 'name', renderedDefault, -256, 934);
    expect(narrower).toEqual({ name: 320, date: 142, type: 124, size: 92 });
    expect(buildExplorerListGridTemplate(narrower)).toBe(
      'minmax(130px, 320px) minmax(104px, 142px) minmax(80px, 124px) minmax(72px, 92px)',
    );

    // Dragging "Имя | Изменён" back to the right edge snaps cleanly to auto-fill `null`
    const snapped = resizeExplorerColumn(narrower, 'name', { ...renderedDefault, name: 320 }, 256, 934);
    expect(snapped.name).toBeNull();

    // Critical user-reported scenario: "Изменён" was stretched wide (240px) with empty space;
    // dragging "Имя | Изменён" RIGHT borrows smoothly from "Изменён" instead of getting stuck!
    const borrowedRight = resizeExplorerColumn(
      { name: null, date: 240, type: 124, size: 92 },
      'name',
      { name: 304, date: 240, type: 124, size: 92 },
      100,
      760,
    );
    expect(borrowedRight).toEqual({ name: null, date: 140, type: 124, size: 92 });

    // Dragging even further right borrows past "Изменён" min (104) into "Тип"
    const borrowedCascade = resizeExplorerColumn(
      { name: null, date: 240, type: 124, size: 92 },
      'name',
      { name: 304, date: 240, type: 124, size: 92 },
      160,
      760,
    );
    expect(borrowedCascade).toEqual({ name: null, date: 104, type: 100, size: 92 });

    // Wide 4K monitor (innerW=1600, rendered name=1242): dragging -5px moves smoothly to 1237 without jumping
    const wide4k = resizeExplorerColumn(
      DEFAULT_EXPLORER_COL_WIDTHS,
      'name',
      { name: 1242, date: 142, type: 124, size: 92 },
      -5,
      1600,
    );
    expect(wide4k.name).toBe(1237);

    // Dragging "Изменён | Тип" left shrinks "Изменён" and pulls "Тип" & "Размер" left without moving "Имя" or "Изменён" text
    const shrinkDate = resizeExplorerColumn(DEFAULT_EXPLORER_COL_WIDTHS, 'date', renderedDefault, -22, 934);
    expect(shrinkDate).toEqual({ name: 576, date: 120, type: 124, size: 92 });

    // Dragging "Изменён | Тип" right at full width borrows from "Тип" 1:1
    const growDate = resizeExplorerColumn(DEFAULT_EXPLORER_COL_WIDTHS, 'date', renderedDefault, 24, 934);
    expect(growDate).toEqual({ name: null, date: 166, type: 100, size: 92 });

    // Dragging "Тип | Размер" left shrinks "Тип" and pulls "Размер" closer without leaving a dead gap
    const shrinkType = resizeExplorerColumn(DEFAULT_EXPLORER_COL_WIDTHS, 'type', renderedDefault, -24, 934);
    expect(shrinkType).toEqual({ name: 576, date: 142, type: 100, size: 92 });

    // Pulled-left mode: dragging "Изменён | Тип" right uses slack before touching "Тип"
    const widerDateInSlack = resizeExplorerColumn(narrower, 'date', { ...renderedDefault, name: 320 }, 48, 934);
    expect(widerDateInSlack).toEqual({ name: 320, date: 190, type: 124, size: 92 });

    // Normalization rejects NaN and clamps out-of-range persisted widths
    expect(
      normalizeExplorerColWidths({ name: 40, date: Number.NaN, type: 500, size: 12 }),
    ).toEqual({
      name: 130,
      date: 142,
      type: 280,
      size: 72,
    });

    // Regression guard: `.exp-tbl-head` must stay transparent without `backdrop-filter` so transparent WebView2 never paints a black rectangle
    const explorerCss = await readTextAsset('../styles/obsidian-explorer.css');
    const themesCss = await readTextAsset('../styles/themes.css');
    expect(explorerCss).toMatch(/\.exp-tbl-head\s*\{[^}]*background:\s*transparent;/);
    expect(themesCss).not.toMatch(/\.exp-tbl-head\s*\{[^}]*backdrop-filter:/);
  });

  it('resolves Smart New Tab Hub URI, localized Russian tab names, icons, and folder tag colors across all locations', () => {
    expect(isNewTabLocation(VIRTUAL_NEWTAB_URI)).toBe(true);
    expect(isNewTabLocation('EXPLORER://NewTab/')).toBe(true);
    expect(isNewTabLocation(VIRTUAL_RECENT_URI)).toBe(false);
    expect(isVirtualLocation(VIRTUAL_NEWTAB_URI)).toBe(true);
    expect(deriveTabLabel(VIRTUAL_NEWTAB_URI)).toBe('Новая вкладка');

    const mockListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    const tagDefsMap = new Map(DEFAULT_EXPLORER_TAGS.map((t) => [t.id, t]));
    const fileTags: Record<string, string[]> = {
      'd:\\projects\\prismbar': ['orange'],
      'c:\\users\\loki2\\documents': ['blue', 'green'],
    };

    const resolve = (path: string) =>
      resolveExplorerTabDisplay({
        path,
        quickRoots: mockListing.quickRoots,
        drives: mockListing.drives,
        tagDefs: DEFAULT_EXPLORER_TAGS,
        tagDefsMap,
        fileTags,
      });

    // Standard Windows user folders resolve to Russian names & icons even for arbitrary usernames
    expect(resolve('C:\\Users\\loki2\\Desktop')).toMatchObject({
      label: 'Рабочий стол',
      iconKind: 'desktop',
    });
    expect(resolve('C:\\Users\\loki2\\Documents')).toMatchObject({
      label: 'Документы',
      iconKind: 'documents',
      tagColor: '#2ea06b',
    });
    expect(resolve('C:\\Users\\loki2\\Downloads')).toMatchObject({
      label: 'Загрузки',
      iconKind: 'downloads',
    });
    expect(resolve('C:\\Users\\loki2\\Pictures')).toMatchObject({
      label: 'Изображения',
      iconKind: 'pictures',
    });
    expect(resolve('C:\\Users\\loki2\\Music')).toMatchObject({
      label: 'Музыка',
      iconKind: 'music',
    });
    expect(resolve('C:\\Users\\loki2\\Videos')).toMatchObject({
      label: 'Видео',
      iconKind: 'videos',
    });
    expect(resolve('C:\\Users\\loki2')).toMatchObject({
      label: 'Профиль',
      iconKind: 'home',
    });

    // Drives use volume label when present and fall back to Диск X:
    expect(resolve('C:\\')).toMatchObject({
      label: 'Система (C:)',
      iconKind: 'drive',
    });
    expect(resolve('D:\\')).toMatchObject({
      label: 'Проекты (D:)',
      iconKind: 'drive',
    });
    expect(resolve('Z:\\')).toMatchObject({
      label: 'Диск Z:',
      iconKind: 'drive',
    });

    // Virtual & tag tabs
    expect(resolve(VIRTUAL_NEWTAB_URI)).toMatchObject({
      label: 'Новая вкладка',
      iconKind: 'newtab',
      isNewTab: true,
    });
    expect(resolve(makeTagLocation('red'))).toMatchObject({
      label: 'Тег: Красный',
      iconKind: 'tag',
      tagColor: '#e05252',
    });
    expect(resolve(VIRTUAL_RECENT_URI)).toMatchObject({ label: 'Недавние', iconKind: 'recent' });
    expect(resolve(VIRTUAL_TRASH_URI)).toMatchObject({ label: 'Корзина', iconKind: 'trash' });
    expect(resolve(VIRTUAL_NETWORK_URI)).toMatchObject({ label: 'Сеть', iconKind: 'network' });

    // Tagged regular folder inherits folder tag color and keeps folder basename
    expect(resolve('D:\\Projects\\PrismBar')).toMatchObject({
      label: 'PrismBar',
      iconKind: 'folder',
      tagColor: '#d95826',
    });
    const unknownRes = resolve('D:\\Custom\\UnknownFolder');
    expect(unknownRes).toMatchObject({
      label: 'UnknownFolder',
      iconKind: 'folder',
    });
    expect(unknownRes.tagColor).toBeUndefined();

    // Every ExplorerTabIconKind renders a crisp SVG without throwing
    const allKinds: ExplorerTabIconKind[] = [
      'newtab',
      'desktop',
      'downloads',
      'documents',
      'pictures',
      'music',
      'videos',
      'home',
      'drive',
      'recent',
      'trash',
      'network',
      'tag',
      'folder',
    ];
    for (const kind of allKinds) {
      const svgHtml = renderToStaticMarkup(
        React.createElement(React.Fragment, null, renderExplorerTabIcon(kind, 'ic13', '#e05252')),
      );
      expect(svgHtml, `renderExplorerTabIcon(${kind})`).toContain('<svg');
    }
  });

  it('tracks folder visit frecency, supports dismissal, and renders ExplorerNewTabHub cleanly for populated & empty history', async () => {
    const t0 = 1_760_000_000_000;
    let visits = recordFolderVisit([], 'D:\\Projects\\PrismBar', t0);
    visits = recordFolderVisit(visits, 'D:\\Projects\\PrismBar', t0 + 10_000);
    visits = recordFolderVisit(visits, 'D:\\Archive', t0 - 14 * 86_400_000);
    visits = recordFolderVisit(visits, VIRTUAL_NEWTAB_URI, t0 + 20_000); // virtual ignored
    expect(visits).toHaveLength(2);
    expect(visits[0].path).toBe('D:\\Projects\\PrismBar');
    expect(visits[0].visits).toBe(2);
    expect(computeFolderFrecencyScore(visits[0], t0 + 30_000)).toBeGreaterThan(
      computeFolderFrecencyScore(visits[1], t0 + 30_000),
    );

    visits = dismissVisitedFolder(visits, 'd:/archive/');
    expect(visits).toHaveLength(1);

    const mockListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    // Empty history cleanly falls back to quickRoots without empty broken widgets
    const emptySuggestions = getSmartFolderSuggestions({
      visits: [],
      quickRoots: mockListing.quickRoots,
      favorites: [],
      limit: 6,
      nowMs: t0,
    });
    expect(emptySuggestions.length).toBeGreaterThanOrEqual(4);
    expect(emptySuggestions.every((s) => s.source === 'quickroot')).toBe(true);

    const tagDefsMap = new Map(DEFAULT_EXPLORER_TAGS.map((t) => [t.id, t]));
    const populatedHtml = renderToStaticMarkup(
      React.createElement(ExplorerNewTabHub, {
        paneId: 'left',
        isActivePane: true,
        visitedFolders: getMockVisitedFolders(),
        recentFiles: getMockRecentFiles(),
        drives: mockListing.drives,
        quickRoots: mockListing.quickRoots,
        favorites: [],
        tagDefs: DEFAULT_EXPLORER_TAGS,
        tagDefsMap,
        tagCountsMap: { red: 2, orange: 1 },
        fileTags: { 'd:\\projects\\prismbar': ['orange'] },
        onNavigate: () => {},
        onOpenFile: () => {},
        onRevealFileFolder: () => {},
        onDismissVisitedFolder: () => {},
      }),
    );
    expect(populatedHtml).toContain('Частые папки');
    expect(populatedHtml).toContain('Недавние файлы');
    expect(populatedHtml).not.toContain('Диски');
    expect(populatedHtml).not.toContain('Теги и коллекции');

    // Empty history cleanly falls back to Быстрый доступ without duplicating sidebar Drives/Tags
    const emptyHtml = renderToStaticMarkup(
      React.createElement(ExplorerNewTabHub, {
        paneId: 'left',
        isActivePane: true,
        visitedFolders: [],
        recentFiles: [],
        drives: mockListing.drives,
        quickRoots: mockListing.quickRoots,
        favorites: [],
        tagDefs: DEFAULT_EXPLORER_TAGS,
        tagDefsMap,
        tagCountsMap: {},
        fileTags: {},
        onNavigate: () => {},
        onOpenFile: () => {},
        onRevealFileFolder: () => {},
        onDismissVisitedFolder: () => {},
      }),
    );
    expect(emptyHtml).toContain('Быстрый доступ');
    expect(emptyHtml).not.toContain('data-hub-tags="true"');
    expect(emptyHtml).not.toContain('Система (C:)');

    // ExplorerView pins + button outside .exp-tab-list scroll container & exposes matte loading skeleton CSS
    const viewHtml = renderToStaticMarkup(React.createElement(ExplorerView));
    expect(viewHtml).toContain('exp-tab-bar-group');
    expect(viewHtml).toContain('exp-tab-add-btn');
    expect(viewHtml).toContain('exp-tab-icon');
    expect(viewHtml).toContain('exp-loading-skeleton');
    expect(viewHtml).toContain('aria-busy="true"');

    // Opt-in glass mode preserves Explorer tab tag colors instead of overriding them
    const themesCss = await readTextAsset('../styles/themes.css');
    expect(themesCss).toContain(':root[data-glass-opaque="false"] .exp-tab:not(.is-active):not(.has-tag-color)');
    expect(themesCss).toContain(':root[data-glass-opaque="false"] .exp-tab.is-active:not(.has-tag-color)');
    expect(themesCss).toContain(':root[data-glass-opaque="false"] .exp-tab:hover:not(.has-tag-color)');
  });

  it('supports tab duplication, close others/left/right, and full tag CRUD (add, rename/recolor, delete)', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    ws = openNewTab(ws, 'left', 'C:\\Users\\Artyom\\Downloads');
    ws = openNewTab(ws, 'left', 'D:\\Archive');
    expect(ws.left.tabs).toHaveLength(3);

    // Duplicate middle tab cleanly right after source
    const midId = ws.left.tabs[1].id;
    ws = duplicateTab(ws, 'left', midId);
    expect(ws.left.tabs).toHaveLength(4);
    expect(ws.left.tabs[2].path).toBe('C:\\Users\\Artyom\\Downloads');
    expect(ws.left.activeTabId).toBe(ws.left.tabs[2].id);

    // Close tabs to left & right
    ws = closeTabsToLeft(ws, 'left', ws.left.tabs[2].id);
    expect(ws.left.tabs).toHaveLength(2);
    expect(ws.left.tabs[0].path).toBe('C:\\Users\\Artyom\\Downloads');

    ws = openNewTab(ws, 'left', 'C:\\');
    ws = closeTabsToRight(ws, 'left', ws.left.tabs[0].id);
    expect(ws.left.tabs).toHaveLength(1);

    ws = openNewTab(ws, 'left', 'D:\\');
    ws = openNewTab(ws, 'left', 'C:\\Users');
    const keepId = ws.left.tabs[1].id;
    ws = closeOtherTabs(ws, 'left', keepId);
    expect(ws.left.tabs).toHaveLength(1);
    expect(ws.left.tabs[0].id).toBe(keepId);

    // Tag CRUD: add -> rename & recolor -> delete (with fileTags & open tag tab cleanup)
    const added = addTagDef(ws.tagDefs, 'Релизы', '#14b8a6');
    expect(added.created).not.toBeNull();
    expect(added.tagDefs.length).toBe(ws.tagDefs.length + 1);
    const createdId = added.created!.id;

    const renamed = updateTagDef(added.tagDefs, createdId, {
      label: 'Продакшн',
      color: '#ec4899',
    });
    expect(renamed.find((t) => t.id === createdId)).toEqual({
      id: createdId,
      label: 'Продакшн',
      color: '#ec4899',
    });

    ws = {
      ...ws,
      tagDefs: renamed,
      fileTags: { 'd:\\projects\\prismbar': [createdId] },
    };
    ws = openNewTab(ws, 'left', makeTagLocation(createdId));
    ws = deleteTagDef(ws, createdId);
    expect(ws.tagDefs.some((t) => t.id === createdId)).toBe(false);
    expect(ws.fileTags['d:\\projects\\prismbar']).toBeUndefined();
    expect(isNewTabLocation(getActiveTab(ws, 'left').path)).toBe(true);
  });

  it('rejects open-location handoff at 64-tab cap and requires committed active listing for ACK', () => {
    let ws = hydrateWorkspaceFromConfig(null, 'D:\\Folder0');
    for (let i = 1; i < 64; i += 1) {
      ws = openNewTab(ws, 'left', `D:\\Folder${i}`);
    }
    expect(ws.left.tabs).toHaveLength(64);

    // Unrelated new path when tab cap is full -> applied MUST be false (never hijack active tab!)
    const fullCapRes = applyOpenLocationHandoff(ws, 'C:\\Users\\loki2\\Downloads', 'C:\\Users\\loki2\\Downloads\\file.zip');
    expect(fullCapRes.applied).toBe(false);
    expect(fullCapRes.state).toBe(ws);

    // Matching already-open folder still succeeds by reusing that tab
    const reuseRes = applyOpenLocationHandoff(ws, 'D:\\Folder5', 'D:\\Folder5\\a.txt');
    expect(reuseRes.applied).toBe(true);
    expect(reuseRes.reusedTab).toBe(true);

    // Commit-time ACK verifier: pending until visible + listing committed + selection applied
    let ws2 = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    const applied = applyOpenLocationHandoff(
      ws2,
      MOCK_DEFAULT_PATH,
      `${MOCK_DEFAULT_PATH}\\ExplorerView.tsx`,
    );
    expect(applied.applied).toBe(true);
    ws2 = applied.state;
    const tx = {
      requestId: 'intercept-42',
      pane: applied.pane,
      tabId: applied.tabId,
      expectedDirKey: MOCK_DEFAULT_PATH.toLowerCase(),
      isNewTab: false,
      selectPath: `${MOCK_DEFAULT_PATH}\\ExplorerView.tsx`,
      afterFetchSeq: 2,
    };
    const mockListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    // Stale cached listing OR stale prior-tab error (fetchSeq <= afterFetchSeq) MUST stay pending!
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: mockListing, loading: false, error: null, fetchSeq: 2 }, true)).toBe('pending');
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: null, loading: false, error: 'Stale offline error', fetchSeq: 2 }, true)).toBe('pending');
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: mockListing, loading: false, error: null, fetchSeq: 3 }, false)).toBe('pending');
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: null, loading: true, error: null, fetchSeq: 3 }, true)).toBe('pending');
    // Fresh error (fetchSeq > afterFetchSeq) fails transaction cleanly
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: null, loading: false, error: 'Access denied', fetchSeq: 3 }, true)).toBe('ack_fail');
    // Fresh committed listing with selection applied acknowledges transaction cleanly
    expect(evaluateExplorerHandoffTx(tx, ws2, { listing: mockListing, loading: false, error: null, fetchSeq: 3 }, true)).toBe('ack_ok');

    // If user closes or switches away from the target tab before load finishes -> ack_fail!
    const switchedWs = openNewTab(ws2, 'left', 'C:\\Users');
    expect(evaluateExplorerHandoffTx(tx, switchedWs, { listing: mockListing, loading: false, error: null, fetchSeq: 3 }, true)).toBe('ack_fail');
  });

  it('resets tabs cleanly on close when restoreTabsOnOpen is false while preserving preferences and clearing persisted tabs', () => {
    let ws = hydrateWorkspaceFromConfig(
      {
        leftPane: {
          tabs: [
            { id: 't1', path: 'D:\\Projects\\PrismBar', viewMode: 'list', sortBy: 'name', sortDir: 'asc' },
            { id: 't2', path: 'C:\\Users\\loki2\\Downloads', viewMode: 'grid', sortBy: 'date', sortDir: 'desc' },
          ],
          activeTabId: 't2',
        },
        rightPane: {
          tabs: [{ id: 'r1', path: 'D:\\Archive', viewMode: 'list', sortBy: 'size', sortDir: 'desc' }],
          activeTabId: 'r1',
        },
        dualPane: true,
        activePane: 'right',
        sidebarCollapsed: true,
        showHidden: true,
        gridTileSize: 180,
        listZoomPct: 130,
        inspectorOpen: true,
        favorites: [{ id: 'fav1', label: 'PrismBar', path: 'D:\\Projects\\PrismBar' }],
        favoritesSeeded: true,
        folderSortPrefs: {
          'c:\\users\\loki2\\downloads': { sortBy: 'date', sortDir: 'desc', updatedAtMs: 1234 },
        },
        tagDefs: DEFAULT_EXPLORER_TAGS.map((t) => ({ ...t })),
        fileTags: { 'd:\\projects\\prismbar\\readme.md': ['red'] },
      },
      MOCK_DEFAULT_PATH,
    );

    const reset = resetWorkspaceTabsOnClose(ws);
    expect(reset.dualPane).toBe(false);
    expect(reset.activePane).toBe('left');
    expect(reset.left.tabs).toHaveLength(1);
    expect(isNewTabLocation(reset.left.tabs[0].path)).toBe(true);
    expect(reset.right.tabs).toHaveLength(0);
    expect(reset.closedTabs).toHaveLength(0);

    // Preferences & shared state strictly preserved
    expect(reset.favorites).toEqual(ws.favorites);
    expect(reset.tagDefs).toEqual(ws.tagDefs);
    expect(reset.fileTags).toEqual(ws.fileTags);
    expect(reset.folderSortPrefs).toEqual(ws.folderSortPrefs);
    expect(reset.showHidden).toBe(true);
    expect(reset.listZoomPct).toBe(130);
    expect(reset.gridTileSize).toBe(180);
    expect(reset.inspectorOpen).toBe(true);
    expect(reset.sidebarCollapsed).toBe(true);

    // Calling reset a second time on already-clean state is idempotent (same reference)
    expect(resetWorkspaceTabsOnClose(reset)).toBe(reset);

    // Serializing with clearPersistedTabs clears leftPane/rightPane tabs while keeping prefs
    const clearedPatch = serializeWorkspaceToPatch(reset, { clearPersistedTabs: true });
    expect(clearedPatch.leftPane?.tabs).toEqual([]);
    expect(clearedPatch.rightPane?.tabs).toEqual([]);
    expect(clearedPatch.dualPane).toBe(false);
    expect(clearedPatch.showHidden).toBe(true);
    expect(clearedPatch.listZoomPct).toBe(130);
    expect(clearedPatch.gridTileSize).toBe(180);
    expect(clearedPatch.inspectorOpen).toBe(true);
    expect(clearedPatch.folderSortPrefs).toEqual(ws.folderSortPrefs);
  });

  it('preserves active tab viewMode (grid/columns) across resetWorkspaceTabsOnClose and inherits it on in-place handoff', () => {
    // Single-pane grid mode survives close reset and carries into subsequent in-place handoff
    let gridWs = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    gridWs = setTabViewMode(gridWs, 'left', gridWs.left.activeTabId, 'grid');
    const resetGrid = resetWorkspaceTabsOnClose(gridWs);
    expect(resetGrid.left.tabs).toHaveLength(1);
    expect(isNewTabLocation(resetGrid.left.tabs[0].path)).toBe(true);
    expect(resetGrid.left.tabs[0].viewMode).toBe('grid');

    const handoffAfterGrid = applyOpenLocationHandoff(resetGrid, 'C:\\Users\\loki2\\windropper', null);
    expect(handoffAfterGrid.state.left.tabs).toHaveLength(1);
    expect(handoffAfterGrid.state.left.tabs[0].viewMode).toBe('grid');

    // Single-pane Miller columns mode survives close reset
    let colsWs = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    colsWs = setTabViewMode(colsWs, 'left', colsWs.left.activeTabId, 'columns');
    const resetCols = resetWorkspaceTabsOnClose(colsWs);
    expect(resetCols.left.tabs[0].viewMode).toBe('columns');

    // Dual-pane active grid preserves grid; dual-pane synthetic columns maps cleanly to list
    let dualGridWs = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    dualGridWs = toggleDualPane(dualGridWs, 'D:\\Archive');
    dualGridWs = setTabViewMode(dualGridWs, 'left', dualGridWs.left.activeTabId, 'grid');
    expect(resetWorkspaceTabsOnClose(dualGridWs).left.tabs[0].viewMode).toBe('grid');

    const dualColsSynthetic = {
      ...dualGridWs,
      left: {
        ...dualGridWs.left,
        tabs: dualGridWs.left.tabs.map((t) => ({ ...t, viewMode: 'columns' as const })),
      },
    };
    expect(resetWorkspaceTabsOnClose(dualColsSynthetic).left.tabs[0].viewMode).toBe('list');
  });

  it('replaces a sole clean explorer://newtab tab in-place on open_location handoff without leaving a dangling New Tab', () => {
    const freshWs = hydrateWorkspaceFromConfig(null, VIRTUAL_NEWTAB_URI);
    expect(freshWs.left.tabs).toHaveLength(1);
    const soleId = freshWs.left.tabs[0].id;

    const res = applyOpenLocationHandoff(
      freshWs,
      'C:\\Users\\loki2\\windropper',
      'C:\\Users\\loki2\\windropper\\README.md',
    );
    expect(res.applied).toBe(true);
    expect(res.reusedTab).toBe(false);
    expect(res.tabId).toBe(soleId);
    expect(res.state.left.tabs).toHaveLength(1);
    expect(res.state.left.tabs[0].path).toBe('C:\\Users\\loki2\\windropper');
    expect(res.state.left.tabs[0].history.entries).toEqual(['C:\\Users\\loki2\\windropper']);
    expect(res.state.left.tabs[0].selectedPaths).toEqual(['C:\\Users\\loki2\\windropper\\README.md']);

    // When 2+ tabs exist (even if active is newtab), handoff opens a new tab normally
    const multiWs = openNewTab(freshWs, 'left', 'D:\\Archive');
    const res2 = applyOpenLocationHandoff(multiWs, 'C:\\Users\\loki2\\windropper', null);
    expect(res2.applied).toBe(true);
    expect(res2.state.left.tabs).toHaveLength(3);
  });

  it('preserves pending reveal selection across same-dir null handoffs within 1500ms grace window', () => {
    const t0 = 10_000;
    const dirKey = 'c:\\users\\loki2\\downloads';
    const initial = resolvePendingSelectAfterHandoff(
      undefined,
      dirKey,
      'C:\\Users\\loki2\\Downloads\\archive.zip',
      t0,
    );
    expect(initial).toEqual({
      dirKey,
      selectPath: 'C:\\Users\\loki2\\Downloads\\archive.zip',
      at: t0,
    });

    // Late fallback `selectFile: null` for the SAME dir within 1500ms MUST preserve selection
    const kept = resolvePendingSelectAfterHandoff(initial ?? undefined, dirKey, null, t0 + 950);
    expect(kept).toEqual(initial);

    // Same-dir null handoff after grace window expires clears pending selection
    const expired = resolvePendingSelectAfterHandoff(initial ?? undefined, dirKey, null, t0 + 1600);
    expect(expired).toBeNull();

    // Null handoff targeting a DIFFERENT directory immediately clears pending selection
    const otherDir = resolvePendingSelectAfterHandoff(
      initial ?? undefined,
      'c:\\users\\loki2\\documents',
      null,
      t0 + 200,
    );
    expect(otherDir).toBeNull();

    // Explicit new selectPath replaces prior pending selection immediately
    const replaced = resolvePendingSelectAfterHandoff(
      initial ?? undefined,
      dirKey,
      'C:\\Users\\loki2\\Downloads\\other.pdf',
      t0 + 200,
    );
    expect(replaced?.selectPath).toBe('C:\\Users\\loki2\\Downloads\\other.pdf');
  });

  it('locks proportional Chrome/Edge tab-strip CSS rules and soft edge fade without rigid 112px clipping', async () => {
    const explorerCss = await readTextAsset('../styles/obsidian-explorer.css');
    expect(explorerCss).toMatch(/\.exp-tab-bar-group\s*\{[^}]*flex:\s*1\s+1\s+auto;/);
    expect(explorerCss).toMatch(/\.exp-tab-wrap\s*\{[^}]*flex:\s*1\s+1\s+176px;/);
    expect(explorerCss).toMatch(/\.exp-tab-wrap\s*\{[^}]*min-width:\s*64px;/);
    expect(explorerCss).toContain('.exp-tab-list.is-compact .exp-tab:not(.is-active) .exp-tab-close');
    expect(explorerCss).toContain('.exp-tab-list.has-fade-left');
    expect(explorerCss).toContain('mask-image: linear-gradient');
    expect(explorerCss).not.toMatch(/\.exp-tab\s*\{[^}]*min-width:\s*112px/);
    expect(explorerCss).not.toMatch(/transition:\s*all\b/);
    expect(explorerCss).not.toMatch(/(?<![\w-])ease-in(?![\w-])/);

    // Regression guards: crisp zero-blur tab close/enter + unmistakable active tab hierarchy
    expect(explorerCss).toMatch(/\.exp-tab-wrap\.is-closing\s*\{[^}]*overflow:\s*hidden;/);
    expect(explorerCss).not.toMatch(/\.exp-tab-wrap\.is-closing\s*\{[^}]*transform:\s*scale/);
    const expTabInBlock = explorerCss.match(/@keyframes expTabIn\s*\{[\s\S]*?\n\}/)?.[0] ?? '';
    expect(expTabInBlock).toContain('transform: none;');
    expect(expTabInBlock).not.toContain('scale(');
    expect(explorerCss).not.toMatch(/\.exp-tab:active\s*\{[^}]*scale\(/);
    expect(explorerCss).toMatch(/\.exp-tab\s*\{[^}]*background:\s*transparent;/);
    expect(explorerCss).toMatch(/\.exp-tab\.is-active\s*\{[^}]*box-shadow:/);
    expect(explorerCss).toContain('.exp-tab.is-active:not(.has-tag-color)::after');

    const viewHtml = renderToStaticMarkup(React.createElement(ExplorerView));
    expect(viewHtml).toContain('data-no-drag="true"');
  });

  it('supports Alt+1..9 direct tab activation via activateTabByIndex and keeps New Tab Hub filter chips intact across mixed/large recent sets', () => {
    let ws = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    ws = openNewTab(ws, 'left', 'C:\\Users\\Artyom\\Downloads');
    ws = openNewTab(ws, 'left', 'D:\\Archive');
    ws = openNewTab(ws, 'left', VIRTUAL_NEWTAB_URI);
    expect(ws.left.tabs).toHaveLength(4);

    ws = activateTabByIndex(ws, 'left', 0, false);
    expect(ws.left.activeTabId).toBe(ws.left.tabs[0].id);

    ws = activateTabByIndex(ws, 'left', 2, false);
    expect(ws.left.activeTabId).toBe(ws.left.tabs[2].id);

    // Alt+9 jumps directly to the last tab regardless of tab count
    ws = activateTabByIndex(ws, 'left', 8, true);
    expect(ws.left.activeTabId).toBe(ws.left.tabs[3].id);

    // Out-of-bounds index leaves state unchanged cleanly
    const same = activateTabByIndex(ws, 'left', 7, false);
    expect(same.left.activeTabId).toBe(ws.left.tabs[3].id);

    // Regression test for disappearing Recent Files filter chips (screenshot 75caceb1):
    // 1) Mixed uncategorized (.log/.gitignore) + single category (.txt) still shows Все | Документы
    const tagDefsMap = new Map(DEFAULT_EXPLORER_TAGS.map((t) => [t.id, t]));
    const mockListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    const mixedTxtAndLog = [
      { name: 'deploy.txt', path: 'C:\\Downloads\\deploy.txt', isDir: false, isHidden: false, sizeBytes: 1800, modifiedMs: 1000, extension: 'txt', category: 'document', hasPreview: false },
      { name: '.gitignore', path: 'C:\\proj\\.gitignore', isDir: false, isHidden: false, sizeBytes: 2300, modifiedMs: 990, extension: '', category: 'file', hasPreview: false },
      { name: 'handy.log', path: 'C:\\logs\\handy.log', isDir: false, isHidden: false, sizeBytes: 4200, modifiedMs: 980, extension: 'log', category: 'file', hasPreview: false },
    ];
    const mixedHtml = renderToStaticMarkup(
      React.createElement(ExplorerNewTabHub, {
        paneId: 'left',
        activeTabId: 'tab-1',
        isActivePane: true,
        visitedFolders: [],
        recentFiles: mixedTxtAndLog,
        drives: mockListing.drives,
        quickRoots: mockListing.quickRoots,
        favorites: [],
        tagDefs: DEFAULT_EXPLORER_TAGS,
        tagDefsMap,
        tagCountsMap: {},
        fileTags: {},
        onNavigate: () => {},
        onOpenFile: () => {},
        onRevealFileFolder: () => {},
        onDismissVisitedFolder: () => {},
      }),
    );
    expect(mixedHtml).toContain('exp-hub-filter-pills');
    expect(mixedHtml).toContain('>Все<');
    expect(mixedHtml).toContain('>Документы<');

    // 2) Full recent list (>8 items where items 1..8 are .txt and item 9 is .png) MUST still show Изображения chip
    const tenRecent = [
      ...Array.from({ length: 8 }, (_, i) => ({
        name: `note-${i}.txt`,
        path: `C:\\Downloads\\note-${i}.txt`,
        isDir: false,
        isHidden: false,
        sizeBytes: 1024,
        modifiedMs: 2000 - i,
        extension: 'txt',
        category: 'document' as const,
        hasPreview: false,
      })),
      {
        name: 'preview.png',
        path: 'C:\\Pictures\\preview.png',
        isDir: false,
        isHidden: false,
        sizeBytes: 240_000,
        modifiedMs: 1500,
        extension: 'png',
        category: 'image' as const,
        hasPreview: true,
      },
    ];
    const deepHtml = renderToStaticMarkup(
      React.createElement(ExplorerNewTabHub, {
        paneId: 'left',
        activeTabId: 'tab-2',
        isActivePane: true,
        visitedFolders: [],
        recentFiles: tenRecent,
        drives: mockListing.drives,
        quickRoots: mockListing.quickRoots,
        favorites: [],
        tagDefs: DEFAULT_EXPLORER_TAGS,
        tagDefsMap,
        tagCountsMap: {},
        fileTags: {},
        onNavigate: () => {},
        onOpenFile: () => {},
        onRevealFileFolder: () => {},
        onDismissVisitedFolder: () => {},
      }),
    );
    expect(deepHtml).toContain('>Документы<');
    expect(deepHtml).toContain('>Изображения<');
  });
});
