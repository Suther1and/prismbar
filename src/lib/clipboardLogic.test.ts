/// <reference types="vite/client" />
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ClipboardEntry } from './ipc';
import { ClipboardView } from '../components/overlays/ClipboardView';
import clipViewSrc from '../components/overlays/ClipboardView.tsx?raw';
import mainSrc from '../main.tsx?raw';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}
import {
  CLIPBOARD_ANCHOR_OPTIONS,
  CLIPBOARD_FILTER_OPTIONS,
  CLIPBOARD_MAX_ENTRIES_PRESETS,
  CLIPBOARD_MAX_MEMORY_PRESETS,
  countUnpinnedEntries,
  createBrowserPreviewClipboardState,
  DEFAULT_CLIPBOARD_SETTINGS,
  extractUrlHost,
  filterClipboardHudEntries,
  formatClipboardBytes,
  formatClipboardMetaLine,
  formatClipboardRelativeTime,
  formatHexRgbMeta,
  getClipboardRussianTypeLabel,
  moveClipboardSelection,
  normalizeClipboardAnchorMode,
  normalizeClipboardSettings,
  reconcileClipboardSelection,
} from './clipboardLogic';
import { getClipboardKindLabel, resolveClipboardKind } from './startLogic';

const NOW_MS = 1_750_000_000_000;

const SAMPLE_ENTRIES: ClipboardEntry[] = [
  {
    id: 'c-hex',
    tag: 'HEX',
    text: '#d95826',
    preview: '#d95826',
    color: '#d95826',
    pinned: true,
    lineCount: 1,
    charCount: 7,
    kind: 'hex',
    createdAtMs: NOW_MS - 30_000,
    hasRichFormat: false,
  },
  {
    id: 'c-code',
    tag: 'CODE',
    text: 'fn main() {\n  println!("ok");\n}',
    preview: 'fn main() {\n  println!("ok");\n}',
    color: null,
    pinned: true,
    lineCount: 3,
    charCount: 31,
    kind: 'code',
    createdAtMs: NOW_MS - 180_000,
    hasRichFormat: true,
  },
  {
    id: 'c-img',
    tag: 'PNG',
    text: 'Скриншот 1920 × 1080 PNG',
    preview: '1920 × 1080 · 256 КБ',
    color: null,
    pinned: false,
    lineCount: 1,
    charCount: 0,
    kind: 'image',
    createdAtMs: NOW_MS - 300_000,
    hasRichFormat: false,
    imageWidth: 1920,
    imageHeight: 1080,
    imageBytes: 262_144,
    imageHash: 'abc123',
  },
  {
    id: 'c-url',
    tag: 'URL',
    text: 'https://tauri.app/reference/javascript/api/',
    preview: 'https://tauri.app/reference/javascript/api/',
    color: null,
    pinned: false,
    lineCount: 1,
    charCount: 43,
    kind: 'url',
    createdAtMs: NOW_MS - 7_200_000,
    hasRichFormat: false,
  },
];

describe('clipboardLogic — Story 4.3 Clipboard HUD (Win+V)', () => {
  it('resolves image kind and normalizes settings with safe clamps', () => {
    expect(resolveClipboardKind(SAMPLE_ENTRIES[2])).toBe('image');
    expect(resolveClipboardKind({ kind: '', tag: 'PNG', color: null, text: 'shot' })).toBe('image');
    expect(getClipboardKindLabel('image')).toBe('PNG');
    expect(getClipboardRussianTypeLabel('image')).toBe('Скриншот');

    expect(normalizeClipboardAnchorMode('CENTER')).toBe('center');
    expect(normalizeClipboardAnchorMode('anything')).toBe('cursor');

    expect(normalizeClipboardSettings(null)).toEqual(DEFAULT_CLIPBOARD_SETTINGS);
    expect(
      normalizeClipboardSettings({
        maxEntries: 500,
        maxMemoryMb: 4,
        anchorMode: 'center',
        captureImages: false,
      }),
    ).toEqual({
      maxEntries: 200,
      maxMemoryMb: 16,
      anchorMode: 'center',
      captureImages: false,
    });

    expect(CLIPBOARD_FILTER_OPTIONS.map((o) => o.value)).toEqual(['all', 'pinned', 'image']);
    expect(CLIPBOARD_ANCHOR_OPTIONS.map((o) => o.id)).toEqual(['cursor', 'center']);
    expect(CLIPBOARD_MAX_ENTRIES_PRESETS).toContain(50);
    expect(CLIPBOARD_MAX_MEMORY_PRESETS).toContain(80);
  });

  it('filters cleanly across All / Pinned / Images tabs and Russian/text/dimension queries', () => {
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'all', '')).toHaveLength(4);
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'pinned', '').map((e) => e.id)).toEqual([
      'c-hex',
      'c-code',
    ]);
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'image', '').map((e) => e.id)).toEqual([
      'c-img',
    ]);
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'all', '1920x1080').map((e) => e.id)).toEqual([
      'c-img',
    ]);
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'all', 'цвет').map((e) => e.id)).toEqual([
      'c-hex',
    ]);
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'pinned', 'println').map((e) => e.id)).toEqual(
      ['c-code'],
    );
    expect(filterClipboardHudEntries(SAMPLE_ENTRIES, 'all', 'nonexistent')).toHaveLength(0);
    expect(countUnpinnedEntries(SAMPLE_ENTRIES)).toBe(2);
  });

  it('wraps keyboard selection and reconciles cleanly after deletions or filter changes', () => {
    expect(moveClipboardSelection(SAMPLE_ENTRIES, 'c-hex', 1)).toBe('c-code');
    expect(moveClipboardSelection(SAMPLE_ENTRIES, 'c-hex', -1)).toBe('c-url');
    expect(moveClipboardSelection(SAMPLE_ENTRIES, 'c-url', 1)).toBe('c-hex');
    expect(moveClipboardSelection(SAMPLE_ENTRIES, null, 1)).toBe('c-hex');
    expect(moveClipboardSelection([], null, 1)).toBeNull();

    expect(reconcileClipboardSelection(SAMPLE_ENTRIES, 'c-img')).toBe('c-img');
    expect(reconcileClipboardSelection(SAMPLE_ENTRIES, 'removed-id')).toBe('c-hex');
    expect(reconcileClipboardSelection([], 'c-hex')).toBeNull();
  });

  it('formats relative time, byte counts, HEX RGB, URL host, and metadata lines cleanly', () => {
    expect(formatClipboardRelativeTime(NOW_MS - 10_000, NOW_MS)).toBe('только что');
    expect(formatClipboardRelativeTime(NOW_MS - 180_000, NOW_MS)).toBe('3 мин назад');
    expect(formatClipboardRelativeTime(NOW_MS - 7_200_000, NOW_MS)).toBe('2 ч назад');
    expect(formatClipboardRelativeTime(NOW_MS - 172_800_000, NOW_MS)).toBe('2 дн назад');
    expect(formatClipboardRelativeTime(0, NOW_MS)).toBe('');

    expect(formatClipboardBytes(512)).toBe('512 Б');
    expect(formatClipboardBytes(262_144)).toBe('256 КБ');
    expect(formatClipboardBytes(2_621_440)).toBe('2.5 МБ');

    expect(formatClipboardMetaLine(SAMPLE_ENTRIES[0], NOW_MS)).toBe('Цвет · только что');
    expect(formatClipboardMetaLine(SAMPLE_ENTRIES[1], NOW_MS)).toBe('Код · 3 стр.');
    expect(formatClipboardMetaLine(SAMPLE_ENTRIES[2], NOW_MS)).toBe('Скриншот · 5 мин назад');
    expect(formatClipboardMetaLine(SAMPLE_ENTRIES[3], NOW_MS)).toBe('Ссылка · 2 ч назад');

    expect(extractUrlHost('https://tauri.app/reference/javascript/api/')).toBe('tauri.app');
    expect(extractUrlHost('not a url')).toBeNull();
    expect(formatHexRgbMeta(SAMPLE_ENTRIES[0])).toBe('rgb(217, 88, 38)');
  });

  it('builds deterministic browser preview fixtures across all inspection states', () => {
    const def = createBrowserPreviewClipboardState('?view=clipboard', NOW_MS);
    expect(def.state.entries.length).toBeGreaterThanOrEqual(5);
    expect(def.thumbs['demo-img-3']).toContain('data:image/svg+xml');
    expect(def.initialFilter).toBe('all');

    const empty = createBrowserPreviewClipboardState('?view=clipboard&demo=empty', NOW_MS);
    expect(empty.state.entries).toHaveLength(0);
    expect(empty.state.paused).toBe(false);

    const paused = createBrowserPreviewClipboardState('?view=clipboard&demo=paused', NOW_MS);
    expect(paused.state.paused).toBe(true);

    const images = createBrowserPreviewClipboardState('?view=clipboard&demo=images', NOW_MS);
    expect(images.initialFilter).toBe('image');

    const searchEmpty = createBrowserPreviewClipboardState(
      '?view=clipboard&demo=search-empty',
      NOW_MS,
    );
    expect(searchEmpty.initialQuery.length).toBeGreaterThan(0);
  });

  it('enforces Architectural Obsidian, focus, font-scale & CSS cascade invariants', async () => {
    const css = await readTextAsset('../styles/clipboard.css');
    const tokensCss = await readTextAsset('../styles/tokens.css');
    const settingsStudioCss = await readTextAsset('../styles/settings-studio.css');

    // Exact 364x488 HUD dimensions inside 16px gutter
    expect(css).toContain('width: 364px');
    expect(css).toContain('height: 488px');
    expect(css).toContain('padding: 16px');
    // High-opacity elevated obsidian surface + dark scrollbar inherited from global ::-webkit-scrollbar
    expect(css).toContain('--bg-elevated');
    expect(css).toContain('color-scheme: dark');
    expect(css).not.toContain('scrollbar-width:');
    expect(css).not.toContain('scrollbar-color:');
    expect(tokensCss).toContain('::-webkit-scrollbar');
    // Single crisp focus-visible ring (suppress tokens.css shadow so zero double rings occur)
    expect(css).toContain('box-shadow: none;');
    // Shared segmented control & PNG tag tokens live in tokens.css; Settings Variant A tokens stay in settings-studio.css
    expect(tokensCss).toContain('.k-seg-control');
    expect(tokensCss).toContain('.clip-kind-tag.k-image');
    expect(css).not.toContain('.studio-seg-4');
    expect(settingsStudioCss).toContain('.stv-widget-grid');
    // Every font-size declaration respects >= 11px floor and scales via --font-scale
    const fontSizeLines = css.match(/font-size\s*:[^;]+;/gi) ?? [];
    expect(fontSizeLines.length).toBeGreaterThan(0);
    for (const line of fontSizeLines) {
      expect(line).toContain('var(--font-scale, 1)');
      const pxMatches = [...line.matchAll(/(\d+(?:\.\d+)?)px/gi)];
      for (const m of pxMatches) {
        expect(Number(m[1]), `sub-11px font-size forbidden: ${line}`).toBeGreaterThanOrEqual(11);
      }
    }
    // Inner SVG pop on Pin (never squishing outer button frame)
    expect(css).toContain('.clip-hud-pin-btn:active svg');
    expect(css).toContain('.clip-hud-pin-btn.is-popping svg');
    // Motion discipline: none, prefers-reduced-motion, hidden-window pause
    expect(css).toContain(':root[data-motion="none"]');
    expect(css).toContain('@media (prefers-reduced-motion: reduce)');
    expect(css).toContain(':root[data-window-hidden="true"]');
    // Zero vertical hover jump on clipboard cards
    expect(css).not.toMatch(/\.clip-hud-card:hover\s*\{[^}]*translateY/i);

    // Sole CSS entry point, shared event helper, & outer-gutter click dismissal
    expect(clipViewSrc).not.toMatch(/import\s+['"][^'"]*\.css['"]/);
    expect(clipViewSrc).toContain('subscribeWindowEvents');
    expect(clipViewSrc).toContain('e.target === e.currentTarget');
    const fontsPos = mainSrc.indexOf('./styles/fonts.css');
    const tokensPos = mainSrc.indexOf('./styles/tokens.css');
    const themesPos = mainSrc.indexOf('./styles/themes.css');
    const clipCssPos = mainSrc.indexOf('./styles/clipboard.css');
    expect(fontsPos).toBeGreaterThanOrEqual(0);
    expect(fontsPos).toBeLessThan(tokensPos);
    expect(tokensPos).toBeLessThan(themesPos);
    expect(themesPos).toBeLessThan(clipCssPos);
  });

  it('renders ClipboardView SSR states (populated, empty, paused, search-empty, images, pinned) cleanly', () => {
    const emojiRe = /\p{Extended_Pictographic}/u;

    const pop = createBrowserPreviewClipboardState('?view=clipboard', NOW_MS);
    const popHtml = renderToStaticMarkup(
      createElement(ClipboardView, {
        initialState: pop.state,
        initialThumbs: pop.thumbs,
        initialFilter: pop.initialFilter,
        initialQuery: pop.initialQuery,
      }),
    );
    expect(popHtml).toContain('clip-hud-card');
    expect(popHtml).toContain('data-pinned="true"');
    expect(popHtml).toContain('aria-pressed="true"');
    expect(popHtml).toContain('data-clip-kind="image"');
    expect(popHtml).toContain('PNG');
    expect(popHtml).toContain('HTML');
    expect(popHtml).not.toMatch(emojiRe);
    expect(popHtml).not.toContain('Подсказка');

    const empty = createBrowserPreviewClipboardState('?view=clipboard&demo=empty', NOW_MS);
    const emptyHtml = renderToStaticMarkup(
      createElement(ClipboardView, { initialState: empty.state }),
    );
    expect(emptyHtml).toContain('История буфера пуста');
    expect(emptyHtml).not.toMatch(emojiRe);

    const paused = createBrowserPreviewClipboardState('?view=clipboard&demo=paused', NOW_MS);
    const pausedHtml = renderToStaticMarkup(
      createElement(ClipboardView, { initialState: paused.state }),
    );
    expect(pausedHtml).toContain('Запись буфера на паузе');
    expect(pausedHtml).toContain('Возобновить');

    const searchEmpty = createBrowserPreviewClipboardState(
      '?view=clipboard&demo=search-empty',
      NOW_MS,
    );
    const searchHtml = renderToStaticMarkup(
      createElement(ClipboardView, {
        initialState: searchEmpty.state,
        initialQuery: searchEmpty.initialQuery,
      }),
    );
    expect(searchHtml).toContain('Ничего не найдено');
    expect(searchHtml).toContain('Сбросить поиск');

    const images = createBrowserPreviewClipboardState('?view=clipboard&demo=images', NOW_MS);
    const imagesHtml = renderToStaticMarkup(
      createElement(ClipboardView, {
        initialState: images.state,
        initialThumbs: images.thumbs,
        initialFilter: images.initialFilter,
      }),
    );
    expect(imagesHtml).toContain('data-clip-kind="image"');
    expect(imagesHtml).toContain('data:image/svg+xml');
  });
});
