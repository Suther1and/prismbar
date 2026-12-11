import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { AppWindowGroup } from '../../../lib/ipc';
import type {
  CompanionStatus,
  WindowSnapSettings,
  WindowSnapSettingsPatch,
  WindowSnapStatus,
} from '../../../lib/toolsIpc';
import {
  buildExclusionCandidates,
  clampSnapGapPx,
  formatPresetDimensions,
  hasStandaloneRunning,
  resolveWindowSnapStatusPill,
  SNAP_GAP_MAX_PX,
  SNAP_GAP_MIN_PX,
  sortExclusions,
  sortSnapPresets,
} from '../../../lib/toolsSettingsLogic';
import {
  PlusIcon,
  RefreshIcon,
  RestoreWindowsIcon,
  SnapLeftIcon,
  TrashIcon,
  XIcon10,
} from '../../Icons';
import { ObsidianSlider } from '../../ObsidianSlider';

export interface WindowSnapSectionProps {
  settings: WindowSnapSettings;
  status: WindowSnapStatus | null;
  companion: CompanionStatus | null;
  openWindows: AppWindowGroup[];
  busyKey: string | null;
  highlighted?: boolean;
  onToggleEnabled: (nextEnabled: boolean) => void | Promise<void>;
  onPatch: (patch: WindowSnapSettingsPatch, key?: string) => void | boolean | Promise<void | boolean>;
  onDeletePreset: (key: string) => void | Promise<void>;
  onSetExclusion: (
    key: string,
    displayName: string,
    excluded: boolean,
  ) => void | Promise<void>;
  onRefreshOpenWindows: () => void | Promise<void>;
  onSaveLastWindow: () => void | Promise<void>;
  onCenterLastWindow: () => void | Promise<void>;
  onUndoLast: () => void | Promise<void>;
  onResetLearned: () => void | Promise<void>;
  onReconnectHelper: () => void | Promise<void>;
  onOpenHandoff: () => void;
  onRevertHandoff: () => void | Promise<void>;
}

const GAP_DETENTS: number[] = [0, 8, 16, 24, 40];

export const WindowSnapSection: React.FC<WindowSnapSectionProps> = ({
  settings,
  status,
  companion,
  openWindows,
  busyKey,
  highlighted = false,
  onToggleEnabled,
  onPatch,
  onDeletePreset,
  onSetExclusion,
  onRefreshOpenWindows,
  onSaveLastWindow,
  onCenterLastWindow,
  onUndoLast,
  onResetLearned,
  onReconnectHelper,
  onOpenHandoff,
  onRevertHandoff,
}) => {
  const [draftGapPx, setDraftGapPx] = useState<number>(() => clampSnapGapPx(settings.gapPx));
  const [draggingGap, setDraggingGap] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const settingsGapRef = useRef<number>(clampSnapGapPx(settings.gapPx));
  const draggingGapRef = useRef<boolean>(false);
  const gapCommitSeqRef = useRef<number>(0);

  settingsGapRef.current = clampSnapGapPx(settings.gapPx);

  useEffect(() => {
    if (!draggingGap) {
      setDraftGapPx(clampSnapGapPx(settings.gapPx));
    }
  }, [settings.gapPx, draggingGap]);

  const effectiveCompanion = companion ?? status?.standalone ?? null;
  const effectiveStatus = useMemo<WindowSnapStatus | null>(() => {
    if (!status) return null;
    if (!companion) return status;
    return { ...status, standalone: companion };
  }, [status, companion]);

  const statusPill = useMemo(
    () => resolveWindowSnapStatusPill(effectiveStatus, settings),
    [effectiveStatus, settings],
  );

  const standaloneRunning = hasStandaloneRunning(effectiveCompanion);
  const presets = useMemo(() => sortSnapPresets(settings.presets), [settings.presets]);
  const exclusions = useMemo(() => sortExclusions(settings.exclusions), [settings.exclusions]);
  const exclusionCandidates = useMemo(
    () => buildExclusionCandidates(openWindows, settings.exclusions),
    [openWindows, settings.exclusions],
  );
  const learnedCount = Object.keys(settings.learned ?? {}).length;
  const lastWindow = status?.lastWindow ?? null;
  const canUndo = Boolean(status?.canUndo);
  const helperUnavailable = Boolean(
    settings.enabled && settings.elevatedWindows && status && !status.helperReady,
  );
  const migratedFromStandalone = Boolean(settings.migratedFromStandalone);

  const handleTogglePicker = () => {
    const next = !pickerOpen;
    setPickerOpen(next);
    if (next) {
      void onRefreshOpenWindows();
    }
  };

  return (
    <section
      className={`tools-card${settings.enabled ? ' is-enabled' : ''}${
        highlighted ? ' is-highlighted' : ''
      }`}
      data-tool-section="window_snap"
      aria-label="Привязка окон"
    >
      <div className="tools-card-head">
        <div className="tools-card-identity">
          <span className="tools-card-icon" aria-hidden="true">
            <SnapLeftIcon className="ic16" />
          </span>
          <div className="tools-card-title-wrap">
            <h3 className="tools-card-title">Привязка окон</h3>
            <span className={`tools-status-pill is-${statusPill.tone}`}>{statusPill.label}</span>
          </div>
        </div>

        <div className="tools-card-head-actions">
          {statusPill.needsHelper && (
            <button
              type="button"
              className="tools-btn is-sm is-warn"
              disabled={busyKey === 'snap:reconnectHelper'}
              onClick={() => void onReconnectHelper()}
            >
              <RefreshIcon className="ic12" />
              <span>Переподключить</span>
            </button>
          )}
          <button
            type="button"
            role="switch"
            aria-checked={settings.enabled}
            aria-label="Включить привязку окон"
            disabled={busyKey === 'snap:enabled'}
            className={`glass-switch ${settings.enabled ? 'on' : ''}`}
            onClick={() => void onToggleEnabled(!settings.enabled)}
          >
            <span className="glass-switch-thumb" />
          </button>
        </div>
      </div>

      {standaloneRunning && (
        <div className="tools-banner is-warn" role="status">
          <div className="tools-banner-meta">
            <span className="tools-banner-title">Запущен отдельный WinDropper</span>
            <span className="tools-banner-sub">
              {settings.enabled
                ? 'Встроенная привязка на паузе до остановки старой версии'
                : 'Обнаружена активная копия WinDropper'}
            </span>
          </div>
          <button
            type="button"
            className="tools-btn is-sm is-warn"
            disabled={busyKey === 'handoff:window_snap'}
            onClick={onOpenHandoff}
          >
            Перенести и остановить
          </button>
        </div>
      )}

      {status?.error && (
        <div className="tools-banner is-error" role="alert">
          <span>{status.error}</span>
        </div>
      )}

      <div className="tools-section-body">
        <div className="tools-toggle-list">
          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Запоминать размеры</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.rememberSizes}
              aria-label="Запоминать размеры"
              disabled={busyKey === 'snap:rememberSizes'}
              className={`glass-switch ${settings.rememberSizes ? 'on' : ''}`}
              onClick={() =>
                void onPatch({ rememberSizes: !settings.rememberSizes }, 'snap:rememberSizes')
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Магнит к центру</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.centerMagnet}
              aria-label="Магнит к центру"
              disabled={busyKey === 'snap:centerMagnet'}
              className={`glass-switch ${settings.centerMagnet ? 'on' : ''}`}
              onClick={() =>
                void onPatch({ centerMagnet: !settings.centerMagnet }, 'snap:centerMagnet')
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <div className="tools-toggle-meta">
              <span className="tools-toggle-title">Окна администратора</span>
              {helperUnavailable && (
                <span className="tools-status-pill is-warn">Нужен помощник</span>
              )}
            </div>
            <div className="tools-row-controls">
              {helperUnavailable && !statusPill.needsHelper && (
                <button
                  type="button"
                  className="tools-btn is-sm is-warn"
                  disabled={busyKey === 'snap:reconnectHelper'}
                  onClick={() => void onReconnectHelper()}
                >
                  Переподключить
                </button>
              )}
              <button
                type="button"
                role="switch"
                aria-checked={settings.elevatedWindows}
                aria-label="Окна администратора"
                disabled={busyKey === 'snap:elevatedWindows'}
                className={`glass-switch ${settings.elevatedWindows ? 'on' : ''}`}
                onClick={() =>
                  void onPatch(
                    { elevatedWindows: !settings.elevatedWindows },
                    'snap:elevatedWindows',
                  )
                }
              >
                <span className="glass-switch-thumb" />
              </button>
            </div>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Окна PrismBar</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.snapOwnWindows}
              aria-label="Окна PrismBar"
              disabled={busyKey === 'snap:snapOwnWindows'}
              className={`glass-switch ${settings.snapOwnWindows ? 'on' : ''}`}
              onClick={() =>
                void onPatch({ snapOwnWindows: !settings.snapOwnWindows }, 'snap:snapOwnWindows')
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>
        </div>

        {/* Gap Slider */}
        <div className="tools-subblock">
          <div className="tools-slider-row">
            <div className="tools-slider-head">
              <span className="tools-field-label">Отступ от краёв</span>
              <span className="tools-mono-val">{draftGapPx} px</span>
            </div>
            <ObsidianSlider
              value={draftGapPx}
              min={SNAP_GAP_MIN_PX}
              max={SNAP_GAP_MAX_PX}
              step={1}
              defaultValue={0}
              allowWheel={false}
              allowHomeEnd={false}
              magneticDetents={GAP_DETENTS}
              showCenterNotch={false}
              ariaLabel="Отступ от краёв"
              onDragStateChange={(dragging) => {
                draggingGapRef.current = dragging;
                if (dragging) gapCommitSeqRef.current += 1;
                setDraggingGap(dragging);
              }}
              onChange={(nextVal) => setDraftGapPx(clampSnapGapPx(nextVal))}
              onCommit={(committed) => {
                const clamped = clampSnapGapPx(committed);
                setDraftGapPx(clamped);
                if (clamped !== settings.gapPx) {
                  const seq = ++gapCommitSeqRef.current;
                  void Promise.resolve(onPatch({ gapPx: clamped }, 'snap:gapPx'))
                    .then((saved) => {
                      if (
                        saved === false &&
                        gapCommitSeqRef.current === seq &&
                        !draggingGapRef.current
                      ) {
                        setDraftGapPx(settingsGapRef.current);
                      }
                    })
                    .catch(() => {
                      if (gapCommitSeqRef.current === seq && !draggingGapRef.current) {
                        setDraftGapPx(settingsGapRef.current);
                      }
                    });
                }
              }}
            />
          </div>
        </div>

        {/* Saved Presets */}
        <div className="tools-subblock">
          <div className="tools-subblock-head">
            <span className="tools-subblock-title">
              Сохранённые варианты
              <span className="tools-count-badge">{presets.length}</span>
            </span>
          </div>
          {presets.length === 0 ? (
            <div className="tools-empty-line">Нет сохранённых вариантов</div>
          ) : (
            <div className="tools-compact-list">
              {presets.map(({ key, preset }) => {
                const delBusy = busyKey === `snap:delPreset:${key}`;
                return (
                  <div key={key} className="tools-list-row">
                    <span className="tools-list-name" title={preset.displayName || key}>
                      {preset.displayName || key}
                    </span>
                    <div className="tools-list-right">
                      <span className="tools-dims-badge">
                        {formatPresetDimensions(preset.wBp, preset.hBp)}
                      </span>
                      <button
                        type="button"
                        className="tools-icon-del"
                        aria-label={`Удалить вариант ${preset.displayName || key}`}
                        disabled={delBusy}
                        onClick={() => void onDeletePreset(key)}
                      >
                        <TrashIcon className="ic12" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Exclusions */}
        <div className="tools-subblock">
          <div className="tools-subblock-head">
            <span className="tools-subblock-title">
              Исключения
              <span className="tools-count-badge">{exclusions.length}</span>
            </span>
            <button
              type="button"
              className="tools-btn is-sm"
              aria-expanded={pickerOpen}
              onClick={handleTogglePicker}
            >
              <PlusIcon className="ic12" />
              <span>Добавить из открытых</span>
            </button>
          </div>

          {pickerOpen && (
            <div className="tools-picker-wrap">
              {exclusionCandidates.length === 0 ? (
                <div className="tools-empty-line">Нет доступных открытых окон</div>
              ) : (
                <div className="tools-picker-list">
                  {exclusionCandidates.map((cand) => (
                    <button
                      key={cand.key}
                      type="button"
                      className="tools-picker-item"
                      disabled={busyKey === `snap:excl:${cand.key}`}
                      onClick={() => {
                        void onSetExclusion(cand.key, cand.displayName, true);
                        setPickerOpen(false);
                      }}
                    >
                      <span className="tools-list-name">{cand.displayName}</span>
                      {cand.exeBasename && (
                        <span className="tools-picker-exe">{cand.exeBasename}</span>
                      )}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}

          {exclusions.length === 0 ? (
            <div className="tools-empty-line">Список исключений пуст</div>
          ) : (
            <div className="tools-compact-list">
              {exclusions.map(({ key, displayName }) => (
                <div key={key} className="tools-list-row">
                  <span className="tools-list-name" title={key}>
                    {displayName}
                  </span>
                  <button
                    type="button"
                    className="tools-icon-del"
                    aria-label={`Убрать ${displayName} из исключений`}
                    disabled={busyKey === `snap:excl:${key}`}
                    onClick={() => void onSetExclusion(key, displayName, false)}
                  >
                    <XIcon10 />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Quick Actions Bar */}
        <div className="tools-actions-bar">
          <button
            type="button"
            className="tools-btn"
            disabled={!settings.enabled || !lastWindow || busyKey === 'snap:saveLast'}
            onClick={() => void onSaveLastWindow()}
          >
            <span className="tools-btn-ellipsis">Запомнить последнее окно</span>
            {lastWindow?.displayName && (
              <span className="tools-btn-sub" title={lastWindow.displayName}>
                · {lastWindow.displayName}
              </span>
            )}
          </button>

          <button
            type="button"
            className="tools-btn"
            disabled={!settings.enabled || !lastWindow || busyKey === 'snap:centerLast'}
            onClick={() => void onCenterLastWindow()}
          >
            Разместить окно
          </button>

          <button
            type="button"
            className="tools-btn"
            disabled={!settings.enabled || !canUndo || busyKey === 'snap:undo'}
            onClick={() => void onUndoLast()}
          >
            Отменить
          </button>

          <button
            type="button"
            className="tools-btn is-subtle"
            disabled={learnedCount === 0 || busyKey === 'snap:resetLearned'}
            onClick={() => void onResetLearned()}
          >
            <span>Сбросить размеры</span>
            {learnedCount > 0 && <span className="tools-count-badge">{learnedCount}</span>}
          </button>
        </div>

        {migratedFromStandalone && (
          <div className="tools-revert-row">
            <span className="tools-revert-label">Перенесено из отдельного WinDropper</span>
            <button
              type="button"
              className="tools-btn is-sm is-subtle"
              disabled={busyKey === 'revert:window_snap'}
              onClick={() => void onRevertHandoff()}
            >
              <RestoreWindowsIcon className="ic12" />
              <span>Вернуть отдельное приложение</span>
            </button>
          </div>
        )}
      </div>
    </section>
  );
};
