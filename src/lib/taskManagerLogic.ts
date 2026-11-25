import type {
  HelperStatusSnapshot,
  PendingHandoff,
  ProcessActionErrorCode,
  ProcessDetails,
  ProcessEntry,
  ProcessPortInfo,
  ProcessPriorityLevel,
  ProcessesViewMode,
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
};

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

  if (key === 'Escape') {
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
  showRefreshVersionButton: boolean;
  showUnregisterButton: boolean;
  bannerText: string | null;
}

export function deriveHelperViewModel(
  status: HelperStatusSnapshot | null | undefined,
): HelperViewModel {
  if (!status || !status.connected) {
    const taskReg = Boolean(status?.taskRegistered);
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

  const cpuTemp = formatTempHonest(snap.cpuTempC);
  const gpuLabel = snap.gpuAvailable ? `ГП · ${snap.gpuName}` : 'ГП';
  const gpuVal = snap.gpuAvailable
    ? `${snap.gpuPct}% · ${formatTempHonest(snap.gpuTempC)}`
    : '—';
  const primaryDisk = snap.disks[0];
  const diskLabel = primaryDisk ? `Диск ${primaryDisk.mount}` : 'Диск';
  const diskThroughput = formatDiskThroughput(
    snap.diskReadBytesPerSec,
    snap.diskWriteBytesPerSec,
  );
  const diskTemp = elevatedReady ? formatTempHonest(snap.nvmeTempC) : '—';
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
      tone: snap.gpuAvailable ? usageTone(snap.gpuPct) : 'normal',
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

export function createMockHelperStatus(
  preset: 'non_admin' | 'admin_scheduled' | 'admin_once' | 'version_mismatch' = 'non_admin',
): HelperStatusSnapshot {
  switch (preset) {
    case 'admin_scheduled':
      return {
        connected: true,
        mode: 'scheduled',
        taskRegistered: true,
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
        helperPid: 4820,
        helperVersion: '3.3.1',
        appVersion: '3.3.2',
        versionMismatch: true,
        etwActive: false,
        elevatedRelayActive: false,
        lastError:
          'Версия помощника (3.3.1) отличается от PrismBar (3.3.2). Обновите задачу помощника.',
      };
    case 'non_admin':
    default:
      return {
        connected: false,
        mode: 'none',
        taskRegistered: false,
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

export function createMockUnifiedTelemetry(elevatedReady: boolean): UnifiedTelemetrySnapshot {
  return {
    timestampMs: Date.now(),
    cpuName: 'Ryzen 9',
    cpuPct: 28,
    cpuFreqGhz: 4.85,
    cpuCores: 32,
    cpuTempC: null,
    ramUsedGb: 18.4,
    ramTotalGb: 64,
    ramPct: 29,
    gpuAvailable: true,
    gpuName: 'RTX 4080',
    gpuPct: 19,
    gpuTempC: 52,
    vramUsedGb: 4.2,
    vramTotalGb: 16,
    vramPct: 26,
    disks: [
      { mount: 'C:', name: 'System NVMe', usedGb: 412.5, totalGb: 953.0, freeGb: 540.5, usedPct: 43 },
      { mount: 'D:', name: 'Projects', usedGb: 620.0, totalGb: 1862.0, freeGb: 1242.0, usedPct: 33 },
    ],
    diskReadBytesPerSec: 34_600_000,
    diskWriteBytesPerSec: 13_900_000,
    nvmeTempC: elevatedReady ? 41 : null,
    network: {
      online: true,
      kind: 'ethernet',
      adapterName: 'Ethernet',
      localIp: '192.168.1.42',
      rxBytesPerSec: 1_450_000,
      txBytesPerSec: 180_000,
      pingMs: 12,
      pingHost: '1.1.1.1',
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
        hwnd: 0x1010,
      },
    ],
  };
}

// ======================= STORY 3.2: PROCESSES WORKSPACE DOMAIN ENGINE =======================

export type ProcessFilterChip = 'all' | 'apps' | 'background' | 'hung' | 'gpu';
export type ProcessSortColumn = 'name' | 'pid' | 'cpu' | 'ram' | 'gpu' | 'disk' | 'net';
export type ProcessSortDir = 'asc' | 'desc';

export const PROCESS_FILTER_CHIPS: ReadonlyArray<{ id: ProcessFilterChip; label: string }> = [
  { id: 'all', label: 'Все' },
  { id: 'apps', label: 'Приложения' },
  { id: 'background', label: 'Фоновые' },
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
  return col === 'name' || col === 'pid' ? 'asc' : 'desc';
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
  section: 'apps' | 'background';
  label: string;
  count: number;
  collapsible: boolean;
  collapsed: boolean;
}

export interface ProcessGroupRow {
  kind: 'group';
  id: string;
  groupKey: string;
  category: 'apps' | 'background';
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
  category: 'apps' | 'background';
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
  category: 'apps' | 'background',
  isHung: boolean,
  usesGpu: boolean,
  chip: ProcessFilterChip,
): boolean {
  switch (chip) {
    case 'apps':
      return category === 'apps';
    case 'background':
      return category === 'background';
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
 * - Grouped (`Приложения` + collapsible `Фоновые процессы`) vs Flat list
 * - Multi-process app aggregation (`Chrome (N)`) while keeping CLI/scripts ungrouped
 * - Fast `:port` / PID / title / path / name search with child-match group auto-expand
 * - 7-column sorting and filter chip counters (`Все`, `Приложения`, `Фоновые`, `Зависшие`, `GPU`).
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
  } = input;

  const qTrim = searchQuery.trim();
  const hasSearch = qTrim.length > 0;
  const chipCounts: Record<ProcessFilterChip, number> = {
    all: 0,
    apps: 0,
    background: 0,
    hung: 0,
    gpu: 0,
  };

  if (viewMode === 'flat') {
    const searchMatched = hasSearch
      ? processes.filter((p) => matchesProcessQuery(p, qTrim))
      : [...processes];

    for (const p of searchMatched) {
      const cat = p.hasVisibleWindow ? 'apps' : 'background';
      chipCounts.all += 1;
      if (cat === 'apps') chipCounts.apps += 1;
      else chipCounts.background += 1;
      if (p.isHung) chipCounts.hung += 1;
      if (p.usesGpu) chipCounts.gpu += 1;
    }

    const chipMatched = searchMatched.filter((p) =>
      matchesChip(p.hasVisibleWindow ? 'apps' : 'background', p.isHung, p.usesGpu, filterChip),
    );

    chipMatched.sort((a, b) =>
      compareMetrics(
        {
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
      category: entry.hasVisibleWindow ? 'apps' : 'background',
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

  const appsNodes: LogicalNode[] = [];
  const bgNodes: LogicalNode[] = [];
  let totalMatchedProcesses = 0;

  for (const [groupKey, members] of buckets) {
    if (members.length === 1) {
      const entry = members[0];
      if (hasSearch && !matchesProcessQuery(entry, qTrim)) {
        continue;
      }
      const category: 'apps' | 'background' = entry.hasVisibleWindow ? 'apps' : 'background';
      chipCounts.all += 1;
      if (category === 'apps') chipCounts.apps += 1;
      else chipCounts.background += 1;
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
        name: entry.name,
        pid: entry.pid,
        cpuPct: entry.cpuPct,
        memBytes: entry.memBytes,
        gpuPct: entry.gpuPct,
        vramBytes: entry.vramBytes,
        diskBytesPerSec: entry.diskReadBytesPerSec + entry.diskWriteBytesPerSec,
        netBytesPerSec: entry.netBytesPerSec,
      };
      if (category === 'apps') appsNodes.push({ kind: 'process', row, metrics });
      else bgNodes.push({ kind: 'process', row, metrics });
      continue;
    }

    // Multi-process app group
    const primary = pickPrimaryMember(members);
    const category: 'apps' | 'background' = members.some((m) => m.hasVisibleWindow)
      ? 'apps'
      : 'background';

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
    if (category === 'apps') chipCounts.apps += 1;
    else chipCounts.background += 1;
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
      name: groupRow.name,
      pid: groupRow.primaryPid,
      cpuPct: groupRow.cpuPct,
      memBytes: groupRow.memBytes,
      gpuPct: groupRow.gpuPct,
      vramBytes: groupRow.vramBytes,
      diskBytesPerSec: groupRow.diskBytesPerSec,
      netBytesPerSec: groupRow.netBytesPerSec,
    };

    const node: LogicalNode = {
      kind: 'group',
      row: groupRow,
      visibleChildren: sortedChildren,
      metrics,
    };
    if (category === 'apps') appsNodes.push(node);
    else bgNodes.push(node);
  }

  appsNodes.sort((a, b) => compareMetrics(a.metrics, b.metrics, sortBy, sortDir));
  bgNodes.sort((a, b) => compareMetrics(a.metrics, b.metrics, sortBy, sortDir));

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

  if (appsNodes.length > 0) {
    rows.push({
      kind: 'section',
      id: 'sec:apps',
      section: 'apps',
      label: 'Приложения',
      count: appsNodes.length,
      collapsible: false,
      collapsed: false,
    });
    appendNodes(appsNodes);
  }

  if (bgNodes.length > 0) {
    const effectiveBgCollapsed =
      backgroundCollapsed && !hasSearch && filterChip === 'all';
    rows.push({
      kind: 'section',
      id: 'sec:background',
      section: 'background',
      label: 'Фоновые процессы',
      count: bgNodes.length,
      collapsible: true,
      collapsed: effectiveBgCollapsed,
    });
    if (!effectiveBgCollapsed) {
      appendNodes(bgNodes);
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
  category: 'apps' | 'background';
  expandGroupKey: string | null;
  rowId: string | null;
}

/**
 * Resolves a `focus_process(pid)` handoff target (from Performance Top-3 or Story 3.4 Lock Inspector):
 * determines whether `pid` exists, whether Background must be uncollapsed, and which Process Group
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
      category: target.hasVisibleWindow ? 'apps' : 'background',
      expandGroupKey: null,
      rowId: `proc:${pid}`,
    };
  }
  const groupKey = computeGroupKeyForProcess(target);
  const peers = processes.filter((p) => computeGroupKeyForProcess(p) === groupKey);
  const category: 'apps' | 'background' = peers.some((p) => p.hasVisibleWindow)
    ? 'apps'
    : 'background';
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
