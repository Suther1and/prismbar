import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  computeVirtualListRange,
  formatFileDate,
  formatFileSize,
  formatFolderSizeLabel,
  formatItemCountRu,
  getEntryTypeLabel,
  type FileEntry,
} from '../../lib/fileExplorerLogic';
import { normalizeLocationKey } from '../../lib/explorerSessionLogic';
import type {
  FolderSizeUpdate,
  QuickLookKind,
  QuickLookSession,
  Sha256Result,
} from '../../lib/ipc';
import {
  clampQuickLookZoom,
  formatMediaTime,
  formatTruncationBadge,
  getQuickLookLanguageLabel,
  QUICKLOOK_PDF_ZOOM_MAX,
  QUICKLOOK_PDF_ZOOM_MIN,
  QUICKLOOK_WRAPPED_MAX_LINES,
  QUICKLOOK_ZOOM_MAX,
  QUICKLOOK_ZOOM_MIN,
  shouldDefaultWordWrap,
  stepQuickLookZoom,
  tokenizeCodeLines,
  type CodeLine,
  type QuickLookPosition,
} from '../../lib/quickLookLogic';
import { isMarkdownFile, MarkdownPreview } from '../../lib/markdownPreview';
import type { PresencePhase } from '../../lib/useAnimatedPresence';
import { ObsidianSlider } from '../ObsidianSlider';
import {
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CloseWindowIcon,
  CopyIcon,
  ExternalWindowIcon,
  FileAudioIcon,
  FileDocIcon,
  FileImageIcon,
  FileVideoIcon,
  PauseIcon,
  PlaySmallIcon,
  VolIcon,
} from '../Icons';
import { renderFileCategoryIcon } from './explorerIcons';

export interface QuickLookModalProps {
  entry: FileEntry;
  session: QuickLookSession | null;
  loading: boolean;
  error: string | null;
  position: QuickLookPosition;
  previewThumbUri?: string | null;
  sha256: Sha256Result | null;
  sha256Computing: boolean;
  sha256Error: string | null;
  folderSize: FolderSizeUpdate | null;
  folderSizeComputing: boolean;
  phase?: PresencePhase;
  /** Optional tag color tint when previewing a tagged folder. */
  folderTagColor?: string;
  onPrev: () => void;
  onNext: () => void;
  onClose: () => void;
  onOpenEntry: (entry: FileEntry) => void;
  onComputeSha256: (path: string) => void;
  onCancelSha256: () => void;
  onComputeFolderSize: (path: string) => void;
  onCancelFolderSize: () => void;
  onCopyText: (text: string, label: string) => void;
  onOpenExternalUrl?: (url: string) => void;
}

type PdfJsModule = typeof import('pdfjs-dist');
type PdfDocumentProxy = Awaited<ReturnType<PdfJsModule['getDocument']>['promise']>;
type PdfRenderTask = ReturnType<Awaited<ReturnType<PdfDocumentProxy['getPage']>>['render']>;

let pdfJsLoaderPromise: Promise<PdfJsModule> | null = null;

async function loadBundledPdfJs(): Promise<PdfJsModule> {
  if (!pdfJsLoaderPromise) {
    pdfJsLoaderPromise = (async () => {
      const [pdfjs, workerUrlMod] = await Promise.all([
        import('pdfjs-dist'),
        import('pdfjs-dist/build/pdf.worker.min.mjs?url'),
      ]);
      pdfjs.GlobalWorkerOptions.workerSrc = workerUrlMod.default;
      return pdfjs;
    })().catch((err) => {
      pdfJsLoaderPromise = null;
      throw err;
    });
  }
  return pdfJsLoaderPromise;
}

function decodeBase64PdfDataUri(uri: string): Uint8Array | null {
  const marker = 'base64,';
  const idx = uri.indexOf(marker);
  if (idx < 0) return null;
  try {
    const raw = atob(uri.slice(idx + marker.length));
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i += 1) {
      bytes[i] = raw.charCodeAt(i);
    }
    return bytes;
  } catch {
    return null;
  }
}

// ======================= PDF STAGE (LAZY BUNDLED PDFJS-DIST CANVAS) =======================

function createPrismQlPdfRangeTransport(
  pdfjs: PdfJsModule,
  url: string,
  totalLength: number,
  onFatalError: () => void,
) {
  class PrismQlPdfRangeTransport extends pdfjs.PDFDataRangeTransport {
    private controllers = new Set<AbortController>();
    private aborted = false;

    constructor() {
      super(totalLength, null);
    }

    override requestDataRange(begin: number, end: number): void {
      if (this.aborted) return;
      const safeBegin = Math.max(0, Math.floor(begin));
      const safeEnd = Math.max(safeBegin, Math.min(totalLength - 1, Math.floor(end) - 1));
      const controller = new AbortController();
      this.controllers.add(controller);

      void fetch(url, {
        headers: { Range: `bytes=${safeBegin}-${safeEnd}` },
        signal: controller.signal,
      })
        .then(async (res) => {
          if (this.aborted) return;
          if (!res.ok && res.status !== 206) {
            throw new Error(`HTTP ${res.status}`);
          }
          const buf = await res.arrayBuffer();
          if (this.aborted) return;
          this.onDataRange(safeBegin, new Uint8Array(buf));
        })
        .catch(() => {
          if (!this.aborted && !controller.signal.aborted) {
            onFatalError();
          }
        })
        .finally(() => {
          this.controllers.delete(controller);
        });
    }

    override abort(): void {
      this.aborted = true;
      for (const ctrl of this.controllers) {
        try {
          ctrl.abort();
        } catch {
          // ignore abort errors
        }
      }
      this.controllers.clear();
    }
  }

  return new PrismQlPdfRangeTransport();
}

interface QuickLookPdfStageProps {
  url: string;
  name: string;
  sizeBytes: number;
  zoom: number;
  pageNum: number;
  onNumPagesChange: (total: number) => void;
  onPageChange: (page: number) => void;
  onZoomChange: (zoom: number) => void;
  onOpenExternal: () => void;
}

const QuickLookPdfStage: React.FC<QuickLookPdfStageProps> = ({
  url,
  name,
  sizeBytes,
  zoom,
  pageNum,
  onNumPagesChange,
  onPageChange,
  onZoomChange,
  onOpenExternal,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const docRef = useRef<PdfDocumentProxy | null>(null);
  const loadingTaskRef = useRef<ReturnType<PdfJsModule['getDocument']> | null>(null);
  const renderTaskRef = useRef<PdfRenderTask | null>(null);

  const [docReadySeq, setDocReadySeq] = useState(0);
  const [numPages, setNumPages] = useState(0);
  const [pdfLoading, setPdfLoading] = useState(true);
  const [pdfError, setPdfError] = useState<string | null>(null);

  // Load PDF document lazily via bundled pdfjs-dist and destroy cleanly on path change/unmount
  useEffect(() => {
    let canceled = false;
    let activeTask: ReturnType<PdfJsModule['getDocument']> | null = null;
    let loadedDoc: PdfDocumentProxy | null = null;
    let rangeTransport: InstanceType<PdfJsModule['PDFDataRangeTransport']> | null = null;

    setPdfLoading(true);
    setPdfError(null);
    setNumPages(0);
    onNumPagesChange(0);

    void (async () => {
      try {
        const pdfjs = await loadBundledPdfJs();
        if (canceled) return;
        const dataBytes = url.startsWith('data:') ? decodeBase64PdfDataUri(url) : null;
        if (dataBytes) {
          activeTask = pdfjs.getDocument({ data: dataBytes });
        } else if (sizeBytes > 0) {
          rangeTransport = createPrismQlPdfRangeTransport(pdfjs, url, sizeBytes, () => {
            if (canceled) return;
            setPdfError('Не удалось отобразить PDF-документ');
            setPdfLoading(false);
            if (activeTask) {
              void activeTask.destroy().catch(() => {});
            }
          });
          activeTask = pdfjs.getDocument({
            range: rangeTransport,
            rangeChunkSize: 512 * 1024,
            disableAutoFetch: true,
            disableStream: true,
          });
        } else {
          activeTask = pdfjs.getDocument({
            url,
            rangeChunkSize: 512 * 1024,
            disableAutoFetch: true,
            disableStream: true,
          });
        }
        loadingTaskRef.current = activeTask;
        loadedDoc = await activeTask.promise;
        if (canceled) {
          rangeTransport?.abort();
          void loadedDoc.cleanup().catch(() => {});
          void activeTask.destroy().catch(() => {});
          return;
        }
        docRef.current = loadedDoc;
        setNumPages(loadedDoc.numPages);
        onNumPagesChange(loadedDoc.numPages);
        setDocReadySeq((n) => n + 1);
        setPdfLoading(false);
      } catch (err) {
        if (canceled) return;
        const msg = err instanceof Error ? err.message : String(err);
        const isPassword = /password/i.test(msg);
        setPdfError(
          isPassword
            ? 'PDF защищён паролем и недоступен для быстрого просмотра'
            : 'Не удалось отобразить PDF-документ',
        );
        setPdfLoading(false);
      }
    })();

    return () => {
      canceled = true;
      rangeTransport?.abort();
      try {
        renderTaskRef.current?.cancel();
      } catch {
        // ignore cancel races
      }
      renderTaskRef.current = null;
      const docToClean = docRef.current ?? loadedDoc;
      docRef.current = null;
      if (docToClean) {
        void docToClean.cleanup().catch(() => {});
      }
      const taskToDestroy = loadingTaskRef.current ?? activeTask;
      loadingTaskRef.current = null;
      if (taskToDestroy) {
        void taskToDestroy.destroy().catch(() => {});
      }
    };
  }, [url, sizeBytes, onNumPagesChange]);

  // Render active page onto <canvas> at devicePixelRatio, canceling any in-flight renderTask
  useEffect(() => {
    const doc = docRef.current;
    const canvas = canvasRef.current;
    if (!doc || !canvas || numPages <= 0) return;

    let canceled = false;
    const clampedPage = Math.max(1, Math.min(numPages, pageNum));

    void (async () => {
      try {
        if (renderTaskRef.current) {
          try {
            renderTaskRef.current.cancel();
          } catch {
            // ignore
          }
          renderTaskRef.current = null;
        }
        const page = await doc.getPage(clampedPage);
        if (canceled) return;

        const baseVp = page.getViewport({ scale: 1 });
        const availW = Math.max(320, (scrollRef.current?.clientWidth ?? 640) - 36);
        const fitScale = Math.min(1.15, availW / Math.max(1, baseVp.width));
        const logicalScale = fitScale * zoom;
        const viewport = page.getViewport({ scale: logicalScale });
        const dpr = Math.min(typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1, 2);

        canvas.width = Math.max(1, Math.floor(viewport.width * dpr));
        canvas.height = Math.max(1, Math.floor(viewport.height * dpr));
        canvas.style.width = `${Math.floor(viewport.width)}px`;
        canvas.style.height = `${Math.floor(viewport.height)}px`;

        const task = page.render({
          canvas,
          viewport,
          transform: dpr !== 1 ? [dpr, 0, 0, dpr, 0, 0] : undefined,
        });
        renderTaskRef.current = task;
        await task.promise;
        if (!canceled && renderTaskRef.current === task) {
          renderTaskRef.current = null;
        }
      } catch (err) {
        if (canceled) return;
        const errName = err instanceof Error ? err.name : '';
        if (errName === 'RenderingCancelledException') return;
        setPdfError('Ошибка отрисовки страницы PDF');
      }
    })();

    return () => {
      canceled = true;
      if (renderTaskRef.current) {
        try {
          renderTaskRef.current.cancel();
        } catch {
          // ignore
        }
        renderTaskRef.current = null;
      }
    };
  }, [docReadySeq, numPages, pageNum, zoom]);

  if (pdfError) {
    return (
      <div className="exp-ql-fallback" role="alert" data-ql-pdf-error="true">
        <div className="exp-ql-fallback-icon" aria-hidden="true">
          <FileDocIcon className="ic24" />
        </div>
        <div className="exp-ql-fallback-title">{pdfError}</div>
        <div className="exp-ql-fallback-sub exp-mono">{name}</div>
        <button type="button" className="exp-btn-subtle is-active" onClick={onOpenExternal}>
          <ExternalWindowIcon className="ic14" />
          <span>Открыть</span>
        </button>
      </div>
    );
  }

  return (
    <div className="exp-ql-pdf-wrap" data-ql-stage="pdf">
      <div ref={scrollRef} className="exp-ql-pdf-scroll">
        {pdfLoading && (
          <div className="exp-ql-loading-note" aria-live="polite">
            Загрузка документа…
          </div>
        )}
        <canvas
          ref={canvasRef}
          className={`exp-ql-pdf-canvas${pdfLoading ? ' is-hidden' : ''}`}
          aria-label={`Страница ${pageNum} из ${Math.max(1, numPages)} документа ${name}`}
        />
      </div>

      <div className="exp-ql-bottom-bar" data-ql-pdf-controls="true">
        <div className="exp-ql-ctrl-group">
          <button
            type="button"
            className="exp-ql-pill-btn"
            disabled={pageNum <= 1 || numPages <= 1}
            onClick={() => onPageChange(Math.max(1, pageNum - 1))}
          >
            Пред.
          </button>
          <span className="exp-ql-meta-mono exp-mono" data-ql-pdf-page="true">
            Стр. {numPages > 0 ? pageNum : 0} из {numPages}
          </span>
          <button
            type="button"
            className="exp-ql-pill-btn"
            disabled={numPages <= 1 || pageNum >= numPages}
            onClick={() => onPageChange(Math.min(numPages, pageNum + 1))}
          >
            След.
          </button>
        </div>

        <div className="exp-ql-ctrl-group">
          <button
            type="button"
            className="exp-ql-pill-btn"
            title="Уменьшить (-)"
            aria-label="Уменьшить масштаб PDF"
            disabled={zoom <= QUICKLOOK_PDF_ZOOM_MIN}
            onClick={() =>
              onZoomChange(
                stepQuickLookZoom(zoom, -1, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
              )
            }
          >
            −
          </button>
          <button
            type="button"
            className="exp-ql-pill-btn exp-mono"
            title="Сбросить масштаб (0)"
            onClick={() => onZoomChange(1)}
          >
            {Math.round(zoom * 100)}%
          </button>
          <button
            type="button"
            className="exp-ql-pill-btn"
            title="Увеличить (+)"
            aria-label="Увеличить масштаб PDF"
            disabled={zoom >= QUICKLOOK_PDF_ZOOM_MAX}
            onClick={() =>
              onZoomChange(
                stepQuickLookZoom(zoom, 1, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
              )
            }
          >
            +
          </button>
        </div>
      </div>
    </div>
  );
};

// ======================= VIDEO & AUDIO STREAMING STAGE =======================

interface QuickLookMediaStageProps {
  kind: 'video' | 'audio';
  url: string;
  name: string;
  extension: string;
  sizeBytes: number;
  mediaRef: React.RefObject<HTMLVideoElement | HTMLAudioElement | null>;
  playing: boolean;
  muted: boolean;
  volume: number;
  currentTime: number;
  duration: number;
  mediaError: boolean;
  onTogglePlay: () => void;
  onToggleMute: () => void;
  onVolumeChange: (vol: number) => void;
  onSeek: (timeSec: number) => void;
  onLoadedMetadata: (dur: number, hasVideoTrack: boolean) => void;
  onTimeUpdate: (timeSec: number) => void;
  onPlayStateChange: (playing: boolean) => void;
  onMediaError: () => void;
  onOpenExternal: () => void;
}

const QuickLookMediaStage: React.FC<QuickLookMediaStageProps> = ({
  kind,
  url,
  name,
  extension,
  sizeBytes,
  mediaRef,
  playing,
  muted,
  volume,
  currentTime,
  duration,
  mediaError,
  onTogglePlay,
  onToggleMute,
  onVolumeChange,
  onSeek,
  onLoadedMetadata,
  onTimeUpdate,
  onPlayStateChange,
  onMediaError,
  onOpenExternal,
}) => {
  const [hasVideoFrames, setHasVideoFrames] = useState(kind === 'video');
  const mountedElRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null);

  const teardownMediaElement = useCallback((el: HTMLVideoElement | HTMLAudioElement | null) => {
    if (!el) return;
    try {
      el.pause();
      el.removeAttribute('src');
      el.load();
    } catch {
      // ignore media cleanup in non-DOM test environments
    }
  }, []);

  const attachMediaEl = useCallback(
    (node: HTMLVideoElement | HTMLAudioElement | null) => {
      const prev = mountedElRef.current;
      if (prev && prev !== node) {
        teardownMediaElement(prev);
      }
      mountedElRef.current = node;
      mediaRef.current = node;
    },
    [mediaRef, teardownMediaElement],
  );

  useEffect(() => {
    setHasVideoFrames(kind === 'video');
    const captured = mountedElRef.current;
    return () => {
      teardownMediaElement(captured ?? mountedElRef.current);
    };
  }, [kind, url, teardownMediaElement]);

  if (mediaError) {
    return (
      <div className="exp-ql-fallback" role="alert" data-ql-media-error="true">
        <div className="exp-ql-fallback-icon" aria-hidden="true">
          {kind === 'video' ? (
            <FileVideoIcon className="ic24" />
          ) : (
            <FileAudioIcon className="ic24" />
          )}
        </div>
        <div className="exp-ql-fallback-title">
          Кодек не поддерживается встроенным плеером
        </div>
        <div className="exp-ql-fallback-sub exp-mono">
          {name} · {formatFileSize(sizeBytes, false)}
        </div>
        <button type="button" className="exp-btn-subtle is-active" onClick={onOpenExternal}>
          <ExternalWindowIcon className="ic14" />
          <span>Открыть в приложении</span>
        </button>
      </div>
    );
  }

  return (
    <div className="exp-ql-media-wrap" data-ql-stage={kind}>
      <div className="exp-ql-media-viewport" onClick={onTogglePlay}>
        {kind === 'video' ? (
          <>
            <video
              ref={attachMediaEl}
              src={url}
              preload="metadata"
              playsInline
              controls={false}
              className={`exp-ql-video${!hasVideoFrames ? ' is-audio-only' : ''}`}
              onLoadedMetadata={(e) => {
                const v = e.currentTarget;
                const hasTrack = v.videoWidth > 0 && v.videoHeight > 0;
                setHasVideoFrames(hasTrack);
                onLoadedMetadata(Number.isFinite(v.duration) ? v.duration : 0, hasTrack);
              }}
              onTimeUpdate={(e) => onTimeUpdate(e.currentTarget.currentTime)}
              onPlay={() => onPlayStateChange(true)}
              onPause={() => onPlayStateChange(false)}
              onEnded={() => onPlayStateChange(false)}
              onError={onMediaError}
            />
            {!hasVideoFrames && (
              <div className="exp-ql-audio-plate">
                <div className="exp-ql-audio-disc" aria-hidden="true">
                  <FileVideoIcon className="ic24" />
                </div>
                <div className="exp-ql-audio-name">{name}</div>
                <div className="exp-ql-audio-sub exp-mono">
                  {(extension || 'VIDEO').toUpperCase()} · {formatFileSize(sizeBytes, false)}
                </div>
              </div>
            )}
          </>
        ) : (
          <div className="exp-ql-audio-plate">
            <audio
              ref={attachMediaEl}
              src={url}
              preload="metadata"
              onLoadedMetadata={(e) => {
                const a = e.currentTarget;
                onLoadedMetadata(Number.isFinite(a.duration) ? a.duration : 0, false);
              }}
              onTimeUpdate={(e) => onTimeUpdate(e.currentTarget.currentTime)}
              onPlay={() => onPlayStateChange(true)}
              onPause={() => onPlayStateChange(false)}
              onEnded={() => onPlayStateChange(false)}
              onError={onMediaError}
            />
            <div className="exp-ql-audio-disc" aria-hidden="true">
              <FileAudioIcon className="ic24" />
            </div>
            <div className="exp-ql-audio-name">{name}</div>
            <div className="exp-ql-audio-sub exp-mono">
              {(extension || 'AUDIO').toUpperCase()} · {formatFileSize(sizeBytes, false)}
            </div>
          </div>
        )}
      </div>

      <div
        className="exp-ql-bottom-bar exp-ql-media-controls"
        onClick={(e) => e.stopPropagation()}
      >
        <button
          type="button"
          className="exp-ql-transport-btn"
          title={playing ? 'Пауза (K)' : 'Воспроизвести (K)'}
          aria-label={playing ? 'Пауза' : 'Воспроизвести'}
          onClick={onTogglePlay}
        >
          {playing ? <PauseIcon className="ic14" /> : <PlaySmallIcon className="ic14" />}
        </button>

        <span className="exp-ql-media-time exp-mono">
          {formatMediaTime(currentTime)}
        </span>

        <div className="exp-ql-scrub-wrap">
          <ObsidianSlider
            ariaLabel="Позиция воспроизведения"
            value={Math.min(currentTime, Math.max(duration, 0))}
            min={0}
            max={duration > 0 ? duration : 1}
            step={0.1}
            wheelStep={2}
            magneticDetents={[]}
            showCenterNotch={false}
            disabled={duration <= 0}
            onChange={onSeek}
          />
        </div>

        <span className="exp-ql-media-time exp-mono">
          {formatMediaTime(duration)}
        </span>

        <button
          type="button"
          className="exp-ql-transport-btn"
          title={muted ? 'Включить звук (M)' : 'Выключить звук (M)'}
          aria-label={muted ? 'Включить звук' : 'Выключить звук'}
          onClick={onToggleMute}
        >
          <VolIcon muted={muted} level={Math.round(volume * 100)} className="ic14" />
        </button>

        <div className="exp-ql-vol-wrap">
          <ObsidianSlider
            ariaLabel="Громкость"
            className="exp-ql-vol-slider"
            value={Math.round(volume * 100)}
            min={0}
            max={100}
            step={1}
            wheelStep={5}
            defaultValue={80}
            muted={muted}
            magneticDetents={[0, 100]}
            showCenterNotch={false}
            onChange={(val) => onVolumeChange(val / 100)}
          />
        </div>
      </div>
    </div>
  );
};

// ======================= VIRTUALIZED TEXT / CODE STAGE =======================

const CODE_LINE_HEIGHT_PX = 19;
const CODE_OVERSCAN = 12;
const CODE_FALLBACK_VIEWPORT_PX = 360;

interface QuickLookCodeStageProps {
  path: string;
  rawText: string;
  lines: readonly CodeLine[];
  language: string | null;
  extension: string;
  languageLabel: string;
  textTruncated: boolean;
  textBytesRead: number;
  sizeBytes: number;
  copied: boolean;
  onCopy: () => void;
  onOpenExternalUrl?: (url: string) => void;
}

const QuickLookCodeStage: React.FC<QuickLookCodeStageProps> = ({
  path,
  rawText,
  lines,
  language,
  extension,
  languageLabel,
  textTruncated,
  textBytesRead,
  sizeBytes,
  copied,
  onCopy,
  onOpenExternalUrl,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(CODE_FALLBACK_VIEWPORT_PX);
  const isMd = isMarkdownFile(language, extension);
  const [mdMode, setMdMode] = useState<'rendered' | 'source'>(() =>
    isMd ? 'rendered' : 'source',
  );
  const [wordWrap, setWordWrap] = useState<boolean>(() =>
    shouldDefaultWordWrap(language, extension),
  );

  useEffect(() => {
    setMdMode(isMarkdownFile(language, extension) ? 'rendered' : 'source');
    setWordWrap(shouldDefaultWordWrap(language, extension));
    setScrollTop(0);
    if (scrollRef.current) {
      scrollRef.current.scrollTop = 0;
    }
  }, [path, language, extension]);

  const showRenderedMd = isMd && mdMode === 'rendered';

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el || showRenderedMd) return;
    const measure = () => {
      const h = el.clientHeight;
      if (h > 0) setViewportHeight((prev) => (prev === h ? prev : h));
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [showRenderedMd]);

  const range = useMemo(
    () =>
      computeVirtualListRange({
        totalCount: lines.length,
        scrollTop,
        viewportHeight,
        rowHeight: CODE_LINE_HEIGHT_PX,
        overscan: CODE_OVERSCAN,
      }),
    [lines.length, scrollTop, viewportHeight],
  );

  const isWrappedTruncated = wordWrap && lines.length > QUICKLOOK_WRAPPED_MAX_LINES;
  const visibleLines = useMemo(
    () =>
      wordWrap
        ? lines.slice(0, QUICKLOOK_WRAPPED_MAX_LINES)
        : lines.slice(range.startIndex, range.endIndex),
    [lines, range.startIndex, range.endIndex, wordWrap],
  );

  const gutterWidthPx = Math.max(44, String(Math.max(1, lines.length)).length * 8 + 20);

  return (
    <div
      className="exp-ql-code-wrap"
      data-ql-stage={showRenderedMd ? 'markdown' : 'text'}
      data-ql-md-mode={isMd ? mdMode : undefined}
    >
      <div className="exp-ql-code-bar">
        <div className="exp-ql-ctrl-group">
          <span className="exp-ql-lang-pill exp-mono">{languageLabel}</span>
          <span className="exp-ql-meta-mono exp-mono">{lines.length} строк</span>
          {textTruncated && (
            <span className="exp-ql-trunc-badge exp-mono" data-ql-truncated="true">
              {formatTruncationBadge(textBytesRead, sizeBytes)}
            </span>
          )}
        </div>
        <div className="exp-ql-ctrl-group">
          {isMd && (
            <div className="exp-ql-seg" role="tablist" aria-label="Режим просмотра Markdown">
              <button
                type="button"
                role="tab"
                aria-selected={mdMode === 'rendered'}
                className={`exp-ql-seg-btn${mdMode === 'rendered' ? ' is-active' : ''}`}
                onClick={() => setMdMode('rendered')}
              >
                Просмотр
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={mdMode === 'source'}
                className={`exp-ql-seg-btn${mdMode === 'source' ? ' is-active' : ''}`}
                onClick={() => setMdMode('source')}
              >
                Исходник
              </button>
            </div>
          )}
          {!showRenderedMd && (
            <button
              type="button"
              className={`exp-ql-pill-btn${wordWrap ? ' is-active' : ''}`}
              aria-pressed={wordWrap}
              data-ql-word-wrap={wordWrap ? 'true' : 'false'}
              onClick={() => setWordWrap((prev) => !prev)}
              title="Переносить длинные строки"
            >
              <span>Перенос</span>
            </button>
          )}
          <button
            type="button"
            className={`exp-ql-pill-btn${copied ? ' is-ok' : ''}`}
            onClick={onCopy}
          >
            {copied ? <CheckIcon className="ic12" /> : <CopyIcon className="ic12" />}
            <span>{copied ? 'Скопировано' : 'Копировать'}</span>
          </button>
        </div>
      </div>

      {showRenderedMd ? (
        <div key={path} className="exp-ql-md-scroll">
          <MarkdownPreview content={rawText} onOpenExternalUrl={onOpenExternalUrl} />
        </div>
      ) : (
        <div
          ref={scrollRef}
          className="exp-ql-code-scroll"
          onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        >
          <div
            className={`exp-ql-code-table exp-mono${wordWrap ? ' is-wrapped' : ''}`}
            style={{ '--exp-ql-gutter-w': `${gutterWidthPx}px` } as React.CSSProperties}
          >
            {!wordWrap && range.topSpacerPx > 0 && (
              <div style={{ height: `${range.topSpacerPx}px` }} aria-hidden="true" />
            )}
            {visibleLines.map((line) => (
              <div key={line.lineNumber} className="exp-ql-code-line">
                <span className="exp-ql-line-no" aria-hidden="true">
                  {line.lineNumber}
                </span>
                <span className="exp-ql-line-text">
                  {line.tokens.length === 0
                    ? ' '
                    : line.tokens.map((tok, i) => (
                        <span key={i} className={`exp-ql-tok-${tok.kind}`}>
                          {tok.text}
                        </span>
                      ))}
                </span>
              </div>
            ))}
            {isWrappedTruncated && (
              <div className="exp-ql-wrap-note exp-mono">
                Показаны первые {QUICKLOOK_WRAPPED_MAX_LINES} строк в режиме переноса. Отключите «Перенос» для просмотра всех {lines.length} строк.
              </div>
            )}
            {!wordWrap && range.bottomSpacerPx > 0 && (
              <div style={{ height: `${range.bottomSpacerPx}px` }} aria-hidden="true" />
            )}
          </div>
        </div>
      )}
    </div>
  );
};

// ======================= MAIN QUICKLOOK MODAL =======================

export const QuickLookModal: React.FC<QuickLookModalProps> = ({
  entry,
  session,
  loading,
  error,
  position,
  previewThumbUri,
  sha256,
  sha256Computing,
  sha256Error,
  folderSize,
  folderSizeComputing,
  phase = 'open',
  folderTagColor,
  onPrev,
  onNext,
  onClose,
  onOpenEntry,
  onComputeSha256,
  onCancelSha256,
  onComputeFolderSize,
  onCancelFolderSize,
  onCopyText,
  onOpenExternalUrl,
}) => {
  const cardRef = useRef<HTMLDivElement>(null);
  const imgStageRef = useRef<HTMLDivElement>(null);
  const mediaRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null);
  const panDragRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);

  // Image state
  const [imgZoom, setImgZoom] = useState(1);
  const [imgPan, setImgPan] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [imgPanning, setImgPanning] = useState(false);
  const [imgNatural, setImgNatural] = useState<{ w: number; h: number } | null>(null);
  const [imgError, setImgError] = useState(false);

  // Media state
  const [mediaPlaying, setMediaPlaying] = useState(false);
  const [mediaMuted, setMediaMuted] = useState(false);
  const [mediaVolume, setMediaVolume] = useState(0.8);
  const [mediaTime, setMediaTime] = useState(0);
  const [mediaDuration, setMediaDuration] = useState(0);
  const [mediaError, setMediaError] = useState(false);

  // PDF state
  const [pdfPage, setPdfPage] = useState(1);
  const [pdfTotalPages, setPdfTotalPages] = useState(0);
  const [pdfZoom, setPdfZoom] = useState(1);

  // Code copy feedback
  const [copiedCode, setCopiedCode] = useState(false);

  const matchedSession =
    session && normalizeLocationKey(session.path) === normalizeLocationKey(entry.path)
      ? session
      : null;

  const effectiveKind: QuickLookKind | 'loading' = matchedSession
    ? matchedSession.kind
    : loading
      ? 'loading'
      : entry.isDir
        ? 'folder'
        : 'binary';

  // Reset per-item viewer state immediately on entry switch
  useEffect(() => {
    setImgZoom(1);
    setImgPan({ x: 0, y: 0 });
    setImgPanning(false);
    setImgNatural(null);
    setImgError(false);
    setMediaPlaying(false);
    setMediaTime(0);
    setMediaDuration(0);
    setMediaError(false);
    setPdfPage(1);
    setPdfTotalPages(0);
    setPdfZoom(1);
    setCopiedCode(false);
    panDragRef.current = null;
  }, [entry.path]);

  // Focus dialog container cleanly on mount
  useEffect(() => {
    cardRef.current?.focus({ preventScroll: true });
  }, []);

  // Sync volume & mute to active HTMLMediaElement
  useEffect(() => {
    const m = mediaRef.current;
    if (!m) return;
    m.muted = mediaMuted;
    m.volume = Math.max(0, Math.min(1, mediaVolume));
  }, [mediaMuted, mediaVolume, matchedSession?.url]);

  // Non-passive mouse wheel zoom on image viewport
  useEffect(() => {
    const stage = imgStageRef.current;
    if (!stage || effectiveKind !== 'image') return;
    const onWheel = (e: WheelEvent) => {
      if (e.deltaY === 0) return;
      e.preventDefault();
      e.stopPropagation();
      setImgZoom((prev) => {
        const next = stepQuickLookZoom(prev, e.deltaY < 0 ? 1 : -1);
        if (next <= 1) setImgPan({ x: 0, y: 0 });
        return next;
      });
    };
    stage.addEventListener('wheel', onWheel, { passive: false });
    return () => stage.removeEventListener('wheel', onWheel);
  }, [effectiveKind, entry.path]);

  const handleToggleMediaPlay = useCallback(() => {
    const m = mediaRef.current;
    if (!m || mediaError) return;
    if (m.paused) {
      void m.play().catch(() => {});
    } else {
      m.pause();
    }
  }, [mediaError]);

  const handleToggleMediaMute = useCallback(() => {
    setMediaMuted((prev) => !prev);
  }, []);

  const handleMediaVolumeChange = useCallback((vol: number) => {
    const clamped = Math.max(0, Math.min(1, vol));
    setMediaVolume(clamped);
    if (clamped > 0) setMediaMuted(false);
  }, []);

  const handleMediaSeek = useCallback((sec: number) => {
    const m = mediaRef.current;
    setMediaTime(sec);
    if (m && Number.isFinite(sec)) {
      try {
        m.currentTime = sec;
      } catch {
        // ignore seek before metadata
      }
    }
  }, []);

  const handleCopyCodeContent = useCallback(() => {
    if (!matchedSession?.textContent) return;
    onCopyText(matchedSession.textContent, 'код');
    setCopiedCode(true);
    window.setTimeout(() => setCopiedCode(false), 1600);
  }, [matchedSession?.textContent, onCopyText]);

  // Keyboard navigation & controls while QuickLook is open
  useEffect(() => {
    if (phase === 'closing' || phase === 'hidden') return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      const onSlider = Boolean(target?.closest('[role="slider"]'));

      if (e.key === 'Escape' || e.code === 'Space') {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        onClose();
        return;
      }

      if (!onSlider && (e.key === 'ArrowRight' || e.key === 'ArrowDown')) {
        if (position.canStep) {
          e.preventDefault();
          e.stopPropagation();
          onNext();
        }
        return;
      }

      if (!onSlider && (e.key === 'ArrowLeft' || e.key === 'ArrowUp')) {
        if (position.canStep) {
          e.preventDefault();
          e.stopPropagation();
          onPrev();
        }
        return;
      }

      if (e.key === 'Enter' && !target?.closest('button, a, input, [role="slider"]')) {
        e.preventDefault();
        e.stopPropagation();
        onOpenEntry(entry);
        return;
      }

      if ((effectiveKind === 'video' || effectiveKind === 'audio') && !e.ctrlKey && !e.altKey) {
        if (e.code === 'KeyK') {
          e.preventDefault();
          e.stopPropagation();
          handleToggleMediaPlay();
          return;
        }
        if (e.code === 'KeyM') {
          e.preventDefault();
          e.stopPropagation();
          handleToggleMediaMute();
          return;
        }
      }

      if (effectiveKind === 'image' && !e.altKey) {
        if (e.key === '+' || e.key === '=' || e.code === 'NumpadAdd') {
          e.preventDefault();
          setImgZoom((z) => stepQuickLookZoom(z, 1));
          return;
        }
        if (e.key === '-' || e.code === 'NumpadSubtract') {
          e.preventDefault();
          setImgZoom((z) => {
            const next = stepQuickLookZoom(z, -1);
            if (next <= 1) setImgPan({ x: 0, y: 0 });
            return next;
          });
          return;
        }
        if (e.key === '0' || e.code === 'Numpad0') {
          e.preventDefault();
          setImgZoom(1);
          setImgPan({ x: 0, y: 0 });
          return;
        }
      }

      if (effectiveKind === 'pdf' && !e.altKey) {
        if (e.key === 'PageDown') {
          e.preventDefault();
          setPdfPage((p) => (pdfTotalPages > 0 ? Math.min(pdfTotalPages, p + 1) : p));
          return;
        }
        if (e.key === 'PageUp') {
          e.preventDefault();
          setPdfPage((p) => Math.max(1, p - 1));
          return;
        }
        if (e.key === '+' || e.key === '=' || e.code === 'NumpadAdd') {
          e.preventDefault();
          setPdfZoom((z) =>
            stepQuickLookZoom(z, 1, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
          );
          return;
        }
        if (e.key === '-' || e.code === 'NumpadSubtract') {
          e.preventDefault();
          setPdfZoom((z) =>
            stepQuickLookZoom(z, -1, QUICKLOOK_PDF_ZOOM_MIN, QUICKLOOK_PDF_ZOOM_MAX),
          );
          return;
        }
        if (e.key === '0' || e.code === 'Numpad0') {
          e.preventDefault();
          setPdfZoom(1);
          return;
        }
      }
    };

    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [
    entry,
    effectiveKind,
    pdfTotalPages,
    position.canStep,
    onClose,
    onNext,
    onPrev,
    onOpenEntry,
    handleToggleMediaPlay,
    handleToggleMediaMute,
    phase,
  ]);

  const codeLines = useMemo(() => {
    if (effectiveKind !== 'text' || matchedSession?.textContent === null || matchedSession?.textContent === undefined) {
      return [];
    }
    return tokenizeCodeLines(matchedSession.textContent, matchedSession.language);
  }, [effectiveKind, matchedSession?.textContent, matchedSession?.language]);

  const resolvedSha =
    sha256 && normalizeLocationKey(sha256.path) === normalizeLocationKey(entry.path)
      ? sha256
      : matchedSession?.cachedSha256 &&
          normalizeLocationKey(matchedSession.cachedSha256.path) === normalizeLocationKey(entry.path)
        ? matchedSession.cachedSha256
        : null;

  const resolvedFolderSize = folderSize ?? matchedSession?.cachedFolderSize ?? null;
  const effectiveName = matchedSession?.name ?? entry.name;
  const effectiveSize = matchedSession?.sizeBytes ?? entry.sizeBytes;
  const effectiveIsDir = matchedSession?.isDir ?? entry.isDir;
  const effectiveIsVirtual = matchedSession?.isVirtual ?? false;
  const effectiveCategory = matchedSession?.category ?? entry.category;
  const effectiveExt = matchedSession?.extension ?? entry.extension;
  const effectiveModified = matchedSession?.modifiedMs ?? entry.modifiedMs;
  const effectiveCreated = matchedSession?.createdMs ?? 0;

  const attrFlags: string[] = [];
  if (matchedSession?.isHidden ?? entry.isHidden) attrFlags.push('Скрытый');
  if (matchedSession?.isReadonly) attrFlags.push('Только чтение');

  const metaParts: string[] = [];
  if (position.total > 0 && position.index >= 0) {
    metaParts.push(`${position.index + 1} / ${position.total}`);
  }
  if (effectiveKind === 'image' && imgNatural) {
    metaParts.push(`${imgNatural.w} × ${imgNatural.h} px`);
  }
  if (!effectiveIsDir) {
    metaParts.push(formatFileSize(effectiveSize, false));
  } else if (
    matchedSession?.directChildCount !== null &&
    matchedSession?.directChildCount !== undefined
  ) {
    metaParts.push(formatItemCountRu(matchedSession.directChildCount));
  }

  const isClosing = phase === 'closing' || phase === 'hidden';

  return (
    <div
      className="exp-ql-backdrop"
      data-phase={phase}
      inert={isClosing || undefined}
      data-quicklook-open="true"
      data-quicklook-kind={effectiveKind}
      onMouseDown={(e) => {
        if (!isClosing && e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="exp-ql-stage">
        <button
          type="button"
          className="exp-ql-nav-btn is-prev"
          aria-label="Предыдущий объект"
          title="Предыдущий объект (←)"
          disabled={!position.canStep || isClosing}
          onClick={() => {
            if (!isClosing) onPrev();
          }}
        >
          <ChevronLeftIcon className="ic18" />
        </button>

        <div
          ref={cardRef}
          role="dialog"
          aria-modal="true"
          aria-label={`Быстрый просмотр: ${effectiveName}`}
          tabIndex={-1}
          className="exp-ql-card"
          data-phase={phase}
        >
          {/* Compact Card Header */}
          <header className="exp-ql-head">
            <div className="exp-ql-head-left">
              <span
                className={`exp-ql-head-icon${effectiveIsDir ? ' is-folder' : ''}${effectiveIsDir && folderTagColor ? ' has-tag-color' : ''}`}
                style={
                  effectiveIsDir && folderTagColor
                    ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                    : undefined
                }
                aria-hidden="true"
              >
                {renderFileCategoryIcon(effectiveCategory, effectiveIsDir, 'ic16', effectiveExt || effectiveName)}
              </span>
              <div className="exp-ql-head-titles">
                <div className="exp-ql-title" title={effectiveName}>
                  {effectiveName}
                </div>
                {metaParts.length > 0 && (
                  <div className="exp-ql-subtitle exp-mono">{metaParts.join(' · ')}</div>
                )}
              </div>
            </div>

            <div className="exp-ql-head-right">
              <button
                type="button"
                className="exp-btn-subtle exp-ql-open-btn"
                disabled={isClosing}
                onClick={() => {
                  if (!isClosing) onOpenEntry(entry);
                }}
              >
                <ExternalWindowIcon className="ic12" />
                <span>Открыть</span>
              </button>
              <button
                type="button"
                className="exp-icon-btn"
                title="Закрыть (Пробел / Esc)"
                aria-label="Закрыть быстрый просмотр"
                disabled={isClosing}
                onClick={() => {
                  if (!isClosing) onClose();
                }}
              >
                <CloseWindowIcon className="ic14" />
              </button>
            </div>
          </header>

          {/* Main Content Body */}
          <div className="exp-ql-body">
            {error && !matchedSession ? (
              <div className="exp-ql-fallback" role="alert">
                <div className="exp-ql-fallback-icon" aria-hidden="true">
                  {renderFileCategoryIcon(effectiveCategory, effectiveIsDir, 'ic24', effectiveExt || effectiveName)}
                </div>
                <div className="exp-ql-fallback-title">Не удалось открыть предпросмотр</div>
                <div className="exp-ql-fallback-sub">{error}</div>
                <button
                  type="button"
                  className="exp-btn-subtle is-active"
                  disabled={isClosing}
                  onClick={() => {
                    if (!isClosing) onOpenEntry(entry);
                  }}
                >
                  <ExternalWindowIcon className="ic14" />
                  <span>Открыть</span>
                </button>
              </div>
            ) : effectiveKind === 'loading' ? (
              <div className="exp-ql-loading" data-ql-stage="loading">
                {previewThumbUri ? (
                  <img
                    src={previewThumbUri}
                    alt={effectiveName}
                    className="exp-ql-loading-thumb"
                    draggable={false}
                  />
                ) : (
                  <div className="exp-ql-fallback-icon" aria-hidden="true">
                    {renderFileCategoryIcon(effectiveCategory, effectiveIsDir, 'ic24', effectiveExt || effectiveName)}
                  </div>
                )}
                <div className="exp-ql-loading-note">Подготовка просмотра…</div>
              </div>
            ) : effectiveKind === 'image' && matchedSession?.url ? (
              <div className="exp-ql-img-wrap" data-ql-stage="image">
                <div
                  ref={imgStageRef}
                  className={`exp-ql-img-stage${imgZoom > 1 ? ' is-zoomed' : ''}${imgPanning ? ' is-panning' : ''}`}
                  onDoubleClick={() => {
                    setImgZoom((prev) => {
                      const next = prev > 1 ? 1 : 2;
                      if (next <= 1) setImgPan({ x: 0, y: 0 });
                      return next;
                    });
                  }}
                  onPointerDown={(e) => {
                    if (imgZoom <= 1 || e.button !== 0) return;
                    e.preventDefault();
                    try {
                      e.currentTarget.setPointerCapture(e.pointerId);
                    } catch {
                      // ignore in synthetic test environments
                    }
                    panDragRef.current = {
                      pointerId: e.pointerId,
                      startX: e.clientX,
                      startY: e.clientY,
                      origX: imgPan.x,
                      origY: imgPan.y,
                    };
                    setImgPanning(true);
                  }}
                  onPointerMove={(e) => {
                    const drag = panDragRef.current;
                    if (!drag || drag.pointerId !== e.pointerId) return;
                    setImgPan({
                      x: drag.origX + (e.clientX - drag.startX),
                      y: drag.origY + (e.clientY - drag.startY),
                    });
                  }}
                  onPointerUp={(e) => {
                    if (panDragRef.current?.pointerId === e.pointerId) {
                      try {
                        if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                          e.currentTarget.releasePointerCapture(e.pointerId);
                        }
                      } catch {
                        // ignore
                      }
                      panDragRef.current = null;
                      setImgPanning(false);
                    }
                  }}
                  onPointerCancel={() => {
                    panDragRef.current = null;
                    setImgPanning(false);
                  }}
                >
                  {imgError ? (
                    <div className="exp-ql-fallback" role="alert">
                      <div className="exp-ql-fallback-icon" aria-hidden="true">
                        <FileImageIcon className="ic24" />
                      </div>
                      <div className="exp-ql-fallback-title">Не удалось загрузить изображение</div>
                      <button
                        type="button"
                        className="exp-btn-subtle is-active"
                        disabled={isClosing}
                        onClick={() => {
                          if (!isClosing) onOpenEntry(entry);
                        }}
                      >
                        <ExternalWindowIcon className="ic14" />
                        <span>Открыть</span>
                      </button>
                    </div>
                  ) : (
                    <img
                      src={matchedSession.url}
                      alt={effectiveName}
                      draggable={false}
                      className="exp-ql-img"
                      style={{
                        transform: `translate3d(${imgPan.x}px, ${imgPan.y}px, 0) scale(${imgZoom})`,
                      }}
                      onLoad={(e) => {
                        const im = e.currentTarget;
                        if (im.naturalWidth > 0 && im.naturalHeight > 0) {
                          setImgNatural({ w: im.naturalWidth, h: im.naturalHeight });
                        }
                      }}
                      onError={() => setImgError(true)}
                    />
                  )}
                </div>

                <div className="exp-ql-bottom-bar" data-ql-img-controls="true">
                  <span className="exp-ql-meta-mono exp-mono">
                    {imgNatural
                      ? `${imgNatural.w} × ${imgNatural.h} px · ${formatFileSize(effectiveSize, false)}`
                      : `${(effectiveExt || 'IMG').toUpperCase()} · ${formatFileSize(effectiveSize, false)}`}
                  </span>

                  <div className="exp-ql-ctrl-group">
                    <button
                      type="button"
                      className="exp-ql-pill-btn"
                      title="Уменьшить (-)"
                      aria-label="Уменьшить масштаб"
                      disabled={isClosing || imgZoom <= QUICKLOOK_ZOOM_MIN}
                      onClick={() =>
                        setImgZoom((z) => {
                          const next = stepQuickLookZoom(z, -1);
                          if (next <= 1) setImgPan({ x: 0, y: 0 });
                          return next;
                        })
                      }
                    >
                      −
                    </button>
                    <button
                      type="button"
                      className="exp-ql-pill-btn exp-mono"
                      title="100% (0)"
                      data-ql-zoom-readout="true"
                      disabled={isClosing}
                      onClick={() => {
                        setImgZoom(1);
                        setImgPan({ x: 0, y: 0 });
                      }}
                    >
                      {Math.round(clampQuickLookZoom(imgZoom) * 100)}%
                    </button>
                    <button
                      type="button"
                      className="exp-ql-pill-btn"
                      title="Увеличить (+)"
                      aria-label="Увеличить масштаб"
                      disabled={isClosing || imgZoom >= QUICKLOOK_ZOOM_MAX}
                      onClick={() => setImgZoom((z) => stepQuickLookZoom(z, 1))}
                    >
                      +
                    </button>
                  </div>
                </div>
              </div>
            ) : (effectiveKind === 'video' || effectiveKind === 'audio') && matchedSession?.url ? (
              <QuickLookMediaStage
                key={`${effectiveKind}:${matchedSession.url}`}
                kind={effectiveKind}
                url={matchedSession.url}
                name={effectiveName}
                extension={effectiveExt}
                sizeBytes={effectiveSize}
                mediaRef={mediaRef}
                playing={mediaPlaying}
                muted={mediaMuted}
                volume={mediaVolume}
                currentTime={mediaTime}
                duration={mediaDuration}
                mediaError={mediaError}
                onTogglePlay={handleToggleMediaPlay}
                onToggleMute={handleToggleMediaMute}
                onVolumeChange={handleMediaVolumeChange}
                onSeek={handleMediaSeek}
                onLoadedMetadata={(dur) => setMediaDuration(dur)}
                onTimeUpdate={(t) => setMediaTime(t)}
                onPlayStateChange={(p) => setMediaPlaying(p)}
                onMediaError={() => setMediaError(true)}
                onOpenExternal={() => onOpenEntry(entry)}
              />
            ) : effectiveKind === 'pdf' && matchedSession?.url ? (
              <QuickLookPdfStage
                url={matchedSession.url}
                name={effectiveName}
                sizeBytes={effectiveSize}
                zoom={pdfZoom}
                pageNum={pdfPage}
                onNumPagesChange={setPdfTotalPages}
                onPageChange={setPdfPage}
                onZoomChange={setPdfZoom}
                onOpenExternal={() => onOpenEntry(entry)}
              />
            ) : effectiveKind === 'text' && matchedSession ? (
              <QuickLookCodeStage
                path={entry.path}
                rawText={matchedSession.textContent ?? ''}
                lines={codeLines}
                language={matchedSession.language ?? null}
                extension={effectiveExt}
                languageLabel={getQuickLookLanguageLabel(matchedSession.language, effectiveExt)}
                textTruncated={matchedSession.textTruncated}
                textBytesRead={matchedSession.textBytesRead}
                sizeBytes={matchedSession.sizeBytes}
                copied={copiedCode}
                onCopy={handleCopyCodeContent}
                onOpenExternalUrl={onOpenExternalUrl}
              />
            ) : (
              /* Category 5: Folder & Binary Summary Card (reusing Story 2.2 SHA-256 & Folder Size) */
              <div className="exp-ql-summary-wrap" data-ql-stage={effectiveKind}>
                <div className="exp-ql-summary-hero">
                  <div
                    className={`exp-ql-summary-glyph${effectiveIsDir ? ' is-folder' : ''}${effectiveIsDir && folderTagColor ? ' has-tag-color' : ''}`}
                    style={
                      effectiveIsDir && folderTagColor
                        ? ({ '--folder-tag-color': folderTagColor } as React.CSSProperties)
                        : undefined
                    }
                    aria-hidden="true"
                  >
                    {renderFileCategoryIcon(effectiveCategory, effectiveIsDir, 'ic24', effectiveExt || effectiveName)}
                  </div>
                  <div className="exp-ql-summary-id">
                    <div className="exp-ql-summary-name">{effectiveName}</div>
                    <div className="exp-ql-summary-type">
                      {getEntryTypeLabel({
                        isDir: effectiveIsDir,
                        category: effectiveCategory,
                        extension: effectiveExt,
                      })}
                    </div>
                  </div>
                </div>

                <div className="exp-ql-summary-kv">
                  {!effectiveIsDir ? (
                    <div className="exp-kv-row">
                      <span className="exp-kv-k">Размер</span>
                      <span className="exp-kv-v exp-mono">
                        {formatFileSize(effectiveSize, false)}
                      </span>
                    </div>
                  ) : (
                    <>
                      {matchedSession?.directChildCount !== null &&
                        matchedSession?.directChildCount !== undefined && (
                          <div className="exp-kv-row">
                            <span className="exp-kv-k">Содержимое</span>
                            <span className="exp-kv-v exp-mono">
                              {formatItemCountRu(matchedSession.directChildCount)}
                            </span>
                          </div>
                        )}
                      {!effectiveIsVirtual && (
                        <div className="exp-kv-row is-interactive">
                          <span className="exp-kv-k">Размер папки</span>
                          <span className="exp-kv-v exp-mono">
                            {folderSizeComputing ? (
                              <span className="exp-insp-inline-ctrl">
                                <span>Подсчёт…</span>
                                <button
                                  type="button"
                                  className="exp-inline-link"
                                  disabled={isClosing}
                                  onClick={() => {
                                    if (!isClosing) onCancelFolderSize();
                                  }}
                                >
                                  Отмена
                                </button>
                              </span>
                            ) : resolvedFolderSize && !resolvedFolderSize.error ? (
                              <span>{formatFolderSizeLabel(resolvedFolderSize)}</span>
                            ) : (
                              <button
                                type="button"
                                className="exp-inline-link"
                                disabled={isClosing}
                                onClick={() => {
                                  if (!isClosing) onComputeFolderSize(entry.path);
                                }}
                              >
                                Подсчитать
                              </button>
                            )}
                          </span>
                        </div>
                      )}
                    </>
                  )}

                  {effectiveModified > 0 && (
                    <div className="exp-kv-row">
                      <span className="exp-kv-k">Изменён</span>
                      <span className="exp-kv-v exp-mono">{formatFileDate(effectiveModified)}</span>
                    </div>
                  )}

                  {effectiveCreated > 0 && (
                    <div className="exp-kv-row">
                      <span className="exp-kv-k">Создан</span>
                      <span className="exp-kv-v exp-mono">{formatFileDate(effectiveCreated)}</span>
                    </div>
                  )}

                  {attrFlags.length > 0 && (
                    <div className="exp-kv-row">
                      <span className="exp-kv-k">Атрибуты</span>
                      <span className="exp-kv-v">{attrFlags.join(', ')}</span>
                    </div>
                  )}

                  <div className="exp-kv-row is-path-row">
                    <span className="exp-kv-k">Путь</span>
                    <div className="exp-kv-path-wrap">
                      <span className="exp-kv-v exp-kv-path exp-mono" title={entry.path}>
                        {entry.path}
                      </span>
                      <button
                        type="button"
                        className="exp-mini-icon-btn"
                        title="Копировать путь"
                        aria-label="Копировать путь"
                        disabled={isClosing}
                        onClick={() => {
                          if (!isClosing) onCopyText(entry.path, 'путь');
                        }}
                      >
                        <CopyIcon className="ic12" />
                      </button>
                    </div>
                  </div>
                </div>

                {/* Reused Story 2.2 On-Demand SHA-256 Card (Files Only, Never Virtual) */}
                {!effectiveIsDir && !effectiveIsVirtual && (
                  <div
                    className="exp-insp-sha-card exp-ql-sha-card"
                    data-ql-sha-state={
                      sha256Computing ? 'computing' : resolvedSha ? 'ready' : 'idle'
                    }
                  >
                    <div className="exp-insp-sha-head">
                      <span className="exp-kv-k">SHA-256</span>
                      <div className="exp-insp-sha-head-right">
                        {resolvedSha?.cached && !sha256Computing && (
                          <span className="exp-insp-pill">Кэш</span>
                        )}
                        {sha256Computing ? (
                          <button
                            type="button"
                            className="exp-inline-link"
                            disabled={isClosing}
                            onClick={() => {
                              if (!isClosing) onCancelSha256();
                            }}
                          >
                            Отмена
                          </button>
                        ) : resolvedSha ? (
                          <button
                            type="button"
                            className="exp-inline-link"
                            disabled={isClosing}
                            onClick={() => {
                              if (!isClosing) onCopyText(resolvedSha.hash, 'SHA-256');
                            }}
                          >
                            Копировать
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="exp-inline-link is-accent"
                            disabled={isClosing}
                            onClick={() => {
                              if (!isClosing) onComputeSha256(entry.path);
                            }}
                          >
                            Вычислить
                          </button>
                        )}
                      </div>
                    </div>

                    {sha256Computing ? (
                      <div className="exp-insp-sha-status">Вычисление контрольной суммы…</div>
                    ) : sha256Error ? (
                      <div className="exp-insp-inline-err">{sha256Error}</div>
                    ) : resolvedSha ? (
                      <div className="exp-insp-sha-value exp-mono" title={resolvedSha.hash}>
                        {resolvedSha.hash}
                      </div>
                    ) : (
                      <div className="exp-insp-sha-status">По запросу</div>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>

        <button
          type="button"
          className="exp-ql-nav-btn is-next"
          aria-label="Следующий объект"
          title="Следующий объект (→)"
          disabled={!position.canStep || isClosing}
          onClick={() => {
            if (!isClosing) onNext();
          }}
        >
          <ChevronRightIcon className="ic18" />
        </button>
      </div>
    </div>
  );
};
