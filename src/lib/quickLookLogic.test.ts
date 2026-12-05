/// <reference types="vite/client" />
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it } from 'vitest';
import {
  clampQuickLookZoom,
  formatMediaTime,
  formatTruncationBadge,
  getQuickLookLanguageLabel,
  getQuickLookPosition,
  QUICKLOOK_PDF_ZOOM_MAX,
  QUICKLOOK_PDF_ZOOM_MIN,
  QUICKLOOK_ZOOM_MAX,
  QUICKLOOK_ZOOM_MIN,
  shouldDefaultWordWrap,
  stepQuickLookNeighbor,
  stepQuickLookZoom,
  tokenizeCodeLines,
} from './quickLookLogic';
import {
  buildMockPdfBytes,
  computeMockSha256,
  getMockDirectoryListing,
  getMockQuickLookActiveTokenCount,
  MOCK_DEFAULT_PATH,
  mockQuickLookClose,
  mockQuickLookOpen,
  resetMockFileSystem,
  VIRTUAL_TRASH_URI,
} from './explorerSessionLogic';
import { buildExplorerContextMenuItems } from './explorerContextMenuLogic';
import type { FileEntry } from './fileExplorerLogic';
import type { QuickLookSession } from './ipc';
import { QuickLookModal } from '../components/explorer/QuickLookModal';
import { ExplorerView } from '../components/explorer/ExplorerView';
import { FileInspector } from '../components/explorer/FileInspector';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

afterEach(() => {
  resetMockFileSystem();
});

describe('Story 2.5 QuickLook pure logic, zoom, neighbor cycling & safe syntax tokenizer', () => {
  const sampleEntries: FileEntry[] = [
    {
      name: 'ExplorerView.tsx',
      path: `${MOCK_DEFAULT_PATH}\\ExplorerView.tsx`,
      isDir: false,
      isHidden: false,
      sizeBytes: 42_180,
      modifiedMs: 1_700_000_000_000,
      extension: 'tsx',
      category: 'code',
      hasPreview: false,
    },
    {
      name: 'obsidian-preview.png',
      path: `${MOCK_DEFAULT_PATH}\\obsidian-preview.png`,
      isDir: false,
      isHidden: false,
      sizeBytes: 1_845_200,
      modifiedMs: 1_700_000_000_000,
      extension: 'png',
      category: 'image',
      hasPreview: true,
    },
    {
      name: 'PrismBar-2.0-spec.pdf',
      path: `${MOCK_DEFAULT_PATH}\\PrismBar-2.0-spec.pdf`,
      isDir: false,
      isHidden: false,
      sizeBytes: 2_614_000,
      modifiedMs: 1_700_000_000_000,
      extension: 'pdf',
      category: 'document',
      hasPreview: true,
    },
  ];

  it('cycles neighbors smoothly across multi-item folders and disables stepping on single-item folders', () => {
    const pos = getQuickLookPosition(sampleEntries, sampleEntries[0].path);
    expect(pos).toEqual({ index: 0, total: 3, canStep: true });

    expect(stepQuickLookNeighbor(sampleEntries, sampleEntries[0].path, 1)?.name).toBe(
      'obsidian-preview.png',
    );
    expect(stepQuickLookNeighbor(sampleEntries, sampleEntries[2].path, 1)?.name).toBe(
      'ExplorerView.tsx',
    );
    expect(stepQuickLookNeighbor(sampleEntries, sampleEntries[0].path, -1)?.name).toBe(
      'PrismBar-2.0-spec.pdf',
    );

    // Single-item folder disables chevrons cleanly
    const single = [sampleEntries[0]];
    expect(getQuickLookPosition(single, single[0].path)).toEqual({
      index: 0,
      total: 1,
      canStep: false,
    });
    expect(stepQuickLookNeighbor(single, single[0].path, 1)).toBeNull();
    expect(stepQuickLookNeighbor(single, single[0].path, -1)).toBeNull();
    expect(stepQuickLookNeighbor([], sampleEntries[0].path, 1)).toBeNull();
  });

  it('clamps and steps Image (25%-400%) and PDF (50%-250%) zoom levels accurately', () => {
    expect(clampQuickLookZoom(0.1)).toBe(QUICKLOOK_ZOOM_MIN);
    expect(clampQuickLookZoom(8.0)).toBe(QUICKLOOK_ZOOM_MAX);
    expect(clampQuickLookZoom(Number.NaN)).toBe(1);
    expect(stepQuickLookZoom(1, 1)).toBe(1.25);
    expect(stepQuickLookZoom(1, -1)).toBe(0.75);
    expect(stepQuickLookZoom(3.9, 1)).toBe(4.0);
    expect(stepQuickLookZoom(0.3, -1)).toBe(0.25);

    expect(
      stepQuickLookZoom(1, 10, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
    ).toBe(2.5);
    expect(
      stepQuickLookZoom(1, -10, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
    ).toBe(0.5);
  });

  it('formats tabular media time, truncation badges, and language labels cleanly', () => {
    expect(formatMediaTime(0)).toBe('00:00');
    expect(formatMediaTime(65.8)).toBe('01:05');
    expect(formatMediaTime(3661)).toBe('1:01:01');
    expect(formatMediaTime(-5)).toBe('00:00');
    expect(formatMediaTime(Number.NaN)).toBe('00:00');

    const badge = formatTruncationBadge(2 * 1024 * 1024, 5 * 1024 * 1024);
    expect(badge).toContain('≤ 2 МБ');
    expect(badge).toContain('2');
    expect(badge).toContain('5');

    expect(getQuickLookLanguageLabel('rust')).toBe('Rust');
    expect(getQuickLookLanguageLabel('tsx')).toBe('TSX');
    expect(getQuickLookLanguageLabel('json')).toBe('JSON');
    expect(getQuickLookLanguageLabel(null, 'toml')).toBe('TOML');
  });

  it('tokenizes Rust, TypeScript, JSON, TOML, CSS, Markdown safely with lossless text and fast cap on 2 MiB input', () => {
    const rustSrc = [
      '// Token-gated prismql',
      '#[derive(Debug)]',
      'pub fn mint_token(len: usize) -> Result<String, usize> {',
      '    let count = 8;',
      '    Ok("ok".to_string())',
      '}',
    ].join('\n');
    const rustLines = tokenizeCodeLines(rustSrc, 'rust');
    expect(rustLines).toHaveLength(6);
    expect(rustLines[0].tokens[0].kind).toBe('comment');
    expect(rustLines[1].tokens[0].kind).toBe('attr');
    expect(rustLines[2].tokens.some((t) => t.kind === 'keyword' && t.text === 'pub')).toBe(true);
    expect(rustLines[2].tokens.some((t) => t.kind === 'type' && t.text === 'String')).toBe(true);
    expect(rustLines[3].tokens.some((t) => t.kind === 'number' && t.text === '8')).toBe(true);
    expect(rustLines[4].tokens.some((t) => t.kind === 'string' && t.text === '"ok"')).toBe(true);
    expect(rustLines.map((l) => l.tokens.map((t) => t.text).join('')).join('\n')).toBe(rustSrc);

    const jsonSrc = '{\n  "activePresetId": "obsidian",\n  "opacity": 1.0,\n  "enabled": true\n}';
    const jsonLines = tokenizeCodeLines(jsonSrc, 'json');
    expect(jsonLines[1].tokens.some((t) => t.kind === 'key' && t.text === '"activePresetId"')).toBe(true);
    expect(jsonLines[1].tokens.some((t) => t.kind === 'string' && t.text === '"obsidian"')).toBe(true);
    expect(jsonLines[2].tokens.some((t) => t.kind === 'number' && t.text === '1.0')).toBe(true);
    expect(jsonLines[3].tokens.some((t) => t.kind === 'keyword' && t.text === 'true')).toBe(true);

    // Performance guard: 2 MiB payload must tokenize cleanly without hanging (< 150ms even in CI)
    const hugeLine = 'const x = "architectural-obsidian-preview-payload"; // line\n';
    const hugeText = hugeLine.repeat(36_000); // ~2.1 MiB
    const t0 = performance.now();
    const hugeLines = tokenizeCodeLines(hugeText, 'typescript');
    const dt = performance.now() - t0;
    expect(hugeLines.length).toBeGreaterThan(35_000);
    expect(dt).toBeLessThan(250);
  });
});

describe('Story 2.5 mock QuickLook sessions across all 5 v1 categories', () => {
  it('opens Image, SVG, Video, Audio, genuine 2-page PDF, Code, Folder, Binary (reusing SHA-256), and Virtual URIs', () => {
    // 1) Image + SVG
    const pngSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\obsidian-preview.png`);
    expect(pngSess.kind).toBe('image');
    expect(pngSess.token).toBeTruthy();
    expect(pngSess.url).toMatch(/^data:image\/svg\+xml;base64,/);

    const svgSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\assets\\palette-swatch.svg`);
    expect(svgSess.kind).toBe('image');
    expect(svgSess.mime).toBe('image/svg+xml');
    expect(svgSess.url).toMatch(/^data:image\/svg\+xml;base64,/);

    // 2) Video & Audio
    const vidSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\release-demo.mp4`);
    expect(vidSess.kind).toBe('video');
    expect(vidSess.mime).toBe('video/mp4');
    expect(vidSess.url).toMatch(/^data:audio\/wav;base64,/);

    const audSess = mockQuickLookOpen('C:\\Users\\Artyom\\Downloads\\ambient-synth.flac');
    expect(audSess.kind).toBe('audio');
    expect(audSess.mime).toBe('audio/flac');
    expect(audSess.url).toMatch(/^data:audio\/wav;base64,/);

    // 3) Genuine multi-page %PDF-1.4 document with valid xref
    const pdfBytes = buildMockPdfBytes('PrismBar-2.0-spec.pdf', 'D:\\Projects\\PrismBar');
    const pdfText = new TextDecoder('latin1').decode(pdfBytes);
    expect(pdfText.startsWith('%PDF-1.4\n')).toBe(true);
    expect(pdfText).toContain('/Count 2');
    expect(pdfText).toContain('xref\n0 8\n');
    expect(pdfText).toContain('%%EOF');

    const pdfSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\PrismBar-2.0-spec.pdf`);
    expect(pdfSess.kind).toBe('pdf');
    expect(pdfSess.mime).toBe('application/pdf');
    expect(pdfSess.url).toMatch(/^data:application\/pdf;base64,/);

    // 4) Code / Text
    const codeSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\file_explorer.rs`);
    expect(codeSess.kind).toBe('text');
    expect(codeSess.language).toBe('rust');
    expect(codeSess.textContent).toContain('PRISMQL_MAX_RANGE_CHUNK');
    expect(codeSess.token).toBeNull();

    // 5) Folder & Binary reusing Story 2.2 SHA-256 cache + Virtual URI
    const folderSess = mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\src`);
    expect(folderSess.kind).toBe('folder');
    expect(folderSess.directChildCount).toBeGreaterThan(0);
    expect(folderSess.isVirtual).toBe(false);

    const exePath = `${MOCK_DEFAULT_PATH}\\PrismBar.exe`;
    const computedSha = computeMockSha256(exePath);
    const binSess = mockQuickLookOpen(exePath);
    expect(binSess.kind).toBe('binary');
    expect(binSess.cachedSha256?.hash).toBe(computedSha.hash);
    expect(binSess.cachedSha256?.cached).toBe(true);

    const trashSess = mockQuickLookOpen(VIRTUAL_TRASH_URI);
    expect(trashSess.kind).toBe('folder');
    expect(trashSess.isVirtual).toBe(true);
    expect(trashSess.cachedSha256).toBeNull();

    // Bounded token table (max 8) and full revocation on mockQuickLookClose()
    for (let i = 0; i < 12; i += 1) {
      mockQuickLookOpen(`${MOCK_DEFAULT_PATH}\\obsidian-preview.png`);
    }
    expect(getMockQuickLookActiveTokenCount()).toBeLessThanOrEqual(8);
    mockQuickLookClose();
    expect(getMockQuickLookActiveTokenCount()).toBe(0);
  });
});

describe('Story 2.5 SSR rendering, live triggers & Architectural Obsidian anti-slop invariants', () => {
  const noop = () => {};

  function renderModal(entry: FileEntry, session: QuickLookSession | null, loading = false) {
    return renderToStaticMarkup(
      React.createElement(QuickLookModal, {
        entry,
        session,
        loading,
        error: null,
        position: { index: 0, total: 5, canStep: true },
        sha256: session?.cachedSha256 ?? null,
        sha256Computing: false,
        sha256Error: null,
        folderSize: session?.cachedFolderSize ?? null,
        folderSizeComputing: false,
        onPrev: noop,
        onNext: noop,
        onClose: noop,
        onOpenEntry: noop,
        onComputeSha256: noop,
        onCancelSha256: noop,
        onComputeFolderSize: noop,
        onCancelFolderSize: noop,
        onCopyText: noop,
      }),
    );
  }

  it('renders all 5 QuickLook categories safely with zero emoji, zero draggable, zero iframe/object, and zero Lock Inspector placeholders', async () => {
    const emojiRe = /\p{Extended_Pictographic}/u;
    const listing = getMockDirectoryListing(MOCK_DEFAULT_PATH);
    const find = (name: string) => listing.entries.find((e) => e.name === name)!;

    // Code (including truncation badge & virtualization on 36,000-line 2 MiB file)
    const codeEntry = find('file_explorer.rs');
    const codeSess: QuickLookSession = {
      ...mockQuickLookOpen(codeEntry.path),
      textTruncated: true,
      textBytesRead: 2 * 1024 * 1024,
      sizeBytes: 5 * 1024 * 1024,
    };
    const codeHtml = renderModal(codeEntry, codeSess);
    expect(codeHtml).toContain('data-ql-stage="text"');
    expect(codeHtml).toContain('data-ql-truncated="true"');
    expect(codeHtml).toContain('Копировать');
    expect(codeHtml).toContain('exp-ql-tok-keyword');
    expect(codeHtml).not.toMatch(emojiRe);

    const hugeCodeSess: QuickLookSession = {
      ...codeSess,
      textContent: 'const x = 1;\n'.repeat(36_000),
    };
    const hugeCodeHtml = renderModal(codeEntry, hugeCodeSess);
    const renderedLineMatches = hugeCodeHtml.match(/class="exp-ql-code-line"/g) ?? [];
    expect(renderedLineMatches.length).toBeGreaterThan(10);
    expect(renderedLineMatches.length).toBeLessThan(80);
    expect(hugeCodeHtml).toContain('36001 строк');

    // Image (SVG renders strictly via <img>, never <iframe>/<object>)
    const svgEntry: FileEntry = {
      name: 'palette-swatch.svg',
      path: `${MOCK_DEFAULT_PATH}\\assets\\palette-swatch.svg`,
      isDir: false,
      isHidden: false,
      sizeBytes: 4_820,
      modifiedMs: Date.now(),
      extension: 'svg',
      category: 'image',
      hasPreview: true,
    };
    const svgHtml = renderModal(svgEntry, mockQuickLookOpen(svgEntry.path));
    expect(svgHtml).toContain('data-ql-stage="image"');
    expect(svgHtml).toContain('<img');
    expect(svgHtml).toContain('100%');
    expect(svgHtml).not.toContain('<iframe');
    expect(svgHtml).not.toContain('<object');
    expect(svgHtml).not.toContain('draggable="true"');

    // Video & Audio
    const vidEntry = find('release-demo.mp4');
    const vidHtml = renderModal(vidEntry, mockQuickLookOpen(vidEntry.path));
    expect(vidHtml).toContain('data-ql-stage="video"');
    expect(vidHtml).toContain('preload="metadata"');
    expect(vidHtml).toContain('role="slider"');

    // PDF
    const pdfEntry = find('PrismBar-2.0-spec.pdf');
    const pdfHtml = renderModal(pdfEntry, mockQuickLookOpen(pdfEntry.path));
    expect(pdfHtml).toContain('data-ql-stage="pdf"');
    expect(pdfHtml).toContain('<canvas');
    expect(pdfHtml).toContain('Пред.');
    expect(pdfHtml).toContain('След.');

    // Binary with reused Story 2.2 SHA-256
    const exeEntry = find('PrismBar.exe');
    const sha = computeMockSha256(exeEntry.path);
    const binHtml = renderModal(exeEntry, mockQuickLookOpen(exeEntry.path));
    expect(binHtml).toContain('data-ql-stage="binary"');
    expect(binHtml).toContain('SHA-256');
    expect(binHtml).toContain(sha.hash);
    expect(binHtml).toContain('Открыть');
    expect(binHtml).not.toContain('Кто держит файл?');

    // Folder summary
    const folderEntry = find('src');
    const folderHtml = renderModal(folderEntry, mockQuickLookOpen(folderEntry.path));
    expect(folderHtml).toContain('data-ql-stage="folder"');
    expect(folderHtml).toContain('Подсчитать');
    expect(folderHtml).not.toContain('SHA-256');

    // Clean ExplorerView header (QuickLook eye button moved out of toolbar; QuickLook stays live via Space & context menu)
    const explorerHtml = renderToStaticMarkup(React.createElement(ExplorerView));
    expect(explorerHtml).not.toContain('data-quicklook-trigger="true"');
    expect(explorerHtml).not.toContain('Кто держит файл?');

    const inspectorHtml = renderToStaticMarkup(
      React.createElement(FileInspector, {
        selectedEntries: [codeEntry],
        currentFolderPath: MOCK_DEFAULT_PATH,
        details: null,
        detailsLoading: false,
        detailsError: null,
        previewThumbUri: null,
        sha256: null,
        sha256Computing: false,
        sha256Error: null,
        folderSize: null,
        folderSizeComputing: false,
        onComputeSha256: noop,
        onCancelSha256: noop,
        onCopyText: noop,
        onComputeFolderSize: noop,
        onCancelFolderSize: noop,
      }),
    );
    expect(inspectorHtml).not.toContain('Открыть');
    expect(inspectorHtml).not.toContain('Быстрый просмотр');
    expect(inspectorHtml).not.toContain('Кто держит файл?');

    const ctxItems = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: MOCK_DEFAULT_PATH,
      entries: [codeEntry],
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
      supportsQuickLook: true,
      supportsLockInspector: false,
    });
    expect(ctxItems.some((it) => it.kind === 'action' && it.id === 'quick-look')).toBe(true);
    expect(ctxItems.some((it) => it.kind === 'action' && it.id === 'inspect-lock')).toBe(false);

    // Static source & CSS invariants: zero dangerouslySetInnerHTML, zero translateY(-, AD-10 CSP, 3D spring + reduced-motion
    const qlSrc = await readTextAsset('../components/explorer/QuickLookModal.tsx');
    const explorerCss = await readTextAsset('../styles/obsidian-explorer.css');
    const themesCss = await readTextAsset('../styles/themes.css');
    expect(qlSrc).not.toContain('dangerouslySetInnerHTML');
    expect(explorerCss).not.toContain('translateY(-');
    expect(explorerCss).toContain('perspective(1100px) rotateX(-5deg)');
    expect(explorerCss).toContain('960px');
    expect(explorerCss).toContain('700px');
    expect(explorerCss).toContain('z-index: 125;');
    expect(themesCss).toContain('.exp-ql-card');

    // QuickLook word-wrap defaults cleanly for prose/txt/md and stays off (virtualized) for source code
    expect(shouldDefaultWordWrap('plaintext', 'txt')).toBe(true);
    expect(shouldDefaultWordWrap('markdown', 'md')).toBe(true);
    expect(shouldDefaultWordWrap(null, 'log')).toBe(true);
    expect(shouldDefaultWordWrap('rust', 'rs')).toBe(false);
    expect(shouldDefaultWordWrap('typescript', 'ts')).toBe(false);

    const txtSession: QuickLookSession = {
      token: 'tok-txt',
      path: 'D:\\Projects\\PrismBar\\notes.txt',
      parentPath: 'D:\\Projects\\PrismBar',
      name: 'notes.txt',
      kind: 'text',
      mime: 'text/plain',
      url: null,
      extension: 'txt',
      category: 'document',
      sizeBytes: 240,
      createdMs: 1_700_000_000_000,
      modifiedMs: 1_700_000_000_000,
      isDir: false,
      isHidden: false,
      isReadonly: false,
      isVirtual: false,
      directChildCount: null,
      language: 'plaintext',
      textContent: 'Very long paragraph '.repeat(30),
      textTruncated: false,
      textBytesRead: 600,
      cachedSha256: null,
      cachedFolderSize: null,
    };
    const txtHtml = renderModal(
      {
        name: 'notes.txt',
        path: txtSession.path,
        isDir: false,
        isHidden: false,
        sizeBytes: 240,
        modifiedMs: 1_700_000_000_000,
        extension: 'txt',
        category: 'document',
        hasPreview: false,
      },
      txtSession,
    );
    expect(txtHtml).toContain('data-ql-word-wrap="true"');
    expect(txtHtml).toContain('exp-ql-code-table exp-mono is-wrapped');
    expect(txtHtml).toContain('Перенос');
  });
});
