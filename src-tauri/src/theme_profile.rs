use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const THEME_SCHEMA_VERSION: u32 = 1;
pub const LOCKED_TASKBAR_HEIGHT_PX: u32 = 58;
pub const SCRIM_THRESHOLD_OPACITY: f64 = 0.70;
pub const MIN_GLASS_OPACITY: f64 = 0.28;
pub const DEFAULT_SCRIM_ALPHA: f64 = 0.22;
pub const MAX_SCRIM_ALPHA: f64 = 0.38;
pub const DEFAULT_ACCENT_HEX: &str = "#d95826";
pub const DEFAULT_ACCENT_RGB: &str = "217, 88, 38";
pub const DEFAULT_PRESET_ID: &str = "architectural-obsidian";
pub const BUILTIN_PRESET_NIGHT_OLED: &str = "night-oled";
pub const BUILTIN_PRESET_FROSTED_BASALT: &str = "frosted-basalt";
pub const BUILTIN_PRESET_IDS: &[&str] = &[
    DEFAULT_PRESET_ID,
    BUILTIN_PRESET_NIGHT_OLED,
    BUILTIN_PRESET_FROSTED_BASALT,
];

const MAX_PRESET_NAME_CHARS: usize = 48;

pub fn is_builtin_preset_id(id: &str) -> bool {
    BUILTIN_PRESET_IDS.contains(&id.trim())
}

pub fn builtin_preset_groups(
    preset_id: &str,
) -> Option<(ThemePalette, ThemeGlass, ThemeAccent, ThemeGeometry, ThemeMotion)> {
    match preset_id.trim() {
        DEFAULT_PRESET_ID => Some((
            ThemePalette::default(),
            ThemeGlass::default(),
            ThemeAccent::default(),
            ThemeGeometry::default(),
            ThemeMotion::default(),
        )),
        BUILTIN_PRESET_NIGHT_OLED => Some((
            ThemePalette {
                base_preset: "oled".to_string(),
                ..ThemePalette::default()
            },
            ThemeGlass::default(),
            ThemeAccent {
                mode: "custom".to_string(),
                hex: "#4f86f7".to_string(),
                rgb: "79, 134, 247".to_string(),
                ..ThemeAccent::default()
            },
            ThemeGeometry::default(),
            ThemeMotion {
                preset: "snappy".to_string(),
                ..ThemeMotion::default()
            },
        )),
        BUILTIN_PRESET_FROSTED_BASALT => Some((
            ThemePalette {
                base_preset: "basalt".to_string(),
                ..ThemePalette::default()
            },
            ThemeGlass {
                depth_preset: "frosted".to_string(),
                opacity: 0.76,
                backdrop_mode: "blur".to_string(),
                specular_bevel: 0.0,
                extra: Map::new(),
            },
            ThemeAccent {
                mode: "custom".to_string(),
                hex: "#2db57d".to_string(),
                rgb: "45, 181, 125".to_string(),
                ..ThemeAccent::default()
            },
            ThemeGeometry::default(),
            ThemeMotion::default(),
        )),
        _ => None,
    }
}

pub const BASE_PRESETS: &[&str] = &[
    "obsidian",
    "midnight",
    "espresso",
    "pine",
    "graphite",
    "oled",
    "basalt",
    "amethyst",
];

pub const DEPTH_PRESETS: &[&str] = &["matte", "light", "frosted", "liquid"];
pub const BACKDROP_MODES: &[&str] = &["none", "blur", "mica", "acrylic"];
pub const ACCENT_MODES: &[&str] = &["custom", "per_space"];
pub const SEMANTIC_PALETTES: &[&str] = &["standard", "muted", "high_contrast"];
pub const RADIUS_PROFILES: &[&str] = &["sharp", "standard", "soft"];
pub const DENSITY_PROFILES: &[&str] = &["compact", "comfortable", "spacious"];
pub const MOTION_PRESETS: &[&str] = &["fluid_spring", "snappy", "none"];

const SAVE_RENAME_RETRIES: usize = 3;
const SAVE_RENAME_RETRY_DELAY_MS: u64 = 15;
const WATCHER_DEBOUNCE_MS: u64 = 40;
const EXTERNAL_READ_RETRIES: usize = 3;
const EXTERNAL_READ_RETRY_DELAY_MS: u64 = 15;
const MAX_THEME_IMPORT_BYTES: usize = 2 * 1024 * 1024;
const MAX_PRESETS: usize = 64;

#[derive(Debug, Clone, Copy)]
struct BasePaletteSpec {
    canvas: &'static str,
    rail: &'static str,
    s1: &'static str,
    s2: &'static str,
    s3: &'static str,
    elevated_rgb: (u8, u8, u8),
    scrim: &'static str,
}

fn base_palette_spec(base_id: &str) -> BasePaletteSpec {
    match base_id {
        "midnight" => BasePaletteSpec {
            canvas: "#0b101b",
            rail: "#0e1422",
            s1: "#131a29",
            s2: "#1b2438",
            s3: "#24304a",
            elevated_rgb: (19, 26, 41),
            scrim: "#070b13",
        },
        "espresso" => BasePaletteSpec {
            canvas: "#130f0d",
            rail: "#171210",
            s1: "#1d1714",
            s2: "#271f1b",
            s3: "#332924",
            elevated_rgb: (29, 23, 20),
            scrim: "#0c0908",
        },
        "pine" => BasePaletteSpec {
            canvas: "#0b1310",
            rail: "#0e1714",
            s1: "#131e19",
            s2: "#1a2822",
            s3: "#23342c",
            elevated_rgb: (19, 30, 25),
            scrim: "#070d0b",
        },
        "graphite" => BasePaletteSpec {
            canvas: "#16161a",
            rail: "#1a1a20",
            s1: "#202026",
            s2: "#292932",
            s3: "#33333e",
            elevated_rgb: (32, 32, 38),
            scrim: "#0d0d10",
        },
        "oled" => BasePaletteSpec {
            canvas: "#050507",
            rail: "#0a0a0d",
            s1: "#101014",
            s2: "#18181f",
            s3: "#21212b",
            elevated_rgb: (16, 16, 20),
            scrim: "#030305",
        },
        "basalt" => BasePaletteSpec {
            canvas: "#111318",
            rail: "#14171d",
            s1: "#1a1d24",
            s2: "#222630",
            s3: "#2c313d",
            elevated_rgb: (26, 29, 36),
            scrim: "#0a0c10",
        },
        "amethyst" => BasePaletteSpec {
            canvas: "#13101a",
            rail: "#16131f",
            s1: "#1d1827",
            s2: "#272034",
            s3: "#322942",
            elevated_rgb: (29, 24, 39),
            scrim: "#0b0910",
        },
        _ => BasePaletteSpec {
            canvas: "#0e0e11",
            rail: "#121216",
            s1: "#17171c",
            s2: "#1f1f26",
            s3: "#282831",
            elevated_rgb: (24, 24, 30),
            scrim: "#09090c",
        },
    }
}

fn default_schema_version() -> u32 {
    THEME_SCHEMA_VERSION
}

fn default_revision() -> u64 {
    1
}

fn default_updated_at() -> String {
    format_rfc3339_utc(SystemTime::now())
}

fn default_active_preset_id() -> Option<String> {
    Some(DEFAULT_PRESET_ID.to_string())
}

fn default_base_preset() -> String {
    "obsidian".to_string()
}

fn default_one() -> f64 {
    1.0
}

fn default_zero() -> f64 {
    0.0
}

fn default_true() -> bool {
    true
}

fn default_depth_preset() -> String {
    "matte".to_string()
}

fn default_backdrop_mode() -> String {
    "none".to_string()
}

fn default_accent_mode() -> String {
    "custom".to_string()
}

fn default_accent_hex() -> String {
    DEFAULT_ACCENT_HEX.to_string()
}

fn default_accent_rgb() -> String {
    DEFAULT_ACCENT_RGB.to_string()
}

fn default_semantic_palette() -> String {
    "standard".to_string()
}

fn default_radius_profile() -> String {
    "standard".to_string()
}

fn default_density() -> String {
    "comfortable".to_string()
}

fn default_motion_preset() -> String {
    "fluid_spring".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BaseFineTune {
    #[serde(default = "default_zero")]
    pub hue_shift: f64,
    #[serde(default = "default_zero")]
    pub tint: f64,
    #[serde(default = "default_zero")]
    pub lightness: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for BaseFineTune {
    fn default() -> Self {
        Self {
            hue_shift: 0.0,
            tint: 0.0,
            lightness: 0.0,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemePalette {
    #[serde(default = "default_base_preset")]
    pub base_preset: String,
    #[serde(default)]
    pub base_fine_tune: BaseFineTune,
    #[serde(default = "default_one")]
    pub surface_contrast: f64,
    #[serde(default = "default_one")]
    pub border_strength: f64,
    #[serde(default)]
    pub surface_gradients: bool,
    #[serde(default = "default_zero")]
    pub gradient_strength: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self {
            base_preset: default_base_preset(),
            base_fine_tune: BaseFineTune::default(),
            surface_contrast: 1.0,
            border_strength: 1.0,
            surface_gradients: false,
            gradient_strength: 0.0,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeGlass {
    #[serde(default = "default_depth_preset")]
    pub depth_preset: String,
    #[serde(default = "default_one")]
    pub opacity: f64,
    #[serde(default = "default_backdrop_mode")]
    pub backdrop_mode: String,
    #[serde(default = "default_zero")]
    pub specular_bevel: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeGlass {
    fn default() -> Self {
        Self {
            depth_preset: default_depth_preset(),
            opacity: 1.0,
            backdrop_mode: default_backdrop_mode(),
            specular_bevel: 0.0,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeAccent {
    #[serde(default = "default_accent_mode")]
    pub mode: String,
    #[serde(default = "default_accent_hex")]
    pub hex: String,
    #[serde(default = "default_accent_rgb")]
    pub rgb: String,
    #[serde(default)]
    pub sync_windows_accent: bool,
    #[serde(default = "default_zero")]
    pub glow_strength: f64,
    #[serde(default = "default_semantic_palette")]
    pub semantic_palette: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeAccent {
    fn default() -> Self {
        Self {
            mode: default_accent_mode(),
            hex: default_accent_hex(),
            rgb: default_accent_rgb(),
            sync_windows_accent: false,
            glow_strength: 0.0,
            semantic_palette: default_semantic_palette(),
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeGeometry {
    #[serde(default = "default_radius_profile")]
    pub radius_profile: String,
    #[serde(default = "default_density")]
    pub density: String,
    #[serde(default = "default_one")]
    pub font_scale: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeGeometry {
    fn default() -> Self {
        Self {
            radius_profile: default_radius_profile(),
            density: default_density(),
            font_scale: 1.0,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeMotion {
    #[serde(default = "default_motion_preset")]
    pub preset: String,
    #[serde(default = "default_one")]
    pub speed_scale: f64,
    #[serde(default = "default_true")]
    pub tactile_press: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeMotion {
    fn default() -> Self {
        Self {
            preset: default_motion_preset(),
            speed_scale: 1.0,
            tactile_press: true,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTokens {
    pub bg_canvas: String,
    pub bg_rail: String,
    #[serde(rename = "bgSurface1")]
    pub bg_surface_1: String,
    #[serde(rename = "bgSurface2")]
    pub bg_surface_2: String,
    #[serde(rename = "bgSurface3")]
    pub bg_surface_3: String,
    pub bg_elevated: String,
    pub surface_scrim: String,
    pub scrim_alpha: f64,
    pub scrim_active: bool,
    pub surface_rgb_hi: String,
    pub surface_rgb_lo: String,
    pub border_hairline: String,
    pub border_strong: String,
    pub ink_primary: String,
    pub ink_secondary: String,
    pub ink_muted: String,
    pub ink_disabled: String,
    pub accent_hex: String,
    pub accent_rgb: String,
    pub accent_btn_hex: String,
    pub accent_btn_hover_hex: String,
    pub accent_hover_hex: String,
    pub accent_soft: String,
    pub accent_border: String,
    pub accent_focus: String,
    pub ok_hex: String,
    pub ok_ink: String,
    pub warn_hex: String,
    pub warn_ink: String,
    pub danger_hex: String,
    pub danger_ink: String,
    pub info_hex: String,
    pub info_ink: String,
    pub radius_xs_px: u32,
    pub radius_sm_px: u32,
    pub radius_md_px: u32,
    pub radius_lg_px: u32,
    pub radius_xl_px: u32,
    pub radius_modal_px: u32,
    pub radius_chassis_px: u32,
    pub row_height_px: u32,
    pub density_scale: f64,
    pub font_scale: f64,
    pub motion_duration_scale: f64,
    pub taskbar_height_px: u32,
}

impl Default for ResolvedTokens {
    fn default() -> Self {
        compute_resolved_tokens(
            &ThemePalette::default(),
            &ThemeGlass::default(),
            &ThemeAccent::default(),
            &ThemeGeometry::default(),
            &ThemeMotion::default(),
            None,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemePresetRecord {
    pub id: String,
    pub name: String,
    #[serde(default = "default_updated_at")]
    pub updated_at: String,
    #[serde(default)]
    pub palette: ThemePalette,
    #[serde(default)]
    pub glass: ThemeGlass,
    #[serde(default)]
    pub accent: ThemeAccent,
    #[serde(default)]
    pub geometry: ThemeGeometry,
    #[serde(default)]
    pub motion: ThemeMotion,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeProfile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_revision")]
    pub revision: u64,
    #[serde(default = "default_updated_at")]
    pub updated_at: String,
    #[serde(default = "default_active_preset_id")]
    pub active_preset_id: Option<String>,
    #[serde(default)]
    pub palette: ThemePalette,
    #[serde(default)]
    pub glass: ThemeGlass,
    #[serde(default)]
    pub accent: ThemeAccent,
    #[serde(default)]
    pub geometry: ThemeGeometry,
    #[serde(default)]
    pub motion: ThemeMotion,
    #[serde(default)]
    pub resolved_tokens: ResolvedTokens,
    #[serde(default)]
    pub presets: Vec<ThemePresetRecord>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for ThemeProfile {
    fn default() -> Self {
        let mut p = Self {
            schema_version: THEME_SCHEMA_VERSION,
            revision: 1,
            updated_at: default_updated_at(),
            active_preset_id: default_active_preset_id(),
            palette: ThemePalette::default(),
            glass: ThemeGlass::default(),
            accent: ThemeAccent::default(),
            geometry: ThemeGeometry::default(),
            motion: ThemeMotion::default(),
            resolved_tokens: ResolvedTokens::default(),
            presets: Vec::new(),
            extra: Map::new(),
        };
        p.recompute_resolved_tokens_with_os_accent(None);
        p
    }
}

impl ThemeProfile {
    /// Clamps every numeric value, normalizes enums, and recomputes all 45 `resolvedTokens`.
    pub fn normalize_and_resolve(&mut self) {
        let os_accent = if self.accent.sync_windows_accent {
            read_windows_accent_hex()
        } else {
            None
        };
        self.normalize_and_resolve_with_os_accent(os_accent.as_deref());
    }

    pub fn normalize_and_resolve_with_os_accent(&mut self, os_accent_hex: Option<&str>) {
        if self.schema_version < THEME_SCHEMA_VERSION {
            self.schema_version = THEME_SCHEMA_VERSION;
        }
        if self.revision == 0 {
            self.revision = 1;
        }
        if self.updated_at.trim().is_empty() {
            self.updated_at = default_updated_at();
        }
        normalize_palette(&mut self.palette);
        normalize_glass(&mut self.glass);
        normalize_accent(&mut self.accent);
        normalize_geometry(&mut self.geometry);
        normalize_motion(&mut self.motion);

        if self.presets.len() > MAX_PRESETS {
            self.presets.truncate(MAX_PRESETS);
        }
        let mut seen_preset_ids: HashSet<String> = HashSet::with_capacity(self.presets.len());
        let mut sanitized_presets: Vec<ThemePresetRecord> = Vec::with_capacity(self.presets.len());
        for mut preset in std::mem::take(&mut self.presets) {
            normalize_palette(&mut preset.palette);
            normalize_glass(&mut preset.glass);
            normalize_accent(&mut preset.accent);
            normalize_geometry(&mut preset.geometry);
            normalize_motion(&mut preset.motion);
            if preset.updated_at.trim().is_empty() {
                preset.updated_at = default_updated_at();
            }
            let trimmed_name = preset.name.trim();
            preset.name = if trimmed_name.is_empty() {
                "Пресет".to_string()
            } else {
                trimmed_name.chars().take(MAX_PRESET_NAME_CHARS).collect()
            };
            let trimmed_id = preset.id.trim().to_string();
            let valid_id = !trimmed_id.is_empty()
                && !is_builtin_preset_id(&trimmed_id)
                && !seen_preset_ids.contains(&trimmed_id);
            preset.id = if valid_id {
                trimmed_id
            } else {
                next_unique_custom_preset_id(&seen_preset_ids)
            };
            seen_preset_ids.insert(preset.id.clone());
            sanitized_presets.push(preset);
        }
        self.presets = sanitized_presets;

        self.recompute_resolved_tokens_with_os_accent(os_accent_hex);
    }

    pub fn recompute_resolved_tokens_with_os_accent(&mut self, os_accent_hex: Option<&str>) {
        self.resolved_tokens = compute_resolved_tokens(
            &self.palette,
            &self.glass,
            &self.accent,
            &self.geometry,
            &self.motion,
            os_accent_hex,
        );
    }

    /// Parses the active theme's `resolvedTokens.bgCanvas` hex color into an `(R, G, B)` tuple
    /// for native backdrop solid fallback when OS transparency is disabled (`#0e0e11` fallback).
    pub fn canvas_rgb(&self) -> (u8, u8, u8) {
        parse_hex_rgb(&self.resolved_tokens.bg_canvas).unwrap_or((14, 14, 17))
    }

    /// Returns `true` when the active theme is opaque matte (`backdropMode == "none"` or
    /// `opacity >= 0.999`) requiring `0` DWM blur work.
    pub fn is_opaque_matte(&self) -> bool {
        self.glass.backdrop_mode == "none" || self.glass.opacity >= 0.999
    }

    /// Maps the current Architectural Obsidian glass state onto legacy `backdrop::set_glass_depth`
    /// strings for macOS / backward-compatible bridges.
    pub fn backdrop_depth_key(&self) -> &'static str {
        if self.is_opaque_matte() {
            "solid"
        } else {
            match self.glass.depth_preset.as_str() {
                "frosted" => "obsidian",
                "light" | "liquid" | "matte" => "crystal",
                _ => "crystal",
            }
        }
    }

    /// Compares semantic theme settings (ignoring `revision`, `updatedAt`, and `resolvedTokens`).
    pub fn semantic_eq(&self, other: &Self) -> bool {
        self.schema_version == other.schema_version
            && self.active_preset_id == other.active_preset_id
            && self.palette == other.palette
            && self.glass == other.glass
            && self.accent == other.accent
            && self.geometry == other.geometry
            && self.motion == other.motion
            && self.presets == other.presets
            && self.extra == other.extra
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseFineTunePatch {
    pub hue_shift: Option<f64>,
    pub tint: Option<f64>,
    pub lightness: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePalettePatch {
    pub base_preset: Option<String>,
    pub base_fine_tune: Option<BaseFineTunePatch>,
    pub surface_contrast: Option<f64>,
    pub border_strength: Option<f64>,
    pub surface_gradients: Option<bool>,
    pub gradient_strength: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeGlassPatch {
    pub depth_preset: Option<String>,
    pub opacity: Option<f64>,
    pub backdrop_mode: Option<String>,
    pub specular_bevel: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeAccentPatch {
    pub mode: Option<String>,
    pub hex: Option<String>,
    pub rgb: Option<String>,
    pub sync_windows_accent: Option<bool>,
    pub glow_strength: Option<f64>,
    pub semantic_palette: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeGeometryPatch {
    pub radius_profile: Option<String>,
    pub density: Option<String>,
    pub font_scale: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeMotionPatch {
    pub preset: Option<String>,
    pub speed_scale: Option<f64>,
    pub tactile_press: Option<bool>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePatch {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub active_preset_id: Option<Option<String>>,
    pub palette: Option<ThemePalettePatch>,
    pub glass: Option<ThemeGlassPatch>,
    pub accent: Option<ThemeAccentPatch>,
    pub geometry: Option<ThemeGeometryPatch>,
    pub motion: Option<ThemeMotionPatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeRecoveryNotice {
    pub backup_path: String,
    pub backup_file_name: String,
    pub message: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub enum ThemeWatchEvent {
    Updated(ThemeProfile),
    Recovered {
        profile: ThemeProfile,
        notice: ThemeRecoveryNotice,
    },
}

pub struct ThemeService {
    path: PathBuf,
    profile: ThemeProfile,
    last_written_hash: u64,
    last_written_revision: u64,
    pending_recovery: Option<ThemeRecoveryNotice>,
}

impl ThemeService {
    pub fn load_or_init() -> Self {
        Self::load_or_init_with_paths(
            theme_profile_path(),
            crate::config::config_path(),
            crate::config::legacy_config_path(),
        )
    }

    pub fn load_or_init_with_paths(
        theme_path: PathBuf,
        primary_config_path: PathBuf,
        legacy_config_path: PathBuf,
    ) -> Self {
        if theme_path.exists() {
            match fs::read(&theme_path) {
                Ok(bytes) => {
                    let disk_hash = fnv1a_64(&bytes);
                    match parse_theme_bytes(&bytes) {
                        Ok(mut profile) => {
                            let before_resolved = profile.resolved_tokens.clone();
                            let before_semantic = profile.clone();
                            profile.normalize_and_resolve();
                            // Persist normalized/recomputed resolvedTokens only if missing or changed
                            let needs_rewrite = !profile.semantic_eq(&before_semantic)
                                || profile.resolved_tokens != before_resolved;
                            let written_hash = if needs_rewrite {
                                save_theme_to(&theme_path, &profile).unwrap_or(disk_hash)
                            } else {
                                disk_hash
                            };
                            return Self {
                                path: theme_path,
                                last_written_revision: profile.revision,
                                last_written_hash: written_hash,
                                profile,
                                pending_recovery: None,
                            };
                        }
                        Err(reason) => {
                            let (profile, written_hash, notice) =
                                recover_corrupt_theme(&theme_path, &reason, 1);
                            return Self {
                                path: theme_path,
                                last_written_revision: profile.revision,
                                last_written_hash: written_hash,
                                profile,
                                pending_recovery: Some(notice),
                            };
                        }
                    }
                }
                Err(err) => {
                    let reason = format!("read error: {err}");
                    let (profile, written_hash, notice) =
                        recover_corrupt_theme(&theme_path, &reason, 1);
                    return Self {
                        path: theme_path,
                        last_written_revision: profile.revision,
                        last_written_hash: written_hash,
                        profile,
                        pending_recovery: Some(notice),
                    };
                }
            }
        }

        let mut profile =
            migrate_from_legacy_config_paths(&primary_config_path, &legacy_config_path)
                .unwrap_or_else(ThemeProfile::default);
        profile.normalize_and_resolve();
        let written_hash = save_theme_to(&theme_path, &profile).unwrap_or(0);
        Self {
            path: theme_path,
            last_written_revision: profile.revision,
            last_written_hash: written_hash,
            profile,
            pending_recovery: None,
        }
    }

    pub fn in_memory_default_for_tests() -> Self {
        let profile = ThemeProfile::default();
        Self {
            path: std::env::temp_dir().join("prismbar_test_unused_theme.json"),
            last_written_revision: profile.revision,
            last_written_hash: 0,
            profile,
            pending_recovery: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn snapshot(&self) -> ThemeProfile {
        self.profile.clone()
    }

    pub fn backdrop_depth_key(&self) -> &'static str {
        self.profile.backdrop_depth_key()
    }

    pub fn peek_recovery_notice(&self) -> Option<&ThemeRecoveryNotice> {
        self.pending_recovery.as_ref()
    }

    pub fn consume_recovery_notice(&mut self) -> Option<ThemeRecoveryNotice> {
        self.pending_recovery.take()
    }

    fn commit_profile(
        &mut self,
        mut next: ThemeProfile,
        updated_at: Option<String>,
    ) -> Result<ThemeProfile, String> {
        next.revision = self.profile.revision.saturating_add(1).max(1);
        next.updated_at = updated_at.unwrap_or_else(default_updated_at);
        next.normalize_and_resolve();
        let hash = save_theme_to(&self.path, &next)?;
        self.profile = next.clone();
        self.last_written_hash = hash;
        self.last_written_revision = next.revision;
        Ok(next)
    }

    pub fn apply_patch(&mut self, patch: ThemePatch) -> Result<ThemeProfile, String> {
        let mut next = self.profile.clone();
        apply_patch_to_profile(&mut next, patch);
        self.commit_profile(next, None)
    }

    pub fn reset_to_defaults(&mut self) -> Result<ThemeProfile, String> {
        let mut next = ThemeProfile::default();
        next.presets = self.profile.presets.clone();
        next.extra = self.profile.extra.clone();
        self.commit_profile(next, None)
    }

    pub fn sync_ecosystem_snapshot(&mut self) -> Result<ThemeProfile, String> {
        self.commit_profile(self.profile.clone(), None)
    }

    pub fn save_preset(
        &mut self,
        name: String,
        overwrite_id: Option<String>,
    ) -> Result<ThemeProfile, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Введите название пресета".to_string());
        }
        let clean_name: String = trimmed.chars().take(MAX_PRESET_NAME_CHARS).collect();

        let mut next = self.profile.clone();
        let now_str = default_updated_at();

        if let Some(raw_id) = overwrite_id {
            let target_id = raw_id.trim();
            if !target_id.is_empty() {
                if is_builtin_preset_id(target_id) {
                    return Err("Встроенный пресет нельзя перезаписать".to_string());
                }
                let Some(existing) = next.presets.iter_mut().find(|p| p.id == target_id) else {
                    return Err("Пресет для обновления не найден".to_string());
                };
                existing.name = clean_name;
                existing.updated_at = now_str.clone();
                let mut pal = next.palette.clone();
                pal.extra = merge_extra_maps(&existing.palette.extra, &pal.extra);
                pal.base_fine_tune.extra = merge_extra_maps(
                    &existing.palette.base_fine_tune.extra,
                    &pal.base_fine_tune.extra,
                );
                let mut gl = next.glass.clone();
                gl.extra = merge_extra_maps(&existing.glass.extra, &gl.extra);
                let mut ac = next.accent.clone();
                ac.extra = merge_extra_maps(&existing.accent.extra, &ac.extra);
                let mut geo = next.geometry.clone();
                geo.extra = merge_extra_maps(&existing.geometry.extra, &geo.extra);
                let mut mot = next.motion.clone();
                mot.extra = merge_extra_maps(&existing.motion.extra, &mot.extra);
                existing.palette = pal;
                existing.glass = gl;
                existing.accent = ac;
                existing.geometry = geo;
                existing.motion = mot;
                next.active_preset_id = Some(target_id.to_string());
            } else {
                return Err("Некорректный идентификатор пресета".to_string());
            }
        } else {
            if next.presets.len() >= MAX_PRESETS {
                return Err(format!(
                    "Достигнут лимит пользовательских пресетов ({MAX_PRESETS})"
                ));
            }
            let new_id = next_custom_preset_id(&next.presets);
            next.presets.push(ThemePresetRecord {
                id: new_id.clone(),
                name: clean_name,
                updated_at: now_str.clone(),
                palette: next.palette.clone(),
                glass: next.glass.clone(),
                accent: next.accent.clone(),
                geometry: next.geometry.clone(),
                motion: next.motion.clone(),
                extra: Map::new(),
            });
            next.active_preset_id = Some(new_id);
        }

        self.commit_profile(next, Some(now_str))
    }

    pub fn apply_preset(&mut self, preset_id: String) -> Result<ThemeProfile, String> {
        let target_id = preset_id.trim();
        if target_id.is_empty() {
            return Err("Пресет не найден".to_string());
        }
        let mut next = self.profile.clone();

        if let Some((palette, glass, accent, geometry, motion)) = builtin_preset_groups(target_id) {
            // Preserve unknown forward-compatible group keys while applying built-in values
            let mut p = palette;
            p.extra = self.profile.palette.extra.clone();
            p.base_fine_tune.extra = self.profile.palette.base_fine_tune.extra.clone();
            let mut g = glass;
            g.extra = self.profile.glass.extra.clone();
            let mut a = accent;
            a.extra = self.profile.accent.extra.clone();
            let mut geo = geometry;
            geo.extra = self.profile.geometry.extra.clone();
            let mut m = motion;
            m.extra = self.profile.motion.extra.clone();

            next.palette = p;
            next.glass = g;
            next.accent = a;
            next.geometry = geo;
            next.motion = m;
            next.active_preset_id = Some(target_id.to_string());
        } else if let Some(custom) = self.profile.presets.iter().find(|p| p.id == target_id) {
            let mut p = custom.palette.clone();
            p.extra = merge_extra_maps(&self.profile.palette.extra, &p.extra);
            p.base_fine_tune.extra = merge_extra_maps(
                &self.profile.palette.base_fine_tune.extra,
                &p.base_fine_tune.extra,
            );
            let mut g = custom.glass.clone();
            g.extra = merge_extra_maps(&self.profile.glass.extra, &g.extra);
            let mut a = custom.accent.clone();
            a.extra = merge_extra_maps(&self.profile.accent.extra, &a.extra);
            let mut geo = custom.geometry.clone();
            geo.extra = merge_extra_maps(&self.profile.geometry.extra, &geo.extra);
            let mut m = custom.motion.clone();
            m.extra = merge_extra_maps(&self.profile.motion.extra, &m.extra);

            next.palette = p;
            next.glass = g;
            next.accent = a;
            next.geometry = geo;
            next.motion = m;
            next.active_preset_id = Some(custom.id.clone());
        } else {
            return Err("Пресет не найден".to_string());
        }

        self.commit_profile(next, None)
    }

    pub fn rename_preset(
        &mut self,
        preset_id: String,
        new_name: String,
    ) -> Result<ThemeProfile, String> {
        let target_id = preset_id.trim();
        let trimmed_name = new_name.trim();
        if trimmed_name.is_empty() {
            return Err("Введите название пресета".to_string());
        }
        if is_builtin_preset_id(target_id) {
            return Err("Встроенный пресет нельзя переименовать".to_string());
        }
        let mut next = self.profile.clone();
        let now_str = default_updated_at();
        let Some(preset) = next.presets.iter_mut().find(|p| p.id == target_id) else {
            return Err("Пресет не найден".to_string());
        };
        preset.name = trimmed_name.chars().take(MAX_PRESET_NAME_CHARS).collect();
        preset.updated_at = now_str.clone();

        self.commit_profile(next, Some(now_str))
    }

    pub fn delete_preset(&mut self, preset_id: String) -> Result<ThemeProfile, String> {
        let target_id = preset_id.trim();
        if is_builtin_preset_id(target_id) {
            return Err("Встроенный пресет нельзя удалить".to_string());
        }
        let mut next = self.profile.clone();
        let Some(idx) = next.presets.iter().position(|p| p.id == target_id) else {
            return Err("Пресет не найден".to_string());
        };
        next.presets.remove(idx);
        if next.active_preset_id.as_deref() == Some(target_id) {
            next.active_preset_id = None;
        }

        self.commit_profile(next, None)
    }

    pub fn import_json_str(&mut self, raw: &str) -> Result<ThemeProfile, String> {
        let imported = import_theme_json(raw).map_err(format_russian_theme_import_error)?;
        self.commit_profile(imported, None)
    }

    /// Applies a legacy Settings overlay appearance update without writing to `config.json`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_legacy_bridge_patch(
        &mut self,
        glass_depth: Option<String>,
        theme_preset: Option<String>,
        accent_mode: Option<String>,
        accent_hex: Option<String>,
        accent_rgb: Option<String>,
        surface_gradients: Option<bool>,
        reset_visuals: bool,
    ) -> Result<ThemeProfile, String> {
        if reset_visuals {
            return self.reset_to_defaults();
        }
        let mut patch = ThemePatch::default();
        if let Some(theme) = theme_preset {
            patch.palette.get_or_insert_with(Default::default).base_preset =
                Some(normalize_base_preset(&theme).to_string());
            patch.active_preset_id = Some(None);
        }
        if let Some(grad) = surface_gradients {
            let pal = patch.palette.get_or_insert_with(Default::default);
            pal.surface_gradients = Some(grad);
            pal.gradient_strength = Some(if grad { 0.5 } else { 0.0 });
            patch.active_preset_id = Some(None);
        }
        if let Some(depth) = glass_depth {
            let (mapped_depth, mapped_opacity, mapped_backdrop) = map_legacy_glass_depth(&depth);
            patch.glass = Some(ThemeGlassPatch {
                depth_preset: Some(mapped_depth.to_string()),
                opacity: Some(mapped_opacity),
                backdrop_mode: Some(mapped_backdrop.to_string()),
                specular_bevel: None,
            });
            patch.active_preset_id = Some(None);
        }
        if accent_mode.is_some() || accent_hex.is_some() || accent_rgb.is_some() {
            patch.accent = Some(ThemeAccentPatch {
                mode: accent_mode,
                hex: accent_hex,
                rgb: accent_rgb,
                sync_windows_accent: None,
                glow_strength: None,
                semantic_palette: None,
            });
            patch.active_preset_id = Some(None);
        }
        self.apply_patch(patch)
    }

    /// Called by the debounced parent-directory watcher to inspect external disk updates.
    /// Returns `None` when the file matches PrismBar's own last write or has no semantic diff.
    pub fn reload_from_disk_if_external(&mut self) -> Option<ThemeWatchEvent> {
        if !self.path.exists() {
            return None;
        }
        let bytes = read_file_bytes_with_retries(&self.path)?;
        let disk_hash = fnv1a_64(&bytes);
        if disk_hash == self.last_written_hash {
            return None;
        }

        match parse_theme_bytes(&bytes) {
            Ok(mut parsed) => {
                parsed.normalize_and_resolve();
                let semantic_changed = !parsed.semantic_eq(&self.profile);
                if !semantic_changed && parsed.revision <= self.last_written_revision {
                    self.last_written_hash = disk_hash;
                    return None;
                }
                if parsed.revision <= self.profile.revision {
                    parsed.revision = self.profile.revision.saturating_add(1);
                }
                self.profile = parsed.clone();
                self.last_written_hash = disk_hash;
                self.last_written_revision = parsed.revision;
                Some(ThemeWatchEvent::Updated(parsed))
            }
            Err(reason) => {
                let next_rev = self.profile.revision.saturating_add(1).max(1);
                let (recovered, written_hash, notice) =
                    recover_corrupt_theme(&self.path, &reason, next_rev);
                self.profile = recovered.clone();
                self.last_written_hash = written_hash;
                self.last_written_revision = recovered.revision;
                self.pending_recovery = Some(notice.clone());
                Some(ThemeWatchEvent::Recovered {
                    profile: recovered,
                    notice,
                })
            }
        }
    }
}

pub struct ThemeWatcherHandle {
    stop: Arc<AtomicBool>,
    _watcher: RecommendedWatcher,
    join: Option<JoinHandle<()>>,
}

impl Drop for ThemeWatcherHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

pub fn start_theme_watcher<F>(
    service: Arc<Mutex<ThemeService>>,
    on_event: F,
) -> Result<ThemeWatcherHandle, String>
where
    F: Fn(ThemeWatchEvent) + Send + Sync + 'static,
{
    let theme_path = {
        let guard = service.lock().unwrap_or_else(|e| e.into_inner());
        guard.path().to_path_buf()
    };
    let parent_dir = theme_path
        .parent()
        .ok_or_else(|| "theme.json path has no parent directory".to_string())?
        .to_path_buf();
    fs::create_dir_all(&parent_dir).map_err(|e| format!("create ObsidianShell dir: {e}"))?;

    let target_name = theme_path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "theme.json".to_string());

    let (tx, rx) = mpsc::sync_channel::<()>(16);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cb = Arc::clone(&stop);

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if stop_cb.load(Ordering::Acquire) {
            return;
        }
        let Ok(ev) = res else {
            return;
        };
        if is_relevant_theme_fs_event(&ev, &target_name) {
            let _ = tx.try_send(());
        }
    })
    .map_err(|e| format!("init theme watcher: {e}"))?;

    watcher
        .watch(&parent_dir, RecursiveMode::NonRecursive)
        .map_err(|e| format!("watch ObsidianShell dir: {e}"))?;

    let stop_worker = Arc::clone(&stop);
    let join = thread::Builder::new()
        .name("prismbar-theme-watcher".to_string())
        .spawn(move || {
            let debounce = Duration::from_millis(WATCHER_DEBOUNCE_MS);
            loop {
                if stop_worker.load(Ordering::Acquire) {
                    break;
                }
                match rx.recv_timeout(Duration::from_millis(120)) {
                    Ok(()) => {
                        let mut deadline = Instant::now() + debounce;
                        loop {
                            if stop_worker.load(Ordering::Acquire) {
                                return;
                            }
                            let now = Instant::now();
                            if now >= deadline {
                                break;
                            }
                            match rx.recv_timeout(deadline - now) {
                                Ok(()) => {
                                    deadline = Instant::now() + debounce;
                                }
                                Err(mpsc::RecvTimeoutError::Timeout) => break,
                                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            }
                        }
                        if stop_worker.load(Ordering::Acquire) {
                            return;
                        }
                        let watch_ev = {
                            let mut svc = service.lock().unwrap_or_else(|e| e.into_inner());
                            svc.reload_from_disk_if_external()
                        };
                        if let Some(ev) = watch_ev {
                            on_event(ev);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .map_err(|e| format!("spawn theme watcher thread: {e}"))?;

    Ok(ThemeWatcherHandle {
        stop,
        _watcher: watcher,
        join: Some(join),
    })
}

fn is_relevant_theme_fs_event(ev: &Event, target_name_lower: &str) -> bool {
    if ev.paths.is_empty() {
        return true;
    }
    ev.paths.iter().any(|p| {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        let low = name.to_ascii_lowercase();
        if low.ends_with(".tmp") || low.contains(".corrupt.") {
            return false;
        }
        low == target_name_lower
    })
}

#[cfg(target_os = "windows")]
fn roaming_appdata() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
            .join(r"AppData\Roaming")
    })
}

#[cfg(not(target_os = "windows"))]
fn roaming_appdata() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| {
        dirs::home_dir()
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("Library")
            .join("Application Support")
    })
}

pub fn theme_profile_path() -> PathBuf {
    roaming_appdata().join("ObsidianShell").join("theme.json")
}

pub fn normalize_base_preset(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "midnight" => "midnight",
        "espresso" => "espresso",
        "pine" | "emerald" => "pine",
        "graphite" => "graphite",
        "oled" | "carbon" => "oled",
        "basalt" => "basalt",
        "amethyst" => "amethyst",
        _ => "obsidian",
    }
}

pub fn normalize_depth_preset(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" | "crystal" => "light",
        "frosted" | "obsidian" => "frosted",
        "liquid" => "liquid",
        _ => "matte",
    }
}

pub fn normalize_backdrop_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "blur" => "blur",
        "mica" => "mica",
        "acrylic" => "acrylic",
        _ => "none",
    }
}

pub fn normalize_accent_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "per_space" => "per_space",
        _ => "custom",
    }
}

pub fn normalize_semantic_palette(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "muted" => "muted",
        "high_contrast" => "high_contrast",
        _ => "standard",
    }
}

pub fn normalize_radius_profile(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sharp" => "sharp",
        "soft" => "soft",
        _ => "standard",
    }
}

pub fn normalize_density(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "compact" => "compact",
        "spacious" => "spacious",
        _ => "comfortable",
    }
}

pub fn normalize_motion_preset(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "snappy" => "snappy",
        "none" => "none",
        _ => "fluid_spring",
    }
}

fn clamp_f64(value: f64, default_val: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() {
        return default_val;
    }
    value.clamp(min, max)
}

fn normalize_palette(p: &mut ThemePalette) {
    p.base_preset = normalize_base_preset(&p.base_preset).to_string();
    p.base_fine_tune.hue_shift = clamp_f64(p.base_fine_tune.hue_shift, 0.0, -180.0, 180.0);
    p.base_fine_tune.tint = clamp_f64(p.base_fine_tune.tint, 0.0, -1.0, 1.0);
    p.base_fine_tune.lightness = clamp_f64(p.base_fine_tune.lightness, 0.0, -0.12, 0.12);
    p.surface_contrast = clamp_f64(p.surface_contrast, 1.0, 0.8, 1.4);
    p.border_strength = clamp_f64(p.border_strength, 1.0, 0.0, 2.0);
    p.gradient_strength = clamp_f64(p.gradient_strength, 0.0, 0.0, 1.0);
    if !p.surface_gradients {
        p.gradient_strength = 0.0;
    }
}

fn normalize_glass(g: &mut ThemeGlass) {
    g.depth_preset = normalize_depth_preset(&g.depth_preset).to_string();
    g.opacity = clamp_f64(g.opacity, 1.0, MIN_GLASS_OPACITY, 1.0);
    g.backdrop_mode = normalize_backdrop_mode(&g.backdrop_mode).to_string();
    g.specular_bevel = clamp_f64(g.specular_bevel, 0.0, 0.0, 1.0);
}

pub fn compute_scrim_alpha(opacity: f64) -> f64 {
    let op = clamp_f64(opacity, 1.0, MIN_GLASS_OPACITY, 1.0);
    if op >= SCRIM_THRESHOLD_OPACITY {
        return DEFAULT_SCRIM_ALPHA;
    }
    let t = ((SCRIM_THRESHOLD_OPACITY - op) / (SCRIM_THRESHOLD_OPACITY - MIN_GLASS_OPACITY))
        .clamp(0.0, 1.0);
    ((DEFAULT_SCRIM_ALPHA + t * (MAX_SCRIM_ALPHA - DEFAULT_SCRIM_ALPHA)) * 1000.0).round() / 1000.0
}

pub fn glass_depth_preset_defaults(depth: &str) -> (f64, &'static str, f64) {
    match normalize_depth_preset(depth) {
        "light" => (0.78, "blur", 0.0),
        "frosted" => (0.56, "blur", 0.0),
        "liquid" => (0.36, "blur", 0.6),
        _ => (1.0, "none", 0.0),
    }
}

fn normalize_accent(a: &mut ThemeAccent) {
    a.mode = normalize_accent_mode(&a.mode).to_string();
    let (hex, rgb) = sanitize_hex_rgb(Some(&a.hex), Some(&a.rgb));
    a.hex = hex;
    a.rgb = rgb;
    a.glow_strength = clamp_f64(a.glow_strength, 0.0, 0.0, 1.0);
    a.semantic_palette = normalize_semantic_palette(&a.semantic_palette).to_string();
}

fn normalize_geometry(g: &mut ThemeGeometry) {
    g.radius_profile = normalize_radius_profile(&g.radius_profile).to_string();
    g.density = normalize_density(&g.density).to_string();
    g.font_scale = clamp_f64(g.font_scale, 1.0, 0.90, 1.15);
}

fn normalize_motion(m: &mut ThemeMotion) {
    m.preset = normalize_motion_preset(&m.preset).to_string();
    m.speed_scale = clamp_f64(m.speed_scale, 1.0, 0.5, 2.0);
}

fn apply_patch_to_profile(profile: &mut ThemeProfile, patch: ThemePatch) {
    if let Some(preset_opt) = patch.active_preset_id {
        profile.active_preset_id = preset_opt.and_then(|s| {
            let t = s.trim().to_string();
            (!t.is_empty()).then_some(t)
        });
    }
    if let Some(p) = patch.palette {
        if let Some(v) = p.base_preset {
            profile.palette.base_preset = v;
        }
        if let Some(ft) = p.base_fine_tune {
            if let Some(v) = ft.hue_shift {
                profile.palette.base_fine_tune.hue_shift = v;
            }
            if let Some(v) = ft.tint {
                profile.palette.base_fine_tune.tint = v;
            }
            if let Some(v) = ft.lightness {
                profile.palette.base_fine_tune.lightness = v;
            }
        }
        if let Some(v) = p.surface_contrast {
            profile.palette.surface_contrast = v;
        }
        if let Some(v) = p.border_strength {
            profile.palette.border_strength = v;
        }
        if let Some(v) = p.surface_gradients {
            profile.palette.surface_gradients = v;
        }
        if let Some(v) = p.gradient_strength {
            profile.palette.gradient_strength = v;
        }
    }
    if let Some(g) = patch.glass {
        if let Some(v) = g.depth_preset {
            profile.glass.depth_preset = v;
        }
        if let Some(v) = g.opacity {
            profile.glass.opacity = v;
        }
        if let Some(v) = g.backdrop_mode {
            profile.glass.backdrop_mode = v;
        }
        if let Some(v) = g.specular_bevel {
            profile.glass.specular_bevel = v;
        }
    }
    if let Some(a) = patch.accent {
        if let Some(v) = a.mode {
            profile.accent.mode = v;
        }
        if a.hex.is_some() || a.rgb.is_some() {
            let (hex, rgb) = sanitize_hex_rgb(a.hex.as_deref(), a.rgb.as_deref());
            profile.accent.hex = hex;
            profile.accent.rgb = rgb;
        }
        if let Some(v) = a.sync_windows_accent {
            profile.accent.sync_windows_accent = v;
        }
        if let Some(v) = a.glow_strength {
            profile.accent.glow_strength = v;
        }
        if let Some(v) = a.semantic_palette {
            profile.accent.semantic_palette = v;
        }
    }
    if let Some(g) = patch.geometry {
        if let Some(v) = g.radius_profile {
            profile.geometry.radius_profile = v;
        }
        if let Some(v) = g.density {
            profile.geometry.density = v;
        }
        if let Some(v) = g.font_scale {
            profile.geometry.font_scale = v;
        }
    }
    if let Some(m) = patch.motion {
        if let Some(v) = m.preset {
            profile.motion.preset = v;
        }
        if let Some(v) = m.speed_scale {
            profile.motion.speed_scale = v;
        }
        if let Some(v) = m.tactile_press {
            profile.motion.tactile_press = v;
        }
    }
}

pub fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if body.len() == 6 && body.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&body[0..2], 16).ok()?;
        let g = u8::from_str_radix(&body[2..4], 16).ok()?;
        let b = u8::from_str_radix(&body[4..6], 16).ok()?;
        return Some((r, g, b));
    }
    if body.len() == 3 && body.chars().all(|c| c.is_ascii_hexdigit()) {
        let r = u8::from_str_radix(&body[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&body[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&body[2..3], 16).ok()? * 17;
        return Some((r, g, b));
    }
    None
}

pub fn parse_rgb_triplet(raw: &str) -> Option<(u8, u8, u8)> {
    let parts: Vec<&str> = raw.trim().split(',').collect();
    if parts.len() != 3 {
        return None;
    }
    let r = parts[0].trim().parse::<u8>().ok()?;
    let g = parts[1].trim().parse::<u8>().ok()?;
    let b = parts[2].trim().parse::<u8>().ok()?;
    Some((r, g, b))
}

pub fn format_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn sanitize_hex_rgb(hex: Option<&str>, rgb: Option<&str>) -> (String, String) {
    if let Some((r, g, b)) = hex.and_then(parse_hex_rgb) {
        return (format_hex(r, g, b), format!("{r}, {g}, {b}"));
    }
    if let Some((r, g, b)) = rgb.and_then(parse_rgb_triplet) {
        return (format_hex(r, g, b), format!("{r}, {g}, {b}"));
    }
    (DEFAULT_ACCENT_HEX.to_string(), DEFAULT_ACCENT_RGB.to_string())
}

/// Parses a Windows `HKCU\Software\Microsoft\Windows\DWM\AccentColor` ABGR DWORD (`0xAABBGGRR`)
/// into lowercase `#rrggbb`.
pub fn parse_windows_accent_abgr(abgr: u32) -> String {
    let r = (abgr & 0xFF) as u8;
    let g = ((abgr >> 8) & 0xFF) as u8;
    let b = ((abgr >> 16) & 0xFF) as u8;
    format_hex(r, g, b)
}

#[cfg(target_os = "windows")]
pub fn read_windows_accent_hex() -> Option<String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\DWM"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value: Vec<u16> = "AccentColor"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 == 0 && (data & 0x00FF_FFFF) != 0 {
        Some(parse_windows_accent_abgr(data))
    } else {
        None
    }
}

#[cfg(not(target_os = "windows"))]
pub fn read_windows_accent_hex() -> Option<String> {
    None
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - rf).abs() < 1e-9 {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() < 1e-9 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f64| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    (to_u8(r1), to_u8(g1), to_u8(b1))
}

pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let v = c as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb.0) + 0.7152 * lin(rgb.1) + 0.0722 * lin(rgb.2)
}

pub fn wcag_contrast_ratio(fg: (u8, u8, u8), bg: (u8, u8, u8)) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn adjust_dark_surface_rgb(
    base_rgb: (u8, u8, u8),
    fine: &BaseFineTune,
    contrast_delta: f64,
    max_l: f64,
) -> (u8, u8, u8) {
    let (h, s, l) = rgb_to_hsl(base_rgb.0, base_rgb.1, base_rgb.2);
    let nh = (h + fine.hue_shift).rem_euclid(360.0);
    let ns = if fine.tint >= 0.0 {
        (s + fine.tint * 0.28).clamp(0.0, 0.55)
    } else {
        (s * (1.0 + fine.tint)).clamp(0.0, 0.55)
    };
    // Keep strictly dark surfaces so inkMuted (#9494a3) remains >= 4.5:1 WCAG AA
    let nl = (l + fine.lightness * 0.45 + contrast_delta).clamp(0.015, max_l);
    hsl_to_rgb(nh, ns, nl)
}

fn resolve_ink_muted_for_surface(s3_rgb: (u8, u8, u8)) -> String {
    let base_rgb: (u8, u8, u8) = (0x94, 0x94, 0xa3);
    if wcag_contrast_ratio(base_rgb, s3_rgb) >= 4.5 {
        return "#9494a3".to_string();
    }
    let (h, s, start_l) = rgb_to_hsl(base_rgb.0, base_rgb.1, base_rgb.2);
    let mut candidate = base_rgb;
    let mut l = start_l + 0.004;
    while l <= 0.85 {
        candidate = hsl_to_rgb(h, s, l);
        if wcag_contrast_ratio(candidate, s3_rgb) >= 4.5 {
            break;
        }
        l += 0.004;
    }
    format_hex(candidate.0, candidate.1, candidate.2)
}

fn derive_accent_variants(hex: &str) -> (String, String, String) {
    if hex.eq_ignore_ascii_case(DEFAULT_ACCENT_HEX) {
        return (
            "#bd461a".to_string(),
            "#a63a13".to_string(),
            "#e56c3c".to_string(),
        );
    }
    let rgb = parse_hex_rgb(hex).unwrap_or((217, 88, 38));
    let (h, s, l) = rgb_to_hsl(rgb.0, rgb.1, rgb.2);
    let white = (244u8, 244u8, 246u8);
    let mut btn_l = (l - 0.06).clamp(0.18, 0.48);
    let mut btn_rgb = hsl_to_rgb(h, (s * 1.04).clamp(0.0, 1.0), btn_l);
    for _ in 0..24 {
        if wcag_contrast_ratio(white, btn_rgb) >= 4.5 || btn_l <= 0.16 {
            break;
        }
        btn_l = (btn_l - 0.02).max(0.16);
        btn_rgb = hsl_to_rgb(h, (s * 1.04).clamp(0.0, 1.0), btn_l);
    }
    let btn_hover_rgb = hsl_to_rgb(h, (s * 1.06).clamp(0.0, 1.0), (btn_l - 0.05).max(0.12));
    let hover_rgb = hsl_to_rgb(h, (s * 0.98).clamp(0.0, 1.0), (l + 0.07).min(0.72));
    (
        format_hex(btn_rgb.0, btn_rgb.1, btn_rgb.2),
        format_hex(btn_hover_rgb.0, btn_hover_rgb.1, btn_hover_rgb.2),
        format_hex(hover_rgb.0, hover_rgb.1, hover_rgb.2),
    )
}

fn format_alpha_3(alpha: f64) -> String {
    let rounded = (alpha.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
    let s = format!("{rounded:.3}");
    let trimmed = s.trim_end_matches('0');
    if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    }
}

pub fn compute_resolved_tokens(
    palette: &ThemePalette,
    glass: &ThemeGlass,
    accent: &ThemeAccent,
    geometry: &ThemeGeometry,
    motion: &ThemeMotion,
    os_accent_hex: Option<&str>,
) -> ResolvedTokens {
    let base_id = normalize_base_preset(&palette.base_preset);
    let spec = base_palette_spec(base_id);

    let fine_is_default = palette.base_fine_tune.hue_shift.abs() < 1e-6
        && palette.base_fine_tune.tint.abs() < 1e-6
        && palette.base_fine_tune.lightness.abs() < 1e-6
        && (palette.surface_contrast - 1.0).abs() < 1e-6;

    let (canvas_rgb, rail_rgb, s1_rgb, s2_rgb, s3_rgb, elevated_rgb, scrim_hex) = if fine_is_default
    {
        (
            parse_hex_rgb(spec.canvas).unwrap_or((14, 14, 17)),
            parse_hex_rgb(spec.rail).unwrap_or((18, 18, 22)),
            parse_hex_rgb(spec.s1).unwrap_or((23, 23, 28)),
            parse_hex_rgb(spec.s2).unwrap_or((31, 31, 38)),
            parse_hex_rgb(spec.s3).unwrap_or((40, 40, 49)),
            spec.elevated_rgb,
            spec.scrim.to_string(),
        )
    } else {
        let c_spread = (palette.surface_contrast - 1.0) * 0.035;
        let base_canvas = parse_hex_rgb(spec.canvas).unwrap_or((14, 14, 17));
        let base_rail = parse_hex_rgb(spec.rail).unwrap_or((18, 18, 22));
        let base_s1 = parse_hex_rgb(spec.s1).unwrap_or((23, 23, 28));
        let base_s2 = parse_hex_rgb(spec.s2).unwrap_or((31, 31, 38));
        let base_s3 = parse_hex_rgb(spec.s3).unwrap_or((40, 40, 49));
        let c = adjust_dark_surface_rgb(base_canvas, &palette.base_fine_tune, -c_spread * 0.5, 0.12);
        let r = adjust_dark_surface_rgb(base_rail, &palette.base_fine_tune, 0.0, 0.14);
        let s1 = adjust_dark_surface_rgb(base_s1, &palette.base_fine_tune, c_spread * 0.4, 0.16);
        let s2 = adjust_dark_surface_rgb(base_s2, &palette.base_fine_tune, c_spread * 0.8, 0.19);
        let s3 = adjust_dark_surface_rgb(base_s3, &palette.base_fine_tune, c_spread * 1.1, 0.22);
        let elev = adjust_dark_surface_rgb(spec.elevated_rgb, &palette.base_fine_tune, 0.0, 0.17);
        let scrim_rgb = adjust_dark_surface_rgb(
            parse_hex_rgb(spec.scrim).unwrap_or((9, 9, 12)),
            &palette.base_fine_tune,
            -0.01,
            0.08,
        );
        (
            c,
            r,
            s1,
            s2,
            s3,
            elev,
            format_hex(scrim_rgb.0, scrim_rgb.1, scrim_rgb.2),
        )
    };

    let border_mult = clamp_f64(palette.border_strength, 1.0, 0.0, 2.0);
    let hairline_alpha = (0.075 * border_mult).clamp(0.0, 0.40);
    let strong_alpha = (0.155 * border_mult).clamp(0.0, 0.55);

    let effective_accent_src = if accent.sync_windows_accent {
        os_accent_hex.unwrap_or(accent.hex.as_str())
    } else {
        accent.hex.as_str()
    };
    let (accent_hex, accent_rgb) = sanitize_hex_rgb(Some(effective_accent_src), Some(&accent.rgb));
    let (accent_btn_hex, accent_btn_hover_hex, accent_hover_hex) =
        derive_accent_variants(&accent_hex);

    let (ok_hex, ok_ink, warn_hex, warn_ink, danger_hex, danger_ink, info_hex, info_ink) =
        match normalize_semantic_palette(&accent.semantic_palette) {
            "muted" => (
                "#429972", "#6ec29c", "#bf8c40", "#dcb16d", "#c46268", "#e0959a", "#4ea3c8",
                "#88c8e4",
            ),
            "high_contrast" => (
                "#4ade80", "#86efac", "#fbbf24", "#fde68a", "#f87171", "#fecaca", "#38bdf8",
                "#bae6fd",
            ),
            _ => (
                "#2ea06b", "#5cd49b", "#d9912b", "#f3b558", "#d95555", "#fca5a5", "#38bdf8",
                "#7dd3fc",
            ),
        };

    let (r_xs, r_sm, r_md, r_lg, r_xl, r_modal, r_chassis) =
        match normalize_radius_profile(&geometry.radius_profile) {
            "sharp" => (4, 6, 6, 8, 10, 10, 14),
            "soft" => (8, 10, 14, 16, 18, 20, 24),
            _ => (6, 8, 10, 12, 14, 16, 20),
        };

    let (row_height_px, density_scale) = match normalize_density(&geometry.density) {
        "compact" => (30, 0.85),
        "spacious" => (42, 1.15),
        _ => (36, 1.0),
    };

    let font_scale = clamp_f64(geometry.font_scale, 1.0, 0.90, 1.15);
    let speed_scale = clamp_f64(motion.speed_scale, 1.0, 0.5, 2.0);
    let motion_duration_scale = match normalize_motion_preset(&motion.preset) {
        "none" => 0.0,
        "snappy" => ((0.65 / speed_scale) * 100.0).round() / 100.0,
        _ => ((1.0 / speed_scale) * 100.0).round() / 100.0,
    };

    let opacity = clamp_f64(glass.opacity, 1.0, MIN_GLASS_OPACITY, 1.0);
    let scrim_active = opacity < SCRIM_THRESHOLD_OPACITY;
    let ink_muted = resolve_ink_muted_for_surface(s3_rgb);

    ResolvedTokens {
        bg_canvas: format_hex(canvas_rgb.0, canvas_rgb.1, canvas_rgb.2),
        bg_rail: format_hex(rail_rgb.0, rail_rgb.1, rail_rgb.2),
        bg_surface_1: format_hex(s1_rgb.0, s1_rgb.1, s1_rgb.2),
        bg_surface_2: format_hex(s2_rgb.0, s2_rgb.1, s2_rgb.2),
        bg_surface_3: format_hex(s3_rgb.0, s3_rgb.1, s3_rgb.2),
        bg_elevated: format!(
            "rgba({}, {}, {}, 0.97)",
            elevated_rgb.0, elevated_rgb.1, elevated_rgb.2
        ),
        surface_scrim: scrim_hex,
        scrim_alpha: compute_scrim_alpha(opacity),
        scrim_active,
        surface_rgb_hi: format!("{}, {}, {}", s1_rgb.0, s1_rgb.1, s1_rgb.2),
        surface_rgb_lo: format!("{}, {}, {}", canvas_rgb.0, canvas_rgb.1, canvas_rgb.2),
        border_hairline: format!("rgba(244, 244, 246, {})", format_alpha_3(hairline_alpha)),
        border_strong: format!("rgba(244, 244, 246, {})", format_alpha_3(strong_alpha)),
        ink_primary: "#f4f4f6".to_string(),
        ink_secondary: "#a6a6b2".to_string(),
        ink_muted,
        ink_disabled: "#646473".to_string(),
        accent_hex,
        accent_rgb: accent_rgb.clone(),
        accent_btn_hex,
        accent_btn_hover_hex,
        accent_hover_hex,
        accent_soft: format!("rgba({accent_rgb}, 0.14)"),
        accent_border: format!("rgba({accent_rgb}, 0.36)"),
        accent_focus: format!("rgba({accent_rgb}, 0.64)"),
        ok_hex: ok_hex.to_string(),
        ok_ink: ok_ink.to_string(),
        warn_hex: warn_hex.to_string(),
        warn_ink: warn_ink.to_string(),
        danger_hex: danger_hex.to_string(),
        danger_ink: danger_ink.to_string(),
        info_hex: info_hex.to_string(),
        info_ink: info_ink.to_string(),
        radius_xs_px: r_xs,
        radius_sm_px: r_sm,
        radius_md_px: r_md,
        radius_lg_px: r_lg,
        radius_xl_px: r_xl,
        radius_modal_px: r_modal,
        radius_chassis_px: r_chassis,
        row_height_px,
        density_scale,
        font_scale,
        motion_duration_scale,
        taskbar_height_px: LOCKED_TASKBAR_HEIGHT_PX,
    }
}

fn map_legacy_glass_depth(depth: &str) -> (&'static str, f64, &'static str) {
    match depth.trim().to_ascii_lowercase().as_str() {
        "light" => ("light", 0.78, "blur"),
        "frosted" => ("frosted", 0.56, "blur"),
        "liquid" => ("liquid", 0.36, "blur"),
        "crystal" => ("light", 0.64, "blur"),
        "obsidian" => ("frosted", 0.74, "blur"),
        "solid" | "matte" => ("matte", 1.0, "none"),
        _ => ("matte", 1.0, "none"),
    }
}

pub fn migrate_from_legacy_config_json(raw: &str) -> Option<ThemeProfile> {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let obj = val.as_object()?;

    let raw_theme = obj.get("themePreset").and_then(|v| v.as_str());
    let raw_glass = obj.get("glassDepth").and_then(|v| v.as_str());
    let raw_accent_mode = obj.get("accentMode").and_then(|v| v.as_str());
    let raw_accent_hex = obj.get("accentHex").and_then(|v| v.as_str());
    let raw_accent_rgb = obj.get("accentRgb").and_then(|v| v.as_str());
    let raw_gradients = obj.get("surfaceGradients").and_then(|v| v.as_bool());
    let raw_hover_glow = obj.get("hoverGlow").and_then(|v| v.as_bool());

    let theme_is_default = raw_theme
        .map(|s| s.trim().eq_ignore_ascii_case("obsidian"))
        .unwrap_or(true);
    let glass_is_default = raw_glass
        .map(|s| s.trim().eq_ignore_ascii_case("obsidian"))
        .unwrap_or(true);
    let accent_mode_is_default = raw_accent_mode
        .map(|s| s.trim().eq_ignore_ascii_case("per_space"))
        .unwrap_or(true);
    let accent_hex_is_default = raw_accent_hex
        .map(|s| s.trim().eq_ignore_ascii_case("#818cf8"))
        .unwrap_or(true);
    let gradients_is_default = raw_gradients.unwrap_or(true);
    let hover_glow_is_default = raw_hover_glow.unwrap_or(true);

    if theme_is_default
        && glass_is_default
        && accent_mode_is_default
        && accent_hex_is_default
        && gradients_is_default
        && hover_glow_is_default
    {
        // Untouched legacy Indigo defaults -> upgrade cleanly to Architectural Obsidian matte Terracotta
        return Some(ThemeProfile::default());
    }

    let mut profile = ThemeProfile::default();
    profile.active_preset_id = None;

    if let Some(theme) = raw_theme {
        profile.palette.base_preset = normalize_base_preset(theme).to_string();
    }

    if let Some(glass) = raw_glass {
        let (depth, opacity, backdrop) = map_legacy_glass_depth(glass);
        profile.glass.depth_preset = depth.to_string();
        profile.glass.opacity = opacity;
        profile.glass.backdrop_mode = backdrop.to_string();
    }

    let mode = raw_accent_mode.map(normalize_accent_mode).unwrap_or("custom");
    profile.accent.mode = mode.to_string();
    if mode == "custom" {
        let (hex, rgb) = sanitize_hex_rgb(raw_accent_hex, raw_accent_rgb);
        profile.accent.hex = hex;
        profile.accent.rgb = rgb;
    } else if let Some(h) = raw_accent_hex {
        if !h.trim().eq_ignore_ascii_case("#818cf8") {
            let (hex, rgb) = sanitize_hex_rgb(Some(h), raw_accent_rgb);
            profile.accent.hex = hex;
            profile.accent.rgb = rgb;
        }
    }

    if let Some(grad) = raw_gradients {
        profile.palette.surface_gradients = grad;
        profile.palette.gradient_strength = if grad { 0.5 } else { 0.0 };
    }

    profile.normalize_and_resolve();
    Some(profile)
}

pub fn migrate_from_legacy_config_paths(primary: &Path, legacy: &Path) -> Option<ThemeProfile> {
    for candidate in [primary, legacy] {
        if candidate.is_file() {
            if let Ok(raw) = fs::read_to_string(candidate) {
                if let Some(migrated) = migrate_from_legacy_config_json(&raw) {
                    return Some(migrated);
                }
            }
        }
    }
    None
}

pub fn parse_theme_bytes(bytes: &[u8]) -> Result<ThemeProfile, String> {
    if bytes.is_empty() {
        return Err("empty theme.json".to_string());
    }
    if bytes.len() > MAX_THEME_IMPORT_BYTES {
        return Err("theme.json exceeds 2 MiB limit".to_string());
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("invalid utf-8: {e}"))?;
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if trimmed.is_empty() {
        return Err("empty theme.json".to_string());
    }
    let val: Value = serde_json::from_str(trimmed).map_err(|e| format!("invalid json: {e}"))?;
    if !val.is_object() {
        return Err("theme.json root must be a JSON object".to_string());
    }
    serde_json::from_value::<ThemeProfile>(val).map_err(|e| format!("invalid theme schema: {e}"))
}

pub fn export_theme_json(profile: &ThemeProfile) -> Result<String, String> {
    serde_json::to_string_pretty(profile).map_err(|e| format!("serialize theme: {e}"))
}

pub fn import_theme_json(raw: &str) -> Result<ThemeProfile, String> {
    let mut profile = parse_theme_bytes(raw.as_bytes())?;
    profile.normalize_and_resolve();
    Ok(profile)
}

/// Reads an imported theme JSON file while enforcing the `2 MiB` (`MAX_THEME_IMPORT_BYTES`)
/// ceiling before allocating unbounded memory or decoding UTF-8.
pub fn read_theme_import_file(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path)
        .map_err(|e| format!("Не удалось прочитать профиль темы: {e}"))?;
    if let Ok(meta) = file.metadata() {
        if meta.len() > MAX_THEME_IMPORT_BYTES as u64 {
            return Err("Файл профиля темы превышает лимит 2 МБ".to_string());
        }
    }
    let mut buf = Vec::new();
    file.take((MAX_THEME_IMPORT_BYTES as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Не удалось прочитать профиль темы: {e}"))?;
    if buf.len() > MAX_THEME_IMPORT_BYTES {
        return Err("Файл профиля темы превышает лимит 2 МБ".to_string());
    }
    String::from_utf8(buf)
        .map_err(|_| "Неверный формат JSON профиля темы: файл должен быть в кодировке UTF-8".to_string())
}

fn merge_extra_maps(base: &Map<String, Value>, overlay: &Map<String, Value>) -> Map<String, Value> {
    let mut merged = base.clone();
    for (k, v) in overlay {
        merged.insert(k.clone(), v.clone());
    }
    merged
}

fn format_russian_theme_import_error(err: String) -> String {
    if err.contains("empty theme.json") {
        "Пустой JSON профиля темы".to_string()
    } else if err.contains("exceeds 2 MiB") {
        "Файл профиля темы превышает лимит 2 МБ".to_string()
    } else if err.contains("must be a JSON object") {
        "Профиль темы должен быть JSON-объектом".to_string()
    } else {
        format!("Неверный формат JSON профиля темы: {err}")
    }
}

fn next_unique_custom_preset_id(seen: &HashSet<String>) -> String {
    static PRESET_SEQ: AtomicU64 = AtomicU64::new(1);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    loop {
        let seq = PRESET_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("preset-{ts}-{seq}");
        if !is_builtin_preset_id(&candidate) && !seen.contains(&candidate) {
            return candidate;
        }
    }
}

fn next_custom_preset_id(existing: &[ThemePresetRecord]) -> String {
    let seen: HashSet<String> = existing.iter().map(|p| p.id.clone()).collect();
    next_unique_custom_preset_id(&seen)
}

fn read_file_bytes_with_retries(path: &Path) -> Option<Vec<u8>> {
    for attempt in 0..=EXTERNAL_READ_RETRIES {
        match fs::read(path) {
            Ok(bytes) => return Some(bytes),
            Err(err) => {
                let retryable = is_retryable_fs_error(&err);
                if retryable && attempt < EXTERNAL_READ_RETRIES {
                    thread::sleep(Duration::from_millis(EXTERNAL_READ_RETRY_DELAY_MS));
                    continue;
                }
                return None;
            }
        }
    }
    None
}

fn is_retryable_fs_error(err: &std::io::Error) -> bool {
    if err.kind() == ErrorKind::PermissionDenied {
        return true;
    }
    matches!(err.raw_os_error(), Some(5) | Some(32))
}

fn sibling_tmp_path(path: &Path) -> PathBuf {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "theme.json".to_string());
    path.with_file_name(format!("{file_name}.{pid}.{seq}.tmp"))
}

pub fn save_theme_to(path: &Path, profile: &ThemeProfile) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(profile).map_err(|e| format!("serialize theme: {e}"))?;
    let bytes = json.as_bytes();
    let digest = fnv1a_64(bytes);
    let tmp = sibling_tmp_path(path);

    let write_res = (|| -> Result<(), String> {
        let mut file = fs::File::create(&tmp).map_err(|e| format!("create tmp: {e}"))?;
        file.write_all(bytes).map_err(|e| format!("write tmp: {e}"))?;
        file.sync_all().map_err(|e| format!("sync tmp: {e}"))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    let mut last_err = None;
    for attempt in 0..=SAVE_RENAME_RETRIES {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(digest),
            Err(err) => {
                let retryable = is_retryable_fs_error(&err) && !path.is_dir();
                last_err = Some(err);
                if retryable && attempt < SAVE_RENAME_RETRIES {
                    thread::sleep(Duration::from_millis(SAVE_RENAME_RETRY_DELAY_MS));
                    continue;
                }
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp);
    Err(format!(
        "rename theme tmp: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    ))
}

pub fn build_corrupt_backup_path(theme_path: &Path, now: SystemTime) -> PathBuf {
    let stamp = format_backup_stamp_utc(now);
    let base_name = format!("theme.corrupt.{stamp}.json");
    let first = theme_path.with_file_name(&base_name);
    if !first.exists() {
        return first;
    }
    for idx in 1..=999u32 {
        let candidate = theme_path.with_file_name(format!("theme.corrupt.{stamp}-{idx}.json"));
        if !candidate.exists() {
            return candidate;
        }
    }
    theme_path.with_file_name(format!("theme.corrupt.{stamp}-overflow.json"))
}

fn recover_corrupt_theme(
    theme_path: &Path,
    reason: &str,
    revision: u64,
) -> (ThemeProfile, u64, ThemeRecoveryNotice) {
    let backup_path = build_corrupt_backup_path(theme_path, SystemTime::now());
    if theme_path.is_file() {
        if fs::rename(theme_path, &backup_path).is_err() {
            let _ = fs::copy(theme_path, &backup_path);
        }
    }
    let mut defaults = ThemeProfile::default();
    defaults.revision = revision.max(1);
    defaults.updated_at = default_updated_at();
    defaults.normalize_and_resolve();
    let written_hash = save_theme_to(theme_path, &defaults).unwrap_or(0);
    let backup_file_name = backup_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "theme.corrupt.json".to_string());
    let notice = ThemeRecoveryNotice {
        backup_path: backup_path.to_string_lossy().into_owned(),
        backup_file_name: backup_file_name.clone(),
        message: format!(
            "Профиль темы был повреждён — сохранён бэкап ({backup_file_name}), восстановлен Обсидиан"
        ),
        reason: reason.to_string(),
    };
    (defaults, written_hash, notice)
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn civil_from_unix_secs(unix_secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400) as u32;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (Gregorian calendar)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32, hour, minute, second)
}

pub fn format_rfc3339_utc(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d, hh, mm, ss) = civil_from_unix_secs(secs);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub fn format_backup_stamp_utc(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d, hh, mm, ss) = civil_from_unix_secs(secs);
    format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir_for(name: &str) -> PathBuf {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("prismbar_theme_{name}_{pid}_{uniq}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn first_run_defaults_match_ad8_schema_and_45_resolved_tokens() {
        let dir = temp_dir_for("defaults");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let primary_cfg = dir.join("PrismBar").join("config.json");
        let legacy_cfg = dir.join("TestBar").join("config.json");

        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            primary_cfg,
            legacy_cfg,
        );
        assert!(theme_path.exists());
        assert!(svc.consume_recovery_notice().is_none());

        let p = svc.snapshot();
        assert_eq!(p.schema_version, 1);
        assert_eq!(p.revision, 1);
        assert_eq!(p.active_preset_id.as_deref(), Some("architectural-obsidian"));
        assert_eq!(p.palette.base_preset, "obsidian");
        assert!(!p.palette.surface_gradients);
        assert_eq!(p.glass.depth_preset, "matte");
        assert_eq!(p.glass.opacity, 1.0);
        assert_eq!(p.glass.backdrop_mode, "none");
        assert_eq!(p.accent.mode, "custom");
        assert_eq!(p.accent.hex, "#d95826");
        assert_eq!(p.accent.rgb, "217, 88, 38");
        assert_eq!(p.geometry.radius_profile, "standard");
        assert_eq!(p.geometry.density, "comfortable");
        assert_eq!(p.geometry.font_scale, 1.0);
        assert_eq!(p.motion.preset, "fluid_spring");
        assert_eq!(p.motion.speed_scale, 1.0);
        assert!(p.motion.tactile_press);

        let rt = &p.resolved_tokens;
        assert_eq!(rt.bg_canvas, "#0e0e11");
        assert_eq!(rt.bg_rail, "#121216");
        assert_eq!(rt.bg_surface_1, "#17171c");
        assert_eq!(rt.bg_surface_2, "#1f1f26");
        assert_eq!(rt.bg_surface_3, "#282831");
        assert_eq!(rt.bg_elevated, "rgba(24, 24, 30, 0.97)");
        assert_eq!(rt.surface_scrim, "#09090c");
        assert!(
            (0.22..=0.38).contains(&rt.scrim_alpha),
            "scrim_alpha {} must stay within smooth 0.22..=0.38 range",
            rt.scrim_alpha
        );
        assert!(!rt.scrim_active);
        assert_eq!(rt.surface_rgb_hi, "23, 23, 28");
        assert_eq!(rt.surface_rgb_lo, "14, 14, 17");
        assert_eq!(rt.border_hairline, "rgba(244, 244, 246, 0.075)");
        assert_eq!(rt.border_strong, "rgba(244, 244, 246, 0.155)");
        assert_eq!(rt.ink_primary, "#f4f4f6");
        assert_eq!(rt.ink_secondary, "#a6a6b2");
        assert_eq!(rt.ink_muted, "#9494a3");
        assert_eq!(rt.ink_disabled, "#646473");
        assert_eq!(rt.accent_hex, "#d95826");
        assert_eq!(rt.accent_rgb, "217, 88, 38");
        assert_eq!(rt.accent_btn_hex, "#bd461a");
        assert_eq!(rt.accent_btn_hover_hex, "#a63a13");
        assert_eq!(rt.accent_hover_hex, "#e56c3c");
        assert_eq!(rt.accent_soft, "rgba(217, 88, 38, 0.14)");
        assert_eq!(rt.accent_border, "rgba(217, 88, 38, 0.36)");
        assert_eq!(rt.accent_focus, "rgba(217, 88, 38, 0.64)");
        assert_eq!(rt.ok_hex, "#2ea06b");
        assert_eq!(rt.ok_ink, "#5cd49b");
        assert_eq!(rt.warn_hex, "#d9912b");
        assert_eq!(rt.warn_ink, "#f3b558");
        assert_eq!(rt.danger_hex, "#d95555");
        assert_eq!(rt.danger_ink, "#fca5a5");
        assert_eq!(rt.info_hex, "#38bdf8");
        assert_eq!(rt.info_ink, "#7dd3fc");
        assert_eq!(rt.radius_xs_px, 6);
        assert_eq!(rt.radius_sm_px, 8);
        assert_eq!(rt.radius_md_px, 10);
        assert_eq!(rt.radius_lg_px, 12);
        assert_eq!(rt.radius_xl_px, 14);
        assert_eq!(rt.radius_modal_px, 16);
        assert_eq!(rt.radius_chassis_px, 20);
        assert_eq!(rt.row_height_px, 36);
        assert_eq!(rt.density_scale, 1.0);
        assert_eq!(rt.font_scale, 1.0);
        assert_eq!(rt.motion_duration_scale, 1.0);
        assert_eq!(rt.taskbar_height_px, 58);

        // Verify exact serialized JSON key names on disk (all 45 resolvedTokens keys)
        let disk_val: Value =
            serde_json::from_str(&fs::read_to_string(&theme_path).unwrap()).unwrap();
        let rt_obj = disk_val["resolvedTokens"].as_object().unwrap();
        assert_eq!(rt_obj.len(), 45);
        assert!(rt_obj.contains_key("bgSurface1"));
        assert!(rt_obj.contains_key("bgSurface2"));
        assert!(rt_obj.contains_key("bgSurface3"));
        assert_eq!(rt_obj["taskbarHeightPx"], 58);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untouched_legacy_config_upgrades_to_architectural_obsidian_matte_terracotta() {
        let dir = temp_dir_for("untouched_legacy");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let primary_cfg = dir.join("PrismBar").join("config.json");
        let legacy_cfg = dir.join("TestBar").join("config.json");
        fs::create_dir_all(legacy_cfg.parent().unwrap()).unwrap();
        fs::write(
            &legacy_cfg,
            r##"{
              "themePreset": "obsidian",
              "glassDepth": "obsidian",
              "accentMode": "per_space",
              "accentHex": "#818CF8",
              "accentRgb": "129,140,248",
              "surfaceGradients": true,
              "hoverGlow": true
            }"##,
        )
        .unwrap();

        let svc = ThemeService::load_or_init_with_paths(theme_path, primary_cfg, legacy_cfg);
        let p = svc.snapshot();
        assert_eq!(p.palette.base_preset, "obsidian");
        assert_eq!(p.glass.depth_preset, "matte");
        assert_eq!(p.glass.opacity, 1.0);
        assert_eq!(p.glass.backdrop_mode, "none");
        assert_eq!(p.accent.mode, "custom");
        assert_eq!(p.accent.hex, "#d95826");
        assert!(!p.palette.surface_gradients);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_legacy_config_migrates_carbon_oled_emerald_pine_glass_and_custom_accent() {
        let dir = temp_dir_for("custom_legacy");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let primary_cfg = dir.join("PrismBar").join("config.json");
        let legacy_cfg = dir.join("TestBar").join("config.json");
        fs::create_dir_all(primary_cfg.parent().unwrap()).unwrap();
        fs::create_dir_all(legacy_cfg.parent().unwrap()).unwrap();

        // Legacy fallback has emerald + solid, primary has carbon + crystal + custom accent
        fs::write(
            &legacy_cfg,
            r#"{"themePreset":"emerald","glassDepth":"solid","accentMode":"per_space"}"#,
        )
        .unwrap();
        fs::write(
            &primary_cfg,
            r##"{
              "themePreset": "carbon",
              "glassDepth": "crystal",
              "accentMode": "custom",
              "accentHex": "#2db57d",
              "surfaceGradients": false
            }"##,
        )
        .unwrap();

        let svc = ThemeService::load_or_init_with_paths(theme_path, primary_cfg, legacy_cfg.clone());
        let p = svc.snapshot();
        assert_eq!(p.palette.base_preset, "oled");
        assert_eq!(p.glass.depth_preset, "light");
        assert_eq!(p.glass.opacity, 0.64);
        assert_eq!(p.glass.backdrop_mode, "blur");
        assert!(p.resolved_tokens.scrim_active);
        assert_eq!(p.accent.mode, "custom");
        assert_eq!(p.accent.hex, "#2db57d");
        assert_eq!(p.accent.rgb, "45, 181, 125");
        assert!(!p.palette.surface_gradients);

        // Verify emerald->pine & solid->matte & obsidian->frosted mappings directly
        let pine_solid = migrate_from_legacy_config_json(
            r#"{"themePreset":"emerald","glassDepth":"solid","accentMode":"per_space"}"#,
        )
        .unwrap();
        assert_eq!(pine_solid.palette.base_preset, "pine");
        assert_eq!(pine_solid.glass.depth_preset, "matte");
        assert_eq!(pine_solid.glass.opacity, 1.0);
        assert_eq!(pine_solid.glass.backdrop_mode, "none");

        let frosted = migrate_from_legacy_config_json(
            r#"{"themePreset":"midnight","glassDepth":"obsidian","accentMode":"per_space"}"#,
        )
        .unwrap();
        assert_eq!(frosted.palette.base_preset, "midnight");
        assert_eq!(frosted.glass.depth_preset, "frosted");
        assert_eq!(frosted.glass.opacity, 0.74);
        assert_eq!(frosted.glass.backdrop_mode, "blur");
        assert!(!frosted.resolved_tokens.scrim_active);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clamping_enum_sanitization_scrim_threshold_and_taskbar_lock() {
        let mut p = ThemeProfile::default();
        p.palette.base_preset = "invalid-light-theme".into();
        p.palette.base_fine_tune.hue_shift = 999.0;
        p.palette.base_fine_tune.tint = -5.0;
        p.palette.base_fine_tune.lightness = f64::NAN;
        p.palette.surface_contrast = 0.2;
        p.palette.border_strength = 9.0;
        p.palette.surface_gradients = true;
        p.palette.gradient_strength = 4.0;
        p.glass.depth_preset = "neon".into();
        p.glass.opacity = 0.1;
        p.glass.backdrop_mode = "magic".into();
        p.glass.specular_bevel = -2.0;
        p.accent.mode = "bogus".into();
        p.accent.hex = "not-hex".into();
        p.accent.rgb = "bad".into();
        p.accent.glow_strength = f64::INFINITY;
        p.accent.semantic_palette = "weird".into();
        p.geometry.radius_profile = "round".into();
        p.geometry.density = "compact".into();
        p.geometry.font_scale = 2.0;
        p.motion.preset = "turbo".into();
        p.motion.speed_scale = 0.1;

        p.normalize_and_resolve_with_os_accent(None);
        assert_eq!(p.palette.base_preset, "obsidian");
        assert_eq!(p.palette.base_fine_tune.hue_shift, 180.0);
        assert_eq!(p.palette.base_fine_tune.tint, -1.0);
        assert_eq!(p.palette.base_fine_tune.lightness, 0.0);
        assert_eq!(p.palette.surface_contrast, 0.8);
        assert_eq!(p.palette.border_strength, 2.0);
        assert_eq!(p.palette.gradient_strength, 1.0);
        assert_eq!(p.glass.depth_preset, "matte");
        assert_eq!(p.glass.opacity, 0.28);
        assert_eq!(p.glass.backdrop_mode, "none");
        assert_eq!(p.glass.specular_bevel, 0.0);
        assert_eq!(p.accent.mode, "custom");
        assert_eq!(p.accent.hex, DEFAULT_ACCENT_HEX);
        assert_eq!(p.accent.glow_strength, 0.0);
        assert_eq!(p.accent.semantic_palette, "standard");
        assert_eq!(p.geometry.radius_profile, "standard");
        assert_eq!(p.geometry.density, "compact");
        assert_eq!(p.geometry.font_scale, 1.15);
        assert_eq!(p.motion.preset, "fluid_spring");
        assert_eq!(p.motion.speed_scale, 0.5);
        assert!(p.resolved_tokens.scrim_active);
        assert_eq!(p.resolved_tokens.taskbar_height_px, 58);

        // Exact scrim threshold boundary: 0.69 -> true, 0.70 -> false
        p.glass.opacity = 0.69;
        p.normalize_and_resolve_with_os_accent(None);
        assert!(p.resolved_tokens.scrim_active);

        p.glass.opacity = 0.70;
        p.normalize_and_resolve_with_os_accent(None);
        assert!(!p.resolved_tokens.scrim_active);

        // Taskbar height remains locked at 52 across spacious density and 1.15 font scale
        p.geometry.density = "spacious".into();
        p.geometry.font_scale = 1.15;
        p.normalize_and_resolve_with_os_accent(None);
        assert_eq!(p.resolved_tokens.row_height_px, 42);
        assert_eq!(p.resolved_tokens.taskbar_height_px, 58);

        // Backdrop opacity/mode gating: Mica/Acrylic/Blur with opacity < 1.0 activates even when depthPreset == "matte"
        p.glass.depth_preset = "matte".into();
        p.glass.backdrop_mode = "mica".into();
        p.glass.opacity = 0.78;
        p.normalize_and_resolve_with_os_accent(None);
        assert!(!p.is_opaque_matte());
        assert_eq!(p.backdrop_depth_key(), "crystal");

        // backdropMode == "none" stays opaque even when depthPreset != "matte" and opacity < 1.0
        p.glass.depth_preset = "frosted".into();
        p.glass.backdrop_mode = "none".into();
        p.glass.opacity = 0.72;
        p.normalize_and_resolve_with_os_accent(None);
        assert!(p.is_opaque_matte());
        assert_eq!(p.backdrop_depth_key(), "solid");

        // Windows ABGR accent conversion helper
        assert_eq!(parse_windows_accent_abgr(0xFF26_58D9), "#d95826");
        p.accent.sync_windows_accent = true;
        p.normalize_and_resolve_with_os_accent(Some("#4f86f7"));
        assert_eq!(p.resolved_tokens.accent_hex, "#4f86f7");
        assert_eq!(p.resolved_tokens.accent_rgb, "79, 134, 247");
    }

    #[test]
    fn wcag_aa_contrast_holds_across_all_8_bases_and_scrim() {
        for &base in BASE_PRESETS {
            let mut p = ThemeProfile::default();
            p.palette.base_preset = base.to_string();
            p.normalize_and_resolve_with_os_accent(None);
            let rt = &p.resolved_tokens;

            let inks = [
                ("inkPrimary", parse_hex_rgb(&rt.ink_primary).unwrap()),
                ("inkSecondary", parse_hex_rgb(&rt.ink_secondary).unwrap()),
                ("inkMuted", parse_hex_rgb(&rt.ink_muted).unwrap()),
            ];
            let bgs = [
                ("bgCanvas", parse_hex_rgb(&rt.bg_canvas).unwrap()),
                ("bgRail", parse_hex_rgb(&rt.bg_rail).unwrap()),
                ("bgSurface1", parse_hex_rgb(&rt.bg_surface_1).unwrap()),
                ("bgSurface2", parse_hex_rgb(&rt.bg_surface_2).unwrap()),
                ("bgSurface3", parse_hex_rgb(&rt.bg_surface_3).unwrap()),
                ("surfaceScrim", parse_hex_rgb(&rt.surface_scrim).unwrap()),
            ];
            for (ink_name, ink_rgb) in inks {
                for (bg_name, bg_rgb) in bgs {
                    let ratio = wcag_contrast_ratio(ink_rgb, bg_rgb);
                    assert!(
                        ratio >= 4.5,
                        "base={base} {ink_name} on {bg_name} contrast {ratio:.2} < 4.5"
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_keys_preserved_across_read_patch_save_reload() {
        let dir = temp_dir_for("unknown_keys");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        fs::create_dir_all(theme_path.parent().unwrap()).unwrap();

        let seed = r##"{
          "schemaVersion": 1,
          "revision": 4,
          "updatedAt": "2026-11-24T10:00:00Z",
          "futureRootFlag": "keep-me",
          "palette": {
            "basePreset": "basalt",
            "baseFineTune": { "hueShift": 0, "tint": 0, "lightness": 0, "futureFineKey": 42 },
            "futurePaletteKey": true
          },
          "glass": { "depthPreset": "matte", "opacity": 1.0, "backdropMode": "none", "futureGlassKey": "ok" },
          "accent": { "mode": "custom", "hex": "#4f86f7", "futureAccentKey": [1, 2] },
          "geometry": { "radiusProfile": "sharp", "density": "compact", "fontScale": 1.0, "futureGeo": "yes" },
          "motion": { "preset": "snappy", "speedScale": 1.0, "tactilePress": true, "futureMotion": 7 },
          "presets": [
            {
              "id": "p1",
              "name": "Мой стиль",
              "updatedAt": "2026-11-24T10:00:00Z",
              "futurePresetMeta": "preserved"
            }
          ]
        }"##;
        fs::write(&theme_path, seed).unwrap();

        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        );
        let updated = svc
            .apply_patch(ThemePatch {
                accent: Some(ThemeAccentPatch {
                    hex: Some("#2db57d".into()),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.revision, 5);

        let disk_val: Value =
            serde_json::from_str(&fs::read_to_string(&theme_path).unwrap()).unwrap();
        assert_eq!(disk_val["futureRootFlag"], "keep-me");
        assert_eq!(disk_val["palette"]["futurePaletteKey"], true);
        assert_eq!(disk_val["palette"]["baseFineTune"]["futureFineKey"], 42);
        assert_eq!(disk_val["glass"]["futureGlassKey"], "ok");
        assert_eq!(disk_val["accent"]["futureAccentKey"], serde_json::json!([1, 2]));
        assert_eq!(disk_val["geometry"]["futureGeo"], "yes");
        assert_eq!(disk_val["motion"]["futureMotion"], 7);
        assert_eq!(disk_val["presets"][0]["futurePresetMeta"], "preserved");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_theme_json_creates_timestamped_backup_restores_defaults_and_emits_single_notice() {
        let dir = temp_dir_for("corrupt");
        let obs_dir = dir.join("ObsidianShell");
        let theme_path = obs_dir.join("theme.json");
        fs::create_dir_all(&obs_dir).unwrap();
        fs::write(&theme_path, "{broken json").unwrap();

        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        );
        let notice = svc
            .consume_recovery_notice()
            .expect("must return single recovery notice");
        assert!(notice.backup_file_name.starts_with("theme.corrupt."));
        assert!(notice.backup_file_name.ends_with(".json"));
        assert!(Path::new(&notice.backup_path).exists());
        assert_eq!(fs::read_to_string(&notice.backup_path).unwrap(), "{broken json");
        // Strictly single-consume toast
        assert!(svc.consume_recovery_notice().is_none());

        // Restored file is valid Architectural Obsidian defaults
        let reloaded = parse_theme_bytes(&fs::read(&theme_path).unwrap()).unwrap();
        assert_eq!(reloaded.palette.base_preset, "obsidian");
        assert_eq!(reloaded.accent.hex, DEFAULT_ACCENT_HEX);

        // Also test empty file and non-object JSON ("[]")
        fs::write(&theme_path, "").unwrap();
        let ev_empty = svc.reload_from_disk_if_external();
        assert!(matches!(ev_empty, Some(ThemeWatchEvent::Recovered { .. })));

        fs::write(&theme_path, "[]").unwrap();
        let ev = svc.reload_from_disk_if_external();
        assert!(matches!(ev, Some(ThemeWatchEvent::Recovered { .. })));
        let backups: Vec<_> = fs::read_dir(&obs_dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("theme.corrupt.")
            })
            .collect();
        assert!(backups.len() >= 3, "subsequent corrupt backups must not overwrite earlier ones");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_patch_json_deserializes_explicit_null_active_preset_id() {
        let omitted: ThemePatch = serde_json::from_str("{}").unwrap();
        assert!(omitted.active_preset_id.is_none());

        let cleared: ThemePatch = serde_json::from_str(r#"{"activePresetId": null}"#).unwrap();
        assert_eq!(cleared.active_preset_id, Some(None));

        let set_val: ThemePatch =
            serde_json::from_str(r#"{"activePresetId": "studio-custom"}"#).unwrap();
        assert_eq!(set_val.active_preset_id, Some(Some("studio-custom".to_string())));

        let mut profile = ThemeProfile::default();
        assert_eq!(
            profile.active_preset_id.as_deref(),
            Some("architectural-obsidian")
        );
        apply_patch_to_profile(&mut profile, omitted);
        assert_eq!(
            profile.active_preset_id.as_deref(),
            Some("architectural-obsidian")
        );
        apply_patch_to_profile(&mut profile, cleared);
        assert_eq!(profile.active_preset_id, None);
        apply_patch_to_profile(&mut profile, set_val);
        assert_eq!(profile.active_preset_id.as_deref(), Some("studio-custom"));
    }

    #[test]
    fn debounced_watcher_propagates_external_edit_within_150ms_and_ignores_self_writes() {
        let dir = temp_dir_for("watcher");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let svc = Arc::new(Mutex::new(ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        )));

        let (tx, rx) = mpsc::channel::<(Instant, ThemeWatchEvent)>();
        let _handle = start_theme_watcher(Arc::clone(&svc), move |ev| {
            let _ = tx.send((Instant::now(), ev));
        })
        .expect("start theme watcher");

        // Give OS watcher brief moment to register
        thread::sleep(Duration::from_millis(50));

        // 1. Self-write must NOT echo-loop through watcher
        {
            let mut guard = svc.lock().unwrap();
            guard
                .apply_patch(ThemePatch {
                    accent: Some(ThemeAccentPatch {
                        hex: Some("#4f86f7".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                })
                .unwrap();
        }
        assert!(
            rx.recv_timeout(Duration::from_millis(120)).is_err(),
            "self-write must be deduplicated without emitting watcher echo"
        );

        // 2. External atomic write WITHOUT bumping revision must still emit within <= 150ms
        let mut ext = svc.lock().unwrap().snapshot();
        ext.palette.base_preset = "pine".into();
        ext.glass.depth_preset = "liquid".into();
        ext.glass.opacity = 0.62;
        ext.glass.backdrop_mode = "blur".into();
        // Deliberately keep old revision to prove digest+semantic detection works
        let tmp = theme_path.with_file_name("external.edit.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&ext).unwrap()).unwrap();
        let write_started = Instant::now();
        fs::rename(&tmp, &theme_path).unwrap();

        let (received_at, ev) = rx
            .recv_timeout(Duration::from_millis(500))
            .expect("watcher must notify on external atomic edit");
        let elapsed_ms = received_at.duration_since(write_started).as_millis();
        match ev {
            ThemeWatchEvent::Updated(updated) => {
                assert_eq!(updated.palette.base_preset, "pine");
                assert_eq!(updated.resolved_tokens.bg_canvas, "#0b1310");
                assert!(updated.resolved_tokens.scrim_active);
                assert!(updated.revision > ext.revision);
            }
            other => panic!("expected Updated event, got {other:?}"),
        }
        assert!(
            elapsed_ms <= 250,
            "watcher propagation took {elapsed_ms}ms (target <=150ms nominal, <=250ms CI margin)"
        );

        drop(_handle);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn style_presets_crud_builtin_custom_rename_delete_and_unknown_key_preservation() {
        let dir = temp_dir_for("presets_crud");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        );

        // Apply built-in presets
        let oled = svc
            .apply_preset(BUILTIN_PRESET_NIGHT_OLED.to_string())
            .expect("apply night-oled");
        assert_eq!(oled.active_preset_id.as_deref(), Some("night-oled"));
        assert_eq!(oled.palette.base_preset, "oled");
        assert_eq!(oled.accent.hex, "#4f86f7");
        assert_eq!(oled.motion.preset, "snappy");

        let frosted = svc
            .apply_preset(BUILTIN_PRESET_FROSTED_BASALT.to_string())
            .expect("apply frosted-basalt");
        assert_eq!(frosted.active_preset_id.as_deref(), Some("frosted-basalt"));
        assert_eq!(frosted.palette.base_preset, "basalt");
        assert_eq!(frosted.glass.depth_preset, "frosted");
        assert_eq!(frosted.glass.opacity, 0.76);
        assert_eq!(frosted.glass.backdrop_mode, "blur");
        assert_eq!(frosted.accent.hex, "#2db57d");

        // Built-ins cannot be renamed, deleted, or overwritten
        assert!(svc
            .rename_preset(DEFAULT_PRESET_ID.to_string(), "Новый".to_string())
            .is_err());
        assert!(svc.delete_preset(DEFAULT_PRESET_ID.to_string()).is_err());
        assert!(svc
            .save_preset("Test".to_string(), Some(DEFAULT_PRESET_ID.to_string()))
            .is_err());
        assert!(svc.save_preset("   ".to_string(), None).is_err());

        // Customize and save custom preset
        svc.apply_patch(ThemePatch {
            palette: Some(ThemePalettePatch {
                base_preset: Some("espresso".to_string()),
                ..Default::default()
            }),
            accent: Some(ThemeAccentPatch {
                hex: Some("#e59f30".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap();

        let saved = svc.save_preset("  Мой Эспрессо  ".to_string(), None).unwrap();
        assert_eq!(saved.presets.len(), 1);
        let custom_id = saved.presets[0].id.clone();
        assert_eq!(saved.presets[0].name, "Мой Эспрессо");
        assert_eq!(saved.active_preset_id.as_deref(), Some(custom_id.as_str()));

        // Inject unknown key inside custom preset AND inside active profile group on disk
        let mut disk_val: Value =
            serde_json::from_str(&fs::read_to_string(&theme_path).unwrap()).unwrap();
        disk_val["presets"][0]["futurePresetTag"] = Value::String("keep".into());
        disk_val["presets"][0]["palette"]["presetGroupExtra"] = Value::String("keep-preset".into());
        disk_val["palette"]["activeGroupExtra"] = Value::String("keep-active".into());
        fs::write(&theme_path, serde_json::to_string_pretty(&disk_val).unwrap()).unwrap();
        let mut reloaded_svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        );

        let renamed = reloaded_svc
            .rename_preset(custom_id.clone(), "Тёплый Эспрессо".to_string())
            .unwrap();
        assert_eq!(renamed.presets[0].name, "Тёплый Эспрессо");
        assert_eq!(
            renamed.presets[0].extra.get("futurePresetTag"),
            Some(&Value::String("keep".into()))
        );

        // Overwriting an existing custom preset preserves its nested group unknown keys
        let overwritten = reloaded_svc
            .save_preset("Тёплый Эспрессо".to_string(), Some(custom_id.clone()))
            .unwrap();
        assert_eq!(
            overwritten.presets[0].palette.extra.get("presetGroupExtra"),
            Some(&Value::String("keep-preset".into()))
        );

        // Switch to obsidian, then switch back to custom preset: active profile group extra survives
        reloaded_svc
            .apply_preset(DEFAULT_PRESET_ID.to_string())
            .unwrap();
        assert_eq!(reloaded_svc.snapshot().palette.base_preset, "obsidian");
        let applied_custom = reloaded_svc.apply_preset(custom_id.clone()).unwrap();
        assert_eq!(applied_custom.palette.base_preset, "espresso");
        assert_eq!(applied_custom.accent.hex, "#e59f30");
        assert_eq!(
            applied_custom.palette.extra.get("activeGroupExtra"),
            Some(&Value::String("keep-active".into()))
        );

        // Deleting active custom preset clears activePresetId while preserving active styling
        let after_del = reloaded_svc.delete_preset(custom_id.clone()).unwrap();
        assert!(after_del.presets.is_empty());
        assert_eq!(after_del.active_preset_id, None);
        assert_eq!(after_del.palette.base_preset, "espresso");
        assert!(reloaded_svc.delete_preset(custom_id).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_theme_json_monotonic_revision_clamping_and_error_rejection() {
        let dir = temp_dir_for("import_json");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none1.json"),
            dir.join("none2.json"),
        );

        // Advance revision to 4
        for _ in 0..3 {
            svc.sync_ecosystem_snapshot().unwrap();
        }
        assert_eq!(svc.snapshot().revision, 4);

        // Invalid inputs rejected without mutating state
        assert!(svc.import_json_str("").is_err());
        assert!(svc.import_json_str("[]").is_err());
        assert!(svc.import_json_str("{broken").is_err());
        assert_eq!(svc.snapshot().revision, 4);

        // Valid JSON with lower revision (1), out-of-range opacity, and unknown key
        let imported = svc
            .import_json_str(
                r##"{
                  "schemaVersion": 1,
                  "revision": 1,
                  "futureRoot": "preserved",
                  "palette": { "basePreset": "pine" },
                  "glass": { "depthPreset": "liquid", "opacity": 0.25, "backdropMode": "blur" },
                  "accent": { "mode": "custom", "hex": "#9a75f5" },
                  "geometry": { "radiusProfile": "sharp", "density": "compact", "fontScale": 1.15 },
                  "motion": { "preset": "snappy", "speedScale": 1.5, "tactilePress": false }
                }"##,
            )
            .expect("import valid theme json");

        assert_eq!(imported.revision, 5, "revision must stay strictly monotonic");
        assert_eq!(imported.palette.base_preset, "pine");
        assert_eq!(imported.glass.opacity, 0.28, "opacity clamped to AD-8 min");
        assert!(imported.resolved_tokens.scrim_active);
        assert_eq!(imported.resolved_tokens.accent_hex, "#9a75f5");
        assert_eq!(imported.resolved_tokens.taskbar_height_px, 58);
        assert_eq!(
            imported.extra.get("futureRoot"),
            Some(&Value::String("preserved".into()))
        );

        // Oversized binary file is rejected before unbounded allocation or UTF-8 decoding
        let huge_path = dir.join("oversized.json");
        fs::write(&huge_path, vec![0xFFu8; MAX_THEME_IMPORT_BYTES + 16]).unwrap();
        let huge_err = read_theme_import_file(&huge_path).unwrap_err();
        assert!(
            huge_err.contains("превышает лимит 2 МБ"),
            "expected Russian 2 MiB error, got: {huge_err}"
        );

        // Imported presets with colliding built-in, empty, or duplicate IDs are sanitized cleanly
        let sanitized = svc
            .import_json_str(
                r##"{
                  "schemaVersion": 1,
                  "presets": [
                    { "id": "architectural-obsidian", "name": "Collision" },
                    { "id": "  ", "name": "EmptyId" },
                    { "id": "dup-1", "name": "FirstDup" },
                    { "id": "dup-1", "name": "SecondDup" }
                  ]
                }"##,
            )
            .expect("import with colliding preset IDs");
        assert_eq!(sanitized.presets.len(), 4);
        let ids: HashSet<&str> = sanitized.presets.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), 4, "all imported preset IDs must be unique");
        assert!(
            sanitized.presets.iter().all(|p| !p.id.is_empty() && !is_builtin_preset_id(&p.id)),
            "imported custom preset IDs must never be empty or collide with built-in IDs"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_profile_preserves_in_memory_state_on_write_failure() {
        let dir = temp_dir_for("commit_write_failure");
        let theme_path = dir.join("ObsidianShell").join("theme.json");
        let mut svc = ThemeService::load_or_init_with_paths(
            theme_path.clone(),
            dir.join("none.json"),
            dir.join("none2.json"),
        );

        let initial = svc
            .apply_patch(ThemePatch {
                palette: Some(ThemePalettePatch {
                    base_preset: Some("midnight".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .expect("initial patch succeeds");
        assert_eq!(initial.revision, 2);
        assert_eq!(initial.palette.base_preset, "midnight");
        let prior_hash = svc.last_written_hash;
        let prior_rev = svc.last_written_revision;

        // Replace theme.json with a directory so save_theme_to deterministically fails fast
        fs::remove_file(&theme_path).unwrap();
        fs::create_dir(&theme_path).unwrap();

        let err = svc
            .apply_patch(ThemePatch {
                palette: Some(ThemePalettePatch {
                    base_preset: Some("espresso".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .expect_err("write to directory target must fail");
        assert!(err.contains("rename theme tmp"), "unexpected error: {err}");
        assert_eq!(svc.snapshot().revision, 2);
        assert_eq!(svc.snapshot().palette.base_preset, "midnight");
        assert_eq!(svc.last_written_hash, prior_hash);
        assert_eq!(svc.last_written_revision, prior_rev);
        assert!(svc.reset_to_defaults().is_err());
        assert_eq!(svc.snapshot().palette.base_preset, "midnight");
        assert!(svc.sync_ecosystem_snapshot().is_err());
        assert_eq!(svc.snapshot().revision, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
