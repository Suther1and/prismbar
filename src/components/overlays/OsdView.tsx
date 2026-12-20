import React, { useEffect, useId, useState } from 'react';
import {
  getOsdState,
  isTauri,
  subscribeWindowEvents,
  type OsdPayload,
  type WindowVisibilityEvent,
} from '../../lib/ipc';
import { shouldApplyWindowVisibility } from '../../lib/shellHostLogic';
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
  resolveOsdLayoutFlagId,
  type OsdLayoutFlagId,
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

const OsdLayoutFlagSvg: React.FC<{ id: OsdLayoutFlagId }> = ({ id }) => {
  const uid = useId();
  const clipId = `osd-flag-clip-${uid}`;

  const renderArtwork = () => {
    switch (id) {
      case 'ru':
        return (
          <>
            <rect width="24" height="5.34" y="0" fill="#F2F4F8" />
            <rect width="24" height="5.34" y="5.33" fill="#1E5BC6" />
            <rect width="24" height="5.34" y="10.66" fill="#D52B1E" />
          </>
        );
      case 'us':
        return (
          <>
            <rect width="24" height="16" fill="#F2F4F8" />
            <rect width="24" height="2.29" y="0" fill="#C92A37" />
            <rect width="24" height="2.29" y="4.57" fill="#C92A37" />
            <rect width="24" height="2.29" y="9.14" fill="#C92A37" />
            <rect width="24" height="2.29" y="13.71" fill="#C92A37" />
            <rect width="10.5" height="9.14" x="0" y="0" fill="#1D3E8A" />
            <circle cx="3" cy="2.6" r="0.8" fill="#F2F4F8" />
            <circle cx="7.4" cy="2.6" r="0.8" fill="#F2F4F8" />
            <circle cx="5.2" cy="4.6" r="0.8" fill="#F2F4F8" />
            <circle cx="3" cy="6.6" r="0.8" fill="#F2F4F8" />
            <circle cx="7.4" cy="6.6" r="0.8" fill="#F2F4F8" />
          </>
        );
      case 'gb':
        return (
          <>
            <rect width="24" height="16" fill="#0A286E" />
            <path d="M0 0L24 16M24 0L0 16" stroke="#F2F4F8" strokeWidth="3.2" />
            <path d="M0 0L24 16M24 0L0 16" stroke="#C8102E" strokeWidth="1.4" />
            <path d="M12 0V16M0 8H24" stroke="#F2F4F8" strokeWidth="4.6" />
            <path d="M12 0V16M0 8H24" stroke="#C8102E" strokeWidth="2.6" />
          </>
        );
      case 'ua':
        return (
          <>
            <rect width="24" height="8" y="0" fill="#0B61C7" />
            <rect width="24" height="8" y="8" fill="#F2C811" />
          </>
        );
      case 'de':
        return (
          <>
            <rect width="24" height="5.34" y="0" fill="#16171C" />
            <rect width="24" height="5.34" y="5.33" fill="#D01919" />
            <rect width="24" height="5.34" y="10.66" fill="#F3C316" />
          </>
        );
      case 'fr':
        return (
          <>
            <rect width="8" height="16" x="0" fill="#104AA8" />
            <rect width="8" height="16" x="8" fill="#F2F4F8" />
            <rect width="8" height="16" x="16" fill="#DF2C32" />
          </>
        );
      case 'es':
        return (
          <>
            <rect width="24" height="4" y="0" fill="#C61A28" />
            <rect width="24" height="8" y="4" fill="#F5C018" />
            <rect width="24" height="4" y="12" fill="#C61A28" />
            <rect x="6" y="6" width="3" height="4" rx="0.8" fill="#A62229" />
          </>
        );
      case 'pl':
        return (
          <>
            <rect width="24" height="8" y="0" fill="#F2F4F8" />
            <rect width="24" height="8" y="8" fill="#D51E3D" />
          </>
        );
      case 'kz':
        return (
          <>
            <rect width="24" height="16" fill="#0FA7C6" />
            <rect width="2.4" height="12" x="1.8" y="2" rx="0.6" fill="#F6C41E" />
            <circle cx="13.2" cy="8" r="3" fill="#F6C41E" />
          </>
        );
      case 'by':
        return (
          <>
            <rect width="24" height="10.7" y="0" fill="#CF242F" />
            <rect width="24" height="5.3" y="10.7" fill="#0B7B3F" />
            <rect width="3.2" height="16" x="0" fill="#F2F4F8" />
            <rect width="1.2" height="16" x="1" fill="#CF242F" opacity="0.65" />
          </>
        );
      case 'it':
        return (
          <>
            <rect width="8" height="16" x="0" fill="#0E8C45" />
            <rect width="8" height="16" x="8" fill="#F2F4F8" />
            <rect width="8" height="16" x="16" fill="#CE2834" />
          </>
        );
      case 'tr':
        return (
          <>
            <rect width="24" height="16" fill="#D61923" />
            <circle cx="9.8" cy="8" r="3.9" fill="#F2F4F8" />
            <circle cx="10.9" cy="8" r="3.1" fill="#D61923" />
            <circle cx="14.6" cy="8" r="1.15" fill="#F2F4F8" />
          </>
        );
      case 'jp':
        return (
          <>
            <rect width="24" height="16" fill="#F2F4F8" />
            <circle cx="12" cy="8" r="4.1" fill="#BC0E2C" />
          </>
        );
      case 'cn':
        return (
          <>
            <rect width="24" height="16" fill="#D7261B" />
            <circle cx="6.2" cy="5.2" r="2.2" fill="#F7D424" />
            <circle cx="10.2" cy="3.1" r="0.7" fill="#F7D424" />
            <circle cx="11.3" cy="5.1" r="0.7" fill="#F7D424" />
            <circle cx="10.5" cy="7.3" r="0.7" fill="#F7D424" />
          </>
        );
      case 'kr':
        return (
          <>
            <rect width="24" height="16" fill="#F2F4F8" />
            <path d="M12 4.2A3.8 3.8 0 0 1 12 11.8A1.9 1.9 0 0 1 12 8A1.9 1.9 0 0 0 12 4.2Z" fill="#C92A38" />
            <path d="M12 11.8A3.8 3.8 0 0 1 12 4.2A1.9 1.9 0 0 0 12 8A1.9 1.9 0 0 1 12 11.8Z" fill="#10469A" />
            <line x1="4" y1="5" x2="6.2" y2="2.8" stroke="#1E2028" strokeWidth="1.2" />
            <line x1="17.8" y1="2.8" x2="20" y2="5" stroke="#1E2028" strokeWidth="1.2" />
            <line x1="4" y1="11" x2="6.2" y2="13.2" stroke="#1E2028" strokeWidth="1.2" />
            <line x1="17.8" y1="13.2" x2="20" y2="11" stroke="#1E2028" strokeWidth="1.2" />
          </>
        );
    }
  };

  return (
    <svg width="24" height="16" viewBox="0 0 24 16" fill="none" aria-hidden="true">
      <defs>
        <clipPath id={clipId}>
          <rect x="0.5" y="0.5" width="23" height="15" rx="2.5" />
        </clipPath>
      </defs>
      <g clipPath={`url(#${clipId})`}>{renderArtwork()}</g>
      <rect
        x="0.5"
        y="0.5"
        width="23"
        height="15"
        rx="2.5"
        fill="none"
        stroke="rgba(0, 0, 0, 0.56)"
        strokeWidth="1"
      />
    </svg>
  );
};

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
      {
        event: 'window-visibility',
        handler: (payload) => {
          const vis = payload as WindowVisibilityEvent | null | undefined;
          if (shouldApplyWindowVisibility('osd', vis) && vis?.visible === false) {
            setState((prev) => reduceOsdHidden(prev));
          }
        },
      },
    ]);

    return () => {
      active = false;
      unlistenAll();
    };
  }, [tauriEnv, initialPayload]);

  const payload = state.payload;
  if (
    !payload ||
    state.phase === 'hidden' ||
    (payload.category === 'media' && !(payload.label ?? '').trim())
  ) {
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
            {(() => {
              const flagId = resolveOsdLayoutFlagId(readout);
              return flagId ? (
                <span
                  className="osd-flag-badge"
                  data-layout-code={readout}
                  data-flag-id={flagId}
                  aria-hidden="true"
                >
                  <OsdLayoutFlagSvg id={flagId} />
                </span>
              ) : (
                <span className="osd-keycap">{readout}</span>
              );
            })()}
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
