import React, { useCallback, useEffect, useState } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import '../styles/shell-host.css';
import {
  getShellWindowState,
  hideShellWindow,
  isTauri,
  minimizeShellWindow,
  onEvent,
  openStyleStudio,
  setShellWindowAlwaysOnTop,
  startFramelessResize,
  toggleMaximizeShellWindow,
  type DesktopWindowLabel,
  type OverlayWindowLabel,
  type ResizeEdge,
  type ShellWindowState,
} from '../lib/ipc';
import { DESKTOP_HOST_META, RESIZE_HANDLES } from '../lib/shellHostLogic';
import { CloseWindowIcon, PaletteIcon } from './Icons';

export interface ShellHostFrameProps {
  label: DesktopWindowLabel;
  title?: string;
  hotkeyHint?: string;
  supportsAlwaysOnTop?: boolean;
  headerExtras?: React.ReactNode;
  children?: React.ReactNode;
}

const ShellBrandGlyph: React.FC<{ label: DesktopWindowLabel }> = ({ label }) =>
  label === 'explorer' ? (
    <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
      <path
        d="M2 4.5C2 3.67 2.67 3 3.5 3H6.4L7.7 4.4H12.5C13.33 4.4 14 5.07 14 5.9V11.5C14 12.33 13.33 13 12.5 13H3.5C2.67 13 2 12.33 2 11.5V4.5Z"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinejoin="round"
      />
    </svg>
  ) : (
    <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
      <path
        d="M2 9.5H4.8L6.6 4.5L9.2 11.5L11 7.5H14"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );

const PinGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path
      d="M5.5 3H10.5L9.75 7.25L12 9.5V10.5H8.6V14L8 14.5L7.4 14V10.5H4V9.5L6.25 7.25L5.5 3Z"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinejoin="round"
    />
  </svg>
);

const MinimizeGlyph: React.FC = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M2 6.5H10" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
  </svg>
);

const MaximizeGlyph: React.FC<{ maximized: boolean }> = ({ maximized }) =>
  maximized ? (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="3.8" width="6" height="6" rx="1" stroke="currentColor" strokeWidth="1.3" />
      <path
        d="M4.2 3.8V2.8C4.2 2.47 4.47 2.2 4.8 2.2H9.2C9.53 2.2 9.8 2.47 9.8 2.8V7.2C9.8 7.53 9.53 7.8 9.2 7.8H8.2"
        stroke="currentColor"
        strokeWidth="1.3"
      />
    </svg>
  ) : (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="1.2" stroke="currentColor" strokeWidth="1.3" />
    </svg>
  );

export const ShellHostFrame: React.FC<ShellHostFrameProps> = ({
  label,
  title,
  hotkeyHint,
  supportsAlwaysOnTop,
  headerExtras,
  children,
}) => {
  const meta = DESKTOP_HOST_META[label];
  const resolvedTitle = title ?? meta.title;
  const resolvedHotkey = hotkeyHint ?? meta.hotkeyHint;
  const showPinToggle = supportsAlwaysOnTop ?? meta.supportsAlwaysOnTop;

  const [winState, setWinState] = useState<ShellWindowState>({
    label,
    visible: true,
    maximized: false,
    alwaysOnTop: false,
    idleSuspended: false,
  });

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    void getShellWindowState(label)
      .then((next) => {
        if (active && next) setWinState(next);
      })
      .catch(() => {});

    let unlisten: (() => void) | null = null;
    void onEvent<ShellWindowState>('shell-window-state', (payload) => {
      if (active && payload && payload.label === label) {
        setWinState(payload);
      }
    }).then((fn) => {
      if (!active) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [label]);

  const handleToggleMaximize = useCallback(async () => {
    if (!isTauri()) {
      setWinState((prev) => ({ ...prev, maximized: !prev.maximized }));
      return;
    }
    try {
      const next = await toggleMaximizeShellWindow(label);
      setWinState(next);
    } catch {
      // keep previous state on IPC failure
    }
  }, [label]);

  const handleToggleAlwaysOnTop = useCallback(async () => {
    const nextVal = !winState.alwaysOnTop;
    if (!isTauri()) {
      setWinState((prev) => ({ ...prev, alwaysOnTop: nextVal }));
      return;
    }
    try {
      const next = await setShellWindowAlwaysOnTop(label, nextVal);
      setWinState(next);
    } catch {
      // keep previous state on IPC failure
    }
  }, [label, winState.alwaysOnTop]);

  const handleMinimize = useCallback(() => {
    if (!isTauri()) return;
    void minimizeShellWindow(label).catch(() => {});
  }, [label]);

  const handleHide = useCallback(() => {
    if (!isTauri()) {
      setWinState((prev) => ({ ...prev, visible: false }));
      return;
    }
    void hideShellWindow(label).catch(() => {});
  }, [label]);

  const handleResizeStart = useCallback(
    (edge: ResizeEdge, event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || winState.maximized) return;
      event.preventDefault();
      event.stopPropagation();
      if (isTauri()) {
        void startFramelessResize(label, edge).catch(() => {});
      }
    },
    [label, winState.maximized],
  );

  const handleHeaderMouseDown = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      if (event.button !== 0 || event.detail > 1 || winState.maximized) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('button, input, select, textarea, a, [data-no-drag="true"]')) {
        return;
      }
      if (isTauri()) {
        try {
          void getCurrentWebviewWindow().startDragging().catch(() => {});
        } catch {
          // ignore outside Tauri window context
        }
      }
    },
    [winState.maximized],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        handleHide();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleHide]);

  return (
    <div className="shell-host-root" data-shell-window={label}>
      {!winState.maximized &&
        RESIZE_HANDLES.map((handle) => (
          <div
            key={handle.edge}
            className="shell-resize-handle"
            data-edge={handle.edge}
            role="presentation"
            aria-label={handle.ariaLabel}
            onMouseDown={(event) => handleResizeStart(handle.edge, event)}
          />
        ))}

      <div
        className="shell-host-chassis"
        data-maximized={winState.maximized ? 'true' : 'false'}
        data-always-on-top={winState.alwaysOnTop ? 'true' : 'false'}
      >
        <header className="shell-host-header">
          <div
            className="shell-host-drag"
            onMouseDown={handleHeaderMouseDown}
            onDoubleClick={() => void handleToggleMaximize()}
          >
            <span className="shell-host-mark">
              <ShellBrandGlyph label={label} />
            </span>
            <span className="shell-host-title">{resolvedTitle}</span>
            {resolvedHotkey && <span className="shell-host-kbd">{resolvedHotkey}</span>}
          </div>

          {headerExtras && <div className="shell-host-extras">{headerExtras}</div>}

          <div className="shell-host-actions">
            <button
              type="button"
              className="shell-win-btn"
              title="Открыть Студию стиля"
              aria-label="Студия стиля"
              onClick={() => void openStyleStudio(label).catch(() => {})}
            >
              <PaletteIcon className="ic14" />
              <span>Студия стиля</span>
            </button>

            {showPinToggle && (
              <button
                type="button"
                className={`shell-win-btn${winState.alwaysOnTop ? ' is-active' : ''}`}
                aria-pressed={winState.alwaysOnTop}
                title="Поверх всех окон"
                aria-label="Поверх всех окон"
                onClick={() => void handleToggleAlwaysOnTop()}
              >
                <PinGlyph />
              </button>
            )}

            <span className="shell-win-divider" aria-hidden="true" />

            <button
              type="button"
              className="shell-win-btn"
              title="Свернуть"
              aria-label="Свернуть окно"
              onClick={handleMinimize}
            >
              <MinimizeGlyph />
            </button>

            <button
              type="button"
              className="shell-win-btn"
              title={winState.maximized ? 'Восстановить размер' : 'Развернуть'}
              aria-label={winState.maximized ? 'Восстановить размер' : 'Развернуть окно'}
              onClick={() => void handleToggleMaximize()}
            >
              <MaximizeGlyph maximized={winState.maximized} />
            </button>

            <button
              type="button"
              className="shell-win-btn is-close"
              title="Скрыть окно"
              aria-label="Скрыть окно"
              onClick={handleHide}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>
        </header>

        <main className="shell-host-body obs-scrim-surface">
          {children ?? (
            <div className="shell-host-stage">
              <div className="shell-host-summary">
                <div className="shell-host-eyebrow">PRISMBAR 2.0 · FRAMELESS HOST</div>
                <h1 className="shell-host-heading">{resolvedTitle}</h1>
                <p className="shell-host-sub">{meta.subtitle}</p>
              </div>

              <div className="shell-host-metrics">
                <div className="shell-host-card">
                  <span className="shell-host-card-label">Горячая клавиша</span>
                  <span className="shell-host-card-value">{resolvedHotkey}</span>
                </div>
                <div className="shell-host-card">
                  <span className="shell-host-card-label">Режим окна</span>
                  <span className="shell-host-card-value">
                    {winState.maximized
                      ? 'Развёрнуто'
                      : winState.alwaysOnTop
                        ? 'Поверх всех окон'
                        : 'Обычное окно'}
                  </span>
                </div>
                <div className="shell-host-card">
                  <span className="shell-host-card-label">Границы ресайза</span>
                  <span className="shell-host-card-value">8 зон · 6px / 10px</span>
                </div>
              </div>

              <div className="shell-host-footer">
                <span>{meta.moduleStage}</span>
                <span>Esc · скрыть</span>
              </div>
            </div>
          )}
        </main>
      </div>
    </div>
  );
};

export const DesktopHostView: React.FC<{ label: DesktopWindowLabel }> = ({ label }) => (
  <ShellHostFrame label={label} />
);

export const OverlayHostView: React.FC<{ label: OverlayWindowLabel }> = ({ label }) => {
  useEffect(() => {
    if (label === 'osd') return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && isTauri()) {
        void hideShellWindow(label).catch(() => {});
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [label]);

  if (label === 'alttab') {
    return (
      <div className="shell-overlay-root" data-shell-window="alttab">
        <div className="shell-alttab-card" role="dialog" aria-label="Переключатель окон">
          <div className="shell-alttab-head">
            <span className="shell-alttab-title">Переключатель окон</span>
            <span className="shell-host-kbd">Alt+Tab</span>
          </div>
          <div className="shell-alttab-strip">
            <div className="shell-alttab-slot is-selected">
              <span className="shell-alttab-slot-name">Obsidian Explorer</span>
              <span className="shell-alttab-slot-meta">DWM Thumbnail · Эпик 4</span>
            </div>
            <div className="shell-alttab-slot">
              <span className="shell-alttab-slot-name">Obsidian Task Manager</span>
              <span className="shell-alttab-slot-meta">DWM Thumbnail · Эпик 4</span>
            </div>
            <div className="shell-alttab-slot">
              <span className="shell-alttab-slot-name">PrismBar Shell</span>
              <span className="shell-alttab-slot-meta">Без размытия · AD-12</span>
            </div>
          </div>
        </div>
      </div>
    );
  }

  if (label === 'osd') {
    return (
      <div className="shell-overlay-root shell-osd-root" data-shell-window="osd">
        <div className="shell-osd-pill" role="status" aria-live="polite" aria-label="Системный индикатор">
          <span className="shell-osd-icon" aria-hidden="true">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none">
              <path
                d="M3 6.2H5.8L9.5 3.2V12.8L5.8 9.8H3V6.2Z"
                stroke="currentColor"
                strokeWidth="1.4"
                strokeLinejoin="round"
              />
              <path
                d="M11.6 5.6C12.5 6.8 12.5 9.2 11.6 10.4"
                stroke="currentColor"
                strokeWidth="1.4"
                strokeLinecap="round"
              />
            </svg>
          </span>
          <div className="shell-osd-body">
            <div className="shell-osd-row">
              <span className="shell-osd-label">Громкость</span>
              <span className="shell-osd-val">64%</span>
            </div>
            <div className="shell-osd-track">
              <div className="shell-osd-fill" />
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="shell-overlay-root" data-shell-window="clipboard">
      <div className="shell-clipboard-card" role="dialog" aria-label="Буфер обмена">
        <header className="shell-clipboard-head">
          <span className="shell-host-title">Буфер обмена</span>
          <div className="shell-host-actions">
            <span className="shell-host-kbd">Win+V</span>
            <button
              type="button"
              className="shell-win-btn is-close"
              aria-label="Скрыть буфер обмена"
              onClick={() => {
                if (isTauri()) void hideShellWindow('clipboard').catch(() => {});
              }}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>
        </header>
        <div className="shell-clipboard-body obs-scrim-surface">
          <div className="shell-host-card">
            <span className="shell-host-card-label">Статус хоста</span>
            <span className="shell-host-card-value">Готов · интерфейс Win+V в Эпике 4</span>
          </div>
        </div>
      </div>
    </div>
  );
};
