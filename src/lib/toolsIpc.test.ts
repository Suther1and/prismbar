import { beforeEach, describe, expect, it } from 'vitest';
import {
  __resetMockToolsState,
  decodePbshPixels,
  DEFAULT_HOTKEY_BINDING,
  enableToolWithHandoff,
  getScreenshotPixels,
  getScreenshotStatus,
  getWindowSnapStatus,
  screenshotExport,
  screenshotHistoryAction,
  screenshotHistoryClear,
  screenshotHistoryList,
  setScreenshotHotkey,
  setScreenshotSettings,
  setWindowSnapSettings,
  windowSnapDeletePreset,
  windowSnapExcludeHwnd,
  windowSnapSavePresetForHwnd,
  windowSnapSavePresetForLastWindow,
  windowSnapSetExclusion,
} from './toolsIpc';
import { parseSettingsDeepLink } from '../components/start/StartSettingsOverlay';

describe('toolsIpc seams, PBSH binary decoder, and settings deep-link parser', () => {
  beforeEach(() => {
    __resetMockToolsState();
  });

  it('decodes valid 16-byte PBSH header + RGBA payload and rejects malformed packets', () => {
    const w = 2;
    const h = 2;
    const stride = w * 4;
    const buf = new ArrayBuffer(16 + stride * h);
    const bytes = new Uint8Array(buf);
    const view = new DataView(buf);
    bytes[0] = 0x50; // P
    bytes[1] = 0x42; // B
    bytes[2] = 0x53; // S
    bytes[3] = 0x48; // H
    view.setUint32(4, w, true);
    view.setUint32(8, h, true);
    view.setUint32(12, stride, true);
    bytes[16] = 217;
    bytes[17] = 88;
    bytes[18] = 38;
    bytes[19] = 255;

    const decoded = decodePbshPixels(buf);
    expect(decoded.width).toBe(2);
    expect(decoded.height).toBe(2);
    expect(decoded.stride).toBe(8);
    expect(decoded.rgba[0]).toBe(217);
    expect(decoded.rgba[1]).toBe(88);
    expect(decoded.rgba[2]).toBe(38);
    expect(decoded.rgba[3]).toBe(255);

    expect(() => decodePbshPixels(new Uint8Array(8))).toThrow();
    expect(() => decodePbshPixels(new Uint8Array(32))).toThrow();
  });

  it('provides coherent browser mock fallbacks for Window Snap and Screenshots UI testing', async () => {
    const initialSnap = await getWindowSnapStatus();
    expect(initialSnap.enabled).toBe(false);
    expect(initialSnap.state).toBe('disabled');

    const cfgAfterSnap = await setWindowSnapSettings({ enabled: true, gapPx: 120 });
    expect(cfgAfterSnap.windowSnap?.enabled).toBe(true);
    expect(cfgAfterSnap.windowSnap?.gapPx).toBe(40);

    const cfgWithPreset = await windowSnapSavePresetForLastWindow();
    expect(Object.keys(cfgWithPreset.windowSnap?.presets ?? {})).toContain('exe:code.exe');
    const cfgWithoutPreset = await windowSnapDeletePreset('exe:code.exe');
    expect(Object.keys(cfgWithoutPreset.windowSnap?.presets ?? {})).not.toContain('exe:code.exe');

    const cfgWithExcl = await windowSnapSetExclusion('exe:game.exe', 'Game', true);
    expect(cfgWithExcl.windowSnap?.exclusions['exe:game.exe']).toBe('Game');

    const cfgFromHwnd = await windowSnapSavePresetForHwnd(1024);
    expect(Object.keys(cfgFromHwnd.windowSnap?.presets ?? {}).length).toBeGreaterThan(0);
    const cfgExclHwnd = await windowSnapExcludeHwnd(1024);
    expect(Object.keys(cfgExclHwnd.windowSnap?.exclusions ?? {})).toContain('exe:code.exe');

    const handoff = await enableToolWithHandoff('screenshots');
    expect(handoff.ok).toBe(true);
    const shotStatus = await getScreenshotStatus();
    expect(shotStatus.enabled).toBe(true);
    expect(shotStatus.hotkeyActive).toBe(true);

    const shotCfg = await setScreenshotHotkey({ ...DEFAULT_HOTKEY_BINDING, vk: 0x2c });
    expect(shotCfg.screenshots?.hotkey.vk).toBe(0x2c);

    const updatedShot = await setScreenshotSettings({ afterSelect: 'edit', loupe: true });
    expect(updatedShot.screenshots?.afterSelect).toBe('edit');
    expect(updatedShot.screenshots?.loupe).toBe(true);

    const px = await getScreenshotPixels('mock-1');
    expect(px.width).toBeGreaterThan(0);
    expect(px.height).toBeGreaterThan(0);
    expect(px.rgba.length).toBe(px.stride * px.height);

    const uploaded = await screenshotExport({
      sessionId: 'mock-1',
      action: 'upload',
      width: px.width,
      height: px.height,
      rgba: px.rgba,
    });
    expect(uploaded.url).toContain('https://');

    const items = await screenshotHistoryList();
    expect(items.length).toBe(2);
    await screenshotHistoryAction(items[0].name, 'delete');
    expect((await screenshotHistoryList()).length).toBe(1);
    expect(await screenshotHistoryClear()).toBe(1);
    expect((await screenshotHistoryList()).length).toBe(0);
  });

  it('parses settings deep-link targets for tools, snap, and screenshots', () => {
    expect(parseSettingsDeepLink('tools')).toEqual({ tab: 'snap', toolsSubSection: 'snap' });
    expect(parseSettingsDeepLink('tools/screenshots')).toEqual({
      tab: 'screenshots',
      toolsSubSection: 'screenshots',
    });
    expect(parseSettingsDeepLink('tools/snap')).toEqual({
      tab: 'snap',
      toolsSubSection: 'snap',
    });
    expect(parseSettingsDeepLink('overlays')).toEqual({
      tab: 'overlays',
      toolsSubSection: null,
    });
    expect(parseSettingsDeepLink('appearance')).toEqual({
      tab: 'appearance',
      toolsSubSection: null,
    });
    expect(parseSettingsDeepLink('')).toBeNull();
    expect(parseSettingsDeepLink('unknown/path')).toBeNull();
  });
});
