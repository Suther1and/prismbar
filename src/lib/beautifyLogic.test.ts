import { describe, expect, it, vi } from 'vitest';
import {
  BEAUTIFY_PADDING_STEPS,
  buildObsidianPreset,
  computeBeautifyLayout,
  DEFAULT_BEAUTIFY_STATE,
  getBeautifyPaddingPx,
  getBeautifyPreset,
  getBeautifyPresets,
  mixHexColors,
  normalizeBeautifyPrefs,
  renderBeautifiedCanvas,
  type BeautifyState,
} from './beautifyLogic';

describe('beautifyLogic — 7 presets, theme-derived Obsidian, S/M/L padding, compositor', () => {
  it('provides 7 presets with Preset 0 dynamically derived from active theme accent', () => {
    const presetsDefault = getBeautifyPresets('#d95826', '#0e0e11');
    expect(presetsDefault).toHaveLength(7);
    expect(presetsDefault.map((p) => p.id)).toEqual([
      'obsidian',
      'sequoia',
      'sonoma',
      'midnight',
      'aurora',
      'amber',
      'paper',
    ]);

    const obsidianBlue = buildObsidianPreset('#38bdf8', '#0b101b');
    expect(obsidianBlue.id).toBe('obsidian');
    expect(obsidianBlue.stops).toHaveLength(3);
    expect(obsidianBlue.css).not.toBe(presetsDefault[0].css);
    expect(obsidianBlue.css).toContain('linear-gradient(135deg');
  });

  it('mixes hex colors and wraps preset / padding indices safely', () => {
    expect(mixHexColors('#000000', '#ffffff', 0.5)).toBe('#808080');
    expect(mixHexColors('#102030', '#ff0000', 0)).toBe('#102030');
    expect(mixHexColors('#102030', '#ff0000', 1)).toBe('#ff0000');

    expect(BEAUTIFY_PADDING_STEPS).toEqual([28, 52, 84]);
    expect(getBeautifyPaddingPx(0)).toBe(28);
    expect(getBeautifyPaddingPx(1)).toBe(52);
    expect(getBeautifyPaddingPx(2)).toBe(84);
    expect(getBeautifyPaddingPx(99)).toBe(84);
    expect(getBeautifyPaddingPx(-5)).toBe(28);

    expect(getBeautifyPreset(7).id).toBe('obsidian');
    expect(getBeautifyPreset(-1).id).toBe('paper');

    expect(normalizeBeautifyPrefs({ preset: 8, padding: 9, rounded: false, shadow: false })).toEqual({
      preset: 1,
      padding: 2,
      rounded: false,
      shadow: false,
    });
  });

  it('computes exact output dimensions for disabled and enabled S/M/L states', () => {
    const offLayout = computeBeautifyLayout({
      contentWidth: 800,
      contentHeight: 500,
      state: { ...DEFAULT_BEAUTIFY_STATE, enabled: false },
    });
    expect(offLayout).toEqual({
      outWidth: 800,
      outHeight: 500,
      padPx: 0,
      contentX: 0,
      contentY: 0,
      cornerRadius: 0,
    });

    const mLayout = computeBeautifyLayout({
      contentWidth: 800,
      contentHeight: 500,
      state: { enabled: true, preset: 0, padding: 1, rounded: true, shadow: true },
      scale: 1,
    });
    expect(mLayout).toEqual({
      outWidth: 904, // 800 + 52 * 2
      outHeight: 604, // 500 + 52 * 2
      padPx: 52,
      contentX: 52,
      contentY: 52,
      cornerRadius: 18,
    });

    const sharpSmall = computeBeautifyLayout({
      contentWidth: 100,
      contentHeight: 80,
      state: { enabled: true, preset: 2, padding: 0, rounded: false, shadow: false },
      scale: 1,
    });
    expect(sharpSmall.outWidth).toBe(156);
    expect(sharpSmall.outHeight).toBe(136);
    expect(sharpSmall.cornerRadius).toBe(0);

    // Corner radius caps proportionally on small screenshots
    const tinyRounded = computeBeautifyLayout({
      contentWidth: 60,
      contentHeight: 50,
      state: { enabled: true, preset: 0, padding: 2, rounded: true, shadow: true },
      scale: 1,
    });
    expect(tinyRounded.padPx).toBe(84);
    expect(tinyRounded.cornerRadius).toBe(Math.round(50 * 0.14));
  });

  it('composites gradient, dual-layer shadow, clipped image, annotations, and rim highlight', () => {
    const colorStops: Array<[number, string]> = [];
    const shadowBlurs: number[] = [];
    let clipCalls = 0;
    let strokeCalls = 0;
    let drawImageCalls = 0;

    const fakeGrad = {
      addColorStop: vi.fn((o: number, c: string) => colorStops.push([o, c])),
    };

    const fakeCtx = {
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 1,
      shadowColor: '',
      _shadowBlur: 0,
      get shadowBlur() {
        return this._shadowBlur;
      },
      set shadowBlur(v: number) {
        this._shadowBlur = v;
        if (v > 0) shadowBlurs.push(v);
      },
      shadowOffsetX: 0,
      shadowOffsetY: 0,
      setTransform: vi.fn(),
      clearRect: vi.fn(),
      createLinearGradient: vi.fn(() => fakeGrad),
      fillRect: vi.fn(),
      save: vi.fn(),
      restore: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      arcTo: vi.fn(),
      closePath: vi.fn(),
      fill: vi.fn(),
      clip: vi.fn(() => {
        clipCalls += 1;
      }),
      stroke: vi.fn(() => {
        strokeCalls += 1;
      }),
      drawImage: vi.fn(() => {
        drawImageCalls += 1;
      }),
    };

    const targetCanvas = {
      width: 0,
      height: 0,
      getContext: vi.fn(() => fakeCtx),
    } as unknown as HTMLCanvasElement;

    const fakeSource = {} as unknown as CanvasImageSource;
    const fakeInk = { width: 400, height: 300 } as unknown as HTMLCanvasElement;

    const state: BeautifyState = {
      enabled: true,
      preset: 0,
      padding: 1,
      rounded: true,
      shadow: true,
    };

    renderBeautifiedCanvas({
      source: fakeSource,
      sourceWidth: 400,
      sourceHeight: 300,
      annotationsCanvas: fakeInk,
      state,
      scale: 1,
      accentHex: '#d95826',
      targetCanvas,
    });

    expect(targetCanvas.width).toBe(504);
    expect(targetCanvas.height).toBe(404);
    expect(colorStops).toHaveLength(3);
    expect(shadowBlurs).toEqual([44, 12]); // dual-layer shadow
    expect(clipCalls).toBe(1);
    expect(drawImageCalls).toBe(2); // source + annotations
    expect(strokeCalls).toBe(1); // rim highlight
  });
});
