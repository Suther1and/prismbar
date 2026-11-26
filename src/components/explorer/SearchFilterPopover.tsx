import React from 'react';
import {
  DEFAULT_EXPLORER_FILTER,
  hasActiveFilters,
  type ExplorerDateFilter,
  type ExplorerFilterState,
  type ExplorerSearchScope,
  type ExplorerSizeFilter,
  type ExplorerTypeFilter,
} from '../../lib/explorerSearchLogic';
import { SegmentedControl, type SegmentedOption } from '../SegmentedControl';
import type { PresencePhase } from '../../lib/useAnimatedPresence';

export interface SearchFilterPopoverProps {
  anchorLeft: number;
  anchorTop: number;
  filter: ExplorerFilterState;
  isVirtualRoot: boolean;
  phase?: PresencePhase;
  onChange: (next: ExplorerFilterState) => void;
  onReset: () => void;
}

const SCOPE_OPTIONS: ReadonlyArray<SegmentedOption<ExplorerSearchScope>> = [
  { value: 'folder', label: 'Текущая папка' },
  { value: 'subfolders', label: 'Включая подпапки' },
];

const TYPE_OPTIONS: ReadonlyArray<{ value: ExplorerTypeFilter; label: string }> = [
  { value: 'all', label: 'Все' },
  { value: 'folder', label: 'Папки' },
  { value: 'image', label: 'Изображения' },
  { value: 'video', label: 'Видео' },
  { value: 'audio', label: 'Аудио' },
  { value: 'code', label: 'Код' },
  { value: 'document', label: 'Документы' },
  { value: 'archive', label: 'Архивы' },
  { value: 'app', label: 'Приложения' },
];

const SIZE_OPTIONS: ReadonlyArray<{ value: ExplorerSizeFilter; label: string }> = [
  { value: 'any', label: 'Любой' },
  { value: 'tiny', label: '< 100 КБ' },
  { value: 'small', label: '100 КБ – 1 МБ' },
  { value: 'medium', label: '1 – 50 МБ' },
  { value: 'large', label: '> 50 МБ' },
];

const DATE_OPTIONS: ReadonlyArray<{ value: ExplorerDateFilter; label: string }> = [
  { value: 'any', label: 'Любая дата' },
  { value: 'today', label: 'Сегодня' },
  { value: 'week', label: '7 дней' },
  { value: 'month', label: '30 дней' },
  { value: 'year', label: 'Год' },
];

export const SearchFilterPopover: React.FC<SearchFilterPopoverProps> = ({
  anchorLeft,
  anchorTop,
  filter,
  isVirtualRoot,
  phase = 'open',
  onChange,
  onReset,
}) => {
  const canReset =
    hasActiveFilters(filter) ||
    filter.scope !== DEFAULT_EXPLORER_FILTER.scope;

  const scopeOptions: ReadonlyArray<SegmentedOption<ExplorerSearchScope>> = isVirtualRoot
    ? [
        SCOPE_OPTIONS[0],
        {
          ...SCOPE_OPTIONS[1],
          disabled: true,
          title: 'Поиск по подпапкам недоступен в виртуальном разделе',
        },
      ]
    : SCOPE_OPTIONS;

  return (
    <div
      className="exp-popover exp-filter-popover"
      data-phase={phase}
      role="dialog"
      aria-label="Фильтры поиска"
      style={{ left: `${anchorLeft}px`, top: `${anchorTop}px` }}
    >
      <div className="exp-filter-section">
        <div className="exp-filter-label">Область</div>
        <SegmentedControl
          compact
          className="exp-filter-scope-seg"
          ariaLabel="Область поиска"
          options={scopeOptions}
          value={isVirtualRoot ? 'folder' : filter.scope}
          onChange={(scope) => onChange({ ...filter, scope })}
        />
      </div>

      <div className="exp-filter-section">
        <div className="exp-filter-label">Тип файла</div>
        <div className="exp-filter-chips">
          {TYPE_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className={`exp-filter-chip${filter.category === opt.value ? ' is-active' : ''}`}
              aria-pressed={filter.category === opt.value}
              onClick={() => onChange({ ...filter, category: opt.value })}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="exp-filter-section">
        <div className="exp-filter-label">Размер</div>
        <div className="exp-filter-chips">
          {SIZE_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className={`exp-filter-chip${filter.sizePreset === opt.value ? ' is-active' : ''}`}
              aria-pressed={filter.sizePreset === opt.value}
              onClick={() => onChange({ ...filter, sizePreset: opt.value })}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="exp-filter-section">
        <div className="exp-filter-label">Изменён</div>
        <div className="exp-filter-chips">
          {DATE_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className={`exp-filter-chip${filter.datePreset === opt.value ? ' is-active' : ''}`}
              aria-pressed={filter.datePreset === opt.value}
              onClick={() => onChange({ ...filter, datePreset: opt.value })}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="exp-filter-footer">
        <button
          type="button"
          className="exp-btn-subtle exp-filter-reset-btn"
          disabled={!canReset}
          onClick={onReset}
        >
          Сбросить фильтры
        </button>
      </div>
    </div>
  );
};
