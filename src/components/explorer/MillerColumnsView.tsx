import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  computeScrollTopForListIndex,
  computeVirtualListRange,
  formatFileSize,
  type DirectoryListing,
  type FileEntry,
} from '../../lib/fileExplorerLogic';
import { consumeZoomWheel } from '../../lib/explorerSessionLogic';
import {
  deriveTabLabel,
  isVirtualLocation,
  normalizeLocationKey,
  resolveFolderTagColor,
} from '../../lib/explorerSessionLogic';
import {
  computeRenameSelectionRange,
  type DragDropTargetKind,
} from '../../lib/explorerFileOpsLogic';
import type { MillerTrailState } from '../../lib/explorerSearchLogic';
import type { ExplorerTagDef, FolderSizeUpdate, ItemInspectorDetails, Sha256Result } from '../../lib/ipc';
import { ChevronRightIcon, RefreshIcon } from '../Icons';
import { renderFileCategoryIcon } from './explorerIcons';
import { FileInspector } from './FileInspector';

export interface MillerColumnRecord {
  listing: DirectoryListing | null;
  loading: boolean;
  error: string | null;
}

export interface MillerColumnsViewProps {
  zoomPct?: number;
  onWheelZoom?: (viewMode: 'columns', direction: -1 | 1) => void;
  trail: MillerTrailState;
  columnRecords: Record<string, MillerColumnRecord>;
  rowHeight: number;
  thumbMap: Record<string, string>;
  failedThumbKeys?: ReadonlySet<string>;
  thumbsEnabled?: boolean;
  fileTags?: Record<string, string[]>;
  tagDefs?: readonly ExplorerTagDef[];
  tagDefsMap?: ReadonlyMap<string, ExplorerTagDef>;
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
  onClearSelection?: (colIndex: number) => void;
  onToggleTag?: (paths: string[], tagId: string) => void;
  onOpenEntry: (entry: FileEntry) => void;
  onFocusColumn: (colIndex: number) => void;
  onRetryColumn: (dirPath: string) => void;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onCopyText: (text: string, label: string) => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onVisibleEntriesChange: (dirPath: string, entries: FileEntry[]) => void;
  onItemHoverChange?: (entry: FileEntry | null) => void;
  searchActive?: boolean;
  filteredColIndex?: number;
  onResetSearch?: () => void;
  onSearchSubfolders?: () => void;
  onOpenQuickLook?: (entry: FileEntry) => void;
  onInspectLock?: (path: string) => void;
  onOpenExternalUrl?: (url: string) => void;
  cutPathSet?: ReadonlySet<string>;
  renamingPath?: string | null;
  renameDraft?: string;
  renameError?: string | null;
  renameSelectFull?: boolean;
  onRenameDraftChange?: (value: string) => void;
  onCommitRename?: (fromBlur?: boolean) => void;
  onCancelRename?: () => void;
  dropTargetPath?: string | null;
  dropTargetKind?: DragDropTargetKind;
  onItemPointerDown?: (entry: FileEntry, e: React.PointerEvent<HTMLElement>) => void;
  onItemContextMenu?: (
    colIndex: number,
    dirPath: string,
    entry: FileEntry,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
  onColumnContextMenu?: (
    colIndex: number,
    dirPath: string,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
}

const MILLER_OVERSCAN = 6;
const MILLER_ROW_PAD = 12;

interface MillerColumnPaneProps {
  colIndex: number;
  dirPath: string;
  record: MillerColumnRecord;
  isActiveCol: boolean;
  selectedPath: string | null;
  rowHeight: number;
  zoomPct: number;
  thumbMap: Record<string, string>;
  failedThumbKeys?: ReadonlySet<string>;
  thumbsEnabled?: boolean;
  fileTags?: Record<string, string[]>;
  tagDefsMap?: ReadonlyMap<string, ExplorerTagDef>;
  folderSizeMap: Record<string, FolderSizeUpdate>;
  showFolderSizes: boolean;
  onSelectItem: (colIndex: number, entry: FileEntry) => void;
  onClearSelection?: (colIndex: number) => void;
  onOpenEntry: (entry: FileEntry) => void;
  onFocusColumn: (colIndex: number) => void;
  onRetryColumn: (dirPath: string) => void;
  onVisibleEntriesChange: (dirPath: string, entries: FileEntry[]) => void;
  onItemHoverChange?: (entry: FileEntry | null) => void;
  isFilteredCol?: boolean;
  onResetSearch?: () => void;
  onSearchSubfolders?: () => void;
  cutPathSet?: ReadonlySet<string>;
  renamingPath?: string | null;
  renameDraft?: string;
  renameError?: string | null;
  renameSelectFull?: boolean;
  onRenameDraftChange?: (value: string) => void;
  onCommitRename?: (fromBlur?: boolean) => void;
  onCancelRename?: () => void;
  dropTargetPath?: string | null;
  dropTargetKind?: DragDropTargetKind;
  onItemPointerDown?: (entry: FileEntry, e: React.PointerEvent<HTMLElement>) => void;
  onItemContextMenu?: (
    colIndex: number,
    dirPath: string,
    entry: FileEntry,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
  onColumnContextMenu?: (
    colIndex: number,
    dirPath: string,
    e: React.MouseEvent<HTMLElement>,
  ) => void;
}

const MillerInlineRenameInput: React.FC<{
  entry: FileEntry;
  draft: string;
  error: string | null;
  selectFull: boolean;
  onChange: (value: string) => void;
  onCommit: (fromBlur?: boolean) => void;
  onCancel: () => void;
}> = ({ entry, draft, error, selectFull, onChange, onCommit, onCancel }) => {
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const inp = inputRef.current;
    if (!inp) return;
    inp.focus();
    if (selectFull) {
      inp.setSelectionRange(0, inp.value.length);
    } else {
      const range = computeRenameSelectionRange(entry.name, entry.isDir);
      inp.setSelectionRange(range.start, range.end);
    }
  }, [entry.path, entry.name, entry.isDir, selectFull]);

  return (
    <div
      className="exp-rename-wrap"
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      <input
        ref={inputRef}
        type="text"
        className={`exp-rename-input${error ? ' is-invalid' : ''}`}
        aria-label={`Переименовать ${entry.name}`}
        aria-invalid={Boolean(error)}
        value={draft}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            e.stopPropagation();
            onCommit(false);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            e.stopPropagation();
            onCancel();
          }
        }}
        onBlur={() => onCommit(true)}
      />
      {error && (
        <div className="exp-rename-err" role="alert">
          {error}
        </div>
      )}
    </div>
  );
};

const MillerColumnPane: React.FC<MillerColumnPaneProps> = ({
  colIndex,
  dirPath,
  record,
  isActiveCol,
  selectedPath,
  rowHeight,
  zoomPct,
  thumbMap,
  failedThumbKeys,
  thumbsEnabled = false,
  fileTags,
  tagDefsMap,
  folderSizeMap,
  showFolderSizes,
  onSelectItem,
  onClearSelection,
  onOpenEntry,
  onFocusColumn,
  onRetryColumn,
  onVisibleEntriesChange,
  onItemHoverChange,
  isFilteredCol = false,
  onResetSearch,
  onSearchSubfolders,
  cutPathSet,
  renamingPath,
  renameDraft = '',
  renameError = null,
  renameSelectFull = false,
  onRenameDraftChange,
  onCommitRename,
  onCancelRename,
  dropTargetPath,
  dropTargetKind = 'none',
  onItemPointerDown,
  onItemContextMenu,
  onColumnContextMenu,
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

  const isColDropTarget =
    dropTargetKind === 'miller-col' &&
    Boolean(dropTargetPath) &&
    normalizeLocationKey(dropTargetPath) === normalizeLocationKey(dirPath);
  const renamingKey = renamingPath ? normalizeLocationKey(renamingPath) : '';

  return (
    <div
      className={`exp-miller-col${isActiveCol ? ' is-active-col' : ''}${isColDropTarget ? ' is-drop-target' : ''}`}
      style={{ zoom: zoomPct / 100 }}
      data-miller-col={colIndex}
      data-miller-path={dirPath}
      data-drop-col-path={dirPath}
      onMouseDown={() => onFocusColumn(colIndex)}
      onContextMenu={(e) => {
        if (onColumnContextMenu) {
          onColumnContextMenu(colIndex, dirPath, e);
        }
      }}
    >
      <div className="exp-miller-col-head" title={dirPath}>
        <span className="exp-miller-col-title">{deriveTabLabel(dirPath)}</span>
        <span className="exp-miller-col-count exp-mono">{entries.length}</span>
      </div>

      <div
        ref={scrollRef}
        tabIndex={-1}
        className="exp-miller-col-scroll"
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        onMouseLeave={() => onItemHoverChange?.(null)}
        onClick={(e) => {
          const target = e.target as HTMLElement | null;
          if (target?.closest('.exp-miller-item, button, input, a')) return;
          onClearSelection?.(colIndex);
        }}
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
              const entryKey = normalizeLocationKey(entry.path);
              const isSelected = Boolean(selectedKey) && entryKey === selectedKey;
              const isCut = Boolean(cutPathSet?.has(entryKey));
              const isRenaming = Boolean(renamingKey) && entryKey === renamingKey;
              const isFolderDropTarget =
                entry.isDir &&
                dropTargetKind === 'folder' &&
                Boolean(dropTargetPath) &&
                normalizeLocationKey(dropTargetPath) === entryKey;
              const thumbKey = `${entry.path}|${entry.modifiedMs}|32`;
              const thumbUri = thumbMap[thumbKey];
              const isThumbPending =
                thumbsEnabled &&
                !entry.isDir &&
                entry.hasPreview &&
                !thumbUri &&
                !failedThumbKeys?.has(thumbKey);
              const entryTagIds = fileTags?.[entryKey];
              const folderTagColor = entry.isDir
                ? resolveFolderTagColor(entryTagIds, tagDefsMap)
                : undefined;
              const fSize = entry.isDir && showFolderSizes ? folderSizeMap[entryKey] : null;
              if (isRenaming && onRenameDraftChange && onCommitRename && onCancelRename) {
                return (
                  <div
                    key={entry.path}
                    role="option"
                    aria-selected={isSelected}
                    data-entry-path={entry.path}
                    className={`exp-miller-item is-active is-renaming${entry.isHidden ? ' is-hidden-entry' : ''}`}
                    onContextMenu={(e) => e.stopPropagation()}
                  >
                    <span className="exp-miller-item-left">
                      {thumbUri ? (
                        <img src={thumbUri} alt="" className="exp-row-thumb" draggable={false} />
                      ) : isThumbPending ? (
                        <span className="exp-thumb-pending is-row" aria-hidden="true" />
                      ) : (
                        <span
                          className={`exp-row-icon${entry.isDir ? ' is-folder' : ''}${folderTagColor ? ' has-tag-color' : ''}`}
                          style={
                            folderTagColor
                              ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                              : undefined
                          }
                          aria-hidden="true"
                        >
                          {renderFileCategoryIcon(entry.category, entry.isDir, 'ic14', entry.extension || entry.name)}
                        </span>
                      )}
                      <MillerInlineRenameInput
                        entry={entry}
                        draft={renameDraft}
                        error={renameError}
                        selectFull={renameSelectFull}
                        onChange={onRenameDraftChange}
                        onCommit={onCommitRename}
                        onCancel={onCancelRename}
                      />
                    </span>
                  </div>
                );
              }
              return (
                <button
                  key={entry.path}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  data-entry-path={entry.path}
                  data-drop-folder-path={entry.isDir ? entry.path : undefined}
                  className={`exp-miller-item${isSelected ? ' is-active' : ''}${entry.isHidden ? ' is-hidden-entry' : ''}${isCut ? ' is-cut' : ''}${isFolderDropTarget ? ' is-drop-target' : ''}`}
                  title={entry.name}
                  onMouseEnter={() => onItemHoverChange?.(entry)}
                  onMouseLeave={() => onItemHoverChange?.(null)}
                  onClick={() => onSelectItem(colIndex, entry)}
                  onDoubleClick={() => onOpenEntry(entry)}
                  onPointerDown={(e) => {
                    scrollRef.current?.focus?.({ preventScroll: true });
                    onItemPointerDown?.(entry, e);
                  }}
                  onContextMenu={(e) => {
                    e.stopPropagation();
                    if (onItemContextMenu) {
                      onItemContextMenu(colIndex, dirPath, entry, e);
                    }
                  }}
                >
                  <span className="exp-miller-item-left">
                    {thumbUri ? (
                      <img src={thumbUri} alt="" className="exp-row-thumb" draggable={false} />
                    ) : isThumbPending ? (
                      <span className="exp-thumb-pending is-row" aria-hidden="true" />
                    ) : (
                      <span
                        className={`exp-row-icon${entry.isDir ? ' is-folder' : ''}${folderTagColor ? ' has-tag-color' : ''}`}
                        style={
                          folderTagColor
                            ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                            : undefined
                        }
                        aria-hidden="true"
                      >
                        {renderFileCategoryIcon(entry.category, entry.isDir, 'ic14', entry.extension || entry.name)}
                      </span>
                    )}
                    <span className="exp-miller-item-name">{entry.name}</span>
                    {entryTagIds && entryTagIds.length > 0 && tagDefsMap && (
                      <span className="exp-entry-tags" aria-hidden="true">
                        {entryTagIds.map((tid) => {
                          const def = tagDefsMap.get(tid);
                          return def ? (
                            <span
                              key={tid}
                              className="exp-entry-tag-dot"
                              style={{ backgroundColor: def.color }}
                              title={def.label}
                            />
                          ) : null;
                        })}
                      </span>
                    )}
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
  zoomPct = 100,
  onWheelZoom,
  thumbMap,
  failedThumbKeys,
  thumbsEnabled = false,
  fileTags,
  tagDefs,
  tagDefsMap,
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
  onClearSelection,
  onToggleTag,
  onOpenEntry,
  onFocusColumn,
  onRetryColumn,
  onComputeSha256,
  onCancelSha256,
  onCopyText,
  onComputeFolderSize,
  onCancelFolderSize,
  onVisibleEntriesChange,
  onItemHoverChange,
  searchActive = false,
  filteredColIndex,
  onResetSearch,
  onSearchSubfolders,
  onOpenQuickLook,
  onInspectLock,
  onOpenExternalUrl,
  cutPathSet,
  renamingPath,
  renameDraft,
  renameError,
  renameSelectFull,
  onRenameDraftChange,
  onCommitRename,
  onCancelRename,
  dropTargetPath,
  dropTargetKind,
  onItemPointerDown,
  onItemContextMenu,
  onColumnContextMenu,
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

  const zoomWheelAccumRef = useRef(0);
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      const next = consumeZoomWheel(zoomWheelAccumRef.current, e.deltaY);
      zoomWheelAccumRef.current = next.accumulated;
      if (next.step !== 0) onWheelZoom?.('columns', next.step);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [onWheelZoom]);

  return (
    <div
      ref={wrapRef}
      tabIndex={-1}
      className="exp-miller-wrap"
      data-view-mode="columns"
      onContextMenu={(e) => {
        const target = e.target as HTMLElement | null;
        if (target?.closest('.exp-miller-col, .exp-inspector')) return;
        e.preventDefault();
        if (onColumnContextMenu && deepestPath) {
          onColumnContextMenu(Math.max(0, trail.columnPaths.length - 1), deepestPath, e);
        }
      }}
    >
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
            zoomPct={zoomPct}
            thumbMap={thumbMap}
            failedThumbKeys={failedThumbKeys}
            thumbsEnabled={thumbsEnabled}
            fileTags={fileTags}
            tagDefsMap={tagDefsMap}
            folderSizeMap={folderSizeMap}
            showFolderSizes={showFolderSizes}
            onSelectItem={onSelectItem}
            onClearSelection={onClearSelection}
            onOpenEntry={onOpenEntry}
            onFocusColumn={onFocusColumn}
            onRetryColumn={onRetryColumn}
            onVisibleEntriesChange={onVisibleEntriesChange}
            onItemHoverChange={onItemHoverChange}
            isFilteredCol={searchActive && idx === effectiveFilteredColIndex}
            onResetSearch={onResetSearch}
            onSearchSubfolders={onSearchSubfolders}
            cutPathSet={cutPathSet}
            renamingPath={renamingPath}
            renameDraft={renameDraft}
            renameError={renameError}
            renameSelectFull={renameSelectFull}
            onRenameDraftChange={onRenameDraftChange}
            onCommitRename={onCommitRename}
            onCancelRename={onCancelRename}
            dropTargetPath={dropTargetPath}
            dropTargetKind={dropTargetKind}
            onItemPointerDown={onItemPointerDown}
            onItemContextMenu={onItemContextMenu}
            onColumnContextMenu={onColumnContextMenu}
          />
        );
      })}

      {/* Rightmost live preview + KV metadata + on-demand SHA-256 column */}
      <FileInspector
        variant="miller"
        selectedEntries={focusedEntry ? [focusedEntry] : []}
        currentFolderPath={deepestPath}
        currentFolderEntries={
          columnRecords[normalizeLocationKey(deepestPath)]?.listing?.entries ?? []
        }
        folderSizeMap={folderSizeMap}
        details={inspectorDetails}
        detailsLoading={inspectorLoading}
        detailsError={inspectorError}
        previewThumbUri={inspectorThumbUri}
        sha256={sha256}
        sha256Computing={sha256Computing}
        sha256Error={sha256Error}
        folderSize={focusedFolderSize}
        folderSizeComputing={folderSizeComputing}
        folderTagColor={
          focusedEntry?.isDir
            ? resolveFolderTagColor(
                fileTags?.[normalizeLocationKey(focusedEntry.path)],
                tagDefsMap,
              )
            : undefined
        }
        tagDefs={tagDefs}
        fileTags={fileTags}
        onToggleTag={onToggleTag}
        onComputeSha256={onComputeSha256}
        onCancelSha256={onCancelSha256}
        onCopyText={onCopyText}
        onComputeFolderSize={onComputeFolderSize}
        onCancelFolderSize={onCancelFolderSize}
        onOpenExternalUrl={onOpenExternalUrl}
      />
    </div>
  );
};
