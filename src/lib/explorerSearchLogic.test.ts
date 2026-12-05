import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  applyExplorerFilters,
  collectVisibleWatchedPaths,
  countActiveFilters,
  createMillerTrail,
  DEFAULT_EXPLORER_FILTER,
  doesWatcherEventAffectPath,
  findTypeAheadMatchIndex,
  formatRelativeSubpath,
  getMillerDeepestDir,
  hasActiveFilters,
  isPathWithinDir,
  isSearchOrFilterActive,
  millerSelectDirectory,
  millerSelectFile,
  reconcileSelectionAfterRefresh,
  syncMillerTrailToPath,
} from './explorerSearchLogic';
import {
  computeMockFolderSize,
  computeMockSha256,
  getMockDirectoryListing,
  getMockItemInspectorDetails,
  hydrateWorkspaceFromConfig,
  MOCK_DEFAULT_PATH,
  MOCK_STRESS_10K_PATH,
  searchMockSubfolders,
  setTabViewMode,
  toggleDualPane,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
} from './explorerSessionLogic';
import { FileInspector } from '../components/explorer/FileInspector';
import { SearchFilterPopover } from '../components/explorer/SearchFilterPopover';
import { MillerColumnsView } from '../components/explorer/MillerColumnsView';
import type { FileEntry } from './fileExplorerLogic';

describe('Obsidian Explorer search, filters, Miller Columns & watcher logic (Story 2.2)', () => {
  it('filters 10,500-entry stress directory in-memory fast with RU<->EN layout swap and Type/Size/Date filters', () => {
    const stress = getMockDirectoryListing(MOCK_STRESS_10K_PATH);
    expect(stress.entries).toHaveLength(10_500);

    const sampleTarget = stress.entries.find(
      (e) => !e.isDir && e.category === 'code' && e.sizeBytes < 100 * 1024,
    )!;
    expect(sampleTarget).toBeDefined();

    const t0 = performance.now();
    const filtered = applyExplorerFilters(stress.entries, {
      ...DEFAULT_EXPLORER_FILTER,
      query: sampleTarget.name.slice(0, 6),
      category: 'code',
      sizePreset: 'tiny',
    });
    const elapsedMs = performance.now() - t0;

    expect(filtered.length).toBeGreaterThan(0);
    expect(filtered.some((e) => e.path === sampleTarget.path)).toBe(true);
    expect(filtered.every((e) => e.category === 'code' && e.sizeBytes < 100 * 1024)).toBe(true);
    // Warm budget check (generous margin for slow CI while validating O(n) precompiled scan)
    expect(elapsedMs).toBeLessThan(80);

    // RU -> EN layout swap ("еруьу" == "theme" on Russian keyboard)
    const rootListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    const ruSwapMatches = applyExplorerFilters(rootListing.entries, {
      ...DEFAULT_EXPLORER_FILTER,
      query: 'еруьу',
    });
    expect(ruSwapMatches.map((e) => e.name)).toContain('theme.json');

    // Type + Size + Date filter counters
    expect(hasActiveFilters(DEFAULT_EXPLORER_FILTER)).toBe(false);
    expect(countActiveFilters(DEFAULT_EXPLORER_FILTER)).toBe(0);
    expect(isSearchOrFilterActive(DEFAULT_EXPLORER_FILTER)).toBe(false);

    const active = {
      ...DEFAULT_EXPLORER_FILTER,
      query: 'theme',
      category: 'code' as const,
      sizePreset: 'tiny' as const,
      datePreset: 'week' as const,
    };
    expect(hasActiveFilters(active)).toBe(true);
    expect(countActiveFilters(active)).toBe(3);
    expect(isSearchOrFilterActive(active)).toBe(true);

    const matchedTheme = applyExplorerFilters(rootListing.entries, active);
    expect(matchedTheme.map((e) => e.name)).toContain('theme.json');
  });

  it('manages Miller Columns drill-down trail, file focus truncation, path syncing, and virtual root collapse', () => {
    let trail = createMillerTrail(MOCK_DEFAULT_PATH);
    expect(trail.columnPaths).toEqual([MOCK_DEFAULT_PATH]);
    expect(trail.activeColIndex).toBe(0);
    expect(getMillerDeepestDir(trail, MOCK_DEFAULT_PATH)).toBe(MOCK_DEFAULT_PATH);

    // Drill down 3 levels: src -> components -> explorer
    trail = millerSelectDirectory(trail, 0, `${MOCK_DEFAULT_PATH}\\src`);
    expect(trail.columnPaths).toEqual([MOCK_DEFAULT_PATH, `${MOCK_DEFAULT_PATH}\\src`]);
    expect(trail.activeColIndex).toBe(0);

    trail = millerSelectDirectory(trail, 1, `${MOCK_DEFAULT_PATH}\\src\\components`, {
      focusChild: true,
    });
    expect(trail.activeColIndex).toBe(2);
    trail = millerSelectDirectory(trail, 2, `${MOCK_DEFAULT_PATH}\\src\\components\\explorer`);
    expect(trail.columnPaths).toHaveLength(4);
    expect(getMillerDeepestDir(trail, MOCK_DEFAULT_PATH)).toBe(
      `${MOCK_DEFAULT_PATH}\\src\\components\\explorer`,
    );

    // Selecting a file in column 3 focuses it without adding another column
    const filePath = `${MOCK_DEFAULT_PATH}\\src\\components\\explorer\\ExplorerView.tsx`;
    trail = millerSelectFile(trail, 3, filePath);
    expect(trail.columnPaths).toHaveLength(4);
    expect(trail.focusedEntryPath).toBe(filePath);
    expect(trail.focusedIsFile).toBe(true);

    // Clicking an earlier file in column 0 collapses deeper columns to the right cleanly
    const rootFile = `${MOCK_DEFAULT_PATH}\\theme.json`;
    trail = millerSelectFile(trail, 0, rootFile);
    expect(trail.columnPaths).toEqual([MOCK_DEFAULT_PATH]);
    expect(trail.focusedEntryPath).toBe(rootFile);

    // Syncing to a virtual root always collapses to a single column
    const virt = syncMillerTrailToPath(trail, VIRTUAL_RECENT_URI);
    expect(virt.columnPaths).toEqual([VIRTUAL_RECENT_URI]);
    expect(virt.focusedEntryPath).toBeNull();
  });

  it('collects only visible non-virtual watched paths and preserves surviving selection on refresh', () => {
    // Dual-pane skips virtual URIs and deduplicates
    const baseWs = hydrateWorkspaceFromConfig(null, MOCK_DEFAULT_PATH);
    const dualWs = toggleDualPane(baseWs, VIRTUAL_TRASH_URI);
    expect(collectVisibleWatchedPaths(dualWs, null)).toEqual([MOCK_DEFAULT_PATH]);

    const dualRealWs = toggleDualPane(baseWs, 'D:\\Archive');
    expect(collectVisibleWatchedPaths(dualRealWs, null)).toEqual([
      MOCK_DEFAULT_PATH,
      'D:\\Archive',
    ]);

    // Miller Columns watches every open column
    const colWs = setTabViewMode(baseWs, 'left', baseWs.left.tabs[0].id, 'columns');
    const colTrail = millerSelectDirectory(
      createMillerTrail(MOCK_DEFAULT_PATH),
      0,
      `${MOCK_DEFAULT_PATH}\\src`,
    );
    expect(collectVisibleWatchedPaths(colWs, colTrail)).toEqual([
      MOCK_DEFAULT_PATH,
      `${MOCK_DEFAULT_PATH}\\src`,
    ]);

    // Watcher event matching is case/slash normalized
    expect(doesWatcherEventAffectPath(['d:/projects/prismbar/'], MOCK_DEFAULT_PATH)).toBe(true);
    expect(doesWatcherEventAffectPath(['D:\\Archive'], MOCK_DEFAULT_PATH)).toBe(false);

    // Selection reconciliation keeps surviving entries and drops deleted ones
    const entries: FileEntry[] = [
      {
        name: 'a.txt',
        path: 'D:\\Test\\a.txt',
        isDir: false,
        isHidden: false,
        sizeBytes: 10,
        modifiedMs: 1,
        extension: 'txt',
        category: 'document',
        hasPreview: false,
      },
      {
        name: 'c.txt',
        path: 'D:\\Test\\c.txt',
        isDir: false,
        isHidden: false,
        sizeBytes: 20,
        modifiedMs: 2,
        extension: 'txt',
        category: 'document',
        hasPreview: false,
      },
    ];
    const rec = reconcileSelectionAfterRefresh(
      ['D:\\Test\\a.txt', 'D:\\Test\\deleted.txt', 'D:\\Test\\c.txt'],
      'D:\\Test\\deleted.txt',
      entries,
    );
    expect(rec.selectedPaths).toEqual(['D:\\Test\\a.txt', 'D:\\Test\\c.txt']);
    expect(rec.anchorPath).toBe('D:\\Test\\a.txt');

    expect(formatRelativeSubpath(MOCK_DEFAULT_PATH, `${MOCK_DEFAULT_PATH}\\theme.json`)).toBe('');
    expect(
      formatRelativeSubpath(
        MOCK_DEFAULT_PATH,
        `${MOCK_DEFAULT_PATH}\\src\\components\\ExplorerView.tsx`,
      ),
    ).toBe('src\\components');

    // isPathWithinDir handles Windows drive roots, POSIX roots, nested dirs, and sibling collisions
    expect(isPathWithinDir('c:\\users\\demo', 'c:\\')).toBe(true);
    expect(isPathWithinDir('c:\\', 'c:\\')).toBe(true);
    expect(isPathWithinDir('d:\\archive', 'c:\\')).toBe(false);
    expect(isPathWithinDir('/users/alex/docs', '/')).toBe(true);
    expect(isPathWithinDir('/users/alex/docs', '/users/alex')).toBe(true);
    expect(isPathWithinDir('/users/alex2', '/users/alex')).toBe(false);
    expect(isPathWithinDir('d:\\projects\\prismbar2', 'd:\\projects\\prismbar')).toBe(false);
  });

  it('provides mock inspector details, deterministic cached SHA-256, folder sizes, and recursive subfolder search', () => {
    const filePath = `${MOCK_DEFAULT_PATH}\\theme.json`;
    const details = getMockItemInspectorDetails(filePath);
    expect(details.isDir).toBe(false);
    expect(details.isBinary).toBe(false);
    expect(details.textPreview).toContain('architectural-obsidian');

    const sha1 = computeMockSha256(filePath);
    expect(sha1.hash).toMatch(/^[0-9a-f]{64}$/);
    expect(sha1.cached).toBe(false);
    const sha2 = computeMockSha256(filePath);
    expect(sha2.hash).toBe(sha1.hash);
    expect(sha2.cached).toBe(true);

    const fsize = computeMockFolderSize(`${MOCK_DEFAULT_PATH}\\src`);
    expect(fsize.sizeBytes).toBeGreaterThan(0);
    expect(fsize.itemCount).toBeGreaterThan(0);

    const subHits = searchMockSubfolders(MOCK_DEFAULT_PATH, {
      query: 'Inspector',
      showHidden: false,
    });
    expect(subHits.some((m) => m.entry.name === 'FileInspector.tsx')).toBe(true);
    expect(subHits.find((m) => m.entry.name === 'FileInspector.tsx')?.relativeDir).toBe(
      'src\\components\\explorer',
    );
  });

  it('renders FileInspector, SearchFilterPopover, and MillerColumnsView cleanly without dead placeholders or emoji', () => {
    const emojiRe = /\p{Extended_Pictographic}/u;
    const rootListing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    const sampleFile = rootListing.entries.find((e) => e.name === 'theme.json')!;
    const details = getMockItemInspectorDetails(sampleFile.path);
    const sha = computeMockSha256(sampleFile.path);

    const inspectorHtml = renderToStaticMarkup(
      React.createElement(FileInspector, {
        variant: 'sidebar',
        selectedEntries: [sampleFile],
        currentFolderPath: MOCK_DEFAULT_PATH,
        details,
        detailsLoading: false,
        detailsError: null,
        previewThumbUri: null,
        sha256: sha,
        sha256Computing: false,
        sha256Error: null,
        folderSize: null,
        folderSizeComputing: false,
        onComputeSha256: () => {},
        onCancelSha256: () => {},
        onCopyText: () => {},
        onComputeFolderSize: () => {},
        onCancelFolderSize: () => {},
        onClose: () => {},
      }),
    );
    expect(inspectorHtml).not.toMatch(emojiRe);
    expect(inspectorHtml).not.toContain('Инспектор');
    expect(inspectorHtml).toContain('SHA-256');
    expect(inspectorHtml).toContain('theme.json');
    expect(inspectorHtml).toContain(sha.hash);
    expect(inspectorHtml).not.toContain('Открыть');
    expect(inspectorHtml).not.toContain('Быстрый просмотр');
    expect(inspectorHtml).not.toContain('Кто держит файл?');

    const popoverHtml = renderToStaticMarkup(
      React.createElement(SearchFilterPopover, {
        anchorLeft: 400,
        anchorTop: 90,
        filter: DEFAULT_EXPLORER_FILTER,
        isVirtualRoot: false,
        onChange: () => {},
        onReset: () => {},
      }),
    );
    expect(popoverHtml).not.toMatch(emojiRe);
    expect(popoverHtml).toContain('Текущая папка');
    expect(popoverHtml).toContain('Включая подпапки');
    expect(popoverHtml).toContain('Тип файла');
    expect(popoverHtml).toContain('Размер');
    expect(popoverHtml).toContain('Изменён');

    const trail = createMillerTrail(MOCK_DEFAULT_PATH);
    const millerHtml = renderToStaticMarkup(
      React.createElement(MillerColumnsView, {
        trail,
        columnRecords: {
          [MOCK_DEFAULT_PATH.toLowerCase()]: {
            listing: rootListing,
            loading: false,
            error: null,
          },
        },
        rowHeight: 36,
        thumbMap: {},
        folderSizeMap: {},
        showFolderSizes: false,
        focusedEntry: sampleFile,
        inspectorDetails: details,
        inspectorLoading: false,
        inspectorError: null,
        inspectorThumbUri: null,
        sha256: sha,
        sha256Computing: false,
        sha256Error: null,
        folderSizeComputing: false,
        onSelectItem: () => {},
        onOpenEntry: () => {},
        onFocusColumn: () => {},
        onRetryColumn: () => {},
        onComputeSha256: () => {},
        onCancelSha256: () => {},
        onCopyText: () => {},
        onComputeFolderSize: () => {},
        onCancelFolderSize: () => {},
        onVisibleEntriesChange: () => {},
      }),
    );
    expect(millerHtml).not.toMatch(emojiRe);
    expect(millerHtml).toContain('exp-miller-wrap');
    expect(millerHtml).toContain('theme.json');

    // Stale details from another file must NOT leak into FileInspector for a newly selected entry
    const otherFile = rootListing.entries.find((e) => e.name === 'file_explorer.rs')!;
    const staleGuardedHtml = renderToStaticMarkup(
      React.createElement(FileInspector, {
        variant: 'sidebar',
        selectedEntries: [otherFile],
        currentFolderPath: MOCK_DEFAULT_PATH,
        details, // intentionally stale theme.json details!
        detailsLoading: true,
        detailsError: null,
        previewThumbUri: null,
        sha256: null,
        sha256Computing: false,
        sha256Error: null,
        folderSize: null,
        folderSizeComputing: false,
        onComputeSha256: () => {},
        onCancelSha256: () => {},
        onCopyText: () => {},
        onComputeFolderSize: () => {},
        onCancelFolderSize: () => {},
      }),
    );
    expect(staleGuardedHtml).toContain('file_explorer.rs');
    expect(staleGuardedHtml).not.toContain('architectural-obsidian');
    expect(staleGuardedHtml).not.toContain(sha.hash);

    // Truncated folder sizes in MillerColumnsView render "> " prefix cleanly
    const srcFolder = rootListing.entries.find((e) => e.name === 'src')!;
    const truncMillerHtml = renderToStaticMarkup(
      React.createElement(MillerColumnsView, {
        trail,
        columnRecords: {
          [MOCK_DEFAULT_PATH.toLowerCase()]: {
            listing: rootListing,
            loading: false,
            error: null,
          },
        },
        rowHeight: 36,
        thumbMap: {},
        folderSizeMap: {
          [srcFolder.path.toLowerCase()]: {
            requestId: 'list:1',
            path: srcFolder.path,
            sizeBytes: 2048,
            itemCount: 250_000,
            truncated: true,
            cached: false,
            done: true,
            error: null,
          },
        },
        showFolderSizes: true,
        focusedEntry: null,
        inspectorDetails: null,
        inspectorLoading: false,
        inspectorError: null,
        inspectorThumbUri: null,
        sha256: null,
        sha256Computing: false,
        sha256Error: null,
        folderSizeComputing: false,
        onSelectItem: () => {},
        onOpenEntry: () => {},
        onFocusColumn: () => {},
        onRetryColumn: () => {},
        onComputeSha256: () => {},
        onCancelSha256: () => {},
        onCopyText: () => {},
        onComputeFolderSize: () => {},
        onCancelFolderSize: () => {},
        onVisibleEntriesChange: () => {},
      }),
    );
    expect(truncMillerHtml).toContain('&gt; 2 КБ');
  });

  it('jumps to matching entries with Windows-style in-folder type-ahead & repeated-key cycling', () => {
    const mockEntries = getMockDirectoryListing(MOCK_DEFAULT_PATH).entries;
    const names = mockEntries.map((e) => e.name);
    const themeIdx = names.indexOf('theme.json');
    expect(themeIdx).toBeGreaterThanOrEqual(0);

    // Multi-char prefix jump
    expect(findTypeAheadMatchIndex(mockEntries, 'th', -1, false)).toBe(themeIdx);

    // Repeated single-char cycling across entries starting with the same letter
    const sIndices = mockEntries
      .map((e, i) => (e.name.toLowerCase().startsWith('s') ? i : -1))
      .filter((i) => i >= 0);
    if (sIndices.length >= 2) {
      const first = findTypeAheadMatchIndex(mockEntries, 's', -1, false);
      expect(first).toBe(sIndices[0]);
      const second = findTypeAheadMatchIndex(mockEntries, 's', first, true);
      expect(second).toBe(sIndices[1]);
    }

    // Substring fallback for multi-char queries when no prefix matches
    const subIdx = findTypeAheadMatchIndex(mockEntries, 'json', -1, false);
    expect(subIdx).toBeGreaterThanOrEqual(0);
    expect(mockEntries[subIdx].name.toLowerCase()).toContain('json');
  });
});
