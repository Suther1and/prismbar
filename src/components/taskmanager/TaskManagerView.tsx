import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import {
  consumePendingHandoff,
  fetchIconsBatch,
  focusProcess,
  getHelperStatus,
  getPerformanceHistory,
  getProcessDetails,
  getSensorLayerStatus,
  getShellWindowState,
  getTaskManagerProcesses,
  getUnifiedTelemetry,
  hideShellWindow,
  installTier3Sensor,
  ipc,
  isTauri,
  minimizeShellWindow,
  onEvent,
  openLocation,
  openNativeTaskManager,
  openStyleStudio,
  reconnectElevatedHelper,
  registerElevatedHelper,
  resetNetworkSession,
  restartWindowsExplorer,
  runElevatedHelperOnce,
  setShellWindowAlwaysOnTop,
  setTaskManagerSettings,
  startFramelessResize,
  tmAcknowledgeStartupNew,
  tmAddStartupProgram,
  tmCancelLockScan,
  tmCleanBrokenStartupEntries,
  tmDeleteStartupEntry,
  tmEditStartupArgs,
  tmKillProcess,
  tmKillProcessTree,
  tmListStartupEntries,
  tmOpenStartupFolder,
  tmOpenStartupSource,
  tmPickLockTarget,
  tmPickStartupProgram,
  tmRestartProcess,
  tmSetProcessPriority,
  tmSoftCloseProcess,
  tmStartLockScan,
  tmSuspendResumeProcess,
  tmToggleStartupEntry,
  toggleMaximizeShellWindow,
  toggleStart,
  uninstallTier3Sensor,
  unregisterElevatedHelper,
  useStartSurfaceState,
  type HelperStatusSnapshot,
  type LockHolder,
  type LockScanProgressEvent,
  type LockTarget,
  type PendingHandoff,
  type ProcessActionResult,
  type ProcessDetails,
  type ProcessEntry,
  type ProcessPriorityLevel,
  type ProcessesViewMode,
  type ResizeEdge,
  type SensorTierMode,
  type ShellWindowState,
  type StartupEntry,
  type StartupListSnapshot,
  type StartupScope,
  type TaskManagerPollIntervalMs,
  type TaskManagerProcessesSnapshot,
  type TaskManagerSection,
  type TaskManagerSettings,
  type TaskManagerSubsystem,
  type TestBarConfig,
  type UnifiedTelemetrySnapshot,
} from '../../lib/ipc';
import { formatIpcError } from '../../lib/flyoutLogic';
import {
  computeScrollTopForListIndex,
  computeVirtualListRange,
} from '../../lib/fileExplorerLogic';
import { RESIZE_HANDLES } from '../../lib/shellHostLogic';
import {
  buildProcessColumnTotals,
  buildProcessRows,
  buildTelemetryStripCells,
  createMockHelperStatus,
  createMockLockScanState,
  createMockPerformanceHistory,
  createMockProcessDetails,
  createMockProcessesSnapshot,
  createMockSensorLayer,
  createMockStartupSnapshot,
  DEFAULT_TASK_MANAGER_SETTINGS,
  defaultProcessSortDir,
  readPersistedSystemCollapsed,
  writePersistedSystemCollapsed,
  deriveHelperViewModel,
  findSelectableRowIndex,
  formatLockTargetLabel,
  formatMemoryMbRu,
  formatProcessActionErrorRu,
  formatProcessDiskRu,
  formatProcessGpuPctRu,
  formatProcessNetRu,
  formatStartupSourceBadgeRu,
  formatVramShortRu,
  getRowPrimaryPid,
  isCriticalOsProcess,
  LOCK_SCAN_MAX_TIMEOUT_MS,
  lockTargetCanonicalKey,
  mergeRecentLockTargets,
  normalizeProcessesViewMode,
  normalizeSensorTierMode,
  normalizeTaskManagerSection,
  normalizeTaskManagerSettings,
  normalizeTaskManagerSubsystem,
  parseLockTargetInput,
  PROCESS_CATEGORY_META,
  PROCESS_FILTER_CHIPS,
  reconcileFrozenProcessRows,
  reduceTaskManagerHandoff,
  resolveProcessTargetForFocus,
  resolveTaskManagerShortcut,
  TASK_MANAGER_POLL_OPTIONS,
  TASK_MANAGER_SECTIONS,
  validateDroppedStartupPaths,
  type MockHelperPreset,
  type MockLockPreviewPreset,
  type MockSensorPreset,
  type MockStartupPreviewPreset,
  type ProcessFilterChip,
  type ProcessSortColumn,
  type ProcessSortDir,
  type ProcessVirtualRow,
  type TaskManagerNavState,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon, PaletteIcon, SearchIcon } from '../Icons';
import { useAnimatedPresence, useRetainedValue } from '../../lib/useAnimatedPresence';
import { LockInspectorWorkspace } from './LockInspectorWorkspace';
import { PerformanceWorkspace } from './PerformanceWorkspace';
import {
  ProcessConfirmModal,
  type ProcessModalState,
} from './ProcessConfirmModal';
import {
  ProcessContextMenu,
  type ProcessContextActionId,
  type ProcessContextMenuTarget,
} from './ProcessContextMenu';
import {
  ProcessDetailsDrawer,
  type ProcessSparkSample,
} from './ProcessDetailsDrawer';
import { StartupWorkspace } from './StartupWorkspace';
import { GenericProcessGlyph, PowerGlyph, RefreshGlyph, ShieldGlyph } from './taskManagerIcons';

const HISTORY_CAPACITY = 60;
const SPARK_HISTORY_CAPACITY = 30;
const SPARK_PID_LIMIT = 16;

interface BrowserPreviewParams {
  helperPreset: MockHelperPreset;
  section: TaskManagerSection;
  subsystem: TaskManagerSubsystem;
  sensorPreset: MockSensorPreset;
  tier3Modal: boolean;
  collapsed: boolean;
  openHelperPanel: boolean;
  expandGroup: string | null;
  detailsPid: number | null;
  freeze: boolean;
  ctxPid: number | null;
  modal: 'critical' | 'elevation' | null;
  fontScalePct: number | null;
  viewMode: ProcessesViewMode;
  search: string;
  lockState: MockLockPreviewPreset | null;
  startupState: MockStartupPreviewPreset | null;
}

function readBrowserPreviewParams(): BrowserPreviewParams {
  if (typeof window === 'undefined') {
    return {
      helperPreset: 'non_admin',
      section: 'processes',
      subsystem: 'cpu',
      sensorPreset: 'tier2_absent',
      tier3Modal: false,
      collapsed: false,
      openHelperPanel: false,
      expandGroup: null,
      detailsPid: null,
      freeze: false,
      ctxPid: null,
      modal: null,
      fontScalePct: null,
      viewMode: 'grouped',
      search: '',
      lockState: null,
      startupState: null,
    };
  }
  const sp = new URLSearchParams(window.location.search);
  const rawLockState = sp.get('mockLockState');
  const lockState: MockLockPreviewPreset | null =
    rawLockState === 'idle' ||
    rawLockState === 'found' ||
    rawLockState === 'free' ||
    rawLockState === 'port' ||
    rawLockState === 'scanning' ||
    rawLockState === 'timeout' ||
    rawLockState === 'nonadmin'
      ? rawLockState
      : null;
  const rawStartupState = sp.get('mockStartupState');
  const startupState: MockStartupPreviewPreset | null =
    rawStartupState === 'populated' ||
    rawStartupState === 'empty' ||
    rawStartupState === 'drag' ||
    rawStartupState === 'clean' ||
    rawStartupState === 'ctx' ||
    rawStartupState === 'edit' ||
    rawStartupState === 'delete'
      ? rawStartupState
      : null;
  const rawHelper = sp.get('mockHelper');
  const helperPreset: MockHelperPreset =
    rawHelper === 'admin_scheduled' ||
    rawHelper === 'admin_once' ||
    rawHelper === 'version_mismatch' ||
    rawHelper === 'task_path_mismatch' ||
    rawHelper === 'disconnected_registered' ||
    rawHelper === 'non_admin'
      ? rawHelper
      : lockState && lockState !== 'nonadmin' && lockState !== 'idle'
        ? 'admin_scheduled'
        : 'non_admin';
  const section = normalizeTaskManagerSection(sp.get('mockTab'));
  const subsystem = normalizeTaskManagerSubsystem(sp.get('mockSubsystem'));
  const rawSensor = sp.get('mockSensorTier');
  const sensorPreset: MockSensorPreset =
    rawSensor === 'tier1' ||
    rawSensor === 'tier2_absent' ||
    rawSensor === 'tier2_hwinfo' ||
    rawSensor === 'tier3_pawnio' ||
    rawSensor === 'tier3_reboot'
      ? rawSensor
      : 'tier2_absent';
  const tier3Modal = sp.get('mockTier3Modal') === '1';
  const collapsed = sp.get('mockCollapsed') === '1';
  const openHelperPanel = sp.get('mockHelperPanel') === '1';
  const expandGroup = sp.get('mockExpand')?.trim() || null;
  const detailsRaw = Number(sp.get('mockDetails'));
  const detailsPid = Number.isFinite(detailsRaw) && detailsRaw > 0 ? detailsRaw : null;
  const freeze = sp.get('mockFreeze') === '1';
  const ctxRaw = Number(sp.get('mockCtx'));
  const ctxPid = Number.isFinite(ctxRaw) && ctxRaw > 0 ? ctxRaw : null;
  const modalRaw = sp.get('mockModal');
  const modal = modalRaw === 'critical' || modalRaw === 'elevation' ? modalRaw : null;
  const fsRaw = Number(sp.get('mockFontScale'));
  const fontScalePct = Number.isFinite(fsRaw) && fsRaw >= 90 && fsRaw <= 115 ? fsRaw : null;
  const viewMode = normalizeProcessesViewMode(sp.get('mockViewMode'));
  const search = sp.get('mockSearch') ?? '';
  return {
    helperPreset,
    section,
    subsystem,
    sensorPreset,
    tier3Modal,
    collapsed,
    openHelperPanel,
    expandGroup,
    detailsPid,
    freeze,
    ctxPid,
    modal,
    fontScalePct,
    viewMode,
    search,
    lockState,
    startupState,
  };
}

type PendingStartupOperation =
  | { kind: 'toggle'; entry: StartupEntry; nextEnabled: boolean }
  | { kind: 'edit_args'; entry: StartupEntry; nextArgs: string }
  | { kind: 'delete'; entry: StartupEntry }
  | { kind: 'clean_broken'; entries: StartupEntry[] };

interface PendingProcessOperation {
  kind: 'soft_kill' | 'force_kill' | 'kill_tree' | 'suspend_resume' | 'set_priority' | 'restart';
  pid: number;
  pids: number[];
  hwnd: number | null;
  hasVisibleWindow: boolean;
  name: string;
  rawName: string;
  suspend?: boolean;
  priority?: ProcessPriorityLevel;
  postKillLockTarget?: LockTarget;
}

interface SoftCloseFallbackState {
  pid: number;
  name: string;
  readyForForce: boolean;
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
      return <PowerGlyph size={15} />;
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

const ChevronRightSmall: React.FC = () => (
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" aria-hidden="true">
    <polyline points="9 18 15 12 9 6" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const FreezeGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" aria-hidden="true">
    <rect x="6" y="4" width="4" height="16" rx="1" />
    <rect x="14" y="4" width="4" height="16" rx="1" />
  </svg>
);

function actionLabelRu(op: PendingProcessOperation): string {
  switch (op.kind) {
    case 'soft_kill':
      return 'Снять задачу';
    case 'force_kill':
      return 'Принудительно снять';
    case 'kill_tree':
      return op.pids.length > 1 ? `Снять группу (${op.pids.length})` : 'Снять дерево процессов';
    case 'suspend_resume':
      return op.suspend ? 'Приостановить процесс' : 'Возобновить процесс';
    case 'set_priority':
      return 'Изменить приоритет';
    case 'restart':
      return 'Перезапустить процесс';
  }
}

export const TaskManagerView: React.FC = () => {
  const tauriEnv = isTauri();
  const startSurface = useStartSurfaceState();
  const styleStudioActive = startSurface.open && startSurface.mode === 'style_studio';
  const styleStudioActiveOnDownRef = useRef(false);
  const previewDefaults = useMemo(() => readBrowserPreviewParams(), []);
  const initialMockElevated =
    !tauriEnv &&
    (previewDefaults.helperPreset === 'admin_scheduled' ||
      previewDefaults.helperPreset === 'admin_once');

  const [winState, setWinState] = useState<ShellWindowState>({
    label: 'task_manager',
    visible: true,
    maximized: false,
    alwaysOnTop: false,
    idleSuspended: false,
  });

  const initialSensorTier: SensorTierMode = !tauriEnv
    ? previewDefaults.sensorPreset === 'tier1'
      ? 'tier1'
      : previewDefaults.sensorPreset === 'tier3_pawnio' ||
          previewDefaults.sensorPreset === 'tier3_reboot'
        ? 'tier3'
        : 'tier2'
    : 'tier2';

  const [tmSettings, setTmSettings] = useState<TaskManagerSettings>({
    ...DEFAULT_TASK_MANAGER_SETTINGS,
    sidebarCollapsed: !tauriEnv ? previewDefaults.collapsed : false,
    processesViewMode: !tauriEnv ? previewDefaults.viewMode : 'grouped',
    sensorTier: initialSensorTier,
  });

  const initialMockLockState = useMemo(
    () =>
      !tauriEnv && previewDefaults.lockState
        ? createMockLockScanState(previewDefaults.lockState, initialMockElevated)
        : null,
    [initialMockElevated, previewDefaults.lockState, tauriEnv],
  );

  const [nav, setNav] = useState<TaskManagerNavState>({
    section: !tauriEnv ? previewDefaults.section : 'processes',
    subsystem: !tauriEnv ? previewDefaults.subsystem : 'cpu',
    searchQuery: !tauriEnv ? previewDefaults.search : '',
    highlightedPid: !tauriEnv ? previewDefaults.detailsPid ?? 14820 : null,
    lockTargetInput: initialMockLockState
      ? formatLockTargetLabel(initialMockLockState.target)
      : '',
  });

  // Lock & Port Inspector state (Story 3.4)
  const [lockScanState, setLockScanState] = useState<LockScanProgressEvent | null>(
    () => initialMockLockState,
  );
  const [lockScanning, setLockScanning] = useState<boolean>(
    () => !tauriEnv && previewDefaults.lockState === 'scanning',
  );
  const [lockLiveElapsedMs, setLockLiveElapsedMs] = useState<number>(() =>
    !tauriEnv && previewDefaults.lockState === 'scanning' ? 2400 : 0,
  );
  const [lockValidationError, setLockValidationError] = useState<string | null>(null);
  const [lockReleasedJustNow, setLockReleasedJustNow] = useState(false);
  const [lockReleasingPid, setLockReleasingPid] = useState<number | null>(null);
  const [lockDragOver, setLockDragOver] = useState(false);
  const [recentLockTargets, setRecentLockTargets] = useState<LockTarget[]>(() =>
    initialMockLockState ? [initialMockLockState.target] : [],
  );
  const lockInputRef = useRef<HTMLInputElement | null>(null);
  const activeLockScanIdRef = useRef<number | null>(
    !tauriEnv && previewDefaults.lockState === 'scanning' ? 104 : null,
  );
  const lockScanGenRef = useRef<number>(0);
  const lockStartInFlightCountRef = useRef<number>(0);
  const earlyLockEventsRef = useRef<Map<number, LockScanProgressEvent>>(new Map());
  const lockScanStartedAtRef = useRef<number>(Date.now());
  const lockPostReleaseTimerRef = useRef<number | null>(null);
  const lockMockTimerRef = useRef<number | null>(null);
  const lastLockHandoffRef = useRef<{ key: string; at: number } | null>(null);
  const markReleasedOnNextFreeRef = useRef<boolean>(false);
  const startLockScanRef = useRef<
    (target: LockTarget, opts?: { markReleasedOnFree?: boolean }) => Promise<void>
  >(async () => {});
  const stopActiveLockScanRef = useRef<(silent?: boolean) => void>(() => {});

  // 4-Source Startup Manager state (Story 3.5)
  const [startupSnapshot, setStartupSnapshot] = useState<StartupListSnapshot | null>(() =>
    tauriEnv
      ? null
      : createMockStartupSnapshot(
          initialMockElevated,
          previewDefaults.startupState ?? 'populated',
        ),
  );
  const [startupLoading, setStartupLoading] = useState(false);
  const [startupBusyIds, setStartupBusyIds] = useState<Set<string>>(() => new Set());
  const [startupCleaningBroken, setStartupCleaningBroken] = useState(false);
  const [startupAdding, setStartupAdding] = useState(false);
  const [startupDragOver, setStartupDragOver] = useState<boolean>(
    () => !tauriEnv && previewDefaults.startupState === 'drag',
  );
  const [startupModalOpen, setStartupModalOpen] = useState(false);
  const [startupContextMenuOpen, setStartupContextMenuOpen] = useState(false);
  const [startupOverlayResetSeq, setStartupOverlayResetSeq] = useState(0);
  const [startupForceResetSeq, setStartupForceResetSeq] = useState(0);
  const startupModalOpenRef = useRef(false);
  const startupNewCountRef = useRef<number>(0);
  const startupLoadGenRef = useRef<number>(0);
  const startupInFlightLoadsRef = useRef<number>(0);
  const helperElevatedRef = useRef<boolean>(initialMockElevated);
  const pendingStartupOpRef = useRef<PendingStartupOperation | null>(null);
  const prevSectionRef = useRef<TaskManagerSection>(nav.section);
  const acknowledgeStartupNewSilentlyRef = useRef<() => void>(() => {});
  const handleStartupDropRef = useRef<(paths: string[]) => Promise<void>>(async () => {});

  startupModalOpenRef.current = startupModalOpen;
  startupNewCountRef.current = startupSnapshot?.newCount ?? 0;

  const [helperStatus, setHelperStatus] = useState<HelperStatusSnapshot>(() =>
    createMockHelperStatus(tauriEnv ? 'non_admin' : previewDefaults.helperPreset),
  );
  const [helperPanelOpen, setHelperPanelOpen] = useState<boolean>(
    !tauriEnv ? previewDefaults.openHelperPanel : false,
  );
  const [helperBusy, setHelperBusy] = useState(false);

  const [mockSensorPreset, setMockSensorPreset] = useState<MockSensorPreset>(
    previewDefaults.sensorPreset,
  );
  const [sensorBusy, setSensorBusy] = useState(false);
  const [tier3ModalOpen, setTier3ModalOpen] = useState<boolean>(
    !tauriEnv ? previewDefaults.tier3Modal : false,
  );
  const [tier3Error, setTier3Error] = useState<string | null>(null);

  const [history, setHistory] = useState<UnifiedTelemetrySnapshot[]>(() => {
    if (tauriEnv) return [];
    return createMockPerformanceHistory(initialMockElevated, previewDefaults.sensorPreset, HISTORY_CAPACITY);
  });
  const [telemetry, setTelemetry] = useState<UnifiedTelemetrySnapshot | null>(() => {
    if (tauriEnv) return null;
    const seeded = createMockPerformanceHistory(
      initialMockElevated,
      previewDefaults.sensorPreset,
      HISTORY_CAPACITY,
    );
    return seeded[seeded.length - 1] ?? null;
  });

  // Full Processes state
  const [procSnapshot, setProcSnapshot] = useState<TaskManagerProcessesSnapshot | null>(() =>
    tauriEnv ? null : createMockProcessesSnapshot(initialMockElevated, 312),
  );
  const [filterChip, setFilterChip] = useState<ProcessFilterChip>('all');
  const [sortBy, setSortBy] = useState<ProcessSortColumn>('cpu');
  const [sortDir, setSortDir] = useState<ProcessSortDir>('desc');
  const [systemCollapsed, setSystemCollapsed] = useState<boolean>(() =>
    readPersistedSystemCollapsed(),
  );
  useEffect(() => {
    writePersistedSystemCollapsed(systemCollapsed);
  }, [systemCollapsed]);
  const [expandedGroups, setExpandedGroups] = useState<Set<string>>(() => {
    const s = new Set<string>();
    if (!tauriEnv && previewDefaults.expandGroup) {
      const g = previewDefaults.expandGroup.toLowerCase();
      s.add(g.startsWith('grp:') ? g : `grp:${g.endsWith('.exe') ? g : `${g}.exe`}`);
    }
    return s;
  });

  // Selection, Details Drawer, Context Menu, Confirm Modal, Freeze & Soft-Close fallback
  const [selectedRowId, setSelectedRowId] = useState<string | null>(() => {
    if (!tauriEnv && previewDefaults.detailsPid) return `proc:${previewDefaults.detailsPid}`;
    return !tauriEnv ? 'proc:14820' : null;
  });
  const [detailsOpen, setDetailsOpen] = useState<boolean>(
    !tauriEnv ? previewDefaults.detailsPid !== null : false,
  );
  const [detailsPid, setDetailsPid] = useState<number | null>(
    !tauriEnv ? previewDefaults.detailsPid : null,
  );
  const [detailsData, setDetailsData] = useState<ProcessDetails | null>(null);
  const [detailsLoading, setDetailsLoading] = useState(false);

  const [manualFreeze, setManualFreeze] = useState<boolean>(
    !tauriEnv ? previewDefaults.freeze : false,
  );
  const [pointerOverTable, setPointerOverTable] = useState(false);
  const [frozenBaseRows, setFrozenBaseRows] = useState<ProcessVirtualRow[] | null>(null);

  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    target: ProcessContextMenuTarget;
  } | null>(() => {
    if (tauriEnv || !previewDefaults.ctxPid) return null;
    const snap = createMockProcessesSnapshot(initialMockElevated, 312);
    const p = snap.processes.find((x) => x.pid === previewDefaults.ctxPid) ?? snap.processes[0];
    return {
      x: 420,
      y: 230,
      target: {
        pid: p.pid,
        pids: [p.pid],
        name: p.name,
        rawName: p.rawName,
        exePath: p.exePath,
        isGroup: false,
        isSuspended: p.isSuspended,
        isCritical: p.isCritical,
        isPpl: p.isPpl,
        isSelfProtected: p.isSelfProtected,
        exited: false,
        currentPriority: 'normal',
      },
    };
  });

  const [modalState, setModalState] = useState<ProcessModalState | null>(() => {
    if (tauriEnv || !previewDefaults.modal) return null;
    if (previewDefaults.modal === 'critical') {
      return {
        kind: 'critical_os',
        processName: 'dwm',
        rawName: 'dwm.exe',
        pid: 1120,
        actionLabel: 'Снять дерево процессов',
      };
    }
    if (previewDefaults.section === 'startup') {
      return {
        kind: 'elevation_required',
        processName: 'Windows Security Health',
        pid: null,
        subjectSub: 'Реестр · Система',
        actionLabel: 'Отключить в автозагрузке',
      };
    }
    return {
      kind: 'elevation_required',
      processName: 'Adobe Premiere Pro',
      pid: 14820,
      actionLabel: 'Снять задачу',
    };
  });
  const pendingOpRef = useRef<PendingProcessOperation | null>(null);

  const [softCloseFallback, setSoftCloseFallback] = useState<SoftCloseFallbackState | null>(null);
  const softCloseTimerRef = useRef<number | null>(null);
  const [restartingExplorer, setRestartingExplorer] = useState(false);
  const [pendingFocusPid, setPendingFocusPid] = useState<number | null>(null);

  // Lazy visible-row native icon map
  const [iconMap, setIconMap] = useState<Record<string, string>>({});
  const iconRequestedRef = useRef<Set<string>>(new Set());

  // Bounded per-PID sparkline history (max 16 PIDs × 30 samples)
  const sparkMapRef = useRef<Map<number, ProcessSparkSample[]>>(new Map());
  const [sparkTick, setSparkTick] = useState(0);

  // Virtualization scroll & container height + scrollbar width sync (`--tm-sb-w`)
  const tableScrollRef = useRef<HTMLDivElement | null>(null);
  const procListRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(440);
  const [tableSbWidth, setTableSbWidth] = useState(0);
  const [rowHeight, setRowHeight] = useState(36);

  const [toast, setToast] = useState<string | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const helperPanelPresence = useAnimatedPresence(helperPanelOpen, 140);
  const toastPresence = useAnimatedPresence(toast !== null, 140);
  const retainedToast = useRetainedValue(toast, toastPresence.mounted);
  const contextMenuPresence = useAnimatedPresence(contextMenu !== null, 140);
  const retainedContextMenu = useRetainedValue(contextMenu, contextMenuPresence.mounted);
  const modalPresence = useAnimatedPresence(modalState !== null, 140);
  const retainedModalState = useRetainedValue(modalState, modalPresence.mounted);
  const liveProcessesRef = useRef<ProcessEntry[]>([]);
  const mountedRef = useRef(true);
  const modalOpenRef = useRef(modalState !== null || tier3ModalOpen);
  const tier3ModalOpenRef = useRef(tier3ModalOpen);
  const activeSectionRef = useRef<TaskManagerSection>(nav.section);
  const lockScanStateRef = useRef<LockScanProgressEvent | null>(lockScanState);
  const contextMenuOpenRef = useRef(contextMenu !== null);
  const focusRefreshAttemptedPidRef = useRef<number | null>(null);

  modalOpenRef.current = modalState !== null || tier3ModalOpen;
  tier3ModalOpenRef.current = tier3ModalOpen;
  activeSectionRef.current = nav.section;
  lockScanStateRef.current = lockScanState;
  contextMenuOpenRef.current = contextMenu !== null;

  useEffect(() => {
    if (nav.section !== 'locks' || modalState !== null || tier3ModalOpen || startupModalOpen) {
      setLockDragOver(false);
    }
    if (nav.section !== 'startup' || modalState !== null || tier3ModalOpen || startupModalOpen) {
      if (tauriEnv || previewDefaults.startupState !== 'drag') {
        setStartupDragOver(false);
      }
    }
  }, [modalState, nav.section, previewDefaults.startupState, startupModalOpen, tauriEnv, tier3ModalOpen]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 2800);
  }, []);

  const focusProcessList = useCallback(() => {
    if (modalOpenRef.current || contextMenuOpenRef.current) return;
    requestAnimationFrame(() => {
      if (!mountedRef.current || modalOpenRef.current || contextMenuOpenRef.current) return;
      procListRef.current?.focus({ preventScroll: true });
    });
  }, []);

  const focusLockInput = useCallback(() => {
    if (modalOpenRef.current || contextMenuOpenRef.current) return;
    requestAnimationFrame(() => {
      if (!mountedRef.current || modalOpenRef.current || contextMenuOpenRef.current) return;
      const inp = lockInputRef.current;
      if (inp) {
        inp.focus({ preventScroll: true });
        inp.select();
      }
    });
  }, []);

  const clearLockTimers = useCallback(() => {
    if (lockPostReleaseTimerRef.current !== null) {
      window.clearTimeout(lockPostReleaseTimerRef.current);
      lockPostReleaseTimerRef.current = null;
    }
    if (lockMockTimerRef.current !== null) {
      window.clearTimeout(lockMockTimerRef.current);
      lockMockTimerRef.current = null;
    }
  }, []);

  const applyLockProgressEvent = useCallback((ev: LockScanProgressEvent) => {
    setLockScanState(ev);
    setLockLiveElapsedMs(ev.elapsedMs);
    if (ev.done) {
      activeLockScanIdRef.current = null;
      setLockScanning(false);
      setLockReleasedJustNow(
        markReleasedOnNextFreeRef.current &&
          ev.holders.length === 0 &&
          !ev.error &&
          !ev.canceled &&
          !ev.timedOut,
      );
      markReleasedOnNextFreeRef.current = false;
    }
  }, []);

  const stopActiveLockScan = useCallback(
    (_silent = false) => {
      clearLockTimers();
      lockScanGenRef.current += 1;
      markReleasedOnNextFreeRef.current = false;
      const scanId = activeLockScanIdRef.current;
      activeLockScanIdRef.current = null;
      const startInFlight = lockStartInFlightCountRef.current > 0;
      earlyLockEventsRef.current.clear();
      setLockScanning(false);
      setLockDragOver(false);
      setLockReleasingPid(null);
      setLockScanState((prev) =>
        prev && !prev.done
          ? {
              ...prev,
              done: true,
              canceled: true,
              phase: 'canceled',
              elapsedMs: Math.max(
                prev.elapsedMs,
                Date.now() - lockScanStartedAtRef.current,
              ),
            }
          : prev,
      );
      if (tauriEnv) {
        if (scanId !== null) {
          void tmCancelLockScan(scanId).catch(() => {});
        } else if (startInFlight) {
          void tmCancelLockScan(null).catch(() => {});
        }
      }
    },
    [clearLockTimers, tauriEnv],
  );
  stopActiveLockScanRef.current = stopActiveLockScan;

  const startLockScan = useCallback(
    async (target: LockTarget, opts?: { markReleasedOnFree?: boolean }) => {
      clearLockTimers();
      const prevScanId = activeLockScanIdRef.current;
      activeLockScanIdRef.current = null;
      const gen = ++lockScanGenRef.current;
      earlyLockEventsRef.current.clear();

      const label = formatLockTargetLabel(target);
      setNav((prev) => ({ ...prev, section: 'locks', lockTargetInput: label }));
      setLockValidationError(null);
      setLockReleasedJustNow(false);
      setRecentLockTargets((prev) => mergeRecentLockTargets(prev, target, 6));
      markReleasedOnNextFreeRef.current = Boolean(opts?.markReleasedOnFree);

      if (!tauriEnv) {
        const elevated = helperStatus.connected && !helperStatus.versionMismatch;
        const mockId = (prevScanId ?? 200) + 1;
        activeLockScanIdRef.current = mockId;
        lockScanStartedAtRef.current = Date.now();

        if (target.targetKind === 'port') {
          const base = createMockLockScanState(target.value === 3000 ? 'port' : 'free', elevated);
          const result: LockScanProgressEvent = base
            ? {
                ...base,
                scanId: mockId,
                target,
                normalizedTarget: label,
                holders: target.value === 3000 ? base.holders : [],
              }
            : {
                scanId: mockId,
                target,
                normalizedTarget: label,
                done: true,
                timedOut: false,
                canceled: false,
                elevatedScan: elevated,
                partialDueToPermissions: false,
                progressPct: 100,
                elapsedMs: 24,
                scannedHandles: 0,
                phase: 'done',
                holders: [],
                error: null,
              };
          activeLockScanIdRef.current = null;
          setLockScanning(false);
          setLockScanState(result);
          setLockReleasedJustNow(
            Boolean(opts?.markReleasedOnFree) && result.holders.length === 0,
          );
          return;
        }

        const lowerPath = target.value.toLowerCase();
        const preset: MockLockPreviewPreset = lowerPath.includes('theme.json')
          ? 'free'
          : lowerPath.includes('node_modules')
            ? 'timeout'
            : !elevated && lowerPath.includes('programdata')
              ? 'nonadmin'
              : 'found';
        const finalMock = createMockLockScanState(preset, elevated)!;
        const finalEvent: LockScanProgressEvent = {
          ...finalMock,
          scanId: mockId,
          target,
          normalizedTarget: label,
          holders: opts?.markReleasedOnFree ? [] : finalMock.holders,
          timedOut: opts?.markReleasedOnFree ? false : finalMock.timedOut,
          phase: opts?.markReleasedOnFree ? 'done' : finalMock.phase,
        };
        setLockScanning(true);
        setLockLiveElapsedMs(0);
        setLockScanState({
          ...finalEvent,
          done: false,
          timedOut: false,
          progressPct: 32,
          elapsedMs: 120,
          phase: 'handles',
          holders: finalEvent.holders.slice(0, 1),
        });
        lockMockTimerRef.current = window.setTimeout(() => {
          lockMockTimerRef.current = null;
          if (
            !mountedRef.current ||
            lockScanGenRef.current !== gen ||
            activeLockScanIdRef.current !== mockId
          ) {
            return;
          }
          activeLockScanIdRef.current = null;
          setLockScanning(false);
          setLockScanState(finalEvent);
          setLockReleasedJustNow(
            Boolean(opts?.markReleasedOnFree) && finalEvent.holders.length === 0,
          );
          markReleasedOnNextFreeRef.current = false;
        }, 260);
        return;
      }

      if (prevScanId !== null) {
        void tmCancelLockScan(prevScanId).catch(() => {});
      }
      setLockScanning(true);
      setLockLiveElapsedMs(0);
      lockScanStartedAtRef.current = Date.now();
      lockStartInFlightCountRef.current += 1;
      try {
        const started = await tmStartLockScan(target, LOCK_SCAN_MAX_TIMEOUT_MS);
        lockStartInFlightCountRef.current = Math.max(0, lockStartInFlightCountRef.current - 1);
        if (!mountedRef.current || lockScanGenRef.current !== gen) {
          earlyLockEventsRef.current.delete(started.scanId);
          void tmCancelLockScan(started.scanId).catch(() => {});
          return;
        }
        const buffered = earlyLockEventsRef.current.get(started.scanId);
        earlyLockEventsRef.current.delete(started.scanId);
        activeLockScanIdRef.current = started.scanId;
        if (buffered) {
          applyLockProgressEvent(buffered);
          return;
        }
        setLockScanState({
          scanId: started.scanId,
          target: started.target,
          normalizedTarget: started.normalizedTarget,
          done: false,
          timedOut: false,
          canceled: false,
          elevatedScan: started.elevatedScan,
          partialDueToPermissions: !started.elevatedScan && started.target.targetKind === 'path',
          progressPct: 8,
          elapsedMs: 0,
          scannedHandles: 0,
          phase: started.target.targetKind === 'port' ? 'ports' : 'init',
          holders: [],
          error: null,
        });
      } catch (err) {
        lockStartInFlightCountRef.current = Math.max(0, lockStartInFlightCountRef.current - 1);
        if (!mountedRef.current || lockScanGenRef.current !== gen) return;
        activeLockScanIdRef.current = null;
        setLockScanning(false);
        markReleasedOnNextFreeRef.current = false;
        const msg = formatIpcError(err);
        setLockValidationError(msg);
      }
    },
    [
      applyLockProgressEvent,
      clearLockTimers,
      helperStatus.connected,
      helperStatus.versionMismatch,
      tauriEnv,
    ],
  );
  startLockScanRef.current = startLockScan;

  const startLockScanFromInput = useCallback(() => {
    const parsed = parseLockTargetInput(nav.lockTargetInput);
    if (!parsed.ok) {
      setLockValidationError(parsed.error);
      focusLockInput();
      return;
    }
    void startLockScan(parsed.target);
  }, [focusLockInput, nav.lockTargetInput, startLockScan]);

  const handlePickLockTarget = useCallback(
    async (kind: 'file' | 'folder') => {
      if (!tauriEnv) {
        const sample =
          kind === 'folder'
            ? 'D:\\Projects\\PrismBar\\node_modules'
            : 'C:\\Users\\loki2\\Downloads\\release-demo.mp4';
        void startLockScan({ targetKind: 'path', value: sample });
        return;
      }
      try {
        const picked = await tmPickLockTarget(kind);
        if (!mountedRef.current || !picked) return;
        void startLockScan({ targetKind: 'path', value: picked });
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [showToast, startLockScan, tauriEnv],
  );

  // Live elapsed timer strictly while Lock Inspector scan is active and window is visible
  useEffect(() => {
    if (!lockScanning || !winState.visible || !tauriEnv) return;
    const id = window.setInterval(() => {
      setLockLiveElapsedMs(
        Math.min(LOCK_SCAN_MAX_TIMEOUT_MS, Math.max(0, Date.now() - lockScanStartedAtRef.current)),
      );
    }, 100);
    return () => window.clearInterval(id);
  }, [lockScanning, tauriEnv, winState.visible]);

  // Lazy native icon loading for Lock Inspector holder rows
  useEffect(() => {
    if (!tauriEnv || !lockScanState?.holders?.length) return;
    const missing: string[] = [];
    for (const h of lockScanState.holders) {
      if (h.iconKey && !iconMap[h.iconKey] && !iconRequestedRef.current.has(h.iconKey)) {
        iconRequestedRef.current.add(h.iconKey);
        missing.push(h.iconKey);
      }
    }
    if (missing.length === 0) return;
    void fetchIconsBatch(missing)
      .then((fetched) => {
        if (!mountedRef.current || !fetched) return;
        if (Object.keys(fetched).length > 0) {
          setIconMap((prev) => ({ ...prev, ...fetched }));
        }
      })
      .catch(() => {
        for (const key of missing) {
          iconRequestedRef.current.delete(key);
        }
      });
  }, [iconMap, lockScanState?.holders, tauriEnv]);

  // Cancel active Tauri scans and clear timers cleanly on unmount (StrictMode-safe: never mutate React state in cleanup)
  useEffect(() => {
    return () => {
      lockScanGenRef.current += 1;
      clearLockTimers();
      earlyLockEventsRef.current.clear();
      if (tauriEnv) {
        if (activeLockScanIdRef.current !== null) {
          void tmCancelLockScan(activeLockScanIdRef.current).catch(() => {});
        } else if (lockStartInFlightCountRef.current > 0) {
          void tmCancelLockScan(null).catch(() => {});
        }
      }
    };
  }, [clearLockTimers, tauriEnv]);

  // Apply browser-preview fontScale override for 115% inspection without touching Tauri theme profile
  useEffect(() => {
    if (tauriEnv || !previewDefaults.fontScalePct) return;
    const scale = previewDefaults.fontScalePct / 100;
    document.documentElement.style.setProperty('--font-scale', String(scale));
    document.documentElement.dataset.fontScale = String(previewDefaults.fontScalePct);
    document.documentElement.dataset.tmCompactCols = scale >= 1.099 ? 'true' : 'false';
  }, [previewDefaults.fontScalePct, tauriEnv]);

  // Measure virtualized scroll viewport & CSS --row-height cleanly (including live theme density updates)
  useEffect(() => {
    const el = tableScrollRef.current;
    if (!el) return;
    const syncDims = () => {
      const h = el.clientHeight;
      if (h > 0) setViewportHeight(h);
      const sb = Math.max(0, Math.round(el.offsetWidth - el.clientWidth));
      setTableSbWidth((prev) => (prev === sb ? prev : sb));
      const rawRowH = getComputedStyle(document.documentElement)
        .getPropertyValue('--row-height')
        .trim();
      const parsed = Number.parseFloat(rawRowH);
      if (Number.isFinite(parsed) && parsed >= 24 && parsed <= 56) {
        setRowHeight(Math.round(parsed));
      }
    };
    syncDims();
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(syncDims) : null;
    ro?.observe(el);
    const mo =
      typeof MutationObserver !== 'undefined'
        ? new MutationObserver(syncDims)
        : null;
    mo?.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-density', 'style', 'data-font-scale'],
    });
    if (!ro) {
      window.addEventListener('resize', syncDims);
    }
    return () => {
      ro?.disconnect();
      mo?.disconnect();
      if (!ro) {
        window.removeEventListener('resize', syncDims);
      }
    };
  }, [nav.section]);

  // Initial focus on process list when entering Processes section
  useEffect(() => {
    if (nav.section === 'processes' && !modalState && !contextMenu) {
      focusProcessList();
    }
  }, [focusProcessList, nav.section, modalState, contextMenu]);

  const pushTelemetrySample = useCallback((snap: UnifiedTelemetrySnapshot) => {
    setTelemetry(snap);
    setHistory((prev) => {
      const next = [...prev, snap];
      return next.length > HISTORY_CAPACITY ? next.slice(next.length - HISTORY_CAPACITY) : next;
    });
  }, []);

  const pushProcessesSample = useCallback((snap: TaskManagerProcessesSnapshot) => {
    liveProcessesRef.current = snap.processes;
    setProcSnapshot(snap);
    // Record bounded sparkline samples strictly for currently inspected PID (zero bloat across 300+ PIDs)
    setDetailsPid((currentPid) => {
      if (currentPid !== null) {
        const found = snap.processes.find((p) => p.pid === currentPid);
        if (found) {
          const map = sparkMapRef.current;
          const prev = map.get(currentPid) ?? [];
          const next = [
            ...prev,
            {
              cpuPct: found.cpuPct,
              memMb: found.memBytes / (1024 * 1024),
              gpuPct: found.gpuPct,
            },
          ];
          const trimmed =
            next.length > SPARK_HISTORY_CAPACITY
              ? next.slice(next.length - SPARK_HISTORY_CAPACITY)
              : next;
          map.delete(currentPid);
          map.set(currentPid, trimmed);
          while (map.size > SPARK_PID_LIMIT) {
            const oldestKey = map.keys().next().value;
            if (oldestKey !== undefined) map.delete(oldestKey);
            else break;
          }
          setSparkTick((t) => t + 1);
        }
      }
      return currentPid;
    });
  }, []);

  const clearTransientOverlays = useCallback(() => {
    contextMenuOpenRef.current = false;
    modalOpenRef.current = false;
    startupModalOpenRef.current = false;
    setContextMenu(null);
    setDetailsOpen(false);
    setModalState(null);
    setTier3ModalOpen(false);
    setTier3Error(null);
    setStartupModalOpen(false);
    setStartupContextMenuOpen(false);
    setStartupOverlayResetSeq((n) => n + 1);
    setStartupForceResetSeq((n) => n + 1);
    pendingOpRef.current = null;
    pendingStartupOpRef.current = null;
    setStartupDragOver(false);
    setHelperPanelOpen(false);
    setPointerOverTable(false);
    setSoftCloseFallback(null);
    if (softCloseTimerRef.current !== null) {
      window.clearTimeout(softCloseTimerRef.current);
      softCloseTimerRef.current = null;
    }
  }, []);

  const applyHandoff = useCallback((handoff: PendingHandoff | null | undefined) => {
    if (!handoff) return;
    setNav((prev) => reduceTaskManagerHandoff(prev, handoff));
    if (handoff.kind === 'focus_process') {
      setFilterChip('all');
      setPendingFocusPid(handoff.pid);
    } else if (handoff.kind === 'inspect_lock') {
      const key = lockTargetCanonicalKey(handoff.target);
      const now = Date.now();
      const prev = lastLockHandoffRef.current;
      lastLockHandoffRef.current = { key, at: now };
      // Deduplicate rapid push (`tm-inspect-lock`) + `consumePendingHandoff` double delivery (`<= 400 ms`)
      if (!prev || prev.key !== key || now - prev.at > 400) {
        void startLockScanRef.current(handoff.target);
      }
    }
  }, []);

  // Hydrate window state, config, Helper status, initial telemetry/processes, and pending handoffs
  useEffect(() => {
    if (!tauriEnv) return;
    let active = true;

    const mergePerformanceHistory = (ring: UnifiedTelemetrySnapshot[]) => {
      if (!Array.isArray(ring) || ring.length === 0) return;
      const trimmedRing =
        ring.length > HISTORY_CAPACITY ? ring.slice(ring.length - HISTORY_CAPACITY) : ring;
      const ringMaxTs = trimmedRing[trimmedRing.length - 1]?.timestampMs ?? 0;
      setHistory((prev) => {
        const newerLive = prev.filter((item) => item.timestampMs > ringMaxTs);
        const merged = [...trimmedRing, ...newerLive];
        return merged.length > HISTORY_CAPACITY
          ? merged.slice(merged.length - HISTORY_CAPACITY)
          : merged;
      });
      const ringLatest = trimmedRing[trimmedRing.length - 1] ?? null;
      if (ringLatest) {
        setTelemetry((prev) =>
          !prev || ringLatest.timestampMs >= prev.timestampMs ? ringLatest : prev,
        );
      }
    };

    const hydrateVisibleData = () => {
      void getPerformanceHistory()
        .then((ring) => {
          if (active) mergePerformanceHistory(ring);
        })
        .catch(() => {});
      void getUnifiedTelemetry(false)
        .then((snap) => {
          if (active && snap) pushTelemetrySample(snap);
        })
        .catch(() => {});
      void getTaskManagerProcesses(false)
        .then((snap) => {
          if (active && snap) pushProcessesSample(snap);
        })
        .catch(() => {});
    };

    const hydrate = () => {
      void getShellWindowState('task_manager')
        .then((next) => {
          if (!active || !next) return;
          setWinState(next);
          if (next.visible) {
            hydrateVisibleData();
          }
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
      if (payload?.label !== 'task_manager') return;
      setWinState((prev) =>
        prev.visible === payload.visible ? prev : { ...prev, visible: payload.visible },
      );
      if (!payload.visible) {
        if (activeSectionRef.current === 'startup' && startupNewCountRef.current > 0) {
          acknowledgeStartupNewSilentlyRef.current();
        }
        clearTransientOverlays();
        stopActiveLockScanRef.current(true);
        setHistory([]);
        return;
      }
      if (activeSectionRef.current !== 'startup') {
        focusProcessList();
      }
      void consumePendingHandoff('task_manager')
        .then((handoff) => {
          if (active && handoff) applyHandoff(handoff);
        })
        .catch(() => {});
      void getPerformanceHistory()
        .then((ring) => {
          if (active) mergePerformanceHistory(ring);
        })
        .catch(() => {});
      void getTaskManagerProcesses(false)
        .then((snap) => {
          if (active && snap) pushProcessesSample(snap);
        })
        .catch(() => {});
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
    sub<TaskManagerProcessesSnapshot>('tm-processes-tick', (snap) => {
      if (snap) pushProcessesSample(snap);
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
    sub<LockScanProgressEvent>('tm-lock-progress', (ev) => {
      if (!ev) return;
      if (activeLockScanIdRef.current === ev.scanId) {
        applyLockProgressEvent(ev);
        return;
      }
      if (lockStartInFlightCountRef.current > 0) {
        const existing = earlyLockEventsRef.current.get(ev.scanId);
        if (!existing || !existing.done || ev.done) {
          if (earlyLockEventsRef.current.size >= 16 && !existing) {
            const firstKey = earlyLockEventsRef.current.keys().next().value;
            if (firstKey !== undefined) earlyLockEventsRef.current.delete(firstKey);
          }
          earlyLockEventsRef.current.set(ev.scanId, ev);
        }
      }
    });

    // Inbound OS drag-and-drop scoped cleanly between Lock Inspector and Startup Manager (`AD-9` §4)
    void (async () => {
      try {
        const unlistenDrop = await getCurrentWebviewWindow().onDragDropEvent((event) => {
          if (!active) return;
          if (
            modalOpenRef.current ||
            tier3ModalOpenRef.current ||
            startupModalOpenRef.current
          ) {
            setLockDragOver(false);
            setStartupDragOver(false);
            return;
          }
          const section = activeSectionRef.current;
          const p = event.payload;
          if (section === 'locks') {
            setStartupDragOver(false);
            if (p.type === 'enter' || p.type === 'over') {
              setLockDragOver(true);
            } else if (p.type === 'drop') {
              setLockDragOver(false);
              const firstPath = p.paths?.[0]?.trim();
              if (firstPath) {
                void startLockScanRef.current({ targetKind: 'path', value: firstPath });
              }
            } else {
              setLockDragOver(false);
            }
          } else if (section === 'startup') {
            setLockDragOver(false);
            if (p.type === 'enter' || p.type === 'over') {
              setStartupDragOver(true);
            } else if (p.type === 'drop') {
              setStartupDragOver(false);
              if (p.paths && p.paths.length > 0) {
                void handleStartupDropRef.current(p.paths);
              }
            } else {
              setStartupDragOver(false);
            }
          } else {
            setLockDragOver(false);
            setStartupDragOver(false);
          }
        });
        if (!active) {
          unlistenDrop();
        } else {
          unlisteners.push(unlistenDrop);
        }
      } catch {
        // ignore outside Tauri webview
      }
    })();

    return () => {
      active = false;
      for (const fn of unlisteners) fn();
    };
  }, [
    applyHandoff,
    applyLockProgressEvent,
    clearTransientOverlays,
    focusProcessList,
    pushProcessesSample,
    pushTelemetrySample,
    tauriEnv,
  ]);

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

  // Build live rows & chip counts
  const viewMode: ProcessesViewMode = normalizeProcessesViewMode(tmSettings.processesViewMode);
  const liveProcesses = procSnapshot?.processes ?? [];
  liveProcessesRef.current = liveProcesses;

  const liveBuild = useMemo(
    () =>
      buildProcessRows({
        processes: liveProcesses,
        viewMode,
        filterChip,
        searchQuery: nav.searchQuery,
        sortBy,
        sortDir,
        expandedGroups,
        backgroundCollapsed: tmSettings.backgroundCollapsed,
        systemCollapsed,
      }),
    [
      expandedGroups,
      filterChip,
      liveProcesses,
      nav.searchQuery,
      sortBy,
      sortDir,
      systemCollapsed,
      tmSettings.backgroundCollapsed,
      viewMode,
    ],
  );

  // Manual Space Freeze OR pointer hover / context menu auto-pause
  const isOrderFrozen = manualFreeze || pointerOverTable || contextMenu !== null;
  const prevFrozenRef = useRef(false);

  // Capture base order snapshot on transition into frozen state (and populate once first
  // snapshot arrives if frozen while initially empty); release cleanly on unfreeze.
  useEffect(() => {
    if (isOrderFrozen && !prevFrozenRef.current) {
      setFrozenBaseRows(liveBuild.rows);
    } else if (
      isOrderFrozen &&
      liveBuild.rows.length > 0 &&
      (!frozenBaseRows || frozenBaseRows.length === 0)
    ) {
      setFrozenBaseRows(liveBuild.rows);
    } else if (!isOrderFrozen && prevFrozenRef.current) {
      setFrozenBaseRows(null);
    }
    prevFrozenRef.current = isOrderFrozen;
  }, [frozenBaseRows, isOrderFrozen, liveBuild.rows]);

  // If user explicitly changes search/filter/sort/expand/viewMode while frozen, resnap order cleanly
  useEffect(() => {
    if (isOrderFrozen) {
      setFrozenBaseRows(liveBuild.rows);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    viewMode,
    filterChip,
    nav.searchQuery,
    sortBy,
    sortDir,
    expandedGroups,
    tmSettings.backgroundCollapsed,
    systemCollapsed,
  ]);

  const displayedRows = useMemo<ProcessVirtualRow[]>(() => {
    if (isOrderFrozen && frozenBaseRows) {
      return reconcileFrozenProcessRows(frozenBaseRows, liveProcesses);
    }
    return liveBuild.rows;
  }, [frozenBaseRows, isOrderFrozen, liveBuild.rows, liveProcesses]);

  // Virtualized visible slice (`300+` rows smooth)
  const virtualRange = useMemo(
    () =>
      computeVirtualListRange({
        totalCount: displayedRows.length,
        scrollTop,
        viewportHeight,
        rowHeight,
        overscan: 6,
      }),
    [displayedRows.length, rowHeight, scrollTop, viewportHeight],
  );

  const visibleRows = useMemo(
    () => displayedRows.slice(virtualRange.startIndex, virtualRange.endIndex),
    [displayedRows, virtualRange.endIndex, virtualRange.startIndex],
  );

  // Lazy native icon batch loading STRICTLY for visible virtualized rows
  // Guard updates with `mountedRef` (not effect cleanup) so 1s ticks / scrolls never abort
  // in-flight fetches while keys stay in `iconRequestedRef`; clear failed keys to allow retries.
  useEffect(() => {
    if (!tauriEnv || visibleRows.length === 0) return;
    const missing: string[] = [];
    for (const r of visibleRows) {
      const key =
        r.kind === 'group' ? r.iconKey : r.kind === 'process' ? r.entry.iconKey : null;
      if (key && !iconMap[key] && !iconRequestedRef.current.has(key)) {
        iconRequestedRef.current.add(key);
        missing.push(key);
      }
    }
    if (missing.length === 0) return;
    void fetchIconsBatch(missing)
      .then((fetched) => {
        if (!mountedRef.current || !fetched) return;
        const entries = Object.entries(fetched);
        if (entries.length === 0) return;
        setIconMap((prev) => ({ ...prev, ...fetched }));
      })
      .catch(() => {
        for (const key of missing) {
          iconRequestedRef.current.delete(key);
        }
      });
  }, [iconMap, tauriEnv, visibleRows]);

  // Resolve pending `focus_process(pid)` handoff (expand Background/group, resnap if frozen, select & scroll)
  useEffect(() => {
    if (pendingFocusPid === null) {
      focusRefreshAttemptedPidRef.current = null;
      return;
    }
    if (!procSnapshot) return;
    const pid = pendingFocusPid;
    const res = resolveProcessTargetForFocus(pid, procSnapshot.processes, viewMode);
    if (!res.found) {
      if (tauriEnv && focusRefreshAttemptedPidRef.current !== pid) {
        focusRefreshAttemptedPidRef.current = pid;
        void getTaskManagerProcesses(true)
          .then((snap) => {
            if (!mountedRef.current) return;
            if (snap) {
              pushProcessesSample(snap);
            } else {
              focusRefreshAttemptedPidRef.current = null;
              setPendingFocusPid(null);
              showToast(`Процесс PID ${pid} не найден или уже завершён`);
            }
          })
          .catch(() => {
            if (!mountedRef.current) return;
            focusRefreshAttemptedPidRef.current = null;
            setPendingFocusPid(null);
            showToast(`Процесс PID ${pid} не найден или уже завершён`);
          });
        return;
      }
      focusRefreshAttemptedPidRef.current = null;
      setPendingFocusPid(null);
      showToast(`Процесс PID ${pid} не найден или уже завершён`);
      return;
    }
    if (res.category === 'background' && tmSettings.backgroundCollapsed) {
      void updateTmSettings({ backgroundCollapsed: false });
      return;
    }
    if (res.category === 'system' && systemCollapsed) {
      setSystemCollapsed(false);
      return;
    }
    if (res.expandGroupKey && !expandedGroups.has(res.expandGroupKey)) {
      setExpandedGroups((prev) => {
        const next = new Set(prev);
        next.add(res.expandGroupKey!);
        return next;
      });
      return;
    }

    // Match exact child/process row FIRST; only fall back to group header if no process row exists.
    let targetIdx = displayedRows.findIndex((r) => r.kind === 'process' && r.entry.pid === pid);
    if (targetIdx < 0 && isOrderFrozen) {
      const liveHasExact = liveBuild.rows.some(
        (r) =>
          (r.kind === 'process' && r.entry.pid === pid) ||
          (r.kind === 'group' && (r.primaryPid === pid || r.pids.includes(pid))),
      );
      if (liveHasExact) {
        setFrozenBaseRows(liveBuild.rows);
        return;
      }
    }
    if (targetIdx < 0) {
      targetIdx = displayedRows.findIndex(
        (r) => r.kind === 'group' && (r.primaryPid === pid || r.pids.includes(pid)),
      );
    }
    if (targetIdx >= 0) {
      const targetRow = displayedRows[targetIdx];
      setSelectedRowId(targetRow.id);
      setNav((prev) => ({ ...prev, highlightedPid: pid }));
      const nextScrollTop = computeScrollTopForListIndex(
        targetIdx,
        scrollTop,
        viewportHeight,
        rowHeight,
      );
      if (tableScrollRef.current) {
        tableScrollRef.current.scrollTop = nextScrollTop;
        setScrollTop(nextScrollTop);
      }
      focusRefreshAttemptedPidRef.current = null;
      setPendingFocusPid(null);
      focusProcessList();
    }
  }, [
    displayedRows,
    expandedGroups,
    focusProcessList,
    isOrderFrozen,
    liveBuild.rows,
    pendingFocusPid,
    procSnapshot,
    pushProcessesSample,
    rowHeight,
    scrollTop,
    showToast,
    tauriEnv,
    systemCollapsed,
    tmSettings.backgroundCollapsed,
    updateTmSettings,
    viewMode,
    viewportHeight,
  ]);

  // On-demand `get_process_details(pid)` strictly for the selected PID when Details drawer is open
  const helperVm = useMemo(() => deriveHelperViewModel(helperStatus), [helperStatus]);
  helperElevatedRef.current = helperVm.elevatedReady;

  // Clear stale details immediately whenever the inspected PID changes
  useEffect(() => {
    setDetailsData(null);
  }, [detailsPid]);

  useEffect(() => {
    if (!detailsOpen || detailsPid === null) return;
    const entry = liveProcessesRef.current.find((p) => p.pid === detailsPid);
    if (!tauriEnv) {
      if (entry) {
        setDetailsData(createMockProcessDetails(entry, helperVm.elevatedReady));
        // Seed mock sparklines cleanly so drawer looks alive immediately in browser preview
        if (!sparkMapRef.current.has(detailsPid)) {
          const baseMemMb = entry.memBytes / (1024 * 1024);
          sparkMapRef.current.set(
            detailsPid,
            Array.from({ length: 16 }, (_, i) => ({
              cpuPct: Math.max(0, Math.min(100, entry.cpuPct + Math.sin(i * 0.6) * 2.4)),
              memMb: Math.max(1, baseMemMb * (0.97 + (i / 16) * 0.03)),
              gpuPct: Math.max(0, Math.min(100, entry.gpuPct + Math.cos(i * 0.5) * 1.4)),
            })),
          );
          setSparkTick((t) => t + 1);
        }
      } else {
        setDetailsData(null);
      }
      setDetailsLoading(false);
      return;
    }

    let active = true;
    setDetailsData(null);
    setDetailsLoading(true);
    void getProcessDetails(detailsPid)
      .then((det) => {
        if (active) {
          setDetailsData(det);
          setDetailsLoading(false);
        }
      })
      .catch(() => {
        if (active) {
          setDetailsData(null);
          setDetailsLoading(false);
        }
      });
    return () => {
      active = false;
    };
  }, [detailsOpen, detailsPid, helperVm.elevatedReady, tauriEnv]);

  // Clear soft-close fallback banner automatically if the process exited
  useEffect(() => {
    if (!softCloseFallback) return;
    const stillAlive = liveProcesses.some((p) => p.pid === softCloseFallback.pid);
    if (!stillAlive) {
      setSoftCloseFallback(null);
      if (softCloseTimerRef.current !== null) {
        window.clearTimeout(softCloseTimerRef.current);
        softCloseTimerRef.current = null;
      }
    }
  }, [liveProcesses, softCloseFallback]);

  // Window frame actions
  const handleHide = useCallback(() => {
    clearTransientOverlays();
    stopActiveLockScanRef.current(true);
    if (!tauriEnv) {
      setWinState((prev) => ({ ...prev, visible: false }));
      return;
    }
    void hideShellWindow('task_manager').catch(() => {});
  }, [clearTransientOverlays, tauriEnv]);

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

  // Helper management actions
  const runHelperAction = useCallback(
    async (
      kind: 'register' | 'once' | 'unregister' | 'reconnect',
      successMsg: string,
    ): Promise<boolean> => {
      if (helperBusy) return false;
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
                  : helperStatus.taskRegistered
                    ? createMockHelperStatus('admin_scheduled')
                    : helperStatus;
          const elev = mockNext.connected && !mockNext.versionMismatch;
          setHelperStatus(mockNext);
          const nextHist = createMockPerformanceHistory(elev, mockSensorPreset, HISTORY_CAPACITY);
          setHistory(nextHist);
          setTelemetry(nextHist[nextHist.length - 1] ?? null);
          setProcSnapshot(createMockProcessesSnapshot(elev, 312));
          showToast(successMsg);
          return elev;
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
        const ready = next.connected && !next.versionMismatch;
        showToast(ready ? successMsg : next.lastError ?? successMsg);
        return ready;
      } catch (err) {
        showToast(formatIpcError(err));
        return false;
      } finally {
        setHelperBusy(false);
      }
    },
    [helperBusy, helperStatus, mockSensorPreset, showToast, tauriEnv],
  );

  // Safe Windows Explorer restart (`AD-2`, `AD-15`)
  const handleRestartExplorer = useCallback(async () => {
    if (restartingExplorer) return;
    setRestartingExplorer(true);
    try {
      if (!tauriEnv) {
        showToast('Проводник Windows перезапущен · открытые папки сохранены');
        return;
      }
      const report = await restartWindowsExplorer();
      showToast(report.message);
    } catch (err) {
      showToast(formatIpcError(err));
    } finally {
      setRestartingExplorer(false);
    }
  }, [restartingExplorer, showToast, tauriEnv]);

  // Copy helper
  const handleCopyText = useCallback(
    (value: string, label: string) => {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        void navigator.clipboard
          .writeText(value)
          .then(() => showToast(label))
          .catch(() => showToast(label));
      } else {
        showToast(label);
      }
    },
    [showToast],
  );

  // Open file location in Obsidian Explorer (Epic 2 handoff)
  const handleOpenLocation = useCallback(
    (exePath: string) => {
      if (!tauriEnv) {
        showToast(`Открытие в Obsidian Explorer: ${exePath}`);
        return;
      }
      void openLocation(exePath).catch((err) => showToast(formatIpcError(err)));
    },
    [showToast, tauriEnv],
  );

  // Execute a process action (with mock fallback, 1.5s soft-close timer, and FR-13 elevation retry)
  const executeProcessOp = useCallback(
    async (op: PendingProcessOperation) => {
      if (!tauriEnv) {
        // Browser mock simulation exercising all guards & states cleanly
        const current = liveProcessesRef.current.find((p) => p.pid === op.pid);
        if (current?.isSelfProtected) {
          showToast('Защищённый системный процесс PrismBar');
          return;
        }
        if (current?.isPpl) {
          showToast('Защищено ядром Windows / античитом');
          return;
        }
        if (!helperVm.elevatedReady && (current?.isCritical || op.pid === 1120)) {
          pendingOpRef.current = op;
          modalOpenRef.current = true;
          setModalState({
            kind: 'elevation_required',
            processName: op.name,
            pid: op.pid,
            actionLabel: actionLabelRu(op),
          });
          return;
        }
        if (op.kind === 'soft_kill' && op.hasVisibleWindow && current?.isHung) {
          showToast(`Запрос закрытия отправлен «${op.name}» (ожидание 1.5 с)…`);
          setSoftCloseFallback({ pid: op.pid, name: op.name, readyForForce: false });
          if (softCloseTimerRef.current !== null) window.clearTimeout(softCloseTimerRef.current);
          softCloseTimerRef.current = window.setTimeout(() => {
            setSoftCloseFallback({ pid: op.pid, name: op.name, readyForForce: true });
          }, 1500);
          return;
        }
        if (op.kind === 'soft_kill' || op.kind === 'force_kill' || op.kind === 'kill_tree') {
          const removeSet = new Set(op.kind === 'kill_tree' ? op.pids : [op.pid]);
          setProcSnapshot((prev) =>
            prev
              ? {
                  ...prev,
                  totalCount: Math.max(0, prev.processes.length - removeSet.size),
                  processes: prev.processes.filter((p) => !removeSet.has(p.pid)),
                }
              : prev,
          );
          if (detailsPid !== null && removeSet.has(detailsPid)) {
            setDetailsOpen(false);
          }
          setSoftCloseFallback((cur) => (cur && removeSet.has(cur.pid) ? null : cur));
          setLockReleasingPid((cur) => (cur !== null && removeSet.has(cur) ? null : cur));
          if (op.postKillLockTarget) {
            const currentLockState = lockScanStateRef.current;
            if (currentLockState) {
              const nextHolders = currentLockState.holders.filter((h) => !removeSet.has(h.pid));
              if (nextHolders.length === 0) {
                setLockReleasedJustNow(true);
              }
              setLockScanState({
                ...currentLockState,
                holders: nextHolders,
                done: true,
                timedOut: false,
                phase: 'done',
              });
            }
          }
          showToast(`Процесс «${op.name}» снят`);
          return;
        }
        if (op.kind === 'suspend_resume') {
          const nextSusp = Boolean(op.suspend);
          setProcSnapshot((prev) =>
            prev
              ? {
                  ...prev,
                  processes: prev.processes.map((p) =>
                    p.pid === op.pid ? { ...p, isSuspended: nextSusp } : p,
                  ),
                }
              : prev,
          );
          setDetailsData((prev) => (prev && prev.pid === op.pid ? { ...prev, isSuspended: nextSusp } : prev));
          showToast(
            nextSusp
              ? `Процесс «${op.name}» приостановлен`
              : `Процесс «${op.name}» возобновлён`,
          );
          return;
        }
        if (op.kind === 'set_priority' && op.priority) {
          setDetailsData((prev) =>
            prev && prev.pid === op.pid ? { ...prev, priority: op.priority ?? null } : prev,
          );
          showToast(`Приоритет «${op.name}» обновлён`);
          return;
        }
        if (op.kind === 'restart') {
          showToast(`Процесс «${op.name}» перезапущен (обычные права)`);
          return;
        }
        return;
      }

      try {
        let res: ProcessActionResult;
        switch (op.kind) {
          case 'soft_kill':
            if (op.hasVisibleWindow && op.hwnd) {
              res = await tmSoftCloseProcess(op.pid, op.hwnd);
              if (res.ok) {
                showToast(`Запрос закрытия отправлен «${op.name}»`);
                setSoftCloseFallback({ pid: op.pid, name: op.name, readyForForce: false });
                if (softCloseTimerRef.current !== null) {
                  window.clearTimeout(softCloseTimerRef.current);
                }
                softCloseTimerRef.current = window.setTimeout(() => {
                  void (async () => {
                    let procs = liveProcessesRef.current;
                    try {
                      const fresh = await getTaskManagerProcesses(true);
                      if (mountedRef.current && fresh) {
                        pushProcessesSample(fresh);
                        procs = fresh.processes;
                      }
                    } catch {
                      // fall back to latest snapshot
                    }
                    if (!mountedRef.current) return;
                    const stillAlive = procs.some((p) => p.pid === op.pid);
                    if (stillAlive) {
                      setSoftCloseFallback({ pid: op.pid, name: op.name, readyForForce: true });
                    } else {
                      setSoftCloseFallback(null);
                    }
                  })();
                }, 1500);
                return;
              }
            } else {
              res = await tmKillProcess(op.pid);
            }
            break;
          case 'force_kill':
            res = await tmKillProcess(op.pid);
            setSoftCloseFallback((cur) => (cur?.pid === op.pid ? null : cur));
            break;
          case 'kill_tree':
            res = await tmKillProcessTree(
              op.pid,
              op.pids.filter((x) => x !== op.pid),
            );
            setSoftCloseFallback((cur) => (cur && op.pids.includes(cur.pid) ? null : cur));
            break;
          case 'suspend_resume':
            res = await tmSuspendResumeProcess(op.pid, Boolean(op.suspend));
            break;
          case 'set_priority':
            res = await tmSetProcessPriority(op.pid, op.priority ?? 'normal');
            break;
          case 'restart':
            res = await tmRestartProcess(op.pid);
            break;
        }

        if (res.ok) {
          showToast(res.message);
          setLockReleasingPid((cur) => (cur === op.pid ? null : cur));
          if (op.postKillLockTarget) {
            const verifyTarget = op.postKillLockTarget;
            if (lockPostReleaseTimerRef.current !== null) {
              window.clearTimeout(lockPostReleaseTimerRef.current);
            }
            lockPostReleaseTimerRef.current = window.setTimeout(() => {
              lockPostReleaseTimerRef.current = null;
              if (!mountedRef.current) return;
              void startLockScanRef.current(verifyTarget, { markReleasedOnFree: true });
            }, 220);
          }
          if (op.kind === 'set_priority' && op.priority && detailsPid === op.pid) {
            setDetailsData((prev) => (prev ? { ...prev, priority: op.priority ?? null } : prev));
          }
          if (op.kind === 'suspend_resume' && detailsPid === op.pid) {
            setDetailsData((prev) =>
              prev ? { ...prev, isSuspended: Boolean(op.suspend) } : prev,
            );
          }
          return;
        }

        if (res.errorCode === 'access_denied' && !helperVm.elevatedReady) {
          setLockReleasingPid((cur) => (cur === op.pid ? null : cur));
          pendingOpRef.current = op;
          modalOpenRef.current = true;
          setModalState({
            kind: 'elevation_required',
            processName: op.name,
            pid: op.pid,
            actionLabel: actionLabelRu(op),
          });
          return;
        }

        setLockReleasingPid((cur) => (cur === op.pid ? null : cur));
        showToast(formatProcessActionErrorRu(res.errorCode, res.message));
      } catch (err) {
        setLockReleasingPid((cur) => (cur === op.pid ? null : cur));
        showToast(formatIpcError(err));
      }
    },
    [detailsPid, helperVm.elevatedReady, pushProcessesSample, showToast, tauriEnv],
  );

  // Guarded entry point: enforces SelfProtected, PPL, and Critical OS confirmation modal
  const requestProcessOp = useCallback(
    (
      op: PendingProcessOperation,
      flags: { isSelfProtected: boolean; isCritical: boolean; isPpl: boolean },
    ) => {
      if (flags.isSelfProtected) {
        showToast('Защищённый системный процесс PrismBar');
        return;
      }
      const needsCriticalGuard =
        (flags.isCritical || isCriticalOsProcess(op.rawName)) &&
        (op.kind === 'soft_kill' ||
          op.kind === 'force_kill' ||
          op.kind === 'kill_tree' ||
          (op.kind === 'suspend_resume' && op.suspend) ||
          op.kind === 'restart');
      if (needsCriticalGuard) {
        pendingOpRef.current = op;
        modalOpenRef.current = true;
        setModalState({
          kind: 'critical_os',
          processName: op.name,
          rawName: op.rawName || op.name,
          pid: op.pid,
          actionLabel: actionLabelRu(op),
        });
        return;
      }
      if (flags.isPpl) {
        showToast('Защищено ядром Windows / античитом');
        return;
      }
      void executeProcessOp(op);
    },
    [executeProcessOp, showToast],
  );

  const selectedRow = useMemo(
    () => displayedRows.find((r) => r.id === selectedRowId),
    [displayedRows, selectedRowId],
  );

  const buildOpFromRow = useCallback(
    (
      row: ProcessVirtualRow,
      kind: PendingProcessOperation['kind'],
      extra?: { suspend?: boolean; priority?: ProcessPriorityLevel },
    ): { op: PendingProcessOperation; flags: { isSelfProtected: boolean; isCritical: boolean; isPpl: boolean } } | null => {
      if (row.kind === 'section') return null;
      if (row.kind === 'group') {
        return {
          op: {
            kind,
            pid: row.primaryPid,
            pids: row.pids,
            hwnd: row.hwnd,
            hasVisibleWindow: row.category === 'apps' && row.hwnd !== null,
            name: row.name,
            rawName: row.rawName,
            ...extra,
          },
          flags: {
            isSelfProtected: row.isSelfProtected,
            isCritical: row.isCritical,
            isPpl: row.isPpl,
          },
        };
      }
      return {
        op: {
          kind,
          pid: row.entry.pid,
          pids: [row.entry.pid],
          hwnd: row.entry.hwnd,
          hasVisibleWindow: row.entry.hasVisibleWindow,
          name: row.entry.name,
          rawName: row.entry.rawName,
          ...extra,
        },
        flags: {
          isSelfProtected: row.entry.isSelfProtected,
          isCritical: row.entry.isCritical,
          isPpl: row.entry.isPpl,
        },
      };
    },
    [],
  );

  const openDetailsForRow = useCallback((row: ProcessVirtualRow) => {
    const pid = getRowPrimaryPid(row);
    if (pid === null) return;
    setSelectedRowId(row.id);
    setDetailsPid(pid);
    setDetailsOpen(true);
    setNav((prev) => ({ ...prev, highlightedPid: pid }));
  }, []);

  const toggleGroupExpanded = useCallback((groupKey: string, force?: boolean) => {
    setExpandedGroups((prev) => {
      const next = new Set(prev);
      const currently = next.has(groupKey);
      const target = force !== undefined ? force : !currently;
      if (target) next.add(groupKey);
      else next.delete(groupKey);
      return next;
    });
  }, []);

  const handleSortClick = useCallback(
    (col: ProcessSortColumn) => {
      if (sortBy === col) {
        setSortDir((d) => (d === 'asc' ? 'desc' : 'asc'));
      } else {
        setSortBy(col);
        setSortDir(defaultProcessSortDir(col));
      }
    },
    [sortBy],
  );

  const toggleManualFreeze = useCallback(() => {
    setManualFreeze((prev) => {
      const next = !prev;
      showToast(
        next ? 'Заморозка списка активна — порядок строк зафиксирован' : 'Обновление порядка строк возобновлено',
      );
      return next;
    });
  }, [showToast]);

  // Global keyboard shortcuts (cascading Esc, 1-3, Ctrl+Tab, Ctrl+L, Ctrl+F, /, Space Freeze, Del/Shift+Del, arrows, type-anywhere)
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const el = event.target as HTMLElement | null;
      const isEditingInput = Boolean(
        el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable),
      );
      const isInteractiveWidget = Boolean(
        el &&
          (el.tagName === 'BUTTON' ||
            el.tagName === 'A' ||
            el.tagName === 'SELECT' ||
            Boolean(
              el.closest(
                'button, a, select, [role="button"], [role="tab"], [role="switch"], [role="menuitem"]',
              ),
            )),
      );
      const action = resolveTaskManagerShortcut(
        {
          key: event.key,
          ctrlKey: event.ctrlKey,
          shiftKey: event.shiftKey,
          altKey: event.altKey,
          metaKey: event.metaKey,
          isEditingInput,
          isInteractiveWidget,
        },
        {
          activeSection: nav.section,
          searchQuery: nav.searchQuery,
          hasOpenPopover: helperPanelOpen,
          hasOpenModal: modalState !== null || tier3ModalOpen || startupModalOpen,
          hasOpenContextMenu: contextMenu !== null || startupContextMenuOpen,
          hasOpenDetails: detailsOpen,
        },
      );
      if (!action) return;
      event.preventDefault();

      switch (action.type) {
        case 'switch_section':
          setNav((prev) => ({ ...prev, section: action.section }));
          if (action.section === 'locks') {
            focusLockInput();
          }
          break;
        case 'focus_lock_input':
          focusLockInput();
          break;
        case 'focus_search': {
          const inp = searchInputRef.current;
          if (inp) {
            inp.focus({ preventScroll: true });
            inp.select();
          }
          break;
        }
        case 'type_to_search': {
          const inp = searchInputRef.current;
          if (inp) {
            inp.focus({ preventScroll: true });
          }
          setNav((prev) => ({ ...prev, searchQuery: prev.searchQuery + action.char }));
          requestAnimationFrame(() => {
            const cur = searchInputRef.current;
            if (cur && document.activeElement === cur) {
              const end = cur.value.length;
              cur.setSelectionRange(end, end);
            }
          });
          break;
        }
        case 'toggle_freeze':
          toggleManualFreeze();
          break;
        case 'move_selection': {
          const curIdx = displayedRows.findIndex((r) => r.id === selectedRowId);
          const nextIdx = findSelectableRowIndex(displayedRows, curIdx, action.delta);
          if (nextIdx >= 0) {
            const nextRow = displayedRows[nextIdx];
            setSelectedRowId(nextRow.id);
            const pid = getRowPrimaryPid(nextRow);
            if (pid !== null) {
              setNav((prev) => ({ ...prev, highlightedPid: pid }));
              if (detailsOpen) setDetailsPid(pid);
            }
            const nextScroll = computeScrollTopForListIndex(
              nextIdx,
              scrollTop,
              viewportHeight,
              rowHeight,
            );
            if (tableScrollRef.current && nextScroll !== scrollTop) {
              tableScrollRef.current.scrollTop = nextScroll;
              setScrollTop(nextScroll);
            }
          }
          break;
        }
        case 'expand_group':
          if (selectedRow?.kind === 'group' && !selectedRow.expanded) {
            toggleGroupExpanded(selectedRow.groupKey, true);
          }
          break;
        case 'collapse_group':
          if (selectedRow?.kind === 'group' && selectedRow.expanded) {
            toggleGroupExpanded(selectedRow.groupKey, false);
          } else if (selectedRow?.kind === 'process' && selectedRow.parentGroupKey) {
            toggleGroupExpanded(selectedRow.parentGroupKey, false);
            setSelectedRowId(selectedRow.parentGroupKey);
          }
          break;
        case 'open_details':
          if (selectedRow && selectedRow.kind !== 'section') {
            openDetailsForRow(selectedRow);
          }
          break;
        case 'soft_kill':
          if (selectedRow) {
            const built = buildOpFromRow(selectedRow, 'soft_kill');
            if (built) requestProcessOp(built.op, built.flags);
          }
          break;
        case 'kill_tree':
          if (selectedRow) {
            const built = buildOpFromRow(selectedRow, 'kill_tree');
            if (built) requestProcessOp(built.op, built.flags);
          }
          break;
        case 'close_modal':
          if (tier3ModalOpen) {
            if (!sensorBusy) {
              setTier3ModalOpen(false);
              setTier3Error(null);
            }
          } else if (modalState !== null) {
            if (!helperBusy) {
              modalOpenRef.current = false;
              setModalState(null);
              pendingOpRef.current = null;
              pendingStartupOpRef.current = null;
              if (nav.section === 'processes') {
                focusProcessList();
              }
            }
          } else if (startupModalOpen) {
            setStartupOverlayResetSeq((n) => n + 1);
          }
          break;
        case 'close_context_menu':
          if (contextMenu !== null) {
            contextMenuOpenRef.current = false;
            setContextMenu(null);
            focusProcessList();
          }
          if (startupContextMenuOpen) {
            setStartupOverlayResetSeq((n) => n + 1);
          }
          break;
        case 'close_popover':
          setHelperPanelOpen(false);
          focusProcessList();
          break;
        case 'clear_search':
          setNav((prev) => ({ ...prev, searchQuery: '' }));
          focusProcessList();
          break;
        case 'close_details':
          setDetailsOpen(false);
          focusProcessList();
          break;
        case 'hide_window':
          handleHide();
          break;
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    buildOpFromRow,
    contextMenu,
    detailsOpen,
    displayedRows,
    focusLockInput,
    focusProcessList,
    handleHide,
    helperBusy,
    helperPanelOpen,
    modalState,
    nav.searchQuery,
    nav.section,
    openDetailsForRow,
    requestProcessOp,
    rowHeight,
    scrollTop,
    selectedRow,
    selectedRowId,
    sensorBusy,
    startupContextMenuOpen,
    startupModalOpen,
    tier3ModalOpen,
    toggleGroupExpanded,
    toggleManualFreeze,
    viewportHeight,
  ]);

  // Context menu action dispatcher
  const handleContextAction = useCallback(
    (action: ProcessContextActionId) => {
      if (!contextMenu) return;
      const t = contextMenu.target;
      const row = displayedRows.find(
        (r) =>
          (r.kind === 'group' && r.primaryPid === t.pid && t.isGroup) ||
          (r.kind === 'process' && r.entry.pid === t.pid),
      );
      switch (action) {
        case 'details':
          setDetailsPid(t.pid);
          setDetailsOpen(true);
          break;
        case 'open-location':
          if (t.exePath) handleOpenLocation(t.exePath);
          break;
        case 'suspend-resume':
          requestProcessOp(
            {
              kind: 'suspend_resume',
              pid: t.pid,
              pids: t.pids,
              hwnd: null,
              hasVisibleWindow: false,
              name: t.name,
              rawName: t.rawName,
              suspend: !t.isSuspended,
            },
            { isSelfProtected: t.isSelfProtected, isCritical: t.isCritical, isPpl: t.isPpl },
          );
          break;
        case 'restart':
          requestProcessOp(
            {
              kind: 'restart',
              pid: t.pid,
              pids: [t.pid],
              hwnd: null,
              hasVisibleWindow: false,
              name: t.name,
              rawName: t.rawName,
            },
            { isSelfProtected: t.isSelfProtected, isCritical: t.isCritical, isPpl: t.isPpl },
          );
          break;
        case 'copy-pid':
          handleCopyText(String(t.pid), `PID ${t.pid} скопирован`);
          break;
        case 'copy-path':
          if (t.exePath) handleCopyText(t.exePath, 'Путь файла скопирован');
          break;
        case 'soft-kill': {
          const built = row ? buildOpFromRow(row, 'soft_kill') : null;
          if (built) requestProcessOp(built.op, built.flags);
          else {
            requestProcessOp(
              {
                kind: 'soft_kill',
                pid: t.pid,
                pids: t.pids,
                hwnd: null,
                hasVisibleWindow: false,
                name: t.name,
                rawName: t.rawName,
              },
              { isSelfProtected: t.isSelfProtected, isCritical: t.isCritical, isPpl: t.isPpl },
            );
          }
          break;
        }
        case 'kill-tree': {
          const built = row ? buildOpFromRow(row, 'kill_tree') : null;
          if (built) requestProcessOp(built.op, built.flags);
          else {
            requestProcessOp(
              {
                kind: 'kill_tree',
                pid: t.pid,
                pids: t.pids,
                hwnd: null,
                hasVisibleWindow: false,
                name: t.name,
                rawName: t.rawName,
              },
              { isSelfProtected: t.isSelfProtected, isCritical: t.isCritical, isPpl: t.isPpl },
            );
          }
          break;
        }
      }
      contextMenuOpenRef.current = false;
      if (!modalOpenRef.current) {
        focusProcessList();
      }
    },
    [
      buildOpFromRow,
      contextMenu,
      displayedRows,
      focusProcessList,
      handleCopyText,
      handleOpenLocation,
      requestProcessOp,
    ],
  );

  const handleContextPriority = useCallback(
    (priority: ProcessPriorityLevel) => {
      if (!contextMenu) return;
      const t = contextMenu.target;
      requestProcessOp(
        {
          kind: 'set_priority',
          pid: t.pid,
          pids: [t.pid],
          hwnd: null,
          hasVisibleWindow: false,
          name: t.name,
          rawName: t.rawName,
          priority,
        },
        { isSelfProtected: t.isSelfProtected, isCritical: t.isCritical, isPpl: t.isPpl },
      );
      contextMenuOpenRef.current = false;
      if (!modalOpenRef.current) {
        focusProcessList();
      }
    },
    [contextMenu, focusProcessList, requestProcessOp],
  );

  // Selected Details drawer process entry + sparkline history
  const detailsEntry = useMemo<ProcessEntry | null>(() => {
    if (detailsPid === null) return null;
    const live = liveProcesses.find((p) => p.pid === detailsPid);
    if (live) return live;
    // Fallback to frozen row entry if process exited while frozen
    const frozenRow = displayedRows.find(
      (r) => r.kind === 'process' && r.entry.pid === detailsPid,
    );
    if (frozenRow && frozenRow.kind === 'process') return frozenRow.entry;
    return null;
  }, [detailsPid, displayedRows, liveProcesses]);

  const detailsExited = useMemo(
    () =>
      detailsPid !== null &&
      liveProcesses.length > 0 &&
      !liveProcesses.some((p) => p.pid === detailsPid),
    [detailsPid, liveProcesses],
  );

  const detailsGroupPids = useMemo<number[] | null>(() => {
    if (selectedRow?.kind === 'group' && selectedRow.primaryPid === detailsPid) {
      return selectedRow.pids;
    }
    return null;
  }, [detailsPid, selectedRow]);

  const detailsSparkHistory = useMemo<ProcessSparkSample[]>(() => {
    void sparkTick;
    if (detailsPid === null) return [];
    return sparkMapRef.current.get(detailsPid) ?? [];
  }, [detailsPid, sparkTick]);

  const stripCells = useMemo(
    () => buildTelemetryStripCells(telemetry, helperVm.elevatedReady),
    [telemetry, helperVm.elevatedReady],
  );

  const activeSectionMeta = useMemo(
    () => TASK_MANAGER_SECTIONS.find((s) => s.id === nav.section) ?? TASK_MANAGER_SECTIONS[0],
    [nav.section],
  );

  // Performance workspace & 3-tier Sensor Layer handlers (Story 3.3)
  const applyMockSensorPreset = useCallback(
    (preset: MockSensorPreset) => {
      setMockSensorPreset(preset);
      const nextSensors = createMockSensorLayer(helperVm.elevatedReady, preset);
      const patchSnap = (snap: UnifiedTelemetrySnapshot): UnifiedTelemetrySnapshot => ({
        ...snap,
        cpuTempC: nextSensors.cpuTempC,
        nvmeTempC: nextSensors.nvmeTemps[0]?.tempC ?? null,
        sensors: nextSensors,
      });
      setTelemetry((prev) => (prev ? patchSnap(prev) : prev));
      setHistory((prev) => prev.map(patchSnap));
    },
    [helperVm.elevatedReady],
  );

  const handleResetNetworkSession = useCallback(async () => {
    if (!tauriEnv) {
      const now = Date.now();
      const patchNet = (snap: UnifiedTelemetrySnapshot): UnifiedTelemetrySnapshot => ({
        ...snap,
        network: {
          ...snap.network,
          sessionRxBytes: 0,
          sessionTxBytes: 0,
          sessionStartedAtMs: now,
        },
      });
      setTelemetry((prev) => (prev ? patchNet(prev) : prev));
      setHistory((prev) => prev.map(patchNet));
      showToast('Счётчик сетевого трафика сброшен');
      return;
    }
    try {
      const freshNet = await resetNetworkSession();
      setTelemetry((prev) => (prev ? { ...prev, network: freshNet } : prev));
      setHistory((prev) =>
        prev.length === 0
          ? prev
          : prev.map((item, idx) =>
              idx === prev.length - 1 ? { ...item, network: freshNet } : item,
            ),
      );
      showToast('Счётчик сетевого трафика сброшен');
    } catch (err) {
      showToast(formatIpcError(err));
    }
  }, [showToast, tauriEnv]);

  const handleSelectSensorTier = useCallback(
    async (tier: SensorTierMode) => {
      const normalized = normalizeSensorTierMode(tier);
      await updateTmSettings({ sensorTier: normalized });
      if (!tauriEnv) {
        const nextPreset: MockSensorPreset =
          normalized === 'tier1'
            ? 'tier1'
            : normalized === 'tier3'
              ? 'tier3_pawnio'
              : mockSensorPreset === 'tier2_hwinfo'
                ? 'tier2_hwinfo'
                : 'tier2_absent';
        applyMockSensorPreset(nextPreset);
        showToast(
          normalized === 'tier1'
            ? 'Уровень датчиков: Штатные (без сторонних драйверов)'
            : normalized === 'tier3'
              ? 'Уровень датчиков: Полные (PawnIO)'
              : 'Уровень датчиков: Расширенные (HWiNFO / LHM)',
        );
        return;
      }
      try {
        const fresh = await getUnifiedTelemetry(true);
        if (mountedRef.current && fresh) {
          pushTelemetrySample(fresh);
        }
      } catch {
        // live poller will update on next tick
      }
    },
    [applyMockSensorPreset, mockSensorPreset, pushTelemetrySample, showToast, tauriEnv, updateTmSettings],
  );

  const handleConfirmInstallTier3 = useCallback(
    async (elevationChoice?: 'register' | 'once') => {
      if (sensorBusy) return;
      setSensorBusy(true);
      setTier3Error(null);
      try {
        let isElevated = helperVm.elevatedReady;
        if (!isElevated) {
          if (!elevationChoice) {
            setTier3Error('Для установки модуля PawnIO требуется Привилегированный помощник');
            return;
          }
          isElevated = await runHelperAction(
            elevationChoice,
            elevationChoice === 'register'
              ? 'Режим администратора включён без повторных окон UAC'
              : 'Разовый сеанс администратора запущен',
          );
          if (!isElevated) {
            setTier3Error('Привилегированный помощник не запущен. Установка PawnIO отменена.');
            return;
          }
        }

        if (!tauriEnv) {
          applyMockSensorPreset('tier3_pawnio');
          await updateTmSettings({ sensorTier: 'tier3' });
          setTier3ModalOpen(false);
          showToast('Модуль PawnIO проверен и подключён (Уровень 3)');
          return;
        }

        const res = await installTier3Sensor();
        await updateTmSettings({ sensorTier: 'tier3' });
        const [freshTel, freshSensors] = await Promise.all([
          getUnifiedTelemetry(true).catch(() => null),
          getSensorLayerStatus().catch(() => null),
        ]);
        if (mountedRef.current && freshTel) {
          pushTelemetrySample(
            freshSensors ? { ...freshTel, sensors: freshSensors } : freshTel,
          );
        }
        setTier3ModalOpen(false);
        showToast(
          res.rebootRequired
            ? 'PawnIO установлен — требуется перезагрузка Windows для активации'
            : 'Модуль PawnIO проверен (SHA-256 + подпись) и подключён',
        );
      } catch (err) {
        if (mountedRef.current) {
          setTier3Error(formatIpcError(err));
        }
      } finally {
        if (mountedRef.current) {
          setSensorBusy(false);
        }
      }
    },
    [
      applyMockSensorPreset,
      helperVm.elevatedReady,
      pushTelemetrySample,
      runHelperAction,
      sensorBusy,
      showToast,
      tauriEnv,
      updateTmSettings,
    ],
  );

  const handleUninstallTier3 = useCallback(async () => {
    if (sensorBusy) return;
    setSensorBusy(true);
    try {
      if (!tauriEnv) {
        applyMockSensorPreset('tier2_absent');
        await updateTmSettings({ sensorTier: 'tier2' });
        showToast('Модуль PawnIO удалён из системы');
        return;
      }
      const res = await uninstallTier3Sensor();
      await updateTmSettings({ sensorTier: 'tier2' });
      const freshTel = await getUnifiedTelemetry(true).catch(() => null);
      if (mountedRef.current && freshTel) {
        pushTelemetrySample(freshTel);
      }
      showToast(
        res.rebootRequired
          ? 'Модуль PawnIO удалён — для завершения выгрузки перезагрузите Windows'
          : 'Модуль PawnIO удалён из системы',
      );
    } catch (err) {
      showToast(formatIpcError(err));
    } finally {
      if (mountedRef.current) {
        setSensorBusy(false);
      }
    }
  }, [applyMockSensorPreset, pushTelemetrySample, sensorBusy, showToast, tauriEnv, updateTmSettings]);

  const handleLockShowInProcesses = useCallback(
    (pid: number) => {
      if (!tauriEnv) {
        applyHandoff({ kind: 'focus_process', pid });
        return;
      }
      void focusProcess(pid).catch(() => {
        applyHandoff({ kind: 'focus_process', pid });
      });
    },
    [applyHandoff, tauriEnv],
  );

  const handleLockKillAndRelease = useCallback(
    (holder: LockHolder) => {
      if (holder.isSelfProtected) {
        showToast('Защищённый системный процесс PrismBar');
        return;
      }
      if (holder.isPpl) {
        showToast('Защищено ядром Windows / античитом');
        return;
      }
      const isCrit = holder.isCritical || isCriticalOsProcess(holder.rawName || holder.name);
      if (!isCrit) {
        setLockReleasingPid(holder.pid);
      }
      requestProcessOp(
        {
          kind: 'force_kill',
          pid: holder.pid,
          pids: [holder.pid],
          hwnd: holder.hwnd,
          hasVisibleWindow: holder.hasVisibleWindow,
          name: holder.name,
          rawName: holder.rawName || holder.name,
          postKillLockTarget: lockScanState?.target,
        },
        {
          isSelfProtected: holder.isSelfProtected,
          isCritical: holder.isCritical,
          isPpl: holder.isPpl,
        },
      );
    },
    [lockScanState?.target, requestProcessOp, showToast],
  );

  const handleLockElevateAndRescan = useCallback(
    (mode: 'register' | 'once') => {
      const msg =
        mode === 'register'
          ? 'Режим администратора включён без повторных окон UAC'
          : 'Разовый сеанс администратора запущен';
      void runHelperAction(mode, msg).then((ok) => {
        if (!ok || !mountedRef.current) return;
        const parsed = parseLockTargetInput(nav.lockTargetInput);
        const targetToRescan =
          lockScanState?.target ?? (parsed.ok ? parsed.target : null);
        if (targetToRescan) {
          void startLockScan(targetToRescan);
        }
      });
    },
    [lockScanState?.target, nav.lockTargetInput, runHelperAction, startLockScan],
  );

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

  // ==================== STORY 3.5: 4-SOURCE STARTUP MANAGER HANDLERS ====================

  const loadStartupEntries = useCallback(async () => {
    const gen = ++startupLoadGenRef.current;
    if (!tauriEnv) {
      setStartupSnapshot((prev) =>
        prev ??
        createMockStartupSnapshot(
          helperElevatedRef.current,
          previewDefaults.startupState ?? 'populated',
        ),
      );
      return;
    }
    startupInFlightLoadsRef.current += 1;
    setStartupLoading(true);
    try {
      const snap = await tmListStartupEntries();
      if (mountedRef.current && startupLoadGenRef.current === gen && snap) {
        setStartupSnapshot(snap);
      }
    } catch (err) {
      if (mountedRef.current && startupLoadGenRef.current === gen) {
        showToast(formatIpcError(err));
      }
    } finally {
      startupInFlightLoadsRef.current = Math.max(0, startupInFlightLoadsRef.current - 1);
      if (mountedRef.current && startupInFlightLoadsRef.current === 0) {
        setStartupLoading(false);
      }
    }
  }, [previewDefaults.startupState, showToast, tauriEnv]);

  const acknowledgeStartupNewSilently = useCallback(() => {
    startupLoadGenRef.current += 1;
    if (!tauriEnv) {
      setStartupSnapshot((prev) =>
        prev && prev.newCount > 0
          ? {
              ...prev,
              newCount: 0,
              entries: prev.entries.map((e) => (e.isNew ? { ...e, isNew: false } : e)),
            }
          : prev,
      );
      return;
    }
    void tmAcknowledgeStartupNew(null)
      .then(() => {
        if (!mountedRef.current) return;
        startupLoadGenRef.current += 1;
        setStartupSnapshot((prev) =>
          prev && prev.newCount > 0
            ? {
                ...prev,
                newCount: 0,
                entries: prev.entries.map((e) => (e.isNew ? { ...e, isNew: false } : e)),
              }
            : prev,
        );
      })
      .catch(() => {});
  }, [tauriEnv]);
  acknowledgeStartupNewSilentlyRef.current = acknowledgeStartupNewSilently;

  const handleAcknowledgeStartupNew = useCallback(() => {
    acknowledgeStartupNewSilently();
    showToast('Метки новых записей сброшены');
  }, [acknowledgeStartupNewSilently, showToast]);

  // Load Startup entries on-demand when entering `Автозагрузка`; acknowledge `Новая запись` on leaving
  useEffect(() => {
    const prev = prevSectionRef.current;
    prevSectionRef.current = nav.section;
    if (prev === 'startup' && nav.section !== 'startup' && startupNewCountRef.current > 0) {
      acknowledgeStartupNewSilently();
    }
    if (nav.section === 'startup' && winState.visible && tauriEnv) {
      void loadStartupEntries();
    }
  }, [acknowledgeStartupNewSilently, loadStartupEntries, nav.section, tauriEnv, winState.visible]);

  // Lazy native icon loading for Startup Manager rows
  useEffect(() => {
    if (!tauriEnv || !startupSnapshot?.entries?.length) return;
    const missing: string[] = [];
    for (const entry of startupSnapshot.entries) {
      if (entry.iconKey && !iconMap[entry.iconKey] && !iconRequestedRef.current.has(entry.iconKey)) {
        iconRequestedRef.current.add(entry.iconKey);
        missing.push(entry.iconKey);
      }
    }
    if (missing.length === 0) return;
    void fetchIconsBatch(missing)
      .then((fetched) => {
        if (!mountedRef.current || !fetched) return;
        if (Object.keys(fetched).length > 0) {
          setIconMap((prev) => ({ ...prev, ...fetched }));
        }
      })
      .catch(() => {
        for (const key of missing) {
          iconRequestedRef.current.delete(key);
        }
      });
  }, [iconMap, startupSnapshot?.entries, tauriEnv]);

  const setStartupEntryBusy = useCallback((id: string, busy: boolean) => {
    setStartupBusyIds((prev) => {
      const next = new Set(prev);
      if (busy) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);

  const promptStartupElevation = useCallback(
    (op: PendingStartupOperation, title: string, subjectSub: string, actionLabel: string) => {
      pendingOpRef.current = null;
      pendingStartupOpRef.current = op;
      modalOpenRef.current = true;
      setModalState({
        kind: 'elevation_required',
        processName: title,
        pid: null,
        subjectSub,
        actionLabel,
      });
    },
    [],
  );

  const handleToggleStartupEntry = useCallback(
    async (entry: StartupEntry, nextEnabled: boolean, elevatedOverride = false) => {
      const isElevatedNow = elevatedOverride || helperVm.elevatedReady;
      if (!tauriEnv) {
        if (entry.requiresElevation && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'toggle', entry, nextEnabled },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            nextEnabled ? 'Включить в автозагрузке' : 'Отключить в автозагрузке',
          );
          return;
        }
        startupLoadGenRef.current += 1;
        setStartupSnapshot((prev) =>
          prev
            ? {
                ...prev,
                entries: prev.entries.map((e) =>
                  e.id === entry.id ? { ...e, enabled: nextEnabled } : e,
                ),
              }
            : prev,
        );
        showToast(
          nextEnabled
            ? `${entry.name}: включено в автозагрузке`
            : `${entry.name}: отключено (обратимо)`,
        );
        return;
      }

      startupLoadGenRef.current += 1;
      setStartupEntryBusy(entry.id, true);
      try {
        const res = await tmToggleStartupEntry(entry.id, nextEnabled);
        if (res.elevationRequired && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'toggle', entry, nextEnabled },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            nextEnabled ? 'Включить в автозагрузке' : 'Отключить в автозагрузке',
          );
          return;
        }
        if (res.ok) {
          startupLoadGenRef.current += 1;
          setStartupSnapshot((prev) =>
            prev
              ? {
                  ...prev,
                  entries: prev.entries.map((e) =>
                    e.id === entry.id ? { ...e, enabled: nextEnabled } : e,
                  ),
                }
              : prev,
          );
          showToast(
            nextEnabled
              ? `${entry.name}: включено в автозагрузке`
              : `${entry.name}: отключено (обратимо)`,
          );
        } else {
          showToast(res.message || 'Не удалось изменить состояние автозагрузки');
        }
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        if (mountedRef.current) {
          setStartupEntryBusy(entry.id, false);
        }
      }
    },
    [helperVm.elevatedReady, promptStartupElevation, setStartupEntryBusy, showToast, tauriEnv],
  );

  const handleEditStartupArgs = useCallback(
    async (entry: StartupEntry, nextArgs: string, elevatedOverride = false): Promise<boolean> => {
      const isElevatedNow = elevatedOverride || helperVm.elevatedReady;
      if (!tauriEnv) {
        if (entry.requiresElevation && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'edit_args', entry, nextArgs },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            'Изменить аргументы запуска',
          );
          return false;
        }
        startupLoadGenRef.current += 1;
        const quotedTarget = entry.targetPath.includes(' ')
          ? `"${entry.targetPath}"`
          : entry.targetPath;
        const nextRaw = nextArgs ? `${quotedTarget} ${nextArgs}` : quotedTarget;
        setStartupSnapshot((prev) =>
          prev
            ? {
                ...prev,
                entries: prev.entries.map((e) =>
                  e.id === entry.id ? { ...e, args: nextArgs, rawCommand: nextRaw } : e,
                ),
              }
            : prev,
        );
        showToast(`Аргументы обновлены: ${entry.name}`);
        return true;
      }

      startupLoadGenRef.current += 1;
      setStartupEntryBusy(entry.id, true);
      try {
        const res = await tmEditStartupArgs(entry.id, nextArgs);
        if (res.elevationRequired && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'edit_args', entry, nextArgs },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            'Изменить аргументы запуска',
          );
          return false;
        }
        if (res.ok) {
          showToast(res.message || 'Аргументы запуска обновлены');
          void loadStartupEntries();
          return true;
        }
        showToast(res.message || 'Не удалось обновить аргументы запуска');
        return false;
      } catch (err) {
        showToast(formatIpcError(err));
        return false;
      } finally {
        if (mountedRef.current) {
          setStartupEntryBusy(entry.id, false);
        }
      }
    },
    [
      helperVm.elevatedReady,
      loadStartupEntries,
      promptStartupElevation,
      setStartupEntryBusy,
      showToast,
      tauriEnv,
    ],
  );

  const handleDeleteStartupEntry = useCallback(
    async (entry: StartupEntry, elevatedOverride = false): Promise<boolean> => {
      const isElevatedNow = elevatedOverride || helperVm.elevatedReady;
      if (!tauriEnv) {
        if (entry.requiresElevation && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'delete', entry },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            entry.isBroken ? 'Очистить битую запись' : 'Удалить запись автозагрузки',
          );
          return false;
        }
        startupLoadGenRef.current += 1;
        setStartupSnapshot((prev) => {
          if (!prev) return prev;
          const nextEntries = prev.entries.filter((e) => e.id !== entry.id);
          return {
            ...prev,
            entries: nextEntries,
            newCount: nextEntries.filter((e) => e.isNew).length,
            brokenCount: nextEntries.filter((e) => e.isBroken).length,
          };
        });
        showToast(entry.isBroken ? `Битая запись очищена: ${entry.name}` : `Удалено: ${entry.name}`);
        return true;
      }

      startupLoadGenRef.current += 1;
      setStartupEntryBusy(entry.id, true);
      try {
        const res = await tmDeleteStartupEntry(entry.id);
        if (res.elevationRequired && !isElevatedNow) {
          promptStartupElevation(
            { kind: 'delete', entry },
            entry.name,
            formatStartupSourceBadgeRu(entry),
            entry.isBroken ? 'Очистить битую запись' : 'Удалить запись автозагрузки',
          );
          return false;
        }
        if (res.ok) {
          startupLoadGenRef.current += 1;
          setStartupSnapshot((prev) => {
            if (!prev) return prev;
            const nextEntries = prev.entries.filter((e) => e.id !== entry.id);
            return {
              ...prev,
              entries: nextEntries,
              newCount: nextEntries.filter((e) => e.isNew).length,
              brokenCount: nextEntries.filter((e) => e.isBroken).length,
            };
          });
          showToast(entry.isBroken ? `Битая запись очищена: ${entry.name}` : res.message);
          return true;
        }
        showToast(res.message || 'Не удалось удалить запись автозагрузки');
        return false;
      } catch (err) {
        showToast(formatIpcError(err));
        return false;
      } finally {
        if (mountedRef.current) {
          setStartupEntryBusy(entry.id, false);
        }
      }
    },
    [helperVm.elevatedReady, promptStartupElevation, setStartupEntryBusy, showToast, tauriEnv],
  );

  const handleCleanBrokenStartupEntries = useCallback(
    async (brokenList: StartupEntry[], elevatedOverride = false) => {
      if (brokenList.length === 0) return;
      const isElevatedNow = elevatedOverride || helperVm.elevatedReady;

      if (!tauriEnv) {
        const accessible = brokenList.filter((e) => !e.requiresElevation || isElevatedNow);
        const remainingSys = brokenList.filter((e) => e.requiresElevation && !isElevatedNow);
        const removeIds = new Set(accessible.map((e) => e.id));
        if (removeIds.size > 0) {
          startupLoadGenRef.current += 1;
          setStartupSnapshot((prev) => {
            if (!prev) return prev;
            const nextEntries = prev.entries.filter((e) => !removeIds.has(e.id));
            return {
              ...prev,
              entries: nextEntries,
              newCount: nextEntries.filter((e) => e.isNew).length,
              brokenCount: nextEntries.filter((e) => e.isBroken).length,
            };
          });
        }
        if (remainingSys.length > 0) {
          if (removeIds.size > 0) {
            showToast(`Очищено: ${removeIds.size} · системные записи требуют прав администратора`);
          }
          promptStartupElevation(
            { kind: 'clean_broken', entries: remainingSys },
            remainingSys.length === 1
              ? remainingSys[0].name
              : `Системные битые записи (${remainingSys.length})`,
            'Системные источники автозагрузки',
            'Очистить битые записи',
          );
          return;
        }
        showToast(`Очищено битых записей: ${removeIds.size}`);
        return;
      }

      startupLoadGenRef.current += 1;
      setStartupCleaningBroken(true);
      try {
        const res = await tmCleanBrokenStartupEntries(brokenList.map((e) => e.id));
        if (res.cleanedIds.length > 0) {
          startupLoadGenRef.current += 1;
          const cleanedSet = new Set(res.cleanedIds);
          setStartupSnapshot((prev) => {
            if (!prev) return prev;
            const nextEntries = prev.entries.filter((e) => !cleanedSet.has(e.id));
            return {
              ...prev,
              entries: nextEntries,
              newCount: nextEntries.filter((e) => e.isNew).length,
              brokenCount: nextEntries.filter((e) => e.isBroken).length,
            };
          });
        }
        if (res.elevationRequired && res.remainingSystemIds.length > 0 && !isElevatedNow) {
          const remainingEntries = brokenList.filter((e) =>
            res.remainingSystemIds.includes(e.id),
          );
          if (res.cleanedCount > 0) {
            showToast(res.message);
          }
          promptStartupElevation(
            { kind: 'clean_broken', entries: remainingEntries },
            remainingEntries.length === 1
              ? remainingEntries[0].name
              : `Системные битые записи (${remainingEntries.length})`,
            'Системные источники автозагрузки',
            'Очистить битые записи',
          );
          return;
        }
        showToast(res.message);
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        if (mountedRef.current) {
          setStartupCleaningBroken(false);
        }
      }
    },
    [helperVm.elevatedReady, promptStartupElevation, showToast, tauriEnv],
  );

  const executePendingStartupOp = useCallback(
    async (op: PendingStartupOperation) => {
      switch (op.kind) {
        case 'toggle':
          await handleToggleStartupEntry(op.entry, op.nextEnabled, true);
          break;
        case 'edit_args':
          await handleEditStartupArgs(op.entry, op.nextArgs, true);
          break;
        case 'delete':
          await handleDeleteStartupEntry(op.entry, true);
          break;
        case 'clean_broken':
          await handleCleanBrokenStartupEntries(op.entries, true);
          break;
      }
    },
    [
      handleCleanBrokenStartupEntries,
      handleDeleteStartupEntry,
      handleEditStartupArgs,
      handleToggleStartupEntry,
    ],
  );

  const handleOpenStartupFolder = useCallback(
    async (scope: StartupScope) => {
      if (!tauriEnv) {
        showToast(
          scope === 'system'
            ? 'Общая папка автозагрузки открыта в Obsidian Explorer'
            : 'Папка автозагрузки открыта в Obsidian Explorer',
        );
        return;
      }
      try {
        await tmOpenStartupFolder(scope);
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [showToast, tauriEnv],
  );

  const handleOpenStartupLocation = useCallback(
    (entry: StartupEntry) => {
      if (!entry.canOpenLocation || !entry.targetPath) {
        showToast('Целевой файл не найден на диске');
        return;
      }
      handleOpenLocation(entry.targetPath);
    },
    [handleOpenLocation, showToast],
  );

  const handleOpenStartupSource = useCallback(
    async (entry: StartupEntry) => {
      if (!tauriEnv) {
        showToast(`Открытие источника: ${formatStartupSourceBadgeRu(entry)}`);
        return;
      }
      try {
        await tmOpenStartupSource(entry.id);
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [showToast, tauriEnv],
  );

  const addStartupProgramsFromPaths = useCallback(
    async (paths: readonly string[]) => {
      const validation = validateDroppedStartupPaths(paths);
      if (validation.validPaths.length === 0) {
        showToast(validation.errorMessage ?? 'Поддерживаются только файлы .exe и ярлыки .lnk');
        return;
      }

      if (!tauriEnv) {
        startupLoadGenRef.current += 1;
        const addedNames: string[] = [];
        setStartupSnapshot((prev) => {
          if (!prev) return prev;
          const nextEntries = [...prev.entries];
          for (const p of validation.validPaths) {
            const base = p.split(/[\\/]/).pop() ?? 'Program.exe';
            const stem = base.replace(/\.(exe|lnk)$/i, '');
            const id = `folder:user:${stem}.lnk`;
            addedNames.push(stem);
            if (!nextEntries.some((e) => e.id === id)) {
              nextEntries.push({
                id,
                name: stem,
                sourceKind: 'folder',
                scope: 'user',
                sourceDetail: 'user_folder',
                sourceLocation: prev.userStartupFolder ?? 'Startup',
                targetPath: p,
                args: '',
                rawCommand: p,
                entryFilePath: `${prev.userStartupFolder ?? 'Startup'}\\${stem}.lnk`,
                enabled: true,
                isNew: false,
                isBroken: false,
                brokenReason: null,
                impactLevel: 'none',
                delaySecs: null,
                delayLabel: null,
                requiresElevation: false,
                canEditArgs: true,
                canOpenLocation: true,
                iconKey: null,
              });
            }
          }
          return { ...prev, entries: nextEntries };
        });
        showToast(
          addedNames.length === 1
            ? `Добавлено в автозагрузку: ${addedNames[0]}`
            : `Добавлено программ в автозагрузку: ${addedNames.length}`,
        );
        return;
      }

      startupLoadGenRef.current += 1;
      setStartupAdding(true);
      try {
        let addedCount = 0;
        let lastSuccessMsg = '';
        let lastErrMsg = '';
        for (const p of validation.validPaths) {
          const res = await tmAddStartupProgram(p);
          if (res.ok) {
            addedCount += 1;
            lastSuccessMsg = res.message;
          } else {
            lastErrMsg = res.message;
          }
        }
        if (addedCount > 0) {
          await loadStartupEntries();
          if (validation.errorMessage) {
            showToast(`${lastSuccessMsg} · ${validation.errorMessage}`);
          } else if (addedCount === 1) {
            showToast(lastSuccessMsg || 'Программа добавлена в автозагрузку');
          } else {
            showToast(`Добавлено программ в автозагрузку: ${addedCount}`);
          }
        } else if (lastErrMsg) {
          showToast(lastErrMsg);
        }
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        if (mountedRef.current) {
          setStartupAdding(false);
        }
      }
    },
    [loadStartupEntries, showToast, tauriEnv],
  );
  handleStartupDropRef.current = addStartupProgramsFromPaths;

  const handlePickStartupProgram = useCallback(async () => {
    if (!tauriEnv) {
      showToast('Выбор файла .exe / .lnk доступен в настольном приложении');
      return;
    }
    try {
      const picked = await tmPickStartupProgram();
      if (picked) {
        await addStartupProgramsFromPaths([picked]);
      }
    } catch (err) {
      showToast(formatIpcError(err));
    }
  }, [addStartupProgramsFromPaths, showToast, tauriEnv]);

  const colTotals = useMemo(() => buildProcessColumnTotals(telemetry), [telemetry]);

  // Keep header scrollbar offset synced whenever row count toggles the vertical scrollbar
  useEffect(() => {
    const el = tableScrollRef.current;
    if (!el) return;
    const sb = Math.max(0, Math.round(el.offsetWidth - el.clientWidth));
    setTableSbWidth((prev) => (prev === sb ? prev : sb));
  }, [displayedRows.length, nav.section, rowHeight]);

  const navBadgeFor = (section: TaskManagerSection): string => {
    if (section === 'processes') {
      const count = procSnapshot?.totalCount ?? telemetry?.totalProcessCount;
      return count !== undefined ? String(count) : '—';
    }
    if (section === 'performance') {
      return telemetry ? `${telemetry.cpuPct}%` : '—';
    }
    if (section === 'startup') {
      return startupSnapshot ? String(startupSnapshot.entries.length) : '—';
    }
    if (section === 'locks') return 'Ctrl+L';
    return '—';
  };

  const sortIndicator = (col: ProcessSortColumn): string => {
    if (sortBy !== col) return '';
    return sortDir === 'asc' ? ' ▲' : ' ▼';
  };

  const renderProcessRow = (row: ProcessVirtualRow) => {
    if (row.kind === 'section') {
      return (
        <div
          key={row.id}
          className={`tm-proc-section is-cat-${row.section}${row.collapsible ? ' is-collapsible' : ''}`}
          role="row"
          style={{ height: `${rowHeight}px` }}
          onClick={
            row.collapsible
              ? () => {
                  if (row.section === 'system') {
                    setSystemCollapsed((v) => !v);
                  } else {
                    void updateTmSettings({
                      backgroundCollapsed: !tmSettings.backgroundCollapsed,
                    });
                  }
                }
              : undefined
          }
        >
          {row.collapsible && (
            <span
              className={`tm-chev-btn${row.collapsed ? '' : ' is-open'}`}
              aria-hidden="true"
            >
              <ChevronRightSmall />
            </span>
          )}
          {row.section === 'games' && <span className="tm-section-cat-dot" aria-hidden="true" />}
          <span>
            {row.label} ({row.count})
          </span>
        </div>
      );
    }

    const isGroup = row.kind === 'group';
    const pid = isGroup ? row.primaryPid : row.entry.pid;
    const name = isGroup ? row.name : row.entry.name;
    const rawName = isGroup ? row.rawName : row.entry.rawName;
    const windowTitle = isGroup ? row.windowTitle : row.entry.windowTitle;
    const iconKey = isGroup ? row.iconKey : row.entry.iconKey;
    const iconUri = iconKey ? iconMap[iconKey] ?? null : null;
    const cpuPct = isGroup ? row.cpuPct : row.entry.cpuPct;
    const memBytes = isGroup ? row.memBytes : row.entry.memBytes;
    const gpuPct = isGroup ? row.gpuPct : row.entry.gpuPct;
    const vramBytes = isGroup ? row.vramBytes : row.entry.vramBytes;
    const usesGpu = isGroup ? row.usesGpu : row.entry.usesGpu;
    const diskBps = isGroup
      ? row.diskBytesPerSec
      : row.entry.diskReadBytesPerSec + row.entry.diskWriteBytesPerSec;
    const netBps = isGroup ? row.netBytesPerSec : row.entry.netBytesPerSec;
    const isHung = isGroup ? row.isHung : row.entry.isHung;
    const isSuspended = isGroup ? row.isSuspended : row.entry.isSuspended;
    const isPpl = isGroup ? row.isPpl : row.entry.isPpl;
    const isCritical = isGroup ? row.isCritical : row.entry.isCritical;
    const isSelfProtected = isGroup ? row.isSelfProtected : row.entry.isSelfProtected;
    const exited = row.exited;
    const isChild = !isGroup && row.isChild;
    const isSelected = selectedRowId === row.id;

    const subtitle =
      isChild && windowTitle && windowTitle !== name
        ? windowTitle
        : isChild && rawName
          ? rawName
          : !isGroup && windowTitle && windowTitle !== name
            ? windowTitle
            : null;

    const cpuHeat = cpuPct >= 5 ? Math.min(1, cpuPct / 100) : 0;
    const ramGb = memBytes / (1024 * 1024 * 1024);
    const ramHeat = ramGb >= 0.8 ? Math.min(1, ramGb / 8) : 0;
    const gpuHeat = gpuPct >= 5 ? Math.min(1, gpuPct / 100) : 0;
    const vramShort = formatVramShortRu(vramBytes);
    const gpuDisplay = formatProcessGpuPctRu(gpuPct);
    const gpuTooltip = vramShort
      ? `ГП: ${gpuDisplay} · VRAM: ${vramShort}`
      : usesGpu
        ? `ГП: ${gpuDisplay}`
        : undefined;

    return (
      <div
        key={row.id}
        role="row"
        aria-selected={isSelected}
        data-row-id={row.id}
        data-pid={pid}
        className={`tm-proc-row${isSelected ? ' is-selected' : ''}${isChild ? ' is-child' : ''}${
          isHung ? ' is-hung' : ''
        }${isSuspended ? ' is-suspended' : ''}${exited ? ' is-exited' : ''}`}
        style={{ height: `${rowHeight}px` }}
        onClick={() => openDetailsForRow(row)}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          setSelectedRowId(row.id);
          contextMenuOpenRef.current = true;
          setContextMenu({
            x: e.clientX,
            y: e.clientY,
            target: {
              pid,
              pids: isGroup ? row.pids : [pid],
              name,
              rawName,
              exePath: isGroup ? row.exePath : row.entry.exePath,
              isGroup,
              isSuspended,
              isCritical,
              isPpl,
              isSelfProtected,
              exited,
              currentPriority: detailsData?.pid === pid ? detailsData.priority : null,
            },
          });
        }}
      >
        <div className="tm-proc-name-cell">
          {isGroup ? (
            <button
              type="button"
              className={`tm-chev-btn${row.expanded ? ' is-open' : ''}`}
              aria-label={row.expanded ? 'Свернуть группу' : 'Раскрыть группу'}
              aria-expanded={row.expanded}
              onClick={(e) => {
                e.stopPropagation();
                toggleGroupExpanded(row.groupKey);
              }}
            >
              <ChevronRightSmall />
            </button>
          ) : (
            <span className="tm-chev-spacer" aria-hidden="true" />
          )}

          <span className="tm-proc-icon" aria-hidden="true">
            {iconUri ? (
              <img src={iconUri} alt="" className="native-ic-xs" draggable={false} />
            ) : (
              <GenericProcessGlyph />
            )}
          </span>

          <span className="tm-proc-title-group">
            <span className="tm-proc-title">{name}</span>
            {isGroup && <span className="tm-proc-count-badge">{row.count}</span>}
            {subtitle && <span className="tm-proc-sub">{subtitle}</span>}
          </span>

          {!exited &&
            !isChild &&
            (viewMode === 'flat' || sortBy === 'category') &&
            (row.category === 'games' || row.category === 'system') && (
              <span
                className={`tm-badge ${row.category === 'games' ? 'is-game' : 'is-neutral'}`}
              >
                {PROCESS_CATEGORY_META[row.category].label}
              </span>
            )}
          {exited && <span className="tm-badge is-neutral">Завершён</span>}
          {!exited && isSuspended && <span className="tm-badge is-warn">Пауза</span>}
          {!exited && isPpl && <span className="tm-badge is-neutral">PPL</span>}
          {!exited && isHung && (
            <>
              <span className="tm-badge is-danger">Не отвечает</span>
              <button
                type="button"
                className="tm-inline-kill"
                onClick={(e) => {
                  e.stopPropagation();
                  const built = buildOpFromRow(row, 'soft_kill');
                  if (built) requestProcessOp(built.op, built.flags);
                }}
              >
                Снять
              </button>
            </>
          )}
        </div>

        <span className="tm-num tm-col-pid">{pid}</span>

        <span className={`tm-num tm-heat-cell${cpuPct >= 10 ? ' is-hot' : ''}`}>
          {cpuHeat > 0 && (
            <span
              className="tm-heat-bar"
              aria-hidden="true"
              style={{ transform: `scaleX(${cpuHeat.toFixed(3)})` }}
            />
          )}
          <span className="tm-heat-val">{cpuPct.toFixed(1)}%</span>
        </span>

        <span className={`tm-num tm-heat-cell${ramGb >= 2 ? ' is-hot' : ''}`}>
          {ramHeat > 0 && (
            <span
              className="tm-heat-bar"
              aria-hidden="true"
              style={{ transform: `scaleX(${ramHeat.toFixed(3)})` }}
            />
          )}
          <span className="tm-heat-val">{formatMemoryMbRu(memBytes)}</span>
        </span>

        <span
          className={`tm-num tm-heat-cell${gpuPct >= 10 ? ' is-hot' : ''}`}
          title={gpuTooltip}
        >
          {gpuHeat > 0 && (
            <span
              className="tm-heat-bar"
              aria-hidden="true"
              style={{ transform: `scaleX(${gpuHeat.toFixed(3)})` }}
            />
          )}
          <span className="tm-heat-val">{gpuDisplay}</span>
        </span>

        <span className={`tm-num tm-col-disk${diskBps >= 5 * 1024 * 1024 ? ' is-hot' : ''}`}>
          {formatProcessDiskRu(diskBps)}
        </span>

        <span className="tm-num tm-col-net">{formatProcessNetRu(netBps)}</span>
      </div>
    );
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
            {tmSettings.sidebarCollapsed ? (
              <>
                <button
                  type="button"
                  className={`tm-helper-card${helperPanelOpen ? ' is-open' : ''}`}
                  aria-expanded={helperPanelOpen}
                  title={`${helperVm.sidebarTitle} — ${helperVm.sidebarSubtitle}`}
                  onClick={() => setHelperPanelOpen((v) => !v)}
                >
                  <span className={`tm-dot is-${helperVm.roleTone}`} />
                </button>
                {helperVm.showReconnectButton ? (
                  <button
                    type="button"
                    className="tm-helper-collapsed-reconnect"
                    disabled={helperBusy}
                    title="Переподключить помощник"
                    aria-label="Переподключить помощник"
                    data-helper-inline-reconnect="true"
                    onClick={() =>
                      void runHelperAction(
                        'reconnect',
                        'Привилегированный помощник подключён',
                      )
                    }
                  >
                    <RefreshGlyph size={14} />
                  </button>
                ) : helperVm.showRefreshVersionButton ? (
                  <button
                    type="button"
                    className="tm-helper-collapsed-reconnect"
                    disabled={helperBusy}
                    title="Обновить задачу помощника (UAC)"
                    aria-label="Обновить задачу помощника (UAC)"
                    data-helper-inline-refresh="true"
                    onClick={() =>
                      void runHelperAction(
                        'register',
                        'Задача помощника обновлена и подключена',
                      )
                    }
                  >
                    <RefreshGlyph size={14} />
                  </button>
                ) : null}
              </>
            ) : (
              <div
                className={`tm-helper-card-shell${helperPanelOpen ? ' is-open' : ''}${
                  helperVm.showReconnectButton || helperVm.showRefreshVersionButton
                    ? ' has-inline-action'
                    : ''
                }`}
              >
                <button
                  type="button"
                  className="tm-helper-card-trigger"
                  aria-expanded={helperPanelOpen}
                  onClick={() => setHelperPanelOpen((v) => !v)}
                >
                  <div className="tm-helper-top">
                    <span className={`tm-dot is-${helperVm.roleTone}`} />
                    <span className="tm-helper-title">{helperVm.sidebarTitle}</span>
                  </div>
                  <span className="tm-helper-sub">{helperVm.sidebarSubtitle}</span>
                </button>

                {(helperVm.showReconnectButton || helperVm.showRefreshVersionButton) && (
                  <div className="tm-helper-card-actions">
                    {helperVm.showReconnectButton && (
                      <button
                        type="button"
                        className="tm-btn tm-btn-primary tm-btn-xs tm-helper-reconnect-btn"
                        disabled={helperBusy}
                        data-helper-inline-reconnect="true"
                        onClick={() =>
                          void runHelperAction(
                            'reconnect',
                            'Привилегированный помощник подключён',
                          )
                        }
                      >
                        <span className="tm-btn-text">
                          {helperBusy ? 'Подключение…' : 'Переподключить'}
                        </span>
                      </button>
                    )}
                    {helperVm.showRefreshVersionButton && (
                      <button
                        type="button"
                        className={`tm-btn ${
                          helperVm.showReconnectButton ? '' : 'tm-btn-primary '
                        }tm-btn-xs tm-helper-reconnect-btn`}
                        disabled={helperBusy}
                        data-helper-inline-refresh="true"
                        onClick={() =>
                          void runHelperAction(
                            'register',
                            'Задача помощника обновлена и подключена',
                          )
                        }
                      >
                        <span className="tm-btn-text">
                          {helperBusy ? 'Обновление…' : 'Обновить задачу (UAC)'}
                        </span>
                      </button>
                    )}
                  </div>
                )}
              </div>
            )}

            {!tmSettings.sidebarCollapsed && (
              <>
                <button
                  type="button"
                  className="tm-btn"
                  style={{ width: '100%' }}
                  title="Перезапустить Проводник Windows"
                  aria-label="Перезапустить Проводник Windows"
                  disabled={restartingExplorer}
                  onClick={() => void handleRestartExplorer()}
                >
                  <span className="tm-btn-text">
                    {restartingExplorer ? 'Перезапуск…' : 'Перезапуск Проводника'}
                  </span>
                </button>
                <button
                  type="button"
                  className="tm-btn tm-btn-subtle"
                  style={{ width: '100%' }}
                  title="Штатный Диспетчер Windows"
                  onClick={handleOpenNative}
                >
                  <span className="tm-btn-text">Штатный Диспетчер Windows</span>
                </button>
              </>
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

            {(nav.section === 'processes' || nav.section === 'startup') && (
              <div className="tm-search-wrap" data-no-drag="true">
                <SearchIcon className="ic14" />
                <input
                  ref={searchInputRef}
                  type="text"
                  className="tm-search-input"
                  value={nav.searchQuery}
                  onChange={(e) => setNav((prev) => ({ ...prev, searchQuery: e.target.value }))}
                  placeholder={
                    nav.section === 'startup'
                      ? 'Поиск автозагрузки…'
                      : 'Поиск: имя, PID…'
                  }
                  title={
                    nav.section === 'startup'
                      ? 'Поиск по имени, пути или источнику (Ctrl+F)'
                      : 'Поиск по имени, PID, пути или :порту (Ctrl+F)'
                  }
                  aria-label={
                    nav.section === 'startup'
                      ? 'Поиск программ автозагрузки'
                      : 'Поиск процессов или портов'
                  }
                />
                {nav.searchQuery && (
                  <button
                    type="button"
                    className="tm-search-clear"
                    aria-label="Очистить поиск"
                    onClick={() => {
                      setNav((prev) => ({ ...prev, searchQuery: '' }));
                      if (nav.section === 'processes') {
                        focusProcessList();
                      }
                    }}
                  >
                    <CloseWindowIcon className="ic12" />
                  </button>
                )}
              </div>
            )}

            <div className="tm-topbar-right" data-no-drag="true">
              {nav.section === 'processes' && (
                <button
                  type="button"
                  className={`tm-btn tm-btn-freeze${manualFreeze ? ' is-active' : ''}`}
                  aria-pressed={manualFreeze}
                  title="Заморозка списка (Пробел)"
                  onClick={toggleManualFreeze}
                >
                  <FreezeGlyph />
                  <span className="tm-freeze-label">Заморозка списка</span>
                </button>
              )}

              <button
                type="button"
                className={`shell-win-btn${styleStudioActive ? ' is-active' : ''}`}
                aria-pressed={styleStudioActive}
                title="Открыть Студию стиля"
                aria-label="Студия стиля"
                onMouseDown={() => {
                  styleStudioActiveOnDownRef.current = styleStudioActive;
                }}
                onMouseLeave={() => {
                  styleStudioActiveOnDownRef.current = false;
                }}
                onClick={() => {
                  const wasActive = styleStudioActiveOnDownRef.current;
                  styleStudioActiveOnDownRef.current = false;
                  if (!tauriEnv) {
                    showToast('Открытие Студии стиля');
                    return;
                  }
                  if (wasActive || styleStudioActive) {
                    void toggleStart(false).catch(() => {});
                    return;
                  }
                  void openStyleStudio('task_manager', true).catch(() => {});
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

          {/* MAIN WORKSPACE BODY WITH <70% SCRIM GUARD & 0PX-REFLOW DETAILS DRAWER */}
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

            {/* ACTIVE SECTION STAGE WITH SUBTLE GPU TRANSITION */}
            <div key={nav.section} className="tm-section-stage">
            {/* VIEW 1: FULL PROCESSES WORKSPACE */}
            {nav.section === 'processes' && (
              <>
                <div className="tm-subbar">
                  <div className="tm-chip-row" role="tablist" aria-label="Фильтры процессов">
                    {PROCESS_FILTER_CHIPS.map((chip) => {
                      const count = liveBuild.chipCounts[chip.id];
                      const active = filterChip === chip.id;
                      return (
                        <button
                          key={chip.id}
                          type="button"
                          role="tab"
                          aria-selected={active}
                          className={`tm-chip${active ? ' is-active' : ''}${
                            chip.id === 'hung' && count > 0 ? ' is-hung-alert' : ''
                          }${chip.id === 'games' && count > 0 ? ' is-games-live' : ''}`}
                          onClick={() => setFilterChip(chip.id)}
                        >
                          <span>{chip.label}</span>
                          <span className="tm-mono tm-chip-count">{count}</span>
                        </button>
                      );
                    })}
                  </div>

                  <div className="tm-subbar-controls">
                    <button
                      type="button"
                      className={`tm-btn tm-btn-xs tm-cat-sort-btn${sortBy === 'category' ? ' is-active' : ''}`}
                      aria-pressed={sortBy === 'category'}
                      title="Сортировка по категориям: Игры → Приложения → Фоновые → Системные"
                      onClick={() => handleSortClick('category')}
                    >
                      <span>По категориям{sortIndicator('category')}</span>
                    </button>

                    <div className="tm-seg" role="group" aria-label="Режим списка процессов">
                      <button
                        type="button"
                        className={`tm-seg-btn${viewMode === 'grouped' ? ' is-active' : ''}`}
                        onClick={() => void updateTmSettings({ processesViewMode: 'grouped' })}
                      >
                        Группы
                      </button>
                      <button
                        type="button"
                        className={`tm-seg-btn${viewMode === 'flat' ? ' is-active' : ''}`}
                        onClick={() => void updateTmSettings({ processesViewMode: 'flat' })}
                      >
                        Плоский
                      </button>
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
                </div>

                {/* 1.5s Soft-Close Force Fallback Bar */}
                {softCloseFallback?.readyForForce && (
                  <div className="tm-force-bar" role="alert">
                    <span>
                      Процесс <strong>{softCloseFallback.name}</strong> (PID{' '}
                      <span className="tm-mono">{softCloseFallback.pid}</span>) не закрылся за 1.5 с
                    </span>
                    <div className="tm-force-bar-actions">
                      <button
                        type="button"
                        className="tm-btn tm-btn-danger tm-btn-xs"
                        onClick={() => {
                          const target = liveProcesses.find((p) => p.pid === softCloseFallback.pid);
                          requestProcessOp(
                            {
                              kind: 'force_kill',
                              pid: softCloseFallback.pid,
                              pids: [softCloseFallback.pid],
                              hwnd: target?.hwnd ?? null,
                              hasVisibleWindow: target?.hasVisibleWindow ?? false,
                              name: softCloseFallback.name,
                              rawName: target?.rawName ?? softCloseFallback.name,
                            },
                            {
                              isSelfProtected: target?.isSelfProtected ?? false,
                              isCritical: target?.isCritical ?? false,
                              isPpl: target?.isPpl ?? false,
                            },
                          );
                        }}
                      >
                        Принудительно снять
                      </button>
                      <button
                        type="button"
                        className="tm-search-clear"
                        aria-label="Скрыть уведомление"
                        onClick={() => setSoftCloseFallback(null)}
                      >
                        <CloseWindowIcon className="ic12" />
                      </button>
                    </div>
                  </div>
                )}

                {/* Fixed Sortable Table Header with Live System Load Totals */}
                <div
                  className="tm-proc-head-wrap"
                  style={{ '--tm-sb-w': `${tableSbWidth}px` } as React.CSSProperties}
                >
                  <div className="tm-proc-head" role="row">
                    <button
                      type="button"
                      className={`tm-col-sort is-left${sortBy === 'name' ? ' is-sorted' : ''}`}
                      onClick={() => handleSortClick('name')}
                    >
                      <span className="tm-col-label">Имя процесса{sortIndicator('name')}</span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort tm-col-pid${sortBy === 'pid' ? ' is-sorted' : ''}`}
                      onClick={() => handleSortClick('pid')}
                    >
                      <span className="tm-col-label">PID{sortIndicator('pid')}</span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort has-total${sortBy === 'cpu' ? ' is-sorted' : ''}`}
                      title={colTotals.cpu.tooltip}
                      onClick={() => handleSortClick('cpu')}
                    >
                      <span className="tm-col-label">ЦП{sortIndicator('cpu')}</span>
                      <span
                        className={`tm-col-total tm-mono tone-${colTotals.cpu.tone}`}
                        data-col-total="cpu"
                      >
                        {colTotals.cpu.value}
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort has-total${sortBy === 'ram' ? ' is-sorted' : ''}`}
                      title={colTotals.ram.tooltip}
                      onClick={() => handleSortClick('ram')}
                    >
                      <span className="tm-col-label">ОЗУ{sortIndicator('ram')}</span>
                      <span
                        className={`tm-col-total tm-mono tone-${colTotals.ram.tone}`}
                        data-col-total="ram"
                      >
                        {colTotals.ram.value}
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort has-total${sortBy === 'gpu' ? ' is-sorted' : ''}`}
                      title={colTotals.gpu.tooltip}
                      onClick={() => handleSortClick('gpu')}
                    >
                      <span className="tm-col-label">ГП{sortIndicator('gpu')}</span>
                      <span
                        className={`tm-col-total tm-mono tone-${colTotals.gpu.tone}`}
                        data-col-total="gpu"
                      >
                        {colTotals.gpu.value}
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort tm-col-disk has-total${sortBy === 'disk' ? ' is-sorted' : ''}`}
                      title={colTotals.disk.tooltip}
                      onClick={() => handleSortClick('disk')}
                    >
                      <span className="tm-col-label">Диск{sortIndicator('disk')}</span>
                      <span
                        className={`tm-col-total tm-mono tone-${colTotals.disk.tone}`}
                        data-col-total="disk"
                      >
                        {colTotals.disk.value}
                      </span>
                    </button>
                    <button
                      type="button"
                      className={`tm-col-sort tm-col-net has-total${sortBy === 'net' ? ' is-sorted' : ''}`}
                      title={colTotals.net.tooltip}
                      onClick={() => handleSortClick('net')}
                    >
                      <span className="tm-col-label">Сеть{sortIndicator('net')}</span>
                      <span
                        className={`tm-col-total tm-mono tone-${colTotals.net.tone}`}
                        data-col-total="net"
                      >
                        {colTotals.net.value}
                      </span>
                    </button>
                  </div>
                </div>

                {/* Virtualized Process List Scroll Container */}
                <div
                  ref={tableScrollRef}
                  className="tm-table-scroll"
                  onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
                  onMouseEnter={() => setPointerOverTable(true)}
                  onMouseLeave={() => setPointerOverTable(false)}
                >
                  <div
                    ref={procListRef}
                    className="tm-proc-list"
                    role="grid"
                    tabIndex={0}
                    aria-label="Список процессов"
                    aria-rowcount={displayedRows.length}
                  >
                    {displayedRows.length === 0 ? (
                      <div className="tm-empty">
                        <span>
                          {nav.searchQuery.trim() || filterChip !== 'all'
                            ? 'По текущему фильтру процессы не найдены'
                            : 'Сбор активных процессов…'}
                        </span>
                        {(nav.searchQuery.trim() || filterChip !== 'all') && (
                          <button
                            type="button"
                            className="tm-btn"
                            onClick={() => {
                              setNav((prev) => ({ ...prev, searchQuery: '' }));
                              setFilterChip('all');
                              focusProcessList();
                            }}
                          >
                            Сбросить поиск
                          </button>
                        )}
                      </div>
                    ) : (
                      <>
                        {virtualRange.topSpacerPx > 0 && (
                          <div
                            className="tm-virtual-spacer"
                            style={{ height: `${virtualRange.topSpacerPx}px` }}
                            aria-hidden="true"
                          />
                        )}
                        {visibleRows.map(renderProcessRow)}
                        {virtualRange.bottomSpacerPx > 0 && (
                          <div
                            className="tm-virtual-spacer"
                            style={{ height: `${virtualRange.bottomSpacerPx}px` }}
                            aria-hidden="true"
                          />
                        )}
                      </>
                    )}
                  </div>
                </div>
              </>
            )}

            {/* VIEW 2: FULL PERFORMANCE WORKSPACE (60s Crosshair Charts, Multi-GPU, 3-Tier Sensors) */}
            {nav.section === 'performance' && (
              <PerformanceWorkspace
                subsystem={nav.subsystem}
                onSelectSubsystem={(sub) => setNav((prev) => ({ ...prev, subsystem: sub }))}
                pollIntervalMs={tmSettings.pollIntervalMs}
                onChangePollInterval={handlePollRateSelect}
                telemetry={telemetry}
                history={history}
                processes={liveProcesses}
                elevatedReady={helperVm.elevatedReady}
                windowVisible={winState.visible}
                sensorTierSetting={normalizeSensorTierMode(tmSettings.sensorTier)}
                sensorBusy={sensorBusy}
                tier3ModalOpen={tier3ModalOpen}
                tier3Error={tier3Error}
                onOpenTier3Modal={() => {
                  setTier3Error(null);
                  setTier3ModalOpen(true);
                }}
                onCloseTier3Modal={() => {
                  if (sensorBusy) return;
                  setTier3ModalOpen(false);
                  setTier3Error(null);
                }}
                onSelectSensorTier={(tier) => void handleSelectSensorTier(tier)}
                onConfirmInstallTier3={(choice) => void handleConfirmInstallTier3(choice)}
                onUninstallTier3={() => void handleUninstallTier3()}
                onResetNetworkSession={() => void handleResetNetworkSession()}
                onFocusProcess={(pid) => applyHandoff({ kind: 'focus_process', pid })}
                onOpenHelperPanel={() => setHelperPanelOpen(true)}
              />
            )}

            {/* VIEW 3: 4-SOURCE STARTUP MANAGER WORKSPACE (Story 3.5) */}
            {nav.section === 'startup' && (
              <StartupWorkspace
                snapshot={startupSnapshot}
                loading={startupLoading}
                searchQuery={nav.searchQuery}
                onClearSearch={() => setNav((prev) => ({ ...prev, searchQuery: '' }))}
                dragOverActive={startupDragOver}
                busyEntryIds={startupBusyIds}
                cleaningBroken={startupCleaningBroken}
                addingProgram={startupAdding}
                iconMap={iconMap}
                previewOverlay={
                  !tauriEnv &&
                  (previewDefaults.startupState === 'ctx' ||
                    previewDefaults.startupState === 'edit' ||
                    previewDefaults.startupState === 'delete')
                    ? previewDefaults.startupState
                    : null
                }
                onRefresh={() => void loadStartupEntries()}
                onToggleEntry={(entry, nextEnabled) =>
                  void handleToggleStartupEntry(entry, nextEnabled)
                }
                onEditEntryArgs={(entry, nextArgs) => handleEditStartupArgs(entry, nextArgs)}
                onDeleteEntry={(entry) => handleDeleteStartupEntry(entry)}
                onCleanBrokenEntries={(list) => void handleCleanBrokenStartupEntries(list)}
                onAcknowledgeNew={handleAcknowledgeStartupNew}
                onOpenStartupFolder={(scope) => void handleOpenStartupFolder(scope)}
                onOpenEntryLocation={handleOpenStartupLocation}
                onOpenEntrySource={(entry) => void handleOpenStartupSource(entry)}
                onPickProgram={() => void handlePickStartupProgram()}
                onCopyText={handleCopyText}
                onModalStateChange={setStartupModalOpen}
                onContextMenuStateChange={setStartupContextMenuOpen}
                resetOverlaySignal={startupOverlayResetSeq}
                forceResetOverlaySignal={startupForceResetSeq}
              />
            )}

            {/* VIEW 4: LOCK & PORT INSPECTOR WORKSPACE (Story 3.4, Ctrl+L) */}
            {nav.section === 'locks' && (
              <LockInspectorWorkspace
                inputRef={lockInputRef}
                targetInput={nav.lockTargetInput}
                onTargetInputChange={(next) => {
                  setNav((prev) => ({ ...prev, lockTargetInput: next }));
                  if (lockValidationError) setLockValidationError(null);
                }}
                validationError={lockValidationError}
                scanState={lockScanState}
                scanning={lockScanning}
                liveElapsedMs={lockLiveElapsedMs}
                releasedJustNow={lockReleasedJustNow}
                releasingPid={lockReleasingPid}
                dragOverActive={lockDragOver}
                elevatedReady={helperVm.elevatedReady}
                helperBusy={helperBusy}
                recentTargets={recentLockTargets}
                iconMap={iconMap}
                onStartScanFromInput={startLockScanFromInput}
                onStartScanForTarget={(target) => void startLockScan(target)}
                onCancelScan={() => stopActiveLockScan(false)}
                onPickTarget={(kind) => void handlePickLockTarget(kind)}
                onShowInProcesses={handleLockShowInProcesses}
                onKillAndRelease={handleLockKillAndRelease}
                onEnableAdminPermanent={() => handleLockElevateAndRescan('register')}
                onRunAdminOnce={() => handleLockElevateAndRescan('once')}
                onCopyText={handleCopyText}
              />
            )}
            </div>

            {/* 0PX-REFLOW FLOATING DETAILS DRAWER (`340px`, `0.97` opacity, `translate3d`) */}
            <ProcessDetailsDrawer
              open={nav.section === 'processes' && detailsOpen && detailsEntry !== null}
              entry={detailsEntry}
              details={detailsData}
              loading={detailsLoading}
              exited={detailsExited}
              iconUri={detailsEntry?.iconKey ? iconMap[detailsEntry.iconKey] ?? null : null}
              history={detailsSparkHistory}
              groupPids={detailsGroupPids}
              onClose={() => {
                setDetailsOpen(false);
                focusProcessList();
              }}
              onOpenLocation={handleOpenLocation}
              onCopyText={handleCopyText}
              onSetPriority={(pid, priority) => {
                if (!detailsEntry) return;
                requestProcessOp(
                  {
                    kind: 'set_priority',
                    pid,
                    pids: [pid],
                    hwnd: detailsEntry.hwnd,
                    hasVisibleWindow: detailsEntry.hasVisibleWindow,
                    name: detailsEntry.name,
                    rawName: detailsEntry.rawName,
                    priority,
                  },
                  {
                    isSelfProtected: detailsEntry.isSelfProtected,
                    isCritical: detailsEntry.isCritical,
                    isPpl: detailsEntry.isPpl,
                  },
                );
              }}
              onSuspendResume={(pid, suspend) => {
                if (!detailsEntry) return;
                requestProcessOp(
                  {
                    kind: 'suspend_resume',
                    pid,
                    pids: [pid],
                    hwnd: detailsEntry.hwnd,
                    hasVisibleWindow: detailsEntry.hasVisibleWindow,
                    name: detailsEntry.name,
                    rawName: detailsEntry.rawName,
                    suspend,
                  },
                  {
                    isSelfProtected: detailsEntry.isSelfProtected,
                    isCritical: detailsEntry.isCritical,
                    isPpl: detailsEntry.isPpl,
                  },
                );
              }}
              onRestart={(pid) => {
                if (!detailsEntry) return;
                requestProcessOp(
                  {
                    kind: 'restart',
                    pid,
                    pids: [pid],
                    hwnd: detailsEntry.hwnd,
                    hasVisibleWindow: detailsEntry.hasVisibleWindow,
                    name: detailsEntry.name,
                    rawName: detailsEntry.rawName,
                  },
                  {
                    isSelfProtected: detailsEntry.isSelfProtected,
                    isCritical: detailsEntry.isCritical,
                    isPpl: detailsEntry.isPpl,
                  },
                );
              }}
              onSoftKill={() => {
                if (!detailsEntry) return;
                requestProcessOp(
                  {
                    kind: 'soft_kill',
                    pid: detailsEntry.pid,
                    pids: [detailsEntry.pid],
                    hwnd: detailsEntry.hwnd,
                    hasVisibleWindow: detailsEntry.hasVisibleWindow,
                    name: detailsEntry.name,
                    rawName: detailsEntry.rawName,
                  },
                  {
                    isSelfProtected: detailsEntry.isSelfProtected,
                    isCritical: detailsEntry.isCritical,
                    isPpl: detailsEntry.isPpl,
                  },
                );
              }}
              onKillTree={() => {
                if (!detailsEntry) return;
                requestProcessOp(
                  {
                    kind: 'kill_tree',
                    pid: detailsEntry.pid,
                    pids: detailsGroupPids ?? [detailsEntry.pid],
                    hwnd: detailsEntry.hwnd,
                    hasVisibleWindow: detailsEntry.hasVisibleWindow,
                    name: detailsEntry.name,
                    rawName: detailsEntry.rawName,
                  },
                  {
                    isSelfProtected: detailsEntry.isSelfProtected,
                    isCritical: detailsEntry.isCritical,
                    isPpl: detailsEntry.isPpl,
                  },
                );
              }}
            />

            {/* ELEVATED HELPER CONTROL POPOVER */}
            {helperPanelPresence.mounted && (() => {
              const helperPopoverClosing =
                !helperPanelOpen ||
                helperPanelPresence.phase === 'closing' ||
                helperPanelPresence.phase === 'hidden';
              return (
              <section
                className="tm-helper-popover"
                data-phase={helperPanelPresence.phase}
                inert={helperPopoverClosing || undefined}
                role="dialog"
                aria-label="Привилегированный помощник"
              >
                <div className="tm-card-head">
                  <span className="tm-card-title">Привилегированный помощник</span>
                  <button
                    type="button"
                    className="tm-btn tm-btn-subtle"
                    style={{ height: 24, padding: '0 8px' }}
                    disabled={helperPopoverClosing}
                    onClick={() => {
                      if (!helperPanelOpen) return;
                      setHelperPanelOpen(false);
                      focusProcessList();
                    }}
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
                      disabled={helperBusy || helperPopoverClosing}
                      onClick={() => {
                        if (!helperPanelOpen) return;
                        void runHelperAction(
                          'register',
                          'Задача помощника обновлена и подключена',
                        );
                      }}
                    >
                      Обновить задачу помощника (UAC)
                    </button>
                  )}

                  {helperVm.showRegisterButton && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-primary"
                      disabled={helperBusy || helperPopoverClosing}
                      onClick={() => {
                        if (!helperPanelOpen) return;
                        void runHelperAction(
                          'register',
                          'Режим администратора включён без повторных окон UAC',
                        );
                      }}
                    >
                      Включить режим администратора (один раз)
                    </button>
                  )}

                  {helperVm.showRunOnceButton && (
                    <button
                      type="button"
                      className="tm-btn"
                      disabled={helperBusy || helperPopoverClosing}
                      onClick={() => {
                        if (!helperPanelOpen) return;
                        void runHelperAction('once', 'Разовый сеанс администратора запущен');
                      }}
                    >
                      Запустить один раз (UAC)
                    </button>
                  )}

                  {!helperStatus.connected && helperStatus.taskRegistered && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-primary"
                      disabled={helperBusy || helperPopoverClosing}
                      onClick={() => {
                        if (!helperPanelOpen) return;
                        void runHelperAction(
                          'reconnect',
                          'Привилегированный помощник подключён',
                        );
                      }}
                    >
                      Переподключить
                    </button>
                  )}

                  {helperVm.showUnregisterButton && (
                    <button
                      type="button"
                      className="tm-btn tm-btn-danger"
                      disabled={helperBusy || helperPopoverClosing}
                      onClick={() => {
                        if (!helperPanelOpen) return;
                        void runHelperAction('unregister', 'Привилегированный помощник отключён');
                      }}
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
                    disabled={helperPopoverClosing}
                    className={`tm-switch${tmSettings.repeatPressHides ? ' is-on' : ''}`}
                    onClick={() => {
                      if (!helperPanelOpen) return;
                      void updateTmSettings({ repeatPressHides: !tmSettings.repeatPressHides });
                    }}
                  >
                    <span className="tm-switch-knob" />
                  </button>
                </div>
              </section>
              );
            })()}

            {toastPresence.mounted && retainedToast && (
              <div
                className="tm-toast"
                data-phase={toastPresence.phase}
                role="status"
                aria-live="polite"
              >
                {retainedToast}
              </div>
            )}
          </main>
        </div>
      </div>

      {/* 1-LEVEL SLIDING-TRACK CONTEXT MENU */}
      {contextMenuPresence.mounted && retainedContextMenu && (
        <ProcessContextMenu
          anchorX={retainedContextMenu.x}
          anchorY={retainedContextMenu.y}
          target={retainedContextMenu.target}
          phase={contextMenuPresence.phase}
          onAction={handleContextAction}
          onSetPriority={handleContextPriority}
          onClose={() => {
            contextMenuOpenRef.current = false;
            setContextMenu(null);
            if (!modalOpenRef.current) {
              focusProcessList();
            }
          }}
        />
      )}

      {/* CRITICAL OS PROCESS GUARD & FR-13 ELEVATION MODAL (`file-dialog-modal`) */}
      {modalPresence.mounted && retainedModalState && (
        <ProcessConfirmModal
          modal={retainedModalState}
          phase={modalPresence.phase}
          busy={helperBusy}
          onCancel={() => {
            if (helperBusy) return;
            modalOpenRef.current = false;
            setModalState(null);
            pendingOpRef.current = null;
            pendingStartupOpRef.current = null;
            if (activeSectionRef.current === 'processes') {
              focusProcessList();
            }
          }}
          onConfirmCritical={() => {
            if (!modalState || modalPresence.phase === 'closing') return;
            const pending = pendingOpRef.current;
            pendingOpRef.current = null;
            modalOpenRef.current = false;
            setModalState(null);
            if (pending) {
              void executeProcessOp(pending);
            }
            if (!modalOpenRef.current) {
              focusProcessList();
            }
          }}
          onEnableAdminPermanent={() => {
            if (!modalState || modalPresence.phase === 'closing') return;
            const pending = pendingOpRef.current;
            const pendingStartup = pendingStartupOpRef.current;
            void runHelperAction(
              'register',
              'Режим администратора включён без повторных окон UAC',
            ).then((ok) => {
              modalOpenRef.current = false;
              setModalState(null);
              pendingOpRef.current = null;
              pendingStartupOpRef.current = null;
              if (ok && pending) {
                void executeProcessOp(pending);
              } else if (ok && pendingStartup) {
                void executePendingStartupOp(pendingStartup);
              }
              if (!modalOpenRef.current && activeSectionRef.current === 'processes') {
                focusProcessList();
              }
            });
          }}
          onRunAdminOnce={() => {
            if (!modalState || modalPresence.phase === 'closing') return;
            const pending = pendingOpRef.current;
            const pendingStartup = pendingStartupOpRef.current;
            void runHelperAction('once', 'Разовый сеанс администратора запущен').then((ok) => {
              modalOpenRef.current = false;
              setModalState(null);
              pendingOpRef.current = null;
              pendingStartupOpRef.current = null;
              if (ok && pending) {
                void executeProcessOp(pending);
              } else if (ok && pendingStartup) {
                void executePendingStartupOp(pendingStartup);
              }
              if (!modalOpenRef.current && activeSectionRef.current === 'processes') {
                focusProcessList();
              }
            });
          }}
        />
      )}
    </div>
  );
};
