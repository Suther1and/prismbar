import React, { useEffect, useState } from 'react';
import { formatFileDate, formatFileSize } from '../../lib/fileExplorerLogic';
import { formatTransferEta, formatTransferSpeed } from '../../lib/explorerFileOpsLogic';
import type { TransferConflictAction, TransferProgressEvent } from '../../lib/ipc';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { CloseWindowIcon, PauseIcon, PlaySmallIcon } from '../Icons';

export interface TransferProgressCardProps {
  transfer: TransferProgressEvent;
  phase?: PresencePhase;
  onTogglePause: (jobId: string, paused: boolean) => void;
  onCancel: (jobId: string) => void;
  onResolveConflict: (
    jobId: string,
    action: TransferConflictAction,
    applyToAll: boolean,
  ) => void;
  onDismiss: () => void;
}

export const TransferProgressCard: React.FC<TransferProgressCardProps> = ({
  transfer,
  phase = 'open',
  onTogglePause,
  onCancel,
  onResolveConflict,
  onDismiss,
}) => {
  const [applyToAll, setApplyToAll] = useState(false);

  // Reset per-job checkbox when switching to a new transfer job
  useEffect(() => {
    setApplyToAll(false);
  }, [transfer.jobId]);

  const ratio =
    transfer.totalBytes > 0
      ? Math.min(1, Math.max(0, transfer.transferredBytes / transfer.totalBytes))
      : transfer.totalItems > 0
        ? Math.min(1, Math.max(0, transfer.completedItems / transfer.totalItems))
        : 0;
  const pct = Math.round(ratio * 100);
  const isPaused = transfer.status === 'paused';
  const isConflict = transfer.status === 'conflict' && transfer.conflict !== null;
  const isTerminal =
    transfer.status === 'completed' ||
    transfer.status === 'canceled' ||
    transfer.status === 'error';
  const isClosing = phase === 'closing' || phase === 'hidden';

  const title = (() => {
    if (isConflict) return 'Конфликт имён';
    if (isPaused) {
      if (transfer.operation === 'zip') return 'Сжатие на паузе';
      if (transfer.operation === 'unzip') return 'Распаковка на паузе';
      return 'Перенос на паузе';
    }
    if (transfer.status === 'completed') {
      if (transfer.operation === 'zip') return 'Сжатие завершено';
      if (transfer.operation === 'unzip') return 'Распаковка завершена';
      return transfer.operation === 'move' ? 'Перемещение завершено' : 'Копирование завершено';
    }
    if (transfer.status === 'canceled') return 'Операция отменена';
    if (transfer.status === 'error') {
      if (transfer.operation === 'zip') return 'Ошибка сжатия';
      if (transfer.operation === 'unzip') return 'Ошибка распаковки';
      return 'Ошибка переноса';
    }
    if (transfer.operation === 'zip') return 'Сжатие в ZIP…';
    if (transfer.operation === 'unzip') return 'Распаковка ZIP…';
    return transfer.operation === 'move' ? 'Перемещение…' : 'Копирование…';
  })();

  return (
    <section
      className={`exp-progress-card${isConflict ? ' has-conflict' : ''}${transfer.status === 'error' ? ' is-error' : ''}`}
      data-phase={phase}
      inert={isClosing || undefined}
      role="status"
      aria-live="polite"
      aria-label="Ход переноса файлов"
      data-transfer-card="true"
      data-transfer-status={transfer.status}
    >
      <div className="exp-progress-head">
        <div className="exp-progress-head-left">
          <span className="exp-progress-title">{title}</span>
          <span className="exp-progress-count exp-mono">
            {transfer.completedItems} / {transfer.totalItems}
          </span>
        </div>

        <div className="exp-progress-actions">
          {!isTerminal && !isConflict && (
            <button
              type="button"
              className="exp-mini-icon-btn"
              title={isPaused ? 'Продолжить перенос' : 'Приостановить перенос'}
              aria-label={isPaused ? 'Продолжить' : 'Пауза'}
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onTogglePause(transfer.jobId, !isPaused);
              }}
            >
              {isPaused ? <PlaySmallIcon size={12} /> : <PauseIcon size={12} />}
            </button>
          )}
          {!isTerminal ? (
            <button
              type="button"
              className="exp-mini-icon-btn is-danger"
              title="Отменить перенос"
              aria-label="Отменить перенос"
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onCancel(transfer.jobId);
              }}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          ) : (
            <button
              type="button"
              className="exp-mini-icon-btn"
              title="Закрыть"
              aria-label="Закрыть карточку переноса"
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onDismiss();
              }}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          )}
        </div>
      </div>

      {transfer.currentItem && !isConflict && (
        <div className="exp-progress-file" title={transfer.currentItem}>
          {transfer.currentItem}
        </div>
      )}

      {transfer.error && (
        <div className="exp-progress-err" role="alert">
          {transfer.error}
        </div>
      )}

      {/* Strictly GPU transform scaleX bar — NEVER animate width/height */}
      <div className="exp-progress-track" aria-hidden="true">
        <div
          className={`exp-progress-fill${isPaused ? ' is-paused' : ''}${transfer.status === 'error' ? ' is-error' : ''}`}
          style={{ transform: `scaleX(${ratio.toFixed(4)})` }}
        />
      </div>

      <div className="exp-progress-meta exp-mono">
        <span>{pct}%</span>
        <span>
          {transfer.totalBytes > 0
            ? `${formatFileSize(transfer.transferredBytes, false)} / ${formatFileSize(transfer.totalBytes, false)}`
            : `${transfer.completedItems} из ${transfer.totalItems}`}
        </span>
        {!isTerminal && !isConflict && (
          <span>
            {isPaused
              ? 'Пауза'
              : `${formatTransferSpeed(transfer.speedBytesPerSec)} · ${formatTransferEta(transfer.etaSeconds)}`}
          </span>
        )}
      </div>

      {isConflict && transfer.conflict && (
        <div className="exp-conflict-box" data-conflict-box="true">
          <div className="exp-conflict-name" title={transfer.conflict.itemName}>
            Файл «{transfer.conflict.itemName}» уже существует в папке назначения
          </div>

          <div className="exp-conflict-compare exp-mono">
            <div className="exp-conflict-row">
              <span className="exp-conflict-k">Источник</span>
              <span className="exp-conflict-v">
                {transfer.conflict.isDir
                  ? 'Папка'
                  : formatFileSize(transfer.conflict.sourceSize, false)}
                {' · '}
                {formatFileDate(transfer.conflict.sourceModifiedMs)}
              </span>
            </div>
            <div className="exp-conflict-row">
              <span className="exp-conflict-k">Существующий</span>
              <span className="exp-conflict-v">
                {transfer.conflict.isDir
                  ? 'Папка'
                  : formatFileSize(transfer.conflict.targetSize, false)}
                {' · '}
                {formatFileDate(transfer.conflict.targetModifiedMs)}
              </span>
            </div>
          </div>

          {transfer.conflict.remainingItems > 1 && (
            <label className="exp-check-row">
              <input
                type="checkbox"
                checked={applyToAll}
                disabled={isClosing}
                onChange={(e) => {
                  if (!isClosing) setApplyToAll(e.target.checked);
                }}
              />
              <span>Применить для всех ({transfer.conflict.remainingItems})</span>
            </label>
          )}

          <div className="exp-conflict-btns">
            <button
              type="button"
              className="exp-btn-primary"
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onResolveConflict(transfer.jobId, 'replace', applyToAll);
              }}
            >
              Заменить
            </button>
            <button
              type="button"
              className="exp-btn-subtle"
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onResolveConflict(transfer.jobId, 'skip', applyToAll);
              }}
            >
              Пропустить
            </button>
            <button
              type="button"
              className="exp-btn-subtle"
              disabled={isClosing}
              onClick={() => {
                if (!isClosing) onResolveConflict(transfer.jobId, 'keep_both', applyToAll);
              }}
            >
              Сохранить оба
            </button>
          </div>
        </div>
      )}
    </section>
  );
};
