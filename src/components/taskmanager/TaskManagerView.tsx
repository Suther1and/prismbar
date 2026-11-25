import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import '../../styles/shell-host.css';
import '../../styles/task-manager.css';
import {
  consumePendingHandoff,
  getHelperStatus,
  getShellWindowState,
  getUnifiedTelemetry,
  hideShellWindow,
  ipc,
  isTauri,
  minimizeShellWindow,
  onEvent,
  openNativeTaskManager,
  openStyleStudio,
  reconnectElevatedHelper,
  registerElevatedHelper,
  runElevatedHelperOnce,
  setShellWindowAlwaysOnTop,
  setTaskManagerSettings,
  startFramelessResize,
  toggleMaximizeShellWindow,
  unregisterElevatedHelper,
  type HelperStatusSnapshot,
  type PendingHandoff,
  type ResizeEdge,
  type ShellWindowState,
  type TaskManagerPollIntervalMs,
  type TaskManagerSection,
  type TaskManagerSettings,
  type TaskManagerSubsystem,
  type TestBarConfig,
  type UnifiedTelemetrySnapshot,
} from '../../lib/ipc';
import { formatIpcError } from '../../lib/flyoutLogic';
import { RESIZE_HANDLES } from '../../lib/shellHostLogic';
import {
  buildTelemetryStripCells,
  createMockHelperStatus,
  createMockUnifiedTelemetry,
  DEFAULT_TASK_MANAGER_SETTINGS,
  deriveHelperViewModel,
  filterTopProcesses,
  formatDiskThroughput,
  formatNetworkSpeedRu,
  formatPollIntervalLabel,
  formatRamPairRu,
  formatTempHonest,
  formatUptimeRu,
  normalizeTaskManagerSection,
  normalizeTaskManagerSettings,
  reduceTaskManagerHandoff,
  resolveTaskManagerShortcut,
  TASK_MANAGER_POLL_OPTIONS,
  TASK_MANAGER_SECTIONS,
  TASK_MANAGER_SUBSYSTEMS,
  type TaskManagerNavState,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon, PaletteIcon, SearchIcon } from '../Icons';

const HISTORY_CAPACITY = 60;

type MockHelperPreset = 'non_admin' | 'admin_scheduled' | 'admin_once' | 'version_mismatch';

function readBrowserPreviewParams(): {
  helperPreset: MockHelperPreset;
  section: TaskManagerSection;
  collapsed: boolean;
  openHelperPanel: boolean;
} {
  if (typeof window === 'undefined') {
    return {
      helperPreset: 'non_admin',
      section: 'processes',
      collapsed: false,
      openHelperPanel: false,
    };
  }
  const sp = new URLSearchParams(window.location.search);
  const rawHelper = sp.get('mockHelper');
  const helperPreset: MockHelperPreset =
    rawHelper === 'admin_scheduled' ||
    rawHelper === 'admin_once' ||
    rawHelper === 'version_mismatch'
      ? rawHelper
      : 'non_admin';
  const section = normalizeTaskManagerSection(sp.get('mockTab'));
  const collapsed = sp.get('mockCollapsed') === '1';
  const openHelperPanel = sp.get('mockHelperPanel') === '1';
  return { helperPreset, section, collapsed, openHelperPanel };
}

const SectionGlyph: React.FC<{ section: TaskManagerSection }> = ({ section }) => {
  switch (section) {
    case 'processes':
      return (
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      );
    case 'performance':
      return (
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
        </svg>
      );
    case 'startup':
      return (
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <path d="M12 2v10" strokeLinecap="round" />
          <path d="M18.4 6.6a9 9 0 1 1-12.77.04" strokeLinecap="round" />
        </svg>
      );
    case 'locks':
      return (
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <rect x="4" y="11" width="16" height="10" rx="2" />
          <path d="M8 11V7a4 4 0 0 1 8 0v4" />
        </svg>
      );
  }
};

const PinGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path
      d="M5.5 3H10.5L9.75 7.25L12 9.5V10.5H8.6V14L8 14.5L7.4 14V10.5H4V9.5L6.25 7.25L5.5 3Z"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinejoin="round"
    />
  </svg>
);

const MinimizeGlyph: React.FC = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M2 6.5H10" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
  </svg>
);

const MaximizeGlyph: React.FC<{ maximized: boolean }> = ({ maximized }) =>
  maximized ? (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="3.8" width="6" height="6" rx="1" stroke="currentColor" strokeWidth="1.3" />
      <path
        d="M4.2 3.8V2.8C4.2 2.47 4.47 2.2 4.8 2.2H9.2C9.53 2.2 9.8 2.47 9.8 2.8V7.2C9.8 7.53 9.53 7.8 9.2 7.8H8.2"
        stroke="currentColor"
        strokeWidth="1.3"
      />
    </svg>
  ) : (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="1.2" stroke="currentColor" strokeWidth="1.3" />
    </svg>
  );

const RailToggleGlyph: React.FC<{ collapsed: boolean }> = ({ collapsed }) => (
  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <rect x="2" y="2.5" width="12" height="11" rx="2" stroke="currentColor" strokeWidth="1.3" />
    <path d="M6 2.5V13.5" stroke="currentColor" strokeWidth="1.3" />
    {collapsed ? (
      <path d="M8.8 6.3L10.7 8L8.8 9.7" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" />
    ) : (
      <path d="M10.7 6.3L8.8 8L10.7 9.7" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" />
    )}
  </svg>
);

const ShieldGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path
      d="M8 2L13 4V8.1C13 11 10.9 13.1 8 14C5.1 13.1 3 11 3 8.1V4L8 2Z"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinejoin="round"
    />
  </svg>
);

export const TaskManagerView: React.FC = () => {
  const tauriEnv = isTauri();
  const previewDefaults = useMemo(() => readBrowserPreviewParams(), []);

  const [winState, setWinState] = useState<ShellWindowState>({
    label: 'task_manager',
    visible: true,
    maximized: false,
    alwaysOnTop: false,
    idleSuspended: false,
  });

  const [tmSettings, setTmSettings] = useState<TaskManagerSettings>({
    ...DEFAULT_TASK_MANAGER_SETTINGS,
    sidebarCollapsed: !tauriEnv ? previewDefaults.collapsed : false,
  });

  const [nav, setNav] = useState<TaskManagerNavState>({
    section: !tauriEnv ? previewDefaults.section : 'processes',
    subsystem: 'cpu',
    searchQuery: '',
    highlightedPid: null,
    lockTargetInput: '',
  });

  const [helperStatus, setHelperStatus] = useState<HelperStatusSnapshot>(() =>
    createMockHelperStatus(tauriEnv ? 'non_admin' : previewDefaults.helperPreset),
  );
  const [helperPanelOpen, setHelperPanelOpen] = useState<boolean>(
    !tauriEnv ? previewDefaults.openHelperPanel : false,
  );
  const [helperBusy, setHelperBusy] = useState(false);

  const [telemetry, setTelemetry] = useState<UnifiedTelemetrySnapshot | null>(() =>
    tauriEnv
      ? null
      : createMockUnifiedTelemetry(
          previewDefaults.helperPreset === 'admin_scheduled' ||
            previewDefaults.helperPreset === 'admin_once',
        ),
  );
  const [history, setHistory] = useState<UnifiedTelemetrySnapshot[]>(() => {
    if (tauriEnv) return [];
    const base = createMockUnifiedTelemetry(
      previewDefaults.helperPreset === 'admin_scheduled' ||
        previewDefaults.helperPreset === 'admin_once',
    );
    return Array.from({ length: 18 }, (_, i) => ({
      ...base,
      timestampMs: base.timestampMs - (18 - i) * 1000,
      cpuPct: Math.max(8, Math.min(92, base.cpuPct + Math.round(Math.sin(i * 0.55) * 9))),
      ramPct: Math.max(15, Math.min(95, base.ramPct + (i % 3 === 0 ? 1 : 0))),
      gpuPct: Math.max(5, Math.min(90, base.gpuPct + Math.round(Math.cos(i * 0.45) * 7))),
    }));
  });

  const [toast, setToast] = useState<string | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 2600);
  }, []);

  const pushTelemetrySample = useCallback((snap: UnifiedTelemetrySnapshot) => {
    setTelemetry(snap);
    setHistory((prev) => {
      const next = [...prev, snap];
      return next.length > HISTORY_CAPACITY ? next.slice(next.length - HISTORY_CAPACITY) : next;
    });
  }, []);

  const applyHandoff = useCallback((handoff: PendingHandoff | null | undefined) => {
    if (!handoff) return;
    setNav((prev) => reduceTaskManagerHandoff(prev, handoff));
  }, []);

  // Hydrate window state, config, Helper status, initial telemetry, and pending handoffs
  useEffect(() => {
    if (!tauriEnv) return;
    let active = true;

    const hydrate = () => {
      void getShellWindowState('task_manager')
        .then((next) => {
          if (active && next) setWinState(next);
        })
        .catch(() => {});
      void ipc<TestBarConfig>('get_config')
        .then((cfg) => {
          if (active && cfg?.taskManager) {
            setTmSettings(normalizeTaskManagerSettings(cfg.taskManager));
          }
        })
        .catch(() => {});
      void getHelperStatus()
        .then((st) => {
          if (active && st) setHelperStatus(st);
        })
        .catch(() => {});
      void consumePendingHandoff('task_manager')
        .then((handoff) => {
          if (active && handoff) applyHandoff(handoff);
        })
        .catch(() => {});
      void getUnifiedTelemetry(false)
        .then((snap) => {
          if (active && snap) pushTelemetrySample(snap);
        })
        .catch(() => {});
    };

    hydrate();

    const unlisteners: Array<() => void> = [];
    const sub = <T,>(ev: string, handler: (payload: T) => void) => {
      void onEvent<T>(ev, (payload) => {
        if (active) handler(payload);
      }).then((fn) => {
        if (!active) fn();
        else unlisteners.push(fn);
      });
    };

    sub<ShellWindowState>('shell-window-state', (payload) => {
      if (payload?.label === 'task_manager') setWinState(payload);
    });
    sub<{ label: string; visible: boolean }>('window-visibility', (payload) => {
      if (payload?.label === 'task_manager' && payload.visible) {
        void consumePendingHandoff('task_manager')
          .then((handoff) => {
            if (active && handoff) applyHandoff(handoff);
          })
          .catch(() => {});
      }
    });
    sub<TestBarConfig>('config-updated', (cfg) => {
      if (cfg?.taskManager) {
        setTmSettings(normalizeTaskManagerSettings(cfg.taskManager));
      }
    });
    sub<HelperStatusSnapshot>('helper-status-updated', (st) => {
      if (st) setHelperStatus(st);
    });
    sub<UnifiedTelemetrySnapshot>('tm-telemetry-tick', (snap) => {
      if (snap) pushTelemetrySample(snap);
    });
    sub<PendingHandoff>('tm-open-section', (handoff) => {
      applyHandoff(handoff);
      void consumePendingHandoff('task_manager').catch(() => {});
    });
    sub<PendingHandoff>('tm-focus-process', (handoff) => {
      applyHandoff(handoff);
      void consumePendingHandoff('task_manager').catch(() => {});
    });
    sub<PendingHandoff>('tm-inspect-lock', (handoff) => {
      applyHandoff(handoff);
      void consumePendingHandoff('task_manager').catch(() => {});
    });

    return () => {
      active = false;
      for (const fn of unlisteners) fn();
    };
  }, [applyHandoff, pushTelemetrySample, tauriEnv]);

  // Persist Task Manager behavioral settings atomically (`AD-4`)
  const updateTmSettings = useCallback(
    async (patch: Partial<TaskManagerSettings>) => {
      setTmSettings((prev) => normalizeTaskManagerSettings({ ...prev, ...patch }));
      if (!tauriEnv) return;
      try {
        const updated = await setTaskManagerSettings(patch);
        if (updated?.taskManager) {
          setTmSettings(normalizeTaskManagerSettings(updated.taskManager));
        }
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [showToast, tauriEnv],
  );

  // Window frame actions
  const handleHide = useCallback(() => {
    setHelperPanelOpen(false);
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, visible: false }));
      return;
    }
    void hideShellWindow('task_manager').catch(() => {});
  }, [tauriEnv]);

  const handleMinimize = useCallback(() => {
    if (!tauriEnv) return;
    void minimizeShellWindow('task_manager').catch(() => {});
  }, [tauriEnv]);

  const handleToggleMaximize = useCallback(async () => {
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, maximized: !prev.maximized }));
      return;
    }
    try {
      const next = await toggleMaximizeShellWindow('task_manager');
      setWinState(next);
    } catch {
      // keep previous state
    }
  }, [tauriEnv]);

  const handleToggleAlwaysOnTop = useCallback(async () => {
    const nextVal = !winState.alwaysOnTop;
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, alwaysOnTop: nextVal }));
      return;
    }
    try {
      const next = await setShellWindowAlwaysOnTop('task_manager', nextVal);
      setWinState(next);
    } catch (err) {
      showToast(formatIpcError(err));
    }
  }, [showToast, tauriEnv, winState.alwaysOnTop]);

  const handleResizeStart = useCallback(
    (edge: ResizeEdge, event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || winState.maximized) return;
      event.preventDefault();
      event.stopPropagation();
      if (tauriEnv) {
        void startFramelessResize('task_manager', edge).catch(() => {});
      }
    },
    [tauriEnv, winState.maximized],
  );

  const handleDragMouseDown = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || event.detail > 1 || winState.maximized) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('button, input, select, textarea, a, [data-no-drag="true"]')) {
        return;
      }
      if (tauriEnv) {
        try {
          void getCurrentWebviewWindow().startDragging().catch(() => {});
        } catch {
          // ignore outside Tauri window
        }
      }
    },
    [tauriEnv, winState.maximized],
  );

  const handleChromeDoubleClick = useCallback(
    (event: React.MouseEvent<HTMLElement>) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest('button, input, select, textarea, a, [data-no-drag="true"]')) {
        return;
      }
      void handleToggleMaximize();
    },
    [handleToggleMaximize],
  );

  // Keyboard shortcuts (`1–3`, `Ctrl+Tab`, `Ctrl+L`, `Ctrl+F`, cascading `Esc`)
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const el = event.target as HTMLElement | null;
      const isEditingInput = Boolean(
        el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable),
      );
      const action = resolveTaskManagerShortcut(
        {
          key: event.key,
          ctrlKey: event.ctrlKey,
          shiftKey: event.shiftKey,
          altKey: event.altKey,
          metaKey: event.metaKey,
          isEditingInput,
        },
        {
          activeSection: nav.section,
          searchQuery: nav.searchQuery,
          hasOpenPopover: helperPanelOpen,
        },
      );
      if (!action) return;
      event.preventDefault();
      switch (action.type) {
        case 'switch_section':
          setNav((prev) => ({ ...prev, section: action.section }));
          break;
        case 'focus_search':
          searchInputRef.current?.focus();
          searchInputRef.current?.select();
          break;
        case 'close_popover':
          setHelperPanelOpen(false);
          break;
        case 'clear_search':
          setNav((prev) => ({ ...prev, searchQuery: '' }));
          break;
        case 'hide_window':
          handleHide();
          break;
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleHide, helperPanelOpen, nav.searchQuery, nav.section]);

  // Helper management actions
  const runHelperAction = useCallback(
    async (
      kind: 'register' | 'once' | 'unregister' | 'reconnect',
      successMsg: string,
    ) => {
      if (helperBusy) return;
      setHelperBusy(true);
      try {
        if (!tauriEnv) {
          const mockNext =
            kind === 'register'
              ? createMockHelperStatus('admin_scheduled')
              : kind === 'once'
                ? createMockHelperStatus('admin_once')
                : kind === 'unregister'
                  ? createMockHelperStatus('non_admin')
                  : helperStatus;
          setHelperStatus(mockNext);
          setTelemetry(createMockUnifiedTelemetry(mockNext.connected && !mockNext.versionMismatch));
          showToast(successMsg);
          return;
        }
        const next =
          kind === 'register'
            ? await registerElevatedHelper()
            : kind === 'once'
              ? await runElevatedHelperOnce()
              : kind === 'unregister'
                ? await unregisterElevatedHelper()
                : await reconnectElevatedHelper();
        setHelperStatus(next);
        showToast(next.connected && !next.versionMismatch ? successMsg : next.lastError ?? successMsg);
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        setHelperBusy(false);
      }
    },
    [helperBusy, helperStatus, showToast, tauriEnv],
  );

  const helperVm = useMemo(() => deriveHelperViewModel(helperStatus), [helperStatus]);
  const stripCells = useMemo(
    () => buildTelemetryStripCells(telemetry, helperVm.elevatedReady),
    [telemetry, helperVm.elevatedReady],
  );
  const filteredProcesses = useMemo(
    () => filterTopProcesses(telemetry?.topProcesses ?? [], nav.searchQuery),
    [nav.searchQuery, telemetry?.topProcesses],
  );

  const activeSectionMeta = useMemo(
    () => TASK_MANAGER_SECTIONS.find((s) => s.id === nav.section) ?? TASK_MANAGER_SECTIONS[0],
    [nav.section],
  );

  // Rolling SVG series for Performance view
  const chartModel = useMemo(() => {
    const pts = history.length > 0 ? history : telemetry ? [telemetry] : [];
    const values = pts.map((item) => {
      switch (nav.subsystem) {
        case 'ram':
          return item.ramPct;
        case 'gpu':
          return item.gpuAvailable ? item.gpuPct : 0;
        case 'disk': {
          const mb = (item.diskReadBytesPerSec + item.diskWriteBytesPerSec) / (1024 * 1024);
          return Math.min(100, Math.round(mb));
        }
        case 'net': {
          const mbps = ((item.network.rxBytesPerSec + item.network.txBytesPerSec) * 8) / 1_000_000;
          return Math.min(100, Math.round(mbps * 2));
        }
        case 'cpu':
        default:
          return item.cpuPct;
      }
    });
    const safeVals = values.length >= 2 ? values : [values[0] ?? 0, values[0] ?? 0];
    const w = 600;
    const h = 160;
    const step = w / Math.max(1, safeVals.length - 1);
    const coords = safeVals.map((v, idx) => {
      const clamped = Math.max(0, Math.min(100, v));
      const x = idx * step;
      const y = h - (clamped / 100) * (h - 20) - 10;
      return `${x.toFixed(1)} ${y.toFixed(1)}`;
    });
    const linePath = `M ${coords.join(' L ')}`;
    const areaPath = `${linePath} L ${w} ${h} L 0 ${h} Z`;
    const currentLabel = (() => {
      if (!telemetry) return '—';
      switch (nav.subsystem) {
        case 'ram':
          return `${telemetry.ramPct}% · ${formatRamPairRu(telemetry.ramUsedGb, telemetry.ramTotalGb)}`;
        case 'gpu':
          return telemetry.gpuAvailable ? `${telemetry.gpuPct}%` : '—';
        case 'disk':
          return formatDiskThroughput(
            telemetry.diskReadBytesPerSec,
            telemetry.diskWriteBytesPerSec,
          );
        case 'net':
          return formatNetworkSpeedRu(
            telemetry.network.rxBytesPerSec,
            telemetry.network.txBytesPerSec,
            telemetry.network.online,
          );
        case 'cpu':
        default:
          return `${telemetry.cpuPct}%`;
      }
    })();
    return { linePath, areaPath, currentLabel };
  }, [history, nav.subsystem, telemetry]);

  const handleOpenNative = useCallback(() => {
    if (!tauriEnv) {
      showToast('Открытие штатного Диспетчера задач Windows');
      return;
    }
    void openNativeTaskManager().catch((err) => showToast(formatIpcError(err)));
  }, [showToast, tauriEnv]);

  const handlePollRateSelect = useCallback(
    (ms: TaskManagerPollIntervalMs) => {
      void updateTmSettings({ pollIntervalMs: ms });
    },
    [updateTmSettings],
  );

  const navBadgeFor = (section: TaskManagerSection): string => {
    if (section === 'processes') {
      return telemetry ? String(telemetry.totalProcessCount) : '—';
    }
    if (section === 'performance') {
      return telemetry ? `${telemetry.cpuPct}%` : '—';
    }
    if (section === 'locks') return 'Ctrl+L';
    return '—';
  };

  return (
    <div className="tm-root" data-shell-window="task_manager">
      {!winState.maximized &&
        RESIZE_HANDLES.map((handle) => (
          <div
            key={handle.edge}
            className="shell-resize-handle"
            data-edge={handle.edge}
            role="presentation"
            aria-label={handle.ariaLabel}
            onMouseDown={(event) => handleResizeStart(handle.edge, event)}
          />
        ))}

      <div
        className="tm-chassis"
        data-maximized={winState.maximized ? 'true' : 'false'}
        data-always-on-top={winState.alwaysOnTop ? 'true' : 'false'}
      >
        {/* LEFT COLLAPSIBLE RAIL (#121216) */}
        <aside
          className={`tm-sidebar${tmSettings.sidebarCollapsed ? ' is-collapsed' : ''}`}
          aria-label="Навигация Диспетчера задач"
        >
          <div
            className="tm-sidebar-brand"
            onMouseDown={handleDragMouseDown}
            onDoubleClick={handleChromeDoubleClick}
          >
            {!tmSettings.sidebarCollapsed && (
              <div className="tm-brand-left">
                <span className="tm-brand-mark" aria-hidden="true">
                  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                    <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
                  </svg>
                </span>
                <span className="tm-brand-name">Диспетчер задач</span>
              </div>
            )}
            <button
              type="button"
              className="tm-rail-toggle"
              title={tmSettings.sidebarCollapsed ? 'Развернуть панель' : 'Свернуть панель'}
              aria-label={tmSettings.sidebarCollapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'}
              onClick={() =>
                void updateTmSettings({ sidebarCollapsed: !tmSettings.sidebarCollapsed })
              }
            >
              <RailToggleGlyph collapsed={tmSettings.sidebarCollapsed} />
            </button>
          </div>

          <nav className="tm-sidebar-nav">
            {TASK_MANAGER_SECTIONS.map((sec) => {
              const active = nav.section === sec.id;
              return (
                <button
                  key={sec.id}
                  type="button"
                  className={`tm-nav-btn${active ? ' is-active' : ''}`}
                  aria-current={active ? 'page' : undefined}
                  title={tmSettings.sidebarCollapsed ? `${sec.label} (${sec.shortcut})` : undefined}
                  onClick={() => setNav((prev) => ({ ...prev, section: sec.id }))}
                >
                  <SectionGlyph section={sec.id} />
                  {!tmSettings.sidebarCollapsed && (
                    <>
                      <span className="tm-nav-label">{sec.label}</span>
                      <span className="tm-nav-count">{navBadgeFor(sec.id)}</span>
                    </>
                  )}
                </button>
              );
            })}
          </nav>

          <div className="tm-sidebar-footer">
            <button
              type="button"
              className={`tm-helper-card${helperPanelOpen ? ' is-open' : ''}`}
              aria-expanded={helperPanelOpen}
              title={tmSettings.sidebarCollapsed ? `${helperVm.sidebarTitle} — ${helperVm.sidebarSubtitle}` : undefined}
              onClick={() => setHelperPanelOpen((v) => !v)}
            >
              {tmSettings.sidebarCollapsed ? (
                <span className={`tm-dot is-${helperVm.roleTone}`} />
              ) : (
                <>
                  <div className="tm-helper-top">
                    <span className={`tm-dot is-${helperVm.roleTone}`} />
                    <span className="tm-helper-title">{helperVm.sidebarTitle}</span>
                  </div>
                  <span className="tm-helper-sub">{helperVm.sidebarSubtitle}</span>
                </>
              )}
            </button>

            {!tmSettings.sidebarCollapsed && (
              <button
                type="button"
                className="tm-btn"
                style={{ width: '100%' }}
                onClick={handleOpenNative}
              >
                Штатный Диспетчер Windows
              </button>
            )}
          </div>
        </aside>

        {/* RIGHT WORKSPACE */}
        <div className="tm-workspace">
          {/* SINGLE 46PX TOP HEADER BAR */}
          <header
            className="tm-topbar"
            onMouseDown={handleDragMouseDown}
            onDoubleClick={handleChromeDoubleClick}
          >
            <div className="tm-topbar-drag">
              <h1 className="tm-heading">{activeSectionMeta.heading}</h1>
              <button
                type="button"
                className={`tm-role-pill is-${helperVm.roleTone}`}
                title="Управление привилегированным помощником"
                onClick={() => setHelperPanelOpen((v) => !v)}
              >
                <ShieldGlyph />
                <span>{helperVm.roleLabel}</span>
              </button>
            </div>

            <div className="tm-search-wrap" data-no-drag="true">
              <SearchIcon className="ic14" />
              <input
                ref={searchInputRef}
                type="text"
                className="tm-search-input"
                value={nav.searchQuery}
                onChange={(e) => setNav((prev) => ({ ...prev, searchQuery: e.target.value }))}
                placeholder="Имя процесса или PID (Ctrl+F)..."
                aria-label="Поиск процессов"
              />
              {nav.searchQuery && (
                <button
                  type="button"
                  className="tm-search-clear"
                  aria-label="Очистить поиск"
                  onClick={() => setNav((prev) => ({ ...prev, searchQuery: '' }))}
                >
                  <CloseWindowIcon className="ic12" />
                </button>
              )}
            </div>

            <div className="tm-topbar-right" data-no-drag="true">
              <button
                type="button"
                className="shell-win-btn"
                title="Открыть Студию стиля"
                aria-label="Студия стиля"
                onClick={() => {
                  if (tauriEnv) void openStyleStudio('task_manager').catch(() => {});
                  else showToast('Открытие Студии стиля');
                }}
              >
                <PaletteIcon className="ic14" />
                <span className="tm-style-btn-label">Стиль</span>
              </button>

              <button
                type="button"
                className={`shell-win-btn${winState.alwaysOnTop ? ' is-active' : ''}`}
                aria-pressed={winState.alwaysOnTop}
                title="Поверх всех окон"
                aria-label="Поверх всех окон"
                onClick={() => void handleToggleAlwaysOnTop()}
              >
                <PinGlyph />
              </button>

              <span className="shell-win-divider" aria-hidden="true" />

              <button
                type="button"
                className="shell-win-btn"
                title="Свернуть"
                aria-label="Свернуть окно"
                onClick={handleMinimize}
              >
                <MinimizeGlyph />
              </button>

              <button
                type="button"
                className="shell-win-btn"
                title={winState.maximized ? 'Восстановить размер' : 'Развернуть'}
                aria-label={winState.maximized ? 'Восстановить размер' : 'Развернуть окно'}
                onClick={() => void handleToggleMaximize()}
              >
                <MaximizeGlyph maximized={winState.maximized} />
              </button>

              <button
                type="button"
                className="shell-win-btn is-close"
                title="Скрыть окно (Esc)"
                aria-label="Скрыть окно"
                onClick={handleHide}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            </div>
          </header>

          {/* VERSION MISMATCH BANNER */}
          {helperVm.bannerText && (
            <div className="tm-banner" role="alert">
              <span>{helperVm.bannerText}</span>
              <button
                type="button"
                className="tm-btn tm-btn-primary"
                disabled={helperBusy}
                onClick={() =>
                  void runHelperAction('register', 'Задача помощника обновлена и подключена')
                }
              >
                Обновить задачу помощника
              </button>
            </div>
          )}

          {/* MAIN WORKSPACE BODY WITH <70% SCRIM GUARD */}
          <main className="tm-body obs-scrim-surface">
            {/* FLAT 5-METRIC TONAL TELEMETRY STRIP (DESIGN.md) */}
            <div className="tm-telemetry-strip" role="region" aria-label="Сводка телеметрии">
              {stripCells.map((cell) => {
                const isSelected = nav.section === 'performance' && nav.subsystem === cell.subsystem;
                return (
                  <button
                    key={cell.subsystem}
                    type="button"
                    className={`tm-tel-cell tone-${cell.tone}${isSelected ? ' is-selected' : ''}`}
                    onClick={() =>
                      setNav((prev) => ({
                        ...prev,
                        section: 'performance',
                        subsystem: cell.subsystem,
                      }))
                    }
                  >
                    <span className="tm-tel-label">{cell.label}</span>
                    <span className="tm-tel-val">{cell.value}</span>
                  </button>
                );
              })}
            </div>

            {/* VIEW 1: PROCESSES */}
            {nav.section === 'processes' && (
              <>
                <div className="tm-subbar">
                  <div className="tm-subbar-meta">
                    <span className="tm-mono">
                      Процессы: {telemetry ? telemetry.totalProcessCount : '—'}
                    </span>
                    <span aria-hidden="true">·</span>
                    <span className="tm-mono">{formatPollIntervalLabel(tmSettings.pollIntervalMs)}</span>
                    {!helperVm.elevatedReady && (
                      <>
                        <span aria-hidden="true">·</span>
                        <span>Обычный режим (сеть по процессам: —)</span>
                      </>
                    )}
                  </div>

                  <div className="tm-seg" role="group" aria-label="Частота опроса">
                    {TASK_MANAGER_POLL_OPTIONS.map((opt) => (
                      <button
                        key={opt.ms}
                        type="button"
                        className={`tm-seg-btn${tmSettings.pollIntervalMs === opt.ms ? ' is-active' : ''}`}
                        onClick={() => handlePollRateSelect(opt.ms)}
                      >
                        {opt.shortLabel}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="tm-scroll">
                  <div className="tm-proc-head">
                    <span>Имя процесса</span>
                    <span>PID</span>
                    <span>ЦП %</span>
                    <span>ОЗУ</span>
                    <span className="tm-col-gpu">ГП / VRAM</span>
                    <span className="tm-col-net">Сеть</span>
                  </div>

                  {filteredProcesses.length === 0 ? (
                    <div className="tm-empty">
                      <span>
                        {nav.searchQuery.trim()
                          ? 'По запросу процессы не найдены'
                          : 'Сбор активных процессов…'}
                      </span>
                      {nav.searchQuery.trim() && (
                        <button
                          type="button"
                          className="tm-btn"
                          onClick={() => setNav((prev) => ({ ...prev, searchQuery: '' }))}
                        >
                          Сбросить поиск
                        </button>
                      )}
                    </div>
                  ) : (
                    filteredProcesses.map((proc) => {
                      const isSel =
                        nav.highlightedPid !== null &&
                        (proc.pid === nav.highlightedPid || proc.pids.includes(nav.highlightedPid));
                      const gpuCell = proc.usesGpu
                        ? proc.vramGb > 0
                          ? `${proc.vramGb.toFixed(1)} ГБ`
                          : 'Активен'
                        : '—';
                      return (
                        <div
                          key={`${proc.name}-${proc.pid}`}
                          className={`tm-proc-row${isSel ? ' is-selected' : ''}`}
                          onClick={() =>
                            setNav((prev) => ({ ...prev, highlightedPid: proc.pid }))
                          }
                        >
                          <div className="tm-proc-name-cell">
                            <span className="tm-proc-title">{proc.name}</span>
                            {proc.pids.length > 1 && (
                              <span className="tm-proc-count-badge">{proc.pids.length}</span>
                            )}
                          </div>
                          <span className="tm-num">{proc.pid}</span>
                          <span className={`tm-num${proc.cpuPct >= 10 ? ' is-hot' : ''}`}>
                            {proc.cpuPct}%
                          </span>
                          <span className="tm-num">{proc.memGb.toFixed(1)} ГБ</span>
                          <span className="tm-num tm-col-gpu">{gpuCell}</span>
                          <span className="tm-num tm-col-net">—</span>
                        </div>
                      );
                    })
                  )}
                </div>
              </>
            )}

            {/* VIEW 2: PERFORMANCE */}
            {nav.section === 'performance' && (
              <div className="tm-scroll">
                <div className="tm-stack">
                  <div className="tm-card-head">
                    <div className="tm-seg" role="tablist" aria-label="Подсистемы">
                      {TASK_MANAGER_SUBSYSTEMS.map((sub) => (
                        <button
                          key={sub.id}
                          type="button"
                          role="tab"
                          aria-selected={nav.subsystem === sub.id}
                          className={`tm-seg-btn${nav.subsystem === sub.id ? ' is-active' : ''}`}
                          onClick={() => setNav((prev) => ({ ...prev, subsystem: sub.id }))}
                        >
                          {sub.label}
                        </button>
                      ))}
                    </div>

                    <span className="tm-mono tm-card-sub">
                      {telemetry
                        ? `${telemetry.cpuName} · ${telemetry.cpuCores} потоков${
                            telemetry.cpuFreqGhz ? ` · ${telemetry.cpuFreqGhz.toFixed(2)} ГГц` : ''
                          } · Аптайм ${formatUptimeRu(telemetry.uptimeSecs)}`
                        : 'Ожидание телеметрии…'}
                    </span>
                  </div>

                  <div className="tm-card">
                    <div className="tm-card-head">
                      <span className="tm-card-title">
                        Динамика:{' '}
                        {TASK_MANAGER_SUBSYSTEMS.find((s) => s.id === nav.subsystem)?.label ?? 'ЦП'}
                      </span>
                      <span
                        className="tm-mono"
                        style={{ color: 'var(--accent)', fontWeight: 600, fontSize: 13 }}
                      >
                        {chartModel.currentLabel}
                      </span>
                    </div>

                    <div className="tm-chart-box">
                      <svg
                        width="100%"
                        height="100%"
                        viewBox="0 0 600 160"
                        preserveAspectRatio="none"
                        aria-label="График нагрузки подсистемы"
                      >
                        <defs>
                          <linearGradient id="tmPerfFill" x1="0" y1="0" x2="0" y2="1">
                            <stop offset="0%" stopColor="var(--accent, #d95826)" stopOpacity="0.26" />
                            <stop offset="100%" stopColor="var(--accent, #d95826)" stopOpacity="0" />
                          </linearGradient>
                        </defs>
                        <line x1="0" y1="40" x2="600" y2="40" stroke="rgba(244,244,246,0.06)" />
                        <line x1="0" y1="80" x2="600" y2="80" stroke="rgba(244,244,246,0.06)" />
                        <line x1="0" y1="120" x2="600" y2="120" stroke="rgba(244,244,246,0.06)" />
                        <path d={chartModel.areaPath} fill="url(#tmPerfFill)" />
                        <path
                          d={chartModel.linePath}
                          fill="none"
                          stroke="var(--accent, #d95826)"
                          strokeWidth="1.75"
                          strokeLinejoin="round"
                        />
                      </svg>
                    </div>
                  </div>

                  <div className="tm-split">
                    <div className="tm-card">
                      <div className="tm-card-head">
                        <span className="tm-card-title">Топ-3 потребителя</span>
                        <span className="tm-card-sub">Переход к группе процессов</span>
                      </div>
                      {(telemetry?.topProcesses.slice(0, 3) ?? []).map((p) => (
                        <button
                          key={`top-${p.name}-${p.pid}`}
                          type="button"
                          className="tm-consumer-btn"
                          onClick={() =>
                            setNav((prev) => ({
                              ...prev,
                              section: 'processes',
                              highlightedPid: p.pid,
                              searchQuery: p.name,
                            }))
                          }
                        >
                          <span>{p.name}</span>
                          <span className="tm-mono">
                            {p.memGb.toFixed(1)} ГБ · {p.cpuPct}%
                          </span>
                        </button>
                      ))}
                    </div>

                    <div className="tm-card">
                      <div className="tm-card-head">
                        <span className="tm-card-title">Датчики (Уровень 1)</span>
                        <span className="tm-card-sub">Без сторонних драйверов</span>
                      </div>

                      <div className="tm-sensor-grid">
                        <div className="tm-sensor-cell">
                          <span className="tm-tel-label">ГП (NVML)</span>
                          <span className="tm-tel-val">
                            {telemetry?.gpuAvailable ? formatTempHonest(telemetry.gpuTempC) : '—'}
                          </span>
                        </div>
                        <div className="tm-sensor-cell">
                          <span className="tm-tel-label">NVMe</span>
                          <span className="tm-tel-val">
                            {helperVm.elevatedReady
                              ? formatTempHonest(telemetry?.nvmeTempC)
                              : '—'}
                          </span>
                        </div>
                        <div className="tm-sensor-cell">
                          <span className="tm-tel-label">ЦП Пакет</span>
                          <span className="tm-tel-val">
                            {formatTempHonest(telemetry?.cpuTempC)}
                          </span>
                        </div>
                      </div>

                      {telemetry && telemetry.disks.length > 0 && (
                        <div className="tm-stack" style={{ gap: 8 }}>
                          {telemetry.disks.slice(0, 3).map((d) => (
                            <div key={d.mount} className="tm-disk-row">
                              <div className="tm-disk-head">
                                <span>
                                  {d.mount} {d.name !== d.mount ? `· ${d.name}` : ''}
                                </span>
                                <span className="tm-mono tm-card-sub">
                                  свободно {Math.round(d.freeGb)} / {Math.round(d.totalGb)} ГБ
                                </span>
                              </div>
                              <div className="tm-bar-track">
                                <div
                                  className="tm-bar-fill"
                                  style={{ transform: `scaleX(${Math.min(1, d.usedPct / 100)})` }}
                                />
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              </div>
            )}

            {/* VIEW 3: STARTUP SHELL */}
            {nav.section === 'startup' && (
              <div className="tm-scroll">
                <div className="tm-stack">
                  <div className="tm-card">
                    <div className="tm-card-head">
                      <span className="tm-card-title">Источники автозагрузки</span>
                      <span className="tm-card-sub">
                        {helperVm.elevatedReady
                          ? 'Доступны пользовательские и системные источники'
                          : 'Системные источники требуют помощника'}
                      </span>
                    </div>

                    <div className="tm-source-grid">
                      <div className="tm-source-item">
                        <span className="tm-card-title">Реестр (HKCU / HKLM)</span>
                        <span className="tm-card-sub">
                          {helperVm.elevatedReady ? 'Чтение и переключение' : 'HKCU · HKLM требует админ'}
                        </span>
                      </div>
                      <div className="tm-source-item">
                        <span className="tm-card-title">Папка автозагрузки</span>
                        <span className="tm-card-sub">Пользовательская и общая папки</span>
                      </div>
                      <div className="tm-source-item">
                        <span className="tm-card-title">Планировщик заданий</span>
                        <span className="tm-card-sub">Задачи при входе в систему</span>
                      </div>
                      <div className="tm-source-item">
                        <span className="tm-card-title">Службы и системный запуск</span>
                        <span className="tm-card-sub">
                          {helperVm.elevatedReady ? 'Помощник подключён' : 'Требуется режим администратора'}
                        </span>
                      </div>
                    </div>

                    {!helperVm.elevatedReady && (
                      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                        <button
                          type="button"
                          className="tm-btn tm-btn-primary"
                          disabled={helperBusy}
                          onClick={() =>
                            void runHelperAction(
                              'register',
                              'Привилегированный помощник установлен и активен',
                            )
                          }
                        >
                          Включить режим администратора (один раз)
                        </button>
                        <button
                          type="button"
                          className="tm-btn"
                          disabled={helperBusy}
                          onClick={() =>
                            void runHelperAction('once', 'Разовый режим администратора активен')
                          }
                        >
                          Запустить один раз (UAC)
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              </div>
            )}

            {/* VIEW 4: LOCK INSPECTOR SHELL (Ctrl+L) */}
            {nav.section === 'locks' && (
              <div className="tm-scroll">
                <div className="tm-stack">
                  <div className="tm-card">
                    <div className="tm-card-head">
                      <span className="tm-card-title">Кто держит файл, папку или :порт?</span>
                      <span className="tm-mono tm-card-sub">Таймаут сканирования ≤ 8 с</span>
                    </div>

                    <div className="tm-lock-input-row">
                      <input
                        type="text"
                        className="tm-input"
                        value={nav.lockTargetInput}
                        onChange={(e) =>
                          setNav((prev) => ({ ...prev, lockTargetInput: e.target.value }))
                        }
                        placeholder="Укажите путь к файлу/папке или :порт (например, :3000)…"
                        aria-label="Путь или порт для проверки блокировок"
                      />
                      <button
                        type="button"
                        className="tm-btn"
                        disabled={!nav.lockTargetInput.trim()}
                        onClick={() =>
                          showToast(
                            `Цель «${nav.lockTargetInput.trim()}» готова к проверке блокировок`,
                          )
                        }
                      >
                        Проверить
                      </button>
                    </div>

                    <div className="tm-card-sub">
                      {helperVm.elevatedReady
                        ? 'Канал помощника активен: доступен полный скан дескрипторов и портов.'
                        : 'Без помощника доступна базовая проверка Restart Manager; для системных дескрипторов включите режим администратора.'}
                    </div>

                    {!helperVm.elevatedReady && (
                      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                        <button
                          type="button"
                          className="tm-btn tm-btn-primary"
                          disabled={helperBusy}
                          onClick={() =>
                            void runHelperAction(
                              'register',
                              'Привилегированный помощник установлен и активен',
                            )
                          }
                        >
                          Включить режим администратора (один раз)
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              </div>
            )}

            {/* ELEVATED HELPER CONTROL POPOVER */}
            {helperPanelOpen && (
              <section
                className="tm-helper-popover"
                role="dialog"
                aria-label="Привилегированный помощник"
              >
                <div className="tm-card-head">
                  <span className="tm-card-title">Привилегированный помощник</span>
                  <button
                    type="button"
                    className="tm-btn tm-btn-subtle"
                    style={{ height: 24, padding: '0 8px' }}
                    onClick={() => setHelperPanelOpen(false)}
                  >
                    Закрыть
                  </button>
                </div>

                <div className="tm-kv">
                  <div className="tm-kv-row">
                    <span className="tm-kv-k">Статус</span>
                    <span className="tm-kv-v">{helperVm.sidebarTitle}</span>
                  </div>
                  <div className="tm-kv-row">
                    <span className="tm-kv-k">Режим</span>
                    <span className="tm-kv-v">
                      {helperStatus.connected
                        ? helperStatus.mode === 'once'
                          ? 'Разовый (--once)'
                          : 'Планировщик (без UAC)'
                        : 'Обычный'}
                    </span>
                  </div>
                  <div className="tm-kv-row">
                    <span className="tm-kv-k">Версия</span>
                    <span className="tm-kv-v">
                      {helperStatus.helperVersion
                        ? `${helperStatus.helperVersion} / ${helperStatus.appVersion}`
                        : `— / ${helperStatus.appVersion}`}
                    </span>
                  </div>
                  <div className="tm-kv-row">
                    <span className="tm-kv-k">Перехват над админ-окнами</span>
                    <span className="tm-kv-v">
                      {helperStatus.elevatedRelayActive ? 'Активен' : 'Выкл.'}
                    </span>
                  </div>
                </div>

                <div className="tm-helper-actions">
                  {helperVm.showRefreshVersionButton && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-primary"
                      disabled={helperBusy}
                      onClick={() =>
                        void runHelperAction(
                          'register',
                          'Задача помощника обновлена и подключена',
                        )
                      }
                    >
                      Обновить задачу помощника (UAC)
                    </button>
                  )}

                  {helperVm.showRegisterButton && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-primary"
                      disabled={helperBusy}
                      onClick={() =>
                        void runHelperAction(
                          'register',
                          'Режим администратора включён без повторных окон UAC',
                        )
                      }
                    >
                      Включить режим администратора (один раз)
                    </button>
                  )}

                  {helperVm.showRunOnceButton && (
                    <button
                      type="button"
                      className="tm-btn"
                      disabled={helperBusy}
                      onClick={() =>
                        void runHelperAction('once', 'Разовый сеанс администратора запущен')
                      }
                    >
                      Запустить один раз (UAC)
                    </button>
                  )}

                  {!helperStatus.connected && helperStatus.taskRegistered && (
                    <button
                      type="button"
                      className="tm-btn"
                      disabled={helperBusy}
                      onClick={() =>
                        void runHelperAction('reconnect', 'Попытка переподключения выполнена')
                      }
                    >
                      Переподключить канал
                    </button>
                  )}

                  {helperVm.showUnregisterButton && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-danger"
                      disabled={helperBusy}
                      onClick={() =>
                        void runHelperAction('unregister', 'Привилегированный помощник отключён')
                      }
                    >
                      Отключить помощника
                    </button>
                  )}
                </div>

                <div className="tm-toggle-row">
                  <span>Повторный Ctrl+Shift+Esc скрывает окно</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={tmSettings.repeatPressHides}
                    className={`tm-switch${tmSettings.repeatPressHides ? ' is-on' : ''}`}
                    onClick={() =>
                      void updateTmSettings({ repeatPressHides: !tmSettings.repeatPressHides })
                    }
                  >
                    <span className="tm-switch-knob" />
                  </button>
                </div>
              </section>
            )}

            {toast && (
              <div className="tm-toast" role="status" aria-live="polite">
                {toast}
              </div>
            )}
          </main>
        </div>
      </div>
    </div>
  );
};
