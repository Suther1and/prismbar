import type {
  ClipboardAnchorMode,
  ClipboardEntry,
  ClipboardHudState,
  ClipboardKind,
  ClipboardSettings,
} from './ipc';
import { hexColorToRgbString, resolveClipboardKind } from './startLogic';

export type ClipboardFilterTab = 'all' | 'pinned' | 'image';

export const CLIPBOARD_FILTER_OPTIONS: ReadonlyArray<{
  value: ClipboardFilterTab;
  label: string;
}> = [
  { value: 'all', label: 'Всё' },
  { value: 'pinned', label: 'Закреплённые' },
  { value: 'image', label: 'Картинки' },
];

export const CLIPBOARD_ANCHOR_OPTIONS: ReadonlyArray<{
  id: ClipboardAnchorMode;
  label: string;
  hint: string;
}> = [
  { id: 'cursor', label: 'У курсора', hint: 'Открывать рядом с указателем мыши' },
  { id: 'center', label: 'По центру экрана', hint: 'Открывать по центру активного монитора' },
];

export const CLIPBOARD_MAX_ENTRIES_PRESETS = [25, 50, 100, 200] as const;
export const CLIPBOARD_MAX_MEMORY_PRESETS = [40, 80, 160, 320] as const;

export const DEFAULT_CLIPBOARD_SETTINGS: ClipboardSettings = {
  maxEntries: 50,
  maxMemoryMb: 80,
  anchorMode: 'cursor',
  captureImages: true,
};

export function normalizeClipboardAnchorMode(raw?: string | null): ClipboardAnchorMode {
  return (raw ?? '').trim().toLowerCase() === 'center' ? 'center' : 'cursor';
}

export function normalizeClipboardSettings(
  raw?: Partial<ClipboardSettings> | null,
): ClipboardSettings {
  const maxEntriesRaw =
    typeof raw?.maxEntries === 'number' && Number.isFinite(raw.maxEntries)
      ? Math.round(raw.maxEntries)
      : DEFAULT_CLIPBOARD_SETTINGS.maxEntries;
  const maxMemoryRaw =
    typeof raw?.maxMemoryMb === 'number' && Number.isFinite(raw.maxMemoryMb)
      ? Math.round(raw.maxMemoryMb)
      : DEFAULT_CLIPBOARD_SETTINGS.maxMemoryMb;
  return {
    maxEntries: Math.min(200, Math.max(10, maxEntriesRaw)),
    maxMemoryMb: Math.min(512, Math.max(16, maxMemoryRaw)),
    anchorMode: normalizeClipboardAnchorMode(raw?.anchorMode),
    captureImages: raw?.captureImages ?? DEFAULT_CLIPBOARD_SETTINGS.captureImages,
  };
}

export function getClipboardRussianTypeLabel(kind: ClipboardKind): string {
  switch (kind) {
    case 'hex':
      return 'Цвет';
    case 'code':
      return 'Код';
    case 'url':
      return 'Ссылка';
    case 'path':
      return 'Путь';
    case 'image':
      return 'Скриншот';
    default:
      return 'Текст';
  }
}

export function formatClipboardBytes(bytes?: number | null): string {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes <= 0) return '0 Б';
  if (bytes < 1024) return `${Math.round(bytes)} Б`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${Math.round(kb)} КБ`;
  const mb = kb / 1024;
  return `${mb >= 10 ? mb.toFixed(0) : mb.toFixed(1)} МБ`;
}

export function formatClipboardRelativeTime(
  createdAtMs?: number | null,
  nowMs: number = Date.now(),
): string {
  if (typeof createdAtMs !== 'number' || !Number.isFinite(createdAtMs) || createdAtMs <= 0) {
    return '';
  }
  const diffSec = Math.max(0, Math.floor((nowMs - createdAtMs) / 1000));
  if (diffSec < 60) return 'только что';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin} мин назад`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr} ч назад`;
  const diffDays = Math.floor(diffHr / 24);
  return `${diffDays} дн назад`;
}

export function formatClipboardMetaLine(
  entry: ClipboardEntry,
  nowMs: number = Date.now(),
): string {
  const kind = resolveClipboardKind(entry);
  const typeLabel = getClipboardRussianTypeLabel(kind);
  if (kind === 'image') {
    const rel = formatClipboardRelativeTime(entry.createdAtMs, nowMs);
    if (rel) return `${typeLabel} · ${rel}`;
    return entry.imageWidth && entry.imageHeight
      ? `${typeLabel} · ${entry.imageWidth} × ${entry.imageHeight} PNG`
      : `${typeLabel} · PNG`;
  }
  if (kind === 'code' && (entry.lineCount ?? 0) > 1) {
    return `${typeLabel} · ${entry.lineCount} стр.`;
  }
  const rel = formatClipboardRelativeTime(entry.createdAtMs, nowMs);
  return rel ? `${typeLabel} · ${rel}` : typeLabel;
}

export function extractUrlHost(rawUrl: string): string | null {
  try {
    const parsed = new URL(rawUrl.trim());
    return parsed.hostname || null;
  } catch {
    return null;
  }
}

export function formatHexRgbMeta(entry: Pick<ClipboardEntry, 'color' | 'text'>): string | null {
  return hexColorToRgbString(entry.color || entry.text);
}

export function filterClipboardHudEntries(
  entries: readonly ClipboardEntry[],
  filter: ClipboardFilterTab,
  rawQuery: string,
): ClipboardEntry[] {
  const q = rawQuery.trim().toLowerCase();
  return entries.filter((entry) => {
    const kind = resolveClipboardKind(entry);
    if (filter === 'pinned' && !entry.pinned) return false;
    if (filter === 'image' && kind !== 'image') return false;
    if (!q) return true;
    const ruType = getClipboardRussianTypeLabel(kind).toLowerCase();
    const dims =
      entry.imageWidth && entry.imageHeight ? `${entry.imageWidth}x${entry.imageHeight}` : '';
    const hay = `${entry.text} ${entry.preview ?? ''} ${entry.tag} ${kind} ${ruType} ${dims}`.toLowerCase();
    return hay.includes(q);
  });
}

export function reconcileClipboardSelection(
  filtered: readonly ClipboardEntry[],
  currentId: string | null,
): string | null {
  if (filtered.length === 0) return null;
  if (currentId && filtered.some((e) => e.id === currentId)) {
    return currentId;
  }
  return filtered[0].id;
}

export function moveClipboardSelection(
  filtered: readonly ClipboardEntry[],
  currentId: string | null,
  delta: number,
): string | null {
  if (filtered.length === 0) return null;
  const curIdx = currentId ? filtered.findIndex((e) => e.id === currentId) : -1;
  if (curIdx < 0) {
    return delta >= 0 ? filtered[0].id : filtered[filtered.length - 1].id;
  }
  const nextIdx = (curIdx + delta + filtered.length) % filtered.length;
  return filtered[nextIdx].id;
}

export function countUnpinnedEntries(entries: readonly ClipboardEntry[]): number {
  let count = 0;
  for (const entry of entries) {
    if (!entry.pinned) count += 1;
  }
  return count;
}

const PREVIEW_SCREENSHOT_SVG_DATA_URL =
  'data:image/svg+xml;charset=utf-8,' +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="176" viewBox="0 0 320 176">
      <rect width="320" height="176" fill="#0e0e11"/>
      <rect x="0" y="0" width="76" height="176" fill="#121216"/>
      <line x1="76" y1="0" x2="76" y2="176" stroke="rgba(244,244,246,0.08)"/>
      <rect x="12" y="16" width="52" height="10" rx="3" fill="#282831"/>
      <rect x="12" y="38" width="52" height="20" rx="5" fill="rgba(217,88,38,0.18)"/>
      <rect x="12" y="42" width="2.5" height="12" rx="1.25" fill="#d95826"/>
      <rect x="12" y="66" width="44" height="8" rx="3" fill="#1f1f26"/>
      <rect x="12" y="82" width="38" height="8" rx="3" fill="#1f1f26"/>
      <rect x="92" y="16" width="212" height="22" rx="6" fill="#17171c" stroke="rgba(244,244,246,0.08)"/>
      <rect x="92" y="48" width="100" height="54" rx="8" fill="#17171c" stroke="rgba(244,244,246,0.08)"/>
      <rect x="204" y="48" width="100" height="54" rx="8" fill="#17171c" stroke="rgba(244,244,246,0.08)"/>
      <path d="M102 88 L120 76 L138 80 L156 64 L182 70" fill="none" stroke="#d95826" stroke-width="2" stroke-linecap="round"/>
      <path d="M214 86 L232 72 L252 74 L274 62 L294 68" fill="none" stroke="#2ea06b" stroke-width="2" stroke-linecap="round"/>
      <rect x="92" y="114" width="212" height="46" rx="8" fill="#17171c" stroke="rgba(244,244,246,0.08)"/>
      <rect x="104" y="128" width="128" height="7" rx="3" fill="#282831"/>
      <rect x="104" y="142" width="84" height="6" rx="3" fill="#1f1f26"/>
    </svg>`,
  );

export interface BrowserPreviewClipboardFixture {
  state: ClipboardHudState;
  thumbs: Record<string, string>;
  initialFilter: ClipboardFilterTab;
  initialQuery: string;
}

export function createBrowserPreviewClipboardState(
  search: string,
  nowMs: number = Date.now(),
): BrowserPreviewClipboardFixture {
  const params = new URLSearchParams(search);
  const demo = (params.get('demo') ?? '').trim().toLowerCase();

  const sampleEntries: ClipboardEntry[] = [
    {
      id: 'demo-hex-1',
      tag: 'HEX',
      text: '#d95826',
      preview: '#d95826',
      color: '#d95826',
      pinned: true,
      lineCount: 1,
      charCount: 7,
      kind: 'hex',
      createdAtMs: nowMs - 65_000,
      hasRichFormat: false,
    },
    {
      id: 'demo-code-2',
      tag: 'CODE',
      text: 'pub const CANVAS_OBSIDIAN: &str = "#0e0e11";\npub const ACCENT_TERRACOTTA: &str = "#d95826";',
      preview:
        'pub const CANVAS_OBSIDIAN: &str = "#0e0e11";\npub const ACCENT_TERRACOTTA: &str = "#d95826";',
      color: null,
      pinned: true,
      lineCount: 2,
      charCount: 90,
      kind: 'code',
      createdAtMs: nowMs - 240_000,
      hasRichFormat: true,
    },
    {
      id: 'demo-img-3',
      tag: 'PNG',
      text: 'Скриншот 1920 × 1080 PNG',
      preview: '1920 × 1080 · 284 КБ',
      color: null,
      pinned: false,
      lineCount: 1,
      charCount: 0,
      kind: 'image',
      createdAtMs: nowMs - 420_000,
      hasRichFormat: false,
      imageWidth: 1920,
      imageHeight: 1080,
      imageBytes: 290_816,
      imageHash: 'demo-hash-1920x1080',
    },
    {
      id: 'demo-text-4',
      tag: 'TXT',
      text: 'Синхронизация Профиля темы экосистемы ≤ 150 мс между PrismBar, Kapsula и Screenshotter.',
      preview:
        'Синхронизация Профиля темы экосистемы ≤ 150 мс между PrismBar, Kapsula и Screenshotter.',
      color: null,
      pinned: false,
      lineCount: 1,
      charCount: 87,
      kind: 'text',
      createdAtMs: nowMs - 720_000,
      hasRichFormat: true,
    },
    {
      id: 'demo-url-5',
      tag: 'URL',
      text: 'https://tauri.app/reference/javascript/api/namespacewindow/',
      preview: 'https://tauri.app/reference/javascript/api/namespacewindow/',
      color: null,
      pinned: false,
      lineCount: 1,
      charCount: 59,
      kind: 'url',
      createdAtMs: nowMs - 1_080_000,
      hasRichFormat: false,
    },
    {
      id: 'demo-path-6',
      tag: 'PATH',
      text: 'C:\\Users\\Pavel\\AppData\\Roaming\\ObsidianShell\\theme.json',
      preview: 'C:\\Users\\Pavel\\AppData\\Roaming\\ObsidianShell\\theme.json',
      color: null,
      pinned: false,
      lineCount: 1,
      charCount: 55,
      kind: 'path',
      createdAtMs: nowMs - 1_800_000,
      hasRichFormat: false,
    },
  ];

  const entries = demo === 'empty' || demo === 'paused' ? [] : sampleEntries;
  const paused = demo === 'paused';
  const initialFilter: ClipboardFilterTab =
    demo === 'pinned' ? 'pinned' : demo === 'images' ? 'image' : 'all';
  const initialQuery = demo === 'search-empty' ? 'несуществующий_запрос' : '';

  return {
    state: {
      entries,
      paused,
      stats: {
        entryCount: entries.length,
        pinnedCount: entries.filter((e) => e.pinned).length,
        imageCount: entries.filter((e) => e.kind === 'image').length,
        memoryBytes: entries.reduce((sum, e) => sum + (e.imageBytes ?? e.text.length), 0),
        maxEntries: DEFAULT_CLIPBOARD_SETTINGS.maxEntries,
        maxMemoryBytes: DEFAULT_CLIPBOARD_SETTINGS.maxMemoryMb * 1024 * 1024,
        paused,
        captureImages: true,
      },
      settings: { ...DEFAULT_CLIPBOARD_SETTINGS },
      openSeq: 1,
    },
    thumbs: {
      'demo-img-3': PREVIEW_SCREENSHOT_SVG_DATA_URL,
    },
    initialFilter,
    initialQuery,
  };
}
