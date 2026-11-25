import React, { useEffect, useState } from 'react';
import '../../styles/osd.css';
import { getOsdState, isTauri, onEvent, type OsdPayload } from '../../lib/ipc';
import {
  clampOsdLevel,
  clampOsdRatio,
  createBrowserPreviewOsdPayload,
  formatOsdAriaLabel,
  formatOsdReadout,
  INITIAL_OSD_VIEW_STATE,
  isTopOsdPosition,
  reduceOsdHidden,
  reduceOsdHideStart,
  reduceOsdShow,
  type OsdViewState,
} from '../../lib/osdLogic';

export interface OsdViewProps {
  /** Optional deterministic payload override used in SSR/Vitest verification. */
  initialPayload?: OsdPayload;
}

const VolumeOsdGlyph: React.FC<{ level: number; muted: boolean }> = ({ level, muted }) => (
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
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
    {muted ? (
      <>
        <line x1="22" y1="9" x2="16" y2="15" />
        <line x1="16" y1="9" x2="22" y2="15" />
      </>
    ) : level <= 0 ? (
      <path d="M15 10.5a2.5 2.5 0 0 1 0 3" opacity="0.45" />
    ) : level < 50 ? (
      <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
    ) : (
      <>
        <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
        <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
      </>
    )}
  </svg>
);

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

const MediaFallbackGlyph: React.FC = () => (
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
    <path d="M9 18V6l11-2v12" />
    <circle cx="6.5" cy="18" r="2.5" />
    <circle cx="17.5" cy="16" r="2.5" />
  </svg>
);

const MediaPlaybackGlyph: React.FC<{ playing: boolean }> = ({ playing }) =>
  playing ? (
    <svg
      width="12"
      height="12"
      viewBox="0 0 16 16"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M4.2 2.8a.75.75 0 0 1 1.13-.65l8 5.2a.75.75 0 0 1 0 1.26l-8 5.2A.75.75 0 0 1 4.2 13.2V2.8Z" />
    </svg>
  ) : (
    <svg
      width="12"
      height="12"
      viewBox="0 0 16 16"
      fill="currentColor"
      aria-hidden="true"
    >
      <rect x="3.5" y="2.5" width="3" height="11" rx="0.9" />
      <rect x="9.5" y="2.5" width="3" height="11" rx="0.9" />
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
    const unlisteners: Array<() => void> = [];

    void getOsdState()
      .then((snap) => {
        if (active && snap) {
          setState((prev) => reduceOsdShow(prev, snap));
        }
      })
      .catch(() => {});

    void onEvent<OsdPayload>('osd-show', (payload) => {
      if (active && payload) {
        setState((prev) => reduceOsdShow(prev, payload));
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<{ gen?: number }>('osd-hide', (ev) => {
      if (active && ev && typeof ev.gen === 'number') {
        setState((prev) => reduceOsdHideStart(prev, ev.gen!));
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    void onEvent<{ gen?: number }>('osd-hidden', (ev) => {
      if (active) {
        const gen = ev && typeof ev.gen === 'number' ? ev.gen : undefined;
        setState((prev) => reduceOsdHidden(prev, gen));
      }
    }).then((fn) => {
      if (!active) fn();
      else unlisteners.push(fn);
    });

    return () => {
      active = false;
      for (const unlisten of unlisteners) unlisten();
    };
  }, [tauriEnv, initialPayload]);

  const payload = state.payload;
  if (!payload || state.phase === 'hidden') {
    return <div className="osd-root shell-osd-root" data-shell-window="osd" data-phase="hidden" />;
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
      className="osd-root shell-osd-root"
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
        {(payload.category === 'volume' || payload.category === 'brightness') && (
          <>
            <span className="osd-icon">
              {payload.category === 'volume' ? (
                <VolumeOsdGlyph level={clampOsdLevel(payload.level)} muted={isMuted} />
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
                  <MediaFallbackGlyph />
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
              <MediaPlaybackGlyph playing={Boolean(payload.active)} />
            </span>
          </>
        )}
      </div>
    </div>
  );
};
