import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ShellHostFrame } from '../ShellHostFrame';
import { StartSettingsOverlay } from '../start/StartSettingsOverlay';
import { formatIpcError } from '../../lib/flyoutLogic';
import {
  DEFAULT_THEME_PROFILE,
  applyThemeProfileToDocument,
  normalizeThemeProfile,
  shouldApplyThemeUpdate,
  type ThemeProfile,
} from '../../lib/theme';
import { detectPlatform, type AppPlatform } from '../../lib/platform';
import {
  checkForUpdates,
  consumePendingHandoff,
  exportConfigDialog,
  getAccessibilityStatus,
  getAppVersion,
  getHelperStatus,
  getPlatformInfo,
  getThemeProfile,
  hideShellWindow,
  importConfigDialog,
  installUpdate,
  ipc,
  isTauri,
  onEvent,
  openAccessibilitySettings,
  openNewExplorerWindow,
  openTaskManager,
  quitApp,
  reconnectElevatedHelper,
  refreshIndexes,
  restoreAllTrayApps,
  restoreTrayApp,
  saveExplorerSession,
  setAltTabSettings,
  setAppearanceSettings,
  setClipboardSettings,
  setExplorerRestoreTabs,
  setHotkeySettings,
  setMacSettings,
  setOsdSettings,
  setTaskbarWidgets,
  setTaskManagerSettings,
  settingsReadyAck,
  unignoreMediaApp,
  type ExplorerSessionPatch,
  type HelperStatusSnapshot,
  type PendingHandoff,
  type SecondaryTaskbarMode,
  type SettingsNavigateEvent,
  type TaskManagerSettingsPatch,
  type TestBarConfig,
  type UpdateCheckResult,
  type UpdateProgressEvent,
} from '../../lib/ipc';

function readInitialSectionFromLocation(): string | null {
  if (typeof window === 'undefined') return null;
  const raw = new URLSearchParams(window.location.search).get('section');
  const trimmed = raw?.trim() ?? '';
  return trimmed.length > 0 ? trimmed : null;
}

export const SettingsView: React.FC = () => {
  const [platform, setPlatform] = useState<AppPlatform>(() => detectPlatform());
  const [accessibilityTrusted, setAccessibilityTrusted] = useState<boolean | null>(null);
  const [config, setConfig] = useState<TestBarConfig | null>(null);
  const [themeProfile, setThemeProfile] = useState<ThemeProfile>(DEFAULT_THEME_PROFILE);
  const [helperStatus, setHelperStatus] = useState<HelperStatusSnapshot | null>(null);
  const [section, setSection] = useState<string | null>(() => readInitialSectionFromLocation());
  const [sectionNonce, setSectionNonce] = useState(0);
  const [appVersion, setAppVersion] = useState('4.0.0');
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);
  const [updateStatus, setUpdateStatus] = useState<
    'idle' | 'checking' | 'available' | 'up-to-date' | 'downloading' | 'installing' | 'error'
  >('idle');
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const toastTimerRef = useRef<number | null>(null);
  const themeRef = useRef<ThemeProfile | null>(null);
  const pendingAckNonceRef = useRef<number>(0);
  const navigatedByEventRef = useRef<boolean>(false);

  const showToast = useCallback((message: string) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast(message);
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 2600);
  }, []);

  const applyIncomingTheme = useCallback((next: ThemeProfile | null | undefined) => {
    if (!next) return;
    if (!shouldApplyThemeUpdate(themeRef.current, next)) return;
    const norm = normalizeThemeProfile(next);
    themeRef.current = norm;
    setThemeProfile(norm);
    applyThemeProfileToDocument(norm);
  }, []);

  const acknowledgePaint = useCallback((nonce: number) => {
    if (!isTauri()) return;
    pendingAckNonceRef.current = nonce;
    const sendAck = () => {
      if (pendingAckNonceRef.current === nonce) {
        void settingsReadyAck(nonce).catch(() => {});
      }
    };
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
      window.setTimeout(sendAck, 16);
      return;
    }
    requestAnimationFrame(() => {
      requestAnimationFrame(sendAck);
    });
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;

    const cfgPromise = ipc<TestBarConfig>('get_config')
      .then((cfg) => {
        if (active && cfg) setConfig(cfg);
      })
      .catch(() => {});

    const themePromise = getThemeProfile()
      .then((profile) => {
        if (active) applyIncomingTheme(profile);
      })
      .catch(() => {});

    void getAppVersion()
      .then((ver) => {
        if (active && ver) setAppVersion(ver);
      })
      .catch(() => {});

    void getHelperStatus()
      .then((st) => {
        if (active && st) setHelperStatus(st);
      })
      .catch(() => {});

    void getPlatformInfo()
      .then((info) => {
        if (!active || !info?.platform) return;
        const resolved: AppPlatform = info.platform === 'macos' ? 'macos' : 'windows';
        setPlatform(resolved);
        if (resolved === 'macos') {
          setAccessibilityTrusted(Boolean(info.accessibilityTrusted));
          void getAccessibilityStatus()
            .then((trusted) => {
              if (active) setAccessibilityTrusted(Boolean(trusted));
            })
            .catch(() => {});
        }
      })
      .catch(() => {});

    const handoffPromise = consumePendingHandoff('settings')
      .then((handoff) => {
        if (!active || !handoff || navigatedByEventRef.current) return;
        if (handoff.kind === 'open_settings_section') {
          setSection(handoff.section);
          setSectionNonce((n) => n + 1);
        } else if (handoff.kind === 'open_style_studio') {
          setSection('appearance');
          setSectionNonce((n) => n + 1);
        }
      })
      .catch(() => {});

    void Promise.allSettled([cfgPromise, themePromise, handoffPromise]).then(() => {
      if (active && !navigatedByEventRef.current) {
        acknowledgePaint(0);
      }
    });

    const subs = [
      onEvent<TestBarConfig>('config-updated', (next) => {
        if (active && next) setConfig(next);
      }),
      onEvent<ThemeProfile>('theme-updated', (next) => {
        if (active) applyIncomingTheme(next);
      }),
      onEvent<HelperStatusSnapshot>('helper-status-updated', (st) => {
        if (active && st) setHelperStatus(st);
      }),
      onEvent<{ trusted?: boolean }>('accessibility-status-updated', (ev) => {
        if (active && ev && typeof ev.trusted === 'boolean') {
          setAccessibilityTrusted(ev.trusted);
        }
      }),
      onEvent<SettingsNavigateEvent>('settings-navigate', (ev) => {
        if (!active || !ev) return;
        navigatedByEventRef.current = true;
        if (ev.section && ev.section.trim()) {
          setSection(ev.section.trim());
          setSectionNonce((n) => n + 1);
        }
        void consumePendingHandoff('settings').catch(() => {});
        void getHelperStatus()
          .then((st) => {
            if (active && st) setHelperStatus(st);
          })
          .catch(() => {});
        acknowledgePaint(ev.nonce);
      }),
      onEvent<PendingHandoff>('settings-section-open', (handoff) => {
        if (!active || !handoff) return;
        if (handoff.kind === 'open_settings_section') {
          setSection(handoff.section);
          setSectionNonce((n) => n + 1);
        }
      }),
      onEvent<UpdateProgressEvent>('update-progress', (ev) => {
        if (!active || !ev) return;
        setUpdateProgress(ev);
        if (ev.stage === 'installing') {
          setUpdateStatus('installing');
        } else if (ev.stage === 'downloading') {
          setUpdateStatus('downloading');
        }
      }),
    ];

    return () => {
      active = false;
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      subs.forEach((p) => p.then((u) => u()).catch(() => {}));
    };
  }, [applyIncomingTheme, acknowledgePaint]);

  const handleClose = useCallback(() => {
    if (!isTauri()) return;
    void hideShellWindow('settings').catch(() => {});
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        handleClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleClose]);

  const handleCheckForUpdates = useCallback(async () => {
    setUpdateStatus('checking');
    setUpdateError(null);
    try {
      const res = await checkForUpdates();
      setUpdateInfo(res);
      setUpdateStatus(res.available ? 'available' : 'up-to-date');
    } catch (err) {
      setUpdateError(formatIpcError(err));
      setUpdateStatus('error');
    }
  }, []);

  const handleInstallUpdate = useCallback(async () => {
    setUpdateStatus('downloading');
    setUpdateError(null);
    try {
      await installUpdate();
    } catch (err) {
      setUpdateError(formatIpcError(err));
      setUpdateStatus('error');
    }
  }, []);

  const handleReconnectHelper = useCallback(async () => {
    const st = await reconnectElevatedHelper();
    setHelperStatus(st);
    showToast(st.connected ? 'Помощник подключён' : 'Не удалось подключиться к помощнику');
  }, [showToast]);

  return (
    <ShellHostFrame
      label="settings"
      title="Настройки PrismBar"
      hideOnEscape={false}
      renderBody={(chrome) => (
        <div className="settings-window-host">
          <StartSettingsOverlay
            mode="window"
            windowChrome={chrome}
            open={true}
            platform={platform}
            accessibilityTrusted={accessibilityTrusted}
            helperStatus={helperStatus}
            onReconnectHelper={handleReconnectHelper}
            onOpenExplorer={() => {
              void openNewExplorerWindow().catch(() => {});
            }}
            onOpenTaskManager={() => {
              void openTaskManager().catch(() => {});
            }}
            onOpenAccessibilitySettings={openAccessibilitySettings}
            onSetMacSettings={async (params) => {
              const next = await setMacSettings(params);
              setConfig(next);
            }}
            onQuitApp={() => {
              quitApp().catch((err) => showToast(formatIpcError(err)));
            }}
            config={config}
            onConfigChange={setConfig}
            initialSection={section}
            initialSectionNonce={sectionNonce}
            themeProfile={themeProfile}
            onThemeProfileChange={applyIncomingTheme}
            onClose={handleClose}
            onSetBarMode={async (mode) => {
              if (!isTauri()) {
                setConfig((prev) => ({ ...(prev ?? ({} as TestBarConfig)), barMode: mode }));
                return;
              }
              const next = await ipc<TestBarConfig>('set_bar_mode', { mode });
              setConfig(next);
            }}
            onSetSecondaryMode={async (mode: SecondaryTaskbarMode) => {
              if (!isTauri()) {
                setConfig((prev) => ({
                  ...(prev ?? ({} as TestBarConfig)),
                  secondaryTaskbarMode: mode,
                }));
                return;
              }
              const next = await ipc<TestBarConfig>('set_secondary_taskbar_mode', { mode });
              setConfig(next);
            }}
            onSetAutostart={async (enable) => {
              if (!isTauri()) {
                setConfig((prev) => ({ ...(prev ?? ({} as TestBarConfig)), autostart: enable }));
                return;
              }
              const next = await ipc<TestBarConfig>('set_autostart', { enable });
              setConfig(next);
            }}
            onSetHotkeys={async (patch) => {
              if (!isTauri()) {
                setConfig((prev) => ({
                  ...(prev ?? ({} as TestBarConfig)),
                  hotkeys: {
                    winStart: true,
                    winX: true,
                    winE: true,
                    ctrlShiftEsc: true,
                    altTab: true,
                    winV: true,
                    ...(prev?.hotkeys ?? {}),
                    ...patch,
                  },
                }));
                return;
              }
              const next = await setHotkeySettings(patch);
              setConfig(next);
            }}
            onSetExplorerRestoreTabs={async (enabled) => {
              await setExplorerRestoreTabs(enabled);
              if (isTauri()) {
                const fresh = await ipc<TestBarConfig>('get_config').catch(() => null);
                if (fresh) setConfig(fresh);
              }
            }}
            onSaveExplorerSession={async (patch: ExplorerSessionPatch) => {
              const next = await saveExplorerSession(patch);
              setConfig(next);
            }}
            onSetTaskManagerSettings={async (patch: TaskManagerSettingsPatch) => {
              const next = await setTaskManagerSettings(patch);
              setConfig(next);
            }}
            onUnignoreMediaApp={async (appId) => {
              await unignoreMediaApp(appId);
              if (isTauri()) {
                const fresh = await ipc<TestBarConfig>('get_config').catch(() => null);
                if (fresh) setConfig(fresh);
              }
              showToast('Источник медиа возвращён');
            }}
            onSetAltTabSettings={async (patch) => {
              const next = await setAltTabSettings(patch);
              setConfig(next);
            }}
            onSetOsdSettings={async (patch) => {
              const next = await setOsdSettings(patch);
              setConfig(next);
            }}
            onSetClipboardSettings={async (patch) => {
              const next = await setClipboardSettings(patch);
              setConfig(next);
            }}
            onSetAppearance={async (params) => {
              if (!isTauri()) {
                setConfig((prev) => ({ ...(prev ?? ({} as TestBarConfig)), ...params }));
                return;
              }
              const next = await setAppearanceSettings(params);
              setConfig(next);
            }}
            onSetTaskbarWidgets={async (params) => {
              if (!isTauri()) {
                setConfig((prev) => ({
                  ...(prev ?? ({} as TestBarConfig)),
                  taskbarWidgets: {
                    showWeather: false,
                    showBatteries: false,
                    showTelemetry: false,
                    ...(prev?.taskbarWidgets ?? {}),
                    ...params,
                  } as TestBarConfig['taskbarWidgets'],
                }));
                return;
              }
              const next = await setTaskbarWidgets(params);
              setConfig(next);
            }}
            onRefreshIndexes={async () => {
              await refreshIndexes();
              showToast('Индекс программ обновлён');
            }}
            onRestoreTrayApp={async (key) => {
              const next = await restoreTrayApp(key);
              setConfig(next);
              showToast('Значок возвращён в трей');
            }}
            onRestoreAllTrayApps={async () => {
              const next = await restoreAllTrayApps();
              setConfig(next);
              showToast('Все значки трея возвращены');
            }}
            onExportConfig={async () => {
              const path = await exportConfigDialog();
              if (path) showToast('Резервная копия сохранена');
            }}
            onImportConfig={async () => {
              const next = await importConfigDialog();
              if (next) {
                setConfig(next);
                showToast('Настройки восстановлены');
              }
            }}
            onRestoreWindowsAndExit={() => {
              ipc('restore_windows_taskbar_and_exit').catch((err) =>
                showToast(formatIpcError(err)),
              );
            }}
            appVersion={appVersion}
            updateInfo={updateInfo}
            updateStatus={updateStatus}
            updateProgress={updateProgress}
            updateError={updateError}
            onCheckForUpdates={handleCheckForUpdates}
            onInstallUpdate={handleInstallUpdate}
          />

          {toast && (
            <div className="settings-window-toast" role="status" aria-live="polite">
              {toast}
            </div>
          )}
        </div>
      )}
    />
  );
};
