import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { ThemePatch, ThemeProfile, ThemeRecoveryNotice } from './theme';
import type { ScreenshotSettings, WindowSnapSettings } from './toolsIpc';

export * from './toolsIpc';

export type TileSize = 'small' | 'hero' | 'compact';
export type TileSection = 'main' | 'bottom';
export type HeaderWidgetSide = 'auto' | 'left' | 'right';
export type TaskbarWidgetId =
  | 'weather'
  | 'telemetry'
  | 'batteries'
  | 'network'
  | 'media'
  | 'timer';
export type TaskbarWidgetsPosition = 'left' | 'right';
export type ThemePreset =
  | 'obsidian'
  | 'carbon'
  | 'midnight'
  | 'emerald'
  | 'amethyst'
  | 'graphite';
export type AccentMode = 'per_space' | 'custom';
export type ClockDateFormat = 'short' | 'numeric' | 'none';
export type ClockLayout = 'center' | 'right' | 'single';

export interface PinItem {
  id: string;
  kind: 'app' | 'folder' | 'file' | 'url' | 'combo';
  title: string;
  subtitle: string;
  target: string;
  args?: string | null;
  altAction: string;
  altLabel?: string | null;
  accentRgb: string;
  iconKey: string;
  iconData?: string | null;
  matchExe?: string | null;
  matchAumid?: string | null;
  comboTargets?: string[] | null;
  customIcon?: string | null;
  customColor?: string | null;
  tileSize?: TileSize | null;
  section?: TileSection | null;
  runAsAdmin?: boolean;
}

export type WidgetPreset =
  | 'media_clipboard'
  | 'telemetry_processes'
  | 'audio_mic'
  | 'full_grid';

export type SpaceWidgetId =
  | 'media'
  | 'audio_mixer'
  | 'clipboard'
  | 'pc_health'
  | 'top_processes'
  | 'game_combos'
  | 'weather'
  | 'batteries'
  | 'notes'
  | 'timer'
  | 'network'
  | 'quick_toggles';

export interface SpaceHeaderWidget {
  id: SpaceWidgetId;
  side: HeaderWidgetSide;
}

export interface QuickTodoItem {
  id: string;
  text: string;
  done: boolean;
}

export interface QuickNotesState {
  text: string;
  todos: QuickTodoItem[];
}

export interface NetworkSnapshot {
  online: boolean;
  kind: 'ethernet' | 'wifi' | 'offline' | string;
  adapterName: string;
  localIp: string;
  rxBytesPerSec: number;
  txBytesPerSec: number;
  pingMs: number | null;
  pingHost: string;
  linkSpeedBps?: number | null;
  sessionRxBytes?: number;
  sessionTxBytes?: number;
  sessionStartedAtMs?: number;
}

export type PowerPlanKind = 'balanced' | 'high_performance' | 'power_saver' | 'custom';

export interface QuickTogglesState {
  keepAwake: boolean;
  powerPlan: PowerPlanKind | string;
  powerPlanLabel: string;
  recycleBinItems: number;
  recycleBinBytes: number;
}

export type SpaceLayoutKind = 'grid' | 'games';

export interface SpaceConfig {
  id: string;
  name: string;
  accentHex: string;
  accentRgb: string;
  layoutKind: SpaceLayoutKind;
  showHeroRow: boolean;
  bottomSectionTitle?: string | null;
  widgets: SpaceWidgetId[];
  headerWidgets?: SpaceHeaderWidget[];
  items: PinItem[];
}

export interface TaskbarWidgetSettings {
  showWeather: boolean;
  showBatteries: boolean;
  showTelemetry: boolean;
  leftWidgets?: TaskbarWidgetId[];
  widgetsPosition?: TaskbarWidgetsPosition;
  weatherCity: string;
  weatherLat?: number | null;
  weatherLon?: number | null;
  weatherUnits: 'c' | 'f';
}

export interface CustomSpace {
  id: string;
  name: string;
  accentHex: string;
  accentRgb: string;
  widgetPreset?: WidgetPreset;
  items: PinItem[];
}

export type SecondaryTaskbarMode = 'testbar' | 'native' | 'hidden';
export type GlassDepth = 'crystal' | 'obsidian' | 'matte' | 'solid';
export type BackdropMode = 'dcomp' | 'none';
export type SnapZone = 'left' | 'right' | 'maximize' | 'restore' | 'center';
export type MacCommandKeyMode = 'any' | 'left' | 'right' | 'disabled';
export type MacWindowPosition = 'center' | 'bottom';
export type MacTerminalApp = 'auto' | 'terminal' | 'iterm' | 'warp' | 'ghostty';

export interface PlatformInfo {
  platform: 'windows' | 'macos';
  accessibilityTrusted: boolean;
}

export interface FrecencyEntry {
  count: number;
  lastUsedMs: number;
}

export type ExplorerWindowLabel = 'explorer' | `explorer-${number}`;

export type ShellWindowLabel =
  | 'taskbar'
  | 'taskbar-secondary'
  | 'start'
  | 'flyout'
  | ExplorerWindowLabel
  | 'task_manager'
  | 'screenshot_editor'
  | 'settings'
  | 'alttab'
  | 'osd'
  | 'clipboard';

export type DesktopWindowLabel =
  | ExplorerWindowLabel
  | 'task_manager'
  | 'screenshot_editor'
  | 'settings';
export type OverlayWindowLabel = 'alttab' | 'osd' | 'clipboard';
export type ShellViewKind =
  | 'taskbar'
  | 'start'
  | 'flyout'
  | 'explorer'
  | 'task_manager'
  | 'screenshot_editor'
  | 'settings'
  | 'alttab'
  | 'osd'
  | 'clipboard';

export type ResizeEdge = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';

export interface SavedWindowBounds {
  monitorId: string;
  offsetXLogical: number;
  offsetYLogical: number;
  widthLogical: number;
  heightLogical: number;
  maximized: boolean;
  alwaysOnTop: boolean;
}

export interface HotkeySettings {
  winStart: boolean;
  winX: boolean;
  winE: boolean;
  ctrlShiftEsc: boolean;
  altTab: boolean;
  winV: boolean;
}

export interface HotkeySettingsPatch {
  winStart?: boolean;
  winX?: boolean;
  winE?: boolean;
  ctrlShiftEsc?: boolean;
  altTab?: boolean;
  winV?: boolean;
}

export interface AltTabSettings {
  currentMonitorOnly: boolean;
  compactMode: boolean;
}

export interface AltTabSettingsPatch {
  currentMonitorOnly?: boolean;
  compactMode?: boolean;
}

export type OsdCategory = 'volume' | 'brightness' | 'layout' | 'lock_keys' | 'media';

export type OsdPosition = 'bottom-center' | 'top-center' | 'top-right' | 'bottom-right';

export interface OsdSettings {
  enabled: boolean;
  volume: boolean;
  brightness: boolean;
  layout: boolean;
  lockKeys: boolean;
  media: boolean;
  position: OsdPosition;
}

export interface OsdSettingsPatch {
  enabled?: boolean;
  volume?: boolean;
  brightness?: boolean;
  layout?: boolean;
  lockKeys?: boolean;
  media?: boolean;
  position?: OsdPosition;
}

export interface OsdPayload {
  gen: number;
  category: OsdCategory;
  level?: number | null;
  muted?: boolean;
  label: string;
  value?: string | null;
  active?: boolean | null;
  lockKey?: 'caps' | 'num' | string | null;
  thumbnail?: string | null;
  source?: string | null;
  position?: OsdPosition;
}

export type ClipboardAnchorMode = 'cursor' | 'center';

export interface ClipboardSettings {
  maxEntries: number;
  maxMemoryMb: number;
  anchorMode: ClipboardAnchorMode;
  captureImages: boolean;
}

export interface ClipboardSettingsPatch {
  maxEntries?: number;
  maxMemoryMb?: number;
  anchorMode?: ClipboardAnchorMode;
  captureImages?: boolean;
}

export interface PinnedClipboardImageMeta {
  id: string;
  hash: string;
  width: number;
  height: number;
  byteSize: number;
  createdAtMs: number;
  label?: string | null;
}

export interface ClipboardVaultStats {
  entryCount: number;
  pinnedCount: number;
  imageCount: number;
  memoryBytes: number;
  maxEntries: number;
  maxMemoryBytes: number;
  paused: boolean;
  captureImages: boolean;
}

export interface ClipboardHudState {
  entries: ClipboardEntry[];
  paused: boolean;
  stats: ClipboardVaultStats;
  settings: ClipboardSettings;
  openSeq: number;
  visible?: boolean;
}

export interface AltTabWindowItem {
  hwnd: number;
  pid: number;
  title: string;
  appName: string;
  exePath: string;
  aumid?: string | null;
  iconKey?: string | null;
  iconData?: string | null;
  monitorId: string;
  isActive: boolean;
  isMinimized: boolean;
  isOwnDesktop: boolean;
  ownLabel?: string | null;
}

export interface AltTabSessionPayload {
  active: boolean;
  sessionId: number;
  items: AltTabWindowItem[];
  selectedIndex: number | null;
  selectedHwnd: number | null;
  columns: number;
  compactMode: boolean;
  currentMonitorOnly: boolean;
  activeMonitorId: string;
}

export interface AltTabCssRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface AltTabThumbSlot {
  hwnd: number;
  x: number;
  y: number;
  width: number;
  height: number;
  clipRect?: AltTabCssRect | null;
}

export interface AltTabThumbSyncResult {
  hwnd: number;
  destRect: AltTabCssRect | null;
  fallback: boolean;
  fallbackImage?: string | null;
}

export interface AltTabCloseResult {
  closed: boolean;
  error?: string | null;
  session: AltTabSessionPayload;
}

export interface ShellWindowState {
  label: string;
  visible: boolean;
  maximized: boolean;
  alwaysOnTop: boolean;
  idleSuspended: boolean;
}

export interface WindowVisibilityEvent {
  label: string;
  visible: boolean;
}

export interface ExplorerFavorite {
  id: string;
  label: string;
  path: string;
  icon?: string | null;
  color?: string | null;
  isFile?: boolean;
}

export interface FolderSortPref {
  sortBy: 'name' | 'date' | 'size' | 'type';
  sortDir: 'asc' | 'desc';
  updatedAtMs?: number;
}

export interface ExplorerTagDef {
  id: string;
  label: string;
  color: string;
}

export interface ExplorerTabSession {
  id: string;
  path: string;
  viewMode: 'list' | 'grid' | 'columns';
  sortBy: 'name' | 'date' | 'size' | 'type';
  sortDir: 'asc' | 'desc';
}

export interface ExplorerPaneSession {
  tabs: ExplorerTabSession[];
  activeTabId: string;
}

export interface ExplorerSessionConfig {
  leftPane: ExplorerPaneSession;
  rightPane: ExplorerPaneSession;
  dualPane: boolean;
  activePane: 'left' | 'right';
  sidebarCollapsed: boolean;
  showHidden: boolean;
  gridTileSize: number;
  listZoomPct?: number;
  inspectorOpen?: boolean;
  showFolderSizes?: boolean;
  favorites: ExplorerFavorite[];
  favoritesSeeded?: boolean;
  folderSortPrefs?: Record<string, FolderSortPref>;
  tagDefs?: ExplorerTagDef[];
  fileTags?: Record<string, string[]>;
  restoreTabsOnOpen?: boolean;
}

export interface ExplorerSessionPatch {
  leftPane?: ExplorerPaneSession;
  rightPane?: ExplorerPaneSession;
  dualPane?: boolean;
  activePane?: 'left' | 'right';
  sidebarCollapsed?: boolean;
  showHidden?: boolean;
  gridTileSize?: number;
  listZoomPct?: number;
  inspectorOpen?: boolean;
  showFolderSizes?: boolean;
  favorites?: ExplorerFavorite[];
  favoritesSeeded?: boolean;
  folderSortPrefs?: Record<string, FolderSortPref>;
  tagDefs?: ExplorerTagDef[];
  fileTags?: Record<string, string[]>;
  restoreTabsOnOpen?: boolean;
}

export type TaskManagerPollIntervalMs = 0 | 500 | 1000 | 2000;
export type ProcessesViewMode = 'grouped' | 'flat';
export type SensorTierMode = 'tier1' | 'tier2' | 'tier3';

export interface TaskManagerSettings {
  repeatPressHides: boolean;
  pollIntervalMs: TaskManagerPollIntervalMs | number;
  sidebarCollapsed: boolean;
  processesViewMode: ProcessesViewMode | string;
  backgroundCollapsed: boolean;
  sensorTier?: SensorTierMode | string;
}

export interface TaskManagerSettingsPatch {
  repeatPressHides?: boolean;
  pollIntervalMs?: number;
  sidebarCollapsed?: boolean;
  processesViewMode?: ProcessesViewMode | string;
  backgroundCollapsed?: boolean;
  sensorTier?: SensorTierMode | string;
}

export interface ProcessPortInfo {
  protocol: 'TCP' | 'UDP' | string;
  localPort: number;
  state?: string | null;
}

export interface ProcessEntry {
  pid: number;
  parentPid: number | null;
  name: string;
  rawName: string;
  exePath: string | null;
  iconKey: string | null;
  windowTitle: string | null;
  hwnd: number | null;
  hasVisibleWindow: boolean;
  isHung: boolean;
  isSuspended: boolean;
  isCritical: boolean;
  isPpl: boolean;
  isSelfProtected: boolean;
  cpuPct: number;
  memBytes: number;
  gpuPct: number;
  vramBytes: number;
  usesGpu: boolean;
  diskReadBytesPerSec: number;
  diskWriteBytesPerSec: number;
  netBytesPerSec: number | null;
  threads: number;
  handles: number;
  startTimeSecs: number;
  ports: ProcessPortInfo[];
}

export interface TaskManagerProcessesSnapshot {
  timestampMs: number;
  totalCount: number;
  etwNetAvailable: boolean;
  processes: ProcessEntry[];
}

export type ProcessPriorityLevel =
  | 'idle'
  | 'below_normal'
  | 'normal'
  | 'above_normal'
  | 'high';

export interface ProcessDetails {
  pid: number;
  parentPid: number | null;
  name: string;
  rawName: string;
  exePath: string | null;
  commandLine: string | null;
  workingDir: string | null;
  priority: ProcessPriorityLevel | 'realtime' | string | null;
  threads: number;
  handles: number;
  isSuspended: boolean;
  isHung: boolean;
  isCritical: boolean;
  isPpl: boolean;
  isSelfProtected: boolean;
  elevated: boolean | null;
  uptimeSecs: number | null;
  windowTitle: string | null;
  hwnd: number | null;
  ports: ProcessPortInfo[];
}

export type ProcessActionErrorCode =
  | 'access_denied'
  | 'ppl_protected'
  | 'self_protected'
  | 'not_found'
  | 'helper_unavailable'
  | 'invalid_request'
  | 'io_error';

export interface ProcessActionResult {
  ok: boolean;
  errorCode?: ProcessActionErrorCode | null;
  message: string;
  affectedPids: number[];
}

export interface RestartExplorerResult {
  capturedFolders: number;
  reopenedFolders: number;
  taskbarCreatedReceived: boolean;
  message: string;
}

export type TaskManagerSection = 'processes' | 'performance' | 'startup' | 'locks';
export type TaskManagerSubsystem = 'cpu' | 'ram' | 'gpu' | 'disk' | 'net';

export interface GpuAdapterMetrics {
  id: string;
  name: string;
  vendor: string;
  isDiscrete: boolean;
  luidHigh: number;
  luidLow: number;
  utilizationPct: number;
  tempC: number | null;
  vramUsedGb: number;
  vramTotalGb: number;
  vramPct: number;
  sharedVramUsedGb: number;
  sharedVramTotalGb: number;
  powerW: number | null;
  clockMhz: number | null;
  encodePct: number | null;
  decodePct: number | null;
}

export interface FanSensorReading {
  name: string;
  rpm: number;
  source: string;
}

export interface NvmeDriveTemp {
  driveIndex: number;
  model: string;
  tempC: number;
}

export interface Tier3SensorStatusInfo {
  installed: boolean;
  active: boolean;
  rebootRequired: boolean;
  moduleLoaded: string | null;
  detail: string;
}

export interface SensorLayerSnapshot {
  requestedTier: SensorTierMode | string;
  activeTier: SensorTierMode | string;
  cpuTempC: number | null;
  cpuTempSource: string;
  cpuCoreTempsC: number[];
  fans: FanSensorReading[];
  nvmeTemps: NvmeDriveTemp[];
  tier2Bridge: string | null;
  tier3Status: Tier3SensorStatusInfo;
  antiCheatWarning: boolean;
}

export interface UnifiedTelemetrySnapshot {
  timestampMs: number;
  cpuName: string;
  cpuModelFull?: string;
  cpuPct: number;
  cpuFreqGhz: number | null;
  cpuCores: number;
  cpuPhysicalCores?: number;
  cpuPerCorePct?: number[];
  cpuTempC: number | null;
  totalThreadCount?: number;
  totalHandleCount?: number;
  ramUsedGb: number;
  ramTotalGb: number;
  ramPct: number;
  ramAvailableGb?: number;
  ramCachedGb?: number;
  ramCommitUsedGb?: number;
  ramCommitLimitGb?: number;
  ramPagedPoolGb?: number;
  ramNonPagedPoolGb?: number;
  gpuAvailable: boolean;
  gpuName: string;
  gpuPct: number;
  gpuTempC: number | null;
  vramUsedGb: number;
  vramTotalGb: number;
  vramPct: number;
  gpus?: GpuAdapterMetrics[];
  disks: DiskHeadroomInfo[];
  diskReadBytesPerSec: number;
  diskWriteBytesPerSec: number;
  nvmeTempC: number | null;
  network: NetworkSnapshot;
  uptimeSecs: number;
  totalProcessCount: number;
  topProcesses: TopProcessInfo[];
  gpuProcesses: TopProcessInfo[];
  topCpuProcesses?: TopProcessInfo[];
  topRamProcesses?: TopProcessInfo[];
  topGpuProcesses?: TopProcessInfo[];
  sensors?: SensorLayerSnapshot;
}

export type HelperMode = 'none' | 'scheduled' | 'once';

export interface HelperStatusSnapshot {
  connected: boolean;
  mode: HelperMode | string;
  taskRegistered: boolean;
  taskPathMismatch?: boolean;
  helperPid: number | null;
  helperVersion: string | null;
  appVersion: string;
  versionMismatch: boolean;
  etwActive: boolean;
  elevatedRelayActive: boolean;
  lastError: string | null;
}

export interface TestBarConfig {
  schemaVersion: number;
  revision: number;
  barMode: 'dock' | 'edge';
  secondaryTaskbarMode: SecondaryTaskbarMode;
  autostart: boolean;
  glassDepth?: GlassDepth;
  themePreset?: ThemePreset;
  accentMode?: AccentMode;
  accentHex?: string;
  accentRgb?: string;
  surfaceGradients?: boolean;
  hoverGlow?: boolean;
  clockShowSeconds?: boolean;
  clockShowWeekday?: boolean;
  clockDateFormat?: ClockDateFormat;
  clockLayout?: ClockLayout;
  startRememberSpace?: boolean;
  defaultTileSize?: TileSize;
  macCommandKey?: MacCommandKeyMode;
  macWindowPosition?: MacWindowPosition;
  macTerminalApp?: MacTerminalApp;
  quickNotes?: QuickNotesState;
  hiddenTrayKeys?: string[];
  trayPinnedKeys?: string[];
  trayUnpinnedKeys?: string[];
  hiddenBatteryIds?: string[];
  ignoredMediaApps?: string[];
  frecency?: Record<string, FrecencyEntry>;
  shellWindows?: Record<string, SavedWindowBounds>;
  hotkeys?: HotkeySettings;
  alttab?: AltTabSettings;
  osd?: OsdSettings;
  clipboard?: ClipboardSettings;
  explorer?: ExplorerSessionConfig;
  taskManager?: TaskManagerSettings;
  windowSnap?: WindowSnapSettings;
  screenshots?: ScreenshotSettings;
  taskbarPins: PinItem[];
  spaces: SpaceConfig[];
  taskbarWidgets?: TaskbarWidgetSettings;
  personalPins: PinItem[];
  personalLinks: PinItem[];
  workFolders: PinItem[];
  workApps: PinItem[];
  studioPins: PinItem[];
  studioTools: PinItem[];
  gameLaunchers: PinItem[];
  gameCombos: PinItem[];
  featuredGames?: FeaturedGameItem[];
  customSpaces: CustomSpace[];
  pinnedClipboard: string[];
  pinnedClipboardImages?: PinnedClipboardImageMeta[];
}

export interface OpenWindowInfo {
  hwnd: number;
  pid: number;
  title: string;
  exePath: string;
  exeName: string;
  aumid?: string | null;
  isActive: boolean;
  isMinimized: boolean;
  isTopmost?: boolean;
  monitor?: 'primary' | 'secondary' | string | null;
}

export interface AppWindowGroup {
  key: string;
  name: string;
  exePath: string;
  aumid?: string | null;
  iconKey?: string | null;
  iconData?: string | null;
  isActive: boolean;
  windows: OpenWindowInfo[];
}

export interface IndexedApp {
  id: string;
  name: string;
  category: string;
  target: string;
  aumid?: string | null;
  iconKey?: string | null;
  iconData?: string | null;
}

export interface IndexedFile {
  id: string;
  name: string;
  kind: 'file' | 'folder';
  location: string;
  target: string;
  modifiedTs: number;
}

export interface SteamGame {
  appId: string;
  name: string;
  launcher: string;
  target: string;
  coverData?: string | null;
  coverPath?: string | null;
  lastUpdated: number;
  lastPlayed?: number;
}

export interface FeaturedGameItem {
  id: string;
  name: string;
  target: string;
  args?: string | null;
  launcher: string;
  coverPath?: string | null;
  coverData?: string | null;
  accentRgb?: string | null;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  shortName: string;
  isDefault: boolean;
}

export interface AudioSessionInfo {
  id: string;
  pid: number;
  pids: number[];
  name: string;
  volume: number;
  muted: boolean;
  isActive: boolean;
  peak?: number;
  iconKey?: string | null;
}

export interface AudioMasterState {
  available: boolean;
  masterVolume: number;
  masterMuted: boolean;
  micMuted: boolean;
  defaultDeviceShortName: string;
}

export interface AudioState {
  available: boolean;
  masterVolume: number;
  masterMuted: boolean;
  micMuted: boolean;
  masterPeak?: number;
  micPeak?: number;
  devices: AudioDeviceInfo[];
  inputDevices?: AudioDeviceInfo[];
  sessions: AudioSessionInfo[];
}

export interface AudioPeaksSnapshot {
  masterPeak: number;
  micPeak: number;
  sessionPeaks: Array<[string, number]>;
}

export interface MediaSessionSummary {
  id: string;
  appName: string;
  title: string;
  artist: string;
  isPlaying: boolean;
  isCurrent: boolean;
}

export interface MediaState {
  hasSession: boolean;
  title: string;
  artist: string;
  source: string;
  isPlaying: boolean;
  positionSec: number;
  durationSec: number;
  canSeek?: boolean;
  lastUpdatedMs?: number;
  thumbnail?: string | null;
  sessions?: MediaSessionSummary[];
  activeSessionId?: string;
  sourceAppId?: string;
}

export interface DiskHeadroomInfo {
  mount: string;
  name: string;
  usedGb: number;
  totalGb: number;
  freeGb: number;
  usedPct: number;
  kind?: string;
  readBytesPerSec?: number;
  writeBytesPerSec?: number;
  activePct?: number;
  tempC?: number | null;
  physicalDriveIndex?: number | null;
}

export interface TopProcessInfo {
  pid: number;
  pids: number[];
  name: string;
  memGb: number;
  vramGb: number;
  usesGpu: boolean;
  cpuPct: number;
  cpuPctExact?: number;
  gpuPct?: number;
  iconKey?: string | null;
  hwnd?: number | null;
  iconData?: string | null;
}

export interface TelemetryState {
  cpuName: string;
  cpuPct: number;
  ramUsedGb: number;
  ramTotalGb: number;
  ramPct: number;
  gpuAvailable: boolean;
  gpuName: string;
  gpuPct: number;
  gpuTempC: number;
  vramUsedGb: number;
  vramTotalGb: number;
  vramPct: number;
  topProcesses: TopProcessInfo[];
  gpuProcesses: TopProcessInfo[];
  disks?: DiskHeadroomInfo[];
}

export type ClipboardKind = 'url' | 'path' | 'hex' | 'code' | 'text' | 'image';

export interface ClipboardEntry {
  id: string;
  tag: string;
  text: string;
  preview?: string;
  lineCount?: number;
  charCount?: number;
  kind?: ClipboardKind | string;
  color?: string | null;
  pinned: boolean;
  createdAtMs?: number;
  hasRichFormat?: boolean;
  imageWidth?: number | null;
  imageHeight?: number | null;
  imageBytes?: number | null;
  imageHash?: string | null;
}

export interface BatterySubLevel {
  label: string;
  percent: number;
  charging: boolean;
}

export interface PeripheralBattery {
  id: string;
  name: string;
  kind: 'mouse' | 'headphones' | 'audio' | 'keyboard' | 'gamepad' | 'other' | string;
  percent: number;
  charging: boolean;
  source: string;
  connected: boolean;
  subLevels?: BatterySubLevel[] | null;
}

export interface BreadcrumbPart {
  name: string;
  path: string;
}

export interface DriveEntry {
  letter: string;
  path: string;
  label: string;
  totalBytes: number;
  freeBytes: number;
  driveType?: 'fixed' | 'removable' | 'network' | 'optical' | 'ramdisk' | 'unknown' | string;
  isRemovable?: boolean;
}

export interface QuickRoot {
  id: string;
  label: string;
  path: string;
  kind: string;
}

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  isHidden: boolean;
  sizeBytes: number;
  modifiedMs: number;
  extension: string;
  category:
    | 'folder'
    | 'image'
    | 'video'
    | 'audio'
    | 'code'
    | 'archive'
    | 'document'
    | 'app'
    | 'file'
    | string;
  hasPreview: boolean;
}

export interface DirectoryListing {
  currentPath: string;
  parentPath: string | null;
  breadcrumbs: BreadcrumbPart[];
  entries: FileEntry[];
  totalCount: number;
  drives: DriveEntry[];
  quickRoots: QuickRoot[];
}

export interface Sha256Result {
  path: string;
  hash: string;
  sizeBytes: number;
  modifiedMs: number;
  cached: boolean;
}

export interface FolderSizeUpdate {
  requestId: string;
  path: string;
  sizeBytes: number;
  itemCount: number;
  truncated: boolean;
  cached: boolean;
  done: boolean;
  error: string | null;
}

export interface ItemInspectorDetails {
  name: string;
  path: string;
  parentPath: string | null;
  isDir: boolean;
  isHidden: boolean;
  isReadonly: boolean;
  sizeBytes: number;
  createdMs: number;
  modifiedMs: number;
  extension: string;
  category: string;
  hasPreview: boolean;
  directChildCount: number | null;
  textPreview: string | null;
  textTruncated: boolean;
  isBinary: boolean;
  cachedSha256: Sha256Result | null;
  cachedFolderSize: FolderSizeUpdate | null;
}

export interface ExplorerFsChangedEvent {
  paths: string[];
  timestampMs: number;
}

export interface ExplorerSearchFilter {
  query: string;
  category?: string | null;
  sizePreset?: string | null;
  datePreset?: string | null;
  showHidden: boolean;
}

export interface ExplorerSearchMatch {
  entry: FileEntry;
  relativeDir: string;
}

export interface ExplorerSearchBatchEvent {
  searchId: string;
  rootPath: string;
  matches: ExplorerSearchMatch[];
  totalMatched: number;
  scannedCount: number;
  done: boolean;
  truncated: boolean;
  canceled: boolean;
  error: string | null;
}

export interface FileClipboardState {
  paths: string[];
  operation: 'copy' | 'cut' | 'none';
}

export interface UndoStatus {
  canUndo: boolean;
  depth: number;
  label: string | null;
}

export interface UndoResult {
  undone: boolean;
  label: string | null;
  restoredPaths: string[];
  affectedDirs: string[];
  remaining: number;
}

export type TransferMode = 'copy' | 'move' | 'auto';
export type TransferStatus =
  | 'running'
  | 'paused'
  | 'conflict'
  | 'completed'
  | 'canceled'
  | 'error';
export type TransferConflictAction = 'replace' | 'skip' | 'keep_both' | 'cancel';

export interface TransferRequest {
  sources: string[];
  targetDir: string;
  mode: TransferMode;
}

export interface TransferConflictInfo {
  sourcePath: string;
  targetPath: string;
  itemName: string;
  isDir: boolean;
  sourceSize: number;
  targetSize: number;
  sourceModifiedMs: number;
  targetModifiedMs: number;
  remainingItems: number;
}

export interface TransferProgressEvent {
  jobId: string;
  operation: 'copy' | 'move' | 'zip' | 'unzip';
  status: TransferStatus;
  visible: boolean;
  currentItem: string;
  sourceDir: string;
  targetDir: string;
  totalItems: number;
  completedItems: number;
  totalBytes: number;
  transferredBytes: number;
  speedBytesPerSec: number;
  etaSeconds: number | null;
  conflict: TransferConflictInfo | null;
  completedPaths: string[];
  affectedDirs: string[];
  error: string | null;
}

export interface OpenWithApp {
  id: string;
  name: string;
  exePath: string | null;
  iconData: string | null;
  recommended: boolean;
}

export interface ContextShellVerb {
  id: string;
  label: string;
  verb: string | null;
  command: string | null;
  source: 'editor' | 'registry' | 'shell' | string;
  iconData: string | null;
}

export interface ContextMenuExtras {
  openWith: OpenWithApp[];
  editors: ContextShellVerb[];
  shellVerbs: ContextShellVerb[];
  fromCache: boolean;
}

export interface NativeMenuRequest {
  paths: string[];
  dirPath: string;
  x?: number | null;
  y?: number | null;
  extended?: boolean;
}

export interface NativeMenuResult {
  invoked: boolean;
  verb: string | null;
  canceled: boolean;
}

export interface ZipCompressRequest {
  sources: string[];
  targetDir?: string | null;
  archiveName?: string | null;
}

export interface ZipExtractRequest {
  archivePath: string;
  targetDir?: string | null;
}

export interface InvokeShellVerbRequest {
  paths: string[];
  dirPath?: string | null;
  source: string;
  verb?: string | null;
  command?: string | null;
  label?: string | null;
}

export interface OpenWithInvokeRequest {
  path: string;
  appId: string;
  exePath?: string | null;
}

export interface BatchRenamePair {
  oldPath: string;
  newName: string;
}

export interface BatchRenameResult {
  renamed: FileEntry[];
  oldPaths: string[];
  newPaths: string[];
}

export interface ItemPropertiesDetails {
  paths: string[];
  isMulti: boolean;
  isVirtual: boolean;
  name: string;
  parentPath: string | null;
  isDir: boolean;
  itemCount: number;
  fileCount: number;
  folderCount: number;
  totalSizeBytes: number;
  createdMs: number;
  modifiedMs: number;
  accessedMs: number;
  extension: string;
  category: string;
  isHidden: boolean;
  isHiddenMixed: boolean;
  isReadonly: boolean;
  isReadonlyMixed: boolean;
  isSystem: boolean;
  isArchive: boolean;
  cachedSha256: Sha256Result | null;
  cachedFolderSize: FolderSizeUpdate | null;
}

export type WeatherConditionKey =
  | 'sun'
  | 'moon'
  | 'partly-cloudy-day'
  | 'partly-cloudy-night'
  | 'cloud'
  | 'fog'
  | 'drizzle'
  | 'rain'
  | 'snow'
  | 'storm'
  | string;

export interface WeatherCityOption {
  name: string;
  country: string;
  admin1: string;
  lat: number;
  lon: number;
}

export interface HourlyForecast {
  time: string;
  tempC: number;
  conditionIcon: WeatherConditionKey;
  precipProb: number;
}

export interface DailyForecast {
  date: string;
  label: string;
  tempMinC: number;
  tempMaxC: number;
  conditionIcon: WeatherConditionKey;
  precipProb: number;
}

export interface WeatherSnapshot {
  available: boolean;
  stale: boolean;
  city: string;
  lat: number;
  lon: number;
  tempC: number;
  feelsLikeC: number;
  humidity: number;
  windKmh: number;
  conditionCode: number;
  conditionIcon: WeatherConditionKey;
  conditionLabel: string;
  isDay: boolean;
  hourly: HourlyForecast[];
  daily: DailyForecast[];
  updatedAtMs: number;
  error: string | null;
}

export interface TrayAppItem {
  id: string;
  hwnd?: number | null;
  pid: number;
  allPids: number[];
  name: string;
  exePath: string;
  iconKey?: string | null;
  iconData?: string | null;
  initialTooltip?: string | null;
  trayIconId?: string | null;
  /** Windows itself keeps this icon next to its clock. */
  promoted?: boolean;
}

export interface SessionAlert {
  id: string;
  level: 'info' | 'warn' | 'error';
  title: string;
  detail?: string | null;
  timestampMs: number;
}

export interface NetworkInfo {
  connected: boolean;
  kind: string;
  speedLabel: string;
}

export type FlyoutKind =
  | 'preview'
  | 'tray'
  | 'sound'
  | 'calendar'
  | 'weather'
  | 'battery'
  | 'network'
  | 'telemetry'
  | 'context_app'
  | 'context_bar'
  | 'context_start'
  | 'quick'
  | 'ctx_app'
  | 'ctx_taskbar'
  | 'ctx_start';

export type WinXAction =
  | 'apps'
  | 'system'
  | 'device_manager'
  | 'disk_management'
  | 'computer_management'
  | 'event_viewer'
  | 'network_connections'
  | 'terminal'
  | 'terminal_admin'
  | 'task_manager'
  | 'settings'
  | 'explorer'
  | 'run'
  | 'desktop'
  | 'lock'
  | 'sleep'
  | 'reboot'
  | 'shutdown';

export interface JumpListItem {
  title: string;
  target: string;
  args?: string | null;
  kind: 'task' | 'recent';
}

export interface FlyoutRequest {
  kind: FlyoutKind;
  anchorXLogical: number;
  anchorInTaskbar: boolean;
  width: number;
  height: number;
  noActivate: boolean;
  monitor?: 'primary' | 'secondary';
  payload: unknown;
  gen?: number;
  anchorOriginX?: number | null;
}

export interface StartStateEvent {
  open: boolean;
  gen: number;
  monitor?: 'primary' | 'secondary' | string | null;
  immediate?: boolean;
  fullscreenOverlay?: boolean;
}

export interface StartShownEvent {
  open: boolean;
  gen: number;
  monitor?: 'primary' | 'secondary' | string | null;
}

export interface FlyoutHideEvent {
  gen: number;
}

export function normalizeStartStatePayload(payload: boolean | StartStateEvent): StartStateEvent {
  if (typeof payload === 'boolean') {
    return { open: payload, gen: 0, monitor: null, immediate: false, fullscreenOverlay: false };
  }
  return {
    open: Boolean(payload?.open),
    gen: typeof payload?.gen === 'number' && Number.isFinite(payload.gen) ? payload.gen : 0,
    monitor: payload?.monitor ?? null,
    immediate: Boolean(payload?.immediate),
    fullscreenOverlay: Boolean(payload?.fullscreenOverlay),
  };
}

export interface MergedBarItem {
  id: string;
  name: string;
  target: string;
  args?: string | null;
  matchExe?: string | null;
  matchAumid?: string | null;
  iconKey: string;
  cacheIconKey?: string | null;
  iconData?: string | null;
  pinned: boolean;
  pinId?: string;
  group?: AppWindowGroup;
  /** Matched running window group residing on another monitor (used to focus & resolve icons without duplicating unpinned slots). */
  remoteGroup?: AppWindowGroup;
}

export const ICON_CACHE_MAX_ENTRIES = 384;

export class LruIconCache extends Map<string, string> {
  readonly maxEntries: number;

  constructor(maxEntries: number = ICON_CACHE_MAX_ENTRIES) {
    super();
    this.maxEntries = Math.max(1, Math.floor(maxEntries));
  }

  override get(key: string): string | undefined {
    const val = super.get(key);
    if (val !== undefined) {
      super.delete(key);
      super.set(key, val);
    }
    return val;
  }

  override set(key: string, value: string): this {
    if (super.has(key)) {
      super.delete(key);
    }
    super.set(key, value);
    while (this.size > this.maxEntries) {
      const oldest = this.keys().next().value;
      if (oldest === undefined) break;
      super.delete(oldest);
    }
    return this;
  }
}

export const isTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export const iconCache: Map<string, string> = new LruIconCache(ICON_CACHE_MAX_ENTRIES);
const inFlightIconRequests = new Map<string, Promise<string | undefined>>();

export function isCacheIconKey(key: string | null | undefined): key is string {
  if (!key) return false;
  return (
    key.startsWith('exe:') ||
    key.startsWith('aumid:') ||
    key.startsWith('hwnd:') ||
    key.startsWith('file:') ||
    key.startsWith('tray:')
  );
}

export function clearIconCache(): void {
  iconCache.clear();
  inFlightIconRequests.clear();
}

export type IconBatchFetcher = (keys: string[]) => Promise<Record<string, string>>;

const defaultIconFetcher: IconBatchFetcher = (keys) => {
  if (!isTauri() || keys.length === 0) {
    return Promise.resolve({});
  }
  return ipc<Record<string, string>>('get_icons', { keys });
};

/**
 * Fetches icon PNG data URIs in batches via `get_icons`, deduplicating both already-cached
 * entries in `iconCache` and concurrent in-flight requests across overlapping calls.
 */
export async function fetchIconsBatch(
  keys: string[],
  fetcher: IconBatchFetcher = defaultIconFetcher,
): Promise<Record<string, string>> {
  const uniqueKeys: string[] = [];
  const seen = new Set<string>();
  for (const raw of keys) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    uniqueKeys.push(trimmed);
  }

  const result: Record<string, string> = {};
  if (uniqueKeys.length === 0) {
    return result;
  }

  const toFetch: string[] = [];
  const pendingWaiters: Array<[string, Promise<string | undefined>]> = [];

  for (const key of uniqueKeys) {
    const cached = iconCache.get(key);
    if (cached !== undefined) {
      result[key] = cached;
      continue;
    }
    const inflight = inFlightIconRequests.get(key);
    if (inflight) {
      pendingWaiters.push([key, inflight]);
    } else {
      toFetch.push(key);
    }
  }

  if (toFetch.length > 0) {
    let rawPromise: Promise<Record<string, string>>;
    try {
      rawPromise = Promise.resolve(fetcher(toFetch));
    } catch {
      rawPromise = Promise.resolve({});
    }
    const batchPromise = rawPromise
      .then((fetched) => fetched ?? {})
      .catch(() => ({} as Record<string, string>));

    for (const key of toFetch) {
      const keyPromise = batchPromise
        .then((map) => {
          const uri = map[key];
          if (typeof uri === 'string' && uri.length > 0) {
            iconCache.set(key, uri);
            return uri;
          }
          return undefined;
        })
        .finally(() => {
          if (inFlightIconRequests.get(key) === keyPromise) {
            inFlightIconRequests.delete(key);
          }
        });
      inFlightIconRequests.set(key, keyPromise);
      pendingWaiters.push([key, keyPromise]);
    }
  }

  if (pendingWaiters.length > 0) {
    const settled = await Promise.all(
      pendingWaiters.map(async ([key, promise]) => [key, await promise] as const),
    );
    for (const [key, uri] of settled) {
      if (uri) {
        result[key] = uri;
      }
    }
  }

  return result;
}

function isValidRevision(rev: unknown): rev is number {
  return typeof rev === 'number' && Number.isSafeInteger(rev) && rev >= 0;
}

export function shouldApplyConfigUpdate(
  prev: Pick<TestBarConfig, 'revision'> | null | undefined,
  next: Pick<TestBarConfig, 'revision'> | null | undefined,
): boolean {
  if (!next || !isValidRevision(next.revision)) {
    return false;
  }
  if (!prev || !isValidRevision(prev.revision)) {
    return true;
  }
  return next.revision > prev.revision;
}

export function applyConfigUpdate(
  prev: TestBarConfig | null,
  next: TestBarConfig | null | undefined,
): TestBarConfig | null {
  if (!next || !shouldApplyConfigUpdate(prev, next)) {
    return prev;
  }
  return next;
}

function normalizePath(p: string | null | undefined): string {
  if (!p) return '';
  return p.trim().replace(/\//g, '\\').toLowerCase();
}

export function isNonLaunchableUwpHostExe(path: string | null | undefined): boolean {
  const norm = normalizePath(path).replace(/^"+|"+$/g, '').trim();
  if (!norm) return false;
  return (
    norm.endsWith('\\systemsettings.exe') ||
    norm === 'systemsettings.exe' ||
    norm.endsWith('\\applicationframehost.exe') ||
    norm === 'applicationframehost.exe' ||
    norm.includes('\\windowsapps\\')
  );
}

export function formatAppsFolderTarget(aumid: string): string {
  const trimmed = aumid.trim();
  const prefix = 'shell:appsfolder\\';
  const clean = trimmed.toLowerCase().startsWith(prefix)
    ? trimmed.slice(prefix.length).trim()
    : trimmed;
  return clean ? `shell:AppsFolder\\${clean}` : '';
}

function extractBasename(p: string | null | undefined): string {
  const norm = normalizePath(p);
  if (!norm || norm.endsWith('\\')) return '';
  const idx = norm.lastIndexOf('\\');
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

function normalizeAumid(raw: string | null | undefined): string {
  if (!raw) return '';
  const trimmed = raw.trim().toLowerCase();
  const prefix = 'shell:appsfolder\\';
  return trimmed.startsWith(prefix) ? trimmed.slice(prefix.length).trim() : trimmed;
}

function extractAumidFromTarget(target: string | null | undefined): string {
  if (!target) return '';
  const trimmed = target.trim().toLowerCase();
  const prefix = 'shell:appsfolder\\';
  return trimmed.startsWith(prefix) ? trimmed.slice(prefix.length).trim() : '';
}

function resolveCachedIcon(
  iconMap: Record<string, string>,
  ...keys: Array<string | null | undefined>
): string | null {
  for (const key of keys) {
    if (!key) continue;
    const fromMap = iconMap[key];
    if (fromMap) return fromMap;
    const fromCache = iconCache.get(key);
    if (fromCache) return fromCache;
  }
  return null;
}

function extractBrandLeadToken(raw: string | null | undefined): string {
  if (!raw) return '';
  const cleaned = raw
    .trim()
    .toLowerCase()
    .replace(/\.exe$/i, '')
    .split(/[\s\-_.:/\\]+/)
    .find((tok) => tok.length >= 4);
  return cleaned ?? '';
}

export function findMatchingGroupForPin(
  p: PinItem,
  groups: readonly AppWindowGroup[],
  excludeKeys?: ReadonlySet<string>,
): AppWindowGroup | undefined {
  const pinAumid = normalizeAumid(p.matchAumid) || extractAumidFromTarget(p.target);
  const matchExeBase = extractBasename(p.matchExe);
  const targetNorm = normalizePath(p.target);
  const targetBase = extractBasename(p.target);
  const titleLow = p.title.trim().toLowerCase();

  const available = excludeKeys
    ? groups.filter((g) => !excludeKeys.has(g.key))
    : groups;

  // Priority 1: Exact case-insensitive UWP AUMID match
  let matchedGroup = pinAumid
    ? available.find((g) => {
        const groupAumid = normalizeAumid(g.aumid);
        return Boolean(groupAumid) && groupAumid === pinAumid;
      })
    : undefined;

  // Priority 2: Exact case-insensitive Win32 matchExe === basename(group.exePath)
  if (!matchedGroup && matchExeBase) {
    matchedGroup = available.find((g) => {
      const groupBase = extractBasename(g.exePath);
      return Boolean(groupBase) && groupBase === matchExeBase;
    });
  }

  // Priority 3: Normalized target path / basename fallback
  if (!matchedGroup && (targetNorm || targetBase)) {
    matchedGroup = available.find((g) => {
      const groupKeyNorm = normalizePath(g.key);
      const groupExeNorm = normalizePath(g.exePath);
      const groupBase = extractBasename(g.exePath);
      return (
        (Boolean(targetNorm) && (groupKeyNorm === targetNorm || groupExeNorm === targetNorm)) ||
        (Boolean(targetBase) && Boolean(groupBase) && groupBase === targetBase)
      );
    });
  }

  // Priority 4: Exact case-insensitive display title fallback
  if (!matchedGroup && titleLow) {
    matchedGroup = available.find((g) => {
      const groupNameLow = g.name.trim().toLowerCase();
      return Boolean(groupNameLow) && groupNameLow === titleLow;
    });
  }

  // Priority 5: Safe lead-brand token fallback for broken/empty-target pins (e.g. "Spark Mail" <-> "Spark Desktop")
  if (!matchedGroup && !pinAumid && !matchExeBase && !targetNorm) {
    const lead = extractBrandLeadToken(p.title) || extractBrandLeadToken(p.iconKey);
    if (lead) {
      matchedGroup = available.find((g) => {
        const gLead = extractBrandLeadToken(g.name);
        const exeLead = extractBrandLeadToken(extractBasename(g.exePath));
        return gLead === lead || exeLead === lead;
      });
    }
  }

  return matchedGroup;
}

export function mergeTaskbarItems(
  pins: PinItem[],
  groups: AppWindowGroup[],
  iconMap: Record<string, string>,
  allGroups?: AppWindowGroup[],
): MergedBarItem[] {
  const usedGroupKeys = new Set<string>();
  const merged: MergedBarItem[] = [];

  for (const p of pins) {
    const matchedGroup = findMatchingGroupForPin(p, groups, usedGroupKeys);

    if (matchedGroup) {
      usedGroupKeys.add(matchedGroup.key);
    }

    // If pinned app is running on another monitor (e.g. Monitor 2 while pinned on Monitor 1),
    // bind `remoteGroup` for icon/target resolution and click-to-focus without duplicating slots.
    const remoteGroup =
      !matchedGroup && allGroups && allGroups.length > 0
        ? findMatchingGroupForPin(p, allGroups)
        : undefined;
    const effectiveGroup = matchedGroup ?? remoteGroup;

    const cacheKey = effectiveGroup?.iconKey ?? (isCacheIconKey(p.iconKey) ? p.iconKey : null);
    const resolvedIconData =
      resolveCachedIcon(
        iconMap,
        effectiveGroup?.iconKey,
        isCacheIconKey(p.iconKey) ? p.iconKey : null,
      ) ||
      effectiveGroup?.iconData ||
      p.iconData ||
      iconMap[p.target] ||
      (p.target ? iconMap[p.target.toLowerCase()] : undefined) ||
      null;

    const pinnedAumid = effectiveGroup?.aumid?.trim() || p.matchAumid?.trim() || '';
    const pinnedRawTarget = p.target?.trim() || effectiveGroup?.exePath?.trim() || '';
    const resolvedPinnedTarget =
      pinnedAumid && (!pinnedRawTarget || isNonLaunchableUwpHostExe(pinnedRawTarget))
        ? formatAppsFolderTarget(pinnedAumid)
        : pinnedRawTarget || (pinnedAumid ? formatAppsFolderTarget(pinnedAumid) : '');
    const pinnedExeBase = effectiveGroup?.exePath ? extractBasename(effectiveGroup.exePath) || null : null;

    merged.push({
      id: p.id,
      name: p.title,
      target: resolvedPinnedTarget,
      args: p.args ?? null,
      matchExe:
        p.matchExe ??
        (pinnedExeBase && pinnedExeBase !== 'applicationframehost.exe' ? pinnedExeBase : null),
      matchAumid: p.matchAumid ?? effectiveGroup?.aumid ?? null,
      iconKey: p.iconKey,
      cacheIconKey: cacheKey,
      iconData: resolvedIconData,
      pinned: true,
      pinId: p.id,
      group: matchedGroup,
      remoteGroup,
    });
  }

  for (const g of groups) {
    if (!usedGroupKeys.has(g.key)) {
      const resolvedIconData = resolveCachedIcon(iconMap, g.iconKey) || g.iconData || null;
      const baseExe = extractBasename(g.exePath);
      const groupAumid = g.aumid?.trim() || '';
      const rawExePath = g.exePath?.trim() || '';
      const resolvedGroupTarget =
        groupAumid && (!rawExePath || isNonLaunchableUwpHostExe(rawExePath))
          ? formatAppsFolderTarget(groupAumid)
          : rawExePath || (groupAumid ? formatAppsFolderTarget(groupAumid) : '');
      merged.push({
        id: 'run-' + g.key,
        name: g.name,
        target: resolvedGroupTarget,
        args: null,
        matchExe:
          baseExe && baseExe.endsWith('.exe') && baseExe !== 'applicationframehost.exe'
            ? baseExe
            : null,
        matchAumid: g.aumid ?? null,
        iconKey: g.iconKey || g.name.toLowerCase(),
        cacheIconKey: g.iconKey ?? null,
        iconData: resolvedIconData,
        pinned: false,
        group: g,
      });
    }
  }

  return merged;
}

export async function ipc<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(cmd, args);
}

export async function onEvent<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  try {
    const win = getCurrentWebviewWindow();
    if (win && typeof win.listen === 'function') {
      return await win.listen<T>(event, (e) => cb(e.payload));
    }
  } catch {
    // Fallback for test/browser environments without a Tauri WebviewWindow handle
  }
  return listen<T>(event, (e) => cb(e.payload));
}

export interface WindowEventSubscription {
  event: string;
  handler: (payload: unknown) => void;
}

/**
 * Registers multiple window-scoped Tauri event listeners with shared unmount
 * cancellation so async listener promises resolving after cleanup unlisten cleanly.
 */
export function subscribeWindowEvents(
  subscriptions: ReadonlyArray<WindowEventSubscription>,
): () => void {
  let active = true;
  const unlisteners: UnlistenFn[] = [];
  for (const { event, handler } of subscriptions) {
    void onEvent<unknown>(event, (payload) => {
      if (active) handler(payload);
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });
  }
  return () => {
    active = false;
    for (const unlisten of unlisteners) unlisten();
  };
}

// ======================= TYPED IPC COMMAND WRAPPERS =======================

export function surfaceCommitAck(
  surface: 'start' | 'flyout',
  gen: number,
  measuredHeight?: number,
): Promise<void> {
  return ipc<void>('surface_commit_ack', {
    surface,
    gen,
    measuredHeight: measuredHeight ?? null,
  });
}

export function surfaceExitAck(surface: 'start' | 'flyout', gen: number): Promise<void> {
  return ipc<void>('surface_exit_ack', { surface, gen });
}

export function animateSurfaceIn(
  surface: 'start' | 'flyout',
  gen: number,
  opts?: { durationMs?: number; offsetY?: number; fromScale?: number },
): Promise<void> {
  return ipc<void>('animate_surface_in', {
    surface,
    gen,
    durationMs: opts?.durationMs ?? 240,
    offsetY: opts?.offsetY ?? 20,
    fromScale: opts?.fromScale ?? 0.96,
  });
}

export function animateSurfaceOut(
  surface: 'start' | 'flyout',
  gen: number,
  opts?: { durationMs?: number; offsetY?: number; toScale?: number },
): Promise<void> {
  return ipc<void>('animate_surface_out', {
    surface,
    gen,
    durationMs: opts?.durationMs ?? 120,
    offsetY: opts?.offsetY ?? 12,
    toScale: opts?.toScale ?? 0.975,
  });
}

export function getBackdropMode(): Promise<BackdropMode> {
  return ipc<BackdropMode>('get_backdrop_mode');
}

export function getThemeProfile(): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('get_theme_profile');
}

export function updateThemeProfile(patch: ThemePatch): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('update_theme_profile', { patch });
}

export function resetThemeProfile(): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('reset_theme_profile');
}

export function syncThemeProfile(): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('sync_theme_profile');
}

export function saveThemePreset(
  name: string,
  overwriteId?: string | null,
): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('save_theme_preset', {
    name,
    overwriteId: overwriteId ?? null,
  });
}

export function applyThemePreset(presetId: string): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('apply_theme_preset', { presetId });
}

export function renameThemePreset(presetId: string, name: string): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('rename_theme_preset', { presetId, name });
}

export function deleteThemePreset(presetId: string): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('delete_theme_preset', { presetId });
}

export function importThemeProfileJson(raw: string): Promise<ThemeProfile> {
  return ipc<ThemeProfile>('import_theme_profile_json', { raw });
}

export function exportThemeProfileDialog(): Promise<string | null> {
  return ipc<string | null>('export_theme_profile_dialog');
}

export function importThemeProfileDialog(): Promise<ThemeProfile | null> {
  return ipc<ThemeProfile | null>('import_theme_profile_dialog');
}

export interface OpenStyleStudioHandoff {
  kind: 'open_style_studio';
  origin: string;
}

export interface OpenLocationHandoff {
  kind: 'open_location';
  path: string;
  selectFile?: string | null;
  requestId?: string | null;
}

export interface FocusProcessHandoff {
  kind: 'focus_process';
  pid: number;
}

export type LockTarget =
  | { targetKind: 'path'; value: string }
  | { targetKind: 'port'; value: number };

export type LockHolderKind =
  | 'file_handle'
  | 'restart_manager'
  | 'process_image'
  | 'tcp_port'
  | 'udp_port';

export type LockScanPhase =
  | 'init'
  | 'restart_manager'
  | 'ports'
  | 'handles'
  | 'done'
  | 'canceled'
  | 'timeout'
  | 'error';

export interface LockHolder {
  pid: number;
  name: string;
  rawName: string;
  exePath: string | null;
  iconKey: string | null;
  lockKind: LockHolderKind;
  matchedResources: string[];
  handleCount: number;
  protocol: string | null;
  localAddress: string | null;
  socketState: string | null;
  isCritical: boolean;
  isPpl: boolean;
  isSelfProtected: boolean;
  hasVisibleWindow: boolean;
  hwnd: number | null;
}

export interface LockScanProgressEvent {
  scanId: number;
  target: LockTarget;
  normalizedTarget: string;
  done: boolean;
  timedOut: boolean;
  canceled: boolean;
  elevatedScan: boolean;
  partialDueToPermissions: boolean;
  progressPct: number;
  elapsedMs: number;
  scannedHandles: number;
  phase: LockScanPhase;
  holders: LockHolder[];
  error: string | null;
}

export interface LockScanStartResult {
  scanId: number;
  target: LockTarget;
  normalizedTarget: string;
  elevatedScan: boolean;
}

export type StartupSourceKind = 'folder' | 'registry' | 'task';
export type StartupScope = 'user' | 'system';
export type StartupImpactLevel = 'none' | 'low' | 'medium' | 'high';

export interface StartupEntry {
  id: string;
  name: string;
  sourceKind: StartupSourceKind | string;
  scope: StartupScope | string;
  sourceDetail: string;
  sourceLocation: string;
  targetPath: string;
  args: string;
  rawCommand: string;
  entryFilePath?: string | null;
  enabled: boolean;
  isNew: boolean;
  isBroken: boolean;
  brokenReason?: string | null;
  impactLevel: StartupImpactLevel | string;
  delaySecs?: number | null;
  delayLabel?: string | null;
  requiresElevation: boolean;
  canEditArgs: boolean;
  canOpenLocation: boolean;
  iconKey?: string | null;
}

export interface StartupListSnapshot {
  entries: StartupEntry[];
  userStartupFolder?: string | null;
  commonStartupFolder?: string | null;
  newCount: number;
  brokenCount: number;
  baselineInitialized: boolean;
  elevatedReady: boolean;
  collectedAtMs: number;
}

export interface StartupActionResult {
  ok: boolean;
  elevationRequired: boolean;
  errorCode?: string | null;
  message: string;
  entryId?: string | null;
}

export interface StartupCleanBrokenResult {
  ok: boolean;
  cleanedCount: number;
  cleanedIds: string[];
  remainingSystemIds: string[];
  elevationRequired: boolean;
  message: string;
}

export interface InspectLockHandoff {
  kind: 'inspect_lock';
  target: LockTarget;
}

export interface OpenTaskManagerSectionHandoff {
  kind: 'open_task_manager_section';
  section: TaskManagerSection | string;
  subsystem?: TaskManagerSubsystem | string | null;
}

export interface OpenScreenshotHandoff {
  kind: 'open_screenshot';
  sessionId: string;
}

export interface OpenScreenshotsGalleryHandoff {
  kind: 'open_screenshots_gallery';
}

export interface OpenSettingsSectionHandoff {
  kind: 'open_settings_section';
  section: string;
}

export type PendingHandoff =
  | OpenStyleStudioHandoff
  | OpenLocationHandoff
  | FocusProcessHandoff
  | InspectLockHandoff
  | OpenTaskManagerSectionHandoff
  | OpenScreenshotHandoff
  | OpenScreenshotsGalleryHandoff
  | OpenSettingsSectionHandoff;

export type StartSurfaceModeKind = 'spaces' | 'settings' | 'style_studio';

export interface StartSurfaceState {
  open: boolean;
  mode: StartSurfaceModeKind;
  settingsSection: string | null;
}

export const DEFAULT_START_SURFACE_STATE: StartSurfaceState = {
  open: false,
  mode: 'spaces',
  settingsSection: null,
};

function normalizeStartSurfaceState(raw: unknown): StartSurfaceState {
  if (!raw || typeof raw !== 'object') return DEFAULT_START_SURFACE_STATE;
  const rec = raw as Record<string, unknown>;
  const open = Boolean(rec.open);
  const rawMode = rec.mode;
  const mode: StartSurfaceModeKind =
    rawMode === 'settings' || rawMode === 'style_studio' ? rawMode : 'spaces';
  const rawSection = rec.settingsSection ?? rec.settings_section;
  const settingsSection =
    typeof rawSection === 'string' && rawSection.trim().length > 0 ? rawSection.trim() : null;
  return { open, mode, settingsSection };
}

export async function getStartSurfaceState(): Promise<StartSurfaceState> {
  if (!isTauri()) return DEFAULT_START_SURFACE_STATE;
  try {
    const raw = await ipc<StartSurfaceState>('get_start_surface_state');
    return normalizeStartSurfaceState(raw);
  } catch {
    return DEFAULT_START_SURFACE_STATE;
  }
}

export function syncStartSurfaceMode(
  mode: StartSurfaceModeKind,
  settingsSection?: string | null,
): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  return ipc<void>('sync_start_surface_mode', {
    mode,
    settingsSection: settingsSection ?? null,
  });
}

export interface SettingsNavigateEvent {
  section?: string | null;
  nonce: number;
}

export function settingsReadyAck(nonce: number): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  return ipc<void>('settings_ready_ack', { nonce });
}

export function openStartSettings(toggle?: boolean): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  return toggle !== undefined
    ? ipc<void>('open_start_settings', { toggle })
    : ipc<void>('open_start_settings');
}

export function openStyleStudio(origin?: string, toggle?: boolean): Promise<void> {
  return toggle !== undefined
    ? ipc<void>('open_style_studio', { origin: origin ?? null, toggle })
    : ipc<void>('open_style_studio', { origin: origin ?? null });
}

export function useStartSurfaceState(): StartSurfaceState {
  const [state, setState] = useState<StartSurfaceState>(DEFAULT_START_SURFACE_STATE);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    void getStartSurfaceState().then((next) => {
      if (active) setState(next);
    });
    let unlisten: UnlistenFn | null = null;
    void onEvent<StartSurfaceState>('start-surface-state', (payload) => {
      if (active) setState(normalizeStartSurfaceState(payload));
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  return state;
}

export function consumePendingHandoff(label: string): Promise<PendingHandoff | null> {
  return ipc<PendingHandoff | null>('consume_pending_handoff', { label });
}

export function ackExplorerHandoff(requestId: string, ok = true): Promise<void> {
  return ipc<void>('ack_explorer_handoff', { requestId, ok });
}

export function startFramelessResize(label: DesktopWindowLabel, edge: ResizeEdge): Promise<void> {
  return ipc<void>('start_frameless_resize', { label, edge });
}

export function showShellWindow(label: ShellWindowLabel): Promise<ShellWindowState> {
  return ipc<ShellWindowState>('show_shell_window', { label });
}

export function hideShellWindow(label: ShellWindowLabel): Promise<ShellWindowState> {
  return ipc<ShellWindowState>('hide_shell_window', { label });
}

export function minimizeShellWindow(label: DesktopWindowLabel): Promise<void> {
  return ipc<void>('minimize_shell_window', { label });
}

export function toggleMaximizeShellWindow(label: DesktopWindowLabel): Promise<ShellWindowState> {
  return ipc<ShellWindowState>('toggle_maximize_shell_window', { label });
}

export function setShellWindowAlwaysOnTop(
  label: DesktopWindowLabel,
  enabled: boolean,
): Promise<ShellWindowState> {
  return ipc<ShellWindowState>('set_shell_window_always_on_top', { label, enabled });
}

export function getShellWindowState(label: ShellWindowLabel): Promise<ShellWindowState> {
  return ipc<ShellWindowState>('get_shell_window_state', { label });
}

export function setHotkeySettings(patch: HotkeySettingsPatch): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_hotkey_settings', { patch });
}

export function setAltTabSettings(patch: AltTabSettingsPatch): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_alttab_settings', { patch });
}

export function getOsdState(): Promise<OsdPayload | null> {
  return ipc<OsdPayload | null>('get_osd_state');
}

export function setOsdSettings(patch: OsdSettingsPatch): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_osd_settings', { patch });
}

export function closeOsd(): Promise<void> {
  return ipc<void>('close_osd');
}

export function triggerOsdPreview(category: OsdCategory): Promise<void> {
  return ipc<void>('trigger_osd_preview', { category });
}

export function getAltTabState(): Promise<AltTabSessionPayload> {
  return ipc<AltTabSessionPayload>('get_alttab_state');
}

export function syncAltTabThumbnails(
  sessionId: number,
  viewportWidth: number,
  viewportHeight: number,
  slots: AltTabThumbSlot[],
): Promise<AltTabThumbSyncResult[]> {
  return ipc<AltTabThumbSyncResult[]>('sync_alttab_thumbnails', {
    sessionId,
    viewportWidth,
    viewportHeight,
    slots,
  });
}

export function alttabSelect(hwnd: number): Promise<AltTabSessionPayload> {
  return ipc<AltTabSessionPayload>('alttab_select', { hwnd });
}

export function alttabCommit(hwnd?: number | null): Promise<void> {
  return ipc<void>('alttab_commit', { hwnd: hwnd ?? null });
}

export function alttabCancel(): Promise<void> {
  return ipc<void>('alttab_cancel');
}

export function alttabCloseWindow(hwnd: number): Promise<AltTabCloseResult> {
  return ipc<AltTabCloseResult>('alttab_close_window', { hwnd });
}

export function openTaskManager(
  section?: TaskManagerSection,
  subsystem?: TaskManagerSubsystem | null,
): Promise<void> {
  return ipc<void>('open_task_manager', {
    section: section ?? null,
    subsystem: subsystem ?? null,
  });
}

export function openNativeTaskManager(): Promise<void> {
  return ipc<void>('open_native_task_manager');
}

export function setTaskManagerSettings(
  patch: TaskManagerSettingsPatch,
): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_task_manager_settings', { patch });
}

export function getUnifiedTelemetry(forceRefresh = false): Promise<UnifiedTelemetrySnapshot> {
  return ipc<UnifiedTelemetrySnapshot>('get_unified_telemetry', { forceRefresh });
}

export function getPerformanceHistory(): Promise<UnifiedTelemetrySnapshot[]> {
  return ipc<UnifiedTelemetrySnapshot[]>('get_performance_history');
}

export function resetNetworkSession(): Promise<NetworkSnapshot> {
  return ipc<NetworkSnapshot>('reset_network_session');
}

export function getSensorLayerStatus(): Promise<SensorLayerSnapshot> {
  return ipc<SensorLayerSnapshot>('get_sensor_layer_status');
}

export function installTier3Sensor(): Promise<Tier3SensorStatusInfo> {
  return ipc<Tier3SensorStatusInfo>('install_tier3_sensor');
}

export function uninstallTier3Sensor(): Promise<Tier3SensorStatusInfo> {
  return ipc<Tier3SensorStatusInfo>('uninstall_tier3_sensor');
}

export function getTaskManagerProcesses(
  forceRefresh = false,
): Promise<TaskManagerProcessesSnapshot> {
  return ipc<TaskManagerProcessesSnapshot>('get_task_manager_processes', { forceRefresh });
}

export function getProcessDetails(pid: number): Promise<ProcessDetails> {
  return ipc<ProcessDetails>('get_process_details', { pid });
}

export function tmSoftCloseProcess(
  pid: number,
  hwnd?: number | null,
): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_soft_close_process', {
    pid,
    hwnd: hwnd ?? null,
  });
}

export function tmKillProcess(pid: number): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_kill_process', { pid });
}

export function tmKillProcessTree(
  pid: number,
  extraPids?: number[],
): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_kill_process_tree', {
    pid,
    extraPids: extraPids && extraPids.length > 0 ? extraPids : null,
  });
}

export function tmSuspendResumeProcess(
  pid: number,
  suspend: boolean,
): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_suspend_resume_process', { pid, suspend });
}

export function tmSetProcessPriority(
  pid: number,
  priority: ProcessPriorityLevel,
): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_set_process_priority', { pid, priority });
}

export function tmRestartProcess(pid: number): Promise<ProcessActionResult> {
  return ipc<ProcessActionResult>('tm_restart_process', { pid });
}

export function restartWindowsExplorer(): Promise<RestartExplorerResult> {
  return ipc<RestartExplorerResult>('restart_windows_explorer');
}

export function getHelperStatus(): Promise<HelperStatusSnapshot> {
  return ipc<HelperStatusSnapshot>('get_helper_status');
}

export function registerElevatedHelper(): Promise<HelperStatusSnapshot> {
  return ipc<HelperStatusSnapshot>('register_elevated_helper');
}

export function runElevatedHelperOnce(): Promise<HelperStatusSnapshot> {
  return ipc<HelperStatusSnapshot>('run_elevated_helper_once');
}

export function unregisterElevatedHelper(): Promise<HelperStatusSnapshot> {
  return ipc<HelperStatusSnapshot>('unregister_elevated_helper');
}

export function reconnectElevatedHelper(): Promise<HelperStatusSnapshot> {
  return ipc<HelperStatusSnapshot>('reconnect_elevated_helper');
}

export function focusProcess(pid: number): Promise<void> {
  return ipc<void>('focus_process', { pid });
}

export function inspectLock(target: LockTarget): Promise<void> {
  return ipc<void>('inspect_lock', { target });
}

export function tmStartLockScan(
  target: LockTarget,
  timeoutMs?: number | null,
): Promise<LockScanStartResult> {
  return ipc<LockScanStartResult>('tm_start_lock_scan', {
    target,
    timeoutMs: timeoutMs ?? null,
  });
}

export function tmCancelLockScan(scanId?: number | null): Promise<void> {
  return ipc<void>('tm_cancel_lock_scan', {
    scanId: scanId ?? null,
  });
}

export function tmPickLockTarget(kind: 'file' | 'folder'): Promise<string | null> {
  return ipc<string | null>('tm_pick_lock_target', { kind });
}

export function tmListStartupEntries(): Promise<StartupListSnapshot> {
  return ipc<StartupListSnapshot>('tm_list_startup_entries');
}

export function tmToggleStartupEntry(
  id: string,
  enabled: boolean,
): Promise<StartupActionResult> {
  return ipc<StartupActionResult>('tm_toggle_startup_entry', { id, enabled });
}

export function tmAddStartupProgram(path: string): Promise<StartupActionResult> {
  return ipc<StartupActionResult>('tm_add_startup_program', { path });
}

export function tmPickStartupProgram(): Promise<string | null> {
  return ipc<string | null>('tm_pick_startup_program');
}

export function tmEditStartupArgs(
  id: string,
  args: string,
): Promise<StartupActionResult> {
  return ipc<StartupActionResult>('tm_edit_startup_args', { id, args });
}

export function tmDeleteStartupEntry(id: string): Promise<StartupActionResult> {
  return ipc<StartupActionResult>('tm_delete_startup_entry', { id });
}

export function tmCleanBrokenStartupEntries(
  ids: string[],
): Promise<StartupCleanBrokenResult> {
  return ipc<StartupCleanBrokenResult>('tm_clean_broken_startup_entries', { ids });
}

export function tmAcknowledgeStartupNew(ids?: string[] | null): Promise<number> {
  return ipc<number>('tm_acknowledge_startup_new', { ids: ids ?? null });
}

export function tmOpenStartupSource(id: string): Promise<void> {
  return ipc<void>('tm_open_startup_source', { id });
}

export function tmOpenStartupFolder(scope: StartupScope): Promise<void> {
  return ipc<void>('tm_open_startup_folder', { scope });
}

export function consumeThemeRecoveryNotice(): Promise<ThemeRecoveryNotice | null> {
  return ipc<ThemeRecoveryNotice | null>('consume_theme_recovery_notice');
}

export function getOpenWindows(
  monitor?: 'primary' | 'secondary',
): Promise<AppWindowGroup[]> {
  return ipc<AppWindowGroup[]>(
    'get_open_windows',
    monitor ? { monitor } : undefined,
  );
}

export function dismissOverlays(): Promise<void> {
  return ipc<void>('dismiss_overlays');
}

export function toggleStart(
  force?: boolean,
  monitor?: 'primary' | 'secondary',
): Promise<void> {
  return ipc<void>('toggle_start', {
    force: force ?? null,
    monitor: monitor ?? null,
  });
}

export function getAudioPeaks(): Promise<AudioPeaksSnapshot> {
  return ipc<AudioPeaksSnapshot>('get_audio_peaks');
}

export function setInputDevice(deviceId: string): Promise<AudioState> {
  return ipc<AudioState>('set_input_device', { deviceId });
}

export function setSessionState(params: {
  appKey: string;
  /** Normalized WASAPI volume scalar in `0.0..=1.0` (e.g. `0.01` = 1%, `1.0` = 100%). */
  volume?: number;
  muted?: boolean;
  pid?: number;
  pids?: number[];
}): Promise<AudioState> {
  return ipc<AudioState>('set_session_state', {
    appKey: params.appKey,
    volume: params.volume ?? null,
    muted: params.muted ?? null,
    pid: params.pid ?? null,
    pids: params.pids ?? null,
  });
}

export function seekMedia(positionSec: number): Promise<MediaState> {
  return ipc<MediaState>('seek_media', { positionSec });
}

export function selectMediaSession(sessionId: string): Promise<MediaState> {
  return ipc<MediaState>('select_media_session', { sessionId });
}

export function dismissMediaSession(sessionId?: string | null): Promise<MediaState> {
  return ipc<MediaState>('dismiss_media_session', { sessionId: sessionId ?? null });
}

export async function ignoreMediaApp(appId: string): Promise<string[]> {
  return ipc<string[]>('ignore_media_app', { appId });
}

export async function unignoreMediaApp(appId: string): Promise<string[]> {
  return ipc<string[]>('unignore_media_app', { appId });
}

export function snapWindow(hwnd: number, zone: SnapZone): Promise<void> {
  return ipc<void>('snap_window', { hwnd, zone });
}

export function toggleWindowTopmost(hwnd: number): Promise<boolean> {
  return ipc<boolean>('toggle_window_topmost', { hwnd });
}

export function minimizeOtherWindows(keepHwnd: number): Promise<number> {
  return ipc<number>('minimize_other_windows', { keepHwnd });
}

export function launchNewWindow(
  exePath: string,
  args?: string | null,
  closeStart?: boolean,
): Promise<void> {
  return ipc<void>('launch_new_window', {
    exePath,
    args: args ?? null,
    closeStart: closeStart ?? false,
  });
}

export function deleteClipboardEntry(id: string): Promise<ClipboardEntry[]> {
  return ipc<ClipboardEntry[]>('delete_clipboard_entry', { id });
}

export function toggleClipPin(id: string): Promise<ClipboardEntry[]> {
  return ipc<ClipboardEntry[]>('toggle_clip_pin', { id });
}

export function clearUnpinnedClips(): Promise<ClipboardEntry[]> {
  return ipc<ClipboardEntry[]>('clear_unpinned_clips');
}

export function setClipboardPaused(paused: boolean): Promise<boolean> {
  return ipc<boolean>('set_clipboard_paused', { paused });
}

export function getClipboardPaused(): Promise<boolean> {
  return ipc<boolean>('get_clipboard_paused');
}

export function getClipboardHudState(): Promise<ClipboardHudState> {
  return ipc<ClipboardHudState>('get_clipboard_hud_state');
}

export function getClipboardImage(id: string): Promise<string | null> {
  return ipc<string | null>('get_clipboard_image', { id });
}

export function copyClipboardItem(id: string, plainText = false): Promise<void> {
  return ipc<void>('copy_clipboard_item', { id, plainText });
}

export function pasteClipboardEntry(text: string): Promise<void> {
  return ipc<void>('paste_clipboard_entry', { text });
}

export function pasteClipboardItem(id: string, plainText = false): Promise<void> {
  return ipc<void>('paste_clipboard_item', { id, plainText });
}

export function closeClipboardHud(restoreFocus = true): Promise<void> {
  return ipc<void>('close_clipboard_hud', { restoreFocus });
}

export function setClipboardSettings(patch: ClipboardSettingsPatch): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_clipboard_settings', { patch });
}

export function emptyRecycleBin(): Promise<void> {
  return ipc<void>('empty_recycle_bin');
}

export function openScreenSnip(): Promise<void> {
  return ipc<void>('open_screen_snip');
}

export function loadGameCover(coverPath: string): Promise<string | null> {
  return ipc<string | null>('load_game_cover', { coverPath });
}

export function refreshIndexes(): Promise<void> {
  return ipc<void>('refresh_indexes');
}

export function updateCustomSpace(params: {
  id: string;
  name?: string;
  accent?: string;
  accentHex?: string;
  accentRgb?: string;
  widgetPreset?: WidgetPreset;
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('update_custom_space', {
    id: params.id,
    name: params.name ?? null,
    accent: params.accent ?? null,
    accentHex: params.accentHex ?? null,
    accentRgb: params.accentRgb ?? null,
    widgetPreset: params.widgetPreset ?? null,
  });
}

export function deleteCustomSpace(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('delete_custom_space', { id });
}

export function updatePin(params: {
  space: string;
  pinId: string;
  title?: string;
  target?: string;
  args?: string;
  altAction?: string;
  altLabel?: string;
  customIcon?: string | null;
  customColor?: string | null;
  iconData?: string | null;
  tileSize?: TileSize | null;
  section?: TileSection | null;
  runAsAdmin?: boolean;
}): Promise<TestBarConfig> {
  const payload: Record<string, unknown> = {
    space: params.space,
    pinId: params.pinId,
    title: params.title ?? null,
    target: params.target ?? null,
    args: params.args ?? null,
    altAction: params.altAction ?? null,
    altLabel: params.altLabel ?? null,
  };
  if (params.customIcon !== undefined) payload.customIcon = params.customIcon;
  if (params.customColor !== undefined) payload.customColor = params.customColor;
  if (params.iconData !== undefined) payload.iconData = params.iconData;
  if (params.tileSize !== undefined) payload.tileSize = params.tileSize;
  if (params.section !== undefined) payload.section = params.section;
  if (params.runAsAdmin !== undefined) payload.runAsAdmin = params.runAsAdmin;
  return ipc<TestBarConfig>('update_pin', payload);
}

export function movePinInSpace(params: {
  space: string;
  fromId: string;
  toId?: string | null;
  targetSection?: TileSection | null;
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('move_pin_in_space', {
    space: params.space,
    fromId: params.fromId,
    toId: params.toId ?? null,
    targetSection: params.targetSection ?? null,
  });
}

export function createSpace(params: {
  name: string;
  template?: 'blank' | 'personal' | 'work' | 'studio' | 'games' | string;
  accentHex?: string;
  accentRgb?: string;
  widgets?: SpaceWidgetId[];
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('create_space', {
    name: params.name,
    template: params.template ?? null,
    accentHex: params.accentHex ?? null,
    accentRgb: params.accentRgb ?? null,
    widgets: params.widgets ?? null,
  });
}

export function updateSpace(params: {
  id: string;
  name?: string;
  accentHex?: string;
  accentRgb?: string;
  layoutKind?: SpaceLayoutKind;
  showHeroRow?: boolean;
  widgets?: SpaceWidgetId[];
  bottomSectionTitle?: string | null;
}): Promise<TestBarConfig> {
  const payload: Record<string, unknown> = {
    id: params.id,
    name: params.name ?? null,
    accentHex: params.accentHex ?? null,
    accentRgb: params.accentRgb ?? null,
    layoutKind: params.layoutKind ?? null,
    showHeroRow: params.showHeroRow ?? null,
    widgets: params.widgets ?? null,
  };
  if (params.bottomSectionTitle !== undefined) {
    payload.bottomSectionTitle = params.bottomSectionTitle;
  }
  return ipc<TestBarConfig>('update_space', payload);
}

export function deleteSpace(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('delete_space', { id });
}

export function reorderSpaces(orderedIds: string[]): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('reorder_spaces', { orderedIds });
}

export function setSpaceWidgets(id: string, widgets: SpaceWidgetId[]): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_space_widgets', { id, widgets });
}

export function setSpaceWidgetLayout(
  id: string,
  widgets: SpaceWidgetId[],
  headerWidgets: SpaceHeaderWidget[],
): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_space_widget_layout', { id, widgets, headerWidgets });
}

export function setTaskbarWidgets(params: {
  showWeather?: boolean;
  showBatteries?: boolean;
  showTelemetry?: boolean;
  leftWidgets?: TaskbarWidgetId[];
  widgetsPosition?: TaskbarWidgetsPosition;
  weatherCity?: string;
  weatherLat?: number | null;
  weatherLon?: number | null;
  weatherUnits?: 'c' | 'f';
}): Promise<TestBarConfig> {
  const payload: Record<string, unknown> = {
    showWeather: params.showWeather ?? null,
    showBatteries: params.showBatteries ?? null,
    showTelemetry: params.showTelemetry ?? null,
    weatherCity: params.weatherCity ?? null,
    weatherUnits: params.weatherUnits ?? null,
  };
  if (params.leftWidgets !== undefined) payload.leftWidgets = params.leftWidgets;
  if (params.widgetsPosition !== undefined) payload.widgetsPosition = params.widgetsPosition;
  if (params.weatherLat !== undefined) payload.weatherLat = params.weatherLat;
  if (params.weatherLon !== undefined) payload.weatherLon = params.weatherLon;
  return ipc<TestBarConfig>('set_taskbar_widgets', payload);
}

export function pickCustomIconImage(): Promise<string | null> {
  return ipc<string | null>('pick_custom_icon_image');
}

export function listDirectory(
  path: string,
  opts?: {
    sortBy?: 'name' | 'date' | 'size' | 'type';
    sortDir?: 'asc' | 'desc';
    showHidden?: boolean;
  },
): Promise<DirectoryListing> {
  return ipc<DirectoryListing>('list_directory', {
    path,
    sortBy: opts?.sortBy ?? null,
    sortDir: opts?.sortDir ?? null,
    showHidden: opts?.showHidden ?? null,
  });
}

export function listTaggedEntries(
  paths: string[],
  sortBy?: 'name' | 'date' | 'size' | 'type' | null,
  sortDir?: 'asc' | 'desc' | null,
  tagLabel?: string | null,
  showHidden?: boolean | null,
): Promise<DirectoryListing> {
  return ipc<DirectoryListing>('list_tagged_entries', {
    paths,
    sortBy: sortBy ?? 'name',
    sortDir: sortDir ?? 'asc',
    tagLabel: tagLabel ?? 'Тег',
    showHidden: showHidden ?? false,
  });
}

export function getFileThumbnails(
  paths: string[],
  size?: number,
): Promise<Record<string, string>> {
  return ipc<Record<string, string>>('get_file_thumbnails', {
    paths,
    size: size ?? null,
  });
}

export function fsOpenItem(path: string): Promise<void> {
  return ipc<void>('fs_open_item', { path });
}

export function openExternalUrl(url: string): Promise<void> {
  if (!isTauri()) return Promise.resolve();
  return ipc<void>('open_external_url', { url });
}

export function fsCreateFolder(parentPath: string, name: string): Promise<FileEntry> {
  return ipc<FileEntry>('fs_create_folder', { parentPath, name });
}

export function fsCreateFile(
  parentPath: string,
  name: string,
  content?: string | null,
): Promise<FileEntry> {
  return ipc<FileEntry>('fs_create_file', {
    parentPath,
    name,
    content: content ?? null,
  });
}

export function fsRenameItem(path: string, newName: string): Promise<FileEntry> {
  return ipc<FileEntry>('fs_rename_item', { path, newName });
}

export function fsCopyFilesToClipboard(paths: string[]): Promise<void> {
  return ipc<void>('fs_copy_files_to_clipboard', { paths });
}

export function fsSetClipboardFiles(
  paths: string[],
  operation: 'copy' | 'cut',
): Promise<FileClipboardState> {
  return ipc<FileClipboardState>('fs_set_clipboard_files', { paths, operation });
}

export function fsGetClipboardFiles(): Promise<FileClipboardState> {
  return ipc<FileClipboardState>('fs_get_clipboard_files');
}

export function fsClearClipboardIfCut(): Promise<boolean> {
  return ipc<boolean>('fs_clear_clipboard_if_cut');
}

export function fsTrashItems(paths: string[]): Promise<number> {
  return ipc<number>('fs_trash_items', { paths });
}

export function fsDeletePermanent(paths: string[], confirmed: boolean): Promise<number> {
  return ipc<number>('fs_delete_permanent', { paths, confirmed });
}

export function fsUndoLast(): Promise<UndoResult> {
  return ipc<UndoResult>('fs_undo_last');
}

export function fsGetUndoStatus(): Promise<UndoStatus> {
  return ipc<UndoStatus>('fs_get_undo_status');
}

export function fsStartTransfer(request: TransferRequest): Promise<string> {
  return ipc<string>('fs_start_transfer', { request });
}

export function fsPauseTransfer(jobId: string, paused: boolean): Promise<void> {
  return ipc<void>('fs_pause_transfer', { jobId, paused });
}

export function fsCancelTransfer(jobId: string): Promise<void> {
  return ipc<void>('fs_cancel_transfer', { jobId });
}

export function fsResolveTransferConflict(
  jobId: string,
  action: TransferConflictAction,
  applyToAll: boolean,
): Promise<void> {
  return ipc<void>('fs_resolve_transfer_conflict', {
    jobId,
    action,
    applyToAll,
  });
}

export function fsBatchRename(pairs: BatchRenamePair[]): Promise<BatchRenameResult> {
  return ipc<BatchRenameResult>('fs_batch_rename', { pairs });
}

export function fsGetProperties(paths: string[]): Promise<ItemPropertiesDetails> {
  return ipc<ItemPropertiesDetails>('fs_get_properties', { paths });
}

export function fsSetAttributes(
  paths: string[],
  hidden?: boolean | null,
  readonly?: boolean | null,
): Promise<number> {
  return ipc<number>('fs_set_attributes', {
    paths,
    hidden: hidden ?? null,
    readonly: readonly ?? null,
  });
}

export function fsOpenNativeProperties(paths: string[]): Promise<void> {
  return ipc<void>('fs_open_native_properties', { paths });
}

export function fsStartOutboundDrag(paths: string[]): Promise<string> {
  return ipc<string>('fs_start_outbound_drag', { paths });
}

export function fsCompressToZip(request: ZipCompressRequest): Promise<string> {
  return ipc<string>('fs_compress_to_zip', { request });
}

export function fsExtractZip(request: ZipExtractRequest): Promise<string> {
  return ipc<string>('fs_extract_zip', { request });
}

export function fsRunAsAdmin(path: string): Promise<void> {
  return ipc<void>('fs_run_as_admin', { path });
}

export function fsGetContextMenuExtras(
  paths: string[],
  dirPath?: string | null,
): Promise<ContextMenuExtras> {
  return ipc<ContextMenuExtras>('fs_get_context_menu_extras', {
    paths,
    dirPath: dirPath ?? null,
  });
}

export function fsOpenWithApp(request: OpenWithInvokeRequest): Promise<void> {
  return ipc<void>('fs_open_with_app', { request });
}

export function fsOpenWithDialog(path: string): Promise<void> {
  return ipc<void>('fs_open_with_dialog', { path });
}

export function fsInvokeShellVerb(request: InvokeShellVerbRequest): Promise<void> {
  return ipc<void>('fs_invoke_shell_verb', { request });
}

export function fsShowNativeContextMenu(
  request: NativeMenuRequest,
): Promise<NativeMenuResult> {
  return ipc<NativeMenuResult>('fs_show_native_context_menu', { request });
}

export function openTerminalAt(path: string): Promise<void> {
  return ipc<void>('open_terminal_at', { path });
}

export function fsOpenInExplorer(path: string): Promise<void> {
  return ipc<void>('fs_open_in_explorer', { path });
}

export function openLocation(path: string, selectFile?: string | null): Promise<void> {
  return ipc<void>('open_location', {
    path,
    selectFile: selectFile ?? null,
  });
}

export function openNewExplorerWindow(
  path?: string | null,
  selectFile?: string | null,
): Promise<string> {
  return ipc<string>('open_new_explorer_window', {
    path: path ?? null,
    selectFile: selectFile ?? null,
  });
}

export function listSubfolders(path: string, showHidden?: boolean): Promise<BreadcrumbPart[]> {
  return ipc<BreadcrumbPart[]>('list_subfolders', {
    path,
    showHidden: showHidden ?? false,
  });
}

export function ejectDrive(path: string): Promise<void> {
  return ipc<void>('eject_drive', { path });
}

export type ExplorerSharedMutation =
  | { op: 'seedFavoritesIfUnseeded'; favorites: ExplorerFavorite[] }
  | { op: 'restoreDefaultFavorites'; favorites: ExplorerFavorite[] }
  | {
      op: 'pinFavorites';
      items: ExplorerFavorite[];
      overId?: string | null;
      position?: 'before' | 'after' | null;
    }
  | { op: 'unpinFavorite'; favId: string }
  | { op: 'reorderFavorites'; fromId: string; overId: string; position: 'before' | 'after' }
  | {
      op: 'updateFavoriteStyle';
      favId: string;
      label?: string;
      icon?: string;
      clearIcon?: boolean;
      color?: string;
      clearColor?: boolean;
    }
  | { op: 'addTagDef'; tag: ExplorerTagDef }
  | { op: 'updateTagDef'; tagId: string; label: string; color: string }
  | { op: 'deleteTagDef'; tagId: string }
  | { op: 'toggleFileTag'; paths: string[]; tagId: string; assign: boolean }
  | { op: 'rewriteFileTagsForRenames'; renames: Array<[string, string]> }
  | { op: 'removeFileTagsForPaths'; paths: string[] };

export function saveExplorerSession(patch: ExplorerSessionPatch): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('save_explorer_session', { patch });
}

export async function setExplorerRestoreTabs(enabled: boolean): Promise<void> {
  return ipc<void>('set_explorer_restore_tabs', { enabled });
}

export async function searchUserPaths(query: string, limit = 30): Promise<IndexedFile[]> {
  return ipc<IndexedFile[]>('search_user_paths', { query, limit });
}

export function mutateExplorerSharedState(
  mutation: ExplorerSharedMutation,
): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('mutate_explorer_shared_state', { mutation });
}

export function fsComputeSha256(
  path: string,
  requestId?: string | null,
): Promise<Sha256Result> {
  return ipc<Sha256Result>('fs_compute_sha256', {
    path,
    requestId: requestId ?? null,
  });
}

export function fsCancelSha256(requestId?: string | null): Promise<void> {
  return ipc<void>('fs_cancel_sha256', {
    requestId: requestId ?? null,
  });
}

export type QuickLookKind =
  | 'image'
  | 'video'
  | 'audio'
  | 'pdf'
  | 'text'
  | 'folder'
  | 'binary';

export interface QuickLookSession {
  token: string | null;
  url: string | null;
  kind: QuickLookKind;
  mime: string;
  name: string;
  path: string;
  parentPath: string | null;
  isDir: boolean;
  isHidden: boolean;
  isReadonly: boolean;
  isVirtual: boolean;
  extension: string;
  category: string;
  sizeBytes: number;
  createdMs: number;
  modifiedMs: number;
  directChildCount: number | null;
  language: string | null;
  textContent: string | null;
  textTruncated: boolean;
  textBytesRead: number;
  cachedSha256: Sha256Result | null;
  cachedFolderSize: FolderSizeUpdate | null;
}

export function fsGetItemInspector(path: string): Promise<ItemInspectorDetails> {
  return ipc<ItemInspectorDetails>('fs_get_item_inspector', { path });
}

export function quicklookOpen(path: string): Promise<QuickLookSession> {
  return ipc<QuickLookSession>('quicklook_open', { path });
}

export function quicklookClose(token?: string | null): Promise<void> {
  return ipc<void>('quicklook_close', { token: token ?? null });
}

export function explorerSetWatchedPaths(paths: string[]): Promise<number> {
  return ipc<number>('explorer_set_watched_paths', { paths });
}

export function explorerStartSearch(
  rootPath: string,
  filter: ExplorerSearchFilter,
  searchId?: string | null,
): Promise<string> {
  return ipc<string>('explorer_start_search', {
    rootPath,
    filter,
    searchId: searchId ?? null,
  });
}

export function explorerCancelSearch(searchId?: string | null): Promise<void> {
  return ipc<void>('explorer_cancel_search', {
    searchId: searchId ?? null,
  });
}

export function explorerComputeFolderSizes(
  paths: string[],
  requestId?: string | null,
): Promise<string> {
  return ipc<string>('explorer_compute_folder_sizes', {
    paths,
    requestId: requestId ?? null,
  });
}

export function explorerCancelFolderSizes(requestId?: string | null): Promise<void> {
  return ipc<void>('explorer_cancel_folder_sizes', {
    requestId: requestId ?? null,
  });
}

export function getWeather(params?: {
  city?: string;
  lat?: number;
  lon?: number;
  force?: boolean;
}): Promise<WeatherSnapshot> {
  return ipc<WeatherSnapshot>('get_weather', {
    city: params?.city ?? null,
    lat: params?.lat ?? null,
    lon: params?.lon ?? null,
    force: params?.force ?? null,
  });
}

export function searchWeatherCities(query: string): Promise<WeatherCityOption[]> {
  return ipc<WeatherCityOption[]>('search_weather_cities', { query });
}

export function getPeripheralBatteries(): Promise<PeripheralBattery[]> {
  return ipc<PeripheralBattery[]>('get_peripheral_batteries');
}

export function refreshPeripheralBatteries(): Promise<PeripheralBattery[]> {
  return ipc<PeripheralBattery[]>('refresh_peripheral_batteries');
}

export function addGameCombo(params: {
  name: string;
  subtitle?: string;
  accent?: string;
  steps: string[];
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('add_game_combo', {
    name: params.name,
    subtitle: params.subtitle ?? null,
    accent: params.accent ?? null,
    steps: params.steps,
  });
}

export function updateGameCombo(params: {
  id: string;
  name?: string;
  subtitle?: string;
  accent?: string;
  steps?: string[];
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('update_game_combo', {
    id: params.id,
    name: params.name ?? null,
    subtitle: params.subtitle ?? null,
    accent: params.accent ?? null,
    steps: params.steps ?? null,
  });
}

export function deleteGameCombo(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('delete_game_combo', { id });
}

export interface TrayIconLocalRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export function openTrayAppNativeMenu(params: {
  name: string;
  initialTooltip?: string | null;
  exePath: string;
  pid: number;
  trayIconId?: string | null;
  iconLocalRect?: TrayIconLocalRect | null;
}): Promise<boolean> {
  return ipc<boolean>('open_tray_app_native_menu', {
    name: params.name,
    initialTooltip: params.initialTooltip ?? null,
    exePath: params.exePath,
    pid: params.pid,
    trayIconId: params.trayIconId ?? null,
    iconLocalRect: params.iconLocalRect ?? null,
  });
}

export function addFeaturedGame(item: FeaturedGameItem): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('add_featured_game', { item });
}

export function updateFeaturedGame(params: {
  id: string;
  name?: string | null;
  target?: string | null;
  args?: string | null;
  launcher?: string | null;
  coverPath?: string | null;
  coverData?: string | null;
  clearCover?: boolean;
  accentRgb?: string | null;
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('update_featured_game', {
    id: params.id,
    name: params.name ?? null,
    target: params.target ?? null,
    args: params.args ?? null,
    launcher: params.launcher ?? null,
    coverPath: params.coverPath ?? null,
    coverData: params.coverData ?? null,
    clearCover: params.clearCover ?? false,
    accentRgb: params.accentRgb ?? null,
  });
}

export function removeFeaturedGame(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('remove_featured_game', { id });
}

export function reorderFeaturedGames(fromIdx: number, toIdx: number): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('reorder_featured_games', { fromIdx, toIdx });
}

export interface PickedGameCover {
  coverPath: string;
  previewData: string;
}

export function pickGameCoverImage(): Promise<PickedGameCover | null> {
  return ipc<PickedGameCover | null>('pick_game_cover_image');
}

export function setAppearanceSettings(params: {
  glassDepth?: GlassDepth;
  themePreset?: ThemePreset;
  accentMode?: AccentMode;
  accentHex?: string;
  accentRgb?: string;
  surfaceGradients?: boolean;
  hoverGlow?: boolean;
  clockShowSeconds?: boolean;
  clockShowWeekday?: boolean;
  clockDateFormat?: ClockDateFormat;
  clockLayout?: ClockLayout;
  startRememberSpace?: boolean;
  defaultTileSize?: TileSize;
  resetVisuals?: boolean;
}): Promise<TestBarConfig> {
  const payload: Record<string, unknown> = {
    glassDepth: params.glassDepth ?? null,
    clockShowSeconds: params.clockShowSeconds ?? null,
    clockShowWeekday: params.clockShowWeekday ?? null,
    startRememberSpace: params.startRememberSpace ?? null,
  };
  if (params.themePreset !== undefined) payload.themePreset = params.themePreset;
  if (params.accentMode !== undefined) payload.accentMode = params.accentMode;
  if (params.accentHex !== undefined) payload.accentHex = params.accentHex;
  if (params.accentRgb !== undefined) payload.accentRgb = params.accentRgb;
  if (params.surfaceGradients !== undefined) payload.surfaceGradients = params.surfaceGradients;
  if (params.hoverGlow !== undefined) payload.hoverGlow = params.hoverGlow;
  if (params.clockDateFormat !== undefined) payload.clockDateFormat = params.clockDateFormat;
  if (params.clockLayout !== undefined) payload.clockLayout = params.clockLayout;
  if (params.defaultTileSize !== undefined) payload.defaultTileSize = params.defaultTileSize;
  if (params.resetVisuals !== undefined) payload.resetVisuals = params.resetVisuals;
  return ipc<TestBarConfig>('set_appearance_settings', payload);
}

export function saveQuickNotesText(text: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('save_quick_notes_text', { text });
}

export function addQuickTodo(text: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('add_quick_todo', { text });
}

export function toggleQuickTodo(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('toggle_quick_todo', { id });
}

export function deleteQuickTodo(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('delete_quick_todo', { id });
}

export function clearDoneQuickTodos(): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('clear_done_quick_todos');
}

export function getNetworkSnapshot(probePing = false): Promise<NetworkSnapshot> {
  return ipc<NetworkSnapshot>('get_network_snapshot', { probePing });
}

export function getQuickTogglesState(): Promise<QuickTogglesState> {
  return ipc<QuickTogglesState>('get_quick_toggles_state');
}

export function setKeepAwake(enable: boolean): Promise<QuickTogglesState> {
  return ipc<QuickTogglesState>('set_keep_awake', { enable });
}

export function setPowerPlan(plan: 'balanced' | 'high_performance' | 'power_saver' | string): Promise<QuickTogglesState> {
  return ipc<QuickTogglesState>('set_power_plan', { plan });
}

export function triggerScreenshot(): Promise<void> {
  return ipc<void>('trigger_screenshot');
}

export function hideTrayApp(key: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('hide_tray_app', { key });
}

export function restoreTrayApp(key: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('restore_tray_app', { key });
}

export function restoreAllTrayApps(): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('restore_all_tray_apps');
}

export function pinTrayIcon(key: string, order: string[]): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('pin_tray_icon', { key, order });
}

export function unpinTrayIcon(key: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('unpin_tray_icon', { key });
}

export function trayDragToTaskbar(key: string, phase: 'hover' | 'drop' | 'cancel'): Promise<boolean> {
  return ipc<boolean>('tray_drag_to_taskbar', { key, phase });
}

export function hideBatteryDevice(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('hide_battery_device', { id });
}

export function restoreBatteryDevice(id: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('restore_battery_device', { id });
}

export function restoreAllBatteryDevices(): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('restore_all_battery_devices');
}

export function recordFrecency(itemId: string): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('record_frecency', { itemId });
}

export function exportConfigDialog(): Promise<string | null> {
  return ipc<string | null>('export_config_dialog');
}

export function importConfigDialog(): Promise<TestBarConfig | null> {
  return ipc<TestBarConfig | null>('import_config_dialog');
}

export function getPlatformInfo(): Promise<PlatformInfo> {
  return ipc<PlatformInfo>('get_platform_info');
}

export function getAccessibilityStatus(): Promise<boolean> {
  return ipc<boolean>('get_accessibility_status');
}

export function openAccessibilitySettings(): Promise<void> {
  return ipc<void>('open_accessibility_settings');
}

export function setMacSettings(params: {
  macCommandKey?: MacCommandKeyMode;
  macWindowPosition?: MacWindowPosition;
  macTerminalApp?: MacTerminalApp;
}): Promise<TestBarConfig> {
  return ipc<TestBarConfig>('set_mac_settings', {
    macCommandKey: params.macCommandKey ?? null,
    macWindowPosition: params.macWindowPosition ?? null,
    macTerminalApp: params.macTerminalApp ?? null,
  });
}

export function quitApp(): Promise<void> {
  return ipc<void>('quit_app');
}

export interface UpdateCheckResult {
  available: boolean;
  currentVersion: string;
  version: string | null;
  date: string | null;
  body: string | null;
}

export interface UpdateProgressEvent {
  stage: 'downloading' | 'installing';
  downloaded: number;
  total: number | null;
  percent: number | null;
}

export function getAppVersion(): Promise<string> {
  return ipc<string>('get_app_version');
}

export function checkForUpdates(): Promise<UpdateCheckResult> {
  return ipc<UpdateCheckResult>('check_for_updates');
}

export function installUpdate(): Promise<void> {
  return ipc<void>('install_update');
}
