import React, { useEffect, useRef } from 'react';
import {
  formatFileDate,
  formatFileSize,
  formatFolderSizeLabel,
  getEntryTypeLabel,
} from '../../lib/fileExplorerLogic';
import type { FolderSizeUpdate, ItemPropertiesDetails, Sha256Result } from '../../lib/ipc';
import { detectPlatform } from '../../lib/platform';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { CloseWindowIcon, CopyIcon, ExternalWindowIcon, FileSvg, FolderSvg } from '../Icons';

export interface PropertiesModalProps {
  details: ItemPropertiesDetails | null;
  loading: boolean;
  error: string | null;
  attrSaving: boolean;
  sha256: Sha256Result | null;
  sha256Computing: boolean;
  sha256Error: string | null;
  folderSize: FolderSizeUpdate | null;
  folderSizeComputing: boolean;
  phase?: PresencePhase;
  onToggleHidden: (nextHidden: boolean) => void;
  onToggleReadonly: (nextReadonly: boolean) => void;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onCopyText: (text: string, label: string) => void;
  onOpenNativeProperties: (paths: string[]) => void;
  onClose: () => void;
}

export const PropertiesModal: React.FC<PropertiesModalProps> = ({
  details,
  loading,
  error,
  attrSaving,
  sha256,
  sha256Computing,
  sha256Error,
  folderSize,
  folderSizeComputing,
  phase = 'open',
  onToggleHidden,
  onToggleReadonly,
  onComputeSha256,
  onCancelSha256,
  onComputeFolderSize,
  onCancelFolderSize,
  onCopyText,
  onOpenNativeProperties,
  onClose,
}) => {
  const hiddenCbRef = useRef<HTMLInputElement>(null);
  const readonlyCbRef = useRef<HTMLInputElement>(null);
  const closeBtnRef = useRef<HTMLButtonElement>(null);
  const isClosing = phase === 'closing' || phase === 'hidden';

  useEffect(() => {
    if (!isClosing) {
      closeBtnRef.current?.focus();
    }
  }, [isClosing]);

  useEffect(() => {
    if (hiddenCbRef.current) {
      hiddenCbRef.current.indeterminate = Boolean(details?.isHiddenMixed);
    }
    if (readonlyCbRef.current) {
      readonlyCbRef.current.indeterminate = Boolean(details?.isReadonlyMixed);
    }
  }, [details?.isHiddenMixed, details?.isReadonlyMixed]);

  const singlePath = details && !details.isMulti ? (details.paths[0] ?? null) : null;
  const isSingleFile = Boolean(details && !details.isMulti && !details.isDir && !details.isVirtual);
  const isSingleFolder = Boolean(details && !details.isMulti && details.isDir && !details.isVirtual);
  const resolvedSha = sha256 ?? details?.cachedSha256 ?? null;
  const resolvedFolderSize = folderSize ?? details?.cachedFolderSize ?? null;

  const typeLabel = details
    ? details.isMulti
      ? `Файлов: ${details.fileCount}${details.folderCount > 0 ? ` · Папок: ${details.folderCount}` : ''}`
      : details.isVirtual
        ? 'Виртуальный раздел'
        : getEntryTypeLabel({
            isDir: details.isDir,
            category: details.category,
            extension: details.extension,
          })
    : 'Загрузка…';

  return (
    <div
      className="exp-modal-backdrop"
      data-phase={phase}
      inert={isClosing || undefined}
      role="presentation"
      onMouseDown={(e) => {
        if (!isClosing && e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="exp-modal exp-modal-props"
        data-phase={phase}
        role="dialog"
        aria-modal="true"
        aria-labelledby="exp-props-title"
        data-modal="properties"
      >
        <div className="exp-modal-head">
          <div className="exp-props-head-id">
            <span
              className={`exp-props-glyph${details?.isDir ? ' is-folder' : ''}`}
              aria-hidden="true"
            >
              {details?.isDir ? <FolderSvg className="ic18" /> : <FileSvg className="ic18" />}
            </span>
            <div className="exp-modal-head-text">
              <h2 id="exp-props-title" className="exp-modal-title" title={details?.name ?? ''}>
                {details?.name ?? 'Свойства'}
              </h2>
              <span className="exp-modal-sub">{typeLabel}</span>
            </div>
          </div>
          <button
            type="button"
            className="exp-mini-icon-btn"
            aria-label="Закрыть свойства"
            disabled={isClosing}
            onClick={() => {
              if (!isClosing) onClose();
            }}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <div className="exp-modal-body exp-props-body">
          {loading && !details ? (
            <div className="exp-modal-loading">Загрузка свойств…</div>
          ) : error && !details ? (
            <div className="exp-modal-error" role="alert">
              {error}
            </div>
          ) : details ? (
            <>
              <div className="exp-insp-kv">
                {singlePath && (
                  <div className="exp-kv-row is-path-row">
                    <span className="exp-kv-k">Путь</span>
                    <div className="exp-kv-path-wrap">
                      <span className="exp-kv-v exp-kv-path" title={singlePath}>
                        {singlePath}
                      </span>
                      <button
                        type="button"
                        className="exp-mini-icon-btn"
                        title="Копировать путь"
                        aria-label="Копировать путь"
                        disabled={isClosing}
                        onClick={() => {
                          if (!isClosing) onCopyText(singlePath, 'путь');
                        }}
                      >
                        <CopyIcon className="ic12" />
                      </button>
                    </div>
                  </div>
                )}

                {details.isMulti && details.parentPath && (
                  <div className="exp-kv-row is-path-row">
                    <span className="exp-kv-k">Расположение</span>
                    <span className="exp-kv-v exp-kv-path" title={details.parentPath}>
                      {details.parentPath}
                    </span>
                  </div>
                )}

                {isSingleFolder && singlePath ? (
                  <div className="exp-kv-row">
                    <span className="exp-kv-k">Размер папки</span>
                    <span className="exp-kv-v">
                      {folderSizeComputing ? (
                        <span className="exp-insp-inline-ctrl">
                          <span>Подсчёт…</span>
                          <button
                            type="button"
                            className="exp-inline-link"
                            disabled={isClosing}
                            onClick={() => {
                              if (!isClosing) onCancelFolderSize();
                            }}
                          >
                            Отмена
                          </button>
                        </span>
                      ) : resolvedFolderSize && !resolvedFolderSize.error ? (
                        <span>{formatFolderSizeLabel(resolvedFolderSize)}</span>
                      ) : (
                        <button
                          type="button"
                          className="exp-inline-link"
                          disabled={isClosing}
                          onClick={() => {
                            if (!isClosing) onComputeFolderSize(singlePath);
                          }}
                        >
                          Подсчитать
                        </button>
                      )}
                    </span>
                  </div>
                ) : (
                  <div className="exp-kv-row">
                    <span className="exp-kv-k">Размер</span>
                    <span className="exp-kv-v">
                      {details.isVirtual
                        ? '—'
                        : `${formatFileSize(details.totalSizeBytes, false)} (${details.totalSizeBytes.toLocaleString('ru-RU')} Б)`}
                    </span>
                  </div>
                )}

                {details.createdMs > 0 && (
                  <div className="exp-kv-row">
                    <span className="exp-kv-k">Создан</span>
                    <span className="exp-kv-v">{formatFileDate(details.createdMs)}</span>
                  </div>
                )}

                {details.modifiedMs > 0 && (
                  <div className="exp-kv-row">
                    <span className="exp-kv-k">Изменён</span>
                    <span className="exp-kv-v">{formatFileDate(details.modifiedMs)}</span>
                  </div>
                )}

                {details.accessedMs > 0 && (
                  <div className="exp-kv-row">
                    <span className="exp-kv-k">Открыт</span>
                    <span className="exp-kv-v">{formatFileDate(details.accessedMs)}</span>
                  </div>
                )}
              </div>

              {/* Editable Windows File Attributes */}
              <div className="exp-props-section">
                <div className="exp-field-label">Атрибуты</div>
                <div className="exp-props-attr-row">
                  <label className={`exp-check-row${details.isVirtual ? ' is-disabled' : ''}`}>
                    <input
                      ref={hiddenCbRef}
                      type="checkbox"
                      checked={details.isHidden}
                      disabled={details.isVirtual || attrSaving || isClosing}
                      onChange={(e) => {
                        if (!isClosing) onToggleHidden(e.target.checked);
                      }}
                    />
                    <span>Скрытый</span>
                  </label>
                  <label className={`exp-check-row${details.isVirtual ? ' is-disabled' : ''}`}>
                    <input
                      ref={readonlyCbRef}
                      type="checkbox"
                      checked={details.isReadonly}
                      disabled={details.isVirtual || attrSaving || isClosing}
                      onChange={(e) => {
                        if (!isClosing) onToggleReadonly(e.target.checked);
                      }}
                    />
                    <span>Только для чтения</span>
                  </label>
                </div>
              </div>

              {/* Shared On-Demand SHA-256 (Reuses Inspector LRU Cache) */}
              {isSingleFile && singlePath && (
                <div
                  className="exp-insp-sha-card"
                  data-props-sha-state={
                    sha256Computing ? 'computing' : resolvedSha ? 'ready' : 'idle'
                  }
                >
                  <div className="exp-insp-sha-head">
                    <span className="exp-kv-k">SHA-256</span>
                    <div className="exp-insp-sha-head-right">
                      {resolvedSha?.cached && !sha256Computing && (
                        <span className="exp-insp-pill">Кэш</span>
                      )}
                      {sha256Computing ? (
                        <button
                          type="button"
                          className="exp-inline-link"
                          disabled={isClosing}
                          onClick={() => {
                            if (!isClosing) onCancelSha256();
                          }}
                        >
                          Отмена
                        </button>
                      ) : resolvedSha ? (
                        <button
                          type="button"
                          className="exp-inline-link"
                          disabled={isClosing}
                          onClick={() => {
                            if (!isClosing) onCopyText(resolvedSha.hash, 'SHA-256');
                          }}
                        >
                          Копировать
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="exp-inline-link is-accent"
                          disabled={isClosing}
                          onClick={() => {
                            if (!isClosing) onComputeSha256(singlePath);
                          }}
                        >
                          Вычислить
                        </button>
                      )}
                    </div>
                  </div>
                  {sha256Computing ? (
                    <div className="exp-insp-sha-status">Вычисление контрольной суммы…</div>
                  ) : sha256Error ? (
                    <div className="exp-insp-inline-err">{sha256Error}</div>
                  ) : resolvedSha ? (
                    <div className="exp-insp-sha-value exp-mono" title={resolvedSha.hash}>
                      {resolvedSha.hash}
                    </div>
                  ) : (
                    <div className="exp-insp-sha-status">По запросу</div>
                  )}
                </div>
              )}
            </>
          ) : null}
        </div>

        <div className="exp-modal-foot exp-modal-foot-split">
          <button
            type="button"
            className="exp-btn-subtle"
            disabled={isClosing || !details || details.isVirtual || details.paths.length === 0}
            onClick={() => {
              if (!isClosing && details && !details.isVirtual) {
                onOpenNativeProperties(details.paths);
              }
            }}
          >
            <ExternalWindowIcon className="ic14" />
            <span>
              {detectPlatform() === 'macos' ? 'Сведения в Finder…' : 'Системные свойства Windows…'}
            </span>
          </button>

          <button
            ref={closeBtnRef}
            type="button"
            className="exp-btn-subtle"
            disabled={isClosing}
            onClick={() => {
              if (!isClosing) onClose();
            }}
          >
            Закрыть
          </button>
        </div>
      </div>
    </div>
  );
};
