import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  clampContextMenuPosition,
  computeSlidingTrackOffset,
  type ClampedMenuPosition,
} from '../lib/explorerContextMenuLogic';
import { CheckIcon, ChevronLeftIcon, ChevronRightIcon, XIcon10 } from './Icons';

export const UNIFIED_CONTEXT_MENU_WIDTH = 268;

export type UnifiedContextEntry =
  | {
      kind: 'item';
      id: string;
      label: string;
      /** Optional secondary muted mono description line (e.g. startup folder path) */
      subtitle?: string;
      icon?: React.ReactNode;
      /** Optional native extracted icon data URI (rendered crisp without HTML5 dragging) */
      iconData?: string | null;
      hint?: string;
      /** Optional compact badge pill shown before hint/chevron (e.g. "Shell", "Рекомендуется") */
      badge?: string;
      danger?: boolean;
      /** Visual tone ('default' | 'danger' | 'muted'); `danger: true` aliases `tone: 'danger'` */
      tone?: 'default' | 'danger' | 'muted';
      disabled?: boolean;
      chevron?: boolean;
      /** Marks a 1-level submenu trigger (`aria-haspopup="menu"`, `ArrowRight` opens via `onSelect`) */
      hasSubmenu?: boolean;
      active?: boolean;
      /** Renders as `role="menuitemcheckbox"` with `aria-checked` and accent checkmark styling */
      checked?: boolean;
      title?: string;
      /** Optional `data-ctx-action` attribute for test & automation selectors */
      dataAction?: string;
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
 * Pure helper resolving initial keyboard focus index from `initialFocusId`
 * (used when entering sub-panels or returning focus to a parent trigger row).
 */
export function resolveInitialContextFocusIdx(
  focusableItems: readonly UnifiedContextItem[],
  initialFocusId?: string | null,
): number {
  if (!initialFocusId) return -1;
  return focusableItems.findIndex((it) => it.id === initialFocusId);
}

/**
 * Pure helper mapping viewport flip flags to origin-aware CSS `transform-origin`
 * so context menus always expand directly out from their click/anchor quadrant.
 */
export function computeUnifiedMenuOrigin(flippedX: boolean, flippedY: boolean): string {
  return `${flippedY ? 'bottom' : 'top'} ${flippedX ? 'right' : 'left'}`;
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
  headerBadge?: React.ReactNode;
  headerRight?: React.ReactNode;
  /** Optional 1-level sub-panel header with Back trigger (`ArrowLeft`/`Backspace`/`Escape` returns to root) */
  subheadTitle?: string;
  onSubheadBack?: () => void;
  /** Optional footer slot rendered inside the scroll container (e.g. async shell-verb hydrating note) */
  footer?: React.ReactNode;
  error?: string | null;
  className?: string;
  scrollClassName?: string;
  style?: React.CSSProperties;
  /** 'floating' = fixed-position popover menu; 'embedded' = inside flyout / tray overlay */
  mode?: 'floating' | 'embedded';
  phase?: 'hidden' | 'entering' | 'open' | 'closing';
  ariaLabel?: string;
  onClose?: () => void;
  /** Capture document-level keyboard navigation while mounted/open (defaults to true) */
  keyboardEnabled?: boolean;
  /** Origin-aware viewport anchoring; computes integer left/top and dynamic `transform-origin` */
  anchorX?: number;
  anchorY?: number;
  /** Bottom viewport inset reserved during clamping (e.g. 36px Explorer status bar) */
  viewportBottomInset?: number;
  /** Preferred width used for initial clamping & styling when `anchorX`/`anchorY` are provided */
  menuWidth?: number;
  /** Edge viewport clamping margin in px (default 8) */
  viewportMargin?: number;
  /** Enable single GPU-composited sliding highlight track (`data-ctx-track="true"`) */
  slidingTrack?: boolean;
  /** Automatically call `onClose` on outside mousedown or window blur */
  closeOnOutsideClick?: boolean;
  /** Extra `data-*` attributes applied to the root `role="menu"` element */
  rootDataAttrs?: Record<string, string | undefined>;
  /** Optional item id to highlight immediately when `resetKey` / `subheadTitle` transitions */
  initialFocusId?: string | null;
  /** External ref forwarded to the menu root element */
  menuRef?: React.Ref<HTMLDivElement>;
  /** Target identity key; changing it resets focusedIdx so retargeted menus never carry stale danger focus */
  resetKey?: string;
  onClick?: React.MouseEventHandler<HTMLDivElement>;
  onContextMenu?: React.MouseEventHandler<HTMLDivElement>;
  onMouseDown?: React.MouseEventHandler<HTMLDivElement>;
  onPointerDown?: React.PointerEventHandler<HTMLDivElement>;
}

/**
 * Shared Architectural Obsidian Context Menu (`UnifiedContextMenu`).
 * Unifies Start, Taskbar, Tray, Flyout, Obsidian Explorer, and Obsidian Task Manager menus
 * with origin-aware viewport clamping, optional GPU sliding highlight track, 1-level sub-panels,
 * custom 6px dark scrollbars, and full circular keyboard navigation.
 */
export const UnifiedContextMenu: React.FC<UnifiedContextMenuProps> = ({
  entries,
  header,
  headerBadge,
  headerRight,
  subheadTitle,
  onSubheadBack,
  footer,
  error,
  className,
  scrollClassName,
  style,
  mode = 'floating',
  phase,
  ariaLabel,
  onClose,
  keyboardEnabled = true,
  anchorX,
  anchorY,
  viewportBottomInset = 0,
  menuWidth = UNIFIED_CONTEXT_MENU_WIDTH,
  viewportMargin = 8,
  slidingTrack = false,
  closeOnOutsideClick = false,
  rootDataAttrs,
  initialFocusId,
  menuRef,
  resetKey,
  onClick,
  onContextMenu,
  onMouseDown,
  onPointerDown,
}) => {
  const focusableItems = useMemo(() => getFocusableContextItems(entries), [entries]);
  const [focusedIdx, setFocusedIdx] = useState<number>(() =>
    resolveInitialContextFocusIdx(focusableItems, initialFocusId),
  );
  const rootElRef = useRef<HTMLDivElement | null>(null);
  const itemRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const [trackMetrics, setTrackMetrics] = useState<{
    y: number;
    height: number;
    visible: boolean;
  }>({ y: 0, height: 32, visible: false });

  const focusableIdsSig = useMemo(
    () => focusableItems.map((it) => it.id).join('|'),
    [focusableItems],
  );

  const rowItemIds = useMemo(() => {
    const ids = new Set<string>();
    for (const entry of entries) {
      if (entry.kind === 'row') {
        for (const sub of entry.items) ids.add(sub.id);
      }
    }
    return ids;
  }, [entries]);

  const hasAnchor = anchorX !== undefined && anchorY !== undefined;

  const [clampedPos, setClampedPos] = useState<ClampedMenuPosition | null>(() => {
    if (!hasAnchor) return null;
    if (typeof window === 'undefined') {
      return { x: anchorX!, y: anchorY!, flippedX: false, flippedY: false };
    }
    return clampContextMenuPosition({
      anchorX: anchorX!,
      anchorY: anchorY!,
      menuWidth,
      menuHeight: 340,
      viewportWidth: window.innerWidth,
      viewportHeight: Math.max(200, window.innerHeight - viewportBottomInset),
      margin: viewportMargin,
    });
  });

  const assignRootRef = (node: HTMLDivElement | null) => {
    rootElRef.current = node;
    if (typeof menuRef === 'function') {
      menuRef(node);
    } else if (menuRef && typeof menuRef === 'object') {
      (menuRef as React.MutableRefObject<HTMLDivElement | null>).current = node;
    }
  };

  useEffect(() => {
    setFocusedIdx(resolveInitialContextFocusIdx(focusableItems, initialFocusId));
  }, [resetKey, header, subheadTitle, focusableIdsSig, keyboardEnabled, initialFocusId]);

  // Measure un-scaled layout dimensions (`offsetWidth`/`offsetHeight`) and re-clamp when anchor, items, or viewport size change
  useLayoutEffect(() => {
    if (!hasAnchor || typeof window === 'undefined') return;
    const measureAndClamp = () => {
      const el = rootElRef.current;
      if (!el) return;
      const mw = Math.max(200, Math.ceil(el.offsetWidth || menuWidth));
      const mh = Math.max(52, Math.ceil(el.offsetHeight || 280));
      const next = clampContextMenuPosition({
        anchorX: anchorX!,
        anchorY: anchorY!,
        menuWidth: mw,
        menuHeight: mh,
        viewportWidth: window.innerWidth,
        viewportHeight: Math.max(200, window.innerHeight - viewportBottomInset),
        margin: viewportMargin,
      });
      setClampedPos((prev) =>
        prev &&
        prev.x === next.x &&
        prev.y === next.y &&
        prev.flippedX === next.flippedX &&
        prev.flippedY === next.flippedY
          ? prev
          : next,
      );
    };
    measureAndClamp();
    window.addEventListener('resize', measureAndClamp);
    return () => window.removeEventListener('resize', measureAndClamp);
  }, [hasAnchor, anchorX, anchorY, menuWidth, viewportBottomInset, viewportMargin, entries.length, subheadTitle, Boolean(footer)]);

  // Synchronize single GPU sliding highlight track geometry with hovered/keyboard-selected row
  useLayoutEffect(() => {
    if (!slidingTrack) return;
    if (focusedIdx < 0 || focusedIdx >= focusableItems.length) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const activeItem = focusableItems[focusedIdx];
    if (!activeItem || rowItemIds.has(activeItem.id)) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const rowEl = itemRefs.current.get(activeItem.id);
    if (!rowEl) {
      setTrackMetrics((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }
    const nextY = computeSlidingTrackOffset(rowEl.offsetTop);
    const nextH = Math.max(28, Math.round(rowEl.offsetHeight));
    setTrackMetrics((prev) =>
      prev.visible && prev.y === nextY && prev.height === nextH
        ? prev
        : { y: nextY, height: nextH, visible: true },
    );
  }, [slidingTrack, focusedIdx, focusableItems, rowItemIds, subheadTitle]);

  // Optional outside-click / window-blur dismissal
  useEffect(() => {
    if (!closeOnOutsideClick || !onClose || phase === 'closing' || phase === 'hidden') return;
    const onOutsideDown = (e: MouseEvent) => {
      if (rootElRef.current && !rootElRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onWindowBlur = () => onClose();
    window.addEventListener('mousedown', onOutsideDown, true);
    window.addEventListener('blur', onWindowBlur);
    return () => {
      window.removeEventListener('mousedown', onOutsideDown, true);
      window.removeEventListener('blur', onWindowBlur);
    };
  }, [closeOnOutsideClick, onClose, phase]);

  // Keyboard navigation (circular ArrowUp/ArrowDown, Home/End, 1-level sub-panels, Enter/Space, Escape)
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
        if (onSubheadBack) {
          e.preventDefault();
          e.stopPropagation();
          onSubheadBack();
          return;
        }
        if (onClose) {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
        return;
      }

      const currentItem = focusedIdx >= 0 ? focusableItems[focusedIdx] : undefined;
      const inHorizontalRow = Boolean(currentItem && rowItemIds.has(currentItem.id));

      if ((e.key === 'ArrowLeft' || e.key === 'Backspace') && onSubheadBack && !inHorizontalRow) {
        e.preventDefault();
        e.stopPropagation();
        onSubheadBack();
        return;
      }

      if (e.key === 'ArrowRight' && currentItem && (currentItem.hasSubmenu || currentItem.chevron) && !inHorizontalRow) {
        e.preventDefault();
        e.stopPropagation();
        currentItem.onSelect();
        return;
      }

      if (focusableItems.length === 0) return;

      if (e.key === 'ArrowDown' || (e.key === 'ArrowRight' && (inHorizontalRow || !onSubheadBack))) {
        e.preventDefault();
        e.stopPropagation();
        setFocusedIdx((prev) => {
          const next = stepUnifiedContextFocus(prev, 1, focusableItems.length);
          const item = focusableItems[next];
          if (item) focusMenuButton(itemRefs.current.get(item.id));
          return next;
        });
      } else if (e.key === 'ArrowUp' || (e.key === 'ArrowLeft' && inHorizontalRow)) {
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
  }, [keyboardEnabled, phase, focusableItems, focusedIdx, rowItemIds, onSubheadBack, onClose]);

  const focusIndexById = useMemo(() => {
    const map = new Map<string, number>();
    focusableItems.forEach((it, idx) => map.set(it.id, idx));
    return map;
  }, [focusableItems]);

  const focusedItem = focusedIdx >= 0 ? focusableItems[focusedIdx] : undefined;
  const focusedIsDanger = Boolean(focusedItem && (focusedItem.danger || focusedItem.tone === 'danger'));
  const isClosing = phase === 'closing' || phase === 'hidden';

  const rootClass = [
    'ucm-root',
    mode === 'floating' ? 'ucm-floating' : 'ucm-embedded',
    slidingTrack ? 'ucm-has-track' : '',
    className ?? '',
  ]
    .filter(Boolean)
    .join(' ');

  const mergedStyle = useMemo<React.CSSProperties | undefined>(() => {
    if (!hasAnchor || !clampedPos) return style;
    return {
      left: `${clampedPos.x}px`,
      top: `${clampedPos.y}px`,
      transformOrigin: computeUnifiedMenuOrigin(clampedPos.flippedX, clampedPos.flippedY),
      ...style,
    };
  }, [hasAnchor, clampedPos, style]);

  return (
    <div
      ref={assignRootRef}
      role="menu"
      tabIndex={-1}
      aria-label={ariaLabel || header || 'Контекстное меню'}
      className={rootClass}
      data-phase={phase}
      data-flipped-x={clampedPos?.flippedX ? 'true' : undefined}
      data-flipped-y={clampedPos?.flippedY ? 'true' : undefined}
      {...rootDataAttrs}
      style={mergedStyle}
      onClick={onClick}
      onContextMenu={onContextMenu}
      onMouseDown={onMouseDown}
      onPointerDown={onPointerDown}
    >
      {(header || headerBadge || headerRight) && (
        <div className="ucm-head">
          {header && (
            <div className="ctx-sec ucm-head-title" title={header}>
              {header}
            </div>
          )}
          {headerBadge && <span className="ucm-head-badge">{headerBadge}</span>}
          {headerRight}
        </div>
      )}

      {subheadTitle && onSubheadBack && (
        <>
          <button
            type="button"
            className="ucm-subhead exp-ctx-subhead"
            data-ctx-back="true"
            disabled={isClosing}
            onClick={(e) => {
              e.stopPropagation();
              if (isClosing) return;
              onSubheadBack();
            }}
          >
            <span className="ucm-subhead-back exp-ctx-subhead-back">
              <ChevronLeftIcon className="ic14" />
              <span>Назад</span>
            </span>
            <span className="ucm-subhead-title exp-ctx-subhead-title">{subheadTitle}</span>
          </button>
          <div className="ctx-sep" role="separator" />
        </>
      )}

      <div className={`ctx-scroll ucm-scroll${scrollClassName ? ` ${scrollClassName}` : ''}`}>
        <div
          className="ucm-inner"
          onMouseLeave={() => {
            if (slidingTrack) setFocusedIdx(-1);
          }}
        >
          {slidingTrack && (
            <div
              className={`ucm-track${focusedIsDanger ? ' is-danger' : ''}`}
              data-ctx-track="true"
              data-track-y={trackMetrics.y}
              aria-hidden="true"
              style={{
                height: `${trackMetrics.height}px`,
                transform: `translate3d(0, ${trackMetrics.y}px, 0)`,
                opacity: trackMetrics.visible ? 1 : 0,
              }}
            />
          )}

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
              return (
                <div
                  key={entry.id}
                  className="ucm-custom-slot"
                  onMouseEnter={() => {
                    if (slidingTrack) setFocusedIdx(-1);
                  }}
                >
                  {entry.render()}
                </div>
              );
            }
            if (entry.kind === 'row') {
              return (
                <div key={entry.id} className="ctx-power-slot">
                  <div className="ctx-power-bar" role="group" aria-label={entry.ariaLabel || 'Действия'}>
                    {entry.items.map((sub) => {
                      const subIdx = focusIndexById.get(sub.id) ?? -1;
                      const subFocused = subIdx >= 0 && subIdx === focusedIdx;
                      const subDanger = Boolean(sub.danger || sub.tone === 'danger');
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
                          disabled={sub.disabled || isClosing}
                          data-ctx-action={sub.dataAction}
                          className={`ctx-power-pill ${subDanger ? 'danger' : ''} ${subFocused ? 'focused' : ''}`.trim()}
                          title={sub.title || sub.label}
                          onMouseEnter={() => {
                            if (!isClosing && !sub.disabled && subIdx >= 0) setFocusedIdx(subIdx);
                          }}
                          onFocus={() => {
                            if (!isClosing && !sub.disabled && subIdx >= 0) setFocusedIdx(subIdx);
                          }}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (sub.disabled || isClosing) return;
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
                        disabled={isClosing}
                        onMouseEnter={() => setFocusedIdx(-1)}
                        onFocus={() => setFocusedIdx(-1)}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (isClosing) return;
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
            const isDanger = Boolean(entry.danger || entry.tone === 'danger');
            const isMuted = entry.tone === 'muted';
            const showChevron = Boolean(entry.chevron || entry.hasSubmenu);
            const btnClass = [
              'ctx-item',
              'ucm-item',
              isDanger ? 'danger' : '',
              isMuted ? 'muted' : '',
              entry.active ? 'active' : '',
              entry.checked ? 'checked' : '',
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
                role={entry.checked !== undefined ? 'menuitemcheckbox' : 'menuitem'}
                aria-checked={entry.checked !== undefined ? entry.checked : undefined}
                aria-haspopup={entry.hasSubmenu ? 'menu' : undefined}
                data-ctx-action={entry.dataAction}
                disabled={entry.disabled || isClosing}
                className={btnClass}
                title={entry.title || entry.label}
                onMouseEnter={() => {
                  if (!isClosing && !entry.disabled && fIdx >= 0) setFocusedIdx(fIdx);
                }}
                onFocus={() => {
                  if (!isClosing && !entry.disabled && fIdx >= 0) setFocusedIdx(fIdx);
                }}
                onClick={(e) => {
                  e.stopPropagation();
                  if (entry.disabled || isClosing) return;
                  entry.onSelect();
                }}
              >
                {entry.iconData ? (
                  <img
                    src={entry.iconData}
                    alt=""
                    className="ucm-app-icon"
                    draggable={false}
                  />
                ) : entry.icon ? (
                  <span className="ucm-item-ic" aria-hidden="true">
                    {entry.icon}
                  </span>
                ) : entry.checked !== undefined ? (
                  <span className="ucm-item-ic ucm-item-check" aria-hidden="true">
                    {entry.checked ? <CheckIcon className="ic14" /> : null}
                  </span>
                ) : null}

                {entry.subtitle ? (
                  <span className="ucm-item-text">
                    <span className="ctx-item-label">{entry.label}</span>
                    <span className="ucm-item-sub">{entry.subtitle}</span>
                  </span>
                ) : (
                  <span className="ctx-item-label">{entry.label}</span>
                )}

                {(entry.badge || entry.hint || showChevron) && (
                  <span className="ucm-item-right">
                    {entry.badge && <span className="ucm-item-badge">{entry.badge}</span>}
                    {entry.hint && <span className="ucm-item-hint">{entry.hint}</span>}
                    {showChevron && (
                      <span className="ctx-item-chevron" aria-hidden="true">
                        <ChevronRightIcon className="ic12" />
                      </span>
                    )}
                  </span>
                )}
              </button>
            );
          })}

          {footer && <div className="ucm-footer">{footer}</div>}

          {error && (
            <div className="ctx-err" role="alert">
              {error}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
