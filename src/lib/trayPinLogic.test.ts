import { describe, expect, it } from 'vitest';
import type { TrayAppItem } from './ipc';
import {
  MAX_PANEL_TRAY_PINS,
  splitTrayApps,
  trayInsertionIndex,
  trayOrderWithKeyAt,
  trayPinKey,
} from './trayPinLogic';

const app = (exe: string, promoted = false): TrayAppItem => ({
  id: exe,
  pid: 1,
  allPids: [1],
  name: exe,
  exePath: exe ? `C:\\Apps\\${exe}` : '',
  promoted,
});

describe('tray icons pinned to the panel', () => {
  const items = [app('Discord.exe'), app('steam.exe', true), app('Telegram.exe'), app('')];
  const names = (list: TrayAppItem[]) => list.map((i) => i.name);

  it('keys a pin by executable name so it survives app restarts and updates', () => {
    expect(trayPinKey({ exePath: 'C:\\Apps\\app-1.0\\Discord.exe' })).toBe('discord.exe');
    expect(trayPinKey({ exePath: 'C:/Apps/app-2.0/Discord.exe' })).toBe('discord.exe');
    expect(trayPinKey({ exePath: '' })).toBe('');
  });

  it('starts from the icons Windows already shows and lets the user override', () => {
    expect(names(splitTrayApps(items).pinned)).toEqual(['steam.exe']);
    expect(names(splitTrayApps(items, [], ['steam.exe']).pinned)).toEqual([]);

    const custom = splitTrayApps(items, ['telegram.exe', 'discord.exe']);
    expect(names(custom.pinned)).toEqual(['Telegram.exe', 'Discord.exe', 'steam.exe']);
    // An icon without an executable path can never be pinned.
    expect(names(custom.overflow)).toEqual(['']);
  });

  it('keeps the panel bounded and icons of one program together', () => {
    const many = Array.from({ length: 15 }, (_, i) => app(`app${i}.exe`, true));
    const full = splitTrayApps(many);
    expect(full.pinned).toHaveLength(MAX_PANEL_TRAY_PINS);
    expect(full.overflow).toHaveLength(15 - MAX_PANEL_TRAY_PINS);

    // Pinning onto a full panel still shows the new icon.
    const keys = full.pinned.map(trayPinKey);
    const next = trayOrderWithKeyAt(keys, 'app14.exe', keys.length);
    expect(next.indexOf('app14.exe')).toBe(MAX_PANEL_TRAY_PINS - 1);

    const twins = [app('gpu.exe', true), app('other.exe', true), app('gpu.exe', true)];
    expect(splitTrayApps(twins).pinned.map(trayPinKey)).toEqual(['gpu.exe', 'gpu.exe', 'other.exe']);
  });

  it('computes the drop gap and the resulting order', () => {
    const slots = [
      { left: 0, right: 30 },
      { left: 30, right: 60 },
    ];
    expect(trayInsertionIndex(slots, 5)).toBe(0);
    expect(trayInsertionIndex(slots, 20)).toBe(1);
    expect(trayInsertionIndex(slots, 200)).toBe(2);
    expect(trayInsertionIndex([], 10)).toBe(0);

    expect(trayOrderWithKeyAt(['a', 'b'], 'c', 1)).toEqual(['a', 'c', 'b']);
    // Moving right accounts for the icon leaving its old slot.
    expect(trayOrderWithKeyAt(['a', 'b', 'c'], 'a', 2)).toEqual(['b', 'a', 'c']);
    expect(trayOrderWithKeyAt(['a', 'b', 'c'], 'c', 0)).toEqual(['c', 'a', 'b']);
    expect(trayOrderWithKeyAt(['a', 'b', 'c'], 'b', 1)).toEqual(['a', 'b', 'c']);
  });
});
