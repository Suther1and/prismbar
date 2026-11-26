import React, { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type {
  GpuAdapterMetrics,
  ProcessEntry,
  SensorTierMode,
  TaskManagerPollIntervalMs,
  TaskManagerSubsystem,
  UnifiedTelemetrySnapshot,
} from '../../lib/ipc';
import {
  buildPerformanceChartSeries,
  buildTopConsumersForSubsystem,
  deriveSensorTierSummary,
  formatBytesTotalRu,
  formatClockMhzRu,
  formatDiskThroughput,
  formatFanRpmRu,
  formatLinkSpeedRu,
  formatNetworkSpeedRu,
  formatSessionStartTimeRu,
  formatTempHonest,
  formatUptimeRu,
  formatWattsRu,
  normalizeSensorTierMode,
  selectPrimaryGpuIndex,
  TASK_MANAGER_POLL_OPTIONS,
  TASK_MANAGER_SUBSYSTEMS,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon } from '../Icons';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';
import { useAnimatedPresence } from '../../lib/useAnimatedPresence';
import { PerformanceChartCard } from './PerformanceChartCard';

const SUBSYSTEM_SEG_OPTIONS: readonly SegmentedOption<TaskManagerSubsystem>[] =
  TASK_MANAGER_SUBSYSTEMS.map((s) => ({
    value: s.id,
    label: s.label,
  }));

const POLL_SEG_OPTIONS: readonly SegmentedOption<string>[] = TASK_MANAGER_POLL_OPTIONS.map(
  (opt) => ({
    value: String(opt.ms),
    label: opt.shortLabel,
    title: opt.fullLabel,
  }),
);

const SENSOR_TIER_OPTIONS: readonly SegmentedOption<SensorTierMode>[] = [
  { value: 'tier1', label: 'Штатные', title: 'Уровень 1: NVML, NVMe и проверенный ACPI без сторонних драйверов' },
  {
    value: 'tier2',
    label: 'Расширенные',
    title: 'Уровень 2: автоматическое чтение из HWiNFO (Shared Memory) или LibreHardwareMonitor',
  },
  {
    value: 'tier3',
    label: 'Полные',
    title: 'Уровень 3: опциональный подписанный модуль PawnIO (возможен конфликт с античитами)',
  },
];

export interface Tier3OptInModalProps {
  open: boolean;
  elevatedReady: boolean;
  busy: boolean;
  errorMessage: string | null;
  onCancel: () => void;
  onConfirmInstall: (elevationChoice?: 'register' | 'once') => void;
}

/**
 * Explicit anti-cheat conflict warning modal (`file-dialog-modal`, `role="alertdialog"`)
 * guarding Tier 3 `PawnIO` installation (`AD-14` §2). Initial focus always lands on `Отмена`.
 */
export const Tier3OptInModal: React.FC<Tier3OptInModalProps> = ({
  open,
  elevatedReady,
  busy,
  errorMessage,
  onCancel,
  onConfirmInstall,
}) => {
  const cancelRef = useRef<HTMLButtonElement | null>(null);
  const presence = useAnimatedPresence(open, 120);
  const isClosing = !open || presence.phase === 'closing' || presence.phase === 'hidden';
  const actionsDisabled = busy || isClosing;

  useEffect(() => {
    if (open && presence.mounted) {
      cancelRef.current?.focus();
    }
  }, [open, presence.mounted]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (!busy) onCancel();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [busy, onCancel, open]);

  if (!presence.mounted) return null;

  const modalNode = (
    <div
      className="tm-modal-backdrop"
      data-phase={presence.phase}
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !actionsDisabled) {
          onCancel();
        }
      }}
    >
      <div
        className="tm-modal file-dialog-modal tm-tier3-modal"
        data-phase={presence.phase}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="tmTier3ModalTitle"
        aria-describedby="tmTier3ModalDesc"
        data-testid="tier3-optin-modal"
      >
        <div className="tm-modal-head">
          <div className="tm-modal-head-text">
            <h2 id="tmTier3ModalTitle" className="tm-modal-title">
              Подключить датчики Уровня 3 (PawnIO)
            </h2>
            <span className="tm-mono tm-modal-sub">
              PawnIO v2.2.0 · PawnIO.Modules v0.2.12 · SHA-256 + WinVerifyTrust
            </span>
          </div>
          <button
            type="button"
            className="tm-drawer-close"
            aria-label="Закрыть диалог"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onCancel();
            }}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <div id="tmTier3ModalDesc" className="tm-modal-body">
          <p className="tm-modal-copy">
            Для чтения температуры пакета ЦП без запущенного HWiNFO или LibreHardwareMonitor
            PrismBar загрузит официальный подписанный драйвер <strong>PawnIO</strong> и модули{' '}
            <span className="tm-mono">IntelMSR / AMDFamily17</span> по HTTPS, проверит их SHA-256 и
            цифровую подпись Authenticode в защищённой папке администратора и установит тихо.
          </p>

          <div className="tm-modal-warn-box">
            <strong>Предупреждение об античитах:</strong> драйвер уровня ядра PawnIO может
            блокироваться или конфликтовать с <strong>FACEIT Anti-Cheat</strong>,{' '}
            <strong>Riot Vanguard</strong> и <strong>Easy Anti-Cheat (EAC)</strong>. Если вы играете
            в эти игры, оставайтесь на уровне «Расширенные» (HWiNFO) или удалите PawnIO в 1 клик
            перед запуском.
          </div>

          {!elevatedReady && (
            <p className="tm-modal-copy-muted">
              Сейчас активен обычный режим. Для безопасной установки и проверки подписи сначала
              потребуется включить Привилегированный помощник (один запрос UAC).
            </p>
          )}

          {errorMessage && (
            <div className="tm-modal-warn-box" role="alert">
              {errorMessage}
            </div>
          )}
        </div>

        {elevatedReady ? (
          <div className="tm-modal-foot">
            <button
              ref={cancelRef}
              type="button"
              className="tm-btn"
              disabled={actionsDisabled}
              onClick={() => {
                if (!actionsDisabled) onCancel();
              }}
            >
              Отмена
            </button>
            <button
              type="button"
              className="tm-btn tm-btn-primary"
              disabled={actionsDisabled}
              onClick={() => {
                if (!actionsDisabled) onConfirmInstall();
              }}
            >
              {busy ? 'Проверка и установка…' : 'Установить PawnIO'}
            </button>
          </div>
        ) : (
          <div className="tm-modal-foot tm-modal-foot-col">
            <button
              type="button"
              className="tm-btn tm-btn-primary"
              style={{ width: '100%' }}
              disabled={actionsDisabled}
              onClick={() => {
                if (!actionsDisabled) onConfirmInstall('register');
              }}
            >
              {busy ? 'Выполнение…' : 'Включить помощник (один раз) и установить PawnIO'}
            </button>
            <button
              type="button"
              className="tm-btn"
              style={{ width: '100%' }}
              disabled={actionsDisabled}
              onClick={() => {
                if (!actionsDisabled) onConfirmInstall('once');
              }}
            >
              Разовый режим администратора и установка PawnIO
            </button>
            <button
              ref={cancelRef}
              type="button"
              className="tm-btn tm-btn-subtle"
              style={{ width: '100%' }}
              disabled={actionsDisabled}
              onClick={() => {
                if (!actionsDisabled) onCancel();
              }}
            >
              Отмена
            </button>
          </div>
        )}
      </div>
    </div>
  );

  return typeof document !== 'undefined' ? createPortal(modalNode, document.body) : modalNode;
};

export interface PerformanceWorkspaceProps {
  subsystem: TaskManagerSubsystem;
  onSelectSubsystem: (sub: TaskManagerSubsystem) => void;
  pollIntervalMs: TaskManagerPollIntervalMs | number;
  onChangePollInterval: (ms: TaskManagerPollIntervalMs) => void;
  telemetry: UnifiedTelemetrySnapshot | null;
  history: readonly UnifiedTelemetrySnapshot[];
  processes: readonly ProcessEntry[];
  elevatedReady: boolean;
  windowVisible: boolean;
  sensorTierSetting: SensorTierMode;
  sensorBusy: boolean;
  tier3ModalOpen: boolean;
  tier3Error: string | null;
  onOpenTier3Modal: () => void;
  onCloseTier3Modal: () => void;
  onSelectSensorTier: (tier: SensorTierMode) => void;
  onConfirmInstallTier3: (elevationChoice?: 'register' | 'once') => void;
  onUninstallTier3: () => void;
  onResetNetworkSession: () => void;
  onFocusProcess: (pid: number) => void;
  onOpenHelperPanel: () => void;
}

function formatGbCapacity(gb: number): string {
  return gb < 2 ? gb.toFixed(1) : String(Math.round(gb));
}

export const PerformanceWorkspace: React.FC<PerformanceWorkspaceProps> = ({
  subsystem,
  onSelectSubsystem,
  pollIntervalMs,
  onChangePollInterval,
  telemetry,
  history,
  processes,
  elevatedReady,
  windowVisible,
  sensorTierSetting,
  sensorBusy,
  tier3ModalOpen,
  tier3Error,
  onOpenTier3Modal,
  onCloseTier3Modal,
  onSelectSensorTier,
  onConfirmInstallTier3,
  onUninstallTier3,
  onResetNetworkSession,
  onFocusProcess,
  onOpenHelperPanel,
}) => {
  const gpus: readonly GpuAdapterMetrics[] = telemetry?.gpus ?? [];
  const primaryGpuIdx = useMemo(() => selectPrimaryGpuIndex(gpus), [gpus]);
  const [selectedGpuIdx, setSelectedGpuIdx] = useState<number>(primaryGpuIdx);
  const [selectedDiskMount, setSelectedDiskMount] = useState<string | null>(null);
  const [sensorHighlight, setSensorHighlight] = useState(false);
  const sensorCardRef = useRef<HTMLDivElement | null>(null);

  // Clamp selected GPU index if adapter list changes
  const activeGpuIdx =
    gpus.length === 0
      ? 0
      : selectedGpuIdx >= 0 && selectedGpuIdx < gpus.length
        ? selectedGpuIdx
        : primaryGpuIdx;
  const activeGpu: GpuAdapterMetrics | null = gpus[activeGpuIdx] ?? null;
  const primaryGpu: GpuAdapterMetrics | null = gpus[primaryGpuIdx] ?? null;

  // Reset selected disk if mount disappears
  const disks = telemetry?.disks ?? [];
  const activeDiskMount =
    selectedDiskMount &&
    disks.some((d) => d.mount.toLowerCase() === selectedDiskMount.toLowerCase())
      ? selectedDiskMount
      : null;

  const chartSeries = useMemo(
    () =>
      buildPerformanceChartSeries({
        history,
        subsystem,
        gpuIndex: activeGpuIdx,
        diskMount: activeDiskMount,
      }),
    [activeDiskMount, activeGpuIdx, history, subsystem],
  );

  const topConsumers = useMemo(
    () => buildTopConsumersForSubsystem(subsystem, telemetry, processes, 3),
    [processes, subsystem, telemetry],
  );

  const sensorSummary = useMemo(
    () => deriveSensorTierSummary(telemetry?.sensors, sensorTierSetting, elevatedReady),
    [elevatedReady, sensorTierSetting, telemetry?.sensors],
  );

  const jumpToSensors = () => {
    sensorCardRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
    setSensorHighlight(true);
    window.setTimeout(() => setSensorHighlight(false), 1400);
  };

  const hardwareSubtitle = useMemo(() => {
    if (!telemetry) return 'Ожидание телеметрии…';
    if (subsystem === 'gpu') {
      if (activeGpu) {
        return `${activeGpu.name} · ${activeGpu.isDiscrete ? 'Дискретный ГП' : 'Встроенный ГП'} · ${activeGpu.vendor}`;
      }
      return telemetry.gpuAvailable ? telemetry.gpuName : 'Видеоадаптер не обнаружен';
    }
    if (subsystem === 'ram') {
      return `${telemetry.ramUsedGb.toFixed(1)} / ${Math.round(telemetry.ramTotalGb)} ГБ (${telemetry.ramPct}%)`;
    }
    if (subsystem === 'disk') {
      return `${disks.length} ${disks.length === 1 ? 'том' : disks.length >= 2 && disks.length <= 4 ? 'тома' : 'томов'} · ${formatDiskThroughput(telemetry.diskReadBytesPerSec, telemetry.diskWriteBytesPerSec)}`;
    }
    if (subsystem === 'net') {
      return `${telemetry.network.adapterName}${telemetry.network.localIp ? ` · ${telemetry.network.localIp}` : ''}`;
    }
    const model = telemetry.cpuModelFull || telemetry.cpuName;
    const freq = telemetry.cpuFreqGhz ? ` · ${telemetry.cpuFreqGhz.toFixed(2)} ГГц` : '';
    return `${model}${freq} · Аптайм ${formatUptimeRu(telemetry.uptimeSecs)}`;
  }, [activeGpu, disks.length, subsystem, telemetry]);

  const perCore = telemetry?.cpuPerCorePct ?? [];
  const coreTemps = telemetry?.sensors?.cpuCoreTempsC ?? [];
  const fans = telemetry?.sensors?.fans ?? [];
  const nvmeTemps = telemetry?.sensors?.nvmeTemps ?? [];

  const ramTotal = telemetry?.ramTotalGb ?? 0;
  const ramUsedRatio = ramTotal > 0 ? Math.min(1, (telemetry?.ramUsedGb ?? 0) / ramTotal) : 0;
  const ramCachedRatio =
    ramTotal > 0
      ? Math.min(1 - ramUsedRatio, (telemetry?.ramCachedGb ?? 0) / ramTotal)
      : 0;

  const subsystemTitleRu =
    TASK_MANAGER_SUBSYSTEMS.find((s) => s.id === subsystem)?.label ?? 'ЦП';

  return (
    <div className="tm-scroll tm-perf-scroll">
      <div className="tm-stack tm-perf-stack">
        {/* Top Control Row: Subsystem SegmentedControl + Poll Rate + Hardware Subtitle */}
        <div className="tm-perf-toolbar">
          <div className="tm-perf-toolbar-left">
            <SegmentedControl
              options={SUBSYSTEM_SEG_OPTIONS}
              value={subsystem}
              onChange={onSelectSubsystem}
              ariaLabel="Подсистемы производительности"
            />
            <SegmentedControl
              compact
              options={POLL_SEG_OPTIONS}
              value={String(pollIntervalMs)}
              onChange={(val) => onChangePollInterval(Number(val) as TaskManagerPollIntervalMs)}
              ariaLabel="Частота опроса телеметрии"
            />
          </div>
          <span className="tm-mono tm-perf-hw-subtitle" title={hardwareSubtitle}>
            {hardwareSubtitle}
          </span>
        </div>

        {/* Multi-GPU Adapter Selector (shown only when 2+ adapters exist) */}
        {subsystem === 'gpu' && gpus.length >= 2 && (
          <div
            className="tm-perf-adapter-bar"
            role="tablist"
            aria-label="Выбор видеоадаптера"
            data-testid="multi-gpu-selector"
          >
            {gpus.map((gpu, idx) => {
              const isSelected = idx === activeGpuIdx;
              return (
                <button
                  key={gpu.id}
                  type="button"
                  role="tab"
                  aria-selected={isSelected}
                  className={`tm-perf-adapter-pill${isSelected ? ' is-active' : ''}`}
                  onClick={() => setSelectedGpuIdx(idx)}
                >
                  <span className="tm-perf-adapter-top">
                    <span className="tm-perf-adapter-name">
                      ГП {idx} · {gpu.name}
                    </span>
                    <span className={`tm-badge ${gpu.isDiscrete ? 'is-info' : 'is-neutral'}`}>
                      {gpu.isDiscrete ? 'Дискр.' : 'Встр.'}
                    </span>
                  </span>
                  <span className="tm-mono tm-perf-adapter-meta">
                    {gpu.utilizationPct}% ·{' '}
                    {gpu.vramTotalGb > 0
                      ? `${gpu.vramUsedGb.toFixed(1)}/${formatGbCapacity(gpu.vramTotalGb)} ГБ`
                      : 'Общая память'}{' '}
                    · {formatTempHonest(gpu.tempC)}
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {/* Per-Disk Scope Selector (shown when 2+ volumes exist) */}
        {subsystem === 'disk' && disks.length >= 2 && (
          <div className="tm-perf-disk-tabs" role="tablist" aria-label="Выбор диска">
            <button
              type="button"
              role="tab"
              aria-selected={activeDiskMount === null}
              className={`tm-chip${activeDiskMount === null ? ' is-active' : ''}`}
              onClick={() => setSelectedDiskMount(null)}
            >
              Все диски
            </button>
            {disks.map((d) => (
              <button
                key={d.mount}
                type="button"
                role="tab"
                aria-selected={activeDiskMount === d.mount}
                className={`tm-chip${activeDiskMount === d.mount ? ' is-active' : ''}`}
                onClick={() => setSelectedDiskMount(d.mount)}
              >
                <span>
                  {d.mount} {d.kind ? `· ${d.kind}` : ''}
                </span>
                <span className="tm-mono tm-chip-count">
                  {elevatedReady ? formatTempHonest(d.tempC) : `${d.usedPct}%`}
                </span>
              </button>
            ))}
          </div>
        )}

        {/* Interactive 60-Second Crosshair SVG Area Chart */}
        <PerformanceChartCard
          series={chartSeries}
          subtitle={
            subsystem === 'gpu' && activeGpu
              ? `${activeGpu.name} · ${activeGpu.vramTotalGb > 0 ? `${activeGpu.vramUsedGb.toFixed(1)} / ${formatGbCapacity(activeGpu.vramTotalGb)} ГБ VRAM` : 'Общая память'}`
              : null
          }
          windowVisible={windowVisible}
        />

        {/* SUBSYSTEM DETAIL PANELS */}
        {subsystem === 'cpu' && telemetry && (
          <section className="tm-card tm-perf-detail-card" aria-label="Детали ЦП">
            <div className="tm-perf-stat-strip">
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Использование</span>
                <span className="tm-mono tm-perf-stat-v">{telemetry.cpuPct}%</span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Частота</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.cpuFreqGhz ? `${telemetry.cpuFreqGhz.toFixed(2)} ГГц` : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Температура пакета</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatTempHonest(telemetry.cpuTempC ?? telemetry.sensors?.cpuTempC)}
                  {(telemetry.cpuTempC ?? telemetry.sensors?.cpuTempC) == null && (
                    <button
                      type="button"
                      className="tm-inline-link"
                      onClick={jumpToSensors}
                    >
                      Источник
                    </button>
                  )}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Ядра / Потоки</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.cpuPhysicalCores ?? telemetry.cpuCores} / {telemetry.cpuCores}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Процессы</span>
                <span className="tm-mono tm-perf-stat-v">{telemetry.totalProcessCount}</span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Потоки ОС</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.totalThreadCount ? telemetry.totalThreadCount.toLocaleString('ru-RU').replace(/\u00A0/g, ' ') : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Дескрипторы</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.totalHandleCount ? telemetry.totalHandleCount.toLocaleString('ru-RU').replace(/\u00A0/g, ' ') : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Аптайм</span>
                <span className="tm-mono tm-perf-stat-v">{formatUptimeRu(telemetry.uptimeSecs)}</span>
              </div>
            </div>

            {perCore.length > 0 && (
              <div className="tm-perf-core-block">
                <div className="tm-card-head">
                  <span className="tm-perf-subhead">
                    Логические процессоры ({perCore.length})
                  </span>
                  <span className="tm-card-sub">Тепловая карта загрузки по ядрам</span>
                </div>
                <div className="tm-core-grid" data-testid="cpu-core-grid">
                  {perCore.map((pct, idx) => {
                    const clamped = Math.max(0, Math.min(100, pct));
                    const heatAlpha = (0.08 + (clamped / 100) * 0.42).toFixed(2);
                    const coreTemp = coreTemps[idx];
                    return (
                      <div
                        key={`core-${idx}`}
                        className={`tm-core-cell${clamped >= 80 ? ' is-hot' : ''}`}
                        title={`Ядро ${idx}: ${clamped.toFixed(1)}%${coreTemp ? ` · ${Math.round(coreTemp)}°C` : ''}`}
                      >
                        <div
                          className="tm-core-fill"
                          style={{
                            transform: `scaleX(${(clamped / 100).toFixed(3)})`,
                            opacity: heatAlpha,
                          }}
                          aria-hidden="true"
                        />
                        <span className="tm-core-id tm-mono">Я{idx}</span>
                        <span className="tm-core-val tm-mono">{Math.round(clamped)}%</span>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </section>
        )}

        {subsystem === 'ram' && telemetry && (
          <section className="tm-card tm-perf-detail-card" aria-label="Детали ОЗУ">
            <div className="tm-ram-comp-bar" aria-hidden="true">
              <div
                className="tm-ram-seg is-cached"
                style={{
                  transform: `scaleX(${Math.min(1, ramUsedRatio + ramCachedRatio).toFixed(3)})`,
                }}
              />
              <div
                className="tm-ram-seg is-used"
                style={{ transform: `scaleX(${ramUsedRatio.toFixed(3)})` }}
              />
            </div>
            <div className="tm-perf-stat-strip is-cols-3">
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Используется</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.ramUsedGb.toFixed(1)} ГБ ({telemetry.ramPct}%)
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Доступно</span>
                <span className="tm-mono tm-perf-stat-v">
                  {(
                    telemetry.ramAvailableGb ??
                    Math.max(0, telemetry.ramTotalGb - telemetry.ramUsedGb)
                  ).toFixed(1)}{' '}
                  ГБ
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Кэш системы</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof telemetry.ramCachedGb === 'number' && telemetry.ramCachedGb > 0
                    ? `${telemetry.ramCachedGb.toFixed(1)} ГБ`
                    : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Выделено (Commit)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof telemetry.ramCommitUsedGb === 'number' &&
                  typeof telemetry.ramCommitLimitGb === 'number' &&
                  telemetry.ramCommitLimitGb > 0
                    ? `${telemetry.ramCommitUsedGb.toFixed(1)} / ${telemetry.ramCommitLimitGb.toFixed(1)} ГБ`
                    : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Выгружаемый пул</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof telemetry.ramPagedPoolGb === 'number' && telemetry.ramPagedPoolGb > 0
                    ? `${telemetry.ramPagedPoolGb.toFixed(2)} ГБ`
                    : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Невыгружаемый пул</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof telemetry.ramNonPagedPoolGb === 'number' && telemetry.ramNonPagedPoolGb > 0
                    ? `${telemetry.ramNonPagedPoolGb.toFixed(2)} ГБ`
                    : '—'}
                </span>
              </div>
            </div>
          </section>
        )}

        {subsystem === 'gpu' && telemetry && (
          <section className="tm-card tm-perf-detail-card" aria-label="Детали ГП">
            <div className="tm-perf-stat-strip">
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Загрузка 3D</span>
                <span className="tm-mono tm-perf-stat-v">
                  {activeGpu
                    ? `${activeGpu.utilizationPct}%`
                    : telemetry.gpuAvailable
                      ? `${telemetry.gpuPct}%`
                      : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Видеопамять (VRAM)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {activeGpu && activeGpu.vramTotalGb > 0
                    ? `${activeGpu.vramUsedGb.toFixed(1)} / ${formatGbCapacity(activeGpu.vramTotalGb)} ГБ (${activeGpu.vramPct}%)`
                    : telemetry.vramTotalGb > 0
                      ? `${telemetry.vramUsedGb.toFixed(1)} / ${formatGbCapacity(telemetry.vramTotalGb)} ГБ`
                      : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Общая память ГП</span>
                <span className="tm-mono tm-perf-stat-v">
                  {activeGpu && activeGpu.sharedVramTotalGb > 0
                    ? `${activeGpu.sharedVramUsedGb.toFixed(1)} / ${Math.round(activeGpu.sharedVramTotalGb)} ГБ`
                    : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Температура</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatTempHonest(activeGpu ? activeGpu.tempC : telemetry.gpuTempC)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Питание</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatWattsRu(activeGpu?.powerW)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Частота ядра</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatClockMhzRu(activeGpu?.clockMhz)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Кодирование (Encode)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof activeGpu?.encodePct === 'number' ? `${activeGpu.encodePct}%` : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Декодирование (Decode)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {typeof activeGpu?.decodePct === 'number' ? `${activeGpu.decodePct}%` : '—'}
                </span>
              </div>
            </div>
          </section>
        )}

        {subsystem === 'disk' && telemetry && (
          <section className="tm-card tm-perf-detail-card" aria-label="Детали дисков">
            <div className="tm-perf-disk-list">
              {disks.length === 0 ? (
                <span className="tm-card-sub">Тома хранения не обнаружены</span>
              ) : (
                disks.map((d) => {
                  const readLabel = formatDiskThroughput(d.readBytesPerSec ?? 0, 0);
                  const writeLabel = formatDiskThroughput(0, d.writeBytesPerSec ?? 0);
                  const tempStr = elevatedReady ? formatTempHonest(d.tempC) : '—';
                  const isFocused = activeDiskMount === d.mount;
                  return (
                    <div
                      key={d.mount}
                      className={`tm-perf-disk-item${isFocused ? ' is-selected' : ''}`}
                    >
                      <div className="tm-perf-disk-head">
                        <div className="tm-perf-disk-title-wrap">
                          <span className="tm-perf-disk-mount tm-mono">{d.mount}</span>
                          <span className="tm-perf-disk-name">
                            {d.name !== d.mount ? d.name : 'Локальный диск'}
                          </span>
                          {d.kind && <span className="tm-badge is-neutral">{d.kind}</span>}
                        </div>
                        <span className="tm-mono tm-card-sub">
                          Свободно {Math.round(d.freeGb)} / {Math.round(d.totalGb)} ГБ ({d.usedPct}%)
                        </span>
                      </div>

                      <div className="tm-bar-track">
                        <div
                          className="tm-bar-fill"
                          style={{ transform: `scaleX(${Math.min(1, d.usedPct / 100)})` }}
                        />
                      </div>

                      <div className="tm-perf-disk-metrics tm-mono">
                        <span>Чтение: {readLabel}</span>
                        <span>Запись: {writeLabel}</span>
                        <span>
                          Активность:{' '}
                          {typeof d.activePct === 'number' ? `${Math.round(d.activePct)}%` : '—'}
                        </span>
                        <span>
                          Темп.: {tempStr}
                          {!elevatedReady && (
                            <button
                              type="button"
                              className="tm-inline-link"
                              onClick={onOpenHelperPanel}
                            >
                              Помощник
                            </button>
                          )}
                        </span>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </section>
        )}

        {subsystem === 'net' && telemetry && (
          <section className="tm-card tm-perf-detail-card" aria-label="Детали сети">
            <div className="tm-perf-stat-strip is-cols-3">
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Приём (RX)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatNetworkSpeedRu(telemetry.network.rxBytesPerSec, 0, telemetry.network.online)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Отдача (TX)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatNetworkSpeedRu(0, telemetry.network.txBytesPerSec, telemetry.network.online)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Скорость линка</span>
                <span className="tm-mono tm-perf-stat-v">
                  {formatLinkSpeedRu(telemetry.network.linkSpeedBps)}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Локальный IP</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.network.localIp || '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Задержка (Ping)</span>
                <span className="tm-mono tm-perf-stat-v">
                  {telemetry.network.pingMs ? `${telemetry.network.pingMs} мс` : '—'}
                </span>
              </div>
              <div className="tm-perf-stat">
                <span className="tm-perf-stat-k">Тип подключения</span>
                <span className="tm-perf-stat-v">
                  {telemetry.network.kind === 'wifi'
                    ? 'Wi-Fi'
                    : telemetry.network.kind === 'ethernet'
                      ? 'Ethernet'
                      : 'Офлайн'}
                </span>
              </div>
            </div>

            <div className="tm-net-session-row">
              <div className="tm-net-session-metrics">
                <div className="tm-net-session-head">
                  <span className="tm-perf-subhead">Трафик за сессию PrismBar</span>
                  <span className="tm-mono tm-card-sub">
                    с {formatSessionStartTimeRu(telemetry.network.sessionStartedAtMs)}
                  </span>
                </div>
                <div className="tm-net-session-vals tm-mono" data-testid="net-session-traffic">
                  <span>Принято: {formatBytesTotalRu(telemetry.network.sessionRxBytes ?? 0)}</span>
                  <span>Отправлено: {formatBytesTotalRu(telemetry.network.sessionTxBytes ?? 0)}</span>
                  <span>
                    Всего:{' '}
                    {formatBytesTotalRu(
                      (telemetry.network.sessionRxBytes ?? 0) +
                        (telemetry.network.sessionTxBytes ?? 0),
                    )}
                  </span>
                </div>
              </div>
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                onClick={onResetNetworkSession}
                data-testid="btn-reset-net-session"
              >
                Сбросить счётчик
              </button>
            </div>
          </section>
        )}

        {/* BOTTOM SPLIT: CLICKABLE TOP-3 CONSUMERS & 3-TIER SENSOR LAYER */}
        <div className="tm-split">
          <section className="tm-card" aria-label="Топ-3 потребителя">
            <div className="tm-card-head">
              <span className="tm-card-title">Топ-3 потребителя · {subsystemTitleRu}</span>
              <span className="tm-card-sub">Клик перейдёт к процессу</span>
            </div>

            {topConsumers.length === 0 ? (
              <div className="tm-perf-empty-muted">
                {subsystem === 'net' && !elevatedReady
                  ? 'Сетевые счётчики по процессам требуют Привилегированный помощник'
                  : 'Нет активных потребителей'}
              </div>
            ) : (
              <div className="tm-consumer-list" data-testid="top-consumers-list">
                {topConsumers.map((item) => (
                  <button
                    key={`consumer-${subsystem}-${item.pid}-${item.name}`}
                    type="button"
                    className="tm-consumer-btn"
                    onClick={() => onFocusProcess(item.pid)}
                  >
                    <span className="tm-consumer-left">
                      <span className="tm-consumer-name">{item.name}</span>
                      {item.count > 1 && (
                        <span className="tm-proc-count-badge">{item.count}</span>
                      )}
                    </span>
                    <span className="tm-consumer-right tm-mono">
                      <span className="tm-consumer-primary">{item.metricLabel}</span>
                      <span className="tm-consumer-secondary">{item.secondaryLabel}</span>
                    </span>
                  </button>
                ))}
              </div>
            )}
          </section>

          <section
            ref={sensorCardRef}
            className={`tm-card tm-sensor-card${sensorHighlight ? ' is-highlighted' : ''}`}
            aria-label="Слой датчиков"
            data-testid="sensor-layer-card"
          >
            <div className="tm-card-head">
              <div className="tm-sensor-head-left">
                <span className="tm-card-title">Слой датчиков</span>
                <span className={`tm-badge is-${sensorSummary.badgeTone}`}>
                  {sensorSummary.badgeLabel}
                </span>
              </div>

              <SegmentedControl
                compact
                options={SENSOR_TIER_OPTIONS}
                value={normalizeSensorTierMode(sensorTierSetting)}
                disabled={sensorBusy}
                onChange={(nextTier) => {
                  const t3 = telemetry?.sensors?.tier3Status;
                  if (nextTier === 'tier3' && !(t3?.active && t3?.moduleLoaded)) {
                    onOpenTier3Modal();
                  } else {
                    onSelectSensorTier(nextTier);
                  }
                }}
                ariaLabel="Уровень слоя датчиков"
              />
            </div>

            <div className="tm-sensor-grid tm-sensor-grid-4">
              <div className="tm-sensor-cell">
                <span className="tm-tel-label">ГП Ядро (NVML)</span>
                <span className="tm-tel-val">
                  {primaryGpu || telemetry?.gpuAvailable
                    ? formatTempHonest(primaryGpu ? primaryGpu.tempC : telemetry?.gpuTempC)
                    : '—'}
                </span>
              </div>

              <div className="tm-sensor-cell">
                <span className="tm-tel-label">
                  {nvmeTemps.length > 1
                    ? `NVMe (${nvmeTemps.length})`
                    : nvmeTemps.length === 1
                      ? `NVMe #${nvmeTemps[0].driveIndex}`
                      : 'NVMe'}
                </span>
                <span className="tm-tel-val">
                  {elevatedReady
                    ? formatTempHonest(nvmeTemps[0]?.tempC ?? telemetry?.nvmeTempC)
                    : '—'}
                </span>
                {elevatedReady && nvmeTemps.length > 1 && (
                  <span className="tm-sensor-sub tm-mono">
                    {nvmeTemps
                      .slice(0, 3)
                      .map((n) => `#${n.driveIndex}: ${Math.round(n.tempC)}°C`)
                      .join(' · ')}
                  </span>
                )}
                {!elevatedReady && (
                  <button
                    type="button"
                    className="tm-inline-link tm-sensor-link"
                    onClick={onOpenHelperPanel}
                  >
                    Нужен помощник
                  </button>
                )}
              </div>

              <div className="tm-sensor-cell">
                <span className="tm-tel-label">
                  ЦП Пакет
                  {telemetry?.sensors?.cpuTempC != null &&
                  telemetry.sensors.cpuTempSource !== 'unavailable'
                    ? ` (${telemetry.sensors.cpuTempSource})`
                    : ''}
                </span>
                <span className="tm-tel-val">
                  {formatTempHonest(telemetry?.cpuTempC ?? telemetry?.sensors?.cpuTempC)}
                </span>
                {sensorSummary.showCpuSourceLink && (
                  <button
                    type="button"
                    className="tm-inline-link tm-sensor-link"
                    disabled={sensorBusy}
                    onClick={onOpenTier3Modal}
                  >
                    Подключить PawnIO
                  </button>
                )}
              </div>

              <div className="tm-sensor-cell">
                <span className="tm-tel-label">
                  Вентиляторы{fans.length > 0 ? ` (${fans.length})` : ''}
                </span>
                <span className="tm-tel-val">
                  {fans.length > 0 ? formatFanRpmRu(fans[0].rpm) : '—'}
                </span>
                {fans.length > 1 && (
                  <span className="tm-sensor-sub tm-mono">
                    {fans
                      .slice(1, 3)
                      .map((f) => `${f.name}: ${f.rpm}`)
                      .join(' · ')}
                  </span>
                )}
              </div>
            </div>

            <div className="tm-sensor-footer">
              <span className="tm-card-sub">{sensorSummary.statusNote}</span>
              <div className="tm-sensor-actions">
                {sensorSummary.showRebootRequired && (
                  <span className="tm-badge is-warn">Требуется перезагрузка Windows</span>
                )}
                {sensorSummary.showUninstallPawnIo && (
                  <button
                    type="button"
                    className="tm-btn tm-btn-danger tm-btn-xs"
                    disabled={sensorBusy}
                    onClick={onUninstallTier3}
                    data-testid="btn-uninstall-pawnio"
                  >
                    {sensorBusy ? 'Удаление…' : 'Удалить модуль PawnIO'}
                  </button>
                )}
              </div>
            </div>
          </section>
        </div>
      </div>

      <Tier3OptInModal
        open={tier3ModalOpen}
        elevatedReady={elevatedReady}
        busy={sensorBusy}
        errorMessage={tier3Error}
        onCancel={onCloseTier3Modal}
        onConfirmInstall={onConfirmInstallTier3}
      />
    </div>
  );
};
