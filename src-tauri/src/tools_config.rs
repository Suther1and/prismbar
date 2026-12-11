//! Canonical configuration structs, atomic patch types, hotkey validation,
//! and shared IPC DTOs for PrismBar Native Tools:
//! - Module A: Window Snap («Привязка окон»)
//! - Module B: Screenshots («Скриншоты»)
//!
//! Both tools default to OFF (`enabled = false`) on fresh install so PrismBar's
//! baseline runtime behavior and memory footprint are untouched until enabled.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const WINDOW_SNAP_GAP_MAX_PX: u32 = 40;
pub const SNAP_BP_MIN_SIZE: u16 = 1;
pub const SNAP_BP_MAX: u16 = 10_000;

pub const SCREENSHOT_AFTER_SELECT_COPY: &str = "copy";
pub const SCREENSHOT_AFTER_SELECT_EDIT: &str = "edit";

pub const SCREENSHOT_HISTORY_LIMIT_DEFAULT: u32 = 500;
pub const SCREENSHOT_HISTORY_LIMIT_MIN: u32 = 10;
pub const SCREENSHOT_HISTORY_LIMIT_MAX: u32 = 5_000;

pub const SCREENSHOT_HISTORY_DAYS_DEFAULT: u32 = 30;
pub const SCREENSHOT_HISTORY_DAYS_MAX: u32 = 3_650;

pub const SCREENSHOT_UPLOAD_HOST_LITTERBOX: &str = "litterbox";
pub const SCREENSHOT_UPLOAD_HOST_TMPFILES: &str = "tmpfiles";
pub const SCREENSHOT_UPLOAD_HOST_CUSTOM: &str = "custom";

pub const SCREENSHOT_UPLOAD_TTL_1H: &str = "1h";
pub const SCREENSHOT_UPLOAD_TTL_12H: &str = "12h";
pub const SCREENSHOT_UPLOAD_TTL_24H: &str = "24h";
pub const SCREENSHOT_UPLOAD_TTL_72H: &str = "72h";

pub const BEAUTIFY_PRESET_MAX: u8 = 15;
pub const BEAUTIFY_PADDING_DEFAULT: u8 = 1;
pub const BEAUTIFY_PADDING_MAX: u8 = 2;

/// Default screenshot hotkey: `VK_HOME` (`0x24`), no modifiers.
pub const DEFAULT_SCREENSHOT_HOTKEY_VK: u16 = 0x24;

/// Modifier bitmask inside packed `SHOT_HOTKEY` (`vk | (mods << 16) | (enabled << 31)`).
pub const HOTKEY_MOD_CTRL: u32 = 1 << 0;
pub const HOTKEY_MOD_ALT: u32 = 1 << 1;
pub const HOTKEY_MOD_SHIFT: u32 = 1 << 2;
pub const HOTKEY_MOD_WIN: u32 = 1 << 3;
pub const HOTKEY_PACKED_ENABLED_BIT: u32 = 1 << 31;

fn default_true() -> bool {
    true
}

fn default_hotkey_vk() -> u16 {
    DEFAULT_SCREENSHOT_HOTKEY_VK
}

fn default_after_select() -> String {
    SCREENSHOT_AFTER_SELECT_COPY.to_string()
}

fn default_history_limit() -> u32 {
    SCREENSHOT_HISTORY_LIMIT_DEFAULT
}

fn default_history_days() -> u32 {
    SCREENSHOT_HISTORY_DAYS_DEFAULT
}

fn default_upload_host() -> String {
    SCREENSHOT_UPLOAD_HOST_LITTERBOX.to_string()
}

fn default_upload_ttl() -> String {
    SCREENSHOT_UPLOAD_TTL_24H.to_string()
}

fn default_beautify_padding() -> u8 {
    BEAUTIFY_PADDING_DEFAULT
}

// ======================= MODULE A: WINDOW SNAP SETTINGS =======================

/// Saved per-app placement preset stored in basis points (`0..=10000`) of monitor work area.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapPreset {
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub x_bp: u16,
    #[serde(default)]
    pub y_bp: u16,
    #[serde(default)]
    pub w_bp: u16,
    #[serde(default)]
    pub h_bp: u16,
    #[serde(default)]
    pub saved_at: u64,
}

impl SnapPreset {
    pub fn normalize(&mut self) -> bool {
        let mut changed = false;
        let trimmed_name = self.display_name.trim().to_string();
        if self.display_name != trimmed_name {
            self.display_name = trimmed_name;
            changed = true;
        }
        let x = self.x_bp.min(SNAP_BP_MAX);
        if self.x_bp != x {
            self.x_bp = x;
            changed = true;
        }
        let y = self.y_bp.min(SNAP_BP_MAX);
        if self.y_bp != y {
            self.y_bp = y;
            changed = true;
        }
        let w = self.w_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX);
        if self.w_bp != w {
            self.w_bp = w;
            changed = true;
        }
        let h = self.h_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX);
        if self.h_bp != h {
            self.h_bp = h;
            changed = true;
        }
        changed
    }
}

/// Automatically remembered per-app landscape size in basis points (`1..=10000`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LearnedSize {
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub w_bp: u16,
    #[serde(default)]
    pub h_bp: u16,
    #[serde(default)]
    pub tall: bool,
}

impl LearnedSize {
    pub fn normalize(&mut self) -> bool {
        let mut changed = false;
        let trimmed_name = self.display_name.trim().to_string();
        if self.display_name != trimmed_name {
            self.display_name = trimmed_name;
            changed = true;
        }
        let w = self.w_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX);
        if self.w_bp != w {
            self.w_bp = w;
            changed = true;
        }
        let h = self.h_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX);
        if self.h_bp != h {
            self.h_bp = h;
            changed = true;
        }
        changed
    }
}

/// Canonical settings for Module A: Window Snap («Привязка окон»).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowSnapSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub remember_sizes: bool,
    #[serde(default = "default_true")]
    pub center_magnet: bool,
    #[serde(default)]
    pub gap_px: u32,
    #[serde(default = "default_true")]
    pub elevated_windows: bool,
    #[serde(default = "default_true")]
    pub snap_own_windows: bool,
    #[serde(default)]
    pub presets: BTreeMap<String, SnapPreset>,
    #[serde(default)]
    pub learned: BTreeMap<String, LearnedSize>,
    #[serde(default)]
    pub exclusions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from_standalone: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standalone_exe_path: Option<String>,
    /// Exact autostart entry IDs disabled by PrismBar during companion handoff so `revert_handoff`
    /// only re-enables what PrismBar itself disabled (`M4`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handoff_disabled_autostart: Vec<String>,
}

impl Default for WindowSnapSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            remember_sizes: true,
            center_magnet: true,
            gap_px: 0,
            elevated_windows: true,
            snap_own_windows: true,
            presets: BTreeMap::new(),
            learned: BTreeMap::new(),
            exclusions: BTreeMap::new(),
            migrated_from_standalone: None,
            standalone_exe_path: None,
            handoff_disabled_autostart: Vec::new(),
        }
    }
}

impl WindowSnapSettings {
    pub fn normalize(&mut self) -> bool {
        let mut changed = false;

        let clamped_gap = self.gap_px.min(WINDOW_SNAP_GAP_MAX_PX);
        if self.gap_px != clamped_gap {
            self.gap_px = clamped_gap;
            changed = true;
        }

        let mut cleaned_presets = BTreeMap::new();
        for (raw_key, mut preset) in self.presets.clone() {
            let key = raw_key.trim().to_ascii_lowercase();
            if key.is_empty() {
                changed = true;
                continue;
            }
            if key != raw_key {
                changed = true;
            }
            if preset.normalize() {
                changed = true;
            }
            cleaned_presets.insert(key, preset);
        }
        if cleaned_presets != self.presets {
            self.presets = cleaned_presets;
            changed = true;
        }

        let mut cleaned_learned = BTreeMap::new();
        for (raw_key, mut learned) in self.learned.clone() {
            let key = raw_key.trim().to_ascii_lowercase();
            if key.is_empty() {
                changed = true;
                continue;
            }
            if key != raw_key {
                changed = true;
            }
            if learned.normalize() {
                changed = true;
            }
            cleaned_learned.insert(key, learned);
        }
        if cleaned_learned != self.learned {
            self.learned = cleaned_learned;
            changed = true;
        }

        let mut cleaned_exclusions = BTreeMap::new();
        for (raw_key, raw_name) in self.exclusions.clone() {
            let key = raw_key.trim().to_ascii_lowercase();
            if key.is_empty() {
                changed = true;
                continue;
            }
            let name = raw_name.trim().to_string();
            let final_name = if name.is_empty() { key.clone() } else { name };
            if key != raw_key || final_name != raw_name {
                changed = true;
            }
            cleaned_exclusions.insert(key, final_name);
        }
        if cleaned_exclusions != self.exclusions {
            self.exclusions = cleaned_exclusions;
            changed = true;
        }

        let norm_exe = self
            .standalone_exe_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if norm_exe != self.standalone_exe_path {
            self.standalone_exe_path = norm_exe;
            changed = true;
        }

        if normalize_string_id_list(&mut self.handoff_disabled_autostart) {
            changed = true;
        }

        changed
    }
}

fn normalize_string_id_list(list: &mut Vec<String>) -> bool {
    let mut cleaned: Vec<String> = Vec::with_capacity(list.len());
    for raw in list.iter() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !cleaned.iter().any(|s| s.eq_ignore_ascii_case(trimmed)) {
            cleaned.push(trimmed.to_string());
        }
    }
    if cleaned != *list {
        *list = cleaned;
        true
    } else {
        false
    }
}

/// Command-scoped atomic patch for `WindowSnapSettings` (`AD-4`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowSnapSettingsPatch {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub remember_sizes: Option<bool>,
    #[serde(default)]
    pub center_magnet: Option<bool>,
    #[serde(default)]
    pub gap_px: Option<u32>,
    #[serde(default)]
    pub elevated_windows: Option<bool>,
    #[serde(default)]
    pub snap_own_windows: Option<bool>,
    #[serde(default)]
    pub migrated_from_standalone: Option<u64>,
    #[serde(default)]
    pub standalone_exe_path: Option<String>,
}

pub fn apply_window_snap_patch(
    settings: &mut WindowSnapSettings,
    patch: WindowSnapSettingsPatch,
) -> Result<bool, String> {
    let mut changed = false;
    if let Some(enabled) = patch.enabled {
        if settings.enabled != enabled {
            settings.enabled = enabled;
            changed = true;
        }
    }
    if let Some(remember_sizes) = patch.remember_sizes {
        if settings.remember_sizes != remember_sizes {
            settings.remember_sizes = remember_sizes;
            changed = true;
        }
    }
    if let Some(center_magnet) = patch.center_magnet {
        if settings.center_magnet != center_magnet {
            settings.center_magnet = center_magnet;
            changed = true;
        }
    }
    if let Some(gap_px) = patch.gap_px {
        let clamped = gap_px.min(WINDOW_SNAP_GAP_MAX_PX);
        if settings.gap_px != clamped {
            settings.gap_px = clamped;
            changed = true;
        }
    }
    if let Some(elevated_windows) = patch.elevated_windows {
        if settings.elevated_windows != elevated_windows {
            settings.elevated_windows = elevated_windows;
            changed = true;
        }
    }
    if let Some(snap_own_windows) = patch.snap_own_windows {
        if settings.snap_own_windows != snap_own_windows {
            settings.snap_own_windows = snap_own_windows;
            changed = true;
        }
    }
    if let Some(ts) = patch.migrated_from_standalone {
        let next = if ts == 0 { None } else { Some(ts) };
        if settings.migrated_from_standalone != next {
            settings.migrated_from_standalone = next;
            changed = true;
        }
    }
    if let Some(path) = patch.standalone_exe_path {
        let trimmed = path.trim().to_string();
        let next = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        if settings.standalone_exe_path != next {
            settings.standalone_exe_path = next;
            changed = true;
        }
    }
    if settings.normalize() {
        changed = true;
    }
    Ok(changed)
}

// ======================= MODULE B: SCREENSHOT SETTINGS =======================

/// Win32 virtual-key + modifier hotkey binding for Screenshots.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBinding {
    #[serde(default = "default_hotkey_vk")]
    pub vk: u16,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub win: bool,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            vk: DEFAULT_SCREENSHOT_HOTKEY_VK,
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
        }
    }
}

impl HotkeyBinding {
    pub fn modifier_bits(&self) -> u32 {
        let mut bits = 0u32;
        if self.ctrl {
            bits |= HOTKEY_MOD_CTRL;
        }
        if self.alt {
            bits |= HOTKEY_MOD_ALT;
        }
        if self.shift {
            bits |= HOTKEY_MOD_SHIFT;
        }
        if self.win {
            bits |= HOTKEY_MOD_WIN;
        }
        bits
    }

    pub fn has_any_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    /// Packs into the atomic `SHOT_HOTKEY` layout: `vk | (mods << 16) | (1 << 31)`.
    /// Returns `0` when `vk == 0`.
    pub fn to_packed_u32(&self) -> u32 {
        if self.vk == 0 {
            return 0;
        }
        (self.vk as u32) | (self.modifier_bits() << 16) | HOTKEY_PACKED_ENABLED_BIT
    }

    /// Packs for `native_input::SHOT_HOTKEY` taking the module's enabled flag into account.
    pub fn to_packed_atomic(&self, enabled: bool) -> u32 {
        if enabled {
            self.to_packed_u32()
        } else {
            0
        }
    }

    /// Unpacks a `SHOT_HOTKEY` value; returns `None` if disabled or `vk == 0`.
    pub fn from_packed_u32(packed: u32) -> Option<Self> {
        if (packed & HOTKEY_PACKED_ENABLED_BIT) == 0 {
            return None;
        }
        let vk = (packed & 0xFFFF) as u16;
        if vk == 0 {
            return None;
        }
        let mods = (packed >> 16) & 0x0F;
        Some(Self {
            vk,
            ctrl: (mods & HOTKEY_MOD_CTRL) != 0,
            alt: (mods & HOTKEY_MOD_ALT) != 0,
            shift: (mods & HOTKEY_MOD_SHIFT) != 0,
            win: (mods & HOTKEY_MOD_WIN) != 0,
        })
    }
}

fn is_bare_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x10 /* VK_SHIFT */
            | 0x11 /* VK_CONTROL */
            | 0x12 /* VK_MENU */
            | 0x5B /* VK_LWIN */
            | 0x5C /* VK_RWIN */
            | 0xA0 /* VK_LSHIFT */
            | 0xA1 /* VK_RSHIFT */
            | 0xA2 /* VK_LCONTROL */
            | 0xA3 /* VK_RCONTROL */
            | 0xA4 /* VK_LMENU */
            | 0xA5 /* VK_RMENU */
    )
}

fn is_allowed_without_modifiers_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x13 /* VK_PAUSE */
            | 0x21..=0x24 /* PGUP, PGDN, END, HOME */
            | 0x2C /* VK_SNAPSHOT / PrintScreen */
            | 0x2D..=0x2E /* INSERT, DELETE */
            | 0x70..=0x87 /* F1..=F24 */
            | 0x91 /* VK_SCROLL */
    )
}

/// Validates a Screenshots global hotkey binding against reserved system and PrismBar
/// router chords (`AD-3`, `AD-11`, blueprint §3.8).
pub fn validate_hotkey_binding(binding: &HotkeyBinding) -> Result<(), String> {
    let vk = binding.vk;
    if vk == 0 || vk > 0xFE {
        return Err("Некорректный код клавиши".to_string());
    }
    if matches!(vk, 0x01..=0x06) {
        return Err("Кнопки мыши нельзя назначить горячей клавишей".to_string());
    }
    if is_bare_modifier_vk(vk) {
        return Err("Нельзя назначить только клавишу-модификатор без основной клавиши".to_string());
    }

    // Emergency native taskbar restore (AD-2)
    if vk == 0x1B && binding.ctrl && binding.alt && binding.shift {
        return Err("Ctrl+Alt+Shift+Esc зарезервировано для аварийного возврата панели".to_string());
    }
    // Task Manager (PrismBar router)
    if vk == 0x1B && binding.ctrl && binding.shift && !binding.alt && !binding.win {
        return Err("Ctrl+Shift+Esc зарезервировано для диспетчера задач".to_string());
    }
    // Alt+Tab / Alt+Shift+Tab (PrismBar router)
    if vk == 0x09 && binding.alt && !binding.ctrl && !binding.win {
        return Err("Alt+Tab зарезервировано для переключателя окон".to_string());
    }
    // Ctrl+Alt+Del (Windows Secure Attention Sequence)
    if vk == 0x2E && binding.ctrl && binding.alt {
        return Err("Ctrl+Alt+Delete зарезервировано Windows".to_string());
    }
    // Router-owned Win chords: Win+E, Win+X, Win+V, Win+L, Win+Space
    if binding.win && !binding.ctrl && !binding.alt && !binding.shift {
        match vk {
            0x45 /* E */ => {
                return Err("Win+E зарезервировано для проводника PrismBar".to_string());
            }
            0x58 /* X */ => {
                return Err("Win+X зарезервировано для системного меню PrismBar".to_string());
            }
            0x56 /* V */ => {
                return Err("Win+V зарезервировано для истории буфера обмена".to_string());
            }
            0x4C /* L */ => {
                return Err("Win+L зарезервировано для блокировки Windows".to_string());
            }
            0x20 /* Space */ => {
                return Err("Win+Space зарезервировано для смены раскладки".to_string());
            }
            _ => {}
        }
    }

    if !binding.has_any_modifier() && !is_allowed_without_modifiers_vk(vk) {
        return Err(
            "Для обычных клавиш требуется модификатор (Ctrl, Alt, Shift или Win); без модификаторов доступны Home, PrintScreen, F1–F24 и навигационные клавиши"
                .to_string(),
        );
    }

    Ok(())
}

/// Persisted Beautify canvas preferences for the Screenshots editor.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BeautifyPrefs {
    #[serde(default)]
    pub preset: u8,
    #[serde(default = "default_beautify_padding")]
    pub padding: u8,
    #[serde(default = "default_true")]
    pub rounded: bool,
    #[serde(default = "default_true")]
    pub shadow: bool,
}

impl Default for BeautifyPrefs {
    fn default() -> Self {
        Self {
            preset: 0,
            padding: BEAUTIFY_PADDING_DEFAULT,
            rounded: true,
            shadow: true,
        }
    }
}

impl BeautifyPrefs {
    pub fn normalize(&mut self) -> bool {
        let mut changed = false;
        let preset = self.preset.min(BEAUTIFY_PRESET_MAX);
        if self.preset != preset {
            self.preset = preset;
            changed = true;
        }
        let padding = self.padding.min(BEAUTIFY_PADDING_MAX);
        if self.padding != padding {
            self.padding = padding;
            changed = true;
        }
        changed
    }
}

pub fn normalize_after_select(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "edit" => SCREENSHOT_AFTER_SELECT_EDIT,
        _ => SCREENSHOT_AFTER_SELECT_COPY,
    }
}

pub fn normalize_upload_host(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tmpfiles" => SCREENSHOT_UPLOAD_HOST_TMPFILES,
        "custom" => SCREENSHOT_UPLOAD_HOST_CUSTOM,
        _ => SCREENSHOT_UPLOAD_HOST_LITTERBOX,
    }
}

pub fn normalize_upload_ttl(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1h" => SCREENSHOT_UPLOAD_TTL_1H,
        "12h" => SCREENSHOT_UPLOAD_TTL_12H,
        "72h" => SCREENSHOT_UPLOAD_TTL_72H,
        _ => SCREENSHOT_UPLOAD_TTL_24H,
    }
}

/// Canonical settings for Module B: Screenshots («Скриншоты»).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub hotkey: HotkeyBinding,
    #[serde(default = "default_after_select")]
    pub after_select: String,
    #[serde(default = "default_true")]
    pub copy_confirmation: bool,
    #[serde(default = "default_true")]
    pub crosshair: bool,
    #[serde(default)]
    pub loupe: bool,
    #[serde(default = "default_true")]
    pub skip_fullscreen_games: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_dir: Option<String>,
    #[serde(default = "default_true")]
    pub keep_history: bool,
    #[serde(default = "default_history_limit")]
    pub history_limit: u32,
    #[serde(default = "default_history_days")]
    pub history_days: u32,
    #[serde(default = "default_true")]
    pub feed_clipboard_history: bool,
    #[serde(default = "default_upload_host")]
    pub upload_host: String,
    #[serde(default = "default_upload_ttl")]
    pub upload_ttl: String,
    #[serde(default)]
    pub custom_upload_url: String,
    #[serde(default)]
    pub custom_upload_field: String,
    #[serde(default)]
    pub beautify: BeautifyPrefs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_from_standalone: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standalone_exe_path: Option<String>,
    /// Exact autostart entry IDs disabled by PrismBar during companion handoff so `revert_handoff`
    /// only re-enables what PrismBar itself disabled (`M4`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handoff_disabled_autostart: Vec<String>,
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hotkey: HotkeyBinding::default(),
            after_select: default_after_select(),
            copy_confirmation: true,
            crosshair: true,
            loupe: false,
            skip_fullscreen_games: true,
            save_dir: None,
            keep_history: true,
            history_limit: SCREENSHOT_HISTORY_LIMIT_DEFAULT,
            history_days: SCREENSHOT_HISTORY_DAYS_DEFAULT,
            feed_clipboard_history: true,
            upload_host: default_upload_host(),
            upload_ttl: default_upload_ttl(),
            custom_upload_url: String::new(),
            custom_upload_field: String::new(),
            beautify: BeautifyPrefs::default(),
            migrated_from_standalone: None,
            standalone_exe_path: None,
            handoff_disabled_autostart: Vec::new(),
        }
    }
}

impl ScreenshotSettings {
    pub fn normalize(&mut self) -> bool {
        let mut changed = false;

        if validate_hotkey_binding(&self.hotkey).is_err() {
            self.hotkey = HotkeyBinding::default();
            changed = true;
        }

        let after = normalize_after_select(&self.after_select);
        if self.after_select != after {
            self.after_select = after.to_string();
            changed = true;
        }

        let save_dir = self
            .save_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.save_dir != save_dir {
            self.save_dir = save_dir;
            changed = true;
        }

        let limit = self
            .history_limit
            .clamp(SCREENSHOT_HISTORY_LIMIT_MIN, SCREENSHOT_HISTORY_LIMIT_MAX);
        if self.history_limit != limit {
            self.history_limit = limit;
            changed = true;
        }

        let days = self.history_days.min(SCREENSHOT_HISTORY_DAYS_MAX);
        if self.history_days != days {
            self.history_days = days;
            changed = true;
        }

        let host = normalize_upload_host(&self.upload_host);
        if self.upload_host != host {
            self.upload_host = host.to_string();
            changed = true;
        }

        let ttl = normalize_upload_ttl(&self.upload_ttl);
        if self.upload_ttl != ttl {
            self.upload_ttl = ttl.to_string();
            changed = true;
        }

        let url = self.custom_upload_url.trim().to_string();
        if self.custom_upload_url != url {
            self.custom_upload_url = url;
            changed = true;
        }

        let field = self.custom_upload_field.trim().to_string();
        if self.custom_upload_field != field {
            self.custom_upload_field = field;
            changed = true;
        }

        if self.beautify.normalize() {
            changed = true;
        }

        let exe = self
            .standalone_exe_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.standalone_exe_path != exe {
            self.standalone_exe_path = exe;
            changed = true;
        }

        if normalize_string_id_list(&mut self.handoff_disabled_autostart) {
            changed = true;
        }

        changed
    }
}

/// Command-scoped atomic patch for `ScreenshotSettings` (`AD-4`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotSettingsPatch {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub hotkey: Option<HotkeyBinding>,
    #[serde(default)]
    pub after_select: Option<String>,
    #[serde(default)]
    pub copy_confirmation: Option<bool>,
    #[serde(default)]
    pub crosshair: Option<bool>,
    #[serde(default)]
    pub loupe: Option<bool>,
    #[serde(default)]
    pub skip_fullscreen_games: Option<bool>,
    /// Empty string clears `save_dir` back to default (`Pictures\Screenshots`).
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub keep_history: Option<bool>,
    #[serde(default)]
    pub history_limit: Option<u32>,
    #[serde(default)]
    pub history_days: Option<u32>,
    #[serde(default)]
    pub feed_clipboard_history: Option<bool>,
    #[serde(default)]
    pub upload_host: Option<String>,
    #[serde(default)]
    pub upload_ttl: Option<String>,
    #[serde(default)]
    pub custom_upload_url: Option<String>,
    #[serde(default)]
    pub custom_upload_field: Option<String>,
    #[serde(default)]
    pub beautify: Option<BeautifyPrefs>,
    #[serde(default)]
    pub migrated_from_standalone: Option<u64>,
    #[serde(default)]
    pub standalone_exe_path: Option<String>,
}

pub fn apply_screenshot_patch(
    settings: &mut ScreenshotSettings,
    patch: ScreenshotSettingsPatch,
) -> Result<bool, String> {
    if let Some(ref hk) = patch.hotkey {
        validate_hotkey_binding(hk)?;
    }

    let mut changed = false;

    if let Some(enabled) = patch.enabled {
        if settings.enabled != enabled {
            settings.enabled = enabled;
            changed = true;
        }
    }
    if let Some(hk) = patch.hotkey {
        if settings.hotkey != hk {
            settings.hotkey = hk;
            changed = true;
        }
    }
    if let Some(after) = patch.after_select {
        let norm = normalize_after_select(&after);
        if settings.after_select != norm {
            settings.after_select = norm.to_string();
            changed = true;
        }
    }
    if let Some(v) = patch.copy_confirmation {
        if settings.copy_confirmation != v {
            settings.copy_confirmation = v;
            changed = true;
        }
    }
    if let Some(v) = patch.crosshair {
        if settings.crosshair != v {
            settings.crosshair = v;
            changed = true;
        }
    }
    if let Some(v) = patch.loupe {
        if settings.loupe != v {
            settings.loupe = v;
            changed = true;
        }
    }
    if let Some(v) = patch.skip_fullscreen_games {
        if settings.skip_fullscreen_games != v {
            settings.skip_fullscreen_games = v;
            changed = true;
        }
    }
    if let Some(raw_dir) = patch.save_dir {
        let trimmed = raw_dir.trim().to_string();
        let next = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        if settings.save_dir != next {
            settings.save_dir = next;
            changed = true;
        }
    }
    if let Some(v) = patch.keep_history {
        if settings.keep_history != v {
            settings.keep_history = v;
            changed = true;
        }
    }
    if let Some(limit) = patch.history_limit {
        let clamped = limit.clamp(SCREENSHOT_HISTORY_LIMIT_MIN, SCREENSHOT_HISTORY_LIMIT_MAX);
        if settings.history_limit != clamped {
            settings.history_limit = clamped;
            changed = true;
        }
    }
    if let Some(days) = patch.history_days {
        let clamped = days.min(SCREENSHOT_HISTORY_DAYS_MAX);
        if settings.history_days != clamped {
            settings.history_days = clamped;
            changed = true;
        }
    }
    if let Some(v) = patch.feed_clipboard_history {
        if settings.feed_clipboard_history != v {
            settings.feed_clipboard_history = v;
            changed = true;
        }
    }
    if let Some(host) = patch.upload_host {
        let norm = normalize_upload_host(&host);
        if settings.upload_host != norm {
            settings.upload_host = norm.to_string();
            changed = true;
        }
    }
    if let Some(ttl) = patch.upload_ttl {
        let norm = normalize_upload_ttl(&ttl);
        if settings.upload_ttl != norm {
            settings.upload_ttl = norm.to_string();
            changed = true;
        }
    }
    if let Some(url) = patch.custom_upload_url {
        let trimmed = url.trim().to_string();
        if settings.custom_upload_url != trimmed {
            settings.custom_upload_url = trimmed;
            changed = true;
        }
    }
    if let Some(field) = patch.custom_upload_field {
        let trimmed = field.trim().to_string();
        if settings.custom_upload_field != trimmed {
            settings.custom_upload_field = trimmed;
            changed = true;
        }
    }
    if let Some(mut beautify) = patch.beautify {
        beautify.normalize();
        if settings.beautify != beautify {
            settings.beautify = beautify;
            changed = true;
        }
    }
    if let Some(ts) = patch.migrated_from_standalone {
        let next = if ts == 0 { None } else { Some(ts) };
        if settings.migrated_from_standalone != next {
            settings.migrated_from_standalone = next;
            changed = true;
        }
    }
    if let Some(path) = patch.standalone_exe_path {
        let trimmed = path.trim().to_string();
        let next = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        if settings.standalone_exe_path != next {
            settings.standalone_exe_path = next;
            changed = true;
        }
    }
    if settings.normalize() {
        changed = true;
    }
    Ok(changed)
}

pub fn set_screenshot_hotkey_in_settings(
    settings: &mut ScreenshotSettings,
    binding: HotkeyBinding,
) -> Result<bool, String> {
    validate_hotkey_binding(&binding)?;
    if settings.hotkey == binding {
        return Ok(false);
    }
    settings.hotkey = binding;
    Ok(true)
}

// ======================= SHARED IPC DTOs =======================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ToolId {
    WindowSnap,
    Screenshots,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    Region,
    Monitor,
    Window,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartupRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    #[serde(default)]
    pub presets: usize,
    #[serde(default)]
    pub exclusions: usize,
    #[serde(default)]
    pub learned: usize,
    #[serde(default)]
    pub history_items: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<HotkeyBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompanionStatus {
    pub tool: ToolId,
    #[serde(default)]
    pub running_pids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe_path: Option<String>,
    #[serde(default)]
    pub autostart: Vec<StartupRef>,
    #[serde(default)]
    pub data_found: bool,
    #[serde(default)]
    pub preview: ImportPreview,
}

impl CompanionStatus {
    pub fn empty(tool: ToolId) -> Self {
        Self {
            tool,
            running_pids: Vec::new(),
            exe_path: None,
            autostart: Vec::new(),
            data_found: false,
            preview: ImportPreview::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HandoffOptions {
    #[serde(default = "default_true")]
    pub import_data: bool,
    #[serde(default = "default_true")]
    pub disable_autostart: bool,
    #[serde(default = "default_true")]
    pub stop_running: bool,
    #[serde(default = "default_true")]
    pub import_history: bool,
}

impl Default for HandoffOptions {
    fn default() -> Self {
        Self {
            import_data: true,
            disable_autostart: true,
            stop_running: true,
            import_history: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HandoffReport {
    pub tool: ToolId,
    #[serde(default)]
    pub imported_presets: usize,
    #[serde(default)]
    pub imported_exclusions: usize,
    #[serde(default)]
    pub imported_learned: usize,
    #[serde(default)]
    pub imported_history: usize,
    #[serde(default)]
    pub stopped_pids: Vec<u32>,
    #[serde(default)]
    pub disabled_autostart: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub ok: bool,
}

impl HandoffReport {
    pub fn empty(tool: ToolId) -> Self {
        Self {
            tool,
            imported_presets: 0,
            imported_exclusions: 0,
            imported_learned: 0,
            imported_history: 0,
            stopped_pids: Vec::new(),
            disabled_autostart: Vec::new(),
            warnings: Vec::new(),
            ok: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LastWindowSummary {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_key: Option<String>,
    #[serde(default)]
    pub exe_basename: String,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowSnapServiceState {
    #[default]
    Disabled,
    Active,
    Conflict,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowSnapStatus {
    pub state: WindowSnapServiceState,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub helper_ready: bool,
    pub standalone: CompanionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_window: Option<LastWindowSummary>,
    #[serde(default)]
    pub can_undo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Default for WindowSnapStatus {
    fn default() -> Self {
        Self {
            state: WindowSnapServiceState::Disabled,
            enabled: false,
            helper_ready: false,
            standalone: CompanionStatus::empty(ToolId::WindowSnap),
            last_window: None,
            can_undo: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotServiceState {
    #[default]
    Disabled,
    Active,
    Conflict,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotStatus {
    pub state: ScreenshotServiceState,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub helper_ready: bool,
    #[serde(default)]
    pub hotkey_active: bool,
    pub standalone: CompanionStatus,
    #[serde(default)]
    pub history_count: usize,
    #[serde(default)]
    pub session_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Default for ScreenshotStatus {
    fn default() -> Self {
        Self {
            state: ScreenshotServiceState::Disabled,
            enabled: false,
            helper_ready: false,
            hotkey_active: false,
            standalone: CompanionStatus::empty(ToolId::Screenshots),
            history_count: 0,
            session_active: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub created_ms: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub copied: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_off_with_expected_baseline_values() {
        let snap = WindowSnapSettings::default();
        assert!(!snap.enabled);
        assert!(snap.remember_sizes);
        assert!(snap.center_magnet);
        assert_eq!(snap.gap_px, 0);
        assert!(snap.elevated_windows);
        assert!(snap.snap_own_windows);
        assert!(snap.presets.is_empty());
        assert!(snap.learned.is_empty());
        assert!(snap.exclusions.is_empty());
        assert_eq!(snap.migrated_from_standalone, None);
        assert_eq!(snap.standalone_exe_path, None);

        let shot = ScreenshotSettings::default();
        assert!(!shot.enabled);
        assert_eq!(shot.hotkey, HotkeyBinding { vk: 0x24, ctrl: false, alt: false, shift: false, win: false });
        assert_eq!(shot.after_select, "copy");
        assert!(shot.copy_confirmation);
        assert!(shot.crosshair);
        assert!(!shot.loupe);
        assert!(shot.skip_fullscreen_games);
        assert_eq!(shot.save_dir, None);
        assert!(shot.keep_history);
        assert_eq!(shot.history_limit, 500);
        assert_eq!(shot.history_days, 30);
        assert!(shot.feed_clipboard_history);
        assert_eq!(shot.upload_host, "litterbox");
        assert_eq!(shot.upload_ttl, "24h");
        assert_eq!(shot.beautify, BeautifyPrefs { preset: 0, padding: 1, rounded: true, shadow: true });
    }

    #[test]
    fn serde_camel_case_and_partial_json_defaults() {
        let snap: WindowSnapSettings = serde_json::from_str("{}").expect("empty snap json");
        assert_eq!(snap, WindowSnapSettings::default());
        let shot: ScreenshotSettings = serde_json::from_str("{}").expect("empty shot json");
        assert_eq!(shot, ScreenshotSettings::default());

        let json = serde_json::to_string(&shot).expect("serialize shot");
        assert!(json.contains("\"afterSelect\""));
        assert!(json.contains("\"copyConfirmation\""));
        assert!(json.contains("\"skipFullscreenGames\""));
        assert!(json.contains("\"historyLimit\""));
        assert!(json.contains("\"feedClipboardHistory\""));
        assert!(json.contains("\"uploadHost\""));
        assert!(json.contains("\"uploadTtl\""));

        let snap_json = serde_json::to_string(&snap).expect("serialize snap");
        assert!(snap_json.contains("\"rememberSizes\""));
        assert!(snap_json.contains("\"centerMagnet\""));
        assert!(snap_json.contains("\"gapPx\""));
        assert!(snap_json.contains("\"elevatedWindows\""));
        assert!(snap_json.contains("\"snapOwnWindows\""));
    }

    #[test]
    fn window_snap_normalize_clamps_gap_and_bp_and_lowercases_keys() {
        let mut s = WindowSnapSettings {
            gap_px: 120,
            standalone_exe_path: Some("   ".to_string()),
            ..WindowSnapSettings::default()
        };
        s.presets.insert(
            "  EXE:Code.exe ".to_string(),
            SnapPreset {
                display_name: " VS Code ".to_string(),
                x_bp: 12_000,
                y_bp: 15_000,
                w_bp: 0,
                h_bp: 20_000,
                saved_at: 42,
            },
        );
        s.learned.insert(
            " AUMID:App!Id ".to_string(),
            LearnedSize {
                display_name: " MyApp ".to_string(),
                w_bp: 0,
                h_bp: 19_000,
                tall: true,
            },
        );
        s.exclusions
            .insert(" EXE:Game.exe ".to_string(), "  ".to_string());
        s.exclusions.insert("   ".to_string(), "Empty".to_string());

        assert!(s.normalize());
        assert_eq!(s.gap_px, 40);
        assert_eq!(s.standalone_exe_path, None);
        let p = s.presets.get("exe:code.exe").expect("lowercased preset key");
        assert_eq!(p.display_name, "VS Code");
        assert_eq!(p.x_bp, 10_000);
        assert_eq!(p.y_bp, 10_000);
        assert_eq!(p.w_bp, 1);
        assert_eq!(p.h_bp, 10_000);

        let l = s.learned.get("aumid:app!id").expect("lowercased learned key");
        assert_eq!(l.w_bp, 1);
        assert_eq!(l.h_bp, 10_000);

        assert_eq!(s.exclusions.len(), 1);
        assert_eq!(s.exclusions.get("exe:game.exe").map(String::as_str), Some("exe:game.exe"));

        // Idempotent second pass
        assert!(!s.normalize());
    }

    #[test]
    fn screenshot_normalize_clamps_enums_limits_and_invalid_hotkey() {
        let mut s = ScreenshotSettings {
            hotkey: HotkeyBinding {
                vk: 0x11, // bare VK_CONTROL -> invalid
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            },
            after_select: "BOGUS".to_string(),
            save_dir: Some("  ".to_string()),
            history_limit: 2,
            history_days: 99_999,
            upload_host: "unknown".to_string(),
            upload_ttl: "999h".to_string(),
            beautify: BeautifyPrefs {
                preset: 99,
                padding: 9,
                rounded: false,
                shadow: true,
            },
            ..ScreenshotSettings::default()
        };

        assert!(s.normalize());
        assert_eq!(s.hotkey, HotkeyBinding::default());
        assert_eq!(s.after_select, "copy");
        assert_eq!(s.save_dir, None);
        assert_eq!(s.history_limit, 10);
        assert_eq!(s.history_days, 3650);
        assert_eq!(s.upload_host, "litterbox");
        assert_eq!(s.upload_ttl, "24h");
        assert_eq!(s.beautify.preset, BEAUTIFY_PRESET_MAX);
        assert_eq!(s.beautify.padding, BEAUTIFY_PADDING_MAX);
        assert!(!s.normalize());
    }

    #[test]
    fn hotkey_packing_round_trip_and_disabled_zero() {
        let bindings = [
            HotkeyBinding::default(),
            HotkeyBinding { vk: 0x2C, ctrl: false, alt: false, shift: false, win: false }, // PrintScreen
            HotkeyBinding { vk: 0x53, ctrl: true, alt: false, shift: true, win: false },   // Ctrl+Shift+S
            HotkeyBinding { vk: 0x7B, ctrl: true, alt: true, shift: true, win: true },     // Ctrl+Alt+Shift+Win+F12
        ];

        for b in bindings {
            let packed = b.to_packed_u32();
            assert_ne!(packed & HOTKEY_PACKED_ENABLED_BIT, 0);
            assert_eq!(HotkeyBinding::from_packed_u32(packed), Some(b));
            assert_eq!(b.to_packed_atomic(true), packed);
            assert_eq!(b.to_packed_atomic(false), 0);
        }
        assert_eq!(HotkeyBinding::from_packed_u32(0), None);
        assert_eq!(HotkeyBinding::from_packed_u32(0x0000_0024), None); // enabled bit clear
        assert_eq!(HotkeyBinding::from_packed_u32(HOTKEY_PACKED_ENABLED_BIT), None); // vk == 0
    }

    #[test]
    fn hotkey_validation_matrix() {
        // Allowed bindings
        for ok_hk in [
            HotkeyBinding::default(), // Home
            HotkeyBinding { vk: 0x2C, ctrl: false, alt: false, shift: false, win: false }, // PrintScreen
            HotkeyBinding { vk: 0x70, ctrl: false, alt: false, shift: false, win: false }, // F1
            HotkeyBinding { vk: 0x87, ctrl: false, alt: false, shift: false, win: false }, // F24
            HotkeyBinding { vk: 0x53, ctrl: true, alt: false, shift: true, win: false },   // Ctrl+Shift+S
            HotkeyBinding { vk: 0x53, ctrl: false, alt: false, shift: true, win: true },   // Win+Shift+S
            HotkeyBinding { vk: 0x24, ctrl: true, alt: false, shift: false, win: false },  // Ctrl+Home
        ] {
            assert!(
                validate_hotkey_binding(&ok_hk).is_ok(),
                "expected allowed hotkey: {ok_hk:?}"
            );
        }

        // Rejected bindings
        for bad_hk in [
            HotkeyBinding { vk: 0, ctrl: false, alt: false, shift: false, win: false },    // vk=0
            HotkeyBinding { vk: 0x10, ctrl: false, alt: false, shift: true, win: false },  // bare Shift
            HotkeyBinding { vk: 0x11, ctrl: true, alt: false, shift: false, win: false },  // bare Ctrl
            HotkeyBinding { vk: 0x12, ctrl: false, alt: true, shift: false, win: false },  // bare Alt
            HotkeyBinding { vk: 0x5B, ctrl: false, alt: false, shift: false, win: true },  // bare LWin
            HotkeyBinding { vk: 0x45, ctrl: false, alt: false, shift: false, win: true },  // Win+E
            HotkeyBinding { vk: 0x58, ctrl: false, alt: false, shift: false, win: true },  // Win+X
            HotkeyBinding { vk: 0x56, ctrl: false, alt: false, shift: false, win: true },  // Win+V
            HotkeyBinding { vk: 0x4C, ctrl: false, alt: false, shift: false, win: true },  // Win+L
            HotkeyBinding { vk: 0x09, ctrl: false, alt: true, shift: false, win: false },  // Alt+Tab
            HotkeyBinding { vk: 0x09, ctrl: false, alt: true, shift: true, win: false },   // Alt+Shift+Tab
            HotkeyBinding { vk: 0x1B, ctrl: true, alt: false, shift: true, win: false },   // Ctrl+Shift+Esc
            HotkeyBinding { vk: 0x1B, ctrl: true, alt: true, shift: true, win: false },    // Ctrl+Alt+Shift+Esc
            HotkeyBinding { vk: 0x2E, ctrl: true, alt: true, shift: false, win: false },   // Ctrl+Alt+Del
            HotkeyBinding { vk: 0x41, ctrl: false, alt: false, shift: false, win: false }, // bare 'A'
            HotkeyBinding { vk: 0x1B, ctrl: false, alt: false, shift: false, win: false }, // bare Esc
        ] {
            assert!(
                validate_hotkey_binding(&bad_hk).is_err(),
                "expected rejected hotkey: {bad_hk:?}"
            );
        }
    }

    #[test]
    fn patches_apply_atomically_and_reject_invalid_hotkey() {
        let mut snap = WindowSnapSettings::default();
        let changed = apply_window_snap_patch(
            &mut snap,
            WindowSnapSettingsPatch {
                enabled: Some(true),
                gap_px: Some(55),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(changed);
        assert!(snap.enabled);
        assert_eq!(snap.gap_px, 40);

        let mut shot = ScreenshotSettings::default();
        let err = apply_screenshot_patch(
            &mut shot,
            ScreenshotSettingsPatch {
                enabled: Some(true),
                hotkey: Some(HotkeyBinding {
                    vk: 0x1B,
                    ctrl: true,
                    alt: true,
                    shift: true,
                    win: false,
                }),
                ..Default::default()
            },
        );
        assert!(err.is_err());
        assert!(!shot.enabled, "invalid patch must not partially mutate settings");
    }
}
