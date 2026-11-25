import React, { useEffect, useRef } from 'react';
import { CloseWindowIcon } from '../Icons';

export type ProcessModalState =
  | {
      kind: 'critical_os';
      processName: string;
      rawName: string;
      pid: number;
      actionLabel: string;
    }
  | {
      kind: 'elevation_required';
      processName: string;
      pid?: number | null;
      subjectSub?: string;
      actionLabel: string;
    };

export interface ProcessConfirmModalProps {
  modal: ProcessModalState;
  busy?: boolean;
  onCancel: () => void;
  onConfirmCritical: () => void;
  onEnableAdminPermanent: () => void;
  onRunAdminOnce: () => void;
}

export const ProcessConfirmModal: React.FC<ProcessConfirmModalProps> = ({
  modal,
  busy = false,
  onCancel,
  onConfirmCritical,
  onEnableAdminPermanent,
  onRunAdminOnce,
}) => {
  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);

  // Always place initial focus on "Отмена" (`file-dialog-modal` safety guard)
  useEffect(() => {
    cancelBtnRef.current?.focus();
  }, [modal]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (!busy) {
          onCancel();
        }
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
        if (e.target === e.currentTarget && !busy) {
          onCancel();
        }
      }}
    >
      <div
        className="tm-modal file-dialog-modal"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="tmModalTitle"
        aria-describedby="tmModalDesc"
      >
        <div className="tm-modal-head">
          <div className="tm-modal-head-text">
            <h2 id="tmModalTitle" className="tm-modal-title">
              {modal.kind === 'critical_os'
                ? 'Критический процесс Windows'
                : 'Требуются права администратора'}
            </h2>
            <span className="tm-mono tm-modal-sub">
              {modal.kind === 'critical_os' || modal.pid != null
                ? `${modal.processName} · PID ${modal.pid}`
                : modal.subjectSub ?? modal.processName}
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

        <div id="tmModalDesc" className="tm-modal-body">
          {modal.kind === 'critical_os' ? (
            <>
              <p className="tm-modal-copy">
                Вы собираетесь выполнить «{modal.actionLabel}» для критического системного процесса{' '}
                <strong className="tm-mono">{modal.rawName}</strong>.
              </p>
              <div className="tm-modal-warn-box">
                Завершение или приостановка этого процесса может немедленно привести к потере
                несохранённых данных, завершению сеанса или аварийной перезагрузке Windows (BSOD).
              </div>
            </>
          ) : (
            <>
              <p className="tm-modal-copy">
                {modal.pid != null ? (
                  <>
                    Недостаточно прав для действия «{modal.actionLabel}» над процессом{' '}
                    <strong>{modal.processName}</strong> (PID{' '}
                    <span className="tm-mono">{modal.pid}</span>).
                  </>
                ) : (
                  <>
                    Недостаточно прав для действия «{modal.actionLabel}» (
                    <strong>{modal.processName}</strong>).
                  </>
                )}
              </p>
              <p className="tm-modal-copy-muted">
                Включите Привилегированный помощник один раз, чтобы выполнять административные
                действия без повторных окон UAC, либо запустите разовый сеанс до закрытия PrismBar.
              </p>
            </>
          )}
        </div>

        {modal.kind === 'critical_os' ? (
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
              onClick={onConfirmCritical}
            >
              Всё равно выполнить
            </button>
          </div>
        ) : (
          <div className="tm-modal-foot tm-modal-foot-col">
            <button
              type="button"
              className="tm-btn tm-btn-primary"
              style={{ width: '100%' }}
              disabled={busy}
              onClick={onEnableAdminPermanent}
            >
              Включить режим администратора (один раз)
            </button>
            <button
              type="button"
              className="tm-btn"
              style={{ width: '100%' }}
              disabled={busy}
              onClick={onRunAdminOnce}
            >
              Выполнить разово от имени администратора
            </button>
            <button
              ref={cancelBtnRef}
              type="button"
              className="tm-btn tm-btn-subtle"
              style={{ width: '100%' }}
              disabled={busy}
              onClick={onCancel}
            >
              Отмена
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
