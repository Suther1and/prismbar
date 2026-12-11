import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import '../../../styles/tools-settings.css';
import { formatIpcError } from '../../../lib/flyoutLogic';
import {
  getOpenWindows,
  ipc,
  isTauri,
  reconnectElevatedHelper,
  type AppWindowGroup,
  type TestBarConfig,
} from '../../../lib/ipc';
import {
  DEFAULT_BEAUTIFY_PREFS,
  DEFAULT_HOTKEY_BINDING,
  DEFAULT_SCREENSHOT_SETTINGS,
  DEFAULT_WINDOW_SNAP_SETTINGS,
  enableToolWithHandoff,
  getCompanionStatus,
  getScreenshotStatus,
  getWindowSnapStatus,
  openScreenshotGallery,
  revertCompanionHandoff,
  setScreenshotHotkey,
  setScreenshotSettings,
  setWindowSnapSettings,
  windowSnapCenterLastWindow,
  windowSnapDeletePreset,
  windowSnapResetLearned,
  windowSnapSavePresetForLastWindow,
  windowSnapSetExclusion,
  windowSnapUndoLast,
  type CompanionStatus,
  type HandoffOptions,
  type HandoffReport,
  type HotkeyBinding,
  type ScreenshotSettings,
  type ScreenshotSettingsPatch,
  type ScreenshotStatus,
  type ToolId,
  type WindowSnapSettings,
  type WindowSnapSettingsPatch,
  type WindowSnapStatus,
} from '../../../lib/toolsIpc';
import { shouldPromptCompanionHandoff } from '../../../lib/toolsSettingsLogic';
import { XIcon10 } from '../../Icons';
import { SegmentedControl, type SegmentedOption } from '../../SegmentedControl';
import { CompanionHandoffModal } from './CompanionHandoffModal';
import { ScreenshotSection } from './ScreenshotSection';
import { WindowSnapSection } from './WindowSnapSection';

export type ToolsSubSection = 'snap' | 'screenshots' | null;

type ToolsSubView = 'all' | 'snap' | 'screenshots';

export interface ToolsSettingsPanelProps {
  config: TestBarConfig | null;
  onConfigChange?: (next: TestBarConfig) => void;
  initialSubSection?: ToolsSubSection;
  initialSubSectionNonce?: number;
  lockedSubView?: 'snap' | 'screenshots' | null;
  openWindows?: AppWindowGroup[];
}

const SUBNAV_OPTIONS: readonly SegmentedOption<ToolsSubView>[] = [
  { value: 'all', label: 'Все' },
  { value: 'snap', label: 'Привязка окон' },
  { value: 'screenshots', label: 'Скриншоты' },
];

const MOCK_OPEN_WINDOWS: AppWindowGroup[] = [
  {
    key: 'exe:code.exe',
    name: 'Visual Studio Code',
    exePath: 'C:\\Users\\Demo\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
    isActive: true,
    windows: [],
  },
  {
    key: 'exe:chrome.exe',
    name: 'Google Chrome',
    exePath: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    isActive: false,
    windows: [],
  },
  {
    key: 'exe:telegram.exe',
    name: 'Telegram',
    exePath: 'C:\\Users\\Demo\\AppData\\Roaming\\Telegram Desktop\\Telegram.exe',
    isActive: false,
    windows: [],
  },
];

function mergeSnapSettings(raw: WindowSnapSettings | null | undefined): WindowSnapSettings {
  if (!raw) {
    return {
      ...DEFAULT_WINDOW_SNAP_SETTINGS,
      presets: {},
      learned: {},
      exclusions: {},
    };
  }
  return {
    ...DEFAULT_WINDOW_SNAP_SETTINGS,
    ...raw,
    presets: raw.presets ?? {},
    learned: raw.learned ?? {},
    exclusions: raw.exclusions ?? {},
  };
}

function mergeScreenshotSettings(raw: ScreenshotSettings | null | undefined): ScreenshotSettings {
  if (!raw) {
    return {
      ...DEFAULT_SCREENSHOT_SETTINGS,
      hotkey: { ...DEFAULT_HOTKEY_BINDING },
      beautify: { ...DEFAULT_BEAUTIFY_PREFS },
    };
  }
  return {
    ...DEFAULT_SCREENSHOT_SETTINGS,
    ...raw,
    hotkey: raw.hotkey ? { ...DEFAULT_HOTKEY_BINDING, ...raw.hotkey } : { ...DEFAULT_HOTKEY_BINDING },
    beautify: raw.beautify
      ? { ...DEFAULT_BEAUTIFY_PREFS, ...raw.beautify }
      : { ...DEFAULT_BEAUTIFY_PREFS },
  };
}

function formatHandoffSummary(report: HandoffReport): string {
  const parts: string[] = [];
  if (report.importedPresets > 0) parts.push(`вариантов: ${report.importedPresets}`);
  if (report.importedExclusions > 0) parts.push(`исключений: ${report.importedExclusions}`);
  if (report.importedLearned > 0) parts.push(`размеров: ${report.importedLearned}`);
  if (report.importedHistory > 0) parts.push(`снимков: ${report.importedHistory}`);
  if (report.stoppedPids.length > 0) parts.push(`остановлено процессов: ${report.stoppedPids.length}`);
  if (report.disabledAutostart.length > 0) {
    parts.push(`отключён автозапуск (${report.disabledAutostart.length})`);
  }
  const base =
    parts.length > 0
      ? `Перенос завершён (${parts.join(', ')})`
      : 'Модуль включён';
  if (report.warnings.length > 0) {
    return `${base}. Предупреждения: ${report.warnings.join('; ')}`;
  }
  return base;
}

export const ToolsSettingsPanel: React.FC<ToolsSettingsPanelProps> = ({
  config,
  onConfigChange,
  initialSubSection = null,
  initialSubSectionNonce = 0,
  lockedSubView = null,
  openWindows: openWindowsProp,
}) => {
  const [activeView, setActiveView] = useState<ToolsSubView>(
    lockedSubView ?? initialSubSection ?? 'all',
  );
  const [localConfig, setLocalConfig] = useState<TestBarConfig | null>(null);
  const [snapStatus, setSnapStatus] = useState<WindowSnapStatus | null>(null);
  const [shotStatus, setShotStatus] = useState<ScreenshotStatus | null>(null);
  const [snapCompanion, setSnapCompanion] = useState<CompanionStatus | null>(null);
  const [shotCompanion, setShotCompanion] = useState<CompanionStatus | null>(null);
  const [fetchedWindows, setFetchedWindows] = useState<AppWindowGroup[]>([]);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'info' | 'error'; text: string } | null>(null);

  const [handoffModal, setHandoffModal] = useState<{
    open: boolean;
    tool: ToolId | null;
    status: CompanionStatus | null;
    error: string | null;
  }>({
    open: false,
    tool: null,
    status: null,
    error: null,
  });

  const mountedRef = useRef(true);
  const refreshTimerRef = useRef<number | null>(null);
  const refreshInFlightRef = useRef(false);
  const refreshPendingRef = useRef(false);
  const mutationQueueRef = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (refreshTimerRef.current !== null) {
        window.clearTimeout(refreshTimerRef.current);
        refreshTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    setActiveView(lockedSubView ?? initialSubSection ?? 'all');
  }, [lockedSubView, initialSubSection, initialSubSectionNonce]);

  useEffect(() => {
    if (config) {
      setLocalConfig(null);
    }
  }, [config]);

  const effectiveConfig = localConfig ?? config;

  const snapSettings = useMemo(
    () => mergeSnapSettings(effectiveConfig?.windowSnap),
    [effectiveConfig?.windowSnap],
  );
  const shotSettings = useMemo(
    () => mergeScreenshotSettings(effectiveConfig?.screenshots),
    [effectiveConfig?.screenshots],
  );

  const applyReturnedConfig = useCallback(
    (next: TestBarConfig) => {
      if (!mountedRef.current) return;
      setLocalConfig(next);
      onConfigChange?.(next);
    },
    [onConfigChange],
  );

  const refreshStatuses = useCallback(async () => {
    const [snapRes, shotRes, snapCompRes, shotCompRes] = await Promise.allSettled([
      getWindowSnapStatus(),
      getScreenshotStatus(),
      getCompanionStatus('window_snap'),
      getCompanionStatus('screenshots'),
    ]);
    if (!mountedRef.current) return;
    if (snapRes.status === 'fulfilled') setSnapStatus(snapRes.value);
    if (shotRes.status === 'fulfilled') setShotStatus(shotRes.value);
    if (snapCompRes.status === 'fulfilled') setSnapCompanion(snapCompRes.value);
    if (shotCompRes.status === 'fulfilled') setShotCompanion(shotCompRes.value);
  }, []);

  const refreshOpenWindows = useCallback(async () => {
    if (openWindowsProp) return;
    if (!isTauri()) {
      setFetchedWindows(MOCK_OPEN_WINDOWS);
      return;
    }
    try {
      const groups = await getOpenWindows();
      if (mountedRef.current) {
        setFetchedWindows(Array.isArray(groups) ? groups : []);
      }
    } catch {
      // Keep previous list on transient IPC error
    }
  }, [openWindowsProp]);

  const runCoalescedRefresh = useCallback(async () => {
    if (!mountedRef.current) return;
    if (refreshInFlightRef.current) {
      refreshPendingRef.current = true;
      return;
    }
    refreshInFlightRef.current = true;
    try {
      do {
        refreshPendingRef.current = false;
        await refreshStatuses();
      } while (refreshPendingRef.current && mountedRef.current);
    } finally {
      refreshInFlightRef.current = false;
    }
  }, [refreshStatuses]);

  const scheduleRefreshStatuses = useCallback(
    (delayMs = 120) => {
      if (!mountedRef.current) return;
      if (refreshTimerRef.current !== null) {
        window.clearTimeout(refreshTimerRef.current);
        refreshTimerRef.current = null;
      }
      if (delayMs <= 0) {
        void runCoalescedRefresh();
        return;
      }
      refreshTimerRef.current = window.setTimeout(() => {
        refreshTimerRef.current = null;
        void runCoalescedRefresh();
      }, delayMs);
    },
    [runCoalescedRefresh],
  );

  useEffect(() => {
    void runCoalescedRefresh();
    void refreshOpenWindows();
  }, [runCoalescedRefresh, refreshOpenWindows]);

  const runBusy = useCallback(
    (
      key: string,
      fn: () => Promise<void>,
      opts?: { refreshAfter?: boolean; refreshDelayMs?: number },
    ): Promise<boolean> => {
      const exec = async (): Promise<boolean> => {
        if (!mountedRef.current) return false;
        setBusyKey(key);
        setNotice(null);
        let ok = false;
        try {
          await fn();
          ok = true;
        } catch (err) {
          if (mountedRef.current) {
            setNotice({ tone: 'error', text: formatIpcError(err) });
          }
        } finally {
          if (mountedRef.current) {
            setBusyKey((prev) => (prev === key ? null : prev));
          }
        }
        if (ok && opts?.refreshAfter && mountedRef.current) {
          scheduleRefreshStatuses(opts.refreshDelayMs ?? 120);
        }
        return ok;
      };
      const chained = mutationQueueRef.current.then(exec, exec);
      mutationQueueRef.current = chained.then(
        () => undefined,
        () => undefined,
      );
      return chained;
    },
    [scheduleRefreshStatuses],
  );

  const syncFreshConfigAfterHandoff = useCallback(
    async (tool: ToolId, enabled: boolean, migratedTs: number | null) => {
      if (isTauri()) {
        try {
          const fresh = await ipc<TestBarConfig>('get_config');
          applyReturnedConfig(fresh);
          return;
        } catch {
          // Fall back to local patch if get_config fails
        }
      }
      if (tool === 'window_snap') {
        const updated = await setWindowSnapSettings({
          enabled,
          migratedFromStandalone: migratedTs ?? 0,
        });
        applyReturnedConfig(updated);
      } else {
        const updated = await setScreenshotSettings({
          enabled,
          migratedFromStandalone: migratedTs ?? 0,
        });
        applyReturnedConfig(updated);
      }
    },
    [applyReturnedConfig],
  );

  const openHandoffFor = useCallback(
    async (tool: ToolId) => {
      let fresh: CompanionStatus | null = null;
      try {
        fresh = await getCompanionStatus(tool);
      } catch {
        fresh =
          tool === 'window_snap'
            ? snapCompanion ?? snapStatus?.standalone ?? null
            : shotCompanion ?? shotStatus?.standalone ?? null;
      }
      if (!mountedRef.current || !fresh) return;
      if (tool === 'window_snap') setSnapCompanion(fresh);
      else setShotCompanion(fresh);
      setHandoffModal({ open: true, tool, status: fresh, error: null });
    },
    [snapCompanion, snapStatus, shotCompanion, shotStatus],
  );

  const handleToggleTool = useCallback(
    async (tool: ToolId, nextEnabled: boolean) => {
      const key = tool === 'window_snap' ? 'snap:enabled' : 'shot:enabled';
      let didToggle = false;
      const ok = await runBusy(key, async () => {
        if (nextEnabled) {
          let freshCompanion: CompanionStatus | null = null;
          try {
            freshCompanion = await getCompanionStatus(tool);
          } catch {
            freshCompanion =
              tool === 'window_snap'
                ? snapCompanion ?? snapStatus?.standalone ?? null
                : shotCompanion ?? shotStatus?.standalone ?? null;
          }
          if (mountedRef.current && freshCompanion) {
            if (tool === 'window_snap') setSnapCompanion(freshCompanion);
            else setShotCompanion(freshCompanion);
          }
          if (shouldPromptCompanionHandoff(freshCompanion)) {
            if (mountedRef.current && freshCompanion) {
              setHandoffModal({ open: true, tool, status: freshCompanion, error: null });
            }
            return;
          }
        }

        const updated =
          tool === 'window_snap'
            ? await setWindowSnapSettings({ enabled: nextEnabled })
            : await setScreenshotSettings({ enabled: nextEnabled });
        applyReturnedConfig(updated);
        didToggle = true;
      });
      if (ok && didToggle && mountedRef.current) {
        scheduleRefreshStatuses(0);
      }
    },
    [
      runBusy,
      snapCompanion,
      snapStatus,
      shotCompanion,
      shotStatus,
      applyReturnedConfig,
      scheduleRefreshStatuses,
    ],
  );

  const handleConfirmHandoff = useCallback(
    async (opts: HandoffOptions) => {
      const tool = handoffModal.tool;
      if (!tool) return;
      const key = `handoff:${tool}`;
      const exec = async () => {
        if (!mountedRef.current) return;
        setBusyKey(key);
        setHandoffModal((prev) => ({ ...prev, error: null }));
        let ok = false;
        try {
          const report = await enableToolWithHandoff(tool, opts);
          await syncFreshConfigAfterHandoff(tool, true, Date.now());
          if (mountedRef.current) {
            setHandoffModal((prev) => ({ ...prev, open: false, error: null }));
            setNotice({ tone: 'info', text: formatHandoffSummary(report) });
          }
          ok = true;
        } catch (err) {
          if (mountedRef.current) {
            setHandoffModal((prev) => ({ ...prev, error: formatIpcError(err) }));
          }
        } finally {
          if (mountedRef.current) {
            setBusyKey((prev) => (prev === key ? null : prev));
          }
        }
        if (ok && mountedRef.current) {
          scheduleRefreshStatuses(0);
        }
      };
      const chained = mutationQueueRef.current.then(exec, exec);
      mutationQueueRef.current = chained.then(
        () => undefined,
        () => undefined,
      );
      await chained;
    },
    [handoffModal.tool, syncFreshConfigAfterHandoff, scheduleRefreshStatuses],
  );

  const handleRevertHandoff = useCallback(
    async (tool: ToolId) => {
      await runBusy(
        `revert:${tool}`,
        async () => {
          const report = await revertCompanionHandoff(tool);
          await syncFreshConfigAfterHandoff(tool, false, null);
          if (mountedRef.current) {
            const appName = tool === 'window_snap' ? 'WinDropper' : 'Screenshotter';
            const text =
              report.warnings.length > 0
                ? `${appName} восстановлен (${report.warnings.join('; ')})`
                : `Отдельное приложение ${appName} возвращено`;
            setNotice({ tone: 'info', text });
          }
        },
        { refreshAfter: true, refreshDelayMs: 0 },
      );
    },
    [runBusy, syncFreshConfigAfterHandoff],
  );

  const handleSnapPatch = useCallback(
    (patch: WindowSnapSettingsPatch, key = 'snap:patch'): Promise<boolean> =>
      runBusy(
        key,
        async () => {
          const updated = await setWindowSnapSettings(patch);
          applyReturnedConfig(updated);
        },
        { refreshAfter: true },
      ),
    [runBusy, applyReturnedConfig],
  );

  const handleShotPatch = useCallback(
    (patch: ScreenshotSettingsPatch, key = 'shot:patch'): Promise<boolean> =>
      runBusy(
        key,
        async () => {
          const updated = await setScreenshotSettings(patch);
          applyReturnedConfig(updated);
        },
        { refreshAfter: true },
      ),
    [runBusy, applyReturnedConfig],
  );

  const handleSetHotkey = useCallback(
    (binding: HotkeyBinding): Promise<void> => {
      const key = 'shot:hotkey';
      const exec = async () => {
        if (!mountedRef.current) return;
        setBusyKey(key);
        setHotkeyError(null);
        let ok = false;
        try {
          const updated = await setScreenshotHotkey(binding);
          applyReturnedConfig(updated);
          ok = true;
        } catch (err) {
          const msg = formatIpcError(err);
          if (mountedRef.current) {
            setHotkeyError(msg);
          }
          throw err;
        } finally {
          if (mountedRef.current) {
            setBusyKey((prev) => (prev === key ? null : prev));
          }
        }
        if (ok && mountedRef.current) {
          scheduleRefreshStatuses(0);
        }
      };
      const chained = mutationQueueRef.current.then(exec, exec);
      mutationQueueRef.current = chained.then(
        () => undefined,
        () => undefined,
      );
      return chained;
    },
    [applyReturnedConfig, scheduleRefreshStatuses],
  );

  const handleReconnectHelper = useCallback(async () => {
    await runBusy(
      'snap:reconnectHelper',
      async () => {
        if (isTauri()) {
          await reconnectElevatedHelper();
        }
      },
      { refreshAfter: true, refreshDelayMs: 0 },
    );
  }, [runBusy]);

  const handlePickSaveDir = useCallback(async (): Promise<string | null> => {
    if (!isTauri()) {
      return '__INLINE_EDIT__';
    }
    try {
      return await ipc<string | null>('pick_folder');
    } catch (err) {
      if (mountedRef.current) {
        setNotice({ tone: 'error', text: formatIpcError(err) });
      }
      return null;
    }
  }, []);

  const effectiveOpenWindows = openWindowsProp ?? fetchedWindows;
  const resolvedView: ToolsSubView = lockedSubView ?? activeView;
  const showSnap = resolvedView === 'all' || resolvedView === 'snap';
  const showScreenshots = resolvedView === 'all' || resolvedView === 'screenshots';

  return (
    <div className="tools-settings-root" data-tools-subsection={resolvedView}>
      {!lockedSubView && (
        <div className="tools-subnav-bar">
          <SegmentedControl<ToolsSubView>
            options={SUBNAV_OPTIONS}
            value={activeView}
            ariaLabel="Раздел инструментов"
            compact
            className="tools-subnav-seg"
            onChange={setActiveView}
          />
        </div>
      )}

      {notice && (
        <div
          className={`tools-notice ${notice.tone === 'error' ? 'is-error' : 'is-info'}`}
          role={notice.tone === 'error' ? 'alert' : 'status'}
        >
          <span>{notice.text}</span>
          <button
            type="button"
            className="tools-notice-close"
            aria-label="Скрыть уведомление"
            onClick={() => setNotice(null)}
          >
            <XIcon10 />
          </button>
        </div>
      )}

      {showSnap && (
        <WindowSnapSection
          settings={snapSettings}
          status={snapStatus}
          companion={snapCompanion}
          openWindows={effectiveOpenWindows}
          busyKey={busyKey}
          highlighted={activeView === 'snap'}
          onToggleEnabled={(nextEnabled) => handleToggleTool('window_snap', nextEnabled)}
          onPatch={handleSnapPatch}
          onDeletePreset={(key) =>
            void runBusy(`snap:delPreset:${key}`, async () => {
              const updated = await windowSnapDeletePreset(key);
              applyReturnedConfig(updated);
            })
          }
          onSetExclusion={(key, displayName, excluded) =>
            void runBusy(`snap:excl:${key}`, async () => {
              const updated = await windowSnapSetExclusion(key, displayName, excluded);
              applyReturnedConfig(updated);
            })
          }
          onRefreshOpenWindows={refreshOpenWindows}
          onSaveLastWindow={() =>
            void runBusy(
              'snap:saveLast',
              async () => {
                const updated = await windowSnapSavePresetForLastWindow();
                applyReturnedConfig(updated);
              },
              { refreshAfter: true, refreshDelayMs: 0 },
            )
          }
          onCenterLastWindow={() =>
            void runBusy(
              'snap:centerLast',
              async () => {
                await windowSnapCenterLastWindow();
              },
              { refreshAfter: true, refreshDelayMs: 0 },
            )
          }
          onUndoLast={() =>
            void runBusy(
              'snap:undo',
              async () => {
                await windowSnapUndoLast();
              },
              { refreshAfter: true, refreshDelayMs: 0 },
            )
          }
          onResetLearned={() =>
            void runBusy('snap:resetLearned', async () => {
              const updated = await windowSnapResetLearned();
              applyReturnedConfig(updated);
            })
          }
          onReconnectHelper={handleReconnectHelper}
          onOpenHandoff={() => void openHandoffFor('window_snap')}
          onRevertHandoff={() => handleRevertHandoff('window_snap')}
        />
      )}

      {showScreenshots && (
        <ScreenshotSection
          settings={shotSettings}
          status={shotStatus}
          companion={shotCompanion}
          busyKey={busyKey}
          hotkeyError={hotkeyError}
          highlighted={activeView === 'screenshots'}
          onToggleEnabled={(nextEnabled) => handleToggleTool('screenshots', nextEnabled)}
          onPatch={handleShotPatch}
          onSetHotkey={handleSetHotkey}
          onOpenGallery={() =>
            void runBusy('shot:gallery', async () => {
              await openScreenshotGallery();
            })
          }
          onPickSaveDir={handlePickSaveDir}
          onOpenHandoff={() => void openHandoffFor('screenshots')}
          onRevertHandoff={() => handleRevertHandoff('screenshots')}
        />
      )}

      <CompanionHandoffModal
        open={handoffModal.open}
        tool={handoffModal.tool}
        status={handoffModal.status}
        busy={busyKey !== null && busyKey.startsWith('handoff:')}
        error={handoffModal.error}
        onConfirm={handleConfirmHandoff}
        onCancel={() => setHandoffModal((prev) => ({ ...prev, open: false, error: null }))}
      />
    </div>
  );
};
