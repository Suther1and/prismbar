import React, { useMemo } from 'react';
import type { ProcessDetails, ProcessEntry, ProcessPriorityLevel } from '../../lib/ipc';
import {
  formatMemoryMbRu,
  formatPortsSummary,
  formatPriorityLabelRu,
  formatProcessDiskRu,
  formatProcessNetRu,
  formatUptimeRu,
  formatVramShortRu,
  SAFE_PROCESS_PRIORITIES,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon } from '../Icons';

export interface ProcessSparkSample {
  cpuPct: number;
  memMb: number;
  gpuPct: number;
}

export interface ProcessDetailsDrawerProps {
  open: boolean;
  entry: ProcessEntry | null;
  details: ProcessDetails | null;
  loading: boolean;
  exited: boolean;
  iconUri: string | null;
  history: readonly ProcessSparkSample[];
  groupPids: readonly number[] | null;
  onClose: () => void;
  onOpenLocation: (exePath: string) => void;
  onCopyText: (value: string, label: string) => void;
  onSetPriority: (pid: number, priority: ProcessPriorityLevel) => void;
  onSuspendResume: (pid: number, suspend: boolean) => void;
  onRestart: (pid: number) => void;
  onSoftKill: () => void;
  onKillTree: () => void;
}

function buildSparkPath(values: readonly number[], maxVal: number): { line: string; area: string } {
  const w = 120;
  const h = 30;
  const safeMax = Math.max(1, maxVal);
  const pts = values.length >= 2 ? values : [values[0] ?? 0, values[0] ?? 0];
  const step = w / Math.max(1, pts.length - 1);
  const coords = pts.map((v, idx) => {
    const clamped = Math.max(0, Math.min(safeMax, v));
    const x = idx * step;
    const y = h - 3 - (clamped / safeMax) * (h - 6);
    return `${x.toFixed(1)} ${y.toFixed(1)}`;
  });
  const line = `M ${coords.join(' L ')}`;
  const area = `${line} L ${w} ${h} L 0 ${h} Z`;
  return { line, area };
}

const SparkCard: React.FC<{
  label: string;
  value: string;
  values: readonly number[];
  maxVal: number;
  gradId: string;
}> = ({ label, value, values, maxVal, gradId }) => {
  const { line, area } = useMemo(() => buildSparkPath(values, maxVal), [values, maxVal]);
  return (
    <div className="tm-spark-card">
      <div className="tm-spark-head">
        <span className="tm-spark-label">{label}</span>
        <span className="tm-mono tm-spark-val">{value}</span>
      </div>
      <svg
        className="tm-spark-svg"
        viewBox="0 0 120 30"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="var(--accent, #d95826)" stopOpacity="0.28" />
            <stop offset="100%" stopColor="var(--accent, #d95826)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path d={area} fill={`url(#${gradId})`} />
        <path
          d={line}
          fill="none"
          stroke="var(--accent, #d95826)"
          strokeWidth="1.5"
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
};

export const ProcessDetailsDrawer: React.FC<ProcessDetailsDrawerProps> = ({
  open,
  entry,
  details,
  loading,
  exited,
  iconUri,
  history,
  groupPids,
  onClose,
  onOpenLocation,
  onCopyText,
  onSetPriority,
  onSuspendResume,
  onRestart,
  onSoftKill,
  onKillTree,
}) => {
  const effectiveDetails = details && entry && details.pid === entry.pid ? details : null;
  const pid = entry?.pid ?? effectiveDetails?.pid ?? 0;
  const name = entry?.name ?? effectiveDetails?.name ?? 'Процесс';
  const rawName = entry?.rawName ?? effectiveDetails?.rawName ?? '';
  const exePath = effectiveDetails?.exePath ?? entry?.exePath ?? null;
  const commandLine = effectiveDetails?.commandLine ?? null;
  const workingDir = effectiveDetails?.workingDir ?? null;
  const parentPid = effectiveDetails?.parentPid ?? entry?.parentPid ?? null;
  const threads = effectiveDetails?.threads || entry?.threads || 0;
  const handles = effectiveDetails?.handles || entry?.handles || 0;
  const isSuspended = effectiveDetails?.isSuspended ?? entry?.isSuspended ?? false;
  const isHung = effectiveDetails?.isHung ?? entry?.isHung ?? false;
  const isCritical = effectiveDetails?.isCritical ?? entry?.isCritical ?? false;
  const isPpl = effectiveDetails?.isPpl ?? entry?.isPpl ?? false;
  const isSelfProtected = effectiveDetails?.isSelfProtected ?? entry?.isSelfProtected ?? false;
  const ports = effectiveDetails?.ports?.length ? effectiveDetails.ports : entry?.ports ?? [];
  const priority = effectiveDetails?.priority ?? null;
  const elevated = effectiveDetails?.elevated ?? null;

  const uptimeSecs = useMemo(() => {
    if (effectiveDetails?.uptimeSecs != null) return effectiveDetails.uptimeSecs;
    if (entry && entry.startTimeSecs > 0) {
      return Math.max(0, Math.floor(Date.now() / 1000) - entry.startTimeSecs);
    }
    return null;
  }, [effectiveDetails?.uptimeSecs, entry]);

  const cpuSeries = useMemo(() => history.map((h) => h.cpuPct), [history]);
  const ramSeries = useMemo(() => history.map((h) => h.memMb), [history]);
  const gpuSeries = useMemo(() => history.map((h) => h.gpuPct), [history]);
  const ramMax = useMemo(
    () => Math.max(128, ...ramSeries.map((v) => v * 1.25)),
    [ramSeries],
  );

  const disabledLifecycle = exited || isSelfProtected || pid === 0;
  const diskBps = entry ? entry.diskReadBytesPerSec + entry.diskWriteBytesPerSec : 0;
  const vramShort = entry ? formatVramShortRu(entry.vramBytes) : '';

  return (
    <aside
      className={`tm-details-drawer${open ? ' is-open' : ''}`}
      aria-label="Панель деталей процесса"
      aria-hidden={!open}
    >
      {entry && (
        <>
          <div className="tm-drawer-head">
            <div className="tm-drawer-title-wrap">
              <span className="tm-drawer-icon" aria-hidden="true">
                {iconUri ? (
                  <img src={iconUri} alt="" className="native-ic-sm" draggable={false} />
                ) : (
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6">
                    <rect x="4" y="4" width="16" height="16" rx="3" />
                    <path d="M9 12h6" strokeLinecap="round" />
                  </svg>
                )}
              </span>
              <div className="tm-drawer-titles">
                <h2 className="tm-drawer-name" title={name}>
                  {name}
                </h2>
                <span className="tm-mono tm-drawer-sub">
                  {rawName && rawName !== name ? `${rawName} · ` : ''}PID {pid}
                  {groupPids && groupPids.length > 1 ? ` · ${groupPids.length} проц.` : ''}
                </span>
              </div>
            </div>

            <button
              type="button"
              className="tm-drawer-close"
              aria-label="Закрыть панель деталей"
              title="Закрыть (Esc)"
              onClick={onClose}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>

          {/* Status pills */}
          <div className="tm-drawer-badges">
            {exited && <span className="tm-badge is-neutral">Завершён</span>}
            {!exited && isHung && <span className="tm-badge is-danger">Не отвечает</span>}
            {!exited && isSuspended && <span className="tm-badge is-warn">Приостановлен</span>}
            {isPpl && <span className="tm-badge is-warn">PPL-защита</span>}
            {isCritical && <span className="tm-badge is-danger">Критический ОС</span>}
            {isSelfProtected && <span className="tm-badge is-info">Защищён PrismBar</span>}
            {elevated !== null && (
              <span className={`tm-badge ${elevated ? 'is-ok' : 'is-neutral'}`}>
                {elevated ? 'Администратор' : 'Обычный'}
              </span>
            )}
          </div>

          <div className="tm-drawer-scroll">
            {/* Live Sparklines (CPU / RAM / GPU) */}
            <div className="tm-spark-grid">
              <SparkCard
                label="ЦП"
                value={`${entry.cpuPct.toFixed(1)}%`}
                values={cpuSeries}
                maxVal={100}
                gradId="tmSparkCpu"
              />
              <SparkCard
                label="ОЗУ"
                value={formatMemoryMbRu(entry.memBytes)}
                values={ramSeries}
                maxVal={ramMax}
                gradId="tmSparkRam"
              />
              <SparkCard
                label="ГП"
                value={entry.usesGpu ? `${entry.gpuPct.toFixed(1)}%` : '0.0%'}
                values={gpuSeries}
                maxVal={100}
                gradId="tmSparkGpu"
              />
            </div>

            {/* Live Disk & Network readout (always visible here even when columns fold on <960px / 115%) */}
            <div className="tm-drawer-io-strip">
              <div className="tm-drawer-io-cell">
                <span className="tm-kv-k">Диск (Чт / Зап)</span>
                <span className="tm-mono tm-kv-v">{formatProcessDiskRu(diskBps)}</span>
              </div>
              <div className="tm-drawer-io-cell">
                <span className="tm-kv-k">Сеть (ETW)</span>
                <span className="tm-mono tm-kv-v">
                  {formatProcessNetRu(entry.netBytesPerSec)}
                </span>
              </div>
            </div>

            {/* Process KV Metadata */}
            <div className="tm-kv">
              {entry.windowTitle && (
                <div className="tm-kv-row">
                  <span className="tm-kv-k">Окно</span>
                  <span className="tm-kv-v tm-kv-clamp" title={entry.windowTitle}>
                    {entry.windowTitle}
                  </span>
                </div>
              )}
              <div className="tm-kv-row">
                <span className="tm-kv-k">PID / PPID</span>
                <span className="tm-kv-v">
                  {pid} / {parentPid ?? '—'}
                </span>
              </div>
              {vramShort && (
                <div className="tm-kv-row">
                  <span className="tm-kv-k">Видеопамять</span>
                  <span className="tm-kv-v">{vramShort}</span>
                </div>
              )}
              <div className="tm-kv-row">
                <span className="tm-kv-k">Аптайм</span>
                <span className="tm-kv-v">
                  {uptimeSecs !== null ? formatUptimeRu(uptimeSecs) : '—'}
                </span>
              </div>
              <div className="tm-kv-row">
                <span className="tm-kv-k">Потоки / Дескр.</span>
                <span className="tm-kv-v">
                  {threads > 0 ? threads : '—'} / {handles > 0 ? handles : '—'}
                </span>
              </div>
              <div className="tm-kv-row">
                <span className="tm-kv-k">Порты</span>
                <span className="tm-kv-v tm-kv-clamp" title={formatPortsSummary(ports)}>
                  {formatPortsSummary(ports)}
                </span>
              </div>
              <div className="tm-kv-row">
                <span className="tm-kv-k">Путь</span>
                <span className="tm-kv-v tm-kv-clamp" title={exePath ?? undefined}>
                  {exePath ?? '—'}
                </span>
              </div>
              <div className="tm-kv-row">
                <span className="tm-kv-k">Команда</span>
                <span className="tm-kv-v tm-kv-clamp" title={commandLine ?? undefined}>
                  {loading && !commandLine ? 'Загрузка…' : commandLine ?? '—'}
                </span>
              </div>
              <div className="tm-kv-row">
                <span className="tm-kv-k">Папка</span>
                <span className="tm-kv-v tm-kv-clamp" title={workingDir ?? undefined}>
                  {workingDir ?? '—'}
                </span>
              </div>
            </div>

            {/* Quick copy chips */}
            <div className="tm-drawer-copy-row">
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                onClick={() => onCopyText(String(pid), 'PID скопирован')}
              >
                Копировать PID
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                disabled={!exePath}
                onClick={() => exePath && onCopyText(exePath, 'Путь файла скопирован')}
              >
                Копировать путь
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                disabled={!commandLine}
                onClick={() =>
                  commandLine && onCopyText(commandLine, 'Командная строка скопирована')
                }
              >
                Команда
              </button>
            </div>

            {/* Strictly 5 safe priority levels (no Realtime) */}
            <div className="tm-drawer-prio">
              <div className="tm-kv-row">
                <span className="tm-kv-k">Приоритет процесса</span>
                <span className="tm-mono tm-kv-v">{formatPriorityLabelRu(priority)}</span>
              </div>
              <div className="tm-prio-grid" role="group" aria-label="Установить приоритет">
                {SAFE_PROCESS_PRIORITIES.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className={`tm-prio-btn${priority === p.id ? ' is-active' : ''}`}
                    title={p.label}
                    disabled={disabledLifecycle}
                    onClick={() => onSetPriority(pid, p.id)}
                  >
                    {p.shortLabel}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Action Footer */}
          <div className="tm-drawer-footer">
            <button
              type="button"
              className="tm-btn"
              style={{ width: '100%' }}
              disabled={!exePath}
              onClick={() => exePath && onOpenLocation(exePath)}
            >
              Открыть расположение файла
            </button>

            <div className="tm-drawer-btn-pair">
              <button
                type="button"
                className="tm-btn"
                disabled={disabledLifecycle}
                onClick={() => onSuspendResume(pid, !isSuspended)}
              >
                {isSuspended ? 'Возобновить' : 'Приостановить'}
              </button>
              <button
                type="button"
                className="tm-btn"
                disabled={disabledLifecycle || isCritical || !exePath}
                onClick={() => onRestart(pid)}
              >
                Перезапустить
              </button>
            </div>

            <div className="tm-drawer-btn-pair">
              <button
                type="button"
                className="tm-btn tm-btn-danger"
                disabled={disabledLifecycle}
                onClick={onSoftKill}
              >
                Снять задачу
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-danger"
                disabled={disabledLifecycle}
                onClick={onKillTree}
              >
                {groupPids && groupPids.length > 1
                  ? `Снять группу (${groupPids.length})`
                  : 'Снять дерево'}
              </button>
            </div>
          </div>
        </>
      )}
    </aside>
  );
};
