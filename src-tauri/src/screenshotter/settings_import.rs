//! Pure parser for standalone Screenshotter `settings.json` migration into PrismBar's
//! `ImportPreview` + `ScreenshotSettingsPatch` (Blueprint §1.8, §3.1).

use serde::Deserialize;

use crate::tools_config::{
    normalize_after_select, normalize_upload_host, normalize_upload_ttl, validate_hotkey_binding,
    BeautifyPrefs, HotkeyBinding, ImportPreview, ScreenshotSettingsPatch,
    SCREENSHOT_HISTORY_DAYS_MAX, SCREENSHOT_HISTORY_LIMIT_MAX, SCREENSHOT_HISTORY_LIMIT_MIN,
};

/// Normalized fields extracted from a standalone Screenshotter `settings.json` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedScreenshotSettings {
    pub hotkey: Option<HotkeyBinding>,
    pub after_select: Option<String>,
    pub save_dir: Option<String>,
    pub keep_history: Option<bool>,
    pub history_limit: Option<u32>,
    pub history_days: Option<u32>,
    pub upload_host: Option<String>,
    pub upload_ttl: Option<String>,
    pub custom_upload_url: Option<String>,
    pub custom_upload_field: Option<String>,
    pub beautify: Option<BeautifyPrefs>,
}

impl ImportedScreenshotSettings {
    /// Converts imported settings into an atomic [`ScreenshotSettingsPatch`] ready for
    /// `tools_config::apply_screenshot_patch` (`AD-4`).
    pub fn to_patch(&self) -> ScreenshotSettingsPatch {
        ScreenshotSettingsPatch {
            hotkey: self.hotkey,
            after_select: self.after_select.clone(),
            save_dir: self.save_dir.clone(),
            keep_history: self.keep_history,
            history_limit: self.history_limit,
            history_days: self.history_days,
            upload_host: self.upload_host.clone(),
            upload_ttl: self.upload_ttl.clone(),
            custom_upload_url: self.custom_upload_url.clone(),
            custom_upload_field: self.custom_upload_field.clone(),
            beautify: self.beautify,
            skip_fullscreen_games: Some(false),
            ..ScreenshotSettingsPatch::default()
        }
    }

    /// Builds an [`ImportPreview`] summarizing the detected hotkey and screenshot history count.
    pub fn to_preview(&self, history_items: usize) -> ImportPreview {
        ImportPreview {
            presets: 0,
            exclusions: 0,
            learned: 0,
            history_items,
            hotkey: self.hotkey,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawScreenshotterSettings {
    #[serde(default)]
    hotkey: Option<String>,
    #[serde(default)]
    keep_history: Option<bool>,
    #[serde(default)]
    history_limit: Option<u64>,
    #[serde(default)]
    history_days: Option<u64>,
    #[serde(default)]
    save_dir: Option<String>,
    #[serde(default)]
    upload_host: Option<String>,
    #[serde(default)]
    upload_ttl: Option<String>,
    #[serde(default, alias = "customUploadUrl")]
    upload_url: Option<String>,
    #[serde(default, alias = "customUploadField")]
    upload_field: Option<String>,
    #[serde(default)]
    after_select: Option<String>,
    #[serde(default)]
    beautify_preset: Option<u64>,
    #[serde(default)]
    beautify_pad: Option<u64>,
    #[serde(default)]
    beautify_round: Option<bool>,
    #[serde(default)]
    beautify_shadow: Option<bool>,
}

fn parse_primary_vk(token: &str) -> Option<u16> {
    let lower = token.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    // Single ASCII letter or digit
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some((b - b'a') as u16 + 0x41);
        }
        if b.is_ascii_digit() {
            return Some(b as u16);
        }
    }

    // KeyboardEvent.code prefixes: KeyA..KeyZ, Digit0..Digit9, Numpad0..Numpad9
    if let Some(rest) = lower.strip_prefix("key") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_lowercase() {
            return Some((rest.as_bytes()[0] - b'a') as u16 + 0x41);
        }
    }
    if let Some(rest) = lower.strip_prefix("digit") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return Some(rest.as_bytes()[0] as u16);
        }
    }
    if let Some(rest) = lower.strip_prefix("numpad") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return Some(0x60 + (rest.as_bytes()[0] - b'0') as u16);
        }
        return match rest {
            "multiply" => Some(0x6A),
            "add" => Some(0x6B),
            "subtract" => Some(0x6D),
            "decimal" => Some(0x6E),
            "divide" => Some(0x6F),
            "enter" => Some(0x0D),
            _ => None,
        };
    }

    // Function keys F1..F24
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u16>() {
            if (1..=24).contains(&n) {
                return Some(0x70 + (n - 1));
            }
        }
    }

    match lower.as_str() {
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "insert" | "ins" => Some(0x2D),
        "delete" | "del" => Some(0x2E),
        "printscreen" | "prtsc" | "prtscr" | "print" | "snapshot" | "sysrq" => Some(0x2C),
        "pause" | "break" => Some(0x13),
        "scrolllock" | "scroll" => Some(0x91),
        "space" | "spacebar" => Some(0x20),
        "tab" => Some(0x09),
        "enter" | "return" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "backspace" => Some(0x08),
        "arrowup" | "up" => Some(0x26),
        "arrowdown" | "down" => Some(0x28),
        "arrowleft" | "left" => Some(0x25),
        "arrowright" | "right" => Some(0x27),
        "backquote" | "`" | "~" | "tilde" => Some(0xC0),
        "intlbackslash" | "§" => Some(0xE2),
        "minus" | "-" => Some(0xBD),
        "equal" | "=" => Some(0xBB),
        "bracketleft" | "[" => Some(0xDB),
        "bracketright" | "]" => Some(0xDD),
        "backslash" | "\\" => Some(0xDC),
        "semicolon" | ";" => Some(0xBA),
        "quote" | "'" => Some(0xDE),
        "comma" | "," => Some(0xBC),
        "period" | "." => Some(0xBE),
        "slash" | "/" => Some(0xBF),
        _ => None,
    }
}

/// Parses a Screenshotter hotkey string (e.g. `"Home"`, `"Ctrl+Shift+S"`, `"Alt+KeyS"`,
/// `"PrintScreen"`, `"Control+Shift+Digit4"`) into a validated PrismBar [`HotkeyBinding`].
///
/// Returns `None` for empty/disabled strings, unrecognized keys, or reserved system/router chords.
pub fn parse_hotkey_string(raw: &str) -> Option<HotkeyBinding> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("off")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return None;
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut primary_vk: Option<u16> = None;

    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return None;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => ctrl = true,
            "alt" | "option" | "menu" => alt = true,
            "shift" => shift = true,
            "win" | "super" | "meta" | "cmd" | "command" => win = true,
            _ => {
                if primary_vk.is_some() {
                    return None;
                }
                primary_vk = Some(parse_primary_vk(token)?);
            }
        }
    }

    let binding = HotkeyBinding {
        vk: primary_vk?,
        ctrl,
        alt,
        shift,
        win,
    };
    validate_hotkey_binding(&binding).ok()?;
    Some(binding)
}

/// Parses raw standalone Screenshotter `settings.json` text into [`ImportedScreenshotSettings`].
pub fn parse_screenshotter_settings_json(
    raw: &str,
) -> Result<ImportedScreenshotSettings, String> {
    let clean = raw.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() {
        return Err("Пустой файл настроек Screenshotter".to_string());
    }
    let val: serde_json::Value = serde_json::from_str(clean)
        .map_err(|e| format!("Некорректный JSON настроек Screenshotter: {e}"))?;
    if !val.is_object() {
        return Err("Настройки Screenshotter должны быть JSON-объектом".to_string());
    }
    let parsed: RawScreenshotterSettings = serde_json::from_value(val)
        .map_err(|e| format!("Не удалось разобрать поля настроек Screenshotter: {e}"))?;

    let hotkey = parsed.hotkey.as_deref().and_then(parse_hotkey_string);
    let after_select = parsed
        .after_select
        .as_deref()
        .map(|s| normalize_after_select(s).to_string());
    let save_dir = parsed
        .save_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let history_limit = parsed.history_limit.map(|v| {
        v.min(u32::MAX as u64) as u32
    }).map(|v| v.clamp(SCREENSHOT_HISTORY_LIMIT_MIN, SCREENSHOT_HISTORY_LIMIT_MAX));
    let history_days = parsed
        .history_days
        .map(|v| (v.min(u32::MAX as u64) as u32).min(SCREENSHOT_HISTORY_DAYS_MAX));
    let upload_host = parsed
        .upload_host
        .as_deref()
        .map(|s| normalize_upload_host(s).to_string());
    let upload_ttl = parsed
        .upload_ttl
        .as_deref()
        .map(|s| normalize_upload_ttl(s).to_string());
    let custom_upload_url = parsed
        .upload_url
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let custom_upload_field = parsed
        .upload_field
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let beautify = if parsed.beautify_preset.is_some()
        || parsed.beautify_pad.is_some()
        || parsed.beautify_round.is_some()
        || parsed.beautify_shadow.is_some()
    {
        let mut prefs = BeautifyPrefs::default();
        if let Some(p) = parsed.beautify_preset {
            prefs.preset = p.min(u8::MAX as u64) as u8;
        }
        if let Some(pad) = parsed.beautify_pad {
            prefs.padding = pad.min(u8::MAX as u64) as u8;
        }
        if let Some(r) = parsed.beautify_round {
            prefs.rounded = r;
        }
        if let Some(sh) = parsed.beautify_shadow {
            prefs.shadow = sh;
        }
        prefs.normalize();
        Some(prefs)
    } else {
        None
    };

    Ok(ImportedScreenshotSettings {
        hotkey,
        after_select,
        save_dir,
        keep_history: parsed.keep_history,
        history_limit,
        history_days,
        upload_host,
        upload_ttl,
        custom_upload_url,
        custom_upload_field,
        beautify,
    })
}

/// Parses Screenshotter `settings.json` directly into `(ImportPreview, ScreenshotSettingsPatch)`.
pub fn parse_screenshotter_import(
    raw: &str,
    history_items: usize,
) -> Result<(ImportPreview, ScreenshotSettingsPatch), String> {
    let imported = parse_screenshotter_settings_json(raw)?;
    Ok((imported.to_preview(history_items), imported.to_patch()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools_config::{apply_screenshot_patch, ScreenshotSettings};

    const LIVE_FIXTURE_JSON: &str = r#"{
      "hotkey": "Home",
      "keepHistory": true,
      "historyLimit": 200,
      "historyDays": 30,
      "saveDir": "",
      "autostart": true,
      "lang": "auto",
      "uploadHost": "litterbox",
      "uploadTtl": "72h",
      "uploadUrl": "",
      "uploadField": "",
      "afterSelect": "copy",
      "sound": false,
      "beautifyPreset": 0,
      "beautifyPad": 1,
      "beautifyRound": true,
      "beautifyShadow": true
    }"#;

    #[test]
    fn hotkey_parser_supports_standard_and_js_code_formats() {
        assert_eq!(
            parse_hotkey_string("Home"),
            Some(HotkeyBinding {
                vk: 0x24,
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            })
        );
        assert_eq!(
            parse_hotkey_string("PrintScreen"),
            Some(HotkeyBinding {
                vk: 0x2C,
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            })
        );
        assert_eq!(
            parse_hotkey_string("Ctrl+Shift+S"),
            Some(HotkeyBinding {
                vk: 0x53,
                ctrl: true,
                alt: false,
                shift: true,
                win: false,
            })
        );
        assert_eq!(
            parse_hotkey_string("Control+Shift+KeyS"),
            Some(HotkeyBinding {
                vk: 0x53,
                ctrl: true,
                alt: false,
                shift: true,
                win: false,
            })
        );
        assert_eq!(
            parse_hotkey_string("Alt+KeyS"),
            Some(HotkeyBinding {
                vk: 0x53,
                ctrl: false,
                alt: true,
                shift: false,
                win: false,
            })
        );
        assert_eq!(
            parse_hotkey_string("Super+Shift+Digit4"),
            Some(HotkeyBinding {
                vk: 0x34,
                ctrl: false,
                alt: false,
                shift: true,
                win: true,
            })
        );
        assert_eq!(
            parse_hotkey_string("F6"),
            Some(HotkeyBinding {
                vk: 0x75,
                ctrl: false,
                alt: false,
                shift: false,
                win: false,
            })
        );

        // Disabled, invalid, or reserved bindings return None
        assert_eq!(parse_hotkey_string(""), None);
        assert_eq!(parse_hotkey_string("Off"), None);
        assert_eq!(parse_hotkey_string("Ctrl+Shift"), None);
        assert_eq!(parse_hotkey_string("A"), None); // bare letter forbidden
        assert_eq!(parse_hotkey_string("Win+E"), None); // PrismBar Explorer chord
        assert_eq!(parse_hotkey_string("Ctrl+Shift+Esc"), None); // Task Manager chord
        assert_eq!(parse_hotkey_string("Alt+Tab"), None); // Alt+Tab chord
        assert_eq!(parse_hotkey_string("IntlBackslash"), None); // bare OEM forbidden without mod
    }

    #[test]
    fn live_screenshotter_fixture_parses_into_preview_and_valid_patch() {
        let (preview, patch) =
            parse_screenshotter_import(LIVE_FIXTURE_JSON, 47).expect("parse fixture");
        assert_eq!(preview.history_items, 47);
        assert_eq!(preview.hotkey, Some(HotkeyBinding::default()));

        let mut settings = ScreenshotSettings::default();
        let changed = apply_screenshot_patch(&mut settings, patch).expect("apply patch");
        assert!(changed);
        assert_eq!(settings.hotkey, HotkeyBinding::default());
        assert!(settings.keep_history);
        assert_eq!(settings.history_limit, 200);
        assert_eq!(settings.history_days, 30);
        assert_eq!(settings.save_dir, None);
        assert_eq!(settings.upload_host, "litterbox");
        assert_eq!(settings.upload_ttl, "72h");
        assert_eq!(settings.after_select, "copy");
        assert_eq!(
            settings.beautify,
            BeautifyPrefs {
                preset: 0,
                padding: 1,
                rounded: true,
                shadow: true,
            }
        );
    }

    #[test]
    fn custom_upload_beautify_clamping_and_bom_handled_cleanly() {
        let raw = "\u{feff}{\
            \"hotkey\": \"Ctrl+Shift+S\",\
            \"afterSelect\": \"edit\",\
            \"saveDir\": \"  D:\\\\Shots  \",\
            \"keepHistory\": false,\
            \"historyLimit\": 99999,\
            \"historyDays\": 5000,\
            \"uploadHost\": \"custom\",\
            \"uploadTtl\": \"12h\",\
            \"uploadUrl\": \" https://shots.example.com/upload \",\
            \"uploadField\": \" image \",\
            \"beautifyPreset\": 99,\
            \"beautifyPad\": 7,\
            \"beautifyRound\": false,\
            \"beautifyShadow\": false\
        }";

        let imported = parse_screenshotter_settings_json(raw).expect("parse custom json");
        assert_eq!(
            imported.hotkey,
            Some(HotkeyBinding {
                vk: 0x53,
                ctrl: true,
                alt: false,
                shift: true,
                win: false,
            })
        );
        assert_eq!(imported.after_select.as_deref(), Some("edit"));
        assert_eq!(imported.save_dir.as_deref(), Some(r"D:\Shots"));
        assert_eq!(imported.keep_history, Some(false));
        assert_eq!(imported.history_limit, Some(SCREENSHOT_HISTORY_LIMIT_MAX));
        assert_eq!(imported.history_days, Some(SCREENSHOT_HISTORY_DAYS_MAX));
        assert_eq!(imported.upload_host.as_deref(), Some("custom"));
        assert_eq!(imported.upload_ttl.as_deref(), Some("12h"));
        assert_eq!(
            imported.custom_upload_url.as_deref(),
            Some("https://shots.example.com/upload")
        );
        assert_eq!(imported.custom_upload_field.as_deref(), Some("image"));
        assert_eq!(
            imported.beautify,
            Some(BeautifyPrefs {
                preset: 15,
                padding: 2,
                rounded: false,
                shadow: false,
            })
        );
    }

    #[test]
    fn partial_legacy_json_leaves_absent_fields_none_and_rejects_malformed() {
        let partial = parse_screenshotter_settings_json(r#"{"hotkey":"","keepHistory":true}"#)
            .expect("partial json");
        assert_eq!(partial.hotkey, None);
        assert_eq!(partial.keep_history, Some(true));
        assert_eq!(partial.beautify, None);
        assert_eq!(partial.after_select, None);

        assert!(parse_screenshotter_settings_json("").is_err());
        assert!(parse_screenshotter_settings_json("[]").is_err());
        assert!(parse_screenshotter_settings_json("{invalid").is_err());
    }
}
