import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import {
  buildExplorerContextMenuItems,
  clampContextMenuPosition,
  computeSlidingTrackOffset,
  firstEnabledMenuIndex,
  getArchiveExtractFolderName,
  getParentDir,
  isCodeOrTextFile,
  isDriveRootPath,
  isExecutableOrScript,
  isExtractableArchive,
  isRealFsPath,
  isZipFile,
  lastEnabledMenuIndex,
  MAX_HYDRATED_CONTEXT_VERBS,
  stepMenuHighlightIndex,
  type ContextMenuActionItem,
  type ExplorerContextMenuBuildContext,
} from './explorerContextMenuLogic';
import {
  DEFAULT_EXPLORER_TAGS,
  getMockDirectoryListing,
  makeTagLocation,
  mockCompressToZip,
  mockExtractZip,
  mockGetContextMenuExtras,
  mockResolveTransferConflict,
  resetMockFileSystem,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
} from './explorerSessionLogic';
import type { ContextMenuExtras, FileEntry, TransferProgressEvent } from './ipc';
import { ExplorerContextMenu } from '../components/explorer/ExplorerContextMenu';
import { TransferProgressCard } from '../components/explorer/TransferProgressCard';

const EMOJI_RE = /\p{Extended_Pictographic}/u;

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

function mkEntry(partial: Partial<FileEntry> & { name: string; path: string }): FileEntry {
  const isDir = partial.isDir ?? false;
  const dot = partial.name.lastIndexOf('.');
  const ext = isDir ? '' : (partial.extension ?? (dot > 0 ? partial.name.slice(dot + 1).toLowerCase() : ''));
  return {
    name: partial.name,
    path: partial.path,
    isDir,
    isHidden: partial.isHidden ?? false,
    sizeBytes: isDir ? 0 : (partial.sizeBytes ?? 1024),
    modifiedMs: partial.modifiedMs ?? 1_764_000_000_000,
    extension: ext,
    category: partial.category ?? (isDir ? 'folder' : 'file'),
    hasPreview: partial.hasPreview ?? false,
  };
}

function actionIds(ctx: ExplorerContextMenuBuildContext): string[] {
  return buildExplorerContextMenuItems(ctx)
    .filter((it): it is ContextMenuActionItem => it.kind === 'action')
    .map((it) => it.id);
}

function findAction(ctx: ExplorerContextMenuBuildContext, id: string): ContextMenuActionItem | undefined {
  return buildExplorerContextMenuItems(ctx).find(
    (it): it is ContextMenuActionItem => it.kind === 'action' && it.id === id,
  );
}

const BASE_CTX: ExplorerContextMenuBuildContext = {
  targetKind: 'item',
  dirPath: 'D:\\Projects\\PrismBar',
  entries: [],
  hasClipboardFiles: false,
  dualPane: false,
  isPinnedFolder: false,
  showHidden: false,
  sortBy: 'name',
  sortDir: 'asc',
  viewMode: 'list',
  extras: null,
  extrasLoading: false,
  panel: 'root',
};

describe('Story 2.4: Context Menu Classifiers & Pure Matrix', () => {
  it('classifies ZIP, executables/scripts, code/text, real paths, and drive roots accurately', () => {
    expect(isZipFile(mkEntry({ name: 'bundle.ZIP', path: 'D:\\bundle.ZIP' }))).toBe(true);
    expect(isZipFile(mkEntry({ name: 'bundle.zip', path: 'D:\\bundle.zip', isDir: true }))).toBe(false);
    expect(isZipFile(mkEntry({ name: 'spec.pdf', path: 'D:\\spec.pdf' }))).toBe(false);

    for (const exe of ['app.exe', 'setup.msi', 'run.bat', 'run.cmd', 'script.ps1', 'PrismBar.lnk']) {
      expect(isExecutableOrScript(mkEntry({ name: exe, path: `D:\\${exe}` }))).toBe(true);
    }
    expect(isExecutableOrScript(mkEntry({ name: 'readme.md', path: 'D:\\readme.md' }))).toBe(false);

    expect(isCodeOrTextFile(mkEntry({ name: 'ExplorerView.tsx', path: 'D:\\ExplorerView.tsx', category: 'code' }))).toBe(true);
    expect(isCodeOrTextFile(mkEntry({ name: 'notes.md', path: 'D:\\notes.md', category: 'document' }))).toBe(true);
    expect(isCodeOrTextFile(mkEntry({ name: 'photo.png', path: 'D:\\photo.png', category: 'image' }))).toBe(false);

    expect(isRealFsPath('D:\\Projects\\PrismBar')).toBe(true);
    expect(isRealFsPath(VIRTUAL_RECENT_URI)).toBe(false);
    expect(isRealFsPath(VIRTUAL_TRASH_URI)).toBe(false);
    expect(isRealFsPath('')).toBe(false);

    expect(isDriveRootPath('C:\\')).toBe(true);
    expect(isDriveRootPath('D:')).toBe(true);
    expect(isDriveRootPath('D:\\Projects')).toBe(false);
  });

  it('builds single-file (.pdf) menu with hydrated Windows Shell verbs and zero dead Story 2.5/3.4 stubs', () => {
    const pdf = mkEntry({
      name: 'PrismBar-2.0-spec.pdf',
      path: 'D:\\Projects\\PrismBar\\PrismBar-2.0-spec.pdf',
      category: 'document',
    });
    const extras = mockGetContextMenuExtras([pdf.path], 'D:\\Projects\\PrismBar');
    const ctx: ExplorerContextMenuBuildContext = { ...BASE_CTX, entries: [pdf], extras };
    const ids = actionIds(ctx);

    expect(ids).toContain('open');
    expect(ids).toContain('open-with');
    expect(ids).toContain('shell-verb:shell:pdfelement-edit');
    expect(ids).toContain('cut');
    expect(ids).toContain('copy');
    expect(ids).toContain('rename');
    expect(ids).toContain('zip-compress');
    expect(ids).toContain('copy-path');
    expect(ids).toContain('properties');
    expect(ids).toContain('trash');
    expect(ids).toContain('native-shell');

    // Absent for plain PDF
    expect(ids).not.toContain('run-as-admin');
    expect(ids).not.toContain('zip-extract');
    expect(ids).not.toContain('open-new-tab');
    expect(ids).not.toContain('paste-into');
    expect(ids).not.toContain('quick-look');
    expect(ids).not.toContain('inspect-lock');
  });

  it('shows Run as Administrator for .exe/.ps1 and Extract Archive Here for .zip', () => {
    const exe = mkEntry({ name: 'PrismBar.exe', path: 'D:\\Projects\\PrismBar\\PrismBar.exe', category: 'app' });
    expect(actionIds({ ...BASE_CTX, entries: [exe] })).toContain('run-as-admin');

    const zip = mkEntry({ name: 'PrismBar-portable.zip', path: 'D:\\Projects\\PrismBar\\PrismBar-portable.zip', category: 'archive' });
    const zipIds = actionIds({ ...BASE_CTX, entries: [zip] });
    expect(zipIds).toContain('zip-extract');
    expect(zipIds).toContain('zip-compress');
  });

  it('builds folder menu with open-new-tab, paste-into clipboard state, terminal, pin/unpin, and editors', () => {
    const dir = mkEntry({ name: 'src', path: 'D:\\Projects\\PrismBar\\src', isDir: true });
    const extras = mockGetContextMenuExtras([dir.path], 'D:\\Projects\\PrismBar');
    const unpinnedCtx: ExplorerContextMenuBuildContext = {
      ...BASE_CTX,
      entries: [dir],
      extras,
      hasClipboardFiles: false,
      isPinnedFolder: false,
    };

    expect(actionIds(unpinnedCtx)).toEqual(
      expect.arrayContaining([
        'open',
        'open-new-tab',
        'shell-verb:editor:vscode',
        'shell-verb:reg:git_bash',
        'paste-into',
        'open-terminal',
        'toggle-pin',
        'zip-compress',
        'native-shell',
      ]),
    );
    expect(findAction(unpinnedCtx, 'paste-into')?.disabled).toBe(true);
    expect(findAction(unpinnedCtx, 'toggle-pin')?.label).toBe('Закрепить в избранном');

    const pinnedWithClipCtx: ExplorerContextMenuBuildContext = {
      ...unpinnedCtx,
      hasClipboardFiles: true,
      isPinnedFolder: true,
    };
    expect(findAction(pinnedWithClipCtx, 'paste-into')?.disabled).toBe(false);
    expect(findAction(pinnedWithClipCtx, 'toggle-pin')?.label).toBe('Открепить из избранного');
  });

  it('switches Rename to Batch Rename on multi-selection and includes Copy to Second Pane when F3 dual-pane is active', () => {
    const a = mkEntry({ name: 'ExplorerView.tsx', path: 'D:\\Projects\\PrismBar\\ExplorerView.tsx', category: 'code' });
    const b = mkEntry({ name: 'theme.json', path: 'D:\\Projects\\PrismBar\\theme.json', category: 'code' });
    const ctx: ExplorerContextMenuBuildContext = {
      ...BASE_CTX,
      entries: [a, b],
      dualPane: true,
    };
    const ids = actionIds(ctx);
    expect(findAction(ctx, 'rename')?.label).toBe('Пакетное переименование…');
    expect(ids).toContain('zip-compress');
    expect(ids).toContain('copy-to-other-pane');
    expect(ids).not.toContain('open-with');
    expect(ids).not.toContain('zip-extract');
  });

  it('builds empty-canvas menu with 1-level sub-panels (create-file, sort, view) and guards virtual URIs', () => {
    const realCanvas: ExplorerContextMenuBuildContext = {
      ...BASE_CTX,
      targetKind: 'canvas',
      entries: [],
      hasClipboardFiles: true,
      showHidden: true,
      extras: mockGetContextMenuExtras([], 'D:\\Projects\\PrismBar'),
    };
    const ids = actionIds(realCanvas);
    expect(ids).toEqual(
      expect.arrayContaining([
        'create-folder',
        'create-file',
        'paste',
        'refresh',
        'sort',
        'view',
        'toggle-hidden',
        'open-terminal',
        'copy-dir-path',
        'toggle-pin-dir',
        'open-in-explorer',
        'dir-properties',
        'native-shell',
      ]),
    );
    expect(findAction(realCanvas, 'paste')?.label).toBe('Вставить сюда');
    expect(findAction(realCanvas, 'toggle-hidden')?.label).toBe('Показывать скрытые файлы');
    expect(findAction(realCanvas, 'toggle-hidden')?.checked).toBe(true);
    expect(findAction(realCanvas, 'open-in-explorer')?.label).toBe('Открыть в штатном Проводнике Windows');
    expect(findAction(realCanvas, 'create-file')?.submenu).toBe('create-file');
    expect(findAction(realCanvas, 'sort')?.submenu).toBe('sort');
    expect(findAction(realCanvas, 'view')?.submenu).toBe('view');

    // Virtual URI canvas disables create/paste and omits real-FS-only actions
    const virtualCanvas: ExplorerContextMenuBuildContext = {
      ...realCanvas,
      dirPath: VIRTUAL_RECENT_URI,
      extras: null,
    };
    expect(findAction(virtualCanvas, 'create-folder')?.disabled).toBe(true);
    expect(findAction(virtualCanvas, 'paste')?.disabled).toBe(true);
    expect(actionIds(virtualCanvas)).not.toContain('open-terminal');
    expect(actionIds(virtualCanvas)).not.toContain('native-shell');

    // Virtual item disables destructive/clipboard/zip actions and omits native-shell
    const virtualItem = mkEntry({ name: 'Корзина', path: VIRTUAL_TRASH_URI, isDir: true });
    const virtualItemCtx: ExplorerContextMenuBuildContext = {
      ...BASE_CTX,
      entries: [virtualItem],
    };
    expect(findAction(virtualItemCtx, 'cut')?.disabled).toBe(true);
    expect(findAction(virtualItemCtx, 'rename')?.disabled).toBe(true);
    expect(findAction(virtualItemCtx, 'trash')?.disabled).toBe(true);
    expect(actionIds(virtualItemCtx)).not.toContain('zip-compress');
    expect(actionIds(virtualItemCtx)).not.toContain('native-shell');
  });

  it('caps hydrated Shell verbs to MAX_HYDRATED_CONTEXT_VERBS and builds all 4 in-place sub-panels', () => {
    const file = mkEntry({ name: 'ExplorerView.tsx', path: 'D:\\Projects\\PrismBar\\ExplorerView.tsx', category: 'code' });
    const floodedExtras: ContextMenuExtras = {
      openWith: [
        { id: 'app:1', name: 'VS Code', exePath: null, iconData: null, recommended: true },
        { id: 'app:2', name: 'Cursor', exePath: null, iconData: null, recommended: false },
      ],
      editors: [
        { id: 'editor:1', label: 'Открыть в VS Code', verb: null, command: null, source: 'editor', iconData: null },
        { id: 'editor:2', label: 'Открыть в Cursor', verb: null, command: null, source: 'editor', iconData: null },
      ],
      shellVerbs: Array.from({ length: 12 }, (_, i) => ({
        id: `shell:${i}`,
        label: `Ext Verb ${i}`,
        verb: `verb_${i}`,
        command: null,
        source: 'shell',
        iconData: null,
      })),
      fromCache: false,
    };
    const rootItems = buildExplorerContextMenuItems({
      ...BASE_CTX,
      entries: [file],
      extras: floodedExtras,
    });
    const hydrated = rootItems.filter(
      (it): it is ContextMenuActionItem => it.kind === 'action' && it.id.startsWith('shell-verb:'),
    );
    expect(hydrated.length).toBeLessThanOrEqual(MAX_HYDRATED_CONTEXT_VERBS);

    // Sub-panels
    expect(actionIds({ ...BASE_CTX, entries: [file], extras: floodedExtras, panel: 'open-with' })).toEqual([
      'open-with-app:app:1',
      'open-with-app:app:2',
      'open-with-dialog',
    ]);
    expect(actionIds({ ...BASE_CTX, panel: 'create-file' })).toEqual([
      'create-file-txt',
      'create-file-md',
      'create-file-custom',
    ]);
    expect(findAction({ ...BASE_CTX, sortBy: 'size', sortDir: 'desc', panel: 'sort' }, 'sort-size')?.checked).toBe(true);
    expect(findAction({ ...BASE_CTX, sortBy: 'size', sortDir: 'desc', panel: 'sort' }, 'sort-desc')?.checked).toBe(true);
    expect(findAction({ ...BASE_CTX, viewMode: 'columns', panel: 'view' }, 'view-columns')?.checked).toBe(true);
  });

  it('only emits Story 2.5 QuickLook & Story 3.4 Lock Inspector slots when explicitly opted in', () => {
    const file = mkEntry({ name: 'a.txt', path: 'D:\\Projects\\PrismBar\\a.txt' });
    expect(actionIds({ ...BASE_CTX, entries: [file] })).not.toContain('quick-look');
    expect(actionIds({ ...BASE_CTX, entries: [file] })).not.toContain('inspect-lock');

    const withSlotsCtx: ExplorerContextMenuBuildContext = {
      ...BASE_CTX,
      entries: [file],
      supportsQuickLook: true,
      supportsLockInspector: true,
    };
    const withSlots = actionIds(withSlotsCtx);
    expect(withSlots).toContain('quick-look');
    expect(withSlots).toContain('inspect-lock');
    expect(findAction(withSlotsCtx, 'quick-look')?.shortcut).toBe('Пробел');
    expect(findAction(withSlotsCtx, 'inspect-lock')?.shortcut).toBe('Ctrl+L');

    // SSR verification: extension slots render labels + badges when callbacks are passed, absent otherwise
    const baseProps = {
      anchorX: 140,
      anchorY: 120,
      targetKind: 'item' as const,
      dirPath: 'D:\\Projects\\PrismBar',
      entries: [file],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name' as const,
      sortDir: 'asc' as const,
      viewMode: 'list' as const,
      extras: null,
      extrasLoading: false,
      onAction: () => {},
      onClose: () => {},
    };
    const withoutSlotPropsHtml = renderToStaticMarkup(React.createElement(ExplorerContextMenu, baseProps));
    expect(withoutSlotPropsHtml).not.toContain('Быстрый просмотр');
    expect(withoutSlotPropsHtml).not.toContain('Кто держит файл?');

    const withSlotPropsHtml = renderToStaticMarkup(
      React.createElement(ExplorerContextMenu, {
        ...baseProps,
        onQuickLook: () => {},
        onInspectLock: () => {},
      }),
    );
    expect(withSlotPropsHtml).toContain('Быстрый просмотр');
    expect(withSlotPropsHtml).toContain('Пробел');
    expect(withSlotPropsHtml).toContain('Кто держит файл?');
    expect(withSlotPropsHtml).toContain('Ctrl+L');
  });
});

describe('Story 2.4: Viewport Clamping, Sliding Track Math & Keyboard Stepping', () => {
  it('clamps and flips menu geometry cleanly at both 1280x800 and 780x520 without clipping any edge', () => {
    const normal = clampContextMenuPosition({
      anchorX: 240,
      anchorY: 180,
      menuWidth: 280,
      menuHeight: 340,
      viewportWidth: 1280,
      viewportHeight: 800,
    });
    expect(normal).toEqual({ x: 240, y: 180, flippedX: false, flippedY: false });

    const bottomRight1280 = clampContextMenuPosition({
      anchorX: 1265,
      anchorY: 790,
      menuWidth: 290,
      menuHeight: 410,
      viewportWidth: 1280,
      viewportHeight: 800,
    });
    expect(bottomRight1280.flippedX).toBe(true);
    expect(bottomRight1280.flippedY).toBe(true);
    expect(bottomRight1280.x).toBeGreaterThanOrEqual(8);
    expect(bottomRight1280.y).toBeGreaterThanOrEqual(8);
    expect(bottomRight1280.x + 290).toBeLessThanOrEqual(1280 - 8);
    expect(bottomRight1280.y + 410).toBeLessThanOrEqual(800 - 8);

    const tight780 = clampContextMenuPosition({
      anchorX: 770,
      anchorY: 512,
      menuWidth: 300,
      menuHeight: 480,
      viewportWidth: 780,
      viewportHeight: 520,
    });
    expect(tight780.x).toBeGreaterThanOrEqual(8);
    expect(tight780.y).toBeGreaterThanOrEqual(8);
    expect(tight780.x + 300).toBeLessThanOrEqual(780 - 8);
    expect(tight780.y + 480).toBeLessThanOrEqual(520 - 8);
  });

  it('integer-snaps sliding track offsets and skips separators and disabled rows during keyboard stepping', () => {
    expect(computeSlidingTrackOffset(128.6)).toBe(129);
    expect(computeSlidingTrackOffset(0)).toBe(0);
    expect(computeSlidingTrackOffset(Number.NaN)).toBe(0);

    const items = buildExplorerContextMenuItems({
      ...BASE_CTX,
      targetKind: 'canvas',
      dirPath: VIRTUAL_RECENT_URI,
    });
    const first = firstEnabledMenuIndex(items);
    const last = lastEnabledMenuIndex(items);
    expect(first).toBeGreaterThanOrEqual(0);
    expect(items[first].kind).toBe('action');
    expect((items[first] as ContextMenuActionItem).disabled).not.toBe(true);

    // Stepping forward skips separators/disabled items and wraps cleanly
    let idx = first;
    for (let i = 0; i < items.length + 2; i += 1) {
      idx = stepMenuHighlightIndex(items, idx, 1);
      expect(items[idx].kind).toBe('action');
      expect((items[idx] as ContextMenuActionItem).disabled).not.toBe(true);
    }
    expect(stepMenuHighlightIndex(items, first, -1)).toBe(last);
    expect(stepMenuHighlightIndex(items, last, 1)).toBe(first);
  });
});

describe('Story 2.4: Mock ZIP Compress/Extract & Conflict Flow', () => {
  beforeEach(() => {
    resetMockFileSystem();
  });

  it('compresses single and multi-select targets with unique naming and extracts with conflict resolution', async () => {
    const events1: TransferProgressEvent[] = [];
    mockCompressToZip(
      { sources: ['D:\\Projects\\PrismBar\\theme.json'] },
      (ev) => events1.push(ev),
    );
    await new Promise((r) => setTimeout(r, 15));
    expect(events1[0]?.operation).toBe('zip');
    expect(events1[0]?.status).toBe('completed');
    expect(events1[0]?.completedPaths[0]).toBe('D:\\Projects\\PrismBar\\theme.zip');

    // Second compress deduplicates to `theme (2).zip`
    const events2: TransferProgressEvent[] = [];
    mockCompressToZip(
      { sources: ['D:\\Projects\\PrismBar\\theme.json'] },
      (ev) => events2.push(ev),
    );
    await new Promise((r) => setTimeout(r, 15));
    expect(events2[0]?.completedPaths[0]).toBe('D:\\Projects\\PrismBar\\theme (2).zip');

    // Extract existing portable archive creates folder `PrismBar-portable`
    const extract1: TransferProgressEvent[] = [];
    mockExtractZip(
      { archivePath: 'D:\\Projects\\PrismBar\\PrismBar-portable.zip' },
      (ev) => extract1.push(ev),
    );
    await new Promise((r) => setTimeout(r, 15));
    expect(extract1[0]?.operation).toBe('unzip');
    expect(extract1[0]?.status).toBe('completed');
    expect(extract1[0]?.completedPaths[0]).toBe('D:\\Projects\\PrismBar\\PrismBar-portable');

    // Re-extract triggers interactive conflict; keep_both creates `PrismBar-portable (2)`
    const extract2: TransferProgressEvent[] = [];
    mockExtractZip(
      { archivePath: 'D:\\Projects\\PrismBar\\PrismBar-portable.zip' },
      (ev) => {
        extract2.push(ev);
        if (ev.status === 'conflict') {
          mockResolveTransferConflict(ev.jobId, 'keep_both', false);
        }
      },
    );
    await new Promise((r) => setTimeout(r, 25));
    expect(extract2.some((e) => e.status === 'conflict')).toBe(true);
    const done = extract2.find((e) => e.status === 'completed');
    expect(done?.completedPaths[0]).toBe('D:\\Projects\\PrismBar\\PrismBar-portable (2)');

    const listing = getMockDirectoryListing('D:\\Projects\\PrismBar');
    const names = listing.entries.map((e) => e.name);
    expect(names).toContain('theme.zip');
    expect(names).toContain('theme (2).zip');
    expect(names).toContain('PrismBar-portable');
    expect(names).toContain('PrismBar-portable (2)');

    // Virtual URI & root drive rejected synchronously
    expect(() => mockCompressToZip({ sources: [VIRTUAL_RECENT_URI] }, () => {})).toThrow();
    expect(() => mockCompressToZip({ sources: ['C:\\'] }, () => {})).toThrow();
  });
});

describe('Story 2.4: SSR Craft, Anti-Slop & CSS Invariants', () => {
  it('renders ExplorerContextMenu cleanly with single sliding track, zero emoji, zero draggable, and zero Story 2.5/3.4 stubs by default', () => {
    const pdf = mkEntry({
      name: 'PrismBar-2.0-spec.pdf',
      path: 'D:\\Projects\\PrismBar\\PrismBar-2.0-spec.pdf',
      category: 'document',
    });
    const html = renderToStaticMarkup(
      React.createElement(ExplorerContextMenu, {
        anchorX: 200,
        anchorY: 160,
        targetKind: 'item',
        dirPath: 'D:\\Projects\\PrismBar',
        entries: [pdf],
        hasClipboardFiles: false,
        dualPane: false,
        isPinnedFolder: false,
        showHidden: false,
        sortBy: 'name',
        sortDir: 'asc',
        viewMode: 'list',
        extras: mockGetContextMenuExtras([pdf.path], 'D:\\Projects\\PrismBar'),
        extrasLoading: false,
        onAction: () => {},
        onClose: () => {},
      }),
    );

    expect(html).toContain('role="menu"');
    expect(html).toContain('data-ctx-track="true"');
    expect(html).toContain('Редактировать в Wondershare PDFelement');
    expect(html).toContain('Сжать в ZIP-архив');
    expect(html).toContain('Другие расширения Windows…');
    expect(html).not.toMatch(EMOJI_RE);
    expect(html).not.toContain('draggable="true"');
    expect(html).not.toContain('Быстрый просмотр');
    expect(html).not.toContain('Кто держит файл?');
  });

  it('renders TransferProgressCard titles for zip and unzip operations cleanly', () => {
    const makeEv = (operation: 'zip' | 'unzip', status: 'running' | 'completed'): TransferProgressEvent => ({
      jobId: 'job-1',
      operation,
      status,
      visible: true,
      currentItem: 'PrismBar-portable.zip',
      sourceDir: 'D:\\Projects\\PrismBar',
      targetDir: 'D:\\Projects\\PrismBar',
      totalItems: 4,
      completedItems: status === 'completed' ? 4 : 2,
      totalBytes: 10_000,
      transferredBytes: status === 'completed' ? 10_000 : 5_000,
      speedBytesPerSec: 1_000_000,
      etaSeconds: 1,
      conflict: null,
      completedPaths: [],
      affectedDirs: [],
      error: null,
    });

    const zipRunning = renderToStaticMarkup(
      React.createElement(TransferProgressCard, {
        transfer: makeEv('zip', 'running'),
        onTogglePause: () => {},
        onCancel: () => {},
        onResolveConflict: () => {},
        onDismiss: () => {},
      }),
    );
    expect(zipRunning).toContain('Сжатие в ZIP…');

    const unzipDone = renderToStaticMarkup(
      React.createElement(TransferProgressCard, {
        transfer: makeEv('unzip', 'completed'),
        onTogglePause: () => {},
        onCancel: () => {},
        onResolveConflict: () => {},
        onDismiss: () => {},
      }),
    );
    expect(unzipDone).toContain('Распаковка завершена');
  });

  it('enforces obsidian-explorer.css invariants (sliding track present, zero translateY(-))', async () => {
    const css = await readTextAsset('../styles/obsidian-explorer.css');
    expect(css).toContain('.exp-ctx-menu');
    expect(css).toContain('.exp-ctx-track');
    expect(css).not.toContain('translateY(-');
  });

  it('includes Finder-style tags picker row only when opted in via supportsTags and renders clickable circles', () => {
    const entry = getMockDirectoryListing('D:\\Projects\\PrismBar').entries[0];
    const itemsWithoutTags = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: 'D:\\Projects\\PrismBar',
      entries: [entry],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name',
      sortDir: 'asc',
      viewMode: 'list',
      extras: null,
      extrasLoading: false,
      panel: 'root',
    });
    expect(itemsWithoutTags.some((it) => it.kind === 'tags')).toBe(false);

    const itemsWithTags = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: 'D:\\Projects\\PrismBar',
      entries: [entry],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name',
      sortDir: 'asc',
      viewMode: 'list',
      extras: null,
      extrasLoading: false,
      panel: 'root',
      supportsTags: true,
    });
    expect(itemsWithTags.some((it) => it.kind === 'tags' && it.id === 'tags-picker')).toBe(true);

    const html = renderToStaticMarkup(
      React.createElement(ExplorerContextMenu, {
        anchorX: 200,
        anchorY: 160,
        targetKind: 'item',
        dirPath: 'D:\\Projects\\PrismBar',
        entries: [entry],
        hasClipboardFiles: false,
        dualPane: false,
        isPinnedFolder: false,
        showHidden: false,
        sortBy: 'name',
        sortDir: 'asc',
        viewMode: 'list',
        extras: null,
        extrasLoading: false,
        onAction: () => {},
        onClose: () => {},
        tagDefs: DEFAULT_EXPLORER_TAGS,
        selectedTagIds: new Set(['red']),
        onToggleTag: () => {},
      }),
    );
    expect(html).toContain('data-ctx-action="tags-picker"');
    expect(html).toContain('data-ctx-tag-id="red"');
    expect(html).toContain('is-applied');
  });

  it('adds Открыть расположение (open-location) in Tags, Recent, and Search views for single real items and resolves parent dirs', () => {
    expect(getParentDir('C:\\Users\\loki2\\Documents\\spec.pdf')).toBe('C:\\Users\\loki2\\Documents');
    expect(getParentDir('C:\\readme.txt')).toBe('C:\\');
    expect(getParentDir('C:\\')).toBeNull();
    expect(getParentDir(VIRTUAL_RECENT_URI)).toBeNull();

    const file = mkEntry({
      name: 'spec.pdf',
      path: 'C:\\Users\\loki2\\Documents\\spec.pdf',
      category: 'document',
    });
    const folder = mkEntry({
      name: 'windropper',
      path: 'C:\\Users\\loki2\\windropper',
      isDir: true,
    });

    // Tags view: both single file and single folder show open-location
    const tagFileAction = findAction(
      { ...BASE_CTX, dirPath: makeTagLocation('red'), entries: [file] },
      'open-location',
    );
    expect(tagFileAction?.label).toBe('Открыть расположение');
    expect(tagFileAction?.icon).toBe('tab');

    const tagFolderAction = findAction(
      { ...BASE_CTX, dirPath: makeTagLocation('blue'), entries: [folder] },
      'open-location',
    );
    expect(tagFolderAction?.label).toBe('Открыть расположение');

    // Recent virtual view shows open-location
    expect(actionIds({ ...BASE_CTX, dirPath: VIRTUAL_RECENT_URI, entries: [file] })).toContain(
      'open-location',
    );

    // Search results (explicit flag OR subfolder mismatch) show open-location
    expect(
      actionIds({ ...BASE_CTX, dirPath: 'C:\\Users\\loki2\\Documents', entries: [file], isSearchResults: true }),
    ).toContain('open-location');
    expect(
      actionIds({ ...BASE_CTX, dirPath: 'C:\\Users\\loki2', entries: [file] }),
    ).toContain('open-location');

    // Normal direct child in regular folder does NOT clutter menu with open-location
    expect(
      actionIds({ ...BASE_CTX, dirPath: 'C:\\Users\\loki2\\Documents', entries: [file] }),
    ).not.toContain('open-location');

    // Multi-selection in Tags view omits open-location
    expect(
      actionIds({ ...BASE_CTX, dirPath: makeTagLocation('red'), entries: [file, folder] }),
    ).not.toContain('open-location');

    // Drive root item omits open-location (no parent)
    const driveRoot = mkEntry({ name: 'C:', path: 'C:\\', isDir: true });
    expect(
      actionIds({ ...BASE_CTX, dirPath: makeTagLocation('red'), entries: [driveRoot] }),
    ).not.toContain('open-location');
  });

  it('classifies compound & multi-format archives, derives clean folder stems, and labels extract action «Распаковать в папку»', () => {
    for (const name of [
      'release.zip',
      'backup.tar.gz',
      'backup.TAR.BZ2',
      'bundle.tar.xz',
      'pack.7z',
      'mod.rar',
      'archive.tgz',
    ]) {
      const entry = mkEntry({ name, path: `C:\\Users\\loki2\\Downloads\\${name}`, category: 'archive' });
      expect(isExtractableArchive(entry), name).toBe(true);
      const extractAction = findAction({ ...BASE_CTX, entries: [entry] }, 'zip-extract');
      expect(extractAction?.label).toBe('Распаковать в папку');
    }

    expect(isExtractableArchive(mkEntry({ name: 'folder.zip', path: 'D:\\folder.zip', isDir: true }))).toBe(false);
    expect(isExtractableArchive(mkEntry({ name: 'report.pdf', path: 'D:\\report.pdf', category: 'document' }))).toBe(false);

    expect(getArchiveExtractFolderName('downloads.zip')).toBe('downloads');
    expect(getArchiveExtractFolderName('backup.tar.gz')).toBe('backup');
    expect(getArchiveExtractFolderName('backup.TAR.BZ2')).toBe('backup');
    expect(getArchiveExtractFolderName('release.2026.tar.xz')).toBe('release.2026');
    expect(getArchiveExtractFolderName('pack.7z')).toBe('pack');
    expect(getArchiveExtractFolderName('mod.rar')).toBe('mod');
    expect(getArchiveExtractFolderName('.zip')).toBe('Архив');
  });
});
