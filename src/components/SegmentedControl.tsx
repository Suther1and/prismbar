import React, { useCallback, useLayoutEffect, useRef, useState } from 'react';

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  title?: string;
  disabled?: boolean;
}

export interface SegmentedControlProps<T extends string> {
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  disabled?: boolean;
  compact?: boolean;
  className?: string;
}

interface ThumbRect {
  x: number;
  width: number;
  ready: boolean;
}

/**
 * Architectural Obsidian sliding-thumb segmented control (`DESIGN.md` & `EXPERIENCE.md`).
 * Glides smoothly (`170ms` `--k-ease-out`) strictly on user selection changes; snaps
 * cleanly without flying on initial hydration or container resize.
 */
export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  disabled = false,
  compact = false,
  className = '',
}: SegmentedControlProps<T>): React.ReactElement {
  const trackRef = useRef<HTMLDivElement>(null);
  const btnRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [thumb, setThumb] = useState<ThumbRect>({ x: 0, width: 0, ready: false });
  const [animateThumb, setAnimateThumb] = useState(false);

  const activeIdx = Math.max(
    0,
    options.findIndex((opt) => opt.value === value),
  );
  const activeIdxRef = useRef(activeIdx);
  activeIdxRef.current = activeIdx;
  const thumbReadyRef = useRef(false);
  const lastTrackWidthRef = useRef(0);

  const measure = useCallback((allowAnimate: boolean) => {
    const track = trackRef.current;
    const btn = btnRefs.current[activeIdxRef.current];
    if (!track || !btn) return;
    const trackRect = track.getBoundingClientRect();
    const btnRect = btn.getBoundingClientRect();
    if (trackRect.width <= 0 || btnRect.width <= 0) return;
    lastTrackWidthRef.current = Math.round(trackRect.width);
    const x = Math.round(btnRect.left - trackRect.left - track.clientLeft - 3);
    const width = Math.round(btnRect.width);
    thumbReadyRef.current = true;
    setAnimateThumb(allowAnimate);
    setThumb((prev) =>
      prev.ready && prev.x === x && prev.width === width
        ? prev
        : { x, width, ready: true },
    );
  }, []);

  useLayoutEffect(() => {
    measure(thumbReadyRef.current);
  }, [activeIdx, options.length, measure]);

  useLayoutEffect(() => {
    const track = trackRef.current;
    if (!track || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => {
      const nextWidth = Math.round(track.getBoundingClientRect().width);
      if (nextWidth <= 0 || nextWidth === lastTrackWidthRef.current) return;
      measure(false);
    });
    ro.observe(track);
    return () => ro.disconnect();
  }, [measure]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (disabled || options.length === 0) return;
    const step =
      e.key === 'ArrowRight' || e.key === 'ArrowDown'
        ? 1
        : e.key === 'ArrowLeft' || e.key === 'ArrowUp'
          ? -1
          : 0;
    if (step !== 0) {
      e.preventDefault();
      e.stopPropagation();
      for (let offset = 1; offset <= options.length; offset += 1) {
        const nextIdx = (activeIdx + step * offset + options.length) % options.length;
        const candidate = options[nextIdx];
        if (candidate && !candidate.disabled) {
          onChange(candidate.value);
          btnRefs.current[nextIdx]?.focus();
          break;
        }
      }
      return;
    }
    if (e.key === 'Home') {
      e.preventDefault();
      e.stopPropagation();
      const first = options.findIndex((o) => !o.disabled);
      if (first >= 0) {
        onChange(options[first].value);
        btnRefs.current[first]?.focus();
      }
    } else if (e.key === 'End') {
      e.preventDefault();
      e.stopPropagation();
      for (let i = options.length - 1; i >= 0; i -= 1) {
        if (!options[i].disabled) {
          onChange(options[i].value);
          btnRefs.current[i]?.focus();
          break;
        }
      }
    }
  };

  const cls = `k-seg-control${compact ? ' is-compact' : ''}${className ? ` ${className}` : ''}`;

  return (
    <div
      ref={trackRef}
      className={cls}
      role="radiogroup"
      aria-label={ariaLabel}
      aria-disabled={disabled || undefined}
      onKeyDown={handleKeyDown}
    >
      <div
        className={`k-seg-thumb${animateThumb ? ' is-animated' : ''}`}
        aria-hidden="true"
        style={
          thumb.ready
            ? {
                width: `${thumb.width}px`,
                transform: `translate3d(${thumb.x}px, 0, 0)`,
                opacity: 1,
              }
            : { opacity: 0 }
        }
      />
      {options.map((opt, idx) => {
        const isActive = opt.value === value;
        const isOptDisabled = disabled || Boolean(opt.disabled);
        return (
          <button
            key={opt.value}
            ref={(el) => {
              btnRefs.current[idx] = el;
            }}
            type="button"
            role="radio"
            aria-checked={isActive}
            tabIndex={isActive ? 0 : -1}
            disabled={isOptDisabled}
            title={opt.title ?? opt.label}
            className={`k-seg-btn${isActive ? ' active' : ''}`}
            onClick={() => {
              if (!isOptDisabled && opt.value !== value) {
                onChange(opt.value);
              }
            }}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}
