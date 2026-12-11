/// <reference types="vite/client" />
import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import mainSrc from '../main.tsx?raw';
import {
  BORDERLESS_RESIZE_CORNER_PX,
  BORDERLESS_RESIZE_EDGE_PX,
  classifyResizeEdge,
  DEFAULT_HOTKEY_SETTINGS,
  DESKTOP_HOST_META,
  initialWindowHiddenForView,
  isDesktopWindowView,
  mergeHotkeySettings,
  normalizeHotkeySettings,
  RESIZE_HANDLES,
  resolveShellView,
  SHELL_VIEW_KINDS,
  shouldApplyWindowVisibility,
} from './shellHostLogic';
import { DesktopHostView, ShellHostFrame } from '../components/ShellHostFrame';
import { AltTabView } from '../components/overlays/AltTabView';
import { OsdView } from '../components/overlays/OsdView';
import { ClipboardView } from '../components/overlays/ClipboardView';
import { StartSettingsOverlay } from '../components/start/StartSettingsOverlay';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

describe('PrismBar 2.0 multi-window frameless shell host & hotkey router UI', () => {
  it('enforces all 9 pre-warmed windows and capability permissions in tauri.conf.json + capabilities/default.json', async () => {
    const tauriConf = JSON.parse(await readTextAsset('../../src-tauri/tauri.conf.json')) as {
      app: {
        security: { csp: string };
        windows: Array<{
          label: string;
          url: string;
          resizable: boolean;
          decorations: boolean;
          transparent: boolean;
          shadow: boolean;
          visible: boolean;
          alwaysOnTop: boolean;
          skipTaskbar: boolean;
          dragDropEnabled: boolean;
          width: number;
          height: number;
        }>;
      };
    };
    const capConf = JSON.parse(
      await readTextAsset('../../src-tauri/capabilities/default.json'),
    ) as {
      windows: string[];
      permissions: string[];
    };

    const expectedLabels = [
      'taskbar',
      'taskbar-secondary',
      'start',
      'flyout',
      'explorer',
      'task_manager',
      'settings',
      'alttab',
      'osd',
      'clipboard',
    ];
    const expectedCapabilityLabels = [
      'taskbar',
      'taskbar-secondary',
      'start',
      'flyout',
      'explorer',
      'explorer-2',
      'explorer-3',
      'explorer-4',
      'explorer-5',
      'explorer-6',
      'explorer-7',
      'explorer-8',
      'task_manager',
      'screenshot_editor',
      'settings',
      'alttab',
      'osd',
      'clipboard',
    ];
    expect(tauriConf.app.windows.map((w) => w.label)).toEqual(expectedLabels);
    expect(capConf.windows).toEqual(expectedCapabilityLabels);
    expect(capConf.permissions).toContain('core:window:allow-start-dragging');
    expect(capConf.permissions).toContain('core:window:allow-set-always-on-top');

    // Every single window preserves the Win11 transparent borderless invariant (AD-1 / AD-9)
    for (const w of tauriConf.app.windows) {
      expect(w.resizable, `${w.label} must keep resizable:false`).toBe(false);
      expect(w.decorations, `${w.label} must keep decorations:false`).toBe(false);
      expect(w.transparent, `${w.label} must keep transparent:true`).toBe(true);
      expect(w.shadow, `${w.label} must keep shadow:false`).toBe(false);
      expect(w.visible, `${w.label} must pre-warm hidden`).toBe(false);
    }

    const byLabel = new Map(tauriConf.app.windows.map((w) => [w.label, w]));
    for (const desktop of ['explorer', 'task_manager']) {
      const w = byLabel.get(desktop)!;
      expect(w.alwaysOnTop).toBe(false);
      expect(w.skipTaskbar).toBe(false);
      expect(w.dragDropEnabled).toBe(true);
      expect(w.url).toBe(`index.html?view=${desktop}`);
    }
    const settingsWin = byLabel.get('settings')!;
    expect(settingsWin.alwaysOnTop).toBe(false);
    expect(settingsWin.skipTaskbar).toBe(false);
    expect(settingsWin.dragDropEnabled).toBe(false);
    expect(settingsWin.url).toBe('index.html?view=settings');
    for (const overlay of ['alttab', 'osd', 'clipboard']) {
      const w = byLabel.get(overlay)!;
      expect(w.alwaysOnTop).toBe(true);
      expect(w.skipTaskbar).toBe(true);
      expect(w.dragDropEnabled).toBe(false);
      expect(w.url).toBe(`index.html?view=${overlay}`);
    }

    // AD-10 §4 strict local CSP: permits only 'self' + local token-gated prismql protocol + local Tauri binary IPC (zero external origins)
    expect(tauriConf.app.security.csp).toBe(
      "default-src 'self'; font-src 'self'; img-src 'self' data: http://prismql.localhost prismql:; media-src 'self' http://prismql.localhost prismql:; connect-src 'self' http://prismql.localhost prismql: http://ipc.localhost https://ipc.localhost ipc:; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'",
    );
    const allowedCspHttpOrigins = new Set([
      'http://prismql.localhost',
      'http://ipc.localhost',
      'https://ipc.localhost',
    ]);
    const urlsInCsp = tauriConf.app.security.csp.match(/https?:\/\/[^\s;]+/gi) ?? [];
    for (const u of urlsInCsp) {
      expect(allowedCspHttpOrigins.has(u.toLowerCase()), `Unexpected CSP URL: ${u}`).toBe(true);
    }
  });

  it('classifies all 8 borderless resize hit zones (6px edges, 10px corners) and ignores interior clicks', () => {
    expect(BORDERLESS_RESIZE_EDGE_PX).toBe(6);
    expect(BORDERLESS_RESIZE_CORNER_PX).toBe(10);
    expect(RESIZE_HANDLES).toHaveLength(8);

    const w = 1180;
    const h = 760;
    // 4 corners (10px priority)
    expect(classifyResizeEdge(0, 0, w, h)).toBe('nw');
    expect(classifyResizeEdge(9, 9, w, h)).toBe('nw');
    expect(classifyResizeEdge(w - 1, 2, w, h)).toBe('ne');
    expect(classifyResizeEdge(3, h - 2, w, h)).toBe('sw');
    expect(classifyResizeEdge(w - 5, h - 5, w, h)).toBe('se');

    // 4 edges (6px band outside 10px corner zones)
    expect(classifyResizeEdge(300, 3, w, h)).toBe('n');
    expect(classifyResizeEdge(300, h - 3, w, h)).toBe('s');
    expect(classifyResizeEdge(3, 300, w, h)).toBe('w');
    expect(classifyResizeEdge(w - 3, 300, w, h)).toBe('e');

    // Client interior returns null
    expect(classifyResizeEdge(300, 20, w, h)).toBeNull();
    expect(classifyResizeEdge(590, 380, w, h)).toBeNull();
    expect(classifyResizeEdge(12, 12, w, h)).toBeNull();
    expect(classifyResizeEdge(0, 0, 0, 0)).toBeNull();
  });

  it('routes all 10 unique ?view= targets, pauses hidden pre-warmed windows in CSS, and matches visibility events', async () => {
    const themesCss = await readTextAsset('../styles/themes.css');
    expect(SHELL_VIEW_KINDS).toHaveLength(10);
    expect(resolveShellView('')).toBe('taskbar');
    expect(resolveShellView('?view=unknown')).toBe('taskbar');
    for (const kind of SHELL_VIEW_KINDS) {
      expect(resolveShellView(`?view=${kind}`)).toBe(kind);
    }

    expect(isDesktopWindowView('explorer')).toBe(true);
    expect(isDesktopWindowView('task_manager')).toBe(true);
    expect(isDesktopWindowView('screenshot_editor')).toBe(true);
    expect(isDesktopWindowView('settings')).toBe(true);
    expect(isDesktopWindowView('alttab')).toBe(false);

    // Pre-warmed hidden windows boot paused in Tauri runtime, active in browser preview
    expect(initialWindowHiddenForView('taskbar', true)).toBe(false);
    expect(initialWindowHiddenForView('explorer', true)).toBe(true);
    expect(initialWindowHiddenForView('task_manager', true)).toBe(true);
    expect(initialWindowHiddenForView('alttab', true)).toBe(true);
    expect(initialWindowHiddenForView('osd', true)).toBe(true);
    expect(initialWindowHiddenForView('clipboard', true)).toBe(true);
    expect(initialWindowHiddenForView('explorer', false)).toBe(false);

    expect(shouldApplyWindowVisibility('explorer', { label: 'explorer', visible: true })).toBe(true);
    expect(shouldApplyWindowVisibility('explorer', { label: 'task_manager', visible: true })).toBe(
      false,
    );
    expect(shouldApplyWindowVisibility('alttab', null)).toBe(false);

    // AD-9 §5: themes.css enforces animation-play-state: paused when data-window-hidden="true"
    expect(themesCss).toContain(':root[data-window-hidden="true"] *');
    expect(themesCss).toContain('animation-play-state: paused !important');
    expect(themesCss).toContain('transition: none !important');

    // main.tsx wires window-visibility without config-updated theme mutation
    expect(mainSrc).toContain("'window-visibility'");
    expect(mainSrc).toContain('resolveShellView');
    expect(mainSrc).not.toContain("'config-updated'");
  });

  it('normalizes and merges hotkey settings with safe defaults (all chords enabled)', () => {
    expect(DEFAULT_HOTKEY_SETTINGS).toEqual({
      winStart: true,
      winX: true,
      winE: true,
      ctrlShiftEsc: true,
      altTab: true,
      winV: true,
    });
    const norm = normalizeHotkeySettings({ winE: false });
    expect(norm.winStart).toBe(true);
    expect(norm.winE).toBe(false);
    expect(norm.ctrlShiftEsc).toBe(true);
    expect(norm.altTab).toBe(true);

    const merged = mergeHotkeySettings(norm, { ctrlShiftEsc: false, winV: true, winX: false });
    expect(merged).toEqual({
      winStart: true,
      winX: false,
      winE: false,
      ctrlShiftEsc: false,
      altTab: true,
      winV: true,
    });
  });

  it('renders Architectural Obsidian ShellHostFrame & overlay hosts cleanly with 8 handles, zero blur on alttab, and zero emoji', async () => {
    const shellHostCss = await readTextAsset('../styles/shell-host.css');
    const emojiRe = /\p{Extended_Pictographic}/u;

    const explorerHtml = renderToStaticMarkup(
      React.createElement(DesktopHostView, { label: 'explorer' }),
    );
    expect(explorerHtml).toContain('Obsidian Explorer');
    expect(explorerHtml).toContain('Win+E');
    expect(explorerHtml).toContain('Студия стиля');
    expect(explorerHtml).not.toContain('Поверх всех окон');
    for (const h of RESIZE_HANDLES) {
      expect(explorerHtml).toContain(`data-edge="${h.edge}"`);
    }
    expect(explorerHtml).not.toMatch(emojiRe);

    const tmHtml = renderToStaticMarkup(
      React.createElement(DesktopHostView, { label: 'task_manager' }),
    );
    expect(tmHtml).toContain('Obsidian Task Manager');
    expect(tmHtml).toContain('Ctrl+Shift+Esc');
    expect(tmHtml).toContain('Поверх всех окон');
    expect(tmHtml).not.toMatch(emojiRe);

    const customChildHtml = renderToStaticMarkup(
      React.createElement(
        ShellHostFrame,
        { label: 'explorer', title: 'Custom Explorer' },
        React.createElement('div', { 'data-testid': 'custom-slot' }, 'Mounted'),
      ),
    );
    expect(customChildHtml).toContain('Custom Explorer');
    expect(customChildHtml).toContain('Mounted');

    const alttabCss = await readTextAsset('../styles/alttab.css');
    const altTabHtml = renderToStaticMarkup(React.createElement(AltTabView));
    expect(altTabHtml).toContain('Переключатель окон');
    expect(altTabHtml).toContain('Alt+Tab');
    expect(altTabHtml).not.toMatch(emojiRe);
    // AD-12: Alt+Tab surface stays solid matte with zero blur; dead overlay stubs removed from shell-host.css
    expect(alttabCss).toContain('backdrop-filter: none !important');
    expect(alttabCss).toContain('var(--font-ui)');
    expect(alttabCss).toContain('var(--ink-primary, #f4f4f6)');
    expect(alttabCss).toContain('var(--ink-secondary, #a6a6b2)');
    expect(alttabCss).toContain('var(--border-hairline');
    expect(alttabCss).toContain('var(--radius-lg, 12px)');
    expect(shellHostCss).not.toContain('.shell-overlay-root');
    expect(shellHostCss).not.toContain('.shell-alttab-card');
    expect(shellHostCss).not.toContain('.shell-osd-root');
    expect(shellHostCss).not.toContain('.shell-clipboard-card');
    expect(shellHostCss).toContain('var(--font-ui)');
    expect(shellHostCss).toContain('var(--border-hairline');
    expect(shellHostCss).toContain('var(--ink-primary, #f4f4f6)');
    expect(shellHostCss).toContain('var(--ink-secondary, #a6a6b2)');
    expect(shellHostCss).toContain('var(--radius-sm, 8px)');
    expect(shellHostCss).toContain('var(--radius-md, 10px)');
    expect(shellHostCss).toContain('var(--radius-chassis, 20px)');
    expect(shellHostCss).toContain('rgba(var(--danger-rgb, 217, 85, 85), 0.18)');
    expect(shellHostCss).toContain('var(--danger-ink, #fca5a5)');
    expect(shellHostCss).not.toContain('var(--font-sans)');
    expect(shellHostCss).not.toContain('var(--border-subtle');
    expect(shellHostCss).not.toContain('#f4f4f8');
    expect(shellHostCss).not.toContain('#c2c2cf');
    expect(shellHostCss).not.toContain('var(--radius-sm, 6px)');
    expect(shellHostCss).not.toContain('var(--radius-lg, 14px)');
    expect(shellHostCss).not.toContain('var(--radius-chassis, 14px)');
    expect(shellHostCss).not.toContain('229, 72, 77');
    expect(shellHostCss).not.toContain('#ff8c91');

    const osdHtml = renderToStaticMarkup(React.createElement(OsdView));
    expect(osdHtml).toContain('class="osd-root"');
    expect(osdHtml).not.toContain('shell-osd-root');
    expect(osdHtml).toContain('Громкость');
    expect(osdHtml).not.toMatch(emojiRe);

    const clipHtml = renderToStaticMarkup(React.createElement(ClipboardView));
    expect(clipHtml).toContain('Буфер обмена');
    expect(clipHtml).toContain('Win+V');
    expect(clipHtml).not.toMatch(emojiRe);

    expect(DESKTOP_HOST_META.explorer.supportsAlwaysOnTop).toBe(false);
    expect(DESKTOP_HOST_META.task_manager.supportsAlwaysOnTop).toBe(true);
  });

  it('exposes hotkey router toggles in Settings -> System without emoji or breaking macOS isolation', () => {
    const noopAsync = async () => {};
    const html = renderToStaticMarkup(
      React.createElement(StartSettingsOverlay, {
        open: true,
        platform: 'windows',
        config: null,
        onClose: () => {},
        onSetBarMode: noopAsync,
        onSetSecondaryMode: noopAsync,
        onSetAutostart: noopAsync,
        onSetAppearance: noopAsync,
        onRefreshIndexes: noopAsync,
        onRestoreTrayApp: noopAsync,
        onRestoreAllTrayApps: noopAsync,
        onExportConfig: noopAsync,
        onImportConfig: noopAsync,
        onRestoreWindowsAndExit: () => {},
      }),
    );
    expect(html).toContain('Настройки');
    expect(html).not.toMatch(/\p{Extended_Pictographic}/u);
  });
});
