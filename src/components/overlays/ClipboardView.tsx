import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import '../../styles/clipboard.css';
import {
  clearUnpinnedClips,
  closeClipboardHud,
  deleteClipboardEntry,
  getClipboardHudState,
  getClipboardImage,
  isTauri,
  onEvent,
  pasteClipboardItem,
  setClipboardPaused,
  toggleClipPin,
  type ClipboardEntry,
  type ClipboardHudState,
} from '../../lib/ipc';
import {
  CLIPBOARD_FILTER_OPTIONS,
  countUnpinnedEntries,
  createBrowserPreviewClipboardState,
  extractUrlHost,
  filterClipboardHudEntries,
  formatClipboardBytes,
  formatClipboardMetaLine,
  formatHexRgbMeta,
  moveClipboardSelection,
  reconcileClipboardSelection,
  type ClipboardFilterTab,
} from '../../lib/clipboardLogic';
import { formatIpcError } from '../../lib/flyoutLogic';
import { resolveClipboardKind } from '../../lib/startLogic';
import { SegmentedControl } from '../SegmentedControl';
import {
  CloseWindowIcon,
  FolderSvg,
  PauseIcon,
  PlaySmallIcon,
  SearchIcon,
  TrashIcon,
} from '../Icons';

export interface ClipboardViewProps {
  /** Optional deterministic state override used in SSR/Vitest verification. */
  initialState?: ClipboardHudState;
  initialThumbs?: Record<string, string>;
  initialFilter?: ClipboardFilterTab;
  initialQuery?: string;
}

const LinkGlyph: React.FC = () => (
  <svg
    width="13"
    height="13"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
    <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
  </svg>
);

const ImagePlaceholderGlyph: React.FC = () => (
  <svg
    width="18"
    height="18"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <circle cx="8.5" cy="9.5" r="1.5" />
    <path d="M21 15.5l-4.5-4.5-6 6" />
    <path d="M13 17l-2.5-2.5L5 20" />
  </svg>
);

const ClipboardEmptyGlyph: React.FC = () => (
  <svg
    width="26"
    height="26"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.5"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect x="8" y="2.5" width="8" height="4" rx="1" />
    <path d="M16 4.5h2a2 2 0 0 1 2 2V19a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6.5a2 2 0 0 1 2-2h2" />
    <line x1="9" y1="11.5" x2="15" y2="11.5" />
    <line x1="9" y1="15.5" x2="13" y2="15.5" />
  </svg>
);

const PinThumbGlyph: React.FC<{ pinned: boolean }> = ({ pinned }) => (
  <svg
    width="14"
    height="14"
    viewBox="0 0 24 24"
    fill={pinned ? 'currentColor' : 'none'}
    stroke="currentColor"
    strokeWidth="1.8"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M12 17v5" />
    <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
  </svg>
);

export const ClipboardView: React.FC<ClipboardViewProps> = ({
  initialState,
  initialThumbs,
  initialFilter,
  initialQuery,
}) => {
  const tauriEnv = isTauri();
  const browserPreview = useMemo(() => {
    if (initialState || tauriEnv) return null;
    const search = typeof window !== 'undefined' ? window.location.search : '';
    return createBrowserPreviewClipboardState(search);
  }, [initialState, tauriEnv]);

  const [entries, setEntries] = useState<ClipboardEntry[]>(
    () => initialState?.entries ?? browserPreview?.state.entries ?? [],
  );
  const [paused, setPaused] = useState<boolean>(
    () => initialState?.paused ?? browserPreview?.state.paused ?? false,
  );
  const [filter, setFilter] = useState<ClipboardFilterTab>(
    () => initialFilter ?? browserPreview?.initialFilter ?? 'all',
  );
  const [query, setQuery] = useState<string>(
    () => initialQuery ?? browserPreview?.initialQuery ?? '',
  );
  const [selectedId, setSelectedId] = useState<string | null>(() => {
    const baseEntries = initialState?.entries ?? browserPreview?.state.entries ?? [];
    const f = initialFilter ?? browserPreview?.initialFilter ?? 'all';
    const q = initialQuery ?? browserPreview?.initialQuery ?? '';
    const filtered = filterClipboardHudEntries(baseEntries, f, q);
    return filtered[0]?.id ?? null;
  });
  const [thumbs, setThumbs] = useState<Record<string, string>>(
    () => initialThumbs ?? browserPreview?.thumbs ?? {},
  );
  const [poppingPinId, setPoppingPinId] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [openSeq, setOpenSeq] = useState<number>(initialState?.openSeq ?? 1);
  const [hudVisible, setHudVisible] = useState<boolean>(
    () => !tauriEnv || Boolean(initialState) || Boolean(initialState?.visible),
  );
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  const hudRef = useRef<HTMLElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const cardRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const requestedThumbsRef = useRef<Set<string>>(new Set(Object.keys(thumbs)));
  const validImageIdsRef = useRef<Set<string>>(
    new Set(entries.filter((e) => resolveClipboardKind(e) === 'image').map((e) => e.id)),
  );
  const pastingRef = useRef<boolean>(false);
  const toastTimerRef = useRef<number | null>(null);
  const pinPopTimerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null && typeof window !== 'undefined') {
      window.clearTimeout(toastTimerRef.current);
    }
    if (typeof window !== 'undefined') {
      toastTimerRef.current = window.setTimeout(() => {
        toastTimerRef.current = null;
        if (mountedRef.current) setToast(null);
      }, 1900);
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (toastTimerRef.current !== null && typeof window !== 'undefined') {
        window.clearTimeout(toastTimerRef.current);
      }
      if (pinPopTimerRef.current !== null && typeof window !== 'undefined') {
        window.clearTimeout(pinPopTimerRef.current);
      }
    };
  }, []);

  const filteredEntries = useMemo(
    () => filterClipboardHudEntries(entries, filter, query),
    [entries, filter, query],
  );

  const unpinnedCount = useMemo(() => countUnpinnedEntries(entries), [entries]);

  // Keep selectedId reconciled whenever entries, filter, or query change
  useEffect(() => {
    setSelectedId((prev) => reconcileClipboardSelection(filteredEntries, prev));
  }, [filteredEntries]);

  // Keep selected card scrolled cleanly into view on keyboard navigation
  useEffect(() => {
    if (!selectedId) return;
    const node = cardRefs.current.get(selectedId);
    if (node && typeof node.scrollIntoView === 'function') {
      node.scrollIntoView({ block: 'nearest' });
    }
  }, [selectedId]);

  // Hydrate & subscribe to live Tauri events (`clipboard-show`, `clipboard-hide`, `clipboard-updated`, `clipboard-paused-updated`)
  useEffect(() => {
    if (!tauriEnv || initialState) return;
    let active = true;
    let receivedLiveEvent = false;
    const unlisteners: Array<() => void> = [];

    const applyHudState = (hud: ClipboardHudState, resetUi: boolean) => {
      if (!active || !hud) return;
      setEntries(hud.entries ?? []);
      setPaused(Boolean(hud.paused));
      setNowMs(Date.now());
      if (resetUi) {
        pastingRef.current = false;
        setHudVisible(true);
        setQuery('');
        setFilter('all');
        setSelectedId(hud.entries?.[0]?.id ?? null);
        setOpenSeq(hud.openSeq ?? 1);
        requestAnimationFrame(() => {
          searchInputRef.current?.focus();
          searchInputRef.current?.select();
        });
      } else if (typeof hud.visible === 'boolean') {
        setHudVisible(hud.visible);
      }
    };

    void getClipboardHudState()
      .then((snap) => {
        if (!receivedLiveEvent) {
          applyHudState(snap, false);
        }
      })
      .catch(() => {});

    void onEvent<ClipboardHudState>('clipboard-show', (payload) => {
      receivedLiveEvent = true;
      applyHudState(payload, true);
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<unknown>('clipboard-hide', () => {
      if (active) {
        receivedLiveEvent = true;
        pastingRef.current = false;
        setHudVisible(false);
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<{ label?: string; visible?: boolean }>('window-visibility', (payload) => {
      if (active && payload?.label === 'clipboard' && typeof payload.visible === 'boolean') {
        receivedLiveEvent = true;
        if (!payload.visible) pastingRef.current = false;
        setHudVisible(payload.visible);
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<ClipboardEntry[]>('clipboard-updated', (next) => {
      if (active && Array.isArray(next)) {
        receivedLiveEvent = true;
        setEntries(next);
        setNowMs(Date.now());
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<boolean>('clipboard-paused-updated', (next) => {
      if (active && typeof next === 'boolean') {
        receivedLiveEvent = true;
        setPaused(next);
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [tauriEnv, initialState]);

  // Replay entrance motion cleanly on each subsequent `Win+V` open without remounting inputs
  useEffect(() => {
    if (!hudVisible || openSeq <= 1) return;
    const el = hudRef.current;
    if (!el || typeof el.animate !== 'function') return;
    if (document.documentElement.dataset.motion === 'none') return;
    const reduced =
      typeof window !== 'undefined' &&
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const rawScale = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue('--motion-duration-scale') || '1',
    );
    const scale = Number.isFinite(rawScale) && rawScale >= 0 ? rawScale : 1;
    if (scale === 0) return;

    const anim = reduced
      ? el.animate([{ opacity: 0 }, { opacity: 1 }], {
          duration: 80,
          easing: 'ease-out',
          fill: 'both',
        })
      : el.animate(
          [
            { opacity: 0, transform: 'translate3d(0, 6px, 0) scale(0.985)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0) scale(1)' },
          ],
          {
            duration: Math.max(1, Math.round(170 * scale)),
            easing: 'cubic-bezier(0.16, 1, 0.3, 1)',
            fill: 'both',
          },
        );
    return () => {
      anim.cancel();
    };
  }, [openSeq, hudVisible]);

  // Prune stale thumbnail cache keys when entries are evicted or cleared
  useEffect(() => {
    const validIds = new Set(entries.filter((e) => resolveClipboardKind(e) === 'image').map((e) => e.id));
    validImageIdsRef.current = validIds;
    for (const id of Array.from(requestedThumbsRef.current)) {
      if (!validIds.has(id)) {
        requestedThumbsRef.current.delete(id);
      }
    }
    setThumbs((prev) => {
      let changed = false;
      const next: Record<string, string> = {};
      for (const [k, v] of Object.entries(prev)) {
        if (validIds.has(k)) {
          next[k] = v;
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [entries]);

  // Lazily fetch PNG thumbnails ONLY when the HUD is visible (`AD-9` §5 / `AD-14` §1 — NEVER `prismql`).
  // Check `mountedRef` + `validImageIdsRef` instead of a per-effect cancel flag so typing/filtering
  // while an IPC thumbnail fetch is in flight never drops the response or locks cards on placeholders.
  useEffect(() => {
    if (!tauriEnv || !hudVisible) return;
    const missing = filteredEntries.filter(
      (e) => resolveClipboardKind(e) === 'image' && !requestedThumbsRef.current.has(e.id),
    );
    if (missing.length === 0) return;

    for (const entry of missing) {
      const id = entry.id;
      requestedThumbsRef.current.add(id);
      void getClipboardImage(id)
        .then((dataUrl) => {
          if (!mountedRef.current) return;
          if (dataUrl && validImageIdsRef.current.has(id)) {
            setThumbs((prev) => (prev[id] === dataUrl ? prev : { ...prev, [id]: dataUrl }));
          } else {
            requestedThumbsRef.current.delete(id);
          }
        })
        .catch(() => {
          requestedThumbsRef.current.delete(id);
        });
    }
  }, [filteredEntries, hudVisible, tauriEnv]);

  const handlePaste = useCallback(
    async (entry: ClipboardEntry, plainText: boolean) => {
      if (pastingRef.current) return;
      setSelectedId(entry.id);
      if (!tauriEnv) {
        showToast(plainText ? 'Вставлено без стиля' : 'Вставлено в активное окно');
        return;
      }
      pastingRef.current = true;
      try {
        await pasteClipboardItem(entry.id, plainText);
      } catch (err) {
        showToast(formatIpcError(err));
      } finally {
        pastingRef.current = false;
      }
    },
    [tauriEnv, showToast],
  );

  const handleTogglePin = useCallback(
    async (id: string) => {
      setPoppingPinId(id);
      if (pinPopTimerRef.current !== null && typeof window !== 'undefined') {
        window.clearTimeout(pinPopTimerRef.current);
      }
      if (typeof window !== 'undefined') {
        pinPopTimerRef.current = window.setTimeout(() => {
          pinPopTimerRef.current = null;
          if (mountedRef.current) setPoppingPinId(null);
        }, 240);
      }

      if (!tauriEnv) {
        setEntries((prev) => {
          const next = prev.map((e) => (e.id === id ? { ...e, pinned: !e.pinned } : e));
          return [...next.filter((e) => e.pinned), ...next.filter((e) => !e.pinned)];
        });
        return;
      }
      try {
        const next = await toggleClipPin(id);
        if (mountedRef.current) setEntries(next);
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [tauriEnv, showToast],
  );

  const handleDelete = useCallback(
    async (id: string) => {
      if (!tauriEnv) {
        setEntries((prev) => prev.filter((e) => e.id !== id));
        return;
      }
      try {
        const next = await deleteClipboardEntry(id);
        if (mountedRef.current) setEntries(next);
      } catch (err) {
        showToast(formatIpcError(err));
      }
    },
    [tauriEnv, showToast],
  );

  const handleClearUnpinned = useCallback(async () => {
    if (unpinnedCount === 0) return;
    if (!tauriEnv) {
      setEntries((prev) => prev.filter((e) => e.pinned));
      showToast('Незакреплённые записи удалены');
      return;
    }
    try {
      const next = await clearUnpinnedClips();
      if (mountedRef.current) {
        setEntries(next);
        showToast('Незакреплённые записи удалены');
      }
    } catch (err) {
      showToast(formatIpcError(err));
    }
  }, [unpinnedCount, tauriEnv, showToast]);

  const handleTogglePaused = useCallback(async () => {
    const nextVal = !paused;
    setPaused(nextVal);
    if (!tauriEnv) {
      showToast(nextVal ? 'Запись буфера на паузе' : 'Запись буфера возобновлена');
      return;
    }
    try {
      const confirmed = await setClipboardPaused(nextVal);
      if (mountedRef.current) {
        setPaused(confirmed);
        showToast(confirmed ? 'Запись буфера на паузе' : 'Запись буфера возобновлена');
      }
    } catch (err) {
      if (mountedRef.current) {
        setPaused(!nextVal);
        showToast(formatIpcError(err));
      }
    }
  }, [paused, tauriEnv, showToast]);

  const handleClose = useCallback(() => {
    if (tauriEnv) {
      void closeClipboardHud(true).catch(() => {});
    }
  }, [tauriEnv]);

  // Global keyboard navigation inside Clipboard HUD (`↑`/`↓`, `Enter`, `Shift+Enter`, `Ctrl+P`, `Esc`)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || e.defaultPrevented) {
        return;
      }

      if (e.key === 'Escape') {
        e.preventDefault();
        if (query.trim().length > 0) {
          setQuery('');
          searchInputRef.current?.focus();
        } else {
          handleClose();
        }
        return;
      }

      const target = e.target as HTMLElement | null;
      const insideRadioGroup = Boolean(target?.closest('[role="radiogroup"]'));

      if (e.key === 'ArrowDown' && !insideRadioGroup) {
        e.preventDefault();
        setSelectedId((prev) => moveClipboardSelection(filteredEntries, prev, 1));
        return;
      }
      if (e.key === 'ArrowUp' && !insideRadioGroup) {
        e.preventDefault();
        setSelectedId((prev) => moveClipboardSelection(filteredEntries, prev, -1));
        return;
      }

      const activeIsInput = document.activeElement === searchInputRef.current;
      if (e.key === 'Home' && !insideRadioGroup && (!activeIsInput || query.length === 0)) {
        if (filteredEntries.length > 0) {
          e.preventDefault();
          setSelectedId(filteredEntries[0].id);
        }
        return;
      }
      if (e.key === 'End' && !insideRadioGroup && (!activeIsInput || query.length === 0)) {
        if (filteredEntries.length > 0) {
          e.preventDefault();
          setSelectedId(filteredEntries[filteredEntries.length - 1].id);
        }
        return;
      }

      if (e.key === 'Enter' && selectedId) {
        if (e.repeat) {
          e.preventDefault();
          return;
        }
        if (target?.closest('button')) return;
        const entry = filteredEntries.find((item) => item.id === selectedId);
        if (entry) {
          e.preventDefault();
          void handlePaste(entry, e.shiftKey);
        }
        return;
      }

      if (
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        (e.code === 'KeyP' || e.key.toLowerCase() === 'p') &&
        selectedId
      ) {
        e.preventDefault();
        if (!e.repeat) {
          void handleTogglePin(selectedId);
        }
        return;
      }

      if (e.key === 'Delete' && selectedId && (!activeIsInput || e.ctrlKey || query.length === 0)) {
        e.preventDefault();
        if (!e.repeat) {
          void handleDelete(selectedId);
        }
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [filteredEntries, selectedId, query, handleClose, handlePaste, handleTogglePin, handleDelete]);

  const emptyMessage = useMemo(() => {
    if (query.trim().length > 0) return 'Ничего не найдено';
    if (filter === 'pinned') return 'Нет закреплённых записей';
    if (filter === 'image') return 'Нет сохранённых картинок';
    if (paused) return 'Запись буфера на паузе';
    return 'История буфера пуста';
  }, [query, filter, paused]);

  return (
    <div className="clip-hud-root" data-shell-window="clipboard" data-open-seq={openSeq}>
      <aside ref={hudRef} className="clip-hud" role="dialog" aria-label="Буфер обмена">
        <header className="clip-hud-head">
          <div className="clip-hud-top-row">
            <div className="clip-hud-search">
              <SearchIcon className="ic14 clip-hud-search-ic" />
              <input
                ref={searchInputRef}
                type="text"
                className="clip-hud-search-input"
                placeholder="Поиск в истории (Win+V)…"
                aria-label="Поиск в буфере обмена"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
              {query.length > 0 && (
                <button
                  type="button"
                  className="clip-hud-icon-btn"
                  title="Очистить поиск"
                  aria-label="Очистить поиск"
                  onClick={() => {
                    setQuery('');
                    searchInputRef.current?.focus();
                  }}
                >
                  <CloseWindowIcon className="ic12" />
                </button>
              )}
            </div>

            <button
              type="button"
              className={`clip-hud-top-btn${paused ? ' is-paused' : ''}`}
              aria-pressed={paused}
              title={paused ? 'Возобновить запись буфера' : 'Приостановить запись буфера'}
              aria-label={paused ? 'Возобновить запись буфера' : 'Приостановить запись буфера'}
              onClick={() => void handleTogglePaused()}
            >
              {paused ? <PlaySmallIcon className="ic12" /> : <PauseIcon className="ic12" />}
            </button>

            <button
              type="button"
              className="clip-hud-top-btn is-close"
              title="Скрыть (Esc)"
              aria-label="Скрыть буфер обмена"
              onClick={handleClose}
            >
              <CloseWindowIcon className="ic12" />
            </button>
          </div>

          <SegmentedControl<ClipboardFilterTab>
            options={CLIPBOARD_FILTER_OPTIONS}
            value={filter}
            onChange={(next) => {
              setFilter(next);
              searchInputRef.current?.focus();
            }}
            ariaLabel="Фильтр записей буфера обмена"
            compact
            className="clip-hud-seg"
          />
        </header>

        <div
          className="clip-hud-list clip-list obs-scrim-surface"
          role="listbox"
          aria-label="История буфера обмена"
        >
          {filteredEntries.length === 0 ? (
            <div className="clip-hud-empty">
              <span className="clip-hud-empty-icon">
                <ClipboardEmptyGlyph />
              </span>
              <span className="clip-hud-empty-title">{emptyMessage}</span>
              {query.trim().length > 0 ? (
                <button
                  type="button"
                  className="clip-hud-empty-btn"
                  onClick={() => {
                    setQuery('');
                    searchInputRef.current?.focus();
                  }}
                >
                  Сбросить поиск
                </button>
              ) : paused && entries.length === 0 ? (
                <button
                  type="button"
                  className="clip-hud-empty-btn"
                  onClick={() => void handleTogglePaused()}
                >
                  Возобновить
                </button>
              ) : null}
            </div>
          ) : (
            filteredEntries.map((entry) => {
              const kind = resolveClipboardKind(entry);
              const isSelected = entry.id === selectedId;
              const isPinPopping = entry.id === poppingPinId;
              const metaLine = formatClipboardMetaLine(entry, nowMs);
              const hexColor = kind === 'hex' ? entry.color || entry.text.trim() : null;
              const hexRgb = kind === 'hex' ? formatHexRgbMeta(entry) : null;
              const urlHost = kind === 'url' ? extractUrlHost(entry.text) : null;
              const thumbUrl = kind === 'image' ? thumbs[entry.id] : undefined;

              return (
                <div
                  key={entry.id}
                  ref={(el) => {
                    if (el) cardRefs.current.set(entry.id, el);
                    else cardRefs.current.delete(entry.id);
                  }}
                  role="option"
                  aria-selected={isSelected}
                  tabIndex={-1}
                  className={`clip-hud-card${isSelected ? ' is-selected' : ''}${entry.pinned ? ' is-pinned' : ''}`}
                  data-clip-kind={kind}
                  data-pinned={entry.pinned ? 'true' : 'false'}
                  onMouseEnter={() => setSelectedId(entry.id)}
                  onClick={(e) => {
                    if ((e.target as HTMLElement | null)?.closest('button')) return;
                    void handlePaste(entry, e.shiftKey);
                  }}
                >
                  <div className="clip-hud-card-top">
                    <span className="clip-hud-card-meta">
                      <span className="clip-hud-meta-text">{metaLine}</span>
                      {entry.hasRichFormat && (
                        <span className="clip-hud-rich-pill" title="Содержит форматирование">
                          HTML
                        </span>
                      )}
                    </span>

                    <div className="clip-hud-card-actions">
                      <button
                        type="button"
                        className={`clip-hud-pin-btn${entry.pinned ? ' is-active' : ''}${isPinPopping ? ' is-popping' : ''}`}
                        aria-pressed={entry.pinned}
                        title={entry.pinned ? 'Открепить' : 'Закрепить'}
                        aria-label={entry.pinned ? 'Открепить запись' : 'Закрепить запись'}
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleTogglePin(entry.id);
                        }}
                      >
                        <PinThumbGlyph pinned={entry.pinned} />
                      </button>

                      <button
                        type="button"
                        className="clip-hud-del-btn"
                        title="Удалить запись"
                        aria-label="Удалить запись"
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleDelete(entry.id);
                        }}
                      >
                        <TrashIcon className="ic12" />
                      </button>
                    </div>
                  </div>

                  {kind === 'hex' && hexColor ? (
                    <div className="clip-hud-hex-body">
                      <span
                        className="clip-hud-swatch"
                        style={{ backgroundColor: hexColor }}
                        aria-hidden="true"
                      />
                      <span className="clip-hud-hex-code">{hexColor}</span>
                      {hexRgb && <span className="clip-hud-hex-rgb">{hexRgb}</span>}
                    </div>
                  ) : kind === 'code' ? (
                    <pre className="clip-hud-code-body">
                      <code className="clip-hud-code-clamp">{entry.preview || entry.text}</code>
                    </pre>
                  ) : kind === 'url' ? (
                    <div className="clip-hud-url-body">
                      <span className="clip-hud-inline-ic">
                        <LinkGlyph />
                      </span>
                      <div className="clip-hud-url-col">
                        {urlHost && <span className="clip-hud-url-host">{urlHost}</span>}
                        <span className="clip-hud-url-text">{entry.text}</span>
                      </div>
                    </div>
                  ) : kind === 'path' ? (
                    <div className="clip-hud-path-body">
                      <span className="clip-hud-inline-ic">
                        <FolderSvg className="ic14" />
                      </span>
                      <span className="clip-hud-path-text">{entry.text}</span>
                    </div>
                  ) : kind === 'image' ? (
                    <div className="clip-hud-img-wrap">
                      {thumbUrl ? (
                        <img
                          className="clip-hud-img-thumb"
                          src={thumbUrl}
                          alt={entry.text || 'Скриншот из буфера обмена'}
                          draggable={false}
                        />
                      ) : (
                        <div className="clip-hud-img-placeholder">
                          <ImagePlaceholderGlyph />
                          <span>{entry.preview || 'PNG'}</span>
                        </div>
                      )}
                      <span className="clip-hud-img-badge">
                        {entry.imageWidth && entry.imageHeight
                          ? `${entry.imageWidth}×${entry.imageHeight}`
                          : 'PNG'}
                        {entry.imageBytes ? ` · ${formatClipboardBytes(entry.imageBytes)}` : ''}
                      </span>
                    </div>
                  ) : (
                    <div className="clip-hud-text-body">{entry.preview || entry.text}</div>
                  )}
                </div>
              );
            })
          )}
        </div>

        <footer className="clip-hud-foot">
          <span className="clip-hud-foot-hint">
            {toast ?? 'Enter вставить · Shift+Enter без стиля'}
          </span>
          <button
            type="button"
            className="clip-hud-clear-btn"
            disabled={unpinnedCount === 0}
            title="Очистить незакреплённые"
            aria-label="Очистить незакреплённые"
            onClick={() => void handleClearUnpinned()}
          >
            Очистить
          </button>
        </footer>
      </aside>
    </div>
  );
};
