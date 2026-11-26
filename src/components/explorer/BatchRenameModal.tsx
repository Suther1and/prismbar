import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { FileEntry } from '../../lib/fileExplorerLogic';
import {
  computeBatchRenamePlan,
  DEFAULT_BATCH_RENAME_OPTIONS,
  type BatchCaseMode,
  type BatchNumberingPosition,
  type BatchRenameOptions,
} from '../../lib/explorerFileOpsLogic';
import type { BatchRenamePair } from '../../lib/ipc';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';
import { CloseWindowIcon } from '../Icons';

export interface BatchRenameModalProps {
  entries: FileEntry[];
  existingSiblingNames: ReadonlyMap<string, ReadonlySet<string>> | ReadonlySet<string>;
  submitting: boolean;
  submitError: string | null;
  phase?: PresencePhase;
  onSubmit: (pairs: BatchRenamePair[]) => void;
  onClose: () => void;
}

const CASE_OPTIONS: ReadonlyArray<SegmentedOption<BatchCaseMode>> = [
  { value: 'keep', label: 'Как есть' },
  { value: 'lower', label: 'строчные' },
  { value: 'upper', label: 'ПРОПИСНЫЕ' },
  { value: 'title', label: 'С Заглавной' },
];

const NUM_POS_OPTIONS: ReadonlyArray<SegmentedOption<BatchNumberingPosition>> = [
  { value: 'prefix', label: 'В начале' },
  { value: 'suffix', label: 'В конце' },
];

export const BatchRenameModal: React.FC<BatchRenameModalProps> = ({
  entries,
  existingSiblingNames,
  submitting,
  submitError,
  phase = 'open',
  onSubmit,
  onClose,
}) => {
  const [opts, setOpts] = useState<BatchRenameOptions>(DEFAULT_BATCH_RENAME_OPTIONS);
  const findInputRef = useRef<HTMLInputElement>(null);
  const wasClosingRef = useRef(false);
  const isClosing = phase === 'closing' || phase === 'hidden';
  const actionsDisabled = submitting || isClosing;

  useEffect(() => {
    if (wasClosingRef.current && !isClosing) {
      setOpts(DEFAULT_BATCH_RENAME_OPTIONS);
    }
    wasClosingRef.current = isClosing;
    if (!isClosing) {
      findInputRef.current?.focus();
    }
  }, [isClosing]);

  const plan = useMemo(
    () => computeBatchRenamePlan(entries, opts, existingSiblingNames),
    [entries, opts, existingSiblingNames],
  );

  const canApply = !actionsDisabled && !plan.hasErrors && plan.validPairs.length > 0;

  return (
    <div
      className="exp-modal-backdrop"
      data-phase={phase}
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !actionsDisabled) onClose();
      }}
    >
      <div
        className="exp-modal exp-modal-batch"
        data-phase={phase}
        role="dialog"
        aria-modal="true"
        aria-labelledby="exp-batch-rename-title"
        data-modal="batch-rename"
      >
        <div className="exp-modal-head">
          <div className="exp-modal-head-text">
            <h2 id="exp-batch-rename-title" className="exp-modal-title">
              Пакетное переименование
            </h2>
            <span className="exp-modal-sub exp-mono">
              Выбрано: {entries.length} · Изменится: {plan.changedCount}
            </span>
          </div>
          <button
            type="button"
            className="exp-mini-icon-btn"
            aria-label="Закрыть окно"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onClose();
            }}
          >
            <CloseWindowIcon className="ic12" />
          </button>
        </div>

        <div className="exp-modal-body exp-batch-body">
          <div className="exp-batch-grid">
            <div className="exp-field">
              <label className="exp-field-label" htmlFor="exp-br-find">
                Найти
              </label>
              <input
                ref={findInputRef}
                id="exp-br-find"
                type="text"
                className="exp-input"
                placeholder="Текст или шаблон…"
                value={opts.find}
                onChange={(e) => setOpts((p) => ({ ...p, find: e.target.value }))}
              />
            </div>

            <div className="exp-field">
              <label className="exp-field-label" htmlFor="exp-br-replace">
                Заменить на
              </label>
              <input
                id="exp-br-replace"
                type="text"
                className="exp-input"
                placeholder="Новое значение…"
                value={opts.replace}
                onChange={(e) => setOpts((p) => ({ ...p, replace: e.target.value }))}
              />
            </div>

            <div className="exp-field">
              <label className="exp-field-label" htmlFor="exp-br-prefix">
                Префикс
              </label>
              <input
                id="exp-br-prefix"
                type="text"
                className="exp-input"
                placeholder="Например: 2026_"
                value={opts.prefix}
                onChange={(e) => setOpts((p) => ({ ...p, prefix: e.target.value }))}
              />
            </div>

            <div className="exp-field">
              <label className="exp-field-label" htmlFor="exp-br-suffix">
                Суффикс
              </label>
              <input
                id="exp-br-suffix"
                type="text"
                className="exp-input"
                placeholder="Например: _final"
                value={opts.suffix}
                onChange={(e) => setOpts((p) => ({ ...p, suffix: e.target.value }))}
              />
            </div>
          </div>

          <div className="exp-batch-toggles">
            <label className="exp-check-row">
              <input
                type="checkbox"
                checked={opts.preserveExtension}
                onChange={(e) =>
                  setOpts((p) => ({ ...p, preserveExtension: e.target.checked }))
                }
              />
              <span>Сохранять расширение</span>
            </label>
            <label className="exp-check-row">
              <input
                type="checkbox"
                checked={opts.caseSensitive}
                onChange={(e) =>
                  setOpts((p) => ({ ...p, caseSensitive: e.target.checked }))
                }
              />
              <span>Учитывать регистр</span>
            </label>
            <label className="exp-check-row">
              <input
                type="checkbox"
                checked={opts.useRegex}
                onChange={(e) => setOpts((p) => ({ ...p, useRegex: e.target.checked }))}
              />
              <span>Regex</span>
            </label>
            <label className="exp-check-row">
              <input
                type="checkbox"
                checked={opts.numberingEnabled}
                onChange={(e) =>
                  setOpts((p) => ({ ...p, numberingEnabled: e.target.checked }))
                }
              />
              <span>Нумерация</span>
            </label>
          </div>

          {opts.numberingEnabled && (
            <div className="exp-batch-num-row">
              <div className="exp-field exp-field-sm">
                <label className="exp-field-label" htmlFor="exp-br-start">
                  Начать с
                </label>
                <input
                  id="exp-br-start"
                  type="number"
                  className="exp-input exp-mono"
                  value={opts.numberingStart}
                  onChange={(e) =>
                    setOpts((p) => ({ ...p, numberingStart: Number(e.target.value) || 0 }))
                  }
                />
              </div>
              <div className="exp-field exp-field-sm">
                <label className="exp-field-label" htmlFor="exp-br-step">
                  Шаг
                </label>
                <input
                  id="exp-br-step"
                  type="number"
                  min={1}
                  className="exp-input exp-mono"
                  value={opts.numberingStep}
                  onChange={(e) =>
                    setOpts((p) => ({
                      ...p,
                      numberingStep: Math.max(1, Number(e.target.value) || 1),
                    }))
                  }
                />
              </div>
              <div className="exp-field exp-field-sm">
                <label className="exp-field-label" htmlFor="exp-br-pad">
                  Цифр
                </label>
                <input
                  id="exp-br-pad"
                  type="number"
                  min={1}
                  max={6}
                  className="exp-input exp-mono"
                  value={opts.numberingPad}
                  onChange={(e) =>
                    setOpts((p) => ({
                      ...p,
                      numberingPad: Math.max(1, Math.min(6, Number(e.target.value) || 1)),
                    }))
                  }
                />
              </div>
              <div className="exp-field exp-field-grow">
                <span className="exp-field-label">Позиция</span>
                <SegmentedControl
                  compact
                  ariaLabel="Позиция нумерации"
                  options={NUM_POS_OPTIONS}
                  value={opts.numberingPosition}
                  onChange={(v) => setOpts((p) => ({ ...p, numberingPosition: v }))}
                />
              </div>
            </div>
          )}

          <div className="exp-field">
            <span className="exp-field-label">Регистр</span>
            <SegmentedControl
              compact
              ariaLabel="Преобразование регистра"
              options={CASE_OPTIONS}
              value={opts.caseMode}
              onChange={(v) => setOpts((p) => ({ ...p, caseMode: v }))}
            />
          </div>

          {plan.regexError && (
            <div className="exp-modal-error" role="alert">
              Ошибка регулярного выражения: {plan.regexError}
            </div>
          )}

          {submitError && (
            <div className="exp-modal-error" role="alert">
              {submitError}
            </div>
          )}

          <div className="exp-batch-preview-wrap">
            <div className="exp-batch-preview-head">
              <span>Было</span>
              <span>Станет</span>
            </div>
            <div className="exp-batch-preview-list" role="list" aria-label="Предпросмотр имён">
              {plan.rows.map((row) => (
                <div
                  key={row.oldPath}
                  role="listitem"
                  className={`exp-batch-preview-row${row.error ? ' is-error' : row.changed ? ' is-changed' : ''}`}
                >
                  <span className="exp-batch-old exp-mono" title={row.oldName}>
                    {row.oldName}
                  </span>
                  <div className="exp-batch-new-col">
                    <span className="exp-batch-new exp-mono" title={row.newName}>
                      {row.newName}
                    </span>
                    {row.error && <span className="exp-batch-row-err">{row.error}</span>}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>

        <div className="exp-modal-foot">
          <button
            type="button"
            className="exp-btn-subtle"
            disabled={actionsDisabled}
            onClick={() => {
              if (!actionsDisabled) onClose();
            }}
          >
            Отмена
          </button>
          <button
            type="button"
            className="exp-btn-primary"
            disabled={!canApply}
            onClick={() => {
              if (canApply) onSubmit(plan.validPairs);
            }}
          >
            {submitting
              ? 'Переименование…'
              : `Переименовать (${plan.validPairs.length})`}
          </button>
        </div>
      </div>
    </div>
  );
};
