import React, { useEffect, useState } from 'react';
import { getOsdState, isTauri, subscribeWindowEvents, type OsdPayload } from '../../lib/ipc';
import {
  clampOsdLevel,
  clampOsdRatio,
  createBrowserPreviewOsdPayload,
  formatOsdAriaLabel,
  formatOsdReadout,
  INITIAL_OSD_VIEW_STATE,
  isBarOsdCategory,
  isTopOsdPosition,
  reduceOsdHidden,
  reduceOsdHideStart,
  reduceOsdShow,
  type OsdViewState,
} from '../../lib/osdLogic';
import { MusicNoteIcon, PauseIcon, PlaySmallIcon, VolIcon } from '../Icons';

export interface OsdViewProps {
  /** Optional deterministic payload override used in SSR/Vitest verification. */
  initialPayload?: OsdPayload;
}

const BrightnessOsdGlyph: React.FC = () => (
  <svg
    width="18"
    height="18"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <circle cx="12" cy="12" r="4" />
    <line x1="12" y1="2.5" x2="12" y2="5" />
    <line x1="12" y1="19" x2="12" y2="21.5" />
    <line x1="4.93" y1="4.93" x2="6.7" y2="6.7" />
    <line x1="17.3" y1="17.3" x2="19.07" y2="19.07" />
    <line x1="2.5" y1="12" x2="5" y2="12" />
    <line x1="19" y1="12" x2="21.5" y2="12" />
    <line x1="4.93" y1="19.07" x2="6.7" y2="17.3" />
    <line x1="17.3" y1="6.7" x2="19.07" y2="4.93" />
  </svg>
);

const LayoutOsdGlyph: React.FC = () => (
  <svg
    width="18"
    height="18"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <circle cx="12" cy="12" r="9" />
    <line x1="3" y1="12" x2="21" y2="12" />
    <path d="M12 3a13.5 13.5 0 0 1 3.6 9A13.5 13.5 0 0 1 12 21a13.5 13.5 0 0 1-3.6-9A13.5 13.5 0 0 1 12 3Z" />
  </svg>
);

const LockKeyOsdGlyph: React.FC<{ lockKey?: string | null }> = ({ lockKey }) =>
  lockKey === 'num' ? (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <rect x="3.5" y="3.5" width="17" height="17" rx="3.5" />
      <line x1="9" y1="8.5" x2="9" y2="15.5" />
      <line x1="15" y1="8.5" x2="15" y2="15.5" />
      <line x1="7.5" y1="10.5" x2="16.5" y2="10.5" />
      <line x1="7.5" y1="13.5" x2="16.5" y2="13.5" />
    </svg>
  ) : (
    <svg
      width="18"
      height="18"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M12 4.5L5.5 12h4v4h5v-4h4L12 4.5Z" />
      <line x1="7.5" y1="19.5" x2="16.5" y2="19.5" />
    </svg>
  );

export const OsdView: React.FC<OsdViewProps> = ({ initialPayload }) => {
  const tauriEnv = isTauri();
  const [state, setState] = useState<OsdViewState>(() => {
    if (initialPayload) {
      return reduceOsdShow(INITIAL_OSD_VIEW_STATE, initialPayload);
    }
    if (!tauriEnv) {
      const search = typeof window !== 'undefined' ? window.location.search : '';
      return reduceOsdShow(INITIAL_OSD_VIEW_STATE, createBrowserPreviewOsdPayload(search));
    }
    return INITIAL_OSD_VIEW_STATE;
  });
  const [failedThumbSrc, setFailedThumbSrc] = useState<string | null>(null);

  useEffect(() => {
    if (!tauriEnv || initialPayload) return;
    let active = true;

    void getOsdState()
      .then((snap) => {
        if (active && snap) {
          setState((prev) => reduceOsdShow(prev, snap));
        }
      })
      .catch(() => {});

    const unlistenAll = subscribeWindowEvents([
      {
        event: 'osd-show',
        handler: (payload) => {
          if (payload) {
            setState((prev) => reduceOsdShow(prev, payload as OsdPayload));
          }
        },
      },
      {
        event: 'osd-hide',
        handler: (payload) => {
          const ev = payload as { gen?: number } | null | undefined;
          if (ev && typeof ev.gen === 'number') {
            setState((prev) => reduceOsdHideStart(prev, ev.gen!));
          }
        },
      },
      {
        event: 'osd-hidden',
        handler: (payload) => {
          const ev = payload as { gen?: number } | null | undefined;
          const gen = ev && typeof ev.gen === 'number' ? ev.gen : undefined;
          setState((prev) => reduceOsdHidden(prev, gen));
        },
      },
    ]);

    return () => {
      active = false;
      unlistenAll();
    };
  }, [tauriEnv, initialPayload]);

  const payload = state.payload;
  if (!payload || state.phase === 'hidden') {
    return <div className="osd-root" data-shell-window="osd" data-phase="hidden" />;
  }

  const isMedia = payload.category === 'media';
  const isMuted = payload.category === 'volume' && Boolean(payload.muted);
  const edge = isTopOsdPosition(payload.position) ? 'top' : 'bottom';
  const readout = formatOsdReadout(payload);
  const ariaLabel = formatOsdAriaLabel(payload);
  const ratio = clampOsdRatio(payload.level);
  const showCoverImg =
    isMedia && Boolean(payload.thumbnail) && payload.thumbnail !== failedThumbSrc;

  return (
    <div
      className="osd-root"
      data-shell-window="osd"
      data-phase={state.phase}
      data-edge={edge}
    >
      <div
        className={`osd-capsule${isMedia ? ' is-media' : ''}${isMuted ? ' is-muted' : ''}`}
        role="status"
        aria-live="polite"
        aria-label={ariaLabel}
        data-category={payload.category}
        data-phase={state.phase}
        data-edge={edge}
        data-position={payload.position ?? 'bottom-center'}
        data-muted={isMuted ? 'true' : 'false'}
      >
        {isBarOsdCategory(payload.category) && (
          <>
            <span className="osd-icon">
              {payload.category === 'volume' ? (
                <VolIcon level={clampOsdLevel(payload.level)} muted={isMuted} size={18} distinctZero />
              ) : (
                <BrightnessOsdGlyph />
              )}
            </span>
            <div className="osd-bar-track" aria-hidden="true">
              <div
                className={`osd-bar-fill${isMuted ? ' is-muted' : ''}`}
                style={{ transform: `scaleX(${ratio})` }}
              />
            </div>
            <span className={`osd-readout${isMuted ? ' is-muted' : ''}`}>{readout}</span>
          </>
        )}

        {payload.category === 'layout' && (
          <>
            <span className="osd-icon">
              <LayoutOsdGlyph />
            </span>
            <span className="osd-label">{payload.label || 'Раскладка'}</span>
            <span className="osd-keycap">{readout}</span>
          </>
        )}

        {payload.category === 'lock_keys' && (
          <>
            <span className={`osd-icon${payload.active ? ' is-active' : ''}`}>
              <LockKeyOsdGlyph lockKey={payload.lockKey} />
            </span>
            <span className="osd-label">{payload.label || 'Caps Lock'}</span>
            <span className={`osd-state-pill ${payload.active ? 'is-on' : 'is-off'}`}>
              {readout}
            </span>
          </>
        )}

        {isMedia && (
          <>
            <span className="osd-media-art" aria-hidden="true">
              {showCoverImg && payload.thumbnail ? (
                <img
                  className="osd-media-cover"
                  src={payload.thumbnail}
                  alt=""
                  draggable={false}
                  onError={() => setFailedThumbSrc(payload.thumbnail ?? null)}
                />
              ) : (
                <span className="osd-media-art-fallback">
                  <MusicNoteIcon size={18} />
                </span>
              )}
            </span>
            <span className="osd-media-meta">
              <span className="osd-media-title">{payload.label || 'Воспроизведение'}</span>
              {readout && <span className="osd-media-sub">{readout}</span>}
            </span>
            <span
              className={`osd-media-state${payload.active ? ' is-playing' : ''}`}
              aria-hidden="true"
            >
              {payload.active ? <PlaySmallIcon size={12} /> : <PauseIcon size={12} />}
            </span>
          </>
        )}
      </div>
    </div>
  );
};
