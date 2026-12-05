import React, { useEffect, useMemo, useState } from 'react';
import {
  formatFileDate,
  formatFileSize,
  formatItemCountRu,
  formatRussianCount,
  getEntryTypeLabel,
  type FileEntry,
} from '../../lib/fileExplorerLogic';
import {
  deriveTabLabel,
  getTagsForPath,
  isNewTabLocation,
  isVirtualLocation,
  normalizeLocationKey,
} from '../../lib/explorerSessionLogic';
import type {
  ExplorerTagDef,
  FolderSizeUpdate,
  ItemInspectorDetails,
  Sha256Result,
} from '../../lib/ipc';
import { isMarkdownFile, MarkdownPreview } from '../../lib/markdownPreview';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { CloseWindowIcon, CopyIcon, FileSvg, FolderSvg } from '../Icons';
import { renderFileCategoryIcon } from './explorerIcons';

export interface FileInspectorProps {
  variant?: 'sidebar' | 'miller';
  phase?: PresencePhase;
  selectedEntries: FileEntry[];
  currentFolderPath: string;
  currentFolderEntries?: readonly FileEntry[];
  folderSizeMap?: Record<string, FolderSizeUpdate>;
  selectedFolderSizesComputing?: boolean;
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
  tagDefs?: readonly ExplorerTagDef[];
  fileTags?: Record<string, string[]>;
  onToggleTag?: (paths: string[], tagId: string) => void;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onCopyText: (text: string, label: string) => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onClose?: () => void;
  /** Safe external link opener for compact Markdown preview links. */
  onOpenExternalUrl?: (url: string) => void;
}

interface CompositionBucket {
  id: string;
  label: string;
  count: number;
  color: string;
}

function buildFolderComposition(entries: readonly FileEntry[]): {
  folderCount: number;
  fileCount: number;
  directFilesBytes: number;
  buckets: CompositionBucket[];
} {
  let folderCount = 0;
  let fileCount = 0;
  let directFilesBytes = 0;
  let imageCount = 0;
  let codeCount = 0;
  let docCount = 0;
  let mediaCount = 0;
  let archiveCount = 0;
  let otherCount = 0;

  for (const e of entries) {
    if (e.isDir) {
      folderCount += 1;
      continue;
    }
    fileCount += 1;
    directFilesBytes += Math.max(0, e.sizeBytes || 0);
    switch (e.category) {
      case 'image':
        imageCount += 1;
        break;
      case 'code':
        codeCount += 1;
        break;
      case 'document':
        docCount += 1;
        break;
      case 'video':
      case 'audio':
        mediaCount += 1;
        break;
      case 'archive':
        archiveCount += 1;
        break;
      default:
        otherCount += 1;
        break;
    }
  }

  const raw: CompositionBucket[] = [
    { id: 'folder', label: 'Папки', count: folderCount, color: '#d95826' },
    { id: 'image', label: 'Изображения', count: imageCount, color: '#3b82f6' },
    { id: 'code', label: 'Код', count: codeCount, color: '#22c55e' },
    { id: 'document', label: 'Документы', count: docCount, color: '#eab308' },
    { id: 'media', label: 'Медиа', count: mediaCount, color: '#a855f7' },
    { id: 'archive', label: 'Архивы', count: archiveCount, color: '#f97316' },
    { id: 'other', label: 'Прочее', count: otherCount, color: '#6b7280' },
  ].filter((b) => b.count > 0);

  return { folderCount, fileCount, directFilesBytes, buckets: raw };
}

function formatFolderBytesOnly(update: FolderSizeUpdate): string {
  const prefix = update.truncated ? '> ' : '';
  return `${prefix}${formatFileSize(update.sizeBytes, false)}`;
}

const InspectorTagsSection: React.FC<{
  paths: string[];
  tagDefs?: readonly ExplorerTagDef[];
  fileTags?: Record<string, string[]>;
  onToggleTag?: (paths: string[], tagId: string) => void;
}> = ({ paths, tagDefs, fileTags, onToggleTag }) => {
  const realPaths = useMemo(
    () => paths.filter((p) => Boolean(p) && !isVirtualLocation(p)),
    [paths],
  );
  if (!tagDefs || tagDefs.length === 0 || !onToggleTag || realPaths.length === 0) {
    return null;
  }

  return (
    <section className="exp-insp-section" aria-label="Теги">
      <div className="exp-insp-section-label">Теги</div>
      <div className="exp-insp-tag-strip">
        {tagDefs.map((tag) => {
          let hits = 0;
          for (const p of realPaths) {
            if (getTagsForPath(fileTags, p).includes(tag.id)) {
              hits += 1;
            }
          }
          const isAll = hits === realPaths.length;
          const isMixed = hits > 0 && hits < realPaths.length;
          return (
            <button
              key={tag.id}
              type="button"
              className={`exp-insp-tag-chip${isAll ? ' is-selected' : isMixed ? ' is-mixed' : ''}`}
              style={{ '--insp-tag': tag.color } as React.CSSProperties}
              aria-pressed={isAll}
              title={
                isAll
                  ? `Снять тег «${tag.label}»`
                  : `Назначить тег «${tag.label}»`
              }
              onClick={() => onToggleTag(realPaths, tag.id)}
            >
              <span
                className="exp-insp-tag-dot"
                style={{ backgroundColor: tag.color }}
                aria-hidden="true"
              />
              <span className="exp-insp-tag-name">{tag.label}</span>
            </button>
          );
        })}
      </div>
    </section>
  );
};

export const FileInspector: React.FC<FileInspectorProps> = ({
  variant = 'sidebar',
  phase,
  selectedEntries,
  currentFolderPath,
  currentFolderEntries = [],
  folderSizeMap = {},
  selectedFolderSizesComputing = false,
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
  tagDefs,
  fileTags,
  onToggleTag,
  onComputeSha256,
  onCancelSha256,
  onCopyText,
  onComputeFolderSize,
  onCancelFolderSize,
  onClose,
  onOpenExternalUrl,
}) => {
  const isMiller = variant === 'miller';
  const rootClass = isMiller ? 'exp-miller-preview' : 'exp-inspector';
  const inspectedSinglePath = selectedEntries.length === 1 ? selectedEntries[0]?.path ?? '' : '';
  const [mdRawMode, setMdRawMode] = useState(false);

  useEffect(() => {
    setMdRawMode(false);
  }, [inspectedSinglePath]);

  const closeButton = !isMiller && onClose ? (
    <button
      type="button"
      className="exp-mini-icon-btn exp-insp-close-btn"
      title="Скрыть панель сведений"
      aria-label="Скрыть панель сведений"
      onClick={onClose}
    >
      <CloseWindowIcon className="ic12" />
    </button>
  ) : null;

  // ======================== STATE 1: MULTI-SELECTION ========================
  if (selectedEntries.length > 1) {
    let fileCount = 0;
    let folderCount = 0;
    let totalBytes = 0;
    let knownFolderCount = 0;
    let unknownFolderCount = 0;
    let hasTruncated = false;

    for (const item of selectedEntries) {
      if (item.isDir) {
        folderCount += 1;
        const fInfo = folderSizeMap[normalizeLocationKey(item.path)];
        if (fInfo && !fInfo.error) {
          totalBytes += fInfo.sizeBytes;
          knownFolderCount += 1;
          if (fInfo.truncated) hasTruncated = true;
        } else {
          unknownFolderCount += 1;
        }
      } else {
        fileCount += 1;
        totalBytes += Math.max(0, item.sizeBytes || 0);
      }
    }

    const breakdownParts: string[] = [];
    if (folderCount > 0) {
      breakdownParts.push(formatRussianCount(folderCount, 'папка', 'папки', 'папок'));
    }
    if (fileCount > 0) {
      breakdownParts.push(formatRussianCount(fileCount, 'файл', 'файла', 'файлов'));
    }

    const sizePrimary =
      unknownFolderCount > 0 && selectedFolderSizesComputing && knownFolderCount === 0 && fileCount === 0
        ? 'Подсчёт…'
        : `${hasTruncated ? '> ' : ''}${formatFileSize(totalBytes, false)}`;
    const sizeSub =
      unknownFolderCount > 0 && selectedFolderSizesComputing
        ? 'Уточнение папок…'
        : folderCount > 0 && fileCount > 0
          ? 'Файлы и папки'
          : folderCount > 0
            ? 'Все папки'
            : 'Все файлы';

    const previewItems = selectedEntries.slice(0, 5);
    const remainingCount = selectedEntries.length - previewItems.length;

    return (
      <aside
        className={rootClass}
        data-phase={!isMiller ? phase : undefined}
        aria-label="Сведения о выбранных объектах"
        data-inspector-state="multi"
      >
        <div className="exp-insp-hero">
          <div className="exp-insp-hero-icon is-accent" aria-hidden="true">
            <FileSvg className="ic18" />
          </div>
          <div className="exp-insp-hero-meta">
            <div className="exp-insp-name">Выбрано: {selectedEntries.length}</div>
            <div className="exp-insp-type">{breakdownParts.join(' · ')}</div>
          </div>
          {closeButton}
        </div>

        <div className="exp-insp-metrics">
          <div className="exp-insp-metric">
            <span className="exp-insp-metric-label">Общий размер</span>
            <span className="exp-insp-metric-val exp-mono">{sizePrimary}</span>
            <span className="exp-insp-metric-sub">{sizeSub}</span>
          </div>
          <div className="exp-insp-metric">
            <span className="exp-insp-metric-label">Объектов</span>
            <span className="exp-insp-metric-val exp-mono">{selectedEntries.length}</span>
            <span className="exp-insp-metric-sub">{breakdownParts.join(' · ')}</span>
          </div>
        </div>

        <section className="exp-insp-section" aria-label="Состав выбора">
          <div className="exp-insp-section-label">Состав</div>
          <div className="exp-insp-multi-list">
            {previewItems.map((item) => {
              const itemSize = item.isDir
                ? (() => {
                    const f = folderSizeMap[normalizeLocationKey(item.path)];
                    return f && !f.error ? formatFolderBytesOnly(f) : '…';
                  })()
                : formatFileSize(item.sizeBytes, false);
              return (
                <div key={item.path} className="exp-insp-multi-item" title={item.name}>
                  <span className={`exp-insp-multi-icon${item.isDir ? ' is-folder' : ''}`} aria-hidden="true">
                    {renderFileCategoryIcon(
                      item.category,
                      item.isDir,
                      'ic14',
                      item.extension || item.name,
                    )}
                  </span>
                  <span className="exp-insp-multi-name">{item.name}</span>
                  <span className="exp-insp-multi-size exp-mono">{itemSize}</span>
                </div>
              );
            })}
            {remainingCount > 0 && (
              <div className="exp-insp-multi-more">
                + ещё {formatRussianCount(remainingCount, 'объект', 'объекта', 'объектов')}
              </div>
            )}
          </div>
        </section>

        <InspectorTagsSection
          paths={selectedEntries.map((e) => e.path)}
          tagDefs={tagDefs}
          fileTags={fileTags}
          onToggleTag={onToggleTag}
        />

        {currentFolderPath && !isVirtualLocation(currentFolderPath) && (
          <section className="exp-insp-section exp-insp-kv-list" aria-label="Расположение">
            <div className="exp-kv-row is-path-row">
              <span className="exp-kv-k">Расположение</span>
              <div className="exp-kv-path-wrap">
                <span className="exp-kv-v exp-kv-path" title={currentFolderPath}>
                  {currentFolderPath}
                </span>
                <button
                  type="button"
                  className="exp-mini-icon-btn"
                  title="Копировать путь"
                  aria-label="Копировать путь"
                  onClick={() => onCopyText(currentFolderPath, 'путь')}
                >
                  <CopyIcon className="ic12" />
                </button>
              </div>
            </div>
          </section>
        )}
      </aside>
    );
  }

  const targetEntry = selectedEntries[0] ?? null;

  // ======================== STATE 2: CURRENT FOLDER OVERVIEW (0 SELECTED) ========================
  if (!targetEntry) {
    const isNewTab = isNewTabLocation(currentFolderPath);
    const isVirtual = isVirtualLocation(currentFolderPath);
    const folderName = currentFolderPath
      ? deriveTabLabel(currentFolderPath, tagDefs)
      : 'Папка';
    const composition = buildFolderComposition(currentFolderEntries);
    const currentFolderKey = normalizeLocationKey(currentFolderPath);
    const cachedSelfSize = currentFolderKey ? folderSizeMap[currentFolderKey] ?? null : null;

    let knownSubdirBytes = 0;
    let knownSubdirs = 0;
    let anyTruncated = false;
    for (const e of currentFolderEntries) {
      if (!e.isDir) continue;
      const info = folderSizeMap[normalizeLocationKey(e.path)];
      if (info && !info.error) {
        knownSubdirBytes += info.sizeBytes;
        knownSubdirs += 1;
        if (info.truncated) anyTruncated = true;
      }
    }

    const allSubdirsKnown = composition.folderCount === 0 || knownSubdirs === composition.folderCount;
    const resolvedCurrentBytes = cachedSelfSize && !cachedSelfSize.error
      ? cachedSelfSize.sizeBytes
      : composition.directFilesBytes + knownSubdirBytes;
    const isCurrentSizeExact =
      (Boolean(cachedSelfSize) && !cachedSelfSize?.error) || allSubdirsKnown;
    const currentSizeTruncated =
      (cachedSelfSize && !cachedSelfSize.error && cachedSelfSize.truncated) || anyTruncated;

    const countParts: string[] = [];
    if (composition.folderCount > 0) {
      countParts.push(formatRussianCount(composition.folderCount, 'папка', 'папки', 'папок'));
    }
    if (composition.fileCount > 0) {
      countParts.push(formatRussianCount(composition.fileCount, 'файл', 'файла', 'файлов'));
    }

    const totalEntryCount = currentFolderEntries.length;

    return (
      <aside
        className={rootClass}
        data-phase={!isMiller ? phase : undefined}
        aria-label="Сведения о текущей папке"
        data-inspector-state="folder-overview"
      >
        <div className="exp-insp-hero">
          <div className="exp-insp-hero-icon is-folder" aria-hidden="true">
            <FolderSvg className="ic18" />
          </div>
          <div className="exp-insp-hero-meta">
            <div className="exp-insp-name" title={folderName}>
              {folderName}
            </div>
            <div className="exp-insp-type">
              {isNewTab ? 'Стартовая вкладка' : isVirtual ? 'Виртуальный раздел' : 'Текущая папка'}
            </div>
          </div>
          {closeButton}
        </div>

        {!isNewTab && (
          <>
            <div className="exp-insp-metrics">
              <div className="exp-insp-metric">
                <span className="exp-insp-metric-label">Объектов</span>
                <span className="exp-insp-metric-val exp-mono">{totalEntryCount}</span>
                <span className="exp-insp-metric-sub">
                  {countParts.length > 0 ? countParts.join(' · ') : 'Папка пуста'}
                </span>
              </div>

              <div className="exp-insp-metric">
                <span className="exp-insp-metric-label">Размер</span>
                {folderSizeComputing ? (
                  <>
                    <span className="exp-insp-metric-val">Подсчёт…</span>
                    <button
                      type="button"
                      className="exp-insp-metric-action"
                      onClick={onCancelFolderSize}
                    >
                      Отмена
                    </button>
                  </>
                ) : (
                  <>
                    <span className="exp-insp-metric-val exp-mono">
                      {totalEntryCount === 0
                        ? '0 Б'
                        : `${currentSizeTruncated ? '> ' : ''}${formatFileSize(resolvedCurrentBytes, false)}`}
                    </span>
                    {!isVirtual && !isCurrentSizeExact && composition.folderCount > 0 ? (
                      <button
                        type="button"
                        className="exp-insp-metric-action"
                        onClick={() => onComputeFolderSize(currentFolderPath)}
                      >
                        С подпапками
                      </button>
                    ) : (
                      <span className="exp-insp-metric-sub">
                        {cachedSelfSize && !cachedSelfSize.error
                          ? formatItemCountRu(cachedSelfSize.itemCount)
                          : composition.folderCount > 0
                            ? 'Включая папки'
                            : 'Прямые файлы'}
                      </span>
                    )}
                  </>
                )}
              </div>
            </div>

            {composition.buckets.length > 0 && (
              <section className="exp-insp-section" aria-label="Состав папки">
                <div className="exp-insp-section-label">Состав папки</div>
                <div className="exp-insp-comp-bar" aria-hidden="true">
                  {composition.buckets.map((b) => (
                    <span
                      key={b.id}
                      className="exp-insp-comp-seg"
                      style={{
                        flexGrow: b.count,
                        backgroundColor: b.color,
                      }}
                    />
                  ))}
                </div>
                <div className="exp-insp-comp-legend">
                  {composition.buckets.map((b) => (
                    <div key={b.id} className="exp-insp-comp-row">
                      <span
                        className="exp-insp-comp-dot"
                        style={{ backgroundColor: b.color }}
                        aria-hidden="true"
                      />
                      <span className="exp-insp-comp-name">{b.label}</span>
                      <span className="exp-insp-comp-val exp-mono">{b.count}</span>
                    </div>
                  ))}
                </div>
              </section>
            )}

            {!isVirtual && currentFolderPath && (
              <InspectorTagsSection
                paths={[currentFolderPath]}
                tagDefs={tagDefs}
                fileTags={fileTags}
                onToggleTag={onToggleTag}
              />
            )}

            {!isVirtual && currentFolderPath && (
              <section className="exp-insp-section exp-insp-kv-list" aria-label="Путь">
                <div className="exp-kv-row is-path-row">
                  <span className="exp-kv-k">Путь</span>
                  <div className="exp-kv-path-wrap">
                    <span className="exp-kv-v exp-kv-path" title={currentFolderPath}>
                      {currentFolderPath}
                    </span>
                    <button
                      type="button"
                      className="exp-mini-icon-btn"
                      title="Копировать путь"
                      aria-label="Копировать путь"
                      onClick={() => onCopyText(currentFolderPath, 'путь')}
                    >
                      <CopyIcon className="ic12" />
                    </button>
                  </div>
                </div>
              </section>
            )}
          </>
        )}
      </aside>
    );
  }

  // ======================== STATE 3: SINGLE SELECTED ITEM ========================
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
  const resolvedFolderSize =
    folderSize ??
    folderSizeMap[normalizeLocationKey(effectivePath)] ??
    matchedDetails?.cachedFolderSize ??
    null;
  const hasTextPreview =
    !effectiveIsDir &&
    matchedDetails?.textPreview !== null &&
    matchedDetails?.textPreview !== undefined;
  const isMarkdownPreview = hasTextPreview && isMarkdownFile(null, effectiveExt);
  const showRenderedMdPreview = isMarkdownPreview && !mdRawMode;
  const hasVisualPreview = hasTextPreview || Boolean(previewThumbUri);

  const attrFlags: string[] = [];
  if (matchedDetails?.isHidden ?? targetEntry.isHidden) attrFlags.push('Скрытый');
  if (matchedDetails?.isReadonly) attrFlags.push('Только чтение');

  const typeLabel = getEntryTypeLabel({
    isDir: effectiveIsDir,
    category: effectiveCategory,
    extension: effectiveExt,
  });

  // Zero-duplication folder contents metric
  const directChildren = matchedDetails?.directChildCount ?? null;
  const recursiveItems =
    resolvedFolderSize && !resolvedFolderSize.error ? resolvedFolderSize.itemCount : null;
  const contentsPrimary =
    directChildren !== null
      ? formatItemCountRu(directChildren)
      : recursiveItems !== null
        ? formatItemCountRu(recursiveItems)
        : detailsLoading
          ? '…'
          : '—';
  const contentsSub =
    directChildren !== null && recursiveItems !== null && recursiveItems > directChildren
      ? `всего ${recursiveItems}`
      : 'Внутри папки';

  return (
    <aside
      className={rootClass}
      data-phase={!isMiller ? phase : undefined}
      aria-label="Сведения об объекте"
      data-inspector-state={effectiveIsDir ? 'folder' : 'file'}
      data-inspected-path={effectivePath}
    >
      {/* Compact Hero Header (always top-anchored, zero "Инспектор" bloat) */}
      <div className="exp-insp-hero">
        <div
          className={`exp-insp-hero-icon${effectiveIsDir ? ' is-folder' : ''}${effectiveIsDir && folderTagColor ? ' has-tag-color' : ''}`}
          style={
            effectiveIsDir && folderTagColor
              ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
              : undefined
          }
          aria-hidden="true"
        >
          {renderFileCategoryIcon(
            effectiveCategory,
            effectiveIsDir,
            'ic18',
            effectiveName,
          )}
        </div>
        <div className="exp-insp-hero-meta">
          <div className="exp-insp-name" title={effectiveName}>
            {effectiveName}
          </div>
          <div className="exp-insp-type">{typeLabel}</div>
        </div>
        {closeButton}
      </div>

      {/* Visual / Code / Markdown Preview ONLY when real content exists (zero wasted empty box) */}
      {hasVisualPreview && (
        <div
          className={`exp-insp-preview-box${hasTextPreview ? ' is-code' : ' is-thumb'}${showRenderedMdPreview ? ' is-markdown' : ''}`}
        >
          {hasTextPreview ? (
            <>
              <div className="exp-insp-code-head">
                <span className="exp-mono">
                  {effectiveExt ? effectiveExt.toUpperCase() : 'TEXT'}
                </span>
                <div className="exp-insp-code-head-right">
                  {matchedDetails?.textTruncated && <span className="exp-insp-pill">≤ 4 КБ</span>}
                  {isMarkdownPreview && (
                    <button
                      type="button"
                      className="exp-insp-md-toggle"
                      onClick={() => setMdRawMode((prev) => !prev)}
                      title={
                        mdRawMode ? 'Показать форматированный Markdown' : 'Показать исходный текст'
                      }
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
          ) : (
            <img
              src={previewThumbUri!}
              alt={effectiveName}
              className="exp-insp-thumb-img"
              draggable={false}
            />
          )}
        </div>
      )}

      {detailsError && !detailsLoading && (
        <div className="exp-insp-error" role="alert">
          {detailsError}
        </div>
      )}

      {/* 2-Column Metric Strip (Zero Duplication) */}
      <div className="exp-insp-metrics">
        {effectiveIsDir ? (
          <>
            <div className="exp-insp-metric">
              <span className="exp-insp-metric-label">Размер</span>
              {isVirtual ? (
                <span className="exp-insp-metric-val exp-mono">—</span>
              ) : folderSizeComputing ? (
                <>
                  <span className="exp-insp-metric-val">Подсчёт…</span>
                  <button
                    type="button"
                    className="exp-insp-metric-action"
                    onClick={onCancelFolderSize}
                  >
                    Отмена
                  </button>
                </>
              ) : resolvedFolderSize && !resolvedFolderSize.error ? (
                <>
                  <span className="exp-insp-metric-val exp-mono">
                    {formatFolderBytesOnly(resolvedFolderSize)}
                  </span>
                  <span className="exp-insp-metric-sub">
                    {resolvedFolderSize.truncated ? 'Частичный обход' : 'Общий объём'}
                  </span>
                </>
              ) : (
                <button
                  type="button"
                  className="exp-insp-metric-action is-primary"
                  onClick={() => onComputeFolderSize(effectivePath)}
                >
                  Подсчитать
                </button>
              )}
            </div>

            <div className="exp-insp-metric">
              <span className="exp-insp-metric-label">Содержимое</span>
              <span className="exp-insp-metric-val">{contentsPrimary}</span>
              <span className="exp-insp-metric-sub">{contentsSub}</span>
            </div>
          </>
        ) : (
          <>
            <div className="exp-insp-metric">
              <span className="exp-insp-metric-label">Размер</span>
              <span className="exp-insp-metric-val exp-mono">
                {formatFileSize(effectiveSize, false)}
              </span>
              <span className="exp-insp-metric-sub">На диске</span>
            </div>

            <div className="exp-insp-metric">
              <span className="exp-insp-metric-label">Формат</span>
              <span className="exp-insp-metric-val exp-mono">
                {effectiveExt
                  ? `.${effectiveExt.toLowerCase()}`
                  : matchedDetails?.isBinary
                    ? 'BIN'
                    : '—'}
              </span>
              <span className="exp-insp-metric-sub">{typeLabel}</span>
            </div>
          </>
        )}
      </div>

      {resolvedFolderSize?.error && (
        <div className="exp-insp-inline-err">{resolvedFolderSize.error}</div>
      )}

      {/* Interactive Tags Strip */}
      <InspectorTagsSection
        paths={[effectivePath]}
        tagDefs={tagDefs}
        fileTags={fileTags}
        onToggleTag={onToggleTag}
      />

      {/* Clean Hairline Key-Value Details */}
      <section className="exp-insp-section exp-insp-kv-list" aria-label="Сведения">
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
      </section>

      {/* Compact On-Demand SHA-256 (Files Only, Never Bloated When Idle) */}
      {!effectiveIsDir && !isVirtual && (
        <section
          className="exp-insp-section exp-insp-sha-inline"
          data-sha-state={sha256Computing ? 'computing' : resolvedSha ? 'ready' : 'idle'}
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
                  className="exp-inline-link"
                  onClick={() => onComputeSha256(effectivePath)}
                >
                  Вычислить
                </button>
              )}
            </div>
          </div>

          {sha256Computing && (
            <div className="exp-insp-sha-status">Вычисление контрольной суммы…</div>
          )}
          {sha256Error && <div className="exp-insp-inline-err">{sha256Error}</div>}
          {!sha256Computing && !sha256Error && resolvedSha && (
            <div className="exp-insp-sha-value exp-mono" title={resolvedSha.hash}>
              {resolvedSha.hash}
            </div>
          )}
        </section>
      )}
    </aside>
  );
};
