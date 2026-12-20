import type { OsdCategory, OsdPayload, OsdPosition, OsdSettings } from './ipc';

export const OSD_STANDARD_WIDTH = 248;
export const OSD_STANDARD_HEIGHT = 48;
export const OSD_MEDIA_WIDTH = 288;
export const OSD_MEDIA_HEIGHT = 56;
export const OSD_GUTTER_PX = 16;

export const OSD_DEFAULT_SETTINGS: OsdSettings = {
  enabled: true,
  volume: true,
  brightness: true,
  layout: true,
  lockKeys: true,
  media: true,
  position: 'bottom-center',
};

export const OSD_POSITION_OPTIONS: ReadonlyArray<{
  id: OsdPosition;
  label: string;
  hint: string;
}> = [
  { id: 'bottom-center', label: 'Внизу по центру', hint: 'Над панелью задач' },
  { id: 'top-center', label: 'Вверху по центру', hint: 'У верхнего края экрана' },
  { id: 'top-right', label: 'Вверху справа', hint: 'Правый верхний угол' },
  { id: 'bottom-right', label: 'Внизу справа', hint: 'Над областью уведомлений' },
];

export type OsdPhase = 'hidden' | 'visible' | 'exiting';

export interface OsdViewState {
  phase: OsdPhase;
  gen: number;
  payload: OsdPayload | null;
}

export const INITIAL_OSD_VIEW_STATE: OsdViewState = {
  phase: 'hidden',
  gen: 0,
  payload: null,
};

export function normalizeOsdPosition(raw?: string | null): OsdPosition {
  const norm = (raw ?? '').trim().toLowerCase();
  if (norm === 'top-center' || norm === 'top-right' || norm === 'bottom-right') {
    return norm;
  }
  return 'bottom-center';
}

export function normalizeOsdSettings(raw?: Partial<OsdSettings> | null): OsdSettings {
  return {
    enabled: raw?.enabled !== false,
    volume: raw?.volume !== false,
    brightness: raw?.brightness !== false,
    layout: raw?.layout !== false,
    lockKeys: raw?.lockKeys !== false,
    media: raw?.media !== false,
    position: normalizeOsdPosition(raw?.position),
  };
}

export function isTopOsdPosition(position?: OsdPosition | null): boolean {
  return position === 'top-center' || position === 'top-right';
}

export function clampOsdLevel(level?: number | null): number {
  if (typeof level !== 'number' || !Number.isFinite(level)) return 0;
  return Math.max(0, Math.min(100, Math.round(level)));
}

/**
 * Computes GPU `scaleX` ratio (`0..=1`) for volume and brightness capsules.
 * Preserves the stored volume level in red (`--danger`) when muted so users see what
 * volume level unmuting will restore (matching DESIGN.md and 04-overlays mockup).
 */
export function clampOsdRatio(level?: number | null): number {
  return clampOsdLevel(level) / 100;
}

/**
 * Transitions the dedicated OSD view into `'visible'` cleanly:
 * - Updates in place when already `'visible'` (rapid volume ticks or late media thumbnail).
 * - Cancels an in-flight `'exiting'` fade or reopens `'hidden'` ONLY when a strictly newer
 *   generation arrives (`nextGen > state.gen`), ignoring stale same-gen `osd-show` events during
 *   `'exiting'` or `'hidden'` as well as strictly older out-of-order payloads (`nextGen < state.gen`).
 */
export function reduceOsdShow(state: OsdViewState, payload: OsdPayload): OsdViewState {
  // Defensive guard: never display a phantom media OSD with an empty/whitespace-only title
  // (e.g., stale or closed background browser SMTC sessions).
  if (payload.category === 'media' && !(payload.label ?? '').trim()) {
    return state;
  }

  const nextGen =
    typeof payload.gen === 'number' && Number.isFinite(payload.gen) && payload.gen >= 0
      ? Math.floor(payload.gen)
      : state.gen;

  if (nextGen > 0 && state.gen > 0) {
    if (nextGen < state.gen) {
      return state;
    }
    if (nextGen === state.gen && state.phase !== 'visible') {
      return state;
    }
  }

  return {
    phase: 'visible',
    gen: nextGen > 0 ? nextGen : state.gen,
    payload: {
      ...payload,
      position: normalizeOsdPosition(payload.position),
      level: payload.level !== undefined && payload.level !== null ? clampOsdLevel(payload.level) : payload.level,
    },
  };
}

/**
 * Starts the exit fade ONLY when `gen` matches the active generation, preventing stale
 * timers from dismissing a newly triggered capsule.
 */
export function reduceOsdHideStart(state: OsdViewState, gen: number): OsdViewState {
  if (state.phase === 'hidden' || state.gen !== gen) {
    return state;
  }
  return {
    ...state,
    phase: 'exiting',
  };
}

/**
 * Completes the hide lifecycle once Rust `SW_HIDE` runs (or on `force_hide`, which advances `gen`
 * to `N + 1`). Ignores only strictly older generations (`gen < state.gen`) and advances `state.gen`
 * so subsequent stale `osd-show` / `osd-hide` events for superseded generations cannot re-open it.
 */
export function reduceOsdHidden(state: OsdViewState, gen?: number): OsdViewState {
  if (gen !== undefined && gen < state.gen) {
    return state;
  }
  return {
    phase: 'hidden',
    gen: Math.max(state.gen, gen ?? state.gen),
    payload: null,
  };
}

export function formatOsdReadout(payload: OsdPayload): string {
  switch (payload.category) {
    case 'volume':
      return payload.muted ? 'Выкл' : `${clampOsdLevel(payload.level)}%`;
    case 'brightness':
      return `${clampOsdLevel(payload.level)}%`;
    case 'layout': {
      const code = (payload.value || payload.label || 'EN').trim().toUpperCase();
      return code || 'EN';
    }
    case 'lock_keys':
      if (payload.value && payload.value.trim()) {
        return payload.value.trim();
      }
      return payload.active ? 'Вкл' : 'Выкл';
    case 'media': {
      const artist = (payload.value ?? '').trim();
      const source = (payload.source ?? '').trim();
      if (artist && source && artist.toLowerCase() !== source.toLowerCase()) {
        return `${artist} · ${source}`;
      }
      return artist || source || '';
    }
  }
}

export function formatOsdAriaLabel(payload: OsdPayload): string {
  switch (payload.category) {
    case 'volume':
      return payload.muted
        ? 'Громкость: звук выключен'
        : `Громкость: ${clampOsdLevel(payload.level)}%`;
    case 'brightness':
      return `Яркость экрана: ${clampOsdLevel(payload.level)}%`;
    case 'layout':
      return `Раскладка клавиатуры: ${formatOsdReadout(payload)}`;
    case 'lock_keys':
      return `${payload.label || 'Клавиша'}: ${formatOsdReadout(payload)}`;
    case 'media': {
      const sub = formatOsdReadout(payload);
      return sub ? `Медиа: ${payload.label} — ${sub}` : `Медиа: ${payload.label}`;
    }
  }
}

export function resolveOsdMotionExitMs(
  motionPreset: string | null | undefined,
  reducedMotion: boolean,
): number {
  if (motionPreset === 'none') return 0;
  if (reducedMotion) return 80;
  if (motionPreset === 'snappy') return 100;
  return 140;
}

const DEMO_MEDIA_COVER_DATA_URI =
  'data:image/svg+xml;utf8,' +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="72" height="72" viewBox="0 0 72 72">' +
      '<rect width="72" height="72" rx="12" fill="#1f1f26"/>' +
      '<rect x="6" y="6" width="60" height="60" rx="9" fill="#17171c" stroke="rgba(244,244,246,0.12)"/>' +
      '<circle cx="36" cy="36" r="16" fill="#d95826" fill-opacity="0.22" stroke="#d95826" stroke-width="2"/>' +
      '<circle cx="36" cy="36" r="5" fill="#f4f4f6"/>' +
      '</svg>',
  );

/**
 * Deterministic browser-preview fixture loader (`?view=osd&demo=...`) covering all 6+ visual states
 * for automated browser verification and SSR tests.
 */
export function createBrowserPreviewOsdPayload(search: string): OsdPayload {
  const params = new URLSearchParams(search);
  const demo = (params.get('demo') ?? 'volume').trim().toLowerCase();
  const position = normalizeOsdPosition(params.get('pos'));

  switch (demo) {
    case 'muted':
      return {
        gen: 1,
        category: 'volume',
        level: 68,
        muted: true,
        label: 'Громкость',
        value: 'Выкл',
        position,
      };
    case 'brightness':
      return {
        gen: 1,
        category: 'brightness',
        level: 85,
        muted: false,
        label: 'Яркость',
        value: '85%',
        position,
      };
    case 'layout':
      return {
        gen: 1,
        category: 'layout',
        muted: false,
        label: 'Раскладка',
        value: 'RU',
        position,
      };
    case 'caps_on':
      return {
        gen: 1,
        category: 'lock_keys',
        muted: false,
        label: 'Caps Lock',
        value: 'Вкл',
        active: true,
        lockKey: 'caps',
        position,
      };
    case 'caps_off':
      return {
        gen: 1,
        category: 'lock_keys',
        muted: false,
        label: 'Caps Lock',
        value: 'Выкл',
        active: false,
        lockKey: 'caps',
        position,
      };
    case 'num_on':
      return {
        gen: 1,
        category: 'lock_keys',
        muted: false,
        label: 'Num Lock',
        value: 'Вкл',
        active: true,
        lockKey: 'num',
        position,
      };
    case 'media':
      return {
        gen: 1,
        category: 'media',
        muted: false,
        label: 'Midnight City (Remastered 2026)',
        value: 'M83',
        active: true,
        source: 'Spotify',
        thumbnail: DEMO_MEDIA_COVER_DATA_URI,
        position,
      };
    case 'media_noart':
      return {
        gen: 1,
        category: 'media',
        muted: false,
        label: 'Ночной эфир · Станция Обсидиан',
        value: 'Яндекс Музыка',
        active: false,
        source: 'Яндекс Музыка',
        thumbnail: null,
        position,
      };
    case 'volume':
    default:
      return {
        gen: 1,
        category: 'volume',
        level: 68,
        muted: false,
        label: 'Громкость',
        value: '68%',
        position,
      };
  }
}

export function isBarOsdCategory(category: OsdCategory): boolean {
  return category === 'volume' || category === 'brightness';
}

export type OsdLayoutFlagId =
  | 'ru'
  | 'us'
  | 'gb'
  | 'ua'
  | 'de'
  | 'fr'
  | 'es'
  | 'pl'
  | 'kz'
  | 'by'
  | 'it'
  | 'tr'
  | 'jp'
  | 'cn'
  | 'kr';

const OSD_LAYOUT_FLAG_MAP: Record<string, OsdLayoutFlagId> = {
  RU: 'ru',
  RUS: 'ru',
  EN: 'us',
  ENG: 'us',
  US: 'us',
  USA: 'us',
  GB: 'gb',
  UK: 'gb',
  GBR: 'gb',
  UA: 'ua',
  UKR: 'ua',
  DE: 'de',
  DEU: 'de',
  GER: 'de',
  FR: 'fr',
  FRA: 'fr',
  FRE: 'fr',
  ES: 'es',
  ESP: 'es',
  SPA: 'es',
  PL: 'pl',
  POL: 'pl',
  KZ: 'kz',
  KK: 'kz',
  KAZ: 'kz',
  BY: 'by',
  BE: 'by',
  BEL: 'by',
  IT: 'it',
  ITA: 'it',
  TR: 'tr',
  TUR: 'tr',
  JP: 'jp',
  JA: 'jp',
  JPN: 'jp',
  CN: 'cn',
  ZH: 'cn',
  CHN: 'cn',
  KR: 'kr',
  KO: 'kr',
  KOR: 'kr',
};

/** Maps a normalized keyboard layout code (`RU`, `EN`/`US`, `GB`/`UK`, etc.) to a crisp vector flag ID, or `null` for unmapped codes. */
export function resolveOsdLayoutFlagId(code: string | null | undefined): OsdLayoutFlagId | null {
  const raw = (code ?? '').trim().toUpperCase();
  if (!raw) return null;
  if (OSD_LAYOUT_FLAG_MAP[raw]) return OSD_LAYOUT_FLAG_MAP[raw];
  const parts = raw.split(/[-_]/).filter(Boolean);
  if (parts.length >= 2) {
    const region = parts[parts.length - 1];
    if (OSD_LAYOUT_FLAG_MAP[region]) return OSD_LAYOUT_FLAG_MAP[region];
    const lang = parts[0];
    if (OSD_LAYOUT_FLAG_MAP[lang]) return OSD_LAYOUT_FLAG_MAP[lang];
  }
  return null;
}
