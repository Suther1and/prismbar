import React, { useEffect, useState } from 'react';
import {
  formatFileDate,
  formatFileSize,
  formatFolderSizeLabel,
  formatItemCountRu,
  getEntryTypeLabel,
  type FileEntry,
} from '../../lib/fileExplorerLogic';
import { isVirtualLocation, normalizeLocationKey } from '../../lib/explorerSessionLogic';
import type { FolderSizeUpdate, ItemInspectorDetails, Sha256Result } from '../../lib/ipc';
import { isMarkdownFile, MarkdownPreview } from '../../lib/markdownPreview';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { CloseWindowIcon, CopyIcon, FileSvg, FolderSvg } from '../Icons';
import { renderFileCategoryIcon } from './explorerIcons';

export interface FileInspectorProps {
  variant?: 'sidebar' | 'miller';
  phase?: PresencePhase;
  selectedEntries: FileEntry[];
  currentFolderPath: string;
  details: ItemInspectorDetails | null;
  detailsLoading: boolean;
  detailsError: string | null;
  previewThumbUri: string | null;
  sha256: Sha256Result | null;
  sha256Computing: boolean;
  sha256Error: string | null;
  folderSize: FolderSizeUpdate | null;
  folderSizeComputing: boolean;
  /** Optional tag color tint for tagged folder glyphs. */
  folderTagColor?: string;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onCopyText: (text: string, label: string) => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onOpenEntry: (entry: FileEntry) => void;
  onClose?: () => void;
  /** Optional QuickLook trigger slot (wired by ExplorerView; omitted when QuickLook is unavailable). */
  onOpenQuickLook?: (entry: FileEntry) => void;
  /** Optional Lock Inspector handoff slot (wired in Epic 3 Story 3.4; omitted until active so zero dead buttons render). */
  onInspectLock?: (path: string) => void;
  /** Safe external link opener for compact Markdown preview links. */
  onOpenExternalUrl?: (url: string) => void;
}

export const FileInspector: React.FC<FileInspectorProps> = ({
  variant = 'sidebar',
  phase,
  selectedEntries,
  currentFolderPath,
  details,
  detailsLoading,
  detailsError,
  previewThumbUri,
  sha256,
  sha256Computing,
  sha256Error,
  folderSize,
  folderSizeComputing,
  folderTagColor,
  onComputeSha256,
  onCancelSha256,
  onCopyText,
  onComputeFolderSize,
  onCancelFolderSize,
  onOpenEntry,
  onClose,
  onOpenQuickLook,
  onInspectLock,
  onOpenExternalUrl,
}) => {
  const isMiller = variant === 'miller';
  const rootClass = isMiller ? 'exp-miller-preview' : 'exp-inspector';
  const inspectedSinglePath = selectedEntries.length === 1 ? selectedEntries[0]?.path ?? '' : '';
  const [mdRawMode, setMdRawMode] = useState(false);

  useEffect(() => {
    setMdRawMode(false);
  }, [inspectedSinglePath]);

  // Multi-selection summary state
  if (selectedEntries.length > 1) {
    let fileCount = 0;
    let folderCount = 0;
    let totalBytes = 0;
    for (const item of selectedEntries) {
      if (item.isDir) {
        folderCount += 1;
      } else {
        fileCount += 1;
        totalBytes += item.sizeBytes;
      }
    }

    return (
      <aside
        className={rootClass}
        data-phase={!isMiller ? phase : undefined}
        aria-label="Инспектор файлов"
        data-inspector-state="multi"
      >
        {!isMiller && (
          <div className="exp-insp-head">
            <span className="exp-insp-head-title">Инспектор</span>
            {onClose && (
              <button
                type="button"
                className="exp-mini-icon-btn"
                title="Скрыть инспектор"
                aria-label="Скрыть инспектор"
                onClick={onClose}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            )}
          </div>
        )}

        <div className="exp-insp-preview-box is-summary">
          <div className="exp-insp-glyph is-accent" aria-hidden="true">
            <FileSvg className="ic24" />
          </div>
          <div className="exp-insp-title">Выбрано: {selectedEntries.length}</div>
          <div className="exp-insp-sub">
            {fileCount > 0 ? `Файлов: ${fileCount}` : ''}
            {fileCount > 0 && folderCount > 0 ? ' · ' : ''}
            {folderCount > 0 ? `Папок: ${folderCount}` : ''}
          </div>
        </div>

        <div className="exp-insp-kv">
          <div className="exp-kv-row">
            <span className="exp-kv-k">Общий размер файлов</span>
            <span className="exp-kv-v">{fileCount > 0 ? formatFileSize(totalBytes, false) : '—'}</span>
          </div>
          <div className="exp-kv-row">
            <span className="exp-kv-k">Расположение</span>
            <span className="exp-kv-v exp-kv-path" title={currentFolderPath}>
              {currentFolderPath || '—'}
            </span>
          </div>
        </div>
      </aside>
    );
  }

  const targetEntry = selectedEntries[0] ?? null;

  // Empty selection state (no dead placeholders, no tutorial prose)
  if (!targetEntry) {
    return (
      <aside
        className={rootClass}
        data-phase={!isMiller ? phase : undefined}
        aria-label="Инспектор файлов"
        data-inspector-state="empty"
      >
        {!isMiller && (
          <div className="exp-insp-head">
            <span className="exp-insp-head-title">Инспектор</span>
            {onClose && (
              <button
                type="button"
                className="exp-mini-icon-btn"
                title="Скрыть инспектор"
                aria-label="Скрыть инспектор"
                onClick={onClose}
              >
                <CloseWindowIcon className="ic12" />
              </button>
            )}
          </div>
        )}

        <div className="exp-insp-empty">
          <div className="exp-state-icon" aria-hidden="true">
            <FolderSvg className="ic20" />
          </div>
          <div className="exp-insp-title">Объект не выбран</div>
          {currentFolderPath && (
            <div className="exp-insp-sub exp-mono" title={currentFolderPath}>
              {currentFolderPath}
            </div>
          )}
        </div>
      </aside>
    );
  }

  const matchedDetails =
    details && normalizeLocationKey(details.path) === normalizeLocationKey(targetEntry.path)
      ? details
      : null;

  const effectiveIsDir = matchedDetails?.isDir ?? targetEntry.isDir;
  const effectiveCategory = matchedDetails?.category ?? targetEntry.category;
  const effectiveExt = matchedDetails?.extension ?? targetEntry.extension;
  const effectivePath = matchedDetails?.path ?? targetEntry.path;
  const effectiveName = matchedDetails?.name ?? targetEntry.name;
  const effectiveModified = matchedDetails?.modifiedMs ?? targetEntry.modifiedMs;
  const effectiveCreated = matchedDetails?.createdMs ?? 0;
  const effectiveSize = matchedDetails?.sizeBytes ?? targetEntry.sizeBytes;
  const isVirtual = isVirtualLocation(effectivePath);
  const resolvedSha =
    sha256 ??
    (matchedDetails?.cachedSha256 &&
    normalizeLocationKey(matchedDetails.cachedSha256.path) === normalizeLocationKey(effectivePath)
      ? matchedDetails.cachedSha256
      : null);
  const resolvedFolderSize = folderSize ?? matchedDetails?.cachedFolderSize ?? null;
  const hasTextPreview =
    !effectiveIsDir &&
    matchedDetails?.textPreview !== null &&
    matchedDetails?.textPreview !== undefined;
  const isMarkdownPreview = hasTextPreview && isMarkdownFile(null, effectiveExt);
  const showRenderedMdPreview = isMarkdownPreview && !mdRawMode;
  const attrFlags: string[] = [];
  if (matchedDetails?.isHidden ?? targetEntry.isHidden) attrFlags.push('Скрытый');
  if (matchedDetails?.isReadonly) attrFlags.push('Только чтение');

  return (
    <aside
      className={rootClass}
      data-phase={!isMiller ? phase : undefined}
      aria-label="Инспектор файлов"
      data-inspector-state={effectiveIsDir ? 'folder' : 'file'}
      data-inspected-path={effectivePath}
    >
      {!isMiller && (
        <div className="exp-insp-head">
          <span className="exp-insp-head-title">Инспектор</span>
          {onClose && (
            <button
              type="button"
              className="exp-mini-icon-btn"
              title="Скрыть инспектор"
              aria-label="Скрыть инспектор"
              onClick={onClose}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          )}
        </div>
      )}

      {/* Live Preview Surface */}
      <div
        className={`exp-insp-preview-box${hasTextPreview ? ' is-code' : ''}${showRenderedMdPreview ? ' is-markdown' : ''}`}
      >
        {hasTextPreview ? (
          <>
            <div className="exp-insp-code-head">
              <span className="exp-mono">{effectiveExt ? effectiveExt.toUpperCase() : 'TEXT'}</span>
              <div className="exp-insp-code-head-right">
                {matchedDetails?.textTruncated && <span className="exp-insp-pill">≤ 4 КБ</span>}
                {isMarkdownPreview && (
                  <button
                    type="button"
                    className="exp-insp-md-toggle"
                    onClick={() => setMdRawMode((prev) => !prev)}
                    title={mdRawMode ? 'Показать форматированный Markdown' : 'Показать исходный текст'}
                  >
                    {mdRawMode ? 'Просмотр' : 'Исходник'}
                  </button>
                )}
              </div>
            </div>
            {showRenderedMdPreview ? (
              <div key={effectivePath} className="exp-insp-md-scroll">
                <MarkdownPreview
                  content={matchedDetails?.textPreview || ''}
                  compact
                  onOpenExternalUrl={onOpenExternalUrl}
                />
              </div>
            ) : (
              <pre className="exp-insp-code">{matchedDetails?.textPreview || ' '}</pre>
            )}
          </>
        ) : previewThumbUri ? (
          <img
            src={previewThumbUri}
            alt={effectiveName}
            className="exp-insp-thumb-img"
            draggable={false}
          />
        ) : (
          <div className="exp-insp-glyph-wrap">
            <div
              className={`exp-insp-glyph${effectiveIsDir ? ' is-folder' : ''}${effectiveIsDir && folderTagColor ? ' has-tag-color' : ''}`}
              style={
                effectiveIsDir && folderTagColor
                  ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                  : undefined
              }
              aria-hidden="true"
            >
              {renderFileCategoryIcon(effectiveCategory, effectiveIsDir, 'ic24')}
            </div>
            <span className="exp-insp-ext-badge exp-mono">
              {effectiveIsDir
                ? 'ПАПКА'
                : effectiveExt
                  ? effectiveExt.toUpperCase()
                  : matchedDetails?.isBinary
                    ? 'BIN'
                    : 'ФАЙЛ'}
            </span>
          </div>
        )}
      </div>

      {/* Item Title & Primary Live Actions */}
      <div className="exp-insp-identity">
        <div className="exp-insp-name" title={effectiveName}>
          {effectiveName}
        </div>
        <div className="exp-insp-type">
          {getEntryTypeLabel({
            isDir: effectiveIsDir,
            category: effectiveCategory,
            extension: effectiveExt,
          })}
        </div>
      </div>

      <div className="exp-insp-actions">
        <button
          type="button"
          className="exp-btn-subtle exp-insp-action-btn"
          onClick={() => onOpenEntry(targetEntry)}
        >
          <span>Открыть</span>
        </button>
        {onOpenQuickLook && (
          <button
            type="button"
            className="exp-btn-subtle exp-insp-action-btn"
            onClick={() => onOpenQuickLook(targetEntry)}
          >
            <span>Быстрый просмотр</span>
          </button>
        )}
        {onInspectLock && !isVirtual && !isVirtualLocation(currentFolderPath) && (
          <button
            type="button"
            className="exp-btn-subtle exp-insp-action-btn"
            onClick={() => onInspectLock(effectivePath)}
          >
            <span>Кто держит файл?</span>
          </button>
        )}
      </div>

      {detailsError && !detailsLoading && (
        <div className="exp-insp-error" role="alert">
          {detailsError}
        </div>
      )}

      {/* Metadata KV Table */}
      <div className="exp-insp-kv">
        {!effectiveIsDir ? (
          <div className="exp-kv-row">
            <span className="exp-kv-k">Размер</span>
            <span className="exp-kv-v">{formatFileSize(effectiveSize, false)}</span>
          </div>
        ) : (
          <>
            {matchedDetails?.directChildCount !== null &&
              matchedDetails?.directChildCount !== undefined && (
                <div className="exp-kv-row">
                  <span className="exp-kv-k">Содержимое</span>
                  <span className="exp-kv-v">
                    {formatItemCountRu(matchedDetails.directChildCount)}
                  </span>
                </div>
              )}
            {!isVirtual && (
              <div className="exp-kv-row is-interactive">
                <span className="exp-kv-k">Размер папки</span>
                <span className="exp-kv-v">
                  {folderSizeComputing ? (
                    <span className="exp-insp-inline-ctrl">
                      <span>Подсчёт…</span>
                      <button
                        type="button"
                        className="exp-inline-link"
                        onClick={onCancelFolderSize}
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
                      onClick={() => onComputeFolderSize(effectivePath)}
                    >
                      Подсчитать
                    </button>
                  )}
                </span>
              </div>
            )}
            {resolvedFolderSize?.error && (
              <div className="exp-insp-inline-err">{resolvedFolderSize.error}</div>
            )}
          </>
        )}

        <div className="exp-kv-row">
          <span className="exp-kv-k">Изменён</span>
          <span className="exp-kv-v">{formatFileDate(effectiveModified)}</span>
        </div>

        {effectiveCreated > 0 && (
          <div className="exp-kv-row">
            <span className="exp-kv-k">Создан</span>
            <span className="exp-kv-v">{formatFileDate(effectiveCreated)}</span>
          </div>
        )}

        {attrFlags.length > 0 && (
          <div className="exp-kv-row">
            <span className="exp-kv-k">Атрибуты</span>
            <span className="exp-kv-v">{attrFlags.join(', ')}</span>
          </div>
        )}

        <div className="exp-kv-row is-path-row">
          <span className="exp-kv-k">Путь</span>
          <div className="exp-kv-path-wrap">
            <span className="exp-kv-v exp-kv-path" title={effectivePath}>
              {effectivePath}
            </span>
            <button
              type="button"
              className="exp-mini-icon-btn"
              title="Копировать путь"
              aria-label="Копировать путь"
              onClick={() => onCopyText(effectivePath, 'путь')}
            >
              <CopyIcon className="ic12" />
            </button>
          </div>
        </div>
      </div>

      {/* Shared On-Demand SHA-256 Card (Files Only, Never Auto-Run) */}
      {!effectiveIsDir && !isVirtual && (
        <div className="exp-insp-sha-card" data-sha-state={sha256Computing ? 'computing' : resolvedSha ? 'ready' : 'idle'}>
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
                  onClick={onCancelSha256}
                >
                  Отмена
                </button>
              ) : resolvedSha ? (
                <button
                  type="button"
                  className="exp-inline-link"
                  onClick={() => onCopyText(resolvedSha.hash, 'SHA-256')}
                >
                  Копировать
                </button>
              ) : (
                <button
                  type="button"
                  className="exp-inline-link is-accent"
                  onClick={() => onComputeSha256(effectivePath)}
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
    </aside>
  );
};
