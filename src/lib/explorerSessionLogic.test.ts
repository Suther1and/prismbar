/// <reference types="vite/client" />
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import mainSrc from '../main.tsx?raw';
import { computeVirtualGridRange, computeVirtualListRange } from './fileExplorerLogic';
import {
  activateTab,
  applyOpenLocationHandoff,
  applySelectionClick,
  clampGridTileSize,
  closeTab,
  computeGridRowHeightForTileSize,
  createExplorerTab,
  cycleActiveTab,
  deriveTabLabel,
  getActiveTab,
  getMockDirectoryListing,
  getMockSubfolders,
  GRID_TILE_DEFAULT_PX,
  GRID_TILE_MAX_PX,
  GRID_TILE_MIN_PX,
  hydrateWorkspaceFromConfig,
  isVirtualLocation,
  MOCK_DEFAULT_PATH,
  MOCK_EMPTY_PATH,
  MOCK_STRESS_10K_PATH,
  navigateTabInPane,
  openNewTab,
  pinFavorite,
  reopenLastClosedTab,
  reorderFavorites,
  reorderTabs,
  serializeWorkspaceToPatch,
  setTabViewMode,
  stepGridTileSize,
  switchActivePane,
  toggleDualPane,
  unpinFavorite,
  VIRTUAL_NETWORK_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
} from './explorerSessionLogic';
import { RESIZE_HANDLES } from './shellHostLogic';
import { ExplorerView } from '../components/explorer/ExplorerView';
import { renderFileCategoryIcon } from '../components/explorer/explorerIcons';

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

  it('clamps Ctrl+Wheel grid zoom strictly within 92..=156px and computes consistent row heights', () => {
    expect(clampGridTileSize(50)).toBe(GRID_TILE_MIN_PX);
    expect(clampGridTileSize(300)).toBe(GRID_TILE_MAX_PX);
    expect(clampGridTileSize(Number.NaN)).toBe(GRID_TILE_DEFAULT_PX);

    const zoomedIn = stepGridTileSize(124, -120);
    expect(zoomedIn).toBe(132);
    const zoomedOut = stepGridTileSize(124, 120);
    expect(zoomedOut).toBe(116);
    expect(stepGridTileSize(GRID_TILE_MIN_PX, 120)).toBe(GRID_TILE_MIN_PX);
    expect(stepGridTileSize(GRID_TILE_MAX_PX, -120)).toBe(GRID_TILE_MAX_PX);
    expect(computeGridRowHeightForTileSize(92)).toBe(Math.round(92 * 0.625) + 78);
    expect(computeGridRowHeightForTileSize(124)).toBe(Math.round(124 * 0.625) + 78);
    expect(computeGridRowHeightForTileSize(156)).toBe(Math.round(156 * 0.625) + 78);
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

    // Core Story 2.1 + 2.2 navigation surfaces present
    expect(html).toContain('Избранное');
    expect(html).toContain('Недавние');
    expect(html).toContain('Диски');
    expect(html).toContain('Корзина');
    expect(html).toContain('Сеть');
    expect(html).toContain('Список');
    expect(html).toContain('Сетка');
    expect(html).toContain('Колонки');
    expect(html).toContain('2 панели');
    expect(html).toContain('Инспектор');

    // Live Story 2.3 "+ Создать" and Story 2.5 QuickLook eye trigger are present; Story 3.4 Lock Inspector remains absent
    expect(html).toContain('Создать');
    expect(html).toContain('data-quicklook-trigger="true"');
    expect(html).not.toContain('Кто держит файл?');

    // CSS invariants: @container <560px narrow folding, <70% WCAG scrim, Architectural Obsidian surfaces, zero vertical hover jump
    expect(explorerCss).toContain('@container (max-width: 560px)');
    expect(explorerCss).toContain('container-type: inline-size');
    expect(explorerCss).not.toContain('translateY(-');
    expect(themesCss).toContain('.exp-pane-viewport');
    expect(themesCss).toContain('.exp-list-surface');
    expect(themesCss).toContain('.exp-grid-surface');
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
});
