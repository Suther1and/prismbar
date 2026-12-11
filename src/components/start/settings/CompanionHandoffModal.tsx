import React, { useEffect, useState } from 'react';
import type { CompanionStatus, HandoffOptions, ToolId } from '../../../lib/toolsIpc';
import {
  buildHandoffStats,
  hasImportablePreviewData,
  hasStandaloneAutostart,
  hasStandaloneRunning,
} from '../../../lib/toolsSettingsLogic';
import { useAnimatedPresence, useRetainedValue } from '../../../lib/useAnimatedPresence';
import { CheckIcon, CloseWindowIcon } from '../../Icons';

export interface CompanionHandoffModalProps {
  open: boolean;
  tool: ToolId | null;
  status: CompanionStatus | null;
  busy?: boolean;
  error?: string | null;
  onConfirm: (opts: HandoffOptions) => void | Promise<void>;
  onCancel: () => void;
}

export const CompanionHandoffModal: React.FC<CompanionHandoffModalProps> = ({
  open,
  tool,
  status,
  busy = false,
  error = null,
  onConfirm,
  onCancel,
}) => {
  const { mounted, phase } = useAnimatedPresence(open, 115);
  const retainedTool = useRetainedValue(tool, mounted);
  const retainedStatus = useRetainedValue(status, mounted);

  const [importData, setImportData] = useState(true);
  const [importHistory, setImportHistory] = useState(true);
  const [stopRunning, setStopRunning] = useState(true);
  const [disableAutostart, setDisableAutostart] = useState(true);

  useEffect(() => {
    if (!open || !status || !tool) return;
    const canImportSettings = Boolean(status.dataFound || hasImportablePreviewData(status.preview));
    const canImportHistory = tool === 'screenshots' && status.preview.historyItems > 0;
    const isRunning = hasStandaloneRunning(status);
    const hasAuto = hasStandaloneAutostart(status);

    setImportData(canImportSettings);
    setImportHistory(canImportHistory);
    setStopRunning(isRunning);
    setDisableAutostart(hasAuto);
  }, [open, tool, status]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (!busy) {
          onCancel();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [open, busy, onCancel]);

  if (!mounted || !retainedTool || !retainedStatus) return null;

  const isScreenshots = retainedTool === 'screenshots';
  const appName = isScreenshots ? 'Screenshotter' : 'WinDropper';
  const toolTitle = isScreenshots ? 'Скриншоты' : 'Привязка окон';
  const stats = buildHandoffStats(retainedTool, retainedStatus);

  const isRunning = hasStandaloneRunning(retainedStatus);
  const activeAutostartCount = retainedStatus.autostart.filter((a) => a.enabled).length;
  const hasAuto = activeAutostartCount > 0;
  const canImportSettings = Boolean(
    retainedStatus.dataFound || hasImportablePreviewData(retainedStatus.preview),
  );
  const canImportHistory = isScreenshots && retainedStatus.preview.historyItems > 0;

  const handleSubmit = () => {
    if (busy) return;
    void onConfirm({
      importData: canImportSettings && importData,
      importHistory: canImportHistory && importHistory,
      stopRunning: isRunning && stopRunning,
      disableAutostart: hasAuto && disableAutostart,
    });
  };

  return (
    <div
      className="tools-modal-backdrop"
      data-phase={phase}
      onClick={() => {
        if (!busy) onCancel();
      }}
    >
      <div
        className="tools-modal-box"
        data-phase={phase}
        role="dialog"
        aria-modal="true"
        aria-labelledby="tools-handoff-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="tools-modal-head">
          <div>
            <h3 id="tools-handoff-title" className="tools-modal-title">
              Перенос из {appName}
            </h3>
            <p className="tools-modal-sub">
              Найдена отдельная версия для модуля «{toolTitle}».
            </p>
          </div>
          <button
            type="button"
            className="hdr-btn"
            aria-label="Закрыть окно переноса"
            disabled={busy}
            onClick={onCancel}
          >
            <CloseWindowIcon className="ic14" />
          </button>
        </div>

        <div className="tools-modal-stats">
          {stats.map((item) => (
            <div key={item.id} className="tools-modal-stat">
              <span className="tools-modal-stat-lbl">{item.label}</span>
              <span className="tools-modal-stat-val" title={item.value}>
                {item.value}
              </span>
            </div>
          ))}
        </div>

        {(isRunning || hasAuto) && (
          <div className="tools-modal-badges">
            {isRunning && (
              <span className="tools-modal-badge is-warn">
                Запущено процессов: {retainedStatus.runningPids.length}
              </span>
            )}
            {hasAuto && (
              <span className="tools-modal-badge">
                Записей автозапуска: {activeAutostartCount}
              </span>
            )}
          </div>
        )}

        <div className="tools-check-list">
          <label
            className={`tools-check-row${importData && canImportSettings ? ' is-checked' : ''}${
              !canImportSettings ? ' is-disabled' : ''
            }`}
          >
            <input
              type="checkbox"
              className="tools-check-native"
              checked={canImportSettings && importData}
              disabled={busy || !canImportSettings}
              onChange={(e) => setImportData(e.target.checked)}
            />
            <span className="tools-check-box" aria-hidden="true">
              {canImportSettings && importData && <CheckIcon size={11} />}
            </span>
            <span className="tools-check-label">Импортировать настройки</span>
          </label>

          {isScreenshots && (
            <label
              className={`tools-check-row${
                importHistory && canImportHistory ? ' is-checked' : ''
              }${!canImportHistory ? ' is-disabled' : ''}`}
            >
              <input
                type="checkbox"
                className="tools-check-native"
                checked={canImportHistory && importHistory}
                disabled={busy || !canImportHistory}
                onChange={(e) => setImportHistory(e.target.checked)}
              />
              <span className="tools-check-box" aria-hidden="true">
                {canImportHistory && importHistory && <CheckIcon size={11} />}
              </span>
              <span className="tools-check-label">
                Импортировать историю ({retainedStatus.preview.historyItems})
              </span>
            </label>
          )}

          <label
            className={`tools-check-row${stopRunning && isRunning ? ' is-checked' : ''}${
              !isRunning ? ' is-disabled' : ''
            }`}
          >
            <input
              type="checkbox"
              className="tools-check-native"
              checked={isRunning && stopRunning}
              disabled={busy || !isRunning}
              onChange={(e) => setStopRunning(e.target.checked)}
            />
            <span className="tools-check-box" aria-hidden="true">
              {isRunning && stopRunning && <CheckIcon size={11} />}
            </span>
            <span className="tools-check-label">Остановить старую версию</span>
          </label>

          <label
            className={`tools-check-row${disableAutostart && hasAuto ? ' is-checked' : ''}${
              !hasAuto ? ' is-disabled' : ''
            }`}
          >
            <input
              type="checkbox"
              className="tools-check-native"
              checked={hasAuto && disableAutostart}
              disabled={busy || !hasAuto}
              onChange={(e) => setDisableAutostart(e.target.checked)}
            />
            <span className="tools-check-box" aria-hidden="true">
              {hasAuto && disableAutostart && <CheckIcon size={11} />}
            </span>
            <span className="tools-check-label">Отключить автозапуск старой версии</span>
          </label>
        </div>

        {error && (
          <div className="tools-inline-error" role="alert">
            {error}
          </div>
        )}

        <div className="tools-modal-foot">
          <button
            type="button"
            className="tools-btn is-subtle"
            disabled={busy}
            onClick={onCancel}
          >
            Отмена
          </button>
          <button
            type="button"
            className="tools-btn is-accent"
            disabled={busy}
            onClick={handleSubmit}
          >
            {busy ? 'Перенос…' : 'Включить и перенести'}
          </button>
        </div>
      </div>
    </div>
  );
};
