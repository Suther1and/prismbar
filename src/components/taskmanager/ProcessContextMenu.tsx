import React, { useMemo } from 'react';
import type { ProcessPriorityLevel } from '../../lib/ipc';
import { SAFE_PROCESS_PRIORITIES } from '../../lib/taskManagerLogic';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { UnifiedContextMenu, type UnifiedContextEntry } from '../UnifiedContextMenu';
import { CopyGlyph, FolderGlyph } from './taskManagerIcons';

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
  phase?: PresencePhase;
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

export const ProcessContextMenu: React.FC<ProcessContextMenuProps> = ({
  anchorX,
  anchorY,
  target,
  phase = 'open',
  onAction,
  onSetPriority,
  onClose,
}) => {
  const priorityDisabled = target.exited || target.isSelfProtected;

  const entries = useMemo<UnifiedContextEntry[]>(() => {
    const disabledLifecycle = target.exited || target.isSelfProtected;
    const run = (id: ProcessContextActionId) => () => {
      onAction(id);
      onClose();
    };

    return [
      {
        kind: 'custom',
        id: 'priority-strip',
        render: () => (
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
                    onClick={(e) => {
                      e.stopPropagation();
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
        ),
      },
      {
        kind: 'item',
        id: 'details',
        label: 'Панель деталей',
        icon: <InfoGlyph />,
        hint: 'Enter',
        dataAction: 'details',
        onSelect: run('details'),
      },
      {
        kind: 'item',
        id: 'open-location',
        label: 'Открыть расположение файла',
        icon: <FolderGlyph className="ic14" />,
        disabled: !target.exePath,
        dataAction: 'open-location',
        onSelect: run('open-location'),
      },
      { kind: 'separator', id: 'sep-lifecycle' },
      {
        kind: 'item',
        id: 'suspend-resume',
        label: target.isSuspended ? 'Возобновить процесс' : 'Приостановить процесс',
        icon: <PausePlayGlyph suspended={target.isSuspended} />,
        disabled: disabledLifecycle,
        dataAction: 'suspend-resume',
        onSelect: run('suspend-resume'),
      },
      {
        kind: 'item',
        id: 'restart',
        label: 'Перезапустить процесс',
        icon: <RestartGlyph />,
        disabled: disabledLifecycle || target.isCritical || !target.exePath,
        dataAction: 'restart',
        onSelect: run('restart'),
      },
      { kind: 'separator', id: 'sep-copy' },
      {
        kind: 'item',
        id: 'copy-pid',
        label: `Копировать PID (${target.pid})`,
        icon: <CopyGlyph className="ic14" />,
        dataAction: 'copy-pid',
        onSelect: run('copy-pid'),
      },
      {
        kind: 'item',
        id: 'copy-path',
        label: 'Копировать путь файла',
        icon: <CopyGlyph className="ic14" />,
        disabled: !target.exePath,
        dataAction: 'copy-path',
        onSelect: run('copy-path'),
      },
      { kind: 'separator', id: 'sep-danger' },
      {
        kind: 'item',
        id: 'soft-kill',
        label: 'Снять задачу',
        icon: <StopGlyph />,
        hint: 'Del',
        danger: true,
        disabled: disabledLifecycle,
        dataAction: 'soft-kill',
        onSelect: run('soft-kill'),
      },
      {
        kind: 'item',
        id: 'kill-tree',
        label: target.isGroup
          ? `Снять всю группу (${target.pids.length})`
          : 'Снять дерево процессов',
        icon: <TreeKillGlyph />,
        hint: 'Shift+Del',
        danger: true,
        disabled: disabledLifecycle,
        dataAction: 'kill-tree',
        onSelect: run('kill-tree'),
      },
    ];
  }, [target, priorityDisabled, onAction, onSetPriority, onClose]);

  return (
    <UnifiedContextMenu
      mode="floating"
      phase={phase}
      slidingTrack
      closeOnOutsideClick
      anchorX={anchorX}
      anchorY={anchorY}
      menuWidth={276}
      className="tm-ctx-menu"
      header={target.name}
      headerBadge={`PID ${target.pid}`}
      ariaLabel={`Действия для ${target.name}`}
      entries={entries}
      resetKey={`${anchorX}:${anchorY}:${target.pid}`}
      onClose={onClose}
      onContextMenu={(e) => e.preventDefault()}
    />
  );
};
