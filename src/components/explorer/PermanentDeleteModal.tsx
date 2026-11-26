import React, { useEffect, useRef } from 'react';
import type { FileEntry } from '../../lib/fileExplorerLogic';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { CloseWindowIcon, TrashIcon } from '../Icons';

export interface PermanentDeleteModalProps {
  entries: FileEntry[];
  submitting: boolean;
  error: string | null;
  phase?: PresencePhase;
  onConfirm: () => void;
  onCancel: () => void;
}

const MAX_PREVIEW_NAMES = 5;

export const PermanentDeleteModal: React.FC<PermanentDeleteModalProps> = ({
  entries,
  submitting,
  error,
  phase = 'open',
  onConfirm,
  onCancel,
}) => {
  const cancelBtnRef = useRef<HTMLButtonElement>(null);
  const isClosing = phase === 'closing' || phase === 'hidden';
  const actionsDisabled = submitting || isClosing;

  // Strict safety invariant: default focus MUST land on Отмена so accidental Enter never deletes permanently
  useEffect(() => {
    if (!isClosing) {
      cancelBtnRef.current?.focus();
    }
  }, [isClosing]);

  const previewItems = entries.slice(0, MAX_PREVIEW_NAMES);
  const extraCount = Math.max(0, entries.length - previewItems.length);

  return (
    <div
      className="exp-modal-backdrop"
      data-phase={phase}
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !actionsDisabled) onCancel();
      }}
    >
      <div
        className="exp-modal exp-modal-confirm"
        data-phase={phase}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="exp-perm-del-title"
        aria-describedby="exp-perm-del-desc"
        data-modal="permanent-delete"
      >
        <div className="exp-modal-head">
          <div className="exp-props-head-id">
            <span className="exp-props-glyph is-danger" aria-hidden="true">
              <TrashIcon className="ic16" />
            </span>
            <div className="exp-modal-head-text">
              <h2 id="exp-perm-del-title" className="exp-modal-title">
                {entries.length === 1
                  ? 'Удалить безвозвратно?'
                  : `Удалить безвозвратно (${entries.length})?`}
              </h2>
            </div>
          </div>
          <button
            type="button"
            className="exp-mini-icon-btn"
            aria-label="Отменить удаление"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onCancel();
            }}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <div className="exp-modal-body exp-confirm-body">
          <p id="exp-perm-del-desc" className="exp-confirm-desc">
            Объекты будут удалены минуя корзину. Отменить это действие через Ctrl+Z невозможно.
          </p>

          <div className="exp-confirm-list" role="list" aria-label="Удаляемые объекты">
            {previewItems.map((entry) => (
              <div key={entry.path} role="listitem" className="exp-confirm-item exp-mono" title={entry.path}>
                {entry.name}
              </div>
            ))}
            {extraCount > 0 && (
              <div className="exp-confirm-more">и ещё {extraCount}</div>
            )}
          </div>

          {error && (
            <div className="exp-modal-error" role="alert">
              {error}
            </div>
          )}
        </div>

        <div className="exp-modal-foot">
          <button
            ref={cancelBtnRef}
            type="button"
            className="exp-btn-subtle"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onCancel();
            }}
          >
            Отмена
          </button>
          <button
            type="button"
            className="exp-btn-danger"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onConfirm();
            }}
          >
            {submitting ? 'Удаление…' : 'Удалить навсегда'}
          </button>
        </div>
      </div>
    </div>
  );
};
