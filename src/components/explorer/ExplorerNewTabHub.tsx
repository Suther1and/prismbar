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
import {
  isTauri,
  searchUserPaths,
  type ExplorerFavorite,
  type ExplorerTagDef,
  type IndexedFile,
} from '../../lib/ipc';
import { matchesQuery, swapLayout } from '../../lib/layoutMap';
import { CloseWindowIcon, FolderSvg, SearchIcon } from '../Icons';
import { renderExplorerTabIcon, renderFileCategoryIcon } from './explorerIcons';

export interface ExplorerNewTabHubProps {
  paneId: ExplorerPaneId;
  activeTabId?: string;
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

export interface HubJumpCandidate {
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

const HUB_LIVE_SEARCH_DEBOUNCE_MS = 90;
const HUB_LIVE_SEARCH_LIMIT = 24;
const HUB_RESULTS_LIMIT = 10;

function extractExtensionLower(fileName: string): string {
  const dot = fileName.lastIndexOf('.');
  if (dot <= 0 || dot >= fileName.length - 1) return '';
  return fileName.slice(dot + 1).toLowerCase();
}

function inferFileCategoryFromExt(ext: string): FileEntry['category'] {
  switch (ext) {
    case 'png':
    case 'jpg':
    case 'jpeg':
    case 'gif':
    case 'webp':
    case 'bmp':
    case 'ico':
    case 'svg':
    case 'avif':
      return 'image';
    case 'mp4':
    case 'mkv':
    case 'mov':
    case 'avi':
    case 'webm':
    case 'wmv':
      return 'video';
    case 'mp3':
    case 'wav':
    case 'flac':
    case 'ogg':
    case 'm4a':
    case 'aac':
      return 'audio';
    case 'zip':
    case 'rar':
    case '7z':
    case 'tar':
    case 'gz':
    case 'bz2':
    case 'xz':
      return 'archive';
    case 'exe':
    case 'msi':
    case 'lnk':
    case 'appx':
    case 'msix':
      return 'app';
    case 'ts':
    case 'tsx':
    case 'js':
    case 'jsx':
    case 'mjs':
    case 'cjs':
    case 'rs':
    case 'py':
    case 'json':
    case 'jsonc':
    case 'toml':
    case 'yaml':
    case 'yml':
    case 'css':
    case 'scss':
    case 'html':
    case 'xml':
    case 'sql':
    case 'sh':
    case 'ps1':
    case 'bat':
    case 'cmd':
    case 'c':
    case 'cpp':
    case 'h':
    case 'go':
    case 'java':
    case 'cs':
      return 'code';
    case 'pdf':
    case 'doc':
    case 'docx':
    case 'xls':
    case 'xlsx':
    case 'ppt':
    case 'pptx':
    case 'txt':
    case 'md':
    case 'csv':
    case 'rtf':
      return 'document';
    default:
      return 'file';
  }
}

function indexedFileToEntry(item: IndexedFile): FileEntry {
  const isDir = item.kind === 'folder';
  const ext = isDir ? '' : extractExtensionLower(item.name);
  return {
    name: item.name,
    path: item.target,
    isDir,
    isHidden: false,
    sizeBytes: 0,
    modifiedMs: Number.isFinite(item.modifiedTs) && item.modifiedTs > 0 ? item.modifiedTs * 1000 : 0,
    extension: ext,
    category: isDir ? 'folder' : inferFileCategoryFromExt(ext),
    hasPreview: false,
  };
}

function extractParentDirShort(filePath: string): string {
  const trimmed = filePath.trim();
  if (trimmed.startsWith('/') && !trimmed.startsWith('//')) {
    const cleanPosix = trimmed.replace(/\/+/g, '/').replace(/\/+$/, '');
    const idx = cleanPosix.lastIndexOf('/');
    if (idx < 0) return '';
    const parent = idx === 0 ? '/' : cleanPosix.slice(0, idx);
    return formatShortFolderPath(parent);
  }
  const clean = trimmed.replace(/\//g, '\\').replace(/\\+$/, '');
  const idx = clean.lastIndexOf('\\');
  if (idx <= 0) return '';
  const parent = clean.slice(0, idx);
  return formatShortFolderPath(/^[a-zA-Z]:$/.test(parent) ? `${parent}\\` : parent);
}

function scoreHubMatchForTerm(labelLow: string, pathLow: string, term: string): number {
  if (!term) return 0;
  if (labelLow === term) return 1000;
  if (labelLow.startsWith(term)) return 760;
  const words = labelLow.split(/[\s\-_./\\·:()[\]]+/).filter(Boolean);
  if (words.some((w) => w.startsWith(term))) return 580;
  if (labelLow.includes(term)) return 420;
  if (pathLow.includes(term)) return 220;
  return 0;
}

function scoreHubCandidate(
  label: string,
  path: string,
  kind: 'location' | 'file',
  queryRaw: string,
  instantBoost: number,
): number {
  const q = queryRaw.trim().toLowerCase();
  const swapped = swapLayout(q);
  const labelLow = label.toLowerCase();
  const pathLow = path.toLowerCase();
  const direct = scoreHubMatchForTerm(labelLow, pathLow, q);
  const sw = swapped !== q ? scoreHubMatchForTerm(labelLow, pathLow, swapped) : 0;
  const matchScore = direct > 0 ? direct + 40 : sw > 0 ? sw : 120;
  const kindBoost = kind === 'location' ? 70 : 0;
  return matchScore + kindBoost + instantBoost;
}

type RecentCategoryFilter = 'all' | 'document' | 'image' | 'code' | 'archive' | 'media';

const RECENT_FILTER_LABELS: Record<RecentCategoryFilter, string> = {
  all: 'Все',
  document: 'Документы',
  image: 'Изображения',
  code: 'Код',
  archive: 'Архивы',
  media: 'Медиа',
};

function mapFileToRecentFilter(category: FileEntry['category']): RecentCategoryFilter {
  if (category === 'document') return 'document';
  if (category === 'image') return 'image';
  if (category === 'code') return 'code';
  if (category === 'archive') return 'archive';
  if (category === 'video' || category === 'audio') return 'media';
  return 'all';
}

function formatShortFolderPath(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (!trimmed) return '';
  if (trimmed.startsWith('/') && !trimmed.startsWith('//')) {
    const cleanPosix = trimmed.replace(/\/+/g, '/').replace(/\/+$/, '');
    if (!cleanPosix) return '/';
    const parts = cleanPosix.split('/').filter(Boolean);
    if (parts.length <= 3) return `/${parts.join('/')}`;
    return `/${parts[0]}/…/${parts.slice(-2).join('/')}`;
  }
  const clean = trimmed.replace(/\//g, '\\').replace(/\\+$/, '');
  if (!clean) return '';
  if (/^[a-zA-Z]:$/.test(clean)) return `${clean}\\`;
  const parts = clean.split('\\').filter(Boolean);
  if (parts.length <= 3) return clean;
  return `${parts[0]}\\…\\${parts.slice(-2).join('\\')}`;
}

function extractParentName(filePath: string): string {
  const trimmed = filePath.trim();
  if (!trimmed) return '';
  if (trimmed.startsWith('/') && !trimmed.startsWith('//')) {
    const cleanPosix = trimmed.replace(/\/+/g, '/').replace(/\/+$/, '');
    const idx = cleanPosix.lastIndexOf('/');
    if (idx < 0) return '';
    if (idx === 0) return '/';
    const parent = cleanPosix.slice(0, idx);
    const parts = parent.split('/').filter(Boolean);
    return parts[parts.length - 1] ?? '/';
  }
  const clean = trimmed.replace(/\//g, '\\').replace(/\\+$/, '');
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
  if (t.startsWith('/') || t === '~' || t.startsWith('~/')) return true;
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
  activeTabId,
  isActivePane,
  visitedFolders,
  recentFiles,
  drives,
  quickRoots,
  favorites,
  tagDefs,
  tagDefsMap,
  fileTags,
  onNavigate,
  onOpenFile,
  onRevealFileFolder,
  onDismissVisitedFolder,
}) => {
  const jumpInputRef = useRef<HTMLInputElement>(null);
  const [jumpQuery, setJumpQuery] = useState('');
  const [activeJumpIdx, setActiveJumpIdx] = useState(0);
  const [recentFilter, setRecentFilter] = useState<RecentCategoryFilter>('all');
  const [liveHits, setLiveHits] = useState<IndexedFile[]>([]);
  const [liveSearching, setLiveSearching] = useState(false);
  const liveSearchSeqRef = useRef(0);

  // Debounced, race-safe live filesystem quick-search via Rust `search_user_paths`
  useEffect(() => {
    const trimmed = jumpQuery.trim();
    if (!isTauri() || trimmed.length < 2) {
      liveSearchSeqRef.current += 1;
      setLiveHits([]);
      setLiveSearching(false);
      return;
    }

    const seq = ++liveSearchSeqRef.current;
    setLiveHits((prev) =>
      prev.filter((hit) => matchesQuery(trimmed, hit.name, hit.target, hit.location).matched),
    );
    setLiveSearching(true);
    const timer = window.setTimeout(() => {
      searchUserPaths(trimmed, HUB_LIVE_SEARCH_LIMIT)
        .then((res) => {
          if (liveSearchSeqRef.current !== seq) return;
          setLiveHits(Array.isArray(res) ? res : []);
          setLiveSearching(false);
        })
        .catch(() => {
          if (liveSearchSeqRef.current !== seq) return;
          setLiveHits([]);
          setLiveSearching(false);
        });
    }, HUB_LIVE_SEARCH_DEBOUNCE_MS);

    return () => {
      window.clearTimeout(timer);
    };
  }, [jumpQuery]);

  // Focus command omnibar cleanly when hub opens in the active pane (without hijacking modals/menus/inputs)
  useEffect(() => {
    if (!isActivePane || typeof document === 'undefined') return;
    if (document.querySelector('[role="dialog"], [role="menu"], [data-explorer-context-menu="true"]')) {
      return;
    }
    const active = document.activeElement as HTMLElement | null;
    const insideEditable =
      active &&
      (active.tagName === 'INPUT' ||
        active.tagName === 'TEXTAREA' ||
        active.tagName === 'SELECT' ||
        active.isContentEditable);
    if (insideEditable && active !== jumpInputRef.current) return;
    const raf = requestAnimationFrame(() => {
      if (document.querySelector('[role="dialog"], [role="menu"], [data-explorer-context-menu="true"]')) {
        return;
      }
      jumpInputRef.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(raf);
  }, [isActivePane, paneId, activeTabId]);

  const suggestions = useMemo(
    () =>
      getSmartFolderSuggestions({
        visits: visitedFolders,
        favorites,
        quickRoots,
        limit: 8,
      }),
    [visitedFolders, favorites, quickRoots],
  );

  const hasVisitedHistory = useMemo(
    () => visitedFolders.some((v) => Boolean(v.path?.trim()) && !isVirtualLocation(v.path)),
    [visitedFolders],
  );

  const availableRecentCategories = useMemo<RecentCategoryFilter[]>(() => {
    const present = new Set<RecentCategoryFilter>();
    let hasOther = false;
    for (const f of recentFiles) {
      const cat = mapFileToRecentFilter(f.category);
      if (cat !== 'all') {
        present.add(cat);
      } else {
        hasOther = true;
      }
    }
    // Show filter chips whenever switching a chip actually narrows the recent files list:
    // at least 2 distinct mapped categories, OR 1 mapped category alongside uncategorized files.
    if (present.size === 0 || (present.size === 1 && !hasOther)) return [];
    const ordered: RecentCategoryFilter[] = ['all', 'document', 'image', 'code', 'media', 'archive'];
    return ordered.filter((c) => c === 'all' || present.has(c));
  }, [recentFiles]);

  useEffect(() => {
    if (
      recentFilter !== 'all' &&
      !availableRecentCategories.includes(recentFilter)
    ) {
      setRecentFilter('all');
    }
  }, [recentFilter, availableRecentCategories]);

  const visibleRecentFiles = useMemo(() => {
    const filtered =
      recentFilter === 'all'
        ? recentFiles
        : recentFiles.filter((f) => mapFileToRecentFilter(f.category) === recentFilter);
    return filtered.slice(0, 8);
  }, [recentFiles, recentFilter]);

  const jumpResults = useMemo<HubJumpCandidate[]>(() => {
    const q = jumpQuery.trim();
    if (!q) return [];

    const scored: Array<{ candidate: HubJumpCandidate; score: number }> = [];
    const seen = new Set<string>();

    if (isDirectNavigableInput(q, tagDefsMap)) {
      const normalizedTarget = /^[a-zA-Z]:$/.test(q) ? `${q.toUpperCase()}\\` : q;
      const directKey = normalizeLocationKey(normalizedTarget);
      const matchedRecentFile = directKey
        ? recentFiles.find((f) => normalizeLocationKey(f.path) === directKey)
        : undefined;
      if (matchedRecentFile) {
        scored.push({
          score: 10_000,
          candidate: {
            id: `file:${directKey}`,
            kind: 'file',
            label: matchedRecentFile.name,
            sublabel: `${extractParentName(matchedRecentFile.path)} · ${formatFileSize(matchedRecentFile.sizeBytes, false)}`,
            path: matchedRecentFile.path,
            fileEntry: matchedRecentFile,
          },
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
        scored.push({
          score: 10_000,
          candidate: {
            id: `direct:${directKey || normalizedTarget}`,
            kind: 'location',
            label: disp.label,
            sublabel: `Перейти: ${normalizedTarget}`,
            path: normalizedTarget,
            iconKind: disp.iconKind,
            customIconId: disp.customIconId,
            tagColor: disp.tagColor,
          },
        });
        seen.add(directKey);
      }
    }

    const pushLocation = (path: string, extraSearch?: string, instantBoost = 35) => {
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
      scored.push({
        score: scoreHubCandidate(disp.label, path, 'location', q, instantBoost),
        candidate: {
          id: `loc:${key}`,
          kind: 'location',
          label: disp.label,
          sublabel: isVirtualLocation(path) ? disp.tooltip : formatShortFolderPath(path),
          path,
          iconKind: disp.iconKind,
          customIconId: disp.customIconId,
          tagColor: disp.tagColor,
        },
      });
    };

    for (const v of visitedFolders) pushLocation(v.path, undefined, 40);
    for (const f of favorites) {
      if (!f.isFile) pushLocation(f.path, f.label, 38);
    }
    for (const qr of quickRoots) pushLocation(qr.path, qr.label, 34);
    for (const d of drives) pushLocation(d.path, `${d.label} ${d.letter}`, 30);
    for (const t of tagDefs) {
      const uri = makeTagLocation(t.id);
      if (matchesQuery(q, t.label, `тег ${t.label}`, t.id).matched) {
        pushLocation(uri, t.label, 30);
      }
    }

    for (const file of recentFiles) {
      const key = normalizeLocationKey(file.path);
      if (!key || seen.has(key)) continue;
      if (!matchesQuery(q, file.name, file.path, file.extension).matched) continue;
      seen.add(key);
      scored.push({
        score: scoreHubCandidate(file.name, file.path, 'file', q, 28),
        candidate: {
          id: `file:${key}`,
          kind: 'file',
          label: file.name,
          sublabel: `${extractParentName(file.path)} · ${formatFileSize(file.sizeBytes, false)}`,
          path: file.path,
          fileEntry: file,
        },
      });
    }

    // Merge debounced live filesystem hits (filtered to current query and deduplicated by normalized Windows path)
    if (q.length >= 2 && liveHits.length > 0) {
      for (const hit of liveHits) {
        const target = hit.target?.trim();
        if (!target) continue;
        if (!matchesQuery(q, hit.name, target, hit.location).matched) continue;
        const key = normalizeLocationKey(target);
        if (!key || seen.has(key)) continue;
        seen.add(key);

        if (hit.kind === 'folder') {
          const disp = resolveExplorerTabDisplay({
            path: target,
            quickRoots,
            drives,
            favorites,
            tagDefs,
            tagDefsMap,
            fileTags,
          });
          scored.push({
            score: scoreHubCandidate(disp.label, target, 'location', q, 10),
            candidate: {
              id: `live-dir:${key}`,
              kind: 'location',
              label: disp.label,
              sublabel: formatShortFolderPath(target),
              path: target,
              iconKind: disp.iconKind,
              customIconId: disp.customIconId,
              tagColor: disp.tagColor,
            },
          });
        } else {
          const synthEntry = indexedFileToEntry(hit);
          const parentSub = extractParentDirShort(target) || hit.location || '';
          scored.push({
            score: scoreHubCandidate(hit.name, target, 'file', q, 0),
            candidate: {
              id: `live-file:${key}`,
              kind: 'file',
              label: hit.name,
              sublabel: parentSub,
              path: target,
              fileEntry: synthEntry,
            },
          });
        }
      }
    }

    scored.sort((a, b) => {
      if (b.score !== a.score) return b.score - a.score;
      if (a.candidate.label.length !== b.candidate.label.length) {
        return a.candidate.label.length - b.candidate.label.length;
      }
      return a.candidate.label.localeCompare(b.candidate.label, 'ru');
    });

    return scored.slice(0, HUB_RESULTS_LIMIT).map((entry) => entry.candidate);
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
    liveHits,
  ]);

  const safeActiveJumpIdx =
    jumpResults.length > 0 ? Math.max(0, Math.min(activeJumpIdx, jumpResults.length - 1)) : 0;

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
        {/* Focused Command Omnibar (Zero Redundant Title, Zero Sidebar Duplication) */}
        <section className="exp-hub-command" aria-label="Быстрый переход">
          <div className="exp-hub-jump-wrap">
            <div className={`exp-hub-jump-box${jumpQuery.trim() ? ' has-query' : ''}`}>
              <span className="exp-hub-jump-icon" aria-hidden="true">
                <SearchIcon className="ic16" />
              </span>
              <input
                ref={jumpInputRef}
                type="text"
                className="exp-hub-jump-input"
                aria-label="Быстрый переход к папке, пути, диску, файлу или тегу"
                placeholder="Найти папку, файл или вставить путь…"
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
                    const picked = jumpResults[safeActiveJumpIdx] ?? jumpResults[0];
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
                  <div className="exp-hub-results-empty">
                    {liveSearching ? 'Поиск…' : 'Ничего не найдено'}
                  </div>
                ) : (
                  jumpResults.map((cand, idx) => {
                    const isFocused = idx === safeActiveJumpIdx;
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
                            ? renderFileCategoryIcon(
                                cand.fileEntry.category,
                                false,
                                'ic14',
                                cand.fileEntry.extension || cand.fileEntry.name,
                              )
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

        {/* Frequently Visited / Workspace Folders (Clean Architectural 2-Column List, Zero Heavy Boxes) */}
        {suggestions.length > 0 && (
          <section
            className="exp-hub-section"
            aria-label={hasVisitedHistory ? 'Частые папки' : 'Быстрый доступ'}
          >
            <div className="exp-hub-section-head">
              <h3 className="exp-hub-section-title">
                {hasVisitedHistory ? 'Частые папки' : 'Быстрый доступ'}
              </h3>
            </div>

            <div className="exp-hub-workspaces">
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
                    className={`exp-hub-ws-item${display.tagColor ? ' has-tag-color' : ''}`}
                    style={
                      display.tagColor
                        ? ({ '--exp-hub-tag': display.tagColor } as React.CSSProperties)
                        : undefined
                    }
                  >
                    <button
                      type="button"
                      className="exp-hub-ws-btn"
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
                      <span className="exp-hub-ws-icon" aria-hidden="true">
                        {renderExplorerTabIcon(
                          display.iconKind,
                          'ic16',
                          display.tagColor,
                          display.customIconId,
                        )}
                      </span>
                      <span className="exp-hub-ws-text">
                        <span className="exp-hub-ws-name">
                          {display.label}
                          {display.tagColor && (
                            <span
                              className="exp-hub-ws-tag-dot"
                              style={{ background: display.tagColor }}
                              aria-hidden="true"
                            />
                          )}
                        </span>
                        <span className="exp-hub-ws-path exp-mono">
                          {formatShortFolderPath(sug.path)}
                        </span>
                      </span>
                    </button>

                    {isVisited && (
                      <button
                        type="button"
                        className="exp-hub-ws-dismiss"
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

        {/* Recent Files — Clean Hairline Tabular Rows */}
        <section className="exp-hub-section" aria-label="Недавние файлы">
          <div className="exp-hub-section-head">
            <h3 className="exp-hub-section-title">Недавние файлы</h3>

            <div className="exp-hub-section-controls">
              {availableRecentCategories.length > 0 && (
                <div className="exp-hub-filter-pills" role="tablist" aria-label="Фильтр недавних файлов">
                  {availableRecentCategories.map((cat) => (
                    <button
                      key={cat}
                      type="button"
                      role="tab"
                      aria-selected={recentFilter === cat}
                      className={`exp-hub-filter-pill${recentFilter === cat ? ' is-active' : ''}`}
                      onClick={() => setRecentFilter(cat)}
                    >
                      {RECENT_FILTER_LABELS[cat]}
                    </button>
                  ))}
                </div>
              )}

              {recentFiles.length > 0 && (
                <button
                  type="button"
                  className="exp-hub-more-link"
                  onClick={(e) => onNavigate(VIRTUAL_RECENT_URI, e.ctrlKey || e.metaKey)}
                >
                  Все недавние
                </button>
              )}
            </div>
          </div>

          {visibleRecentFiles.length === 0 ? (
            <div className="exp-hub-empty-line">Нет недавних файлов</div>
          ) : (
            <div className="exp-hub-recent-table">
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
                        {renderFileCategoryIcon(
                          file.category,
                          file.isDir,
                          'ic14',
                          file.extension || file.name,
                        )}
                      </span>
                      <span className="exp-hub-recent-name">{file.name}</span>
                    </button>

                    {parentName && (
                      <button
                        type="button"
                        className="exp-hub-recent-parent"
                        title={`Открыть папку «${parentName}»`}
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
                        <FolderSvg className="ic12" />
                        <span>{parentName}</span>
                      </button>
                    )}

                    <span className="exp-hub-recent-size exp-mono">
                      {formatFileSize(file.sizeBytes, file.isDir)}
                    </span>

                    {file.modifiedMs > 0 && (
                      <span className="exp-hub-recent-date exp-mono">
                        {formatFileDate(file.modifiedMs)}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
};
