import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  formatFileDate,
  formatFileSize,
  type DriveEntry,
  type FileEntry,
  type QuickRoot,
} from '../../lib/fileExplorerLogic';
import {
  getSmartFolderSuggestions,
  getTagIdFromLocation,
  isVirtualLocation,
  makeTagLocation,
  normalizeLocationKey,
  resolveExplorerTabDisplay,
  VIRTUAL_NETWORK_URI,
  VIRTUAL_NEWTAB_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
  type ExplorerPaneId,
  type ExplorerTabIconKind,
  type VisitedFolderEntry,
} from '../../lib/explorerSessionLogic';
import type { ExplorerFavorite, ExplorerTagDef } from '../../lib/ipc';
import { matchesQuery } from '../../lib/layoutMap';
import { CloseWindowIcon, FolderSvg, SearchIcon } from '../Icons';
import { renderExplorerTabIcon, renderFileCategoryIcon } from './explorerIcons';

export interface ExplorerNewTabHubProps {
  paneId: ExplorerPaneId;
  isActivePane: boolean;
  visitedFolders: readonly VisitedFolderEntry[];
  recentFiles: readonly FileEntry[];
  drives: readonly DriveEntry[];
  quickRoots: readonly QuickRoot[];
  favorites: readonly ExplorerFavorite[];
  tagDefs: readonly ExplorerTagDef[];
  tagDefsMap: ReadonlyMap<string, ExplorerTagDef>;
  tagCountsMap: Record<string, number>;
  fileTags: Record<string, string[]>;
  onNavigate: (path: string, inNewTab?: boolean) => void;
  onOpenFile: (entry: FileEntry) => void;
  onRevealFileFolder: (entry: FileEntry, inNewTab?: boolean) => void;
  onDismissVisitedFolder: (path: string) => void;
}

interface HubJumpCandidate {
  id: string;
  kind: 'location' | 'file';
  label: string;
  sublabel: string;
  path: string;
  iconKind?: ExplorerTabIconKind;
  customIconId?: string;
  tagColor?: string;
  fileEntry?: FileEntry;
}

function formatGigabytesCompact(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 ГБ';
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1024) {
    const tb = gb / 1024;
    return `${tb >= 10 ? Math.round(tb) : tb.toFixed(1)} ТБ`;
  }
  return `${gb >= 100 ? Math.round(gb) : gb.toFixed(1)} ГБ`;
}

function formatShortFolderPath(rawPath: string): string {
  const clean = rawPath.trim().replace(/\//g, '\\').replace(/\\+$/, '');
  if (!clean) return '';
  if (/^[a-zA-Z]:$/.test(clean)) return `${clean}\\`;
  const parts = clean.split('\\').filter(Boolean);
  if (parts.length <= 3) return clean;
  return `${parts[0]}\\…\\${parts.slice(-2).join('\\')}`;
}

function extractParentName(filePath: string): string {
  const clean = filePath.trim().replace(/\//g, '\\').replace(/\\+$/, '');
  const idx = clean.lastIndexOf('\\');
  if (idx <= 0) return '';
  const parent = clean.slice(0, idx);
  if (/^[a-zA-Z]:$/.test(parent)) return `${parent}\\`;
  const parts = parent.split('\\').filter(Boolean);
  return parts[parts.length - 1] ?? parent;
}

function isDirectNavigableInput(
  raw: string,
  tagDefsMap: ReadonlyMap<string, ExplorerTagDef>,
): boolean {
  const t = raw.trim();
  if (!t) return false;
  if (/^[a-zA-Z]:([\\/].*)?$/.test(t)) return true;
  if (/^\\\\[^\\]+\\[^\\]+/.test(t)) return true;
  const norm = normalizeLocationKey(t);
  if (
    norm === VIRTUAL_NEWTAB_URI ||
    norm === VIRTUAL_RECENT_URI ||
    norm === VIRTUAL_TRASH_URI ||
    norm === VIRTUAL_NETWORK_URI
  ) {
    return true;
  }
  const tagId = getTagIdFromLocation(t);
  if (tagId && tagDefsMap.has(tagId)) return true;
  return false;
}

export const ExplorerNewTabHub: React.FC<ExplorerNewTabHubProps> = ({
  paneId,
  isActivePane,
  visitedFolders,
  recentFiles,
  drives,
  quickRoots,
  favorites,
  tagDefs,
  tagDefsMap,
  tagCountsMap,
  fileTags,
  onNavigate,
  onOpenFile,
  onRevealFileFolder,
  onDismissVisitedFolder,
}) => {
  const jumpInputRef = useRef<HTMLInputElement>(null);
  const [jumpQuery, setJumpQuery] = useState('');
  const [activeJumpIdx, setActiveJumpIdx] = useState(0);

  // Focus quick-jump input cleanly when hub opens in the active pane (without hijacking modals/inputs)
  useEffect(() => {
    if (!isActivePane || typeof document === 'undefined') return;
    const active = document.activeElement as HTMLElement | null;
    const insideEditable =
      active &&
      (active.tagName === 'INPUT' ||
        active.tagName === 'TEXTAREA' ||
        active.tagName === 'SELECT' ||
        active.isContentEditable);
    if (insideEditable && active !== jumpInputRef.current) return;
    const raf = requestAnimationFrame(() => {
      jumpInputRef.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(raf);
  }, [isActivePane, paneId]);

  const suggestions = useMemo(
    () =>
      getSmartFolderSuggestions({
        visits: visitedFolders,
        favorites,
        quickRoots,
        limit: 6,
      }),
    [visitedFolders, favorites, quickRoots],
  );

  const hasVisitedHistory = useMemo(
    () => visitedFolders.some((v) => Boolean(v.path?.trim()) && !isVirtualLocation(v.path)),
    [visitedFolders],
  );

  const activeTags = useMemo(
    () => tagDefs.filter((t) => (tagCountsMap[t.id] ?? 0) > 0),
    [tagDefs, tagCountsMap],
  );

  const visibleRecentFiles = useMemo(() => recentFiles.slice(0, 6), [recentFiles]);

  const jumpResults = useMemo<HubJumpCandidate[]>(() => {
    const q = jumpQuery.trim();
    if (!q) return [];

    const results: HubJumpCandidate[] = [];
    const seen = new Set<string>();

    if (isDirectNavigableInput(q, tagDefsMap)) {
      const normalizedTarget = /^[a-zA-Z]:$/.test(q) ? `${q.toUpperCase()}\\` : q;
      const directKey = normalizeLocationKey(normalizedTarget);
      const matchedRecentFile = directKey
        ? recentFiles.find((f) => normalizeLocationKey(f.path) === directKey)
        : undefined;
      if (matchedRecentFile) {
        results.push({
          id: `file:${directKey}`,
          kind: 'file',
          label: matchedRecentFile.name,
          sublabel: `${extractParentName(matchedRecentFile.path)} · ${formatFileSize(matchedRecentFile.sizeBytes, false)}`,
          path: matchedRecentFile.path,
          fileEntry: matchedRecentFile,
        });
        seen.add(directKey);
      } else {
        const disp = resolveExplorerTabDisplay({
          path: normalizedTarget,
          quickRoots,
          drives,
          favorites,
          tagDefs,
          tagDefsMap,
          fileTags,
        });
        results.push({
          id: `direct:${directKey || normalizedTarget}`,
          kind: 'location',
          label: disp.label,
          sublabel: `Перейти: ${normalizedTarget}`,
          path: normalizedTarget,
          iconKind: disp.iconKind,
          customIconId: disp.customIconId,
          tagColor: disp.tagColor,
        });
        seen.add(directKey);
      }
    }

    const pushLocation = (path: string, extraSearch?: string) => {
      const key = normalizeLocationKey(path);
      if (!key || seen.has(key)) return;
      const disp = resolveExplorerTabDisplay({
        path,
        quickRoots,
        drives,
        favorites,
        tagDefs,
        tagDefsMap,
        fileTags,
      });
      if (!matchesQuery(q, disp.label, path, extraSearch ?? '').matched) return;
      seen.add(key);
      results.push({
        id: `loc:${key}`,
        kind: 'location',
        label: disp.label,
        sublabel: isVirtualLocation(path) ? disp.tooltip : formatShortFolderPath(path),
        path,
        iconKind: disp.iconKind,
        customIconId: disp.customIconId,
        tagColor: disp.tagColor,
      });
    };

    for (const v of visitedFolders) pushLocation(v.path);
    for (const f of favorites) {
      if (!f.isFile) pushLocation(f.path, f.label);
    }
    for (const qr of quickRoots) pushLocation(qr.path, qr.label);
    for (const d of drives) pushLocation(d.path, `${d.label} ${d.letter}`);
    for (const t of tagDefs) {
      const uri = makeTagLocation(t.id);
      if (matchesQuery(q, t.label, `тег ${t.label}`, t.id).matched) {
        pushLocation(uri, t.label);
      }
    }

    for (const file of recentFiles) {
      const key = normalizeLocationKey(file.path);
      if (!key || seen.has(key)) continue;
      if (!matchesQuery(q, file.name, file.path, file.extension).matched) continue;
      seen.add(key);
      results.push({
        id: `file:${key}`,
        kind: 'file',
        label: file.name,
        sublabel: `${extractParentName(file.path)} · ${formatFileSize(file.sizeBytes, false)}`,
        path: file.path,
        fileEntry: file,
      });
    }

    return results.slice(0, 8);
  }, [
    jumpQuery,
    visitedFolders,
    favorites,
    quickRoots,
    drives,
    tagDefs,
    tagDefsMap,
    fileTags,
    recentFiles,
  ]);

  useEffect(() => {
    setActiveJumpIdx(0);
  }, [jumpQuery]);

  const executeJumpCandidate = (cand: HubJumpCandidate, inNewTab = false) => {
    if (cand.kind === 'file' && cand.fileEntry) {
      if (inNewTab) {
        onRevealFileFolder(cand.fileEntry, true);
      } else {
        onOpenFile(cand.fileEntry);
      }
      return;
    }
    onNavigate(cand.path, inNewTab);
  };

  return (
    <div
      className="exp-hub"
      data-explorer-hub="true"
      data-hub-pane={paneId}
      data-hub-has-history={hasVisitedHistory ? 'true' : 'false'}
    >
      <div className="exp-hub-container">
        {/* Quick Jump & Path Command Bar */}
        <section className="exp-hub-hero" aria-label="Быстрый переход">
          <div className="exp-hub-head">
            <h2 className="exp-hub-title">Быстрый переход</h2>
          </div>

          <div className="exp-hub-jump-wrap">
            <div className={`exp-hub-jump-box${jumpQuery.trim() ? ' has-query' : ''}`}>
              <span className="exp-hub-jump-icon" aria-hidden="true">
                <SearchIcon className="ic16" />
              </span>
              <input
                ref={jumpInputRef}
                type="text"
                className="exp-hub-jump-input"
                aria-label="Быстрый переход к папке, диску, файлу или тегу"
                placeholder="Путь к папке, имя, диск или тег…"
                value={jumpQuery}
                onChange={(e) => setJumpQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowDown') {
                    if (jumpResults.length > 0) {
                      e.preventDefault();
                      setActiveJumpIdx((i) => (i + 1) % jumpResults.length);
                    }
                    return;
                  }
                  if (e.key === 'ArrowUp') {
                    if (jumpResults.length > 0) {
                      e.preventDefault();
                      setActiveJumpIdx((i) => (i - 1 + jumpResults.length) % jumpResults.length);
                    }
                    return;
                  }
                  if (e.key === 'Escape' && jumpQuery.length > 0) {
                    e.preventDefault();
                    e.stopPropagation();
                    setJumpQuery('');
                    return;
                  }
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    const picked = jumpResults[activeJumpIdx] ?? jumpResults[0];
                    if (picked) {
                      executeJumpCandidate(picked, e.ctrlKey || e.metaKey);
                    } else if (isDirectNavigableInput(jumpQuery.trim(), tagDefsMap)) {
                      onNavigate(jumpQuery.trim(), e.ctrlKey || e.metaKey);
                    }
                  }
                }}
              />
              {jumpQuery.length > 0 && (
                <button
                  type="button"
                  className="exp-hub-jump-clear"
                  aria-label="Очистить ввод"
                  title="Очистить (Esc)"
                  onClick={() => {
                    setJumpQuery('');
                    jumpInputRef.current?.focus({ preventScroll: true });
                  }}
                >
                  <CloseWindowIcon className="ic12" />
                </button>
              )}
              <span className="exp-kbd-chip exp-hub-enter-chip" aria-hidden="true">
                Enter
              </span>
            </div>

            {jumpQuery.trim().length > 0 && (
              <div className="exp-hub-results" role="listbox" aria-label="Результаты быстрого перехода">
                {jumpResults.length === 0 ? (
                  <div className="exp-hub-results-empty">Ничего не найдено</div>
                ) : (
                  jumpResults.map((cand, idx) => {
                    const isFocused = idx === activeJumpIdx;
                    return (
                      <button
                        key={cand.id}
                        type="button"
                        role="option"
                        aria-selected={isFocused}
                        className={`exp-hub-result-row${isFocused ? ' is-active' : ''}`}
                        onMouseEnter={() => setActiveJumpIdx(idx)}
                        onClick={(e) => executeJumpCandidate(cand, e.ctrlKey || e.metaKey)}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            executeJumpCandidate(cand, true);
                          }
                        }}
                      >
                        <span className="exp-hub-result-icon" aria-hidden="true">
                          {cand.kind === 'file' && cand.fileEntry
                            ? renderFileCategoryIcon(cand.fileEntry.category, false, 'ic14')
                            : renderExplorerTabIcon(
                                cand.iconKind ?? 'folder',
                                'ic14',
                                cand.tagColor,
                                cand.customIconId,
                              )}
                        </span>
                        <span className="exp-hub-result-label">{cand.label}</span>
                        <span className="exp-hub-result-sub exp-mono" title={cand.path}>
                          {cand.sublabel}
                        </span>
                      </button>
                    );
                  })
                )}
              </div>
            )}
          </div>
        </section>

        {/* Continue Working / Quick Start Frecency Grid */}
        {suggestions.length > 0 && (
          <section className="exp-hub-section" aria-label={hasVisitedHistory ? 'Продолжить работу' : 'Быстрый старт'}>
            <div className="exp-hub-section-head">
              <h3 className="exp-hub-section-title">
                {hasVisitedHistory ? 'Продолжить работу' : 'Быстрый старт'}
              </h3>
              <span className="exp-hub-section-meta exp-mono">{suggestions.length}</span>
            </div>

            <div className="exp-hub-folder-grid">
              {suggestions.map((sug) => {
                const display = resolveExplorerTabDisplay({
                  path: sug.path,
                  quickRoots,
                  drives,
                  favorites,
                  tagDefs,
                  tagDefsMap,
                  fileTags,
                });
                const isVisited = sug.source === 'visited';
                return (
                  <div
                    key={normalizeLocationKey(sug.path)}
                    className={`exp-hub-folder-wrap${display.tagColor ? ' has-tag-color' : ''}`}
                    style={
                      display.tagColor
                        ? ({ '--exp-hub-tag': display.tagColor } as React.CSSProperties)
                        : undefined
                    }
                  >
                    <button
                      type="button"
                      className="exp-hub-folder-card"
                      title={display.tooltip}
                      onClick={(e) => onNavigate(sug.path, e.ctrlKey || e.metaKey)}
                      onMouseDown={(e) => {
                        if (e.button === 1) e.preventDefault();
                      }}
                      onAuxClick={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                          onNavigate(sug.path, true);
                        }
                      }}
                    >
                      <span className="exp-hub-folder-icon" aria-hidden="true">
                        {renderExplorerTabIcon(
                          display.iconKind,
                          'ic16',
                          display.tagColor,
                          display.customIconId,
                        )}
                      </span>
                      <span className="exp-hub-folder-body">
                        <span className="exp-hub-folder-name">{display.label}</span>
                        <span className="exp-hub-folder-path exp-mono">
                          {formatShortFolderPath(sug.path)}
                        </span>
                      </span>
                      {display.tagColor && (
                        <span
                          className="exp-hub-folder-tag-dot"
                          style={{ background: display.tagColor }}
                          aria-hidden="true"
                        />
                      )}
                    </button>

                    {isVisited && (
                      <button
                        type="button"
                        className="exp-hub-folder-dismiss"
                        aria-label={`Скрыть папку «${display.label}» из истории`}
                        title="Скрыть из истории"
                        onClick={(e) => {
                          e.stopPropagation();
                          onDismissVisitedFolder(sug.path);
                        }}
                      >
                        <CloseWindowIcon className="ic10" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </section>
        )}

        {/* Two-column Lower Split: Recent Files + Drives */}
        <div className="exp-hub-lower-grid">
          <section className="exp-hub-section" aria-label="Недавние файлы">
            <div className="exp-hub-section-head">
              <h3 className="exp-hub-section-title">Недавние файлы</h3>
              {visibleRecentFiles.length > 0 && (
                <span className="exp-hub-section-meta exp-mono">{visibleRecentFiles.length}</span>
              )}
            </div>

            {visibleRecentFiles.length === 0 ? (
              <div className="exp-hub-empty-card">Нет недавних файлов</div>
            ) : (
              <div className="exp-hub-recent-list">
                {visibleRecentFiles.map((file) => {
                  const parentName = extractParentName(file.path);
                  return (
                    <div key={file.path} className="exp-hub-recent-row">
                      <button
                        type="button"
                        className="exp-hub-recent-main"
                        title={file.path}
                        onClick={(e) => {
                          if (e.ctrlKey || e.metaKey) {
                            onRevealFileFolder(file, true);
                          } else {
                            onOpenFile(file);
                          }
                        }}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            onRevealFileFolder(file, true);
                          }
                        }}
                      >
                        <span className="exp-hub-recent-icon" aria-hidden="true">
                          {renderFileCategoryIcon(file.category, file.isDir, 'ic16')}
                        </span>
                        <span className="exp-hub-recent-info">
                          <span className="exp-hub-recent-name">{file.name}</span>
                          <span className="exp-hub-recent-meta exp-mono">
                            {parentName ? `${parentName} · ` : ''}
                            {formatFileSize(file.sizeBytes, file.isDir)}
                            {file.modifiedMs > 0 ? ` · ${formatFileDate(file.modifiedMs)}` : ''}
                          </span>
                        </span>
                      </button>
                      <button
                        type="button"
                        className="exp-hub-recent-reveal"
                        aria-label={`Показать «${file.name}» в папке`}
                        title="Показать в папке"
                        onClick={(e) => onRevealFileFolder(file, e.ctrlKey || e.metaKey)}
                        onMouseDown={(e) => {
                          if (e.button === 1) e.preventDefault();
                        }}
                        onAuxClick={(e) => {
                          if (e.button === 1) {
                            e.preventDefault();
                            onRevealFileFolder(file, true);
                          }
                        }}
                      >
                        <FolderSvg className="ic14" />
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          <section className="exp-hub-section" aria-label="Диски">
            <div className="exp-hub-section-head">
              <h3 className="exp-hub-section-title">Диски</h3>
              {drives.length > 0 && (
                <span className="exp-hub-section-meta exp-mono">{drives.length}</span>
              )}
            </div>

            {drives.length === 0 ? (
              <div className="exp-hub-empty-card">Загрузка дисков…</div>
            ) : (
              <div className="exp-hub-drive-list">
                {drives.map((drive) => {
                  const usedBytes = Math.max(0, drive.totalBytes - drive.freeBytes);
                  const ratio =
                    drive.totalBytes > 0 ? Math.min(1, Math.max(0, usedBytes / drive.totalBytes)) : 0;
                  const usedPct = Math.round(ratio * 100);
                  const levelCls = ratio >= 0.92 ? ' is-danger' : ratio >= 0.8 ? ' is-warn' : '';
                  const display = resolveExplorerTabDisplay({
                    path: drive.path,
                    drives,
                    tagDefs,
                    tagDefsMap,
                    fileTags,
                  });
                  return (
                    <button
                      key={drive.path}
                      type="button"
                      className="exp-hub-drive-card"
                      title={`${display.tooltip} — свободно ${formatGigabytesCompact(drive.freeBytes)} из ${formatGigabytesCompact(drive.totalBytes)}`}
                      onClick={(e) => onNavigate(drive.path, e.ctrlKey || e.metaKey)}
                      onMouseDown={(e) => {
                        if (e.button === 1) e.preventDefault();
                      }}
                      onAuxClick={(e) => {
                        if (e.button === 1) {
                          e.preventDefault();
                          onNavigate(drive.path, true);
                        }
                      }}
                    >
                      <div className="exp-hub-drive-top">
                        <span className="exp-hub-drive-title-group">
                          <span className="exp-hub-drive-icon" aria-hidden="true">
                            {renderExplorerTabIcon('drive', 'ic14')}
                          </span>
                          <span className="exp-hub-drive-name">{display.label}</span>
                        </span>
                        <span className="exp-hub-drive-free exp-mono">
                          {formatGigabytesCompact(drive.freeBytes)} свободно
                        </span>
                      </div>

                      <div className="exp-drive-bar" aria-hidden="true">
                        <div
                          className={`exp-drive-fill${levelCls}`}
                          style={{ transform: `scaleX(${ratio.toFixed(4)})` }}
                        />
                      </div>

                      <div className="exp-hub-drive-foot exp-mono">
                        <span>
                          {formatGigabytesCompact(usedBytes)} / {formatGigabytesCompact(drive.totalBytes)}
                        </span>
                        <span>{usedPct}%</span>
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </div>

        {/* Conditional Active Tag Collections */}
        {activeTags.length > 0 && (
          <section className="exp-hub-section" aria-label="Теги и коллекции" data-hub-tags="true">
            <div className="exp-hub-section-head">
              <h3 className="exp-hub-section-title">Теги и коллекции</h3>
              <span className="exp-hub-section-meta exp-mono">{activeTags.length}</span>
            </div>

            <div className="exp-hub-tag-row">
              {activeTags.map((tag) => {
                const count = tagCountsMap[tag.id] ?? 0;
                const tagUri = makeTagLocation(tag.id);
                return (
                  <button
                    key={tag.id}
                    type="button"
                    className="exp-hub-tag-pill"
                    style={{ '--exp-hub-tag': tag.color } as React.CSSProperties}
                    title={`Открыть коллекцию «${tag.label}»`}
                    onClick={(e) => onNavigate(tagUri, e.ctrlKey || e.metaKey)}
                    onMouseDown={(e) => {
                      if (e.button === 1) e.preventDefault();
                    }}
                    onAuxClick={(e) => {
                      if (e.button === 1) {
                        e.preventDefault();
                        onNavigate(tagUri, true);
                      }
                    }}
                  >
                    <span
                      className="exp-hub-tag-dot"
                      style={{ background: tag.color }}
                      aria-hidden="true"
                    />
                    <span className="exp-hub-tag-name">{tag.label}</span>
                    <span className="exp-hub-tag-count exp-mono">{count}</span>
                  </button>
                );
              })}
            </div>
          </section>
        )}
      </div>
    </div>
  );
};
