import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronRightIcon, XIcon10 } from './Icons';

export const UNIFIED_CONTEXT_MENU_WIDTH = 268;

export type UnifiedContextEntry =
  | {
      kind: 'item';
      id: string;
      label: string;
      icon?: React.ReactNode;
      hint?: string;
      danger?: boolean;
      disabled?: boolean;
      chevron?: boolean;
      active?: boolean;
      title?: string;
      onSelect: () => void;
    }
  | {
      kind: 'row';
      id: string;
      ariaLabel?: string;
      items: UnifiedContextItem[];
      onBack?: () => void;
    }
  | {
      kind: 'separator';
      id: string;
    }
  | {
      kind: 'label';
      id: string;
      text: string;
      /** 'section' = larger top header style; 'sub' = subtle group caption */
      variant?: 'section' | 'sub';
    }
  | {
      kind: 'custom';
      id: string;
      render: () => React.ReactNode;
    };

export type UnifiedContextItem = Extract<UnifiedContextEntry, { kind: 'item' }>;

export function getFocusableContextItems(entries: readonly UnifiedContextEntry[]): UnifiedContextItem[] {
  const out: UnifiedContextItem[] = [];
  for (const entry of entries) {
    if (entry.kind === 'item' && !entry.disabled) {
      out.push(entry);
    } else if (entry.kind === 'row') {
      for (const sub of entry.items) {
        if (!sub.disabled) out.push(sub);
      }
    }
  }
  return out;
}

export function stepUnifiedContextFocus(
  currentIdx: number,
  delta: 1 | -1,
  itemCount: number,
): number {
  if (itemCount <= 0) return -1;
  if (currentIdx < 0 || currentIdx >= itemCount) {
    return delta > 0 ? 0 : itemCount - 1;
  }
  return (currentIdx + delta + itemCount) % itemCount;
}

/**
 * Pure guard deciding whether `UnifiedContextMenu`'s global capture-phase Enter/Space handler
 * should trigger `focusableItems[focusedIdx]`. Returns `false` when DOM focus rests on another
 * interactive control INSIDE the menu (e.g. Win+X «Назад» button or a header action) so Enter
 * activates that control natively instead of invoking a stale focused menu item such as «Выкл».
 * Background controls outside the menu (Search `<input>`, `.tray-cell`, `.game-card-more-btn`)
 * MUST NOT block activation of a highlighted menu item.
 */
export function shouldHandleContextMenuActivateKey(
  focusedIdx: number,
  itemCount: number,
  activeIsOtherControlInsideMenu: boolean,
): boolean {
  if (focusedIdx < 0 || focusedIdx >= itemCount) return false;
  if (activeIsOtherControlInsideMenu) return false;
  return true;
}

export interface UnifiedContextMenuProps {
  entries: readonly UnifiedContextEntry[];
  header?: string;
  headerRight?: React.ReactNode;
  error?: string | null;
  className?: string;
  scrollClassName?: string;
  style?: React.CSSProperties;
  /** 'floating' = fixed-position popover menu (Start); 'embedded' = inside flyout / tray overlay */
  mode?: 'floating' | 'embedded';
  phase?: 'hidden' | 'entering' | 'open' | 'closing';
  ariaLabel?: string;
  onClose?: () => void;
  /** Capture document-level keyboard navigation while mounted/open (defaults to true) */
  keyboardEnabled?: boolean;
  /** External ref forwarded to the menu root element */
  menuRef?: React.Ref<HTMLDivElement>;
  /** Target identity key; changing it resets focusedIdx so retargeted menus never carry stale danger focus */
  resetKey?: string;
  onClick?: React.MouseEventHandler<HTMLDivElement>;
  onContextMenu?: React.MouseEventHandler<HTMLDivElement>;
  onMouseDown?: React.MouseEventHandler<HTMLDivElement>;
}

/**
 * Shared Obsidian Layered Glass Context Menu (`UnifiedContextMenu`).
 * Unifies Start, Taskbar, Tray, and Flyout context menus with consistent jitter-free motion
 * (pure translate+opacity, zero SVG-distorting scale transforms), custom dark scrollbars,
 * and full circular keyboard navigation (`ArrowUp`/`ArrowDown`/`Home`/`End`/`Enter`/`Escape`).
 */
export const UnifiedContextMenu: React.FC<UnifiedContextMenuProps> = ({
  entries,
  header,
  headerRight,
  error,
  className,
  scrollClassName,
  style,
  mode = 'floating',
  phase,
  ariaLabel,
  onClose,
  keyboardEnabled = true,
  menuRef,
  resetKey,
  onClick,
  onContextMenu,
  onMouseDown,
}) => {
  const focusableItems = useMemo(() => getFocusableContextItems(entries), [entries]);
  const [focusedIdx, setFocusedIdx] = useState<number>(-1);
  const rootElRef = useRef<HTMLDivElement | null>(null);
  const itemRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const focusableIdsSig = useMemo(
    () => focusableItems.map((it) => it.id).join('|'),
    [focusableItems],
  );

  const assignRootRef = (node: HTMLDivElement | null) => {
    rootElRef.current = node;
    if (typeof menuRef === 'function') {
      menuRef(node);
    } else if (menuRef && typeof menuRef === 'object') {
      (menuRef as React.MutableRefObject<HTMLDivElement | null>).current = node;
    }
  };

  useEffect(() => {
    setFocusedIdx(-1);
  }, [resetKey, header, focusableIdsSig, keyboardEnabled]);

  useEffect(() => {
    if (!keyboardEnabled || phase === 'closing' || phase === 'hidden') return;
    const focusMenuButton = (btn: HTMLButtonElement | undefined) => {
      if (!btn) return;
      btn.focus({ preventScroll: true });
      if (typeof btn.scrollIntoView === 'function') {
        btn.scrollIntoView({ block: 'nearest' });
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (onClose) {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
        return;
      }
      if (focusableItems.length === 0) return;

      if (e.key === 'ArrowDown' || e.key === 'ArrowRight') {
        e.preventDefault();
        e.stopPropagation();
        setFocusedIdx((prev) => {
          const next = stepUnifiedContextFocus(prev, 1, focusableItems.length);
          const item = focusableItems[next];
          if (item) focusMenuButton(itemRefs.current.get(item.id));
          return next;
        });
      } else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') {
        e.preventDefault();
        e.stopPropagation();
        setFocusedIdx((prev) => {
          const next = stepUnifiedContextFocus(prev, -1, focusableItems.length);
          const item = focusableItems[next];
          if (item) focusMenuButton(itemRefs.current.get(item.id));
          return next;
        });
      } else if (e.key === 'Home') {
        e.preventDefault();
        e.stopPropagation();
        setFocusedIdx(0);
        const item = focusableItems[0];
        if (item) focusMenuButton(itemRefs.current.get(item.id));
      } else if (e.key === 'End') {
        e.preventDefault();
        e.stopPropagation();
        const last = focusableItems.length - 1;
        setFocusedIdx(last);
        const item = focusableItems[last];
        if (item) focusMenuButton(itemRefs.current.get(item.id));
      } else if (e.key === 'Enter' || e.key === ' ') {
        const activeEl =
          (e.target instanceof HTMLElement ? e.target : null) ??
          (document.activeElement instanceof HTMLElement ? document.activeElement : null);
        const expectedBtn =
          focusedIdx >= 0 ? itemRefs.current.get(focusableItems[focusedIdx]?.id ?? '') : undefined;
        const interactiveTarget = activeEl?.closest('button, a, input, select, textarea') ?? null;
        const insideMenu = Boolean(
          interactiveTarget && rootElRef.current && rootElRef.current.contains(interactiveTarget),
        );
        const activeIsOtherControlInsideMenu = Boolean(
          insideMenu && interactiveTarget !== expectedBtn,
        );
        if (
          shouldHandleContextMenuActivateKey(
            focusedIdx,
            focusableItems.length,
            activeIsOtherControlInsideMenu,
          )
        ) {
          e.preventDefault();
          e.stopPropagation();
          focusableItems[focusedIdx]?.onSelect();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [keyboardEnabled, phase, focusableItems, focusedIdx, onClose]);

  const focusIndexById = useMemo(() => {
    const map = new Map<string, number>();
    focusableItems.forEach((it, idx) => map.set(it.id, idx));
    return map;
  }, [focusableItems]);

  const rootClass = [
    'ucm-root',
    mode === 'floating' ? 'ucm-floating' : 'ucm-embedded',
    className ?? '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div
      ref={assignRootRef}
      role="menu"
      aria-label={ariaLabel || header || 'Контекстное меню'}
      className={rootClass}
      data-phase={phase}
      style={style}
      onClick={onClick}
      onContextMenu={onContextMenu}
      onMouseDown={onMouseDown}
    >
      {(header || headerRight) && (
        <div className="ucm-head">
          {header && (
            <div className="ctx-sec ucm-head-title" title={header}>
              {header}
            </div>
          )}
          {headerRight}
        </div>
      )}

      <div className={`ctx-scroll ucm-scroll${scrollClassName ? ` ${scrollClassName}` : ''}`}>
        {entries.map((entry) => {
          if (entry.kind === 'separator') {
            return <div key={entry.id} role="separator" className="ctx-sep" />;
          }
          if (entry.kind === 'label') {
            return (
              <div
                key={entry.id}
                className={entry.variant === 'sub' ? 'ctx-subsec' : 'ctx-sec'}
                title={entry.text}
              >
                {entry.text}
              </div>
            );
          }
          if (entry.kind === 'custom') {
            return <React.Fragment key={entry.id}>{entry.render()}</React.Fragment>;
          }
          if (entry.kind === 'row') {
            return (
              <div key={entry.id} className="ctx-power-slot">
                <div className="ctx-power-bar" role="group" aria-label={entry.ariaLabel || 'Действия'}>
                  {entry.items.map((sub) => {
                    const subIdx = focusIndexById.get(sub.id) ?? -1;
                    const subFocused = subIdx >= 0 && subIdx === focusedIdx;
                    return (
                      <button
                        key={sub.id}
                        ref={(el) => {
                          if (el) {
                            itemRefs.current.set(sub.id, el);
                          } else {
                            itemRefs.current.delete(sub.id);
                          }
                        }}
                        type="button"
                        role="menuitem"
                        disabled={sub.disabled}
                        className={`ctx-power-pill ${sub.danger ? 'danger' : ''} ${subFocused ? 'focused' : ''}`.trim()}
                        title={sub.title || sub.label}
                        onMouseEnter={() => {
                          if (!sub.disabled && subIdx >= 0) setFocusedIdx(subIdx);
                        }}
                        onFocus={() => {
                          if (!sub.disabled && subIdx >= 0) setFocusedIdx(subIdx);
                        }}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (sub.disabled) return;
                          sub.onSelect();
                        }}
                      >
                        {sub.icon}
                        <span>{sub.label}</span>
                      </button>
                    );
                  })}
                  {entry.onBack && (
                    <button
                      type="button"
                      className="ctx-power-back"
                      aria-label="Назад"
                      onMouseEnter={() => setFocusedIdx(-1)}
                      onFocus={() => setFocusedIdx(-1)}
                      onClick={(e) => {
                        e.stopPropagation();
                        entry.onBack?.();
                      }}
                    >
                      <XIcon10 />
                    </button>
                  )}
                </div>
              </div>
            );
          }

          const fIdx = focusIndexById.get(entry.id) ?? -1;
          const isFocused = fIdx >= 0 && fIdx === focusedIdx;
          const btnClass = [
            'ctx-item',
            'ucm-item',
            entry.danger ? 'danger' : '',
            entry.active ? 'active' : '',
            isFocused ? 'focused' : '',
          ]
            .filter(Boolean)
            .join(' ');

          return (
            <button
              key={entry.id}
              ref={(el) => {
                if (el) {
                  itemRefs.current.set(entry.id, el);
                } else {
                  itemRefs.current.delete(entry.id);
                }
              }}
              type="button"
              role="menuitem"
              disabled={entry.disabled}
              className={btnClass}
              title={entry.title || entry.label}
              onMouseEnter={() => {
                if (!entry.disabled && fIdx >= 0) setFocusedIdx(fIdx);
              }}
              onFocus={() => {
                if (!entry.disabled && fIdx >= 0) setFocusedIdx(fIdx);
              }}
              onClick={(e) => {
                e.stopPropagation();
                if (entry.disabled) return;
                entry.onSelect();
              }}
            >
              {entry.icon && <span className="ucm-item-ic">{entry.icon}</span>}
              <span className="ctx-item-label">{entry.label}</span>
              {entry.hint && <span className="ucm-item-hint">{entry.hint}</span>}
              {entry.chevron && (
                <span className="ctx-item-chevron" aria-hidden="true">
                  <ChevronRightIcon className="ic12" />
                </span>
              )}
            </button>
          );
        })}

        {error && (
          <div className="ctx-err" role="alert">
            {error}
          </div>
        )}
      </div>
    </div>
  );
};
