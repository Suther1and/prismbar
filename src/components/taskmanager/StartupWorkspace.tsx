import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  clampContextMenuPosition,
  computeSlidingTrackOffset,
  firstEnabledMenuIndex,
  lastEnabledMenuIndex,
  stepMenuHighlightIndex,
  type ContextMenuActionItem,
  type ContextMenuItem,
} from '../../lib/explorerContextMenuLogic';
import type { StartupEntry, StartupListSnapshot, StartupScope } from '../../lib/ipc';
import {
  computeStartupFilterCounts,
  filterAndSortStartupEntries,
  formatStartupImpactRu,
  formatStartupSourceBadgeRu,
  formatStartupSourceDetailTitleRu,
  STARTUP_FILTER_OPTIONS,
  type StartupFilterTab,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon } from '../Icons';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';

export type StartupContextActionId =
  | 'toggle'
  | 'open-location'
  | 'open-source'
  | 'edit-args'
  | 'copy-path'
  | 'delete';

export interface StartupWorkspaceProps {
  snapshot: StartupListSnapshot | null;
  loading: boolean;
  searchQuery: string;
  onClearSearch: () => void;
  dragOverActive: boolean;
  busyEntryIds: ReadonlySet<string>;
  cleaningBroken: boolean;
  addingProgram: boolean;
  iconMap: Record<string, string>;
  previewOverlay?: 'ctx' | 'edit' | 'delete' | null;
  onRefresh: () => void;
  onToggleEntry: (entry: StartupEntry, nextEnabled: boolean) => void;
  onEditEntryArgs: (entry: StartupEntry, nextArgs: string) => Promise<boolean>;
  onDeleteEntry: (entry: StartupEntry) => Promise<boolean>;
  onCleanBrokenEntries: (entries: StartupEntry[]) => void;
  onAcknowledgeNew: () => void;
  onOpenStartupFolder: (scope: StartupScope) => void;
  onOpenEntryLocation: (entry: StartupEntry) => void;
  onOpenEntrySource: (entry: StartupEntry) => void;
  onPickProgram: () => void;
  onCopyText: (value: string, label: string) => void;
  onModalStateChange?: (open: boolean) => void;
  onContextMenuStateChange?: (open: boolean) => void;
  resetOverlaySignal?: number;
  forceResetOverlaySignal?: number;
}

const FolderGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M3 6a2 2 0 0 1 2-2h4.6l2 2.4H19a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6z" strokeLinejoin="round" />
  </svg>
);

const PlusGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
    <line x1="12" y1="5" x2="12" y2="19" strokeLinecap="round" />
    <line x1="5" y1="12" x2="19" y2="12" strokeLinecap="round" />
  </svg>
);

const RefreshGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <polyline points="23 4 23 10 17 10" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const ChevronDownGlyph: React.FC = () => (
  <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" aria-hidden="true">
    <polyline points="6 9 12 15 18 9" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const PowerGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M12 2v10" strokeLinecap="round" />
    <path d="M18.4 6.6a9 9 0 1 1-12.77.04" strokeLinecap="round" />
  </svg>
);

const SourceGlyph: React.FC<{ kind: string }> = ({ kind }) => {
  if (kind === 'folder') {
    return (
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />
      </svg>
    );
  }
  if (kind === 'task') {
    return (
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
        <circle cx="12" cy="12" r="9" />
        <polyline points="12 7 12 12 15.5 14" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
      <rect x="4" y="4" width="16" height="16" rx="3" />
      <path d="M8 9h8M8 13h5M8 17h3" strokeLinecap="round" />
    </svg>
  );
};

const EditGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M12 20h9" strokeLinecap="round" />
    <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" strokeLinejoin="round" />
  </svg>
);

const CopyGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  </svg>
);

const TrashGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <polyline points="3 6 5 6 21 6" strokeLinecap="round" />
    <path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" />
    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
  </svg>
);

const DotsGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    <circle cx="5" cy="12" r="1.8" />
    <circle cx="12" cy="12" r="1.8" />
    <circle cx="19" cy="12" r="1.8" />
  </svg>
);

function renderContextActionIcon(id: StartupContextActionId, kind: string): React.ReactNode {
  switch (id) {
    case 'toggle':
      return <PowerGlyph />;
    case 'open-location':
      return <FolderGlyph />;
    case 'open-source':
      return <SourceGlyph kind={kind} />;
    case 'edit-args':
      return <EditGlyph />;
    case 'copy-path':
      return <CopyGlyph />;
    case 'delete':
      return <TrashGlyph />;
  }
}

interface StartupContextMenuProps {
  anchorX: number;
  anchorY: number;
  entry: StartupEntry;
  onAction: (action: StartupContextActionId) => void;
  onClose: () => void;
}

const StartupContextMenu: React.FC<StartupContextMenuProps> = ({
  anchorX,
  anchorY,
  entry,
  onAction,
  onClose,
}) => {
  const menuRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<Map<number, HTMLButtonElement | null>>(new Map());
  const [highlightIndex, setHighlightIndex] = useState<number>(-1);
  const [trackMetrics, setTrackMetrics] = useState<{
    y: number;
    height: number;
    visible: boolean;
  }>({ y: 0, height: 32, visible: false });

  const openSourceLabel =
    entry.sourceKind === 'folder'
      ? 'Открыть источник (Папка)'
      : entry.sourceKind === 'registry'
        ? 'Открыть источник (Реестр)'
        : 'Открыть источник (Планировщик)';

  const items = useMemo<ContextMenuItem[]>(() => {
    return [
      {
        kind: 'action',
        id: 'toggle',
        label: entry.enabled ? 'Отключить в автозагрузке' : 'Включить в автозагрузке',
      },
      {
        kind: 'action',
        id: 'open-location',
        label: 'Открыть расположение файла',
        disabled: !entry.canOpenLocation,
      },
      {
        kind: 'action',
        id: 'open-source',
        label: openSourceLabel,
      },
      { kind: 'separator', id: 'sep-edit' },
      {
        kind: 'action',
        id: 'edit-args',
        label: 'Изменить аргументы…',
        disabled: !entry.canEditArgs,
      },
      {
        kind: 'action',
        id: 'copy-path',
        label: 'Копировать путь',
        disabled: !entry.rawCommand && !entry.targetPath,
      },
      { kind: 'separator', id: 'sep-danger' },
      {
        kind: 'action',
        id: 'delete',
        label: entry.isBroken ? 'Очистить битую запись' : 'Удалить запись',
        tone: 'danger',
      },
    ];
  }, [entry, openSourceLabel]);

  const [pos, setPos] = useState<{ x: number; y: number }>(() => {
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 720;
    const clamped = clampContextMenuPosition({
      anchorX,
      anchorY,
      menuWidth: 274,
      menuHeight: 286,
      viewportWidth: vw,
      viewportHeight: vh,
      margin: 8,
    });
    return { x: clamped.x, y: clamped.y };
  });

  useEffect(() => {
    menuRef.current?.focus({ preventScroll: true });
    setHighlightIndex(-1);
  }, [anchorX, anchorY, entry.id]);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el || typeof window === 'undefined') return;
    const rect = el.getBoundingClientRect();
    const mw = Math.max(248, Math.ceil(rect.width || el.offsetWidth || 274));
    const mh = Math.max(120, Math.ceil(rect.height || el.offsetHeight || 280));
    const clamped = clampContextMenuPosition({
      anchorX,
      anchorY,
      menuWidth: mw,
      menuHeight: mh,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      margin: 8,
    });
    setPos((prev) =>
      prev.x === clamped.x && prev.y === clamped.y ? prev : { x: clamped.x, y: clamped.y },
    );
  }, [anchorX, anchorY, items.length]);

  useLayoutEffect(() => {
    if (highlightIndex < 0 || highlightIndex >= items.length) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const item = items[highlightIndex];
    if (!item || item.kind !== 'action' || item.disabled) {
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
    setTrackMetrics({ y: nextY, height: nextH, visible: true });
  }, [highlightIndex, items]);

  useEffect(() => {
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    const onBlur = () => onClose();
    window.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('blur', onBlur);
    };
  }, [onClose]);

  const highlightedAction =
    highlightIndex >= 0 && items[highlightIndex]?.kind === 'action'
      ? (items[highlightIndex] as ContextMenuActionItem)
      : null;

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setHighlightIndex((cur) => stepMenuHighlightIndex(items, cur, 1));
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      setHighlightIndex((cur) => stepMenuHighlightIndex(items, cur, -1));
      return;
    }
    if (e.key === 'Home') {
      e.preventDefault();
      setHighlightIndex(firstEnabledMenuIndex(items));
      return;
    }
    if (e.key === 'End') {
      e.preventDefault();
      setHighlightIndex(lastEnabledMenuIndex(items));
      return;
    }
    if (e.key === 'Enter' && highlightedAction && !highlightedAction.disabled) {
      e.preventDefault();
      onAction(highlightedAction.id as StartupContextActionId);
      onClose();
    }
  };

  return (
    <div
      ref={menuRef}
      className="tm-ctx-menu"
      role="menu"
      tabIndex={-1}
      aria-label={`Действия для ${entry.name}`}
      data-startup-context-menu="true"
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
      onKeyDown={handleKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="tm-ctx-header">
        <span className="tm-ctx-title">{entry.name}</span>
        <span className="tm-ctx-pid">{formatStartupSourceBadgeRu(entry)}</span>
      </div>

      <div className="tm-ctx-inner" onMouseLeave={() => setHighlightIndex(-1)}>
        <div
          className={`tm-ctx-track${highlightedAction?.tone === 'danger' ? ' is-danger' : ''}`}
          aria-hidden="true"
          style={{
            height: `${trackMetrics.height}px`,
            opacity: trackMetrics.visible ? 1 : 0,
            transform: `translate3d(0, ${trackMetrics.y}px, 0)`,
          }}
        />

        {items.map((item, idx) => {
          if (item.kind === 'separator') {
            return <div key={item.id} className="tm-ctx-sep" role="separator" />;
          }
          const isDanger = item.tone === 'danger';
          const isHighlighted = highlightIndex === idx;
          return (
            <button
              key={item.id}
              ref={(el) => {
                if (el) rowRefs.current.set(idx, el);
                else rowRefs.current.delete(idx);
              }}
              type="button"
              role="menuitem"
              className={`tm-ctx-item${isDanger ? ' is-danger' : ''}${
                isHighlighted ? ' is-highlighted' : ''
              }`}
              disabled={item.disabled}
              onMouseEnter={() => {
                if (!item.disabled) setHighlightIndex(idx);
              }}
              onClick={() => {
                if (item.disabled) return;
                onAction(item.id as StartupContextActionId);
                onClose();
              }}
            >
              <span className="tm-ctx-item-left">
                {renderContextActionIcon(item.id as StartupContextActionId, entry.sourceKind)}
                <span>{item.label}</span>
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
};

interface EditArgsModalProps {
  entry: StartupEntry;
  busy: boolean;
  onCancel: () => void;
  onSave: (nextArgs: string) => void;
}

const EditArgsModal: React.FC<EditArgsModalProps> = ({ entry, busy, onCancel, onSave }) => {
  const [argsDraft, setArgsDraft] = useState(entry.args);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    setArgsDraft(entry.args);
    requestAnimationFrame(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
  }, [entry]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (!busy) onCancel();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [busy, onCancel]);

  const previewCmd = useMemo(() => {
    const base = entry.targetPath.includes(' ')
      ? `"${entry.targetPath}"`
      : entry.targetPath;
    const trimmed = argsDraft.trim();
    return trimmed ? `${base} ${trimmed}` : base;
  }, [argsDraft, entry.targetPath]);

  return (
    <div
      className="tm-modal-backdrop"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !busy) onCancel();
      }}
    >
      <div
        className="tm-modal file-dialog-modal tm-startup-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="tmStartupEditTitle"
        data-startup-edit-modal="true"
      >
        <div className="tm-modal-head">
          <div className="tm-modal-head-text">
            <h2 id="tmStartupEditTitle" className="tm-modal-title">
              Аргументы запуска
            </h2>
            <span className="tm-modal-sub">
              {entry.name} · {formatStartupSourceBadgeRu(entry)}
            </span>
          </div>
          <button
            type="button"
            className="tm-drawer-close"
            aria-label="Закрыть диалог"
            disabled={busy}
            onClick={onCancel}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy) onSave(argsDraft.trim());
          }}
        >
          <div className="tm-modal-body">
            <div className="tm-startup-field">
              <span className="tm-startup-field-label">Исполняемый файл</span>
              <div className="tm-startup-readonly-path tm-mono" title={entry.targetPath}>
                {entry.targetPath || '—'}
              </div>
            </div>

            <label className="tm-startup-field">
              <span className="tm-startup-field-label">Аргументы командной строки</span>
              <input
                ref={inputRef}
                type="text"
                className="tm-input"
                value={argsDraft}
                disabled={busy}
                onChange={(e) => setArgsDraft(e.target.value)}
                placeholder="Например: --minimized --tray"
              />
            </label>

            <div className="tm-startup-field">
              <span className="tm-startup-field-label">Итоговая команда</span>
              <div className="tm-startup-preview-cmd tm-mono" title={previewCmd}>
                {previewCmd}
              </div>
            </div>
          </div>

          <div className="tm-modal-foot">
            <button
              type="button"
              className="tm-btn"
              disabled={busy}
              onClick={onCancel}
            >
              Отмена
            </button>
            <button
              type="submit"
              className="tm-btn tm-btn-primary"
              disabled={busy}
            >
              {busy ? 'Сохранение…' : 'Сохранить'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};

interface DeleteConfirmModalProps {
  entry: StartupEntry;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

const DeleteConfirmModal: React.FC<DeleteConfirmModalProps> = ({
  entry,
  busy,
  onCancel,
  onConfirm,
}) => {
  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    cancelBtnRef.current?.focus();
  }, [entry]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (!busy) onCancel();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [busy, onCancel]);

  return (
    <div
      className="tm-modal-backdrop"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !busy) onCancel();
      }}
    >
      <div
        className="tm-modal file-dialog-modal tm-startup-modal"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="tmStartupDeleteTitle"
        aria-describedby="tmStartupDeleteDesc"
        data-startup-delete-modal="true"
      >
        <div className="tm-modal-head">
          <div className="tm-modal-head-text">
            <h2 id="tmStartupDeleteTitle" className="tm-modal-title">
              Удалить запись из автозагрузки?
            </h2>
            <span className="tm-modal-sub">
              {entry.name} · {formatStartupSourceBadgeRu(entry)}
            </span>
          </div>
          <button
            type="button"
            className="tm-drawer-close"
            aria-label="Закрыть диалог"
            disabled={busy}
            onClick={onCancel}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <div id="tmStartupDeleteDesc" className="tm-modal-body">
          <p className="tm-modal-copy">
            Запись <strong>{entry.name}</strong> будет безвозвратно удалена из источника{' '}
            <span className="tm-mono">{entry.sourceLocation}</span>.
          </p>
          <p className="tm-modal-copy-muted">
            Если вы хотите временно приостановить запуск без потери параметров, используйте
            переключатель в строке — отключение полностью обратимо.
          </p>
        </div>

        <div className="tm-modal-foot">
          <button
            ref={cancelBtnRef}
            type="button"
            className="tm-btn"
            disabled={busy}
            onClick={onCancel}
          >
            Отмена
          </button>
          <button
            type="button"
            className="tm-btn tm-btn-danger"
            disabled={busy}
            onClick={onConfirm}
          >
            {busy ? 'Удаление…' : 'Удалить'}
          </button>
        </div>
      </div>
    </div>
  );
};

export const StartupWorkspace: React.FC<StartupWorkspaceProps> = ({
  snapshot,
  loading,
  searchQuery,
  onClearSearch,
  dragOverActive,
  busyEntryIds,
  cleaningBroken,
  addingProgram,
  iconMap,
  previewOverlay = null,
  onRefresh,
  onToggleEntry,
  onEditEntryArgs,
  onDeleteEntry,
  onCleanBrokenEntries,
  onAcknowledgeNew,
  onOpenStartupFolder,
  onOpenEntryLocation,
  onOpenEntrySource,
  onPickProgram,
  onCopyText,
  onModalStateChange,
  onContextMenuStateChange,
  resetOverlaySignal = 0,
  forceResetOverlaySignal = 0,
}) => {
  const [filterTab, setFilterTab] = useState<StartupFilterTab>('all');
  const [folderMenuOpen, setFolderMenuOpen] = useState(false);
  const [folderPopoverPos, setFolderPopoverPos] = useState<{ x: number; y: number } | null>(null);
  const folderSplitRef = useRef<HTMLDivElement | null>(null);
  const folderPopoverRef = useRef<HTMLDivElement | null>(null);

  const entries = snapshot?.entries ?? [];

  const [ctxState, setCtxState] = useState<{
    x: number;
    y: number;
    entry: StartupEntry;
  } | null>(() => {
    if (previewOverlay === 'ctx' && entries.length > 0) {
      return { x: 480, y: 210, entry: entries[0] };
    }
    return null;
  });

  const [editEntry, setEditEntry] = useState<StartupEntry | null>(() => {
    if (previewOverlay === 'edit' && entries.length > 0) {
      return entries.find((e) => e.canEditArgs) ?? entries[0];
    }
    return null;
  });

  const [deleteEntry, setDeleteEntry] = useState<StartupEntry | null>(() => {
    if (previewOverlay === 'delete' && entries.length > 0) {
      return entries.find((e) => !e.isBroken) ?? entries[0];
    }
    return null;
  });

  const [modalBusy, setModalBusy] = useState(false);
  const modalBusyRef = useRef(modalBusy);
  modalBusyRef.current = modalBusy;

  const onModalStateChangeRef = useRef(onModalStateChange);
  onModalStateChangeRef.current = onModalStateChange;
  const onContextMenuStateChangeRef = useRef(onContextMenuStateChange);
  onContextMenuStateChangeRef.current = onContextMenuStateChange;

  const hasLocalModal = editEntry !== null || deleteEntry !== null;
  useEffect(() => {
    onModalStateChange?.(hasLocalModal);
  }, [hasLocalModal, onModalStateChange]);

  const hasLocalContextMenu = ctxState !== null;
  useEffect(() => {
    onContextMenuStateChange?.(hasLocalContextMenu);
  }, [hasLocalContextMenu, onContextMenuStateChange]);

  useEffect(() => {
    return () => {
      onModalStateChangeRef.current?.(false);
      onContextMenuStateChangeRef.current?.(false);
    };
  }, []);

  const prevResetSignalRef = useRef(resetOverlaySignal);
  useEffect(() => {
    if (resetOverlaySignal === prevResetSignalRef.current) return;
    prevResetSignalRef.current = resetOverlaySignal;
    setCtxState(null);
    setFolderMenuOpen(false);
    if (!modalBusyRef.current) {
      setEditEntry(null);
      setDeleteEntry(null);
    }
  }, [resetOverlaySignal]);

  const prevForceResetSignalRef = useRef(forceResetOverlaySignal);
  useEffect(() => {
    if (forceResetOverlaySignal === prevForceResetSignalRef.current) return;
    prevForceResetSignalRef.current = forceResetOverlaySignal;
    setCtxState(null);
    setFolderMenuOpen(false);
    setEditEntry(null);
    setDeleteEntry(null);
  }, [forceResetOverlaySignal]);

  const computeFolderPopoverPos = useCallback(() => {
    const splitEl = folderSplitRef.current;
    if (!splitEl || typeof window === 'undefined') return null;
    const rect = splitEl.getBoundingClientRect();
    const popEl = folderPopoverRef.current;
    const menuWidth = Math.max(
      268,
      Math.ceil(popEl?.getBoundingClientRect().width || popEl?.offsetWidth || 280),
    );
    const menuHeight = Math.max(
      96,
      Math.ceil(popEl?.getBoundingClientRect().height || popEl?.offsetHeight || 112),
    );
    const toolbarLeft =
      splitEl.closest('.tm-startup-toolbar')?.getBoundingClientRect().left ?? 8;
    const rightAlignedX = Math.round(rect.right - menuWidth);
    const preferredAnchorX =
      rightAlignedX >= Math.max(8, Math.round(toolbarLeft))
        ? rightAlignedX
        : Math.round(rect.left);
    const clamped = clampContextMenuPosition({
      anchorX: preferredAnchorX,
      anchorY: Math.round(rect.bottom + 5),
      menuWidth,
      menuHeight,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      margin: 8,
    });
    return { x: clamped.x, y: clamped.y };
  }, []);

  useLayoutEffect(() => {
    if (!folderMenuOpen) {
      setFolderPopoverPos(null);
      return;
    }
    const next = computeFolderPopoverPos();
    if (next) {
      setFolderPopoverPos((prev) =>
        prev && prev.x === next.x && prev.y === next.y ? prev : next,
      );
    }
  }, [computeFolderPopoverPos, folderMenuOpen]);

  useEffect(() => {
    if (!folderMenuOpen) return;
    const onMouseDown = (e: MouseEvent) => {
      const target = e.target as Node;
      const inSplit = folderSplitRef.current?.contains(target) ?? false;
      const inPopover = folderPopoverRef.current?.contains(target) ?? false;
      if (!inSplit && !inPopover) {
        setFolderMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        setFolderMenuOpen(false);
      }
    };
    const onResize = () => {
      const next = computeFolderPopoverPos();
      if (next) {
        setFolderPopoverPos((prev) =>
          prev && prev.x === next.x && prev.y === next.y ? prev : next,
        );
      } else {
        setFolderMenuOpen(false);
      }
    };
    const onScroll = (e: Event) => {
      if (folderPopoverRef.current?.contains(e.target as Node)) return;
      setFolderMenuOpen(false);
    };
    window.addEventListener('mousedown', onMouseDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('resize', onResize);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('mousedown', onMouseDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('resize', onResize);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [computeFolderPopoverPos, folderMenuOpen]);

  const counts = useMemo(() => computeStartupFilterCounts(entries), [entries]);

  const segOptions = useMemo<readonly SegmentedOption<StartupFilterTab>[]>(
    () =>
      STARTUP_FILTER_OPTIONS.map((opt) => {
        const count =
          opt.value === 'all'
            ? counts.all
            : opt.value === 'folder'
              ? counts.folder
              : opt.value === 'registry'
                ? counts.registry
                : opt.value === 'task'
                  ? counts.task
                  : counts.system;
        return {
          value: opt.value,
          label: opt.value === 'all' ? `${opt.label} (${count})` : opt.label,
          title: `${opt.label}: ${count}`,
        };
      }),
    [counts.all, counts.folder, counts.registry, counts.system, counts.task],
  );

  const visibleEntries = useMemo(
    () => filterAndSortStartupEntries(entries, filterTab, searchQuery),
    [entries, filterTab, searchQuery],
  );

  const brokenEntries = useMemo(() => entries.filter((e) => e.isBroken), [entries]);

  const handleContextAction = useCallback(
    (entry: StartupEntry, action: StartupContextActionId) => {
      switch (action) {
        case 'toggle':
          onToggleEntry(entry, !entry.enabled);
          break;
        case 'open-location':
          onOpenEntryLocation(entry);
          break;
        case 'open-source':
          onOpenEntrySource(entry);
          break;
        case 'edit-args':
          setEditEntry(entry);
          break;
        case 'copy-path':
          onCopyText(entry.rawCommand || entry.targetPath, 'Путь запуска скопирован');
          break;
        case 'delete':
          if (entry.isBroken) {
            void onDeleteEntry(entry);
          } else {
            setDeleteEntry(entry);
          }
          break;
      }
    },
    [onCopyText, onDeleteEntry, onOpenEntryLocation, onOpenEntrySource, onToggleEntry],
  );

  const hasActiveFilter = filterTab !== 'all' || searchQuery.trim().length > 0;

  return (
    <div
      className={`tm-scroll tm-startup-scroll${dragOverActive ? ' is-drag-over' : ''}`}
      data-startup-workspace="true"
    >
      <div className="tm-stack tm-startup-stack">
        {/* TOP FILTER + ACTION BAR */}
        <div className="tm-startup-toolbar">
          <SegmentedControl
            options={segOptions}
            value={filterTab}
            onChange={setFilterTab}
            ariaLabel="Фильтр источников автозагрузки"
            compact
            className="tm-startup-seg"
          />

          <div className="tm-startup-actions">
            {counts.brokenCount > 0 && (
              <button
                type="button"
                className="tm-btn tm-btn-danger tm-btn-xs"
                disabled={cleaningBroken}
                onClick={() => onCleanBrokenEntries(brokenEntries)}
              >
                {cleaningBroken ? 'Очистка…' : `Очистить битые (${counts.brokenCount})`}
              </button>
            )}

            {counts.newCount > 0 && (
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                onClick={onAcknowledgeNew}
              >
                Сбросить метки
              </button>
            )}

            <div className="tm-startup-split" ref={folderSplitRef}>
              <button
                type="button"
                className="tm-btn tm-btn-xs tm-startup-split-main"
                title={snapshot?.userStartupFolder ?? 'Открыть папку автозагрузки пользователя'}
                onClick={() => onOpenStartupFolder('user')}
              >
                <FolderGlyph />
                <span className="tm-startup-folder-label">Открыть папку автозагрузки</span>
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-xs tm-startup-split-chev"
                aria-label="Выбрать папку автозагрузки"
                aria-expanded={folderMenuOpen}
                aria-haspopup="menu"
                onClick={() => setFolderMenuOpen((v) => !v)}
              >
                <ChevronDownGlyph />
              </button>

              {folderMenuOpen && (
                <div
                  ref={folderPopoverRef}
                  className="tm-startup-folder-popover"
                  role="menu"
                  style={
                    folderPopoverPos
                      ? { left: `${folderPopoverPos.x}px`, top: `${folderPopoverPos.y}px` }
                      : { left: '8px', top: '8px', visibility: 'hidden' }
                  }
                >
                  <button
                    type="button"
                    role="menuitem"
                    className="tm-startup-folder-opt"
                    onClick={() => {
                      setFolderMenuOpen(false);
                      onOpenStartupFolder('user');
                    }}
                  >
                    <span className="tm-startup-folder-opt-title">Папка · Пользователь</span>
                    <span className="tm-startup-folder-opt-sub tm-mono">
                      {snapshot?.userStartupFolder ?? 'Startup'}
                    </span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    className="tm-startup-folder-opt"
                    onClick={() => {
                      setFolderMenuOpen(false);
                      onOpenStartupFolder('system');
                    }}
                  >
                    <span className="tm-startup-folder-opt-title">Общая папка · Система</span>
                    <span className="tm-startup-folder-opt-sub tm-mono">
                      {snapshot?.commonStartupFolder ?? 'ProgramData\\...\\StartUp'}
                    </span>
                  </button>
                </div>
              )}
            </div>

            <button
              type="button"
              className="tm-btn tm-btn-primary tm-btn-xs"
              disabled={addingProgram}
              onClick={onPickProgram}
            >
              <PlusGlyph />
              <span>{addingProgram ? 'Добавление…' : 'Добавить программу'}</span>
            </button>

            <button
              type="button"
              className="tm-btn tm-btn-xs tm-startup-refresh-btn"
              title="Обновить список автозагрузки"
              aria-label="Обновить список автозагрузки"
              disabled={loading}
              onClick={onRefresh}
            >
              <RefreshGlyph />
            </button>
          </div>
        </div>

        {/* INBOUND OS DRAG-AND-DROP HIGHLIGHT BANNER (ONLY VISIBLE WHILE DRAGGING) */}
        {dragOverActive && (
          <div className="tm-startup-drop-banner" role="status" aria-live="polite">
            <PlusGlyph />
            <span>Отпустите файл .exe или ярлык .lnk, чтобы добавить программу в автозагрузку</span>
          </div>
        )}

        {/* MAIN STARTUP LIST CARD (WITH <70% WCAG SCRIM GUARD) */}
        <section
          className="tm-card tm-startup-list-card obs-scrim-surface"
          aria-label="Список программ автозагрузки"
        >
          {loading && entries.length === 0 ? (
            <div className="tm-startup-empty">
              <div className="tm-startup-empty-title">Сканирование источников автозагрузки…</div>
              <div className="tm-startup-empty-sub">
                Папки автозагрузки, реестр (HKCU / HKLM) и планировщик заданий
              </div>
            </div>
          ) : visibleEntries.length === 0 ? (
            <div className="tm-startup-empty">
              <span className="tm-startup-empty-icon" aria-hidden="true">
                <PowerGlyph />
              </span>
              <div className="tm-startup-empty-title">
                {hasActiveFilter ? 'Ничего не найдено' : 'Записей автозагрузки нет'}
              </div>
              <div className="tm-startup-empty-sub">
                {hasActiveFilter
                  ? 'Измените фильтр источника или сбросьте поисковый запрос.'
                  : 'Добавьте программу через кнопку выше или перетащите .exe / .lnk в окно.'}
              </div>
              <div className="tm-startup-empty-actions">
                {hasActiveFilter ? (
                  <button
                    type="button"
                    className="tm-btn tm-btn-xs"
                    onClick={() => {
                      setFilterTab('all');
                      onClearSearch();
                    }}
                  >
                    Сбросить фильтры
                  </button>
                ) : (
                  <button
                    type="button"
                    className="tm-btn tm-btn-primary tm-btn-xs"
                    onClick={onPickProgram}
                  >
                    <PlusGlyph />
                    <span>Добавить программу</span>
                  </button>
                )}
              </div>
            </div>
          ) : (
            <>
              <div className="tm-startup-head" aria-hidden="true">
                <span>Программа</span>
                <span>Источник</span>
                <span className="tm-startup-col-impact">Влияние / задержка</span>
                <span className="tm-startup-col-status">Статус</span>
              </div>

              <div className="tm-startup-list" role="list">
                {visibleEntries.map((entry) => {
                  const isBusy = busyEntryIds.has(entry.id);
                  const iconUri = entry.iconKey ? iconMap[entry.iconKey] ?? null : null;
                  const sourceBadge = formatStartupSourceBadgeRu(entry);
                  const sourceTitle = formatStartupSourceDetailTitleRu(entry);
                  const impactLabel = formatStartupImpactRu(entry);
                  const cmdSubtitle = entry.args
                    ? `${entry.targetPath || entry.rawCommand} ${entry.args}`
                    : entry.targetPath || entry.rawCommand;

                  return (
                    <div
                      key={entry.id}
                      role="listitem"
                      data-startup-id={entry.id}
                      className={`tm-startup-row${!entry.enabled ? ' is-disabled' : ''}${
                        entry.isBroken ? ' is-broken' : ''
                      }`}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        setCtxState({ x: e.clientX, y: e.clientY, entry });
                      }}
                    >
                      <div className="tm-startup-main">
                        <span className="tm-proc-icon tm-startup-icon" aria-hidden="true">
                          {iconUri ? (
                            <img src={iconUri} alt="" className="native-ic-xs" draggable={false} />
                          ) : (
                            <SourceGlyph kind={entry.sourceKind} />
                          )}
                        </span>

                        <div className="tm-startup-info">
                          <div className="tm-startup-title-line">
                            <span className="tm-startup-name">{entry.name}</span>
                            {entry.isNew && (
                              <span className="tm-badge is-info">Новая запись</span>
                            )}
                            {entry.isBroken && (
                              <span
                                className="tm-badge is-danger"
                                title={entry.brokenReason ?? 'Целевой файл не найден'}
                              >
                                Битая запись
                              </span>
                            )}
                          </div>
                          <div className="tm-startup-cmd tm-mono" title={entry.rawCommand || cmdSubtitle}>
                            {cmdSubtitle || '—'}
                          </div>
                        </div>
                      </div>

                      <div className="tm-startup-source-cell">
                        <span className="tm-badge is-neutral tm-startup-source-pill" title={sourceTitle}>
                          {sourceBadge}
                        </span>
                      </div>

                      <div className="tm-startup-impact-cell tm-mono">
                        <span
                          className={
                            entry.delayLabel || entry.delaySecs
                              ? 'tm-startup-delay-val'
                              : 'tm-startup-impact-muted'
                          }
                        >
                          {impactLabel}
                        </span>
                      </div>

                      <div className="tm-startup-status-cell">
                        {entry.isBroken && (
                          <button
                            type="button"
                            className="tm-btn tm-btn-danger tm-btn-xs tm-startup-clean-btn"
                            disabled={isBusy || cleaningBroken}
                            onClick={(e) => {
                              e.stopPropagation();
                              void onDeleteEntry(entry);
                            }}
                          >
                            Очистить
                          </button>
                        )}

                        <button
                          type="button"
                          role="switch"
                          aria-checked={entry.enabled}
                          aria-label={`${entry.enabled ? 'Отключить' : 'Включить'} ${entry.name}`}
                          className={`tm-switch${entry.enabled ? ' is-on' : ''}`}
                          disabled={isBusy}
                          title={
                            entry.enabled
                              ? 'Включено (нажмите для обратимого отключения)'
                              : 'Отключено обратимо (нажмите для включения)'
                          }
                          onClick={(e) => {
                            e.stopPropagation();
                            onToggleEntry(entry, !entry.enabled);
                          }}
                        >
                          <span className="tm-switch-knob" />
                        </button>

                        <button
                          type="button"
                          className="tm-startup-more-btn"
                          aria-label={`Меню действий для ${entry.name}`}
                          title="Действия"
                          onClick={(e) => {
                            e.stopPropagation();
                            const rect = e.currentTarget.getBoundingClientRect();
                            setCtxState({
                              x: Math.round(rect.right - 240),
                              y: Math.round(rect.bottom + 4),
                              entry,
                            });
                          }}
                        >
                          <DotsGlyph />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}
        </section>
      </div>

      {/* SLIDING-TRACK 1-LEVEL CONTEXT MENU */}
      {ctxState && (
        <StartupContextMenu
          anchorX={ctxState.x}
          anchorY={ctxState.y}
          entry={ctxState.entry}
          onAction={(action) => handleContextAction(ctxState.entry, action)}
          onClose={() => setCtxState(null)}
        />
      )}

      {/* SINGLE-LAYER EDIT ARGUMENTS MODAL */}
      {editEntry && (
        <EditArgsModal
          entry={editEntry}
          busy={modalBusy}
          onCancel={() => {
            if (!modalBusy) setEditEntry(null);
          }}
          onSave={(nextArgs) => {
            setModalBusy(true);
            void onEditEntryArgs(editEntry, nextArgs).finally(() => {
              setModalBusy(false);
              setEditEntry(null);
            });
          }}
        />
      )}

      {/* SINGLE-LAYER DELETE CONFIRMATION MODAL (HEALTHY ENTRIES) */}
      {deleteEntry && (
        <DeleteConfirmModal
          entry={deleteEntry}
          busy={modalBusy}
          onCancel={() => {
            if (!modalBusy) setDeleteEntry(null);
          }}
          onConfirm={() => {
            setModalBusy(true);
            void onDeleteEntry(deleteEntry).finally(() => {
              setModalBusy(false);
              setDeleteEntry(null);
            });
          }}
        />
      )}
    </div>
  );
};
