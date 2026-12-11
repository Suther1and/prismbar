import React, { useMemo } from 'react';
import {
  ANNOTATION_TOOLS,
  buildAnnotationSwatches,
  STROKE_WIDTH_STEPS,
  type AnnotationTool,
  type StrokeWidthStep,
} from '../../lib/annotationModel';
import type { BeautifyState } from '../../lib/beautifyLogic';
import type { ScreenshotExportAction } from '../../lib/toolsIpc';
import { BeautifyPanel } from './BeautifyPanel';

export type ActiveToolbarPopover = 'none' | 'style' | 'beautify';
export type BusyEditorAction = 'copy' | 'save' | 'save_as' | 'upload' | 'ocr' | null;

export interface EditorToolbarProps {
  tool: AnnotationTool;
  color: string;
  strokeStep: StrokeWidthStep;
  fill: boolean;
  beautify: BeautifyState;
  accentHex: string;
  baseCanvasHex: string;
  canUndo: boolean;
  canRedo: boolean;
  hasSession: boolean;
  busyAction: BusyEditorAction;
  openPopover: ActiveToolbarPopover;
  onSelectTool: (tool: AnnotationTool) => void;
  onSelectColor: (color: string) => void;
  onSelectStrokeStep: (step: StrokeWidthStep) => void;
  onSelectFill: (fill: boolean) => void;
  onBeautifyChange: (patch: Partial<BeautifyState>) => void;
  onTogglePopover: (pop: ActiveToolbarPopover) => void;
  onUndo: () => void;
  onRedo: () => void;
  onExport: (action: ScreenshotExportAction) => void;
  onOcr: () => void;
}

const ToolGlyph: React.FC<{ id: AnnotationTool }> = ({ id }) => {
  switch (id) {
    case 'select':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M5 3.2 15.6 9.4l-4.5 1.1-1.6 4.5z" />
        </svg>
      );
    case 'pencil':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4 16.2l.9-3.1 7.7-7.7a1.5 1.5 0 0 1 2.1 0l.9.9a1.5 1.5 0 0 1 0 2.1L7.9 16z" />
        </svg>
      );
    case 'arrow':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4.8 15.2 15.2 4.8M15.2 4.8H9.6M15.2 4.8v5.6" />
        </svg>
      );
    case 'rect':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <rect x="3.7" y="5" width="12.6" height="10" rx="2.2" />
        </svg>
      );
    case 'ellipse':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <ellipse cx="10" cy="10" rx="6.4" ry="5.2" />
        </svg>
      );
    case 'text':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M5 5.4h10M10 5.4v9.2M7.6 14.6h4.8" />
        </svg>
      );
    case 'highlighter':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M11.8 3.6 16.4 8.2l-5.7 5.7H6.4L4.6 12z" />
          <path d="M3.4 17.2h13.2" />
        </svg>
      );
    case 'line':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4.8 15.2 15.2 4.8" />
        </svg>
      );
    case 'blur':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <rect x="3.6" y="3.6" width="5" height="5" rx="1" />
          <rect x="11.4" y="3.6" width="5" height="5" rx="1" opacity="0.45" />
          <rect x="3.6" y="11.4" width="5" height="5" rx="1" opacity="0.45" />
          <rect x="11.4" y="11.4" width="5" height="5" rx="1" />
        </svg>
      );
    case 'blurpen':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4 16.2l.9-3.1 7.7-7.7a1.5 1.5 0 0 1 2.1 0l.9.9a1.5 1.5 0 0 1 0 2.1L7.9 16z" opacity="0.6" />
          <path d="M3.6 17.2h12.8" />
          <circle cx="13.6" cy="6.4" r="2.2" opacity="0.4" />
        </svg>
      );
    case 'counter':
      return (
        <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <circle cx="10" cy="10" r="6.4" />
          <path d="M8.9 8.3 10.4 7.3v5.4" />
        </svg>
      );
  }
};

export const EditorToolbar: React.FC<EditorToolbarProps> = ({
  tool,
  color,
  strokeStep,
  fill,
  beautify,
  accentHex,
  baseCanvasHex,
  canUndo,
  canRedo,
  hasSession,
  busyAction,
  openPopover,
  onSelectTool,
  onSelectColor,
  onSelectStrokeStep,
  onSelectFill,
  onBeautifyChange,
  onTogglePopover,
  onUndo,
  onRedo,
  onExport,
  onOcr,
}) => {
  const swatches = useMemo(() => buildAnnotationSwatches(accentHex), [accentHex]);
  const widthPipPx = strokeStep === 0 ? 4 : strokeStep === 1 ? 6 : 8;

  return (
    <div
      className="se-toolbar"
      role="toolbar"
      aria-label="Инструменты редактора скриншотов"
      onMouseDown={(e) => {
        if ((e.target as HTMLElement).closest('button')) {
          e.preventDefault();
        }
      }}
    >
      <div className="se-toolbar-left">
        <div className="se-tool-group" role="group" aria-label="Инструменты аннотации">
          {ANNOTATION_TOOLS.map((item) => {
            const active = tool === item.id;
            const titleText = item.shortcut ? `${item.label} (${item.shortcut})` : item.label;
            return (
              <button
                key={item.id}
                type="button"
                className={`se-icon-btn${active ? ' is-active' : ''}`}
                aria-label={titleText}
                aria-pressed={active}
                data-tool={item.id}
                disabled={!hasSession}
                onClick={() => onSelectTool(item.id)}
              >
                <ToolGlyph id={item.id} />
                <span className="se-tip" aria-hidden="true">
                  <span>{item.label}</span>
                  {item.shortcut && <kbd className="se-tip-kbd">{item.shortcut}</kbd>}
                </span>
              </button>
            );
          })}
        </div>

        <span className="se-toolbar-sep" aria-hidden="true" />

        {/* Style Swatch + Stroke Width + Fill Popover */}
        <div className="se-popover-anchor">
          <button
            type="button"
            className={`se-icon-btn se-style-trigger${openPopover === 'style' ? ' is-active' : ''}`}
            aria-label="Цвет, толщина и заливка"
            aria-expanded={openPopover === 'style'}
            data-testid="style-popover-trigger"
            disabled={!hasSession}
            onClick={() => onTogglePopover(openPopover === 'style' ? 'none' : 'style')}
          >
            <span
              className={`se-swatch-dot${!fill ? ' is-hollow' : ''}`}
              style={{
                backgroundColor: color,
                borderColor: !fill ? color : 'rgba(244, 244, 246, 0.3)',
              }}
            />
            <span
              className="se-width-pip"
              style={{ width: `${widthPipPx}px`, height: `${widthPipPx}px` }}
            />
            <span className="se-tip" aria-hidden="true">
              <span>Стиль</span>
              <kbd className="se-tip-kbd">Колесо</kbd>
            </span>
          </button>

          {openPopover === 'style' && (
            <div
              className="se-popover se-style-popover"
              role="dialog"
              aria-label="Настройки стиля"
              data-testid="style-popover"
              onMouseDown={(e) => e.stopPropagation()}
            >
              <div className="se-pop-label">Цвет</div>
              <div className="se-swatch-grid" role="radiogroup" aria-label="Палитра цветов">
                {swatches.map((hex, idx) => {
                  const selected = hex.toLowerCase() === color.toLowerCase();
                  return (
                    <button
                      key={`${hex}-${idx}`}
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      aria-label={idx === 0 ? 'Акцент темы' : hex}
                      title={idx === 0 ? 'Акцент темы' : hex}
                      data-swatch-index={idx}
                      className={`se-swatch-chip${selected ? ' is-selected' : ''}`}
                      style={{ backgroundColor: hex }}
                      onClick={() => onSelectColor(hex)}
                    />
                  );
                })}
              </div>

              <div className="se-pop-label">Толщина</div>
              <div className="se-width-row" role="radiogroup" aria-label="Толщина линии">
                {STROKE_WIDTH_STEPS.map((w, idx) => {
                  const step = idx as StrokeWidthStep;
                  const active = strokeStep === step;
                  return (
                    <button
                      key={w}
                      type="button"
                      role="radio"
                      aria-checked={active}
                      aria-label={`Толщина ${idx + 1}`}
                      data-stroke-step={step}
                      className={`se-width-btn${active ? ' is-active' : ''}`}
                      onClick={() => onSelectStrokeStep(step)}
                    >
                      <span
                        className="se-width-line"
                        style={{ height: `${2 + idx * 2}px` }}
                      />
                    </button>
                  );
                })}
              </div>

              <div className="se-seg-row" role="radiogroup" aria-label="Тип фигуры">
                <button
                  type="button"
                  role="radio"
                  aria-checked={!fill}
                  data-fill-mode="outline"
                  className={`se-seg-btn${!fill ? ' is-active' : ''}`}
                  onClick={() => onSelectFill(false)}
                >
                  Контур
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={fill}
                  data-fill-mode="fill"
                  className={`se-seg-btn${fill ? ' is-active' : ''}`}
                  onClick={() => onSelectFill(true)}
                >
                  Заливка
                </button>
              </div>
            </div>
          )}
        </div>

        {/* Beautify trigger + popover */}
        <div className="se-popover-anchor">
          <button
            type="button"
            className={`se-icon-btn${beautify.enabled || openPopover === 'beautify' ? ' is-active' : ''}`}
            aria-label="Оформление (B)"
            aria-pressed={beautify.enabled}
            aria-expanded={openPopover === 'beautify'}
            data-testid="beautify-trigger"
            disabled={!hasSession}
            onClick={() => {
              if (!beautify.enabled) {
                onBeautifyChange({ enabled: true });
                onTogglePopover('beautify');
              } else {
                onTogglePopover(openPopover === 'beautify' ? 'none' : 'beautify');
              }
            }}
          >
            <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <rect x="3.4" y="3.4" width="13.2" height="13.2" rx="3" />
              <rect x="6.4" y="6.4" width="7.2" height="7.2" rx="1.4" fill="currentColor" fillOpacity="0.22" />
            </svg>
            <span className="se-tip" aria-hidden="true">
              <span>Оформление</span>
              <kbd className="se-tip-kbd">B</kbd>
            </span>
          </button>

          {openPopover === 'beautify' && (
            <BeautifyPanel
              state={beautify}
              accentHex={accentHex}
              baseCanvasHex={baseCanvasHex}
              onChange={onBeautifyChange}
            />
          )}
        </div>

        <span className="se-toolbar-sep" aria-hidden="true" />

        {/* Undo / Redo */}
        <div className="se-tool-group" role="group" aria-label="История изменений">
          <button
            type="button"
            className="se-icon-btn"
            aria-label="Отменить (Ctrl+Z)"
            data-action="undo"
            disabled={!hasSession || !canUndo}
            onClick={onUndo}
          >
            <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M6.8 6.6h5.9a3.9 3.9 0 0 1 0 7.8H7.6M6.8 6.6 9.4 4M6.8 6.6 9.4 9.2" />
            </svg>
            <span className="se-tip" aria-hidden="true">
              <span>Отменить</span>
              <kbd className="se-tip-kbd">Ctrl+Z</kbd>
            </span>
          </button>

          <button
            type="button"
            className="se-icon-btn"
            aria-label="Вернуть (Ctrl+Y)"
            data-action="redo"
            disabled={!hasSession || !canRedo}
            onClick={onRedo}
          >
            <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M13.2 6.6H7.3a3.9 3.9 0 0 0 0 7.8h5.1M13.2 6.6 10.6 4M13.2 6.6l-2.6 2.6" />
            </svg>
            <span className="se-tip" aria-hidden="true">
              <span>Вернуть</span>
              <kbd className="se-tip-kbd">Ctrl+Y</kbd>
            </span>
          </button>
        </div>
      </div>

      {/* Right-aligned Export & Utility Actions */}
      <div className="se-toolbar-right">
        <button
          type="button"
          className={`se-icon-btn${busyAction === 'ocr' ? ' is-busy' : ''}`}
          aria-label="Распознать текст (Ctrl+T)"
          data-action="ocr"
          disabled={!hasSession || busyAction !== null}
          onClick={onOcr}
        >
          {busyAction === 'ocr' ? (
            <span className="se-spinner" aria-hidden="true" />
          ) : (
            <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <rect x="4.6" y="3.8" width="10.8" height="12.4" rx="1.6" />
              <path d="M7.2 7.4h5.6M7.2 10h5.6M7.2 12.6h3.4" />
            </svg>
          )}
          <span className="se-tip" aria-hidden="true">
            <span>Текст (OCR)</span>
            <kbd className="se-tip-kbd">Ctrl+T</kbd>
          </span>
        </button>

        <button
          type="button"
          className={`se-icon-btn${busyAction === 'upload' ? ' is-busy' : ''}`}
          aria-label="Загрузить и получить ссылку (Ctrl+L)"
          data-action="upload"
          disabled={!hasSession || busyAction !== null}
          onClick={() => onExport('upload')}
        >
          {busyAction === 'upload' ? (
            <span className="se-spinner" aria-hidden="true" />
          ) : (
            <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M8.4 11.6a3 3 0 0 0 4.2 0l2.6-2.6a3 3 0 0 0-4.2-4.2l-1 1" />
              <path d="M11.6 8.4a3 3 0 0 0-4.2 0l-2.6 2.6a3 3 0 0 0 4.2 4.2l1-1" />
            </svg>
          )}
          <span className="se-tip" aria-hidden="true">
            <span>Ссылка</span>
            <kbd className="se-tip-kbd">Ctrl+L</kbd>
          </span>
        </button>

        <button
          type="button"
          className="se-icon-btn"
          aria-label="Сохранить (Ctrl+S)"
          data-action="save"
          disabled={!hasSession || busyAction !== null}
          onClick={() => onExport('save')}
        >
          <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M10 3.6v7.8M10 11.4 7.2 8.6M10 11.4l2.8-2.8M4.4 15.4h11.2" />
          </svg>
          <span className="se-tip" aria-hidden="true">
            <span>Сохранить</span>
            <kbd className="se-tip-kbd">Ctrl+S</kbd>
          </span>
        </button>

        <button
          type="button"
          className="se-icon-btn"
          aria-label="Сохранить как (Ctrl+Shift+S)"
          data-action="save_as"
          disabled={!hasSession || busyAction !== null}
          onClick={() => onExport('save_as')}
        >
          <svg className="ic16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M3.6 6.2h4.4l1.5 1.8h6.9v7.6H3.6z" />
            <path d="M10 10.2v3.4M10 13.6l-1.5-1.5M10 13.6l1.5-1.5" />
          </svg>
          <span className="se-tip" aria-hidden="true">
            <span>Сохранить как</span>
            <kbd className="se-tip-kbd">Ctrl+Shift+S</kbd>
          </span>
        </button>

        <button
          type="button"
          className="se-cta-btn"
          aria-label="Копировать (Ctrl+C)"
          data-action="copy"
          disabled={!hasSession || busyAction !== null}
          onClick={() => onExport('copy_close')}
        >
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <rect x="7.2" y="7.2" width="8.8" height="8.8" rx="2.2" />
            <path d="M12.8 4.4H6a1.6 1.6 0 0 0-1.6 1.6v6.8" />
          </svg>
          <span className="se-cta-label">Копировать</span>
          <span className="se-tip" aria-hidden="true">
            <span>Копировать</span>
            <kbd className="se-tip-kbd">Ctrl+C · Enter</kbd>
          </span>
        </button>
      </div>
    </div>
  );
};
