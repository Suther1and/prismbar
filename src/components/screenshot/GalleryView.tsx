import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  screenshotCapture,
  screenshotHistoryAction,
  screenshotHistoryClear,
  screenshotHistoryList,
  screenshotHistoryThumb,
  type HistoryItem,
  type ScreenshotHistoryAction,
} from '../../lib/toolsIpc';
import {
  formatHistoryBytesRu,
  formatHistoryCountRu,
  formatHistoryDateRu,
  formatHistoryDimensions,
} from '../../lib/screenshotLogic';
import { SCREENSHOT_HISTORY_LIMIT_MAX } from '../../lib/toolsSettingsLogic';
import { UnifiedContextMenu, type UnifiedContextEntry } from '../UnifiedContextMenu';

/**
 * Encodes raw PNG bytes into a `data:` URL permitted by `tauri.conf.json` CSP (`img-src 'self' data:`)
 * without `blob:` URLs or CSP widening (`AD-10`).
 */
export function uint8ArrayToDataUrl(bytes: Uint8Array, mime = 'image/png'): string {
  if (!bytes || bytes.byteLength === 0) return '';
  const CHUNK_SIZE = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.byteLength; i += CHUNK_SIZE) {
    const end = Math.min(i + CHUNK_SIZE, bytes.byteLength);
    binary += String.fromCharCode(...bytes.subarray(i, end));
  }
  return `data:${mime};base64,${btoa(binary)}`;
}

function formatGalleryError(err: unknown, fallback: string): string {
  if (typeof err === 'string' && err.trim()) return err.trim();
  if (err instanceof Error && err.message.trim()) return err.message.trim();
  return fallback;
}

export interface GalleryToastPayload {
  message: string;
  subtitle?: string;
  tone?: 'neutral' | 'ok' | 'error';
  sticky?: boolean;
}

export interface GalleryViewProps {
  refreshSignal: number;
  confirmClearOpen: boolean;
  onConfirmClearOpenChange: (open: boolean) => void;
  onOpenInEditor: (item: HistoryItem) => void;
  onNotify: (toast: GalleryToastPayload) => void;
  onCountChange?: (count: number) => void;
  historyLimit?: number;
}

interface GalleryCardProps {
  item: HistoryItem;
  thumbUrl: string | undefined;
  onRequestThumb: (name: string) => void;
  onOpenEditor: (item: HistoryItem) => void;
  onQuickCopy: (item: HistoryItem) => void;
  onContextMenu: (item: HistoryItem, x: number, y: number) => void;
}

const GalleryCard: React.FC<GalleryCardProps> = ({
  item,
  thumbUrl,
  onRequestThumb,
  onOpenEditor,
  onQuickCopy,
  onContextMenu,
}) => {
  const cardRef = useRef<HTMLDivElement | null>(null);
  const [tinyPlaceholder, setTinyPlaceholder] = useState(false);

  useEffect(() => {
    setTinyPlaceholder(false);
  }, [thumbUrl]);

  useEffect(() => {
    if (thumbUrl) return;
    const node = cardRef.current;
    if (!node || typeof IntersectionObserver === 'undefined') {
      onRequestThumb(item.name);
      return;
    }
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          onRequestThumb(item.name);
          obs.disconnect();
        }
      },
      { rootMargin: '180px' },
    );
    obs.observe(node);
    return () => obs.disconnect();
  }, [item.name, thumbUrl, onRequestThumb]);

  return (
    <div
      ref={cardRef}
      role="button"
      tabIndex={0}
      className="se-gal-card"
      data-testid="gallery-card"
      data-history-name={item.name}
      onClick={() => onOpenEditor(item)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          onOpenEditor(item);
        }
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        onContextMenu(item, e.clientX, e.clientY);
      }}
    >
      <div className="se-gal-thumb">
        {thumbUrl && !tinyPlaceholder ? (
          <img
            src={thumbUrl}
            alt={item.name}
            className="se-gal-thumb-img"
            draggable={false}
            onLoad={(e) => {
              const img = e.currentTarget;
              if (img.naturalWidth <= 2 && img.naturalHeight <= 2) {
                setTinyPlaceholder(true);
              }
            }}
            onError={() => setTinyPlaceholder(true)}
          />
        ) : (
          <span className="se-gal-thumb-fallback" aria-hidden="true">
            <svg className="ic20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
              <rect x="3" y="4" width="14" height="12" rx="2" />
              <circle cx="7.5" cy="8.2" r="1.2" />
              <path d="M4.5 14l3.5-3.4 2.4 2.2 2.4-2.4 2.7 3.6" />
            </svg>
          </span>
        )}

        <button
          type="button"
          className="se-gal-copy-btn"
          title="Копировать"
          aria-label={`Копировать ${item.name}`}
          data-testid="gallery-card-copy"
          onClick={(e) => {
            e.stopPropagation();
            onQuickCopy(item);
          }}
        >
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.65" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <rect x="7.2" y="7.2" width="8.8" height="8.8" rx="2" />
            <path d="M12.8 4.4H6a1.6 1.6 0 0 0-1.6 1.6v6.8" />
          </svg>
        </button>

        <span className="se-gal-dim-badge">{formatHistoryDimensions(item.width, item.height)}</span>
      </div>

      <div className="se-gal-meta">
        <span className="se-gal-date">{formatHistoryDateRu(item.createdMs)}</span>
        <span className="se-gal-size">{formatHistoryBytesRu(item.sizeBytes)}</span>
      </div>
    </div>
  );
};

export const GalleryView: React.FC<GalleryViewProps> = ({
  refreshSignal,
  confirmClearOpen,
  onConfirmClearOpenChange,
  onOpenInEditor,
  onNotify,
  onCountChange,
  historyLimit = SCREENSHOT_HISTORY_LIMIT_MAX,
}) => {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [clearing, setClearing] = useState(false);
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [ctxMenu, setCtxMenu] = useState<{ item: HistoryItem; x: number; y: number } | null>(null);

  const thumbUrlsRef = useRef<Map<string, string>>(new Map());
  const inFlightThumbsRef = useRef<Set<string>>(new Set());
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      thumbUrlsRef.current.clear();
      inFlightThumbsRef.current.clear();
    };
  }, []);

  const pruneUnusedThumbs = useCallback((validNames: Set<string>) => {
    let changed = false;
    for (const name of thumbUrlsRef.current.keys()) {
      if (!validNames.has(name)) {
        thumbUrlsRef.current.delete(name);
        inFlightThumbsRef.current.delete(name);
        changed = true;
      }
    }
    if (changed && mountedRef.current) {
      setThumbs(Object.fromEntries(thumbUrlsRef.current.entries()));
    }
  }, []);

  const loadHistory = useCallback(async () => {
    setLoading(true);
    const effectiveLimit = Math.max(
      1,
      Math.min(
        SCREENSHOT_HISTORY_LIMIT_MAX,
        Number.isFinite(historyLimit) ? Math.round(historyLimit) : SCREENSHOT_HISTORY_LIMIT_MAX,
      ),
    );
    try {
      const list = await screenshotHistoryList(0, effectiveLimit);
      if (!mountedRef.current) return;
      setItems(list);
      onCountChange?.(list.length);
      pruneUnusedThumbs(new Set(list.map((it) => it.name)));
    } catch (err) {
      if (!mountedRef.current) return;
      onNotify({
        message: formatGalleryError(err, 'Не удалось загрузить историю снимков'),
        tone: 'error',
      });
    } finally {
      if (mountedRef.current) setLoading(false);
    }
  }, [historyLimit, onCountChange, onNotify, pruneUnusedThumbs]);

  useEffect(() => {
    void loadHistory();
  }, [loadHistory, refreshSignal]);

  const requestThumb = useCallback((name: string) => {
    if (thumbUrlsRef.current.has(name) || inFlightThumbsRef.current.has(name)) return;
    inFlightThumbsRef.current.add(name);
    void screenshotHistoryThumb(name)
      .then((bytes) => {
        inFlightThumbsRef.current.delete(name);
        if (!mountedRef.current) return;
        const dataUrl = uint8ArrayToDataUrl(bytes, 'image/png');
        if (!dataUrl) return;
        thumbUrlsRef.current.set(name, dataUrl);
        setThumbs((current) => ({ ...current, [name]: dataUrl }));
      })
      .catch(() => {
        inFlightThumbsRef.current.delete(name);
      });
  }, []);

  const runHistoryAction = useCallback(
    async (item: HistoryItem, action: ScreenshotHistoryAction) => {
      setCtxMenu(null);
      if (action === 'edit') {
        onOpenInEditor(item);
        return;
      }
      try {
        await screenshotHistoryAction(item.name, action);
        if (!mountedRef.current) return;
        if (action === 'copy') {
          onNotify({ message: 'Скопировано в буфер', tone: 'ok' });
        } else if (action === 'delete') {
          thumbUrlsRef.current.delete(item.name);
          setItems((prev) => {
            const next = prev.filter((it) => it.name !== item.name);
            onCountChange?.(next.length);
            return next;
          });
          setThumbs(Object.fromEntries(thumbUrlsRef.current.entries()));
          onNotify({ message: 'Снимок удалён', tone: 'neutral' });
        }
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = formatGalleryError(err, '');
        if (!/отменено/i.test(msg)) {
          onNotify({ message: msg || 'Не удалось выполнить действие', tone: 'error' });
        }
      }
    },
    [onCountChange, onNotify, onOpenInEditor],
  );

  const handleConfirmClearAll = async () => {
    setClearing(true);
    try {
      await screenshotHistoryClear();
      if (!mountedRef.current) return;
      thumbUrlsRef.current.clear();
      inFlightThumbsRef.current.clear();
      setThumbs({});
      setItems([]);
      onCountChange?.(0);
      onConfirmClearOpenChange(false);
      onNotify({ message: 'История снимков очищена', tone: 'ok' });
    } catch (err) {
      if (!mountedRef.current) return;
      onNotify({
        message: formatGalleryError(err, 'Не удалось очистить историю'),
        tone: 'error',
      });
    } finally {
      if (mountedRef.current) setClearing(false);
    }
  };

  const contextEntries = useMemo<UnifiedContextEntry[]>(() => {
    if (!ctxMenu) return [];
    const target = ctxMenu.item;
    return [
      {
        kind: 'item',
        id: 'copy',
        label: 'Копировать',
        dataAction: 'copy',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <rect x="7.2" y="7.2" width="8.8" height="8.8" rx="2" />
            <path d="M12.8 4.4H6a1.6 1.6 0 0 0-1.6 1.6v6.8" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'copy'),
      },
      {
        kind: 'item',
        id: 'open',
        label: 'Открыть',
        dataAction: 'open',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M11 4.5h4.5V9M15.5 4.5 9.2 10.8" />
            <path d="M13 11.5v3.2A1.3 1.3 0 0 1 11.7 16H5.3A1.3 1.3 0 0 1 4 14.7V8.3A1.3 1.3 0 0 1 5.3 7h3.2" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'open'),
      },
      {
        kind: 'item',
        id: 'edit',
        label: 'Редактировать',
        dataAction: 'edit',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4 16.2l.9-3.1 7.7-7.7a1.5 1.5 0 0 1 2.1 0l.9.9a1.5 1.5 0 0 1 0 2.1L7.9 16z" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'edit'),
      },
      {
        kind: 'item',
        id: 'save_as',
        label: 'Сохранить как',
        dataAction: 'save_as',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M10 3.6v7.8M10 11.4 7.2 8.6M10 11.4l2.8-2.8M4.4 15.4h11.2" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'save_as'),
      },
      {
        kind: 'item',
        id: 'reveal',
        label: 'Показать в проводнике',
        dataAction: 'reveal',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M3.4 6.2h4.4l1.4 1.8h7.4v7.8H3.4z" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'reveal'),
      },
      { kind: 'separator', id: 'sep-danger' },
      {
        kind: 'item',
        id: 'delete',
        label: 'Удалить',
        danger: true,
        dataAction: 'delete',
        icon: (
          <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M4.6 6h10.8M8.2 6V4.4h3.6V6M6.2 6l.7 9.4h6.2L13.8 6" />
          </svg>
        ),
        onSelect: () => void runHistoryAction(target, 'delete'),
      },
    ];
  }, [ctxMenu, runHistoryAction]);

  return (
    <div className="se-gallery" data-testid="screenshot-gallery">
      <div className="se-gallery-bar">
        <div className="se-gallery-bar-left">
          <span className="se-gallery-count" data-testid="gallery-count">
            {loading ? 'Загрузка…' : formatHistoryCountRu(items.length)}
          </span>
          <button
            type="button"
            className="se-icon-btn"
            aria-label="Обновить галерею"
            title="Обновить"
            onClick={() => void loadHistory()}
          >
            <svg className="ic14" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M16 10a6 6 0 1 1-1.7-4.2" />
              <path d="M16 4v3.4h-3.4" />
            </svg>
          </button>
        </div>

        <div className="se-gallery-bar-right">
          <button
            type="button"
            className="se-btn"
            onClick={() => void screenshotCapture('region').catch(() => {})}
          >
            Сделать снимок
          </button>
          <button
            type="button"
            className="se-btn is-danger"
            data-testid="gallery-clear-all"
            disabled={items.length === 0 || clearing}
            onClick={() => onConfirmClearOpenChange(true)}
          >
            Очистить всё
          </button>
        </div>
      </div>

      {!loading && items.length === 0 ? (
        <div className="se-empty" data-testid="gallery-empty">
          <span className="se-empty-icon" aria-hidden="true">
            <svg className="ic20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
              <rect x="3" y="4" width="14" height="12" rx="2.2" />
              <circle cx="7.5" cy="8.2" r="1.2" />
              <path d="M4.5 14l3.5-3.4 2.4 2.2 2.4-2.4 2.7 3.6" />
            </svg>
          </span>
          <div className="se-empty-title">История снимков пуста</div>
          <div className="se-empty-actions">
            <button
              type="button"
              className="se-btn is-primary"
              onClick={() => void screenshotCapture('region').catch(() => {})}
            >
              Сделать снимок
            </button>
          </div>
        </div>
      ) : (
        <div className="se-gallery-scroll">
          <div className="se-gallery-grid">
            {items.map((item) => (
              <GalleryCard
                key={item.name}
                item={item}
                thumbUrl={thumbs[item.name]}
                onRequestThumb={requestThumb}
                onOpenEditor={onOpenInEditor}
                onQuickCopy={(it) => void runHistoryAction(it, 'copy')}
                onContextMenu={(it, x, y) => setCtxMenu({ item: it, x, y })}
              />
            ))}
          </div>
        </div>
      )}

      {ctxMenu && (
        <UnifiedContextMenu
          mode="floating"
          header={formatHistoryDateRu(ctxMenu.item.createdMs)}
          entries={contextEntries}
          anchorX={ctxMenu.x}
          anchorY={ctxMenu.y}
          slidingTrack
          closeOnOutsideClick
          resetKey={ctxMenu.item.name}
          onClose={() => setCtxMenu(null)}
        />
      )}

      {confirmClearOpen && (
        <div
          className="se-modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-labelledby="se-clear-modal-title"
          data-testid="gallery-clear-modal"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget && !clearing) {
              onConfirmClearOpenChange(false);
            }
          }}
        >
          <div className="se-modal-card">
            <h2 id="se-clear-modal-title" className="se-modal-title">
              Очистить историю снимков?
            </h2>
            <p className="se-modal-desc">
              Будут удалены все файлы из галереи ({formatHistoryCountRu(items.length)}).
            </p>
            <div className="se-modal-actions">
              <button
                type="button"
                className="se-btn"
                disabled={clearing}
                onClick={() => onConfirmClearOpenChange(false)}
              >
                Отмена
              </button>
              <button
                type="button"
                className="se-btn is-danger"
                data-testid="gallery-clear-confirm"
                disabled={clearing}
                onClick={() => void handleConfirmClearAll()}
              >
                {clearing ? 'Очистка…' : 'Очистить всё'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
