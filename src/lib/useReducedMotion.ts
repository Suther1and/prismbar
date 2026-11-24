import { useEffect, useState } from 'react';

export type MotionMode = 'normal' | 'reduced' | 'none';

export interface ResolvedSurfaceMotion {
  mode: MotionMode;
  durationMs: number;
  opacityOnly: boolean;
}

const REDUCED_MOTION_QUERY = '(prefers-reduced-motion: reduce)';

export function getOsReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  try {
    return window.matchMedia(REDUCED_MOTION_QUERY).matches;
  } catch {
    return false;
  }
}

export function getThemeMotionPreset(): 'fluid_spring' | 'snappy' | 'none' {
  if (typeof document === 'undefined') {
    return 'fluid_spring';
  }
  const raw = document.documentElement?.dataset?.motion;
  if (raw === 'none' || raw === 'snappy' || raw === 'fluid_spring') {
    return raw;
  }
  return 'fluid_spring';
}

export function getMotionDurationScale(): number {
  if (typeof document === 'undefined') {
    return 1;
  }
  const raw = document.documentElement?.style?.getPropertyValue('--motion-duration-scale')?.trim();
  const parsed = raw ? Number.parseFloat(raw) : Number.NaN;
  if (Number.isFinite(parsed) && parsed >= 0) {
    return Math.min(2, parsed);
  }
  return getThemeMotionPreset() === 'none' ? 0 : 1;
}

/**
 * Resolves the active PrismBar motion mode (`EXPERIENCE.md` & `AD-8`):
 * - `'none'` when `theme.json` sets `motion.preset === "none"` (`0ms` instant transitions).
 * - `'reduced'` when the OS reports `prefers-reduced-motion: reduce` (`80ms` opacity-only crossfade).
 * - `'normal'` otherwise (full spring motion scaled by `--motion-duration-scale`).
 */
export function getMotionModeSnapshot(): MotionMode {
  if (getThemeMotionPreset() === 'none') {
    return 'none';
  }
  if (getOsReducedMotion()) {
    return 'reduced';
  }
  return 'normal';
}

export function getReducedMotionSnapshot(): boolean {
  return getMotionModeSnapshot() !== 'normal';
}

/**
 * Computes effective WAAPI / DComp duration and whether transform springs must be replaced
 * by an opacity-only transition.
 */
export function resolveSurfaceMotion(
  baseDurationMs: number,
  mode: MotionMode = getMotionModeSnapshot(),
  durationScale: number = getMotionDurationScale(),
): ResolvedSurfaceMotion {
  const safeBase = Number.isFinite(baseDurationMs) && baseDurationMs > 0 ? baseDurationMs : 0;
  if (mode === 'none') {
    return { mode, durationMs: 0, opacityOnly: true };
  }
  if (mode === 'reduced') {
    return {
      mode,
      durationMs: Math.min(80, safeBase),
      opacityOnly: true,
    };
  }
  const safeScale = Number.isFinite(durationScale) && durationScale >= 0 ? Math.min(2, durationScale) : 1;
  const scaled = Math.max(0, Math.round(safeBase * safeScale));
  return {
    mode,
    durationMs: scaled,
    opacityOnly: scaled === 0,
  };
}

export function useMotionMode(): MotionMode {
  const [mode, setMode] = useState<MotionMode>(() => getMotionModeSnapshot());

  useEffect(() => {
    const sync = () => setMode(getMotionModeSnapshot());
    sync();

    let mql: MediaQueryList | null = null;
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      try {
        mql = window.matchMedia(REDUCED_MOTION_QUERY);
        if (typeof mql.addEventListener === 'function') {
          mql.addEventListener('change', sync);
        } else if (typeof mql.addListener === 'function') {
          mql.addListener(sync);
        }
      } catch {
        mql = null;
      }
    }

    let observer: MutationObserver | null = null;
    if (
      typeof document !== 'undefined' &&
      document.documentElement &&
      typeof MutationObserver === 'function'
    ) {
      observer = new MutationObserver(sync);
      observer.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['data-motion'],
      });
    }

    return () => {
      if (mql) {
        if (typeof mql.removeEventListener === 'function') {
          mql.removeEventListener('change', sync);
        } else if (typeof mql.removeListener === 'function') {
          mql.removeListener(sync);
        }
      }
      if (observer) {
        observer.disconnect();
      }
    };
  }, []);

  return mode;
}

export function useReducedMotion(): boolean {
  return useMotionMode() !== 'normal';
}
