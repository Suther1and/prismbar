import React, { useEffect, useMemo, useRef, useState } from 'react';
import '../../styles/widgets.css';
import '../../styles/settings-studio.css';
import {
  DEFAULT_THEME_PROFILE,
  normalizeThemeProfile,
  type ThemeProfile,
} from '../../lib/theme';
import { getBasePresetLabel, getGlassDepthLabel } from '../../lib/studioLogic';
import { StyleStudio } from '../studio/StyleStudio';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';
import type { ShellWindowChromeContext } from '../ShellHostFrame';
import {
  ToolsSettingsPanel,
  type ToolsSubSection,
} from './settings/ToolsSettingsPanel';
import { formatCityOptionSubtitle, formatIpcError } from '../../lib/flyoutLogic';
import {
  isTauri,
  openAccessibilitySettings,
  openNewExplorerWindow,
  openTaskManager,
  quitApp,
  reconnectElevatedHelper,
  restoreAllBatteryDevices,
  restoreBatteryDevice,
  saveExplorerSession,
  searchWeatherCities,
  setAltTabSettings,
  setAppearanceSettings,
  setClipboardSettings,
  setExplorerRestoreTabs,
  setHotkeySettings,
  setMacSettings,
  setOsdSettings,
  setSpaceWidgets,
  setTaskbarWidgets,
  setTaskManagerSettings,
  unignoreMediaApp,
  type AltTabSettingsPatch,
  type ClipboardAnchorMode,
  type ClipboardSettingsPatch,
  type ClockDateFormat,
  type ClockLayout,
  type ExplorerSessionPatch,
  type HelperStatusSnapshot,
  type HotkeySettingsPatch,
  type MacCommandKeyMode,
  type MacTerminalApp,
  type MacWindowPosition,
  type OsdPosition,
  type OsdSettingsPatch,
  type ProcessesViewMode,
  type SecondaryTaskbarMode,
  type SensorTierMode,
  type SpaceWidgetId,
  type TaskbarWidgetId,
  type TaskbarWidgetsPosition,
  type TaskManagerSettingsPatch,
  type TestBarConfig,
  type TileSize,
  type UpdateCheckResult,
  type UpdateProgressEvent,
  type WeatherCityOption,
} from '../../lib/ipc';
import {
  detectPlatform,
  getAvailableSpaceWidgetIds,
  type AppPlatform,
} from '../../lib/platform';
import { resolveConfiguredSpaces } from '../../lib/startLogic';
import { normalizeAltTabSettings } from '../../lib/altTabLogic';
import { normalizeHotkeySettings } from '../../lib/shellHostLogic';
import { normalizeOsdSettings, OSD_POSITION_OPTIONS } from '../../lib/osdLogic';
import {
  CLIPBOARD_ANCHOR_OPTIONS,
  CLIPBOARD_MAX_ENTRIES_PRESETS,
  CLIPBOARD_MAX_MEMORY_PRESETS,
  normalizeClipboardSettings,
} from '../../lib/clipboardLogic';
import { useAnimatedPresence } from '../../lib/useAnimatedPresence';
import {
  ChevronDownIcon,
  CloseWindowIcon,
  DownloadIcon,
  ExternalWindowIcon,
  FolderSvg,
  KeyboardIcon,
  LayoutBarIcon,
  MusicNoteIcon,
  NetworkSpeedIcon,
  PaletteIcon,
  PeripheralDeviceIcon,
  RefreshIcon,
  RestoreWindowsIcon,
  ScissorsIcon,
  SearchIcon,
  SettingsGearIcon,
  SlidersIcon,
  SnapLeftIcon,
  TimerIcon,
  UploadIcon,
  WeatherConditionIcon,
  XIcon10,
} from '../Icons';

export interface StartSettingsOverlayProps {
  mode?: 'modal' | 'window';
  windowChrome?: ShellWindowChromeContext;
  open: boolean;
  config: TestBarConfig | null;
  onConfigChange?: (next: TestBarConfig) => void;
  initialSection?: string | null;
  initialSectionNonce?: number;
  themeProfile?: ThemeProfile | null;
  onThemeProfileChange?: (next: ThemeProfile) => void;
  helperStatus?: HelperStatusSnapshot | null;
  onReconnectHelper?: () => Promise<void>;
  onOpenExplorer?: () => void;
  onOpenTaskManager?: () => void;
  onClose: () => void;
  onSetBarMode: (mode: 'dock' | 'edge') => Promise<void>;
  onSetSecondaryMode: (mode: SecondaryTaskbarMode) => Promise<void>;
  onSetAutostart: (enable: boolean) => Promise<void>;
  onSetHotkeys?: (patch: HotkeySettingsPatch) => Promise<void>;
  onSetExplorerRestoreTabs?: (enabled: boolean) => Promise<void>;
  onSaveExplorerSession?: (patch: ExplorerSessionPatch) => Promise<void>;
  onSetTaskManagerSettings?: (patch: TaskManagerSettingsPatch) => Promise<void>;
  onUnignoreMediaApp?: (appId: string) => Promise<void>;
  onSetAltTabSettings?: (patch: AltTabSettingsPatch) => Promise<void>;
  onSetOsdSettings?: (patch: OsdSettingsPatch) => Promise<void>;
  onSetClipboardSettings?: (patch: ClipboardSettingsPatch) => Promise<void>;
  onSetAppearance: (params: Parameters<typeof setAppearanceSettings>[0]) => Promise<void>;
  onSetTaskbarWidgets?: (params: Parameters<typeof setTaskbarWidgets>[0]) => Promise<void>;
  onOpenSpaceWidgets?: (spaceId: string) => void;
  onRefreshIndexes: () => Promise<void>;
  onRestoreTrayApp: (key: string) => Promise<void>;
  onRestoreAllTrayApps: () => Promise<void>;
  onExportConfig: () => Promise<void>;
  onImportConfig: () => Promise<void>;
  onRestoreWindowsAndExit: () => void;
  platform?: AppPlatform;
  accessibilityTrusted?: boolean | null;
  onOpenAccessibilitySettings?: () => Promise<void>;
  onSetMacSettings?: (params: Parameters<typeof setMacSettings>[0]) => Promise<void>;
  onQuitApp?: () => void;
  appVersion?: string;
  updateInfo?: UpdateCheckResult | null;
  updateStatus?:
    | 'idle'
    | 'checking'
    | 'available'
    | 'up-to-date'
    | 'downloading'
    | 'installing'
    | 'error';
  updateProgress?: UpdateProgressEvent | null;
  updateError?: string | null;
  onCheckForUpdates?: () => Promise<void>;
  onInstallUpdate?: () => Promise<void>;
}

export type SettingsTabId =
  | 'appearance'
  | 'bar'
  | 'apps'
  | 'overlays'
  | 'screenshots'
  | 'snap'
  | 'system';

type SettingsNavCluster = 'design' | 'shell' | 'tools' | 'general';

const CLUSTER_LABELS: Record<SettingsNavCluster, string> = {
  design: 'Оформление',
  shell: 'Оболочка',
  tools: 'Инструменты',
  general: 'Общее',
};

export function parseSettingsDeepLink(raw: string | null | undefined): {
  tab: SettingsTabId;
  toolsSubSection: ToolsSubSection;
} | null {
  if (!raw) return null;
  const norm = raw.trim().toLowerCase();
  if (!norm) return null;
  if (norm === 'appearance' || norm === 'studio' || norm === 'style') {
    return { tab: 'appearance', toolsSubSection: null };
  }
  if (
    norm === 'bar' ||
    norm === 'taskbar' ||
    norm === 'start' ||
    norm === 'devices' ||
    norm === 'tray'
  ) {
    return { tab: 'bar', toolsSubSection: null };
  }
  if (
    norm === 'apps' ||
    norm === 'explorer' ||
    norm === 'task_manager' ||
    norm === 'tasks'
  ) {
    return { tab: 'apps', toolsSubSection: null };
  }
  if (
    norm === 'overlays' ||
    norm === 'hotkeys' ||
    norm === 'osd' ||
    norm === 'alttab' ||
    norm === 'clipboard'
  ) {
    return { tab: 'overlays', toolsSubSection: null };
  }
  if (norm === 'tools/screenshots' || norm === 'screenshots') {
    return { tab: 'screenshots', toolsSubSection: 'screenshots' };
  }
  if (
    norm === 'tools/snap' ||
    norm === 'tools/window_snap' ||
    norm === 'snap' ||
    norm === 'tools'
  ) {
    return { tab: 'snap', toolsSubSection: 'snap' };
  }
  if (norm === 'system') {
    return { tab: 'system', toolsSubSection: null };
  }
  return null;
}

interface SettingsTabDef {
  id: SettingsTabId;
  cluster: SettingsNavCluster;
  label: string;
  title: string;
  tooltip?: string;
  icon: React.ReactNode;
}

const SETTINGS_TABS: ReadonlyArray<SettingsTabDef> = [
  {
    id: 'appearance',
    cluster: 'design',
    label: 'Внешний вид',
    title: 'Внешний вид',
    icon: <PaletteIcon className="ic14" />,
  },
  {
    id: 'bar',
    cluster: 'shell',
    label: 'Панель и Пуск',
    title: 'Панель и Пуск',
    tooltip: 'Панель задач, меню «Пуск», погода и скрытые значки',
    icon: <LayoutBarIcon className="ic14" />,
  },
  {
    id: 'apps',
    cluster: 'shell',
    label: 'Проводник и Задачи',
    title: 'Проводник и Задачи',
    tooltip: 'Obsidian Explorer и Диспетчер задач',
    icon: <FolderSvg className="ic14" />,
  },
  {
    id: 'overlays',
    cluster: 'shell',
    label: 'Клавиши и оверлеи',
    title: 'Клавиши и оверлеи',
    icon: <KeyboardIcon className="ic14" />,
  },
  {
    id: 'screenshots',
    cluster: 'tools',
    label: 'Скриншоты',
    title: 'Скриншоты',
    icon: <ScissorsIcon className="ic14" />,
  },
  {
    id: 'snap',
    cluster: 'tools',
    label: 'Привязка окон',
    title: 'Привязка окон',
    icon: <SnapLeftIcon className="ic14" />,
  },
  {
    id: 'system',
    cluster: 'general',
    label: 'Система',
    title: 'Система',
    icon: <SettingsGearIcon className="ic14" />,
  },
];

const TASKBAR_WIDGET_ITEMS: ReadonlyArray<{
  id: TaskbarWidgetId;
  label: string;
  icon: React.ReactNode;
}> = [
  {
    id: 'weather',
    label: 'Погода',
    icon: <WeatherConditionIcon condition="partly-cloudy-day" className="ic14" />,
  },
  {
    id: 'telemetry',
    label: 'Монитор ПК',
    icon: <SlidersIcon className="ic14" />,
  },
  {
    id: 'batteries',
    label: 'Батареи',
    icon: <PeripheralDeviceIcon kind="mouse" className="ic14" />,
  },
  {
    id: 'network',
    label: 'Сеть',
    icon: <NetworkSpeedIcon className="ic14" />,
  },
  {
    id: 'media',
    label: 'Медиа',
    icon: <MusicNoteIcon className="ic14" />,
  },
  {
    id: 'timer',
    label: 'Таймер',
    icon: <TimerIcon className="ic14" />,
  },
];

const BAR_MODE_OPTIONS: readonly SegmentedOption<'dock' | 'edge'>[] = [
  { value: 'dock', label: 'Плавающий док' },
  { value: 'edge', label: 'На всю ширину' },
];

const WIDGETS_SIDE_OPTIONS: readonly SegmentedOption<TaskbarWidgetsPosition>[] = [
  { value: 'left', label: 'Слева' },
  { value: 'right', label: 'Справа' },
];

const SECONDARY_MONITOR_OPTIONS: readonly SegmentedOption<SecondaryTaskbarMode>[] = [
  { value: 'testbar', label: 'PrismBar' },
  { value: 'native', label: 'Windows' },
  { value: 'hidden', label: 'Скрывать' },
];

const WEATHER_UNIT_OPTIONS: readonly SegmentedOption<'c' | 'f'>[] = [
  { value: 'c', label: '°C' },
  { value: 'f', label: '°F' },
];

const CLOCK_DATE_OPTIONS: readonly SegmentedOption<ClockDateFormat>[] = [
  { value: 'short', label: '21 ноя' },
  { value: 'numeric', label: '21.11.2026' },
  { value: 'none', label: 'Без даты' },
];

const CLOCK_LAYOUT_OPTIONS: readonly SegmentedOption<ClockLayout>[] = [
  { value: 'center', label: 'По центру' },
  { value: 'right', label: 'По краю' },
  { value: 'single', label: 'В строку' },
];

const TILE_SIZE_OPTIONS: readonly SegmentedOption<TileSize>[] = [
  { value: 'small', label: 'Маленький' },
  { value: 'compact', label: 'Средний' },
  { value: 'hero', label: 'Большой' },
];

const TM_POLL_OPTIONS: readonly SegmentedOption<'500' | '1000' | '2000' | '0'>[] = [
  { value: '500', label: '0.5 с' },
  { value: '1000', label: '1 с' },
  { value: '2000', label: '2 с' },
  { value: '0', label: 'Пауза' },
];

const TM_VIEW_OPTIONS: readonly SegmentedOption<ProcessesViewMode>[] = [
  { value: 'grouped', label: 'Группы' },
  { value: 'flat', label: 'Плоский' },
];

const TM_SENSOR_OPTIONS: readonly SegmentedOption<SensorTierMode>[] = [
  { value: 'tier1', label: 'Базовый' },
  { value: 'tier2', label: 'Расширенный' },
  { value: 'tier3', label: 'Ядро' },
];

const ALTTAB_MONITOR_OPTIONS: readonly SegmentedOption<'all' | 'current'>[] = [
  { value: 'all', label: 'Все мониторы' },
  { value: 'current', label: 'Только текущий монитор' },
];

const ALTTAB_MODE_OPTIONS: readonly SegmentedOption<'grid' | 'compact'>[] = [
  { value: 'grid', label: 'Сетка с превью' },
  { value: 'compact', label: 'Компактный список' },
];

const MAC_COMMAND_KEY_OPTIONS: readonly SegmentedOption<MacCommandKeyMode>[] = [
  { value: 'any', label: 'Любой ⌘' },
  { value: 'left', label: 'Левый ⌘' },
  { value: 'right', label: 'Правый ⌘' },
  { value: 'disabled', label: 'Выкл' },
];

const MAC_WINDOW_POSITION_OPTIONS: readonly SegmentedOption<MacWindowPosition>[] = [
  { value: 'center', label: 'По центру' },
  { value: 'bottom', label: 'Над Dock' },
];

const MAC_TERMINAL_OPTIONS: readonly SegmentedOption<MacTerminalApp>[] = [
  { value: 'auto', label: 'Авто' },
  { value: 'terminal', label: 'Terminal' },
  { value: 'iterm', label: 'iTerm' },
  { value: 'warp', label: 'Warp' },
  { value: 'ghostty', label: 'Ghostty' },
];

const INLINE_SPACE_WIDGET_LABELS: ReadonlyArray<{ id: SpaceWidgetId; label: string }> = [
  { id: 'media', label: 'Медиа' },
  { id: 'audio_mixer', label: 'Микшер' },
  { id: 'clipboard', label: 'Буфер' },
  { id: 'pc_health', label: 'Нагрузка ПК' },
  { id: 'top_processes', label: 'Процессы' },
  { id: 'weather', label: 'Погода' },
  { id: 'batteries', label: 'Батареи' },
  { id: 'notes', label: 'Заметки' },
  { id: 'timer', label: 'Таймер' },
  { id: 'network', label: 'Сеть' },
  { id: 'quick_toggles', label: 'Переключатели' },
  { id: 'game_combos', label: 'Игровые комбо' },
];

const HOTKEY_ROWS: ReadonlyArray<{ keys: string[]; label: string }> = [
  { keys: ['Win'], label: 'Открыть или закрыть меню «Пуск»' },
  { keys: ['Win', 'E'], label: 'Открыть Obsidian Explorer' },
  { keys: ['Ctrl', 'Shift', 'Esc'], label: 'Открыть Диспетчер задач' },
  { keys: ['Alt', 'Tab'], label: 'Переключатель открытых окон' },
  { keys: ['Win', 'V'], label: 'История буфера обмена' },
  { keys: ['Home'], label: 'Снимок области или окна (по умолчанию)' },
  { keys: ['Ctrl', '1–9'], label: 'Переход к пространству «Пуск» по номеру' },
  { keys: ['Ctrl', 'Alt', 'Shift', 'Esc'], label: 'Аварийный возврат штатной панели Windows' },
];

const MAC_HOTKEY_ROWS: ReadonlyArray<{ keys: string[]; label: string }> = [
  { keys: ['⌘'], label: 'Открыть или закрыть «Пуск»' },
  { keys: ['⌘ / Ctrl', '1–9'], label: 'Переход к пространству по номеру' },
  { keys: ['Tab'], label: 'Переключение пространств' },
  { keys: ['Shift'], label: 'Дополнительные действия на плитках' },
  { keys: ['Esc'], label: 'Закрыть окно' },
];

const EN_TO_RU_MAP: Record<string, string> = {
  q: 'й', w: 'ц', e: 'у', r: 'к', t: 'е', y: 'н', u: 'г', i: 'ш', o: 'щ', p: 'з',
  '[': 'х', ']': 'ъ', a: 'ф', s: 'ы', d: 'в', f: 'а', g: 'п', h: 'р', j: 'о', k: 'л',
  l: 'д', ';': 'ж', "'": 'э', z: 'я', x: 'ч', c: 'с', v: 'м', b: 'и', n: 'т', m: 'ь',
  ',': 'б', '.': 'ю',
};

function swapEnLayoutToRu(text: string): string {
  let out = '';
  for (const ch of text) {
    out += EN_TO_RU_MAP[ch] ?? ch;
  }
  return out;
}

function matchesSearchKeywords(haystack: string, rawQuery: string): boolean {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return true;
  const hay = haystack.toLowerCase();
  const swapped = swapEnLayoutToRu(q);
  const terms = q.split(/\s+/).filter(Boolean);
  if (terms.every((t) => hay.includes(t))) return true;
  const swappedTerms = swapped.split(/\s+/).filter(Boolean);
  return swappedTerms.length > 0 && swappedTerms.every((t) => hay.includes(t));
}

function formatHiddenTrayLabel(rawKey: string): string {
  const norm = rawKey.trim().replace(/\//g, '\\');
  const base = norm.split('\\').pop() || norm;
  return base.replace(/\.exe$/i, '') || rawKey;
}

function formatIgnoredMediaAppLabel(rawId: string): string {
  const trimmed = rawId.trim();
  if (!trimmed) return rawId;
  const tail = trimmed.replace(/\//g, '\\').split('\\').pop() || trimmed;
  const noBang = tail.includes('!') ? tail.split('!')[0] : tail;
  const clean = noBang.replace(/\.exe$/i, '');
  if (clean.includes('.')) {
    const parts = clean.split('.').filter(Boolean);
    return parts[parts.length - 1] || clean;
  }
  return clean || trimmed;
}

function formatHiddenBatteryLabel(rawId: string): string {
  const trimmed = rawId.trim();
  if (!trimmed) return rawId;
  const colonIdx = trimmed.indexOf(':');
  if (colonIdx <= 0) return trimmed;

  const prefix = trimmed.slice(0, colonIdx).toLowerCase();
  const rest = trimmed.slice(colonIdx + 1).trim();
  if (!rest) return trimmed;

  if (prefix === 'xinput' && /^\d+$/.test(rest)) {
    return `Xbox #${Number(rest) + 1}`;
  }

  const brandMap: Record<string, string> = {
    razer: 'Razer',
    sony: 'PlayStation',
    logitech: 'Logitech',
    bt: 'Bluetooth',
    bluetooth: 'Bluetooth',
    xinput: 'Xbox',
  };
  const brand = brandMap[prefix] ?? (prefix.charAt(0).toUpperCase() + prefix.slice(1));
  const looksHexOrMac = /^[0-9a-f:.-]+$/i.test(rest) && /[0-9a-f]/i.test(rest);
  const formattedRest = looksHexOrMac
    ? rest.toUpperCase()
    : rest
        .replace(/[-_]+/g, ' ')
        .replace(/\b\w/g, (ch) => ch.toUpperCase());
  return `${brand} (${formattedRest})`;
}

function formatClockSamplePreview(
  dateFormat: ClockDateFormat,
  layout: ClockLayout,
  showSeconds: boolean,
  showWeekday: boolean,
): string {
  const time = showSeconds ? '22:41:08' : '22:41';
  let date = '';
  if (dateFormat === 'short') {
    date = showWeekday ? 'Сб, 21 ноя' : '21 ноя';
  } else if (dateFormat === 'numeric') {
    date = showWeekday ? 'Сб, 21.11' : '21.11.2026';
  }
  if (!date) return time;
  if (layout === 'single') return `${date} · ${time}`;
  return `${time} / ${date}`;
}

interface StudioBlock {
  id: string;
  section: SettingsTabId;
  keywords: string;
  render: () => React.ReactNode;
}

const TaskbarLivePreview: React.FC<{
  barMode: 'dock' | 'edge';
  widgetsPosition: TaskbarWidgetsPosition;
  activeWidgets: TaskbarWidgetId[];
  clockTime: string;
  clockDate: string;
  clockSingle: boolean;
}> = ({ barMode, widgetsPosition, activeWidgets, clockTime, clockDate, clockSingle }) => {
  const renderWidgetCluster = () => {
    if (activeWidgets.length === 0) return null;
    return (
      <div className="stv-prev-widgets" aria-hidden="true">
        {activeWidgets.includes('weather') && (
          <span className="stv-prev-metric">
            <WeatherConditionIcon condition="partly-cloudy-day" className="ic12" />
            <span>18°</span>
          </span>
        )}
        {activeWidgets.includes('telemetry') && (
          <span className="stv-prev-metric is-mono">24%</span>
        )}
        {activeWidgets.includes('batteries') && (
          <span className="stv-prev-metric">
            <PeripheralDeviceIcon kind="mouse" className="ic12" />
            <span className="is-mono">86%</span>
          </span>
        )}
        {activeWidgets.includes('network') && (
          <span className="stv-prev-metric is-mono">12 ms</span>
        )}
        {activeWidgets.includes('media') && (
          <span className="stv-prev-metric">
            <MusicNoteIcon className="ic12" />
          </span>
        )}
        {activeWidgets.includes('timer') && (
          <span className="stv-prev-metric is-mono">25:00</span>
        )}
      </div>
    );
  };

  return (
    <div className="stv-preview-stage" aria-hidden="true">
      <div className={`stv-preview-bar${barMode === 'edge' ? ' is-edge' : ' is-dock'}`}>
        <div className="stv-prev-left">
          <span className="stv-prev-start">
            <span className="stv-prev-start-grid" />
          </span>
          {widgetsPosition === 'left' && renderWidgetCluster()}
        </div>

        <div className="stv-prev-apps">
          <span className="stv-prev-app is-active" />
          <span className="stv-prev-app" />
          <span className="stv-prev-app" />
          <span className="stv-prev-app" />
        </div>

        <div className="stv-prev-right">
          {widgetsPosition === 'right' && renderWidgetCluster()}
          <span className="stv-prev-tray-chev">^</span>
          <span className={`stv-prev-clock${clockSingle ? ' is-single' : ''}`}>
            <span className="stv-prev-clock-t">{clockTime}</span>
            {clockDate && <span className="stv-prev-clock-d">{clockDate}</span>}
          </span>
        </div>
      </div>
    </div>
  );
};

export const StartSettingsOverlay: React.FC<StartSettingsOverlayProps> = ({
  mode = 'modal',
  windowChrome,
  open,
  config,
  onConfigChange,
  initialSection = null,
  initialSectionNonce = 0,
  themeProfile,
  onThemeProfileChange,
  helperStatus = null,
  onReconnectHelper,
  onOpenExplorer,
  onOpenTaskManager,
  onClose,
  onSetBarMode,
  onSetSecondaryMode,
  onSetAutostart,
  onSetHotkeys = (patch) => setHotkeySettings(patch).then(() => {}),
  onSetExplorerRestoreTabs = (enabled) => setExplorerRestoreTabs(enabled),
  onSaveExplorerSession = (patch) => saveExplorerSession(patch).then(() => {}),
  onSetTaskManagerSettings = (patch) => setTaskManagerSettings(patch).then(() => {}),
  onUnignoreMediaApp = (appId) => unignoreMediaApp(appId).then(() => {}),
  onSetAltTabSettings = (patch) => setAltTabSettings(patch).then(() => {}),
  onSetOsdSettings = (patch) => setOsdSettings(patch).then(() => {}),
  onSetClipboardSettings = (patch) => setClipboardSettings(patch).then(() => {}),
  onSetAppearance,
  onSetTaskbarWidgets = (params) => setTaskbarWidgets(params).then(() => {}),
  onOpenSpaceWidgets,
  onRefreshIndexes,
  onRestoreTrayApp,
  onRestoreAllTrayApps,
  onExportConfig,
  onImportConfig,
  onRestoreWindowsAndExit,
  platform,
  accessibilityTrusted = null,
  onOpenAccessibilitySettings = openAccessibilitySettings,
  onSetMacSettings = (params) => setMacSettings(params).then(() => {}),
  onQuitApp,
  appVersion = '4.1.0',
  updateInfo = null,
  updateStatus = 'idle',
  updateProgress = null,
  updateError = null,
  onCheckForUpdates,
  onInstallUpdate,
}) => {
  const effectivePlatform = platform ?? detectPlatform();
  const isMac = effectivePlatform === 'macos';
  const isWindowMode = mode === 'window';

  const tabsList = useMemo(
    () =>
      SETTINGS_TABS.filter(
        (tab) =>
          !(
            isMac &&
            (tab.id === 'overlays' || tab.id === 'snap' || tab.id === 'screenshots')
          ),
      ).map((tab) => {
        if (!isMac) return tab;
        if (tab.id === 'bar') {
          return {
            ...tab,
            label: 'Меню «Пуск»',
            title: 'Меню «Пуск»',
            tooltip: 'Меню «Пуск», погода и устройства',
          };
        }
        if (tab.id === 'apps') {
          return {
            ...tab,
            label: 'Проводник',
            title: 'Проводник',
            tooltip: 'Obsidian Explorer',
          };
        }
        return tab;
      }),
    [isMac],
  );

  const { mounted, phase } = useAnimatedPresence(open, 115);

  const [activeTab, setActiveTab] = useState<SettingsTabId>(() => {
    const parsed = parseSettingsDeepLink(initialSection);
    if (
      parsed &&
      !(
        isMac &&
        (parsed.tab === 'overlays' || parsed.tab === 'snap' || parsed.tab === 'screenshots')
      )
    ) {
      return parsed.tab;
    }
    return 'appearance';
  });
  const [searchQuery, setSearchQuery] = useState('');
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [cityOpen, setCityOpen] = useState(false);
  const [cityQuery, setCityQuery] = useState('');
  const [cityResults, setCityResults] = useState<WeatherCityOption[]>([]);
  const [citySearching, setCitySearching] = useState(false);
  const [citySearchError, setCitySearchError] = useState<string | null>(null);
  const [expandedSpaceId, setExpandedSpaceId] = useState<string | null>(null);
  const [hiddenRecoveryOpen, setHiddenRecoveryOpen] = useState(false);

  const citySearchSeqRef = useRef(0);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const paneBodyRef = useRef<HTMLDivElement>(null);
  const autoCheckedUpdatesRef = useRef(false);

  useEffect(() => {
    if (open) {
      setSettingsError(null);
      const parsed = parseSettingsDeepLink(initialSection);
      if (
        parsed &&
        !(
          isMac &&
          (parsed.tab === 'overlays' || parsed.tab === 'snap' || parsed.tab === 'screenshots')
        )
      ) {
        setSearchQuery('');
        setActiveTab(parsed.tab);
      }
    } else {
      setSearchQuery('');
      setCityQuery('');
      setCityResults([]);
      setCitySearching(false);
      setCitySearchError(null);
      setExpandedSpaceId(null);
    }
  }, [open, initialSection, initialSectionNonce, isMac]);

  useEffect(() => {
    setSettingsError(null);
    if (paneBodyRef.current) {
      paneBodyRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  // Automatic silent update check once per window session when opening the System tab
  useEffect(() => {
    if (
      open &&
      activeTab === 'system' &&
      updateStatus === 'idle' &&
      onCheckForUpdates &&
      isTauri() &&
      !autoCheckedUpdatesRef.current
    ) {
      autoCheckedUpdatesRef.current = true;
      void onCheckForUpdates().catch(() => {});
    }
  }, [open, activeTab, updateStatus, onCheckForUpdates]);

  // Ctrl+F / Cmd+F focuses inline settings search
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open]);

  useEffect(() => {
    if (!open || (activeTab !== 'bar' && !searchQuery.trim())) return;
    const trimmed = cityQuery.trim();
    if (trimmed.length < 2) {
      citySearchSeqRef.current += 1;
      setCityResults([]);
      setCitySearching(false);
      setCitySearchError(null);
      return;
    }
    const seq = ++citySearchSeqRef.current;
    setCitySearching(true);
    setCitySearchError(null);
    const timer = window.setTimeout(() => {
      searchWeatherCities(trimmed)
        .then((res) => {
          if (citySearchSeqRef.current !== seq) return;
          setCityResults(Array.isArray(res) ? res : []);
        })
        .catch((err) => {
          if (citySearchSeqRef.current !== seq) return;
          setCityResults([]);
          setCitySearchError(formatIpcError(err));
        })
        .finally(() => {
          if (citySearchSeqRef.current === seq) {
            setCitySearching(false);
          }
        });
    }, 260);
    return () => window.clearTimeout(timer);
  }, [open, activeTab, searchQuery, cityQuery]);

  const effectiveTheme = useMemo(
    () => normalizeThemeProfile(themeProfile ?? DEFAULT_THEME_PROFILE),
    [themeProfile],
  );
  const activeBaseLabel = getBasePresetLabel(effectiveTheme.palette.basePreset);
  const activeGlassLabel = getGlassDepthLabel(effectiveTheme.glass.depthPreset);
  const barMode = config?.barMode === 'edge' ? 'edge' : 'dock';
  const secondaryMode: SecondaryTaskbarMode = config?.secondaryTaskbarMode ?? 'testbar';
  const autostart = config?.autostart ?? false;
  const clockShowSeconds = config?.clockShowSeconds ?? false;
  const clockShowWeekday = config?.clockShowWeekday ?? false;
  const clockDateFormat: ClockDateFormat =
    config?.clockDateFormat === 'numeric' || config?.clockDateFormat === 'none'
      ? config.clockDateFormat
      : 'short';
  const clockLayout: ClockLayout =
    config?.clockLayout === 'right' || config?.clockLayout === 'single'
      ? config.clockLayout
      : 'center';
  const startRememberSpace = config?.startRememberSpace ?? false;
  const defaultTileSize: TileSize =
    config?.defaultTileSize === 'small' || config?.defaultTileSize === 'hero'
      ? config.defaultTileSize
      : 'compact';

  const hiddenTrayKeys = config?.hiddenTrayKeys ?? [];
  const hiddenBatteryIds = config?.hiddenBatteryIds ?? [];
  const ignoredMediaApps = config?.ignoredMediaApps ?? [];
  const totalHiddenItems = (isMac ? 0 : hiddenTrayKeys.length) + hiddenBatteryIds.length;

  const explorerCfg = config?.explorer;
  const explorerRestoreTabsOnOpen = Boolean(explorerCfg?.restoreTabsOnOpen);
  const explorerShowHidden = Boolean(explorerCfg?.showHidden);
  const explorerShowFolderSizes = Boolean(explorerCfg?.showFolderSizes);
  const explorerDualPane = Boolean(explorerCfg?.dualPane);

  const tmCfg = config?.taskManager;
  const tmRepeatPressHides = tmCfg?.repeatPressHides !== false;
  const tmPollRaw = tmCfg?.pollIntervalMs ?? 1000;
  const tmPollValue: '500' | '1000' | '2000' | '0' =
    tmPollRaw === 500 || tmPollRaw === 2000 || tmPollRaw === 0
      ? (String(tmPollRaw) as '500' | '2000' | '0')
      : '1000';
  const tmViewMode: ProcessesViewMode =
    tmCfg?.processesViewMode === 'flat' ? 'flat' : 'grouped';
  const tmBackgroundCollapsed = tmCfg?.backgroundCollapsed !== false;
  const tmSensorTier: SensorTierMode =
    tmCfg?.sensorTier === 'tier1' || tmCfg?.sensorTier === 'tier3'
      ? tmCfg.sensorTier
      : 'tier2';

  const tw = config?.taskbarWidgets;
  const legacyShowWeather = Boolean(tw?.showWeather);
  const legacyShowBatteries = tw?.showBatteries === true;
  const legacyShowTelemetry = tw?.showTelemetry === true;
  const activeTaskbarWidgets: TaskbarWidgetId[] =
    tw?.leftWidgets && tw.leftWidgets.length > 0
      ? tw.leftWidgets
      : [
          ...(legacyShowWeather ? (['weather'] as const) : []),
          ...(legacyShowTelemetry ? (['telemetry'] as const) : []),
          ...(legacyShowBatteries ? (['batteries'] as const) : []),
        ];
  const widgetsPosition: TaskbarWidgetsPosition =
    tw?.widgetsPosition === 'right' ? 'right' : 'left';
  const weatherCity = tw?.weatherCity?.trim() ?? '';
  const weatherUnits: 'c' | 'f' = tw?.weatherUnits === 'f' ? 'f' : 'c';
  const macCommandKey: MacCommandKeyMode = config?.macCommandKey ?? 'any';
  const macWindowPosition: MacWindowPosition = config?.macWindowPosition ?? 'center';
  const macTerminalApp: MacTerminalApp = config?.macTerminalApp ?? 'auto';
  const supportedSpaceWidgetLabels = useMemo(() => {
    const allowed = new Set(getAvailableSpaceWidgetIds(effectivePlatform));
    return INLINE_SPACE_WIDGET_LABELS.filter((w) => allowed.has(w.id));
  }, [effectivePlatform]);

  const spacesList = useMemo(
    () => resolveConfiguredSpaces(config, effectivePlatform),
    [config, effectivePlatform],
  );

  const hk = normalizeHotkeySettings(config?.hotkeys);

  const runAction = async (key: string, fn: () => Promise<void>) => {
    if (busyKey !== null) return;
    setBusyKey(key);
    setSettingsError(null);
    try {
      await fn();
    } catch (err) {
      setSettingsError(formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const toggleTaskbarWidget = (widgetId: TaskbarWidgetId) => {
    const active = activeTaskbarWidgets.includes(widgetId);
    const nextRaw = active
      ? activeTaskbarWidgets.filter((id) => id !== widgetId)
      : [...activeTaskbarWidgets, widgetId];
    const nextList = TASKBAR_WIDGET_ITEMS.map((item) => item.id).filter((id) =>
      nextRaw.includes(id),
    );
    void runAction(`tw:${widgetId}`, () =>
      onSetTaskbarWidgets({
        leftWidgets: nextList,
        showWeather: nextList.includes('weather'),
        showBatteries: nextList.includes('batteries'),
        showTelemetry: nextList.includes('telemetry'),
      }),
    );
  };

  const previewClockTime = clockShowSeconds ? '22:41:08' : '22:41';
  const previewClockDate =
    clockDateFormat === 'none'
      ? ''
      : clockDateFormat === 'numeric'
        ? clockShowWeekday
          ? 'Сб, 21.11'
          : '21.11.2026'
        : clockShowWeekday
          ? 'Сб, 21 ноя'
          : '21 ноя';

  const studioBlocks: StudioBlock[] = [
    {
      id: 'appearance-studio',
      section: 'appearance',
      keywords:
        'студия стиля внешний вид тема обсидиан полночь эспрессо хвоя графит oled базальт аметист стекло прозрачность mica acrylic акцент палитра терракота кобальт изумруд янтарь гранат пресет скругления плотность шрифт движение анимация импорт экспорт сброс style studio theme glass opacity accent preset radius density font motion',
      render: () => (
        <section className="stv-section" key="appearance-studio">
          <div className="stv-section-label">Внешний вид</div>
          <div className="stv-list">
            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Студия стиля</div>
                <div className="stv-row-desc">
                  {activeBaseLabel} · {activeGlassLabel} ·{' '}
                  {Math.round(effectiveTheme.glass.opacity * 100)}% ·{' '}
                  <span className="stv-mono">{effectiveTheme.resolvedTokens.accentHex}</span>
                </div>
              </div>
              <button
                type="button"
                className="stv-btn is-accent"
                onClick={() => {
                  setSearchQuery('');
                  setActiveTab('appearance');
                }}
              >
                Открыть
              </button>
            </div>
          </div>
        </section>
      ),
    },
    {
      id: 'bar-taskbar',
      section: 'bar',
      keywords:
        'панель задач форма плавающий док на всю ширину dock edge виджеты сторона слева справа погода монитор пк батареи сеть медиа таймер второй монитор дисплей taskbar widgets position second monitor',
      render: () => (
        <section className="stv-section" key="bar-taskbar">
          <TaskbarLivePreview
            barMode={barMode}
            widgetsPosition={widgetsPosition}
            activeWidgets={activeTaskbarWidgets}
            clockTime={previewClockTime}
            clockDate={previewClockDate}
            clockSingle={clockLayout === 'single'}
          />

          <div className="stv-section-label">Панель задач</div>
          <div className="stv-list">
            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Форма панели</div>
                <div className="stv-row-desc">
                  Компактный плавающий док или полоса от края до края экрана
                </div>
              </div>
              <SegmentedControl<'dock' | 'edge'>
                options={BAR_MODE_OPTIONS}
                value={barMode}
                ariaLabel="Форма панели"
                compact
                disabled={busyKey === 'barMode'}
                onChange={(next) => void runAction('barMode', () => onSetBarMode(next))}
              />
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Сторона виджетов</div>
                <div className="stv-row-desc">
                  Расположение включённых модулей на панели задач
                </div>
              </div>
              <SegmentedControl<TaskbarWidgetsPosition>
                options={WIDGETS_SIDE_OPTIONS}
                value={widgetsPosition}
                ariaLabel="Сторона виджетов"
                compact
                disabled={busyKey === 'widgetsPosition'}
                onChange={(next) =>
                  void runAction('widgetsPosition', () =>
                    onSetTaskbarWidgets({ widgetsPosition: next }),
                  )
                }
              />
            </div>

            <div className="stv-row is-stacked">
              <div className="stv-row-head">
                <div className="stv-row-title">Модули на панели</div>
                <span className="stv-row-meta stv-mono">
                  {activeTaskbarWidgets.length} / {TASKBAR_WIDGET_ITEMS.length}
                </span>
              </div>
              <div className="stv-widget-grid">
                {TASKBAR_WIDGET_ITEMS.map((item) => {
                  const enabled = activeTaskbarWidgets.includes(item.id);
                  return (
                    <button
                      key={item.id}
                      type="button"
                      role="switch"
                      aria-checked={enabled}
                      disabled={busyKey === `tw:${item.id}`}
                      className={`stv-widget-pill${enabled ? ' is-active' : ''}`}
                      onClick={() => toggleTaskbarWidget(item.id)}
                    >
                      <span className="stv-widget-pill-ic">{item.icon}</span>
                      <span className="stv-widget-pill-lbl">{item.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Второй монитор</div>
                <div className="stv-row-desc">
                  Какую панель показывать на дополнительных экранах
                </div>
              </div>
              <SegmentedControl<SecondaryTaskbarMode>
                options={SECONDARY_MONITOR_OPTIONS}
                value={secondaryMode}
                ariaLabel="Режим второго монитора"
                compact
                disabled={busyKey === 'secondaryMode'}
                onChange={(next) =>
                  void runAction('secondaryMode', () => onSetSecondaryMode(next))
                }
              />
            </div>
          </div>
        </section>
      ),
    },
    {
      id: 'bar-weather-clock',
      section: 'bar',
      keywords:
        'погода город поиск автоопределение цельсий фаренгейт часы дата время формат краткий цифрами только время по центру по краю в строку секунды день недели weather city clock date time',
      render: () => (
        <section className="stv-section" key="bar-weather-clock">
          <div className="stv-section-label">
            {isMac ? 'Погода' : 'Погода и часы'}
          </div>
          <div className="stv-list">
            <div className="stv-row is-stacked">
              <div className="stv-row-head">
                <div className="stv-row-text">
                  <div className="stv-row-title">Город погоды</div>
                  <div className="stv-row-desc">
                    {weatherCity || 'Автоопределение по сети'}
                  </div>
                </div>
                <div className="stv-row-controls">
                  <SegmentedControl<'c' | 'f'>
                    options={WEATHER_UNIT_OPTIONS}
                    value={weatherUnits}
                    ariaLabel="Единицы температуры"
                    compact
                    disabled={busyKey === 'tw:units'}
                    onChange={(next) =>
                      void runAction('tw:units', () =>
                        onSetTaskbarWidgets({ weatherUnits: next }),
                      )
                    }
                  />
                  <button
                    type="button"
                    className={`stv-btn${cityOpen ? ' is-open' : ''}`}
                    aria-expanded={cityOpen}
                    onClick={() => setCityOpen((v) => !v)}
                  >
                    <span>{cityOpen ? 'Скрыть' : 'Изменить'}</span>
                  </button>
                </div>
              </div>

              <div className={`stv-disclosure${cityOpen ? ' is-open' : ''}`}>
                <div className="stv-disclosure-inner">
                  <div className="stv-city-bar">
                    <input
                      type="text"
                      className="stv-input"
                      value={cityQuery}
                      onChange={(e) => setCityQuery(e.target.value)}
                      placeholder="Введите название города…"
                      aria-label="Поиск города для погоды"
                    />
                    <button
                      type="button"
                      className="stv-btn"
                      disabled={
                        busyKey === 'tw:autoCity' || (!weatherCity && tw?.weatherLat == null)
                      }
                      onClick={() => {
                        setCityQuery('');
                        setCityResults([]);
                        void runAction('tw:autoCity', () =>
                          onSetTaskbarWidgets({
                            weatherCity: '',
                            weatherLat: null,
                            weatherLon: null,
                          }),
                        );
                      }}
                    >
                      Автоопределение
                    </button>
                  </div>

                  {citySearching && <div className="stv-city-msg">Поиск городов…</div>}
                  {citySearchError && (
                    <div className="stv-city-msg is-err" role="alert">
                      {citySearchError}
                    </div>
                  )}
                  {!citySearching &&
                    !citySearchError &&
                    cityQuery.trim().length >= 2 &&
                    cityResults.length === 0 && (
                      <div className="stv-city-msg">Город не найден</div>
                    )}
                  {cityResults.length > 0 && (
                    <div className="stv-city-results">
                      {cityResults.map((opt, idx) => {
                        const sub = formatCityOptionSubtitle(opt);
                        return (
                          <button
                            key={`${opt.name}-${opt.lat}-${opt.lon}-${idx}`}
                            type="button"
                            className="stv-city-opt"
                            disabled={busyKey === 'tw:city'}
                            onClick={() => {
                              setCityQuery('');
                              setCityResults([]);
                              setCityOpen(false);
                              void runAction('tw:city', () =>
                                onSetTaskbarWidgets({
                                  weatherCity: opt.name,
                                  weatherLat: opt.lat,
                                  weatherLon: opt.lon,
                                }),
                              );
                            }}
                          >
                            <span className="stv-city-opt-name">{opt.name}</span>
                            {sub && <span className="stv-city-opt-sub">{sub}</span>}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>
            </div>

            {!isMac && (
              <>
                <div className="stv-row">
                  <div className="stv-row-text">
                    <div className="stv-row-title">Формат даты</div>
                    <div className="stv-row-desc stv-mono">
                      {formatClockSamplePreview(
                        clockDateFormat,
                        clockLayout,
                        clockShowSeconds,
                        clockShowWeekday,
                      )}
                    </div>
                  </div>
                  <SegmentedControl<ClockDateFormat>
                    options={CLOCK_DATE_OPTIONS}
                    value={clockDateFormat}
                    ariaLabel="Формат даты"
                    compact
                    disabled={busyKey === 'clockDateFormat'}
                    onChange={(next) =>
                      void runAction('clockDateFormat', () =>
                        onSetAppearance({ clockDateFormat: next }),
                      )
                    }
                  />
                </div>

                <div className="stv-row">
                  <div className="stv-row-text">
                    <div className="stv-row-title">Компоновка часов</div>
                    <div className="stv-row-desc">
                      Выравнивание времени и даты в правой части панели
                    </div>
                  </div>
                  <SegmentedControl<ClockLayout>
                    options={CLOCK_LAYOUT_OPTIONS}
                    value={clockLayout}
                    ariaLabel="Расположение часов"
                    compact
                    disabled={busyKey === 'clockLayout'}
                    onChange={(next) =>
                      void runAction('clockLayout', () =>
                        onSetAppearance({ clockLayout: next }),
                      )
                    }
                  />
                </div>

                <div className="stv-row">
                  <div className="stv-row-text">
                    <div className="stv-row-title">Секунды в часах</div>
                    <div className="stv-row-desc">Показывать точное время с секундами</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={clockShowSeconds}
                    aria-label="Секунды в часах"
                    disabled={busyKey === 'clockShowSeconds'}
                    className={`glass-switch ${clockShowSeconds ? 'on' : ''}`}
                    onClick={() =>
                      void runAction('clockShowSeconds', () =>
                        onSetAppearance({ clockShowSeconds: !clockShowSeconds }),
                      )
                    }
                  >
                    <span className="glass-switch-thumb" />
                  </button>
                </div>

                <div className="stv-row">
                  <div className="stv-row-text">
                    <div className="stv-row-title">День недели</div>
                    <div className="stv-row-desc">Короткое название дня рядом с датой</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={clockShowWeekday}
                    aria-label="День недели"
                    disabled={busyKey === 'clockShowWeekday'}
                    className={`glass-switch ${clockShowWeekday ? 'on' : ''}`}
                    onClick={() =>
                      void runAction('clockShowWeekday', () =>
                        onSetAppearance({ clockShowWeekday: !clockShowWeekday }),
                      )
                    }
                  >
                    <span className="glass-switch-thumb" />
                  </button>
                </div>
              </>
            )}
          </div>
        </section>
      ),
    },
    {
      id: 'mac-command-key',
      section: 'bar',
      keywords:
        'command cmd клавиша открытия универсальный доступ accessibility позиция окна по центру снизу dock терминал terminal iterm warp ghostty macos',
      render: () => (
        <section className="stv-section" key="mac-command-key">
          <div className="stv-section-label">Управление на Mac</div>
          <div className="stv-list">
            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Клавиша открытия (⌘ Command)</div>
                <div className="stv-row-desc">Одиночное нажатие для вызова «Пуск»</div>
              </div>
              <SegmentedControl<MacCommandKeyMode>
                options={MAC_COMMAND_KEY_OPTIONS}
                value={macCommandKey}
                ariaLabel="Клавиша открытия Command"
                compact
                disabled={busyKey === 'mac:commandKey'}
                onChange={(next) =>
                  void runAction('mac:commandKey', () =>
                    onSetMacSettings({ macCommandKey: next }),
                  )
                }
              />
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Универсальный доступ</div>
                <div className="stv-row-desc">
                  Требуется для перехвата одиночного нажатия ⌘ Command
                </div>
              </div>
              <div className="stv-row-controls">
                <span
                  className={`stv-status-pill ${accessibilityTrusted === true ? 'is-ok' : 'is-warn'}`}
                >
                  {accessibilityTrusted === true ? 'Разрешено' : 'Нужен доступ'}
                </span>
                <button
                  type="button"
                  className="stv-btn"
                  disabled={busyKey === 'mac:axSettings'}
                  onClick={() =>
                    void runAction('mac:axSettings', onOpenAccessibilitySettings)
                  }
                >
                  Настройки macOS
                </button>
              </div>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Позиция окна</div>
                <div className="stv-row-desc">По центру как Spotlight или снизу над Dock</div>
              </div>
              <SegmentedControl<MacWindowPosition>
                options={MAC_WINDOW_POSITION_OPTIONS}
                value={macWindowPosition}
                ariaLabel="Позиция окна PrismBar"
                compact
                disabled={busyKey === 'mac:windowPosition'}
                onChange={(next) =>
                  void runAction('mac:windowPosition', () =>
                    onSetMacSettings({ macWindowPosition: next }),
                  )
                }
              />
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Терминал по умолчанию</div>
              </div>
              <SegmentedControl<MacTerminalApp>
                options={MAC_TERMINAL_OPTIONS}
                value={macTerminalApp}
                ariaLabel="Терминал по умолчанию"
                compact
                disabled={busyKey === 'mac:terminalApp'}
                onChange={(next) =>
                  void runAction('mac:terminalApp', () =>
                    onSetMacSettings({ macTerminalApp: next }),
                  )
                }
              />
            </div>
          </div>
        </section>
      ),
    },
    {
      id: 'start-behavior-spaces',
      section: 'bar',
      keywords: `пуск запоминать активное пространство размер плиток маленький средний большой индекс программ игр обновить пространства вкладки виджеты игровые комбо start remember space tile size index refresh ${spacesList.map((s) => s.name).join(' ')}`,
      render: () => (
        <section className="stv-section" key="start-behavior-spaces">
          <div className="stv-section-label">Меню «Пуск» и пространства</div>
          <div className="stv-list">
            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Запоминать активное пространство</div>
                <div className="stv-row-desc">
                  Открывать последнюю выбранную вкладку при нажатии {isMac ? '⌘' : 'Win'}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={startRememberSpace}
                aria-label="Запоминать активное пространство"
                disabled={busyKey === 'startRememberSpace'}
                className={`glass-switch ${startRememberSpace ? 'on' : ''}`}
                onClick={() =>
                  void runAction('startRememberSpace', () =>
                    onSetAppearance({ startRememberSpace: !startRememberSpace }),
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Размер плиток по умолчанию</div>
                <div className="stv-row-desc">Сетка закреплённых приложений в «Пуск»</div>
              </div>
              <SegmentedControl<TileSize>
                options={TILE_SIZE_OPTIONS}
                value={defaultTileSize}
                ariaLabel="Размер плиток по умолчанию"
                compact
                disabled={busyKey === 'defaultTileSize'}
                onChange={(next) =>
                  void runAction('defaultTileSize', () =>
                    onSetAppearance({ defaultTileSize: next }),
                  )
                }
              />
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">
                  {isMac ? 'Индекс программ и файлов' : 'Индекс программ и игр'}
                </div>
                <div className="stv-row-desc">
                  {isMac
                    ? 'Пересканировать установленные приложения и папки'
                    : 'Обновить каталог программ, Steam и игровых библиотек'}
                </div>
              </div>
              <button
                type="button"
                className="stv-btn"
                disabled={busyKey === 'refreshIndexes'}
                onClick={() => void runAction('refreshIndexes', onRefreshIndexes)}
              >
                <RefreshIcon className="ic12" />
                <span>{busyKey === 'refreshIndexes' ? 'Обновление…' : 'Обновить'}</span>
              </button>
            </div>

            {spacesList.map((sp) => {
              const headerCount = sp.headerWidgets?.length ?? 0;
              const sideCount = sp.widgets?.length ?? 0;
              const isExpanded = expandedSpaceId === sp.id;
              return (
                <div key={sp.id} className="stv-row is-stacked">
                  <div className="stv-row-head">
                    <div className="stv-space-lead">
                      <span
                        className="stv-space-dot"
                        style={{ background: sp.accentHex || '#818CF8' }}
                      />
                      <div className="stv-row-text">
                        <div className="stv-row-title">{sp.name}</div>
                        <div className="stv-row-desc stv-mono">
                          Плиток: {sp.items.length} · Виджетов: {sideCount}
                          {headerCount > 0 ? ` · Шапка: ${headerCount}` : ''}
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`stv-btn${!onOpenSpaceWidgets && isExpanded ? ' is-open' : ''}`}
                      aria-expanded={!onOpenSpaceWidgets ? isExpanded : undefined}
                      onClick={() => {
                        if (onOpenSpaceWidgets) {
                          onOpenSpaceWidgets?.(sp.id);
                        } else {
                          setExpandedSpaceId((prev) => (prev === sp.id ? null : sp.id));
                        }
                      }}
                    >
                      <SlidersIcon className="ic12" />
                      <span>{!onOpenSpaceWidgets && isExpanded ? 'Свернуть' : 'Виджеты'}</span>
                    </button>
                  </div>

                  {!onOpenSpaceWidgets && (
                    <div className={`stv-disclosure${isExpanded ? ' is-open' : ''}`}>
                      <div className="stv-disclosure-inner">
                        <div className="stv-chip-wrap">
                          {supportedSpaceWidgetLabels.map((w) => {
                            const active = sp.widgets.includes(w.id);
                            return (
                              <button
                                key={w.id}
                                type="button"
                                disabled={busyKey === `spw:${sp.id}:${w.id}`}
                                className={`stv-chip${active ? ' is-active' : ''}`}
                                onClick={() => {
                                  const nextWidgets = active
                                    ? sp.widgets.filter((id) => id !== w.id)
                                    : [...sp.widgets, w.id];
                                  void runAction(`spw:${sp.id}:${w.id}`, () =>
                                    setSpaceWidgets(sp.id, nextWidgets).then(() => {}),
                                  );
                                }}
                              >
                                {w.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      ),
    },
    {
      id: 'bar-hidden-recovery',
      section: 'bar',
      keywords: `скрытые значки трея скрытые устройства батарей беспроводные мышь наушники геймпад bluetooth razer logitech playstation xbox tray battery hidden restore ${hiddenTrayKeys.join(' ')} ${hiddenBatteryIds.join(' ')}`,
      render: () => {
        const expanded = hiddenRecoveryOpen || totalHiddenItems > 0;
        return (
          <section className="stv-section" key="bar-hidden-recovery">
            <div className="stv-section-label">
              {isMac ? 'Скрытые устройства' : 'Скрытые значки и устройства'}
            </div>
            <div className="stv-list">
              <div className="stv-row is-stacked">
                <button
                  type="button"
                  className="stv-row-collapse-btn"
                  aria-expanded={expanded}
                  onClick={() => setHiddenRecoveryOpen((v) => !v)}
                >
                  <div className="stv-row-text">
                    <div className="stv-row-title">
                      {isMac
                        ? 'Скрытые устройства батарей'
                        : 'Скрытые значки трея и батареи'}
                    </div>
                    <div className="stv-row-desc">
                      {totalHiddenItems > 0
                        ? `Скрыто элементов: ${totalHiddenItems}`
                        : 'Все значки и устройства сейчас отображаются'}
                    </div>
                  </div>
                  <ChevronDownIcon
                    className={`ic14 stv-chevron${expanded ? ' is-open' : ''}`}
                  />
                </button>

                <div className={`stv-disclosure${expanded ? ' is-open' : ''}`}>
                  <div className="stv-disclosure-inner stv-hidden-recovery-body">
                    {!isMac && (
                      <div className="stv-hidden-sub">
                        <div className="stv-hidden-sub-head">
                          <span className="stv-hidden-sub-title">
                            Скрытые значки трея
                            {hiddenTrayKeys.length > 0 ? ` (${hiddenTrayKeys.length})` : ''}
                          </span>
                          {hiddenTrayKeys.length > 0 && (
                            <button
                              type="button"
                              className="stv-link-btn"
                              disabled={busyKey === 'restoreAllTray'}
                              onClick={() =>
                                void runAction('restoreAllTray', onRestoreAllTrayApps)
                              }
                            >
                              Показать все
                            </button>
                          )}
                        </div>
                        {hiddenTrayKeys.length === 0 ? (
                          <div className="stv-row-desc">Нет скрытых значков в трее</div>
                        ) : (
                          <div className="stv-chip-wrap">
                            {hiddenTrayKeys.map((key) => (
                              <button
                                key={key}
                                type="button"
                                className="stv-chip is-removable"
                                title={`Вернуть ${key}`}
                                disabled={busyKey === `tray:${key}`}
                                onClick={() =>
                                  void runAction(`tray:${key}`, () => onRestoreTrayApp(key))
                                }
                              >
                                <span>{formatHiddenTrayLabel(key)}</span>
                                <XIcon10 />
                              </button>
                            ))}
                          </div>
                        )}
                      </div>
                    )}

                    <div className="stv-hidden-sub">
                      <div className="stv-hidden-sub-head">
                        <span className="stv-hidden-sub-title">
                          Скрытые устройства батарей
                          {hiddenBatteryIds.length > 0 ? ` (${hiddenBatteryIds.length})` : ''}
                        </span>
                        {hiddenBatteryIds.length > 0 && (
                          <button
                            type="button"
                            className="stv-link-btn"
                            disabled={busyKey === 'restoreAllBatteries'}
                            onClick={() =>
                              void runAction('restoreAllBatteries', async () => {
                                await restoreAllBatteryDevices();
                              })
                            }
                          >
                            Показать все
                          </button>
                        )}
                      </div>
                      {hiddenBatteryIds.length === 0 ? (
                        <div className="stv-row-desc">Нет скрытых беспроводных устройств</div>
                      ) : (
                        <div className="stv-chip-wrap">
                          {hiddenBatteryIds.map((id) => {
                            const label = formatHiddenBatteryLabel(id);
                            return (
                              <button
                                key={id}
                                type="button"
                                className="stv-chip is-removable"
                                title={`Показать ${label}`}
                                aria-label={`Показать ${label}`}
                                disabled={busyKey === `battery:${id}`}
                                onClick={() =>
                                  void runAction(`battery:${id}`, async () => {
                                    await restoreBatteryDevice(id);
                                  })
                                }
                              >
                                <span>{label}</span>
                                <XIcon10 />
                              </button>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </section>
        );
      },
    },
    {
      id: 'apps-explorer',
      section: 'apps',
      keywords:
        'проводник obsidian explorer win+e файловый менеджер по умолчанию папки вкладки восстанавливать скрытые файлы размер папок две панели dual pane tabs hidden folder sizes',
      render: () => (
        <section className="stv-section" key="apps-explorer">
          <div className="stv-section-head">
            <span className="stv-section-label">Obsidian Explorer</span>
            <button
              type="button"
              className="stv-link-btn"
              onClick={() => {
                if (onOpenExplorer) {
                  onOpenExplorer();
                } else if (isTauri()) {
                  void openNewExplorerWindow().catch(() => {});
                }
              }}
            >
              <ExternalWindowIcon className="ic12" />
              <span>Открыть Проводник</span>
            </button>
          </div>
          <div className="stv-list">
            {!isMac && (
              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Файловый менеджер по умолчанию</div>
                  <div className="stv-row-desc">
                    Открывать Obsidian Explorer по <span className="stv-kbd-inline">Win+E</span> и
                    при команде «Показать в папке» из других программ
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={hk.winE}
                  aria-label="Файловый менеджер по умолчанию"
                  disabled={busyKey === 'hotkey:winE'}
                  className={`glass-switch ${hk.winE ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('hotkey:winE', () => onSetHotkeys({ winE: !hk.winE }))
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>
            )}

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Восстанавливать вкладки при открытии</div>
                <div className="stv-row-desc">
                  Возвращать открытые папки после закрытия окна Проводника
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={explorerRestoreTabsOnOpen}
                aria-label="Восстанавливать вкладки при открытии"
                disabled={busyKey === 'explorer:restoreTabs'}
                className={`glass-switch ${explorerRestoreTabsOnOpen ? 'on' : ''}`}
                onClick={() =>
                  void runAction('explorer:restoreTabs', () =>
                    onSetExplorerRestoreTabs(!explorerRestoreTabsOnOpen),
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Показывать скрытые файлы</div>
                <div className="stv-row-desc">
                  Отображать системные и скрытые файлы в списке папок
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={explorerShowHidden}
                aria-label="Показывать скрытые файлы"
                disabled={busyKey === 'explorer:showHidden'}
                className={`glass-switch ${explorerShowHidden ? 'on' : ''}`}
                onClick={() =>
                  void runAction('explorer:showHidden', () =>
                    onSaveExplorerSession({ showHidden: !explorerShowHidden }),
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Вычислять размеры папок</div>
                <div className="stv-row-desc">
                  Асинхронно подсчитывать занятый объём каталогов в таблице
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={explorerShowFolderSizes}
                aria-label="Вычислять размеры папок"
                disabled={busyKey === 'explorer:showFolderSizes'}
                className={`glass-switch ${explorerShowFolderSizes ? 'on' : ''}`}
                onClick={() =>
                  void runAction('explorer:showFolderSizes', () =>
                    onSaveExplorerSession({ showFolderSizes: !explorerShowFolderSizes }),
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Двухпанельный режим</div>
                <div className="stv-row-desc">
                  Открывать две независимые файловые панели рядом
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={explorerDualPane}
                aria-label="Двухпанельный режим"
                disabled={busyKey === 'explorer:dualPane'}
                className={`glass-switch ${explorerDualPane ? 'on' : ''}`}
                onClick={() =>
                  void runAction('explorer:dualPane', () =>
                    onSaveExplorerSession({ dualPane: !explorerDualPane }),
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>
          </div>
        </section>
      ),
    },
    {
      id: 'apps-task-manager',
      section: 'apps',
      keywords:
        'диспетчер задач task manager ctrl+shift+esc процессы интервал обновления частота датчики сенсоры помощник helper elevated',
      render: () => {
        const helperConnected = Boolean(helperStatus?.connected && !helperStatus.versionMismatch);
        const helperPid = helperStatus?.helperPid ?? null;
        return (
          <section className="stv-section" key="apps-task-manager">
            <div className="stv-section-head">
              <span className="stv-section-label">Obsidian Task Manager</span>
              <button
                type="button"
                className="stv-link-btn"
                onClick={() => {
                  if (onOpenTaskManager) {
                    onOpenTaskManager();
                  } else if (isTauri()) {
                    void openTaskManager().catch(() => {});
                  }
                }}
              >
                <ExternalWindowIcon className="ic12" />
                <span>Открыть Диспетчер</span>
              </button>
            </div>
            <div className="stv-list">
              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Заменять Ctrl+Shift+Esc</div>
                  <div className="stv-row-desc">
                    Открывать Диспетчер задач PrismBar вместо системного
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={hk.ctrlShiftEsc}
                  aria-label="Заменять Ctrl+Shift+Esc"
                  disabled={busyKey === 'hotkey:ctrlShiftEsc'}
                  className={`glass-switch ${hk.ctrlShiftEsc ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('hotkey:ctrlShiftEsc', () =>
                      onSetHotkeys({ ctrlShiftEsc: !hk.ctrlShiftEsc }),
                    )
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Повторное нажатие скрывает окно</div>
                  <div className="stv-row-desc">
                    Если Диспетчер уже открыт, повторный Ctrl+Shift+Esc закроет его
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={tmRepeatPressHides}
                  aria-label="Повторное нажатие скрывает окно"
                  disabled={busyKey === 'tm:repeatPressHides'}
                  className={`glass-switch ${tmRepeatPressHides ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('tm:repeatPressHides', () =>
                      onSetTaskManagerSettings({ repeatPressHides: !tmRepeatPressHides }),
                    )
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Интервал обновления</div>
                  <div className="stv-row-desc">Частота опроса процессов и графиков</div>
                </div>
                <SegmentedControl<'500' | '1000' | '2000' | '0'>
                  options={TM_POLL_OPTIONS}
                  value={tmPollValue}
                  ariaLabel="Интервал обновления Диспетчера задач"
                  compact
                  disabled={busyKey === 'tm:pollIntervalMs'}
                  onChange={(next) =>
                    void runAction('tm:pollIntervalMs', () =>
                      onSetTaskManagerSettings({ pollIntervalMs: Number(next) }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Вид списка процессов</div>
                  <div className="stv-row-desc">
                    Группировать дочерние процессы или показывать плоским списком
                  </div>
                </div>
                <SegmentedControl<ProcessesViewMode>
                  options={TM_VIEW_OPTIONS}
                  value={tmViewMode}
                  ariaLabel="Вид списка процессов"
                  compact
                  disabled={busyKey === 'tm:processesViewMode'}
                  onChange={(next) =>
                    void runAction('tm:processesViewMode', () =>
                      onSetTaskManagerSettings({ processesViewMode: next }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Сворачивать фоновые процессы</div>
                  <div className="stv-row-desc">
                    Держать системные службы свёрнутыми по умолчанию
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={tmBackgroundCollapsed}
                  aria-label="Сворачивать фоновые процессы"
                  disabled={busyKey === 'tm:backgroundCollapsed'}
                  className={`glass-switch ${tmBackgroundCollapsed ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('tm:backgroundCollapsed', () =>
                      onSetTaskManagerSettings({
                        backgroundCollapsed: !tmBackgroundCollapsed,
                      }),
                    )
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Уровень датчиков</div>
                  <div className="stv-row-desc">
                    Глубина чтения температур CPU, GPU и накопителей
                  </div>
                </div>
                <SegmentedControl<SensorTierMode>
                  options={TM_SENSOR_OPTIONS}
                  value={tmSensorTier}
                  ariaLabel="Уровень датчиков"
                  compact
                  disabled={busyKey === 'tm:sensorTier'}
                  onChange={(next) =>
                    void runAction('tm:sensorTier', () =>
                      onSetTaskManagerSettings({ sensorTier: next }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Привилегированный помощник</div>
                  <div className="stv-row-desc">
                    {helperConnected
                      ? `Подключён${helperPid ? ` · PID ${helperPid}` : ''} — доступны окна администратора, датчики и закрытие процессов`
                      : 'Отключён — часть действий с окнами администратора ограничена'}
                  </div>
                </div>
                <div className="stv-row-controls">
                  <span
                    className={`stv-status-pill ${helperConnected ? 'is-ok' : 'is-warn'}`}
                  >
                    {helperConnected ? 'Активен' : 'Не активен'}
                  </span>
                  <button
                    type="button"
                    className="stv-btn"
                    disabled={busyKey === 'tm:reconnectHelper'}
                    onClick={() =>
                      void runAction('tm:reconnectHelper', async () => {
                        if (onReconnectHelper) {
                          await onReconnectHelper();
                        } else {
                          await reconnectElevatedHelper();
                        }
                      })
                    }
                  >
                    <RefreshIcon className="ic12" />
                    <span>Переподключить</span>
                  </button>
                </div>
              </div>
            </div>
          </section>
        );
      },
    },
    {
      id: 'overlays-hotkeys',
      section: 'overlays',
      keywords:
        'горячие клавиши hotkeys win+e explorer проводник ctrl+shift+esc диспетчер задач task manager alt+tab переключатель win+v буфер обмена win+x',
      render: () => {
        const items: ReadonlyArray<{
          key: keyof typeof hk;
          chord: string;
          title: string;
          desc: string;
        }> = [
          {
            key: 'winStart',
            chord: 'Win',
            title: 'Меню «Пуск»',
            desc: 'Открывать «Пуск» PrismBar одиночным нажатием клавиши Win',
          },
          {
            key: 'winX',
            chord: 'Win+X',
            title: 'Меню быстрых команд',
            desc: 'Системные инструменты и управление питанием у кнопки «Пуск»',
          },
          {
            key: 'winE',
            chord: 'Win+E',
            title: 'Проводник PrismBar',
            desc: 'Открывать Obsidian Explorer и обрабатывать папки по умолчанию',
          },
          {
            key: 'ctrlShiftEsc',
            chord: 'Ctrl+Shift+Esc',
            title: 'Диспетчер задач',
            desc: 'Открывать Obsidian Task Manager поверх рабочего стола',
          },
          {
            key: 'altTab',
            chord: 'Alt+Tab',
            title: 'Переключатель окон',
            desc: 'Быстрое переключение между открытыми окнами',
          },
          {
            key: 'winV',
            chord: 'Win+V',
            title: 'Буфер обмена',
            desc: 'Открывать историю скопированного текста и снимков',
          },
        ];

        return (
          <section className="stv-section" key="overlays-hotkeys">
            <div className="stv-section-label">Системные сочетания клавиш</div>
            <div className="stv-list">
              {items.map((item) => {
                const enabled = hk[item.key];
                const busyId = `hotkey:${item.key}`;
                return (
                  <div className="stv-row" key={item.key}>
                    <div className="stv-row-text">
                      <div className="stv-row-title">
                        <span className="stv-kbd-inline">{item.chord}</span>
                        <span>{item.title}</span>
                      </div>
                      <div className="stv-row-desc">{item.desc}</div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={enabled}
                      aria-label={`${item.chord} ${item.title}`}
                      disabled={busyKey === busyId}
                      className={`glass-switch ${enabled ? 'on' : ''}`}
                      onClick={() =>
                        void runAction(busyId, () => onSetHotkeys({ [item.key]: !enabled }))
                      }
                    >
                      <span className="glass-switch-thumb" />
                    </button>
                  </div>
                );
              })}
            </div>
          </section>
        );
      },
    },
    {
      id: 'overlays-alttab',
      section: 'overlays',
      keywords:
        'переключатель окон alt+tab монитор текущий все мониторы компактный список сетка превью миниатюры alttab compact monitor',
      render: () => {
        const { currentMonitorOnly, compactMode } = normalizeAltTabSettings(config?.alttab);
        return (
          <section className="stv-section" key="overlays-alttab">
            <div className="stv-section-label">Переключатель окон (Alt+Tab)</div>
            <div className="stv-list">
              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Область окон</div>
                  <div className="stv-row-desc">
                    Показывать окна со всех экранов или только с активного
                  </div>
                </div>
                <SegmentedControl<'all' | 'current'>
                  options={ALTTAB_MONITOR_OPTIONS}
                  value={currentMonitorOnly ? 'current' : 'all'}
                  ariaLabel="Мониторы в переключателе окон"
                  compact
                  disabled={busyKey === 'alttab:monitor'}
                  onChange={(next) =>
                    void runAction('alttab:monitor', () =>
                      onSetAltTabSettings({ currentMonitorOnly: next === 'current' }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Режим отображения</div>
                  <div className="stv-row-desc">
                    Живые миниатюры окон или компактный список по названиям
                  </div>
                </div>
                <SegmentedControl<'grid' | 'compact'>
                  options={ALTTAB_MODE_OPTIONS}
                  value={compactMode ? 'compact' : 'grid'}
                  ariaLabel="Режим отображения переключателя окон"
                  compact
                  disabled={busyKey === 'alttab:mode'}
                  onChange={(next) =>
                    void runAction('alttab:mode', () =>
                      onSetAltTabSettings({ compactMode: next === 'compact' }),
                    )
                  }
                />
              </div>
            </div>
          </section>
        );
      },
    },
    {
      id: 'overlays-osd',
      section: 'overlays',
      keywords: `системные плашки osd экранные индикаторы громкость яркость раскладка caps lock num lock медиа позиция размещение уведомления индикатор скрытые источники volume brightness layout media ignored ${ignoredMediaApps.join(' ')}`,
      render: () => {
        const osd = normalizeOsdSettings(config?.osd);
        const categoryItems: Array<{
          key: 'volume' | 'brightness' | 'layout' | 'lockKeys' | 'media';
          title: string;
          desc: string;
        }> = [
          {
            key: 'volume',
            title: 'Громкость',
            desc: 'Клавиши громкости, микшер и прокрутка на панели',
          },
          {
            key: 'brightness',
            title: 'Яркость',
            desc: 'Изменение яркости экрана и совместимых мониторов',
          },
          {
            key: 'layout',
            title: 'Раскладка',
            desc: 'Смена языка ввода в активном окне',
          },
          {
            key: 'lockKeys',
            title: 'Caps / Num Lock',
            desc: 'Переключение режимов Caps Lock и Num Lock',
          },
          {
            key: 'media',
            title: 'Медиа',
            desc: 'Смена трека с обложкой из системного плеера',
          },
        ];

        const osdPositionOptions: SegmentedOption<OsdPosition>[] = OSD_POSITION_OPTIONS.map(
          (opt) => ({
            value: opt.id,
            label: opt.label,
          }),
        );

        return (
          <section className="stv-section" key="overlays-osd">
            <div className="stv-section-label">Экранные индикаторы (OSD)</div>
            <div className="stv-list">
              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Показывать экранные индикаторы</div>
                  <div className="stv-row-desc">
                    Компактные плашки поверх окон и игр без перехвата фокуса
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={osd.enabled}
                  aria-label="Показывать системные плашки OSD"
                  disabled={busyKey === 'osd:enabled'}
                  className={`glass-switch ${osd.enabled ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('osd:enabled', () =>
                      onSetOsdSettings({ enabled: !osd.enabled }),
                    )
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>

              {categoryItems.map((item) => {
                const checked = osd[item.key];
                const busyId = `osd:${item.key}`;
                return (
                  <div
                    className={`stv-row${!osd.enabled ? ' is-dim' : ''}`}
                    key={item.key}
                  >
                    <div className="stv-row-text">
                      <div className="stv-row-title">{item.title}</div>
                      <div className="stv-row-desc">{item.desc}</div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={checked}
                      aria-label={`OSD: ${item.title}`}
                      disabled={!osd.enabled || busyKey === busyId}
                      className={`glass-switch ${checked ? 'on' : ''}`}
                      onClick={() =>
                        void runAction(busyId, () => onSetOsdSettings({ [item.key]: !checked }))
                      }
                    >
                      <span className="glass-switch-thumb" />
                    </button>
                  </div>
                );
              })}

              <div className={`stv-row is-stacked${!osd.enabled ? ' is-dim' : ''}`}>
                <div className="stv-row-title">Позиция на экране</div>
                <SegmentedControl<OsdPosition>
                  options={osdPositionOptions}
                  value={osd.position}
                  ariaLabel="Позиция системных плашек OSD"
                  compact
                  disabled={!osd.enabled || busyKey === 'osd:position'}
                  onChange={(next) =>
                    void runAction('osd:position', () =>
                      onSetOsdSettings({ position: next }),
                    )
                  }
                />
              </div>

              {ignoredMediaApps.length > 0 && (
                <div className="stv-row is-stacked">
                  <div className="stv-row-title">
                    Скрытые источники медиа ({ignoredMediaApps.length})
                  </div>
                  <div className="stv-chip-wrap">
                    {ignoredMediaApps.map((appId) => {
                      const label = formatIgnoredMediaAppLabel(appId);
                      const busyId = `media:unignore:${appId}`;
                      return (
                        <button
                          key={appId}
                          type="button"
                          className="stv-chip is-removable"
                          title={`Вернуть источник: ${appId}`}
                          aria-label={`Вернуть источник медиа ${label}`}
                          disabled={busyKey === busyId}
                          onClick={() =>
                            void runAction(busyId, () => onUnignoreMediaApp(appId))
                          }
                        >
                          <span>{label}</span>
                          <XIcon10 />
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          </section>
        );
      },
    },
    {
      id: 'overlays-clipboard',
      section: 'overlays',
      keywords:
        'буфер обмена win+v история скриншоты картинки лимит записей память курсор центр clipboard history memory limit anchor',
      render: () => {
        const clipCfg = normalizeClipboardSettings(config?.clipboard);
        const anchorOptions: SegmentedOption<ClipboardAnchorMode>[] =
          CLIPBOARD_ANCHOR_OPTIONS.map((opt) => ({
            value: opt.id,
            label: opt.label,
          }));
        const entriesOptions: SegmentedOption<string>[] = CLIPBOARD_MAX_ENTRIES_PRESETS.map(
          (n) => ({
            value: String(n),
            label: `${n}`,
          }),
        );
        const memOptions: SegmentedOption<string>[] = CLIPBOARD_MAX_MEMORY_PRESETS.map((mb) => ({
          value: String(mb),
          label: `${mb} МБ`,
        }));

        return (
          <section className="stv-section" key="overlays-clipboard">
            <div className="stv-section-label">Буфер обмена (Win+V)</div>
            <div className="stv-list">
              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Сохранять скриншоты и картинки</div>
                  <div className="stv-row-desc">
                    Запоминать скопированные изображения вместе с текстовой историей
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={clipCfg.captureImages}
                  aria-label="Сохранять скриншоты и картинки в буфере обмена"
                  disabled={busyKey === 'clipboard:captureImages'}
                  className={`glass-switch ${clipCfg.captureImages ? 'on' : ''}`}
                  onClick={() =>
                    void runAction('clipboard:captureImages', () =>
                      onSetClipboardSettings({ captureImages: !clipCfg.captureImages }),
                    )
                  }
                >
                  <span className="glass-switch-thumb" />
                </button>
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Где открывать окно</div>
                  <div className="stv-row-desc">Рядом с курсором или по центру экрана</div>
                </div>
                <SegmentedControl<ClipboardAnchorMode>
                  options={anchorOptions}
                  value={clipCfg.anchorMode}
                  ariaLabel="Позиция окна буфера обмена"
                  compact
                  disabled={busyKey === 'clipboard:anchorMode'}
                  onChange={(next) =>
                    void runAction('clipboard:anchorMode', () =>
                      onSetClipboardSettings({ anchorMode: next }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Глубина истории</div>
                  <div className="stv-row-desc">Максимальное число хранимых записей</div>
                </div>
                <SegmentedControl<string>
                  options={entriesOptions}
                  value={String(clipCfg.maxEntries)}
                  ariaLabel="Максимальное число записей буфера обмена"
                  compact
                  disabled={busyKey === 'clipboard:maxEntries'}
                  onChange={(next) =>
                    void runAction('clipboard:maxEntries', () =>
                      onSetClipboardSettings({ maxEntries: Number(next) }),
                    )
                  }
                />
              </div>

              <div className="stv-row">
                <div className="stv-row-text">
                  <div className="stv-row-title">Лимит памяти для снимков</div>
                  <div className="stv-row-desc">Ограничение кэша изображений в ОЗУ</div>
                </div>
                <SegmentedControl<string>
                  options={memOptions}
                  value={String(clipCfg.maxMemoryMb)}
                  ariaLabel="Лимит памяти буфера обмена"
                  compact
                  disabled={busyKey === 'clipboard:maxMemoryMb'}
                  onChange={(next) =>
                    void runAction('clipboard:maxMemoryMb', () =>
                      onSetClipboardSettings({ maxMemoryMb: Number(next) }),
                    )
                  }
                />
              </div>
            </div>
          </section>
        );
      },
    },
    {
      id: 'tool-screenshots',
      section: 'screenshots',
      keywords:
        'скриншоты screenshotter снимок экрана горячая клавиша редактор галерея история папка сохранения перекрестие лупа загрузка ссылка litterbox tmpfiles игры полноэкранные fullscreen',
      render: () => (
        <div className="stv-tools-host" key="tool-screenshots">
          <ToolsSettingsPanel
            config={config}
            onConfigChange={onConfigChange}
            lockedSubView="screenshots"
            initialSubSection="screenshots"
            initialSubSectionNonce={initialSectionNonce}
          />
        </div>
      ),
    },
    {
      id: 'tool-snap',
      section: 'snap',
      keywords:
        'привязка окон window snap windropper магнит центр отступ размеры пресеты варианты исключения окна администратора',
      render: () => (
        <div className="stv-tools-host" key="tool-snap">
          <ToolsSettingsPanel
            config={config}
            onConfigChange={onConfigChange}
            lockedSubView="snap"
            initialSubSection="snap"
            initialSubSectionNonce={initialSectionNonce}
          />
        </div>
      ),
    },
    {
      id: 'system-updates',
      section: 'system',
      keywords:
        'обновление версия скачать проверить актуальная релиз update version check download',
      render: () => {
        const isChecking = updateStatus === 'checking';
        const isDownloading = updateStatus === 'downloading';
        const isInstalling = updateStatus === 'installing';
        const isUpdating = isChecking || isDownloading || isInstalling;
        const pct = updateProgress?.percent ?? null;
        const statusText = isInstalling
          ? 'Устанавливаю обновление и перезапускаю…'
          : isDownloading
            ? `Загрузка v${updateInfo?.version ?? ''}${pct != null ? ` (${pct}%)` : '…'}`
            : isChecking
              ? 'Проверяю наличие обновлений…'
              : updateStatus === 'available' && updateInfo?.version
                ? `Доступна новая версия v${updateInfo.version}`
                : updateStatus === 'up-to-date'
                  ? 'Установлена последняя версия'
                  : updateStatus === 'error'
                    ? updateError || 'Не удалось проверить обновления'
                    : 'Проверка новых версий PrismBar';

        return (
          <section className="stv-section" key="system-updates">
            <div className="stv-section-label">Обновления</div>
            <div className="stv-list">
              <div className="stv-row is-stacked">
                <div className="stv-row-head">
                  <div className="stv-row-text">
                    <div className="stv-row-title">
                      PrismBar <span className="stv-mono">v{appVersion || '4.1.0'}</span>
                    </div>
                    <div
                      className={`stv-row-desc${
                        updateStatus === 'available'
                          ? ' is-accent-text'
                          : updateStatus === 'error'
                            ? ' is-danger-text'
                            : ''
                      }`}
                    >
                      {statusText}
                    </div>
                  </div>
                  <div className="stv-row-controls">
                    <button
                      type="button"
                      className="stv-btn"
                      disabled={isUpdating || !onCheckForUpdates}
                      onClick={() => {
                        if (onCheckForUpdates) {
                          void runAction('updates:check', onCheckForUpdates);
                        }
                      }}
                    >
                      <RefreshIcon className="ic12" />
                      <span>{isChecking ? 'Проверка…' : 'Проверить'}</span>
                    </button>
                    {updateInfo?.available && updateInfo.version && onInstallUpdate && (
                      <button
                        type="button"
                        className="stv-btn is-accent"
                        disabled={isUpdating}
                        onClick={() => {
                          void runAction('updates:install', onInstallUpdate);
                        }}
                      >
                        {isInstalling
                          ? 'Установка…'
                          : isDownloading
                            ? 'Загрузка…'
                            : 'Обновить'}
                      </button>
                    )}
                  </div>
                </div>
                {(isDownloading || isInstalling) && (
                  <div className="stv-progress-wrap">
                    <div className="stv-progress-bar">
                      <div
                        className={`stv-progress-fill${pct == null && !isInstalling ? ' is-indeterminate' : ''}`}
                        style={
                          pct != null || isInstalling
                            ? ({
                                '--pct': (isInstalling ? 100 : pct ?? 0) / 100,
                              } as React.CSSProperties)
                            : undefined
                        }
                      />
                    </div>
                  </div>
                )}
              </div>
            </div>
          </section>
        );
      },
    },
    {
      id: 'system-profile',
      section: 'system',
      keywords:
        'автозапуск windows резервная копия профиля экспорт импорт конфигурация autostart export import backup config',
      render: () => (
        <section className="stv-section" key="system-profile">
          <div className="stv-section-label">Запуск и резервная копия</div>
          <div className="stv-list">
            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">
                  {isMac ? 'Автозапуск PrismBar' : 'Автозапуск с Windows'}
                </div>
                <div className="stv-row-desc">
                  Запускать PrismBar автоматически при входе в систему
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={autostart}
                aria-label={isMac ? 'Автозапуск PrismBar' : 'Автозапуск с Windows'}
                disabled={busyKey === 'autostart'}
                className={`glass-switch ${autostart ? 'on' : ''}`}
                onClick={() => void runAction('autostart', () => onSetAutostart(!autostart))}
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>

            <div className="stv-row">
              <div className="stv-row-text">
                <div className="stv-row-title">Резервная копия настроек</div>
                <div className="stv-row-desc">
                  Сохранить в файл или восстановить пространства, плитки и параметры
                </div>
              </div>
              <div className="stv-row-controls">
                <button
                  type="button"
                  className="stv-btn"
                  disabled={busyKey === 'exportConfig'}
                  onClick={() => void runAction('exportConfig', onExportConfig)}
                >
                  <DownloadIcon className="ic12" />
                  <span>Экспорт</span>
                </button>
                <button
                  type="button"
                  className="stv-btn"
                  disabled={busyKey === 'importConfig'}
                  onClick={() => void runAction('importConfig', onImportConfig)}
                >
                  <UploadIcon className="ic12" />
                  <span>Импорт</span>
                </button>
              </div>
            </div>
          </div>
        </section>
      ),
    },
    {
      id: 'system-shortcuts-ref',
      section: 'system',
      keywords:
        'горячие клавиши сочетания справка win cmd ctrl tab shift esc home hotkeys shortcuts',
      render: () => (
        <section className="stv-section" key="system-shortcuts-ref">
          <div className="stv-section-label">Справка сочетаний</div>
          <div className="stv-list">
            {(isMac ? MAC_HOTKEY_ROWS : HOTKEY_ROWS).map((row) => (
              <div key={row.label} className="stv-row is-compact">
                <span className="stv-row-desc is-bright">{row.label}</span>
                <span className="stv-kbd-group">
                  {row.keys.map((k) => (
                    <span key={k} className="stv-kbd">
                      {k}
                    </span>
                  ))}
                </span>
              </div>
            ))}
          </div>
        </section>
      ),
    },
    {
      id: 'system-recovery',
      section: 'system',
      keywords: isMac
        ? 'выход закрыть завершить приложение quit exit'
        : 'восстановление вернуть штатную панель windows закрыть выход recovery exit',
      render: () => (
        <section className="stv-section" key="system-recovery">
          <div className="stv-list is-danger-subtle">
            <div className="stv-row">
              {isMac ? (
                <>
                  <div className="stv-recovery-lead">
                    <CloseWindowIcon className="ic14" />
                    <div className="stv-row-text">
                      <div className="stv-row-title">Выход из приложения</div>
                      <div className="stv-row-desc">
                        Полностью завершить фоновую работу PrismBar
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="stv-btn is-danger"
                    onClick={() => (onQuitApp ? onQuitApp() : void quitApp())}
                  >
                    Выйти из PrismBar
                  </button>
                </>
              ) : (
                <>
                  <div className="stv-recovery-lead">
                    <RestoreWindowsIcon className="ic14" />
                    <div className="stv-row-text">
                      <div className="stv-row-title">Восстановление панели Windows</div>
                      <div className="stv-row-desc">
                        Вернуть стандартную панель задач Windows и закрыть PrismBar
                      </div>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="stv-btn is-danger"
                    onClick={onRestoreWindowsAndExit}
                  >
                    Вернуть Windows
                  </button>
                </>
              )}
            </div>
          </div>
        </section>
      ),
    },
  ];

  const availableBlocks = isMac
    ? studioBlocks.filter(
        (block) =>
          block.id !== 'bar-taskbar' &&
          block.id !== 'apps-task-manager' &&
          block.section !== 'overlays' &&
          block.section !== 'snap' &&
          block.section !== 'screenshots',
      )
    : studioBlocks.filter((block) => block.id !== 'mac-command-key');

  const trimmedSearch = searchQuery.trim();
  const isSearching = trimmedSearch.length > 0;
  const matchedBlocks = isSearching
    ? availableBlocks.filter((block) => matchesSearchKeywords(block.keywords, trimmedSearch))
    : availableBlocks.filter((block) => block.section === activeTab);

  const activeMeta = tabsList.find((t) => t.id === activeTab) ?? tabsList[0];
  const isStyleStudioActive = !isSearching && activeTab === 'appearance';
  const helperConnected = Boolean(helperStatus?.connected && !helperStatus.versionMismatch);

  if (!isWindowMode && !mounted) return null;

  const searchField = (
    <div className="stv-search-wrap" data-no-drag="true">
      <SearchIcon className="ic12" />
      <input
        ref={searchInputRef}
        type="text"
        className="stv-search-input"
        value={searchQuery}
        onChange={(e) => setSearchQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && searchQuery) {
            e.preventDefault();
            e.stopPropagation();
            setSearchQuery('');
          }
        }}
        placeholder="Поиск настроек…"
        aria-label="Поиск настроек"
      />
      {searchQuery ? (
        <button
          type="button"
          className="stv-search-clear"
          aria-label="Очистить поиск"
          onClick={() => setSearchQuery('')}
        >
          <XIcon10 />
        </button>
      ) : (
        <span className="stv-search-kbd" aria-hidden="true">
          {isMac ? '⌘F' : 'Ctrl+F'}
        </span>
      )}
    </div>
  );

  const content = (
    <div
      className={`settings-modal studio-modal${isWindowMode ? ' is-window-mode' : ''}${
        isStyleStudioActive ? ' is-style-studio' : ''
      }`}
      data-phase={isWindowMode ? 'open' : phase}
      role={isWindowMode ? 'region' : 'dialog'}
      aria-label="Настройки PrismBar"
      onClick={(e) => e.stopPropagation()}
    >
      {/* Single Integrated 46px Top Chrome (ZERO double header) */}
      <header className="stv-chrome">
        <div
          className="stv-chrome-left"
          onMouseDown={windowChrome?.onDragMouseDown}
          onDoubleClick={windowChrome?.onDoubleClickMaximize}
        >
          <span className="stv-brand-mark" aria-hidden="true">
            <SettingsGearIcon className="ic14" />
          </span>
          <span className="stv-brand-title">Настройки</span>
        </div>

        <div
          className="stv-chrome-right"
          onMouseDown={windowChrome?.onDragMouseDown}
          onDoubleClick={windowChrome?.onDoubleClickMaximize}
        >
          <h1 className="stv-chrome-section">
            {isSearching ? `Поиск: «${trimmedSearch}»` : activeMeta?.title ?? 'Настройки'}
          </h1>

          <div className="stv-chrome-tools" data-no-drag="true">
            {searchField}
            {windowChrome ? (
              <div className="shell-host-actions">{windowChrome.windowControls}</div>
            ) : (
              <button
                type="button"
                className="shell-win-btn is-close"
                aria-label="Закрыть настройки"
                onClick={onClose}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            )}
          </div>
        </div>
      </header>

      {/* Main Split Workspace: Fixed 224px Rail + Scrollable Content Canvas */}
      <div className="stv-body">
        <aside className="stv-rail" aria-label="Разделы настроек">
          <nav className="stv-nav" role="tablist" aria-orientation="vertical">
            {tabsList.map((tab, idx) => {
              const isActive = !isSearching && tab.id === activeTab;
              const prevTab = idx > 0 ? tabsList[idx - 1] : null;
              const showClusterHead = prevTab === null || prevTab.cluster !== tab.cluster;

              return (
                <React.Fragment key={tab.id}>
                  {showClusterHead && (
                    <div
                      className={`stv-nav-cluster${idx === 0 ? ' is-first' : ''}`}
                      aria-hidden="true"
                    >
                      {CLUSTER_LABELS[tab.cluster]}
                    </div>
                  )}
                  <button
                    type="button"
                    id={`stv-tab-${tab.id}`}
                    role="tab"
                    aria-selected={isActive}
                    title={tab.tooltip ?? tab.title}
                    className={`stv-nav-item${isActive ? ' is-active' : ''}`}
                    onClick={() => {
                      setSearchQuery('');
                      setActiveTab(tab.id);
                    }}
                  >
                    <span className="stv-nav-ic">{tab.icon}</span>
                    <span className="stv-nav-lbl">{tab.label}</span>
                  </button>
                </React.Fragment>
              );
            })}
          </nav>

          {/* Quiet typographic status footer (NO bordered box) */}
          <div className="stv-rail-foot">
            {!isMac ? (
              <span className="stv-helper-line">
                <span
                  className={`stv-helper-dot${helperConnected ? ' is-on' : ''}`}
                  aria-hidden="true"
                />
                <span>{helperConnected ? 'Помощник активен' : 'Без помощника'}</span>
              </span>
            ) : (
              <span className="stv-helper-line">macOS</span>
            )}
            <span className="stv-foot-ver stv-mono">v{appVersion || '4.1.0'}</span>
          </div>
        </aside>

        <div
          className="stv-canvas"
          role="tabpanel"
          aria-labelledby={isSearching ? undefined : `stv-tab-${activeTab}`}
        >
          {isStyleStudioActive ? (
            <StyleStudio
              themeProfile={effectiveTheme}
              mode="embedded"
              platform={effectivePlatform}
              onThemeProfileChange={onThemeProfileChange}
            />
          ) : (
            <div className="stv-scroll" ref={paneBodyRef}>
              <div className="stv-column" key={isSearching ? 'search' : activeTab}>
                {settingsError && (
                  <div className="stv-error-banner" role="alert">
                    {settingsError}
                  </div>
                )}

                {matchedBlocks.length === 0 ? (
                  <div className="stv-empty">
                    <div>По запросу «{trimmedSearch}» ничего не найдено</div>
                    <button
                      type="button"
                      className="stv-btn"
                      onClick={() => setSearchQuery('')}
                    >
                      Сбросить поиск
                    </button>
                  </div>
                ) : (
                  matchedBlocks.map((block) => {
                    const secMeta = tabsList.find((t) => t.id === block.section);
                    return (
                      <div key={block.id} className="stv-block-wrap">
                        {isSearching && secMeta && (
                          <div className="stv-search-meta">
                            <span className="stv-search-tag">{secMeta.label}</span>
                            <button
                              type="button"
                              className="stv-link-btn"
                              onClick={() => {
                                setSearchQuery('');
                                setActiveTab(block.section);
                              }}
                            >
                              Перейти в раздел
                            </button>
                          </div>
                        )}
                        {block.render()}
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );

  if (isWindowMode) {
    return content;
  }

  return (
    <div
      className="settings-backdrop"
      data-phase={phase}
      onClick={onClose}
      onMouseDown={(e) => e.stopPropagation()}
    >
      {content}
    </div>
  );
};
