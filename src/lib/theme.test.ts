/// <reference types="vite/client" />
import { afterEach, describe, expect, it, vi } from 'vitest';
import mainSrc from '../main.tsx?raw';
import ipcSrc from './ipc.ts?raw';
import startViewSrc from '../components/StartView.tsx?raw';
import taskbarViewSrc from '../components/TaskbarView.tsx?raw';
import flyoutViewSrc from '../components/FlyoutView.tsx?raw';
import {
  getMotionModeSnapshot,
  getReducedMotionSnapshot,
  resolveSurfaceMotion,
} from './useReducedMotion';
import {
  applyThemeProfileToDocument,
  CURATED_DARK_BASES,
  CURATED_KAPSULA_ACCENTS,
  DEFAULT_RESOLVED_TOKENS,
  DEFAULT_THEME_PROFILE,
  LOCKED_TASKBAR_HEIGHT_PX,
  normalizeThemeProfile,
  shouldApplyThemeUpdate,
  type ThemeProfile,
  type ThemeRootTarget,
} from './theme';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

async function readBinaryAsset(relPath: string): Promise<Uint8Array> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url));
}

function createMockRoot(): {
  root: ThemeRootTarget;
  cssVars: Record<string, string>;
} {
  const cssVars: Record<string, string> = {};
  const dataset: Record<string, string | undefined> = {};
  const root: ThemeRootTarget = {
    dataset,
    style: {
      setProperty: (name: string, value: string | null) => {
        if (value === null) {
          delete cssVars[name];
        } else {
          cssVars[name] = value;
        }
      },
    },
  };
  return { root, cssVars };
}

describe('Ecosystem Theme Profile client & Architectural Obsidian typography', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('matches AD-8 canonical Architectural Obsidian defaults and 45 resolvedTokens', () => {
    expect(DEFAULT_THEME_PROFILE.schemaVersion).toBe(1);
    expect(DEFAULT_THEME_PROFILE.activePresetId).toBe('architectural-obsidian');
    expect(DEFAULT_THEME_PROFILE.palette.basePreset).toBe('obsidian');
    expect(DEFAULT_THEME_PROFILE.glass.depthPreset).toBe('matte');
    expect(DEFAULT_THEME_PROFILE.glass.opacity).toBe(1.0);
    expect(DEFAULT_THEME_PROFILE.glass.backdropMode).toBe('none');
    expect(DEFAULT_THEME_PROFILE.accent.mode).toBe('custom');
    expect(DEFAULT_THEME_PROFILE.accent.hex).toBe('#d95826');
    expect(DEFAULT_THEME_PROFILE.accent.rgb).toBe('217, 88, 38');
    expect(DEFAULT_RESOLVED_TOKENS.taskbarHeightPx).toBe(LOCKED_TASKBAR_HEIGHT_PX);
    expect(Object.keys(DEFAULT_RESOLVED_TOKENS)).toHaveLength(45);
    expect(CURATED_DARK_BASES.map((b) => b.id)).toEqual([
      'obsidian',
      'midnight',
      'espresso',
      'pine',
      'graphite',
      'oled',
      'basalt',
      'amethyst',
    ]);
    expect(CURATED_KAPSULA_ACCENTS).toHaveLength(6);
    expect(CURATED_KAPSULA_ACCENTS[0].hex).toBe('#d95826');
  });

  it('applies Architectural Obsidian CSS tokens, legacy bridge vars, <70% scrim, anti-slop hoverGlow=off, and 58px lock', () => {
    const { root, cssVars } = createMockRoot();

    // 1. Default matte obsidian
    applyThemeProfileToDocument(DEFAULT_THEME_PROFILE, root);
    expect(root.dataset).toMatchObject({
      theme: 'obsidian',
      glass: 'matte',
      glassOpaque: 'true',
      backdropMode: 'none',
      accentMode: 'custom',
      scrimActive: 'false',
      gradients: 'off',
      hoverGlow: 'off',
      radius: 'standard',
      density: 'comfortable',
      motion: 'fluid_spring',
      tactilePress: 'on',
    });
    expect(cssVars['--bg-canvas']).toBe('#0e0e11');
    expect(cssVars['--bg-rail']).toBe('#121216');
    expect(cssVars['--bg-surface-1']).toBe('#17171c');
    expect(cssVars['--bg-surface-2']).toBe('#1f1f26');
    expect(cssVars['--bg-surface-3']).toBe('#282831');
    expect(cssVars['--ink-muted']).toBe('#9494a3');
    expect(cssVars['--accent']).toBe('#d95826');
    expect(cssVars['--accent-rgb']).toBe('217, 88, 38');
    expect(cssVars['--accent-btn']).toBe('#bd461a');
    expect(cssVars['--taskbar-height']).toBe('58px');
    expect(cssVars['--row-height']).toBe('36px');
    expect(cssVars['--t3']).toBe('#9494a3');

    // 2. Opt-in liquid glass at 0.28 min floor & 0.69 opacity activates scrimActive & updates tokens
    const minLiquid = normalizeThemeProfile({
      glass: {
        depthPreset: 'liquid',
        opacity: 0.1,
        backdropMode: 'blur',
        specularBevel: 0.6,
      },
    });
    expect(minLiquid.glass.opacity).toBe(0.28);
    expect(minLiquid.resolvedTokens.scrimAlpha).toBeGreaterThanOrEqual(0.22);
    expect(minLiquid.resolvedTokens.scrimAlpha).toBeLessThanOrEqual(0.38);
    applyThemeProfileToDocument(minLiquid, root);
    expect(cssVars['--glass-opacity']).toBe('0.28');
    expect(cssVars['--glass-alpha-lo']).toBe('0.24');

    const glassProfile: ThemeProfile = normalizeThemeProfile({
      revision: 3,
      palette: { ...DEFAULT_THEME_PROFILE.palette, basePreset: 'pine' },
      glass: {
        depthPreset: 'liquid',
        opacity: 0.69,
        backdropMode: 'blur',
        specularBevel: 0.4,
      },
      accent: {
        ...DEFAULT_THEME_PROFILE.accent,
        hex: '#4f86f7',
        rgb: '79, 134, 247',
      },
      geometry: {
        radiusProfile: 'sharp',
        density: 'compact',
        fontScale: 1.15,
      },
      motion: {
        preset: 'none',
        speedScale: 1.0,
        tactilePress: false,
      },
      resolvedTokens: {
        ...DEFAULT_RESOLVED_TOKENS,
        bgCanvas: '#0b1310',
        scrimActive: true,
        accentHex: '#4f86f7',
        accentRgb: '79, 134, 247',
        rowHeightPx: 30,
        fontScale: 1.15,
        taskbarHeightPx: 99, // Must still clamp/lock to 58px
      },
    });
    applyThemeProfileToDocument(glassProfile, root);
    expect(root.dataset.theme).toBe('pine');
    expect(root.dataset.glass).toBe('liquid');
    expect(root.dataset.glassOpaque).toBe('false');
    expect(root.dataset.scrimActive).toBe('true');
    expect(root.dataset.hoverGlow).toBe('off');
    expect(root.dataset.motion).toBe('none');
    expect(cssVars['--bg-canvas']).toBe('#0b1310');
    expect(cssVars['--accent']).toBe('#4f86f7');
    expect(cssVars['--taskbar-height']).toBe('58px');
    expect(cssVars['--row-height']).toBe('30px');
    expect(cssVars['--ink-secondary']).toBe('#e2e2ec');
    expect(cssVars['--ink-muted']).toBe('#d2d2e0');
    expect(cssVars['--t2']).toBe('#e2e2ec');
    expect(cssVars['--t3']).toBe('#d2d2e0');

    // 3. Switching accent.mode from custom -> per_space updates :root fallback accent instead of keeping stale inline custom color
    const perSpaceProfile = normalizeThemeProfile({
      revision: 4,
      accent: {
        ...DEFAULT_THEME_PROFILE.accent,
        mode: 'per_space',
        hex: '#d95826',
        rgb: '217, 88, 38',
      },
      resolvedTokens: {
        ...DEFAULT_RESOLVED_TOKENS,
        accentHex: '#d95826',
        accentRgb: '217, 88, 38',
      },
    });
    applyThemeProfileToDocument(perSpaceProfile, root);
    expect(root.dataset.accentMode).toBe('per_space');
    expect(cssVars['--accent']).toBe('#d95826');
    expect(cssVars['--accent-rgb']).toBe('217, 88, 38');

    // 4. Exactly 0.70 opacity disables scrimActive when inferred
    const borderLine = normalizeThemeProfile({
      glass: { depthPreset: 'frosted', opacity: 0.7, backdropMode: 'blur', specularBevel: 0 },
      resolvedTokens: { ...DEFAULT_RESOLVED_TOKENS, scrimActive: undefined as unknown as boolean },
    });
    expect(borderLine.resolvedTokens.scrimActive).toBe(false);

    // 5. Mica/Acrylic with depthPreset='matte' and opacity < 1.0 must NOT stay forced opaque
    const matteMica = normalizeThemeProfile({
      revision: 5,
      glass: { depthPreset: 'matte', opacity: 0.78, backdropMode: 'mica', specularBevel: 0 },
    });
    applyThemeProfileToDocument(matteMica, root);
    expect(root.dataset.glass).toBe('matte');
    expect(root.dataset.backdropMode).toBe('mica');
    expect(root.dataset.glassOpaque).toBe('false');

    // 6. backdropMode='none' with non-matte depthPreset and opacity < 1.0 MUST stay opaque
    const noneFrosted = normalizeThemeProfile({
      revision: 6,
      glass: { depthPreset: 'frosted', opacity: 0.72, backdropMode: 'none', specularBevel: 0 },
    });
    applyThemeProfileToDocument(noneFrosted, root);
    expect(root.dataset.glass).toBe('frosted');
    expect(root.dataset.backdropMode).toBe('none');
    expect(root.dataset.glassOpaque).toBe('true');
  });

  it('enforces monotonic revision guard and SSR safety', () => {
    expect(shouldApplyThemeUpdate(null, { revision: 1 })).toBe(true);
    expect(shouldApplyThemeUpdate({ revision: 5 }, { revision: 6 })).toBe(true);
    expect(shouldApplyThemeUpdate({ revision: 5 }, { revision: 5 })).toBe(false);
    expect(shouldApplyThemeUpdate({ revision: 5 }, { revision: 4 })).toBe(false);
    expect(shouldApplyThemeUpdate({ revision: 5 }, null)).toBe(false);
    expect(shouldApplyThemeUpdate({ revision: 5 }, { revision: -1 })).toBe(false);

    vi.unstubAllGlobals();
    expect(() => applyThemeProfileToDocument(null, null)).not.toThrow();
    const fallback = applyThemeProfileToDocument(null, null);
    expect(fallback.resolvedTokens.taskbarHeightPx).toBe(58);
  });

  it('bundles offline WOFF2 fonts & SIL OFL notices under strict local CSP and wires live theme.json sync', async () => {
    const fontsCss = await readTextAsset('../styles/fonts.css');
    const tokensCss = await readTextAsset('../styles/tokens.css');
    const tauriConf = JSON.parse(await readTextAsset('../../src-tauri/tauri.conf.json')) as {
      app: { security: { csp: string } };
    };

    // Strict AD-10 §4 local CSP with font-src 'self' and zero external web origins (only local prismql.localhost + ipc.localhost)
    expect(tauriConf.app.security.csp).toContain("default-src 'self'");
    expect(tauriConf.app.security.csp).toContain("font-src 'self'");
    const allowedCspHttpOrigins = new Set([
      'http://prismql.localhost',
      'http://ipc.localhost',
      'https://ipc.localhost',
    ]);
    const cspHttpOrigins = tauriConf.app.security.csp.match(/https?:\/\/[^\s;]+/gi) ?? [];
    for (const origin of cspHttpOrigins) {
      expect(
        allowedCspHttpOrigins.has(origin.toLowerCase()),
        `Unexpected CSP origin: ${origin}`,
      ).toBe(true);
    }

    // Zero external URLs in fonts.css; all 3 Architectural Obsidian families declared locally
    expect(fontsCss).not.toMatch(/https?:\/\//i);
    for (const family of ["'Unbounded'", "'Manrope'", "'JetBrains Mono'"]) {
      expect(fontsCss).toContain(`font-family: ${family}`);
    }

    // Verify all 6 WOFF2 font binaries have valid wOF2 header + all 3 SIL OFL license files exist
    for (const bin of [
      '../assets/fonts/unbounded-cyrillic.woff2',
      '../assets/fonts/unbounded-latin.woff2',
      '../assets/fonts/manrope-cyrillic.woff2',
      '../assets/fonts/manrope-latin.woff2',
      '../assets/fonts/jetbrains-mono-cyrillic.woff2',
      '../assets/fonts/jetbrains-mono-latin.woff2',
    ]) {
      const bytes = await readBinaryAsset(bin);
      expect(bytes.byteLength).toBeGreaterThan(8_000);
      expect(String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3])).toBe('wOF2');
    }
    for (const lic of [
      '../assets/fonts/OFL-Unbounded.txt',
      '../assets/fonts/OFL-Manrope.txt',
      '../assets/fonts/OFL-JetBrainsMono.txt',
    ]) {
      const text = await readTextAsset(lic);
      expect(text).toContain('SIL OPEN FONT LICENSE');
    }

    // tokens.css declares bundled families + 6px dark scrollbars
    expect(tokensCss).toContain("'Unbounded'");
    expect(tokensCss).toContain("'Manrope'");
    expect(tokensCss).toContain("'JetBrains Mono'");
    expect(tokensCss).toContain('::-webkit-scrollbar { width: 6px; height: 6px; }');

    // main.tsx hydrates solely from theme.json (`getThemeProfile` + `theme-updated`) without `config-updated` visual overwrite
    expect(mainSrc).toContain("import './styles/fonts.css'");
    expect(mainSrc).toContain('getThemeProfile');
    expect(mainSrc).toContain("'theme-updated'");
    expect(mainSrc).not.toContain("'config-updated'");

    // StartView consumes startup corrupt recovery notice once & listens for live recovery notices
    expect(startViewSrc).toContain('consumeThemeRecoveryNotice');
    expect(startViewSrc).toContain("'theme-recovery-notice'");
  });

  it('enforces Story 1.2 Architectural Obsidian restyle, locked 58px taskbar, dead SWCA removal, smooth <70% scrims, and 6px scrollbars', async () => {
    const tokensCss = await readTextAsset('../styles/tokens.css');
    const themesCss = await readTextAsset('../styles/themes.css');
    const widgetsCss = await readTextAsset('../styles/widgets.css');
    const spacesCss = await readTextAsset('../styles/spaces-v3.css');
    const explorerCss = await readTextAsset('../styles/explorer.css');
    const iconsSrc = await readTextAsset('../components/Icons.tsx');
    const tauriConf = JSON.parse(await readTextAsset('../../src-tauri/tauri.conf.json')) as {
      app: {
        windows: Array<{
          label: string;
          height: number;
          resizable: boolean;
          dragDropEnabled: boolean;
        }>;
      };
    };

    // 1. Dead SWCA code removed completely from CSS & TS
    expect(tokensCss).not.toContain('data-backdrop="swca"');
    expect(tokensCss).not.toContain('data-backdrop="none"');
    expect(mainSrc).not.toContain("'swca'");
    expect(ipcSrc).not.toContain("'swca'");

    // 2. Locked 58px taskbar height & Win11 hardening
    expect(tokensCss).toContain('--taskbar-height: 58px;');
    expect(tokensCss).toContain('--pad-dock-bottom: 9px;');
    expect(tokensCss).toContain('height: var(--taskbar-height, 58px);');
    expect(tokensCss).not.toMatch(/(?<![a-z-])height:\s*52px/);
    expect(widgetsCss).not.toContain('height: 46px');
    for (const label of ['taskbar', 'taskbar-secondary']) {
      const win = tauriConf.app.windows.find((w) => w.label === label);
      expect(win).toBeDefined();
      expect(win?.height).toBeGreaterThanOrEqual(80);
      expect(win?.resizable).toBe(false);
      expect(win?.dragDropEnabled).toBe(false);
    }

    // 3. Per-space tint strictly scoped to StartView — zero hardcoded data-space="personal" on Taskbar/Flyout
    expect(taskbarViewSrc).not.toContain('data-space="personal"');
    expect(flyoutViewSrc).not.toContain('data-space="personal"');
    expect(tokensCss).toContain('.start-root[data-space="personal"]');

    // 4. Dynamic radiusProfile variables applied across all 4 windows
    expect(tokensCss).toContain('border-radius: var(--radius-modal, 16px);');
    expect(tokensCss).toContain('border-radius: var(--radius-chassis, 20px);');
    expect(tokensCss).toContain('border-radius: var(--radius-lg, 12px);');

    // 5. Anti-slop: zero vertical hover jumps, zero neon halos on indicators/logo/today/OSD/telem-dot
    expect(tokensCss).not.toContain('translate3d(0, -1.5px, 0)');
    expect(tokensCss).not.toContain('translate3d(0, -2px, 0)');
    expect(tokensCss).not.toContain('translate3d(0, -1px, 0)');
    expect(tokensCss).not.toContain('drop-shadow(0 0');
    expect(tokensCss).not.toContain('box-shadow: 0 0 8px');
    expect(tokensCss).not.toContain('box-shadow: 0 0 12px');
    expect(widgetsCss).not.toContain('box-shadow: 0 0 7px');
    expect(widgetsCss).not.toContain('radial-gradient(');
    expect(explorerCss).not.toContain('radial-gradient(');
    expect(iconsSrc).not.toContain('tb_start_g1');
    expect(iconsSrc).toContain('var(--accent, #d95826)');

    // 6. Full <70% WCAG AA contrast scrim coverage across all dense lists in Start & Flyout
    for (const selector of [
      '.obs-scrim-surface',
      '.fx-viewport',
      '.drawer-grid',
      '.cmd-list-wrap',
      '.clip-list',
      '.consumer-list',
      '.combos-list',
      '.mixer-scroll',
      '.qs-mixer-scroll',
      '.tray-grid',
      '.bat-list',
      '.telem-disks',
      '.cal-alerts-list',
      '.weather-daily-list',
      '.ctx-scroll',
      '.space-scroll-main',
    ]) {
      expect(themesCss).toContain(`:root[data-scrim-active="true"] ${selector}`);
    }
    expect(themesCss).toContain('--surface-rail-glass:');
    expect(themesCss).toContain('--surface-card-glass:');
    expect(themesCss).not.toContain(':root[data-scrim-active="true"] .exp-list-surface');
    expect(themesCss).not.toContain(':root[data-scrim-active="true"] .fx-list');
    expect(themesCss).not.toContain(':root[data-scrim-active="true"] .cmd-list,');

    // 7. Unified 6px dark scrollbars everywhere (no legacy 4px/5px overrides in shell stylesheets)
    expect(tokensCss).toContain('::-webkit-scrollbar { width: 6px; height: 6px; }');
    for (const sheet of [tokensCss, widgetsCss, spacesCss, explorerCss]) {
      expect(sheet).not.toMatch(/::-webkit-scrollbar\s*\{[^}]*(?:width|height):\s*[45]px/);
    }

    // 8. Review triage regressions: opaque fallback for data-backdrop="none" & backdropMode="none",
    //    inner reduced-motion coverage, 30px taskbar fallback icon, clean explorer/spaces overrides,
    //    and Start/Flyout --font-scale & --row-height adoption
    expect(themesCss).toContain(':root[data-backdrop="none"]');
    expect(themesCss).toContain(':root[data-backdrop-mode="none"]');
    expect(themesCss).toContain('.all-apps-drawer[data-phase]');
    expect(themesCss).toContain('.tile-edit-modal[data-phase]');
    expect(themesCss).toContain('.start-toast[data-phase]');
    expect(taskbarViewSrc).toContain('FallbackAppIcon iconKey={item.iconKey} target={item.target} size={30}');
    expect(taskbarViewSrc).not.toContain('size={32}');
    expect(explorerCss).not.toContain('rgba(12, 15, 23, 0.985)');
    expect(spacesCss).not.toContain('#0F121B');
    expect(spacesCss).not.toContain('rgba(11, 14, 22, 0.72)');
    expect(spacesCss).toContain('border-radius: var(--radius-modal, 16px);');
    expect(tokensCss).toContain('--fs-base: calc(13px * var(--font-scale, 1));');
    expect(tokensCss).toContain('min-height: var(--row-height, 36px);');
  });

  it('resolves prefers-reduced-motion (80ms opacity-only), motion.preset=none (0ms), and snappy/speedScale motion cleanly', () => {
    // 1. Default normal mode (SSR / no matchMedia)
    vi.stubGlobal('window', {});
    vi.stubGlobal('document', {
      documentElement: {
        dataset: { motion: 'fluid_spring' },
        style: { getPropertyValue: () => '1' },
      },
    });
    expect(getMotionModeSnapshot()).toBe('normal');
    expect(getReducedMotionSnapshot()).toBe(false);
    expect(resolveSurfaceMotion(240)).toEqual({
      mode: 'normal',
      durationMs: 240,
      opacityOnly: false,
    });

    // 2. Snappy preset (duration scale 0.65)
    vi.stubGlobal('document', {
      documentElement: {
        dataset: { motion: 'snappy' },
        style: { getPropertyValue: () => '0.65' },
      },
    });
    expect(resolveSurfaceMotion(200)).toEqual({
      mode: 'normal',
      durationMs: 130,
      opacityOnly: false,
    });

    // 3. OS prefers-reduced-motion: reduce -> 80ms opacity-only crossfade (no spring translate/scale)
    vi.stubGlobal('window', {
      matchMedia: () => ({ matches: true }),
    });
    vi.stubGlobal('document', {
      documentElement: {
        dataset: { motion: 'fluid_spring' },
        style: { getPropertyValue: () => '1' },
      },
    });
    expect(getMotionModeSnapshot()).toBe('reduced');
    expect(getReducedMotionSnapshot()).toBe(true);
    expect(resolveSurfaceMotion(240)).toEqual({
      mode: 'reduced',
      durationMs: 80,
      opacityOnly: true,
    });
    expect(resolveSurfaceMotion(50)).toEqual({
      mode: 'reduced',
      durationMs: 50,
      opacityOnly: true,
    });

    // 4. theme.json motion.preset === "none" -> 0ms instant transitions (overrides OS setting)
    vi.stubGlobal('document', {
      documentElement: {
        dataset: { motion: 'none' },
        style: { getPropertyValue: () => '0' },
      },
    });
    expect(getMotionModeSnapshot()).toBe('none');
    expect(getReducedMotionSnapshot()).toBe(true);
    expect(resolveSurfaceMotion(240)).toEqual({
      mode: 'none',
      durationMs: 0,
      opacityOnly: true,
    });
  });
});
