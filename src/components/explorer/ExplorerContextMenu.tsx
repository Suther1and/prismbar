import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  buildExplorerContextMenuItems,
  clampContextMenuPosition,
  computeSlidingTrackOffset,
  firstEnabledMenuIndex,
  getContextMenuPanelTitle,
  isFocusableMenuItem,
  lastEnabledMenuIndex,
  stepMenuHighlightIndex,
  type ContextMenuActionItem,
  type ContextMenuIconId,
  type ContextMenuPanelId,
  type ContextMenuTargetKind,
} from '../../lib/explorerContextMenuLogic';
import type {
  ExplorerSortBy,
  ExplorerSortDir,
  ExplorerStandaloneViewMode,
  FileEntry,
} from '../../lib/fileExplorerLogic';
import type { ContextMenuExtras, ExplorerTagDef } from '../../lib/ipc';
import {
  AppsGridIcon,
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CopyIcon,
  ExternalWindowIcon,
  EyeIcon,
  FileArchiveIcon,
  FileCodeIcon,
  FileSvg,
  FolderPlusIcon,
  FolderSvg,
  LockIcon,
  PasteIcon,
  PinIcon,
  RefreshIcon,
  RenameIcon,
  ScissorsIcon,
  ShieldIcon,
  TerminalIcon,
  TrashIcon,
  UnpinIcon,
} from '../Icons';

export interface ExplorerContextMenuProps {
  anchorX: number;
  anchorY: number;
  targetKind: ContextMenuTargetKind;
  dirPath: string;
  entries: readonly FileEntry[];
  hasClipboardFiles: boolean;
  dualPane: boolean;
  isPinnedFolder: boolean;
  showHidden: boolean;
  sortBy: ExplorerSortBy;
  sortDir: ExplorerSortDir;
  viewMode: ExplorerStandaloneViewMode;
  extras: ContextMenuExtras | null;
  extrasLoading: boolean;
  onAction: (item: ContextMenuActionItem) => void;
  onClose: () => void;
  /** Optional Story 2.5 extension slot — strictly omitted from menu when undefined. */
  onQuickLook?: (entry: FileEntry) => void;
  /** Optional Story 3.4 extension slot — strictly omitted from menu when undefined. */
  onInspectLock?: (paths: string[]) => void;
  /** Finder-style colored tags picker row (hidden when undefined). */
  tagDefs?: readonly ExplorerTagDef[];
  selectedTagIds?: ReadonlySet<string>;
  mixedTagIds?: ReadonlySet<string>;
  onToggleTag?: (tagId: string) => void;
}

const InfoCircleGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <circle cx="12" cy="12" r="9" />
    <line x1="12" y1="16" x2="12" y2="12" />
    <line x1="12" y1="8" x2="12.01" y2="8" />
  </svg>
);

const PathLinkGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M10 13a5 5 0 0 0 7.07 0l2.12-2.12a5 5 0 0 0-7.07-7.07L10.5 5.4" />
    <path d="M14 11a5 5 0 0 0-7.07 0L4.8 13.12a5 5 0 0 0 7.07 7.07l1.6-1.6" />
  </svg>
);

const UnzipGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4" />
    <polyline points="8 9 12 5 16 9" />
    <line x1="12" y1="5" x2="12" y2="16" />
  </svg>
);

const DualPaneCopyGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="12" y1="4" x2="12" y2="20" />
    <polyline points="14.5 9.5 17 12 14.5 14.5" />
  </svg>
);

const SortLinesGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <line x1="4" y1="7" x2="16" y2="7" />
    <line x1="4" y1="12" x2="13" y2="12" />
    <line x1="4" y1="17" x2="10" y2="17" />
    <polyline points="17 14 19.5 16.5 22 14" />
    <line x1="19.5" y1="7" x2="19.5" y2="16.5" />
  </svg>
);

const ShellExtGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="3" y1="9" x2="21" y2="9" />
    <circle cx="7" cy="6.5" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="10" cy="6.5" r="0.8" fill="currentColor" stroke="none" />
  </svg>
);

const FileNewGlyph: React.FC = () => (
  <svg
    className="ic14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
    <polyline points="14 2 14 8 20 8" />
    <line x1="12" y1="11.5" x2="12" y2="17.5" />
    <line x1="9" y1="14.5" x2="15" y2="14.5" />
  </svg>
);

function renderContextIcon(item: ContextMenuActionItem): React.ReactNode {
  if (item.iconData) {
    return <img src={item.iconData} alt="" className="exp-ctx-app-icon" draggable={false} />;
  }
  if (item.checked) {
    return <CheckIcon className="ic14 exp-ctx-check" />;
  }
  const icon: ContextMenuIconId | undefined = item.icon;
  switch (icon) {
    case 'open':
      return <ExternalWindowIcon className="ic14" />;
    case 'tab':
      return <FolderSvg className="ic14" />;
    case 'admin':
      return <ShieldIcon className="ic14" />;
    case 'open-with':
      return <AppsGridIcon className="ic14" />;
    case 'code':
      return <FileCodeIcon className="ic14" />;
    case 'shell':
      return <ShellExtGlyph />;
    case 'cut':
      return <ScissorsIcon className="ic14" />;
    case 'copy':
      return <CopyIcon className="ic14" />;
    case 'paste':
      return <PasteIcon className="ic14" />;
    case 'rename':
      return <RenameIcon className="ic14" />;
    case 'zip':
      return <FileArchiveIcon className="ic14" />;
    case 'unzip':
      return <UnzipGlyph />;
    case 'path':
      return <PathLinkGlyph />;
    case 'terminal':
      return <TerminalIcon className="ic14" />;
    case 'pin':
      return <PinIcon className="ic14" />;
    case 'unpin':
      return <UnpinIcon className="ic14" />;
    case 'pane':
      return <DualPaneCopyGlyph />;
    case 'properties':
      return <InfoCircleGlyph />;
    case 'trash':
      return <TrashIcon className="ic14" />;
    case 'native':
      return <ShellExtGlyph />;
    case 'folder-plus':
      return <FolderPlusIcon className="ic14" />;
    case 'file-plus':
      return <FileNewGlyph />;
    case 'refresh':
      return <RefreshIcon className="ic14" />;
    case 'sort':
      return <SortLinesGlyph />;
    case 'view':
      return <AppsGridIcon className="ic14" />;
    case 'hidden':
      return <EyeIcon className="ic14" />;
    case 'explorer':
      return <ExternalWindowIcon className="ic14" />;
    case 'eye':
      return <EyeIcon className="ic14" />;
    case 'lock':
      return <LockIcon className="ic14" />;
    case 'check':
      return <CheckIcon className="ic14" />;
    default:
      return <FileSvg className="ic14" />;
  }
}

export const ExplorerContextMenu: React.FC<ExplorerContextMenuProps> = ({
  anchorX,
  anchorY,
  targetKind,
  dirPath,
  entries,
  hasClipboardFiles,
  dualPane,
  isPinnedFolder,
  showHidden,
  sortBy,
  sortDir,
  viewMode,
  extras,
  extrasLoading,
  onAction,
  onClose,
  onQuickLook,
  onInspectLock,
  tagDefs,
  selectedTagIds,
  mixedTagIds,
  onToggleTag,
}) => {
  const menuRef = useRef<HTMLDivElement>(null);
  const rowRefs = useRef<Map<number, HTMLButtonElement | null>>(new Map());
  const returnFocusIdRef = useRef<string | null>(null);

  const [panel, setPanel] = useState<ContextMenuPanelId>('root');
  const [highlightIndex, setHighlightIndex] = useState<number>(-1);
  const [trackMetrics, setTrackMetrics] = useState<{
    y: number;
    height: number;
    visible: boolean;
  }>({ y: 0, height: 32, visible: false });

  const [pos, setPos] = useState<{ x: number; y: number }>(() => {
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const vh = typeof window !== 'undefined' ? Math.max(200, window.innerHeight - 36) : 764;
    const clamped = clampContextMenuPosition({
      anchorX,
      anchorY,
      menuWidth: 276,
      menuHeight: 360,
      viewportWidth: vw,
      viewportHeight: vh,
      margin: 8,
    });
    return { x: clamped.x, y: clamped.y };
  });

  const supportsTags = Boolean(tagDefs && tagDefs.length > 0 && onToggleTag);

  const items = useMemo(
    () =>
      buildExplorerContextMenuItems({
        targetKind,
        dirPath,
        entries,
        hasClipboardFiles,
        dualPane,
        isPinnedFolder,
        showHidden,
        sortBy,
        sortDir,
        viewMode,
        extras,
        extrasLoading,
        panel,
        supportsQuickLook: Boolean(onQuickLook),
        supportsLockInspector: Boolean(onInspectLock),
        supportsTags,
      }),
    [
      targetKind,
      dirPath,
      entries,
      hasClipboardFiles,
      dualPane,
      isPinnedFolder,
      showHidden,
      sortBy,
      sortDir,
      viewMode,
      extras,
      extrasLoading,
      panel,
      onQuickLook,
      onInspectLock,
      supportsTags,
    ],
  );

  // Reset sub-panel if anchor target changes
  useEffect(() => {
    setPanel('root');
    setHighlightIndex(-1);
    returnFocusIdRef.current = null;
  }, [anchorX, anchorY, targetKind, dirPath]);

  // Focus menu container on open and sub-panel transitions so keys never drop to document.body
  useEffect(() => {
    menuRef.current?.focus({ preventScroll: true });
  }, [panel, anchorX, anchorY]);

  // Re-clamp menu cleanly whenever size changes (initial open, async Shell verb hydration, sub-panel switch)
  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el || typeof window === 'undefined') return;
    const rect = el.getBoundingClientRect();
    const mw = Math.max(220, Math.ceil(rect.width || el.offsetWidth || 276));
    const mh = Math.max(64, Math.ceil(rect.height || el.offsetHeight || 280));
    const clamped = clampContextMenuPosition({
      anchorX,
      anchorY,
      menuWidth: mw,
      menuHeight: mh,
      viewportWidth: window.innerWidth,
      viewportHeight: Math.max(200, window.innerHeight - 36),
      margin: 8,
    });
    setPos((prev) => (prev.x === clamped.x && prev.y === clamped.y ? prev : { x: clamped.x, y: clamped.y }));
  }, [anchorX, anchorY, panel, items.length, extrasLoading]);

  // Synchronize single sliding highlight track geometry with hovered/keyboard-selected row
  useLayoutEffect(() => {
    if (highlightIndex < 0 || highlightIndex >= items.length) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const item = items[highlightIndex];
    if (!isFocusableMenuItem(item)) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const rowEl = rowRefs.current.get(highlightIndex);
    if (!rowEl) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const nextY = computeSlidingTrackOffset(rowEl.offsetTop);
    const nextH = Math.max(28, Math.round(rowEl.offsetHeight));
    setTrackMetrics((prev) =>
      prev.visible && prev.y === nextY && prev.height === nextH
        ? prev
        : { y: nextY, height: nextH, visible: true },
    );
  }, [highlightIndex, items, panel]);

  const enterSubPanel = useCallback(
    (sub: Exclude<ContextMenuPanelId, 'root'>, triggerId: string, keyboardMode: boolean) => {
      returnFocusIdRef.current = triggerId;
      setPanel(sub);
      if (keyboardMode) {
        const subItems = buildExplorerContextMenuItems({
          targetKind,
          dirPath,
          entries,
          hasClipboardFiles,
          dualPane,
          isPinnedFolder,
          showHidden,
          sortBy,
          sortDir,
          viewMode,
          extras,
          extrasLoading,
          panel: sub,
          supportsQuickLook: Boolean(onQuickLook),
          supportsLockInspector: Boolean(onInspectLock),
          supportsTags,
        });
        setHighlightIndex(firstEnabledMenuIndex(subItems));
      } else {
        setHighlightIndex(-1);
      }
    },
    [
      targetKind,
      dirPath,
      entries,
      hasClipboardFiles,
      dualPane,
      isPinnedFolder,
      showHidden,
      sortBy,
      sortDir,
      viewMode,
      extras,
      extrasLoading,
      onQuickLook,
      onInspectLock,
      supportsTags,
    ],
  );

  const returnToRoot = useCallback(
    (restoreKeyboardFocus: boolean) => {
      setPanel('root');
      if (restoreKeyboardFocus && returnFocusIdRef.current) {
        const triggerId = returnFocusIdRef.current;
        requestAnimationFrame(() => {
          const rootItems = buildExplorerContextMenuItems({
            targetKind,
            dirPath,
            entries,
            hasClipboardFiles,
            dualPane,
            isPinnedFolder,
            showHidden,
            sortBy,
            sortDir,
            viewMode,
            extras,
            extrasLoading,
            panel: 'root',
            supportsQuickLook: Boolean(onQuickLook),
            supportsLockInspector: Boolean(onInspectLock),
            supportsTags,
          });
          const idx = rootItems.findIndex((it) => it.id === triggerId);
          setHighlightIndex(idx >= 0 ? idx : firstEnabledMenuIndex(rootItems));
        });
      } else {
        setHighlightIndex(-1);
      }
    },
    [
      targetKind,
      dirPath,
      entries,
      hasClipboardFiles,
      dualPane,
      isPinnedFolder,
      showHidden,
      sortBy,
      sortDir,
      viewMode,
      extras,
      extrasLoading,
      onQuickLook,
      onInspectLock,
      supportsTags,
    ],
  );

  const triggerItem = useCallback(
    (item: ContextMenuActionItem, viaKeyboard: boolean) => {
      if (item.disabled) return;
      if (item.submenu) {
        enterSubPanel(item.submenu, item.id, viaKeyboard);
        return;
      }
      if (item.id === 'quick-look' && onQuickLook && entries.length === 1) {
        onQuickLook(entries[0]);
        onClose();
        return;
      }
      if (item.id === 'inspect-lock' && onInspectLock && entries.length > 0) {
        onInspectLock(entries.map((e) => e.path));
        onClose();
        return;
      }
      onAction(item);
    },
    [enterSubPanel, onQuickLook, onInspectLock, entries, onAction, onClose],
  );

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLDivElement>) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        e.nativeEvent.stopImmediatePropagation();
        if (panel !== 'root') {
          returnToRoot(true);
        } else {
          onClose();
        }
        return;
      }

      if (e.key === 'ArrowDown') {
        e.preventDefault();
        e.stopPropagation();
        const nextIdx = stepMenuHighlightIndex(items, highlightIndex, 1);
        setHighlightIndex(nextIdx);
        rowRefs.current.get(nextIdx)?.scrollIntoView?.({ block: 'nearest' });
        return;
      }

      if (e.key === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        const nextIdx = stepMenuHighlightIndex(items, highlightIndex, -1);
        setHighlightIndex(nextIdx);
        rowRefs.current.get(nextIdx)?.scrollIntoView?.({ block: 'nearest' });
        return;
      }

      if (e.key === 'Home') {
        e.preventDefault();
        e.stopPropagation();
        const nextIdx = firstEnabledMenuIndex(items);
        setHighlightIndex(nextIdx);
        rowRefs.current.get(nextIdx)?.scrollIntoView?.({ block: 'nearest' });
        return;
      }

      if (e.key === 'End') {
        e.preventDefault();
        e.stopPropagation();
        const nextIdx = lastEnabledMenuIndex(items);
        setHighlightIndex(nextIdx);
        rowRefs.current.get(nextIdx)?.scrollIntoView?.({ block: 'nearest' });
        return;
      }

      if (e.key === 'ArrowRight') {
        const cur = items[highlightIndex];
        if (isFocusableMenuItem(cur) && cur.submenu) {
          e.preventDefault();
          e.stopPropagation();
          enterSubPanel(cur.submenu, cur.id, true);
        }
        return;
      }

      if (e.key === 'ArrowLeft' || e.key === 'Backspace') {
        if (panel !== 'root') {
          e.preventDefault();
          e.stopPropagation();
          returnToRoot(true);
        }
        return;
      }

      if (e.key === 'Enter' || e.key === ' ') {
        const cur = items[highlightIndex];
        if (isFocusableMenuItem(cur)) {
          e.preventDefault();
          e.stopPropagation();
          triggerItem(cur, true);
        }
      }
    },
    [panel, items, highlightIndex, returnToRoot, onClose, enterSubPanel, triggerItem],
  );

  const highlightedItem =
    highlightIndex >= 0 && highlightIndex < items.length ? items[highlightIndex] : null;
  const trackIsDanger =
    highlightedItem?.kind === 'action' && highlightedItem.tone === 'danger';

  return (
    <div
      ref={menuRef}
      role="menu"
      tabIndex={-1}
      aria-label="Контекстное меню Проводника"
      data-explorer-context-menu="true"
      data-ctx-panel={panel}
      data-ctx-target={targetKind}
      className="exp-ctx-menu"
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
      onKeyDown={handleKeyDown}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
      onMouseDown={(e) => {
        e.stopPropagation();
      }}
      onPointerDown={(e) => {
        e.stopPropagation();
      }}
    >
      {panel !== 'root' && (
        <>
          <button
            type="button"
            className="exp-ctx-subhead"
            data-ctx-back="true"
            onClick={() => returnToRoot(false)}
          >
            <span className="exp-ctx-subhead-back">
              <ChevronLeftIcon className="ic14" />
              <span>Назад</span>
            </span>
            <span className="exp-ctx-subhead-title">{getContextMenuPanelTitle(panel)}</span>
          </button>
          <div className="exp-ctx-sep" role="separator" />
        </>
      )}

      <div
        className="exp-ctx-inner"
        onMouseLeave={() => {
          setHighlightIndex(-1);
        }}
      >
        <div
          className={`exp-ctx-track${trackIsDanger ? ' is-danger' : ''}`}
          data-ctx-track="true"
          data-track-y={trackMetrics.y}
          aria-hidden="true"
          style={{
            height: `${trackMetrics.height}px`,
            transform: `translate3d(0, ${trackMetrics.y}px, 0)`,
            opacity: trackMetrics.visible ? 1 : 0,
          }}
        />

        {items.map((item, idx) => {
          if (item.kind === 'separator') {
            return <div key={item.id} className="exp-ctx-sep" role="separator" />;
          }

          if (item.kind === 'tags') {
            return (
              <div
                key={item.id}
                className="exp-ctx-tags-row"
                role="group"
                aria-label="Теги"
                data-ctx-action={item.id}
                onMouseEnter={() => setHighlightIndex(-1)}
              >
                <span className="exp-ctx-tags-label">Теги</span>
                <div className="exp-ctx-tags-dots">
                  {(tagDefs ?? []).map((tag) => {
                    const isApplied = Boolean(selectedTagIds?.has(tag.id));
                    const isMixed = !isApplied && Boolean(mixedTagIds?.has(tag.id));
                    return (
                      <button
                        key={tag.id}
                        type="button"
                        className={`exp-ctx-tag-btn${isApplied ? ' is-applied' : ''}${isMixed ? ' is-mixed' : ''}`}
                        data-ctx-tag-id={tag.id}
                        title={
                          isApplied
                            ? `Снять тег «${tag.label}»`
                            : `Назначить тег «${tag.label}»`
                        }
                        aria-label={tag.label}
                        aria-pressed={isApplied}
                        onClick={() => onToggleTag?.(tag.id)}
                      >
                        <span
                          className="exp-ctx-tag-dot"
                          style={{ backgroundColor: tag.color }}
                          aria-hidden="true"
                        />
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          }

          const isHighlighted = idx === highlightIndex && !item.disabled;
          const toneClass =
            item.tone === 'danger'
              ? ' is-danger'
              : item.tone === 'muted'
                ? ' is-muted'
                : '';

          return (
            <button
              key={item.id}
              ref={(el) => {
                if (el) rowRefs.current.set(idx, el);
                else rowRefs.current.delete(idx);
              }}
              type="button"
              role={item.checked !== undefined ? 'menuitemcheckbox' : 'menuitem'}
              aria-checked={item.checked !== undefined ? item.checked : undefined}
              aria-haspopup={item.submenu ? 'menu' : undefined}
              data-ctx-action={item.id}
              className={`exp-ctx-item${toneClass}${isHighlighted ? ' is-highlighted' : ''}${item.checked ? ' is-checked' : ''}`}
              disabled={item.disabled}
              onMouseEnter={() => {
                if (!item.disabled) setHighlightIndex(idx);
              }}
              onClick={() => triggerItem(item, false)}
            >
              <span className="exp-ctx-item-left">
                <span className="exp-ctx-icon" aria-hidden="true">
                  {renderContextIcon(item)}
                </span>
                <span className="exp-ctx-label">{item.label}</span>
              </span>

              <span className="exp-ctx-item-right">
                {item.badge && <span className="exp-ctx-shell-tag">{item.badge}</span>}
                {item.shortcut && <span className="exp-ctx-key">{item.shortcut}</span>}
                {item.submenu && <ChevronRightIcon className="ic12 exp-ctx-chev" />}
              </span>
            </button>
          );
        })}

        {extrasLoading && panel === 'root' && targetKind === 'item' && (
          <div className="exp-ctx-hydrating" aria-live="polite">
            Загрузка расширений…
          </div>
        )}
      </div>
    </div>
  );
};
