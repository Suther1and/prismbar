import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  clampContextMenuPosition,
  computeSlidingTrackOffset,
  firstEnabledMenuIndex,
  lastEnabledMenuIndex,
  stepMenuHighlightIndex,
  type ContextMenuActionItem,
  type ContextMenuItem,
} from '../../lib/explorerContextMenuLogic';
import type { ProcessPriorityLevel } from '../../lib/ipc';
import { SAFE_PROCESS_PRIORITIES } from '../../lib/taskManagerLogic';

export interface ProcessContextMenuTarget {
  pid: number;
  pids: number[];
  name: string;
  rawName: string;
  exePath: string | null;
  isGroup: boolean;
  isSuspended: boolean;
  isCritical: boolean;
  isPpl: boolean;
  isSelfProtected: boolean;
  exited: boolean;
  currentPriority: string | null;
}

export type ProcessContextActionId =
  | 'details'
  | 'open-location'
  | 'suspend-resume'
  | 'restart'
  | 'copy-pid'
  | 'copy-path'
  | 'soft-kill'
  | 'kill-tree';

export interface ProcessContextMenuProps {
  anchorX: number;
  anchorY: number;
  target: ProcessContextMenuTarget;
  onAction: (action: ProcessContextActionId) => void;
  onSetPriority: (priority: ProcessPriorityLevel) => void;
  onClose: () => void;
}

const InfoGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <line x1="12" y1="16" x2="12" y2="12" />
    <line x1="12" y1="8" x2="12.01" y2="8" />
  </svg>
);

const FolderOpenGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />
  </svg>
);

const PausePlayGlyph: React.FC<{ suspended: boolean }> = ({ suspended }) =>
  suspended ? (
    <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
      <polygon points="7 5 19 12 7 19 7 5" />
    </svg>
  ) : (
    <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    </svg>
  );

const RestartGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M21 12a9 9 0 1 1-2.64-6.36" strokeLinecap="round" />
    <polyline points="21 3 21 9 15 9" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const CopyGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  </svg>
);

const StopGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <line x1="15" y1="9" x2="9" y2="15" strokeLinecap="round" />
    <line x1="9" y1="9" x2="15" y2="15" strokeLinecap="round" />
  </svg>
);

const TreeKillGlyph: React.FC = () => (
  <svg className="ic14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M6 4v12a2 2 0 0 0 2 2h4" strokeLinecap="round" />
    <path d="M6 10h6" strokeLinecap="round" />
    <line x1="15" y1="15" x2="21" y2="21" strokeLinecap="round" />
    <line x1="21" y1="15" x2="15" y2="21" strokeLinecap="round" />
  </svg>
);

function renderIconForAction(id: ProcessContextActionId, suspended: boolean): React.ReactNode {
  switch (id) {
    case 'details':
      return <InfoGlyph />;
    case 'open-location':
      return <FolderOpenGlyph />;
    case 'suspend-resume':
      return <PausePlayGlyph suspended={suspended} />;
    case 'restart':
      return <RestartGlyph />;
    case 'copy-pid':
    case 'copy-path':
      return <CopyGlyph />;
    case 'soft-kill':
      return <StopGlyph />;
    case 'kill-tree':
      return <TreeKillGlyph />;
  }
}

export const ProcessContextMenu: React.FC<ProcessContextMenuProps> = ({
  anchorX,
  anchorY,
  target,
  onAction,
  onSetPriority,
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

  const items = useMemo<ContextMenuItem[]>(() => {
    const disabledLifecycle = target.exited || target.isSelfProtected;
    return [
      {
        kind: 'action',
        id: 'details',
        label: 'Панель деталей',
        shortcut: 'Enter',
      },
      {
        kind: 'action',
        id: 'open-location',
        label: 'Открыть расположение файла',
        disabled: !target.exePath,
      },
      { kind: 'separator', id: 'sep-lifecycle' },
      {
        kind: 'action',
        id: 'suspend-resume',
        label: target.isSuspended ? 'Возобновить процесс' : 'Приостановить процесс',
        disabled: disabledLifecycle,
      },
      {
        kind: 'action',
        id: 'restart',
        label: 'Перезапустить процесс',
        disabled: disabledLifecycle || target.isCritical || !target.exePath,
      },
      { kind: 'separator', id: 'sep-copy' },
      {
        kind: 'action',
        id: 'copy-pid',
        label: `Копировать PID (${target.pid})`,
      },
      {
        kind: 'action',
        id: 'copy-path',
        label: 'Копировать путь файла',
        disabled: !target.exePath,
      },
      { kind: 'separator', id: 'sep-danger' },
      {
        kind: 'action',
        id: 'soft-kill',
        label: 'Снять задачу',
        shortcut: 'Del',
        tone: 'danger',
        disabled: disabledLifecycle,
      },
      {
        kind: 'action',
        id: 'kill-tree',
        label: target.isGroup
          ? `Снять всю группу (${target.pids.length})`
          : 'Снять дерево процессов',
        shortcut: 'Shift+Del',
        tone: 'danger',
        disabled: disabledLifecycle,
      },
    ];
  }, [target]);

  const [pos, setPos] = useState<{ x: number; y: number }>(() => {
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 720;
    const clamped = clampContextMenuPosition({
      anchorX,
      anchorY,
      menuWidth: 276,
      menuHeight: 380,
      viewportWidth: vw,
      viewportHeight: vh,
      margin: 8,
    });
    return { x: clamped.x, y: clamped.y };
  });

  useEffect(() => {
    menuRef.current?.focus({ preventScroll: true });
    setHighlightIndex(-1);
  }, [anchorX, anchorY, target.pid]);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el || typeof window === 'undefined') return;
    const rect = el.getBoundingClientRect();
    const mw = Math.max(240, Math.ceil(rect.width || el.offsetWidth || 276));
    const mh = Math.max(120, Math.ceil(rect.height || el.offsetHeight || 360));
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
    const onBlur = () => onClose();
    window.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('blur', onBlur);
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true);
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
      onAction(highlightedAction.id as ProcessContextActionId);
      onClose();
    }
  };

  const priorityDisabled = target.exited || target.isSelfProtected;

  return (
    <div
      ref={menuRef}
      className="tm-ctx-menu"
      role="menu"
      tabIndex={-1}
      aria-label={`Действия для ${target.name}`}
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
      onKeyDown={handleKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="tm-ctx-header">
        <span className="tm-ctx-title">{target.name}</span>
        <span className="tm-mono tm-ctx-pid">PID {target.pid}</span>
      </div>

      {/* Inline 1-level 5-safe-level priority strip (no Realtime, no nested cascading menu) */}
      <div className="tm-ctx-prio-block" role="group" aria-label="Приоритет процесса">
        <span className="tm-ctx-prio-label">Приоритет</span>
        <div className="tm-ctx-prio-row">
          {SAFE_PROCESS_PRIORITIES.map((p) => {
            const active = target.currentPriority === p.id;
            return (
              <button
                key={p.id}
                type="button"
                className={`tm-ctx-prio-btn${active ? ' is-active' : ''}`}
                title={p.label}
                disabled={priorityDisabled}
                onClick={() => {
                  onSetPriority(p.id);
                  onClose();
                }}
              >
                {p.shortLabel}
              </button>
            );
          })}
        </div>
      </div>

      <div
        className="tm-ctx-inner"
        onMouseLeave={() => setHighlightIndex(-1)}
      >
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
                onAction(item.id as ProcessContextActionId);
                onClose();
              }}
            >
              <span className="tm-ctx-item-left">
                {renderIconForAction(item.id as ProcessContextActionId, target.isSuspended)}
                <span>{item.label}</span>
              </span>
              {item.shortcut && <span className="tm-ctx-shortcut">{item.shortcut}</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
};
