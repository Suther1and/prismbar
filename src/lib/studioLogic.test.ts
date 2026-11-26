/// <reference types="vite/client" />
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  DEFAULT_THEME_PROFILE,
  normalizeThemeProfile,
  type ThemeProfile,
} from './theme';
import {
  accentHexFromHue,
  accentHueFromHex,
  applyPatchToProfileClient,
  applyPresetClientFallback,
  BUILTIN_STYLE_PRESETS,
  cloneProfileForUndo,
  computeClientResolvedTokens,
  hasCustomBaseFineTune,
  profileToFullPatch,
  savePresetClientFallback,
  validateAndParseThemeJsonClient,
  wcagContrastRatioHex,
} from './studioLogic';
import { findBannedStartArtifacts } from './startLogic';
import { StyleStudio } from '../components/studio/StyleStudio';
import { StartSettingsOverlay } from '../components/start/StartSettingsOverlay';
import styleStudioSrc from '../components/studio/StyleStudio.tsx?raw';
import segmentedSrc from '../components/SegmentedControl.tsx?raw';
import startViewSrc from '../components/StartView.tsx?raw';
import obsidianSliderSrc from '../components/ObsidianSlider.tsx?raw';

async function readTextAsset(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

describe('Style Studio (Story 1.3) progressive-disclosure UI, live tokens, presets & JSON I/O', () => {
  it('renders <= 6 top-level groups beside live 4-module preview with both accordions collapsed by default', () => {
    const html = renderToStaticMarkup(
      createElement(StyleStudio, {
        themeProfile: DEFAULT_THEME_PROFILE,
        mode: 'standalone',
        origin: 'explorer',
        platform: 'windows',
      }),
    );

    const groupMatches = html.match(/data-studio-group="[^"]+"/g) ?? [];
    expect(groupMatches.length).toBeLessThanOrEqual(6);
    expect(groupMatches).toEqual([
      'data-studio-group="presets"',
      'data-studio-group="base"',
      'data-studio-group="glass"',
      'data-studio-group="accent"',
      'data-studio-group="geometry"',
      'data-studio-group="motion"',
    ]);

    // Both progressive-disclosure accordions collapsed by default
    expect(html).toContain('Тонкая настройка базы');
    expect(html).toContain('Тонкая настройка');
    expect(html).not.toContain('Контраст поверхностей');
    expect(html).not.toContain('Масштаб шрифта');
    expect(html).not.toContain('Тон базы');

    // All 8 curated dark bases + 6 curated Kapsula accents
    for (const base of [
      'Обсидиан',
      'Полночь',
      'Эспрессо',
      'Хвоя',
      'Графит',
      'OLED',
      'Базальт',
      'Аметист',
    ]) {
      expect(html).toContain(base);
    }
    for (const accent of ['Терракота', 'Кобальт', 'Изумруд', 'Аметист', 'Янтарь', 'Гранат']) {
      expect(html).toContain(`aria-label="${accent}"`);
    }

    // Live 4-module preview: Explorer, flat telemetry strip, Alert + OSD, locked 58px PrismBar dock
    expect(html).toContain('Предпросмотр Экосистемы');
    expect(html).toContain('Obsidian Explorer');
    expect(html).toContain('Adobe Premiere Pro · Не отвечает');
    expect(html).toContain('Панель задач PrismBar 58px');
    expect(html).toContain('Панель задач всегда 58px');
    expect(html).toContain('Применить ко всей экосистеме');
    expect(html).toContain('Экспорт / Импорт');
    expect(html).toContain('Сбросить');

    // Default Matte 100% does NOT show <70% contrast guard badge
    expect(html).not.toContain('Защита контраста активна');
    expect(html).toContain('AA ');
  });

  it('activates contrast-guard badge and preview scrim when opacity drops below 70%', () => {
    const translucent = applyPatchToProfileClient(DEFAULT_THEME_PROFILE, {
      glass: { depthPreset: 'liquid', opacity: 0.65, backdropMode: 'blur' },
    });
    expect(translucent.resolvedTokens.scrimActive).toBe(true);

    const html = renderToStaticMarkup(
      createElement(StyleStudio, {
        themeProfile: translucent,
        mode: 'embedded',
        platform: 'windows',
      }),
    );
    expect(html).toContain('Защита контраста активна');
    expect(html).toContain('scrim-on');
    expect(html).toContain('Подложка Windows');
    expect(html).toContain('Mica');
    expect(html).toContain('Acrylic');

    // Boundary check at exactly 70% disables scrim
    const at70 = applyPatchToProfileClient(DEFAULT_THEME_PROFILE, {
      glass: { depthPreset: 'frosted', opacity: 0.7, backdropMode: 'blur' },
    });
    expect(at70.resolvedTokens.scrimActive).toBe(false);
  });

  it('computes live resolvedTokens, base fine-tuning, WCAG contrast, hue conversion, and full Undo patch cleanly', () => {
    // 1. Terracotta contrast on default obsidian >= 4.5:1
    expect(wcagContrastRatioHex('#d95826', '#0e0e11')).toBeGreaterThanOrEqual(4.5);

    // 2. Hue conversion round-trips cleanly
    expect(accentHueFromHex('#d95826')).toBe(17);
    expect(accentHexFromHue(215)).toMatch(/^#[0-9a-f]{6}$/);

    // 3. Base fine-tuning modifies surfaces while clamping dark floor & keeping taskbarHeightPx=58
    const tuned = applyPatchToProfileClient(DEFAULT_THEME_PROFILE, {
      palette: {
        basePreset: 'midnight',
        baseFineTune: { hueShift: 35, tint: 0.4, lightness: 0.08 },
        surfaceContrast: 1.2,
        borderStrength: 1.5,
        surfaceGradients: true,
        gradientStrength: 0.7,
      },
      accent: { hex: '#34d399', semanticPalette: 'high_contrast', glowStrength: 0.5 },
      geometry: { radiusProfile: 'sharp', density: 'compact', fontScale: 1.15 },
      motion: { preset: 'snappy', speedScale: 1.4, tactilePress: false },
    });
    expect(hasCustomBaseFineTune(tuned)).toBe(true);
    expect(tuned.resolvedTokens.bgCanvas).not.toBe('#0b101b');
    expect(tuned.resolvedTokens.okHex).toBe('#4ade80');
    expect(tuned.resolvedTokens.radiusMdPx).toBe(6);
    expect(tuned.resolvedTokens.rowHeightPx).toBe(30);
    expect(tuned.resolvedTokens.fontScale).toBe(1.15);
    expect(tuned.resolvedTokens.taskbarHeightPx).toBe(58);

    // 4. Undo reset snapshot restores every modified field atomically
    const preReset = cloneProfileForUndo(tuned);
    const resetBack = normalizeThemeProfile(DEFAULT_THEME_PROFILE);
    const restored = applyPatchToProfileClient(resetBack, profileToFullPatch(preReset));
    expect(restored.palette).toEqual(preReset.palette);
    expect(restored.glass).toEqual(preReset.glass);
    expect(restored.accent).toEqual(preReset.accent);
    expect(restored.geometry).toEqual(preReset.geometry);
    expect(restored.motion).toEqual(preReset.motion);

    // 5. Windows OS accent override resolves in computeClientResolvedTokens AND survives non-accent edits mid-drag
    const osSyncBase = applyPatchToProfileClient(DEFAULT_THEME_PROFILE, {
      accent: { syncWindowsAccent: true },
    });
    const rtWithOs = computeClientResolvedTokens(osSyncBase, '#4f86f7');
    expect(rtWithOs.accentHex).toBe('#4f86f7');
    expect(rtWithOs.accentRgb).toBe('79, 134, 247');
    const osSyncHydrated: ThemeProfile = { ...osSyncBase, resolvedTokens: rtWithOs };
    const afterOpacityEdit = applyPatchToProfileClient(osSyncHydrated, {
      glass: { depthPreset: 'frosted', opacity: 0.75, backdropMode: 'blur' },
    });
    expect(afterOpacityEdit.resolvedTokens.accentHex).toBe('#4f86f7');
    expect(afterOpacityEdit.resolvedTokens.accentRgb).toBe('79, 134, 247');
  });

  it('supports built-in & custom preset fallbacks and rejects malformed/oversized theme JSON', () => {
    expect(BUILTIN_STYLE_PRESETS.map((p) => p.id)).toEqual([
      'architectural-obsidian',
      'night-oled',
      'frosted-basalt',
    ]);

    const oled = applyPresetClientFallback(DEFAULT_THEME_PROFILE, 'night-oled');
    expect(oled?.palette.basePreset).toBe('oled');
    expect(oled?.accent.hex).toBe('#4f86f7');
    expect(oled?.motion.preset).toBe('snappy');

    const emptyErr = savePresetClientFallback(DEFAULT_THEME_PROFILE, '   ');
    expect(emptyErr.ok).toBe(false);

    const saved = savePresetClientFallback(oled as ThemeProfile, 'Ночной рабочий');
    expect(saved.ok).toBe(true);
    if (saved.ok) {
      expect(saved.profile.presets).toHaveLength(1);
      expect(saved.profile.presets[0].name).toBe('Ночной рабочий');
      expect(saved.profile.activePresetId).toBe(saved.profile.presets[0].id);

      const reapplied = applyPresetClientFallback(
        { ...DEFAULT_THEME_PROFILE, presets: saved.profile.presets },
        saved.profile.presets[0].id,
      );
      expect(reapplied?.palette.basePreset).toBe('oled');
    }

    // JSON validation
    expect(validateAndParseThemeJsonClient('', 3).ok).toBe(false);
    expect(validateAndParseThemeJsonClient('[]', 3).ok).toBe(false);
    expect(validateAndParseThemeJsonClient('{broken', 3).ok).toBe(false);

    const okJson = validateAndParseThemeJsonClient(
      JSON.stringify({
        schemaVersion: 1,
        revision: 1,
        palette: { basePreset: 'pine' },
        glass: { depthPreset: 'liquid', opacity: 0.2, backdropMode: 'blur' },
        accent: { mode: 'custom', hex: '#e59f30' },
      }),
      9,
    );
    expect(okJson.ok).toBe(true);
    if (okJson.ok) {
      expect(okJson.profile.revision).toBe(10);
      expect(okJson.profile.palette.basePreset).toBe('pine');
      expect(okJson.profile.glass.opacity).toBe(0.28);
      expect(okJson.profile.resolvedTokens.scrimActive).toBe(true);
      expect(okJson.profile.resolvedTokens.scrimAlpha).toBeGreaterThanOrEqual(0.22);
      expect(okJson.profile.resolvedTokens.scrimAlpha).toBeLessThanOrEqual(0.38);
    }
  });

  it('replaces legacy Appearance UI in StartSettingsOverlay and enforces anti-slop, Escape, double-click reset & handoff contracts', async () => {
    const styleStudioCssSrc = await readTextAsset('../styles/style-studio.css');
    const html = renderToStaticMarkup(
      createElement(StartSettingsOverlay, {
        open: true,
        config: null,
        themeProfile: DEFAULT_THEME_PROFILE,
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

    // Embedded Style Studio replaces legacy appearance controls
    expect(html).toContain('is-style-studio');
    expect(html).toContain('Студия стиля');
    expect(html).toContain('Пресеты стиля');
    expect(html).toContain('Предпросмотр Экосистемы');
    expect(html).not.toContain('Градиенты и фоновая аура');
    expect(html).not.toContain('Подсветка при наведении и от курсора');

    // Anti-slop: zero banned glyphs/emoji, locked 58px dock preview, 6px scrollbars & min={28} opacity floor
    expect(findBannedStartArtifacts(styleStudioSrc)).toEqual([]);
    expect(findBannedStartArtifacts(segmentedSrc)).toEqual([]);
    expect(styleStudioCssSrc).toContain('height: 58px;');
    expect(styleStudioSrc).toContain('min={28}');
    expect(styleStudioCssSrc).toContain('width: 6px;');
    expect(styleStudioCssSrc).not.toContain('radial-gradient(');

    // Double-click reset wired in ObsidianSlider, ResizeObserver snap + clientLeft in SegmentedControl, AD-15 handoff in StartView
    expect(obsidianSliderSrc).toContain('onDoubleClick={handleDoubleClick}');
    expect(obsidianSliderSrc).toContain('defaultValue');
    expect(obsidianSliderSrc.indexOf('onCommit?.(lastEmittedRef.current)')).toBeLessThan(
      obsidianSliderSrc.indexOf('onDragStateChange?.(false)'),
    );
    expect(obsidianSliderSrc).toMatch(/if \(onReset\)\s*\{\s*onReset\(\);\s*return;\s*\}/);
    expect(segmentedSrc).toContain('ResizeObserver');
    expect(segmentedSrc).toContain('track.clientLeft');
    expect(segmentedSrc).toContain('activeIdxRef.current');
    expect(styleStudioSrc).toContain('max={359}');
    expect(styleStudioSrc).toContain('themeDragging');
    expect(styleStudioSrc).toContain('patchSeqRef');
    expect(styleStudioSrc).toContain('ss-preset-label');
    expect(styleStudioCssSrc).toContain('.ss-preset-label');
    expect(startViewSrc).toContain('consumePendingHandoff');
    expect(startViewSrc).toContain("'style-studio-open'");
    expect(startViewSrc).toContain('if (e.defaultPrevented) return;');
    expect(startViewSrc).toContain('openStandaloneStyleStudioRef');
    expect(startViewSrc).toContain('styleStudioOrigin === null');
  });
});
