//! Preset lookup, learned-size resolution, exclusions, and data-driven builtin profile rules
//! over `WindowSnapSettings` (Blueprint §2.4, §2.7).
//!
//! Owned by Wave-1 worker `snap-core` (A2).

use crate::coordinator::PixelRect;
use crate::tools_config::{LearnedSize, SnapPreset, WindowSnapSettings};

use super::geometry::{
    comfortable_height, is_portrait_work, limit, learned_size_to_px, place,
    pixel_rect_from_xywh, sanitize_scale, snap_preset_to_rect, PlaceInput, SnapMode,
};
use super::identity::AppIdentity;

/// Maximum logical width cap for `WidePercentTall` builtin profiles (`2400px` at 100% DPI).
pub const WIDE_PROFILE_MAX_LOGICAL_PX: f32 = 2400.0;
/// Minimum default logical width for apps without a matching builtin profile (`1040px` at 100% DPI).
pub const FALLBACK_MIN_WIDTH_LOGICAL_PX: f32 = 1040.0;
/// Maximum default width share for apps without a matching builtin profile (`70%` of work width).
pub const FALLBACK_MAX_WIDTH_PCT: i64 = 70;

/// Builtin sizing archetype for common desktop applications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinProfileKind {
    /// Compact utility / file-manager width in logical pixels (comfortable/partial height).
    CompactPx(i32),
    /// Settings dialog width in logical pixels (comfortable/partial height).
    SettingsPx(i32),
    /// Wide workspace width as a percentage of work-area width (capped at `2400 * scale`), full height.
    WidePercentTall(u16),
}

/// Data-driven rule matching a canonical key or executable stem to a [`BuiltinProfileKind`].
///
/// Matching syntax for `key_match`:
/// - Contains `:` (e.g. `"prismbar:explorer"`): exact match against `id.primary` or `id.fallback`.
/// - Ends with `*` (e.g. `"chrome*"`): prefix match against exe stem or AUMID body.
/// - Plain token (e.g. `"explorer"`, `"code"`): exact match against exe stem (`exe_basename`
///   without `.exe`), avoiding false positives like `"code"` matching `"codec.exe"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinProfileRule {
    pub key_match: &'static str,
    pub profile: BuiltinProfileKind,
}

static BUILTIN_PROFILE_RULES: &[BuiltinProfileRule] = &[
    // Compact 1080px (partial height): file managers, messengers, plain editors
    BuiltinProfileRule {
        key_match: "explorer",
        profile: BuiltinProfileKind::CompactPx(1080),
    },
    BuiltinProfileRule {
        key_match: "prismbar:explorer",
        profile: BuiltinProfileKind::CompactPx(1080),
    },
    BuiltinProfileRule {
        key_match: "telegram",
        profile: BuiltinProfileKind::CompactPx(1080),
    },
    BuiltinProfileRule {
        key_match: "notepad",
        profile: BuiltinProfileKind::CompactPx(1080),
    },
    BuiltinProfileRule {
        key_match: "microsoft.windowsnotepad*",
        profile: BuiltinProfileKind::CompactPx(1080),
    },
    // Settings 1450px (partial height)
    BuiltinProfileRule {
        key_match: "systemsettings",
        profile: BuiltinProfileKind::SettingsPx(1450),
    },
    BuiltinProfileRule {
        key_match: "windows.immersivecontrolpanel*",
        profile: BuiltinProfileKind::SettingsPx(1450),
    },
    // Wide 62% full height: browsers, AI clients, code editors
    BuiltinProfileRule {
        key_match: "chrome*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "msedge*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "firefox*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "zen",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "brave",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "opera",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "vivaldi",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "arc",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "dia",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "claude*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "codex*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "chatgpt*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "code",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "cursor",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "antigravity",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "windsurf",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "zed",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "devenv",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "idea64",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "rider64",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "webstorm64",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "pycharm64",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "t3 code*",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
    BuiltinProfileRule {
        key_match: "obsidian",
        profile: BuiltinProfileKind::WidePercentTall(62),
    },
];

/// Returns the static table of data-driven builtin profile rules.
#[inline]
pub fn builtin_profile_rules() -> &'static [BuiltinProfileRule] {
    BUILTIN_PROFILE_RULES
}

fn exe_stem_from_identity(id: &AppIdentity) -> Option<&str> {
    let base = if !id.exe_basename.is_empty() {
        id.exe_basename.as_str()
    } else if let Some(rest) = id.primary.strip_prefix("exe:") {
        rest.split('#').next().unwrap_or(rest)
    } else if let Some(rest) = id.fallback.as_deref().and_then(|f| f.strip_prefix("exe:")) {
        rest.split('#').next().unwrap_or(rest)
    } else {
        return None;
    };
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    (!stem.is_empty()).then_some(stem)
}

fn rule_matches(rule: &BuiltinProfileRule, id: &AppIdentity) -> bool {
    let pat = rule.key_match;
    if pat.contains(':') {
        return id.primary == pat || id.fallback.as_deref() == Some(pat);
    }

    let stem = exe_stem_from_identity(id);
    let aumid_body = id.primary.strip_prefix("aumid:");

    if let Some(prefix) = pat.strip_suffix('*') {
        if stem.is_some_and(|s| s.starts_with(prefix)) {
            return true;
        }
        if aumid_body.is_some_and(|a| a.starts_with(prefix)) {
            return true;
        }
        return false;
    }

    stem == Some(pat)
}

/// Finds the first matching [`BuiltinProfileKind`] for `id`, if any.
pub fn match_builtin_profile(id: &AppIdentity) -> Option<BuiltinProfileKind> {
    builtin_profile_rules()
        .iter()
        .find(|rule| rule_matches(rule, id))
        .map(|rule| rule.profile)
}

/// Computed default sizing and height mode for an application on a monitor work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultPlacementSpec {
    pub desired_w: i32,
    pub desired_h: i32,
    pub comfortable_h: i32,
    pub mode: SnapMode,
    pub profile: Option<BuiltinProfileKind>,
}

/// Computes the default width, height, and mode for `id` on `work` before applying
/// learned sizes or user-saved presets (Blueprint §2.4, `engine.h:118-137`).
pub fn default_size_for_app(
    id: &AppIdentity,
    work: PixelRect,
    current_bounds: PixelRect,
    scale: f32,
) -> DefaultPlacementSpec {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    if is_portrait_work(work) {
        let half = (work_h / 2).max(1);
        return DefaultPlacementSpec {
            desired_w: work_w,
            desired_h: half,
            comfortable_h: half,
            mode: SnapMode::PortraitTop,
            profile: None,
        };
    }

    let s = sanitize_scale(scale);
    let comfortable_h = comfortable_height(work_h, s);
    let profile = match_builtin_profile(id);

    let (desired_w, mode) = match profile {
        Some(BuiltinProfileKind::CompactPx(px)) => {
            (((px as f32) * s).round().max(1.0) as i32, SnapMode::Partial)
        }
        Some(BuiltinProfileKind::SettingsPx(px)) => {
            (((px as f32) * s).round().max(1.0) as i32, SnapMode::Partial)
        }
        Some(BuiltinProfileKind::WidePercentTall(pct)) => {
            let cap = (WIDE_PROFILE_MAX_LOGICAL_PX * s).round() as i32;
            let share = ((work_w as i64) * (pct as i64) / 100) as i32;
            (cap.min(share).max(1), SnapMode::Full)
        }
        None => {
            let low = (FALLBACK_MIN_WIDTH_LOGICAL_PX * s).round() as i32;
            let high = ((work_w as i64) * FALLBACK_MAX_WIDTH_PCT / 100) as i32;
            let w = limit(current_bounds.width(), low, high).max(1);
            (w, SnapMode::Partial)
        }
    };

    DefaultPlacementSpec {
        desired_w,
        desired_h: comfortable_h,
        comfortable_h,
        mode,
        profile,
    }
}

/// Complete initial snap session parameters derived from builtin defaults, learned sizes,
/// and saved user presets (matching `engine.h:110-154`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InitialSessionLayout {
    pub desired_w: i32,
    pub desired_h: i32,
    pub comfortable_h: i32,
    pub mode: SnapMode,
    pub has_saved_preset: bool,
    pub preset_rect: PixelRect,
}

/// Read-only view over [`WindowSnapSettings`] providing identity-aware lookup (`primary` -> `fallback`).
pub struct PresetStore<'a> {
    settings: &'a WindowSnapSettings,
}

impl<'a> PresetStore<'a> {
    #[inline]
    pub fn new(settings: &'a WindowSnapSettings) -> Self {
        Self { settings }
    }

    /// Looks up a user-saved preset by `id.primary`, falling back to `id.fallback`.
    pub fn lookup_preset(&self, id: &AppIdentity) -> Option<&'a SnapPreset> {
        self.settings.presets.get(&id.primary).or_else(|| {
            id.fallback
                .as_deref()
                .and_then(|fb| self.settings.presets.get(fb))
        })
    }

    /// Looks up an automatically remembered size by `id.primary`, falling back to `id.fallback`.
    pub fn lookup_learned(&self, id: &AppIdentity) -> Option<&'a LearnedSize> {
        self.settings.learned.get(&id.primary).or_else(|| {
            id.fallback
                .as_deref()
                .and_then(|fb| self.settings.learned.get(fb))
        })
    }

    /// Returns `true` if either `id.primary` or `id.fallback` is present in `exclusions`.
    pub fn is_excluded(&self, id: &AppIdentity) -> bool {
        self.settings.exclusions.contains_key(&id.primary)
            || id
                .fallback
                .as_deref()
                .is_some_and(|fb| self.settings.exclusions.contains_key(fb))
    }

    /// Computes initial session sizing, default/learned target, and optional saved preset target
    /// for a window entering a snap drag session on `work`.
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_initial_session(
        &self,
        id: &AppIdentity,
        work: PixelRect,
        current_bounds: PixelRect,
        min_w: i32,
        min_h: i32,
        resizable: bool,
        dpi: u32,
    ) -> InitialSessionLayout {
        let scale = super::geometry::dpi_scale(dpi);
        let defaults = default_size_for_app(id, work, current_bounds, scale);
        if is_portrait_work(work) {
            let portrait_rect = pixel_rect_from_xywh(work.left, work.top, work.width(), defaults.desired_h);
            return InitialSessionLayout {
                desired_w: defaults.desired_w,
                desired_h: defaults.desired_h,
                comfortable_h: defaults.comfortable_h,
                mode: defaults.mode,
                has_saved_preset: false,
                preset_rect: portrait_rect,
            };
        }

        let mut desired_w = defaults.desired_w;
        let comfortable_h = defaults.comfortable_h;
        let mut mode = defaults.mode;

        // Apply learned size on landscape monitors when `remember_sizes` is enabled.
        if self.settings.remember_sizes {
            if let Some(learned) = self.lookup_learned(id) {
                let (lw, _lh) = learned_size_to_px(learned, work);
                desired_w = lw;
                mode = SnapMode::from_tall(learned.tall);
            }
        }

        // Compute centered smart-default target as the segment-0 baseline if no preset is saved.
        let mut preset_rect = place(&PlaceInput {
            work,
            current: current_bounds,
            cursor_x: work.left + work.width() / 2,
            cursor_y: work.top + work.height() / 2,
            desired_w,
            desired_h: comfortable_h,
            min_w,
            min_h,
            resizable,
            gap_px: self.settings.gap_px as i32,
            center_magnet: self.settings.center_magnet,
            dpi,
            mode,
        });

        let mut has_saved_preset = false;
        let mut desired_h = comfortable_h;
        if resizable {
            if let Some(saved) = self.lookup_preset(id) {
                let raw = snap_preset_to_rect(saved, work);
                let w = raw.width().max(min_w.max(1));
                let h = raw.height().max(min_h.max(1));
                let x = limit(raw.left, work.left, work.left + work.width() - w);
                let y = limit(raw.top, work.top, work.top + work.height() - h);
                preset_rect = pixel_rect_from_xywh(x, y, w, h);
                desired_w = w;
                desired_h = h;
                mode = if h >= work.height() - (self.settings.gap_px as i32) * 2 {
                    SnapMode::Full
                } else {
                    SnapMode::Partial
                };
                has_saved_preset = true;
            }
        }

        InitialSessionLayout {
            desired_w,
            desired_h,
            comfortable_h,
            mode,
            has_saved_preset,
            preset_rect,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_snap::geometry::pixel_rect_from_xywh;
    use crate::window_snap::identity::{resolve_from_parts, IdentityParts};

    fn make_id(primary: &str, fallback: Option<&str>, exe_basename: &str) -> AppIdentity {
        AppIdentity {
            primary: primary.to_string(),
            fallback: fallback.map(str::to_string),
            display_name: "Test".to_string(),
            exe_basename: exe_basename.to_string(),
            aumid: primary.strip_prefix("aumid:").map(str::to_string),
            stable: true,
        }
    }

    #[test]
    fn builtin_profile_rules_cover_compact_settings_wide_and_avoid_false_matches() {
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        let cur = pixel_rect_from_xywh(100, 100, 1600, 900);

        // Compact 1080px
        for id in [
            make_id("exe:explorer.exe", None, "explorer.exe"),
            make_id("prismbar:explorer", None, "prismbar.exe"),
            make_id("exe:telegram.exe", None, "telegram.exe"),
            make_id("exe:notepad.exe", None, "notepad.exe"),
        ] {
            let spec = default_size_for_app(&id, work, cur, 1.0);
            assert_eq!(spec.profile, Some(BuiltinProfileKind::CompactPx(1080)));
            assert_eq!(spec.desired_w, 1080);
            assert_eq!(spec.comfortable_h, 1210);
            assert_eq!(spec.mode, SnapMode::Partial);
        }

        // Settings 1450px
        let settings_id = make_id("exe:systemsettings.exe", None, "systemsettings.exe");
        let spec = default_size_for_app(&settings_id, work, cur, 1.0);
        assert_eq!(spec.profile, Some(BuiltinProfileKind::SettingsPx(1450)));
        assert_eq!(spec.desired_w, 1450);
        assert_eq!(spec.mode, SnapMode::Partial);

        // Wide 62% full height (capped at 2400*scale; 62% of 3840 = 2380)
        for exe in ["chrome.exe", "msedge.exe", "claude.exe", "code.exe", "zen.exe"] {
            let id = make_id(&format!("exe:{exe}"), None, exe);
            let spec = default_size_for_app(&id, work, cur, 1.0);
            assert_eq!(spec.profile, Some(BuiltinProfileKind::WidePercentTall(62)));
            assert_eq!(spec.desired_w, 2380);
            assert_eq!(spec.mode, SnapMode::Full);
        }

        // False-positive traps: "codec.exe" must NOT match "code", "searchhost.exe" must NOT match "arc"
        for exe in ["codec.exe", "searchhost.exe", "frozen.exe", "customtool.exe"] {
            let id = make_id(&format!("exe:{exe}"), None, exe);
            assert_eq!(match_builtin_profile(&id), None, "{exe} falsely matched");
            let spec = default_size_for_app(&id, work, cur, 1.0);
            assert_eq!(spec.desired_w, 1600); // clamped inside [1040, 2688]
            assert_eq!(spec.mode, SnapMode::Partial);
        }

        // Unmatched small window clamps up to 1040*scale; huge window clamps down to 70% workW
        let unknown = make_id("exe:tiny.exe", None, "tiny.exe");
        let tiny_spec = default_size_for_app(
            &unknown,
            work,
            pixel_rect_from_xywh(0, 0, 500, 400),
            1.0,
        );
        assert_eq!(tiny_spec.desired_w, 1040);
        let huge_spec = default_size_for_app(
            &unknown,
            work,
            pixel_rect_from_xywh(0, 0, 3500, 1200),
            1.0,
        );
        assert_eq!(huge_spec.desired_w, 3840 * 70 / 100);
    }

    #[test]
    fn preset_learned_and_exclusion_lookup_honors_primary_then_fallback() {
        let mut settings = WindowSnapSettings::default();
        settings.presets.insert(
            "exe:claude.exe".to_string(),
            SnapPreset {
                display_name: "Claude".to_string(),
                x_bp: 2734,
                y_bp: 13,
                w_bp: 6435,
                h_bp: 10000,
                saved_at: 1,
            },
        );
        settings.learned.insert(
            "exe:claude.exe".to_string(),
            LearnedSize {
                display_name: "Claude".to_string(),
                w_bp: 6198,
                h_bp: 10000,
                tall: true,
            },
        );
        settings
            .exclusions
            .insert("exe:python.exe".to_string(), "Python".to_string());

        let store = PresetStore::new(&settings);

        // Packaged AUMID identity falls back to migrated `exe:claude.exe` preset!
        let packaged_claude = resolve_from_parts(&IdentityParts {
            process_aumid: Some("Claude_pzs8sxrjxfjjc!Claude"),
            exe_path: Some(r"C:\Program Files\WindowsApps\Claude_1.2\claude.exe"),
            ..Default::default()
        });
        assert_eq!(packaged_claude.primary, "aumid:claude_pzs8sxrjxfjjc!claude");
        assert_eq!(
            store.lookup_preset(&packaged_claude).map(|p| p.w_bp),
            Some(6435)
        );
        assert_eq!(
            store.lookup_learned(&packaged_claude).map(|l| l.w_bp),
            Some(6198)
        );

        // Primary preset beats fallback preset when both exist
        settings.presets.insert(
            packaged_claude.primary.clone(),
            SnapPreset {
                display_name: "Claude MSIX".to_string(),
                x_bp: 2000,
                y_bp: 0,
                w_bp: 7000,
                h_bp: 10000,
                saved_at: 2,
            },
        );
        let store = PresetStore::new(&settings);
        assert_eq!(
            store.lookup_preset(&packaged_claude).map(|p| p.w_bp),
            Some(7000)
        );

        // Launcher-host exclusion matches fallback `exe:python.exe`
        let py_win = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"C:\Python312\python.exe"),
            class_name: Some("TkTopLevel"),
            ..Default::default()
        });
        assert_eq!(py_win.primary, "exe:python.exe#tktoplevel");
        assert!(store.is_excluded(&py_win));
    }

    #[test]
    fn resolve_initial_session_combines_preset_and_learned_cleanly() {
        let mut settings = WindowSnapSettings::default();
        settings.presets.insert(
            "exe:claude.exe".to_string(),
            SnapPreset {
                display_name: "Claude".to_string(),
                x_bp: 2500,
                y_bp: 0,
                w_bp: 5000,
                h_bp: 10000,
                saved_at: 10,
            },
        );
        let store = PresetStore::new(&settings);
        let id = make_id("exe:claude.exe", None, "claude.exe");
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        let sess = store.resolve_initial_session(
            &id,
            work,
            pixel_rect_from_xywh(100, 100, 1200, 800),
            400,
            300,
            true,
            96,
        );
        assert!(sess.has_saved_preset);
        assert_eq!(sess.preset_rect, pixel_rect_from_xywh(960, 0, 1920, 1548));
        assert_eq!(sess.mode, SnapMode::Full);
    }
}
