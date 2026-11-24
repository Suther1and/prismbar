import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  computeScrollTopForListIndex,
  computeVirtualListRange,
  formatFileSize,
  type DirectoryListing,
  type FileEntry,
} from '../../lib/fileExplorerLogic';
import { deriveTabLabel, isVirtualLocation, normalizeLocationKey } from '../../lib/explorerSessionLogic';
import type { MillerTrailState } from '../../lib/explorerSearchLogic';
import type { FolderSizeUpdate, ItemInspectorDetails, Sha256Result } from '../../lib/ipc';
import {
  ChevronRightIcon,
  FileArchiveIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileExeIcon,
  FileImageIcon,
  FileSvg,
  FileVideoIcon,
  FolderSvg,
  RefreshIcon,
} from '../Icons';
import { FileInspector } from './FileInspector';

export interface MillerColumnRecord {
  listing: DirectoryListing | null;
  loading: boolean;
  error: string | null;
}

export interface MillerColumnsViewProps {
  trail: MillerTrailState;
  columnRecords: Record<string, MillerColumnRecord>;
  rowHeight: number;
  thumbMap: Record<string, string>;
  folderSizeMap: Record<string, FolderSizeUpdate>;
  showFolderSizes: boolean;
  focusedEntry: FileEntry | null;
  inspectorDetails: ItemInspectorDetails | null;
  inspectorLoading: boolean;
  inspectorError: string | null;
  inspectorThumbUri: string | null;
  sha256: Sha256Result | null;
  sha256Computing: boolean;
  sha256Error: string | null;
  folderSizeComputing: boolean;
  onSelectItem: (colIndex: number, entry: FileEntry) => void;
  onOpenEntry: (entry: FileEntry) => void;
  onFocusColumn: (colIndex: number) => void;
  onRetryColumn: (dirPath: string) => void;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onCopyText: (text: string, label: string) => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onVisibleEntriesChange: (dirPath: string, entries: FileEntry[]) => void;
  searchActive?: boolean;
  filteredColIndex?: number;
  onResetSearch?: () => void;
  onSearchSubfolders?: () => void;
  onOpenQuickLook?: (entry: FileEntry) => void;
  onInspectLock?: (path: string) => void;
}

const MILLER_OVERSCAN = 6;
const MILLER_ROW_PAD = 12;

function renderSmallEntryIcon(entry: FileEntry): React.ReactNode {
  if (entry.isDir || entry.category === 'folder') {
    return <FolderSvg className="ic14" />;
  }
  switch (entry.category) {
    case 'image':
      return <FileImageIcon className="ic14" />;
    case 'video':
      return <FileVideoIcon className="ic14" />;
    case 'audio':
      return <FileAudioIcon className="ic14" />;
    case 'code':
      return <FileCodeIcon className="ic14" />;
    case 'archive':
      return <FileArchiveIcon className="ic14" />;
    case 'document':
      return <FileDocIcon className="ic14" />;
    case 'app':
      return <FileExeIcon className="ic14" />;
    default:
      return <FileSvg className="ic14" />;
  }
}

interface MillerColumnPaneProps {
  colIndex: number;
  dirPath: string;
  record: MillerColumnRecord;
  isActiveCol: boolean;
  selectedPath: string | null;
  rowHeight: number;
  thumbMap: Record<string, string>;
  folderSizeMap: Record<string, FolderSizeUpdate>;
  showFolderSizes: boolean;
  onSelectItem: (colIndex: number, entry: FileEntry) => void;
  onOpenEntry: (entry: FileEntry) => void;
  onFocusColumn: (colIndex: number) => void;
  onRetryColumn: (dirPath: string) => void;
  onVisibleEntriesChange: (dirPath: string, entries: FileEntry[]) => void;
  isFilteredCol?: boolean;
  onResetSearch?: () => void;
  onSearchSubfolders?: () => void;
}

const MillerColumnPane: React.FC<MillerColumnPaneProps> = ({
  colIndex,
  dirPath,
  record,
  isActiveCol,
  selectedPath,
  rowHeight,
  thumbMap,
  folderSizeMap,
  showFolderSizes,
  onSelectItem,
  onOpenEntry,
  onFocusColumn,
  onRetryColumn,
  onVisibleEntriesChange,
  isFilteredCol = false,
  onResetSearch,
  onSearchSubfolders,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [viewportHeight, setViewportHeight] = useState(460);
  const [scrollTop, setScrollTop] = useState(0);

  const millerRowHeight = Math.max(30, rowHeight - 2);
  const entries = record.listing?.entries ?? [];
  const entriesRef = useRef(entries);
  entriesRef.current = entries;
  const selectedKey = selectedPath ? normalizeLocationKey(selectedPath) : '';

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const measure = () => {
      const h = el.clientHeight;
      if (h > 0) setViewportHeight((prev) => (prev === h ? prev : h));
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Scroll selected row cleanly into view ONLY on selection/row-height change (preserving scrollTop across watcher refreshes)
  useEffect(() => {
    const curEntries = entriesRef.current;
    if (!selectedKey || !scrollRef.current || curEntries.length === 0) return;
    const idx = curEntries.findIndex((e) => normalizeLocationKey(e.path) === selectedKey);
    if (idx < 0) return;
    const el = scrollRef.current;
    const nextTop = computeScrollTopForListIndex(
      idx,
      el.scrollTop,
      Math.max(80, el.clientHeight - MILLER_ROW_PAD),
      millerRowHeight,
    );
    if (Math.abs(nextTop - el.scrollTop) > 1) {
      el.scrollTop = nextTop;
      setScrollTop(nextTop);
    }
  }, [selectedKey, millerRowHeight]);

  const range = useMemo(
    () =>
      computeVirtualListRange({
        totalCount: entries.length,
        scrollTop,
        viewportHeight: Math.max(0, viewportHeight - MILLER_ROW_PAD),
        rowHeight: millerRowHeight,
        overscan: MILLER_OVERSCAN,
      }),
    [entries.length, scrollTop, viewportHeight, millerRowHeight],
  );

  const visibleEntries = useMemo(
    () => entries.slice(range.startIndex, range.endIndex),
    [entries, range.startIndex, range.endIndex],
  );

  useEffect(() => {
    if (visibleEntries.length > 0 && record.listing?.currentPath) {
      onVisibleEntriesChange(record.listing.currentPath, visibleEntries);
    }
  }, [record.listing?.currentPath, visibleEntries, onVisibleEntriesChange]);

  return (
    <div
      className={`exp-miller-col${isActiveCol ? ' is-active-col' : ''}`}
      data-miller-col={colIndex}
      data-miller-path={dirPath}
      onMouseDown={() => onFocusColumn(colIndex)}
    >
      <div className="exp-miller-col-head" title={dirPath}>
        <span className="exp-miller-col-title">{deriveTabLabel(dirPath)}</span>
        <span className="exp-miller-col-count exp-mono">{entries.length}</span>
      </div>

      <div
        ref={scrollRef}
        className="exp-miller-col-scroll"
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        style={{ '--exp-miller-row-h': `${millerRowHeight}px` } as React.CSSProperties}
      >
        {record.error ? (
          <div className="exp-miller-col-state" role="alert">
            <div className="exp-miller-state-title">Нет доступа</div>
            <div className="exp-miller-state-sub">{record.error}</div>
            <button
              type="button"
              className="exp-btn-subtle"
              onClick={() => onRetryColumn(dirPath)}
            >
              <RefreshIcon className="ic12" />
              <span>Повторить</span>
            </button>
          </div>
        ) : entries.length === 0 && !record.loading ? (
          isFilteredCol ? (
            <div className="exp-miller-col-state" data-empty-search="true">
              <div className="exp-miller-state-title">Ничего не найдено</div>
              {onResetSearch && (
                <button
                  type="button"
                  className="exp-btn-subtle"
                  onClick={onResetSearch}
                >
                  <span>Сбросить поиск</span>
                </button>
              )}
              {onSearchSubfolders && !isVirtualLocation(dirPath) && (
                <button
                  type="button"
                  className="exp-btn-subtle is-active"
                  onClick={onSearchSubfolders}
                >
                  <span>Искать в подпапках</span>
                </button>
              )}
            </div>
          ) : (
            <div className="exp-miller-col-state">
              <div className="exp-miller-state-sub">Папка пуста</div>
            </div>
          )
        ) : (
          <div className="exp-miller-list" role="listbox" aria-label={deriveTabLabel(dirPath)}>
            {range.topSpacerPx > 0 && (
              <div style={{ height: `${range.topSpacerPx}px` }} aria-hidden="true" />
            )}

            {visibleEntries.map((entry) => {
              const isSelected = Boolean(selectedKey) && normalizeLocationKey(entry.path) === selectedKey;
              const thumbKey = `${entry.path}|${entry.modifiedMs}|32`;
              const thumbUri = thumbMap[thumbKey];
              const fSize = entry.isDir && showFolderSizes ? folderSizeMap[normalizeLocationKey(entry.path)] : null;
              return (
                <button
                  key={entry.path}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  data-entry-path={entry.path}
                  className={`exp-miller-item${isSelected ? ' is-active' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}`}
                  title={entry.name}
                  onClick={() => onSelectItem(colIndex, entry)}
                  onDoubleClick={() => onOpenEntry(entry)}
                >
                  <span className="exp-miller-item-left">
                    {thumbUri ? (
                      <img src={thumbUri} alt="" className="exp-row-thumb" draggable={false} />
                    ) : (
                      <span className={`exp-row-icon${entry.isDir ? ' is-folder' : ''}`} aria-hidden="true">
                        {renderSmallEntryIcon(entry)}
                      </span>
                    )}
                    <span className="exp-miller-item-name">{entry.name}</span>
                  </span>
                  <span className="exp-miller-item-right">
                    {fSize && !fSize.error && (
                      <span className="exp-miller-size exp-mono">
                        {`${fSize.truncated ? '> ' : ''}${formatFileSize(fSize.sizeBytes, false)}`}
                      </span>
                    )}
                    {entry.isDir && <ChevronRightIcon className="ic12 exp-miller-chev" />}
                  </span>
                </button>
              );
            })}

            {range.bottomSpacerPx > 0 && (
              <div style={{ height: `${range.bottomSpacerPx}px` }} aria-hidden="true" />
            )}
          </div>
        )}
      </div>
    </div>
  );
};

export const MillerColumnsView: React.FC<MillerColumnsViewProps> = ({
  trail,
  columnRecords,
  rowHeight,
  thumbMap,
  folderSizeMap,
  showFolderSizes,
  focusedEntry,
  inspectorDetails,
  inspectorLoading,
  inspectorError,
  inspectorThumbUri,
  sha256,
  sha256Computing,
  sha256Error,
  folderSizeComputing,
  onSelectItem,
  onOpenEntry,
  onFocusColumn,
  onRetryColumn,
  onComputeSha256,
  onCancelSha256,
  onCopyText,
  onComputeFolderSize,
  onCancelFolderSize,
  onVisibleEntriesChange,
  searchActive = false,
  filteredColIndex,
  onResetSearch,
  onSearchSubfolders,
  onOpenQuickLook,
  onInspectLock,
}) => {
  const wrapRef = useRef<HTMLDivElement>(null);

  // Smoothly auto-scroll right whenever a deeper column is appended or a leaf is selected
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    el.scrollLeft = el.scrollWidth;
  }, [trail.columnPaths.length, trail.focusedEntryPath]);

  const focusedFolderSize = focusedEntry?.isDir
    ? folderSizeMap[normalizeLocationKey(focusedEntry.path)] ?? null
    : null;
  const deepestPath = trail.columnPaths[trail.columnPaths.length - 1] ?? '';
  const effectiveFilteredColIndex =
    filteredColIndex ?? Math.max(0, trail.columnPaths.length - 1);

  return (
    <div ref={wrapRef} className="exp-miller-wrap" data-view-mode="columns">
      {trail.columnPaths.map((dirPath, idx) => {
        const key = normalizeLocationKey(dirPath);
        const rec: MillerColumnRecord = columnRecords[key] ?? {
          listing: null,
          loading: true,
          error: null,
        };
        return (
          <MillerColumnPane
            key={`${idx}:${key}`}
            colIndex={idx}
            dirPath={dirPath}
            record={rec}
            isActiveCol={trail.activeColIndex === idx}
            selectedPath={trail.selectedByCol[idx] ?? null}
            rowHeight={rowHeight}
            thumbMap={thumbMap}
            folderSizeMap={folderSizeMap}
            showFolderSizes={showFolderSizes}
            onSelectItem={onSelectItem}
            onOpenEntry={onOpenEntry}
            onFocusColumn={onFocusColumn}
            onRetryColumn={onRetryColumn}
            onVisibleEntriesChange={onVisibleEntriesChange}
            isFilteredCol={searchActive && idx === effectiveFilteredColIndex}
            onResetSearch={onResetSearch}
            onSearchSubfolders={onSearchSubfolders}
          />
        );
      })}

      {/* Rightmost live preview + KV metadata + on-demand SHA-256 column */}
      <FileInspector
        variant="miller"
        selectedEntries={focusedEntry ? [focusedEntry] : []}
        currentFolderPath={deepestPath}
        details={inspectorDetails}
        detailsLoading={inspectorLoading}
        detailsError={inspectorError}
        previewThumbUri={inspectorThumbUri}
        sha256={sha256}
        sha256Computing={sha256Computing}
        sha256Error={sha256Error}
        folderSize={focusedFolderSize}
        folderSizeComputing={folderSizeComputing}
        onComputeSha256={onComputeSha256}
        onCancelSha256={onCancelSha256}
        onCopyText={onCopyText}
        onComputeFolderSize={onComputeFolderSize}
        onCancelFolderSize={onCancelFolderSize}
        onOpenEntry={onOpenEntry}
        onOpenQuickLook={onOpenQuickLook}
        onInspectLock={onInspectLock}
      />
    </div>
  );
};
