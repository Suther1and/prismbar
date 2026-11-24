/// <reference types="vite/client" />
import { afterEach, describe, expect, it, vi } from 'vitest';
import mainSrc from '../main.tsx?raw';
import startViewSrc from '../components/StartView.tsx?raw';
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

  it('applies Architectural Obsidian CSS tokens, legacy bridge vars, <70% scrim, anti-slop hoverGlow=off, and 52px lock', () => {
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
    expect(cssVars['--taskbar-height']).toBe('52px');
    expect(cssVars['--row-height']).toBe('36px');
    expect(cssVars['--t3']).toBe('#9494a3');

    // 2. Opt-in liquid glass at 0.69 opacity activates scrimActive & updates tokens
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
        taskbarHeightPx: 99, // Must still clamp/lock to 52px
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
    expect(cssVars['--taskbar-height']).toBe('52px');
    expect(cssVars['--row-height']).toBe('30px');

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
    expect(fallback.resolvedTokens.taskbarHeightPx).toBe(52);
  });

  it('bundles offline WOFF2 fonts & SIL OFL notices under strict local CSP and wires live theme.json sync', async () => {
    const fontsCss = await readTextAsset('../styles/fonts.css');
    const tokensCss = await readTextAsset('../styles/tokens.css');
    const tauriConf = JSON.parse(await readTextAsset('../../src-tauri/tauri.conf.json')) as {
      app: { security: { csp: string } };
    };

    // Strict local CSP with font-src 'self' and zero external origins
    expect(tauriConf.app.security.csp).toContain("default-src 'self'");
    expect(tauriConf.app.security.csp).toContain("font-src 'self'");
    expect(tauriConf.app.security.csp).not.toMatch(/https?:\/\//i);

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
});
