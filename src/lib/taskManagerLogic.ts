import type {
  HelperStatusSnapshot,
  PendingHandoff,
  TaskManagerPollIntervalMs,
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
};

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
}

export interface TaskManagerShortcutContext {
  activeSection: TaskManagerSection;
  searchQuery: string;
  hasOpenPopover: boolean;
}

export type TaskManagerShortcutAction =
  | { type: 'switch_section'; section: TaskManagerSection }
  | { type: 'focus_search' }
  | { type: 'close_popover' }
  | { type: 'clear_search' }
  | { type: 'hide_window' };

/**
 * Pure keyboard shortcut resolver for Obsidian Task Manager (`EXPERIENCE.md`):
 * - `1`..`3` switch Processes / Performance / Startup (when not typing in a text input)
 * - `Ctrl+Tab` / `Ctrl+Shift+Tab` cycle all 4 views
 * - `Ctrl+L` jumps straight to Lock Inspector (`Блокировки`)
 * - `Ctrl+F` focuses the workspace search input
 * - `Esc` cascades: close open popover -> clear search -> hide window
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
    if (ctx.hasOpenPopover) return { type: 'close_popover' };
    if (ctx.searchQuery.trim().length > 0) return { type: 'clear_search' };
    return { type: 'hide_window' };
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
