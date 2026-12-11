import { describe, expect, it } from 'vitest';
import { uint8ArrayToDataUrl } from './GalleryView';

describe('GalleryView — CSP-safe data: URL thumbnail encoding', () => {
  it('encodes raw PNG bytes into a data:image/png;base64 URL permitted by tauri.conf.json CSP', () => {
    const pngBytes = new Uint8Array([
      0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
    ]);
    const url = uint8ArrayToDataUrl(pngBytes, 'image/png');
    expect(url.startsWith('data:image/png;base64,')).toBe(true);
    expect(url.startsWith('blob:')).toBe(false);

    const decoded = atob(url.slice('data:image/png;base64,'.length));
    expect(decoded.length).toBe(pngBytes.length);
    for (let i = 0; i < pngBytes.length; i++) {
      expect(decoded.charCodeAt(i)).toBe(pngBytes[i]);
    }
  });

  it('returns empty string for empty byte buffers', () => {
    expect(uint8ArrayToDataUrl(new Uint8Array(0))).toBe('');
  });

  it('encodes multi-chunk (>64KB) payloads cleanly without call-stack overflow', () => {
    const large = new Uint8Array(80_000);
    for (let i = 0; i < large.length; i++) {
      large[i] = i & 0xff;
    }
    const url = uint8ArrayToDataUrl(large, 'image/png');
    expect(url.startsWith('data:image/png;base64,')).toBe(true);
    const decoded = atob(url.slice('data:image/png;base64,'.length));
    expect(decoded.length).toBe(large.length);
    expect(decoded.charCodeAt(0)).toBe(0);
    expect(decoded.charCodeAt(79_999)).toBe(79_999 & 0xff);
  });
});
