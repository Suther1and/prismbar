import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import {
  computeBatchRenamePlan,
  computeRenameSelectionRange,
  DEFAULT_BATCH_RENAME_OPTIONS,
  formatTransferEta,
  formatTransferSpeed,
  isSameOrDescendantPath,
  nextUniqueMockName,
  normalizeDragHitTarget,
  resolveDropMode,
  splitFilenameStemExt,
  validateWindowsFilenameClient,
} from './explorerFileOpsLogic';
import {
  computeMockSha256,
  getMockDirectoryListing,
  MOCK_DEFAULT_PATH,
  mockBatchRename,
  mockCancelTransfer,
  mockClearClipboardIfCut,
  mockCreateFile,
  mockCreateFolder,
  mockDeletePermanent,
  mockGetClipboardFiles,
  mockGetProperties,
  mockGetUndoStatus,
  mockRenameItem,
  mockResolveTransferConflict,
  mockSetAttributes,
  mockSetClipboardFiles,
  mockStartTransfer,
  mockTrashItems,
  mockUndoLast,
  resetMockFileSystem,
  VIRTUAL_RECENT_URI,
} from './explorerSessionLogic';
import type { FileEntry } from './fileExplorerLogic';
import type { ItemPropertiesDetails, TransferProgressEvent } from './ipc';
import { BatchRenameModal } from '../components/explorer/BatchRenameModal';
import { PermanentDeleteModal } from '../components/explorer/PermanentDeleteModal';
import { PropertiesModal } from '../components/explorer/PropertiesModal';
import { TransferProgressCard } from '../components/explorer/TransferProgressCard';

const mkEntry = (name: string, isDir = false, parent = 'D:\\Projects\\PrismBar'): FileEntry => ({
  name,
  path: `${parent}\\${name}`,
  isDir,
  isHidden: false,
  sizeBytes: isDir ? 0 : 1024,
  modifiedMs: 1_700_000_000_000,
  extension: isDir ? '' : (name.includes('.') ? name.split('.').pop()?.toLowerCase() ?? '' : ''),
  category: isDir ? 'folder' : 'file',
  hasPreview: false,
});

describe('Story 2.3 — pure file ops, batch rename, DnD target resolution & formatting', () => {
  it('splits stems/extensions and computes F2 inline rename selection ranges accurately', () => {
    expect(splitFilenameStemExt('report.final.pdf', false)).toEqual({
      stem: 'report.final',
      ext: '.pdf',
    });
    expect(computeRenameSelectionRange('report.final.pdf', false)).toEqual({ start: 0, end: 12 });
    expect(computeRenameSelectionRange('Archive.v2', true)).toEqual({ start: 0, end: 10 });
    expect(computeRenameSelectionRange('.gitignore', false)).toEqual({ start: 0, end: 10 });
    expect(computeRenameSelectionRange('README', false)).toEqual({ start: 0, end: 6 });
  });

  it('validates Windows filenames rejecting forbidden characters, trailing dots/spaces, and DOS reserved names', () => {
    expect(validateWindowsFilenameClient('notes-2026.md').valid).toBe(true);
    expect(validateWindowsFilenameClient('').valid).toBe(false);
    expect(validateWindowsFilenameClient('   ').valid).toBe(false);
    expect(validateWindowsFilenameClient('bad:name.txt').valid).toBe(false);
    expect(validateWindowsFilenameClient('bad/name.txt').valid).toBe(false);
    expect(validateWindowsFilenameClient('trailing.').valid).toBe(false);
    expect(validateWindowsFilenameClient('CON.txt').valid).toBe(false);
    expect(validateWindowsFilenameClient('nul').valid).toBe(false);
    expect(validateWindowsFilenameClient('LPT1.log').valid).toBe(false);
  });

  it('computes Batch Rename plans for find/replace, regex, prefix/suffix, numbering, case, and detects collisions', () => {
    const items = [mkEntry('photo_a.jpg'), mkEntry('photo_b.jpg'), mkEntry('photo_c.jpg')];

    // Numbering + prefix + preserve extension
    const numPlan = computeBatchRenamePlan(items, {
      ...DEFAULT_BATCH_RENAME_OPTIONS,
      find: 'photo_',
      replace: 'shot_',
      prefix: '2026_',
      numberingEnabled: true,
      numberingStart: 1,
      numberingStep: 1,
      numberingPad: 3,
      numberingPosition: 'suffix',
    });
    expect(numPlan.hasErrors).toBe(false);
    expect(numPlan.rows.map((r) => r.newName)).toEqual([
      '2026_shot_a_001.jpg',
      '2026_shot_b_002.jpg',
      '2026_shot_c_003.jpg',
    ]);
    expect(numPlan.validPairs).toHaveLength(3);

    // Invalid regex reports regexError and blocks submit
    const badRegex = computeBatchRenamePlan(items, {
      ...DEFAULT_BATCH_RENAME_OPTIONS,
      find: '[unclosed',
      useRegex: true,
    });
    expect(badRegex.regexError).toBeTruthy();
    expect(badRegex.hasErrors).toBe(true);
    expect(badRegex.validPairs).toHaveLength(0);

    // Intra-batch case-insensitive collision
    const dupPlan = computeBatchRenamePlan(items, {
      ...DEFAULT_BATCH_RENAME_OPTIONS,
      find: 'photo_[abc]',
      replace: 'same',
      useRegex: true,
    });
    expect(dupPlan.hasErrors).toBe(true);
    expect(dupPlan.rows.every((r) => Boolean(r.error))).toBe(true);
    expect(dupPlan.validPairs).toHaveLength(0);

    // Non-participating sibling collision
    const sibPlan = computeBatchRenamePlan(
      [mkEntry('draft.txt')],
      { ...DEFAULT_BATCH_RENAME_OPTIONS, find: 'draft', replace: 'existing' },
      new Set(['EXISTING.txt']),
    );
    expect(sibPlan.hasErrors).toBe(true);
    expect(sibPlan.rows[0].error).toContain('уже существует');

    // Case transform modes
    const upperPlan = computeBatchRenamePlan([mkEntry('hello world.txt')], {
      ...DEFAULT_BATCH_RENAME_OPTIONS,
      caseMode: 'title',
    });
    expect(upperPlan.rows[0].newName).toBe('Hello World.txt');

    // Cross-folder multi-selection: same target name in two different folders is NOT a collision,
    // while colliding with an existing sibling in its own folder IS flagged cleanly
    const crossFolderItems = [
      mkEntry('draft.txt', false, 'D:\\Projects\\FolderA'),
      mkEntry('draft.txt', false, 'D:\\Projects\\FolderB'),
    ];
    const siblingsByParent = new Map<string, Set<string>>([
      ['d:\\projects\\foldera', new Set(['draft.txt', 'taken.txt'])],
      ['d:\\projects\\folderb', new Set(['draft.txt', 'other.txt'])],
    ]);
    const crossOk = computeBatchRenamePlan(
      crossFolderItems,
      { ...DEFAULT_BATCH_RENAME_OPTIONS, find: 'draft', replace: 'final' },
      siblingsByParent,
    );
    expect(crossOk.hasErrors).toBe(false);
    expect(crossOk.validPairs).toHaveLength(2);

    const crossCollision = computeBatchRenamePlan(
      crossFolderItems,
      { ...DEFAULT_BATCH_RENAME_OPTIONS, find: 'draft', replace: 'taken' },
      siblingsByParent,
    );
    expect(crossCollision.hasErrors).toBe(true);
    expect(crossCollision.rows[0].error).toContain('уже существует');
    expect(crossCollision.rows[1].error).toBeNull();
  });

  it('resolves drop modes and validates DnD targets (self/descendant, virtual, same-folder, Recycle Bin)', () => {
    // Same drive = move; cross drive = copy; Ctrl = copy; Shift = move
    expect(resolveDropMode(['D:\\Projects\\a.txt'], 'D:\\Archive', false, false)).toBe('move');
    expect(resolveDropMode(['D:\\Projects\\a.txt'], 'C:\\Users\\Artyom', false, false)).toBe('copy');
    expect(resolveDropMode(['D:\\Projects\\a.txt'], 'D:\\Archive', true, false)).toBe('copy');
    expect(resolveDropMode(['D:\\Projects\\a.txt'], 'C:\\Users\\Artyom', false, true)).toBe('move');

    expect(isSameOrDescendantPath('D:\\Projects\\src', 'D:\\Projects\\src')).toBe(true);
    expect(isSameOrDescendantPath('D:\\Projects\\src', 'D:\\Projects\\src\\lib')).toBe(true);
    expect(isSameOrDescendantPath('D:\\Projects\\src', 'D:\\Projects\\src-tauri')).toBe(false);

    // Self/descendant rejected
    expect(
      normalizeDragHitTarget(
        { folderPath: 'D:\\Projects\\PrismBar\\src\\lib' },
        ['D:\\Projects\\PrismBar\\src'],
        { ctrlKey: false, shiftKey: false },
      ).valid,
    ).toBe(false);

    // Virtual target (Recent) rejected, Recycle Bin accepted as trash
    expect(
      normalizeDragHitTarget(
        { panePath: VIRTUAL_RECENT_URI },
        ['D:\\Projects\\PrismBar\\theme.json'],
        { ctrlKey: false, shiftKey: false },
      ).valid,
    ).toBe(false);
    expect(
      normalizeDragHitTarget(
        { isTrash: true },
        ['D:\\Projects\\PrismBar\\theme.json'],
        { ctrlKey: false, shiftKey: false },
      ),
    ).toMatchObject({ valid: true, kind: 'trash', action: 'trash' });

    // Dropping onto same parent rejected for Move, allowed for Ctrl+Copy
    expect(
      normalizeDragHitTarget(
        { panePath: 'D:\\Projects\\PrismBar' },
        ['D:\\Projects\\PrismBar\\theme.json'],
        { ctrlKey: false, shiftKey: false },
      ).valid,
    ).toBe(false);
    expect(
      normalizeDragHitTarget(
        { panePath: 'D:\\Projects\\PrismBar' },
        ['D:\\Projects\\PrismBar\\theme.json'],
        { ctrlKey: true, shiftKey: false },
      ),
    ).toMatchObject({ valid: true, action: 'copy' });

    // Dragging real files or folders onto Favorites pins them at the hovered insertion slot
    expect(
      normalizeDragHitTarget(
        { pinFavorites: { overId: 'fav-root-downloads', position: 'before' } },
        ['D:\\Projects\\PrismBar\\README.md'],
        { ctrlKey: false, shiftKey: false },
      ),
    ).toMatchObject({
      kind: 'pin-favorites',
      valid: true,
      action: 'pin',
      label: 'Избранное',
      favInsertOverId: 'fav-root-downloads',
      favInsertPosition: 'before',
    });
    expect(
      normalizeDragHitTarget(
        { pinFavorites: { overId: null, position: 'end' } },
        ['explorer://recent'],
        { ctrlKey: false, shiftKey: false },
      ).valid,
    ).toBe(false);
  });

  it('formats transfer speeds, ETA, and unique Russian copy/create names', () => {
    expect(formatTransferSpeed(512)).toBe('512 Б/с');
    expect(formatTransferSpeed(48 * 1024 * 1024)).toBe('48.0 МБ/с');
    expect(formatTransferEta(null)).toBe('—');
    expect(formatTransferEta(0)).toBe('< 1 с');
    expect(formatTransferEta(18)).toBe('18 с');
    expect(formatTransferEta(125)).toBe('2 мин 05 с');

    expect(nextUniqueMockName(['Новая папка'], 'Новая папка', true, 'create')).toBe(
      'Новая папка (2)',
    );
    expect(nextUniqueMockName(['theme.json'], 'theme.json', false, 'copy')).toBe(
      'theme — копия.json',
    );
    expect(
      nextUniqueMockName(['theme.json', 'theme — копия.json'], 'theme.json', false, 'copy'),
    ).toBe('theme — копия (2).json');
  });
});

describe('Story 2.3 — mutable mock filesystem lifecycle & async transfer engine', () => {
  beforeEach(() => {
    resetMockFileSystem();
  });

  it('supports create folder/file, inline rename, batch rename, trash/undo, permanent delete guard, clipboard & attributes', () => {
    // Create folder + file
    const folder = mockCreateFolder(MOCK_DEFAULT_PATH, 'Новая папка');
    expect(folder.isDir).toBe(true);
    const file = mockCreateFile(MOCK_DEFAULT_PATH, 'Заметка.md', '# Hello');
    expect(file.extension).toBe('md');

    // Rename + Undo
    const renamed = mockRenameItem(file.path, 'Спецификация.md');
    expect(renamed.name).toBe('Спецификация.md');
    expect(mockGetUndoStatus().canUndo).toBe(true);
    const undoRename = mockUndoLast();
    expect(undoRename.undone).toBe(true);
    expect(undoRename.restoredPaths[0]).toBe(file.path);

    // Batch rename + Undo
    const batchRes = mockBatchRename([
      { oldPath: `${MOCK_DEFAULT_PATH}\\theme.json`, newName: 'theme-v2.json' },
      { oldPath: file.path, newName: 'note-v2.md' },
    ]);
    expect(batchRes.renamed).toHaveLength(2);
    const undoBatch = mockUndoLast();
    expect(undoBatch.undone).toBe(true);
    expect(undoBatch.restoredPaths).toHaveLength(2);

    // Trash + Undo restore
    const trashedCount = mockTrashItems([file.path]);
    expect(trashedCount).toBe(1);
    expect(
      getMockDirectoryListing(MOCK_DEFAULT_PATH).entries.some((e) => e.path === file.path),
    ).toBe(false);
    const undoTrash = mockUndoLast();
    expect(undoTrash.undone).toBe(true);
    expect(
      getMockDirectoryListing(MOCK_DEFAULT_PATH).entries.some((e) => e.path === file.path),
    ).toBe(true);

    // Permanent delete MUST reject confirmed: false
    expect(() => mockDeletePermanent([file.path], false)).toThrow(/подтверждения/);
    expect(
      getMockDirectoryListing(MOCK_DEFAULT_PATH).entries.some((e) => e.path === file.path),
    ).toBe(true);
    expect(mockDeletePermanent([file.path], true)).toBe(1);
    expect(
      getMockDirectoryListing(MOCK_DEFAULT_PATH).entries.some((e) => e.path === file.path),
    ).toBe(false);

    // Clipboard copy / cut / clearIfCut
    mockSetClipboardFiles([`${MOCK_DEFAULT_PATH}\\theme.json`], 'cut');
    expect(mockGetClipboardFiles().operation).toBe('cut');
    expect(mockClearClipboardIfCut()).toBe(true);
    expect(mockGetClipboardFiles().operation).toBe('none');

    // Properties, attributes & shared SHA-256 cache
    const themePath = `${MOCK_DEFAULT_PATH}\\theme.json`;
    const sha = computeMockSha256(themePath);
    mockSetAttributes([themePath], true, true);
    const props = mockGetProperties([themePath]);
    expect(props.isHidden).toBe(true);
    expect(props.isReadonly).toBe(true);
    expect(props.cachedSha256?.hash).toBe(sha.hash);
  });

  it('runs async mock transfer with same-dir copy dedup, conflict resolution, and cancel', async () => {
    const src = `${MOCK_DEFAULT_PATH}\\theme.json`;
    const events: TransferProgressEvent[] = [];

    // Same-dir copy creates `theme — копия.json`
    await new Promise<void>((resolve) => {
      mockStartTransfer(
        { sources: [src], targetDir: MOCK_DEFAULT_PATH, mode: 'copy' },
        (ev) => {
          events.push(ev);
          if (ev.status === 'completed') resolve();
        },
        { stepDelayMs: 0 },
      );
    });
    expect(
      getMockDirectoryListing(MOCK_DEFAULT_PATH).entries.some(
        (e) => e.name === 'theme — копия.json',
      ),
    ).toBe(true);

    // Copy to D:\Archive\EmptyFolder twice -> second triggers conflict, resolve with keep_both
    const dstDir = 'D:\\Archive\\EmptyFolder';
    await new Promise<void>((resolve) => {
      mockStartTransfer(
        { sources: [src], targetDir: dstDir, mode: 'copy' },
        (ev) => {
          if (ev.status === 'completed') resolve();
        },
        { stepDelayMs: 0 },
      );
    });

    let sawConflict = false;
    await new Promise<void>((resolve) => {
      const jobId = mockStartTransfer(
        { sources: [src], targetDir: dstDir, mode: 'copy' },
        (ev) => {
          if (ev.status === 'conflict') {
            sawConflict = true;
            expect(ev.visible).toBe(true);
            mockResolveTransferConflict(jobId, 'keep_both', false);
          }
          if (ev.status === 'completed') resolve();
        },
        { stepDelayMs: 0 },
      );
    });
    expect(sawConflict).toBe(true);
    expect(getMockDirectoryListing(dstDir).entries.map((e) => e.name)).toEqual([
      'theme (2).json',
      'theme.json',
    ]);

    // Cancel an active slow transfer cleanly
    let sawCanceled = false;
    await new Promise<void>((resolve) => {
      const jobId = mockStartTransfer(
        { sources: [`${MOCK_DEFAULT_PATH}\\release-demo.mp4`], targetDir: dstDir, mode: 'copy' },
        (ev) => {
          if (ev.status === 'running') {
            mockCancelTransfer(jobId);
          }
          if (ev.status === 'canceled') {
            sawCanceled = true;
            resolve();
          }
        },
        { stepDelayMs: 15 },
      );
    });
    expect(sawCanceled).toBe(true);
  });
});

describe('Story 2.3 — SSR rendering & anti-slop invariants for modals and progress card', () => {
  const emojiRe = /\p{Extended_Pictographic}/u;

  it('renders TransferProgressCard (running & conflict), BatchRenameModal, PropertiesModal, PermanentDeleteModal cleanly with zero emoji and zero draggable', () => {
    const runningTransfer: TransferProgressEvent = {
      jobId: 'xfer-1',
      operation: 'copy',
      status: 'running',
      visible: true,
      currentItem: 'release-demo.mp4',
      sourceDir: MOCK_DEFAULT_PATH,
      targetDir: 'D:\\Archive',
      totalItems: 3,
      completedItems: 1,
      totalBytes: 100_000_000,
      transferredBytes: 42_000_000,
      speedBytesPerSec: 38_000_000,
      etaSeconds: 2,
      conflict: null,
      completedPaths: [],
      affectedDirs: ['D:\\Archive'],
      error: null,
    };

    const cardHtml = renderToStaticMarkup(
      React.createElement(TransferProgressCard, {
        transfer: runningTransfer,
        onTogglePause: () => {},
        onCancel: () => {},
        onResolveConflict: () => {},
        onDismiss: () => {},
      }),
    );
    expect(cardHtml).toContain('scaleX(0.4200)');
    expect(cardHtml).toContain('release-demo.mp4');
    expect(cardHtml).not.toMatch(emojiRe);
    expect(cardHtml).not.toContain('draggable="true"');

    const conflictHtml = renderToStaticMarkup(
      React.createElement(TransferProgressCard, {
        transfer: {
          ...runningTransfer,
          status: 'conflict',
          conflict: {
            sourcePath: `${MOCK_DEFAULT_PATH}\\theme.json`,
            targetPath: 'D:\\Archive\\theme.json',
            itemName: 'theme.json',
            isDir: false,
            sourceSize: 3840,
            targetSize: 2048,
            sourceModifiedMs: 1_700_000_000_000,
            targetModifiedMs: 1_699_000_000_000,
            remainingItems: 3,
          },
        },
        onTogglePause: () => {},
        onCancel: () => {},
        onResolveConflict: () => {},
        onDismiss: () => {},
      }),
    );
    expect(conflictHtml).toContain('Заменить');
    expect(conflictHtml).toContain('Пропустить');
    expect(conflictHtml).toContain('Сохранить оба');
    expect(conflictHtml).toContain('Применить для всех (3)');

    const batchHtml = renderToStaticMarkup(
      React.createElement(BatchRenameModal, {
        entries: [mkEntry('a.txt'), mkEntry('b.txt')],
        existingSiblingNames: new Set(['a.txt', 'b.txt']),
        submitting: false,
        submitError: null,
        onSubmit: () => {},
        onClose: () => {},
      }),
    );
    expect(batchHtml).toContain('Пакетное переименование');
    expect(batchHtml).toContain('Сохранять расширение');
    expect(batchHtml).not.toMatch(emojiRe);

    const propsDetails: ItemPropertiesDetails = {
      paths: [`${MOCK_DEFAULT_PATH}\\theme.json`],
      isMulti: false,
      isVirtual: false,
      name: 'theme.json',
      parentPath: MOCK_DEFAULT_PATH,
      isDir: false,
      itemCount: 1,
      fileCount: 1,
      folderCount: 0,
      totalSizeBytes: 3840,
      createdMs: 1_700_000_000_000,
      modifiedMs: 1_700_000_000_000,
      accessedMs: 1_700_000_000_000,
      extension: 'json',
      category: 'code',
      isHidden: false,
      isHiddenMixed: false,
      isReadonly: true,
      isReadonlyMixed: false,
      isSystem: false,
      isArchive: true,
      cachedSha256: null,
      cachedFolderSize: null,
    };
    const propsHtml = renderToStaticMarkup(
      React.createElement(PropertiesModal, {
        details: propsDetails,
        loading: false,
        error: null,
        attrSaving: false,
        sha256: null,
        sha256Computing: false,
        sha256Error: null,
        folderSize: null,
        folderSizeComputing: false,
        onToggleHidden: () => {},
        onToggleReadonly: () => {},
        onComputeSha256: () => {},
        onCancelSha256: () => {},
        onComputeFolderSize: () => {},
        onCancelFolderSize: () => {},
        onCopyText: () => {},
        onOpenNativeProperties: () => {},
        onClose: () => {},
      }),
    );
    expect(propsHtml).toContain('Только для чтения');
    expect(propsHtml).toContain('Системные свойства Windows…');
    expect(propsHtml).toContain('SHA-256');
    expect(propsHtml).not.toMatch(emojiRe);

    const delHtml = renderToStaticMarkup(
      React.createElement(PermanentDeleteModal, {
        entries: [mkEntry('secret.key')],
        submitting: false,
        error: null,
        onConfirm: () => {},
        onCancel: () => {},
      }),
    );
    expect(delHtml).toContain('Удалить безвозвратно?');
    expect(delHtml).toContain('Удалить навсегда');
    expect(delHtml).toContain('Отмена');
    expect(delHtml).not.toMatch(emojiRe);
  });

  it('handles POSIX/macOS drag-drop move vs cross-volume copy and descendant checks', () => {
    expect(resolveDropMode(['/Users/pavel/Downloads/doc.pdf'], '/Users/pavel/Desktop', false, false)).toBe(
      'move',
    );
    expect(resolveDropMode(['/Users/pavel/Downloads/doc.pdf'], '/Users/pavel/Desktop', true, false)).toBe(
      'copy',
    );
    expect(resolveDropMode(['/Users/pavel/Downloads/doc.pdf'], '/Volumes/External/Docs', false, false)).toBe(
      'copy',
    );
    expect(
      resolveDropMode(['/Volumes/External/A/doc.pdf'], '/Volumes/External/B', false, false),
    ).toBe('move');
    expect(isSameOrDescendantPath('/Users/pavel/Projects', '/Users/pavel/Projects/prismbar')).toBe(
      true,
    );
    expect(isSameOrDescendantPath('/Users/pavel/Projects', '/Users/pavel/Projects2')).toBe(false);
    expect(isSameOrDescendantPath('/', '/Users/pavel')).toBe(true);
  });
});
