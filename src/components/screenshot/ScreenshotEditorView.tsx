import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import '../../styles/screenshot-editor.css';
import {
  consumePendingHandoff,
  ipc,
  isTauri,
  onEvent,
  toggleStart,
  useStartSurfaceState,
  type PendingHandoff,
  type TestBarConfig,
  type WindowVisibilityEvent,
} from '../../lib/ipc';
import {
  closeScreenshotEditor,
  DEFAULT_HOTKEY_BINDING,
  getScreenshotPixels,
  getScreenshotStatus,
  openSettingsSection,
  screenshotCapture,
  screenshotEditorReady,
  screenshotExport,
  screenshotHistoryAction,
  screenshotHistoryList,
  screenshotOcr,
  setScreenshotSettings,
  type HistoryItem,
  type ScreenshotExportAction,
} from '../../lib/toolsIpc';
import { shouldApplyWindowVisibility } from '../../lib/shellHostLogic';
import {
  formatHotkeyBinding,
  SCREENSHOT_HISTORY_LIMIT_MAX,
} from '../../lib/toolsSettingsLogic';
import {
  buildAnnotationSwatches,
  canRedoHistory,
  canUndoHistory,
  commitAnnotationHistory,
  createAnnotationHistory,
  createTextShape,
  DEFAULT_ACCENT_HEX,
  normalizeHexColor,
  redoAnnotationHistory,
  renderAnnotations,
  replaceAnnotationPresent,
  restyleShape,
  STROKE_WIDTH_STEPS,
  undoAnnotationHistory,
  type AnnotationHistory,
  type AnnotationShape,
  type AnnotationTool,
  type StrokeWidthStep,
} from '../../lib/annotationModel';
import {
  computeBeautifyLayout,
  DEFAULT_BEAUTIFY_STATE,
  extractCanvasRgba,
  normalizeBeautifyPrefs,
  renderBeautifiedCanvas,
  type BeautifyState,
} from '../../lib/beautifyLogic';
import {
  computeFitZoom,
  createSyntheticDarkCanvasFixture,
  extractBaseFileName,
  extractSessionIdFromEvent,
  formatHistoryDimensions,
  formatZoomPercent,
  pixelsToOffscreenCanvas,
  resolveEditorShortcut,
  stepZoomByButton,
  type ScreenshotEditorTab,
} from '../../lib/screenshotLogic';
import { ShellHostFrame } from '../ShellHostFrame';
import { SettingsGearIcon } from '../Icons';
import { EditorCanvas, type InlineTextDraft } from './EditorCanvas';
import {
  EditorToolbar,
  type ActiveToolbarPopover,
  type BusyEditorAction,
} from './EditorToolbar';
import { GalleryView, type GalleryToastPayload } from './GalleryView';

interface LoadedSession {
  sessionId: string;
  sourceCanvas: HTMLCanvasElement;
  width: number;
  height: number;
}

interface EditorToastState extends GalleryToastPayload {
  id: number;
}

function readDocumentThemeColors(): { accentHex: string; baseCanvasHex: string } {
  if (typeof document === 'undefined' || typeof getComputedStyle !== 'function') {
    return { accentHex: DEFAULT_ACCENT_HEX, baseCanvasHex: '#0e0e11' };
  }
  const style = getComputedStyle(document.documentElement);
  const accentHex = normalizeHexColor(style.getPropertyValue('--accent')) ?? DEFAULT_ACCENT_HEX;
  const baseCanvasHex = normalizeHexColor(style.getPropertyValue('--bg-canvas')) ?? '#0e0e11';
  return { accentHex, baseCanvasHex };
}

function resolveInitialMockParams(): { initialTab: ScreenshotEditorTab; startEmpty: boolean } {
  if (typeof window === 'undefined') {
    return { initialTab: 'editor', startEmpty: false };
  }
  const params = new URLSearchParams(window.location.search);
  const tab = params.get('tab') === 'gallery' ? 'gallery' : 'editor';
  const startEmpty = params.get('empty') === '1';
  return { initialTab: tab, startEmpty };
}

function formatEditorError(err: unknown, fallback: string): string {
  if (typeof err === 'string' && err.trim()) return err.trim();
  if (err instanceof Error && err.message.trim()) return err.message.trim();
  return fallback;
}

function isInteractiveKeyboardTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return Boolean(target.closest('button, a, input, textarea, select, [role="button"]'));
}

/**
 * Complete Obsidian Layered Glass Screenshot Editor & Gallery (`?view=screenshot_editor`, D6/D7/D10).
 *
 * Uses zero-base64 raw PBSH binary pixel transfer, full 11-tool vector canvas with localized offscreen blur,
 * live WYSIWYG Beautify backdrop, OCR, link upload, and virtualized Gallery with UnifiedContextMenu.
 */
export const ScreenshotEditorView: React.FC = () => {
  const mockParams = useMemo(resolveInitialMockParams, []);
  const [activeTab, setActiveTab] = useState<ScreenshotEditorTab>(mockParams.initialTab);
  const [session, setSession] = useState<LoadedSession | null>(null);
  const [history, setHistory] = useState<AnnotationHistory>(() => createAnnotationHistory());
  const [selectedIndex, setSelectedIndex] = useState<number | null>(null);
  const [tool, setTool] = useState<AnnotationTool>('select');

  const [themeColors, setThemeColors] = useState(readDocumentThemeColors);
  const [color, setColor] = useState<string>(() => readDocumentThemeColors().accentHex);
  const [usingAccentSwatch, setUsingAccentSwatch] = useState(true);
  const [strokeStep, setStrokeStep] = useState<StrokeWidthStep>(1);
  const [fill, setFill] = useState(false);

  const [beautify, setBeautify] = useState<BeautifyState>(DEFAULT_BEAUTIFY_STATE);
  const [openPopover, setOpenPopover] = useState<ActiveToolbarPopover>('none');
  const [busyAction, setBusyAction] = useState<BusyEditorAction>(null);
  const [toast, setToast] = useState<EditorToastState | null>(null);

  const [zoom, setZoom] = useState<number>(1);
  const [pan, setPan] = useState<{ panX: number; panY: number }>({ panX: 0, panY: 0 });
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>({
    width: 960,
    height: 600,
  });
  const [textDraft, setTextDraft] = useState<InlineTextDraft | null>(null);

  const [galleryCount, setGalleryCount] = useState<number>(0);
  const [galleryRefreshSignal, setGalleryRefreshSignal] = useState<number>(0);
  const [confirmClearOpen, setConfirmClearOpen] = useState<boolean>(false);
  const [hotkeyHint, setHotkeyHint] = useState<string>(() =>
    formatHotkeyBinding(DEFAULT_HOTKEY_BINDING),
  );

  const toastTimerRef = useRef<number | null>(null);
  const toastIdRef = useRef<number>(0);
  const loadGenRef = useRef<number>(0);
  const mountedRef = useRef(true);
  const workspaceRef = useRef<HTMLDivElement | null>(null);
  const beautifyRef = useRef(beautify);
  beautifyRef.current = beautify;
  const viewportSizeRef = useRef(viewportSize);
  viewportSizeRef.current = viewportSize;
  const readyRafRef = useRef<{ raf1: number | null; raf2: number | null }>({
    raf1: null,
    raf2: null,
  });
  const settingsGearActiveOnDownRef = useRef(false);

  const startSurface = useStartSurfaceState();
  const settingsGearActive =
    startSurface.open &&
    startSurface.mode === 'settings' &&
    (!startSurface.settingsSection || startSurface.settingsSection === 'tools/screenshots');

  const strokeWidth = STROKE_WIDTH_STEPS[strokeStep];

  const cancelReadyAck = useCallback(() => {
    if (typeof window === 'undefined') return;
    if (readyRafRef.current.raf1 !== null) {
      window.cancelAnimationFrame(readyRafRef.current.raf1);
      readyRafRef.current.raf1 = null;
    }
    if (readyRafRef.current.raf2 !== null) {
      window.cancelAnimationFrame(readyRafRef.current.raf2);
      readyRafRef.current.raf2 = null;
    }
  }, []);

  const scheduleEditorReadyAck = useCallback(
    (sessionId?: string | null) => {
      if (!isTauri() || typeof window === 'undefined') return;
      cancelReadyAck();
      readyRafRef.current.raf1 = window.requestAnimationFrame(() => {
        readyRafRef.current.raf1 = null;
        readyRafRef.current.raf2 = window.requestAnimationFrame(() => {
          readyRafRef.current.raf2 = null;
          if (!mountedRef.current) return;
          void screenshotEditorReady(sessionId ?? null).catch(() => {});
        });
      });
    },
    [cancelReadyAck],
  );

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      cancelReadyAck();
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, [cancelReadyAck]);

  const showToast = useCallback((payload: GalleryToastPayload) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = null;
    }
    toastIdRef.current += 1;
    setToast({ ...payload, id: toastIdRef.current });
    if (!payload.sticky) {
      const duration = payload.tone === 'error' ? 4200 : 2400;
      toastTimerRef.current = window.setTimeout(() => {
        if (mountedRef.current) setToast(null);
      }, duration);
    }
  }, []);

  const clearToast = useCallback(() => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = null;
    }
    setToast(null);
  }, []);

  // Track live theme.json accent/canvas changes so Swatch 0 & Beautify Preset 0 stay live
  useEffect(() => {
    const syncTheme = () => {
      const next = readDocumentThemeColors();
      setThemeColors((prev) =>
        prev.accentHex === next.accentHex && prev.baseCanvasHex === next.baseCanvasHex
          ? prev
          : next,
      );
    };
    syncTheme();

    const observer =
      typeof MutationObserver !== 'undefined'
        ? new MutationObserver(syncTheme)
        : null;
    observer?.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['style', 'data-theme'],
    });

    let unlisten: (() => void) | null = null;
    void onEvent('theme-updated', () => {
      window.requestAnimationFrame(syncTheme);
    }).then((fn) => {
      if (mountedRef.current) unlisten = fn;
      else fn();
    });

    return () => {
      observer?.disconnect();
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (usingAccentSwatch) {
      setColor(themeColors.accentHex);
    }
  }, [usingAccentSwatch, themeColors.accentHex]);

  const refreshGalleryCount = useCallback(async () => {
    try {
      const st = await getScreenshotStatus();
      if (mountedRef.current && typeof st.historyCount === 'number') {
        setGalleryCount(st.historyCount);
        return;
      }
    } catch {
      // Fall back to bounded history list count
    }
    try {
      const list = await screenshotHistoryList(0, SCREENSHOT_HISTORY_LIMIT_MAX);
      if (mountedRef.current) setGalleryCount(list.length);
    } catch {
      // Ignore transient error
    }
  }, []);

  // Load persisted beautify preferences, live hotkey hint & initial gallery count
  useEffect(() => {
    const applyConfig = (cfg: TestBarConfig | null | undefined) => {
      if (!cfg?.screenshots) return;
      if (cfg.screenshots.beautify) {
        const prefs = normalizeBeautifyPrefs(cfg.screenshots.beautify);
        setBeautify((prev) => ({
          ...prev,
          ...prefs,
        }));
      }
      if (cfg.screenshots.hotkey) {
        setHotkeyHint(formatHotkeyBinding(cfg.screenshots.hotkey));
      }
    };

    if (isTauri()) {
      void ipc<TestBarConfig>('get_config')
        .then(applyConfig)
        .catch(() => {});
    }
    void refreshGalleryCount();

    let unlistenCfg: (() => void) | null = null;
    void onEvent<TestBarConfig>('config-updated', applyConfig).then((fn) => {
      if (mountedRef.current) unlistenCfg = fn;
      else fn();
    });
    return () => {
      unlistenCfg?.();
    };
  }, [refreshGalleryCount]);

  const estimateStageViewport = useCallback((): { width: number; height: number } => {
    const ws = workspaceRef.current;
    if (ws) {
      const stageEl = ws.querySelector<HTMLElement>('.se-stage');
      const stageRect = stageEl?.getBoundingClientRect();
      if (stageRect && stageRect.width >= 64 && stageRect.height >= 64) {
        return {
          width: Math.round(stageRect.width),
          height: Math.round(stageRect.height),
        };
      }
      const wsRect = ws.getBoundingClientRect();
      if (wsRect.width >= 64 && wsRect.height >= 64) {
        const toolbarH =
          ws.querySelector<HTMLElement>('.se-toolbar')?.getBoundingClientRect().height || 46;
        const statusH =
          ws.querySelector<HTMLElement>('.se-statusbar')?.getBoundingClientRect().height || 32;
        return {
          width: Math.max(64, Math.round(wsRect.width)),
          height: Math.max(64, Math.round(wsRect.height - toolbarH - statusH)),
        };
      }
    }
    if (typeof window !== 'undefined' && window.innerWidth > 0 && window.innerHeight > 0) {
      // ShellHostFrame header (~40px) + toolbar (~46px) + statusbar (~32px)
      return {
        width: Math.max(64, Math.round(window.innerWidth)),
        height: Math.max(64, Math.round(window.innerHeight - 118)),
      };
    }
    return viewportSizeRef.current;
  }, []);

  // Load raw PBSH pixels for a screenshot session
  const loadSession = useCallback(
    async (sessionId: string, syntheticSize?: { width: number; height: number }) => {
      const gen = ++loadGenRef.current;
      cancelReadyAck();
      // Clear any previous screenshot immediately so reopening never flashes a stale frame
      setSession(null);
      setOpenPopover('none');
      setSelectedIndex(null);
      setTextDraft(null);
      setHistory(createAnnotationHistory());
      setTool('select');
      setActiveTab('editor');
      setPan({ panX: 0, panY: 0 });

      try {
        const pixels = isTauri()
          ? await getScreenshotPixels(sessionId)
          : createSyntheticDarkCanvasFixture(
              syntheticSize?.width ?? 960,
              syntheticSize?.height ?? 580,
            );
        if (!mountedRef.current || loadGenRef.current !== gen) return;
        const sourceCanvas = pixelsToOffscreenCanvas(pixels);
        const stageViewport = estimateStageViewport();
        const outLayout = computeBeautifyLayout({
          contentWidth: pixels.width,
          contentHeight: pixels.height,
          state: beautifyRef.current,
          scale: 1,
        });
        const initialFit = computeFitZoom(
          outLayout.outWidth,
          outLayout.outHeight,
          stageViewport.width,
          stageViewport.height,
          36,
        );
        setViewportSize(stageViewport);
        setZoom(initialFit);
        setPan({ panX: 0, panY: 0 });
        setSession({
          sessionId,
          sourceCanvas,
          width: pixels.width,
          height: pixels.height,
        });
        void refreshGalleryCount();
      } catch (err) {
        if (!mountedRef.current || loadGenRef.current !== gen) return;
        setSession(null);
        showToast({
          message: formatEditorError(err, 'Не удалось загрузить кадр снимка'),
          tone: 'error',
        });
        scheduleEditorReadyAck(sessionId);
      }
    },
    [cancelReadyAck, estimateStageViewport, refreshGalleryCount, scheduleEditorReadyAck, showToast],
  );

  // Commit-ack to Rust after the fitted canvas has painted + 2x rAF so HWND reveals crisp & sized
  useEffect(() => {
    if (!session) return;
    scheduleEditorReadyAck(session.sessionId);
  }, [session, scheduleEditorReadyAck]);

  // Clear session & transient UI immediately when the editor window hides so reopen never flashes stale pixels
  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    void onEvent<WindowVisibilityEvent>('window-visibility', (payload) => {
      if (!active || !shouldApplyWindowVisibility('screenshot_editor', payload)) return;
      if (!payload.visible) {
        loadGenRef.current += 1;
        cancelReadyAck();
        setSession(null);
        setOpenPopover('none');
        setSelectedIndex(null);
        setTextDraft(null);
        setConfirmClearOpen(false);
        setHistory(createAnnotationHistory());
        setTool('select');
        setPan({ panX: 0, panY: 0 });
        clearToast();
      }
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [cancelReadyAck, clearToast]);

  // Register screenshot-open / screenshot-open-gallery listeners BEFORE consuming AD-15 PendingHandoff
  useEffect(() => {
    let active = true;
    let unlisteners: Array<() => void> = [];

    const handleHandoff = (handoff: PendingHandoff | null | undefined) => {
      if (!active || !handoff) return;
      if (handoff.kind === 'open_screenshot' && handoff.sessionId) {
        void loadSession(handoff.sessionId);
      } else if (handoff.kind === 'open_screenshots_gallery') {
        setActiveTab('gallery');
        setGalleryRefreshSignal((n) => n + 1);
        scheduleEditorReadyAck(null);
      }
    };

    const init = async () => {
      const fns = await Promise.all([
        onEvent<unknown>('screenshot-open', (payload) => {
          const sid = extractSessionIdFromEvent(payload);
          if (sid && active) {
            void loadSession(sid);
          }
        }),
        onEvent<unknown>('screenshot-open-gallery', () => {
          if (!active) return;
          setActiveTab('gallery');
          setGalleryRefreshSignal((n) => n + 1);
          scheduleEditorReadyAck(null);
        }),
      ]);

      if (!active) {
        fns.forEach((fn) => fn());
        return;
      }
      unlisteners = fns;

      if (isTauri()) {
        try {
          const handoff = await consumePendingHandoff('screenshot_editor');
          handleHandoff(handoff);
        } catch {
          // Ignore transient IPC error
        }
      } else if (!mockParams.startEmpty) {
        void loadSession('mock-session-1');
      }
    };

    void init();

    return () => {
      active = false;
      unlisteners.forEach((fn) => fn());
      unlisteners = [];
    };
  }, [loadSession, mockParams.startEmpty, scheduleEditorReadyAck]);

  // Shape mutation helpers
  const commitShapes = useCallback(
    (nextShapes: AnnotationShape[], snapshotBefore?: readonly AnnotationShape[]) => {
      setHistory((prev) => {
        const base = snapshotBefore
          ? { ...prev, present: [...snapshotBefore] }
          : prev;
        return commitAnnotationHistory(base, nextShapes);
      });
    },
    [],
  );

  const replaceShapes = useCallback((nextShapes: AnnotationShape[]) => {
    setHistory((prev) => replaceAnnotationPresent(prev, nextShapes));
  }, []);

  const commitActiveText = useCallback((): AnnotationShape[] => {
    if (!textDraft) return history.present;
    const trimmed = textDraft.value.replace(/\s+$/, '');
    let nextShapes = history.present;

    if (textDraft.editingShapeId) {
      if (trimmed) {
        nextShapes = history.present.map((s) =>
          s.id === textDraft.editingShapeId && s.kind === 'text'
            ? { ...s, text: trimmed, color: textDraft.color, fontSize: textDraft.fontSize }
            : s,
        );
      } else {
        nextShapes = history.present.filter((s) => s.id !== textDraft.editingShapeId);
      }
      commitShapes(nextShapes);
    } else if (trimmed) {
      const created = createTextShape({
        x: textDraft.x,
        y: textDraft.y,
        text: trimmed,
        color: textDraft.color,
        fontSize: textDraft.fontSize,
      });
      nextShapes = [...history.present, created];
      commitShapes(nextShapes);
    }

    setTextDraft(null);
    return nextShapes;
  }, [textDraft, history.present, commitShapes]);

  const handleSelectTool = useCallback(
    (nextTool: AnnotationTool) => {
      if (textDraft) commitActiveText();
      setTool(nextTool);
      setOpenPopover('none');
      if (nextTool !== 'select') {
        setSelectedIndex(null);
      }
    },
    [textDraft, commitActiveText],
  );

  const handleSelectColor = useCallback(
    (nextColor: string) => {
      const swatches = buildAnnotationSwatches(themeColors.accentHex);
      setUsingAccentSwatch(nextColor.toLowerCase() === swatches[0].toLowerCase());
      setColor(nextColor);
      setTextDraft((prev) => (prev ? { ...prev, color: nextColor } : null));
      if (selectedIndex !== null && history.present[selectedIndex]) {
        const nextShapes = history.present.map((s, idx) =>
          idx === selectedIndex ? restyleShape(s, { color: nextColor }) : s,
        );
        commitShapes(nextShapes);
      }
    },
    [themeColors.accentHex, selectedIndex, history.present, commitShapes],
  );

  const handleSelectStrokeStep = useCallback(
    (nextStep: StrokeWidthStep) => {
      setStrokeStep(nextStep);
      const nextWidth = STROKE_WIDTH_STEPS[nextStep];
      if (selectedIndex !== null && history.present[selectedIndex]) {
        const nextShapes = history.present.map((s, idx) =>
          idx === selectedIndex ? restyleShape(s, { strokeWidth: nextWidth }) : s,
        );
        commitShapes(nextShapes);
      }
    },
    [selectedIndex, history.present, commitShapes],
  );

  const handleCycleStrokeWidth = useCallback(
    (delta: 1 | -1) => {
      const clamped = Math.max(0, Math.min(2, strokeStep + delta)) as StrokeWidthStep;
      if (clamped !== strokeStep) {
        handleSelectStrokeStep(clamped);
      }
    },
    [strokeStep, handleSelectStrokeStep],
  );

  const handleSelectFill = useCallback(
    (nextFill: boolean) => {
      setFill(nextFill);
      if (selectedIndex !== null && history.present[selectedIndex]) {
        const nextShapes = history.present.map((s, idx) =>
          idx === selectedIndex ? restyleShape(s, { fill: nextFill }) : s,
        );
        commitShapes(nextShapes);
      }
    },
    [selectedIndex, history.present, commitShapes],
  );

  const handleBeautifyChange = useCallback((patch: Partial<BeautifyState>) => {
    setBeautify((prev) => {
      const next: BeautifyState = { ...prev, ...patch };
      const prefs = normalizeBeautifyPrefs({
        preset: next.preset,
        padding: next.padding,
        rounded: next.rounded,
        shadow: next.shadow,
      });
      void setScreenshotSettings({ beautify: prefs }).catch(() => {});
      return { ...next, ...prefs };
    });
  }, []);

  const handleUndo = useCallback(() => {
    if (textDraft) commitActiveText();
    setSelectedIndex(null);
    setHistory((prev) => undoAnnotationHistory(prev));
  }, [textDraft, commitActiveText]);

  const handleRedo = useCallback(() => {
    if (textDraft) commitActiveText();
    setSelectedIndex(null);
    setHistory((prev) => redoAnnotationHistory(prev));
  }, [textDraft, commitActiveText]);

  const handleDeleteSelected = useCallback(() => {
    if (selectedIndex === null || !history.present[selectedIndex]) return;
    const next = history.present.filter((_, idx) => idx !== selectedIndex);
    setSelectedIndex(null);
    commitShapes(next);
  }, [selectedIndex, history.present, commitShapes]);

  // Flatten source + committed annotations (excluding selection chrome) + Beautify to raw RGBA
  const flattenForExport = useCallback(
    (shapesToRender: readonly AnnotationShape[]) => {
      if (!session) throw new Error('Нет открытого снимка');
      let inkCanvas: HTMLCanvasElement | null = null;
      if (shapesToRender.length > 0) {
        inkCanvas = document.createElement('canvas');
        inkCanvas.width = session.width;
        inkCanvas.height = session.height;
        const inkCtx = inkCanvas.getContext('2d');
        if (inkCtx) {
          renderAnnotations(
            inkCtx,
            shapesToRender,
            null,
            session.sourceCanvas,
            session.width,
            session.height,
          );
        }
      }
      const composite = renderBeautifiedCanvas({
        source: session.sourceCanvas,
        sourceWidth: session.width,
        sourceHeight: session.height,
        annotationsCanvas: inkCanvas,
        state: beautify,
        scale: 1,
        accentHex: themeColors.accentHex,
        baseCanvasHex: themeColors.baseCanvasHex,
      });
      return extractCanvasRgba(composite);
    },
    [session, beautify, themeColors.accentHex, themeColors.baseCanvasHex],
  );

  const handleExport = useCallback(
    async (action: ScreenshotExportAction) => {
      if (!session || busyAction !== null) return;
      const latestShapes = commitActiveText();
      setOpenPopover('none');
      setBusyAction(action === 'copy_close' ? 'copy' : action);

      if (action === 'upload') {
        showToast({ message: 'Загрузка ссылки…', sticky: true, tone: 'neutral' });
      }

      try {
        const { width, height, rgba } = flattenForExport(latestShapes);
        const result = await screenshotExport({
          sessionId: session.sessionId,
          action,
          width,
          height,
          rgba,
        });
        if (!mountedRef.current) return;

        if (action === 'copy') {
          showToast({ message: 'Скопировано в буфер', tone: 'ok' });
          setGalleryRefreshSignal((n) => n + 1);
          void refreshGalleryCount();
        } else if (action === 'copy_close') {
          showToast({ message: 'Скопировано в буфер', tone: 'ok' });
          setGalleryRefreshSignal((n) => n + 1);
          void refreshGalleryCount();
          await closeScreenshotEditor().catch(() => {});
        } else if (action === 'save' || action === 'save_as') {
          if (result.path) {
            showToast({
              message: 'Сохранено',
              subtitle: extractBaseFileName(result.path),
              tone: 'ok',
            });
            setGalleryRefreshSignal((n) => n + 1);
            void refreshGalleryCount();
          } else {
            clearToast();
          }
        } else if (action === 'upload') {
          showToast({
            message: 'Ссылка скопирована',
            subtitle: result.url ?? undefined,
            tone: 'ok',
          });
          setGalleryRefreshSignal((n) => n + 1);
          void refreshGalleryCount();
        }
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = formatEditorError(err, '');
        if (/отменено/i.test(msg)) {
          clearToast();
        } else {
          showToast({ message: msg || 'Ошибка экспорта снимка', tone: 'error' });
        }
      } finally {
        if (mountedRef.current) setBusyAction(null);
      }
    },
    [
      session,
      busyAction,
      commitActiveText,
      flattenForExport,
      showToast,
      clearToast,
      refreshGalleryCount,
    ],
  );

  const handleOcr = useCallback(async () => {
    if (!session || busyAction !== null) return;
    setOpenPopover('none');
    setBusyAction('ocr');
    showToast({ message: 'Распознавание текста…', sticky: true, tone: 'neutral' });
    try {
      const recognized = (await screenshotOcr(session.sessionId)).trim();
      if (!mountedRef.current) return;
      if (!recognized) {
        showToast({ message: 'Текст на снимке не найден', tone: 'neutral' });
        return;
      }
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        void navigator.clipboard.writeText(recognized).catch(() => {});
      }
      const preview = recognized.replace(/\s+/g, ' ').slice(0, 48);
      showToast({
        message: 'Текст скопирован',
        subtitle: recognized.length > 48 ? `${preview}…` : preview,
        tone: 'ok',
      });
    } catch (err) {
      if (!mountedRef.current) return;
      showToast({
        message: formatEditorError(err, 'Не удалось распознать текст'),
        tone: 'error',
      });
    } finally {
      if (mountedRef.current) setBusyAction(null);
    }
  }, [session, busyAction, showToast]);

  const handleFitZoom = useCallback(() => {
    if (!session) return;
    const outLayout = computeBeautifyLayout({
      contentWidth: session.width,
      contentHeight: session.height,
      state: beautify,
      scale: 1,
    });
    setZoom(
      computeFitZoom(
        outLayout.outWidth,
        outLayout.outHeight,
        viewportSize.width,
        viewportSize.height,
        44,
      ),
    );
    setPan({ panX: 0, panY: 0 });
  }, [session, beautify, viewportSize.width, viewportSize.height]);

  const handleOpenGalleryItemInEditor = useCallback(
    (item: HistoryItem) => {
      if (isTauri()) {
        void screenshotHistoryAction(item.name, 'edit').catch((err) => {
          showToast({
            message: formatEditorError(err, 'Не удалось открыть снимок'),
            tone: 'error',
          });
        });
      } else {
        void loadSession(`history:${item.name}`, {
          width: item.width || 960,
          height: item.height || 580,
        });
      }
    },
    [loadSession, showToast],
  );

  // Global keyboard handler (ShellHostFrame Escape hiding is disabled via hideOnEscape={false})
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      // Let focused buttons/links/inputs activate cleanly on Enter instead of triggering copy_close
      if (
        e.key === 'Enter' &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        isInteractiveKeyboardTarget(e.target)
      ) {
        return;
      }
      const action = resolveEditorShortcut({
        key: e.key,
        code: e.code,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        shiftKey: e.shiftKey,
        altKey: e.altKey,
        activeTab,
        isTextEditing: Boolean(textDraft),
        hasSelection: selectedIndex !== null,
        hasOpenPopover: openPopover !== 'none',
        hasConfirmModal: confirmClearOpen,
        hasSession: Boolean(session),
      });
      if (!action) return;

      e.preventDefault();
      switch (action.type) {
        case 'close_modal':
          setConfirmClearOpen(false);
          break;
        case 'commit_text':
          commitActiveText();
          break;
        case 'close_popover':
          setOpenPopover('none');
          break;
        case 'deselect':
          setSelectedIndex(null);
          break;
        case 'close_editor':
          void closeScreenshotEditor().catch(() => {});
          break;
        case 'tool':
          handleSelectTool(action.tool);
          break;
        case 'undo':
          handleUndo();
          break;
        case 'redo':
          handleRedo();
          break;
        case 'delete_selected':
          handleDeleteSelected();
          break;
        case 'toggle_beautify':
          handleBeautifyChange({ enabled: !beautify.enabled });
          break;
        case 'export':
          void handleExport(action.action);
          break;
        case 'ocr':
          void handleOcr();
          break;
        case 'zoom_fit':
          handleFitZoom();
          break;
        case 'zoom_in':
          setZoom((z) => stepZoomByButton(z, 1));
          break;
        case 'zoom_out':
          setZoom((z) => stepZoomByButton(z, -1));
          break;
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    activeTab,
    textDraft,
    selectedIndex,
    openPopover,
    confirmClearOpen,
    session,
    beautify.enabled,
    commitActiveText,
    handleSelectTool,
    handleUndo,
    handleRedo,
    handleDeleteSelected,
    handleBeautifyChange,
    handleExport,
    handleOcr,
    handleFitZoom,
  ]);

  const outputLayout = useMemo(() => {
    if (!session) return null;
    return computeBeautifyLayout({
      contentWidth: session.width,
      contentHeight: session.height,
      state: beautify,
      scale: 1,
    });
  }, [session, beautify]);

  const headerExtras = (
    <>
      <div className="se-header-tabs" role="tablist" aria-label="Разделы скриншотов">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'editor'}
          data-testid="tab-editor"
          className={`se-header-tab${activeTab === 'editor' ? ' is-active' : ''}`}
          onClick={() => {
            setActiveTab('editor');
            setOpenPopover('none');
          }}
        >
          <span>Редактор</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'gallery'}
          data-testid="tab-gallery"
          className={`se-header-tab${activeTab === 'gallery' ? ' is-active' : ''}`}
          onClick={() => {
            if (textDraft) commitActiveText();
            setOpenPopover('none');
            setActiveTab('gallery');
            setGalleryRefreshSignal((n) => n + 1);
          }}
        >
          <span>Галерея</span>
          {galleryCount > 0 && <span className="se-header-tab-count">{galleryCount}</span>}
        </button>
      </div>

      <button
        type="button"
        className={`shell-win-btn${settingsGearActive ? ' is-active' : ''}`}
        aria-pressed={settingsGearActive}
        title="Настройки скриншотов"
        aria-label="Настройки скриншотов"
        data-testid="screenshot-settings-gear"
        onMouseDown={() => {
          settingsGearActiveOnDownRef.current = settingsGearActive;
        }}
        onMouseLeave={() => {
          settingsGearActiveOnDownRef.current = false;
        }}
        onClick={() => {
          const wasActive = settingsGearActiveOnDownRef.current;
          settingsGearActiveOnDownRef.current = false;
          if (wasActive || settingsGearActive) {
            void toggleStart(false).catch(() => {});
            return;
          }
          void openSettingsSection('tools/screenshots', true).catch(() => {});
        }}
      >
        <SettingsGearIcon className="ic14" />
      </button>
    </>
  );

  return (
    <ShellHostFrame
      label="screenshot_editor"
      title="Скриншоты"
      hotkeyHint={hotkeyHint}
      supportsAlwaysOnTop={false}
      hideOnEscape={false}
      headerExtras={headerExtras}
    >
      <div ref={workspaceRef} className="se-workspace" data-active-tab={activeTab}>
        {activeTab === 'editor' ? (
          <>
            <EditorToolbar
              tool={tool}
              color={color}
              strokeStep={strokeStep}
              fill={fill}
              beautify={beautify}
              accentHex={themeColors.accentHex}
              baseCanvasHex={themeColors.baseCanvasHex}
              canUndo={canUndoHistory(history)}
              canRedo={canRedoHistory(history)}
              hasSession={Boolean(session)}
              busyAction={busyAction}
              openPopover={openPopover}
              onSelectTool={handleSelectTool}
              onSelectColor={handleSelectColor}
              onSelectStrokeStep={handleSelectStrokeStep}
              onSelectFill={handleSelectFill}
              onBeautifyChange={handleBeautifyChange}
              onTogglePopover={setOpenPopover}
              onUndo={handleUndo}
              onRedo={handleRedo}
              onExport={(action) => void handleExport(action)}
              onOcr={() => void handleOcr()}
            />

            {session ? (
              <>
                <EditorCanvas
                  sessionId={session.sessionId}
                  sourceCanvas={session.sourceCanvas}
                  sourceWidth={session.width}
                  sourceHeight={session.height}
                  shapes={history.present}
                  selectedIndex={selectedIndex}
                  tool={tool}
                  color={color}
                  strokeWidth={strokeWidth}
                  fill={fill}
                  beautify={beautify}
                  accentHex={themeColors.accentHex}
                  baseCanvasHex={themeColors.baseCanvasHex}
                  zoom={zoom}
                  pan={pan}
                  textDraft={textDraft}
                  onZoomChange={setZoom}
                  onPanChange={setPan}
                  onSelectShape={setSelectedIndex}
                  onReplaceShapes={replaceShapes}
                  onCommitShapes={commitShapes}
                  onCycleStrokeWidth={handleCycleStrokeWidth}
                  onOpenTextDraft={setTextDraft}
                  onChangeTextDraft={(value) =>
                    setTextDraft((prev) => (prev ? { ...prev, value } : null))
                  }
                  onCommitTextDraft={commitActiveText}
                  onDismissPopovers={() => setOpenPopover('none')}
                  onViewportSizeChange={setViewportSize}
                />

                <div className="se-statusbar" data-testid="editor-statusbar">
                  <div className="se-status-meta">
                    <span>
                      {outputLayout
                        ? formatHistoryDimensions(outputLayout.outWidth, outputLayout.outHeight)
                        : formatHistoryDimensions(session.width, session.height)}
                    </span>
                    {history.present.length > 0 && (
                      <>
                        <span className="se-status-dot" aria-hidden="true" />
                        <span>Объектов: {history.present.length}</span>
                      </>
                    )}
                    {beautify.enabled && (
                      <>
                        <span className="se-status-dot" aria-hidden="true" />
                        <span>Оформление</span>
                      </>
                    )}
                  </div>

                  <div className="se-zoom-controls">
                    <button
                      type="button"
                      className="se-zoom-btn"
                      aria-label="Уменьшить масштаб"
                      onClick={() => setZoom((z) => stepZoomByButton(z, -1))}
                    >
                      −
                    </button>
                    <button
                      type="button"
                      className="se-zoom-btn"
                      aria-label="По размеру окна"
                      data-testid="zoom-reset-btn"
                      onClick={handleFitZoom}
                    >
                      {formatZoomPercent(zoom)}
                    </button>
                    <button
                      type="button"
                      className="se-zoom-btn"
                      aria-label="Увеличить масштаб"
                      onClick={() => setZoom((z) => stepZoomByButton(z, 1))}
                    >
                      +
                    </button>
                  </div>
                </div>
              </>
            ) : (
              <div className="se-empty" data-testid="editor-empty">
                <span className="se-empty-icon" aria-hidden="true">
                  <svg className="ic20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                    <rect x="3" y="5" width="14" height="11" rx="2.2" />
                    <path d="M7.4 5 8.5 3.4h3L12.6 5" />
                    <circle cx="10" cy="10.5" r="2.6" />
                  </svg>
                </span>
                <div className="se-empty-title">Нет открытого снимка</div>
                <div className="se-empty-actions">
                  <button
                    type="button"
                    className="se-btn is-primary"
                    onClick={() => void screenshotCapture('region').catch(() => {})}
                  >
                    Сделать снимок
                  </button>
                  <button
                    type="button"
                    className="se-btn"
                    onClick={() => {
                      setActiveTab('gallery');
                      setGalleryRefreshSignal((n) => n + 1);
                    }}
                  >
                    Открыть галерею
                  </button>
                </div>
              </div>
            )}
          </>
        ) : (
          <GalleryView
            refreshSignal={galleryRefreshSignal}
            confirmClearOpen={confirmClearOpen}
            onConfirmClearOpenChange={setConfirmClearOpen}
            onOpenInEditor={handleOpenGalleryItemInEditor}
            onNotify={showToast}
            onCountChange={setGalleryCount}
          />
        )}

        {toast && (
          <div
            key={toast.id}
            role="status"
            aria-live="polite"
            data-testid="editor-toast"
            className={`se-toast${toast.tone === 'ok' ? ' is-ok' : ''}${toast.tone === 'error' ? ' is-error' : ''}`}
          >
            {toast.sticky && <span className="se-spinner" aria-hidden="true" />}
            <span>{toast.message}</span>
            {toast.subtitle && <span className="se-toast-sub">{toast.subtitle}</span>}
          </div>
        )}
      </div>
    </ShellHostFrame>
  );
};
