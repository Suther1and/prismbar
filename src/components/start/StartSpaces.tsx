import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import '../../styles/spaces-v3.css';
import { formatIpcError, getActiveDeviceIndex } from '../../lib/flyoutLogic';
import {
  addFeaturedGame,
  addGameCombo,
  copyClipboardItem,
  deleteClipboardEntry,
  deleteGameCombo,
  dismissMediaSession,
  getAudioPeaks,
  getClipboardPaused,
  hideBatteryDevice,
  iconCache,
  ignoreMediaApp,
  ipc,
  isCacheIconKey,
  isTauri,
  loadGameCover,
  movePinInSpace,
  onEvent,
  openTaskManager,
  pasteClipboardEntry,
  pasteClipboardItem,
  pickGameCoverImage,
  recordFrecency,
  removeFeaturedGame,
  reorderFeaturedGames,
  seekMedia,
  selectMediaSession,
  setClipboardPaused,
  setInputDevice,
  setSessionState,
  setSpaceWidgetLayout,
  updateFeaturedGame,
  type AudioDeviceInfo,
  type AudioState,
  type ClipboardEntry,
  type FeaturedGameItem,
  type HeaderWidgetSide,
  type IndexedApp,
  type MediaState,
  type NetworkSnapshot,
  type PeripheralBattery,
  type PinItem,
  type QuickTogglesState,
  type SpaceConfig,
  type SpaceHeaderWidget,
  type SpaceWidgetId,
  type SteamGame,
  type TelemetryState,
  type TestBarConfig,
  type TileSection,
  type TileSize,
  type TopProcessInfo,
  type WeatherSnapshot,
  type WindowVisibilityEvent,
} from '../../lib/ipc';
import {
  detectPlatform,
  getAvailableSpaceWidgetIds,
  getSupportedSpaceWidgetCatalog,
  type AppPlatform,
} from '../../lib/platform';
import {
  buildGameComboLaunchPayload,
  buildSparklinePath,
  computeGameCardTilt,
  computeInterpolatedMediaSec,
  computePointerReorderRequest,
  EMPTY_TELEMETRY_HISTORY,
  filterClipboardEntries,
  filterVisibleBatteries,
  formatDiskSummary,
  formatGbValue,
  formatHardwareSummaryLine,
  formatKillProcessError,
  formatMediaDuration,
  formatMemoryRatio,
  formatPeripheralSourceLabel,
  formatProcessMetricLine,
  formatStartTemperature,
  getBatteryColor,
  getClipboardKindLabel,
  getFolderShiftLabel,
  getGpuTempStatusPill,
  getHonestShiftBadge,
  getSpaceWidgetPlacement,
  getTelemetryLevelClass,
  getTelemetryStatusPill,
  hasExceededDragThreshold,
  hexColorToRgbString,
  isLowBatteryPercent,
  moveHeaderWidget,
  moveSpaceWidget,
  normalizeSessionVolumeScalar,
  partitionSpaceItemsBySection,
  PROCESS_KILL_ARM_MS,
  pushTelemetryHistory,
  reduceProcessKillClick,
  resolveClipboardKind,
  resolveCustomColorRgb,
  resolveProcessKillPids,
  resolveSpaceHeaderWidgets,
  selectDisplayedGames,
  setHeaderWidgetSide,
  setSpaceWidgetPlacement,
  shouldEnableRightColumnScroll,
  sortGamesByRecency,
  validateGameComboInput,
  type GameLibraryFilter,
  type MovePinInSpaceParams,
  type SpaceWidgetPlacement,
  type TelemetryHistory,
} from '../../lib/startLogic';
import { useAnimatedPresence } from '../../lib/useAnimatedPresence';
import { useReducedMotion } from '../../lib/useReducedMotion';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  ChargingBoltIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CloseWindowIcon,
  CopyIcon,
  DiskIcon,
  DropletIcon,
  EditIcon,
  ExternalArrowIcon,
  EyeOffIcon,
  FallbackAppIcon,
  FolderSvg,
  KillIcon,
  MicIcon,
  MusicNoteIcon,
  NextTrackIcon,
  PauseIcon,
  PeripheralDeviceIcon,
  PinIcon,
  PlaySmallIcon,
  PlayTriangleIcon,
  PlusIcon,
  PrevTrackIcon,
  RefreshIcon,
  renderCustomTileIcon,
  SearchIcon,
  SlidersIcon,
  TrashIcon,
  VolIcon,
  WeatherConditionIcon,
  WindIcon,
  XIcon10,
} from '../Icons';
import { ObsidianSlider } from '../ObsidianSlider';
import {
  UnifiedContextMenu,
  type UnifiedContextEntry,
} from '../UnifiedContextMenu';
import {
  NetworkWidgetCard,
  NotesWidgetCard,
  QuickTogglesWidgetCard,
  TimerWidgetCard,
} from './NewWidgetCards';
import { SpotCard, trackTilePointer, type SpotCardProps } from './SpotCard';

type BentoSpotCardProps = SpotCardProps & { bentoIndex?: number };
const BentoSpotCard = SpotCard as React.ComponentType<BentoSpotCardProps>;

interface ActivePointerDrag {
  spaceKey: string;
  fromIdx: number;
  fromId: string;
  fromSection: TileSection | null;
  overIdx: number | null;
  overId: string | null;
  overSection: TileSection | null;
  label: string;
}

interface LivePeaksState {
  masterPeak: number;
  micPeak: number;
  sessionPeaks: Record<string, number>;
}

interface ComboDraftStep {
  id: string;
  label: string;
  target: string;
}

// Bounded cache of sampled ambient RGB triplets keyed by album art data URI
const ambientRgbCache = new Map<string, string>();
const AMBIENT_CACHE_MAX = 24;

function sampleAmbientRgbFromDataUrl(dataUrl: string): Promise<string | null> {
  if (!dataUrl || typeof document === 'undefined' || typeof Image === 'undefined') {
    return Promise.resolve(null);
  }
  const cached = ambientRgbCache.get(dataUrl);
  if (cached) {
    return Promise.resolve(cached);
  }

  return new Promise((resolve) => {
    try {
      const img = new Image();
      img.onload = () => {
        try {
          const size = 16;
          const canvas = document.createElement('canvas');
          canvas.width = size;
          canvas.height = size;
          const ctx = canvas.getContext('2d', { willReadFrequently: true });
          if (!ctx) {
            resolve(null);
            return;
          }
          ctx.drawImage(img, 0, 0, size, size);
          const { data } = ctx.getImageData(0, 0, size, size);

          let sumR = 0;
          let sumG = 0;
          let sumB = 0;
          let weightSum = 0;

          for (let i = 0; i < data.length; i += 4) {
            const a = data[i + 3];
            if (a < 96) continue;
            const r = data[i];
            const g = data[i + 1];
            const b = data[i + 2];
            const max = Math.max(r, g, b);
            const min = Math.min(r, g, b);
            const chroma = max - min;
            const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if (lum < 22 || lum > 242) continue;
            const w = 1 + (chroma / 255) * 3.5;
            sumR += r * w;
            sumG += g * w;
            sumB += b * w;
            weightSum += w;
          }

          if (weightSum <= 0) {
            resolve(null);
            return;
          }

          let r = Math.round(sumR / weightSum);
          let g = Math.round(sumG / weightSum);
          let b = Math.round(sumB / weightSum);

          const avgLum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
          if (avgLum > 1 && avgLum < 96) {
            const boost = Math.min(2.2, 96 / avgLum);
            r = Math.min(235, Math.round(r * boost));
            g = Math.min(235, Math.round(g * boost));
            b = Math.min(235, Math.round(b * boost));
          }

          const triplet = `${r}, ${g}, ${b}`;
          if (ambientRgbCache.size >= AMBIENT_CACHE_MAX) {
            const oldest = ambientRgbCache.keys().next().value;
            if (oldest !== undefined) ambientRgbCache.delete(oldest);
          }
          ambientRgbCache.set(dataUrl, triplet);
          resolve(triplet);
        } catch {
          resolve(null);
        }
      };
      img.onerror = () => resolve(null);
      img.src = dataUrl;
    } catch {
      resolve(null);
    }
  });
}

function isActivateKey(e: React.KeyboardEvent): boolean {
  return e.key === 'Enter' || e.key === ' ';
}

function blurFocusedSlider(): void {
  if (typeof document === 'undefined') return;
  const active = document.activeElement;
  if (active instanceof HTMLElement && active.matches('[role="slider"], .obs-slider')) {
    active.blur();
  }
}

function normalizeMediaIgnoreAppId(raw: string | null | undefined): string {
  return (raw ?? '').trim().replace(/#\d+$/, '');
}

function resolveMediaSourceAppId(media: MediaState | null | undefined): string {
  return normalizeMediaIgnoreAppId(media?.sourceAppId || media?.activeSessionId);
}

function toSafeCssImageUri(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith('data:image/')) return null;
  if (/["\\\r\n]/.test(trimmed)) return null;
  return trimmed;
}

export interface StartSpacesProps {
  space: string;
  activeSpace: SpaceConfig;
  config: TestBarConfig | null;
  games: SteamGame[];
  audio: AudioState | null;
  media: MediaState | null;
  telem: TelemetryState | null;
  clips: ClipboardEntry[];
  periphs: PeripheralBattery[];
  periphsRefreshing?: boolean;
  weather: WeatherSnapshot | null;
  weatherRefreshing?: boolean;
  network?: NetworkSnapshot | null;
  quickToggles?: QuickTogglesState | null;
  editMode: boolean;
  shiftHeld: boolean;
  searchOpen?: boolean;
  widgetBuilderOpen: boolean;
  isRunning: (item: PinItem) => boolean;
  resolveIconForPin: (item: PinItem) => string | null;
  onLaunchPin: (item: PinItem) => void;
  onOpenFolder: (path: string) => void;
  onOpenFolderInStart?: (path: string) => void;
  onOpenFolderInExplorer: (path: string) => void;
  onOpenDrawer: () => void;
  onOpenTileContext: (e: React.MouseEvent, item: PinItem, spaceKey: string) => void;
  onSetAudio: (audio: AudioState, fromServer?: boolean) => void;
  onSetMedia: (media: MediaState) => void;
  onSetTelem: (telem: TelemetryState) => void;
  onSetClips: (clips: ClipboardEntry[]) => void;
  onSetNetwork?: (network: NetworkSnapshot) => void;
  onSetQuickToggles?: (toggles: QuickTogglesState) => void;
  onRefreshWeather: () => Promise<void>;
  onRefreshPeriphs: () => Promise<void>;
  onToggleWidgetBuilder: (open: boolean) => void;
  onSetSpaceWidgets: (spaceId: string, widgets: SpaceWidgetId[]) => Promise<void>;
  onSetSpaceWidgetLayout?: (
    spaceId: string,
    widgets: SpaceWidgetId[],
    headerWidgets: SpaceHeaderWidget[],
  ) => Promise<void>;
  onShowToast: (msg: string) => void;
  startVisible?: boolean;
  startAnimSettled?: boolean;
  onAudioDragStateChange?: (sliderKey: string, dragging: boolean) => void;
  spaceDir?: number;
  rapidSwitch?: boolean;
  iconMap?: Record<string, string>;
  apps?: IndexedApp[];
  onResolveIconKeys?: (keys: string[]) => void;
  onSetConfig?: (config: TestBarConfig) => void;
  onOptimisticReorder?: (spaceKey: string, fromIdx: number, toIdx: number) => void;
  onOptimisticMovePin?: (params: MovePinInSpaceParams) => void;
  onHideBatteryDevice?: (id: string) => void;
  onEditPin?: (item: PinItem, spaceKey: string) => void;
  platform?: AppPlatform;
}

export interface StandaloneWidgetCardProps {
  widgetId: SpaceWidgetId;
  bentoIndex?: number;
  mode?: 'card' | 'popover';
  platform?: AppPlatform;
  spaceId?: string;
  activeSpace?: SpaceConfig;
  config?: TestBarConfig | null;
  games?: SteamGame[];
  apps?: IndexedApp[];
  audio?: AudioState | null;
  media?: MediaState | null;
  telem?: TelemetryState | null;
  clips?: ClipboardEntry[];
  periphs?: PeripheralBattery[];
  periphsRefreshing?: boolean;
  weather?: WeatherSnapshot | null;
  weatherRefreshing?: boolean;
  network?: NetworkSnapshot | null;
  quickToggles?: QuickTogglesState | null;
  startVisible?: boolean;
  startAnimSettled?: boolean;
  iconMap?: Record<string, string>;
  onSetAudio?: (audio: AudioState, fromServer?: boolean) => void;
  onSetMedia?: (media: MediaState) => void;
  onSetTelem?: (telem: TelemetryState) => void;
  onSetClips?: (clips: ClipboardEntry[]) => void;
  onSetNetwork?: (network: NetworkSnapshot) => void;
  onSetQuickToggles?: (toggles: QuickTogglesState) => void;
  onRefreshWeather?: () => Promise<void>;
  onRefreshPeriphs?: () => Promise<void>;
  onResolveIconKeys?: (keys: string[]) => void;
  onSetConfig?: (config: TestBarConfig) => void;
  onAudioDragStateChange?: (sliderKey: string, dragging: boolean) => void;
  onHideBatteryDevice?: (id: string) => void;
  onShowToast?: (msg: string) => void;
  onLaunchPin?: (item: PinItem) => void;
  onOpenTileContext?: (e: React.MouseEvent, item: PinItem, spaceKey: string) => void;
}

interface UseSpaceWidgetCardsParams {
  platform?: AppPlatform;
  space: string;
  config: TestBarConfig | null;
  games: SteamGame[];
  apps: IndexedApp[];
  audio: AudioState | null;
  media: MediaState | null;
  telem: TelemetryState | null;
  clips: ClipboardEntry[];
  periphs: PeripheralBattery[];
  periphsRefreshing: boolean;
  weather: WeatherSnapshot | null;
  weatherRefreshing: boolean;
  network: NetworkSnapshot | null;
  quickToggles: QuickTogglesState | null;
  spaceWidgets: SpaceWidgetId[];
  isGamesLayout: boolean;
  editMode: boolean;
  startVisible: boolean;
  startAnimSettled: boolean;
  iconMap?: Record<string, string>;
  onSetAudio: (audio: AudioState, fromServer?: boolean) => void;
  onSetMedia: (media: MediaState) => void;
  onSetTelem: (telem: TelemetryState) => void;
  onSetClips: (clips: ClipboardEntry[]) => void;
  onSetNetwork?: (network: NetworkSnapshot) => void;
  onSetQuickToggles?: (toggles: QuickTogglesState) => void;
  onRefreshWeather: () => Promise<void>;
  onRefreshPeriphs: () => Promise<void>;
  onResolveIconKeys?: (keys: string[]) => void;
  onSetConfig?: (config: TestBarConfig) => void;
  onAudioDragStateChange?: (sliderKey: string, dragging: boolean) => void;
  onHideBatteryDevice?: (id: string) => void;
  onShowToast: (msg: string) => void;
  onLaunchPin: (item: PinItem) => void;
  onOpenTileContext: (e: React.MouseEvent, item: PinItem, spaceKey: string) => void;
  getDragClasses: (spaceKey: string, idx: number, itemId?: string) => string;
  makeDragProps: (
    spaceKey: string,
    idx: number,
    itemId: string,
    section: TileSection | null,
    label: string,
  ) => React.HTMLAttributes<HTMLElement>;
  suppressClickUntilRef: React.MutableRefObject<number>;
}

function useSpaceWidgetCards({
  platform,
  space,
  config,
  games,
  apps,
  audio,
  media,
  telem,
  clips,
  periphs,
  periphsRefreshing,
  weather,
  weatherRefreshing,
  network,
  quickToggles,
  spaceWidgets,
  isGamesLayout,
  editMode,
  startVisible,
  startAnimSettled,
  iconMap,
  onSetAudio,
  onSetMedia,
  onSetTelem,
  onSetClips,
  onSetNetwork,
  onSetQuickToggles,
  onRefreshWeather,
  onRefreshPeriphs,
  onResolveIconKeys,
  onSetConfig,
  onAudioDragStateChange,
  onHideBatteryDevice,
  onShowToast,
  onLaunchPin,
  onOpenTileContext,
  getDragClasses,
  makeDragProps,
  suppressClickUntilRef,
}: UseSpaceWidgetCardsParams) {
  const effectivePlatform = platform ?? detectPlatform();
  const isMac = effectivePlatform === 'macos';
  const [copiedClipId, setCopiedClipId] = useState<string | null>(null);
  const [killError, setKillError] = useState<{ space: string; message: string } | null>(null);

  // Safe 2-click armed process kill & combo delete
  const [armedKillKey, setArmedKillKey] = useState<string | null>(null);
  const armedKillTimerRef = useRef<number | null>(null);
  const [armedComboDeleteId, setArmedComboDeleteId] = useState<string | null>(null);
  const armedComboTimerRef = useRef<number | null>(null);

  // Audio switcher overflow, initial no-anim gate, drag coalescing & live WASAPI peaks
  const [devOverflowOpen, setDevOverflowOpen] = useState(false);
  const devDropdownPresence = useAnimatedPresence(devOverflowOpen, 110);
  const devRowRef = useRef<HTMLDivElement>(null);
  const [segReady, setSegReady] = useState(false);
  const [sliderAnimReady, setSliderAnimReady] = useState(false);
  const [peaks, setPeaks] = useState<LivePeaksState | null>(null);
  const draggingAudioKeysRef = useRef<Set<string>>(new Set());
  const audioReqSeqRef = useRef<Map<string, number>>(new Map());
  const audioThrottleTimersRef = useRef<Map<string, number>>(new Map());
  const audioPendingSendRef = useRef<Map<string, () => void>>(new Map());

  const clearPendingAudioThrottle = useCallback((key?: string) => {
    if (key !== undefined) {
      const existing = audioThrottleTimersRef.current.get(key);
      if (existing !== undefined) {
        window.clearTimeout(existing);
        audioThrottleTimersRef.current.delete(key);
      }
      audioPendingSendRef.current.delete(key);
      return;
    }
    audioThrottleTimersRef.current.forEach((id) => window.clearTimeout(id));
    audioThrottleTimersRef.current.clear();
    audioPendingSendRef.current.clear();
    draggingAudioKeysRef.current.clear();
  }, []);

  // Album-art ambient RGB & smooth 500ms media timeline interpolation
  const [mediaAmbientRgb, setMediaAmbientRgb] = useState<string | null>(null);
  const [mediaNowMs, setMediaNowMs] = useState<number>(() => Date.now());
  const [scrubOverrideSec, setScrubOverrideSec] = useState<number | null>(null);
  const [mediaCtx, setMediaCtx] = useState<{
    x: number;
    y: number;
    sessionId: string;
    appId: string;
    label: string;
  } | null>(null);
  const lastMediaCtxRef = useRef<{
    x: number;
    y: number;
    sessionId: string;
    appId: string;
    label: string;
  } | null>(null);
  if (mediaCtx) lastMediaCtxRef.current = mediaCtx;
  const mediaCtxPresence = useAnimatedPresence(Boolean(mediaCtx), 105);

  // Lossless Clipboard Vault search & pause capture state
  const [clipSearchOpen, setClipSearchOpen] = useState(false);
  const [clipQuery, setClipQuery] = useState('');
  const [clipPaused, setClipPaused] = useState(false);
  const clipSearchRef = useRef<HTMLInputElement>(null);

  // Telemetry 60s rolling sparkline ring buffer
  const [telemHistory, setTelemHistory] = useState<TelemetryHistory>(EMPTY_TELEMETRY_HISTORY);
  const requestedIconsRef = useRef<Set<string>>(new Set());

  // Inline Game Combo builder sheet
  const [comboBuilderOpen, setComboBuilderOpen] = useState(false);
  const comboBuilderPresence = useAnimatedPresence(comboBuilderOpen, 105);
  const [comboName, setComboName] = useState('');
  const [comboSteps, setComboSteps] = useState<ComboDraftStep[]>([]);
  const [comboPickKey, setComboPickKey] = useState('');
  const [comboCustomTarget, setComboCustomTarget] = useState('');
  const [comboError, setComboError] = useState<string | null>(null);
  const [comboSaving, setComboSaving] = useState(false);

  const hasAudioWidget = spaceWidgets.includes('audio_mixer');
  const hasAudioDevices = (audio?.devices.length ?? 0) > 0;
  const hasAudioHydrated = audio !== null;
  const weatherUnits: 'c' | 'f' = config?.taskbarWidgets?.weatherUnits === 'f' ? 'f' : 'c';

  // Reset widget-local transient states on space switch or hide
  useEffect(() => {
    setKillError(null);
    setArmedKillKey(null);
    setArmedComboDeleteId(null);
    setDevOverflowOpen(false);
    setComboBuilderOpen(false);
    setMediaCtx(null);
    clearPendingAudioThrottle();
    if (!startVisible) {
      blurFocusedSlider();
    }
  }, [space, startVisible, clearPendingAudioThrottle]);

  // Also blur any focused slider & drop pending throttled audio writes when Start hides via window-visibility
  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    void onEvent<WindowVisibilityEvent>('window-visibility', (payload) => {
      if (!active) return;
      if ((!payload?.label || payload.label === 'start') && !payload?.visible) {
        blurFocusedSlider();
        clearPendingAudioThrottle();
        setMediaCtx(null);
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisten = fn;
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [clearPendingAudioThrottle]);

  useEffect(() => {
    if (!media?.hasSession) {
      setMediaCtx(null);
    }
  }, [media?.hasSession]);

  // Suppress segmented-pill & slider mount/hydration glide on space switch, Start open, or first audio hydration
  useEffect(() => {
    setSegReady(false);
    setSliderAnimReady(false);
    if (!startVisible || !startAnimSettled || (!isMac && !hasAudioHydrated)) {
      return;
    }
    let raf2 = 0;
    const raf1 =
      typeof requestAnimationFrame === 'function'
        ? requestAnimationFrame(() => {
            raf2 = requestAnimationFrame(() => {
              setSegReady(true);
              setSliderAnimReady(true);
            });
          })
        : null;
    if (raf1 === null) {
      setSegReady(true);
      setSliderAnimReady(true);
    }
    return () => {
      if (raf1 !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(raf1);
      }
      if (raf2 && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(raf2);
      }
    };
  }, [space, startVisible, startAnimSettled, hasAudioDevices, hasAudioHydrated, hasAudioWidget]);

  // Cleanup arming & audio throttle timers on unmount
  useEffect(() => {
    return () => {
      if (armedKillTimerRef.current !== null) window.clearTimeout(armedKillTimerRef.current);
      if (armedComboTimerRef.current !== null) window.clearTimeout(armedComboTimerRef.current);
      clearPendingAudioThrottle();
    };
  }, [clearPendingAudioThrottle]);

  // Dismiss audio output dropdown on outside pointerdown (Escape handled by UnifiedContextMenu)
  useEffect(() => {
    if (!devOverflowOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (devRowRef.current && !devRowRef.current.contains(e.target as Node)) {
        setDevOverflowOpen(false);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
    };
  }, [devOverflowOpen]);

  // Dismiss inline combo builder on Escape
  useEffect(() => {
    if (!comboBuilderOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setComboBuilderOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [comboBuilderOpen]);

  // Sync clipboard pause state when visible (stays synced with Win+V Clipboard HUD)
  useEffect(() => {
    if (!startVisible) return;
    let active = true;
    let unlistenPaused: (() => void) | null = null;
    getClipboardPaused()
      .then((paused) => {
        if (active) setClipPaused(Boolean(paused));
      })
      .catch(() => {});
    if (isTauri()) {
      void onEvent<boolean>('clipboard-paused-updated', (next) => {
        if (active && typeof next === 'boolean') {
          setClipPaused(next);
        }
      }).then((fn) => {
        if (!active) fn();
        else unlistenPaused = fn;
      });
    }
    return () => {
      active = false;
      if (unlistenPaused) unlistenPaused();
    };
  }, [startVisible]);

  // Append telemetry sample to 60s rolling history ONLY while Start is visible
  useEffect(() => {
    if (!telem || !startVisible) return;
    setTelemHistory((prev) =>
      pushTelemetryHistory(prev, {
        cpuPct: telem.cpuPct,
        ramPct: telem.ramPct,
        gpuPct: telem.gpuPct,
        vramPct: telem.vramPct,
        gpuAvailable: telem.gpuAvailable,
      }),
    );
  }, [telem, startVisible]);

  // Sample tasteful ambient RGB from album art thumbnail (cached per data URI)
  useEffect(() => {
    const thumb = media?.thumbnail ?? null;
    if (!media?.hasSession || !thumb) {
      setMediaAmbientRgb(null);
      return;
    }
    let cancelled = false;
    sampleAmbientRgbFromDataUrl(thumb).then((rgb) => {
      if (!cancelled) setMediaAmbientRgb(rgb);
    });
    return () => {
      cancelled = true;
    };
  }, [media?.hasSession, media?.thumbnail]);

  // Smooth 500ms media timeline interpolation ONLY while visible & playing
  useEffect(() => {
    setMediaNowMs(Date.now());
    setScrubOverrideSec(null);
    if (!startVisible || !media?.hasSession || !media?.isPlaying) return;
    const id = window.setInterval(() => setMediaNowMs(Date.now()), 500);
    return () => window.clearInterval(id);
  }, [startVisible, media?.hasSession, media?.isPlaying, media?.positionSec, media?.lastUpdatedMs]);

  // Visibility-gated 140ms live WASAPI peak poller (only when audio_mixer widget is active)
  const needsAudioPeaks = Boolean(!isMac && startVisible && startAnimSettled && hasAudioWidget);

  useEffect(() => {
    if (!needsAudioPeaks) {
      setPeaks(null);
      return;
    }
    let cancelled = false;
    let inFlight = false;

    const poll = () => {
      if (inFlight || cancelled) return;
      inFlight = true;
      getAudioPeaks()
        .then((snap) => {
          if (cancelled || !snap) return;
          const map: Record<string, number> = {};
          for (const [id, peak] of snap.sessionPeaks ?? []) {
            map[id] = peak;
          }
          setPeaks({
            masterPeak: snap.masterPeak ?? 0,
            micPeak: snap.micPeak ?? 0,
            sessionPeaks: map,
          });
        })
        .catch(() => {})
        .finally(() => {
          inFlight = false;
        });
    };

    poll();
    const timer = window.setInterval(poll, 140);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [needsAudioPeaks]);

  // Hydrate missing audio session & process icon keys via shared Rust IconCache
  useEffect(() => {
    if (!onResolveIconKeys) return;
    const missing: string[] = [];
    const seen = new Set<string>();

    const checkKey = (key: string | null | undefined) => {
      if (!isCacheIconKey(key) || seen.has(key) || requestedIconsRef.current.has(key)) return;
      if (iconMap?.[key] || iconCache.get(key)) return;
      seen.add(key);
      requestedIconsRef.current.add(key);
      missing.push(key);
    };

    (audio?.sessions ?? []).forEach((s) => checkKey(s.iconKey));
    (telem?.topProcesses ?? []).forEach((p) => checkKey(p.iconKey));
    (telem?.gpuProcesses ?? []).forEach((p) => checkKey(p.iconKey));

    if (missing.length > 0) {
      onResolveIconKeys(missing);
    }
  }, [audio?.sessions, telem?.topProcesses, telem?.gpuProcesses, iconMap, onResolveIconKeys]);

  const studioProcesses = useMemo(
    () =>
      telem?.gpuProcesses && telem.gpuProcesses.length > 0
        ? telem.gpuProcesses
        : (telem?.topProcesses ?? []),
    [telem?.gpuProcesses, telem?.topProcesses],
  );
  const filteredClips = useMemo(
    () => filterClipboardEntries(clips, clipQuery),
    [clips, clipQuery],
  );

  // Combo picker catalog (installed apps + games)
  const comboPickerOptions = useMemo(() => {
    const opts: Array<{ key: string; label: string; target: string }> = [];
    const seen = new Set<string>();
    for (const g of games) {
      const t = g.target.trim();
      if (!t || seen.has(t.toLowerCase())) continue;
      seen.add(t.toLowerCase());
      opts.push({ key: `game:${g.appId}`, label: `${g.name} (${g.launcher || 'Игра'})`, target: t });
    }
    for (const a of apps) {
      const t = a.target.trim();
      if (!t || seen.has(t.toLowerCase())) continue;
      seen.add(t.toLowerCase());
      opts.push({ key: `app:${a.id}`, label: a.name, target: t });
    }
    return opts;
  }, [apps, games]);

  const resolveIconKeyUri = useCallback(
    (iconKey: string | null | undefined, fallbackData?: string | null): string | null => {
      if (isCacheIconKey(iconKey)) {
        const hit = iconMap?.[iconKey] || iconCache.get(iconKey);
        if (hit) return hit;
      }
      return fallbackData || null;
    },
    [iconMap],
  );

  const handleKillProcessClick = (proc: TopProcessInfo, targetSpace: string) => {
    const procKey = `${targetSpace}:${proc.name}:${proc.pid}`;
    const res = reduceProcessKillClick(armedKillKey, procKey);
    if (armedKillTimerRef.current !== null) {
      window.clearTimeout(armedKillTimerRef.current);
      armedKillTimerRef.current = null;
    }

    if (!res.execute) {
      setArmedKillKey(res.nextArmedKey);
      armedKillTimerRef.current = window.setTimeout(() => {
        armedKillTimerRef.current = null;
        setArmedKillKey(null);
      }, PROCESS_KILL_ARM_MS);
      return;
    }

    setArmedKillKey(null);
    const pids = resolveProcessKillPids(proc);
    setKillError(null);
    ipc('kill_process_group', { pids })
      .then(() => {
        onShowToast(`Завершено: ${proc.name}`);
        return ipc<TelemetryState>('get_telemetry').then(onSetTelem);
      })
      .catch((err) => {
        const message = formatKillProcessError(proc.name, err);
        setKillError({ space: targetSpace, message });
        onShowToast(message);
      });
  };

  const handleDeleteComboClick = (combo: PinItem) => {
    if (armedComboTimerRef.current !== null) {
      window.clearTimeout(armedComboTimerRef.current);
      armedComboTimerRef.current = null;
    }
    if (armedComboDeleteId !== combo.id) {
      setArmedComboDeleteId(combo.id);
      armedComboTimerRef.current = window.setTimeout(() => {
        armedComboTimerRef.current = null;
        setArmedComboDeleteId(null);
      }, PROCESS_KILL_ARM_MS);
      return;
    }
    setArmedComboDeleteId(null);
    deleteGameCombo(combo.id)
      .then((updated) => {
        onSetConfig?.(updated);
        onShowToast(`Удалено: ${combo.title}`);
      })
      .catch(() => onShowToast('Не удалось удалить связку'));
  };

  const handleSaveCombo = async () => {
    if (comboSaving) return;
    const check = validateGameComboInput(
      comboName,
      comboSteps.map((s) => s.target),
    );
    if (!check.ok) {
      setComboError(check.error);
      return;
    }
    setComboSaving(true);
    setComboError(null);
    const subtitle = comboSteps.map((s) => s.label).slice(0, 3).join(' + ');
    try {
      const updated = await addGameCombo({
        name: check.name,
        subtitle,
        accent: '242,110,132',
        steps: check.steps,
      });
      onSetConfig?.(updated);
      setComboName('');
      setComboSteps([]);
      setComboPickKey('');
      setComboCustomTarget('');
      setComboBuilderOpen(false);
      onShowToast(`Связка создана: ${check.name}`);
    } catch (err) {
      setComboError(typeof err === 'string' && err.trim() ? err : 'Не удалось сохранить связку');
    } finally {
      setComboSaving(false);
    }
  };





  const renderAudioDeviceBar = () => {
    if (!audio) return null;
    const allDevices = audio.devices ?? [];
    if (allDevices.length === 0) return null;

    let visibleDevs: AudioDeviceInfo[] = allDevices.slice(0, 3);
    const fullDefaultIdx = allDevices.findIndex((d) => d.isDefault);
    if (fullDefaultIdx >= 3) {
      visibleDevs = [allDevices[0], allDevices[1], allDevices[fullDefaultIdx]];
    }
    const activeIdx = getActiveDeviceIndex(visibleDevs);
    const hasOverflow = allDevices.length > 3;

    const switchOutput = (deviceId: string) => {
      ipc<AudioState>('set_audio_device', { deviceId })
        .then((next) => {
          onSetAudio(next);
          setDevOverflowOpen(false);
        })
        .catch((err) => {
          onShowToast(
            typeof err === 'string' && err.trim()
              ? err
              : 'Не удалось переключить вывод звука',
          );
        });
    };

    return (
      <div
        ref={devRowRef}
        className="qs-dev-row"
        style={devDropdownPresence.mounted ? { zIndex: 35 } : undefined}
      >
        <div
          className="seg-bar sliding"
          style={
            {
              gridTemplateColumns: `repeat(${visibleDevs.length}, 1fr)`,
              ['--seg-count' as string]: visibleDevs.length,
              ['--seg-idx' as string]: activeIdx,
            } as React.CSSProperties
          }
        >
          <span className={`seg-indicator ${segReady ? '' : 'no-anim'}`} aria-hidden="true" />
          {visibleDevs.map((d, idx) => (
            <button
              key={d.id || `dev-${d.name}-${idx}`}
              type="button"
              className={`seg-opt ${d.isDefault ? 'active' : ''}`}
              title={d.name}
              onClick={() => switchOutput(d.id)}
            >
              {d.shortName}
            </button>
          ))}
        </div>

        {hasOverflow && (
          <button
            type="button"
            className={`qs-dev-more-btn ${devOverflowOpen ? 'open' : ''}`}
            title={`Все устройства вывода (${allDevices.length})`}
            aria-label="Все устройства вывода"
            aria-expanded={devOverflowOpen}
            onClick={() => setDevOverflowOpen((v) => !v)}
          >
            <ChevronDownIcon className="ic12" />
          </button>
        )}

        {hasOverflow && devDropdownPresence.mounted && (
          <UnifiedContextMenu
            mode="floating"
            phase={devDropdownPresence.phase}
            keyboardEnabled={devOverflowOpen}
            slidingTrack
            className="qs-dev-dropdown"
            ariaLabel="Устройства вывода звука"
            resetKey={`start-dev-${allDevices.length}`}
            initialFocusId={allDevices.find((d) => d.isDefault)?.id ?? allDevices[0]?.id ?? null}
            onClose={() => setDevOverflowOpen(false)}
            onClick={(e) => e.stopPropagation()}
            entries={allDevices.map<UnifiedContextEntry>((d, idx) => ({
              kind: 'item',
              id: d.id || `all-dev-${d.name}-${idx}`,
              label: d.name,
              title: d.name,
              active: d.isDefault,
              checked: d.isDefault,
              icon: d.isDefault ? <CheckIcon size={13} /> : <VolIcon className="ic14" />,
              onSelect: () => {
                if (!devOverflowOpen) return;
                switchOutput(d.id);
              },
            }))}
          />
        )}
      </div>
    );
  };

  const renderMicToggleRow = (marginBottom = 0) => {
    const micMuted = audio?.micMuted ?? false;
    const liveMicPeak = micMuted || !peaks ? 0 : Math.max(0, Math.min(1, peaks.micPeak));
    const inputDevices = audio?.inputDevices ?? [];
    const activeInput = inputDevices.find((d) => d.isDefault);

    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom }}>
        <button
          type="button"
          className={`sys-tgl ${!micMuted ? 'on' : ''}`}
          style={{ width: '100%' }}
          onClick={() =>
            ipc<AudioState>('set_mic_muted', { muted: !micMuted })
              .then(onSetAudio)
              .catch((err) => {
                onShowToast(
                  typeof err === 'string' && err.trim()
                    ? err
                    : 'Не удалось переключить микрофон',
                );
              })
          }
        >
          <MicIcon className="ic16" muted={micMuted} />
          <div style={{ minWidth: 0, flex: 1 }}>
            <div className="sys-tgl-t">Микрофон</div>
            <div className="sys-tgl-s">{micMuted ? 'Выключен' : 'Активен'}</div>
          </div>
          {!micMuted && (
            <div
              className="bat-track"
              style={{ width: 42, height: 4 }}
              aria-hidden="true"
              title="Уровень сигнала микрофона"
            >
              <span
                className="bat-fill"
                style={
                  {
                    width: '100%',
                    background: 'var(--ok)',
                    ['--pct' as string]: liveMicPeak,
                  } as React.CSSProperties
                }
              />
            </div>
          )}
          <span className={`mic-status-dot ${micMuted ? 'muted' : ''}`} aria-hidden="true" />
        </button>

        {inputDevices.length > 1 && (
          <select
            className="qs-input-select"
            aria-label="Устройство ввода"
            value={activeInput?.id ?? inputDevices[0]?.id ?? ''}
            onChange={(e) => {
              setInputDevice(e.target.value)
                .then(onSetAudio)
                .catch(() => onShowToast('Не удалось переключить микрофон'));
            }}
          >
            {inputDevices.map((d, idx) => (
              <option key={d.id || `in-dev-${d.name}-${idx}`} value={d.id}>
                {d.shortName || d.name}
              </option>
            ))}
          </select>
        )}
      </div>
    );
  };

  const scheduleThrottledAudioIpc = (key: string, fn: () => void, flushNow: boolean) => {
    if (flushNow) {
      const existing = audioThrottleTimersRef.current.get(key);
      if (existing !== undefined) {
        window.clearTimeout(existing);
        audioThrottleTimersRef.current.delete(key);
      }
      audioPendingSendRef.current.delete(key);
      fn();
      return;
    }
    audioPendingSendRef.current.set(key, fn);
    if (!audioThrottleTimersRef.current.has(key)) {
      const id = window.setTimeout(() => {
        audioThrottleTimersRef.current.delete(key);
        const pending = audioPendingSendRef.current.get(key);
        audioPendingSendRef.current.delete(key);
        pending?.();
      }, 36);
      audioThrottleTimersRef.current.set(key, id);
    }
  };

  const handleSliderDragToggle = (sliderKey: string, dragging: boolean) => {
    if (dragging) {
      draggingAudioKeysRef.current.add(sliderKey);
    } else {
      draggingAudioKeysRef.current.delete(sliderKey);
      // Cancel any un-flushed 36ms throttle send if the drag aborted without committing
      clearPendingAudioThrottle(sliderKey);
    }
    onAudioDragStateChange?.(sliderKey, dragging);
  };

  const renderAudioMixerCard = (
    bentoIndex: number,
    options: { title: string; showDeviceSwitcher: boolean; showMicToggle: boolean; showSessions: boolean },
  ) => {
    const masterVol = audio?.masterVolume ?? 0;
    const masterMuted = audio?.masterMuted ?? false;
    const liveMasterPeak = masterMuted || !peaks ? 0 : peaks.masterPeak;
    const sessions = audio?.sessions ?? [];

    const updateMaster = (nextVol: number, nextMuted: boolean, commit = false) => {
      const reqSeq = (audioReqSeqRef.current.get('__master__') ?? 0) + 1;
      audioReqSeqRef.current.set('__master__', reqSeq);
      if (audio) {
        onSetAudio({ ...audio, masterVolume: nextVol, masterMuted: nextMuted });
      }
      scheduleThrottledAudioIpc(
        '__master__',
        () => {
          ipc<AudioState>('set_master_volume', { volume: nextVol, muted: nextMuted, showOsd: false })
            .then((nextState) => {
              if (
                audioReqSeqRef.current.get('__master__') === reqSeq &&
                !draggingAudioKeysRef.current.has('__master__')
              ) {
                onSetAudio(nextState, true);
              }
            })
            .catch(() => onShowToast('Не удалось изменить громкость'));
        },
        commit,
      );
    };

    const updateSessionVolume = (
      s: AudioState['sessions'][number],
      nextVol: number,
      commit = false,
    ) => {
      const reqSeq = (audioReqSeqRef.current.get(s.id) ?? 0) + 1;
      audioReqSeqRef.current.set(s.id, reqSeq);
      if (audio) {
        onSetAudio({
          ...audio,
          sessions: audio.sessions.map((item) =>
            item.id === s.id ? { ...item, volume: nextVol, muted: false } : item,
          ),
        });
      }
      scheduleThrottledAudioIpc(
        s.id,
        () => {
          setSessionState({
            appKey: s.id,
            pid: s.pid,
            pids: s.pids,
            volume: normalizeSessionVolumeScalar(nextVol),
            muted: s.muted ? false : undefined,
          })
            .then((nextState) => {
              if (
                audioReqSeqRef.current.get(s.id) === reqSeq &&
                !draggingAudioKeysRef.current.has(s.id)
              ) {
                onSetAudio(nextState, true);
              }
            })
            .catch(() => onShowToast(`Не удалось изменить громкость ${s.name}`));
        },
        commit,
      );
    };

    const toggleSessionMute = (s: AudioState['sessions'][number]) => {
      const nextMuted = !s.muted;
      if (audio) {
        onSetAudio({
          ...audio,
          sessions: audio.sessions.map((item) =>
            item.id === s.id ? { ...item, muted: nextMuted } : item,
          ),
        });
      }
      setSessionState({
        appKey: s.id,
        pid: s.pid,
        pids: s.pids,
        muted: nextMuted,
      })
        .then((nextState) => onSetAudio(nextState, true))
        .catch(() => onShowToast(`Не удалось переключить звук ${s.name}`));
    };

    const audioDropdownActive = Boolean(options.showDeviceSwitcher && devDropdownPresence.mounted);

    return (
      <BentoSpotCard
        bentoIndex={bentoIndex}
        className={`compact-card${audioDropdownActive ? ' has-open-pop' : ''}`}
        style={audioDropdownActive ? { overflow: 'visible', zIndex: 25 } : undefined}
      >
        <div className="sec-row" style={{ marginBottom: 6 }}>
          <span className="sec-title">{options.title}</span>
        </div>

        {options.showDeviceSwitcher && renderAudioDeviceBar()}
        {options.showMicToggle && renderMicToggleRow(options.showSessions ? 6 : 0)}

        {options.showSessions && (
          <>
            <div className={`mix-row qs-master-row ${masterMuted ? 'muted' : ''}`} style={{ marginBottom: 5 }}>
              <button
                type="button"
                className="mix-mute"
                title={masterMuted ? 'Включить общий звук' : 'Выключить общий звук'}
                aria-label={masterMuted ? 'Включить общий звук' : 'Выключить общий звук'}
                onClick={() => {
                  if (!audio) return;
                  updateMaster(audio.masterVolume, !audio.masterMuted, true);
                }}
              >
                <VolIcon muted={masterMuted} level={masterVol} />
              </button>
              <span className="mix-name" style={{ fontWeight: 600 }} title="Общий звук">
                Общий звук
              </span>
              <ObsidianSlider
                value={masterVol}
                muted={masterMuted}
                peak={liveMasterPeak}
                allowWheel={false}
                allowHomeEnd={false}
                noTransition={!sliderAnimReady}
                ariaLabel="Общий звук"
                onDragStateChange={(d) => handleSliderDragToggle('__master__', d)}
                onChange={(next) => updateMaster(next, false, false)}
                onCommit={(next) => updateMaster(next, false, true)}
              />
              <span className="mix-val">{masterMuted ? '0%' : `${masterVol}%`}</span>
            </div>

            <div className="mixer-list mixer-scroll">
              {sessions.length === 0 ? (
                <div className="qs-empty">Нет активных аудиопотоков</div>
              ) : (
                sessions.map((s, idx) => {
                  const iconUri = resolveIconKeyUri(s.iconKey, null);
                  const livePeak = s.muted || !peaks ? 0 : (peaks.sessionPeaks[s.id] ?? 0);
                  const isEmitting = !s.muted && livePeak > 0.02;
                  return (
                    <div
                      key={s.id || `sess-${s.pid ?? idx}-${s.name}-${idx}`}
                      className={`mix-row ${s.muted ? 'muted' : ''} ${isEmitting ? 'active-audio' : ''}`}
                    >
                      <button
                        type="button"
                        className="mix-mute"
                        title={s.muted ? `Включить звук ${s.name}` : `Выключить звук ${s.name}`}
                        aria-label={s.muted ? `Включить звук ${s.name}` : `Выключить звук ${s.name}`}
                        onClick={() => toggleSessionMute(s)}
                      >
                        <VolIcon muted={s.muted} level={s.volume} />
                      </button>
                      {iconUri ? (
                        <img src={iconUri} alt="" className="mix-app-ic" draggable={false} />
                      ) : (
                        <FallbackAppIcon iconKey={s.name} size={16} />
                      )}
                      <span className="mix-name" title={s.name}>{s.name}</span>
                      <ObsidianSlider
                        value={s.volume}
                        muted={s.muted}
                        peak={livePeak}
                        allowWheel={false}
                        allowHomeEnd={false}
                        noTransition={!sliderAnimReady}
                        ariaLabel={`Громкость ${s.name}`}
                        onDragStateChange={(d) => handleSliderDragToggle(s.id, d)}
                        onChange={(next) => updateSessionVolume(s, next, false)}
                        onCommit={(next) => updateSessionVolume(s, next, true)}
                      />
                      <span className="mix-val">{s.muted ? '0%' : `${s.volume}%`}</span>
                    </div>
                  );
                })
              )}
            </div>
          </>
        )}
      </BentoSpotCard>
    );
  };

  const renderMediaCard = (bentoIndex: number) => {
    const hasSession = Boolean(media?.hasSession);
    const isPlaying = Boolean(media?.isPlaying);
    const sessions = media?.sessions ?? [];
    const durationSec = media?.durationSec ?? 0;
    const interpolatedSec = computeInterpolatedMediaSec(media, mediaNowMs);
    const displayedPosSec = scrubOverrideSec !== null ? scrubOverrideSec : interpolatedSec;
    const canSeek = Boolean(hasSession && media?.canSeek && durationSec > 0);
    const progressRatio = durationSec > 0 ? Math.min(1, Math.max(0, displayedPosSec / durationSec)) : 0;

    const activeMediaCtx = mediaCtx ?? lastMediaCtxRef.current;
    const mediaCtxEntries: UnifiedContextEntry[] = activeMediaCtx
      ? [
          {
            kind: 'item',
            id: 'dismiss-media',
            label: 'Закрыть плеер',
            icon: <CloseWindowIcon className="ic14" />,
            dataAction: 'dismiss-media-session',
            onSelect: () => {
              const targetSessionId = activeMediaCtx.sessionId || media?.activeSessionId;
              setMediaCtx(null);
              dismissMediaSession(targetSessionId)
                .then((next) => {
                  onSetMedia(next);
                  setScrubOverrideSec(null);
                })
                .catch((err) => {
                  if (typeof err === 'string' && err.trim()) onShowToast(err);
                });
            },
          },
          ...(activeMediaCtx.appId
            ? [
                { kind: 'separator' as const, id: 'sep-media-source' },
                {
                  kind: 'item' as const,
                  id: 'ignore-media-source',
                  label: 'Скрыть источник',
                  icon: <EyeOffIcon className="ic14" />,
                  danger: true,
                  dataAction: 'ignore-media-app',
                  onSelect: () => {
                    const targetAppId = activeMediaCtx.appId;
                    const targetLabel = activeMediaCtx.label;
                    setMediaCtx(null);
                    ignoreMediaApp(targetAppId)
                      .then(() => {
                        setScrubOverrideSec(null);
                        onShowToast(`Источник «${targetLabel}» скрыт`);
                        return ipc<MediaState>('get_media_state')
                          .then(onSetMedia)
                          .catch(() => {});
                      })
                      .catch((err) => onShowToast(formatIpcError(err)));
                  },
                },
              ]
            : []),
        ]
      : [];

    return (
      <>
      <BentoSpotCard
        bentoIndex={bentoIndex}
        className={`media-card ${hasSession ? 'playing' : 'idle'} ${!isPlaying ? 'paused' : ''}`}
        style={
          hasSession && mediaAmbientRgb
            ? ({ ['--media-ambient-rgb' as string]: mediaAmbientRgb } as React.CSSProperties)
            : undefined
        }
        onContextMenu={(e) => {
          if (!hasSession) return;
          e.preventDefault();
          e.stopPropagation();
          const sessionId = (media?.activeSessionId || '').trim();
          const appId = resolveMediaSourceAppId(media);
          setMediaCtx({
            x: e.clientX,
            y: e.clientY,
            sessionId,
            appId,
            label: media?.source || appId || 'Медиа',
          });
        }}
      >
        {hasSession && sessions.length > 1 && (
          <div className="media-sessions" role="tablist" aria-label="Источники воспроизведения">
            {sessions.map((s, idx) => (
              <button
                key={s.id || `msess-${s.appName}-${idx}`}
                type="button"
                role="tab"
                aria-selected={s.isCurrent}
                className={`media-session-pill ${s.isCurrent ? 'active' : ''}`}
                title={`${s.appName}: ${s.title}`}
                onClick={() => {
                  selectMediaSession(s.id)
                    .then(onSetMedia)
                    .catch(() => onShowToast('Не удалось переключить источник'));
                }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  const sessionId = (s.id || '').trim();
                  const appId = normalizeMediaIgnoreAppId(s.id);
                  setMediaCtx({
                    x: e.clientX,
                    y: e.clientY,
                    sessionId,
                    appId,
                    label: s.appName || appId || 'Медиа',
                  });
                }}
              >
                {s.appName}
              </button>
            ))}
          </div>
        )}

        <div className="media-top" style={hasSession && durationSec <= 0 ? { marginBottom: 0 } : undefined}>
          <div className="album-box">
            {hasSession && media?.thumbnail ? (
              <img src={media.thumbnail} alt="" className="album-art-img" draggable={false} />
            ) : hasSession ? (
              <div className="eq-wave"><i /><i /><i /><i /></div>
            ) : (
              <MusicNoteIcon className="ic18" />
            )}
          </div>
          <div className="media-meta">
            <div className="media-title">{hasSession ? (media?.title || 'Без названия') : 'Ничего не воспроизводится'}</div>
            <div className="media-sub">
              {hasSession
                ? [media?.artist, media?.source].filter(Boolean).join(' · ') || 'Медиапоток'
                : 'Нет активного медиапотока'}
            </div>
          </div>
          <div className="m-ctrls">
            <button
              type="button"
              className="m-btn"
              disabled={!hasSession}
              aria-label="Предыдущий трек"
              onClick={() =>
                ipc<MediaState>('media_action', { action: 'prev' })
                  .then(onSetMedia)
                  .catch((err) => {
                    if (typeof err === 'string' && err.trim()) onShowToast(err);
                  })
              }
            >
              <PrevTrackIcon className="ic14" />
            </button>
            <button
              type="button"
              className="m-btn play qs-play-btn"
              disabled={!hasSession}
              aria-label={isPlaying ? 'Пауза' : 'Воспроизвести'}
              onClick={() =>
                ipc<MediaState>('media_action', { action: 'toggle' })
                  .then(onSetMedia)
                  .catch((err) => {
                    if (typeof err === 'string' && err.trim()) onShowToast(err);
                  })
              }
            >
              {isPlaying ? <PauseIcon className="ic14" /> : <PlaySmallIcon className="ic14" />}
            </button>
            <button
              type="button"
              className="m-btn"
              disabled={!hasSession}
              aria-label="Следующий трек"
              onClick={() =>
                ipc<MediaState>('media_action', { action: 'next' })
                  .then(onSetMedia)
                  .catch((err) => {
                    if (typeof err === 'string' && err.trim()) onShowToast(err);
                  })
              }
            >
              <NextTrackIcon className="ic14" />
            </button>
            {hasSession && (
              <button
                type="button"
                className="m-btn m-dismiss-btn"
                title="Закрыть и остановить плеер"
                aria-label="Закрыть и остановить плеер"
                onClick={() =>
                  dismissMediaSession(media?.activeSessionId)
                    .then((next) => {
                      onSetMedia(next);
                      setScrubOverrideSec(null);
                    })
                    .catch((err) => {
                      if (typeof err === 'string' && err.trim()) onShowToast(err);
                    })
                }
              >
                <CloseWindowIcon className="ic12" />
              </button>
            )}
          </div>
        </div>

        {hasSession && durationSec > 0 && (
          <div className="scrub-wrap">
            <span className="scrub-time">{formatMediaDuration(displayedPosSec)}</span>
            {canSeek ? (
              <ObsidianSlider
                className="media-scrub-slider"
                min={0}
                max={durationSec}
                step={1}
                wheelStep={5}
                allowWheel={false}
                allowHomeEnd={false}
                value={displayedPosSec}
                magneticDetents={[]}
                showCenterNotch={false}
                ariaLabel="Позиция воспроизведения"
                onChange={(sec) => setScrubOverrideSec(sec)}
                onCommit={(sec) => {
                  setScrubOverrideSec(sec);
                  seekMedia(sec)
                    .then((next) => {
                      setScrubOverrideSec(null);
                      onSetMedia(next);
                    })
                    .catch(() => {
                      setScrubOverrideSec(null);
                      onShowToast('Перемотка не поддерживается плеером');
                    });
                }}
              />
            ) : (
              <div className="scrub-bar">
                <div
                  className="scrub-fill"
                  style={{ ['--pct' as string]: progressRatio } as React.CSSProperties}
                />
              </div>
            )}
            <span className="scrub-time">{formatMediaDuration(durationSec)}</span>
          </div>
        )}
      </BentoSpotCard>
      {mediaCtxPresence.mounted && activeMediaCtx && typeof document !== 'undefined'
        ? createPortal(
            <UnifiedContextMenu
              mode="floating"
              phase={mediaCtxPresence.phase}
              resetKey={`start-media:${activeMediaCtx.sessionId || activeMediaCtx.appId || activeMediaCtx.label}`}
              header={activeMediaCtx.label}
              entries={mediaCtxEntries}
              anchorX={activeMediaCtx.x}
              anchorY={activeMediaCtx.y}
              menuWidth={216}
              viewportMargin={12}
              slidingTrack
              closeOnOutsideClick
              keyboardEnabled={Boolean(mediaCtx)}
              style={{ zIndex: 96, width: 216, minWidth: 216 }}
              onClose={() => setMediaCtx(null)}
              onClick={(e) => e.stopPropagation()}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
              }}
            />,
            document.body,
          )
        : null}
      </>
    );
  };

  const renderClipboardCard = (bentoIndex: number) => (
    <BentoSpotCard bentoIndex={bentoIndex} className="clip-card">
      <div className="sec-row" style={{ marginBottom: 6 }}>
        <span className="sec-title">Буфер обмена</span>
        <div className="sec-actions">
          <button
            type="button"
            className="sec-act"
            title="Поиск по буферу обмена"
            aria-label="Поиск по буферу обмена"
            onClick={() => {
              setClipSearchOpen((v) => {
                const next = !v;
                if (next) requestAnimationFrame(() => clipSearchRef.current?.focus());
                else setClipQuery('');
                return next;
              });
            }}
          >
            <SearchIcon className="ic12" />
          </button>
          <button
            type="button"
            className={`clip-pause-btn ${clipPaused ? 'paused' : ''}`}
            title={clipPaused ? 'Возобновить запись буфера' : 'Приостановить запись буфера'}
            aria-pressed={clipPaused}
            onClick={() => {
              const next = !clipPaused;
              setClipPaused(next);
              setClipboardPaused(next)
                .then((confirmed) => {
                  setClipPaused(confirmed);
                  onShowToast(confirmed ? 'Запись буфера на паузе' : 'Запись буфера возобновлена');
                })
                .catch(() => {
                  setClipPaused(!next);
                  onShowToast('Не удалось изменить статус буфера');
                });
            }}
          >
            <PauseIcon size={10} />
            <span>{clipPaused ? 'На паузе' : 'Пауза'}</span>
          </button>
          <button
            type="button"
            className="sec-act"
            onClick={() =>
              ipc<ClipboardEntry[]>('clear_unpinned_clips')
                .then(onSetClips)
                .catch(() => onShowToast('Не удалось очистить буфер'))
            }
          >
            Очистить
          </button>
        </div>
      </div>

      {clipSearchOpen && (
        <div className="clip-toolbar">
          <div className="clip-search-wrap">
            <SearchIcon className="ic12" color="var(--t3)" />
            <input
              ref={clipSearchRef}
              className="clip-search-input"
              placeholder="Фильтр записей буфера…"
              value={clipQuery}
              onChange={(e) => setClipQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  if (clipQuery) setClipQuery('');
                  else setClipSearchOpen(false);
                }
              }}
            />
            {clipQuery && (
              <button
                type="button"
                className="drawer-filter-clear"
                aria-label="Очистить поиск"
                onClick={() => {
                  setClipQuery('');
                  clipSearchRef.current?.focus();
                }}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            )}
          </div>
        </div>
      )}

      <div className="clip-list">
        {filteredClips.length === 0 ? (
          <div className="clip-empty">
            {clipQuery.trim() ? 'Записи по запросу не найдены' : 'Буфер обмена пока пуст'}
          </div>
        ) : (
          filteredClips.map((c, idx) => {
            const kind = resolveClipboardKind(c);
            const hexRgb = kind === 'hex' ? hexColorToRgbString(c.color || c.text) : null;
            const swatchColor = c.color || (kind === 'hex' ? c.text.trim() : null);
            const displayPreview = c.preview || c.text;
            const lines = c.lineCount ?? 1;

            const triggerClipPrimary = (shiftPlainOrCopy: boolean) => {
              if (shiftPlainOrCopy) {
                const copyOp = c.id
                  ? copyClipboardItem(c.id, false)
                  : ipc('copy_to_clipboard', { text: c.text });
                copyOp
                  .then(() => {
                    setCopiedClipId(c.id);
                    onShowToast('Скопировано');
                    window.setTimeout(() => setCopiedClipId((cur) => (cur === c.id ? null : cur)), 900);
                  })
                  .catch(() => onShowToast('Не удалось скопировать'));
                return;
              }
              const pasteOp = c.id
                ? pasteClipboardItem(c.id, false)
                : pasteClipboardEntry(c.text);
              pasteOp
                .then(() => {
                  setCopiedClipId(c.id);
                  window.setTimeout(() => setCopiedClipId((cur) => (cur === c.id ? null : cur)), 700);
                })
                .catch((err) => {
                  onShowToast(formatIpcError(err));
                });
            };

            return (
              <div
                key={c.id || `clip-${idx}`}
                role="button"
                tabIndex={0}
                title={c.text}
                className={`clip-item ${copiedClipId === c.id ? 'copied' : ''}`}
                onClick={(e) => triggerClipPrimary(e.shiftKey)}
                onKeyDown={(e) => {
                  if (e.target === e.currentTarget && isActivateKey(e)) {
                    e.preventDefault();
                    triggerClipPrimary(e.shiftKey);
                  }
                }}
              >
                {swatchColor ? (
                  <span className="clip-swatch" style={{ background: swatchColor }} aria-hidden="true" />
                ) : (
                  <span className={`clip-kind-tag k-${kind}`}>{getClipboardKindLabel(kind)}</span>
                )}
                <span className="clip-txt">{displayPreview}</span>
                {lines > 1 && <span className="clip-lines-meta">{lines} стр.</span>}

                <div className="clip-actions">
                  {kind === 'url' && (
                    <button
                      type="button"
                      className="clip-act-btn"
                      title="Открыть ссылку"
                      aria-label="Открыть ссылку"
                      onClick={(e) => {
                        e.stopPropagation();
                        ipc('launch_item', {
                          target: c.text.trim(),
                          asAdmin: false,
                          closeStart: true,
                        }).catch(() => onShowToast('Не удалось открыть ссылку'));
                      }}
                    >
                      <ExternalArrowIcon className="ic12" />
                    </button>
                  )}
                  {kind === 'path' && (
                    <button
                      type="button"
                      className="clip-act-btn"
                      title="Показать расположение"
                      aria-label="Показать расположение"
                      onClick={(e) => {
                        e.stopPropagation();
                        ipc('open_location', { path: c.text.trim() }).catch(() => {
                          onShowToast('Не удалось открыть расположение');
                        });
                      }}
                    >
                      <FolderSvg className="ic12" />
                    </button>
                  )}
                  {kind === 'hex' && hexRgb && (
                    <button
                      type="button"
                      className="clip-act-btn"
                      title={`Скопировать ${hexRgb}`}
                      aria-label="Скопировать RGB"
                      onClick={(e) => {
                        e.stopPropagation();
                        ipc('copy_to_clipboard', { text: hexRgb })
                          .then(() => onShowToast(`Скопировано: ${hexRgb}`))
                          .catch(() => onShowToast('Не удалось скопировать RGB'));
                      }}
                    >
                      <CopyIcon className="ic12" />
                    </button>
                  )}
                  <button
                    type="button"
                    className={`clip-pin ${c.pinned ? 'pinned' : ''}`}
                    title={c.pinned ? 'Открепить запись' : 'Закрепить запись'}
                    aria-label={c.pinned ? 'Открепить запись' : 'Закрепить запись'}
                    onClick={(e) => {
                      e.stopPropagation();
                      ipc<ClipboardEntry[]>('toggle_clip_pin', { id: c.id })
                        .then(onSetClips)
                        .catch(() => onShowToast('Не удалось обновить закрепление'));
                    }}
                  >
                    <PinIcon className="ic12" />
                  </button>
                  <button
                    type="button"
                    className="clip-act-btn danger"
                    title="Удалить запись"
                    aria-label="Удалить запись"
                    onClick={(e) => {
                      e.stopPropagation();
                      deleteClipboardEntry(c.id)
                        .then(onSetClips)
                        .catch(() => onShowToast('Не удалось удалить запись'));
                    }}
                  >
                    <TrashIcon className="ic12" />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </BentoSpotCard>
  );

  const renderSparklineSvg = (series: readonly number[], pct: number) => {
    const geom = buildSparklinePath(series, 56, 16);
    if (!geom.linePath) return null;
    const lvlCls = getTelemetryLevelClass(pct);
    return (
      <svg
        className={`health-spark-svg ${lvlCls}`}
        viewBox="0 0 56 16"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <path className="health-spark-area" d={geom.areaPath} />
        <path className="health-spark-line" d={geom.linePath} />
      </svg>
    );
  };

  const renderDiskStrip = () => {
    const disks = telem?.disks ?? [];
    if (disks.length === 0) return null;
    return (
      <div className="disk-strip">
        {disks.map((d, idx) => {
          const lvl = getTelemetryLevelClass(d.usedPct);
          const pct = Math.max(0, Math.min(100, Math.round(Number.isFinite(d.usedPct) ? d.usedPct : 0)));
          return (
            <div
              key={d.mount || `disk-${idx}`}
              className="disk-chip"
              title={`${d.mount} (${d.name || 'Диск'}): ${pct}% · ${formatGbValue(d.freeGb)} ГБ свободно`}
            >
              <div className="disk-chip-top">
                <span className="disk-mount">
                  <DiskIcon className="ic12" />
                  <span>{d.mount}</span>
                </span>
                <span className="disk-free">{formatDiskSummary(d)}</span>
              </div>
              <div className="disk-bar">
                <div
                  className={`disk-fill ${lvl}`}
                  style={{ ['--pct' as string]: Math.min(1, Math.max(0, d.usedPct / 100)) } as React.CSSProperties}
                />
              </div>
            </div>
          );
        })}
      </div>
    );
  };

  const renderTelemetryCard = (bentoIndex: number, variant: 'full' | 'headroom') => {
    const cpuPct = telem?.cpuPct ?? 0;
    const ramPct = telem?.ramPct ?? 0;
    const gpuPct = telem?.gpuPct ?? 0;
    const vramPct = telem?.vramPct ?? 0;

    if (variant === 'headroom') {
      return (
        <BentoSpotCard bentoIndex={bentoIndex} className="compact-card">
          <div className="sec-row" style={{ marginBottom: 9 }}>
            <span className="sec-title">Запас памяти</span>
            <span className={`status-pill ${getTelemetryStatusPill(ramPct).cls}`}>
              {getTelemetryStatusPill(ramPct).label}
            </span>
          </div>
          <div className="health-list">
            {telem?.gpuAvailable && (
              <div className="health-row">
                <div className="health-top">
                  <span className="health-lbl">
                    VRAM <span className="health-sub">· {telem.gpuName || 'GPU'} · {telem.gpuTempC}°C</span>
                  </span>
                  <span className="health-val">
                    {formatMemoryRatio(telem.vramUsedGb, telem.vramTotalGb)}{' '}
                    <span className={`status-pill ${getTelemetryStatusPill(vramPct).cls}`}>
                      {vramPct}%
                    </span>
                  </span>
                </div>
                <div className="health-bar-row">
                  <div className="health-bar">
                    <div
                      className={`health-fill ${getTelemetryLevelClass(vramPct)}`}
                      style={{ width: '100%', ['--pct' as string]: Math.min(1, vramPct / 100) } as React.CSSProperties}
                    />
                  </div>
                  {renderSparklineSvg(telemHistory.vram, vramPct)}
                </div>
              </div>
            )}

            <div className="health-row">
              <div className="health-top">
                <span className="health-lbl">
                  ОЗУ <span className="health-sub">· RAM</span>
                </span>
                <span className="health-val">
                  {telem ? formatMemoryRatio(telem.ramUsedGb, telem.ramTotalGb) : '—'}{' '}
                  <span className={`status-pill ${getTelemetryStatusPill(ramPct).cls}`}>
                    {ramPct}%
                  </span>
                </span>
              </div>
              <div className="health-bar-row">
                <div className="health-bar">
                  <div
                    className={`health-fill ${getTelemetryLevelClass(ramPct)}`}
                    style={{ width: '100%', ['--pct' as string]: Math.min(1, ramPct / 100) } as React.CSSProperties}
                  />
                </div>
                {renderSparklineSvg(telemHistory.ram, ramPct)}
              </div>
            </div>
          </div>
          {renderDiskStrip()}
        </BentoSpotCard>
      );
    }

    return (
      <BentoSpotCard bentoIndex={bentoIndex} className="compact-card">
        <div className="sec-row" style={{ marginBottom: 9 }}>
          <span className="sec-title">Нагрузка ПК</span>
          <span className="health-hw-meta">{formatHardwareSummaryLine(telem)}</span>
        </div>
        <div className="health-list">
          <div className="health-row">
            <div className="health-top">
              <span className="health-lbl">
                Процессор <span className="health-sub">· {telem?.cpuName || 'CPU'}</span>
              </span>
              <span className="health-val">
                {cpuPct}%{' '}
                <span className={`status-pill ${getTelemetryStatusPill(cpuPct).cls}`}>
                  {getTelemetryStatusPill(cpuPct).label}
                </span>
              </span>
            </div>
            <div className="health-bar-row">
              <div className="health-bar">
                <div
                  className={`health-fill ${getTelemetryLevelClass(cpuPct)}`}
                  style={{ width: '100%', ['--pct' as string]: Math.min(1, cpuPct / 100) } as React.CSSProperties}
                />
              </div>
              {renderSparklineSvg(telemHistory.cpu, cpuPct)}
            </div>
          </div>

          <div className="health-row">
            <div className="health-top">
              <span className="health-lbl">
                ОЗУ <span className="health-sub">· RAM</span>
              </span>
              <span className="health-val">
                {telem ? formatMemoryRatio(telem.ramUsedGb, telem.ramTotalGb) : '—'}{' '}
                <span className={`status-pill ${getTelemetryStatusPill(ramPct).cls}`}>
                  {getTelemetryStatusPill(ramPct).label}
                </span>
              </span>
            </div>
            <div className="health-bar-row">
              <div className="health-bar">
                <div
                  className={`health-fill ${getTelemetryLevelClass(ramPct)}`}
                  style={{ width: '100%', ['--pct' as string]: Math.min(1, ramPct / 100) } as React.CSSProperties}
                />
              </div>
              {renderSparklineSvg(telemHistory.ram, ramPct)}
            </div>
          </div>

          {telem?.gpuAvailable && (
            <>
              <div className="health-row">
                <div className="health-top">
                  <span className="health-lbl">
                    {telem.gpuName || 'GPU'} <span className="health-sub">· {telem.gpuTempC}°C</span>
                  </span>
                  <span className="health-val">
                    {gpuPct}%{' '}
                    <span className={`status-pill ${getGpuTempStatusPill(telem.gpuTempC).cls}`}>
                      {getGpuTempStatusPill(telem.gpuTempC).label}
                    </span>
                  </span>
                </div>
                <div className="health-bar-row">
                  <div className="health-bar">
                    <div
                      className={`health-fill ${getTelemetryLevelClass(gpuPct)}`}
                      style={{ width: '100%', ['--pct' as string]: Math.min(1, gpuPct / 100) } as React.CSSProperties}
                    />
                  </div>
                  {renderSparklineSvg(telemHistory.gpu, gpuPct)}
                </div>
              </div>

              <div className="health-row">
                <div className="health-top">
                  <span className="health-lbl">
                    Видеопамять <span className="health-sub">· VRAM</span>
                  </span>
                  <span className="health-val">
                    {formatMemoryRatio(telem.vramUsedGb, telem.vramTotalGb)}{' '}
                    <span className={`status-pill ${getTelemetryStatusPill(vramPct).cls}`}>
                      {getTelemetryStatusPill(vramPct).label}
                    </span>
                  </span>
                </div>
                <div className="health-bar-row">
                  <div className="health-bar">
                    <div
                      className={`health-fill ${getTelemetryLevelClass(vramPct)}`}
                      style={{ width: '100%', ['--pct' as string]: Math.min(1, vramPct / 100) } as React.CSSProperties}
                    />
                  </div>
                  {renderSparklineSvg(telemHistory.vram, vramPct)}
                </div>
              </div>
            </>
          )}
        </div>
        {renderDiskStrip()}
      </BentoSpotCard>
    );
  };

  const renderProcessConsumersCard = (
    bentoIndex: number,
    mode: 'ram' | 'gpu',
    targetSpace: string,
  ) => {
    const list = mode === 'gpu' ? studioProcesses : (telem?.topProcesses ?? []);
    return (
      <BentoSpotCard bentoIndex={bentoIndex} className="consumer-card">
        <div className="sec-row" style={{ marginBottom: 8 }}>
          <span className="sec-title">
            {mode === 'gpu' ? 'Активные процессы GPU / ОЗУ' : 'Кто сейчас ест память'}
          </span>
          {mode === 'ram' && (
            <button
              type="button"
              className="sec-act sec-act-ic"
              onClick={() =>
                (isMac
                  ? ipc('launch_item', {
                      target: '/System/Applications/Utilities/Activity Monitor.app',
                      asAdmin: false,
                      closeStart: true,
                    })
                  : openTaskManager('processes')
                ).catch(() =>
                  onShowToast(
                    isMac
                      ? 'Не удалось открыть Мониторинг системы'
                      : 'Не удалось открыть диспетчер задач',
                  ),
                )
              }
            >
              <span>{isMac ? 'Мониторинг' : 'Диспетчер'}</span>
              <ExternalArrowIcon />
            </button>
          )}
        </div>
        {killError?.space === targetSpace && (
          <div className="consumer-err" role="alert">
            <span>{killError.message}</span>
            <button
              type="button"
              className="consumer-err-close"
              aria-label="Скрыть ошибку"
              onClick={() => setKillError(null)}
            >
              <XIcon10 />
            </button>
          </div>
        )}
        <div className="consumer-list">
          {list.length === 0 ? (
            <div className="clip-empty">Нет активных процессов</div>
          ) : (
            list.map((pr, idx) => {
              const metrics = formatProcessMetricLine(pr, mode);
              const iconUri = resolveIconKeyUri(pr.iconKey, pr.iconData);
              const procKey = `${targetSpace}:${pr.name}:${pr.pid}`;
              const isArmed = armedKillKey === procKey;
              const canFocus = typeof pr.hwnd === 'number' && pr.hwnd > 0;

              const focusProcWindow = () => {
                if (!canFocus) return;
                ipc('focus_window', { hwnd: pr.hwnd, toggleMinimize: false }).catch(() => {
                  onShowToast(`Не удалось перейти к ${pr.name}`);
                });
              };

              return (
                <div
                  key={`${pr.name}-${pr.pid ?? idx}-${idx}`}
                  role={canFocus ? 'button' : undefined}
                  tabIndex={canFocus ? 0 : undefined}
                  title={canFocus ? `Перейти к окну ${pr.name}` : pr.name}
                  className={`consumer-row ${canFocus ? 'focusable' : ''}`}
                  onClick={canFocus ? focusProcWindow : undefined}
                  onKeyDown={
                    canFocus
                      ? (e) => {
                          if (e.target === e.currentTarget && isActivateKey(e)) {
                            e.preventDefault();
                            focusProcWindow();
                          }
                        }
                      : undefined
                  }
                >
                  {iconUri ? (
                    <img src={iconUri} alt="" className="native-ic-sm" draggable={false} />
                  ) : (
                    <FallbackAppIcon iconKey={pr.name} size={18} />
                  )}
                  <div className="consumer-meta">
                    <div className="consumer-name">{pr.name}</div>
                    <div className="consumer-sub">
                      {pr.cpuPct}% CPU{pr.pids.length > 1 ? ` · ${pr.pids.length} проц.` : ''}
                    </div>
                  </div>
                  <div className="consumer-metrics">
                    {metrics.gpuBadge && (
                      <span className="consumer-vram-pill">{metrics.gpuBadge}</span>
                    )}
                    <span className="consumer-mem">{metrics.primary}</span>
                  </div>
                  <button
                    type="button"
                    className={`consumer-kill ${isArmed ? 'armed' : ''}`}
                    title={
                      isArmed
                        ? 'Нажмите ещё раз для завершения'
                        : pr.pids.length > 1
                          ? `Завершить все (${pr.pids.length})`
                          : 'Завершить процесс'
                    }
                    aria-label={isArmed ? `Подтвердить завершение ${pr.name}` : `Завершить ${pr.name}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleKillProcessClick(pr, targetSpace);
                    }}
                  >
                    {isArmed ? <span>Подтвердить</span> : <KillIcon />}
                  </button>
                </div>
              );
            })
          )}
        </div>
      </BentoSpotCard>
    );
  };

  const renderGameCombosCard = (bentoIndex: number) => {
    const combos = config?.gameCombos ?? [];
    return (
      <BentoSpotCard bentoIndex={bentoIndex} className="combos-card">
        <div className="sec-row" style={{ marginBottom: 8 }}>
          <span className="sec-title">Игровые связки</span>
          <button
            type="button"
            className="sec-act sec-act-ic"
            onClick={() => {
              setComboError(null);
              setComboBuilderOpen(true);
            }}
          >
            <PlusIcon className="ic12" />
            <span>Связка</span>
          </button>
        </div>

        <div className="combos-list">
          {combos.length === 0 ? (
            <div className="space-empty-inline">
              <span>Нет игровых связок</span>
              <button
                type="button"
                className="pin-any-btn"
                onClick={() => {
                  setComboError(null);
                  setComboBuilderOpen(true);
                }}
              >
                <PlusIcon className="ic12" />
                <span>Создать</span>
              </button>
            </div>
          ) : (
            combos.map((cb, idx) => {
              const isDelArmed = armedComboDeleteId === cb.id;
              return (
                <div
                  key={cb.id || `combo-${idx}`}
                  role="button"
                  tabIndex={0}
                  className={`consumer-row combo-row${getDragClasses('game_combos', idx, cb.id)}`}
                  {...makeDragProps('game_combos', idx, cb.id, null, cb.title)}
                  onClick={() => {
                    if (typeof performance !== 'undefined' && performance.now() < suppressClickUntilRef.current) {
                      return;
                    }
                    onLaunchPin(cb);
                  }}
                  onKeyDown={(e) => {
                    if (e.target === e.currentTarget && isActivateKey(e)) {
                      e.preventDefault();
                      onLaunchPin(cb);
                    }
                  }}
                  onContextMenu={(e) => onOpenTileContext(e, cb, 'game_combos')}
                >
                  <span
                    className="combo-ic"
                    style={{
                      background: `rgba(${cb.accentRgb || '242,110,132'}, 0.16)`,
                      color: `rgb(${cb.accentRgb || '242,110,132'})`,
                    }}
                  >
                    <PlayTriangleIcon size={12} />
                  </span>
                  <div className="consumer-meta">
                    <div className="consumer-name">{cb.title}</div>
                    <div className="consumer-sub">{cb.subtitle}</div>
                  </div>
                  {editMode && (
                    <button
                      type="button"
                      className={`consumer-kill ${isDelArmed ? 'armed' : ''}`}
                      style={{ opacity: 1 }}
                      title={isDelArmed ? 'Подтвердить удаление связки' : 'Удалить связку'}
                      aria-label={isDelArmed ? `Подтвердить удаление ${cb.title}` : `Удалить ${cb.title}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        handleDeleteComboClick(cb);
                      }}
                    >
                      {isDelArmed ? <span>Подтвердить</span> : <XIcon10 />}
                    </button>
                  )}
                </div>
              );
            })
          )}
        </div>

        {/* Inline Game Combo Builder Sheet */}
        {comboBuilderPresence.mounted && (
          <div
            className="combo-builder-sheet"
            data-phase={comboBuilderPresence.phase}
            role="dialog"
            aria-label="Новая игровая связка"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="space-create-head">
              <span>Новая связка</span>
              <button
                type="button"
                className="tray-ctx-close"
                aria-label="Закрыть конструктор связки"
                onClick={() => setComboBuilderOpen(false)}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>

            <input
              className="space-create-input"
              placeholder="Название (например, Игра + Discord)"
              maxLength={36}
              value={comboName}
              onChange={(e) => {
                setComboName(e.target.value);
                if (comboError) setComboError(null);
              }}
            />

            {comboPickerOptions.length > 0 && (
              <div className="combo-picker-row">
                <select
                  className="qs-input-select"
                  style={{ height: 28 }}
                  aria-label="Выбрать программу или игру"
                  value={comboPickKey}
                  onChange={(e) => setComboPickKey(e.target.value)}
                >
                  <option value="">Выбрать игру или программу…</option>
                  {comboPickerOptions.map((opt) => (
                    <option key={opt.key} value={opt.key}>
                      {opt.label}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="pin-any-btn"
                  style={{ height: 28, padding: '0 10px' }}
                  onClick={() => {
                    const found = comboPickerOptions.find((o) => o.key === comboPickKey);
                    if (!found) return;
                    if (comboSteps.some((s) => s.target.toLowerCase() === found.target.toLowerCase())) {
                      return;
                    }
                    setComboSteps((prev) => [
                      ...prev,
                      { id: `${Date.now()}-${prev.length}`, label: found.label, target: found.target },
                    ]);
                    setComboPickKey('');
                    if (comboError) setComboError(null);
                  }}
                >
                  <PlusIcon className="ic12" />
                </button>
              </div>
            )}

            <div className="combo-picker-row">
              <input
                className="url-input"
                style={{ flex: 1, height: 28 }}
                placeholder="Путь к .exe или URL (https://…)"
                value={comboCustomTarget}
                onChange={(e) => setComboCustomTarget(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    const val = comboCustomTarget.trim();
                    if (!val) return;
                    const label = val.split(/[\\/]/).filter(Boolean).pop() || val;
                    setComboSteps((prev) => [
                      ...prev,
                      { id: `${Date.now()}-${prev.length}`, label, target: val },
                    ]);
                    setComboCustomTarget('');
                    if (comboError) setComboError(null);
                  }
                }}
              />
              <button
                type="button"
                className="pin-any-btn"
                style={{ height: 28, padding: '0 10px' }}
                onClick={() => {
                  const val = comboCustomTarget.trim();
                  if (!val) return;
                  const label = val.split(/[\\/]/).filter(Boolean).pop() || val;
                  setComboSteps((prev) => [
                    ...prev,
                    { id: `${Date.now()}-${prev.length}`, label, target: val },
                  ]);
                  setComboCustomTarget('');
                  if (comboError) setComboError(null);
                }}
              >
                Добавить
              </button>
            </div>

            <div className="combo-step-list">
              {comboSteps.length === 0 ? (
                <div className="clip-empty">Добавьте минимум 2 программы, игры или ссылки</div>
              ) : (
                comboSteps.map((step, idx) => (
                  <div key={step.id || `step-${idx}`} className="combo-step-chip">
                    <span className="clip-txt" title={step.target}>{step.label}</span>
                    <button
                      type="button"
                      className="tray-ctx-close"
                      aria-label={`Удалить шаг ${step.label}`}
                      onClick={() => setComboSteps((prev) => prev.filter((x) => x.id !== step.id))}
                    >
                      <XIcon10 />
                    </button>
                  </div>
                ))
              )}
            </div>

            {comboError && <div className="space-create-err">{comboError}</div>}

            <div className="space-create-actions">
              <button
                type="button"
                className="space-create-cancel"
                onClick={() => setComboBuilderOpen(false)}
              >
                Отмена
              </button>
              <button
                type="button"
                className="space-create-submit"
                disabled={comboSaving}
                onClick={() => void handleSaveCombo()}
              >
                Сохранить
              </button>
            </div>
          </div>
        )}
      </BentoSpotCard>
    );
  };

  const renderWeatherCard = (bentoIndex: number) => {
    const forecastDays = (weather?.daily ?? []).slice(0, 3);
    const hasData = Boolean(weather && weather.available);

    return (
      <BentoSpotCard bentoIndex={bentoIndex} className="weather-card">
        <div className="sec-row" style={{ marginBottom: 8 }}>
          <div className="weather-head-left">
            <span className="sec-title">Погода</span>
            {weather?.city && <span className="weather-city-name">· {weather.city}</span>}
            {weather?.stale && <span className="weather-stale-pill">Кэш</span>}
          </div>
          <button
            type="button"
            className={`weather-refresh-btn ${weatherRefreshing ? 'spinning' : ''}`}
            title="Обновить погоду"
            aria-label="Обновить погоду"
            disabled={weatherRefreshing}
            onClick={() => void onRefreshWeather()}
          >
            <RefreshIcon className="ic12" />
          </button>
        </div>

        {!weather ? (
          <div className="weather-empty">Загрузка прогноза погоды…</div>
        ) : !hasData ? (
          <div className="weather-empty">
            {weather.error || 'Погода недоступна. Проверьте подключение к сети.'}
          </div>
        ) : (
          <>
            <div className="weather-hero">
              <div className="weather-ic-box">
                <WeatherConditionIcon condition={weather.conditionIcon} className="ic24" />
              </div>
              <div className="weather-temp-col">
                <div className="weather-temp-main">
                  {formatStartTemperature(weather.tempC, weatherUnits, true)}
                </div>
                <div className="weather-cond-lbl">{weather.conditionLabel}</div>
              </div>
              <div className="weather-metrics">
                <span className="weather-metric-chip" title="Влажность">
                  <DropletIcon className="ic12" />
                  <span>{weather.humidity}%</span>
                </span>
                <span className="weather-metric-chip" title="Ветер">
                  <WindIcon className="ic12" />
                  <span>{Math.round(weather.windKmh)} км/ч</span>
                </span>
              </div>
            </div>

            <div className="weather-feels">
              Ощущается как {formatStartTemperature(weather.feelsLikeC, weatherUnits, true)}
            </div>

            {forecastDays.length > 0 && (
              <div className="weather-daily-grid">
                {forecastDays.map((day, idx) => (
                  <div key={day.date || `wday-${idx}`} className="weather-day-chip">
                    <div className="weather-day-top">
                      <span>{day.label}</span>
                      <WeatherConditionIcon condition={day.conditionIcon} className="ic14" />
                    </div>
                    <div className="weather-day-temps">
                      <span className="weather-day-max">
                        {formatStartTemperature(day.tempMaxC, weatherUnits, false)}
                      </span>
                      <span className="weather-day-min">
                        {formatStartTemperature(day.tempMinC, weatherUnits, false)}
                      </span>
                      {day.precipProb > 0 && (
                        <span className="weather-precip">{day.precipProb}%</span>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
      </BentoSpotCard>
    );
  };

  const renderBatteriesCard = (bentoIndex: number) => {
    const visiblePeriphList = filterVisibleBatteries(periphs, config?.hiddenBatteryIds);
    return (
      <BentoSpotCard bentoIndex={bentoIndex} className="batteries-card">
        <div className="sec-row" style={{ marginBottom: 8 }}>
          <span className="sec-title">Беспроводные устройства</span>
          <button
            type="button"
            className={`periph-refresh-btn ${periphsRefreshing ? 'spinning' : ''}`}
            title="Обновить заряд устройств"
            aria-label="Обновить заряд устройств"
            disabled={periphsRefreshing}
            onClick={() => void onRefreshPeriphs()}
          >
            <RefreshIcon className="ic12" />
          </button>
        </div>

        {visiblePeriphList.length === 0 ? (
          <div className="weather-empty">Беспроводные устройства не найдены</div>
        ) : (
          <div className="bat-widget-list">
            {visiblePeriphList.map((p, idx) => {
              const isLow = isLowBatteryPercent(p.percent);
              const subLevels = p.subLevels ?? [];
              const fillColor = isLow ? '#FB7185' : getBatteryColor(p.percent);
              return (
                <div
                  key={p.id || `bat-card-${p.name}-${idx}`}
                  className={`bat-widget-row ${isLow ? 'is-low' : ''}`}
                >
                  <div className="bat-widget-top">
                    <span className="bat-widget-ic">
                      <PeripheralDeviceIcon kind={p.kind} className="ic14" />
                    </span>
                    <div className="bat-widget-meta">
                      <span className="bat-widget-name" title={p.name}>{p.name}</span>
                      <span className="periph-src-badge">
                        {formatPeripheralSourceLabel(p.source)}
                      </span>
                    </div>
                    <span
                      className="bat-widget-pct"
                      style={{ color: fillColor }}
                    >
                      {p.charging && <ChargingBoltIcon className="ic12" />}
                      <span>{p.percent}%</span>
                    </span>
                    <button
                      type="button"
                      className="periph-hide-btn"
                      title="Скрыть устройство"
                      aria-label={`Скрыть ${p.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        if (onHideBatteryDevice) {
                          onHideBatteryDevice(p.id);
                        } else {
                          void hideBatteryDevice(p.id)
                            .then((updated) => {
                              onSetConfig?.(updated);
                              onShowToast('Устройство скрыто; вернуть можно в Настройках');
                            })
                            .catch(() => onShowToast('Не удалось скрыть устройство'));
                        }
                      }}
                    >
                      <EyeOffIcon className="ic12" />
                    </button>
                  </div>

                  <div className="bat-widget-bar">
                    <div
                      className="bat-widget-fill"
                      style={
                        {
                          ['--pct' as string]: Math.max(0, Math.min(1, p.percent / 100)),
                          background: fillColor,
                        } as React.CSSProperties
                      }
                    />
                  </div>

                  {subLevels.length > 0 && (
                    <div className="periph-sub-levels">
                      {subLevels.map((sub, sIdx) => {
                        const subLow = isLowBatteryPercent(sub.percent);
                        return (
                          <span
                            key={`${sub.label}-${sIdx}`}
                            className={`periph-sub-chip ${subLow ? 'is-low' : ''}`}
                          >
                            {sub.charging && <ChargingBoltIcon className="ic12 periph-charge-ic" />}
                            <span>{sub.label}:</span>
                            <strong>{sub.percent}%</strong>
                          </span>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </BentoSpotCard>
    );
  };

  const renderWidgetById = (
    widgetId: SpaceWidgetId,
    bentoIndex: number,
    mode: 'card' | 'popover' = 'card',
  ): React.ReactNode => {
    if (
      isMac &&
      (widgetId === 'media' || widgetId === 'audio_mixer' || widgetId === 'game_combos')
    ) {
      return null;
    }
    switch (widgetId) {
      case 'media':
        return <React.Fragment key={widgetId}>{renderMediaCard(bentoIndex)}</React.Fragment>;
      case 'audio_mixer':
        return (
          <React.Fragment key={widgetId}>
            {renderAudioMixerCard(bentoIndex, {
              title: isGamesLayout ? 'Игровой звук и голос' : 'Звук и микшер',
              showDeviceSwitcher: !isGamesLayout,
              showMicToggle: space === 'studio' || isGamesLayout || !spaceWidgets.includes('media'),
              showSessions:
                space !== 'studio' || !spaceWidgets.includes('top_processes'),
            })}
          </React.Fragment>
        );
      case 'clipboard':
        return <React.Fragment key={widgetId}>{renderClipboardCard(bentoIndex)}</React.Fragment>;
      case 'pc_health':
        return (
          <React.Fragment key={widgetId}>
            {renderTelemetryCard(bentoIndex, space === 'studio' ? 'headroom' : 'full')}
          </React.Fragment>
        );
      case 'top_processes':
        return (
          <React.Fragment key={widgetId}>
            {renderProcessConsumersCard(
              bentoIndex,
              space === 'studio' ? 'gpu' : 'ram',
              space,
            )}
          </React.Fragment>
        );
      case 'game_combos':
        return <React.Fragment key={widgetId}>{renderGameCombosCard(bentoIndex)}</React.Fragment>;
      case 'weather':
        return <React.Fragment key={widgetId}>{renderWeatherCard(bentoIndex)}</React.Fragment>;
      case 'batteries':
        return <React.Fragment key={widgetId}>{renderBatteriesCard(bentoIndex)}</React.Fragment>;
      case 'notes':
        return (
          <NotesWidgetCard
            key={widgetId}
            mode={mode}
            bentoIndex={bentoIndex}
            quickNotes={config?.quickNotes}
            onConfigUpdated={onSetConfig}
            onShowToast={onShowToast}
          />
        );
      case 'timer':
        return (
          <TimerWidgetCard
            key={widgetId}
            mode={mode}
            bentoIndex={bentoIndex}
            onShowToast={onShowToast}
          />
        );
      case 'network':
        return (
          <NetworkWidgetCard
            key={widgetId}
            mode={mode}
            bentoIndex={bentoIndex}
            network={network}
            onSetNetwork={onSetNetwork}
            onShowToast={onShowToast}
          />
        );
      case 'quick_toggles':
        return (
          <QuickTogglesWidgetCard
            key={widgetId}
            mode={mode}
            bentoIndex={bentoIndex}
            platform={effectivePlatform}
            audio={audio}
            quickToggles={quickToggles}
            onSetAudio={onSetAudio}
            onSetQuickToggles={onSetQuickToggles}
            onShowToast={onShowToast}
          />
        );
      default:
        return null;
    }
  };

  return { renderWidgetById };
}

const noopSync = () => {};
const noopAsync = async () => {};
const noopDragClasses = () => '';
const noopDragProps = (): React.HTMLAttributes<HTMLElement> => ({});

export const StandaloneWidgetCard: React.FC<StandaloneWidgetCardProps> = ({
  widgetId,
  bentoIndex = 1,
  mode = 'popover',
  platform,
  spaceId,
  activeSpace,
  config = null,
  games = [],
  apps = [],
  audio = null,
  media = null,
  telem = null,
  clips = [],
  periphs = [],
  periphsRefreshing = false,
  weather = null,
  weatherRefreshing = false,
  network = null,
  quickToggles = null,
  startVisible = true,
  startAnimSettled = true,
  iconMap,
  onSetAudio = noopSync,
  onSetMedia = noopSync,
  onSetTelem = noopSync,
  onSetClips = noopSync,
  onSetNetwork,
  onSetQuickToggles,
  onRefreshWeather = noopAsync,
  onRefreshPeriphs = noopAsync,
  onResolveIconKeys,
  onSetConfig,
  onAudioDragStateChange,
  onHideBatteryDevice,
  onShowToast = noopSync,
  onLaunchPin,
  onOpenTileContext,
}) => {
  const effectivePlatform = platform ?? detectPlatform();
  const isMac = effectivePlatform === 'macos';
  const suppressClickUntilRef = useRef<number>(0);
  const resolvedSpaceId = spaceId ?? activeSpace?.id ?? '';
  const isGamesLayout =
    !isMac && (activeSpace?.layoutKind === 'games' || resolvedSpaceId === 'games');
  const spaceWidgets = useMemo(() => [widgetId], [widgetId]);

  const fallbackLaunchPin = useCallback(
    (item: PinItem) => {
      if (item.kind === 'combo') {
        const comboPayload = buildGameComboLaunchPayload(item);
        if (!comboPayload) {
          onShowToast('В связке нет целей для запуска');
          return;
        }
        ipc(comboPayload.command, comboPayload.args).catch(() => {
          onShowToast('Не удалось запустить связку');
        });
        return;
      }
      if (item.target) {
        ipc('launch_app', { target: item.target }).catch(() => {
          onShowToast('Не удалось запустить элемент');
        });
      }
    },
    [onShowToast],
  );

  const fallbackTileContext = useCallback((e: React.MouseEvent) => {
    e.preventDefault();
  }, []);

  const { renderWidgetById } = useSpaceWidgetCards({
    platform: effectivePlatform,
    space: resolvedSpaceId,
    config,
    games,
    apps,
    audio,
    media,
    telem,
    clips,
    periphs,
    periphsRefreshing,
    weather,
    weatherRefreshing,
    network,
    quickToggles,
    spaceWidgets,
    isGamesLayout,
    editMode: false,
    startVisible,
    startAnimSettled,
    iconMap,
    onSetAudio,
    onSetMedia,
    onSetTelem,
    onSetClips,
    onSetNetwork,
    onSetQuickToggles,
    onRefreshWeather,
    onRefreshPeriphs,
    onResolveIconKeys,
    onSetConfig,
    onAudioDragStateChange,
    onHideBatteryDevice,
    onShowToast,
    onLaunchPin: onLaunchPin ?? fallbackLaunchPin,
    onOpenTileContext: onOpenTileContext ?? fallbackTileContext,
    getDragClasses: noopDragClasses,
    makeDragProps: noopDragProps,
    suppressClickUntilRef,
  });

  return <>{renderWidgetById(widgetId, bentoIndex, mode)}</>;
};

export function renderStandaloneWidgetCard(
  widgetId: SpaceWidgetId,
  props: Omit<StandaloneWidgetCardProps, 'widgetId'> = {},
): React.ReactNode {
  return <StandaloneWidgetCard widgetId={widgetId} {...props} />;
}

export const StartSpaces: React.FC<StartSpacesProps> = ({
  space,
  activeSpace,
  config,
  games,
  audio,
  media,
  telem,
  clips,
  periphs,
  periphsRefreshing = false,
  weather,
  weatherRefreshing = false,
  network = null,
  quickToggles = null,
  editMode,
  shiftHeld,
  searchOpen = false,
  widgetBuilderOpen,
  isRunning,
  resolveIconForPin,
  onLaunchPin,
  onOpenFolder,
  onOpenFolderInStart,
  onOpenFolderInExplorer,
  onOpenDrawer,
  onOpenTileContext,
  onSetAudio,
  onSetMedia,
  onSetTelem,
  onSetClips,
  onSetNetwork,
  onSetQuickToggles,
  onRefreshWeather,
  onRefreshPeriphs,
  onToggleWidgetBuilder,
  onSetSpaceWidgets,
  onSetSpaceWidgetLayout,
  onShowToast,
  startVisible = true,
  startAnimSettled = true,
  onAudioDragStateChange,
  spaceDir = 0,
  rapidSwitch = false,
  iconMap,
  apps = [],
  onResolveIconKeys,
  onSetConfig,
  onOptimisticReorder,
  onOptimisticMovePin,
  onHideBatteryDevice,
  platform,
}) => {
  const effectivePlatform = platform ?? detectPlatform();
  const isMac = effectivePlatform === 'macos';
  const supportedWidgetIds = useMemo(
    () => new Set(getAvailableSpaceWidgetIds(effectivePlatform)),
    [effectivePlatform],
  );
  const supportedWidgetCatalog = useMemo(
    () => getSupportedSpaceWidgetCatalog(effectivePlatform),
    [effectivePlatform],
  );
  const reducedMotion = useReducedMotion();

  const [gameFilter, setGameFilter] = useState<GameLibraryFilter>('recent');
  const [gameAddOpen, setGameAddOpen] = useState(false);
  const [gameAddTab, setGameAddTab] = useState<'library' | 'apps' | 'custom'>('library');
  const [gameAddQuery, setGameAddQuery] = useState('');
  const [editingFeaturedId, setEditingFeaturedId] = useState<string | null>(null);
  const [gameDraftTitle, setGameDraftTitle] = useState('');
  const [gameDraftTarget, setGameDraftTarget] = useState('');
  const [gameDraftLauncher, setGameDraftLauncher] = useState('Игра');
  const [gameDraftCoverPath, setGameDraftCoverPath] = useState<string | null>(null);
  const [gameDraftCoverData, setGameDraftCoverData] = useState<string | null>(null);
  const [gameDraftError, setGameDraftError] = useState<string | null>(null);
  const [gameSaving, setGameSaving] = useState(false);
  const [gamePickingCover, setGamePickingCover] = useState(false);
  const gameAddPopRef = useRef<HTMLDivElement>(null);
  const gameAddPresence = useAnimatedPresence(gameAddOpen, 95);

  type DisplayedGameEntry = {
    id: string;
    appId: string;
    name: string;
    launcher: string;
    target: string;
    args?: string | null;
    coverPath: string | null;
    coverData: string | null;
    featured: boolean;
    featuredIndex: number;
    featuredItem?: FeaturedGameItem;
  };

  const [gameCtx, setGameCtx] = useState<{
    x: number;
    y: number;
    entry: DisplayedGameEntry;
  } | null>(null);
  const lastGameCtxRef = useRef<{ x: number; y: number; entry: DisplayedGameEntry } | null>(null);
  if (gameCtx) lastGameCtxRef.current = gameCtx;
  const gameCtxPresence = useAnimatedPresence(Boolean(gameCtx), 95);

  const [activeDrag, setActiveDrag] = useState<ActivePointerDrag | null>(null);
  const pointerDragCleanupRef = useRef<(() => void) | null>(null);
  const suppressClickUntilRef = useRef<number>(0);
  const dragGhostRef = useRef<HTMLDivElement | null>(null);

  // Widget Configurator popover
  const widgetPopRef = useRef<HTMLDivElement>(null);
  const widgetPopPresence = useAnimatedPresence(widgetBuilderOpen, 95);
  const [savingWidgets, setSavingWidgets] = useState(false);

  // Lazy Steam/Epic/GOG cover art cache
  const mountedRef = useRef(true);
  const [loadedCovers, setLoadedCovers] = useState<Record<string, string>>({});
  const requestedCoversRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (pointerDragCleanupRef.current) {
        pointerDragCleanupRef.current();
        pointerDragCleanupRef.current = null;
      }
    };
  }, []);

  const spaceWidgets = useMemo(() => {
    const raw = activeSpace.widgets ?? [];
    return isMac ? raw.filter((id) => supportedWidgetIds.has(id)) : raw;
  }, [activeSpace.widgets, isMac, supportedWidgetIds]);
  const spaceHeaderWidgets = useMemo(() => {
    const raw = resolveSpaceHeaderWidgets(activeSpace);
    return isMac ? raw.filter((hw) => supportedWidgetIds.has(hw.id)) : raw;
  }, [activeSpace, isMac, supportedWidgetIds]);
  const hasWidgets = spaceWidgets.length > 0;
  const isGamesLayout = !isMac && activeSpace.layoutKind === 'games';

  // Reset active pointer drag & games popovers on space switch, hide, or Search activation
  useEffect(() => {
    if (pointerDragCleanupRef.current) {
      pointerDragCleanupRef.current();
      pointerDragCleanupRef.current = null;
    }
    setActiveDrag(null);
    setGameCtx(null);
    setGameAddOpen(false);
    setEditingFeaturedId(null);
  }, [space, startVisible]);

  useEffect(() => {
    if (searchOpen) {
      setGameCtx(null);
      setGameAddOpen(false);
      setEditingFeaturedId(null);
    }
  }, [searchOpen]);

  // Dismiss Games Add/Edit popover on outside click or Escape
  useEffect(() => {
    if (!gameAddOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        gameAddPopRef.current &&
        target &&
        !gameAddPopRef.current.contains(target) &&
        !target.closest?.('.sec-act-add-game')
      ) {
        setGameAddOpen(false);
        setEditingFeaturedId(null);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setGameAddOpen(false);
        setEditingFeaturedId(null);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [gameAddOpen]);

  // Dismiss Game Card context menu on outside click
  useEffect(() => {
    if (!gameCtx) return;
    const onPointerDown = (e: PointerEvent) => {
      if ((e.target as Element | null)?.closest('.game-ctx-menu')) return;
      setGameCtx(null);
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => window.removeEventListener('pointerdown', onPointerDown, true);
  }, [gameCtx]);

  // Dismiss widget builder on outside click or Escape
  useEffect(() => {
    if (!widgetBuilderOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        widgetPopRef.current &&
        target &&
        !widgetPopRef.current.contains(target) &&
        !target.closest?.('.sec-act-widgets')
      ) {
        onToggleWidgetBuilder(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onToggleWidgetBuilder(false);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [widgetBuilderOpen, onToggleWidgetBuilder]);

  const sortedGames = useMemo(
    () => sortGamesByRecency(games, config?.frecency),
    [games, config?.frecency],
  );

  const featuredGames = useMemo(
    () => config?.featuredGames ?? [],
    [config?.featuredGames],
  );

  const featuredTargetSet = useMemo(() => {
    const s = new Set<string>();
    for (const fg of featuredGames) {
      const t = fg.target.trim().toLowerCase();
      if (t) s.add(t);
    }
    return s;
  }, [featuredGames]);

  const unpinnedDiscoveredGames = useMemo(
    () =>
      sortedGames.filter((g) => {
        const t = g.target.trim().toLowerCase();
        return !(t && featuredTargetSet.has(t));
      }),
    [sortedGames, featuredTargetSet],
  );

  const recentGamesCount = featuredGames.length + Math.min(4, unpinnedDiscoveredGames.length);
  const allGamesCount = featuredGames.length + unpinnedDiscoveredGames.length;

  const displayedGames = useMemo<DisplayedGameEntry[]>(() => {
    const pinnedEntries: DisplayedGameEntry[] = featuredGames.map((fg, idx) => ({
      id: fg.id,
      appId: fg.id,
      name: fg.name,
      launcher: fg.launcher || 'Игра',
      target: fg.target,
      args: fg.args ?? null,
      coverPath: fg.coverPath ?? null,
      coverData: fg.coverData ?? null,
      featured: true,
      featuredIndex: idx,
      featuredItem: fg,
    }));

    const pickedDiscovered = selectDisplayedGames(unpinnedDiscoveredGames, gameFilter);
    const discoveredEntries: DisplayedGameEntry[] = pickedDiscovered.map((g, idx) => ({
      id: g.appId || `game-${g.name}-${idx}`,
      appId: g.appId,
      name: g.name,
      launcher: g.launcher,
      target: g.target,
      args: null,
      coverPath: g.coverPath ?? null,
      coverData: g.coverData ?? null,
      featured: false,
      featuredIndex: -1,
    }));

    return [...pinnedEntries, ...discoveredEntries];
  }, [featuredGames, unpinnedDiscoveredGames, gameFilter]);

  // Idle pre-warm top 6 recent/pinned game covers after boot
  useEffect(() => {
    if (sortedGames.length === 0 && featuredGames.length === 0) return;
    const timer = window.setTimeout(() => {
      if (!mountedRef.current) return;
      const paths: string[] = [];
      for (const fg of featuredGames) {
        if (!fg.coverData && fg.coverPath) paths.push(fg.coverPath);
      }
      for (const g of selectDisplayedGames(sortedGames, 'recent').slice(0, 6)) {
        if (!g.coverData && g.coverPath) paths.push(g.coverPath);
      }
      for (const path of paths) {
        if (requestedCoversRef.current.has(path)) continue;
        requestedCoversRef.current.add(path);
        loadGameCover(path)
          .then((uri) => {
            if (!uri || !mountedRef.current) {
              requestedCoversRef.current.delete(path);
              return;
            }
            setLoadedCovers((prev) => (prev[path] === uri ? prev : { ...prev, [path]: uri }));
          })
          .catch(() => {
            requestedCoversRef.current.delete(path);
          });
      }
    }, 2200);
    return () => window.clearTimeout(timer);
  }, [sortedGames, featuredGames]);

  // Lazy load remaining game covers AFTER the space slide finishes
  useEffect(() => {
    if (!startVisible || !isGamesLayout) return;
    const toLoad = displayedGames.filter(
      (g) =>
        !g.coverData &&
        Boolean(g.coverPath) &&
        !requestedCoversRef.current.has(g.coverPath!),
    );
    if (toLoad.length === 0) return;

    const deferTimer = window.setTimeout(() => {
      if (!mountedRef.current) return;
      toLoad.forEach((g) => {
        const path = g.coverPath!;
        if (requestedCoversRef.current.has(path)) return;
        requestedCoversRef.current.add(path);
        loadGameCover(path)
          .then((uri) => {
            if (!uri || !mountedRef.current) {
              requestedCoversRef.current.delete(path);
              return;
            }
            setLoadedCovers((prev) => (prev[path] === uri ? prev : { ...prev, [path]: uri }));
          })
          .catch(() => {
            requestedCoversRef.current.delete(path);
          });
      });
    }, 210);

    return () => window.clearTimeout(deferTimer);
  }, [startVisible, isGamesLayout, displayedGames]);

  const openAddGamePopover = useCallback(() => {
    setGameCtx(null);
    setEditingFeaturedId(null);
    setGameAddTab(unpinnedDiscoveredGames.length > 0 ? 'library' : 'custom');
    setGameAddQuery('');
    setGameDraftTitle('');
    setGameDraftTarget('');
    setGameDraftLauncher('Игра');
    setGameDraftCoverPath(null);
    setGameDraftCoverData(null);
    setGameDraftError(null);
    setGameAddOpen(true);
  }, [unpinnedDiscoveredGames.length]);

  const openEditFeaturedGame = useCallback((fg: FeaturedGameItem) => {
    setGameCtx(null);
    setEditingFeaturedId(fg.id);
    setGameAddTab('custom');
    setGameDraftTitle(fg.name);
    setGameDraftTarget(fg.target);
    setGameDraftLauncher(fg.launcher || 'Игра');
    setGameDraftCoverPath(fg.coverPath ?? null);
    setGameDraftCoverData(fg.coverData ?? null);
    setGameDraftError(null);
    setGameAddOpen(true);
  }, []);

  const handlePinDiscoveredGame = useCallback(
    async (g: SteamGame) => {
      try {
        const next = await addFeaturedGame({
          id: `fg-${Date.now()}`,
          name: g.name,
          launcher: g.launcher || 'Игра',
          target: g.target,
          coverPath: g.coverPath ?? null,
          coverData: g.coverData ?? null,
        });
        onSetConfig?.(next);
        onShowToast(`Закреплено в «Играх»: ${g.name}`);
      } catch (err) {
        onShowToast(formatIpcError(err));
      }
    },
    [onSetConfig, onShowToast],
  );

  const handlePinAppAsGame = useCallback(
    async (app: IndexedApp) => {
      try {
        const next = await addFeaturedGame({
          id: `fg-${Date.now()}`,
          name: app.name,
          launcher: 'Приложение',
          target: app.target,
          coverPath: null,
          coverData: null,
        });
        onSetConfig?.(next);
        setGameAddOpen(false);
        onShowToast(`Добавлено в «Игры»: ${app.name}`);
      } catch (err) {
        onShowToast(formatIpcError(err));
      }
    },
    [onSetConfig, onShowToast],
  );

  const handlePickGameCover = useCallback(async () => {
    if (gamePickingCover) return;
    setGamePickingCover(true);
    setGameDraftError(null);
    try {
      const picked = await pickGameCoverImage();
      if (picked) {
        setGameDraftCoverPath(picked.coverPath);
        setGameDraftCoverData(null);
        setLoadedCovers((prev) =>
          prev[picked.coverPath] === picked.previewData
            ? prev
            : { ...prev, [picked.coverPath]: picked.previewData },
        );
      }
    } catch (err) {
      setGameDraftError(formatIpcError(err));
    } finally {
      setGamePickingCover(false);
    }
  }, [gamePickingCover]);

  const handleSaveCustomGame = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      const title = gameDraftTitle.trim();
      const target = gameDraftTarget.trim();
      const launcher = gameDraftLauncher.trim() || 'Игра';
      if (!title || !target) {
        setGameDraftError('Укажите название и путь или команду запуска');
        return;
      }
      setGameSaving(true);
      setGameDraftError(null);
      try {
        const next = editingFeaturedId
          ? await updateFeaturedGame({
              id: editingFeaturedId,
              name: title,
              launcher,
              target,
              coverPath: gameDraftCoverPath,
              coverData: gameDraftCoverData,
              clearCover: !gameDraftCoverPath && !gameDraftCoverData,
            })
          : await addFeaturedGame({
              id: `fg-${Date.now()}`,
              name: title,
              launcher,
              target,
              coverPath: gameDraftCoverPath,
              coverData: gameDraftCoverData,
            });
        onSetConfig?.(next);
        setGameAddOpen(false);
        setEditingFeaturedId(null);
        onShowToast(editingFeaturedId ? `Обновлено: ${title}` : `Добавлено в «Игры»: ${title}`);
      } catch (err) {
        setGameDraftError(formatIpcError(err));
      } finally {
        setGameSaving(false);
      }
    },
    [
      editingFeaturedId,
      gameDraftCoverData,
      gameDraftCoverPath,
      gameDraftLauncher,
      gameDraftTarget,
      gameDraftTitle,
      onSetConfig,
      onShowToast,
    ],
  );

  const openGameCardContextMenu = useCallback(
    (e: React.MouseEvent, entry: DisplayedGameEntry) => {
      e.preventDefault();
      e.stopPropagation();
      setGameAddOpen(false);
      setGameCtx({ x: e.clientX, y: e.clientY, entry });
    },
    [],
  );

  const launchGameEntry = useCallback(
    (entry: DisplayedGameEntry) => {
      const targetKey = entry.target.trim().toLowerCase();
      const frecKey =
        !entry.featured && entry.appId.trim()
          ? `game:${entry.appId.trim().toLowerCase()}`
          : targetKey;
      ipc('launch_item', {
        target: entry.target,
        args: entry.args ?? null,
        asAdmin: false,
        closeStart: true,
      })
        .then(() => {
          if (frecKey) {
            recordFrecency(frecKey)
              .then((next) => onSetConfig?.(next))
              .catch(() => {});
          }
        })
        .catch(() => onShowToast(`Не удалось запустить ${entry.name}`));
    },
    [onSetConfig, onShowToast],
  );

  const activeGameCtxSource = gameCtx ?? lastGameCtxRef.current;
  const gameCtxEntries = useMemo<UnifiedContextEntry[]>(() => {
    if (!activeGameCtxSource) return [];
    const { entry } = activeGameCtxSource;
    const list: UnifiedContextEntry[] = [
      {
        kind: 'item',
        id: 'play',
        label: 'Играть',
        icon: <PlaySmallIcon className="ic14" />,
        onSelect: () => {
          setGameCtx(null);
          launchGameEntry(entry);
        },
      },
    ];

    if (entry.featured && entry.featuredItem) {
      const fg = entry.featuredItem;
      list.push({
        kind: 'item',
        id: 'edit-game',
        label: 'Изменить / Обложка',
        icon: <EditIcon className="ic14" />,
        onSelect: () => openEditFeaturedGame(fg),
      });
      if (entry.featuredIndex > 0) {
        list.push({
          kind: 'item',
          id: 'move-left',
          label: 'Сдвинуть влево',
          icon: <ChevronLeftIcon className="ic14" />,
          onSelect: () => {
            setGameCtx(null);
            reorderFeaturedGames(entry.featuredIndex, entry.featuredIndex - 1)
              .then((next) => onSetConfig?.(next))
              .catch((err) => onShowToast(formatIpcError(err)));
          },
        });
      }
      if (entry.featuredIndex >= 0 && entry.featuredIndex < featuredGames.length - 1) {
        list.push({
          kind: 'item',
          id: 'move-right',
          label: 'Сдвинуть вправо',
          icon: <ChevronRightIcon className="ic14" />,
          onSelect: () => {
            setGameCtx(null);
            reorderFeaturedGames(entry.featuredIndex, entry.featuredIndex + 1)
              .then((next) => onSetConfig?.(next))
              .catch((err) => onShowToast(formatIpcError(err)));
          },
        });
      }
      list.push({
        kind: 'item',
        id: 'copy-target',
        label: 'Скопировать цель',
        icon: <CopyIcon className="ic14" />,
        onSelect: () => {
          setGameCtx(null);
          ipc('copy_to_clipboard', { text: entry.target })
            .then(() => onShowToast('Скопировано'))
            .catch((err) => onShowToast(formatIpcError(err)));
        },
      });
      list.push({ kind: 'separator', id: 'sep-remove' });
      list.push({
        kind: 'item',
        id: 'remove-featured',
        label: 'Убрать из «Игр»',
        icon: <TrashIcon className="ic14" />,
        danger: true,
        onSelect: () => {
          setGameCtx(null);
          removeFeaturedGame(fg.id)
            .then((next) => {
              onSetConfig?.(next);
              onShowToast(`Убрано: ${fg.name}`);
            })
            .catch((err) => onShowToast(formatIpcError(err)));
        },
      });
    } else {
      list.push({
        kind: 'item',
        id: 'pin-featured',
        label: 'Закрепить вверху',
        icon: <PinIcon className="ic14" />,
        onSelect: () => {
          setGameCtx(null);
          void handlePinDiscoveredGame({
            appId: entry.appId,
            name: entry.name,
            launcher: entry.launcher,
            target: entry.target,
            coverPath: entry.coverPath,
            coverData: entry.coverData,
            lastUpdated: 0,
            lastPlayed: 0,
          });
        },
      });
      list.push({
        kind: 'item',
        id: 'copy-target',
        label: 'Скопировать цель',
        icon: <CopyIcon className="ic14" />,
        onSelect: () => {
          setGameCtx(null);
          ipc('copy_to_clipboard', { text: entry.target })
            .then(() => onShowToast('Скопировано'))
            .catch((err) => onShowToast(formatIpcError(err)));
        },
      });
    }
    return list;
  }, [
    activeGameCtxSource,
    featuredGames.length,
    handlePinDiscoveredGame,
    launchGameEntry,
    onSetConfig,
    onShowToast,
    openEditFeaturedGame,
  ]);

  const isMacFinderTile = useCallback(
    (item: PinItem) =>
      isMac &&
      (item.id === 'p-finder' || item.target.trim().toLowerCase().endsWith('/finder.app')),
    [isMac],
  );

  const handlePinTileClick = useCallback(
    (item: PinItem, eventShift: boolean) => {
      if (typeof performance !== 'undefined' && performance.now() < suppressClickUntilRef.current) {
        return;
      }
      if (editMode) return;
      if (item.kind === 'folder') {
        if (eventShift || shiftHeld) {
          (onOpenFolderInStart ?? onOpenFolderInExplorer)(item.target);
        } else {
          onOpenFolder(item.target);
        }
        return;
      }
      if (isMacFinderTile(item)) {
        if (eventShift || shiftHeld) {
          onLaunchPin(item);
        } else {
          onOpenFolder('~');
        }
        return;
      }
      onLaunchPin(item);
    },
    [
      editMode,
      isMacFinderTile,
      shiftHeld,
      onOpenFolder,
      onOpenFolderInStart,
      onOpenFolderInExplorer,
      onLaunchPin,
    ],
  );

  // Always-on pointer-based pin reordering (6px threshold, Main <-> Bottom & Hero <-> Compact <-> Small, immune to Tauri v2 dragDropEnabled)
  const handlePinPointerDown = (
    e: React.PointerEvent<HTMLElement>,
    spaceKey: string,
    idx: number,
    itemId: string,
    fromSection: TileSection | null,
    label: string,
  ) => {
    if (e.button !== 0 || typeof window === 'undefined') return;
    const targetEl = e.target as HTMLElement | null;
    if (targetEl && targetEl.closest('button, input, select, textarea, a')) {
      return;
    }
    window.getSelection?.()?.removeAllRanges();
    if (pointerDragCleanupRef.current) {
      pointerDragCleanupRef.current();
      pointerDragCleanupRef.current = null;
    }

    const startX = e.clientX;
    const startY = e.clientY;
    let active = false;
    let currentOverIdx: number | null = null;
    let currentOverId: string | null = null;
    let currentOverSection: TileSection | null = null;
    let lastX = startX;
    let lastY = startY;

    const positionGhost = (x: number, y: number) => {
      const ghost = dragGhostRef.current;
      if (ghost) {
        ghost.style.transform = `translate3d(${Math.round(x + 12)}px, ${Math.round(y + 12)}px, 0)`;
      }
    };

    const onMove = (ev: PointerEvent) => {
      lastX = ev.clientX;
      lastY = ev.clientY;
      if (!active) {
        if (!hasExceededDragThreshold(startX, startY, ev.clientX, ev.clientY)) {
          return;
        }
        active = true;
        ev.preventDefault();
        if (typeof window !== 'undefined') {
          window.getSelection?.()?.removeAllRanges();
        }
        if (typeof document !== 'undefined') {
          document.body.classList.add('is-reordering-pins');
        }
        setActiveDrag({
          spaceKey,
          fromIdx: idx,
          fromId: itemId,
          fromSection,
          overIdx: null,
          overId: null,
          overSection: null,
          label,
        });
        requestAnimationFrame(() => positionGhost(lastX, lastY));
      } else {
        positionGhost(ev.clientX, ev.clientY);
      }

      const hit =
        typeof document !== 'undefined' ? document.elementFromPoint(ev.clientX, ev.clientY) : null;
      const dropTile = hit?.closest?.<HTMLElement>('[data-drag-space][data-drag-idx]');
      let nextOverIdx: number | null = null;
      let nextOverId: string | null = null;
      let nextOverSection: TileSection | null = null;

      if (dropTile && dropTile.dataset.dragSpace === spaceKey) {
        const parsed = Number.parseInt(dropTile.dataset.dragIdx ?? '', 10);
        const targetId = dropTile.dataset.dragId || null;
        const rawSec = dropTile.dataset.dragSection;
        const targetSec: TileSection | null =
          rawSec === 'main' || rawSec === 'bottom' ? rawSec : null;
        if (spaceKey !== 'game_combos' && targetId && targetId !== itemId) {
          nextOverIdx = Number.isInteger(parsed) ? parsed : null;
          nextOverId = targetId;
          nextOverSection = targetSec;
        } else if (spaceKey === 'game_combos' && Number.isInteger(parsed) && parsed !== idx) {
          nextOverIdx = parsed;
          nextOverId = targetId;
        }
      } else if (spaceKey !== 'game_combos') {
        const dropZone = hit?.closest?.<HTMLElement>('[data-drop-space][data-drop-section]');
        if (dropZone && dropZone.dataset.dropSpace === spaceKey) {
          const zoneSec: TileSection | null =
            dropZone.dataset.dropSection === 'bottom'
              ? 'bottom'
              : dropZone.dataset.dropSection === 'main'
                ? 'main'
                : null;
          if (zoneSec && zoneSec !== fromSection) {
            nextOverSection = zoneSec;
          }
        }
      }

      if (
        nextOverIdx !== currentOverIdx ||
        nextOverId !== currentOverId ||
        nextOverSection !== currentOverSection
      ) {
        currentOverIdx = nextOverIdx;
        currentOverId = nextOverId;
        currentOverSection = nextOverSection;
        setActiveDrag({
          spaceKey,
          fromIdx: idx,
          fromId: itemId,
          fromSection,
          overIdx: nextOverIdx,
          overId: nextOverId,
          overSection: nextOverSection,
          label,
        });
      }
    };

    const cleanup = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onCancel);
      if (typeof document !== 'undefined') {
        document.body.classList.remove('is-reordering-pins');
      }
      pointerDragCleanupRef.current = null;
    };

    const onCancel = () => {
      cleanup();
      if (active) {
        setActiveDrag(null);
      }
    };

    const onUp = () => {
      cleanup();
      if (!active) return;
      suppressClickUntilRef.current =
        typeof performance !== 'undefined' ? performance.now() + 260 : 0;
      setActiveDrag(null);

      if (spaceKey === 'game_combos') {
        const req = computePointerReorderRequest(
          { spaceKey, idx },
          currentOverIdx !== null ? { spaceKey, idx: currentOverIdx } : null,
        );
        if (req) {
          onOptimisticReorder?.(req.space, req.fromIdx, req.toIdx);
          ipc<TestBarConfig>('reorder_pins', req)
            .then((updated) => {
              if (updated) onSetConfig?.(updated);
            })
            .catch(() => {
              ipc<TestBarConfig>('get_config')
                .then((fresh) => {
                  if (fresh) onSetConfig?.(fresh);
                })
                .catch(() => {});
              onShowToast('Не удалось изменить порядок');
            });
        }
        return;
      }

      if (itemId && (currentOverId || (currentOverSection && currentOverSection !== fromSection))) {
        const moveReq: MovePinInSpaceParams = {
          space: spaceKey,
          fromId: itemId,
          toId: currentOverId ?? null,
          targetSection: currentOverSection ?? fromSection ?? 'main',
        };
        onOptimisticMovePin?.(moveReq);
        movePinInSpace(moveReq)
          .then((updated) => {
            if (updated) onSetConfig?.(updated);
          })
          .catch(() => {
            ipc<TestBarConfig>('get_config')
              .then((fresh) => {
                if (fresh) onSetConfig?.(fresh);
              })
              .catch(() => {});
            onShowToast('Не удалось изменить порядок');
          });
      }
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onCancel);
    pointerDragCleanupRef.current = cleanup;
  };

  const getDragClasses = (spaceKey: string, idx: number, itemId?: string): string => {
    if (!activeDrag || activeDrag.spaceKey !== spaceKey) return '';
    if (spaceKey === 'game_combos') {
      if (activeDrag.fromIdx === idx) return ' is-dragging';
      if (activeDrag.overIdx === idx) return ' drag-over';
      return '';
    }
    if (itemId && activeDrag.fromId === itemId) return ' is-dragging';
    if (itemId && activeDrag.overId === itemId) return ' drag-over';
    return '';
  };

  const makeDragProps = (
    spaceKey: string,
    idx: number,
    itemId: string,
    section: TileSection | null,
    label: string,
  ) => ({
    'data-drag-space': spaceKey,
    'data-drag-idx': idx,
    'data-drag-id': itemId,
    'data-drag-section': section ?? '',
    onPointerDown: (e: React.PointerEvent<HTMLElement>) =>
      handlePinPointerDown(e, spaceKey, idx, itemId, section, label),
  });

  const renderEmptyStrip = (message: string) => (
    <div className="space-empty-inline">
      <span>{message}</span>
      <button type="button" className="pin-any-btn" onClick={onOpenDrawer}>
        <PlusIcon className="ic12" />
        <span>Добавить</span>
      </button>
    </div>
  );

  const resolveEffectiveTileSize = (item: PinItem): TileSize => {
    if (item.tileSize === 'hero' || item.tileSize === 'compact' || item.tileSize === 'small') {
      return item.tileSize;
    }
    const fallback = config?.defaultTileSize;
    if (fallback === 'hero' || fallback === 'compact' || fallback === 'small') {
      return fallback;
    }
    return 'compact';
  };

  const renderTileGlyph = (item: PinItem, size: 'hero' | 'compact' | 'small' | 'quick') => {
    const iconSizeClass =
      size === 'hero' ? 'ic24' : size === 'compact' || size === 'small' ? 'ic20' : 'ic18';
    const imgClass =
      size === 'hero'
        ? 'native-ic-lg custom-tile-img'
        : size === 'compact' || size === 'small'
          ? 'native-ic custom-tile-img'
          : 'native-ic-sm custom-tile-img';

    if (item.customIcon === 'custom_image' && item.iconData) {
      return <img src={item.iconData} alt="" className={imgClass} draggable={false} />;
    }
    const customSvg = item.customIcon ? renderCustomTileIcon(item.customIcon, iconSizeClass) : null;
    if (customSvg) {
      return customSvg;
    }
    const nativeIc = resolveIconForPin(item);
    if (nativeIc) {
      const nativeClass =
        size === 'hero'
          ? 'native-ic-lg'
          : size === 'compact' || size === 'small'
            ? 'native-ic'
            : 'native-ic-sm';
      return <img src={nativeIc} alt="" className={nativeClass} draggable={false} />;
    }
    const fallbackPx = size === 'hero' ? 24 : size === 'compact' || size === 'small' ? 20 : 17;
    return (
      <FallbackAppIcon
        iconKey={item.iconKey}
        kind={item.kind}
        target={item.target}
        size={fallbackPx}
        color={item.customColor ?? undefined}
      />
    );
  };

  const renderTile = (item: PinItem, idx: number, spaceKey: string) => {
    const effectiveSize = resolveEffectiveTileSize(item);
    const isSmall = effectiveSize === 'small';
    const running = isRunning(item);
    const customRgb = resolveCustomColorRgb(item.customColor);
    const isFolder = item.kind === 'folder';
    const isFile = item.kind === 'file';
    const itemSection: TileSection = item.section === 'bottom' ? 'bottom' : 'main';
    const honestAlt = isFolder || isMacFinderTile(item)
      ? getFolderShiftLabel(effectivePlatform)
      : getHonestShiftBadge(item, effectivePlatform);

    const tileStyle: React.CSSProperties = {
      ['--tile-rgb' as string]: customRgb || item.accentRgb || '139,150,248',
      ...(customRgb ? { ['--tile-custom-rgb' as string]: customRgb } : {}),
    } as React.CSSProperties;

    const isCustomImg = item.customIcon === 'custom_image' && Boolean(item.iconData);
    const icBoxCls = [
      'tile-ic',
      isFolder && !isCustomImg ? 'is-folder-ic' : '',
      isFile && !isCustomImg ? 'is-file-ic' : '',
    ]
      .filter(Boolean)
      .join(' ');

    return (
      <div
        key={item.id || `tile-${spaceKey}-${item.title}-${idx}`}
        role="button"
        tabIndex={0}
        className={`app-tile ${effectiveSize}${customRgb ? ' has-custom-color' : ''}${getDragClasses(spaceKey, idx, item.id)}`}
        style={tileStyle}
        title={isSmall ? item.title : undefined}
        onMouseMove={trackTilePointer}
        {...makeDragProps(spaceKey, idx, item.id, itemSection, item.title)}
        onClick={(e) => handlePinTileClick(item, e.shiftKey)}
        onKeyDown={(e) => {
          if (e.target === e.currentTarget && isActivateKey(e)) {
            e.preventDefault();
            handlePinTileClick(item, e.shiftKey);
          }
        }}
        onContextMenu={(e) => onOpenTileContext(e, item, spaceKey)}
      >
        {editMode && (
          <button
            type="button"
            className={`tile-del${isSmall ? ' tile-del-sm' : ''}`}
            title="Открепить"
            aria-label={`Открепить ${item.title}`}
            onClick={(e) => {
              e.stopPropagation();
              ipc<TestBarConfig>('remove_pin', { space: spaceKey, itemId: item.id })
                .then((updated) => onSetConfig?.(updated))
                .catch(() => onShowToast('Не удалось открепить элемент'));
            }}
          >
            <XIcon10 />
          </button>
        )}
        <div className={icBoxCls}>
          {renderTileGlyph(item, effectiveSize)}
          {running && <span className="run-pill" aria-hidden="true" />}
        </div>
        <div className="tile-meta">
          <div className="tile-name">{item.title}</div>
          {!isSmall && (
            <div className={`tile-sub ${honestAlt ? 'has-alt' : ''}`}>
              {shiftHeld && honestAlt ? honestAlt : item.subtitle}
            </div>
          )}
        </div>
      </div>
    );
  };

  const renderQuickLink = (item: PinItem, idx: number, spaceKey: string) => {
    const customRgb = resolveCustomColorRgb(item.customColor);
    const isFolder = item.kind === 'folder';
    const isFile = item.kind === 'file';
    const isCustomImg = item.customIcon === 'custom_image' && Boolean(item.iconData);
    const itemSection: TileSection = item.section === 'bottom' ? 'bottom' : 'main';
    const honestAlt = isFolder || isMacFinderTile(item)
      ? getFolderShiftLabel(effectivePlatform)
      : getHonestShiftBadge(item, effectivePlatform);
    const qIcCls = [
      'qlink-ic',
      isFolder && !isCustomImg ? 'is-folder-ic' : '',
      isFile && !isCustomImg ? 'is-file-ic' : '',
    ]
      .filter(Boolean)
      .join(' ');
    return (
      <div
        key={item.id || `tile-${spaceKey}-${item.title}-${idx}`}
        role="button"
        tabIndex={0}
        className={`qlink${customRgb ? ' has-custom-color' : ''}${getDragClasses(spaceKey, idx, item.id)}`}
        style={
          customRgb
            ? ({ ['--tile-custom-rgb' as string]: customRgb } as React.CSSProperties)
            : undefined
        }
        {...makeDragProps(spaceKey, idx, item.id, itemSection, item.title)}
        onClick={(e) => handlePinTileClick(item, e.shiftKey)}
        onKeyDown={(e) => {
          if (e.target === e.currentTarget && isActivateKey(e)) {
            e.preventDefault();
            handlePinTileClick(item, e.shiftKey);
          }
        }}
        onContextMenu={(e) => onOpenTileContext(e, item, spaceKey)}
      >
        {editMode && (
          <button
            type="button"
            className="tile-del tile-del-sm"
            title="Открепить"
            aria-label={`Открепить ${item.title}`}
            onClick={(e) => {
              e.stopPropagation();
              ipc<TestBarConfig>('remove_pin', { space: spaceKey, itemId: item.id })
                .then((updated) => onSetConfig?.(updated))
                .catch(() => onShowToast('Не удалось открепить элемент'));
            }}
          >
            <XIcon10 />
          </button>
        )}
        <span className={qIcCls}>{renderTileGlyph(item, 'quick')}</span>
        <div className="qlink-meta">
          <div className="qlink-name">{item.title}</div>
          <div className={`qlink-sub ${shiftHeld && honestAlt ? 'alt-on' : ''}`}>
            {shiftHeld && honestAlt ? honestAlt : item.subtitle}
          </div>
        </div>
      </div>
    );
  };

  const { renderWidgetById } = useSpaceWidgetCards({
    platform: effectivePlatform,
    space,
    config,
    games,
    apps,
    audio,
    media,
    telem,
    clips,
    periphs,
    periphsRefreshing,
    weather,
    weatherRefreshing,
    network,
    quickToggles,
    spaceWidgets,
    isGamesLayout,
    editMode,
    startVisible,
    startAnimSettled,
    iconMap,
    onSetAudio,
    onSetMedia,
    onSetTelem,
    onSetClips,
    onSetNetwork,
    onSetQuickToggles,
    onRefreshWeather,
    onRefreshPeriphs,
    onResolveIconKeys,
    onSetConfig,
    onAudioDragStateChange,
    onHideBatteryDevice,
    onShowToast,
    onLaunchPin,
    onOpenTileContext,
    getDragClasses,
    makeDragProps,
    suppressClickUntilRef,
  });

  const applyWidgetLayout = async (
    nextWidgets: SpaceWidgetId[],
    nextHeaderWidgets: SpaceHeaderWidget[],
  ) => {
    if (savingWidgets) return;
    setSavingWidgets(true);
    try {
      if (onSetSpaceWidgetLayout) {
        await onSetSpaceWidgetLayout(activeSpace.id, nextWidgets, nextHeaderWidgets);
      } else if (isTauri()) {
        const updated = await setSpaceWidgetLayout(activeSpace.id, nextWidgets, nextHeaderWidgets);
        onSetConfig?.(updated);
      } else {
        await onSetSpaceWidgets(activeSpace.id, nextWidgets);
        if (config && onSetConfig) {
          onSetConfig({
            ...config,
            spaces: config.spaces.map((s) =>
              s.id === activeSpace.id
                ? { ...s, widgets: nextWidgets, headerWidgets: nextHeaderWidgets }
                : s,
            ),
          });
        }
      }
    } catch {
      onShowToast('Не удалось обновить виджеты');
    } finally {
      setSavingWidgets(false);
    }
  };

  const handleSetWidgetPlacement = (
    widgetId: SpaceWidgetId,
    placement: SpaceWidgetPlacement,
    side?: HeaderWidgetSide,
  ) => {
    const next = setSpaceWidgetPlacement(spaceWidgets, spaceHeaderWidgets, widgetId, placement, side);
    void applyWidgetLayout(next.widgets, next.headerWidgets);
  };

  const handleSetHeaderWidgetSide = (widgetId: SpaceWidgetId, side: HeaderWidgetSide) => {
    const nextHeaderWidgets = setHeaderWidgetSide(spaceHeaderWidgets, widgetId, side);
    void applyWidgetLayout(spaceWidgets, nextHeaderWidgets);
  };

  const handleMoveWidgetGroup = (
    widgetId: SpaceWidgetId,
    placement: 'top' | 'side',
    direction: 'up' | 'down',
  ) => {
    if (placement === 'top') {
      const nextHeaderWidgets = moveHeaderWidget(spaceHeaderWidgets, widgetId, direction);
      if (
        nextHeaderWidgets.length === spaceHeaderWidgets.length &&
        nextHeaderWidgets.every((w, i) => w.id === spaceHeaderWidgets[i]?.id)
      ) {
        return;
      }
      void applyWidgetLayout(spaceWidgets, nextHeaderWidgets);
      return;
    }
    const nextWidgets = moveSpaceWidget(spaceWidgets, widgetId, direction);
    if (nextWidgets.every((w, i) => w === spaceWidgets[i])) return;
    void applyWidgetLayout(nextWidgets, spaceHeaderWidgets);
  };

  const orderedWidgetCatalog = useMemo(() => {
    const sideEnabled = spaceWidgets
      .map((id) => supportedWidgetCatalog.find((w) => w.id === id))
      .filter((w): w is (typeof supportedWidgetCatalog)[number] => Boolean(w));
    const sideSet = new Set(spaceWidgets);
    const topEnabled = spaceHeaderWidgets
      .filter((hw) => !sideSet.has(hw.id))
      .map((hw) => supportedWidgetCatalog.find((w) => w.id === hw.id))
      .filter((w): w is (typeof supportedWidgetCatalog)[number] => Boolean(w));
    const activeSet = new Set<SpaceWidgetId>([
      ...spaceWidgets,
      ...spaceHeaderWidgets.map((hw) => hw.id),
    ]);
    const disabled = supportedWidgetCatalog.filter((w) => !activeSet.has(w.id));
    return [...sideEnabled, ...topEnabled, ...disabled];
  }, [spaceWidgets, spaceHeaderWidgets, supportedWidgetCatalog]);

  const dragGhost =
    activeDrag && typeof document !== 'undefined'
      ? createPortal(
          <div ref={dragGhostRef} className="pin-drag-ghost" aria-hidden="true">
            {activeDrag.label}
          </div>,
          document.body,
        )
      : null;

  const panelClass = `space-panel space-layout${rapidSwitch ? ' rapid' : ''}${spaceDir === 0 ? ' is-initial' : ''}${hasWidgets ? '' : ' no-widgets'}`;
  const panelStyle = { ['--space-dir' as string]: spaceDir } as React.CSSProperties;

  const renderSpaceActionButtons = () => (
    <div className="sec-actions">
      <button
        type="button"
        className={`sec-act sec-act-widgets ${widgetBuilderOpen ? 'active' : ''}`}
        aria-expanded={widgetBuilderOpen}
        onClick={() => onToggleWidgetBuilder(!widgetBuilderOpen)}
      >
        <SlidersIcon className="ic12" />
        <span>Виджеты</span>
      </button>
      <button type="button" className="sec-act sec-act-ic" onClick={onOpenDrawer}>
        <PlusIcon className="ic12" />
        <span>Добавить</span>
      </button>
    </div>
  );

  const items = activeSpace.items ?? [];
  const { mainItems, bottomItems } = partitionSpaceItemsBySection(items);
  const showBottomDock = bottomItems.length > 0 || editMode;
  const bottomDockTitle = activeSpace.bottomSectionTitle?.trim() || 'Быстрый доступ';
  const gamesDockTitle =
    activeSpace.bottomSectionTitle?.trim() || 'Лаунчеры и закреплённое';
  const isDroppingToMain =
    activeDrag?.spaceKey === activeSpace.id &&
    !activeDrag.overId &&
    activeDrag.overSection === 'main' &&
    activeDrag.fromSection === 'bottom';
  const isDroppingToBottom =
    activeDrag?.spaceKey === activeSpace.id &&
    !activeDrag.overId &&
    activeDrag.overSection === 'bottom' &&
    activeDrag.fromSection !== 'bottom';

  const leftColumnCard = isGamesLayout ? (
    <BentoSpotCard bentoIndex={0} className="space-card-flex">
      <div className="sec-row" style={{ marginBottom: 9 }}>
        <div className="games-head-left">
          <span className="sec-title">{activeSpace.name}</span>
          <div className="mini-tabs">
            <button
              type="button"
              className={`mini-tab ${gameFilter === 'recent' ? 'active' : ''}`}
              onClick={() => setGameFilter('recent')}
            >
              Недавние ({recentGamesCount})
            </button>
            <button
              type="button"
              className={`mini-tab ${gameFilter === 'all' ? 'active' : ''}`}
              onClick={() => setGameFilter('all')}
            >
              Все игры ({allGamesCount})
            </button>
          </div>
        </div>
        <div className="sec-actions">
          <button
            type="button"
            className={`sec-act sec-act-add-game ${gameAddOpen ? 'active' : ''}`}
            aria-expanded={gameAddOpen}
            onClick={openAddGamePopover}
          >
            <PlusIcon className="ic12" />
            <span>Игра</span>
          </button>
          <button
            type="button"
            className={`sec-act sec-act-widgets ${widgetBuilderOpen ? 'active' : ''}`}
            aria-expanded={widgetBuilderOpen}
            onClick={() => onToggleWidgetBuilder(!widgetBuilderOpen)}
          >
            <SlidersIcon className="ic12" />
            <span>Виджеты</span>
          </button>
          <button type="button" className="sec-act sec-act-ic" onClick={onOpenDrawer}>
            <PlusIcon className="ic12" />
            <span>Добавить</span>
          </button>
        </div>
      </div>

      <div className="games-scroll">
        {displayedGames.length === 0 ? (
          <div className="games-empty">
            <div>Игры пока не найдены — закрепите любую игру вручную</div>
            <button
              type="button"
              className="pin-any-btn primary"
              style={{ marginTop: 10 }}
              onClick={openAddGamePopover}
            >
              <PlusIcon className="ic12" />
              <span>Добавить игру</span>
            </button>
          </div>
        ) : (
          <div className="games-grid">
            {displayedGames.map((g, idx) => {
              const coverSrc = toSafeCssImageUri(
                (g.coverPath ? loadedCovers[g.coverPath] : null) || g.coverData || null,
              );
              const launchGame = () => launchGameEntry(g);

              return (
                <div
                  key={`${g.featured ? 'fg' : 'auto'}-${g.id}-${idx}`}
                  role="button"
                  tabIndex={0}
                  className={`game-card${g.featured ? ' is-featured' : ''}`}
                  onPointerEnter={(e) => {
                    if (!reducedMotion) e.currentTarget.classList.add('tilting');
                  }}
                  onPointerMove={(e) => {
                    if (reducedMotion) return;
                    const rect = e.currentTarget.getBoundingClientRect();
                    const tilt = computeGameCardTilt(e.clientX, e.clientY, rect, false);
                    e.currentTarget.style.setProperty('--gx', `${tilt.gxPct}%`);
                    e.currentTarget.style.setProperty('--gy', `${tilt.gyPct}%`);
                    e.currentTarget.style.setProperty('--rx', `${tilt.rotateXDeg}deg`);
                    e.currentTarget.style.setProperty('--ry', `${tilt.rotateYDeg}deg`);
                  }}
                  onPointerLeave={(e) => {
                    e.currentTarget.classList.remove('tilting');
                    e.currentTarget.style.setProperty('--rx', '0deg');
                    e.currentTarget.style.setProperty('--ry', '0deg');
                  }}
                  onClick={launchGame}
                  onContextMenu={(e) => openGameCardContextMenu(e, g)}
                  onKeyDown={(e) => {
                    if (e.target === e.currentTarget && isActivateKey(e)) {
                      e.preventDefault();
                      launchGame();
                    }
                  }}
                >
                  <div
                    className="game-bg"
                    style={{
                      backgroundImage: coverSrc
                        ? `url("${coverSrc}")`
                        : 'linear-gradient(135deg, #1E2434, #0F121A)',
                    }}
                  />
                  <div className="game-grad" />
                  <div className="game-sheen" />
                  {g.featured && (
                    <span className="game-card-pinned-badge" title="Закреплённая игра">
                      <PinIcon size={11} />
                      <span>Закреплено</span>
                    </span>
                  )}
                  <button
                    type="button"
                    className="game-card-more-btn"
                    aria-label={`Действия для ${g.name}`}
                    title="Меню игры"
                    onClick={(e) => openGameCardContextMenu(e, g)}
                  >
                    <EditIcon className="ic12" />
                  </button>
                  <span className="game-play">
                    <PlayTriangleIcon size={10} />
                    <span>Играть</span>
                  </span>
                  <div className="game-info">
                    <div className="game-title">{g.name}</div>
                    <div className="game-meta">{g.launcher}</div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      <div
        className={`space-dock-foot${isDroppingToBottom ? ' is-drop-target' : ''}`}
        data-drop-space={activeSpace.id}
        data-drop-section="bottom"
      >
        <div className="sec-row" style={{ marginBottom: 7 }}>
          <span className="sec-title">{gamesDockTitle}</span>
          {editMode && (
            <button
              type="button"
              className="dock-add-btn"
              title="Добавить элемент"
              aria-label="Добавить элемент"
              onClick={onOpenDrawer}
            >
              <PlusIcon className="ic12" />
            </button>
          )}
        </div>
        {items.length === 0 ? (
          renderEmptyStrip('Нет закреплённых элементов')
        ) : (
          <div className="qlinks-grid qlinks-scroll">
            {items.map((item, idx) => renderQuickLink(item, idx, activeSpace.id))}
          </div>
        )}
      </div>
    </BentoSpotCard>
  ) : (
    <BentoSpotCard bentoIndex={0} className="space-card-flex">
      <div className="sec-row">
        <span className="sec-title">{activeSpace.name}</span>
        {renderSpaceActionButtons()}
      </div>

      {items.length === 0 && !editMode ? (
        <div className="custom-empty">
          <div className="custom-empty-title">Пока пусто</div>
          <div className="custom-empty-sub">
            Закрепите сюда программы, папки, файлы или ссылки.
          </div>
          <button type="button" className="pin-any-btn primary" onClick={onOpenDrawer}>
            <PlusIcon className="ic12" />
            <span>Добавить элементы</span>
          </button>
        </div>
      ) : (
        <>
          <div
            className={`space-scroll-main${isDroppingToMain ? ' is-drop-target' : ''}`}
            data-drop-space={activeSpace.id}
            data-drop-section="main"
          >
            {mainItems.length === 0 ? (
              <div className="custom-empty">
                <div className="custom-empty-title">Пока пусто</div>
                <div className="custom-empty-sub">
                  Закрепите сюда программы, папки, файлы или ссылки.
                </div>
                <button type="button" className="pin-any-btn primary" onClick={onOpenDrawer}>
                  <PlusIcon className="ic12" />
                  <span>Добавить элементы</span>
                </button>
              </div>
            ) : (
              <div className="mixed-tile-grid">
                {mainItems.map((p, i) => renderTile(p, i, activeSpace.id))}
              </div>
            )}
          </div>

          {showBottomDock && (
            <div
              className={`space-dock-foot${isDroppingToBottom ? ' is-drop-target' : ''}`}
              data-drop-space={activeSpace.id}
              data-drop-section="bottom"
            >
              <div className="sec-row" style={{ marginBottom: 7 }}>
                <span className="sec-title">{bottomDockTitle}</span>
                {editMode && (
                  <button
                    type="button"
                    className="dock-add-btn"
                    title="Добавить элемент"
                    aria-label="Добавить элемент"
                    onClick={onOpenDrawer}
                  >
                    <PlusIcon className="ic12" />
                  </button>
                )}
              </div>
              {bottomItems.length === 0 ? (
                <div className="dock-foot-empty">Нет закреплённых элементов</div>
              ) : (
                <div className="qlinks-grid qlinks-scroll">
                  {bottomItems.map((item, idx) => renderQuickLink(item, idx, activeSpace.id))}
                </div>
              )}
            </div>
          )}
        </>
      )}
    </BentoSpotCard>
  );

  return (
    <>
      <div key={space} className={panelClass} style={panelStyle}>
        <div className="bento-col">{leftColumnCard}</div>

        {hasWidgets && (
          <div
            className={`bento-col widgets-col${shouldEnableRightColumnScroll(spaceWidgets.length) ? ' widgets-scrollable' : ''}`}
          >
            {spaceWidgets.map((widgetId, idx) => renderWidgetById(widgetId, idx + 1, 'card'))}
          </div>
        )}
      </div>

      {gameAddPresence.mounted && (
        <div
          ref={gameAddPopRef}
          className="game-add-pop"
          data-phase={gameAddPresence.phase}
          role="dialog"
          aria-label={editingFeaturedId ? 'Настроить игру' : 'Добавить игру'}
          onClick={(e) => e.stopPropagation()}
        >
          <div className="space-create-head">
            <span>{editingFeaturedId ? 'Настроить игру' : 'Добавить в «Игры»'}</span>
            <button
              type="button"
              className="tray-ctx-close"
              aria-label="Закрыть окно игры"
              onClick={() => {
                setGameAddOpen(false);
                setEditingFeaturedId(null);
              }}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>

          {!editingFeaturedId && (
            <div className="mini-tabs" style={{ marginBottom: 10 }}>
              <button
                type="button"
                className={`mini-tab ${gameAddTab === 'library' ? 'active' : ''}`}
                onClick={() => setGameAddTab('library')}
              >
                Библиотека ({unpinnedDiscoveredGames.length})
              </button>
              <button
                type="button"
                className={`mini-tab ${gameAddTab === 'apps' ? 'active' : ''}`}
                onClick={() => setGameAddTab('apps')}
              >
                Программы
              </button>
              <button
                type="button"
                className={`mini-tab ${gameAddTab === 'custom' ? 'active' : ''}`}
                onClick={() => setGameAddTab('custom')}
              >
                Своя игра
              </button>
            </div>
          )}

          {!editingFeaturedId && gameAddTab === 'library' && (
            <>
              <input
                type="text"
                className="space-create-input"
                placeholder="Поиск среди найденных игр..."
                value={gameAddQuery}
                onChange={(e) => setGameAddQuery(e.target.value)}
              />
              <div className="game-add-list">
                {unpinnedDiscoveredGames
                  .filter(
                    (g) =>
                      !gameAddQuery.trim() ||
                      g.name.toLowerCase().includes(gameAddQuery.trim().toLowerCase()) ||
                      g.launcher.toLowerCase().includes(gameAddQuery.trim().toLowerCase()),
                  )
                  .slice(0, 40)
                  .map((g) => (
                    <button
                      key={`pick-lib-${g.appId || g.target}`}
                      type="button"
                      className="game-add-row"
                      onClick={() => {
                        void handlePinDiscoveredGame(g);
                      }}
                    >
                      <span className="game-add-row-title">{g.name}</span>
                      <span className="game-add-row-meta">{g.launcher}</span>
                    </button>
                  ))}
                {unpinnedDiscoveredGames.length === 0 && (
                  <div className="games-empty" style={{ padding: '16px 8px' }}>
                    Все найденные игры уже закреплены
                  </div>
                )}
              </div>
            </>
          )}

          {!editingFeaturedId && gameAddTab === 'apps' && (
            <>
              <input
                type="text"
                className="space-create-input"
                placeholder="Поиск среди установленных программ..."
                value={gameAddQuery}
                onChange={(e) => setGameAddQuery(e.target.value)}
              />
              <div className="game-add-list">
                {apps
                  .filter(
                    (a) =>
                      !featuredTargetSet.has(a.target.trim().toLowerCase()) &&
                      (!gameAddQuery.trim() ||
                        a.name.toLowerCase().includes(gameAddQuery.trim().toLowerCase())),
                  )
                  .slice(0, 40)
                  .map((a) => (
                    <button
                      key={`pick-app-${a.target}`}
                      type="button"
                      className="game-add-row"
                      onClick={() => {
                        void handlePinAppAsGame(a);
                      }}
                    >
                      <span className="game-add-row-title">{a.name}</span>
                      <span className="game-add-row-meta">Программа</span>
                    </button>
                  ))}
              </div>
            </>
          )}

          {(editingFeaturedId || gameAddTab === 'custom') && (
            <form className="game-custom-form" onSubmit={handleSaveCustomGame}>
              <input
                type="text"
                className="space-create-input"
                placeholder="Название игры"
                maxLength={64}
                value={gameDraftTitle}
                onChange={(e) => setGameDraftTitle(e.target.value)}
              />
              <input
                type="text"
                className="space-create-input"
                placeholder="Путь к .exe или URI (steam://, battlenet://...)"
                value={gameDraftTarget}
                onChange={(e) => setGameDraftTarget(e.target.value)}
              />
              <input
                type="text"
                className="space-create-input"
                placeholder="Лаунчер / подпись (например, Battle.net, Steam)"
                maxLength={32}
                value={gameDraftLauncher}
                onChange={(e) => setGameDraftLauncher(e.target.value)}
              />

              <div className="game-cover-row">
                <div
                  className="game-cover-preview"
                  style={{
                    backgroundImage: (() => {
                      const previewUri = toSafeCssImageUri(
                        (gameDraftCoverPath ? loadedCovers[gameDraftCoverPath] : null) ||
                          gameDraftCoverData,
                      );
                      return previewUri
                        ? `url("${previewUri}")`
                        : 'linear-gradient(135deg, #1E2434, #0F121A)';
                    })(),
                  }}
                />
                <div className="game-cover-actions">
                  <button
                    type="button"
                    className="sec-act"
                    disabled={gamePickingCover}
                    onClick={() => void handlePickGameCover()}
                  >
                    {gamePickingCover ? 'Выбор...' : 'Выбрать обложку'}
                  </button>
                  {(gameDraftCoverData || gameDraftCoverPath) && (
                    <button
                      type="button"
                      className="sec-act"
                      onClick={() => {
                        setGameDraftCoverData(null);
                        setGameDraftCoverPath(null);
                      }}
                    >
                      Сбросить
                    </button>
                  )}
                </div>
              </div>

              {gameDraftError && (
                <div className="ctx-err" role="alert">
                  {gameDraftError}
                </div>
              )}

              <div className="space-create-actions">
                <button
                  type="button"
                  className="sec-act"
                  onClick={() => {
                    setGameAddOpen(false);
                    setEditingFeaturedId(null);
                  }}
                >
                  Отмена
                </button>
                <button
                  type="submit"
                  className="pin-any-btn primary"
                  disabled={gameSaving || !gameDraftTitle.trim() || !gameDraftTarget.trim()}
                >
                  {gameSaving ? 'Сохранение...' : editingFeaturedId ? 'Сохранить' : 'Добавить'}
                </button>
              </div>
            </form>
          )}
        </div>
      )}

      {gameCtxPresence.mounted && activeGameCtxSource && typeof document !== 'undefined'
        ? createPortal(
            <UnifiedContextMenu
              mode="floating"
              resetKey={`${activeGameCtxSource.entry.featured ? 'fg' : 'auto'}:${activeGameCtxSource.entry.id}`}
              className="game-ctx-menu"
              phase={gameCtxPresence.phase}
              header={activeGameCtxSource.entry.name}
              entries={gameCtxEntries}
              anchorX={activeGameCtxSource.x}
              anchorY={activeGameCtxSource.y}
              viewportMargin={12}
              style={{ zIndex: 96 }}
              keyboardEnabled={Boolean(gameCtx)}
              onClose={() => setGameCtx(null)}
              onClick={(e) => e.stopPropagation()}
            />,
            document.body,
          )
        : null}

      {widgetPopPresence.mounted && (
        <div
          ref={widgetPopRef}
          className="widget-config-pop"
          data-phase={widgetPopPresence.phase}
          role="dialog"
          aria-label={`Виджеты пространства ${activeSpace.name}`}
          onClick={(e) => e.stopPropagation()}
        >
          <div className="space-create-head">
            <span>Виджеты · {activeSpace.name}</span>
            <button
              type="button"
              className="tray-ctx-close"
              aria-label="Закрыть настройку виджетов"
              onClick={() => onToggleWidgetBuilder(false)}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>

          <div className="widget-cfg-list">
            {orderedWidgetCatalog.map((opt) => {
              const { placement, side: currentSide } = getSpaceWidgetPlacement(
                spaceWidgets,
                spaceHeaderWidgets,
                opt.id,
              );
              const groupIdx =
                placement === 'side'
                  ? spaceWidgets.indexOf(opt.id)
                  : placement === 'top'
                    ? spaceHeaderWidgets.findIndex((hw) => hw.id === opt.id)
                    : -1;
              const groupLen =
                placement === 'side'
                  ? spaceWidgets.length
                  : placement === 'top'
                    ? spaceHeaderWidgets.length
                    : 0;

              return (
                <div
                  key={opt.id}
                  className={`widget-cfg-row ${placement !== 'off' ? 'enabled' : ''} place-${placement}`}
                >
                  <div className="widget-cfg-top">
                    {placement !== 'off' && (
                      <div className="widget-cfg-arrows">
                        <button
                          type="button"
                          className="widget-move-btn"
                          disabled={savingWidgets || groupIdx <= 0}
                          title="Выше в группе"
                          aria-label={`Поднять ${opt.label}`}
                          onClick={() => handleMoveWidgetGroup(opt.id, placement, 'up')}
                        >
                          <ArrowUpIcon size={10} />
                        </button>
                        <button
                          type="button"
                          className="widget-move-btn"
                          disabled={savingWidgets || groupIdx < 0 || groupIdx >= groupLen - 1}
                          title="Ниже в группе"
                          aria-label={`Опустить ${opt.label}`}
                          onClick={() => handleMoveWidgetGroup(opt.id, placement, 'down')}
                        >
                          <ArrowDownIcon size={10} />
                        </button>
                      </div>
                    )}
                    <div className="widget-cfg-meta">
                      <div className="widget-cfg-name">{opt.label}</div>
                      <div className="widget-cfg-desc">{opt.description}</div>
                    </div>
                    <div
                      className="widget-place-seg"
                      role="radiogroup"
                      aria-label={`Размещение ${opt.label}`}
                    >
                      {(
                        [
                          { id: 'off', label: 'Выкл' },
                          { id: 'top', label: 'Сверху' },
                          { id: 'side', label: 'Справа' },
                        ] as const
                      ).map((modeOpt) => {
                        const active = placement === modeOpt.id;
                        return (
                          <button
                            key={modeOpt.id}
                            type="button"
                            role="radio"
                            aria-checked={active}
                            disabled={savingWidgets}
                            className={`widget-place-btn ${active ? 'active' : ''}`}
                            onClick={() =>
                              handleSetWidgetPlacement(
                                opt.id,
                                modeOpt.id,
                                modeOpt.id === 'top' ? currentSide : undefined,
                              )
                            }
                          >
                            {modeOpt.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {placement === 'top' && (
                    <div className="widget-side-row">
                      <span className="widget-side-lbl">Сторона в шапке</span>
                      <div
                        className="widget-side-seg"
                        role="radiogroup"
                        aria-label={`Сторона ${opt.label}`}
                      >
                        {(
                          [
                            { id: 'left', label: 'Л', title: 'Слева от вкладок' },
                            { id: 'auto', label: 'А', title: 'Авто — свободное место' },
                            { id: 'right', label: 'П', title: 'Справа от вкладок' },
                          ] as const
                        ).map((sideOpt) => {
                          const active = currentSide === sideOpt.id;
                          return (
                            <button
                              key={sideOpt.id}
                              type="button"
                              role="radio"
                              aria-checked={active}
                              title={sideOpt.title}
                              disabled={savingWidgets}
                              className={`widget-side-btn ${active ? 'active' : ''}`}
                              onClick={() => handleSetHeaderWidgetSide(opt.id, sideOpt.id)}
                            >
                              {sideOpt.label}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}

      {dragGhost}
    </>
  );
};
