//! Smart UI-block detection (`Shift` / `Shift+Wheel`) from a frozen monitor frame (Blueprint §3.1, §3.3).
//!
//! Ported from Screenshotter's proven pixel-based edge + 1px divider + whitespace nested detector
//! (up to 8 edge levels plus optional inner whitespace content block). Pure CPU, zero Win32 calls.

use crate::coordinator::PixelRect;

/// Contrast step threshold as a percentage of darker side luminance plus an absolute floor,
/// so dark-theme adjacent surfaces (few luminance units apart) are caught without picking up
/// noise on bright backgrounds.
const EDGE_PCT: i32 = 6;
const EDGE_FLOOR: i32 = 5;

/// Continuation threshold along an already-started edge.
const KEEP_PCT: i32 = 3;
const KEEP_FLOOR: i32 = 3;

/// Anti-aliased edges blur across adjacent pixels, so compare across a 2px window.
const GAP: i32 = 2;

/// Minimum spacing between distinct edges on the same side (collapses 1px border double-edges).
const NEAR: i32 = 4;

/// Minimum contiguous run length along an edge so letters/icons are ignored.
const MIN_RUN: i32 = 10;

/// Minimum percentage of a side that must hold contrast to count as a real border.
const SOLID: i32 = 85;

/// Corner inset when checking side coverage (skips rounded corners).
const CORNER: i32 = 12;

/// Segment near each corner used to verify an edge reaches its corners.
const END: i32 = 14;

/// Minimum coverage percentage required within each corner segment.
const END_SOLID: i32 = 50;

/// Maximum number of probe points sampled along a side.
const PROBES: i32 = 96;

/// Maximum candidate edges collected per direction.
const MAX_EDGES: usize = 64;

/// Maximum edge-based nesting levels kept after logarithmic area thinning.
pub const MAX_LEVELS: usize = 8;

/// Maximum growth steps before thinning so tiny intermediate rows do not exhaust `MAX_LEVELS`.
const GROW_STEPS: usize = 48;

/// Luminance delta required to treat a row/column span as containing ink (text/icon/image).
const INK: i32 = 12;

/// Number of consecutive empty rows/columns treated as a whitespace separator between blocks.
const QUIET: i32 = 13;

/// Pixel scan budget for whitespace content detection (prevents scanning huge photographs).
const SCAN_CAP: i64 = 4_000_000;

/// Maximum side-settling iterations for a single candidate rectangle.
const SETTLE_STEPS: usize = 24;

/// Minimum pixel shift on at least one side for two nested levels to count as distinct.
const NOTICE: i32 = 8;

const LEFT: usize = 0;
const TOP: usize = 1;
const RIGHT: usize = 2;
const BOTTOM: usize = 3;

type Edges = [Vec<i32>; 4];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Vert,
    Horz,
}

/// Detected UI block rectangle in frame-local pixel coordinates (`x, y, w, h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl BlockRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_pixel_rect(r: PixelRect) -> Self {
        Self {
            x: r.left,
            y: r.top,
            w: r.width(),
            h: r.height(),
        }
    }

    pub fn to_pixel_rect(self) -> PixelRect {
        PixelRect::new(self.x, self.y, self.x + self.w, self.y + self.h)
    }

    pub const fn left(self) -> i32 {
        self.x
    }

    pub const fn top(self) -> i32 {
        self.y
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Borrowed top-down BGRA frame view for zero-copy smart block detection.
#[derive(Debug, Clone, Copy)]
pub struct FrameRef<'a> {
    pub px: &'a [u8],
    pub w: i32,
    pub h: i32,
}

impl<'a> FrameRef<'a> {
    pub fn new(px: &'a [u8], w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let needed = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        if px.len() < needed {
            return None;
        }
        Some(Self { px, w, h })
    }

    #[inline]
    fn lum(&self, x: i32, y: i32) -> i32 {
        let x = x.clamp(0, self.w - 1);
        let y = y.clamp(0, self.h - 1);
        let i = (y as usize * self.w as usize + x as usize) * 4;
        let (b, g, r) = (
            self.px[i] as i32,
            self.px[i + 1] as i32,
            self.px[i + 2] as i32,
        );
        (b * 29 + g * 150 + r * 77) >> 8
    }

    #[inline]
    fn at(&self, ax: Axis, a: i32, b: i32) -> i32 {
        match ax {
            Axis::Vert => self.lum(a, b),
            Axis::Horz => self.lum(b, a),
        }
    }

    /// Detects both surface luminance steps and 1px thin divider lines between matching surfaces.
    #[inline]
    fn step(&self, ax: Axis, a: i32, b: i32, pct: i32, floor: i32) -> bool {
        let lo = self.at(ax, a - GAP, b);
        let hi = self.at(ax, a + GAP - 1, b);
        let thr = |base: i32| floor.max(base * pct / 100);
        if (hi - lo).abs() >= thr(lo.min(hi)) {
            return true;
        }
        let l = self.at(ax, a - 1, b);
        let r = self.at(ax, a, b);
        let (out_dark, out_light) = (lo.min(hi), lo.max(hi));
        let (on_dark, on_light) = (l.min(r), l.max(r));
        on_light - out_light >= thr(out_light) || out_dark - on_dark >= thr(on_dark)
    }

    #[inline]
    fn is_edge(&self, ax: Axis, a: i32, b: i32) -> bool {
        self.step(ax, a, b, EDGE_PCT, EDGE_FLOOR)
    }

    #[inline]
    fn holds(&self, ax: Axis, a: i32, b: i32) -> bool {
        self.step(ax, a, b, KEEP_PCT, KEEP_FLOOR)
    }

    fn refine(&self, ax: Axis, a: i32, b: i32) -> i32 {
        let mut best = a;
        let mut top = -1;
        for k in (a - GAP + 1)..=(a + GAP - 1) {
            let d = (self.at(ax, k, b) - self.at(ax, k - 1, b)).abs();
            if d > top {
                top = d;
                best = k;
            }
        }
        best
    }

    fn long_enough(&self, ax: Axis, a: i32, b: i32, span: (i32, i32)) -> bool {
        let mut n = 1;
        let mut k = b - 1;
        while k >= span.0 && n < MIN_RUN && self.holds(ax, a, k) {
            k -= 1;
            n += 1;
        }
        let mut k = b + 1;
        while k < span.1 && n < MIN_RUN && self.holds(ax, a, k) {
            k += 1;
            n += 1;
        }
        n >= MIN_RUN
    }

    fn edges(&self, ax: Axis, b: i32, from: i32, stop: i32, span: (i32, i32)) -> Vec<i32> {
        let dir = if stop >= from { 1 } else { -1 };
        let mut out = Vec::new();
        let mut a = from;
        loop {
            a += dir;
            if (dir > 0 && a >= stop) || (dir < 0 && a <= stop) {
                return out;
            }
            if !self.is_edge(ax, a, b) {
                continue;
            }
            let at = self.refine(ax, a, b);
            let near = out.last().is_some_and(|p| (p - at).abs() < NEAR);
            if !near && self.long_enough(ax, at, b, span) {
                out.push(at);
                if out.len() >= MAX_EDGES {
                    return out;
                }
            }
            a += dir * GAP;
        }
    }

    fn covered(&self, ax: Axis, a: i32, span: (i32, i32)) -> bool {
        let inset = ((span.1 - span.0) / 8).clamp(0, CORNER);
        let span = (span.0 + inset, span.1 - inset);
        let len = span.1 - span.0;
        if len <= 0 {
            return false;
        }
        if len > END * 3 {
            for start in [span.0, span.1 - END] {
                let mut hit = 0;
                for b in start..start + END {
                    if self.holds(ax, a, b) {
                        hit += 1;
                    }
                }
                if hit * 100 < END * END_SOLID {
                    return false;
                }
            }
        }
        let stride = (len / PROBES).max(1);
        let total = (len + stride - 1) / stride;
        let want = (total * SOLID + 99) / 100;
        let mut hit = 0;
        let mut seen = 0;
        let mut b = span.0;
        while b < span.1 {
            if self.holds(ax, a, b) {
                hit += 1;
                if hit >= want {
                    return true;
                }
            }
            seen += 1;
            if hit + (total - seen) < want {
                return false;
            }
            b += stride;
        }
        hit >= want
    }

    fn inked(&self, ax: Axis, a: i32, span: (i32, i32)) -> bool {
        let mut b = span.0;
        while b + GAP < span.1 {
            if (self.at(ax, a, b + GAP) - self.at(ax, a, b)).abs() >= INK {
                return true;
            }
            b += 1;
        }
        false
    }

    fn run_to(
        &self,
        ax: Axis,
        a: i32,
        stop: i32,
        dir: i32,
        span: (i32, i32),
        budget: &mut i64,
    ) -> Option<i32> {
        let width = (span.1 - span.0).max(1) as i64;
        let mut last = None;
        let mut quiet = 0;
        let mut k = a;
        loop {
            if *budget <= 0 {
                break;
            }
            if (dir > 0 && k > stop) || (dir < 0 && k < stop) {
                break;
            }
            *budget -= width;
            if self.inked(ax, k, span) {
                quiet = 0;
                last = Some(k);
            } else {
                quiet += 1;
                if quiet >= QUIET {
                    break;
                }
            }
            k += dir;
        }
        last
    }

    fn span_of(
        &self,
        ax: Axis,
        a: i32,
        limit: (i32, i32),
        span: (i32, i32),
        budget: &mut i64,
    ) -> Option<(i32, i32)> {
        let lo = self.run_to(ax, a, limit.0, -1, span, budget);
        let hi = self.run_to(ax, a, limit.1 - 1, 1, span, budget);
        let (lo, hi) = (lo.or(hi)?, hi.or(lo)?);
        Some((lo.min(hi), lo.max(hi) + 1))
    }

    /// Whitespace-bounded content detector (paragraph, text line, borderless image) inside `r`.
    fn content_block(&self, px: i32, py: i32, r: PixelRect) -> Option<PixelRect> {
        const PEEK: i32 = 24;

        let mut budget = SCAN_CAP;
        let rows = (r.top, r.bottom);
        let cols = (r.left, r.right);

        let strip = ((px - PEEK).max(r.left), (px + PEEK).min(r.right));
        let mut band = self.span_of(Axis::Horz, py, rows, strip, &mut budget)?;
        let mut side = self.span_of(Axis::Vert, px, cols, band, &mut budget)?;
        band = self.span_of(Axis::Horz, py, rows, side, &mut budget)?;
        side = self.span_of(Axis::Vert, px, cols, band, &mut budget)?;

        let out = PixelRect::new(side.0, band.0, side.1, band.1);
        if !fits(out) || !out.contains(px, py) {
            return None;
        }
        Some(out)
    }

    /// Computes the stack of nested rectangles around `(px, py)` from tightest to `bounds`.
    pub fn levels(&self, px: i32, py: i32, bounds: PixelRect) -> Vec<PixelRect> {
        let mut out = Vec::new();
        if self.w <= 0 || self.h <= 0 || !bounds.contains(px, py) {
            return out;
        }
        let bounds = clamp_bounds(bounds, self.w, self.h);
        if !bounds.contains(px, py) {
            return out;
        }

        let cols = (bounds.top, bounds.bottom);
        let rows = (bounds.left, bounds.right);
        let e = [
            self.edges(Axis::Vert, py, px, bounds.left - 1, cols),
            self.edges(Axis::Horz, px, py, bounds.top - 1, rows),
            self.edges(Axis::Vert, py, px, bounds.right, cols),
            self.edges(Axis::Horz, px, py, bounds.bottom, rows),
        ];

        let mut idx = [0usize; 4];
        for _ in 0..GROW_STEPS {
            let (fixed, ok) = self.settle(idx, &e, bounds);
            idx = fixed;
            let r = rect_of(idx, &e, bounds);
            if ok {
                push(&mut out, r);
            }
            if r.left <= bounds.left
                && r.top <= bounds.top
                && r.right >= bounds.right
                && r.bottom >= bounds.bottom
            {
                break;
            }
            match self.cheapest(&idx, &e, bounds, false, |_, _| true) {
                Some(s) => idx[s] += 1,
                None => break,
            }
        }
        push(&mut out, bounds);
        out = thin(out, MAX_LEVELS);

        let inner = out.first().copied().unwrap_or(bounds);
        if let Some(c) = self.content_block(px, py, inner) {
            let tighter = (inner.right - inner.left) - (c.right - c.left) >= NOTICE
                || (inner.bottom - inner.top) - (c.bottom - c.top) >= NOTICE;
            if tighter {
                out.insert(0, c);
            }
        }
        out
    }

    fn settle(&self, mut idx: [usize; 4], e: &Edges, bounds: PixelRect) -> ([usize; 4], bool) {
        for _ in 0..SETTLE_STEPS {
            let r = rect_of(idx, e, bounds);
            if !fits(r) {
                return (idx, false);
            }
            let weak =
                self.cheapest(&idx, e, bounds, true, |me, side| !me.side_ok(r, bounds, side));
            match weak {
                None => return (idx, true),
                Some(side) => idx[side] += 1,
            }
        }
        (idx, false)
    }

    fn cheapest(
        &self,
        idx: &[usize; 4],
        e: &Edges,
        bounds: PixelRect,
        to_bounds: bool,
        want: impl Fn(&Self, usize) -> bool,
    ) -> Option<usize> {
        let now = area(rect_of(*idx, e, bounds));
        let mut best: Option<(i64, usize)> = None;
        for side in 0..4 {
            let last = e[side].len().saturating_sub(usize::from(!to_bounds));
            if idx[side] >= last || !want(self, side) {
                continue;
            }
            let mut probe = *idx;
            probe[side] += 1;
            let grow = area(rect_of(probe, e, bounds)) - now;
            if best.is_none_or(|(g, _)| grow < g) {
                best = Some((grow, side));
            }
        }
        best.map(|(_, s)| s)
    }

    /// Initial rectangle formed by the nearest candidate edges in all four directions.
    pub fn first_rect(&self, px: i32, py: i32, bounds: PixelRect) -> PixelRect {
        if self.w <= 0 || self.h <= 0 || !bounds.contains(px, py) {
            return bounds;
        }
        let bounds = clamp_bounds(bounds, self.w, self.h);
        if !bounds.contains(px, py) {
            return bounds;
        }
        let cols = (bounds.top, bounds.bottom);
        let rows = (bounds.left, bounds.right);
        let e = [
            self.edges(Axis::Vert, py, px, bounds.left - 1, cols),
            self.edges(Axis::Horz, px, py, bounds.top - 1, rows),
            self.edges(Axis::Vert, py, px, bounds.right, cols),
            self.edges(Axis::Horz, px, py, bounds.bottom, rows),
        ];
        rect_of([0; 4], &e, bounds)
    }

    /// Edge coverage percentages (`[LEFT, TOP, RIGHT, BOTTOM]`) for diagnostic inspection.
    pub fn side_cover(&self, r: PixelRect) -> [i32; 4] {
        let share = |ax: Axis, a: i32, span: (i32, i32)| -> i32 {
            let inset = ((span.1 - span.0) / 8).clamp(0, CORNER);
            let (lo, hi) = (span.0 + inset, span.1 - inset);
            let len = hi - lo;
            if len <= 0 {
                return 0;
            }
            let stride = (len / PROBES).max(1);
            let (mut hit, mut seen) = (0, 0);
            let mut b = lo;
            while b < hi {
                if self.holds(ax, a, b) {
                    hit += 1;
                }
                seen += 1;
                b += stride;
            }
            hit * 100 / seen.max(1)
        };
        let cols = (r.top, r.bottom);
        let rows = (r.left, r.right);
        [
            share(Axis::Vert, r.left, cols),
            share(Axis::Horz, r.top, rows),
            share(Axis::Vert, r.right, cols),
            share(Axis::Horz, r.bottom, rows),
        ]
    }

    fn side_ok(&self, r: PixelRect, bounds: PixelRect, side: usize) -> bool {
        let cols = (r.top, r.bottom);
        let rows = (r.left, r.right);
        match side {
            LEFT => r.left <= bounds.left || self.covered(Axis::Vert, r.left, cols),
            TOP => r.top <= bounds.top || self.covered(Axis::Horz, r.top, rows),
            RIGHT => r.right >= bounds.right || self.covered(Axis::Vert, r.right, cols),
            _ => r.bottom >= bounds.bottom || self.covered(Axis::Horz, r.bottom, rows),
        }
    }
}

/// Owned top-down BGRA monitor frame cached for smart UI-block detection during a session.
#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Self {
        Self {
            width,
            height,
            bgra,
        }
    }

    pub fn as_ref(&self) -> Option<FrameRef<'_>> {
        let w = i32::try_from(self.width).ok()?;
        let h = i32::try_from(self.height).ok()?;
        FrameRef::new(&self.bgra, w, h)
    }

    /// Detects nested UI blocks around `(x, y)` bounded by the full frame.
    pub fn levels(&self, x: i32, y: i32) -> Vec<BlockRect> {
        let Ok(w) = i32::try_from(self.width) else {
            return Vec::new();
        };
        let Ok(h) = i32::try_from(self.height) else {
            return Vec::new();
        };
        self.levels_in(x, y, PixelRect::new(0, 0, w, h))
    }

    /// Detects nested UI blocks around `(x, y)` clamped within `bounds` (e.g., hovered window rect).
    pub fn levels_in(&self, x: i32, y: i32, bounds: PixelRect) -> Vec<BlockRect> {
        self.levels_pixel_rects(x, y, bounds)
            .into_iter()
            .map(BlockRect::from_pixel_rect)
            .collect()
    }

    /// Detects nested UI blocks around `(x, y)` within `bounds`, returning `PixelRect` values.
    pub fn levels_pixel_rects(&self, x: i32, y: i32, bounds: PixelRect) -> Vec<PixelRect> {
        let Some(view) = self.as_ref() else {
            return Vec::new();
        };
        view.levels(x, y, bounds)
    }

    pub fn first_rect(&self, x: i32, y: i32, bounds: PixelRect) -> BlockRect {
        let rect = self
            .as_ref()
            .map(|view| view.first_rect(x, y, bounds))
            .unwrap_or(bounds);
        BlockRect::from_pixel_rect(rect)
    }

    pub fn side_cover(&self, r: PixelRect) -> [i32; 4] {
        self.as_ref()
            .map(|view| view.side_cover(r))
            .unwrap_or([0; 4])
    }
}

fn clamp_bounds(bounds: PixelRect, w: i32, h: i32) -> PixelRect {
    PixelRect::new(
        bounds.left.clamp(0, w),
        bounds.top.clamp(0, h),
        bounds.right.clamp(0, w),
        bounds.bottom.clamp(0, h),
    )
}

fn rect_of(idx: [usize; 4], e: &Edges, bounds: PixelRect) -> PixelRect {
    let at = |side: usize, d: i32| e[side].get(idx[side]).copied().unwrap_or(d);
    PixelRect::new(
        at(LEFT, bounds.left),
        at(TOP, bounds.top),
        at(RIGHT, bounds.right),
        at(BOTTOM, bounds.bottom),
    )
}

fn area(r: PixelRect) -> i64 {
    (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64
}

fn fits(r: PixelRect) -> bool {
    r.right - r.left >= 8 && r.bottom - r.top >= 8
}

fn thin(all: Vec<PixelRect>, want: usize) -> Vec<PixelRect> {
    if all.len() <= want || want < 2 {
        return all;
    }
    let first = area(all[0]).max(1) as f64;
    let last = area(all[all.len() - 1]).max(1) as f64;
    let mut keep = vec![false; all.len()];
    keep[0] = true;
    let n = all.len() - 1;
    keep[n] = true;
    for k in 1..want - 1 {
        let target = first * (last / first).powf(k as f64 / (want - 1) as f64);
        let mut best = None;
        let mut score = f64::INFINITY;
        for (i, r) in all.iter().enumerate() {
            if keep[i] {
                continue;
            }
            let d = (area(*r).max(1) as f64 / target).ln().abs();
            if d < score {
                score = d;
                best = Some(i);
            }
        }
        if let Some(i) = best {
            keep[i] = true;
        }
    }
    all.into_iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(r, _)| r)
        .collect()
}

fn push(out: &mut Vec<PixelRect>, r: PixelRect) {
    if !fits(r) {
        return;
    }
    if let Some(p) = out.last() {
        let moved = (p.left - r.left)
            .abs()
            .max((p.top - r.top).abs())
            .max((p.right - r.right).abs())
            .max((p.bottom - r.bottom).abs());
        if moved < NOTICE {
            return;
        }
    }
    out.push(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_rect(r: PixelRect, v: u8, w: i32, h: i32, px: &mut [u8]) {
        for y in r.top.max(0)..r.bottom.min(h) {
            for x in r.left.max(0)..r.right.min(w) {
                let i = ((y * w + x) * 4) as usize;
                px[i] = v;
                px[i + 1] = v;
                px[i + 2] = v;
                px[i + 3] = 255;
            }
        }
    }

    fn nested_frame() -> Frame {
        let (w, h) = (400i32, 300i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        fill_rect(PixelRect::new(0, 0, w, h), 240, w, h, &mut px);
        fill_rect(PixelRect::new(40, 30, 360, 270), 160, w, h, &mut px);
        fill_rect(PixelRect::new(100, 90, 220, 180), 40, w, h, &mut px);
        Frame::new(w as u32, h as u32, px)
    }

    fn text_card_frame() -> Frame {
        let (w, h) = (400i32, 300i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        fill_rect(PixelRect::new(0, 0, w, h), 30, w, h, &mut px);
        fill_rect(PixelRect::new(40, 20, 360, 280), 45, w, h, &mut px);
        let draw_line = |y: i32, x0: i32, x1: i32, px: &mut [u8]| {
            let mut x = x0;
            while x + 6 < x1 {
                fill_rect(PixelRect::new(x, y, x + 6, y + 9), 200, w, h, px);
                x += 12;
            }
        };
        for k in 0..3 {
            draw_line(40 + k * 17, 60, 300, &mut px);
        }
        for k in 0..2 {
            draw_line(131 + k * 17, 60, 300, &mut px);
        }
        Frame::new(w as u32, h as u32, px)
    }

    fn dark_bubble_frame() -> Frame {
        let (w, h) = (1200i32, 400i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let paint = |r: PixelRect, v: u8, round: i32, px: &mut [u8]| {
            for y in r.top..r.bottom {
                for x in r.left..r.right {
                    let dx = (r.left + round - x).max(x - (r.right - 1 - round)).max(0);
                    let dy = (r.top + round - y).max(y - (r.bottom - 1 - round)).max(0);
                    if dx * dx + dy * dy > round * round {
                        continue;
                    }
                    let i = ((y * w + x) * 4) as usize;
                    px[i] = v;
                    px[i + 1] = v;
                    px[i + 2] = v;
                    px[i + 3] = 255;
                }
            }
        };
        paint(PixelRect::new(0, 0, w, h), 26, 0, &mut px);
        paint(PixelRect::new(350, 60, 1050, 220), 47, 16, &mut px);
        for (i, wide) in [640, 600, 300].into_iter().enumerate() {
            let top = 90 + i as i32 * 40;
            paint(
                PixelRect::new(380, top, 380 + wide, top + 22),
                208,
                0,
                &mut px,
            );
        }
        Frame::new(w as u32, h as u32, px)
    }

    #[test]
    fn borderless_paragraph_detected_by_whitespace() {
        let f = text_card_frame();
        let s = f.levels(150, 45);
        let first = s[0].to_pixel_rect();
        assert!(first.top >= 36 && first.top <= 44, "top: {first:?}");
        assert!(first.bottom >= 70 && first.bottom <= 95, "bottom: {first:?}");
        assert!(first.bottom < 131, "second paragraph leaked: {first:?}");
        assert!(
            first.left >= 55 && first.right <= 305,
            "width: {first:?}"
        );
    }

    #[test]
    fn wheel_expands_above_paragraph_to_card_and_frame() {
        let f = text_card_frame();
        let s = f.levels(150, 45);
        assert!(s.len() >= 2, "expected multiple levels: {s:?}");
        let card = s
            .iter()
            .map(|b| b.to_pixel_rect())
            .find(|r| r.left <= 41 && r.right >= 359);
        assert!(card.is_some(), "card not found in stack: {s:?}");
    }

    #[test]
    fn first_level_is_inner_block_under_cursor() {
        let f = nested_frame();
        let s = f.levels(150, 130);
        let r = s[0].to_pixel_rect();
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 90, 220, 180));
    }

    #[test]
    fn wheel_grows_outward_through_nested_containers() {
        let f = nested_frame();
        let s = f.levels(150, 130);
        assert!(s.len() >= 3, "expected card, panel, frame: {s:?}");
        let panel = s[1].to_pixel_rect();
        assert_eq!((panel.left, panel.top, panel.right, panel.bottom), (40, 30, 360, 270));
        let last = s[s.len() - 1].to_pixel_rect();
        assert_eq!((last.right, last.bottom), (400, 300));
    }

    #[test]
    fn every_subsequent_level_encloses_previous() {
        let f = nested_frame();
        for (x, y) in [(150, 130), (60, 50), (10, 10), (399, 299)] {
            let s: Vec<PixelRect> = f.levels(x, y).into_iter().map(|b| b.to_pixel_rect()).collect();
            for pair in s.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                assert!(
                    b.left <= a.left
                        && b.top <= a.top
                        && b.right >= a.right
                        && b.bottom >= a.bottom,
                    "at ({x}, {y}) level {b:?} does not cover {a:?}"
                );
            }
        }
    }

    #[test]
    fn flat_background_returns_only_full_bounds() {
        let (w, h) = (200u32, 200u32);
        let px = vec![128u8; (w * h * 4) as usize];
        let f = Frame::new(w, h, px);
        let s = f.levels(100, 100);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0], BlockRect::new(0, 0, 200, 200));
    }

    #[test]
    fn short_text_strip_is_not_treated_as_block_edge() {
        let (w, h) = (300i32, 200i32);
        let mut px = vec![200u8; (w * h * 4) as usize];
        for y in 100..107 {
            for x in 120..180 {
                let i = ((y * w + x) * 4) as usize;
                px[i] = 20;
                px[i + 1] = 20;
                px[i + 2] = 20;
            }
        }
        let f = Frame::new(w as u32, h as u32, px);
        let s = f.levels(150, 103);
        assert_eq!(s.len(), 1, "spurious levels on short text strip: {s:?}");
    }

    #[test]
    fn flush_aligned_cards_inside_panel_are_distinguished() {
        let (w, h) = (400i32, 300i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        fill_rect(PixelRect::new(0, 0, w, h), 240, w, h, &mut px);
        fill_rect(PixelRect::new(40, 30, 360, 270), 160, w, h, &mut px);
        fill_rect(PixelRect::new(40, 50, 360, 140), 60, w, h, &mut px);
        fill_rect(PixelRect::new(40, 160, 360, 250), 60, w, h, &mut px);

        let f = Frame::new(w as u32, h as u32, px);
        let s: Vec<PixelRect> = f
            .levels(200, 95)
            .into_iter()
            .map(|b| b.to_pixel_rect())
            .collect();
        assert_eq!(s[0], PixelRect::new(40, 50, 360, 140));
        assert!(
            s.contains(&PixelRect::new(40, 30, 360, 270)),
            "panel must appear in stack: {s:?}"
        );
    }

    #[test]
    fn rounded_dark_theme_message_bubble_detected() {
        let f = dark_bubble_frame();
        let bubble = PixelRect::new(350, 60, 1050, 220);
        for (x, y) in [(700, 100), (500, 140), (900, 180), (700, 200)] {
            let s: Vec<PixelRect> = f
                .levels(x, y)
                .into_iter()
                .map(|b| b.to_pixel_rect())
                .collect();
            assert!(
                s.iter().any(|r| (r.left - bubble.left).abs() <= 3
                    && (r.top - bubble.top).abs() <= 3
                    && (r.right - bubble.right).abs() <= 3
                    && (r.bottom - bubble.bottom).abs() <= 3),
                "at ({x}, {y}) bubble missing from stack: {s:?}"
            );
        }
    }

    #[test]
    fn point_outside_bounds_returns_empty() {
        let f = nested_frame();
        let s = f.levels_in(5, 5, PixelRect::new(100, 100, 200, 200));
        assert!(s.is_empty());
    }

    #[test]
    fn single_pixel_divider_between_dark_panels_detected() {
        // Real dark UI scenario: 1px luma=40 hairline dividing luma=26 and luma=30 panes.
        let (w, h) = (400i32, 300i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        fill_rect(PixelRect::new(0, 0, 160, h), 26, w, h, &mut px);
        fill_rect(PixelRect::new(160, 0, 161, h), 40, w, h, &mut px);
        fill_rect(PixelRect::new(161, 0, w, h), 30, w, h, &mut px);

        let f = Frame::new(w as u32, h as u32, px);
        let s: Vec<PixelRect> = f
            .levels(80, 150)
            .into_iter()
            .map(|b| b.to_pixel_rect())
            .collect();
        assert!(
            s.iter()
                .any(|r| r.left == 0 && (r.right - 160).abs() <= 2 && r.top == 0 && r.bottom == h),
            "1px divider pane not detected: {s:?}"
        );
    }

    #[test]
    fn invalid_or_short_frame_buffer_does_not_panic() {
        let bad = Frame::new(100, 100, vec![0u8; 16]);
        assert!(bad.levels(10, 10).is_empty());
        let empty = Frame::new(0, 0, Vec::new());
        assert!(empty.levels(0, 0).is_empty());
    }
}
