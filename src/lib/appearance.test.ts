/// <reference types="vite/client" />
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import mainSrc from '../main.tsx?raw';
import spotCardSrc from '../components/start/SpotCard.tsx?raw';
import startSettingsSrc from '../components/start/StartSettingsOverlay.tsx?raw';
import { StartSettingsOverlay } from '../components/start/StartSettingsOverlay';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

async function assetExists(relPath: string): Promise<boolean> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.existsSync(new URL(relPath, import.meta.url));
}

describe('Architectural Obsidian Settings Studio & theme styling contracts', () => {
  it('retires legacy src/lib/appearance.ts and wires main.tsx, SpotCard, themes.css, and tokens.css cleanly', async () => {
    const themesCssSrc = await readTextAsset('../styles/themes.css');
    const tokensCssSrc = await readTextAsset('../styles/tokens.css');

    // 1. Retired v3 Appearance module is removed and never referenced by main.tsx
    expect(await assetExists('./appearance.ts')).toBe(false);
    expect(mainSrc).not.toContain('./lib/appearance');

    // 1b. vite.config.ts splits JS chunks cleanly without inverting CSS cascade order
    const viteConfigSrc = await readTextAsset('../../vite.config.ts');
    expect(viteConfigSrc).toContain('cssCodeSplit: false');
    expect(viteConfigSrc).toContain('manualChunks');
    expect(viteConfigSrc).toContain("normalized.endsWith('.css')");

    // 2. main.tsx imports fonts.css -> tokens.css -> themes.css and hydrates from theme.json
    const fontsIdx = mainSrc.indexOf("import './styles/fonts.css'");
    const tokensIdx = mainSrc.indexOf("import './styles/tokens.css'");
    const themesIdx = mainSrc.indexOf("import './styles/themes.css'");
    expect(fontsIdx).toBeGreaterThanOrEqual(0);
    expect(tokensIdx).toBeGreaterThan(fontsIdx);
    expect(themesIdx).toBeGreaterThan(tokensIdx);
    expect(mainSrc).toContain('applyThemeProfileToDocument');
    expect(mainSrc).toContain('theme-updated');

    // 3. tokens.css reflects PrismBar 2.0 Architectural Obsidian identity and removes orphaned pre-Story-1.3 .set-glass-* rules
    expect(tokensCssSrc).toContain('PrismBar 2.0 — Architectural Obsidian Design System');
    expect(tokensCssSrc).not.toContain('TestBar — Deep Obsidian Layered Glass Design System');
    expect(tokensCssSrc).not.toContain('.set-glass-grid');
    expect(tokensCssSrc).not.toContain('.set-glass-swatch');

    // 4. SpotCard guards pointer sheen transforms when hoverGlow === 'off'
    expect(spotCardSrc).toContain("dataset.hoverGlow === 'off'");

    // 5. themes.css covers all 8 dark bases (+ legacy carbon/emerald aliases), glass presets, scrim & anti-slop rules
    for (const theme of [
      'obsidian',
      'midnight',
      'espresso',
      'pine',
      'graphite',
      'oled',
      'basalt',
      'amethyst',
      'carbon',
      'emerald',
    ]) {
      expect(themesCssSrc).toContain(`:root[data-theme="${theme}"]`);
    }
    for (const glass of ['matte', 'light', 'frosted', 'liquid', 'crystal', 'obsidian', 'solid']) {
      expect(themesCssSrc).toContain(`:root[data-glass="${glass}"]`);
    }
    expect(themesCssSrc).toContain(':root[data-scrim-active="true"]');
    expect(themesCssSrc).toContain(':root[data-accent-mode="custom"]');
    expect(themesCssSrc).toContain('--global-accent');
    expect(themesCssSrc).toContain(':root[data-gradients="off"]');
    expect(themesCssSrc).toContain('.chassis-aura-layer');
    expect(themesCssSrc).toContain(':root[data-hover-glow="off"]');
    expect(themesCssSrc).toContain('.tb-sheen');
    expect(themesCssSrc).toContain('.spot-sheen');
    expect(themesCssSrc).toContain('.media-ambient');
  });

  it('cleans dead legacy Appearance rules from settings-studio.css and enforces Architectural Obsidian tokens & >=11px typography floor', async () => {
    const settingsStudioCssSrc = await readTextAsset('../styles/settings-studio.css');
    const widgetsCssSrc = await readTextAsset('../styles/widgets.css');

    // 1. Studio dimensions, custom scrollbars, Architectural Obsidian rail sidebar & AA sidebar footer contrast
    expect(settingsStudioCssSrc).toContain('.settings-window-host');
    expect(settingsStudioCssSrc).toContain('grid-template-columns: 224px minmax(0, 1fr)');
    expect(settingsStudioCssSrc).toContain('::-webkit-scrollbar');
    expect(settingsStudioCssSrc).toContain('var(--bg-rail, #121216)');
    expect(settingsStudioCssSrc).toContain('var(--border-hairline, rgba(244, 244, 246, 0.075))');
    const sidebarFootBlock = settingsStudioCssSrc.match(/\.stv-rail-foot\s*\{[^}]*\}/)?.[0] ?? '';
    expect(sidebarFootBlock).toContain('color: var(--ink-muted, #9494a3)');
    expect(sidebarFootBlock).not.toContain('var(--t4)');

    // 2. Preserves all active Settings Studio Variant A layout & shared banner selectors
    for (const activeSelector of [
      '.stv-chrome',
      '.stv-rail',
      '.stv-list',
      '.stv-row',
      '.stv-widget-grid',
      '.stv-preview-stage',
      '.stv-disclosure',
      '.start-update-banner',
      '.mac-ax-banner',
    ]) {
      expect(settingsStudioCssSrc).toContain(activeSelector);
    }

    // 3. Dead pre-Story-1.3 Appearance CSS & legacy Indigo defaults stay permanently removed
    for (const deadToken of [
      '.studio-live-preview',
      '.studio-pv-stage',
      '.studio-pv-aura',
      '.studio-theme-grid',
      '.studio-theme-card',
      '.studio-glass-grid',
      '.set-glass-swatch',
      '.studio-swatch-row',
      '.studio-swatches',
      '.studio-accent-swatch',
      '.studio-accent-fill',
      '.studio-reset-btn',
    ]) {
      expect(settingsStudioCssSrc).not.toContain(deadToken);
    }
    expect(settingsStudioCssSrc.toLowerCase()).not.toContain('#818cf8');

    // 4. DESIGN.md typography floor: every px font-size in settings-studio.css and weather city subtitle in widgets.css is >= 11px
    const fontSizes = [...settingsStudioCssSrc.matchAll(/font-size:\s*([0-9.]+)px/g)].map((m) =>
      Number.parseFloat(m[1]),
    );
    expect(fontSizes.length).toBeGreaterThan(0);
    for (const size of fontSizes) {
      expect(size, `settings-studio.css contains sub-11px font-size: ${size}px`).toBeGreaterThanOrEqual(11);
    }
    const weatherCitySubBlock = widgetsCssSrc.match(/\.weather-city-opt-sub\s*\{[^}]*\}/)?.[0] ?? '';
    expect(weatherCitySubBlock).toContain('font-size: 11px');
  });

  it('renders StartSettingsOverlay with Architectural Obsidian Style Studio and active behavioral sections', () => {
    const html = renderToStaticMarkup(
      createElement(StartSettingsOverlay, {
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
      }),
    );
    expect(html).toContain('Внешний вид');
    expect(html).toContain('Панель и Пуск');
    expect(html).toContain('Проводник и Задачи');
    expect(html).toContain('Клавиши и оверлеи');
    expect(html).toContain('Скриншоты');
    expect(html).toContain('Привязка окон');
    expect(html).toContain('Система');
    expect(html).toContain('Поиск настроек');
    expect(html).toContain('Студия стиля');
    expect(html).toContain('База поверхности');
    expect(html).toContain('Материал и прозрачность');
    expect(html).toContain('Акцентный цвет');
    expect(html).toContain('Предпросмотр Экосистемы');
    expect(html).toContain('Сбросить');
    expect(html).not.toContain('Градиенты и фоновая аура');
    expect(html).not.toContain('Подсветка при наведении и от курсора');
    expect(html).not.toMatch(/\p{Extended_Pictographic}/u);

    // Source contracts on StartSettingsOverlay (Style Studio + canonical Settings group classes + bar/start sections)
    expect(startSettingsSrc).toContain('StyleStudio');
    expect(startSettingsSrc).toContain('onOpenSpaceWidgets');
    expect(startSettingsSrc).toContain('widgetsPosition');
    expect(startSettingsSrc).toContain('clockDateFormat');
    expect(startSettingsSrc).toContain('clockLayout');
    expect(startSettingsSrc).toContain('defaultTileSize');
    expect(startSettingsSrc).not.toContain('set-card');
    expect(startSettingsSrc).not.toContain('set-rows');
  });
});
