import React, { useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  resolveChartCrosshair,
  type PerformanceChartSeries,
} from '../../lib/taskManagerLogic';

export interface PerformanceChartCardProps {
  series: PerformanceChartSeries;
  subtitle?: string | null;
  windowVisible?: boolean;
  rightSlot?: React.ReactNode;
}

/**
 * Interactive 60-second Architectural Obsidian SVG area chart (`perf-chart-card`, `DESIGN.md`).
 * Renders `1.5px` stroke primary + optional secondary dashed/muted series, subtle gridlines,
 * Y-axis scale ticks, `60 с -> Сейчас` time axis, vertical hover crosshair, marker dot(s),
 * and a strictly bounds-clamped tabular tooltip. Clears cleanly on `mouseleave` and window hide.
 */
export const PerformanceChartCard: React.FC<PerformanceChartCardProps> = ({
  series,
  subtitle,
  windowVisible = true,
  rightSlot,
}) => {
  const gradId = useId().replace(/:/g, '');
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const [hoverRelX, setHoverRelX] = useState<number | null>(null);
  const [containerWidth, setContainerWidth] = useState<number>(600);

  // Clear hover crosshair on window hide or subsystem switch
  useEffect(() => {
    if (!windowVisible) {
      setHoverRelX(null);
    }
  }, [windowVisible]);

  useEffect(() => {
    setHoverRelX(null);
  }, [series.subsystem, series.title]);

  const crosshair = useMemo(() => {
    if (hoverRelX === null) return null;
    return resolveChartCrosshair(series, hoverRelX, containerWidth, 168);
  }, [containerWidth, hoverRelX, series]);

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = wrapRef.current;
    if (!el || series.points.length === 0) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    setContainerWidth(rect.width);
    const rel = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    setHoverRelX(rel);
  };

  return (
    <section className="tm-card tm-perf-chart-card" aria-label={series.title}>
      <div className="tm-card-head">
        <div className="tm-perf-chart-titles">
          <span className="tm-card-title">{series.title}</span>
          {subtitle && <span className="tm-card-sub tm-mono">{subtitle}</span>}
        </div>
        <div className="tm-perf-chart-readouts">
          <span className="tm-perf-legend-item">
            <span className="tm-perf-dot is-primary" aria-hidden="true" />
            <span className="tm-perf-legend-k">{series.primaryLabel}</span>
            <span className="tm-mono tm-perf-legend-v is-primary">{series.currentLabel}</span>
          </span>
          {series.secondaryLabel && series.secondaryCurrentLabel && (
            <span className="tm-perf-legend-item">
              <span className="tm-perf-dot is-secondary" aria-hidden="true" />
              <span className="tm-perf-legend-k">{series.secondaryLabel}</span>
              <span className="tm-mono tm-perf-legend-v">{series.secondaryCurrentLabel}</span>
            </span>
          )}
          {rightSlot}
        </div>
      </div>

      <div
        ref={wrapRef}
        className="tm-perf-chart-wrap"
        onPointerMove={handlePointerMove}
        onPointerLeave={() => setHoverRelX(null)}
        data-testid="perf-chart-wrap"
      >
        {/* Y-axis scale ticks */}
        <div className="tm-perf-y-ticks" aria-hidden="true">
          {series.yTicks.map((t, idx) => (
            <span key={`${t.label}-${idx}`} className="tm-mono tm-perf-y-tick">
              {t.label}
            </span>
          ))}
        </div>

        <svg
          className="tm-perf-svg"
          width="100%"
          height="100%"
          viewBox={`0 0 ${series.width} ${series.height}`}
          preserveAspectRatio="none"
          role="img"
          aria-label={`${series.title}: ${series.currentLabel}`}
        >
          <defs>
            <linearGradient id={`perfFill-${gradId}`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--accent, #d95826)" stopOpacity="0.22" />
              <stop offset="100%" stopColor="var(--accent, #d95826)" stopOpacity="0.0" />
            </linearGradient>
          </defs>

          {/* Subtle horizontal gridlines */}
          {series.yTicks.map((t, idx) => (
            <line
              key={`grid-${idx}`}
              x1="0"
              y1={t.y}
              x2={series.width}
              y2={t.y}
              stroke="rgba(244, 244, 246, 0.06)"
              strokeWidth="1"
              vectorEffect="non-scaling-stroke"
            />
          ))}

          {/* Secondary dashed/muted series */}
          {series.secondaryLinePath && (
            <path
              d={series.secondaryLinePath}
              fill="none"
              stroke="var(--info, #38bdf8)"
              strokeOpacity="0.72"
              strokeWidth="1.5"
              strokeDasharray="4 3"
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
          )}

          {/* Primary area + 1.5px stroke */}
          {series.areaPath && (
            <path d={series.areaPath} fill={`url(#perfFill-${gradId})`} />
          )}
          {series.linePath && (
            <path
              d={series.linePath}
              fill="none"
              stroke="var(--accent, #d95826)"
              strokeWidth="1.5"
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
          )}

          {/* Vertical hover crosshair hairline */}
          {crosshair && (
            <line
              x1={crosshair.point.x}
              y1="0"
              x2={crosshair.point.x}
              y2={series.height}
              stroke="rgba(244, 244, 246, 0.28)"
              strokeWidth="1"
              vectorEffect="non-scaling-stroke"
            />
          )}
        </svg>

        {/* Crisp non-distorted point markers rendered in CSS pixel space so aspect ratio stays circular */}
        {crosshair && (
          <>
            <span
              className="tm-perf-marker is-primary"
              aria-hidden="true"
              style={{
                left: `${(crosshair.point.x / series.width) * 100}%`,
                top: `${(crosshair.point.y / series.height) * 100}%`,
              }}
            />
            {crosshair.point.secondaryY !== null && (
              <span
                className="tm-perf-marker is-secondary"
                aria-hidden="true"
                style={{
                  left: `${(crosshair.point.x / series.width) * 100}%`,
                  top: `${(crosshair.point.secondaryY / series.height) * 100}%`,
                }}
              />
            )}

            <div
              className="tm-perf-tooltip"
              role="status"
              style={{ left: `${crosshair.tooltipLeftPx}px` }}
              data-testid="perf-chart-tooltip"
            >
              <span className="tm-perf-tooltip-time tm-mono">{crosshair.point.ageLabel}</span>
              <span className="tm-perf-tooltip-row">
                <span className="tm-perf-tooltip-k">{series.primaryLabel}</span>
                <span className="tm-mono tm-perf-tooltip-v">
                  {crosshair.point.primaryFormatted}
                </span>
              </span>
              {series.secondaryLabel && crosshair.point.secondaryFormatted && (
                <span className="tm-perf-tooltip-row">
                  <span className="tm-perf-tooltip-k">{series.secondaryLabel}</span>
                  <span className="tm-mono tm-perf-tooltip-v is-secondary">
                    {crosshair.point.secondaryFormatted}
                  </span>
                </span>
              )}
            </div>
          </>
        )}
      </div>

      <div className="tm-perf-time-axis tm-mono" aria-hidden="true">
        <span>60 с</span>
        <span>30 с</span>
        <span>Сейчас</span>
      </div>
    </section>
  );
};
