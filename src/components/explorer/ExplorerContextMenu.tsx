import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  buildExplorerContextMenuItems,
  getContextMenuPanelTitle,
  type ContextMenuActionItem,
  type ContextMenuItem,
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
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import {
  AppsGridIcon,
  CheckIcon,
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
import { UnifiedContextMenu, type UnifiedContextEntry } from '../UnifiedContextMenu';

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
  phase?: PresencePhase;
  keyboardEnabled?: boolean;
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
      return item.checked === false ? null : <FileSvg className="ic14" />;
  }
}

export function resolveExplorerMenuInitialFocusId(
  panel: ContextMenuPanelId,
  items: readonly ContextMenuItem[],
  rootInitialFocusId: string | null,
): string | null {
  if (panel !== 'root') {
    const firstEnabled = items.find(
      (it): it is ContextMenuActionItem => it.kind === 'action' && !it.disabled,
    );
    return firstEnabled?.id ?? null;
  }
  return rootInitialFocusId;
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
  phase = 'open',
  keyboardEnabled = true,
  onQuickLook,
  onInspectLock,
  tagDefs,
  selectedTagIds,
  mixedTagIds,
  onToggleTag,
}) => {
  const returnFocusIdRef = useRef<string | null>(null);
  const [panel, setPanel] = useState<ContextMenuPanelId>('root');
  const [initialFocusId, setInitialFocusId] = useState<string | null>(null);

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

  // Reset sub-panel whenever the anchor target changes
  useEffect(() => {
    setPanel('root');
    setInitialFocusId(null);
    returnFocusIdRef.current = null;
  }, [anchorX, anchorY, targetKind, dirPath]);

  const enterSubPanel = useCallback(
    (sub: Exclude<ContextMenuPanelId, 'root'>, triggerId: string) => {
      returnFocusIdRef.current = triggerId;
      setInitialFocusId(null);
      setPanel(sub);
    },
    [],
  );

  const returnToRoot = useCallback(() => {
    const focusTarget = returnFocusIdRef.current;
    setPanel('root');
    setInitialFocusId(focusTarget);
  }, []);

  const triggerItem = useCallback(
    (item: ContextMenuActionItem) => {
      if (item.disabled) return;
      if (item.submenu) {
        enterSubPanel(item.submenu, item.id);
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

  const unifiedEntries = useMemo<UnifiedContextEntry[]>(() => {
    return items.map((item): UnifiedContextEntry => {
      if (item.kind === 'separator') {
        return { kind: 'separator', id: item.id };
      }
      if (item.kind === 'tags') {
        return {
          kind: 'custom',
          id: item.id,
          render: () => (
            <div
              className="exp-ctx-tags-row"
              role="group"
              aria-label="Теги"
              data-ctx-action={item.id}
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
          ),
        };
      }

      return {
        kind: 'item',
        id: item.id,
        label: item.label,
        icon: item.iconData ? undefined : renderContextIcon(item),
        iconData: item.iconData,
        badge: item.badge,
        hint: item.shortcut,
        tone: item.tone,
        danger: item.tone === 'danger',
        disabled: item.disabled,
        checked: item.checked,
        hasSubmenu: Boolean(item.submenu),
        dataAction: item.id,
        onSelect: () => triggerItem(item),
      };
    });
  }, [items, tagDefs, selectedTagIds, mixedTagIds, onToggleTag, triggerItem]);

  const effectiveInitialFocusId = useMemo(
    () => resolveExplorerMenuInitialFocusId(panel, items, initialFocusId),
    [panel, items, initialFocusId],
  );

  return (
    <UnifiedContextMenu
      mode="floating"
      phase={phase}
      keyboardEnabled={keyboardEnabled}
      slidingTrack
      anchorX={anchorX}
      anchorY={anchorY}
      viewportBottomInset={36}
      menuWidth={276}
      className="exp-ctx-menu"
      ariaLabel="Контекстное меню Проводника"
      subheadTitle={panel !== 'root' ? getContextMenuPanelTitle(panel) : undefined}
      onSubheadBack={panel !== 'root' ? returnToRoot : undefined}
      entries={unifiedEntries}
      initialFocusId={effectiveInitialFocusId}
      resetKey={`${anchorX}:${anchorY}:${targetKind}:${dirPath}:${panel}`}
      rootDataAttrs={{
        'data-explorer-context-menu': 'true',
        'data-ctx-panel': panel,
        'data-ctx-target': targetKind,
      }}
      footer={
        extrasLoading && panel === 'root' && targetKind === 'item' ? (
          <div className="exp-ctx-hydrating" aria-live="polite">
            Загрузка расширений…
          </div>
        ) : undefined
      }
      onClose={onClose}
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
    />
  );
};
