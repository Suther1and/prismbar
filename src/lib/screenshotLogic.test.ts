import { describe, expect, it } from 'vitest';
import { decodePbshPixels } from './toolsIpc';
import {
  clampPanOffset,
  clampZoom,
  computeFitZoom,
  createSyntheticDarkCanvasFixture,
  encodePbshPacket,
  extractBaseFileName,
  extractSessionIdFromEvent,
  formatHistoryBytesRu,
  formatHistoryCountRu,
  formatHistoryDateRu,
  formatHistoryDimensions,
  formatZoomPercent,
  MAX_ZOOM,
  MIN_ZOOM,
  pixelsToOffscreenCanvas,
  resolveEditorShortcut,
  stepZoomFromWheel,
  validatePbshHeader,
} from './screenshotLogic';

describe('screenshotLogic — zoom, pan clamping, shortcuts, PBSH validation, formatting', () => {
  it('clamps zoom to 25%..400% and computes fit-to-viewport zoom without upscaling', () => {
    expect(clampZoom(0.05)).toBe(MIN_ZOOM);
    expect(clampZoom(10)).toBe(MAX_ZOOM);
    expect(clampZoom(Number.NaN)).toBe(1);

    // Large 1920x1080 shot inside 1000x600 viewport -> scales down cleanly
    const fitLarge = computeFitZoom(1920, 1080, 1000, 600, 48);
    expect(fitLarge).toBeGreaterThan(0.4);
    expect(fitLarge).toBeLessThan(0.5);

    // Small 400x300 shot inside 1200x800 viewport -> stays at 100% (1.0)
    expect(computeFitZoom(400, 300, 1200, 800, 48)).toBe(1);

    expect(stepZoomFromWheel(1, -100)).toBeGreaterThan(1);
    expect(stepZoomFromWheel(1, 100)).toBeLessThan(1);
    expect(formatZoomPercent(1.256)).toBe('126%');
  });

  it('clamps pan offsets so screenshot stays partially visible inside viewport', () => {
    const clamped = clampPanOffset({
      panX: 9999,
      panY: -9999,
      contentWidth: 800,
      contentHeight: 500,
      zoom: 1,
      viewportWidth: 1000,
      viewportHeight: 700,
    });
    expect(clamped.panX).toBeLessThan(1000);
    expect(clamped.panY).toBeGreaterThan(-700);
    expect(clamped.panX).toBeGreaterThan(0);
    expect(clamped.panY).toBeLessThan(0);
  });

  it('resolves all editor hotkeys including Russian layout e.code and Escape priority chain', () => {
    const base = {
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      altKey: false,
      activeTab: 'editor' as const,
      isTextEditing: false,
      hasSelection: false,
      hasOpenPopover: false,
      hasConfirmModal: false,
      hasSession: true,
    };

    // Digit tool shortcuts
    expect(resolveEditorShortcut({ ...base, key: '1', code: 'Digit1' })).toEqual({
      type: 'tool',
      tool: 'select',
    });
    expect(resolveEditorShortcut({ ...base, key: '9', code: 'Digit9' })).toEqual({
      type: 'tool',
      tool: 'blur',
    });
    expect(resolveEditorShortcut({ ...base, key: '0', code: 'Digit0' })).toEqual({
      type: 'tool',
      tool: 'counter',
    });

    // Actions (working on Russian layout via e.code)
    expect(resolveEditorShortcut({ ...base, key: 'с', code: 'KeyC', ctrlKey: true })).toEqual({
      type: 'export',
      action: 'copy',
    });
    expect(resolveEditorShortcut({ ...base, key: 'Enter' })).toEqual({
      type: 'export',
      action: 'copy_close',
    });
    expect(resolveEditorShortcut({ ...base, key: 'ы', code: 'KeyS', ctrlKey: true })).toEqual({
      type: 'export',
      action: 'save',
    });
    expect(
      resolveEditorShortcut({ ...base, key: 'Ы', code: 'KeyS', ctrlKey: true, shiftKey: true }),
    ).toEqual({
      type: 'export',
      action: 'save_as',
    });
    expect(resolveEditorShortcut({ ...base, key: 'е', code: 'KeyT', ctrlKey: true })).toEqual({
      type: 'ocr',
    });
    expect(resolveEditorShortcut({ ...base, key: 'д', code: 'KeyL', ctrlKey: true })).toEqual({
      type: 'export',
      action: 'upload',
    });
    expect(resolveEditorShortcut({ ...base, key: 'и', code: 'KeyB' })).toEqual({
      type: 'toggle_beautify',
    });
    expect(resolveEditorShortcut({ ...base, key: 'я', code: 'KeyZ', ctrlKey: true })).toEqual({
      type: 'undo',
    });
    expect(resolveEditorShortcut({ ...base, key: 'н', code: 'KeyY', ctrlKey: true })).toEqual({
      type: 'redo',
    });

    // Escape chain: modal -> text editing -> popover -> deselect -> close editor
    expect(resolveEditorShortcut({ ...base, key: 'Escape', hasConfirmModal: true })).toEqual({
      type: 'close_modal',
    });
    expect(resolveEditorShortcut({ ...base, key: 'Escape', isTextEditing: true })).toEqual({
      type: 'commit_text',
    });
    expect(
      resolveEditorShortcut({ ...base, key: 'Enter', ctrlKey: true, isTextEditing: true }),
    ).toEqual({
      type: 'commit_text',
    });
    expect(resolveEditorShortcut({ ...base, key: 'Escape', hasOpenPopover: true })).toEqual({
      type: 'close_popover',
    });
    expect(resolveEditorShortcut({ ...base, key: 'Escape', hasSelection: true })).toEqual({
      type: 'deselect',
    });
    expect(resolveEditorShortcut({ ...base, key: 'Escape' })).toEqual({
      type: 'close_editor',
    });

    // Typing inside textarea does not trigger tools
    expect(resolveEditorShortcut({ ...base, key: '3', code: 'Digit3', isTextEditing: true })).toBeNull();
  });

  it('validates & round-trips PBSH packets and generates synthetic dark canvas fixtures', () => {
    const fixture = createSyntheticDarkCanvasFixture(320, 200);
    expect(fixture.width).toBe(320);
    expect(fixture.height).toBe(200);
    expect(fixture.stride).toBe(320 * 4);
    expect(fixture.rgba.byteLength).toBe(320 * 200 * 4);
    // Alpha channel is fully opaque across synthetic dark fixture
    expect(fixture.rgba[3]).toBe(255);

    const packet = encodePbshPacket(fixture.width, fixture.height, fixture.rgba);
    const check = validatePbshHeader(packet);
    expect(check).toEqual({
      ok: true,
      width: 320,
      height: 200,
      stride: 1280,
      byteLength: 16 + 320 * 200 * 4,
    });

    const decoded = decodePbshPixels(packet);
    expect(decoded.width).toBe(320);
    expect(decoded.height).toBe(200);
    expect(decoded.rgba[0]).toBe(fixture.rgba[0]);

    // Reject bad magic / short buffer / zero dimension
    expect(validatePbshHeader(new Uint8Array([1, 2, 3])).ok).toBe(false);
    const badMagic = new Uint8Array(packet);
    badMagic[0] = 0x00;
    expect(validatePbshHeader(badMagic).ok).toBe(false);
  });

  it('extracts session IDs and formats history bytes, dimensions, counts, and timestamps', () => {
    expect(extractSessionIdFromEvent('shot-99')).toBe('shot-99');
    expect(extractSessionIdFromEvent({ sessionId: 'shot-1' })).toBe('shot-1');
    expect(extractSessionIdFromEvent({ session_id: 'shot-2' })).toBe('shot-2');
    expect(extractSessionIdFromEvent({})).toBeNull();

    expect(formatHistoryBytesRu(512)).toBe('512 Б');
    expect(formatHistoryBytesRu(148_200)).toBe('145 КБ');
    expect(formatHistoryBytesRu(2_621_440)).toBe('2,5 МБ');
    expect(formatHistoryDimensions(1280, 720)).toBe('1280 × 720');
    expect(formatHistoryCountRu(1)).toBe('1 снимок');
    expect(formatHistoryCountRu(2)).toBe('2 снимка');
    expect(formatHistoryCountRu(5)).toBe('5 снимков');
    expect(formatHistoryCountRu(21)).toBe('21 снимок');
    expect(extractBaseFileName('C:\\Users\\Demo\\Pictures\\shot-01.png')).toBe('shot-01.png');

    const now = new Date(2026, 11, 10, 18, 30).getTime();
    const today = new Date(2026, 11, 10, 14, 5).getTime();
    const yesterday = new Date(2026, 11, 9, 9, 15).getTime();
    const earlier = new Date(2026, 4, 3, 12, 0).getTime();
    expect(formatHistoryDateRu(today, now)).toBe('Сегодня, 14:05');
    expect(formatHistoryDateRu(yesterday, now)).toBe('Вчера, 09:15');
    expect(formatHistoryDateRu(earlier, now)).toBe('3 мая, 12:00');
  });

  it('uses zero-copy Uint8ClampedArray view in pixelsToOffscreenCanvas when stride matches rowBytes', () => {
    const fixture = createSyntheticDarkCanvasFixture(64, 64);
    const packet = encodePbshPacket(fixture.width, fixture.height, fixture.rgba);
    const decoded = decodePbshPixels(packet);

    let capturedData: Uint8ClampedArray | null = null;
    const origDocument = globalThis.document;
    const origImageData = globalThis.ImageData;

    class MockImageData {
      data: Uint8ClampedArray;
      width: number;
      height: number;
      constructor(data: Uint8ClampedArray, width: number, height: number) {
        this.data = data;
        this.width = width;
        this.height = height;
      }
    }

    (globalThis as unknown as { ImageData: typeof MockImageData }).ImageData = MockImageData;
    (globalThis as unknown as { document: unknown }).document = {
      createElement: () => ({
        width: 0,
        height: 0,
        getContext: () => ({
          putImageData: (img: MockImageData) => {
            capturedData = img.data;
          },
        }),
      }),
    };

    try {
      pixelsToOffscreenCanvas(decoded);
      expect(capturedData).not.toBeNull();
      expect(capturedData!.buffer).toBe(decoded.rgba.buffer);
      expect(capturedData!.byteOffset).toBe(decoded.rgba.byteOffset);
      expect(capturedData!.byteLength).toBe(decoded.width * decoded.height * 4);
    } finally {
      (globalThis as unknown as { document: unknown }).document = origDocument;
      (globalThis as unknown as { ImageData: unknown }).ImageData = origImageData;
    }
  });
});
