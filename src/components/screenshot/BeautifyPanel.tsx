import React, { useMemo } from 'react';
import {
  BEAUTIFY_PADDING_LABELS,
  BEAUTIFY_PADDING_STEPS,
  getBeautifyPresets,
  type BeautifyState,
} from '../../lib/beautifyLogic';

export interface BeautifyPanelProps {
  state: BeautifyState;
  accentHex: string;
  baseCanvasHex: string;
  onChange: (patch: Partial<BeautifyState>) => void;
}

/**
 * Compact Obsidian glass popover for Beautify backdrop presets, S/M/L padding,
 * rounded corners, and dual-layer shadow (toggled by `B`, persisted via `setScreenshotSettings`).
 */
export const BeautifyPanel: React.FC<BeautifyPanelProps> = ({
  state,
  accentHex,
  baseCanvasHex,
  onChange,
}) => {
  const presets = useMemo(
    () => getBeautifyPresets(accentHex, baseCanvasHex),
    [accentHex, baseCanvasHex],
  );

  return (
    <div
      className="se-popover se-beautify-popover"
      role="dialog"
      aria-label="Оформление снимка"
      data-testid="beautify-panel"
      onMouseDown={(e) => e.stopPropagation()}
    >
      <div className="se-pop-head">
        <span className="se-pop-title">Оформление</span>
        <button
          type="button"
          className={`se-toggle-pill${state.enabled ? ' is-on' : ''}`}
          aria-pressed={state.enabled}
          data-testid="beautify-toggle-enabled"
          onClick={() => onChange({ enabled: !state.enabled })}
        >
          {state.enabled ? 'Вкл' : 'Выкл'}
        </button>
      </div>

      <div className="se-beautify-section">
        <span className="se-pop-label">Фон</span>
        <div className="se-beautify-presets" role="radiogroup" aria-label="Пресеты фона">
          {presets.map((preset, idx) => {
            const selected = state.preset === idx;
            return (
              <button
                key={preset.id}
                type="button"
                role="radio"
                aria-checked={selected}
                aria-label={preset.nameRu}
                title={preset.nameRu}
                data-beautify-preset={preset.id}
                className={`se-beautify-chip${selected ? ' is-selected' : ''}`}
                style={{ background: preset.css }}
                onClick={() => onChange({ enabled: true, preset: idx })}
              />
            );
          })}
        </div>
      </div>

      <div className="se-beautify-section">
        <span className="se-pop-label">Отступ</span>
        <div className="se-seg-row cols-3" role="radiogroup" aria-label="Размер отступа">
          {BEAUTIFY_PADDING_LABELS.map((label, idx) => {
            const active = state.padding === idx;
            return (
              <button
                key={label}
                type="button"
                role="radio"
                aria-checked={active}
                title={`${label} (${BEAUTIFY_PADDING_STEPS[idx]} px)`}
                data-beautify-padding={label}
                className={`se-seg-btn${active ? ' is-active' : ''}`}
                onClick={() => onChange({ enabled: true, padding: idx })}
              >
                {label}
              </button>
            );
          })}
        </div>
      </div>

      <div className="se-beautify-section">
        <span className="se-pop-label">Эффекты</span>
        <div className="se-seg-row">
          <button
            type="button"
            aria-pressed={state.rounded}
            data-beautify-rounded="true"
            className={`se-seg-btn${state.rounded ? ' is-active' : ''}`}
            onClick={() => onChange({ enabled: true, rounded: !state.rounded })}
          >
            Скругление
          </button>
          <button
            type="button"
            aria-pressed={state.shadow}
            data-beautify-shadow="true"
            className={`se-seg-btn${state.shadow ? ' is-active' : ''}`}
            onClick={() => onChange({ enabled: true, shadow: !state.shadow })}
          >
            Тень
          </button>
        </div>
      </div>
    </div>
  );
};
