import { invoke } from '@tauri-apps/api/core';
import type { TestBarConfig } from './ipc';

export type ToolId = 'window_snap' | 'screenshots';
export type CaptureMode = 'region' | 'monitor' | 'window';
export type ScreenshotAfterSelect = 'copy' | 'edit';
export type ScreenshotUploadHost = 'litterbox' | 'tmpfiles' | 'custom';
export type ScreenshotUploadTtl = '1h' | '12h' | '24h' | '72h';
export type WindowSnapServiceState = 'disabled' | 'active' | 'conflict' | 'error';
export type ScreenshotServiceState = 'disabled' | 'active' | 'conflict' | 'error';
export type ScreenshotHistoryAction = 'copy' | 'open' | 'save_as' | 'reveal' | 'delete' | 'edit';
export type ScreenshotExportAction = 'copy' | 'save' | 'save_as' | 'upload' | 'copy_close';

export interface SnapPreset {
  displayName: string;
  xBp: number;
  yBp: number;
  wBp: number;
  hBp: number;
  savedAt: number;
}

export interface LearnedSize {
  displayName: string;
  wBp: number;
  hBp: number;
  tall: boolean;
}

export interface WindowSnapSettings {
  enabled: boolean;
  rememberSizes: boolean;
  centerMagnet: boolean;
  gapPx: number;
  elevatedWindows: boolean;
  snapOwnWindows: boolean;
  presets: Record<string, SnapPreset>;
  learned: Record<string, LearnedSize>;
  exclusions: Record<string, string>;
  migratedFromStandalone?: number | null;
  standaloneExePath?: string | null;
}

export interface WindowSnapSettingsPatch {
  enabled?: boolean;
  rememberSizes?: boolean;
  centerMagnet?: boolean;
  gapPx?: number;
  elevatedWindows?: boolean;
  snapOwnWindows?: boolean;
  migratedFromStandalone?: number;
  standaloneExePath?: string;
}

export interface HotkeyBinding {
  vk: number;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  win: boolean;
}

export interface BeautifyPrefs {
  preset: number;
  padding: number;
  rounded: boolean;
  shadow: boolean;
}

export interface ScreenshotSettings {
  enabled: boolean;
  hotkey: HotkeyBinding;
  afterSelect: ScreenshotAfterSelect;
  copyConfirmation: boolean;
  crosshair: boolean;
  loupe: boolean;
  skipFullscreenGames: boolean;
  saveDir?: string | null;
  keepHistory: boolean;
  historyLimit: number;
  historyDays: number;
  feedClipboardHistory: boolean;
  uploadHost: ScreenshotUploadHost;
  uploadTtl: ScreenshotUploadTtl;
  customUploadUrl: string;
  customUploadField: string;
  beautify: BeautifyPrefs;
  migratedFromStandalone?: number | null;
  standaloneExePath?: string | null;
}

export interface ScreenshotSettingsPatch {
  enabled?: boolean;
  hotkey?: HotkeyBinding;
  afterSelect?: ScreenshotAfterSelect;
  copyConfirmation?: boolean;
  crosshair?: boolean;
  loupe?: boolean;
  skipFullscreenGames?: boolean;
  saveDir?: string;
  keepHistory?: boolean;
  historyLimit?: number;
  historyDays?: number;
  feedClipboardHistory?: boolean;
  uploadHost?: ScreenshotUploadHost;
  uploadTtl?: ScreenshotUploadTtl;
  customUploadUrl?: string;
  customUploadField?: string;
  beautify?: BeautifyPrefs;
  migratedFromStandalone?: number;
  standaloneExePath?: string;
}

export interface StartupRef {
  id: string;
  source: string;
  enabled: boolean;
}

export interface ImportPreview {
  presets: number;
  exclusions: number;
  learned: number;
  historyItems: number;
  hotkey?: HotkeyBinding | null;
}

export interface CompanionStatus {
  tool: ToolId;
  runningPids: number[];
  exePath?: string | null;
  autostart: StartupRef[];
  dataFound: boolean;
  preview: ImportPreview;
}

export interface HandoffOptions {
  importData: boolean;
  disableAutostart: boolean;
  stopRunning: boolean;
  importHistory: boolean;
}

export interface HandoffReport {
  tool: ToolId;
  importedPresets: number;
  importedExclusions: number;
  importedLearned: number;
  importedHistory: number;
  stoppedPids: number[];
  disabledAutostart: string[];
  warnings: string[];
  ok: boolean;
}

export interface LastWindowSummary {
  key: string;
  displayName: string;
  iconKey?: string | null;
  exeBasename: string;
}

export interface WindowSnapStatus {
  state: WindowSnapServiceState;
  enabled: boolean;
  helperReady: boolean;
  standalone: CompanionStatus;
  lastWindow?: LastWindowSummary | null;
  canUndo: boolean;
  error?: string | null;
}

export interface ScreenshotStatus {
  state: ScreenshotServiceState;
  enabled: boolean;
  helperReady: boolean;
  hotkeyActive: boolean;
  standalone: CompanionStatus;
  historyCount: number;
  sessionActive: boolean;
  error?: string | null;
}

export interface HistoryItem {
  name: string;
  path: string;
  createdMs: number;
  width: number;
  height: number;
  sizeBytes: number;
}

export interface ExportResult {
  path?: string | null;
  url?: string | null;
  copied: boolean;
}

export interface DecodedScreenshotPixels {
  width: number;
  height: number;
  stride: number;
  rgba: Uint8ClampedArray;
}

export const DEFAULT_HOTKEY_BINDING: HotkeyBinding = {
  vk: 0x24, // Home
  ctrl: false,
  alt: false,
  shift: false,
  win: false,
};

export const DEFAULT_BEAUTIFY_PREFS: BeautifyPrefs = {
  preset: 0,
  padding: 1,
  rounded: true,
  shadow: true,
};

export const DEFAULT_WINDOW_SNAP_SETTINGS: WindowSnapSettings = {
  enabled: false,
  rememberSizes: true,
  centerMagnet: true,
  gapPx: 0,
  elevatedWindows: true,
  snapOwnWindows: true,
  presets: {},
  learned: {},
  exclusions: {},
  migratedFromStandalone: null,
  standaloneExePath: null,
};

export const DEFAULT_SCREENSHOT_SETTINGS: ScreenshotSettings = {
  enabled: false,
  hotkey: { ...DEFAULT_HOTKEY_BINDING },
  afterSelect: 'copy',
  copyConfirmation: true,
  crosshair: true,
  loupe: false,
  skipFullscreenGames: false,
  saveDir: null,
  keepHistory: true,
  historyLimit: 500,
  historyDays: 30,
  feedClipboardHistory: true,
  uploadHost: 'litterbox',
  uploadTtl: '24h',
  customUploadUrl: '',
  customUploadField: '',
  beautify: { ...DEFAULT_BEAUTIFY_PREFS },
  migratedFromStandalone: null,
  standaloneExePath: null,
};

export const DEFAULT_HANDOFF_OPTIONS: HandoffOptions = {
  importData: true,
  disableAutostart: true,
  stopRunning: true,
  importHistory: true,
};

function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean(
      (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__,
    )
  );
}

/**
 * Decodes a 16-byte `PBSH` header + RGBA raw binary IPC packet (`D7`).
 */
export function decodePbshPixels(raw: ArrayBuffer | Uint8Array): DecodedScreenshotPixels {
  const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  if (bytes.byteLength < 16) {
    throw new Error('Пакет PBSH повреждён: слишком короткий заголовок');
  }
  if (
    bytes[0] !== 0x50 || // 'P'
    bytes[1] !== 0x42 || // 'B'
    bytes[2] !== 0x53 || // 'S'
    bytes[3] !== 0x48 // 'H'
  ) {
    throw new Error('Неверная сигнатура пакета PBSH');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(4, true);
  const height = view.getUint32(8, true);
  const stride = view.getUint32(12, true);
  const expectedBytes = stride * height;
  if (width === 0 || height === 0 || bytes.byteLength < 16 + expectedBytes) {
    throw new Error('Некорректные размеры кадра PBSH');
  }
  const rgba = new Uint8ClampedArray(bytes.buffer, bytes.byteOffset + 16, expectedBytes);
  return { width, height, stride, rgba };
}

// ======================= BROWSER MOCK STATE (PLAYWRIGHT / DEV) =======================

interface MockToolsStore {
  windowSnap: WindowSnapSettings;
  screenshots: ScreenshotSettings;
  snapStatus: WindowSnapStatus;
  shotStatus: ScreenshotStatus;
  history: HistoryItem[];
}

function createEmptyCompanionStatus(tool: ToolId): CompanionStatus {
  return {
    tool,
    runningPids: [],
    exePath: null,
    autostart: [],
    dataFound: false,
    preview: {
      presets: 0,
      exclusions: 0,
      learned: 0,
      historyItems: 0,
      hotkey: null,
    },
  };
}

function createInitialMockStore(): MockToolsStore {
  const now = Date.now();
  return {
    windowSnap: {
      ...DEFAULT_WINDOW_SNAP_SETTINGS,
      presets: {},
      learned: {},
      exclusions: {},
    },
    screenshots: {
      ...DEFAULT_SCREENSHOT_SETTINGS,
      hotkey: { ...DEFAULT_HOTKEY_BINDING },
      beautify: { ...DEFAULT_BEAUTIFY_PREFS },
    },
    snapStatus: {
      state: 'disabled',
      enabled: false,
      helperReady: true,
      standalone: createEmptyCompanionStatus('window_snap'),
      lastWindow: {
        key: 'exe:code.exe',
        displayName: 'Visual Studio Code',
        iconKey: null,
        exeBasename: 'code.exe',
      },
      canUndo: false,
      error: null,
    },
    shotStatus: {
      state: 'disabled',
      enabled: false,
      helperReady: true,
      hotkeyActive: false,
      standalone: createEmptyCompanionStatus('screenshots'),
      historyCount: 2,
      sessionActive: false,
      error: null,
    },
    history: [
      {
        name: '20261210-181200-100.png',
        path: 'C:\\Users\\Demo\\AppData\\Local\\PrismBar\\screenshots\\history\\20261210-181200-100.png',
        createdMs: now - 120_000,
        width: 1280,
        height: 720,
        sizeBytes: 148_200,
      },
      {
        name: '20261210-180400-042.png',
        path: 'C:\\Users\\Demo\\AppData\\Local\\PrismBar\\screenshots\\history\\20261210-180400-042.png',
        createdMs: now - 600_000,
        width: 800,
        height: 520,
        sizeBytes: 94_120,
      },
    ],
  };
}

let mockStore: MockToolsStore = createInitialMockStore();

export function __resetMockToolsState(): void {
  mockStore = createInitialMockStore();
}

export function __setMockToolsState(patch: Partial<MockToolsStore>): void {
  mockStore = { ...mockStore, ...patch };
}

function buildMockConfigResponse(): TestBarConfig {
  return {
    schemaVersion: 4,
    revision: Date.now(),
    barMode: 'dock',
    secondaryTaskbarMode: 'testbar',
    autostart: false,
    taskbarPins: [],
    spaces: [],
    personalPins: [],
    personalLinks: [],
    workFolders: [],
    workApps: [],
    studioPins: [],
    studioTools: [],
    gameLaunchers: [],
    gameCombos: [],
    customSpaces: [],
    pinnedClipboard: [],
    windowSnap: { ...mockStore.windowSnap },
    screenshots: { ...mockStore.screenshots },
  };
}

function createMockScreenshotPixels(width = 640, height = 400): DecodedScreenshotPixels {
  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const idx = (y * width + x) * 4;
      const border = x < 2 || y < 2 || x >= width - 2 || y >= height - 2;
      const grid = x % 40 === 0 || y % 40 === 0;
      rgba[idx] = border ? 217 : grid ? 38 : 22;
      rgba[idx + 1] = border ? 88 : grid ? 38 : 23;
      rgba[idx + 2] = border ? 38 : grid ? 48 : 30;
      rgba[idx + 3] = 255;
    }
  }
  return { width, height, stride: width * 4, rgba };
}

// ======================= TYPED IPC WRAPPERS (26 COMMANDS) =======================

export async function getCompanionStatus(tool: ToolId): Promise<CompanionStatus> {
  if (!isTauriRuntime()) {
    return tool === 'window_snap'
      ? { ...mockStore.snapStatus.standalone }
      : { ...mockStore.shotStatus.standalone };
  }
  return invoke<CompanionStatus>('get_companion_status', { tool });
}

export async function enableToolWithHandoff(
  tool: ToolId,
  opts: HandoffOptions = DEFAULT_HANDOFF_OPTIONS,
): Promise<HandoffReport> {
  if (!isTauriRuntime()) {
    if (tool === 'window_snap') {
      mockStore.windowSnap.enabled = true;
      mockStore.snapStatus.enabled = true;
      mockStore.snapStatus.state = 'active';
    } else {
      mockStore.screenshots.enabled = true;
      mockStore.shotStatus.enabled = true;
      mockStore.shotStatus.state = 'active';
      mockStore.shotStatus.hotkeyActive = true;
    }
    return {
      tool,
      importedPresets: 0,
      importedExclusions: 0,
      importedLearned: 0,
      importedHistory: 0,
      stoppedPids: [],
      disabledAutostart: [],
      warnings: [],
      ok: true,
    };
  }
  return invoke<HandoffReport>('enable_tool_with_handoff', { tool, opts });
}

export async function revertCompanionHandoff(tool: ToolId): Promise<HandoffReport> {
  if (!isTauriRuntime()) {
    return {
      tool,
      importedPresets: 0,
      importedExclusions: 0,
      importedLearned: 0,
      importedHistory: 0,
      stoppedPids: [],
      disabledAutostart: [],
      warnings: [],
      ok: true,
    };
  }
  return invoke<HandoffReport>('revert_companion_handoff', { tool });
}

export async function setWindowSnapSettings(
  patch: WindowSnapSettingsPatch,
): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    mockStore.windowSnap = {
      ...mockStore.windowSnap,
      ...patch,
      gapPx:
        patch.gapPx !== undefined
          ? Math.max(0, Math.min(40, Math.round(patch.gapPx)))
          : mockStore.windowSnap.gapPx,
    };
    mockStore.snapStatus.enabled = mockStore.windowSnap.enabled;
    mockStore.snapStatus.state = mockStore.windowSnap.enabled ? 'active' : 'disabled';
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('set_window_snap_settings', { patch });
}

export async function getWindowSnapStatus(): Promise<WindowSnapStatus> {
  if (!isTauriRuntime()) {
    return { ...mockStore.snapStatus };
  }
  return invoke<WindowSnapStatus>('get_window_snap_status');
}

export async function windowSnapSavePresetForLastWindow(): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    const last = mockStore.snapStatus.lastWindow;
    if (last) {
      mockStore.windowSnap.presets[last.key] = {
        displayName: last.displayName,
        xBp: 1500,
        yBp: 500,
        wBp: 7000,
        hBp: 9000,
        savedAt: Date.now(),
      };
    }
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_save_preset_for_last_window');
}

export async function windowSnapSavePresetForHwnd(hwnd: number): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    const key = mockStore.snapStatus.lastWindow?.key ?? `exe:hwnd-${hwnd}.exe`;
    const displayName = mockStore.snapStatus.lastWindow?.displayName ?? `Window ${hwnd}`;
    mockStore.windowSnap.presets[key] = {
      displayName,
      xBp: 1500,
      yBp: 500,
      wBp: 7000,
      hBp: 9000,
      savedAt: Date.now(),
    };
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_save_preset_for_hwnd', { hwnd });
}

export async function windowSnapDeletePreset(key: string): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    delete mockStore.windowSnap.presets[key];
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_delete_preset', { key });
}

export async function windowSnapSetExclusion(
  key: string,
  displayName: string,
  excluded: boolean,
): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    if (excluded) {
      mockStore.windowSnap.exclusions[key] = displayName || key;
    } else {
      delete mockStore.windowSnap.exclusions[key];
    }
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_set_exclusion', { key, displayName, excluded });
}

export async function windowSnapExcludeLastWindow(): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    const last = mockStore.snapStatus.lastWindow;
    if (last) {
      mockStore.windowSnap.exclusions[last.key] = last.displayName;
    }
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_exclude_last_window');
}

export async function windowSnapExcludeHwnd(hwnd: number): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    const key = mockStore.snapStatus.lastWindow?.key ?? `exe:hwnd-${hwnd}.exe`;
    const displayName = mockStore.snapStatus.lastWindow?.displayName ?? `Window ${hwnd}`;
    mockStore.windowSnap.exclusions[key] = displayName;
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_exclude_hwnd', { hwnd });
}

export async function windowSnapResetLearned(): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    mockStore.windowSnap.learned = {};
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('window_snap_reset_learned');
}

export async function windowSnapUndoLast(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.snapStatus.canUndo = false;
    return;
  }
  return invoke<void>('window_snap_undo_last');
}

export async function windowSnapCenterLastWindow(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.snapStatus.canUndo = true;
    return;
  }
  return invoke<void>('window_snap_center_last_window');
}

export async function setScreenshotSettings(
  patch: ScreenshotSettingsPatch,
): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    mockStore.screenshots = {
      ...mockStore.screenshots,
      ...patch,
      saveDir:
        patch.saveDir !== undefined
          ? patch.saveDir.trim() || null
          : mockStore.screenshots.saveDir,
      beautify: patch.beautify
        ? { ...mockStore.screenshots.beautify, ...patch.beautify }
        : mockStore.screenshots.beautify,
    };
    mockStore.shotStatus.enabled = mockStore.screenshots.enabled;
    mockStore.shotStatus.state = mockStore.screenshots.enabled ? 'active' : 'disabled';
    mockStore.shotStatus.hotkeyActive = mockStore.screenshots.enabled;
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('set_screenshot_settings', { patch });
}

export async function setScreenshotHotkey(binding: HotkeyBinding): Promise<TestBarConfig> {
  if (!isTauriRuntime()) {
    mockStore.screenshots.hotkey = { ...binding };
    return buildMockConfigResponse();
  }
  return invoke<TestBarConfig>('set_screenshot_hotkey', { binding });
}

export async function getScreenshotStatus(): Promise<ScreenshotStatus> {
  if (!isTauriRuntime()) {
    return { ...mockStore.shotStatus };
  }
  return invoke<ScreenshotStatus>('get_screenshot_status');
}

export async function screenshotCapture(mode: CaptureMode = 'region'): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return invoke<void>('screenshot_capture', { mode });
}

export async function getScreenshotPixels(sessionId: string): Promise<DecodedScreenshotPixels> {
  if (!isTauriRuntime()) {
    return createMockScreenshotPixels();
  }
  const buf = await invoke<ArrayBuffer>('get_screenshot_pixels', { sessionId });
  return decodePbshPixels(buf);
}

export async function screenshotExport(params: {
  sessionId: string;
  action: ScreenshotExportAction;
  width: number;
  height: number;
  rgba: Uint8Array | Uint8ClampedArray;
}): Promise<ExportResult> {
  if (!isTauriRuntime()) {
    return {
      path:
        params.action === 'save' || params.action === 'save_as'
          ? 'C:\\Users\\Demo\\Pictures\\Screenshots\\mock-shot.png'
          : null,
      url: params.action === 'upload' ? 'https://litter.catbox.moe/mock12.png' : null,
      copied: params.action === 'copy' || params.action === 'copy_close',
    };
  }
  const body =
    params.rgba instanceof Uint8Array
      ? params.rgba
      : new Uint8Array(params.rgba.buffer, params.rgba.byteOffset, params.rgba.byteLength);
  return invoke<ExportResult>('screenshot_export', body, {
    headers: {
      'x-session': params.sessionId,
      'x-action': params.action,
      'x-w': String(params.width),
      'x-h': String(params.height),
    },
  });
}

export async function screenshotOcr(sessionId: string): Promise<string> {
  if (!isTauriRuntime()) {
    return 'PrismBar Screenshots OCR (mock)';
  }
  return invoke<string>('screenshot_ocr', { sessionId });
}

export async function screenshotHistoryList(
  offset = 0,
  limit = 100,
): Promise<HistoryItem[]> {
  if (!isTauriRuntime()) {
    return mockStore.history.slice(offset, offset + limit);
  }
  return invoke<HistoryItem[]>('screenshot_history_list', { offset, limit });
}

export async function screenshotHistoryThumb(name: string): Promise<Uint8Array> {
  if (!isTauriRuntime()) {
    // Minimal 1x1 dark transparent PNG bytes for browser/Playwright mock mode
    return new Uint8Array([
      0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
      0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
      0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x18,
      0x18, 0x1e, 0xff, 0x00, 0x00, 0x01, 0x05, 0x00, 0x4f, 0x67, 0x91, 0x84, 0x61, 0x00, 0x00,
      0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]);
  }
  const buf = await invoke<ArrayBuffer>('screenshot_history_thumb', { name });
  return new Uint8Array(buf);
}

export async function screenshotHistoryAction(
  name: string,
  action: ScreenshotHistoryAction,
): Promise<void> {
  if (!isTauriRuntime()) {
    if (action === 'delete') {
      mockStore.history = mockStore.history.filter((item) => item.name !== name);
      mockStore.shotStatus.historyCount = mockStore.history.length;
    }
    return;
  }
  return invoke<void>('screenshot_history_action', { name, action });
}

export async function screenshotHistoryClear(): Promise<number> {
  if (!isTauriRuntime()) {
    const count = mockStore.history.length;
    mockStore.history = [];
    mockStore.shotStatus.historyCount = 0;
    return count;
  }
  return invoke<number>('screenshot_history_clear');
}

export async function openScreenshotGallery(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return invoke<void>('open_screenshot_gallery');
}

export async function closeScreenshotEditor(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return invoke<void>('close_screenshot_editor');
}

export async function screenshotEditorReady(sessionId?: string | null): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return invoke<void>('screenshot_editor_ready', { sessionId: sessionId ?? null });
}

export async function openSettingsSection(
  section: string,
  toggle?: boolean,
): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  return toggle !== undefined
    ? invoke<void>('open_settings_section', { section, toggle })
    : invoke<void>('open_settings_section', { section });
}
