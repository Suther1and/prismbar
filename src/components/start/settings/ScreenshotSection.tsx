import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  CompanionStatus,
  HotkeyBinding,
  ScreenshotAfterSelect,
  ScreenshotSettings,
  ScreenshotSettingsPatch,
  ScreenshotStatus,
  ScreenshotUploadHost,
  ScreenshotUploadTtl,
} from '../../../lib/toolsIpc';
import {
  clampHistoryDays,
  clampHistoryLimit,
  hasStandaloneRunning,
  resolveScreenshotStatusPill,
  SCREENSHOT_HISTORY_DAYS_MAX,
  SCREENSHOT_HISTORY_DAYS_MIN,
  SCREENSHOT_HISTORY_LIMIT_MAX,
  SCREENSHOT_HISTORY_LIMIT_MIN,
} from '../../../lib/toolsSettingsLogic';
import {
  FileImageIcon,
  FolderSvg,
  RestoreWindowsIcon,
  ScissorsIcon,
} from '../../Icons';
import { SegmentedControl, type SegmentedOption } from '../../SegmentedControl';
import { HotkeyRecorder } from './HotkeyRecorder';

export interface ScreenshotSectionProps {
  settings: ScreenshotSettings;
  status: ScreenshotStatus | null;
  companion: CompanionStatus | null;
  busyKey: string | null;
  hotkeyError?: string | null;
  highlighted?: boolean;
  onToggleEnabled: (nextEnabled: boolean) => void | Promise<void>;
  onPatch: (patch: ScreenshotSettingsPatch, key?: string) => void | boolean | Promise<void | boolean>;
  onSetHotkey: (binding: HotkeyBinding) => Promise<void>;
  onOpenGallery: () => void | Promise<void>;
  onPickSaveDir: () => Promise<string | null>;
  onOpenHandoff: () => void;
  onRevertHandoff: () => void | Promise<void>;
}

const AFTER_SELECT_OPTIONS: readonly SegmentedOption<ScreenshotAfterSelect>[] = [
  { value: 'copy', label: 'Копировать' },
  { value: 'edit', label: 'Открыть редактор' },
];

const UPLOAD_HOST_OPTIONS: readonly SegmentedOption<ScreenshotUploadHost>[] = [
  { value: 'litterbox', label: 'Litterbox' },
  { value: 'tmpfiles', label: 'tmpfiles.org' },
  { value: 'custom', label: 'Свой сервер' },
];

const UPLOAD_TTL_OPTIONS: readonly SegmentedOption<ScreenshotUploadTtl>[] = [
  { value: '1h', label: '1h' },
  { value: '12h', label: '12h' },
  { value: '24h', label: '24h' },
  { value: '72h', label: '72h' },
];

export const ScreenshotSection: React.FC<ScreenshotSectionProps> = ({
  settings,
  status,
  companion,
  busyKey,
  hotkeyError = null,
  highlighted = false,
  onToggleEnabled,
  onPatch,
  onSetHotkey,
  onOpenGallery,
  onPickSaveDir,
  onOpenHandoff,
  onRevertHandoff,
}) => {
  const [limitDraft, setLimitDraft] = useState<string>(() =>
    String(clampHistoryLimit(settings.historyLimit)),
  );
  const [daysDraft, setDaysDraft] = useState<string>(() =>
    String(clampHistoryDays(settings.historyDays)),
  );
  const [customUrlDraft, setCustomUrlDraft] = useState<string>(settings.customUploadUrl ?? '');
  const [customFieldDraft, setCustomFieldDraft] = useState<string>(
    settings.customUploadField ?? '',
  );
  const [editingPath, setEditingPath] = useState(false);
  const [pathDraft, setPathDraft] = useState<string>(settings.saveDir ?? '');
  const settingsRef = useRef<ScreenshotSettings>(settings);
  const limitCommitSeqRef = useRef<number>(0);
  const daysCommitSeqRef = useRef<number>(0);

  settingsRef.current = settings;

  useEffect(() => {
    setLimitDraft(String(clampHistoryLimit(settings.historyLimit)));
  }, [settings.historyLimit]);

  useEffect(() => {
    setDaysDraft(String(clampHistoryDays(settings.historyDays)));
  }, [settings.historyDays]);

  useEffect(() => {
    setCustomUrlDraft(settings.customUploadUrl ?? '');
  }, [settings.customUploadUrl]);

  useEffect(() => {
    setCustomFieldDraft(settings.customUploadField ?? '');
  }, [settings.customUploadField]);

  useEffect(() => {
    if (!editingPath) {
      setPathDraft(settings.saveDir ?? '');
    }
  }, [settings.saveDir, editingPath]);

  const effectiveCompanion = companion ?? status?.standalone ?? null;
  const effectiveStatus = useMemo<ScreenshotStatus | null>(() => {
    if (!status) return null;
    if (!companion) return status;
    return { ...status, standalone: companion };
  }, [status, companion]);

  const statusPill = useMemo(
    () => resolveScreenshotStatusPill(effectiveStatus, settings),
    [effectiveStatus, settings],
  );

  const standaloneRunning = hasStandaloneRunning(effectiveCompanion);
  const migratedFromStandalone = Boolean(settings.migratedFromStandalone);
  const hasCustomSaveDir = Boolean(settings.saveDir && settings.saveDir.trim().length > 0);
  const historyCount = status?.historyCount ?? 0;

  const commitHistoryLimit = (raw: number | string) => {
    const parsed = typeof raw === 'number' ? raw : Number.parseInt(raw, 10);
    const next = clampHistoryLimit(Number.isFinite(parsed) ? parsed : settings.historyLimit);
    setLimitDraft(String(next));
    if (next !== settings.historyLimit) {
      const seq = ++limitCommitSeqRef.current;
      void Promise.resolve(onPatch({ historyLimit: next }, 'shot:historyLimit'))
        .then((saved) => {
          if (saved === false && limitCommitSeqRef.current === seq) {
            setLimitDraft(String(clampHistoryLimit(settingsRef.current.historyLimit)));
          }
        })
        .catch(() => {
          if (limitCommitSeqRef.current === seq) {
            setLimitDraft(String(clampHistoryLimit(settingsRef.current.historyLimit)));
          }
        });
    }
  };

  const commitHistoryDays = (raw: number | string) => {
    const parsed = typeof raw === 'number' ? raw : Number.parseInt(raw, 10);
    const next = clampHistoryDays(Number.isFinite(parsed) ? parsed : settings.historyDays);
    setDaysDraft(String(next));
    if (next !== settings.historyDays) {
      const seq = ++daysCommitSeqRef.current;
      void Promise.resolve(onPatch({ historyDays: next }, 'shot:historyDays'))
        .then((saved) => {
          if (saved === false && daysCommitSeqRef.current === seq) {
            setDaysDraft(String(clampHistoryDays(settingsRef.current.historyDays)));
          }
        })
        .catch(() => {
          if (daysCommitSeqRef.current === seq) {
            setDaysDraft(String(clampHistoryDays(settingsRef.current.historyDays)));
          }
        });
    }
  };

  const parsedLimitDraft = Number.parseInt(limitDraft, 10);
  const activeLimitValue = Number.isFinite(parsedLimitDraft)
    ? clampHistoryLimit(parsedLimitDraft)
    : clampHistoryLimit(settings.historyLimit);

  const parsedDaysDraft = Number.parseInt(daysDraft, 10);
  const activeDaysValue = Number.isFinite(parsedDaysDraft)
    ? clampHistoryDays(parsedDaysDraft)
    : clampHistoryDays(settings.historyDays);

  const customUploadDirty =
    customUrlDraft.trim() !== (settings.customUploadUrl ?? '') ||
    customFieldDraft.trim() !== (settings.customUploadField ?? '');

  const commitCustomUpload = () => {
    const nextUrl = customUrlDraft.trim();
    const nextField = customFieldDraft.trim();
    if (
      nextUrl !== (settings.customUploadUrl ?? '') ||
      nextField !== (settings.customUploadField ?? '')
    ) {
      void onPatch(
        { customUploadUrl: nextUrl, customUploadField: nextField },
        'shot:customUpload',
      );
    }
  };

  const handleChooseFolder = async () => {
    const picked = await onPickSaveDir();
    if (picked === null) {
      return;
    }
    if (picked === '__INLINE_EDIT__') {
      setPathDraft(settings.saveDir ?? '');
      setEditingPath(true);
      return;
    }
    const trimmed = picked.trim();
    if (trimmed) {
      void onPatch({ saveDir: trimmed }, 'shot:saveDir');
    }
  };

  const commitInlinePath = () => {
    const trimmed = pathDraft.trim();
    setEditingPath(false);
    if (trimmed !== (settings.saveDir ?? '')) {
      void onPatch({ saveDir: trimmed }, 'shot:saveDir');
    }
  };

  return (
    <section
      className={`tools-card${settings.enabled ? ' is-enabled' : ''}${
        highlighted ? ' is-highlighted' : ''
      }`}
      data-tool-section="screenshots"
      aria-label="Скриншоты"
    >
      <div className="tools-card-head">
        <div className="tools-card-identity">
          <span className="tools-card-icon" aria-hidden="true">
            <ScissorsIcon className="ic16" />
          </span>
          <div className="tools-card-title-wrap">
            <h3 className="tools-card-title">Скриншоты</h3>
            <span className={`tools-status-pill is-${statusPill.tone}`}>{statusPill.label}</span>
          </div>
        </div>

        <div className="tools-card-head-actions">
          <button
            type="button"
            className="tools-btn is-sm"
            disabled={busyKey === 'shot:gallery'}
            onClick={() => void onOpenGallery()}
          >
            <FileImageIcon className="ic12" />
            <span>Открыть галерею</span>
            {historyCount > 0 && <span className="tools-count-badge">{historyCount}</span>}
          </button>

          <button
            type="button"
            role="switch"
            aria-checked={settings.enabled}
            aria-label="Включить скриншоты"
            disabled={busyKey === 'shot:enabled'}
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
            <span className="tools-banner-title">Запущен отдельный Screenshotter</span>
            <span className="tools-banner-sub">
              Перенесите настройки и остановите отдельную копию, чтобы избежать конфликтов
            </span>
          </div>
          <button
            type="button"
            className="tools-btn is-sm is-warn"
            disabled={busyKey === 'handoff:screenshots'}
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
        {/* Hotkey Recorder */}
        <div className="tools-subblock">
          <span className="tools-subblock-title">Горячая клавиша</span>
          <HotkeyRecorder
            value={settings.hotkey}
            disabled={busyKey === 'shot:hotkey'}
            externalError={hotkeyError}
            onChange={onSetHotkey}
          />
        </div>

        {/* After Selection SegmentedControl */}
        <div className="tools-field-row">
          <span className="tools-field-label">После выделения</span>
          <SegmentedControl<ScreenshotAfterSelect>
            options={AFTER_SELECT_OPTIONS}
            value={settings.afterSelect}
            ariaLabel="Действие после выделения"
            disabled={busyKey === 'shot:afterSelect'}
            onChange={(afterSelect) => void onPatch({ afterSelect }, 'shot:afterSelect')}
          />
        </div>

        {/* Capture & Integration Switches */}
        <div className="tools-toggle-list">
          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Подтверждение копирования</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.copyConfirmation}
              aria-label="Подтверждение копирования"
              disabled={busyKey === 'shot:copyConfirmation'}
              className={`glass-switch ${settings.copyConfirmation ? 'on' : ''}`}
              onClick={() =>
                void onPatch(
                  { copyConfirmation: !settings.copyConfirmation },
                  'shot:copyConfirmation',
                )
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Перекрестие</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.crosshair}
              aria-label="Перекрестие"
              disabled={busyKey === 'shot:crosshair'}
              className={`glass-switch ${settings.crosshair ? 'on' : ''}`}
              onClick={() => void onPatch({ crosshair: !settings.crosshair }, 'shot:crosshair')}
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Лупа</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.loupe}
              aria-label="Лупа"
              disabled={busyKey === 'shot:loupe'}
              className={`glass-switch ${settings.loupe ? 'on' : ''}`}
              onClick={() => void onPatch({ loupe: !settings.loupe }, 'shot:loupe')}
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Не перехватывать в полноэкранных играх</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.skipFullscreenGames}
              aria-label="Не перехватывать в полноэкранных играх"
              disabled={busyKey === 'shot:skipFullscreenGames'}
              className={`glass-switch ${settings.skipFullscreenGames ? 'on' : ''}`}
              onClick={() =>
                void onPatch(
                  { skipFullscreenGames: !settings.skipFullscreenGames },
                  'shot:skipFullscreenGames',
                )
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Добавлять в буфер Win+V</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.feedClipboardHistory}
              aria-label="Добавлять в буфер Win+V"
              disabled={busyKey === 'shot:feedClipboardHistory'}
              className={`glass-switch ${settings.feedClipboardHistory ? 'on' : ''}`}
              onClick={() =>
                void onPatch(
                  { feedClipboardHistory: !settings.feedClipboardHistory },
                  'shot:feedClipboardHistory',
                )
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>
        </div>

        {/* Save Directory */}
        <div className="tools-subblock">
          <span className="tools-subblock-title">Папка сохранения</span>
          {editingPath ? (
            <div className="tools-path-bar">
              <input
                type="text"
                className="tools-text-input"
                style={{ flex: 1, minWidth: 180 }}
                value={pathDraft}
                placeholder="Pictures\Screenshots"
                aria-label="Путь папки сохранения скриншотов"
                onChange={(e) => setPathDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    commitInlinePath();
                  } else if (e.key === 'Escape') {
                    e.preventDefault();
                    setEditingPath(false);
                    setPathDraft(settings.saveDir ?? '');
                  }
                }}
                autoFocus
              />
              <button
                type="button"
                className="tools-btn is-sm is-accent"
                onClick={commitInlinePath}
              >
                Сохранить
              </button>
              <button
                type="button"
                className="tools-btn is-sm is-subtle"
                onClick={() => {
                  setEditingPath(false);
                  setPathDraft(settings.saveDir ?? '');
                }}
              >
                Отмена
              </button>
            </div>
          ) : (
            <div className="tools-path-bar">
              <div
                className="tools-path-display"
                title={hasCustomSaveDir ? settings.saveDir! : 'Pictures\\Screenshots'}
              >
                <span className="tools-path-text">
                  {hasCustomSaveDir ? settings.saveDir : 'Pictures\\Screenshots'}
                </span>
                {!hasCustomSaveDir && <span className="tools-path-tag">По умолчанию</span>}
              </div>
              <button
                type="button"
                className="tools-btn is-sm"
                disabled={busyKey === 'shot:saveDir'}
                onClick={() => void handleChooseFolder()}
              >
                <FolderSvg className="ic12" />
                <span>Выбрать…</span>
              </button>
              {hasCustomSaveDir && (
                <button
                  type="button"
                  className="tools-btn is-sm is-subtle"
                  disabled={busyKey === 'shot:saveDir'}
                  onClick={() => void onPatch({ saveDir: '' }, 'shot:saveDir')}
                >
                  Сбросить
                </button>
              )}
            </div>
          )}
        </div>

        {/* History Group */}
        <div className="tools-subblock">
          <div className="tools-toggle-row">
            <span className="tools-toggle-title">Сохранять историю</span>
            <button
              type="button"
              role="switch"
              aria-checked={settings.keepHistory}
              aria-label="Сохранять историю"
              disabled={busyKey === 'shot:keepHistory'}
              className={`glass-switch ${settings.keepHistory ? 'on' : ''}`}
              onClick={() =>
                void onPatch({ keepHistory: !settings.keepHistory }, 'shot:keepHistory')
              }
            >
              <span className="glass-switch-thumb" />
            </button>
          </div>

          <div className="tools-stepper-grid">
            <div className={`tools-stepper-field${!settings.keepHistory ? ' is-disabled' : ''}`}>
              <div className="tools-stepper-lbl-row">
                <label htmlFor="shot-history-limit" className="tools-stepper-lbl">
                  Лимит
                </label>
                <span className="tools-stepper-range">10–5000</span>
              </div>
              <div className="tools-stepper">
                <button
                  type="button"
                  className="tools-stepper-btn"
                  aria-label="Уменьшить лимит истории"
                  disabled={!settings.keepHistory || activeLimitValue <= SCREENSHOT_HISTORY_LIMIT_MIN}
                  onClick={() => commitHistoryLimit(activeLimitValue - 50)}
                >
                  −
                </button>
                <input
                  id="shot-history-limit"
                  type="number"
                  className="tools-stepper-input"
                  min={SCREENSHOT_HISTORY_LIMIT_MIN}
                  max={SCREENSHOT_HISTORY_LIMIT_MAX}
                  step={10}
                  disabled={!settings.keepHistory}
                  value={limitDraft}
                  onChange={(e) => {
                    limitCommitSeqRef.current += 1;
                    setLimitDraft(e.target.value);
                  }}
                  onBlur={() => commitHistoryLimit(limitDraft)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitHistoryLimit(limitDraft);
                    }
                  }}
                />
                <button
                  type="button"
                  className="tools-stepper-btn"
                  aria-label="Увеличить лимит истории"
                  disabled={!settings.keepHistory || activeLimitValue >= SCREENSHOT_HISTORY_LIMIT_MAX}
                  onClick={() => commitHistoryLimit(activeLimitValue + 50)}
                >
                  +
                </button>
              </div>
            </div>

            <div className={`tools-stepper-field${!settings.keepHistory ? ' is-disabled' : ''}`}>
              <div className="tools-stepper-lbl-row">
                <label htmlFor="shot-history-days" className="tools-stepper-lbl">
                  Срок хранения (дней)
                </label>
                <span className="tools-stepper-range">0–3650</span>
              </div>
              <div className="tools-stepper">
                <button
                  type="button"
                  className="tools-stepper-btn"
                  aria-label="Уменьшить срок хранения"
                  disabled={!settings.keepHistory || activeDaysValue <= SCREENSHOT_HISTORY_DAYS_MIN}
                  onClick={() => commitHistoryDays(activeDaysValue - 5)}
                >
                  −
                </button>
                <input
                  id="shot-history-days"
                  type="number"
                  className="tools-stepper-input"
                  min={SCREENSHOT_HISTORY_DAYS_MIN}
                  max={SCREENSHOT_HISTORY_DAYS_MAX}
                  step={1}
                  disabled={!settings.keepHistory}
                  value={daysDraft}
                  onChange={(e) => {
                    daysCommitSeqRef.current += 1;
                    setDaysDraft(e.target.value);
                  }}
                  onBlur={() => commitHistoryDays(daysDraft)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      commitHistoryDays(daysDraft);
                    }
                  }}
                />
                <button
                  type="button"
                  className="tools-stepper-btn"
                  aria-label="Увеличить срок хранения"
                  disabled={!settings.keepHistory || activeDaysValue >= SCREENSHOT_HISTORY_DAYS_MAX}
                  onClick={() => commitHistoryDays(activeDaysValue + 5)}
                >
                  +
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* Upload Group */}
        <div className="tools-subblock">
          <span className="tools-subblock-title">Загрузка по ссылке</span>
          <SegmentedControl<ScreenshotUploadHost>
            options={UPLOAD_HOST_OPTIONS}
            value={settings.uploadHost}
            ariaLabel="Сервис загрузки скриншотов"
            disabled={busyKey === 'shot:uploadHost'}
            onChange={(uploadHost) => void onPatch({ uploadHost }, 'shot:uploadHost')}
          />

          {settings.uploadHost === 'litterbox' && (
            <div className="tools-field-row">
              <span className="tools-stepper-lbl">Срок жизни ссылки</span>
              <SegmentedControl<ScreenshotUploadTtl>
                options={UPLOAD_TTL_OPTIONS}
                value={settings.uploadTtl}
                ariaLabel="Срок хранения ссылки Litterbox"
                compact
                disabled={busyKey === 'shot:uploadTtl'}
                onChange={(uploadTtl) => void onPatch({ uploadTtl }, 'shot:uploadTtl')}
              />
            </div>
          )}

          {settings.uploadHost === 'custom' && (
            <>
              <div className="tools-input-grid">
                <div className="tools-text-field">
                  <label htmlFor="shot-custom-url" className="tools-stepper-lbl">
                    URL загрузки
                  </label>
                  <input
                    id="shot-custom-url"
                    type="url"
                    className="tools-text-input"
                    placeholder="https://example.com/upload"
                    value={customUrlDraft}
                    onChange={(e) => setCustomUrlDraft(e.target.value)}
                    onBlur={commitCustomUpload}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        commitCustomUpload();
                      }
                    }}
                  />
                </div>

                <div className="tools-text-field">
                  <label htmlFor="shot-custom-field" className="tools-stepper-lbl">
                    Поле формы
                  </label>
                  <input
                    id="shot-custom-field"
                    type="text"
                    className="tools-text-input"
                    placeholder="file"
                    value={customFieldDraft}
                    onChange={(e) => setCustomFieldDraft(e.target.value)}
                    onBlur={commitCustomUpload}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        commitCustomUpload();
                      }
                    }}
                  />
                </div>
              </div>
              {customUploadDirty && (
                <div className="tools-actions-bar">
                  <button
                    type="button"
                    className="tools-btn is-sm is-accent"
                    disabled={busyKey === 'shot:customUpload'}
                    onClick={commitCustomUpload}
                  >
                    Сохранить
                  </button>
                </div>
              )}
            </>
          )}
        </div>

        {migratedFromStandalone && (
          <div className="tools-revert-row">
            <span className="tools-revert-label">Перенесено из отдельного Screenshotter</span>
            <button
              type="button"
              className="tools-btn is-sm is-subtle"
              disabled={busyKey === 'revert:screenshots'}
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
