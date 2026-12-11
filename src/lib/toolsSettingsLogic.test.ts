import { describe, expect, it } from 'vitest';
import type { AppWindowGroup } from './ipc';
import type { CompanionStatus, HotkeyBinding, ScreenshotStatus, WindowSnapStatus } from './toolsIpc';
import {
  buildExclusionCandidates,
  buildHandoffStats,
  clampHistoryDays,
  clampHistoryLimit,
  clampSnapGapPx,
  deriveCanonicalAppKey,
  formatHotkeyBinding,
  formatPresetDimensions,
  hotkeyBindingsEqual,
  keyboardEventToHotkeyBinding,
  resolveScreenshotStatusPill,
  resolveWindowSnapStatusPill,
  SCREENSHOT_HOTKEY_PRESETS,
  shouldPromptCompanionHandoff,
  sortExclusions,
  sortSnapPresets,
  validateHotkeyBinding,
} from './toolsSettingsLogic';

function makeCompanion(overrides: Partial<CompanionStatus> = {}): CompanionStatus {
  return {
    tool: 'window_snap',
    runningPids: [],
    exePath: null,
    autostart: [],
    dataFound: false,
    preview: {
      presets: 0,
      exclusions: 0,
      learned: 0,
      historyItems: 0,
      hotkey: null,
    },
    ...overrides,
  };
}

function makeSnapStatus(overrides: Partial<WindowSnapStatus> = {}): WindowSnapStatus {
  return {
    state: 'active',
    enabled: true,
    helperReady: true,
    standalone: makeCompanion({ tool: 'window_snap' }),
    lastWindow: null,
    canUndo: false,
    error: null,
    ...overrides,
  };
}

function makeShotStatus(overrides: Partial<ScreenshotStatus> = {}): ScreenshotStatus {
  return {
    state: 'active',
    enabled: true,
    helperReady: true,
    hotkeyActive: true,
    standalone: makeCompanion({ tool: 'screenshots' }),
    historyCount: 0,
    sessionActive: false,
    error: null,
    ...overrides,
  };
}

describe('toolsSettingsLogic', () => {
  describe('formatHotkeyBinding & keyboardEventToHotkeyBinding', () => {
    it('formats standalone special keys and modifier combinations cleanly', () => {
      expect(
        formatHotkeyBinding({ vk: 0x24, ctrl: false, alt: false, shift: false, win: false }),
      ).toBe('Home');
      expect(
        formatHotkeyBinding({ vk: 0x2c, ctrl: false, alt: false, shift: false, win: false }),
      ).toBe('PrintScreen');
      expect(
        formatHotkeyBinding({ vk: 0x75, ctrl: false, alt: false, shift: false, win: false }),
      ).toBe('F6');
      expect(
        formatHotkeyBinding({ vk: 0x53, ctrl: false, alt: true, shift: false, win: false }),
      ).toBe('Alt+S');
      expect(
        formatHotkeyBinding({ vk: 0x53, ctrl: true, alt: false, shift: true, win: false }),
      ).toBe('Ctrl+Shift+S');
      expect(
        formatHotkeyBinding({ vk: 0x7b, ctrl: true, alt: true, shift: true, win: true }),
      ).toBe('Ctrl+Alt+Shift+Win+F12');
      expect(formatHotkeyBinding(null)).toBe('Не назначена');
      expect(
        formatHotkeyBinding({ vk: 0, ctrl: false, alt: false, shift: false, win: false }),
      ).toBe('Не назначена');
    });

    it('maps physical DOM key codes regardless of Russian keyboard layout', () => {
      const altCyrillicS = keyboardEventToHotkeyBinding({
        code: 'KeyS',
        key: 'ы',
        altKey: true,
        ctrlKey: false,
        shiftKey: false,
        metaKey: false,
      });
      expect(altCyrillicS).toEqual({
        vk: 0x53,
        ctrl: false,
        alt: true,
        shift: false,
        win: false,
      });
      expect(formatHotkeyBinding(altCyrillicS)).toBe('Alt+S');

      const prtScrFallback = keyboardEventToHotkeyBinding({
        code: '',
        key: 'PrintScreen',
        altKey: false,
        ctrlKey: false,
        shiftKey: false,
        metaKey: false,
      });
      expect(prtScrFallback?.vk).toBe(0x2c);
      expect(formatHotkeyBinding(prtScrFallback)).toBe('PrintScreen');
    });

    it('matches quick preset definitions and equality helper', () => {
      expect(SCREENSHOT_HOTKEY_PRESETS.map((p) => p.label)).toEqual([
        'Home',
        'PrintScreen',
        'F6',
        'Alt+S',
      ]);
      for (const preset of SCREENSHOT_HOTKEY_PRESETS) {
        expect(formatHotkeyBinding(preset.binding)).toBe(preset.label);
        expect(validateHotkeyBinding(preset.binding).ok).toBe(true);
      }
      expect(
        hotkeyBindingsEqual(SCREENSHOT_HOTKEY_PRESETS[0].binding, {
          vk: 0x24,
          ctrl: false,
          alt: false,
          shift: false,
          win: false,
        }),
      ).toBe(true);
      expect(
        hotkeyBindingsEqual(
          SCREENSHOT_HOTKEY_PRESETS[0].binding,
          SCREENSHOT_HOTKEY_PRESETS[1].binding,
        ),
      ).toBe(false);
    });
  });

  describe('validateHotkeyBinding (matches Rust tools_config.rs matrix)', () => {
    it('accepts all valid single-key and modified hotkey bindings', () => {
      const validBindings: HotkeyBinding[] = [
        { vk: 0x24, ctrl: false, alt: false, shift: false, win: false }, // Home
        { vk: 0x2c, ctrl: false, alt: false, shift: false, win: false }, // PrintScreen
        { vk: 0x70, ctrl: false, alt: false, shift: false, win: false }, // F1
        { vk: 0x87, ctrl: false, alt: false, shift: false, win: false }, // F24
        { vk: 0x53, ctrl: true, alt: false, shift: true, win: false }, // Ctrl+Shift+S
        { vk: 0x53, ctrl: false, alt: false, shift: true, win: true }, // Win+Shift+S
        { vk: 0x24, ctrl: true, alt: false, shift: false, win: false }, // Ctrl+Home
        { vk: 0x53, ctrl: false, alt: true, shift: false, win: false }, // Alt+S
      ];
      for (const hk of validBindings) {
        expect(validateHotkeyBinding(hk), `expected valid: ${formatHotkeyBinding(hk)}`).toEqual({
          ok: true,
        });
      }
    });

    it('rejects bare modifiers, mouse buttons, bare letters, and reserved system/router combos', () => {
      const invalidBindings: HotkeyBinding[] = [
        { vk: 0, ctrl: false, alt: false, shift: false, win: false }, // vk=0
        { vk: 0x01, ctrl: true, alt: false, shift: false, win: false }, // mouse button
        { vk: 0x10, ctrl: false, alt: false, shift: true, win: false }, // bare Shift
        { vk: 0x11, ctrl: true, alt: false, shift: false, win: false }, // bare Ctrl
        { vk: 0x12, ctrl: false, alt: true, shift: false, win: false }, // bare Alt
        { vk: 0x5b, ctrl: false, alt: false, shift: false, win: true }, // bare LWin
        { vk: 0x45, ctrl: false, alt: false, shift: false, win: true }, // Win+E
        { vk: 0x58, ctrl: false, alt: false, shift: false, win: true }, // Win+X
        { vk: 0x56, ctrl: false, alt: false, shift: false, win: true }, // Win+V
        { vk: 0x4c, ctrl: false, alt: false, shift: false, win: true }, // Win+L
        { vk: 0x20, ctrl: false, alt: false, shift: false, win: true }, // Win+Space
        { vk: 0x09, ctrl: false, alt: true, shift: false, win: false }, // Alt+Tab
        { vk: 0x09, ctrl: false, alt: true, shift: true, win: false }, // Alt+Shift+Tab
        { vk: 0x1b, ctrl: true, alt: false, shift: true, win: false }, // Ctrl+Shift+Esc
        { vk: 0x1b, ctrl: true, alt: true, shift: true, win: false }, // Ctrl+Alt+Shift+Esc
        { vk: 0x2e, ctrl: true, alt: true, shift: false, win: false }, // Ctrl+Alt+Delete
        { vk: 0x41, ctrl: false, alt: false, shift: false, win: false }, // bare A
        { vk: 0x1b, ctrl: false, alt: false, shift: false, win: false }, // bare Esc
      ];
      for (const hk of invalidBindings) {
        const res = validateHotkeyBinding(hk);
        expect(res.ok, `expected invalid: vk=0x${hk.vk.toString(16)}`).toBe(false);
        expect(res.error && res.error.length > 0).toBe(true);
      }
    });
  });

  describe('formatPresetDimensions', () => {
    it('converts work-area basis points into clean percentages', () => {
      expect(formatPresetDimensions(7000, 9000)).toBe('70% × 90%');
      expect(formatPresetDimensions(6250, 10000)).toBe('62.5% × 100%');
      expect(formatPresetDimensions(3333, 5000)).toBe('33.3% × 50%');
      expect(formatPresetDimensions(0, 15000)).toBe('0% × 100%');
      expect(formatPresetDimensions(Number.NaN, -50)).toBe('0% × 0%');
    });
  });

  describe('shouldPromptCompanionHandoff & buildHandoffStats', () => {
    it('prompts only when standalone app, active autostart, or importable data exists', () => {
      expect(shouldPromptCompanionHandoff(null)).toBe(false);
      expect(shouldPromptCompanionHandoff(makeCompanion())).toBe(false);
      expect(
        shouldPromptCompanionHandoff(
          makeCompanion({
            autostart: [{ id: 'hkcu:windropper', source: 'registry', enabled: false }],
          }),
        ),
      ).toBe(false);

      expect(shouldPromptCompanionHandoff(makeCompanion({ runningPids: [4210] }))).toBe(true);
      expect(shouldPromptCompanionHandoff(makeCompanion({ dataFound: true }))).toBe(true);
      expect(
        shouldPromptCompanionHandoff(
          makeCompanion({
            autostart: [{ id: 'hkcu:windropper', source: 'registry', enabled: true }],
          }),
        ),
      ).toBe(true);
      expect(
        shouldPromptCompanionHandoff(
          makeCompanion({
            preview: { presets: 2, exclusions: 0, learned: 0, historyItems: 0, hotkey: null },
          }),
        ),
      ).toBe(true);
      expect(
        shouldPromptCompanionHandoff(
          makeCompanion({
            tool: 'screenshots',
            preview: {
              presets: 0,
              exclusions: 0,
              learned: 0,
              historyItems: 0,
              hotkey: { vk: 0x2c, ctrl: false, alt: false, shift: false, win: false },
            },
          }),
        ),
      ).toBe(true);
    });

    it('builds structured stats for both window_snap and screenshots', () => {
      const snapStats = buildHandoffStats(
        'window_snap',
        makeCompanion({
          dataFound: true,
          preview: { presets: 4, exclusions: 2, learned: 7, historyItems: 0, hotkey: null },
        }),
      );
      expect(snapStats).toEqual([
        { id: 'presets', label: 'Варианты', value: '4' },
        { id: 'exclusions', label: 'Исключения', value: '2' },
        { id: 'learned', label: 'Размеры', value: '7' },
      ]);

      const shotStats = buildHandoffStats(
        'screenshots',
        makeCompanion({
          tool: 'screenshots',
          dataFound: true,
          preview: {
            presets: 0,
            exclusions: 0,
            learned: 0,
            historyItems: 18,
            hotkey: { vk: 0x53, ctrl: true, alt: false, shift: true, win: false },
          },
        }),
      );
      expect(shotStats).toEqual([
        { id: 'hotkey', label: 'Клавиша', value: 'Ctrl+Shift+S' },
        { id: 'history', label: 'История', value: '18' },
        { id: 'settings', label: 'Настройки', value: 'Найдены' },
      ]);
    });
  });

  describe('status pill resolution', () => {
    it('maps Window Snap states with exact priority (disabled > conflict > error > helper > active)', () => {
      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ state: 'active' }), {
          enabled: false,
          elevatedWindows: true,
        }),
      ).toEqual({ label: 'Выключена', tone: 'disabled', needsHelper: false });

      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ state: 'conflict' }), {
          enabled: true,
          elevatedWindows: true,
        }),
      ).toEqual({ label: 'Конфликт', tone: 'conflict', needsHelper: false });

      expect(
        resolveWindowSnapStatusPill(
          makeSnapStatus({
            state: 'active',
            standalone: makeCompanion({ runningPids: [910] }),
          }),
          { enabled: true, elevatedWindows: true },
        ),
      ).toEqual({ label: 'Конфликт', tone: 'conflict', needsHelper: false });

      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ state: 'error', error: 'fail' }), {
          enabled: true,
          elevatedWindows: true,
        }),
      ).toEqual({ label: 'Ошибка', tone: 'error', needsHelper: false });

      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ helperReady: false }), {
          enabled: true,
          elevatedWindows: true,
        }),
      ).toEqual({ label: 'Нужен помощник', tone: 'warn', needsHelper: true });

      // Elevated windows disabled -> helper not required -> Активна
      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ helperReady: false }), {
          enabled: true,
          elevatedWindows: false,
        }),
      ).toEqual({ label: 'Активна', tone: 'active', needsHelper: false });

      expect(
        resolveWindowSnapStatusPill(makeSnapStatus({ helperReady: true }), {
          enabled: true,
          elevatedWindows: true,
        }),
      ).toEqual({ label: 'Активна', tone: 'active', needsHelper: false });
    });

    it('maps Screenshot states cleanly', () => {
      expect(resolveScreenshotStatusPill(makeShotStatus(), { enabled: false })).toEqual({
        label: 'Выключены',
        tone: 'disabled',
        needsHelper: false,
      });
      expect(
        resolveScreenshotStatusPill(makeShotStatus({ state: 'conflict' }), { enabled: true }),
      ).toEqual({ label: 'Конфликт', tone: 'conflict', needsHelper: false });
      expect(
        resolveScreenshotStatusPill(makeShotStatus({ state: 'error' }), { enabled: true }),
      ).toEqual({ label: 'Ошибка', tone: 'error', needsHelper: false });
      expect(
        resolveScreenshotStatusPill(makeShotStatus({ helperReady: false }), { enabled: true }),
      ).toEqual({ label: 'Активны', tone: 'active', needsHelper: true });
      expect(
        resolveScreenshotStatusPill(makeShotStatus({ helperReady: true }), { enabled: true }),
      ).toEqual({ label: 'Активны', tone: 'active', needsHelper: false });
    });
  });

  describe('canonical keys, exclusions, clamping, and sorting', () => {
    it('derives AUMID-first keys and filters already-excluded and own-shell apps', () => {
      expect(
        deriveCanonicalAppKey({
          key: 'raw',
          name: 'Windows Terminal',
          exePath: 'C:\\WindowsApps\\wt.exe',
          aumid: 'Microsoft.WindowsTerminal_8wekyb3d8bbwe!App',
        }),
      ).toEqual({
        key: 'aumid:microsoft.windowsterminal_8wekyb3d8bbwe!app',
        displayName: 'Windows Terminal',
        exeBasename: 'wt.exe',
      });

      const groups: AppWindowGroup[] = [
        {
          key: 'code',
          name: 'Visual Studio Code',
          exePath: 'C:\\Programs\\VSCode\\Code.exe',
          isActive: true,
          windows: [],
        },
        {
          key: 'prismbar',
          name: 'PrismBar',
          exePath: 'C:\\Apps\\testbar.exe',
          isActive: false,
          windows: [],
        },
        {
          key: 'game',
          name: 'Cyberpunk',
          exePath: 'D:\\Games\\Cyberpunk2077.exe',
          isActive: false,
          windows: [],
        },
      ];
      const candidates = buildExclusionCandidates(groups, {
        'exe:cyberpunk2077.exe': 'Cyberpunk',
      });
      expect(candidates.map((c) => c.key)).toEqual(['exe:code.exe']);
    });

    it('clamps numeric bounds and sorts presets/exclusions cleanly', () => {
      expect(clampSnapGapPx(-5)).toBe(0);
      expect(clampSnapGapPx(65)).toBe(40);
      expect(clampSnapGapPx(12.6)).toBe(13);

      expect(clampHistoryLimit(2)).toBe(10);
      expect(clampHistoryLimit(99999)).toBe(5000);
      expect(clampHistoryLimit(Number.NaN)).toBe(500);

      expect(clampHistoryDays(-1)).toBe(0);
      expect(clampHistoryDays(9000)).toBe(3650);
      expect(clampHistoryDays(Number.NaN)).toBe(30);

      const sortedPresets = sortSnapPresets({
        'exe:zed.exe': { displayName: 'Zed', xBp: 0, yBp: 0, wBp: 6000, hBp: 9000, savedAt: 1 },
        'exe:arc.exe': { displayName: 'Arc', xBp: 0, yBp: 0, wBp: 7500, hBp: 10000, savedAt: 2 },
      });
      expect(sortedPresets.map((p) => p.key)).toEqual(['exe:arc.exe', 'exe:zed.exe']);

      const sortedExcl = sortExclusions({
        'exe:z.exe': 'Zoom',
        'exe:a.exe': 'Adobe',
      });
      expect(sortedExcl.map((e) => e.displayName)).toEqual(['Adobe', 'Zoom']);
    });
  });
});
