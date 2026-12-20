/// <reference types="vite/client" />
import { describe, expect, it } from 'vitest';
import mainTsxSrc from '../main.tsx?raw';
import styleStudioTsxSrc from '../components/studio/StyleStudio.tsx?raw';
import explorerCtxSrc from '../components/explorer/ExplorerContextMenu.tsx?raw';
import processCtxSrc from '../components/taskmanager/ProcessContextMenu.tsx?raw';
import startupWsSrc from '../components/taskmanager/StartupWorkspace.tsx?raw';
import { applyExplorerFilters, DEFAULT_EXPLORER_FILTER } from './explorerSearchLogic';
import { computeVirtualListRange, type FileEntry } from './fileExplorerLogic';
import { computeClientResolvedTokens, wcagContrastRatioHex } from './studioLogic';
import { buildProcessRows, createMockProcessesSnapshot } from './taskManagerLogic';
import { INITIAL_OSD_VIEW_STATE, reduceOsdShow } from './osdLogic';
import {
  applyThemeProfileToDocument,
  CURATED_DARK_BASES,
  DEFAULT_THEME_PROFILE,
  LOCKED_TASKBAR_HEIGHT_PX,
  SCRIM_THRESHOLD_OPACITY,
  type ThemeProfile,
  type ThemeRootTarget,
} from './theme';

async function loadAllStylesheets(): Promise<Map<string, string>> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  const stylesDir = new URL('../styles/', import.meta.url);
  const files = (fsMod.readdirSync(stylesDir) as string[])
    .filter((name) => name.endsWith('.css'))
    .sort();
  const out = new Map<string, string>();
  for (const file of files) {
    out.set(file, fsMod.readFileSync(new URL(file, stylesDir), 'utf8'));
  }
  return out;
}

function makeMockRoot(): ThemeRootTarget {
  return {
    dataset: {},
    style: {
      setProperty: () => {},
    },
  };
}

function makeProfileForBase(
  basePreset: (typeof CURATED_DARK_BASES)[number]['id'],
  opacity = 1.0,
): ThemeProfile {
  return {
    ...DEFAULT_THEME_PROFILE,
    palette: {
      ...DEFAULT_THEME_PROFILE.palette,
      basePreset,
    },
    glass: {
      ...DEFAULT_THEME_PROFILE.glass,
      depthPreset: opacity < 1 ? 'frosted' : 'matte',
      backdropMode: opacity < 1 ? 'blur' : 'none',
      opacity,
    },
  };
}

describe('Story 4.5 — PrismBar 2.0 end-to-end release verification & cross-module gates', () => {
  it('bundles shell-host.css after themes.css and enforces >= 11px floor, opaque details drawer, scrim parity, and GPU transitions across all stylesheets', async () => {
    const byName = await loadAllStylesheets();
    expect(byName.size).toBeGreaterThanOrEqual(14);
    expect(byName.has('shell-host.css')).toBe(true);

    // 1. main.tsx imports shell-host.css right after themes.css and before Explorer / Task Manager CSS
    const themesIdx = mainTsxSrc.indexOf("import './styles/themes.css';");
    const shellHostIdx = mainTsxSrc.indexOf("import './styles/shell-host.css';");
    const explorerIdx = mainTsxSrc.indexOf("import './styles/obsidian-explorer.css';");
    const tmIdx = mainTsxSrc.indexOf("import './styles/task-manager.css';");
    expect(themesIdx).toBeGreaterThan(-1);
    expect(shellHostIdx).toBeGreaterThan(themesIdx);
    expect(explorerIdx).toBeGreaterThan(shellHostIdx);
    expect(tmIdx).toBeGreaterThan(explorerIdx);

    const shellHostCss = byName.get('shell-host.css')!;
    expect(shellHostCss).toContain('.shell-win-btn');
    expect(shellHostCss).toContain('.shell-win-divider');
    expect(shellHostCss).toContain('.shell-resize-handle');

    // 2. Zero sub-11px font-size declarations (literal px or unguarded 0.90x font-scale calcs) in any stylesheet
    for (const [file, content] of byName.entries()) {
      for (const match of content.matchAll(/font-size\s*:\s*([0-9]+(?:\.[0-9]+)?)px/gi)) {
        const px = Number(match[1]);
        expect(px, `${file} contains sub-11px font-size: ${match[0]}`).toBeGreaterThanOrEqual(11);
      }
      for (const match of content.matchAll(
        /(?:max\([^;{}]*,\s*)?calc\(\s*([0-9]+(?:\.[0-9]+)?)px\s*\*\s*var\(--[a-z-]*font-scale[^)]*\)\s*\)/gi,
      )) {
        const basePx = Number(match[1]);
        if (basePx * 0.9 < 11) {
          expect(
            match[0],
            `${file} contains unguarded font-scale calc < 11px at 0.90x: ${match[0]}`,
          ).toMatch(/^max\(\s*11px\s*,/i);
        }
      }
    }

    // 3. Narrow Style Studio container query stacking & wrapping
    const studioCss = byName.get('style-studio.css')!;
    expect(studioCss).toContain('container-type: inline-size');
    expect(studioCss).toContain('@container (max-width: 880px)');
    expect(studioCss).toContain('@container (max-width: 780px)');
    expect(studioCss).not.toContain('@media (max-width: 860px)');

    // 4. Explorer default/narrow header discipline without breadcrumb left-clipping
    const explorerCss = byName.get('obsidian-explorer.css')!;
    expect(explorerCss).toContain('@container (max-width: 1040px)');
    expect(explorerCss).toContain('@container (max-width: 900px)');
    expect(explorerCss).toContain('@container (max-width: 660px)');
    expect(explorerCss).toContain('@container (max-width: 560px)');
    expect(explorerCss).toContain('.exp-crumb-btn.is-current');
    expect(explorerCss).toContain('text-overflow: ellipsis');
    expect(explorerCss).toContain('clamp(236px, 28cqi, 340px)');
    expect(explorerCss.indexOf('@container (max-width: 1040px)')).toBeGreaterThan(
      explorerCss.indexOf('.exp-search-wrap'),
    );

    // 5. Task Manager details drawer solid backing + backdrop-filter blur (no ghosting)
    const tmCss = byName.get('task-manager.css')!;
    const themesCss = byName.get('themes.css')!;
    expect(tmCss).toMatch(/\.tm-details-drawer\s*\{[\s\S]*?backdrop-filter:\s*blur\(12px\)/);
    expect(tmCss).toMatch(/\.tm-details-drawer\s*\{[\s\S]*?color-mix\(in srgb, var\(--bg-rail/);
    expect(themesCss).toMatch(
      /\.tm-details-drawer\s*\{\s*background:\s*color-mix\(in srgb, var\(--bg-rail/,
    );

    // 6. Flyout < 70% scrim selectors include .net-info-list and .qs-dev-list-inflow
    expect(themesCss).toContain(':root[data-scrim-active="true"] .net-info-list');
    expect(themesCss).toContain(':root[data-scrim-active="true"] .qs-dev-list-inflow');

    // 7. Zero layout-transition `transition: width`, zero `transition: all`, zero ease-in curves,
    //    and zero overshoot `cubic-bezier` across all stylesheets
    const tokensCss = byName.get('tokens.css')!;
    for (const token of [
      '--ease-out:',
      '--ease-spring:',
      '--ease-drawer:',
      '--ease-in-out:',
      '--ease-exit:',
      '--dur-press:',
      '--dur-micro:',
      '--dur-panel:',
      '--dur-sheet:',
      '--dur-exit:',
      '--press-scale-btn:',
      '--press-scale-card:',
      '--press-scale-icon:',
    ]) {
      expect(tokensCss, `tokens.css missing motion token ${token}`).toContain(token);
    }

    // Tactile press kill-switch and reduced/none motion overrides in themes.css
    expect(themesCss).toMatch(/\[data-tactile-press="off"\][\s\S]*?--press-scale-btn:\s*1/);
    expect(themesCss).toMatch(/\[data-motion="none"\][\s\S]*?--press-scale-btn:\s*1/);
    expect(themesCss).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)[\s\S]*?--press-scale-btn:\s*1/);

    // 100% context menu unification across Explorer & Task Manager
    expect(explorerCtxSrc).toContain('UnifiedContextMenu');
    expect(processCtxSrc).toContain('UnifiedContextMenu');
    expect(startupWsSrc).toContain('UnifiedContextMenu');

    for (const [file, content] of byName.entries()) {
      expect(content, `${file} contains transition on width`).not.toMatch(
        /transition\s*:[^;{}]*\bwidth\b/i,
      );
      expect(content, `${file} contains transition: all`).not.toMatch(
        /transition\s*:[^;{}]*\ball\b/i,
      );
      expect(content, `${file} contains cubic-bezier(0.4, 0, 1, 1) ease-in`).not.toMatch(
        /cubic-bezier\(\s*0?\.4\s*,\s*0\s*,\s*1\s*,\s*1\s*\)/i,
      );
      expect(content, `${file} contains standalone ease-in curve`).not.toMatch(
        /(?:transition|animation)[^;{}]*\bease-in\b(?!-out)/i,
      );
      for (const match of content.matchAll(
        /cubic-bezier\(\s*([^,]+)\s*,\s*([^,]+)\s*,\s*([^,]+)\s*,\s*([^)]+)\)/gi,
      )) {
        const y1 = Number(match[2]);
        const y2 = Number(match[4]);
        expect(
          y1 <= 1 && y2 <= 1,
          `${file} contains overshoot cubic-bezier: ${match[0]}`,
        ).toBe(true);
      }
      // Every :active press scale() rule MUST flow through var(--press-scale-*) so [data-tactile-press="off"] works globally
      for (const ruleMatch of content.matchAll(/([^{}]*:active[^{}]*)\{([^}]*)\}/gi)) {
        const selector = ruleMatch[1].trim();
        const body = ruleMatch[2];
        for (const scaleMatch of body.matchAll(/\bscale\(\s*([^)]+)\)/gi)) {
          const arg = scaleMatch[1].trim();
          expect(
            arg.startsWith('var(--press-scale-'),
            `${file} selector "${selector}" uses hardcoded :active scale(${arg}) bypassing var(--press-scale-*)`,
          ).toBe(true);
        }
      }
    }
  });

  const IS_CI = Boolean(
    (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env?.CI,
  );

  function measureSteadyStateMs<T>(
    run: () => T,
    warmups = 3,
    samples = 5,
  ): { result: T; bestMs: number; medianMs: number } {
    let result = run();
    for (let i = 1; i < warmups; i++) {
      result = run();
    }
    const timings: number[] = [];
    for (let i = 0; i < samples; i++) {
      const t0 = performance.now();
      result = run();
      timings.push(performance.now() - t0);
    }
    timings.sort((a, b) => a - b);
    return {
      result,
      bestMs: timings[0],
      medianMs: timings[Math.floor(timings.length / 2)],
    };
  }

  it('SM-1: filters and virtualizes 10,000 Explorer entries within linear steady-state budget', () => {
    const entries: FileEntry[] = Array.from({ length: 10_000 }, (_, i) => ({
      name: i % 5 === 0 ? `Отчёт_${i}.pdf` : `Asset_Module_${i}.tsx`,
      path: `C:\\Projects\\PrismBar\\Item_${i}`,
      isDir: i % 17 === 0,
      isHidden: false,
      sizeBytes: i % 3 === 0 ? 2_400_000 : 18_500,
      modifiedMs: 1_764_000_000_000 - i * 1_000,
      extension: i % 5 === 0 ? 'pdf' : 'tsx',
      category: i % 17 === 0 ? 'folder' : i % 5 === 0 ? 'document' : 'code',
      hasPreview: i % 5 === 0,
    }));

    const filter = {
      ...DEFAULT_EXPLORER_FILTER,
      query: 'asset',
      category: 'code' as const,
      sizePreset: 'tiny' as const,
    };

    // Warm up V8 TurboFan and sample multiple iterations so single-tick CI scheduler
    // or GC pauses do not flake while genuine O(n^2) regressions still fail decisively.
    const {
      result: { matched, virt },
      bestMs,
      medianMs,
    } = measureSteadyStateMs(() => {
      const filtered = applyExplorerFilters(entries, filter);
      const range = computeVirtualListRange({
        totalCount: filtered.length,
        scrollTop: 7200,
        viewportHeight: 680,
        rowHeight: 36,
        overscan: 6,
      });
      return { matched: filtered, virt: range };
    });

    const bestBudgetMs = IS_CI ? 64 : 24;
    const medianBudgetMs = IS_CI ? 150 : 48;

    expect(matched.length).toBeGreaterThan(500);
    expect(bestMs).toBeLessThanOrEqual(bestBudgetMs);
    expect(medianMs).toBeLessThanOrEqual(medianBudgetMs);
    expect(virt.endIndex - virt.startIndex).toBeLessThan(60);
    expect(
      virt.topSpacerPx + (virt.endIndex - virt.startIndex) * 36 + virt.bottomSpacerPx,
    ).toBe(virt.totalHeightPx);
  });

  it('SM-2: builds, groups, and filters 360 Task Manager processes within steady-state budget', () => {
    const snapshot = createMockProcessesSnapshot(true, 360);
    expect(snapshot.processes.length).toBeGreaterThanOrEqual(300);

    const input = {
      processes: snapshot.processes,
      viewMode: 'grouped' as const,
      filterChip: 'all' as const,
      searchQuery: '',
      sortBy: 'cpu' as const,
      sortDir: 'desc' as const,
      expandedGroups: new Set<string>(),
      backgroundCollapsed: false,
    };

    const { result: res, bestMs, medianMs } = measureSteadyStateMs(() => buildProcessRows(input));
    const bestBudgetMs = IS_CI ? 48 : 20;
    const medianBudgetMs = IS_CI ? 120 : 48;

    expect(bestMs).toBeLessThanOrEqual(bestBudgetMs);
    expect(medianMs).toBeLessThanOrEqual(medianBudgetMs);
    expect(res.totalMatchedProcesses).toBe(snapshot.processes.length);
    expect(res.rows.length).toBeGreaterThan(20);
  });

  it('SM-OSD: ignores phantom media OSD payloads with empty or whitespace-only titles', () => {
    const emptyMedia = reduceOsdShow(INITIAL_OSD_VIEW_STATE, {
      gen: 1,
      category: 'media',
      label: '   ',
      value: '',
      source: 'Zen Browser',
      active: false,
      position: 'bottom-center',
    });
    expect(emptyMedia).toBe(INITIAL_OSD_VIEW_STATE);
    expect(emptyMedia.phase).toBe('hidden');
  });

  it('SM-3 & SM-C3: validates WCAG contrast across all 8 curated dark bases, 58px lock, smooth scrim trigger, cross-window propagation <= 150 ms, and <= 6 Studio groups', () => {
    expect(LOCKED_TASKBAR_HEIGHT_PX).toBe(58);
    expect(CURATED_DARK_BASES.length).toBe(8);

    // Style Studio <= 6 top-level control groups
    const studioGroups = new Set(
      [...styleStudioTsxSrc.matchAll(/data-studio-group="([^"]+)"/g)].map((m) => m[1]),
    );
    expect(studioGroups.size).toBeGreaterThan(0);
    expect(studioGroups.size).toBeLessThanOrEqual(6);

    // Warm up token resolver and DOM applier once before timing propagation
    const warmupProfile = makeProfileForBase(CURATED_DARK_BASES[0].id, 1.0);
    applyThemeProfileToDocument(
      { ...warmupProfile, resolvedTokens: computeClientResolvedTokens(warmupProfile) },
      makeMockRoot(),
    );

    const t0 = performance.now();
    for (const base of CURATED_DARK_BASES) {
      const solidProfile = makeProfileForBase(base.id, 1.0);
      const tokens = computeClientResolvedTokens(solidProfile);

      expect(tokens.taskbarHeightPx).toBe(58);
      expect(tokens.scrimActive).toBe(false);

      for (const bg of [tokens.bgCanvas, tokens.bgSurface1, tokens.bgSurface2, tokens.bgSurface3]) {
        expect(
          wcagContrastRatioHex(tokens.inkPrimary, bg),
          `${base.id} inkPrimary vs ${bg}`,
        ).toBeGreaterThanOrEqual(4.5);
        expect(
          wcagContrastRatioHex(tokens.inkSecondary, bg),
          `${base.id} inkSecondary vs ${bg}`,
        ).toBeGreaterThanOrEqual(4.5);
        expect(
          wcagContrastRatioHex(tokens.inkMuted, bg),
          `${base.id} inkMuted vs ${bg}`,
        ).toBeGreaterThanOrEqual(4.5);
      }

      // Glass opacity < 70% activates smooth non-patchy scrim across all shell targets
      const glassProfile = makeProfileForBase(base.id, SCRIM_THRESHOLD_OPACITY - 0.15);
      const glassTokens = computeClientResolvedTokens(glassProfile);
      expect(glassTokens.scrimActive).toBe(true);
      expect(glassTokens.scrimAlpha).toBeGreaterThanOrEqual(0.22);
      expect(glassTokens.scrimAlpha).toBeLessThanOrEqual(0.38);

      const mockWindows = Array.from({ length: 9 }, () => makeMockRoot());
      for (const target of mockWindows) {
        const applyStart = performance.now();
        applyThemeProfileToDocument(
          { ...glassProfile, resolvedTokens: glassTokens },
          target,
        );
        expect(performance.now() - applyStart).toBeLessThan(IS_CI ? 50 : 25);
        expect(target.dataset.scrimActive).toBe('true');
      }
    }
    const elapsedMs = performance.now() - t0;
    expect(elapsedMs).toBeLessThanOrEqual(IS_CI ? 400 : 150);
  });
});
