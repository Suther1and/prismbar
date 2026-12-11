import type {
  GpuAdapterMetrics,
  HelperStatusSnapshot,
  LockHolderKind,
  LockScanPhase,
  LockScanProgressEvent,
  LockTarget,
  PendingHandoff,
  ProcessActionErrorCode,
  ProcessDetails,
  ProcessEntry,
  ProcessPortInfo,
  ProcessPriorityLevel,
  ProcessesViewMode,
  SensorLayerSnapshot,
  SensorTierMode,
  StartupEntry,
  StartupListSnapshot,
  TaskManagerPollIntervalMs,
  TaskManagerProcessesSnapshot,
  TaskManagerSection,
  TaskManagerSettings,
  TaskManagerSubsystem,
  TopProcessInfo,
  UnifiedTelemetrySnapshot,
} from './ipc';

export interface TaskManagerSectionMeta {
  id: TaskManagerSection;
  label: string;
  heading: string;
  shortcut: string;
}

export const TASK_MANAGER_SECTIONS: ReadonlyArray<TaskManagerSectionMeta> = [
  { id: 'processes', label: 'Процессы', heading: 'Процессы', shortcut: '1' },
  {
    id: 'performance',
    label: 'Производительность',
    heading: 'Производительность',
    shortcut: '2',
  },
  { id: 'startup', label: 'Автозагрузка', heading: 'Автозагрузка', shortcut: '3' },
  { id: 'locks', label: 'Блокировки', heading: 'Инспектор блокировок', shortcut: 'Ctrl+L' },
];

export const TASK_MANAGER_SUBSYSTEMS: ReadonlyArray<{
  id: TaskManagerSubsystem;
  label: string;
}> = [
  { id: 'cpu', label: 'ЦП' },
  { id: 'ram', label: 'ОЗУ' },
  { id: 'gpu', label: 'ГП' },
  { id: 'disk', label: 'Диски' },
  { id: 'net', label: 'Сеть' },
];

export const TASK_MANAGER_POLL_OPTIONS: ReadonlyArray<{
  ms: TaskManagerPollIntervalMs;
  shortLabel: string;
  fullLabel: string;
}> = [
  { ms: 500, shortLabel: '0.5 с', fullLabel: 'Опрос 0.5 с' },
  { ms: 1000, shortLabel: '1 с', fullLabel: 'Опрос 1 с' },
  { ms: 2000, shortLabel: '2 с', fullLabel: 'Опрос 2 с' },
  { ms: 0, shortLabel: 'Пауза', fullLabel: 'Остановлено' },
];

export const DEFAULT_TASK_MANAGER_SETTINGS: TaskManagerSettings = {
  repeatPressHides: true,
  pollIntervalMs: 1000,
  sidebarCollapsed: false,
  processesViewMode: 'grouped',
  backgroundCollapsed: false,
  sensorTier: 'tier2',
};

export const TM_SYSTEM_COLLAPSED_STORAGE_KEY = 'prismbar.tm.systemCollapsed';

type MinimalStorage = Pick<Storage, 'getItem' | 'setItem'>;

function resolveBrowserStorage(storage?: MinimalStorage | null): MinimalStorage | null {
  if (storage !== undefined) return storage;
  if (typeof window === 'undefined') return null;
  try {
    return window.localStorage ?? null;
  } catch {
    return null;
  }
}

export function readPersistedSystemCollapsed(storage?: MinimalStorage | null): boolean {
  const store = resolveBrowserStorage(storage);
  if (!store) return false;
  try {
    return store.getItem(TM_SYSTEM_COLLAPSED_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

export function writePersistedSystemCollapsed(
  collapsed: boolean,
  storage?: MinimalStorage | null,
): void {
  const store = resolveBrowserStorage(storage);
  if (!store) return;
  try {
    store.setItem(TM_SYSTEM_COLLAPSED_STORAGE_KEY, collapsed ? '1' : '0');
  } catch {
    // Ignore restricted/quota storage write failures
  }
}

export function normalizeSensorTierMode(raw: string | null | undefined): SensorTierMode {
  switch ((raw ?? '').trim().toLowerCase()) {
    case 'tier1':
    case '1':
      return 'tier1';
    case 'tier3':
    case '3':
      return 'tier3';
    default:
      return 'tier2';
  }
}

export function normalizeProcessesViewMode(
  raw: string | null | undefined,
): ProcessesViewMode {
  return (raw ?? '').trim().toLowerCase() === 'flat' ? 'flat' : 'grouped';
}

export function normalizeTaskManagerSection(raw: string | null | undefined): TaskManagerSection {
  switch ((raw ?? '').trim().toLowerCase()) {
    case 'performance':
      return 'performance';
    case 'startup':
      return 'startup';
    case 'locks':
      return 'locks';
    default:
      return 'processes';
  }
}

export function normalizeTaskManagerSubsystem(
  raw: string | null | undefined,
): TaskManagerSubsystem {
  switch ((raw ?? '').trim().toLowerCase()) {
    case 'ram':
      return 'ram';
    case 'gpu':
      return 'gpu';
    case 'disk':
      return 'disk';
    case 'net':
      return 'net';
    default:
      return 'cpu';
  }
}

export function normalizePollIntervalMs(raw: number | null | undefined): TaskManagerPollIntervalMs {
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return 1000;
  if (raw <= 0) return 0;
  if (raw <= 750) return 500;
  if (raw <= 1500) return 1000;
  return 2000;
}

export function normalizeTaskManagerSettings(
  raw: Partial<TaskManagerSettings> | null | undefined,
): TaskManagerSettings {
  return {
    repeatPressHides: raw?.repeatPressHides ?? DEFAULT_TASK_MANAGER_SETTINGS.repeatPressHides,
    pollIntervalMs: normalizePollIntervalMs(raw?.pollIntervalMs),
    sidebarCollapsed: raw?.sidebarCollapsed ?? DEFAULT_TASK_MANAGER_SETTINGS.sidebarCollapsed,
    processesViewMode: normalizeProcessesViewMode(raw?.processesViewMode),
    backgroundCollapsed:
      raw?.backgroundCollapsed ?? DEFAULT_TASK_MANAGER_SETTINGS.backgroundCollapsed,
    sensorTier: normalizeSensorTierMode(raw?.sensorTier),
  };
}

export function formatPollIntervalLabel(ms: number): string {
  const norm = normalizePollIntervalMs(ms);
  const found = TASK_MANAGER_POLL_OPTIONS.find((opt) => opt.ms === norm);
  return found ? found.fullLabel : 'Опрос 1 с';
}

export function cycleTaskManagerSection(
  current: TaskManagerSection,
  reverse = false,
): TaskManagerSection {
  const idx = TASK_MANAGER_SECTIONS.findIndex((s) => s.id === current);
  const base = idx >= 0 ? idx : 0;
  const len = TASK_MANAGER_SECTIONS.length;
  const next = reverse ? (base - 1 + len) % len : (base + 1) % len;
  return TASK_MANAGER_SECTIONS[next].id;
}

export interface TaskManagerShortcutEvent {
  key: string;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  metaKey?: boolean;
  isEditingInput?: boolean;
  isInteractiveWidget?: boolean;
}

export interface TaskManagerShortcutContext {
  activeSection: TaskManagerSection;
  searchQuery: string;
  hasOpenPopover: boolean;
  hasOpenModal?: boolean;
  hasOpenContextMenu?: boolean;
  hasOpenDetails?: boolean;
}

export type TaskManagerShortcutAction =
  | { type: 'switch_section'; section: TaskManagerSection }
  | { type: 'focus_lock_input' }
  | { type: 'focus_search' }
  | { type: 'type_to_search'; char: string }
  | { type: 'toggle_freeze' }
  | { type: 'soft_kill' }
  | { type: 'kill_tree' }
  | { type: 'move_selection'; delta: 1 | -1 }
  | { type: 'expand_group' }
  | { type: 'collapse_group' }
  | { type: 'open_details' }
  | { type: 'close_modal' }
  | { type: 'close_context_menu' }
  | { type: 'close_popover' }
  | { type: 'clear_search' }
  | { type: 'close_details' }
  | { type: 'hide_window' };

/**
 * Pure keyboard shortcut resolver for Obsidian Task Manager (`EXPERIENCE.md`, Story 3.2):
 * - `Esc` cascades strictly: modal -> context menu -> helper popover -> clear search -> Details drawer -> hide window
 * - `1`..`3` switch Processes / Performance / Startup (when not typing in a text input)
 * - `Ctrl+Tab` / `Ctrl+Shift+Tab` cycle all 4 views
 * - `Ctrl+L` jumps straight to Lock Inspector (`Блокировки`)
 * - `Ctrl+F` or `/` focuses the workspace search input
 * - On `Процессы` outside input: `Space` freezes list order, `Del` / `Shift+Del` terminate / kill tree,
 *   `↑`/`↓`/`←`/`→`/`Enter` navigate/expand/inspect, printable chars seamlessly focus search (`type_to_search`).
 */
export function resolveTaskManagerShortcut(
  event: TaskManagerShortcutEvent,
  ctx: TaskManagerShortcutContext,
): TaskManagerShortcutAction | null {
  const key = event.key;
  const lower = key.toLowerCase();
  const ctrl = Boolean(event.ctrlKey);
  const shift = Boolean(event.shiftKey);
  const alt = Boolean(event.altKey);
  const meta = Boolean(event.metaKey);

  if (key === 'Escape' && !ctrl && !shift && !alt && !meta) {
    if (ctx.hasOpenModal) return { type: 'close_modal' };
    if (ctx.hasOpenContextMenu) return { type: 'close_context_menu' };
    if (ctx.hasOpenPopover) return { type: 'close_popover' };
    if (ctx.searchQuery.trim().length > 0) return { type: 'clear_search' };
    if (ctx.hasOpenDetails) return { type: 'close_details' };
    return { type: 'hide_window' };
  }

  // Modal and context menu own all non-Escape keys while open
  if (ctx.hasOpenModal || ctx.hasOpenContextMenu) {
    return null;
  }

  if (ctrl && !alt && !meta) {
    if (key === 'Tab') {
      return {
        type: 'switch_section',
        section: cycleTaskManagerSection(ctx.activeSection, shift),
      };
    }
    if (lower === 'l' || lower === 'д') {
      if (ctx.activeSection === 'locks') {
        return { type: 'focus_lock_input' };
      }
      return { type: 'switch_section', section: 'locks' };
    }
    if (lower === 'f' || lower === 'а') {
      return { type: 'focus_search' };
    }
  }

  if (!ctrl && !alt && !meta && !event.isEditingInput) {
    if (key === '1') return { type: 'switch_section', section: 'processes' };
    if (key === '2') return { type: 'switch_section', section: 'performance' };
    if (key === '3') return { type: 'switch_section', section: 'startup' };

    if (ctx.activeSection === 'processes') {
      if (key === ' ') {
        return event.isInteractiveWidget ? null : { type: 'toggle_freeze' };
      }
      if (key === '/') return { type: 'focus_search' };
      if (key === 'Delete') return shift ? { type: 'kill_tree' } : { type: 'soft_kill' };
      if (key === 'ArrowDown') return { type: 'move_selection', delta: 1 };
      if (key === 'ArrowUp') return { type: 'move_selection', delta: -1 };
      if (key === 'ArrowRight') return { type: 'expand_group' };
      if (key === 'ArrowLeft') return { type: 'collapse_group' };
      if (key === 'Enter') {
        return event.isInteractiveWidget ? null : { type: 'open_details' };
      }
      if (key.length === 1 && /[\p{L}\p{N}:._\-\\]/u.test(key)) {
        return { type: 'type_to_search', char: key };
      }
    }
  }

  return null;
}

export interface TaskManagerNavState {
  section: TaskManagerSection;
  subsystem: TaskManagerSubsystem;
  searchQuery: string;
  highlightedPid: number | null;
  lockTargetInput: string;
}

export function reduceTaskManagerHandoff(
  state: TaskManagerNavState,
  handoff: PendingHandoff | null | undefined,
): TaskManagerNavState {
  if (!handoff) return state;
  switch (handoff.kind) {
    case 'open_task_manager_section':
      return {
        ...state,
        section: normalizeTaskManagerSection(handoff.section),
        subsystem: handoff.subsystem
          ? normalizeTaskManagerSubsystem(handoff.subsystem)
          : state.subsystem,
      };
    case 'focus_process':
      return {
        ...state,
        section: 'processes',
        highlightedPid: handoff.pid,
        searchQuery: '',
      };
    case 'inspect_lock':
      return {
        ...state,
        section: 'locks',
        lockTargetInput:
          handoff.target.targetKind === 'port'
            ? `:${handoff.target.value}`
            : handoff.target.value,
      };
    default:
      return state;
  }
}

export interface HelperViewModel {
  roleLabel: 'Админ' | 'Обновить' | 'Обычный';
  roleTone: 'admin' | 'warn' | 'user';
  sidebarTitle: string;
  sidebarSubtitle: string;
  elevatedReady: boolean;
  showRegisterButton: boolean;
  showRunOnceButton: boolean;
  showReconnectButton: boolean;
  showRefreshVersionButton: boolean;
  showUnregisterButton: boolean;
  bannerText: string | null;
}

export function deriveHelperViewModel(
  status: HelperStatusSnapshot | null | undefined,
): HelperViewModel {
  if (!status || !status.connected) {
    const taskReg = Boolean(status?.taskRegistered);
    const pathMismatch = taskReg && Boolean(status?.taskPathMismatch);
    if (pathMismatch) {
      return {
        roleLabel: 'Обновить',
        roleTone: 'warn',
        sidebarTitle: 'Помощник от другой копии',
        sidebarSubtitle: 'Обновите задачу планировщика (UAC)',
        elevatedReady: false,
        showRegisterButton: false,
        showRunOnceButton: true,
        showReconnectButton: false,
        showRefreshVersionButton: true,
        showUnregisterButton: true,
        bannerText:
          'Задача помощника привязана к другой копии PrismBar. Обновите задачу в один клик (UAC).',
      };
    }
    return {
      roleLabel: 'Обычный',
      roleTone: 'user',
      sidebarTitle: taskReg ? 'Помощник не отвечает' : 'Режим без UAC выкл.',
      sidebarSubtitle: taskReg
        ? 'Задача создана · нажмите «Переподключить»'
        : 'Часть системных метрик скрыта («—»)',
      elevatedReady: false,
      showRegisterButton: !taskReg,
      showRunOnceButton: true,
      showReconnectButton: taskReg,
      showRefreshVersionButton: taskReg,
      showUnregisterButton: taskReg,
      bannerText: null,
    };
  }

  if (status.versionMismatch) {
    const hv = status.helperVersion ?? 'неизвестно';
    return {
      roleLabel: 'Обновить',
      roleTone: 'warn',
      sidebarTitle: 'Версия не совпадает',
      sidebarSubtitle: `Помощник ${hv} ≠ PrismBar ${status.appVersion}`,
      elevatedReady: false,
      showRegisterButton: false,
      showRunOnceButton: false,
      showReconnectButton: false,
      showRefreshVersionButton: true,
      showUnregisterButton: status.taskRegistered,
      bannerText: `Версия помощника (${hv}) устарела относительно PrismBar (${status.appVersion}). Обновите задачу в один клик.`,
    };
  }

  const isOnce = status.mode === 'once';
  return {
    roleLabel: 'Админ',
    roleTone: 'admin',
    sidebarTitle: isOnce ? 'Разовый режим админа' : 'Помощник активен',
    sidebarSubtitle: isOnce
      ? 'Без фоновой задачи · до выхода PrismBar'
      : 'UAC без повторных окон',
    elevatedReady: true,
    showRegisterButton: isOnce && !status.taskRegistered,
    showRunOnceButton: false,
    showReconnectButton: false,
    showRefreshVersionButton: false,
    showUnregisterButton: status.taskRegistered,
    bannerText: null,
  };
}

export function formatTempHonest(tempC: number | null | undefined): string {
  if (typeof tempC !== 'number' || !Number.isFinite(tempC) || tempC <= 0) {
    return '—';
  }
  return `${Math.round(tempC)}°C`;
}

export function formatDiskThroughput(readBytesPerSec: number, writeBytesPerSec: number): string {
  const total = Math.max(0, readBytesPerSec) + Math.max(0, writeBytesPerSec);
  const mb = total / (1024 * 1024);
  if (mb >= 100) return `${Math.round(mb)} МБ/с`;
  if (mb >= 1) return `${mb.toFixed(1)} МБ/с`;
  const kb = total / 1024;
  if (kb >= 1) return `${Math.round(kb)} КБ/с`;
  return '0.0 МБ/с';
}

export function formatNetworkSpeedRu(
  rxBytesPerSec: number,
  txBytesPerSec: number,
  online: boolean,
): string {
  if (!online) return '—';
  const totalBitsPerSec = (Math.max(0, rxBytesPerSec) + Math.max(0, txBytesPerSec)) * 8;
  const mbps = totalBitsPerSec / 1_000_000;
  if (mbps >= 100) return `${Math.round(mbps)} Мбит/с`;
  if (mbps >= 0.1) return `${mbps.toFixed(1)} Мбит/с`;
  const kbps = totalBitsPerSec / 1_000;
  if (kbps >= 1) return `${Math.round(kbps)} Кбит/с`;
  return '0.0 Мбит/с';
}

export function formatRamPairRu(usedGb: number, totalGb: number): string {
  if (!Number.isFinite(totalGb) || totalGb <= 0) return '—';
  const used = Number.isFinite(usedGb) ? usedGb.toFixed(1) : '0.0';
  const total = Math.round(totalGb);
  return `${used} / ${total} ГБ`;
}

export function formatUptimeRu(uptimeSecs: number): string {
  if (!Number.isFinite(uptimeSecs) || uptimeSecs <= 0) return '—';
  const total = Math.floor(uptimeSecs);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const hh = String(hours).padStart(2, '0');
  const mm = String(mins).padStart(2, '0');
  const ss = String(secs).padStart(2, '0');
  return days > 0 ? `${days}д ${hh}:${mm}:${ss}` : `${hh}:${mm}:${ss}`;
}

export interface TelemetryStripCell {
  subsystem: TaskManagerSubsystem;
  label: string;
  value: string;
  tone: 'normal' | 'warn' | 'danger';
}

function usageTone(pct: number): 'normal' | 'warn' | 'danger' {
  if (pct >= 88) return 'danger';
  if (pct >= 70) return 'warn';
  return 'normal';
}

export function selectPrimaryGpuIndex(
  gpus: readonly GpuAdapterMetrics[] | null | undefined,
): number {
  if (!gpus || gpus.length === 0) return 0;
  let bestIdx = 0;
  for (let i = 1; i < gpus.length; i += 1) {
    const cand = gpus[i];
    const best = gpus[bestIdx];
    if (cand.isDiscrete !== best.isDiscrete) {
      if (cand.isDiscrete) bestIdx = i;
      continue;
    }
    if (cand.vramTotalGb > best.vramTotalGb) {
      bestIdx = i;
    }
  }
  return bestIdx;
}

/**
 * Builds the flat 5-metric tonal strip cells (`ЦП`, `ОЗУ`, `ГП`, `Диск`, `Сеть`) matching `DESIGN.md`.
 * Strictly displays honest `—` for unavailable or elevated-only sensors when Helper is not ready.
 */
export function buildTelemetryStripCells(
  snap: UnifiedTelemetrySnapshot | null | undefined,
  elevatedReady: boolean,
): TelemetryStripCell[] {
  if (!snap) {
    return [
      { subsystem: 'cpu', label: 'ЦП', value: '—', tone: 'normal' },
      { subsystem: 'ram', label: 'ОЗУ', value: '—', tone: 'normal' },
      { subsystem: 'gpu', label: 'ГП', value: '—', tone: 'normal' },
      { subsystem: 'disk', label: 'Диск', value: '—', tone: 'normal' },
      { subsystem: 'net', label: 'Сеть', value: '—', tone: 'normal' },
    ];
  }

  const cpuTemp = formatTempHonest(snap.cpuTempC ?? snap.sensors?.cpuTempC);
  const gpus = snap.gpus ?? [];
  const primaryGpu = gpus.length > 0 ? gpus[selectPrimaryGpuIndex(gpus)] : null;
  const gpuAvail = Boolean(primaryGpu) || snap.gpuAvailable;
  const gpuName = primaryGpu?.name ?? snap.gpuName;
  const gpuPct = primaryGpu?.utilizationPct ?? snap.gpuPct;
  const gpuTemp = formatTempHonest(primaryGpu ? primaryGpu.tempC : snap.gpuTempC);
  const vramUsed = primaryGpu?.vramUsedGb ?? snap.vramUsedGb;
  const vramTotal = primaryGpu?.vramTotalGb ?? snap.vramTotalGb;
  const gpuLabel = gpuAvail ? `ГП · ${gpuName}` : 'ГП';
  const vramTotalStr = vramTotal < 2 ? vramTotal.toFixed(1) : String(Math.round(vramTotal));
  const gpuVal = gpuAvail
    ? vramTotal > 0
      ? `${gpuPct}% · ${vramUsed.toFixed(1)}/${vramTotalStr} ГБ · ${gpuTemp}`
      : `${gpuPct}% · ${gpuTemp}`
    : '—';

  const primaryDisk = snap.disks[0];
  const diskLabel = primaryDisk ? `Диск ${primaryDisk.mount}` : 'Диск';
  const diskThroughput = formatDiskThroughput(
    snap.diskReadBytesPerSec,
    snap.diskWriteBytesPerSec,
  );
  const rawDiskTemp = primaryDisk?.tempC ?? snap.nvmeTempC ?? snap.sensors?.nvmeTemps?.[0]?.tempC;
  const diskTemp = elevatedReady ? formatTempHonest(rawDiskTemp) : '—';
  const netKind =
    snap.network.kind === 'wifi'
      ? 'Wi-Fi'
      : snap.network.kind === 'ethernet'
        ? 'Ethernet'
        : 'Офлайн';
  const netVal = formatNetworkSpeedRu(
    snap.network.rxBytesPerSec,
    snap.network.txBytesPerSec,
    snap.network.online,
  );

  return [
    {
      subsystem: 'cpu',
      label: `ЦП · ${snap.cpuName}`,
      value: `${snap.cpuPct}% · ${cpuTemp}`,
      tone: usageTone(snap.cpuPct),
    },
    {
      subsystem: 'ram',
      label: `ОЗУ · ${snap.ramPct}%`,
      value: formatRamPairRu(snap.ramUsedGb, snap.ramTotalGb),
      tone: usageTone(snap.ramPct),
    },
    {
      subsystem: 'gpu',
      label: gpuLabel,
      value: gpuVal,
      tone: gpuAvail ? usageTone(gpuPct) : 'normal',
    },
    {
      subsystem: 'disk',
      label: diskLabel,
      value: `${diskThroughput} · ${diskTemp}`,
      tone: primaryDisk && primaryDisk.usedPct >= 92 ? 'warn' : 'normal',
    },
    {
      subsystem: 'net',
      label: `Сеть · ${netKind}`,
      value: netVal,
      tone: snap.network.online ? 'normal' : 'warn',
    },
  ];
}

export function filterTopProcesses(
  processes: readonly TopProcessInfo[],
  query: string,
): TopProcessInfo[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...processes];
  return processes.filter((p) => {
    if (p.name.toLowerCase().includes(q)) return true;
    if (String(p.pid).includes(q)) return true;
    return p.pids.some((pid) => String(pid).includes(q));
  });
}

export interface ProcessColumnTotalCell {
  value: string;
  tone: 'normal' | 'warn' | 'danger';
  tooltip: string;
}

export interface ProcessColumnTotals {
  cpu: ProcessColumnTotalCell;
  ram: ProcessColumnTotalCell;
  gpu: ProcessColumnTotalCell;
  disk: ProcessColumnTotalCell;
  net: ProcessColumnTotalCell;
}

/**
 * Builds live system resource totals rendered directly below `ЦП`, `ОЗУ`, `ГП`, `Диск`, `Сеть`
 * column labels in the Processes table header. Falls back honestly to `—` when telemetry is absent,
 * GPU is unavailable, or network is offline.
 */
export function buildProcessColumnTotals(
  snap: UnifiedTelemetrySnapshot | null | undefined,
): ProcessColumnTotals {
  if (!snap) {
    const empty: ProcessColumnTotalCell = {
      value: '—',
      tone: 'normal',
      tooltip: 'Нет данных телеметрии',
    };
    return { cpu: empty, ram: empty, gpu: empty, disk: empty, net: empty };
  }

  const cpuPct = Number.isFinite(snap.cpuPct)
    ? Math.max(0, Math.min(100, Math.round(snap.cpuPct)))
    : 0;
  const ramPct = Number.isFinite(snap.ramPct)
    ? Math.max(0, Math.min(100, Math.round(snap.ramPct)))
    : 0;

  const gpus = snap.gpus ?? [];
  const primaryGpu = gpus.length > 0 ? gpus[selectPrimaryGpuIndex(gpus)] : null;
  const gpuAvail = Boolean(primaryGpu) || snap.gpuAvailable;
  const rawGpuPct = primaryGpu?.utilizationPct ?? snap.gpuPct;
  const gpuPct = Number.isFinite(rawGpuPct)
    ? Math.max(0, Math.min(100, Math.round(rawGpuPct)))
    : 0;
  const gpuName = primaryGpu?.name ?? snap.gpuName;
  const vramUsed = primaryGpu?.vramUsedGb ?? snap.vramUsedGb;
  const vramTotal = primaryGpu?.vramTotalGb ?? snap.vramTotalGb;
  const vramTotalStr = vramTotal < 2 ? vramTotal.toFixed(1) : String(Math.round(vramTotal));

  const diskVal = formatDiskThroughput(snap.diskReadBytesPerSec, snap.diskWriteBytesPerSec);
  const maxDiskActive = (snap.disks ?? []).reduce(
    (max, d) =>
      Math.max(max, typeof d.activePct === 'number' && Number.isFinite(d.activePct) ? d.activePct : 0),
    0,
  );

  const netOnline = Boolean(snap.network?.online);
  const netVal = formatNetworkSpeedRu(
    snap.network?.rxBytesPerSec ?? 0,
    snap.network?.txBytesPerSec ?? 0,
    netOnline,
  );
  const netPeakBitsPerSec =
    Math.max(
      Math.max(0, snap.network?.rxBytesPerSec ?? 0),
      Math.max(0, snap.network?.txBytesPerSec ?? 0),
    ) * 8;
  const linkSpeedBps = snap.network?.linkSpeedBps ?? 0;
  const netUtilPct =
    netOnline && Number.isFinite(linkSpeedBps) && linkSpeedBps > 0
      ? Math.min(100, (netPeakBitsPerSec / linkSpeedBps) * 100)
      : 0;

  return {
    cpu: {
      value: `${cpuPct}%`,
      tone: usageTone(cpuPct),
      tooltip:
        typeof snap.cpuFreqGhz === 'number' && Number.isFinite(snap.cpuFreqGhz) && snap.cpuFreqGhz > 0
          ? `ЦП (${snap.cpuName}): ${cpuPct}% · ${snap.cpuFreqGhz.toFixed(2)} ГГц`
          : `ЦП (${snap.cpuName}): ${cpuPct}%`,
    },
    ram: {
      value: `${ramPct}%`,
      tone: usageTone(ramPct),
      tooltip: `ОЗУ: ${formatRamPairRu(snap.ramUsedGb, snap.ramTotalGb)} (${ramPct}%)`,
    },
    gpu: gpuAvail
      ? {
          value: `${gpuPct}%`,
          tone: usageTone(gpuPct),
          tooltip:
            vramTotal > 0
              ? `ГП (${gpuName}): ${gpuPct}% · VRAM ${vramUsed.toFixed(1)}/${vramTotalStr} ГБ`
              : `ГП (${gpuName}): ${gpuPct}%`,
        }
      : {
          value: '—',
          tone: 'normal',
          tooltip: 'Видеоадаптер недоступен',
        },
    disk: {
      value: diskVal,
      tone: usageTone(maxDiskActive),
      tooltip: `Диск: ${diskVal} · активность ${Math.round(maxDiskActive)}%`,
    },
    net: netOnline
      ? {
          value: netVal,
          tone: usageTone(netUtilPct),
          tooltip: `Сеть (${snap.network.adapterName || 'Активна'}): ${netVal}`,
        }
      : {
          value: '—',
          tone: 'warn',
          tooltip: 'Сеть: Офлайн',
        },
  };
}

export type MockHelperPreset =
  | 'non_admin'
  | 'admin_scheduled'
  | 'admin_once'
  | 'version_mismatch'
  | 'disconnected_registered'
  | 'task_path_mismatch';

export function createMockHelperStatus(
  preset: MockHelperPreset = 'non_admin',
): HelperStatusSnapshot {
  switch (preset) {
    case 'admin_scheduled':
      return {
        connected: true,
        mode: 'scheduled',
        taskRegistered: true,
        taskPathMismatch: false,
        helperPid: 4820,
        helperVersion: '3.3.2',
        appVersion: '3.3.2',
        versionMismatch: false,
        etwActive: true,
        elevatedRelayActive: true,
        lastError: null,
      };
    case 'admin_once':
      return {
        connected: true,
        mode: 'once',
        taskRegistered: false,
        taskPathMismatch: false,
        helperPid: 6104,
        helperVersion: '3.3.2',
        appVersion: '3.3.2',
        versionMismatch: false,
        etwActive: true,
        elevatedRelayActive: true,
        lastError: null,
      };
    case 'version_mismatch':
      return {
        connected: true,
        mode: 'scheduled',
        taskRegistered: true,
        taskPathMismatch: false,
        helperPid: 4820,
        helperVersion: '3.3.1',
        appVersion: '3.3.2',
        versionMismatch: true,
        etwActive: false,
        elevatedRelayActive: false,
        lastError:
          'Версия помощника (3.3.1) отличается от PrismBar (3.3.2). Обновите задачу помощника.',
      };
    case 'task_path_mismatch':
      return {
        connected: false,
        mode: 'scheduled',
        taskRegistered: true,
        taskPathMismatch: true,
        helperPid: null,
        helperVersion: null,
        appVersion: '3.3.2',
        versionMismatch: false,
        etwActive: false,
        elevatedRelayActive: false,
        lastError:
          'Задача помощника привязана к другой копии PrismBar. Нажмите «Обновить задачу помощника (UAC)».',
      };
    case 'disconnected_registered':
      return {
        connected: false,
        mode: 'none',
        taskRegistered: true,
        taskPathMismatch: false,
        helperPid: null,
        helperVersion: null,
        appVersion: '3.3.2',
        versionMismatch: false,
        etwActive: false,
        elevatedRelayActive: false,
        lastError: null,
      };
    case 'non_admin':
    default:
      return {
        connected: false,
        mode: 'none',
        taskRegistered: false,
        taskPathMismatch: false,
        helperPid: null,
        helperVersion: null,
        appVersion: '3.3.2',
        versionMismatch: false,
        etwActive: false,
        elevatedRelayActive: false,
        lastError: null,
      };
  }
}

export type MockSensorPreset = 'tier1' | 'tier2_absent' | 'tier2_hwinfo' | 'tier3_pawnio' | 'tier3_reboot';

export function createMockSensorLayer(
  elevatedReady: boolean,
  preset: MockSensorPreset = 'tier2_absent',
): SensorLayerSnapshot {
  const nvmeTemps = elevatedReady
    ? [
        { driveIndex: 0, model: 'Samsung 990 PRO 1TB', tempC: 41 },
        { driveIndex: 1, model: 'WD_BLACK SN850X 2TB', tempC: 38 },
      ]
    : [];

  switch (preset) {
    case 'tier1':
      return {
        requestedTier: 'tier1',
        activeTier: 'tier1',
        cpuTempC: null,
        cpuTempSource: 'unavailable',
        cpuCoreTempsC: [],
        fans: [],
        nvmeTemps,
        tier2Bridge: null,
        tier3Status: {
          installed: false,
          active: false,
          rebootRequired: false,
          moduleLoaded: null,
          detail: 'Уровень 3 не установлен (античит-совместимый режим)',
        },
        antiCheatWarning: false,
      };
    case 'tier2_hwinfo':
      return {
        requestedTier: 'tier2',
        activeTier: 'tier2',
        cpuTempC: 58.4,
        cpuTempSource: 'HWiNFO',
        cpuCoreTempsC: [54, 56, 59, 55, 57, 60, 54, 53],
        fans: [
          { name: 'CPU Fan', rpm: 1240, source: 'HWiNFO' },
          { name: 'Корпус 1', rpm: 890, source: 'HWiNFO' },
          { name: 'Корпус 2', rpm: 860, source: 'HWiNFO' },
        ],
        nvmeTemps,
        tier2Bridge: 'HWiNFO',
        tier3Status: {
          installed: false,
          active: false,
          rebootRequired: false,
          moduleLoaded: null,
          detail: 'Уровень 3 не установлен (античит-совместимый режим)',
        },
        antiCheatWarning: false,
      };
    case 'tier3_pawnio':
      return {
        requestedTier: 'tier3',
        activeTier: 'tier3',
        cpuTempC: 59.2,
        cpuTempSource: 'PawnIO',
        cpuCoreTempsC: [],
        fans: [],
        nvmeTemps,
        tier2Bridge: null,
        tier3Status: {
          installed: true,
          active: true,
          rebootRequired: false,
          moduleLoaded: 'AMDFamily17.bin',
          detail: 'PawnIO активен (AMDFamily17.bin)',
        },
        antiCheatWarning: true,
      };
    case 'tier3_reboot':
      return {
        requestedTier: 'tier2',
        activeTier: 'tier1',
        cpuTempC: null,
        cpuTempSource: 'unavailable',
        cpuCoreTempsC: [],
        fans: [],
        nvmeTemps,
        tier2Bridge: null,
        tier3Status: {
          installed: true,
          active: false,
          rebootRequired: true,
          moduleLoaded: null,
          detail: 'Требуется перезагрузка Windows для завершения операции с PawnIO',
        },
        antiCheatWarning: true,
      };
    case 'tier2_absent':
    default:
      return {
        requestedTier: 'tier2',
        activeTier: 'tier1',
        cpuTempC: null,
        cpuTempSource: 'unavailable',
        cpuCoreTempsC: [],
        fans: [],
        nvmeTemps,
        tier2Bridge: null,
        tier3Status: {
          installed: false,
          active: false,
          rebootRequired: false,
          moduleLoaded: null,
          detail: 'Уровень 3 не установлен (античит-совместимый режим)',
        },
        antiCheatWarning: false,
      };
  }
}

export function createMockUnifiedTelemetry(
  elevatedReady: boolean,
  sensorPreset: MockSensorPreset = 'tier2_absent',
): UnifiedTelemetrySnapshot {
  const now = Date.now();
  const sensors = createMockSensorLayer(elevatedReady, sensorPreset);
  const perCore = [
    42.4, 31.8, 56.2, 24.0, 38.6, 19.5, 48.1, 27.3,
    22.0, 35.4, 18.2, 41.7, 15.6, 28.9, 14.2, 21.4,
  ];
  const gpus: GpuAdapterMetrics[] = [
    {
      id: 'luid:0x00000000_0x00010b4c',
      name: 'RTX 4080',
      vendor: 'NVIDIA',
      isDiscrete: true,
      luidHigh: 0,
      luidLow: 0x00010b4c,
      utilizationPct: 19,
      tempC: 52,
      vramUsedGb: 4.2,
      vramTotalGb: 16,
      vramPct: 26,
      sharedVramUsedGb: 0.4,
      sharedVramTotalGb: 32,
      powerW: 138.4,
      clockMhz: 2520,
      encodePct: 11,
      decodePct: 4,
    },
    {
      id: 'luid:0x00000000_0x00011c02',
      name: 'Radeon Graphics',
      vendor: 'AMD',
      isDiscrete: false,
      luidHigh: 0,
      luidLow: 0x00011c02,
      utilizationPct: 4,
      tempC: null,
      vramUsedGb: 0.2,
      vramTotalGb: 0.5,
      vramPct: 40,
      sharedVramUsedGb: 0.6,
      sharedVramTotalGb: 32,
      powerW: null,
      clockMhz: null,
      encodePct: 0,
      decodePct: 2,
    },
  ];
  const topCpu: TopProcessInfo[] = [
    {
      pid: 14820,
      pids: [14820],
      name: 'Adobe Premiere Pro',
      memGb: 4.8,
      vramGb: 3.1,
      usesGpu: true,
      cpuPct: 18,
      cpuPctExact: 18.4,
      gpuPct: 14.0,
      hwnd: 0x3030,
    },
    {
      pid: 8412,
      pids: [8412, 8416, 8422, 8501, 8612],
      name: 'Google Chrome',
      memGb: 3.1,
      vramGb: 0.6,
      usesGpu: true,
      cpuPct: 8,
      cpuPctExact: 7.8,
      gpuPct: 3.8,
      hwnd: 0x1010,
    },
    {
      pid: 10240,
      pids: [10240, 10288, 10312],
      name: 'VS Code',
      memGb: 1.9,
      vramGb: 0.2,
      usesGpu: true,
      cpuPct: 4,
      cpuPctExact: 4.2,
      gpuPct: 1.2,
      hwnd: 0x2020,
    },
  ];

  return {
    timestampMs: now,
    cpuName: 'Ryzen 9',
    cpuModelFull: 'AMD Ryzen 9 7950X 16-Core Processor',
    cpuPct: 28,
    cpuFreqGhz: 4.85,
    cpuCores: 16,
    cpuPhysicalCores: 16,
    cpuPerCorePct: perCore,
    cpuTempC: sensors.cpuTempC,
    totalThreadCount: 3184,
    totalHandleCount: 112_480,
    ramUsedGb: 18.4,
    ramTotalGb: 64,
    ramPct: 29,
    ramAvailableGb: 45.6,
    ramCachedGb: 14.2,
    ramCommitUsedGb: 23.8,
    ramCommitLimitGb: 72.0,
    ramPagedPoolGb: 0.7,
    ramNonPagedPoolGb: 0.5,
    gpuAvailable: true,
    gpuName: 'RTX 4080',
    gpuPct: 19,
    gpuTempC: 52,
    vramUsedGb: 4.2,
    vramTotalGb: 16,
    vramPct: 26,
    gpus,
    disks: [
      {
        mount: 'C:',
        name: 'System NVMe',
        usedGb: 412.5,
        totalGb: 953.0,
        freeGb: 540.5,
        usedPct: 43,
        kind: 'NVMe',
        readBytesPerSec: 34_600_000,
        writeBytesPerSec: 13_900_000,
        activePct: 19.4,
        tempC: elevatedReady ? 41 : null,
        physicalDriveIndex: 0,
      },
      {
        mount: 'D:',
        name: 'Projects',
        usedGb: 620.0,
        totalGb: 1862.0,
        freeGb: 1242.0,
        usedPct: 33,
        kind: 'NVMe',
        readBytesPerSec: 6_200_000,
        writeBytesPerSec: 2_400_000,
        activePct: 4.2,
        tempC: elevatedReady ? 38 : null,
        physicalDriveIndex: 1,
      },
    ],
    diskReadBytesPerSec: 34_600_000,
    diskWriteBytesPerSec: 13_900_000,
    nvmeTempC: elevatedReady ? 41 : null,
    network: {
      online: true,
      kind: 'ethernet',
      adapterName: 'Ethernet · Realtek 2.5GbE',
      localIp: '192.168.1.42',
      rxBytesPerSec: 1_450_000,
      txBytesPerSec: 180_000,
      pingMs: 12,
      pingHost: '1.1.1.1',
      linkSpeedBps: 2_500_000_000,
      sessionRxBytes: 1_942_000_000,
      sessionTxBytes: 318_000_000,
      sessionStartedAtMs: now - 3_600_000,
    },
    uptimeSecs: 24_138,
    totalProcessCount: 164,
    topProcesses: [
      {
        pid: 8412,
        pids: [8412, 8416, 8422, 8501, 8612],
        name: 'Chrome',
        memGb: 4.6,
        vramGb: 0.6,
        usesGpu: true,
        cpuPct: 8,
        cpuPctExact: 7.8,
        gpuPct: 3.8,
        hwnd: 0x1010,
      },
      {
        pid: 10240,
        pids: [10240, 10288, 10312],
        name: 'VS Code',
        memGb: 2.3,
        vramGb: 0.2,
        usesGpu: true,
        cpuPct: 5,
        cpuPctExact: 4.2,
        gpuPct: 1.2,
        hwnd: 0x2020,
      },
      {
        pid: 14820,
        pids: [14820],
        name: 'Blender',
        memGb: 1.9,
        vramGb: 3.1,
        usesGpu: true,
        cpuPct: 11,
        cpuPctExact: 11.4,
        gpuPct: 14.0,
        hwnd: 0x3030,
      },
      {
        pid: 5510,
        pids: [5510, 5514],
        name: 'Kapsula',
        memGb: 0.4,
        vramGb: 0.1,
        usesGpu: true,
        cpuPct: 1,
        cpuPctExact: 1.4,
        gpuPct: 0.4,
        hwnd: 0x4040,
      },
      {
        pid: 9320,
        pids: [9320],
        name: 'Telegram',
        memGb: 0.3,
        vramGb: 0.0,
        usesGpu: false,
        cpuPct: 1,
        cpuPctExact: 0.8,
        gpuPct: 0,
        hwnd: 0x5050,
      },
    ],
    gpuProcesses: [
      {
        pid: 14820,
        pids: [14820],
        name: 'Blender',
        memGb: 1.9,
        vramGb: 3.1,
        usesGpu: true,
        cpuPct: 11,
        cpuPctExact: 11.4,
        gpuPct: 14.0,
        hwnd: 0x3030,
      },
      {
        pid: 8412,
        pids: [8412, 8416, 8422, 8501, 8612],
        name: 'Chrome',
        memGb: 4.6,
        vramGb: 0.6,
        usesGpu: true,
        cpuPct: 8,
        cpuPctExact: 7.8,
        gpuPct: 3.8,
        hwnd: 0x1010,
      },
    ],
    topCpuProcesses: topCpu,
    topRamProcesses: [topCpu[0], topCpu[1], topCpu[2]],
    topGpuProcesses: [topCpu[0], topCpu[1], topCpu[2]],
    sensors,
  };
}

export function createMockPerformanceHistory(
  elevatedReady: boolean,
  sensorPreset: MockSensorPreset = 'tier2_absent',
  count = 60,
): UnifiedTelemetrySnapshot[] {
  const base = createMockUnifiedTelemetry(elevatedReady, sensorPreset);
  const n = Math.max(1, Math.min(60, Math.floor(count)));
  return Array.from({ length: n }, (_, i) => {
    const wave1 = Math.sin(i * 0.28);
    const wave2 = Math.cos(i * 0.19);
    const cpuPct = Math.max(8, Math.min(92, Math.round(base.cpuPct + wave1 * 11 + wave2 * 4)));
    const ramPct = Math.max(18, Math.min(95, Math.round(base.ramPct + Math.sin(i * 0.08) * 2)));
    const gpu0Pct = Math.max(4, Math.min(95, Math.round(base.gpuPct + wave2 * 9 + wave1 * 5)));
    const gpu1Pct = Math.max(1, Math.min(35, Math.round(4 + Math.abs(Math.sin(i * 0.22)) * 6)));
    const diskRead = Math.max(
      2_000_000,
      Math.round(base.diskReadBytesPerSec * (0.45 + Math.abs(Math.sin(i * 0.34)) * 1.15)),
    );
    const diskWrite = Math.max(
      1_000_000,
      Math.round(base.diskWriteBytesPerSec * (0.35 + Math.abs(Math.cos(i * 0.27)) * 1.1)),
    );
    const netRx = Math.max(
      120_000,
      Math.round(base.network.rxBytesPerSec * (0.4 + Math.abs(Math.sin(i * 0.31)) * 1.2)),
    );
    const netTx = Math.max(
      40_000,
      Math.round(base.network.txBytesPerSec * (0.5 + Math.abs(Math.cos(i * 0.24)) * 1.4)),
    );
    const gpus = (base.gpus ?? []).map((g, idx) =>
      idx === 0
        ? {
            ...g,
            utilizationPct: gpu0Pct,
            vramPct: Math.max(10, Math.min(95, g.vramPct + (i % 7 === 0 ? 1 : 0))),
          }
        : {
            ...g,
            utilizationPct: gpu1Pct,
          },
    );
    return {
      ...base,
      timestampMs: base.timestampMs - (n - 1 - i) * 1000,
      cpuPct,
      ramPct,
      gpuPct: gpu0Pct,
      gpus,
      diskReadBytesPerSec: diskRead,
      diskWriteBytesPerSec: diskWrite,
      disks: base.disks.map((d, idx) =>
        idx === 0
          ? { ...d, readBytesPerSec: diskRead, writeBytesPerSec: diskWrite }
          : {
              ...d,
              readBytesPerSec: Math.round(diskRead * 0.18),
              writeBytesPerSec: Math.round(diskWrite * 0.16),
            },
      ),
      network: {
        ...base.network,
        rxBytesPerSec: netRx,
        txBytesPerSec: netTx,
      },
    };
  });
}

// ======================= STORY 3.2: PROCESSES WORKSPACE DOMAIN ENGINE =======================

export type ProcessCategory = 'games' | 'apps' | 'background' | 'system';
export type ProcessFilterChip =
  | 'all'
  | 'games'
  | 'apps'
  | 'background'
  | 'system'
  | 'hung'
  | 'gpu';
export type ProcessSortColumn =
  | 'category'
  | 'name'
  | 'pid'
  | 'cpu'
  | 'ram'
  | 'gpu'
  | 'disk'
  | 'net';
export type ProcessSortDir = 'asc' | 'desc';

export const PROCESS_CATEGORY_META: Record<
  ProcessCategory,
  { label: string; sectionLabel: string; rank: number }
> = {
  games: { label: 'Игра', sectionLabel: 'Игры', rank: 0 },
  apps: { label: 'Приложение', sectionLabel: 'Приложения', rank: 1 },
  background: { label: 'Фоновый', sectionLabel: 'Фоновые процессы', rank: 2 },
  system: { label: 'Системный', sectionLabel: 'Системные процессы', rank: 3 },
};

export const PROCESS_FILTER_CHIPS: ReadonlyArray<{ id: ProcessFilterChip; label: string }> = [
  { id: 'all', label: 'Все' },
  { id: 'games', label: 'Игры' },
  { id: 'apps', label: 'Приложения' },
  { id: 'background', label: 'Фоновые' },
  { id: 'system', label: 'Системные' },
  { id: 'hung', label: 'Зависшие' },
  { id: 'gpu', label: 'GPU' },
];

export const SAFE_PROCESS_PRIORITIES: ReadonlyArray<{
  id: ProcessPriorityLevel;
  label: string;
  shortLabel: string;
}> = [
  { id: 'idle', label: 'Низкий', shortLabel: 'Низ.' },
  { id: 'below_normal', label: 'Ниже обычного', shortLabel: 'Ниже' },
  { id: 'normal', label: 'Обычный', shortLabel: 'Обыч.' },
  { id: 'above_normal', label: 'Выше обычного', shortLabel: 'Выше' },
  { id: 'high', label: 'Высокий', shortLabel: 'Выс.' },
];

const UNGROUPED_CLI_SET = new Set([
  'pwsh',
  'powershell',
  'cmd',
  'python',
  'pythonw',
  'python3',
  'node',
  'deno',
  'bun',
  'bash',
  'sh',
  'wsl',
  'conhost',
  'ruby',
  'perl',
  'php',
  'java',
  'javaw',
  'dotnet',
  'cargo',
  'rustc',
  'git',
  'ffmpeg',
]);

const CRITICAL_OS_SET = new Set([
  'system',
  'csrss',
  'lsass',
  'wininit',
  'smss',
  'services',
  'winlogon',
  'dwm',
]);

const SYSTEM_OS_SET = new Set([
  'system',
  'registry',
  'idle',
  'system idle process',
  'memory compression',
  'ntoskrnl',
  'csrss',
  'lsass',
  'lsaiso',
  'wininit',
  'smss',
  'services',
  'winlogon',
  'dwm',
  'svchost',
  'sihost',
  'ctfmon',
  'runtimebroker',
  'searchhost',
  'searchindexer',
  'searchapp',
  'searchprotocolhost',
  'searchfilterhost',
  'startmenuexperiencehost',
  'shellexperiencehost',
  'shellhost',
  'textinputhost',
  'lockapp',
  'fontdrvhost',
  'spoolsv',
  'msmpeng',
  'nissrv',
  'securityhealthservice',
  'securityhealthsystray',
  'audiodg',
  'dllhost',
  'taskhostw',
  'conhost',
  'wmiprvse',
  'wmiadap',
  'wlanext',
  'dashost',
  'smartscreen',
  'applicationframehost',
  'systemsettings',
  'widgetservice',
  'widgets',
  'phoneexperiencehost',
  'explorer',
  'vmmem',
  'vmmemwsl',
  'tiworker',
  'trustedinstaller',
  'wuauclt',
  'usocoreworker',
  'mousocoreworker',
  'compkgsrv',
  'useroobebroker',
  'backgroundtaskhost',
  'taskmgr',
  'mmc',
  'msiexec',
  'wudfhost',
  'werfault',
  'sppsvc',
  'SgrmBroker'.toLowerCase(),
  'aggregatorhost',
  'crossdeviceresume',
]);

const USER_SYSTEM32_APPS = new Set([
  'notepad',
  'mspaint',
  'calc',
  'calculatorapp',
  'snippingtool',
  'mstsc',
  'wordpad',
  'windowsterminal',
  'wt',
  'cmd',
  'powershell',
]);

const NON_GAME_EXCLUDED_SET = new Set([
  'steam',
  'steamwebhelper',
  'steamservice',
  'steamerrorreporter',
  'epicgameslauncher',
  'epicwebhelper',
  'eadesktop',
  'eabackgroundservice',
  'ealocalhostsvc',
  'upc',
  'ubisoftconnect',
  'ubisoftgamelauncher',
  'battle.net',
  'agent',
  'riotclientservices',
  'riotclientux',
  'riotclientuxrender',
  'galaxyclient',
  'galaxyclientservice',
  'playnite.desktopapp',
  'playnite.fullscreenapp',
  'chrome',
  'msedge',
  'firefox',
  'opera',
  'brave',
  'vivaldi',
  'yandex',
  'arc',
  'code',
  'devenv',
  'rider64',
  'idea64',
  'webstorm64',
  'pycharm64',
  'clion64',
  'cursor',
  'windsurf',
  'premiere',
  'afterfx',
  'photoshop',
  'illustrator',
  'lightroom',
  'resolve',
  'davinciresolve',
  'blender',
  'maya',
  'houdini',
  'cinema 4d',
  'obs64',
  'obs32',
  'discord',
  'telegram',
  'kapsula',
  'prismbar',
  'testbar',
  't3code',
  'antigravity',
  'vgc',
  'vgtray',
  'beservice',
  'easyanticheat',
  'easyanticheat_eos',
  'nvcontainer',
  'nvidia overlay',
  'nvidia share',
  'geforce experience',
  'radeonsoftware',
  'rtss',
  'msiafterburner',
]);

const KNOWN_GAME_STEMS = new Set([
  'cs2',
  'csgo',
  'dota2',
  'cyberpunk2077',
  'eldenring',
  'witcher3',
  'gta5',
  'gtav',
  'rdr2',
  'bg3',
  'bg3_dx11',
  'helldivers2',
  'r5apex',
  'overwatch',
  'wow',
  'wowclassic',
  'hearthstone',
  'tslgame',
  'destiny2',
  'warframe.x64',
  'warframe',
  'pathofexile',
  'pathofexilesteam',
  'pathofexile_x64',
  'pathofexile2',
  'diablo iv',
  'factorio',
  'rimworldwin64',
  'terraria',
  'rustclient',
  'escapefromtarkov',
  'deadlock',
  'bf2042',
  'cod',
  'aces',
  'worldoftanks',
  'genshinimpact',
  'starrail',
  'zenlesszonezero',
  'balatro',
  'hades',
  'hades2',
  'hollow_knight',
  'sekiro',
  'darksoulsiii',
  'armoredcore6',
  'valheim',
  'subnautica',
  'eurotrucks2',
  'forzahorizon5',
  'flightsimulator',
  'starfield',
  'skyrimse',
  'fallout4',
  'doometernalx64vk',
  'league of legends',
  'valorant',
  'minecraft',
  'robloxplayerbeta',
  'wotblitz',
]);

const GAME_PATH_MARKERS = [
  '\\steamapps\\common\\',
  '\\epic games\\',
  '\\gog galaxy\\games\\',
  '\\gog games\\',
  '\\riot games\\',
  '\\xboxgames\\',
  '\\ubisoft game launcher\\games\\',
  '\\ea games\\',
  '\\origin games\\',
  '\\rockstar games\\',
  '\\battlenet\\',
  '\\hoyoverse\\',
  '\\mihoyo\\',
  '\\games\\',
];

const GAME_HELPER_SUBSTRINGS = [
  'launcher',
  'updater',
  'crashhandler',
  'crashreporter',
  'crashpad',
  'anticheat',
  'vcredist',
  'dxsetup',
  'redist',
  'webhelper',
  'cefprocess',
  'unins',
  'setup',
];

const WINDOWS_SYSTEM_RELATIVE_PREFIXES = [
  ':\\windows\\system32\\',
  ':\\windows\\syswow64\\',
  ':\\windows\\systemapps\\',
  ':\\windows\\winsxs\\',
  ':\\windows\\servicing\\',
  ':\\windows\\immersivecontrolpanel\\',
  ':\\programdata\\microsoft\\windows defender\\',
] as const;

/**
 * Drive-letter agnostic Windows system executable path matcher (`C:\Windows\System32\...`,
 * `D:\Windows\System32\...`, `E:\ProgramData\Microsoft\Windows Defender\...`, etc.).
 */
export function isWindowsSystemExePath(exePath: string | null | undefined): boolean {
  const pathLow = (exePath ?? '').trim().replace(/\//g, '\\').toLowerCase();
  if (pathLow.length < 4) return false;
  const driveCode = pathLow.charCodeAt(0);
  if (driveCode < 97 || driveCode > 122 || pathLow[1] !== ':') return false;
  const withoutDrive = pathLow.slice(1);
  return WINDOWS_SYSTEM_RELATIVE_PREFIXES.some((prefix) => withoutDrive.startsWith(prefix));
}

/**
 * Classifies a Windows process into 4 intuitive categories (`games`, `apps`, `background`, `system`)
 * using stable executable identity (path markers, known stems, shipping binaries) and Windows OS rules.
 */
export function classifyProcessCategory(entry: ProcessEntry): ProcessCategory {
  const stem = normalizeExeStem(entry.rawName || entry.name);
  const pathLow = (entry.exePath ?? '').trim().replace(/\//g, '\\').toLowerCase();

  // 1. Critical & Windows OS system processes
  if (entry.isCritical || CRITICAL_OS_SET.has(stem)) {
    return 'system';
  }
  if (SYSTEM_OS_SET.has(stem)) {
    return 'system';
  }
  if (pathLow && isWindowsSystemExePath(pathLow)) {
    if (entry.hasVisibleWindow && USER_SYSTEM32_APPS.has(stem)) {
      return 'apps';
    }
    return 'system';
  }

  // 2. Games (strictly excluding launchers, browsers, IDEs, creative tools, and anti-cheat daemons)
  const isExcludedNonGame =
    NON_GAME_EXCLUDED_SET.has(stem) ||
    entry.isSelfProtected ||
    entry.isPpl ||
    isUngroupedCliProcess(entry.rawName);

  if (!isExcludedNonGame) {
    const looksLikeHelper = GAME_HELPER_SUBSTRINGS.some((tok) => stem.includes(tok));
    if (!looksLikeHelper) {
      if (
        KNOWN_GAME_STEMS.has(stem) ||
        stem.endsWith('-win64-shipping') ||
        stem.endsWith('-win32-shipping') ||
        stem.endsWith('-wingdk-shipping')
      ) {
        return 'games';
      }
      if (pathLow && GAME_PATH_MARKERS.some((marker) => pathLow.includes(marker))) {
        return 'games';
      }
    }
  }

  // 3. Regular user applications with visible windows
  if (entry.hasVisibleWindow) {
    return 'apps';
  }

  // 4. Everything else -> user/3rd-party background processes
  return 'background';
}

export function classifyProcessGroupCategory(members: readonly ProcessEntry[]): ProcessCategory {
  let hasApp = false;
  let allSystem = members.length > 0;
  for (const m of members) {
    const cat = classifyProcessCategory(m);
    if (cat === 'games') return 'games';
    if (cat === 'apps') hasApp = true;
    if (cat !== 'system') allSystem = false;
  }
  if (hasApp) return 'apps';
  if (allSystem) return 'system';
  return 'background';
}

function normalizeExeStem(rawName: string | null | undefined): string {
  const low = (rawName ?? '').trim().toLowerCase();
  return low.endsWith('.exe') ? low.slice(0, -4) : low;
}

/**
 * CLI/script interpreters (`pwsh.exe`, `python.exe`, `node.exe`, etc.) MUST remain ungrouped
 * individual rows even when multiple instances are running so developers can kill specific shells.
 */
export function isUngroupedCliProcess(rawName: string | null | undefined): boolean {
  return UNGROUPED_CLI_SET.has(normalizeExeStem(rawName));
}

/**
 * Critical Windows OS processes whose termination/suspension requires explicit `file-dialog-modal` confirmation.
 */
export function isCriticalOsProcess(rawName: string | null | undefined): boolean {
  return CRITICAL_OS_SET.has(normalizeExeStem(rawName));
}

export function defaultProcessSortDir(col: ProcessSortColumn): ProcessSortDir {
  return col === 'category' || col === 'name' || col === 'pid' ? 'asc' : 'desc';
}

export function formatPriorityLabelRu(priority: string | null | undefined): string {
  switch ((priority ?? '').trim().toLowerCase()) {
    case 'idle':
      return 'Низкий';
    case 'below_normal':
      return 'Ниже обычного';
    case 'normal':
      return 'Обычный';
    case 'above_normal':
      return 'Выше обычного';
    case 'high':
      return 'Высокий';
    case 'realtime':
      return 'Реального времени';
    default:
      return '—';
  }
}

export function formatMemoryMbRu(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 МБ';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) {
    return `${(mb / 1024).toFixed(1)} ГБ`;
  }
  if (mb >= 100) {
    return `${Math.round(mb).toLocaleString('ru-RU')} МБ`;
  }
  if (mb >= 1) {
    return `${mb.toFixed(1)} МБ`;
  }
  const kb = Math.max(1, Math.round(bytes / 1024));
  return `${kb} КБ`;
}

export function formatVramShortRu(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)} ГБ`;
  return `${Math.round(mb)} МБ`;
}

/**
 * Formats per-process GPU utilization strictly as uniform `%` (`0.0%`, `3.0%`),
 * never mixing `МБ` VRAM values into the `%` column (VRAM stays in tooltip & Details).
 */
export function formatProcessGpuPctRu(gpuPct: number | null | undefined): string {
  if (typeof gpuPct !== 'number' || !Number.isFinite(gpuPct) || gpuPct <= 0) {
    return '0.0%';
  }
  return `${Math.min(100, gpuPct).toFixed(1)}%`;
}

export function formatProcessDiskRu(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return '0.0 МБ/с';
  const mb = bytesPerSec / (1024 * 1024);
  if (mb >= 100) return `${Math.round(mb)} МБ/с`;
  if (mb >= 0.1) return `${mb.toFixed(1)} МБ/с`;
  const kb = bytesPerSec / 1024;
  if (kb >= 1) return `${Math.round(kb)} КБ/с`;
  return '0.0 МБ/с';
}

export function formatProcessNetRu(bytesPerSec: number | null | undefined): string {
  if (bytesPerSec === null || bytesPerSec === undefined || !Number.isFinite(bytesPerSec)) {
    return '—';
  }
  const bitsPerSec = Math.max(0, bytesPerSec) * 8;
  const mbps = bitsPerSec / 1_000_000;
  if (mbps >= 100) return `${Math.round(mbps)} Мбит/с`;
  if (mbps >= 0.1) return `${mbps.toFixed(1)} Мбит/с`;
  const kbps = bitsPerSec / 1_000;
  if (kbps >= 1) return `${Math.round(kbps)} Кбит/с`;
  return '0.0 Мбит/с';
}

export function formatPortsSummary(ports: readonly ProcessPortInfo[] | undefined): string {
  if (!ports || ports.length === 0) return '—';
  const shown = ports.slice(0, 6).map((p) => `${p.protocol} :${p.localPort}`);
  return ports.length > 6 ? `${shown.join(', ')} +${ports.length - 6}` : shown.join(', ');
}

export function formatProcessActionErrorRu(
  code: ProcessActionErrorCode | string | null | undefined,
  fallback?: string,
): string {
  switch (code) {
    case 'ppl_protected':
      return 'Защищено ядром Windows / античитом';
    case 'self_protected':
      return fallback && fallback.trim()
        ? fallback
        : 'Защищённый системный процесс PrismBar';
    case 'access_denied':
      return 'Недостаточно прав доступа. Требуется режим администратора.';
    case 'not_found':
      return 'Процесс уже завершён';
    case 'helper_unavailable':
      return 'Привилегированный помощник не подключён';
    default:
      return fallback && fallback.trim() ? fallback : 'Не удалось выполнить действие с процессом';
  }
}

export interface ProcessSectionRow {
  kind: 'section';
  id: string;
  section: ProcessCategory;
  label: string;
  count: number;
  collapsible: boolean;
  collapsed: boolean;
}

export interface ProcessGroupRow {
  kind: 'group';
  id: string;
  groupKey: string;
  category: ProcessCategory;
  name: string;
  rawName: string;
  primaryPid: number;
  pids: number[];
  count: number;
  expanded: boolean;
  isHung: boolean;
  isSuspended: boolean;
  isCritical: boolean;
  isPpl: boolean;
  isSelfProtected: boolean;
  exited: boolean;
  cpuPct: number;
  memBytes: number;
  gpuPct: number;
  vramBytes: number;
  usesGpu: boolean;
  diskBytesPerSec: number;
  netBytesPerSec: number | null;
  iconKey: string | null;
  exePath: string | null;
  windowTitle: string | null;
  hwnd: number | null;
  ports: ProcessPortInfo[];
  children: ProcessEntry[];
}

export interface ProcessItemRow {
  kind: 'process';
  id: string;
  parentGroupKey: string | null;
  category: ProcessCategory;
  isChild: boolean;
  entry: ProcessEntry;
  exited: boolean;
}

export type ProcessVirtualRow = ProcessSectionRow | ProcessGroupRow | ProcessItemRow;

export interface BuildProcessRowsInput {
  processes: readonly ProcessEntry[];
  viewMode: ProcessesViewMode;
  filterChip: ProcessFilterChip;
  searchQuery: string;
  sortBy: ProcessSortColumn;
  sortDir: ProcessSortDir;
  expandedGroups: ReadonlySet<string>;
  backgroundCollapsed: boolean;
  systemCollapsed?: boolean;
}

export interface BuildProcessRowsResult {
  rows: ProcessVirtualRow[];
  chipCounts: Record<ProcessFilterChip, number>;
  totalMatchedProcesses: number;
}

function normalizePortQuery(trimmedLower: string): string | null {
  if (!trimmedLower.startsWith(':')) return null;
  return trimmedLower.slice(1).trim();
}

/**
 * High-speed matcher (`<= 16 ms` across 300+ rows) supporting `:port`, PID, display name,
 * raw `.exe` name, window title, and full `.exe` path.
 */
export function matchesProcessQuery(entry: ProcessEntry, rawQuery: string): boolean {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return true;

  const portToken = normalizePortQuery(q);
  if (portToken !== null) {
    if (!portToken) return entry.ports.length > 0;
    return entry.ports.some((p) => {
      const s = String(p.localPort);
      return s === portToken || s.startsWith(portToken);
    });
  }

  if (entry.name.toLowerCase().includes(q)) return true;
  if (entry.rawName.toLowerCase().includes(q)) return true;
  if (String(entry.pid).includes(q)) return true;
  if (entry.windowTitle && entry.windowTitle.toLowerCase().includes(q)) return true;
  if (entry.exePath && entry.exePath.toLowerCase().includes(q)) return true;
  if (
    entry.ports.some(
      (p) =>
        `:${p.localPort}`.includes(q) ||
        `${p.protocol.toLowerCase()} :${p.localPort}`.includes(q),
    )
  ) {
    return true;
  }
  return false;
}

interface SortableItemMetrics {
  category: ProcessCategory;
  name: string;
  pid: number;
  cpuPct: number;
  memBytes: number;
  gpuPct: number;
  vramBytes: number;
  diskBytesPerSec: number;
  netBytesPerSec: number | null;
}

function compareMetrics(
  a: SortableItemMetrics,
  b: SortableItemMetrics,
  sortBy: ProcessSortColumn,
  sortDir: ProcessSortDir,
): number {
  let cmp = 0;
  switch (sortBy) {
    case 'category': {
      const rankDiff =
        PROCESS_CATEGORY_META[a.category].rank - PROCESS_CATEGORY_META[b.category].rank;
      if (rankDiff !== 0) {
        return sortDir === 'asc' ? rankDiff : -rankDiff;
      }
      // Within the same category, surface highest resource usage first
      if (b.cpuPct !== a.cpuPct) return b.cpuPct - a.cpuPct;
      if (b.memBytes !== a.memBytes) return b.memBytes - a.memBytes;
      return a.name.localeCompare(b.name, 'ru', { sensitivity: 'base' });
    }
    case 'name':
      cmp = a.name.localeCompare(b.name, 'ru', { sensitivity: 'base' });
      break;
    case 'pid':
      cmp = a.pid - b.pid;
      break;
    case 'cpu':
      cmp = a.cpuPct - b.cpuPct;
      break;
    case 'ram':
      cmp = a.memBytes - b.memBytes;
      break;
    case 'gpu':
      cmp = a.gpuPct !== b.gpuPct ? a.gpuPct - b.gpuPct : a.vramBytes - b.vramBytes;
      break;
    case 'disk':
      cmp = a.diskBytesPerSec - b.diskBytesPerSec;
      break;
    case 'net': {
      const av = a.netBytesPerSec ?? -1;
      const bv = b.netBytesPerSec ?? -1;
      cmp = av - bv;
      break;
    }
  }
  if (cmp !== 0) {
    return sortDir === 'asc' ? cmp : -cmp;
  }
  if (b.memBytes !== a.memBytes) return b.memBytes - a.memBytes;
  return a.pid - b.pid;
}

function mergeGroupPorts(members: readonly ProcessEntry[]): ProcessPortInfo[] {
  const seen = new Set<string>();
  const out: ProcessPortInfo[] = [];
  for (const m of members) {
    for (const p of m.ports) {
      const k = `${p.protocol}:${p.localPort}`;
      if (!seen.has(k)) {
        seen.add(k);
        out.push(p);
        if (out.length >= 24) return out;
      }
    }
  }
  return out;
}

function round1(v: number): number {
  return Math.round(v * 10) / 10;
}

function pickPrimaryMember(members: readonly ProcessEntry[]): ProcessEntry {
  let best = members[0];
  for (let i = 1; i < members.length; i += 1) {
    const cur = members[i];
    if (cur.isHung !== best.isHung) {
      if (cur.isHung) best = cur;
      continue;
    }
    if (cur.hasVisibleWindow !== best.hasVisibleWindow) {
      if (cur.hasVisibleWindow) best = cur;
      continue;
    }
    if (cur.memBytes !== best.memBytes) {
      if (cur.memBytes > best.memBytes) best = cur;
      continue;
    }
    if (cur.pid < best.pid) best = cur;
  }
  return best;
}

export function computeGroupKeyForProcess(entry: ProcessEntry): string {
  if (isUngroupedCliProcess(entry.rawName)) {
    return `pid:${entry.pid}`;
  }
  const base = (entry.rawName || entry.name || String(entry.pid)).trim().toLowerCase();
  return `grp:${base}`;
}

function matchesChip(
  category: ProcessCategory,
  isHung: boolean,
  usesGpu: boolean,
  chip: ProcessFilterChip,
): boolean {
  switch (chip) {
    case 'games':
      return category === 'games';
    case 'apps':
      return category === 'apps';
    case 'background':
      return category === 'background';
    case 'system':
      return category === 'system';
    case 'hung':
      return isHung;
    case 'gpu':
      return usesGpu;
    case 'all':
    default:
      return true;
  }
}

/**
 * Pure Processes table builder supporting:
 * - Categorized Grouped mode (`Игры`, `Приложения`, collapsible `Фоновые процессы`, collapsible `Системные процессы`) vs Flat list
 * - Multi-process app aggregation (`Chrome (N)`) while keeping CLI/scripts ungrouped
 * - Fast `:port` / PID / title / path / name search with child-match group auto-expand
 * - Category + 7-column sorting and filter chip counters (`Все`, `Игры`, `Приложения`, `Фоновые`, `Системные`, `Зависшие`, `GPU`).
 */
export function buildProcessRows(input: BuildProcessRowsInput): BuildProcessRowsResult {
  const {
    processes,
    viewMode,
    filterChip,
    searchQuery,
    sortBy,
    sortDir,
    expandedGroups,
    backgroundCollapsed,
    systemCollapsed = false,
  } = input;

  const qTrim = searchQuery.trim();
  const hasSearch = qTrim.length > 0;
  const chipCounts: Record<ProcessFilterChip, number> = {
    all: 0,
    games: 0,
    apps: 0,
    background: 0,
    system: 0,
    hung: 0,
    gpu: 0,
  };

  if (viewMode === 'flat') {
    const searchMatched = hasSearch
      ? processes.filter((p) => matchesProcessQuery(p, qTrim))
      : [...processes];

    const categoryByPid = new Map<number, ProcessCategory>();
    for (const p of searchMatched) {
      const cat = classifyProcessCategory(p);
      categoryByPid.set(p.pid, cat);
      chipCounts.all += 1;
      chipCounts[cat] += 1;
      if (p.isHung) chipCounts.hung += 1;
      if (p.usesGpu) chipCounts.gpu += 1;
    }

    const chipMatched = searchMatched.filter((p) =>
      matchesChip(categoryByPid.get(p.pid) ?? 'background', p.isHung, p.usesGpu, filterChip),
    );

    chipMatched.sort((a, b) =>
      compareMetrics(
        {
          category: categoryByPid.get(a.pid) ?? 'background',
          name: a.name,
          pid: a.pid,
          cpuPct: a.cpuPct,
          memBytes: a.memBytes,
          gpuPct: a.gpuPct,
          vramBytes: a.vramBytes,
          diskBytesPerSec: a.diskReadBytesPerSec + a.diskWriteBytesPerSec,
          netBytesPerSec: a.netBytesPerSec,
        },
        {
          category: categoryByPid.get(b.pid) ?? 'background',
          name: b.name,
          pid: b.pid,
          cpuPct: b.cpuPct,
          memBytes: b.memBytes,
          gpuPct: b.gpuPct,
          vramBytes: b.vramBytes,
          diskBytesPerSec: b.diskReadBytesPerSec + b.diskWriteBytesPerSec,
          netBytesPerSec: b.netBytesPerSec,
        },
        sortBy,
        sortDir,
      ),
    );

    const rows: ProcessVirtualRow[] = chipMatched.map((entry) => ({
      kind: 'process',
      id: `proc:${entry.pid}`,
      parentGroupKey: null,
      category: categoryByPid.get(entry.pid) ?? 'background',
      isChild: false,
      entry,
      exited: false,
    }));

    return { rows, chipCounts, totalMatchedProcesses: chipMatched.length };
  }

  // GROUPED MODE
  const buckets = new Map<string, ProcessEntry[]>();
  for (const p of processes) {
    const key = computeGroupKeyForProcess(p);
    const list = buckets.get(key);
    if (list) list.push(p);
    else buckets.set(key, [p]);
  }

  type LogicalNode =
    | { kind: 'group'; row: ProcessGroupRow; visibleChildren: ProcessEntry[]; metrics: SortableItemMetrics }
    | { kind: 'process'; row: ProcessItemRow; metrics: SortableItemMetrics };

  const nodesByCategory: Record<ProcessCategory, LogicalNode[]> = {
    games: [],
    apps: [],
    background: [],
    system: [],
  };
  let totalMatchedProcesses = 0;

  for (const [groupKey, members] of buckets) {
    if (members.length === 1) {
      const entry = members[0];
      if (hasSearch && !matchesProcessQuery(entry, qTrim)) {
        continue;
      }
      const category = classifyProcessCategory(entry);
      chipCounts.all += 1;
      chipCounts[category] += 1;
      if (entry.isHung) chipCounts.hung += 1;
      if (entry.usesGpu) chipCounts.gpu += 1;

      if (!matchesChip(category, entry.isHung, entry.usesGpu, filterChip)) {
        continue;
      }
      totalMatchedProcesses += 1;
      const row: ProcessItemRow = {
        kind: 'process',
        id: `proc:${entry.pid}`,
        parentGroupKey: null,
        category,
        isChild: false,
        entry,
        exited: false,
      };
      const metrics: SortableItemMetrics = {
        category,
        name: entry.name,
        pid: entry.pid,
        cpuPct: entry.cpuPct,
        memBytes: entry.memBytes,
        gpuPct: entry.gpuPct,
        vramBytes: entry.vramBytes,
        diskBytesPerSec: entry.diskReadBytesPerSec + entry.diskWriteBytesPerSec,
        netBytesPerSec: entry.netBytesPerSec,
      };
      nodesByCategory[category].push({ kind: 'process', row, metrics });
      continue;
    }

    // Multi-process app group
    const primary = pickPrimaryMember(members);
    const category = classifyProcessGroupCategory(members);

    const matchedChildren = hasSearch
      ? members.filter((m) => matchesProcessQuery(m, qTrim))
      : members;

    const headerDirectMatch =
      hasSearch &&
      (primary.name.toLowerCase().includes(qTrim.toLowerCase()) ||
        primary.rawName.toLowerCase().includes(qTrim.toLowerCase()));

    if (hasSearch && matchedChildren.length === 0 && !headerDirectMatch) {
      continue;
    }

    let cpuSum = 0;
    let memSum = 0;
    let gpuSum = 0;
    let vramSum = 0;
    let diskSum = 0;
    let netSum = 0;
    let hasNet = false;
    let isHung = false;
    let allSuspended = true;
    let isCritical = false;
    let isPpl = false;
    let isSelfProtected = false;
    let usesGpu = false;

    for (const m of members) {
      cpuSum += m.cpuPct;
      memSum += m.memBytes;
      gpuSum += m.gpuPct;
      vramSum += m.vramBytes;
      diskSum += m.diskReadBytesPerSec + m.diskWriteBytesPerSec;
      if (m.netBytesPerSec !== null) {
        hasNet = true;
        netSum += m.netBytesPerSec;
      }
      if (m.isHung) isHung = true;
      if (!m.isSuspended) allSuspended = false;
      if (m.isCritical) isCritical = true;
      if (m.isPpl) isPpl = true;
      if (m.isSelfProtected) isSelfProtected = true;
      if (m.usesGpu) usesGpu = true;
    }

    chipCounts.all += 1;
    chipCounts[category] += 1;
    if (isHung) chipCounts.hung += 1;
    if (usesGpu) chipCounts.gpu += 1;

    if (!matchesChip(category, isHung, usesGpu, filterChip)) {
      continue;
    }

    const visibleChildren =
      hasSearch && matchedChildren.length > 0 && !headerDirectMatch
        ? matchedChildren
        : members;
    totalMatchedProcesses += visibleChildren.length;

    // Auto-expand when search matched specific child(ren) inside a collapsed group
    const autoExpandedBySearch = hasSearch && matchedChildren.length > 0 && !headerDirectMatch;
    const expanded = expandedGroups.has(groupKey) || autoExpandedBySearch;

    const sortedChildren = [...visibleChildren].sort((a, b) =>
      compareMetrics(
        {
          category,
          name: a.windowTitle || a.name,
          pid: a.pid,
          cpuPct: a.cpuPct,
          memBytes: a.memBytes,
          gpuPct: a.gpuPct,
          vramBytes: a.vramBytes,
          diskBytesPerSec: a.diskReadBytesPerSec + a.diskWriteBytesPerSec,
          netBytesPerSec: a.netBytesPerSec,
        },
        {
          category,
          name: b.windowTitle || b.name,
          pid: b.pid,
          cpuPct: b.cpuPct,
          memBytes: b.memBytes,
          gpuPct: b.gpuPct,
          vramBytes: b.vramBytes,
          diskBytesPerSec: b.diskReadBytesPerSec + b.diskWriteBytesPerSec,
          netBytesPerSec: b.netBytesPerSec,
        },
        sortBy,
        sortDir,
      ),
    );

    const groupRow: ProcessGroupRow = {
      kind: 'group',
      id: groupKey,
      groupKey,
      category,
      name: primary.name,
      rawName: primary.rawName,
      primaryPid: primary.pid,
      pids: members.map((m) => m.pid),
      count: members.length,
      expanded,
      isHung,
      isSuspended: allSuspended,
      isCritical,
      isPpl,
      isSelfProtected,
      exited: false,
      cpuPct: Math.min(100, round1(cpuSum)),
      memBytes: memSum,
      gpuPct: Math.min(100, round1(gpuSum)),
      vramBytes: vramSum,
      usesGpu,
      diskBytesPerSec: diskSum,
      netBytesPerSec: hasNet ? netSum : null,
      iconKey: primary.iconKey,
      exePath: primary.exePath,
      windowTitle: primary.windowTitle,
      hwnd: primary.hwnd,
      ports: mergeGroupPorts(members),
      children: sortedChildren,
    };

    const metrics: SortableItemMetrics = {
      category,
      name: groupRow.name,
      pid: groupRow.primaryPid,
      cpuPct: groupRow.cpuPct,
      memBytes: groupRow.memBytes,
      gpuPct: groupRow.gpuPct,
      vramBytes: groupRow.vramBytes,
      diskBytesPerSec: groupRow.diskBytesPerSec,
      netBytesPerSec: groupRow.netBytesPerSec,
    };

    nodesByCategory[category].push({
      kind: 'group',
      row: groupRow,
      visibleChildren: sortedChildren,
      metrics,
    });
  }

  for (const cat of ['games', 'apps', 'background', 'system'] as ProcessCategory[]) {
    nodesByCategory[cat].sort((a, b) => compareMetrics(a.metrics, b.metrics, sortBy, sortDir));
  }

  const rows: ProcessVirtualRow[] = [];

  const appendNodes = (nodes: LogicalNode[]) => {
    for (const node of nodes) {
      if (node.kind === 'process') {
        rows.push(node.row);
      } else {
        rows.push(node.row);
        if (node.row.expanded) {
          for (const child of node.visibleChildren) {
            rows.push({
              kind: 'process',
              id: `proc:${child.pid}`,
              parentGroupKey: node.row.groupKey,
              category: node.row.category,
              isChild: true,
              entry: child,
              exited: false,
            });
          }
        }
      }
    }
  };

  const sectionOrder: ProcessCategory[] =
    sortBy === 'category' && sortDir === 'desc'
      ? ['system', 'background', 'apps', 'games']
      : ['games', 'apps', 'background', 'system'];

  for (const cat of sectionOrder) {
    const nodes = nodesByCategory[cat];
    if (nodes.length === 0) continue;
    const isBg = cat === 'background';
    const isSys = cat === 'system';
    const collapsible = isBg || isSys;
    const collapsed =
      collapsible &&
      !hasSearch &&
      filterChip === 'all' &&
      (isBg ? backgroundCollapsed : systemCollapsed);
    rows.push({
      kind: 'section',
      id: `sec:${cat}`,
      section: cat,
      label: PROCESS_CATEGORY_META[cat].sectionLabel,
      count: nodes.length,
      collapsible,
      collapsed,
    });
    if (!collapsed) {
      appendNodes(nodes);
    }
  }

  return { rows, chipCounts, totalMatchedProcesses };
}

/**
 * Space Freeze & hover/menu auto-pause reconciler:
 * keeps exact row order and membership stationary while updating live numeric cells in place,
 * marking exited PIDs with `exited: true` («Завершён») without shifting rows.
 */
export function reconcileFrozenProcessRows(
  frozenRows: readonly ProcessVirtualRow[],
  latestProcesses: readonly ProcessEntry[],
): ProcessVirtualRow[] {
  const byPid = new Map<number, ProcessEntry>();
  for (const p of latestProcesses) {
    byPid.set(p.pid, p);
  }

  return frozenRows.map((row): ProcessVirtualRow => {
    if (row.kind === 'section') {
      return row;
    }
    if (row.kind === 'process') {
      const live = byPid.get(row.entry.pid);
      if (live) {
        return {
          ...row,
          entry: live,
          exited: false,
        };
      }
      return {
        ...row,
        entry: {
          ...row.entry,
          cpuPct: 0,
          gpuPct: 0,
          diskReadBytesPerSec: 0,
          diskWriteBytesPerSec: 0,
          netBytesPerSec: row.entry.netBytesPerSec !== null ? 0 : null,
          isHung: false,
        },
        exited: true,
      };
    }

    // Group row: refresh numbers from live member PIDs without adding/removing/reordering rows
    let cpuSum = 0;
    let memSum = 0;
    let gpuSum = 0;
    let vramSum = 0;
    let diskSum = 0;
    let netSum = 0;
    let hasNet = false;
    let anyAlive = false;
    let isHung = false;
    let allSuspended = true;

    for (const pid of row.pids) {
      const live = byPid.get(pid);
      if (!live) continue;
      anyAlive = true;
      cpuSum += live.cpuPct;
      memSum += live.memBytes;
      gpuSum += live.gpuPct;
      vramSum += live.vramBytes;
      diskSum += live.diskReadBytesPerSec + live.diskWriteBytesPerSec;
      if (live.netBytesPerSec !== null) {
        hasNet = true;
        netSum += live.netBytesPerSec;
      }
      if (live.isHung) isHung = true;
      if (!live.isSuspended) allSuspended = false;
    }

    if (!anyAlive) {
      return {
        ...row,
        cpuPct: 0,
        gpuPct: 0,
        diskBytesPerSec: 0,
        netBytesPerSec: row.netBytesPerSec !== null ? 0 : null,
        isHung: false,
        exited: true,
      };
    }

    return {
      ...row,
      cpuPct: Math.min(100, round1(cpuSum)),
      memBytes: memSum,
      gpuPct: Math.min(100, round1(gpuSum)),
      vramBytes: vramSum,
      diskBytesPerSec: diskSum,
      netBytesPerSec: hasNet ? netSum : null,
      isHung,
      isSuspended: allSuspended,
      exited: false,
    };
  });
}

export interface FocusProcessResolution {
  found: boolean;
  category: ProcessCategory;
  expandGroupKey: string | null;
  rowId: string | null;
}

/**
 * Resolves a `focus_process(pid)` handoff target (from Performance Top-3 or Story 3.4 Lock Inspector):
 * determines whether `pid` exists, whether Background/System must be uncollapsed, and which Process Group
 * must be expanded before scrolling the virtualized list to `rowId`.
 */
export function resolveProcessTargetForFocus(
  pid: number,
  processes: readonly ProcessEntry[],
  viewMode: ProcessesViewMode,
): FocusProcessResolution {
  const target = processes.find((p) => p.pid === pid);
  if (!target) {
    return { found: false, category: 'apps', expandGroupKey: null, rowId: null };
  }
  if (viewMode === 'flat') {
    return {
      found: true,
      category: classifyProcessCategory(target),
      expandGroupKey: null,
      rowId: `proc:${pid}`,
    };
  }
  const groupKey = computeGroupKeyForProcess(target);
  const peers = processes.filter((p) => computeGroupKeyForProcess(p) === groupKey);
  const category = classifyProcessGroupCategory(peers);
  if (peers.length > 1) {
    return {
      found: true,
      category,
      expandGroupKey: groupKey,
      rowId: `proc:${pid}`,
    };
  }
  return {
    found: true,
    category,
    expandGroupKey: null,
    rowId: `proc:${pid}`,
  };
}

export function getRowPrimaryPid(row: ProcessVirtualRow | undefined): number | null {
  if (!row || row.kind === 'section') return null;
  return row.kind === 'group' ? row.primaryPid : row.entry.pid;
}

export function findSelectableRowIndex(
  rows: readonly ProcessVirtualRow[],
  fromIndex: number,
  delta: 1 | -1,
): number {
  if (rows.length === 0) return -1;
  let idx = fromIndex;
  if (idx < 0 || idx >= rows.length) {
    idx = delta > 0 ? 0 : rows.length - 1;
    while (idx >= 0 && idx < rows.length && rows[idx].kind === 'section') {
      idx += delta;
    }
    return idx >= 0 && idx < rows.length ? idx : -1;
  }
  for (let i = idx + delta; i >= 0 && i < rows.length; i += delta) {
    if (rows[i].kind !== 'section') return i;
  }
  return fromIndex >= 0 && fromIndex < rows.length && rows[fromIndex].kind !== 'section'
    ? fromIndex
    : -1;
}

export function createMockProcessDetails(entry: ProcessEntry, elevatedReady: boolean): ProcessDetails {
  return {
    pid: entry.pid,
    parentPid: entry.parentPid ?? 1044,
    name: entry.name,
    rawName: entry.rawName,
    exePath: entry.exePath,
    commandLine: entry.exePath
      ? `"${entry.exePath}"${entry.rawName === 'node.exe' ? ' server.mjs --port 3000' : ''}`
      : null,
    workingDir: entry.exePath
      ? entry.exePath.replace(/\\[^\\]+$/, '')
      : null,
    priority: entry.isCritical ? 'high' : 'normal',
    threads: entry.threads,
    handles: entry.handles,
    isSuspended: entry.isSuspended,
    isHung: entry.isHung,
    isCritical: entry.isCritical,
    isPpl: entry.isPpl,
    isSelfProtected: entry.isSelfProtected,
    elevated: entry.isCritical || entry.isPpl ? true : elevatedReady ? false : null,
    uptimeSecs: Math.max(45, Math.floor(Date.now() / 1000) - entry.startTimeSecs),
    windowTitle: entry.windowTitle,
    hwnd: entry.hwnd,
    ports: entry.ports,
  };
}

/**
 * Generates a realistic `300+`-row Windows 11 Processes snapshot for browser preview & Vitest benchmarks:
 * includes hung Adobe Premiere Pro, multi-process Chrome (14) & VS Code (8), ungrouped CLI instances
 * (`node.exe` on `:3000`, `pwsh.exe`, `python.exe`), PPL `vgc.exe`, critical OS (`dwm.exe`, `lsass.exe`,
 * `System`), self-protected `prismbar.exe`, and background Windows hosts up to `targetCount`.
 */
export function createMockProcessesSnapshot(
  elevatedReady: boolean,
  targetCount = 312,
): TaskManagerProcessesSnapshot {
  const nowSec = Math.floor(Date.now() / 1000);
  const net = (bps: number): number | null => (elevatedReady ? bps : null);
  const list: ProcessEntry[] = [];

  // 0. Active Game (Steam library)
  list.push({
    pid: 19420,
    parentPid: 4120,
    name: 'Cyberpunk 2077',
    rawName: 'Cyberpunk2077.exe',
    exePath: 'D:\\SteamLibrary\\steamapps\\common\\Cyberpunk 2077\\bin\\x64\\Cyberpunk2077.exe',
    iconKey: null,
    windowTitle: 'Cyberpunk 2077 (C) 2020 by CD Projekt RED',
    hwnd: 0x6060,
    hasVisibleWindow: true,
    isHung: false,
    isSuspended: false,
    isCritical: false,
    isPpl: false,
    isSelfProtected: false,
    cpuPct: 24.6,
    memBytes: 6_420 * 1024 * 1024,
    gpuPct: 68.4,
    vramBytes: 7_240 * 1024 * 1024,
    usesGpu: true,
    diskReadBytesPerSec: 12_800_000,
    diskWriteBytesPerSec: 620_000,
    netBytesPerSec: net(18_000),
    threads: 96,
    handles: 2840,
    startTimeSecs: nowSec - 4200,
    ports: [],
  });

  // 1. Hung Adobe Premiere Pro (single app with visible window)
  list.push({
    pid: 14820,
    parentPid: 1840,
    name: 'Adobe Premiere Pro',
    rawName: 'Premiere.exe',
    exePath: 'C:\\Program Files\\Adobe\\Adobe Premiere Pro 2026\\Premiere.exe',
    iconKey: null,
    windowTitle: 'PrismBar_Trailer_v4.prproj — Adobe Premiere Pro',
    hwnd: 0x3030,
    hasVisibleWindow: true,
    isHung: true,
    isSuspended: false,
    isCritical: false,
    isPpl: false,
    isSelfProtected: false,
    cpuPct: 18.4,
    memBytes: 4_820 * 1024 * 1024,
    gpuPct: 14.2,
    vramBytes: 3_120 * 1024 * 1024,
    usesGpu: true,
    diskReadBytesPerSec: 24_200_000,
    diskWriteBytesPerSec: 8_100_000,
    netBytesPerSec: net(25_000),
    threads: 142,
    handles: 3420,
    startTimeSecs: nowSec - 7420,
    ports: [{ protocol: 'TCP', localPort: 49182, state: 'ESTABLISHED' }],
  });

  // 2. Google Chrome (14 grouped processes)
  const chromeTitles = [
    'Obsidian Task Manager — Google Chrome',
    'GPU Process',
    'Utility: Network Service',
    'Renderer: GitHub',
    'Renderer: Vite Dev Server',
    'Utility: Audio Service',
    'Extension: React DevTools',
    'Renderer: Documentation',
    'Utility: Storage Service',
    'Renderer: Figma',
    'Renderer: Linear',
    'Crashpad Handler',
    'Renderer: YouTube',
    'Renderer: Localhost',
  ];
  for (let i = 0; i < 14; i += 1) {
    list.push({
      pid: 8412 + i * 11,
      parentPid: i === 0 ? 1840 : 8412,
      name: 'Chrome',
      rawName: 'chrome.exe',
      exePath: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
      iconKey: null,
      windowTitle: i === 0 ? chromeTitles[0] : chromeTitles[i],
      hwnd: i === 0 ? 0x1010 : null,
      hasVisibleWindow: i === 0,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: i === 0 ? 2.4 : i === 1 ? 1.8 : 0.3,
      memBytes: (i === 0 ? 540 : i === 1 ? 420 : 185 + (i % 4) * 35) * 1024 * 1024,
      gpuPct: i === 1 ? 4.2 : 0,
      vramBytes: i === 1 ? 610 * 1024 * 1024 : 0,
      usesGpu: i === 1,
      diskReadBytesPerSec: i === 0 ? 1_600_000 : 120_000,
      diskWriteBytesPerSec: i === 0 ? 800_000 : 40_000,
      netBytesPerSec: net(i === 2 ? 850_000 : i === 0 ? 120_000 : 8_000),
      threads: i === 0 ? 48 : 16,
      handles: i === 0 ? 1420 : 380,
      startTimeSecs: nowSec - 14200,
      ports: i === 2 ? [{ protocol: 'TCP', localPort: 443, state: 'ESTABLISHED' }] : [],
    });
  }

  // 3. VS Code (8 grouped processes)
  for (let i = 0; i < 8; i += 1) {
    list.push({
      pid: 10240 + i * 17,
      parentPid: i === 0 ? 1840 : 10240,
      name: 'VS Code',
      rawName: 'Code.exe',
      exePath: 'C:\\Users\\loki2\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
      iconKey: null,
      windowTitle: i === 0 ? 'testbar — Visual Studio Code' : `Code Helper #${i}`,
      hwnd: i === 0 ? 0x2020 : null,
      hasVisibleWindow: i === 0,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: i === 0 ? 1.5 : 0.4,
      memBytes: (i === 0 ? 640 : 180 + i * 20) * 1024 * 1024,
      gpuPct: i === 1 ? 1.6 : 0,
      vramBytes: i === 1 ? 210 * 1024 * 1024 : 0,
      usesGpu: i === 1,
      diskReadBytesPerSec: i === 0 ? 740_000 : 90_000,
      diskWriteBytesPerSec: i === 0 ? 410_000 : 35_000,
      netBytesPerSec: net(i === 0 ? 48_000 : 0),
      threads: i === 0 ? 42 : 14,
      handles: i === 0 ? 1120 : 310,
      startTimeSecs: nowSec - 12800,
      ports: i === 0 ? [{ protocol: 'TCP', localPort: 5173, state: 'LISTEN' }] : [],
    });
  }

  // 4. Single-instance desktop apps
  list.push(
    {
      pid: 5510,
      parentPid: 1840,
      name: 'Kapsula',
      rawName: 'Kapsula.exe',
      exePath: 'C:\\Program Files\\Kapsula\\Kapsula.exe',
      iconKey: null,
      windowTitle: 'Kapsula — Заметки',
      hwnd: 0x4040,
      hasVisibleWindow: true,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 1.6,
      memBytes: 410 * 1024 * 1024,
      gpuPct: 1.4,
      vramBytes: 112 * 1024 * 1024,
      usesGpu: true,
      diskReadBytesPerSec: 180_000,
      diskWriteBytesPerSec: 120_000,
      netBytesPerSec: net(14_000),
      threads: 28,
      handles: 690,
      startTimeSecs: nowSec - 18900,
      ports: [],
    },
    {
      pid: 9320,
      parentPid: 1840,
      name: 'Telegram',
      rawName: 'Telegram.exe',
      exePath: 'C:\\Users\\loki2\\AppData\\Roaming\\Telegram Desktop\\Telegram.exe',
      iconKey: null,
      windowTitle: 'Telegram',
      hwnd: 0x5050,
      hasVisibleWindow: true,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0.7,
      memBytes: 318 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 42_000,
      diskWriteBytesPerSec: 24_000,
      netBytesPerSec: net(62_000),
      threads: 31,
      handles: 740,
      startTimeSecs: nowSec - 21000,
      ports: [{ protocol: 'TCP', localPort: 443, state: 'ESTABLISHED' }],
    },
  );

  // 5. Ungrouped CLI & script processes (MUST stay individual rows!)
  list.push(
    {
      pid: 16010,
      parentPid: 10240,
      name: 'node',
      rawName: 'node.exe',
      exePath: 'C:\\Program Files\\nodejs\\node.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 1.9,
      memBytes: 248 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 84_000,
      diskWriteBytesPerSec: 12_000,
      netBytesPerSec: net(92_000),
      threads: 11,
      handles: 280,
      startTimeSecs: nowSec - 3200,
      ports: [{ protocol: 'TCP', localPort: 3000, state: 'LISTEN' }],
    },
    {
      pid: 16084,
      parentPid: 10240,
      name: 'node',
      rawName: 'node.exe',
      exePath: 'C:\\Program Files\\nodejs\\node.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0.6,
      memBytes: 174 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 14_000,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(4_200),
      threads: 10,
      handles: 240,
      startTimeSecs: nowSec - 3100,
      ports: [{ protocol: 'TCP', localPort: 1420, state: 'LISTEN' }],
    },
    {
      pid: 17102,
      parentPid: 10240,
      name: 'pwsh',
      rawName: 'pwsh.exe',
      exePath: 'C:\\Program Files\\PowerShell\\7\\pwsh.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0.2,
      memBytes: 94 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 12,
      handles: 410,
      startTimeSecs: nowSec - 5400,
      ports: [],
    },
    {
      pid: 17148,
      parentPid: 10240,
      name: 'pwsh',
      rawName: 'pwsh.exe',
      exePath: 'C:\\Program Files\\PowerShell\\7\\pwsh.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0.1,
      memBytes: 86 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 10,
      handles: 360,
      startTimeSecs: nowSec - 1800,
      ports: [],
    },
    {
      pid: 18204,
      parentPid: 17102,
      name: 'python',
      rawName: 'python.exe',
      exePath: 'C:\\Python312\\python.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 2.1,
      memBytes: 156 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 450_000,
      diskWriteBytesPerSec: 80_000,
      netBytesPerSec: net(0),
      threads: 6,
      handles: 182,
      startTimeSecs: nowSec - 920,
      ports: [{ protocol: 'TCP', localPort: 8000, state: 'LISTEN' }],
    },
    {
      pid: 18290,
      parentPid: 17148,
      name: 'python',
      rawName: 'python.exe',
      exePath: 'C:\\Python312\\python.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: true,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0,
      memBytes: 72 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 4,
      handles: 120,
      startTimeSecs: nowSec - 620,
      ports: [],
    },
  );

  // 6. Special guarded processes: PrismBar (SelfProtected), Vanguard (PPL), Critical OS (`dwm`, `lsass`, `System`)
  list.push(
    {
      pid: 2140,
      parentPid: 1840,
      name: 'PrismBar',
      rawName: 'prismbar.exe',
      exePath: 'C:\\Program Files\\PrismBar\\prismbar.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: true,
      cpuPct: 0.8,
      memBytes: 132 * 1024 * 1024,
      gpuPct: 0.4,
      vramBytes: 42 * 1024 * 1024,
      usesGpu: true,
      diskReadBytesPerSec: 12_000,
      diskWriteBytesPerSec: 8_000,
      netBytesPerSec: net(0),
      threads: 24,
      handles: 512,
      startTimeSecs: nowSec - 24_000,
      ports: [],
    },
    {
      pid: 992,
      parentPid: 700,
      name: 'vgc',
      rawName: 'vgc.exe',
      exePath: 'C:\\Program Files\\Riot Vanguard\\vgc.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: true,
      isSelfProtected: false,
      cpuPct: 0.2,
      memBytes: 48 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(12_000),
      threads: 9,
      handles: 210,
      startTimeSecs: nowSec - 24_100,
      ports: [],
    },
    {
      pid: 1120,
      parentPid: 820,
      name: 'dwm',
      rawName: 'dwm.exe',
      exePath: 'C:\\Windows\\System32\\dwm.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: true,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: 0.9,
      memBytes: 124 * 1024 * 1024,
      gpuPct: 2.8,
      vramBytes: 340 * 1024 * 1024,
      usesGpu: true,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 22,
      handles: 980,
      startTimeSecs: nowSec - 24_130,
      ports: [],
    },
    {
      pid: 764,
      parentPid: 620,
      name: 'lsass',
      rawName: 'lsass.exe',
      exePath: 'C:\\Windows\\System32\\lsass.exe',
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: true,
      isPpl: true,
      isSelfProtected: false,
      cpuPct: 0.1,
      memBytes: 34 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 14,
      handles: 1240,
      startTimeSecs: nowSec - 24_135,
      ports: [],
    },
    {
      pid: 4,
      parentPid: null,
      name: 'System',
      rawName: 'System',
      exePath: null,
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: true,
      isPpl: true,
      isSelfProtected: true,
      cpuPct: 0.3,
      memBytes: 18 * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: 120_000,
      diskWriteBytesPerSec: 65_000,
      netBytesPerSec: net(0),
      threads: 248,
      handles: 6420,
      startTimeSecs: nowSec - 24_138,
      ports: [],
    },
  );

  // 7. Pad cleanly to `targetCount` (312+ realistic background Windows hosts for virtualization verification)
  const bgTemplates = [
    ['svchost.exe', 'svchost', 'C:\\Windows\\System32\\svchost.exe'],
    ['RuntimeBroker.exe', 'RuntimeBroker', 'C:\\Windows\\System32\\RuntimeBroker.exe'],
    ['SearchHost.exe', 'SearchHost', 'C:\\Windows\\SystemApps\\SearchHost.exe'],
    ['msedgewebview2.exe', 'WebView2', 'C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\msedgewebview2.exe'],
    ['nvcontainer.exe', 'NVIDIA Container', 'C:\\Program Files\\NVIDIA Corporation\\NvContainer\\nvcontainer.exe'],
    ['audiodg.exe', 'audiodg', 'C:\\Windows\\System32\\audiodg.exe'],
    ['ctfmon.exe', 'ctfmon', 'C:\\Windows\\System32\\ctfmon.exe'],
    ['WmiPrvSE.exe', 'WmiPrvSE', 'C:\\Windows\\System32\\wbem\\WmiPrvSE.exe'],
    ['dllhost.exe', 'dllhost', 'C:\\Windows\\System32\\dllhost.exe'],
    ['fontdrvhost.exe', 'fontdrvhost', 'C:\\Windows\\System32\\fontdrvhost.exe'],
    ['sihost.exe', 'sihost', 'C:\\Windows\\System32\\sihost.exe'],
    ['taskhostw.exe', 'taskhostw', 'C:\\Windows\\System32\\taskhostw.exe'],
  ];

  let nextPid = 20000;
  let idx = 0;
  while (list.length < targetCount) {
    // Mix unique single-instance services & multi-instance svchost so grouped mode has 140+ rows too
    const makeUnique = idx % 3 !== 0;
    const tpl = bgTemplates[idx % bgTemplates.length];
    const rawName = makeUnique ? `svc-worker-${idx + 1}.exe` : tpl[0];
    const name = makeUnique ? `Service Host #${idx + 1}` : tpl[1];
    const exePath = makeUnique ? `C:\\Windows\\System32\\${rawName}` : tpl[2];
    list.push({
      pid: nextPid,
      parentPid: 700,
      name,
      rawName,
      exePath,
      iconKey: null,
      windowTitle: null,
      hwnd: null,
      hasVisibleWindow: false,
      isHung: false,
      isSuspended: false,
      isCritical: false,
      isPpl: false,
      isSelfProtected: false,
      cpuPct: idx % 17 === 0 ? 0.3 : 0,
      memBytes: (12 + ((idx * 7) % 68)) * 1024 * 1024,
      gpuPct: 0,
      vramBytes: 0,
      usesGpu: false,
      diskReadBytesPerSec: idx % 23 === 0 ? 48_000 : 0,
      diskWriteBytesPerSec: 0,
      netBytesPerSec: net(0),
      threads: 4 + (idx % 12),
      handles: 80 + (idx % 340),
      startTimeSecs: nowSec - 20_000 + idx * 10,
      ports: idx === 5 ? [{ protocol: 'UDP', localPort: 5353, state: null }] : [],
    });
    nextPid += 4;
    idx += 1;
  }

  return {
    timestampMs: Date.now(),
    totalCount: list.length,
    etwNetAvailable: elevatedReady,
    processes: list,
  };
}

// ======================= STORY 3.3: PERFORMANCE WORKSPACE & 3-TIER SENSOR LOGIC =======================

export function formatLinkSpeedRu(bps: number | null | undefined): string {
  if (typeof bps !== 'number' || !Number.isFinite(bps) || bps <= 0) return '—';
  const gbps = bps / 1_000_000_000;
  if (gbps >= 1) {
    const rounded = Number.isInteger(gbps) ? String(gbps) : gbps.toFixed(1).replace(/\.0$/, '');
    return `${rounded} Гбит/с`;
  }
  const mbps = bps / 1_000_000;
  if (mbps >= 1) return `${Math.round(mbps)} Мбит/с`;
  const kbps = bps / 1_000;
  return `${Math.round(kbps)} Кбит/с`;
}

export function formatBytesTotalRu(bytes: number | null | undefined): string {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes === 0) return '0 Б';
  const kb = 1024;
  const mb = kb * 1024;
  const gb = mb * 1024;
  const tb = gb * 1024;
  if (bytes >= tb) return `${(bytes / tb).toFixed(2)} ТБ`;
  if (bytes >= gb) return `${(bytes / gb).toFixed(2)} ГБ`;
  if (bytes >= mb) return `${(bytes / mb).toFixed(1)} МБ`;
  if (bytes >= kb) return `${Math.round(bytes / kb)} КБ`;
  return `${Math.round(bytes)} Б`;
}

export function formatFanRpmRu(rpm: number | null | undefined): string {
  if (typeof rpm !== 'number' || !Number.isFinite(rpm) || rpm <= 0) return '—';
  return `${Math.round(rpm).toLocaleString('ru-RU').replace(/\u00A0/g, ' ')} об/мин`;
}

export function formatWattsRu(watts: number | null | undefined): string {
  if (typeof watts !== 'number' || !Number.isFinite(watts) || watts <= 0) return '—';
  return watts >= 100 ? `${Math.round(watts)} Вт` : `${watts.toFixed(1)} Вт`;
}

export function formatClockMhzRu(mhz: number | null | undefined): string {
  if (typeof mhz !== 'number' || !Number.isFinite(mhz) || mhz <= 0) return '—';
  return `${Math.round(mhz).toLocaleString('ru-RU').replace(/\u00A0/g, ' ')} МГц`;
}

export function formatSessionStartTimeRu(startedAtMs: number | null | undefined): string {
  if (typeof startedAtMs !== 'number' || !Number.isFinite(startedAtMs) || startedAtMs <= 0) {
    return '—';
  }
  const d = new Date(startedAtMs);
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const ss = String(d.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

export interface PerformanceChartPoint {
  x: number;
  y: number;
  value: number;
  secondaryY: number | null;
  secondaryValue: number | null;
  ageSecs: number;
  ageLabel: string;
  primaryFormatted: string;
  secondaryFormatted: string | null;
}

export interface PerformanceChartTick {
  label: string;
  y: number;
}

export interface PerformanceChartSeries {
  subsystem: TaskManagerSubsystem;
  title: string;
  primaryLabel: string;
  secondaryLabel: string | null;
  currentLabel: string;
  secondaryCurrentLabel: string | null;
  maxScale: number;
  unitLabel: string;
  width: number;
  height: number;
  linePath: string;
  areaPath: string;
  secondaryLinePath: string | null;
  points: PerformanceChartPoint[];
  yTicks: PerformanceChartTick[];
}

export interface BuildPerformanceChartParams {
  history: readonly UnifiedTelemetrySnapshot[];
  subsystem: TaskManagerSubsystem;
  gpuIndex?: number;
  diskMount?: string | null;
  width?: number;
  height?: number;
}

const NICE_SCALE_CEILINGS = [10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 25000];

function chooseDynamicScale(peak: number): number {
  const safe = Number.isFinite(peak) && peak > 0 ? peak * 1.15 : 10;
  for (const ceil of NICE_SCALE_CEILINGS) {
    if (safe <= ceil) return ceil;
  }
  return Math.ceil(safe / 1000) * 1000;
}

function formatSeriesValue(value: number, unit: '%' | 'МБ/с' | 'Мбит/с'): string {
  const safe = Number.isFinite(value) ? Math.max(0, value) : 0;
  if (unit === '%') return `${Math.round(safe)}%`;
  if (safe >= 100) return `${Math.round(safe)} ${unit}`;
  return `${safe.toFixed(1)} ${unit}`;
}

export function buildPerformanceChartSeries(
  params: BuildPerformanceChartParams,
): PerformanceChartSeries {
  const width = params.width ?? 600;
  const height = params.height ?? 176;
  const padX = 2;
  const padTop = 12;
  const padBottom = 10;
  const plotW = Math.max(1, width - padX * 2);
  const plotH = Math.max(1, height - padTop - padBottom);
  const sliced = params.history.slice(-60);
  const latestSampleTs = sliced.length > 0 ? sliced[sliced.length - 1].timestampMs : 0;
  // Drop stale samples older than 65s relative to the newest sample so the 60s axis never renders multi-hour ages
  const samples =
    latestSampleTs > 0
      ? sliced.filter((s) => !(s.timestampMs > 0 && latestSampleTs - s.timestampMs > 65_000))
      : sliced;
  const sub = params.subsystem;

  let title = 'Нагрузка ЦП (60 секунд)';
  let primaryLabel = 'ЦП';
  let secondaryLabel: string | null = null;
  let unit: '%' | 'МБ/с' | 'Мбит/с' = '%';
  let fixedPercent = true;

  if (sub === 'ram') {
    title = 'Использование ОЗУ (60 секунд)';
    primaryLabel = 'ОЗУ';
  } else if (sub === 'gpu') {
    title = 'Нагрузка ГП и VRAM (60 секунд)';
    primaryLabel = 'ГП 3D';
    secondaryLabel = 'VRAM';
  } else if (sub === 'disk') {
    title = params.diskMount
      ? `Активность диска ${params.diskMount} (60 секунд)`
      : 'Дисковый ввод-вывод (60 секунд)';
    primaryLabel = 'Чтение';
    secondaryLabel = 'Запись';
    unit = 'МБ/с';
    fixedPercent = false;
  } else if (sub === 'net') {
    title = 'Сетевой трафик (60 секунд)';
    primaryLabel = 'Приём';
    secondaryLabel = 'Отдача';
    unit = 'Мбит/с';
    fixedPercent = false;
  }

  const rawPairs: Array<{ primary: number; secondary: number | null; ts: number }> = samples.map(
    (s) => {
      if (sub === 'cpu') {
        return { primary: Math.max(0, Math.min(100, s.cpuPct)), secondary: null, ts: s.timestampMs };
      }
      if (sub === 'ram') {
        return { primary: Math.max(0, Math.min(100, s.ramPct)), secondary: null, ts: s.timestampMs };
      }
      if (sub === 'gpu') {
        const gpus = s.gpus ?? [];
        const selIdx =
          typeof params.gpuIndex === 'number' && params.gpuIndex >= 0 && params.gpuIndex < gpus.length
            ? params.gpuIndex
            : selectPrimaryGpuIndex(gpus);
        const gpu = gpus[selIdx];
        const util = gpu ? gpu.utilizationPct : s.gpuPct;
        const vram = gpu ? gpu.vramPct : s.vramPct;
        return {
          primary: Math.max(0, Math.min(100, util)),
          secondary: Math.max(0, Math.min(100, vram)),
          ts: s.timestampMs,
        };
      }
      if (sub === 'disk') {
        const matchedDisk = params.diskMount
          ? s.disks.find((d) => d.mount.toLowerCase() === params.diskMount?.toLowerCase())
          : null;
        const readBps =
          matchedDisk && typeof matchedDisk.readBytesPerSec === 'number'
            ? matchedDisk.readBytesPerSec
            : s.diskReadBytesPerSec;
        const writeBps =
          matchedDisk && typeof matchedDisk.writeBytesPerSec === 'number'
            ? matchedDisk.writeBytesPerSec
            : s.diskWriteBytesPerSec;
        return {
          primary: Math.max(0, readBps / (1024 * 1024)),
          secondary: Math.max(0, writeBps / (1024 * 1024)),
          ts: s.timestampMs,
        };
      }
      const rxMbps = s.network.online ? Math.max(0, (s.network.rxBytesPerSec * 8) / 1_000_000) : 0;
      const txMbps = s.network.online ? Math.max(0, (s.network.txBytesPerSec * 8) / 1_000_000) : 0;
      return { primary: rxMbps, secondary: txMbps, ts: s.timestampMs };
    },
  );

  let maxScale = 100;
  if (!fixedPercent) {
    let peak = 0;
    for (const r of rawPairs) {
      peak = Math.max(peak, r.primary, r.secondary ?? 0);
    }
    maxScale = chooseDynamicScale(peak);
  }

  const yFor = (val: number): number => {
    const ratio = maxScale > 0 ? Math.max(0, Math.min(1, val / maxScale)) : 0;
    return Number((padTop + (1 - ratio) * plotH).toFixed(2));
  };

  const latestTs = rawPairs.length > 0 ? rawPairs[rawPairs.length - 1].ts : 0;
  const count = rawPairs.length;

  const points: PerformanceChartPoint[] = rawPairs.map((r, i) => {
    const x =
      count <= 1
        ? Number((width - padX).toFixed(2))
        : Number((padX + (i / (count - 1)) * plotW).toFixed(2));
    const y = yFor(r.primary);
    const secondaryY = r.secondary !== null ? yFor(r.secondary) : null;
    const rawDeltaSecs =
      latestTs > 0 && r.ts > 0 && latestTs >= r.ts
        ? Math.round((latestTs - r.ts) / 1000)
        : count - 1 - i;
    const ageSecs = i === count - 1 ? 0 : Math.max(1, rawDeltaSecs);
    return {
      x,
      y,
      value: r.primary,
      secondaryY,
      secondaryValue: r.secondary,
      ageSecs,
      ageLabel: ageSecs === 0 ? 'Сейчас' : `-${ageSecs} с`,
      primaryFormatted: formatSeriesValue(r.primary, unit),
      secondaryFormatted: r.secondary !== null ? formatSeriesValue(r.secondary, unit) : null,
    };
  });

  let linePath = '';
  let areaPath = '';
  let secondaryLinePath: string | null = null;
  const baseLineY = Number((height - padBottom).toFixed(2));

  if (points.length === 1) {
    const p = points[0];
    linePath = `M ${padX.toFixed(2)} ${p.y.toFixed(2)} L ${p.x.toFixed(2)} ${p.y.toFixed(2)}`;
    areaPath = `${linePath} L ${p.x.toFixed(2)} ${baseLineY} L ${padX.toFixed(2)} ${baseLineY} Z`;
    if (p.secondaryY !== null) {
      secondaryLinePath = `M ${padX.toFixed(2)} ${p.secondaryY.toFixed(2)} L ${p.x.toFixed(2)} ${p.secondaryY.toFixed(2)}`;
    }
  } else if (points.length > 1) {
    linePath =
      'M ' + points.map((p) => `${p.x.toFixed(2)} ${p.y.toFixed(2)}`).join(' L ');
    const first = points[0];
    const last = points[points.length - 1];
    areaPath = `${linePath} L ${last.x.toFixed(2)} ${baseLineY} L ${first.x.toFixed(2)} ${baseLineY} Z`;
    if (secondaryLabel !== null) {
      secondaryLinePath =
        'M ' +
        points
          .map((p) => `${p.x.toFixed(2)} ${(p.secondaryY ?? baseLineY).toFixed(2)}`)
          .join(' L ');
    }
  }

  const lastPoint = points.length > 0 ? points[points.length - 1] : null;
  const currentLabel = lastPoint ? lastPoint.primaryFormatted : '—';
  const secondaryCurrentLabel = lastPoint?.secondaryFormatted ?? null;

  const midScale = maxScale / 2;
  const tickFmt = (v: number) =>
    unit === '%' ? `${Math.round(v)}%` : `${Number.isInteger(v) ? v : v.toFixed(1)} ${unit}`;

  const yTicks: PerformanceChartTick[] = [
    { label: tickFmt(maxScale), y: padTop },
    { label: tickFmt(midScale), y: Number((padTop + plotH * 0.5).toFixed(2)) },
    { label: tickFmt(0), y: baseLineY },
  ];

  return {
    subsystem: sub,
    title,
    primaryLabel,
    secondaryLabel,
    currentLabel,
    secondaryCurrentLabel,
    maxScale,
    unitLabel: unit,
    width,
    height,
    linePath,
    areaPath,
    secondaryLinePath,
    points,
    yTicks,
  };
}

export interface ChartCrosshairState {
  index: number;
  point: PerformanceChartPoint;
  xRatio: number;
  tooltipLeftPx: number;
}

export function resolveChartCrosshair(
  series: PerformanceChartSeries,
  relX: number,
  containerWidthPx: number,
  tooltipWidthPx = 156,
): ChartCrosshairState | null {
  const count = series.points.length;
  if (count === 0 || !Number.isFinite(relX)) return null;
  const clampedRel = Math.max(0, Math.min(1, relX));
  const index =
    count === 1 ? 0 : Math.max(0, Math.min(count - 1, Math.round(clampedRel * (count - 1))));
  const point = series.points[index];
  const xRatio = series.width > 0 ? Math.max(0, Math.min(1, point.x / series.width)) : 0;
  const pointerX = xRatio * Math.max(0, containerWidthPx);
  const preferredLeft =
    pointerX + tooltipWidthPx + 18 > containerWidthPx
      ? pointerX - tooltipWidthPx - 12
      : pointerX + 12;
  const maxLeft = Math.max(8, containerWidthPx - tooltipWidthPx - 8);
  const tooltipLeftPx = Math.round(Math.max(8, Math.min(maxLeft, preferredLeft)));

  return {
    index,
    point,
    xRatio,
    tooltipLeftPx,
  };
}

export interface TopConsumerItem {
  pid: number;
  pids: number[];
  name: string;
  count: number;
  metricLabel: string;
  secondaryLabel: string;
}

/**
 * Builds subsystem-scoped grouped Top-3 consumers (`ЦП`, `ОЗУ`, `ГП`, `Диски`, `Сеть`)
 * matching Story 3.2's CLI ungrouping rule and resolving stable primary PIDs for `focus_process`.
 */
export function buildTopConsumersForSubsystem(
  subsystem: TaskManagerSubsystem,
  telemetry: UnifiedTelemetrySnapshot | null | undefined,
  processes: readonly ProcessEntry[],
  limit = 3,
): TopConsumerItem[] {
  if (processes.length > 0) {
    interface Acc {
      name: string;
      primaryPid: number;
      primaryScore: number;
      pids: number[];
      cpuPct: number;
      memBytes: number;
      gpuPct: number;
      vramBytes: number;
      usesGpu: boolean;
      diskBps: number;
      netBps: number | null;
    }
    const map = new Map<string, Acc>();
    for (const p of processes) {
      if (p.pid <= 4 || p.isSelfProtected) continue;
      const stem = normalizeExeStem(p.rawName);
      if (stem === 'system' || stem === 'idle' || stem === 'svchost' || stem === 'dwm') {
        continue;
      }
      const ungrouped = isUngroupedCliProcess(p.rawName);
      const key = ungrouped ? `pid:${p.pid}` : `grp:${(p.rawName || p.name).toLowerCase()}`;
      const score =
        (p.hasVisibleWindow ? 1_000_000 : 0) +
        p.cpuPct * 100 +
        p.memBytes / (1024 * 1024);
      const diskBps = Math.max(0, p.diskReadBytesPerSec) + Math.max(0, p.diskWriteBytesPerSec);
      const existing = map.get(key);
      if (existing) {
        existing.pids.push(p.pid);
        existing.cpuPct = Math.min(100, existing.cpuPct + Math.max(0, p.cpuPct));
        existing.memBytes += Math.max(0, p.memBytes);
        existing.gpuPct = Math.min(100, existing.gpuPct + Math.max(0, p.gpuPct));
        existing.vramBytes += Math.max(0, p.vramBytes);
        existing.usesGpu = existing.usesGpu || p.usesGpu;
        existing.diskBps += diskBps;
        if (p.netBytesPerSec !== null) {
          existing.netBps = (existing.netBps ?? 0) + Math.max(0, p.netBytesPerSec);
        }
        if (score > existing.primaryScore) {
          existing.primaryScore = score;
          existing.primaryPid = p.pid;
        }
      } else {
        map.set(key, {
          name: p.name,
          primaryPid: p.pid,
          primaryScore: score,
          pids: [p.pid],
          cpuPct: Math.max(0, p.cpuPct),
          memBytes: Math.max(0, p.memBytes),
          gpuPct: Math.max(0, p.gpuPct),
          vramBytes: Math.max(0, p.vramBytes),
          usesGpu: p.usesGpu,
          diskBps,
          netBps: p.netBytesPerSec !== null ? Math.max(0, p.netBytesPerSec) : null,
        });
      }
    }

    const list = Array.from(map.values());
    if (subsystem === 'cpu') {
      return list
        .filter((x) => x.cpuPct >= 0.05)
        .sort((a, b) => b.cpuPct - a.cpuPct || b.memBytes - a.memBytes)
        .slice(0, limit)
        .map((x) => ({
          pid: x.primaryPid,
          pids: x.pids,
          name: x.name,
          count: x.pids.length,
          metricLabel: `${x.cpuPct.toFixed(1)}%`,
          secondaryLabel: formatMemoryMbRu(x.memBytes),
        }));
    }
    if (subsystem === 'ram') {
      return list
        .filter((x) => x.memBytes > 0)
        .sort((a, b) => b.memBytes - a.memBytes || b.cpuPct - a.cpuPct)
        .slice(0, limit)
        .map((x) => ({
          pid: x.primaryPid,
          pids: x.pids,
          name: x.name,
          count: x.pids.length,
          metricLabel: formatMemoryMbRu(x.memBytes),
          secondaryLabel: `${x.cpuPct.toFixed(1)}% ЦП`,
        }));
    }
    if (subsystem === 'gpu') {
      return list
        .filter((x) => x.usesGpu || x.gpuPct >= 0.1 || x.vramBytes > 0)
        .sort((a, b) => b.gpuPct - a.gpuPct || b.vramBytes - a.vramBytes)
        .slice(0, limit)
        .map((x) => ({
          pid: x.primaryPid,
          pids: x.pids,
          name: x.name,
          count: x.pids.length,
          metricLabel:
            x.vramBytes > 0
              ? `${x.gpuPct.toFixed(1)}% · ${formatVramShortRu(x.vramBytes)}`
              : `${x.gpuPct.toFixed(1)}%`,
          secondaryLabel: formatMemoryMbRu(x.memBytes),
        }));
    }
    if (subsystem === 'disk') {
      return list
        .filter((x) => x.diskBps >= 1024)
        .sort((a, b) => b.diskBps - a.diskBps || b.memBytes - a.memBytes)
        .slice(0, limit)
        .map((x) => ({
          pid: x.primaryPid,
          pids: x.pids,
          name: x.name,
          count: x.pids.length,
          metricLabel: formatDiskThroughput(x.diskBps, 0),
          secondaryLabel: `${x.cpuPct.toFixed(1)}% ЦП`,
        }));
    }
    // net
    return list
      .filter((x) => x.netBps !== null && x.netBps >= 1024)
      .sort((a, b) => (b.netBps ?? 0) - (a.netBps ?? 0))
      .slice(0, limit)
      .map((x) => ({
        pid: x.primaryPid,
        pids: x.pids,
        name: x.name,
        count: x.pids.length,
        metricLabel: formatProcessNetRu(x.netBps),
        secondaryLabel: `${x.cpuPct.toFixed(1)}% ЦП`,
      }));
  }

  // Fallback to backend consolidated Top-3 snapshots before process list hydrates
  if (!telemetry || subsystem === 'disk' || subsystem === 'net') return [];
  const source =
    subsystem === 'gpu'
      ? telemetry.topGpuProcesses ?? telemetry.gpuProcesses
      : subsystem === 'ram'
        ? telemetry.topRamProcesses ?? telemetry.topProcesses
        : telemetry.topCpuProcesses ?? telemetry.topProcesses;

  return source.slice(0, limit).map((p) => {
    const cpuExact = p.cpuPctExact ?? p.cpuPct;
    const gpuPct = p.gpuPct ?? 0;
    const metricLabel =
      subsystem === 'gpu'
        ? p.vramGb > 0
          ? `${gpuPct.toFixed(1)}% · ${p.vramGb.toFixed(1)} ГБ`
          : `${gpuPct.toFixed(1)}%`
        : subsystem === 'ram'
          ? `${p.memGb.toFixed(1)} ГБ`
          : `${cpuExact.toFixed(1)}%`;
    const secondaryLabel =
      subsystem === 'ram' ? `${cpuExact.toFixed(1)}% ЦП` : `${p.memGb.toFixed(1)} ГБ`;
    return {
      pid: p.pid,
      pids: p.pids,
      name: p.name,
      count: p.pids.length,
      metricLabel,
      secondaryLabel,
    };
  });
}

export interface SensorTierSummary {
  requestedTier: SensorTierMode;
  activeTier: SensorTierMode;
  badgeLabel: string;
  badgeTone: 'ok' | 'warn' | 'info' | 'neutral';
  statusNote: string;
  cpuSourceLabel: string;
  showCpuSourceLink: boolean;
  showUninstallPawnIo: boolean;
  showRebootRequired: boolean;
}

export function deriveSensorTierSummary(
  sensors: SensorLayerSnapshot | null | undefined,
  requestedSetting: SensorTierMode,
  elevatedReady: boolean,
): SensorTierSummary {
  const activeTier = normalizeSensorTierMode(sensors?.activeTier ?? 'tier1');
  const requestedTier = normalizeSensorTierMode(sensors?.requestedTier ?? requestedSetting);
  const t3 = sensors?.tier3Status;
  const showRebootRequired = Boolean(t3?.rebootRequired);
  const showUninstallPawnIo = Boolean(t3?.installed || t3?.active);

  if (showRebootRequired) {
    return {
      requestedTier,
      activeTier,
      badgeLabel: 'Нужна перезагрузка',
      badgeTone: 'warn',
      statusNote:
        t3?.detail || 'Требуется перезагрузка Windows для завершения операции с драйвером PawnIO.',
      cpuSourceLabel: sensors?.cpuTempC ? sensors.cpuTempSource : '—',
      showCpuSourceLink: sensors?.cpuTempC == null,
      showUninstallPawnIo,
      showRebootRequired: true,
    };
  }

  const tier3Ready = Boolean(t3?.active && t3?.moduleLoaded);
  if (activeTier === 'tier3' || (requestedTier === 'tier3' && tier3Ready)) {
    return {
      requestedTier,
      activeTier: 'tier3',
      badgeLabel: t3?.moduleLoaded ? `PawnIO · ${t3.moduleLoaded}` : 'PawnIO активен',
      badgeTone: 'warn',
      statusNote:
        'Уровень 3 (PawnIO): прямое чтение датчиков ЦП. Возможен конфликт с FACEIT AC / Vanguard / EAC.',
      cpuSourceLabel: 'PawnIO',
      showCpuSourceLink: false,
      showUninstallPawnIo: true,
      showRebootRequired: false,
    };
  }

  if (activeTier === 'tier2' && sensors?.tier2Bridge) {
    return {
      requestedTier,
      activeTier: 'tier2',
      badgeLabel: `Мост: ${sensors.tier2Bridge}`,
      badgeTone: 'ok',
      statusNote: `Уровень 2: датчики ЦП и вентиляторов подхвачены из ${sensors.tier2Bridge} без стороннего драйвера.`,
      cpuSourceLabel: sensors.tier2Bridge,
      showCpuSourceLink: false,
      showUninstallPawnIo,
      showRebootRequired: false,
    };
  }

  if (requestedTier === 'tier1') {
    return {
      requestedTier,
      activeTier: 'tier1',
      badgeLabel: 'Штатные (Уровень 1)',
      badgeTone: 'neutral',
      statusNote: elevatedReady
        ? 'Уровень 1: NVML и NVMe без сторонних драйверов и конфликтов с античитами.'
        : 'Уровень 1: NVML активен; температуры NVMe требуют Привилегированный помощник.',
      cpuSourceLabel: sensors?.cpuTempC ? sensors.cpuTempSource : 'Нет источника',
      showCpuSourceLink: sensors?.cpuTempC == null,
      showUninstallPawnIo,
      showRebootRequired: false,
    };
  }

  return {
    requestedTier,
    activeTier: 'tier1',
    badgeLabel: 'Автомост (ожидание)',
    badgeTone: 'info',
    statusNote:
      'Запустите HWiNFO64 (Shared Memory) или LibreHardwareMonitor для чтения ЦП °C и вентиляторов, либо подключите PawnIO.',
    cpuSourceLabel: sensors?.cpuTempC ? sensors.cpuTempSource : 'Нет источника',
    showCpuSourceLink: sensors?.cpuTempC == null,
    showUninstallPawnIo,
    showRebootRequired: false,
  };
}

// ======================= STORY 3.4: LOCK & PORT INSPECTOR PURE LOGIC =======================

export const LOCK_SCAN_MAX_TIMEOUT_MS = 8000;

export type LockTargetParseResult =
  | { ok: true; target: LockTarget; displayLabel: string }
  | { ok: false; error: string };

const PORT_VALIDATION_ERROR_RU = 'Укажите корректный номер порта от 1 до 65535';
const EMPTY_LOCK_TARGET_ERROR_RU = 'Укажите путь к файлу, папке или :порт (например, :3000)';

function parseStrictPortString(rawPort: string): number | null {
  const trimmed = rawPort.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const num = Number.parseInt(trimmed, 10);
  if (!Number.isFinite(num) || num < 1 || num > 65535) return null;
  return num;
}

function cleanDisplayWindowsPathClient(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  let normalized = trimmed.replace(/\//g, '\\');
  if (normalized.startsWith('\\\\?\\UNC\\')) {
    normalized = `\\\\${normalized.slice(8)}`;
  } else if (normalized.startsWith('\\\\?\\')) {
    normalized = normalized.slice(4);
  } else if (normalized.startsWith('\\??\\UNC\\')) {
    normalized = `\\\\${normalized.slice(8)}`;
  } else if (normalized.startsWith('\\??\\')) {
    normalized = normalized.slice(4);
  }
  if (/^[A-Za-z]:$/.test(normalized)) {
    return `${normalized}\\`;
  }
  const withoutTrailing = normalized.replace(/\\+$/, '');
  if (/^[A-Za-z]:$/.test(withoutTrailing)) {
    return `${withoutTrailing}\\`;
  }
  return withoutTrailing || normalized;
}

/**
 * Pure Lock Inspector target parser matching Rust `locks_startup::parse_lock_target_input` (`AD-7`):
 * - Accepts `:3000`, `localhost:3000`, `127.0.0.1:3000`, `0.0.0.0:3000`, `[::1]:3000`, `tcp:3000`, `udp:3000`
 * - Rejects `:0`, `:65536+`, `:abc`, `localhost:0` with concise Russian validation message
 * - Strips surrounding quotes and normalizes file/folder paths (`/` -> `\`, strips `\\?\`).
 */
export function parseLockTargetInput(raw: string): LockTargetParseResult {
  let s = raw.trim();
  if (
    (s.startsWith('"') && s.endsWith('"') && s.length >= 2) ||
    (s.startsWith("'") && s.endsWith("'") && s.length >= 2)
  ) {
    s = s.slice(1, -1).trim();
  }
  if (!s) {
    return { ok: false, error: EMPTY_LOCK_TARGET_ERROR_RU };
  }

  if (s.startsWith(':')) {
    const port = parseStrictPortString(s.slice(1));
    if (port === null) {
      return { ok: false, error: PORT_VALIDATION_ERROR_RU };
    }
    return {
      ok: true,
      target: { targetKind: 'port', value: port },
      displayLabel: `:${port}`,
    };
  }

  if (s.startsWith('[')) {
    const closeIdx = s.indexOf(']:');
    if (closeIdx > 0) {
      const port = parseStrictPortString(s.slice(closeIdx + 2));
      if (port === null) {
        return { ok: false, error: PORT_VALIDATION_ERROR_RU };
      }
      return {
        ok: true,
        target: { targetKind: 'port', value: port },
        displayLabel: `:${port}`,
      };
    }
  }

  if (!s.includes('\\') && !s.includes('/')) {
    const colonIdx = s.lastIndexOf(':');
    if (colonIdx > 0) {
      const host = s.slice(0, colonIdx).trim().toLowerCase();
      const portPart = s.slice(colonIdx + 1);
      const isIpv4 = /^(?:\d{1,3}\.){3}\d{1,3}$/.test(host);
      const isKnownHost =
        host === 'localhost' ||
        host === '127.0.0.1' ||
        host === '0.0.0.0' ||
        host === '*' ||
        host === 'tcp' ||
        host === 'udp' ||
        isIpv4;
      if (isKnownHost) {
        const port = parseStrictPortString(portPart);
        if (port === null) {
          return { ok: false, error: PORT_VALIDATION_ERROR_RU };
        }
        return {
          ok: true,
          target: { targetKind: 'port', value: port },
          displayLabel: `:${port}`,
        };
      }
    }
  }

  const cleaned = cleanDisplayWindowsPathClient(s);
  if (!cleaned) {
    return { ok: false, error: EMPTY_LOCK_TARGET_ERROR_RU };
  }
  return {
    ok: true,
    target: { targetKind: 'path', value: cleaned },
    displayLabel: cleaned,
  };
}

export function formatLockTargetLabel(target: LockTarget | null | undefined): string {
  if (!target) return '';
  if (target.targetKind === 'port') return `:${target.value}`;
  return cleanDisplayWindowsPathClient(target.value);
}

export function formatLockTargetShortLabel(target: LockTarget): string {
  if (target.targetKind === 'port') return `Порт :${target.value}`;
  const cleaned = cleanDisplayWindowsPathClient(target.value);
  const parts = cleaned.split('\\').filter(Boolean);
  if (parts.length <= 1) return cleaned;
  return parts[parts.length - 1];
}

export function formatLockKindRu(kind: LockHolderKind | string): string {
  switch (kind) {
    case 'file_handle':
      return 'Дескриптор файла';
    case 'restart_manager':
      return 'Restart Manager';
    case 'process_image':
      return 'Исполняемый образ';
    case 'tcp_port':
      return 'TCP-порт';
    case 'udp_port':
      return 'UDP-порт';
    default:
      return 'Блокировка';
  }
}

export function formatScanPhaseRu(phase: LockScanPhase | string): string {
  switch (phase) {
    case 'init':
      return 'Подготовка сканирования…';
    case 'restart_manager':
      return 'Проверка Restart Manager…';
    case 'ports':
      return 'Проверка портов TCP / UDP…';
    case 'handles':
      return 'Сканирование открытых дескрипторов…';
    case 'done':
      return 'Сканирование завершено';
    case 'canceled':
      return 'Сканирование отменено';
    case 'timeout':
      return 'Достигнут лимит 8 с';
    case 'error':
      return 'Ошибка сканирования';
    default:
      return 'Сканирование…';
  }
}

export function formatElapsedDurationRu(elapsedMs: number): string {
  if (!Number.isFinite(elapsedMs) || elapsedMs <= 0) return '0.0 с';
  if (elapsedMs < 100) return `${Math.round(elapsedMs)} мс`;
  return `${(elapsedMs / 1000).toFixed(1)} с`;
}

export interface LockStatusViewModel {
  tone: 'idle' | 'scanning' | 'found' | 'free' | 'released' | 'timeout' | 'canceled' | 'error';
  title: string;
  subtitle: string;
}

export function deriveLockStatusMessage(params: {
  state: LockScanProgressEvent | null;
  scanning: boolean;
  releasedJustNow: boolean;
  elevatedReady: boolean;
}): LockStatusViewModel {
  const { state, scanning, releasedJustNow, elevatedReady } = params;
  if (!state) {
    return {
      tone: 'idle',
      title: 'Выберите цель для проверки блокировок',
      subtitle: 'Укажите файл, папку, :порт или перетащите объект в это окно.',
    };
  }

  const count = state.holders.length;
  const elapsedLabel = formatElapsedDurationRu(state.elapsedMs);

  if (scanning || !state.done) {
    return {
      tone: 'scanning',
      title:
        count > 0
          ? `Сканирование… найдено процессов: ${count}`
          : formatScanPhaseRu(state.phase),
      subtitle: `${state.normalizedTarget} · ${elapsedLabel}`,
    };
  }

  if (state.error) {
    return {
      tone: 'error',
      title: 'Не удалось завершить проверку',
      subtitle: state.error,
    };
  }

  if (state.canceled) {
    return {
      tone: 'canceled',
      title:
        count > 0
          ? `Сканирование отменено · найдено: ${count}`
          : 'Сканирование отменено',
      subtitle: `${state.normalizedTarget} · остановлено на ${elapsedLabel}`,
    };
  }

  if (state.timedOut) {
    return {
      tone: 'timeout',
      title:
        count > 0
          ? `Лимит 8 с достигнут — показаны найденные блокировки (${count})`
          : 'Лимит 8 с достигнут — блокировок не найдено',
      subtitle: `${state.normalizedTarget} · проверено дескрипторов: ${state.scannedHandles}`,
    };
  }

  if (count === 0) {
    if (releasedJustNow) {
      return {
        tone: 'released',
        title: 'Ресурс освобождён — блокировок не осталось',
        subtitle: `${state.normalizedTarget} · повторная проверка за ${elapsedLabel}`,
      };
    }
    return {
      tone: 'free',
      title: 'Ресурс никем не занят',
      subtitle:
        state.target.targetKind === 'path' && state.partialDueToPermissions && !elevatedReady
          ? `${state.normalizedTarget} · ${elapsedLabel} · проверены только процессы текущего пользователя`
          : `${state.normalizedTarget} · проверка за ${elapsedLabel}`,
    };
  }

  return {
    tone: 'found',
    title:
      state.target.targetKind === 'port'
        ? `Порт занят (${count})`
        : `Найдено блокирующих процессов: ${count}`,
    subtitle: `${state.normalizedTarget} · ${elapsedLabel}`,
  };
}

export function lockTargetCanonicalKey(target: LockTarget): string {
  if (target.targetKind === 'port') return `port:${target.value}`;
  return `path:${cleanDisplayWindowsPathClient(target.value).toLowerCase()}`;
}

export function mergeRecentLockTargets(
  existing: readonly LockTarget[],
  next: LockTarget,
  limit = 6,
): LockTarget[] {
  const cleanNext: LockTarget =
    next.targetKind === 'port'
      ? { targetKind: 'port', value: next.value }
      : { targetKind: 'path', value: cleanDisplayWindowsPathClient(next.value) };
  const nextKey = lockTargetCanonicalKey(cleanNext);
  const filtered = existing.filter((item) => lockTargetCanonicalKey(item) !== nextKey);
  return [cleanNext, ...filtered].slice(0, Math.max(1, limit));
}

export type MockLockPreviewPreset =
  | 'idle'
  | 'found'
  | 'free'
  | 'port'
  | 'scanning'
  | 'timeout'
  | 'nonadmin';

export function createMockLockScanState(
  preset: MockLockPreviewPreset,
  elevatedReady: boolean,
): LockScanProgressEvent | null {
  switch (preset) {
    case 'idle':
      return null;
    case 'found':
      return {
        scanId: 101,
        target: { targetKind: 'path', value: 'C:\\Users\\loki2\\Downloads\\release-demo.mp4' },
        normalizedTarget: 'C:\\Users\\loki2\\Downloads\\release-demo.mp4',
        done: true,
        timedOut: false,
        canceled: false,
        elevatedScan: elevatedReady,
        partialDueToPermissions: !elevatedReady,
        progressPct: 100,
        elapsedMs: 420,
        scannedHandles: 1248,
        phase: 'done',
        error: null,
        holders: [
          {
            pid: 14820,
            name: 'Adobe Premiere Pro',
            rawName: 'Premiere.exe',
            exePath: 'C:\\Program Files\\Adobe\\Adobe Premiere Pro\\Premiere.exe',
            iconKey: null,
            lockKind: 'file_handle',
            matchedResources: ['C:\\Users\\loki2\\Downloads\\release-demo.mp4'],
            handleCount: 3,
            protocol: null,
            localAddress: null,
            socketState: null,
            isCritical: false,
            isPpl: false,
            isSelfProtected: false,
            hasVisibleWindow: true,
            hwnd: 0x10101,
          },
          {
            pid: 19404,
            name: 'ffmpeg',
            rawName: 'ffmpeg.exe',
            exePath: 'C:\\Tools\\ffmpeg\\bin\\ffmpeg.exe',
            iconKey: null,
            lockKind: 'restart_manager',
            matchedResources: ['C:\\Users\\loki2\\Downloads\\release-demo.mp4'],
            handleCount: 1,
            protocol: null,
            localAddress: null,
            socketState: null,
            isCritical: false,
            isPpl: false,
            isSelfProtected: false,
            hasVisibleWindow: false,
            hwnd: null,
          },
        ],
      };
    case 'port':
      return {
        scanId: 102,
        target: { targetKind: 'port', value: 3000 },
        normalizedTarget: ':3000',
        done: true,
        timedOut: false,
        canceled: false,
        elevatedScan: elevatedReady,
        partialDueToPermissions: false,
        progressPct: 100,
        elapsedMs: 28,
        scannedHandles: 0,
        phase: 'done',
        error: null,
        holders: [
          {
            pid: 10248,
            name: 'node',
            rawName: 'node.exe',
            exePath: 'C:\\Program Files\\nodejs\\node.exe',
            iconKey: null,
            lockKind: 'tcp_port',
            matchedResources: ['TCP 127.0.0.1:3000 (LISTEN)', 'TCP [::1]:3000 (LISTEN)'],
            handleCount: 2,
            protocol: 'TCP',
            localAddress: '127.0.0.1:3000',
            socketState: 'LISTEN',
            isCritical: false,
            isPpl: false,
            isSelfProtected: false,
            hasVisibleWindow: false,
            hwnd: null,
          },
        ],
      };
    case 'free':
      return {
        scanId: 103,
        target: { targetKind: 'path', value: 'D:\\Projects\\PrismBar\\theme.json' },
        normalizedTarget: 'D:\\Projects\\PrismBar\\theme.json',
        done: true,
        timedOut: false,
        canceled: false,
        elevatedScan: elevatedReady,
        partialDueToPermissions: !elevatedReady,
        progressPct: 100,
        elapsedMs: 310,
        scannedHandles: 982,
        phase: 'done',
        error: null,
        holders: [],
      };
    case 'scanning':
      return {
        scanId: 104,
        target: { targetKind: 'path', value: 'D:\\Projects\\PrismBar\\node_modules' },
        normalizedTarget: 'D:\\Projects\\PrismBar\\node_modules',
        done: false,
        timedOut: false,
        canceled: false,
        elevatedScan: elevatedReady,
        partialDueToPermissions: !elevatedReady,
        progressPct: 58,
        elapsedMs: 2400,
        scannedHandles: 6420,
        phase: 'handles',
        error: null,
        holders: [
          {
            pid: 10240,
            name: 'VS Code',
            rawName: 'Code.exe',
            exePath: 'C:\\Users\\loki2\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe',
            iconKey: null,
            lockKind: 'file_handle',
            matchedResources: [
              'D:\\Projects\\PrismBar\\node_modules\\.vite\\deps\\chunk-A4F1.js',
              'D:\\Projects\\PrismBar\\node_modules\\typescript\\lib\\tsserver.js',
            ],
            handleCount: 4,
            protocol: null,
            localAddress: null,
            socketState: null,
            isCritical: false,
            isPpl: false,
            isSelfProtected: false,
            hasVisibleWindow: true,
            hwnd: 0x30303,
          },
        ],
      };
    case 'timeout':
      return {
        scanId: 105,
        target: { targetKind: 'path', value: 'D:\\Projects\\PrismBar\\node_modules' },
        normalizedTarget: 'D:\\Projects\\PrismBar\\node_modules',
        done: true,
        timedOut: true,
        canceled: false,
        elevatedScan: elevatedReady,
        partialDueToPermissions: !elevatedReady,
        progressPct: 100,
        elapsedMs: 8000,
        scannedHandles: 18420,
        phase: 'timeout',
        error: null,
        holders: [
          {
            pid: 10248,
            name: 'node',
            rawName: 'node.exe',
            exePath: 'C:\\Program Files\\nodejs\\node.exe',
            iconKey: null,
            lockKind: 'file_handle',
            matchedResources: ['D:\\Projects\\PrismBar\\node_modules\\esbuild\\esbuild.exe'],
            handleCount: 2,
            protocol: null,
            localAddress: null,
            socketState: null,
            isCritical: false,
            isPpl: false,
            isSelfProtected: false,
            hasVisibleWindow: false,
            hwnd: null,
          },
        ],
      };
    case 'nonadmin':
      return {
        scanId: 106,
        target: { targetKind: 'path', value: 'C:\\ProgramData\\PrismBar\\staging' },
        normalizedTarget: 'C:\\ProgramData\\PrismBar\\staging',
        done: true,
        timedOut: false,
        canceled: false,
        elevatedScan: false,
        partialDueToPermissions: true,
        progressPct: 100,
        elapsedMs: 380,
        scannedHandles: 410,
        phase: 'done',
        error: null,
        holders: [],
      };
  }
}

// ======================= STORY 3.5: 4-SOURCE STARTUP MANAGER PURE LOGIC =======================

export type StartupFilterTab = 'all' | 'folder' | 'registry' | 'task' | 'system';

export const STARTUP_FILTER_OPTIONS: ReadonlyArray<{
  value: StartupFilterTab;
  label: string;
}> = [
  { value: 'all', label: 'Все' },
  { value: 'folder', label: 'Папки' },
  { value: 'registry', label: 'Реестр' },
  { value: 'task', label: 'Планировщик' },
  { value: 'system', label: 'Система' },
];

export interface StartupFilterCounts {
  all: number;
  folder: number;
  registry: number;
  task: number;
  system: number;
  newCount: number;
  brokenCount: number;
  enabledCount: number;
}

export function computeStartupFilterCounts(
  entries: readonly StartupEntry[],
): StartupFilterCounts {
  let folder = 0;
  let registry = 0;
  let task = 0;
  let system = 0;
  let newCount = 0;
  let brokenCount = 0;
  let enabledCount = 0;

  for (const entry of entries) {
    if (entry.sourceKind === 'folder') folder += 1;
    else if (entry.sourceKind === 'registry') registry += 1;
    else if (entry.sourceKind === 'task') task += 1;

    if (entry.scope === 'system') system += 1;
    if (entry.isNew) newCount += 1;
    if (entry.isBroken) brokenCount += 1;
    if (entry.enabled) enabledCount += 1;
  }

  return {
    all: entries.length,
    folder,
    registry,
    task,
    system,
    newCount,
    brokenCount,
    enabledCount,
  };
}

/**
 * Concise verbatim Russian source/scope labels matching `DESIGN.md` & Story 3.5 contract.
 */
export function formatStartupSourceBadgeRu(
  entry: Pick<StartupEntry, 'sourceKind' | 'scope' | 'sourceDetail'>,
): string {
  if (entry.sourceKind === 'folder') {
    return entry.scope === 'system' ? 'Папка · Система' : 'Папка · Пользователь';
  }
  if (entry.sourceKind === 'registry') {
    return entry.scope === 'system' ? 'Реестр · Система' : 'Реестр · Пользователь';
  }
  return 'Планировщик';
}

export function formatStartupSourceDetailTitleRu(
  entry: Pick<StartupEntry, 'sourceDetail' | 'sourceLocation'>,
): string {
  if (entry.sourceDetail === 'hklm_run32') {
    return `${entry.sourceLocation} (32-bit WOW6432Node)`;
  }
  return entry.sourceLocation;
}

/**
 * Honest impact/delay readout: real `ILogonTrigger::Delay` when present,
 * measured impact level if explicitly provided, or honest `—` (never fabricated numbers).
 */
export function formatStartupImpactRu(
  entry: Pick<StartupEntry, 'delayLabel' | 'delaySecs' | 'impactLevel'>,
): string {
  const delay = entry.delayLabel?.trim();
  if (delay) {
    return `Задержка ${delay}`;
  }
  if (typeof entry.delaySecs === 'number' && Number.isFinite(entry.delaySecs) && entry.delaySecs > 0) {
    return `Задержка ${Math.round(entry.delaySecs)} с`;
  }
  switch (entry.impactLevel) {
    case 'high':
      return 'Высокое';
    case 'medium':
      return 'Среднее';
    case 'low':
      return 'Низкое';
    default:
      return '—';
  }
}

export function filterAndSortStartupEntries(
  entries: readonly StartupEntry[],
  filterTab: StartupFilterTab,
  searchQuery: string,
): StartupEntry[] {
  const q = searchQuery.trim().toLowerCase();

  const filtered = entries.filter((entry) => {
    if (filterTab === 'folder' && entry.sourceKind !== 'folder') return false;
    if (filterTab === 'registry' && entry.sourceKind !== 'registry') return false;
    if (filterTab === 'task' && entry.sourceKind !== 'task') return false;
    if (filterTab === 'system' && entry.scope !== 'system') return false;

    if (!q) return true;
    const badge = formatStartupSourceBadgeRu(entry).toLowerCase();
    return (
      entry.name.toLowerCase().includes(q) ||
      entry.targetPath.toLowerCase().includes(q) ||
      entry.args.toLowerCase().includes(q) ||
      entry.rawCommand.toLowerCase().includes(q) ||
      entry.sourceLocation.toLowerCase().includes(q) ||
      badge.includes(q)
    );
  });

  return [...filtered].sort((a, b) => {
    if (a.isNew !== b.isNew) return a.isNew ? -1 : 1;
    if (a.isBroken !== b.isBroken) return a.isBroken ? -1 : 1;
    if (a.enabled !== b.enabled) return a.enabled ? -1 : 1;
    const byName = a.name.toLowerCase().localeCompare(b.name.toLowerCase(), 'ru');
    if (byName !== 0) return byName;
    return a.id.toLowerCase().localeCompare(b.id.toLowerCase());
  });
}

export interface DroppedStartupValidation {
  validPaths: string[];
  invalidPaths: string[];
  errorMessage: string | null;
}

/**
 * Pure validator for OS drag-and-drop paths dropped onto the `Автозагрузка` workspace:
 * accepts `.exe` and `.lnk` files only; rejects directories and unsupported extensions cleanly.
 */
export function validateDroppedStartupPaths(
  paths: readonly string[],
): DroppedStartupValidation {
  const validPaths: string[] = [];
  const invalidPaths: string[] = [];

  for (const raw of paths) {
    const cleaned = raw.trim().replace(/^["']|["']$/g, '').trim();
    if (!cleaned) continue;
    if (cleaned.endsWith('\\') || cleaned.endsWith('/')) {
      invalidPaths.push(cleaned);
      continue;
    }
    const lower = cleaned.toLowerCase();
    if (lower.endsWith('.exe') || lower.endsWith('.lnk')) {
      validPaths.push(cleaned);
    } else {
      invalidPaths.push(cleaned);
    }
  }

  let errorMessage: string | null = null;
  if (validPaths.length === 0) {
    errorMessage =
      invalidPaths.length > 0
        ? 'Поддерживаются только файлы .exe и ярлыки .lnk'
        : 'Не удалось получить путь к перетаскиваемому файлу';
  } else if (invalidPaths.length > 0) {
    errorMessage = `Пропущено неподдерживаемых объектов: ${invalidPaths.length} (только .exe и .lnk)`;
  }

  return { validPaths, invalidPaths, errorMessage };
}

export type MockStartupPreviewPreset =
  | 'populated'
  | 'empty'
  | 'drag'
  | 'clean'
  | 'ctx'
  | 'edit'
  | 'delete';

export function createMockStartupSnapshot(
  elevatedReady: boolean,
  preset: MockStartupPreviewPreset = 'populated',
): StartupListSnapshot {
  const userStartupFolder =
    'C:\\Users\\loki2\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup';
  const commonStartupFolder =
    'C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\StartUp';

  if (preset === 'empty') {
    return {
      entries: [],
      userStartupFolder,
      commonStartupFolder,
      newCount: 0,
      brokenCount: 0,
      baselineInitialized: true,
      elevatedReady,
      collectedAtMs: Date.now(),
    };
  }

  const allEntries: StartupEntry[] = [
    {
      id: 'reg:hkcu:KapsulaHelper',
      name: 'Kapsula Helper',
      sourceKind: 'registry',
      scope: 'user',
      sourceDetail: 'hkcu_run',
      sourceLocation: 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run',
      targetPath: 'C:\\Program Files\\Kapsula\\Kapsula.exe',
      args: '--tray --silent',
      rawCommand: '"C:\\Program Files\\Kapsula\\Kapsula.exe" --tray --silent',
      entryFilePath: null,
      enabled: true,
      isNew: preset !== 'clean',
      isBroken: false,
      brokenReason: null,
      impactLevel: 'none',
      delaySecs: null,
      delayLabel: null,
      requiresElevation: false,
      canEditArgs: true,
      canOpenLocation: true,
      iconKey: null,
    },
    {
      id: 'task:\\PrismBar\\ElevatedHelper',
      name: 'PrismBar ElevatedHelper',
      sourceKind: 'task',
      scope: 'system',
      sourceDetail: 'task_scheduler',
      sourceLocation: '\\PrismBar\\ElevatedHelper',
      targetPath: 'C:\\Program Files\\PrismBar\\prismbar.exe',
      args: '--elevated-helper',
      rawCommand: '"C:\\Program Files\\PrismBar\\prismbar.exe" --elevated-helper',
      entryFilePath: null,
      enabled: true,
      isNew: false,
      isBroken: false,
      brokenReason: null,
      impactLevel: 'none',
      delaySecs: 15,
      delayLabel: '15 с',
      requiresElevation: true,
      canEditArgs: true,
      canOpenLocation: true,
      iconKey: null,
    },
    {
      id: 'reg:hklm:SecurityHealth',
      name: 'Windows Security Health',
      sourceKind: 'registry',
      scope: 'system',
      sourceDetail: 'hklm_run',
      sourceLocation: 'HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run',
      targetPath: 'C:\\Windows\\System32\\SecurityHealthSystray.exe',
      args: '',
      rawCommand: 'C:\\Windows\\System32\\SecurityHealthSystray.exe',
      entryFilePath: null,
      enabled: true,
      isNew: false,
      isBroken: false,
      brokenReason: null,
      impactLevel: 'none',
      delaySecs: null,
      delayLabel: null,
      requiresElevation: true,
      canEditArgs: true,
      canOpenLocation: true,
      iconKey: null,
    },
    {
      id: 'reg:hklm32:LegacyAudioPanel',
      name: 'Realtek Audio Panel (32-bit)',
      sourceKind: 'registry',
      scope: 'system',
      sourceDetail: 'hklm_run32',
      sourceLocation: 'HKLM\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run',
      targetPath: 'C:\\Program Files (x86)\\Realtek\\Audio\\RAVCpl32.exe',
      args: '-s',
      rawCommand: '"C:\\Program Files (x86)\\Realtek\\Audio\\RAVCpl32.exe" -s',
      entryFilePath: null,
      enabled: true,
      isNew: false,
      isBroken: false,
      brokenReason: null,
      impactLevel: 'none',
      delaySecs: null,
      delayLabel: null,
      requiresElevation: true,
      canEditArgs: true,
      canOpenLocation: true,
      iconKey: null,
    },
    {
      id: 'folder:user:ObsidianSync.lnk',
      name: 'Obsidian Sync Tool',
      sourceKind: 'folder',
      scope: 'user',
      sourceDetail: 'user_folder',
      sourceLocation: userStartupFolder,
      targetPath: 'C:\\Users\\loki2\\AppData\\Local\\Programs\\ObsidianSync\\sync.exe',
      args: '--background',
      rawCommand: '"C:\\Users\\loki2\\AppData\\Local\\Programs\\ObsidianSync\\sync.exe" --background',
      entryFilePath: `${userStartupFolder}\\ObsidianSync.lnk`,
      enabled: false,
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
    },
    {
      id: 'folder:system:OldCapturePlugin.lnk',
      name: 'Old Capture Plugin',
      sourceKind: 'folder',
      scope: 'system',
      sourceDetail: 'common_folder',
      sourceLocation: commonStartupFolder,
      targetPath: 'C:\\Old\\CapturePlugin\\capture.exe',
      args: '--autostart',
      rawCommand: 'C:\\Old\\CapturePlugin\\capture.exe --autostart',
      entryFilePath: `${commonStartupFolder}\\OldCapturePlugin.lnk`,
      enabled: false,
      isNew: false,
      isBroken: true,
      brokenReason: 'Файл не найден на диске',
      impactLevel: 'none',
      delaySecs: null,
      delayLabel: null,
      requiresElevation: true,
      canEditArgs: false,
      canOpenLocation: false,
      iconKey: null,
    },
    {
      id: 'folder:user:RemovedScreenshotter.lnk',
      name: 'Legacy Screen Recorder',
      sourceKind: 'folder',
      scope: 'user',
      sourceDetail: 'user_folder',
      sourceLocation: userStartupFolder,
      targetPath: 'D:\\Tools\\OldRecorder\\rec.exe',
      args: '',
      rawCommand: 'D:\\Tools\\OldRecorder\\rec.exe',
      entryFilePath: `${userStartupFolder}\\RemovedScreenshotter.lnk`,
      enabled: true,
      isNew: false,
      isBroken: true,
      brokenReason: 'Файл не найден на диске',
      impactLevel: 'none',
      delaySecs: null,
      delayLabel: null,
      requiresElevation: false,
      canEditArgs: false,
      canOpenLocation: false,
      iconKey: null,
    },
  ];

  const entries =
    preset === 'clean' ? allEntries.filter((e) => !e.isBroken) : allEntries;
  const counts = computeStartupFilterCounts(entries);

  return {
    entries,
    userStartupFolder,
    commonStartupFolder,
    newCount: counts.newCount,
    brokenCount: counts.brokenCount,
    baselineInitialized: true,
    elevatedReady,
    collectedAtMs: Date.now(),
  };
}
