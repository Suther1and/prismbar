/// <reference types="vite/client" />
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { OsdView } from '../components/overlays/OsdView';
import osdViewSrc from '../components/overlays/OsdView.tsx?raw';
import { StartSettingsOverlay } from '../components/start/StartSettingsOverlay';
import startSettingsSrc from '../components/start/StartSettingsOverlay.tsx?raw';
import mainSrc from '../main.tsx?raw';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}
import {
  clampOsdLevel,
  clampOsdRatio,
  createBrowserPreviewOsdPayload,
  formatOsdAriaLabel,
  formatOsdReadout,
  INITIAL_OSD_VIEW_STATE,
  isBarOsdCategory,
  isTopOsdPosition,
  normalizeOsdPosition,
  normalizeOsdSettings,
  OSD_DEFAULT_SETTINGS,
  OSD_GUTTER_PX,
  OSD_MEDIA_HEIGHT,
  OSD_MEDIA_WIDTH,
  OSD_POSITION_OPTIONS,
  OSD_STANDARD_HEIGHT,
  OSD_STANDARD_WIDTH,
  reduceOsdHidden,
  reduceOsdHideStart,
  reduceOsdShow,
  resolveOsdLayoutFlagId,
  resolveOsdMotionExitMs,
} from './osdLogic';
import type { OsdPayload } from './ipc';

const EMOJI_RE = /\p{Extended_Pictographic}/u;

describe('System OSD pure reducer, formatting & settings normalization (AD-13)', () => {
  it('reduces show, in-place tick updates, late media thumbnails, and generation-fenced hides safely', () => {
    const vol1: OsdPayload = {
      gen: 1,
      category: 'volume',
      level: 64,
      muted: false,
      label: 'Громкость',
      position: 'bottom-center',
    };
    const s1 = reduceOsdShow(INITIAL_OSD_VIEW_STATE, vol1);
    expect(s1.phase).toBe('visible');
    expect(s1.gen).toBe(1);
    expect(s1.payload?.level).toBe(64);

    // Consecutive volume tick updates in place with newer gen
    const vol2: OsdPayload = { ...vol1, gen: 2, level: 132 };
    const s2 = reduceOsdShow(s1, vol2);
    expect(s2.phase).toBe('visible');
    expect(s2.gen).toBe(2);
    expect(s2.payload?.level).toBe(100);

    // Strictly older out-of-order event is ignored
    const stale = reduceOsdShow(s2, vol1);
    expect(stale).toBe(s2);

    // Stale hide timer for gen 1 does NOT start exit on gen 2
    expect(reduceOsdHideStart(s2, 1)).toBe(s2);

    // Matching gen starts exit fade cleanly
    const exiting = reduceOsdHideStart(s2, 2);
    expect(exiting.phase).toBe('exiting');
    expect(exiting.gen).toBe(2);

    // Stale same-gen osd-show during exiting is ignored (cannot resurrect exiting gen 2)
    expect(reduceOsdShow(exiting, vol2)).toBe(exiting);

    // Rapid new trigger (gen + 1) during exit cancels exit immediately
    const mediaPayload: OsdPayload = {
      gen: 3,
      category: 'media',
      label: 'Resonance',
      value: 'HOME',
      source: 'Spotify',
      active: true,
      thumbnail: null,
      position: 'top-right',
    };
    const reopened = reduceOsdShow(exiting, mediaPayload);
    expect(reopened.phase).toBe('visible');
    expect(reopened.gen).toBe(3);
    expect(reopened.payload?.category).toBe('media');

    // Late cover art arrives with SAME gen while visible -> updates in place cleanly
    const lateThumb = reduceOsdShow(reopened, {
      ...mediaPayload,
      thumbnail: 'data:image/png;base64,AAAA',
    });
    expect(lateThumb.phase).toBe('visible');
    expect(lateThumb.gen).toBe(3);
    expect(lateThumb.payload?.thumbnail).toBe('data:image/png;base64,AAAA');

    // Stale hidden event for gen < state.gen cannot wipe gen 3
    expect(reduceOsdHidden(lateThumb, 2)).toBe(lateThumb);

    // Matching gen === state.gen hidden clears state cleanly
    const hiddenSameGen = reduceOsdHidden(lateThumb, 3);
    expect(hiddenSameGen.phase).toBe('hidden');
    expect(hiddenSameGen.gen).toBe(3);
    expect(hiddenSameGen.payload).toBeNull();

    // Same-gen osd-show arriving while already hidden MUST be ignored; gen + 1 reopens cleanly
    expect(reduceOsdShow(hiddenSameGen, mediaPayload)).toBe(hiddenSameGen);
    const mediaGen4: OsdPayload = { ...mediaPayload, gen: 4 };
    const visibleAt4 = reduceOsdShow(hiddenSameGen, mediaGen4);
    expect(visibleAt4.phase).toBe('visible');
    expect(visibleAt4.gen).toBe(4);

    // Rust `force_hide()` increments gen (N -> N + 1) and emits `osd-hidden { gen: N + 1 }`:
    // `gen > state.gen` MUST hide immediately and advance `state.gen` so superseded gen N is dropped.
    const forceHidden = reduceOsdHidden(visibleAt4, 5);
    expect(forceHidden.phase).toBe('hidden');
    expect(forceHidden.gen).toBe(5);
    expect(forceHidden.payload).toBeNull();
    expect(reduceOsdShow(forceHidden, mediaGen4)).toBe(forceHidden);
  });

  it('normalizes OSD settings, clamps levels/ratios, formats readouts, and resolves exit timing', () => {
    expect(OSD_STANDARD_WIDTH).toBe(248);
    expect(OSD_STANDARD_HEIGHT).toBe(48);
    expect(OSD_MEDIA_WIDTH).toBe(288);
    expect(OSD_MEDIA_HEIGHT).toBe(56);
    expect(OSD_GUTTER_PX).toBe(16);
    expect(OSD_POSITION_OPTIONS).toHaveLength(4);

    expect(normalizeOsdSettings(null)).toEqual(OSD_DEFAULT_SETTINGS);
    expect(normalizeOsdPosition('TOP-RIGHT')).toBe('top-right');
    expect(normalizeOsdPosition('invalid-corner')).toBe('bottom-center');
    expect(isTopOsdPosition('top-center')).toBe(true);
    expect(isTopOsdPosition('top-right')).toBe(true);
    expect(isTopOsdPosition('bottom-center')).toBe(false);
    expect(isTopOsdPosition('bottom-right')).toBe(false);

    expect(clampOsdLevel(142.8)).toBe(100);
    expect(clampOsdLevel(-5)).toBe(0);
    expect(clampOsdLevel(Number.NaN)).toBe(0);
    expect(clampOsdRatio(50)).toBe(0.5);

    expect(
      formatOsdReadout({
        gen: 1,
        category: 'volume',
        level: 68,
        muted: false,
        label: 'Громкость',
        position: 'bottom-center',
      }),
    ).toBe('68%');
    expect(
      formatOsdReadout({
        gen: 1,
        category: 'volume',
        level: 68,
        muted: true,
        label: 'Громкость',
        position: 'bottom-center',
      }),
    ).toBe('Выкл');
    expect(
      formatOsdReadout({
        gen: 1,
        category: 'brightness',
        level: 80,
        label: 'Яркость',
        position: 'bottom-center',
      }),
    ).toBe('80%');
    expect(
      formatOsdReadout({
        gen: 1,
        category: 'layout',
        label: 'Раскладка',
        value: 'ru',
        position: 'bottom-center',
      }),
    ).toBe('RU');
    expect(
      formatOsdReadout({
        gen: 1,
        category: 'lock_keys',
        label: 'Caps Lock',
        active: true,
        lockKey: 'caps',
        position: 'bottom-center',
      }),
    ).toBe('Вкл');
    expect(
      formatOsdReadout({
        gen: 1,
        category: 'media',
        label: 'Midnight City',
        value: 'M83',
        source: 'Spotify',
        active: true,
        position: 'bottom-center',
      }),
    ).toBe('M83 · Spotify');

    expect(
      formatOsdAriaLabel(createBrowserPreviewOsdPayload('?view=osd&demo=muted')),
    ).toContain('выключен');

    expect(resolveOsdMotionExitMs('none', false)).toBe(0);
    expect(resolveOsdMotionExitMs('fluid_spring', true)).toBe(80);
    expect(resolveOsdMotionExitMs('snappy', false)).toBe(100);
    expect(resolveOsdMotionExitMs('fluid_spring', false)).toBe(140);
  });
});

describe('OsdView SSR across all 6+ states, Architectural Obsidian CSS & Settings UI', () => {
  const demoStates = [
    { key: 'volume', expectText: '68%', expectCategory: 'volume' },
    { key: 'muted', expectText: 'Выкл', expectCategory: 'volume' },
    { key: 'brightness', expectText: '85%', expectCategory: 'brightness' },
    { key: 'layout', expectText: 'RU', expectCategory: 'layout' },
    { key: 'caps_on', expectText: 'Caps Lock', expectCategory: 'lock_keys' },
    { key: 'caps_off', expectText: 'Выкл', expectCategory: 'lock_keys' },
    { key: 'num_on', expectText: 'Num Lock', expectCategory: 'lock_keys' },
    { key: 'media', expectText: 'Midnight City', expectCategory: 'media' },
    { key: 'media_noart', expectText: 'Ночной эфир', expectCategory: 'media' },
  ] as const;

  it('renders crisp Architectural Obsidian capsules with 18px outline SVGs, scaleX bar, zero emoji & zero tutorial hints', () => {
    for (const demo of demoStates) {
      const payload = createBrowserPreviewOsdPayload(`?view=osd&demo=${demo.key}`);
      const html = renderToStaticMarkup(createElement(OsdView, { initialPayload: payload }));
      expect(html).toContain('class="osd-root"');
      expect(html).not.toContain('shell-osd-root');
      expect(html).toContain(`data-category="${demo.expectCategory}"`);
      expect(html).toContain(demo.expectText);
      expect(html).not.toMatch(EMOJI_RE);
      expect(html).not.toContain('Подсказка');
      expect(html).not.toContain('Нажмите');

      if (demo.key === 'volume' || demo.key === 'muted' || demo.key === 'brightness') {
        expect(html).toContain('osd-bar-fill');
        expect(html).toContain('transform:scaleX(');
        expect(html).toContain('width="18" height="18"');
      }
      if (demo.key === 'muted') {
        expect(html).toContain('is-muted');
        expect(html).toContain('data-muted="true"');
        expect(html).toContain('<line x1="22"');
      }
      if (demo.key === 'media') {
        expect(html).toContain('is-media');
        expect(html).toContain('<img');
      }
      if (demo.key === 'media_noart') {
        expect(html).toContain('is-media');
        expect(html).not.toContain('<img');
        expect(html).toContain('width="18" height="18"');
      }
      if (demo.key === 'layout') {
        expect(html).toContain('class="osd-flag-badge"');
        expect(html).toContain('data-flag-id="ru"');
        expect(html).toContain('width="24" height="16"');
        expect(html).not.toContain('class="osd-keycap"');
      }
    }

    // All 15 mapped keyboard layouts resolve cleanly to crisp 24x16 inline SVG flags
    const expectedFlags: Array<[string, string]> = [
      ['RU', 'ru'],
      ['EN', 'us'],
      ['US', 'us'],
      ['GB', 'gb'],
      ['UK', 'gb'],
      ['UA', 'ua'],
      ['DE', 'de'],
      ['FR', 'fr'],
      ['ES', 'es'],
      ['PL', 'pl'],
      ['KZ', 'kz'],
      ['KK', 'kz'],
      ['BY', 'by'],
      ['BE', 'by'],
      ['IT', 'it'],
      ['TR', 'tr'],
      ['JP', 'jp'],
      ['JA', 'jp'],
      ['CN', 'cn'],
      ['ZH', 'cn'],
      ['KR', 'kr'],
      ['KO', 'kr'],
      ['en-GB', 'gb'],
    ];
    for (const [code, flagId] of expectedFlags) {
      expect(resolveOsdLayoutFlagId(code)).toBe(flagId);
      const html = renderToStaticMarkup(
        createElement(OsdView, {
          initialPayload: {
            ...createBrowserPreviewOsdPayload('?view=osd&demo=layout'),
            value: code,
          },
        }),
      );
      expect(html).toContain(`data-flag-id="${flagId}"`);
      expect(html).toContain('class="osd-flag-badge"');
      expect(html).not.toContain('class="osd-keycap"');
      expect(html).toContain(`aria-label="Раскладка клавиатуры: ${code.toUpperCase()}"`);
      expect(html).not.toMatch(EMOJI_RE);
    }

    // Unmapped language codes gracefully fall back to the clean .osd-keycap text badge
    expect(resolveOsdLayoutFlagId('AR')).toBeNull();
    const unmappedHtml = renderToStaticMarkup(
      createElement(OsdView, {
        initialPayload: {
          ...createBrowserPreviewOsdPayload('?view=osd&demo=layout'),
          value: 'AR',
        },
      }),
    );
    expect(unmappedHtml).toContain('class="osd-keycap"');
    expect(unmappedHtml).toContain('>AR<');
    expect(unmappedHtml).not.toContain('class="osd-flag-badge"');

    const zeroUnmutedHtml = renderToStaticMarkup(
      createElement(OsdView, {
        initialPayload: {
          ...createBrowserPreviewOsdPayload('?view=osd&demo=volume'),
          level: 0,
          muted: false,
        },
      }),
    );
    expect(zeroUnmutedHtml).toContain('M15.54 8.46');
    expect(zeroUnmutedHtml).toContain('opacity="0.35"');
    expect(zeroUnmutedHtml).not.toContain('<line x1="22"');
  });

  it('enforces Architectural Obsidian OSD CSS invariants (dimensions, 16px gutter, GPU scaleX, click-through, >=11px floor)', async () => {
    const osdCss = await readTextAsset('../styles/osd.css');
    expect(osdCss).toContain('pointer-events: none');
    expect(osdCss).toContain('padding: 16px');
    expect(osdCss).toContain('width: 248px');
    expect(osdCss).toContain('height: 48px');
    expect(osdCss).toContain('width: 288px');
    expect(osdCss).toContain('height: 56px');
    expect(osdCss).toContain('transform-origin: left center');
    expect(osdCss).toContain('font-variant-numeric: tabular-nums');
    expect(osdCss).toContain('max(11px, calc(11px * var(--font-scale, 1)))');
    expect(osdCss).toContain('data-motion="none"');
    expect(osdCss).toContain('prefers-reduced-motion: reduce');
    // Reduced-motion exit rule MUST clear forwards-filled entrance animation so opacity fade plays
    expect(osdCss).toMatch(
      /@media \(prefers-reduced-motion: reduce\)[\s\S]*\.osd-capsule\[data-phase="exiting"\][^{]*\{[^}]*animation:\s*none\s*!important/i,
    );
    expect(osdCss).toContain('data-window-hidden="true"');
    // Progress bar MUST NEVER transition layout width/height
    expect(osdCss).not.toMatch(/\.osd-bar-fill[^}]*transition:[^;]*(width|height)/i);

    // Every font-size declaration respects >= 11px floor and scales via --font-scale
    const fontSizeLines = osdCss.match(/font-size\s*:[^;]+;/gi) ?? [];
    expect(fontSizeLines.length).toBeGreaterThan(0);
    for (const line of fontSizeLines) {
      expect(line).toContain('var(--font-scale, 1)');
      const pxMatches = [...line.matchAll(/(\d+(?:\.\d+)?)px/gi)];
      for (const m of pxMatches) {
        expect(Number(m[1]), `sub-11px font-size forbidden: ${line}`).toBeGreaterThanOrEqual(11);
      }
    }

    // Shared category predicate + sole CSS entry point in main.tsx
    expect(isBarOsdCategory('volume')).toBe(true);
    expect(isBarOsdCategory('brightness')).toBe(true);
    expect(isBarOsdCategory('layout')).toBe(false);
    expect(isBarOsdCategory('lock_keys')).toBe(false);
    expect(isBarOsdCategory('media')).toBe(false);
    expect(osdViewSrc).not.toMatch(/import\s+['"][^'"]*\.css['"]/);
    expect(mainSrc).toContain("import './styles/osd.css';");
    const fontsPos = mainSrc.indexOf('./styles/fonts.css');
    const tokensPos = mainSrc.indexOf('./styles/tokens.css');
    const themesPos = mainSrc.indexOf('./styles/themes.css');
    const osdCssPos = mainSrc.indexOf('./styles/osd.css');
    expect(fontsPos).toBeGreaterThanOrEqual(0);
    expect(fontsPos).toBeLessThan(tokensPos);
    expect(tokensPos).toBeLessThan(themesPos);
    expect(themesPos).toBeLessThan(osdCssPos);
  });

  it('renders «Экранные индикаторы (OSD)» toggles and 4 screen placements in StartSettingsOverlay on Windows only', () => {
    expect(startSettingsSrc).toContain('Экранные индикаторы (OSD)');
    for (const label of [
      'Громкость',
      'Яркость',
      'Раскладка',
      'Caps / Num Lock',
      'Медиа',
    ]) {
      expect(startSettingsSrc).toContain(label);
    }

    const baseProps = {
      open: true,
      config: null,
      onClose: () => {},
      onSetBarMode: async () => {},
      onSetSecondaryMode: async () => {},
      onSetAutostart: async () => {},
      onSetAppearance: async () => {},
      onRefreshIndexes: async () => {},
      onRestoreTrayApp: async () => {},
      onRestoreAllTrayApps: async () => {},
      onExportConfig: async () => {},
      onImportConfig: async () => {},
      onRestoreWindowsAndExit: () => {},
    };

    const winHtml = renderToStaticMarkup(
      createElement(StartSettingsOverlay, { ...baseProps, platform: 'windows' }),
    );
    expect(winHtml).not.toMatch(EMOJI_RE);

    const macHtml = renderToStaticMarkup(
      createElement(StartSettingsOverlay, { ...baseProps, platform: 'macos' }),
    );
    expect(macHtml).not.toContain('Экранные индикаторы (OSD)');
  });
});
