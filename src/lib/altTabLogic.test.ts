/// <reference types="vite/client" />
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  clipRectToViewport,
  computeAltTabColumns,
  computeInitialAltTabIndex,
  computeSvgCutoutHoles,
  createBrowserPreviewAltTabSession,
  DEFAULT_ALTTAB_SETTINGS,
  getFallbackInitials,
  mergeAltTabSettings,
  MOCK_ALTTAB_PREVIEW_ITEMS,
  navigateAltTabGrid,
  normalizeAltTabSettings,
  removeAltTabItem,
  stepAltTabSelection,
  stepAltTabWheel,
} from './altTabLogic';
import type { AltTabSessionPayload } from './ipc';
import { AltTabView } from '../components/overlays/AltTabView';
import altTabViewSrc from '../components/overlays/AltTabView.tsx?raw';
import mainSrc from '../main.tsx?raw';
import settingsSrc from '../components/start/StartSettingsOverlay.tsx?raw';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

describe('PrismBar 2.0 Window Switcher (Alt+Tab) logic, SVG cutouts & Architectural Obsidian UI', () => {
  it('computes initial selection for forward/reverse Alt+Tab, single window, and empty list', () => {
    expect(computeInitialAltTabIndex(4, false)).toBe(1);
    expect(computeInitialAltTabIndex(4, true)).toBe(3);
    expect(computeInitialAltTabIndex(2, false)).toBe(1);
    expect(computeInitialAltTabIndex(2, true)).toBe(1);
    expect(computeInitialAltTabIndex(1, false)).toBe(0);
    expect(computeInitialAltTabIndex(1, true)).toBe(0);
    expect(computeInitialAltTabIndex(0, false)).toBeNull();
    expect(computeInitialAltTabIndex(0, true)).toBeNull();
  });

  it('steps selection via Tab, Shift+Tab, grid arrows, compact list arrows, and mouse wheel', () => {
    // Tab / Shift+Tab wrap
    expect(stepAltTabSelection(4, 1, false)).toBe(2);
    expect(stepAltTabSelection(4, 3, false)).toBe(0);
    expect(stepAltTabSelection(4, 0, true)).toBe(3);
    expect(stepAltTabSelection(1, 0, false)).toBe(0);
    expect(stepAltTabSelection(0, null, false)).toBeNull();

    // Grid columns layout
    expect(computeAltTabColumns(0, false, 4)).toBe(1);
    expect(computeAltTabColumns(3, false, 4)).toBe(3);
    expect(computeAltTabColumns(4, false, 4)).toBe(4);
    expect(computeAltTabColumns(6, false, 4)).toBe(3);
    expect(computeAltTabColumns(8, false, 4)).toBe(4);
    expect(computeAltTabColumns(6, true, 4)).toBe(1);

    // 5 items in 3 cols: [0,1,2] / [3,4]
    expect(navigateAltTabGrid(5, 1, 3, 'down')).toBe(4);
    expect(navigateAltTabGrid(5, 4, 3, 'down')).toBe(1);
    expect(navigateAltTabGrid(5, 2, 3, 'down')).toBe(4);
    expect(navigateAltTabGrid(5, 2, 3, 'up')).toBe(4);
    expect(navigateAltTabGrid(5, 4, 3, 'up')).toBe(1);
    expect(navigateAltTabGrid(5, 0, 3, 'left')).toBe(4);
    expect(navigateAltTabGrid(5, 4, 3, 'right')).toBe(0);

    // Compact 1-col list
    expect(navigateAltTabGrid(3, 0, 1, 'up')).toBe(2);
    expect(navigateAltTabGrid(3, 2, 1, 'down')).toBe(0);

    // Mouse wheel stepping (up -> prev, down -> next, 0 -> unchanged)
    expect(stepAltTabWheel(4, 1, 120)).toBe(2);
    expect(stepAltTabWheel(4, 1, -120)).toBe(0);
    expect(stepAltTabWheel(4, 0, -120)).toBe(3);
    expect(stepAltTabWheel(4, 2, 0)).toBe(2);
    expect(stepAltTabWheel(0, null, 120)).toBeNull();
  });

  it('removes closed cards cleanly and re-selects neighbor or clears when empty', () => {
    const items = MOCK_ALTTAB_PREVIEW_ITEMS.slice(0, 3); // hwnds 1001, 1002, 1003
    const remMid = removeAltTabItem(items, 1, 1002);
    expect(remMid.items.map((w) => w.hwnd)).toEqual([1001, 1003]);
    expect(remMid.selectedIndex).toBe(1);
    expect(remMid.selectedHwnd).toBe(1003);

    const remLast = removeAltTabItem(remMid.items, remMid.selectedIndex, 1003);
    expect(remLast.items.map((w) => w.hwnd)).toEqual([1001]);
    expect(remLast.selectedIndex).toBe(0);
    expect(remLast.selectedHwnd).toBe(1001);

    const remOnly = removeAltTabItem(remLast.items, remLast.selectedIndex, 1001);
    expect(remOnly.items).toEqual([]);
    expect(remOnly.selectedIndex).toBeNull();
    expect(remOnly.selectedHwnd).toBeNull();
  });

  it('computes SVG alpha=0 cutout holes strictly for live slots and omits minimized/fallback cards', () => {
    const shellRect = { x: 8, y: 8, width: 700, height: 360 };
    const holes = computeSvgCutoutHoles(
      shellRect,
      [
        {
          hwnd: 1001,
          destRect: { x: 34, y: 66, width: 180, height: 100 },
          fallback: false,
        },
        {
          hwnd: 1002,
          destRect: { x: 250, y: 66, width: 56, height: 100 }, // portrait 9:16 letterboxed
          fallback: false,
        },
        {
          hwnd: 1006,
          destRect: null,
          fallback: true, // minimized card must stay 100% opaque matte
          fallbackImage: 'data:image/png;base64,AAA',
        },
      ],
      8,
    );

    expect(holes).toHaveLength(2);
    expect(holes[0]).toEqual({
      hwnd: 1001,
      x: 26,
      y: 58,
      width: 180,
      height: 100,
      rx: 8,
    });
    expect(holes[1]).toEqual({
      hwnd: 1002,
      x: 242,
      y: 58,
      width: 56,
      height: 100,
      rx: 8,
    });

    // Clipping cutout holes against `.alttab-scroll` padding-box bounds prevents header bleed
    const clippedHoles = computeSvgCutoutHoles(
      shellRect,
      [
        {
          hwnd: 1001,
          destRect: { x: 34, y: 20, width: 180, height: 100 }, // starts at relY=12, above scroll top=52
          fallback: false,
        },
      ],
      8,
      { x: 16, y: 52, width: 668, height: 292 },
    );
    expect(clippedHoles).toEqual([
      {
        hwnd: 1001,
        x: 26,
        y: 52,
        width: 180,
        height: 60,
        rx: 8,
      },
    ]);

    // Scroll viewport clipping drops fully scrolled-out slots cleanly
    expect(
      clipRectToViewport(
        { x: 20, y: -120, width: 200, height: 100 },
        { x: 16, y: 50, width: 680, height: 280 },
      ),
    ).toBeNull();
    expect(
      clipRectToViewport(
        { x: 20, y: 30, width: 200, height: 100 },
        { x: 16, y: 50, width: 680, height: 280 },
      ),
    ).toEqual({ x: 20, y: 50, width: 200, height: 80 });
  });

  it('normalizes AltTabSettings safely and generates alphanumeric fallback initials', () => {
    expect(DEFAULT_ALTTAB_SETTINGS).toEqual({
      currentMonitorOnly: false,
      compactMode: false,
    });
    expect(normalizeAltTabSettings(undefined)).toEqual(DEFAULT_ALTTAB_SETTINGS);
    expect(mergeAltTabSettings(undefined, { compactMode: true })).toEqual({
      currentMonitorOnly: false,
      compactMode: true,
    });
    expect(getFallbackInitials('Obsidian Explorer', '')).toBe('OE');
    expect(getFallbackInitials('Kapsula', '')).toBe('KA');
    expect(getFallbackInitials('', 'Терминал')).toBe('ТЕ');
  });

  it('renders grid, compact, minimized fallback, and empty states with Architectural Obsidian anti-slop invariants', async () => {
    const css = await readTextAsset('../styles/alttab.css');
    const emojiRe = /\p{Extended_Pictographic}/u;

    // 1. Grid mode with active + minimized card
    const gridSession = createBrowserPreviewAltTabSession('');
    const gridHtml = renderToStaticMarkup(
      React.createElement(AltTabView, { initialSession: gridSession }),
    );
    expect(gridHtml).toContain('Переключатель окон');
    expect(gridHtml).toContain('Alt+Tab');
    expect(gridHtml).toContain('Obsidian Explorer');
    expect(gridHtml).toContain('Свёрнуто');
    expect(gridHtml).toContain('2 / 6');
    expect(gridHtml).not.toMatch(emojiRe);
    // Zero inline tutorial hints
    expect(gridHtml).not.toContain('СКМ закрыть');
    expect(gridHtml).not.toContain('Нажмите Tab');

    // 2. Compact list mode + current monitor pill (zero thumbnail slots)
    const compactSession = createBrowserPreviewAltTabSession('?mode=compact&monitor=current');
    const compactHtml = renderToStaticMarkup(
      React.createElement(AltTabView, { initialSession: compactSession }),
    );
    expect(compactHtml).toContain('alttab-compact-list');
    expect(compactHtml).toContain('Текущий монитор');
    expect(compactHtml).not.toContain('alttab-thumb-slot');
    expect(compactHtml).not.toMatch(emojiRe);

    // 3. Empty state (quiet Russian label, zero emoji)
    const emptySession: AltTabSessionPayload = createBrowserPreviewAltTabSession(
      '?mode=empty&monitor=current',
    );
    const emptyHtml = renderToStaticMarkup(
      React.createElement(AltTabView, { initialSession: emptySession }),
    );
    expect(emptyHtml).toContain('На этом мониторе нет открытых окон');
    expect(emptyHtml).not.toMatch(emojiRe);

    // 4. CSS anti-slop, AD-12, contained shadow & typography invariants
    expect(css).toContain('backdrop-filter: none !important');
    expect(css).toContain('padding: 16px');
    expect(css).toContain('width: 24px');
    expect(css).toContain('height: 24px');
    expect(css).toContain('::-webkit-scrollbar');
    expect(css).not.toContain('scrollbar-width:');
    expect(css).not.toContain('scrollbar-color:');
    expect(css).toContain('prefers-reduced-motion: reduce');
    expect(css).toContain('data-window-hidden="true"');
    expect(css).toContain('var(--font-scale, 1)');
    // Strict DESIGN.md >= 11px font-size floor (no raw sub-11px pixel sizes)
    const fontSizeLines = css.match(/font-size\s*:[^;]+;/gi) ?? [];
    expect(fontSizeLines.length).toBeGreaterThan(0);
    for (const line of fontSizeLines) {
      expect(line).toContain('var(--font-scale, 1)');
      const pxMatches = [...line.matchAll(/(\d+(?:\.\d+)?)px/gi)];
      for (const m of pxMatches) {
        expect(Number(m[1]), `sub-11px font-size forbidden: ${line}`).toBeGreaterThanOrEqual(11);
      }
    }
    // Zero hover vertical bounce (translateY(-2px) etc. banned on cards)
    expect(css).not.toMatch(/\.alttab-card:hover\s*\{[^}]*translateY/i);
    expect(css).not.toMatch(/\.alttab-compact-row:hover\s*\{[^}]*translateY/i);
    expect(css).not.toMatch(/translateY\s*\(/i);

    // 5. main.tsx is sole CSS entry point & routes ?view=alttab directly to AltTabView
    expect(altTabViewSrc).not.toMatch(/import\s+['"][^'"]*\.css['"]/);
    const fontsPos = mainSrc.indexOf('./styles/fonts.css');
    const tokensPos = mainSrc.indexOf('./styles/tokens.css');
    const themesPos = mainSrc.indexOf('./styles/themes.css');
    const alttabCssPos = mainSrc.indexOf('./styles/alttab.css');
    expect(fontsPos).toBeGreaterThanOrEqual(0);
    expect(fontsPos).toBeLessThan(tokensPos);
    expect(tokensPos).toBeLessThan(themesPos);
    expect(themesPos).toBeLessThan(alttabCssPos);
    expect(mainSrc).toContain("case 'alttab':");
    expect(mainSrc).toContain('<AltTabView />');
    expect(mainSrc).toContain("'alttab-show'");
    expect(mainSrc).toContain("'alttab-hide'");

    // 6. StartSettingsOverlay exposes Alt+Tab monitor scope & display mode toggles
    expect(settingsSrc).toContain('Переключатель окон (Alt+Tab)');
    expect(settingsSrc).toContain('Все мониторы');
    expect(settingsSrc).toContain('Только текущий монитор');
    expect(settingsSrc).toContain('Сетка с превью');
    expect(settingsSrc).toContain('Компактный список');
    expect(settingsSrc).toContain('setAltTabSettings');
  });
});
