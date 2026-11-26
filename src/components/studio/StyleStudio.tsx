import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import '../../styles/style-studio.css';
import {
  applyThemeProfileToDocument,
  CURATED_DARK_BASES,
  CURATED_KAPSULA_ACCENTS,
  DEFAULT_THEME_PROFILE,
  normalizeThemeProfile,
  type ThemeBackdropMode,
  type ThemeBasePreset,
  type ThemeDepthPreset,
  type ThemePatch,
  type ThemeProfile,
} from '../../lib/theme';
import {
  accentHexFromHue,
  accentHueFromHex,
  applyPatchToProfileClient,
  applyPresetClientFallback,
  BUILTIN_STYLE_PRESETS,
  cloneProfileForUndo,
  DENSITY_OPTIONS,
  getBasePresetLabel,
  GLASS_DEPTH_PRESETS,
  hasCustomBaseFineTune,
  MOTION_PRESET_OPTIONS,
  NATIVE_BACKDROP_OPTIONS,
  parseHexRgb,
  profileToFullPatch,
  RADIUS_PROFILE_OPTIONS,
  savePresetClientFallback,
  SEMANTIC_PALETTE_OPTIONS,
  validateAndParseThemeJsonClient,
  wcagContrastRatioHex,
} from '../../lib/studioLogic';
import {
  applyThemePreset,
  deleteThemePreset,
  exportThemeProfileDialog,
  importThemeProfileDialog,
  importThemeProfileJson,
  isTauri,
  renameThemePreset,
  resetThemeProfile,
  saveThemePreset,
  syncThemeProfile,
  updateThemeProfile,
} from '../../lib/ipc';
import { formatIpcError } from '../../lib/flyoutLogic';
import { detectPlatform, type AppPlatform } from '../../lib/platform';
import { useAnimatedPresence, useRetainedValue } from '../../lib/useAnimatedPresence';
import { ObsidianSlider } from '../ObsidianSlider';
import { SegmentedControl } from '../SegmentedControl';
import {
  CheckIcon,
  ChevronDownIcon,
  CloseWindowIcon,
  CopyIcon,
  DownloadIcon,
  RefreshIcon,
  TrashIcon,
  UploadIcon,
} from '../Icons';

export interface StyleStudioProps {
  themeProfile?: ThemeProfile | null;
  onThemeProfileChange?: (next: ThemeProfile) => void;
  mode?: 'embedded' | 'standalone';
  origin?: string | null;
  platform?: AppPlatform;
  onClose?: () => void;
}

interface StudioToastState {
  id: number;
  message: string;
  undoSnapshot?: ThemeProfile | null;
}

const SLIDER_IPC_DEBOUNCE_MS = 45;
const UNDO_TOAST_TTL_MS = 8000;
const INFO_TOAST_TTL_MS = 2800;

function mergePatch(base: ThemePatch | null, incoming: ThemePatch): ThemePatch {
  if (!base) return incoming;
  return {
    activePresetId:
      incoming.activePresetId !== undefined ? incoming.activePresetId : base.activePresetId,
    palette:
      base.palette || incoming.palette
        ? {
            ...(base.palette ?? {}),
            ...(incoming.palette ?? {}),
            baseFineTune:
              base.palette?.baseFineTune || incoming.palette?.baseFineTune
                ? {
                    ...(base.palette?.baseFineTune ?? {}),
                    ...(incoming.palette?.baseFineTune ?? {}),
                  }
                : undefined,
          }
        : undefined,
    glass: base.glass || incoming.glass ? { ...(base.glass ?? {}), ...(incoming.glass ?? {}) } : undefined,
    accent:
      base.accent || incoming.accent ? { ...(base.accent ?? {}), ...(incoming.accent ?? {}) } : undefined,
    geometry:
      base.geometry || incoming.geometry
        ? { ...(base.geometry ?? {}), ...(incoming.geometry ?? {}) }
        : undefined,
    motion:
      base.motion || incoming.motion ? { ...(base.motion ?? {}), ...(incoming.motion ?? {}) } : undefined,
  };
}

function rgbaFromHex(hex: string, alpha: number): string {
  const rgb = parseHexRgb(hex) ?? [14, 14, 17];
  return `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha})`;
}

const LayersBrandIcon: React.FC = () => (
  <svg
    width="14"
    height="14"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.9"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <polygon points="12 2 2 7 12 12 22 7 12 2" />
    <polyline points="2 17 12 22 22 17" />
    <polyline points="2 12 12 17 22 12" />
  </svg>
);

const PencilMiniIcon: React.FC = () => (
  <svg
    width="12"
    height="12"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.8"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M12 20h9" />
    <path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" />
  </svg>
);

export const StyleStudio: React.FC<StyleStudioProps> = ({
  themeProfile,
  onThemeProfileChange,
  mode = 'embedded',
  origin = null,
  platform,
  onClose,
}) => {
  const effectivePlatform = platform ?? detectPlatform();
  const isMac = effectivePlatform === 'macos';
  const normalizedIncoming = useMemo(
    () => normalizeThemeProfile(themeProfile ?? DEFAULT_THEME_PROFILE),
    [themeProfile],
  );

  const [draft, setDraft] = useState<ThemeProfile>(normalizedIncoming);
  const [hexDraft, setHexDraft] = useState<string>(normalizedIncoming.resolvedTokens.accentHex);
  const [hexInvalid, setHexInvalid] = useState(false);

  // Progressive disclosure accordions: strictly collapsed by default (AD-8 / Story 1.3)
  const [baseFineOpen, setBaseFineOpen] = useState(false);
  const [fineTuningOpen, setFineTuningOpen] = useState(false);

  // Inline custom preset creation & rename state
  const [creatingPreset, setCreatingPreset] = useState(false);
  const [newPresetName, setNewPresetName] = useState('');
  const [renamingPresetId, setRenamingPresetId] = useState<string | null>(null);
  const [renamePresetText, setRenamePresetText] = useState('');
  const [presetError, setPresetError] = useState<string | null>(null);

  // JSON Export / Import `file-dialog-modal`
  const [jsonModalOpen, setJsonModalOpen] = useState(false);
  const [jsonText, setJsonText] = useState('');
  const [jsonError, setJsonError] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);

  // Status & Undoable Reset toast
  const [toast, setToast] = useState<StudioToastState | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const toastSeqRef = useRef(0);
  const baseFinePresence = useAnimatedPresence(baseFineOpen, 220);
  const fineTuningPresence = useAnimatedPresence(fineTuningOpen, 220);
  const jsonModalPresence = useAnimatedPresence(jsonModalOpen, 140);
  const toastPresence = useAnimatedPresence(toast !== null, 140);
  const retainedToast = useRetainedValue(toast, toastPresence.mounted);

  // Coalesced IPC sync + mid-drag echo suppression + monotonic in-flight gating
  const draggingRef = useRef(false);
  const pendingPatchRef = useRef<ThemePatch | null>(null);
  const debounceTimerRef = useRef<number | null>(null);
  const patchSeqRef = useRef(0);
  const inFlightCountRef = useRef(0);
  const bevelManuallyEditedRef = useRef(false);
  const draftRef = useRef<ThemeProfile>(draft);
  draftRef.current = draft;

  const fileInputRef = useRef<HTMLInputElement>(null);

  const syncDragLock = useCallback(() => {
    if (typeof document === 'undefined') return;
    const locked =
      draggingRef.current || pendingPatchRef.current !== null || inFlightCountRef.current > 0;
    if (locked) {
      document.documentElement.dataset.themeDragging = '1';
    } else {
      delete document.documentElement.dataset.themeDragging;
    }
  }, []);

  const cancelPendingDebouncedPatch = useCallback(() => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
    pendingPatchRef.current = null;
    patchSeqRef.current += 1;
    syncDragLock();
  }, [syncDragLock]);

  const showStudioToast = useCallback(
    (message: string, undoSnapshot?: ThemeProfile | null) => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
        toastTimerRef.current = null;
      }
      const id = ++toastSeqRef.current;
      setToast({ id, message, undoSnapshot: undoSnapshot ?? null });
      const ttl = undoSnapshot ? UNDO_TOAST_TTL_MS : INFO_TOAST_TTL_MS;
      toastTimerRef.current = window.setTimeout(() => {
        setToast((cur) => (cur?.id === id ? null : cur));
        toastTimerRef.current = null;
      }, ttl);
    },
    [],
  );

  // Sync incoming external/IPC profile updates when not actively dragging or awaiting IPC flush
  useEffect(() => {
    if (draggingRef.current || pendingPatchRef.current !== null || inFlightCountRef.current > 0) {
      return;
    }
    setDraft(normalizedIncoming);
    setHexDraft(normalizedIncoming.resolvedTokens.accentHex);
    setHexInvalid(false);
  }, [normalizedIncoming]);

  useEffect(() => {
    return () => {
      if (debounceTimerRef.current !== null) {
        window.clearTimeout(debounceTimerRef.current);
      }
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      if (typeof document !== 'undefined') {
        delete document.documentElement.dataset.themeDragging;
      }
    };
  }, []);

  const commitResolvedProfile = useCallback(
    (next: ThemeProfile) => {
      const norm = normalizeThemeProfile(next);
      draftRef.current = norm;
      setDraft(norm);
      setHexDraft(norm.resolvedTokens.accentHex);
      setHexInvalid(false);
      applyThemeProfileToDocument(norm);
      onThemeProfileChange?.(norm);
    },
    [onThemeProfileChange],
  );

  const flushPendingPatch = useCallback(async () => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
    const patch = pendingPatchRef.current;
    pendingPatchRef.current = null;
    if (!patch) {
      syncDragLock();
      return;
    }

    const seq = ++patchSeqRef.current;
    if (!isTauri()) {
      const next: ThemeProfile = {
        ...draftRef.current,
        revision: draftRef.current.revision + 1,
        updatedAt: new Date().toISOString(),
      };
      syncDragLock();
      commitResolvedProfile(next);
      return;
    }
    inFlightCountRef.current += 1;
    syncDragLock();
    try {
      const updated = await updateThemeProfile(patch);
      inFlightCountRef.current = Math.max(0, inFlightCountRef.current - 1);
      syncDragLock();
      if (
        seq === patchSeqRef.current &&
        !draggingRef.current &&
        pendingPatchRef.current === null
      ) {
        commitResolvedProfile(updated);
      }
    } catch (err) {
      inFlightCountRef.current = Math.max(0, inFlightCountRef.current - 1);
      syncDragLock();
      showStudioToast(formatIpcError(err));
    }
  }, [commitResolvedProfile, showStudioToast, syncDragLock]);

  const applyLivePatch = useCallback(
    (patch: ThemePatch, immediate: boolean) => {
      // Clear stale undo banner on any manual edit
      setToast((cur) => (cur?.undoSnapshot ? null : cur));
      patchSeqRef.current += 1;

      const effectivePatch: ThemePatch =
        patch.activePresetId !== undefined ? patch : { ...patch, activePresetId: null };

      // 1. Synchronous <= 16 ms preview & :root token update
      const optimistic = applyPatchToProfileClient(draftRef.current, effectivePatch);
      draftRef.current = optimistic;
      setDraft(optimistic);
      setHexDraft(optimistic.resolvedTokens.accentHex);
      setHexInvalid(false);
      applyThemeProfileToDocument(optimistic);

      // 2. Coalesce atomic theme.json IPC write (immediate on click/release, 45ms during continuous drag)
      pendingPatchRef.current = mergePatch(pendingPatchRef.current, effectivePatch);
      syncDragLock();
      if (immediate) {
        void flushPendingPatch();
        return;
      }
      if (debounceTimerRef.current === null) {
        debounceTimerRef.current = window.setTimeout(() => {
          debounceTimerRef.current = null;
          void flushPendingPatch();
        }, SLIDER_IPC_DEBOUNCE_MS);
      }
    },
    [flushPendingPatch, syncDragLock],
  );

  const handleDragStateChange = useCallback(
    (dragging: boolean) => {
      draggingRef.current = dragging;
      syncDragLock();
      if (!dragging && pendingPatchRef.current) {
        void flushPendingPatch();
      }
    },
    [flushPendingPatch, syncDragLock],
  );

  const handleApplyPreset = async (presetId: string) => {
    setPresetError(null);
    cancelPendingDebouncedPatch();
    setBusyAction(`preset:${presetId}`);
    try {
      if (!isTauri()) {
        const next = applyPresetClientFallback(draftRef.current, presetId);
        if (!next) {
          setPresetError('Пресет не найден');
          return;
        }
        commitResolvedProfile(next);
        bevelManuallyEditedRef.current = false;
        showStudioToast('Пресет стиля применён');
        return;
      }
      const updated = await applyThemePreset(presetId);
      commitResolvedProfile(updated);
      bevelManuallyEditedRef.current = false;
      showStudioToast('Пресет стиля применён');
    } catch (err) {
      setPresetError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSavePreset = async (e?: React.FormEvent) => {
    e?.preventDefault();
    const clean = newPresetName.trim();
    if (!clean) {
      setPresetError('Введите название пресета');
      return;
    }
    setPresetError(null);
    setBusyAction('savePreset');
    try {
      if (pendingPatchRef.current) {
        await flushPendingPatch();
      }
      if (!isTauri()) {
        const res = savePresetClientFallback(draftRef.current, clean);
        if (!res.ok) {
          setPresetError(res.error);
          return;
        }
        commitResolvedProfile(res.profile);
      } else {
        const updated = await saveThemePreset(clean);
        commitResolvedProfile(updated);
      }
      setCreatingPreset(false);
      setNewPresetName('');
      showStudioToast(`Пресет «${clean}» сохранён`);
    } catch (err) {
      setPresetError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRenamePresetSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if (!renamingPresetId) return;
    const clean = renamePresetText.trim();
    if (!clean) {
      setPresetError('Введите название пресета');
      return;
    }
    setPresetError(null);
    setBusyAction(`rename:${renamingPresetId}`);
    try {
      if (!isTauri()) {
        const now = new Date().toISOString();
        const next: ThemeProfile = {
          ...draftRef.current,
          revision: draftRef.current.revision + 1,
          updatedAt: now,
          presets: draftRef.current.presets.map((p) =>
            p.id === renamingPresetId ? { ...p, name: clean.slice(0, 48), updatedAt: now } : p,
          ),
        };
        commitResolvedProfile(next);
      } else {
        const updated = await renameThemePreset(renamingPresetId, clean);
        commitResolvedProfile(updated);
      }
      setRenamingPresetId(null);
      setRenamePresetText('');
      showStudioToast(`Пресет переименован в «${clean}»`);
    } catch (err) {
      setPresetError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleDeletePreset = async (presetId: string, presetName: string) => {
    setPresetError(null);
    setBusyAction(`delete:${presetId}`);
    try {
      if (!isTauri()) {
        const next: ThemeProfile = {
          ...draftRef.current,
          revision: draftRef.current.revision + 1,
          updatedAt: new Date().toISOString(),
          activePresetId:
            draftRef.current.activePresetId === presetId ? null : draftRef.current.activePresetId,
          presets: draftRef.current.presets.filter((p) => p.id !== presetId),
        };
        commitResolvedProfile(next);
      } else {
        const updated = await deleteThemePreset(presetId);
        commitResolvedProfile(updated);
      }
      if (renamingPresetId === presetId) {
        setRenamingPresetId(null);
        setRenamePresetText('');
      }
      showStudioToast(`Пресет «${presetName}» удалён`);
    } catch (err) {
      setPresetError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleResetToDefault = async () => {
    const prevSnapshot = cloneProfileForUndo(draftRef.current);
    bevelManuallyEditedRef.current = false;
    cancelPendingDebouncedPatch();
    setBusyAction('reset');
    try {
      if (!isTauri()) {
        const next: ThemeProfile = {
          ...normalizeThemeProfile(DEFAULT_THEME_PROFILE),
          presets: prevSnapshot.presets,
          revision: prevSnapshot.revision + 1,
          updatedAt: new Date().toISOString(),
        };
        commitResolvedProfile(next);
      } else {
        const updated = await resetThemeProfile();
        commitResolvedProfile(updated);
      }
      showStudioToast('Сброшено к эталону Architectural Obsidian', prevSnapshot);
    } catch (err) {
      showStudioToast(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleUndoReset = async () => {
    const snap = toast?.undoSnapshot;
    if (!snap) return;
    cancelPendingDebouncedPatch();
    setBusyAction('undo');
    try {
      const restorePatch = profileToFullPatch(snap);
      bevelManuallyEditedRef.current =
        snap.glass.specularBevel > 0.001 && snap.glass.depthPreset !== 'liquid';
      if (!isTauri()) {
        const restored = applyPatchToProfileClient(draftRef.current, restorePatch);
        commitResolvedProfile({
          ...restored,
          revision: draftRef.current.revision + 1,
          updatedAt: new Date().toISOString(),
        });
      } else {
        const updated = await updateThemeProfile(restorePatch);
        commitResolvedProfile(updated);
      }
      showStudioToast('Предыдущий стиль восстановлен');
    } catch (err) {
      showStudioToast(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSyncEcosystem = async () => {
    setBusyAction('sync');
    try {
      if (pendingPatchRef.current) {
        await flushPendingPatch();
      }
      if (!isTauri()) {
        commitResolvedProfile({
          ...draftRef.current,
          revision: draftRef.current.revision + 1,
          updatedAt: new Date().toISOString(),
        });
      } else {
        const updated = await syncThemeProfile();
        commitResolvedProfile(updated);
      }
      showStudioToast('Профиль theme.json синхронизирован по всей экосистеме');
    } catch (err) {
      showStudioToast(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const openJsonModal = () => {
    setJsonText(JSON.stringify(draftRef.current, null, 2));
    setJsonError(null);
    setJsonModalOpen(true);
  };

  const handleApplyJsonText = async () => {
    if (!jsonModalOpen) return;
    setJsonError(null);
    cancelPendingDebouncedPatch();
    setBusyAction('importJson');
    try {
      if (!isTauri()) {
        const res = validateAndParseThemeJsonClient(jsonText, draftRef.current.revision);
        if (!res.ok) {
          setJsonError(res.error);
          return;
        }
        commitResolvedProfile(res.profile);
      } else {
        const updated = await importThemeProfileJson(jsonText);
        commitResolvedProfile(updated);
      }
      bevelManuallyEditedRef.current = false;
      setJsonModalOpen(false);
      showStudioToast('Профиль темы импортирован');
    } catch (err) {
      setJsonError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleExportToFile = async () => {
    if (!jsonModalOpen) return;
    setJsonError(null);
    setBusyAction('exportFile');
    try {
      if (!isTauri()) {
        const blob = new Blob([JSON.stringify(draftRef.current, null, 2)], {
          type: 'application/json',
        });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = 'prismbar-theme.json';
        a.click();
        URL.revokeObjectURL(url);
        showStudioToast('Профиль темы экспортирован в файл');
        return;
      }
      const savedPath = await exportThemeProfileDialog();
      if (savedPath) {
        showStudioToast('Профиль темы экспортирован в файл');
      }
    } catch (err) {
      setJsonError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleImportFromFile = async () => {
    if (!jsonModalOpen) return;
    setJsonError(null);
    if (!isTauri()) {
      fileInputRef.current?.click();
      return;
    }
    cancelPendingDebouncedPatch();
    setBusyAction('importFile');
    try {
      const updated = await importThemeProfileDialog();
      if (updated) {
        commitResolvedProfile(updated);
        bevelManuallyEditedRef.current = false;
        setJsonText(JSON.stringify(updated, null, 2));
        setJsonModalOpen(false);
        showStudioToast('Профиль темы импортирован из файла');
      }
    } catch (err) {
      setJsonError(formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleWebFileSelected = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    try {
      const raw = await file.text();
      setJsonText(raw);
      const res = validateAndParseThemeJsonClient(raw, draftRef.current.revision);
      if (!res.ok) {
        setJsonError(res.error);
        return;
      }
      commitResolvedProfile(res.profile);
      bevelManuallyEditedRef.current = false;
      setJsonModalOpen(false);
      showStudioToast('Профиль темы импортирован из файла');
    } catch {
      setJsonError('Не удалось прочитать файл профиля темы');
    }
  };

  const handleCopyJson = async () => {
    if (!jsonModalOpen) return;
    try {
      await navigator.clipboard?.writeText(jsonText);
      showStudioToast('JSON профиля темы скопирован');
    } catch {
      setJsonError('Не удалось скопировать в буфер обмена');
    }
  };

  // Capture Escape inside open inner dialogs/inline forms so Settings / Start stay open
  useEffect(() => {
    if (!jsonModalOpen && !creatingPreset && !renamingPresetId) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      if (jsonModalOpen) {
        setJsonModalOpen(false);
      } else if (creatingPreset) {
        setCreatingPreset(false);
        setNewPresetName('');
        setPresetError(null);
      } else if (renamingPresetId) {
        setRenamingPresetId(null);
        setRenamePresetText('');
        setPresetError(null);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [jsonModalOpen, creatingPreset, renamingPresetId]);

  // Derived visual readouts
  const rt = draft.resolvedTokens;
  const opacityPct = Math.round(draft.glass.opacity * 100);
  const accentHue = accentHueFromHex(rt.accentHex);
  const contrastRatio = wcagContrastRatioHex(rt.accentHex, rt.bgCanvas);
  const contrastPass = contrastRatio >= 4.5;
  const isGlassActive =
    draft.glass.depthPreset !== 'matte' ||
    (draft.glass.backdropMode !== 'none' && draft.glass.opacity < 0.999);
  const activeBackdropSeg: Exclude<ThemeBackdropMode, 'none'> =
    draft.glass.backdropMode === 'mica' || draft.glass.backdropMode === 'acrylic'
      ? draft.glass.backdropMode
      : 'blur';
  const activeBaseTitle = hasCustomBaseFineTune(draft)
    ? `${getBasePresetLabel(draft.palette.basePreset)} · Настр.`
    : getBasePresetLabel(draft.palette.basePreset);

  // Scoped preview CSS tokens reacting instantaneously on every slider frame
  const pvBlurMap: Record<ThemeDepthPreset, string> = {
    matte: '0px',
    light: '8px',
    frosted: '18px',
    liquid: '28px',
  };
  const pvOpaque = draft.glass.opacity >= 0.999 || draft.glass.backdropMode === 'none';
  const pvCanvasBase = pvOpaque
    ? rt.bgCanvas
    : rgbaFromHex(rt.bgCanvas, draft.glass.opacity);
  const pvCanvasBg = draft.palette.surfaceGradients
    ? `linear-gradient(180deg, color-mix(in srgb, ${rt.bgSurface1} ${Math.round(draft.palette.gradientStrength * 100)}%, ${pvCanvasBase}) 0%, ${pvCanvasBase} 100%)`
    : pvCanvasBase;
  const pvRailBg = pvOpaque
    ? rt.bgRail
    : rgbaFromHex(rt.bgRail, Math.min(0.92, Math.max(0.24, draft.glass.opacity * 0.78 + 0.06)));
  const pvCardAlpha = Math.min(0.88, Math.max(0.22, draft.glass.opacity * 0.62 + 0.08));
  const pvSurface1Bg = pvOpaque ? rt.bgSurface1 : rgbaFromHex(rt.bgSurface1, pvCardAlpha);
  const pvSurface2Bg = pvOpaque ? rt.bgSurface2 : rgbaFromHex(rt.bgSurface2, pvCardAlpha);
  const pvBlurPx = pvOpaque
    ? '0px'
    : draft.glass.backdropMode === 'mica'
      ? '24px'
      : pvBlurMap[draft.glass.depthPreset];

  const previewStyle = {
    '--pv-canvas-bg': pvCanvasBg,
    '--pv-rail-bg': pvRailBg,
    '--pv-surface-1': pvSurface1Bg,
    '--pv-surface-2': pvSurface2Bg,
    '--pv-surface-3': rt.bgSurface3,
    '--pv-scrim': rt.surfaceScrim,
    '--pv-scrim-alpha': String(rt.scrimAlpha),
    '--pv-border-hairline': rt.borderHairline,
    '--pv-border-strong': rt.borderStrong,
    '--pv-accent': rt.accentHex,
    '--pv-accent-soft': rt.accentSoft,
    '--pv-accent-border': rt.accentBorder,
    '--pv-ok': rt.okHex,
    '--pv-ok-ink': rt.okInk,
    '--pv-warn': rt.warnHex,
    '--pv-danger': rt.dangerHex,
    '--pv-danger-ink': rt.dangerInk,
    '--pv-radius-xs': `${rt.radiusXsPx}px`,
    '--pv-radius-card': `${rt.radiusMdPx}px`,
    '--pv-radius-row': `${rt.radiusSmPx}px`,
    '--pv-radius-xl': `${rt.radiusXlPx}px`,
    '--pv-row-h': `${rt.rowHeightPx}px`,
    '--pv-font-scale': String(rt.fontScale),
    '--pv-blur': pvBlurPx,
    '--pv-bevel': String(draft.glass.specularBevel),
    '--pv-glow': String(draft.accent.glowStrength),
  } as React.CSSProperties;

  const handleSelectBase = (baseId: ThemeBasePreset) => {
    applyLivePatch(
      {
        palette: {
          basePreset: baseId,
          baseFineTune: { hueShift: 0, tint: 0, lightness: 0 },
        },
      },
      true,
    );
  };

  const handleSelectGlassDepth = (depth: ThemeDepthPreset) => {
    const meta = GLASS_DEPTH_PRESETS.find((g) => g.value === depth) ?? GLASS_DEPTH_PRESETS[0];
    const currentGlass = draftRef.current.glass;
    const nextBackdrop: ThemeBackdropMode =
      depth === 'matte'
        ? 'none'
        : currentGlass.backdropMode !== 'none'
          ? currentGlass.backdropMode
          : meta.defaultBackdrop;
    const glassPatch: Partial<ThemeProfile['glass']> = {
      depthPreset: depth,
      opacity: meta.defaultOpacity,
      backdropMode: nextBackdrop,
    };
    if (depth === 'liquid' && currentGlass.specularBevel <= 0.001) {
      glassPatch.specularBevel = 0.6;
    } else if (depth === 'matte' && !bevelManuallyEditedRef.current) {
      glassPatch.specularBevel = 0;
    }
    applyLivePatch({ glass: glassPatch }, true);
  };

  const handleOpacitySlider = (pct: number, commit: boolean) => {
    const nextOpacity = Math.round(pct) / 100;
    const needAutoGlass =
      nextOpacity < 0.999 &&
      (draftRef.current.glass.depthPreset === 'matte' ||
        draftRef.current.glass.backdropMode === 'none');
    const nextGlass: ThemePatch['glass'] = needAutoGlass
      ? {
          depthPreset:
            draftRef.current.glass.depthPreset === 'matte'
              ? 'light'
              : draftRef.current.glass.depthPreset,
          backdropMode:
            draftRef.current.glass.backdropMode === 'none'
              ? 'blur'
              : draftRef.current.glass.backdropMode,
          opacity: nextOpacity,
        }
      : { opacity: nextOpacity };
    applyLivePatch({ glass: nextGlass }, commit);
  };

  const handleHexChange = (raw: string) => {
    setHexDraft(raw);
    const trimmed = raw.trim();
    const fullHexMatch = /^#?[0-9a-f]{6}$/i.test(trimmed);
    if (fullHexMatch) {
      const normalized = trimmed.startsWith('#') ? trimmed.toLowerCase() : `#${trimmed.toLowerCase()}`;
      setHexInvalid(false);
      applyLivePatch(
        { accent: { mode: 'custom', syncWindowsAccent: false, hex: normalized } },
        true,
      );
    } else {
      setHexInvalid(trimmed.length > 0);
    }
  };

  const handleHexCommit = () => {
    const parsed = parseHexRgb(hexDraft);
    if (!parsed) {
      setHexDraft(draftRef.current.resolvedTokens.accentHex);
      setHexInvalid(false);
      return;
    }
    const hex = `#${parsed.map((n) => n.toString(16).padStart(2, '0')).join('')}`;
    setHexDraft(hex);
    setHexInvalid(false);
    applyLivePatch({ accent: { mode: 'custom', syncWindowsAccent: false, hex } }, true);
  };

  const defaultOpacityPctForDepth =
    (GLASS_DEPTH_PRESETS.find((g) => g.value === draft.glass.depthPreset)?.defaultOpacity ?? 1.0) *
    100;

  return (
    <div
      className={`ss-root${mode === 'standalone' ? ' is-standalone' : ''}`}
      data-origin={origin ?? undefined}
    >
      {/* Focused Studio Header */}
      <header className="ss-header">
        <div className="ss-header-left">
          <span className="ss-brand-mark">
            <LayersBrandIcon />
          </span>
          <h2 className="ss-title">Студия стиля</h2>
          <span className="ss-rev-pill" title="Профиль темы экосистемы (%APPDATA%\ObsidianShell\theme.json)">
            <span className="ss-status-dot" aria-hidden="true" />
            <span>theme.json · r{draft.revision}</span>
          </span>
        </div>

        <div className="ss-header-actions">
          <button
            type="button"
            className="ss-btn"
            onClick={openJsonModal}
            disabled={busyAction !== null}
          >
            <span>Экспорт / Импорт</span>
          </button>
          <button
            type="button"
            className="ss-btn ss-btn-ghost"
            onClick={() => void handleResetToDefault()}
            disabled={busyAction !== null}
            title="Сбросить к эталону Architectural Obsidian"
          >
            <RefreshIcon className="ic12" />
            <span>Сбросить</span>
          </button>
          <button
            type="button"
            className="ss-btn ss-btn-primary"
            onClick={() => void handleSyncEcosystem()}
            disabled={busyAction !== null}
          >
            <span>Применить ко всей экосистеме</span>
          </button>
          {onClose && (
            <button
              type="button"
              className="ss-btn ss-btn-ghost ss-btn-icon"
              aria-label="Закрыть Студию стиля"
              onClick={onClose}
            >
              <CloseWindowIcon className="ic14" />
            </button>
          )}
        </div>
      </header>

      {/* Balanced 2-Column Workspace */}
      <div className="ss-grid">
        {/* Left Controls Stack: <= 6 Top-Level Groups + 2 Collapsible Accordions */}
        <section className="ss-controls-pane" aria-label="Параметры стиля">
          {/* 1. Style Presets */}
          <div className="ss-card" data-studio-group="presets">
            <div className="ss-card-head">
              <h3 className="ss-card-title">Пресеты стиля</h3>
              <span className="ss-card-meta">
                {draft.presets.length > 0 ? `Своих: ${draft.presets.length}` : 'Эталоны'}
              </span>
            </div>

            <div className="ss-preset-row" role="group" aria-label="Пресеты стиля">
              {BUILTIN_STYLE_PRESETS.map((preset) => {
                const active = draft.activePresetId === preset.id;
                return (
                  <div
                    key={preset.id}
                    className={`ss-preset-chip-wrap${active ? ' active' : ''}`}
                  >
                    <button
                      type="button"
                      className="ss-preset-chip"
                      aria-pressed={active}
                      disabled={busyAction !== null}
                      onClick={() => void handleApplyPreset(preset.id)}
                    >
                      <span
                        className="ss-preset-dot"
                        style={{ background: preset.dotHex }}
                        aria-hidden="true"
                      />
                      <span className="ss-preset-label">{preset.name}</span>
                    </button>
                  </div>
                );
              })}

              {draft.presets.map((preset) => {
                const active = draft.activePresetId === preset.id;
                return (
                  <div
                    key={preset.id}
                    className={`ss-preset-chip-wrap${active ? ' active' : ''}`}
                  >
                    <button
                      type="button"
                      className="ss-preset-chip"
                      aria-pressed={active}
                      title={preset.name}
                      disabled={busyAction !== null}
                      onClick={() => void handleApplyPreset(preset.id)}
                    >
                      <span
                        className="ss-preset-dot"
                        style={{ background: preset.accent.hex }}
                        aria-hidden="true"
                      />
                      <span className="ss-preset-label">{preset.name}</span>
                    </button>
                    <span className="ss-preset-tools">
                      <button
                        type="button"
                        className="ss-preset-tool-btn"
                        aria-label={`Переименовать пресет ${preset.name}`}
                        title="Переименовать"
                        disabled={busyAction !== null}
                        onClick={() => {
                          setCreatingPreset(false);
                          setPresetError(null);
                          setRenamingPresetId(preset.id);
                          setRenamePresetText(preset.name);
                        }}
                      >
                        <PencilMiniIcon />
                      </button>
                      <button
                        type="button"
                        className="ss-preset-tool-btn danger"
                        aria-label={`Удалить пресет ${preset.name}`}
                        title="Удалить"
                        disabled={busyAction !== null}
                        onClick={() => void handleDeletePreset(preset.id, preset.name)}
                      >
                        <TrashIcon className="ic12" />
                      </button>
                    </span>
                  </div>
                );
              })}

              <button
                type="button"
                className="ss-preset-chip add-btn"
                disabled={busyAction !== null}
                onClick={() => {
                  setRenamingPresetId(null);
                  setPresetError(null);
                  setCreatingPreset((v) => !v);
                }}
              >
                + Сохранить
              </button>
            </div>

            {creatingPreset && (
              <form className="ss-inline-form" onSubmit={(e) => void handleSavePreset(e)}>
                <input
                  type="text"
                  className="ss-text-input"
                  value={newPresetName}
                  onChange={(e) => setNewPresetName(e.target.value)}
                  placeholder="Название пресета…"
                  aria-label="Название нового пресета"
                  maxLength={48}
                  autoFocus
                />
                <button
                  type="submit"
                  className="ss-btn ss-btn-primary ss-btn-sm"
                  disabled={busyAction !== null}
                >
                  Сохранить
                </button>
                <button
                  type="button"
                  className="ss-btn ss-btn-ghost ss-btn-sm"
                  onClick={() => {
                    setCreatingPreset(false);
                    setNewPresetName('');
                    setPresetError(null);
                  }}
                >
                  Отмена
                </button>
              </form>
            )}

            {renamingPresetId && (
              <form className="ss-inline-form" onSubmit={(e) => void handleRenamePresetSubmit(e)}>
                <input
                  type="text"
                  className="ss-text-input"
                  value={renamePresetText}
                  onChange={(e) => setRenamePresetText(e.target.value)}
                  placeholder="Новое название…"
                  aria-label="Новое название пресета"
                  maxLength={48}
                  autoFocus
                />
                <button
                  type="submit"
                  className="ss-btn ss-btn-primary ss-btn-sm"
                  disabled={busyAction !== null}
                >
                  Готово
                </button>
                <button
                  type="button"
                  className="ss-btn ss-btn-ghost ss-btn-sm"
                  onClick={() => {
                    setRenamingPresetId(null);
                    setRenamePresetText('');
                    setPresetError(null);
                  }}
                >
                  Отмена
                </button>
              </form>
            )}

            {presetError && (
              <div className="ss-inline-err" role="alert">
                {presetError}
              </div>
            )}
          </div>

          {/* 2. Dark Base (8 split-swatch tiles + collapsible Base Fine-Tuning) */}
          <div className="ss-card" data-studio-group="base">
            <div className="ss-card-head">
              <h3 className="ss-card-title">База поверхности</h3>
              <span className="ss-card-meta">{activeBaseTitle}</span>
            </div>

            <div className="ss-base-grid" role="radiogroup" aria-label="Тёмная база поверхности">
              {CURATED_DARK_BASES.map((base) => {
                const active = draft.palette.basePreset === base.id;
                return (
                  <button
                    key={base.id}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    title={base.character}
                    className={`ss-base-tile${active ? ' active' : ''}`}
                    onClick={() => handleSelectBase(base.id)}
                  >
                    <span className="ss-split-swatch" aria-hidden="true">
                      <span style={{ background: base.canvas }} />
                      <span style={{ background: base.surface1 }} />
                    </span>
                    <span>{base.label}</span>
                  </button>
                );
              })}
            </div>

            <button
              type="button"
              className="ss-accordion-toggle"
              aria-expanded={baseFineOpen}
              onClick={() => setBaseFineOpen((v) => !v)}
            >
              <span>Тонкая настройка базы</span>
              <ChevronDownIcon className="ic14" />
            </button>

            {baseFinePresence.mounted && (
              <div className="ss-accordion-collapse" data-phase={baseFinePresence.phase}>
                <div className="ss-accordion-inner">
                  <div className="ss-accordion-body">
                <div className="ss-slider-field">
                  <div className="ss-slider-label-row">
                    <span>Тон базы</span>
                    <span className="ss-mono">{Math.round(draft.palette.baseFineTune.hueShift)}°</span>
                  </div>
                  <ObsidianSlider
                    className="ss-studio-slider"
                    ariaLabel="Тон базы"
                    min={-180}
                    max={180}
                    step={1}
                    wheelStep={5}
                    defaultValue={0}
                    magneticDetents={[0]}
                    value={Math.round(draft.palette.baseFineTune.hueShift)}
                    onDragStateChange={handleDragStateChange}
                    onChange={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { hueShift: v } } }, false)
                    }
                    onCommit={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { hueShift: v } } }, true)
                    }
                  />
                </div>

                <div className="ss-slider-field">
                  <div className="ss-slider-label-row">
                    <span>Оттенок</span>
                    <span className="ss-mono">{Math.round(draft.palette.baseFineTune.tint * 100)}%</span>
                  </div>
                  <ObsidianSlider
                    className="ss-studio-slider"
                    ariaLabel="Оттенок базы"
                    min={-100}
                    max={100}
                    step={1}
                    wheelStep={5}
                    defaultValue={0}
                    magneticDetents={[0]}
                    value={Math.round(draft.palette.baseFineTune.tint * 100)}
                    onDragStateChange={handleDragStateChange}
                    onChange={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { tint: v / 100 } } }, false)
                    }
                    onCommit={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { tint: v / 100 } } }, true)
                    }
                  />
                </div>

                <div className="ss-slider-field">
                  <div className="ss-slider-label-row">
                    <span>Яркость</span>
                    <span className="ss-mono">
                      {Math.round(draft.palette.baseFineTune.lightness * 100)}%
                    </span>
                  </div>
                  <ObsidianSlider
                    className="ss-studio-slider"
                    ariaLabel="Яркость базы"
                    min={-12}
                    max={12}
                    step={1}
                    wheelStep={1}
                    defaultValue={0}
                    magneticDetents={[0]}
                    value={Math.round(draft.palette.baseFineTune.lightness * 100)}
                    onDragStateChange={handleDragStateChange}
                    onChange={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { lightness: v / 100 } } }, false)
                    }
                    onCommit={(v) =>
                      applyLivePatch({ palette: { baseFineTune: { lightness: v / 100 } } }, true)
                    }
                  />
                </div>
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* 3. Material & Opacity (Opt-in Glassmorphism + Native Backdrop + <70% Scrim Guard) */}
          <div className="ss-card" data-studio-group="glass">
            <div className="ss-card-head">
              <h3 className="ss-card-title">Материал и прозрачность</h3>
              {rt.scrimActive && (
                <span className="ss-scrim-badge" role="status">
                  Защита контраста активна
                </span>
              )}
            </div>

            <SegmentedControl
              ariaLabel="Режим материала окон"
              options={GLASS_DEPTH_PRESETS}
              value={draft.glass.depthPreset}
              onChange={handleSelectGlassDepth}
            />

            {!isMac && isGlassActive && (
              <div className="ss-setting-row">
                <div className="ss-setting-copy">
                  <span className="ss-setting-label">Подложка Windows</span>
                  <span className="ss-setting-sub">Аппаратный композитор окон</span>
                </div>
                <div style={{ minWidth: 196 }}>
                  <SegmentedControl
                    compact
                    ariaLabel="Подложка Windows"
                    options={NATIVE_BACKDROP_OPTIONS}
                    value={activeBackdropSeg}
                    onChange={(nextMode) =>
                      applyLivePatch({ glass: { backdropMode: nextMode } }, true)
                    }
                  />
                </div>
              </div>
            )}

            <div className="ss-slider-field">
              <div className="ss-slider-label-row">
                <span>Непрозрачность окон</span>
                <span className="ss-mono">{opacityPct}%</span>
              </div>
              <ObsidianSlider
                className="ss-studio-slider"
                ariaLabel="Непрозрачность окон"
                min={28}
                max={100}
                step={1}
                wheelStep={2}
                defaultValue={Math.round(defaultOpacityPctForDepth)}
                magneticDetents={[36, 56, 70, 100]}
                value={opacityPct}
                onDragStateChange={handleDragStateChange}
                onChange={(v) => handleOpacitySlider(v, false)}
                onCommit={(v) => handleOpacitySlider(v, true)}
              />
            </div>
          </div>

          {/* 4. Accent Color (6 Curated Kapsula Swatches + Rainbow Hue + #HEX + Mode / OS Sync) */}
          <div className="ss-card" data-studio-group="accent">
            <div className="ss-card-head">
              <h3 className="ss-card-title">Акцентный цвет</h3>
              <span className={`ss-contrast-chip${contrastPass ? '' : ' is-low'}`}>
                {contrastPass ? 'AA' : 'Низкий'} {contrastRatio.toFixed(1)}:1
              </span>
            </div>

            <div className="ss-accent-row">
              <div className="ss-swatch-list" role="radiogroup" aria-label="Палитра акцента">
                {CURATED_KAPSULA_ACCENTS.map((swatch) => {
                  const selected =
                    draft.accent.mode === 'custom' &&
                    !draft.accent.syncWindowsAccent &&
                    rt.accentHex.toLowerCase() === swatch.hex.toLowerCase();
                  return (
                    <button
                      key={swatch.id}
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      aria-label={swatch.label}
                      title={swatch.label}
                      className={`ss-swatch-btn${selected ? ' active' : ''}${
                        draft.accent.mode === 'per_space' ? ' muted' : ''
                      }`}
                      style={{ background: swatch.hex }}
                      onClick={() =>
                        applyLivePatch(
                          {
                            accent: {
                              mode: 'custom',
                              syncWindowsAccent: false,
                              hex: swatch.hex,
                              rgb: swatch.rgb,
                            },
                          },
                          true,
                        )
                      }
                    >
                      {selected && <CheckIcon size={12} />}
                    </button>
                  );
                })}
              </div>

              <input
                type="text"
                className={`ss-hex-input${hexInvalid ? ' invalid' : ''}`}
                value={hexDraft}
                maxLength={7}
                spellCheck={false}
                aria-label="HEX цвет акцента"
                onChange={(e) => handleHexChange(e.target.value)}
                onBlur={handleHexCommit}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handleHexCommit();
                  }
                }}
              />
            </div>

            <div className="ss-slider-field">
              <div className="ss-slider-label-row">
                <span>Спектр акцента</span>
                <span className="ss-mono">{accentHue}°</span>
              </div>
              <ObsidianSlider
                className="ss-studio-slider ss-rainbow-slider"
                ariaLabel="Спектр акцента"
                min={0}
                max={359}
                step={1}
                wheelStep={6}
                defaultValue={17}
                showCenterNotch={false}
                magneticDetents={[]}
                value={accentHue}
                onDragStateChange={handleDragStateChange}
                onReset={() =>
                  applyLivePatch(
                    {
                      accent: {
                        mode: 'custom',
                        syncWindowsAccent: false,
                        hex: '#d95826',
                        rgb: '217, 88, 38',
                      },
                    },
                    true,
                  )
                }
                onChange={(h) =>
                  applyLivePatch(
                    {
                      accent: {
                        mode: 'custom',
                        syncWindowsAccent: false,
                        hex: accentHexFromHue(h),
                      },
                    },
                    false,
                  )
                }
                onCommit={(h) =>
                  applyLivePatch(
                    {
                      accent: {
                        mode: 'custom',
                        syncWindowsAccent: false,
                        hex: accentHexFromHue(h),
                      },
                    },
                    true,
                  )
                }
              />
            </div>

            <div className="ss-setting-row">
              <div className="ss-setting-copy">
                <span className="ss-setting-label">Режим акцента</span>
                <span className="ss-setting-sub">Единый или цвет вкладки в «Пуске»</span>
              </div>
              <div style={{ minWidth: 176 }}>
                <SegmentedControl
                  compact
                  ariaLabel="Режим акцента"
                  options={[
                    { value: 'custom', label: 'Единый' },
                    { value: 'per_space', label: 'По вкладке' },
                  ]}
                  value={draft.accent.mode}
                  onChange={(nextMode) => applyLivePatch({ accent: { mode: nextMode } }, true)}
                />
              </div>
            </div>

            {!isMac && (
              <div className="ss-setting-row">
                <div className="ss-setting-copy">
                  <span className="ss-setting-label">Синхронизация с акцентом Windows</span>
                  <span className="ss-setting-sub">Использовать системный акцент ОС</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.accent.syncWindowsAccent}
                  aria-label="Синхронизация с акцентом Windows"
                  className={`ss-switch${draft.accent.syncWindowsAccent ? ' on' : ''}`}
                  onClick={() =>
                    applyLivePatch(
                      { accent: { syncWindowsAccent: !draft.accent.syncWindowsAccent } },
                      true,
                    )
                  }
                >
                  <span className="ss-switch-thumb" />
                </button>
              </div>
            )}
          </div>

          {/* 5. Geometry & Density */}
          <div className="ss-card" data-studio-group="geometry">
            <div className="ss-card-head">
              <h3 className="ss-card-title">Геометрия и плотность</h3>
              <span className="ss-card-meta">Панель задач всегда 58px</span>
            </div>

            <div className="ss-setting-row">
              <span className="ss-setting-label">Скругления</span>
              <div style={{ minWidth: 214 }}>
                <SegmentedControl
                  compact
                  ariaLabel="Скругления границ"
                  options={RADIUS_PROFILE_OPTIONS}
                  value={draft.geometry.radiusProfile}
                  onChange={(nextRad) =>
                    applyLivePatch({ geometry: { radiusProfile: nextRad } }, true)
                  }
                />
              </div>
            </div>

            <div className="ss-setting-row">
              <span className="ss-setting-label">Плотность списков</span>
              <div style={{ minWidth: 214 }}>
                <SegmentedControl
                  compact
                  ariaLabel="Плотность списков"
                  options={DENSITY_OPTIONS}
                  value={draft.geometry.density}
                  onChange={(nextDen) =>
                    applyLivePatch({ geometry: { density: nextDen } }, true)
                  }
                />
              </div>
            </div>
          </div>

          {/* 6. Motion Profile */}
          <div className="ss-card" data-studio-group="motion">
            <div className="ss-card-head">
              <h3 className="ss-card-title">Профиль движения</h3>
              <span className="ss-card-meta">
                {MOTION_PRESET_OPTIONS.find((m) => m.value === draft.motion.preset)?.title}
              </span>
            </div>
            <SegmentedControl
              ariaLabel="Профиль движения"
              options={MOTION_PRESET_OPTIONS}
              value={draft.motion.preset}
              onChange={(nextMotion) => applyLivePatch({ motion: { preset: nextMotion } }, true)}
            />
          </div>

          {/* Progressive Disclosure: Collapsible «Тонкая настройка» */}
          <button
            type="button"
            className="ss-accordion-toggle is-card-accordion"
            aria-expanded={fineTuningOpen}
            onClick={() => setFineTuningOpen((v) => !v)}
          >
            <span>Тонкая настройка</span>
            <ChevronDownIcon className="ic14" />
          </button>

          {fineTuningPresence.mounted && (
            <div className="ss-accordion-collapse" data-phase={fineTuningPresence.phase}>
              <div className="ss-accordion-inner">
                <div className="ss-fine-panel">
              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Контраст поверхностей</span>
                  <span className="ss-mono">{Math.round(draft.palette.surfaceContrast * 100)}%</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Контраст поверхностей"
                  min={80}
                  max={140}
                  step={2}
                  wheelStep={5}
                  defaultValue={100}
                  magneticDetents={[100]}
                  value={Math.round(draft.palette.surfaceContrast * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => applyLivePatch({ palette: { surfaceContrast: v / 100 } }, false)}
                  onCommit={(v) => applyLivePatch({ palette: { surfaceContrast: v / 100 } }, true)}
                />
              </div>

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Контраст границ</span>
                  <span className="ss-mono">{Math.round(draft.palette.borderStrength * 100)}%</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Контраст границ"
                  min={0}
                  max={200}
                  step={5}
                  wheelStep={10}
                  defaultValue={100}
                  magneticDetents={[100]}
                  value={Math.round(draft.palette.borderStrength * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => applyLivePatch({ palette: { borderStrength: v / 100 } }, false)}
                  onCommit={(v) => applyLivePatch({ palette: { borderStrength: v / 100 } }, true)}
                />
              </div>

              <div className="ss-setting-row">
                <div className="ss-setting-copy">
                  <span className="ss-setting-label">Поверхностные градиенты</span>
                  <span className="ss-setting-sub">Тональный переход поверхностей</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.palette.surfaceGradients}
                  aria-label="Поверхностные градиенты"
                  className={`ss-switch${draft.palette.surfaceGradients ? ' on' : ''}`}
                  onClick={() => {
                    const nextOn = !draft.palette.surfaceGradients;
                    applyLivePatch(
                      {
                        palette: {
                          surfaceGradients: nextOn,
                          gradientStrength: nextOn
                            ? Math.max(0.4, draft.palette.gradientStrength)
                            : 0,
                        },
                      },
                      true,
                    );
                  }}
                >
                  <span className="ss-switch-thumb" />
                </button>
              </div>

              {draft.palette.surfaceGradients && (
                <div className="ss-slider-field">
                  <div className="ss-slider-label-row">
                    <span>Интенсивность градиента</span>
                    <span className="ss-mono">{Math.round(draft.palette.gradientStrength * 100)}%</span>
                  </div>
                  <ObsidianSlider
                    className="ss-studio-slider"
                    ariaLabel="Интенсивность градиента"
                    min={0}
                    max={100}
                    step={2}
                    wheelStep={5}
                    defaultValue={40}
                    magneticDetents={[50]}
                    value={Math.round(draft.palette.gradientStrength * 100)}
                    onDragStateChange={handleDragStateChange}
                    onChange={(v) =>
                      applyLivePatch({ palette: { gradientStrength: v / 100 } }, false)
                    }
                    onCommit={(v) =>
                      applyLivePatch({ palette: { gradientStrength: v / 100 } }, true)
                    }
                  />
                </div>
              )}

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Зеркальная кромка</span>
                  <span className="ss-mono">{Math.round(draft.glass.specularBevel * 100)}%</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Зеркальная кромка"
                  min={0}
                  max={100}
                  step={2}
                  wheelStep={5}
                  defaultValue={0}
                  magneticDetents={[0, 50]}
                  value={Math.round(draft.glass.specularBevel * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => {
                    bevelManuallyEditedRef.current = v > 0;
                    applyLivePatch({ glass: { specularBevel: v / 100 } }, false);
                  }}
                  onCommit={(v) => {
                    bevelManuallyEditedRef.current = v > 0;
                    applyLivePatch({ glass: { specularBevel: v / 100 } }, true);
                  }}
                />
              </div>

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Свечение акцента</span>
                  <span className="ss-mono">{Math.round(draft.accent.glowStrength * 100)}%</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Свечение акцента"
                  min={0}
                  max={100}
                  step={2}
                  wheelStep={5}
                  defaultValue={0}
                  magneticDetents={[0, 50]}
                  value={Math.round(draft.accent.glowStrength * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => applyLivePatch({ accent: { glowStrength: v / 100 } }, false)}
                  onCommit={(v) => applyLivePatch({ accent: { glowStrength: v / 100 } }, true)}
                />
              </div>

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Палитра статусов</span>
                  <span>
                    {SEMANTIC_PALETTE_OPTIONS.find((s) => s.value === draft.accent.semanticPalette)
                      ?.label ?? 'Стандарт'}
                  </span>
                </div>
                <SegmentedControl
                  compact
                  ariaLabel="Палитра статусов"
                  options={SEMANTIC_PALETTE_OPTIONS}
                  value={draft.accent.semanticPalette}
                  onChange={(nextSem) =>
                    applyLivePatch({ accent: { semanticPalette: nextSem } }, true)
                  }
                />
              </div>

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Масштаб шрифта</span>
                  <span className="ss-mono">{Math.round(draft.geometry.fontScale * 100)}%</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Масштаб шрифта"
                  min={90}
                  max={115}
                  step={5}
                  wheelStep={5}
                  defaultValue={100}
                  magneticDetents={[100]}
                  value={Math.round(draft.geometry.fontScale * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => applyLivePatch({ geometry: { fontScale: v / 100 } }, false)}
                  onCommit={(v) => applyLivePatch({ geometry: { fontScale: v / 100 } }, true)}
                />
              </div>

              <div className="ss-slider-field">
                <div className="ss-slider-label-row">
                  <span>Скорость анимаций</span>
                  <span className="ss-mono">{draft.motion.speedScale.toFixed(1)}×</span>
                </div>
                <ObsidianSlider
                  className="ss-studio-slider"
                  ariaLabel="Скорость анимаций"
                  min={50}
                  max={200}
                  step={10}
                  wheelStep={10}
                  defaultValue={100}
                  magneticDetents={[100]}
                  value={Math.round(draft.motion.speedScale * 100)}
                  onDragStateChange={handleDragStateChange}
                  onChange={(v) => applyLivePatch({ motion: { speedScale: v / 100 } }, false)}
                  onCommit={(v) => applyLivePatch({ motion: { speedScale: v / 100 } }, true)}
                />
              </div>

              <div className="ss-setting-row">
                <div className="ss-setting-copy">
                  <span className="ss-setting-label">Тактильный отклик нажатия</span>
                  <span className="ss-setting-sub">Мягкое сжатие кнопок при клике</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={draft.motion.tactilePress}
                  aria-label="Тактильный отклик нажатия"
                  className={`ss-switch${draft.motion.tactilePress ? ' on' : ''}`}
                  onClick={() =>
                    applyLivePatch({ motion: { tactilePress: !draft.motion.tactilePress } }, true)
                  }
                >
                  <span className="ss-switch-thumb" />
                </button>
              </div>
                </div>
              </div>
            </div>
          )}
        </section>

        {/* Right Live Multi-Module Ecosystem Preview */}
        <section className="ss-preview-pane" aria-label="Живой предпросмотр экосистемы">
          <div className="ss-preview-head">
            <h3 className="ss-preview-title">Предпросмотр Экосистемы</h3>
            <div className="ss-target-pills">
              <span className="ss-target-pill">
                <span className="ss-status-dot" aria-hidden="true" />
                PrismBar
              </span>
              <span className="ss-target-pill">
                <span className="ss-status-dot" aria-hidden="true" />
                Explorer
              </span>
              <span className="ss-target-pill">
                <span className="ss-status-dot" aria-hidden="true" />
                Диспетчер
              </span>
              <span className="ss-target-pill">
                <span className="ss-status-dot" aria-hidden="true" />
                Kapsula
              </span>
            </div>
          </div>

          <div className="ss-pv-stage" style={previewStyle} data-scrim-active={rt.scrimActive ? 'true' : 'false'}>
            {/* 1. Obsidian Explorer Miniature */}
            <div className="ss-pv-explorer">
              <div className="ss-pv-rail">
                <div className="ss-pv-rail-title">Obsidian Explorer</div>
                <div className="ss-pv-rail-item active">Проекты</div>
                <div className="ss-pv-rail-item">Загрузки</div>
                <div className="ss-pv-rail-item">Скриншоты</div>
                <div className="ss-pv-rail-item">Диск C:</div>
              </div>
              <div className="ss-pv-main">
                <div className="ss-pv-topbar">
                  <div className="ss-pv-crumb">
                    Projects <span>/</span> <strong>PrismBar</strong>
                  </div>
                  <div className="ss-pv-search">Поиск…</div>
                </div>
                <div className={`ss-pv-list${rt.scrimActive ? ' scrim-on' : ''}`}>
                  <div className="ss-pv-row selected">
                    <span>theme.json</span>
                    <span className="ss-pv-row-meta">4.2 КБ</span>
                  </div>
                  <div className="ss-pv-row">
                    <span>file_explorer.rs</span>
                    <span className="ss-pv-row-meta">64.8 КБ</span>
                  </div>
                  <div className="ss-pv-row">
                    <span>tokens.css</span>
                    <span className="ss-pv-row-meta">28.1 КБ</span>
                  </div>
                  <div className="ss-pv-row">
                    <span>StyleStudio.tsx</span>
                    <span className="ss-pv-row-meta">19.4 КБ</span>
                  </div>
                </div>
              </div>
            </div>

            {/* 2. Obsidian Task Manager Flat Tonal Telemetry Strip */}
            <div className="ss-pv-telemetry">
              <div className="ss-pv-metric">
                <span className="ss-pv-metric-k">ЦП</span>
                <span className="ss-pv-metric-v">34% · 58°C</span>
              </div>
              <div className="ss-pv-metric">
                <span className="ss-pv-metric-k">ОЗУ</span>
                <span className="ss-pv-metric-v">18.4 / 32 ГБ</span>
              </div>
              <div className="ss-pv-metric">
                <span className="ss-pv-metric-k">ГП dGPU</span>
                <span className="ss-pv-metric-v" style={{ color: 'var(--pv-ok-ink)' }}>
                  22% · 54°C
                </span>
              </div>
              <div className="ss-pv-metric">
                <span className="ss-pv-metric-k">Диск NVMe</span>
                <span className="ss-pv-metric-v">48 МБ/с</span>
              </div>
            </div>

            {/* 3. Hung Process Alert + OSD Miniature */}
            <div className="ss-pv-mid-row">
              <div className="ss-pv-alert-card">
                <div className="ss-pv-alert-lead">
                  <span className="ss-pv-alert-dot" aria-hidden="true" />
                  <span className="ss-pv-alert-text">Adobe Premiere Pro · Не отвечает</span>
                </div>
                <span className="ss-pv-danger-pill">Снять</span>
              </div>

              <div className="ss-pv-osd" aria-label="Предпросмотр системной плашки OSD">
                <span style={{ fontSize: 11.5, color: 'var(--ink-secondary)' }}>Звук</span>
                <div className="ss-pv-osd-track">
                  <div className="ss-pv-osd-fill" />
                </div>
                <span className="ss-mono" style={{ fontSize: 11.5 }}>
                  68%
                </span>
              </div>
            </div>

            {/* 4. Locked 58px PrismBar Dock */}
            <div className="ss-pv-dock" aria-label="Панель задач PrismBar 58px">
              <div className="ss-pv-dock-apps">
                <div className="ss-pv-dock-app active">Студия</div>
                <div className="ss-pv-dock-app">Explorer</div>
                <div className="ss-pv-dock-app">Kapsula</div>
                <div className="ss-pv-dock-app">Диспетчер</div>
              </div>
              <div className="ss-pv-dock-tray">
                <span>РУС</span>
                <span>34%</span>
                <span>14:20</span>
              </div>
            </div>
          </div>
        </section>
      </div>

      {/* Single-Layer JSON Export / Import `file-dialog-modal` */}
      {jsonModalPresence.mounted && (() => {
        const jsonModalClosing =
          !jsonModalOpen ||
          jsonModalPresence.phase === 'closing' ||
          jsonModalPresence.phase === 'hidden';
        return (
        <div
          className="ss-modal-backdrop"
          data-phase={jsonModalPresence.phase}
          role="dialog"
          aria-modal="true"
          aria-label="Экспорт и импорт профиля темы"
          onClick={() => {
            if (!jsonModalClosing) setJsonModalOpen(false);
          }}
        >
          <div
            className="ss-modal-box"
            data-phase={jsonModalPresence.phase}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="ss-card-head">
              <h3 className="ss-card-title">Профиль темы экосистемы (theme.json)</h3>
              <button
                type="button"
                className="ss-btn ss-btn-ghost ss-btn-sm"
                disabled={jsonModalClosing}
                onClick={() => {
                  if (!jsonModalClosing) setJsonModalOpen(false);
                }}
              >
                Закрыть
              </button>
            </div>

            <textarea
              className="ss-json-area"
              value={jsonText}
              disabled={jsonModalClosing}
              onChange={(e) => {
                setJsonText(e.target.value);
                if (jsonError) setJsonError(null);
              }}
              spellCheck={false}
              aria-label="JSON профиля темы"
            />

            {jsonError && (
              <div className="ss-inline-err" role="alert">
                {jsonError}
              </div>
            )}

            <input
              ref={fileInputRef}
              type="file"
              accept=".json,application/json"
              style={{ display: 'none' }}
              onChange={(e) => void handleWebFileSelected(e)}
            />

            <div className="ss-modal-foot">
              <div className="ss-modal-foot-group">
                <button
                  type="button"
                  className="ss-btn ss-btn-sm"
                  disabled={busyAction !== null || jsonModalClosing}
                  onClick={() => void handleImportFromFile()}
                >
                  <UploadIcon className="ic12" />
                  <span>Из файла…</span>
                </button>
                <button
                  type="button"
                  className="ss-btn ss-btn-sm"
                  disabled={busyAction !== null || jsonModalClosing}
                  onClick={() => void handleExportToFile()}
                >
                  <DownloadIcon className="ic12" />
                  <span>В файл…</span>
                </button>
                <button
                  type="button"
                  className="ss-btn ss-btn-sm"
                  disabled={jsonModalClosing}
                  onClick={() => void handleCopyJson()}
                >
                  <CopyIcon className="ic12" />
                  <span>Копировать</span>
                </button>
              </div>

              <button
                type="button"
                className="ss-btn ss-btn-primary ss-btn-sm"
                disabled={busyAction !== null || jsonModalClosing}
                onClick={() => void handleApplyJsonText()}
              >
                Применить JSON
              </button>
            </div>
          </div>
        </div>
        );
      })()}

      {/* Undoable Reset & Status Toast */}
      {toastPresence.mounted && retainedToast && (
        <div
          className="ss-toast"
          data-phase={toastPresence.phase}
          role="status"
          aria-live="polite"
        >
          <span className="ss-status-dot" aria-hidden="true" />
          <span>{retainedToast.message}</span>
          {retainedToast.undoSnapshot && (
            <button
              type="button"
              className="ss-toast-undo"
              disabled={busyAction !== null || toast === null}
              onClick={() => void handleUndoReset()}
            >
              Отменить
            </button>
          )}
        </div>
      )}
    </div>
  );
};
