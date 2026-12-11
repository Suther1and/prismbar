//! Atomic theme bridge mapping PrismBar's `ResolvedTokens` into `NativePalette` for D2D/DComp
//! overlays and broadcasting `WM_APP_THEME` to subscribed tool message sinks (Blueprint §1.6).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use crate::theme_profile::ResolvedTokens;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW};

pub const WM_APP_THEME: u32 = 0x8000 + 0x241;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a: alpha,
        }
    }

    pub const fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }

    pub const fn to_d2d_with_alpha(self, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: alpha,
        }
    }

    /// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` hex color strings.
    /// For `#RGB` and `#RRGGBB`, uses the provided `alpha`; for `#RRGGBBAA`, uses the parsed alpha.
    pub fn from_hex(hex: &str, alpha: f32) -> Option<Self> {
        let s = hex.trim().strip_prefix('#')?;
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                Some(Self {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: alpha.clamp(0.0, 1.0),
                })
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()? as f32 / 255.0;
                let g = u8::from_str_radix(&s[2..4], 16).ok()? as f32 / 255.0;
                let b = u8::from_str_radix(&s[4..6], 16).ok()? as f32 / 255.0;
                Some(Self {
                    r,
                    g,
                    b,
                    a: alpha.clamp(0.0, 1.0),
                })
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()? as f32 / 255.0;
                let g = u8::from_str_radix(&s[2..4], 16).ok()? as f32 / 255.0;
                let b = u8::from_str_radix(&s[4..6], 16).ok()? as f32 / 255.0;
                let a = u8::from_str_radix(&s[6..8], 16).ok()? as f32 / 255.0;
                Some(Self { r, g, b, a })
            }
            _ => None,
        }
    }

    /// Parses CSS hex (`#RGB`, `#RRGGBB`, `#RRGGBBAA`) or functional `rgb(...)` / `rgba(...)` strings.
    pub fn from_css(input: &str, default_alpha: f32) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.starts_with('#') {
            return Self::from_hex(trimmed, default_alpha);
        }

        let lower = trimmed.to_ascii_lowercase();
        let (inner, has_alpha) = if let Some(rest) = lower.strip_prefix("rgba(") {
            (rest.strip_suffix(')')?, true)
        } else if let Some(rest) = lower.strip_prefix("rgb(") {
            (rest.strip_suffix(')')?, false)
        } else {
            return None;
        };

        let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
        if has_alpha && parts.len() != 4 {
            return None;
        }
        if !has_alpha && parts.len() != 3 {
            return None;
        }

        let r = parse_css_channel(parts[0])?;
        let g = parse_css_channel(parts[1])?;
        let b = parse_css_channel(parts[2])?;
        let a = if has_alpha {
            parse_css_alpha(parts[3])?
        } else {
            default_alpha.clamp(0.0, 1.0)
        };

        Some(Self { r, g, b, a })
    }

    /// WCAG relative luminance (`0.0` black .. `1.0` white) in sRGB space.
    pub fn relative_luminance(self) -> f32 {
        fn linearize(c: f32) -> f32 {
            let v = c.clamp(0.0, 1.0);
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linearize(self.r) + 0.7152 * linearize(self.g) + 0.0722 * linearize(self.b)
    }
}

fn parse_css_channel(token: &str) -> Option<f32> {
    if let Some(pct) = token.strip_suffix('%') {
        let v: f32 = pct.trim().parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v / 100.0).clamp(0.0, 1.0))
    } else {
        let v: f32 = token.parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v / 255.0).clamp(0.0, 1.0))
    }
}

fn parse_css_alpha(token: &str) -> Option<f32> {
    if let Some(pct) = token.strip_suffix('%') {
        let v: f32 = pct.trim().parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v / 100.0).clamp(0.0, 1.0))
    } else {
        let v: f32 = token.parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some(v.clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativePalette {
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub accent_btn: Rgba,
    pub ink_on_accent: Rgba,
    pub bg_elevated: Rgba,
    pub bg_surface_2: Rgba,
    pub border_hairline: Rgba,
    pub border_strong: Rgba,
    pub ink_primary: Rgba,
    pub ink_secondary: Rgba,
    pub scrim: Rgba,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub motion_scale: f32,
    pub reduced_motion: bool,
    pub revision: u64,
}

impl Default for NativePalette {
    fn default() -> Self {
        Self::from_tokens(&ResolvedTokens::default(), 0)
    }
}

impl NativePalette {
    pub fn from_tokens(tokens: &ResolvedTokens, revision: u64) -> Self {
        let os_animations = crate::win_shell::client_area_animations_enabled();
        Self::from_tokens_with_os_animations(tokens, revision, os_animations)
    }

    /// Pure deterministic conversion from `ResolvedTokens` without reading host OS SPI state.
    pub fn from_tokens_with_os_animations(
        tokens: &ResolvedTokens,
        revision: u64,
        os_animations_enabled: bool,
    ) -> Self {
        let accent = Rgba::from_css(&tokens.accent_hex, 1.0)
            .unwrap_or(Rgba::new(0.851, 0.345, 0.149, 1.0));
        let accent_soft = Rgba::from_css(&tokens.accent_soft, 0.16)
            .unwrap_or_else(|| accent.with_alpha(0.16));
        let accent_btn = Rgba::from_css(&tokens.accent_btn_hex, 1.0).unwrap_or(accent);
        let bg_elevated = Rgba::from_css(&tokens.bg_elevated, 0.94)
            .or_else(|| Rgba::from_css(&tokens.bg_surface_1, 0.94))
            .unwrap_or(Rgba::new(0.094, 0.094, 0.118, 0.94));
        let bg_surface_2 = Rgba::from_css(&tokens.bg_surface_2, 0.96)
            .unwrap_or(Rgba::new(0.122, 0.122, 0.149, 0.96));
        let border_hairline = Rgba::from_css(&tokens.border_hairline, 0.08)
            .unwrap_or(Rgba::new(0.957, 0.957, 0.965, 0.08));
        let border_strong = Rgba::from_css(&tokens.border_strong, 0.16)
            .unwrap_or(Rgba::new(0.957, 0.957, 0.965, 0.16));
        let ink_primary = Rgba::from_css(&tokens.ink_primary, 1.0)
            .unwrap_or(Rgba::new(0.957, 0.957, 0.965, 1.0));
        let ink_secondary = Rgba::from_css(&tokens.ink_secondary, 1.0)
            .unwrap_or(Rgba::new(0.651, 0.651, 0.698, 1.0));
        // Screenshot overlay dimming scrim uses surface_scrim base hue at 0.48 opacity.
        let scrim = Rgba::from_css(&tokens.surface_scrim, 0.48)
            .map(|c| c.with_alpha(0.48))
            .unwrap_or(Rgba::new(0.035, 0.035, 0.047, 0.48));

        // PrismBar darkens accent_btn_hex so #f4f4f6 meets >=4.5:1; only flip to dark ink if a
        // caller constructs an unusually bright accent button color.
        let ink_on_accent = if accent_btn.relative_luminance() > 0.45 {
            Rgba::new(0.055, 0.055, 0.067, 1.0)
        } else {
            ink_primary
        };

        let motion_scale = if tokens.motion_duration_scale.is_finite() {
            tokens.motion_duration_scale.clamp(0.0, 4.0) as f32
        } else {
            1.0
        };
        let reduced_motion = !os_animations_enabled || motion_scale <= 0.001;

        Self {
            accent,
            accent_soft,
            accent_btn,
            ink_on_accent,
            bg_elevated,
            bg_surface_2,
            border_hairline,
            border_strong,
            ink_primary,
            ink_secondary,
            scrim,
            radius_sm: (tokens.radius_sm_px as f32).clamp(0.0, 32.0),
            radius_md: (tokens.radius_md_px as f32).clamp(0.0, 40.0),
            radius_lg: (tokens.radius_lg_px as f32).clamp(0.0, 48.0),
            motion_scale,
            reduced_motion,
            revision,
        }
    }
}

static CURRENT_PALETTE: OnceLock<Mutex<Arc<NativePalette>>> = OnceLock::new();
static THEME_SINKS: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();

fn palette_cell() -> &'static Mutex<Arc<NativePalette>> {
    CURRENT_PALETTE.get_or_init(|| Mutex::new(Arc::new(NativePalette::default())))
}

fn sinks_cell() -> &'static Mutex<HashSet<isize>> {
    THEME_SINKS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Publishes updated `ResolvedTokens` into the shared `NativePalette` and notifies
/// subscribed native tool message sinks via `WM_APP_THEME`.
pub fn publish(tokens: &ResolvedTokens, revision: u64) {
    let next = Arc::new(NativePalette::from_tokens(tokens, revision));
    {
        let mut g = palette_cell().lock().unwrap_or_else(|e| e.into_inner());
        *g = next;
    }
    let sinks: Vec<isize> = sinks_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .copied()
        .collect();

    let mut stale = Vec::new();
    for hwnd_raw in sinks {
        if hwnd_raw == 0 {
            stale.push(hwnd_raw);
            continue;
        }
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if !IsWindow(hwnd).as_bool() {
                stale.push(hwnd_raw);
                continue;
            }
            let _ = PostMessageW(hwnd, WM_APP_THEME, WPARAM(revision as usize), LPARAM(0));
        }
    }

    if !stale.is_empty() {
        let mut g = sinks_cell().lock().unwrap_or_else(|e| e.into_inner());
        for dead in stale {
            g.remove(&dead);
        }
    }
}

pub fn current() -> Arc<NativePalette> {
    Arc::clone(&palette_cell().lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn subscribe_sink(hwnd: isize) {
    if hwnd != 0 {
        sinks_cell()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(hwnd);
    }
}

pub fn unsubscribe_sink(hwnd: isize) {
    if hwnd != 0 {
        sinks_cell()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd);
    }
}

pub fn subscriber_count() -> usize {
    sinks_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_profile::{
        builtin_preset_groups, compute_resolved_tokens, BUILTIN_PRESET_FROSTED_BASALT,
        BUILTIN_PRESET_NIGHT_OLED, DEFAULT_PRESET_ID,
    };

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.005
    }

    #[test]
    fn parses_hex_and_css_rgba_colors() {
        let c6 = Rgba::from_css("#d95826", 1.0).expect("6-digit hex");
        assert!(approx(c6.r, 217.0 / 255.0));
        assert!(approx(c6.g, 88.0 / 255.0));
        assert!(approx(c6.b, 38.0 / 255.0));
        assert!(approx(c6.a, 1.0));

        let c3 = Rgba::from_css("#f80", 0.5).expect("3-digit hex");
        assert!(approx(c3.r, 1.0));
        assert!(approx(c3.g, 0x88 as f32 / 255.0));
        assert!(approx(c3.b, 0.0));
        assert!(approx(c3.a, 0.5));

        let c8 = Rgba::from_css("#11223380", 1.0).expect("8-digit hex");
        assert!(approx(c8.r, 0x11 as f32 / 255.0));
        assert!(approx(c8.g, 0x22 as f32 / 255.0));
        assert!(approx(c8.b, 0x33 as f32 / 255.0));
        assert!(approx(c8.a, 0x80 as f32 / 255.0));

        let rgba = Rgba::from_css("rgba(24, 24, 30, 0.97)", 0.5).expect("rgba()");
        assert!(approx(rgba.r, 24.0 / 255.0));
        assert!(approx(rgba.g, 24.0 / 255.0));
        assert!(approx(rgba.b, 30.0 / 255.0));
        assert!(approx(rgba.a, 0.97));

        let rgb = Rgba::from_css("rgb(244, 244, 246)", 0.75).expect("rgb()");
        assert!(approx(rgb.r, 244.0 / 255.0));
        assert!(approx(rgb.a, 0.75));

        let pct = Rgba::from_css("rgba(100%, 50%, 0%, 25%)", 1.0).expect("percent rgba");
        assert!(approx(pct.r, 1.0));
        assert!(approx(pct.g, 0.5));
        assert!(approx(pct.b, 0.0));
        assert!(approx(pct.a, 0.25));

        assert!(Rgba::from_css("not-a-color", 1.0).is_none());
        assert!(Rgba::from_css("rgba(1, 2, 3)", 1.0).is_none());
        assert!(Rgba::from_css("#12345", 1.0).is_none());
    }

    #[test]
    fn converts_builtin_theme_presets_faithfully() {
        let (pal, glass, acc, geom, mot) = builtin_preset_groups(DEFAULT_PRESET_ID).unwrap();
        let obs_tokens = compute_resolved_tokens(&pal, &glass, &acc, &geom, &mot, None);
        let obs = NativePalette::from_tokens_with_os_animations(&obs_tokens, 7, true);
        assert_eq!(obs.revision, 7);
        assert!(!obs.reduced_motion);
        assert!(approx(obs.accent.r, 217.0 / 255.0));
        assert!(approx(obs.bg_elevated.a, 0.97));
        assert!(approx(obs.border_hairline.a, 0.075));
        assert!(approx(obs.border_strong.a, 0.155));
        assert!(approx(obs.accent_soft.a, 0.14));
        assert!(approx(obs.scrim.a, 0.48));
        assert_eq!(obs.radius_sm, obs_tokens.radius_sm_px as f32);

        let (pal2, glass2, acc2, geom2, mot2) =
            builtin_preset_groups(BUILTIN_PRESET_NIGHT_OLED).unwrap();
        let oled_tokens = compute_resolved_tokens(&pal2, &glass2, &acc2, &geom2, &mot2, None);
        let oled = NativePalette::from_tokens_with_os_animations(&oled_tokens, 8, true);
        assert!(approx(oled.accent.r, 79.0 / 255.0));
        assert!(approx(oled.accent.b, 247.0 / 255.0));
        assert!(oled.motion_scale < 1.0); // snappy

        let (pal3, glass3, acc3, geom3, mot3) =
            builtin_preset_groups(BUILTIN_PRESET_FROSTED_BASALT).unwrap();
        let basalt_tokens = compute_resolved_tokens(&pal3, &glass3, &acc3, &geom3, &mot3, None);
        let basalt = NativePalette::from_tokens_with_os_animations(&basalt_tokens, 9, false);
        assert!(basalt.reduced_motion);
        assert!(approx(basalt.accent.g, 181.0 / 255.0));
    }

    #[test]
    fn publish_swaps_palette_atomically() {
        let mut tokens = ResolvedTokens::default();
        tokens.accent_hex = "#3b82f6".to_string();
        tokens.accent_btn_hex = "#1d4ed8".to_string();
        publish(&tokens, 42);
        let p = current();
        assert_eq!(p.revision, 42);
        assert!(approx(p.accent.b, 246.0 / 255.0));

        // Restore default tokens so other tests see clean state.
        publish(&ResolvedTokens::default(), 43);
        let p2 = current();
        assert_eq!(p2.revision, 43);
        assert!(approx(p2.accent.r, 217.0 / 255.0));
    }
}
