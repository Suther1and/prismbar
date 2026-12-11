//! Tauri IPC commands and runtime lifecycle orchestration for PrismBar Native Tools
//! (Module A: Window Snap + Module B: Screenshots).
//!
//! Wires:
//! - Startup journal recovery, Helper RPC clients, own-window bounds callback, learned-size
//!   persistence (`AD-4`), Win+V clipboard ingest (`AD-14`), and speculative/lazy `screenshot_editor`
//!   lifecycle (`D6`, `AD-1`, `AD-9`, `AD-15`).
//! - All 28 Tauri IPC commands for Companion Migration, Window Snap, and Screenshots.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Manager, State};

use crate::companion_migration;
use crate::config::{lock_unpoisoned, TestBarConfig};
use crate::coordinator::{self, PendingHandoff, PixelRect, SCREENSHOT_EDITOR_LABEL};
use crate::elevated_snap::SnapHelperClient;
use crate::native_gfx;
use crate::native_input;
use crate::screenshotter::store::{PostCopyJob, ShotStore};
use crate::screenshotter::upload::UploadTarget;
use crate::screenshotter::{
    self, clipboard as shot_clipboard, history, imagefmt, ScreenshotCallbacks, ScreenshotsService,
};
use crate::system_widgets;
use crate::tools_config::{
    apply_screenshot_patch, apply_window_snap_patch, set_screenshot_hotkey_in_settings,
    CaptureMode, CompanionStatus, ExportResult, HandoffOptions, HandoffReport, HistoryItem,
    HotkeyBinding, LearnedSize, ScreenshotServiceState, ScreenshotSettings,
    ScreenshotSettingsPatch, ScreenshotStatus, ToolId, WindowSnapSettingsPatch, WindowSnapStatus,
};
use crate::window_snap::WindowSnapService;
use crate::{win_shell, windows_tracker, AppState};

const EDITOR_IDLE_DESTROY_SECS: u64 = 300;
const EDITOR_REVEAL_FALLBACK_MS: u64 = 180;
const EDITOR_MIN_WIDTH_LOGICAL: f64 = 720.0;
const EDITOR_MIN_HEIGHT_LOGICAL: f64 = 480.0;
const EDITOR_CHROME_WIDTH_LOGICAL: f64 = 48.0;
const EDITOR_CHROME_HEIGHT_LOGICAL: f64 = 136.0;
const MAX_EXPORT_DIM: u32 = 16_384;

#[derive(Default)]
struct EditorLifecycleState {
    previous_foreground_hwnd: isize,
    active_session_id: Option<String>,
    idle_destroy_gen: u64,
    reveal_gen: u64,
    awaiting_reveal_ack: bool,
    pending_reveal_session_id: Option<String>,
    pending_reveal_rect: Option<PixelRect>,
}

static EDITOR_LIFECYCLE: OnceLock<Mutex<EditorLifecycleState>> = OnceLock::new();

fn editor_lifecycle() -> &'static Mutex<EditorLifecycleState> {
    EDITOR_LIFECYCLE.get_or_init(|| Mutex::new(EditorLifecycleState::default()))
}

// ======================= PURE HELPERS (UNIT-TESTABLE) =======================

/// Computes centered physical-pixel bounds for `screenshot_editor` on `work_area` (`D6`, §3.6):
/// crop at 100% + editor chrome, min `720×480 * effective_scale`, clamped to 90% of `work_area`.
pub fn compute_screenshot_editor_bounds(
    crop_w: u32,
    crop_h: u32,
    work_area: PixelRect,
    effective_scale: f64,
) -> PixelRect {
    let scale = if effective_scale.is_finite() && effective_scale > 0.25 {
        effective_scale.clamp(0.5, 4.0)
    } else {
        1.0
    };
    let wa_w = work_area.width().max(320);
    let wa_h = work_area.height().max(240);

    let max_w = ((wa_w as f64) * 0.90).round().max(320.0) as i32;
    let max_h = ((wa_h as f64) * 0.90).round().max(240.0) as i32;
    let max_w = max_w.min(wa_w);
    let max_h = max_h.min(wa_h);

    let min_w = (EDITOR_MIN_WIDTH_LOGICAL * scale).round() as i32;
    let min_h = (EDITOR_MIN_HEIGHT_LOGICAL * scale).round() as i32;
    let eff_min_w = min_w.min(max_w);
    let eff_min_h = min_h.min(max_h);

    let raw_w = (crop_w.min(MAX_EXPORT_DIM) as i32)
        .saturating_add((EDITOR_CHROME_WIDTH_LOGICAL * scale).round() as i32);
    let raw_h = (crop_h.min(MAX_EXPORT_DIM) as i32)
        .saturating_add((EDITOR_CHROME_HEIGHT_LOGICAL * scale).round() as i32);

    let w = raw_w.clamp(eff_min_w, max_w);
    let h = raw_h.clamp(eff_min_h, max_h);

    let left = work_area.left + (wa_w - w) / 2;
    let top = work_area.top + (wa_h - h) / 2;
    PixelRect::new(left, top, left + w, top + h)
}

/// Validates raw RGBA payload dimensions and exact byte length (`w * h * 4`) before export.
pub fn validate_export_rgba_payload(w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    if w == 0 || h == 0 || w > MAX_EXPORT_DIM || h > MAX_EXPORT_DIM {
        return Err("Некорректные размеры изображения для экспорта".to_string());
    }
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Переполнение размера изображения".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "Несовпадение размера буфера RGBA: получено {}, ожидалось {}",
            rgba.len(),
            expected
        ));
    }
    Ok(())
}

/// Ensures a Save As destination path carries the `.png` extension.
pub fn ensure_png_extension(mut path: PathBuf) -> PathBuf {
    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_png {
        let fname = path
            .file_name()
            .map(|n| format!("{}.png", n.to_string_lossy()))
            .unwrap_or_else(|| "screenshot.png".to_string());
        path.set_file_name(fname);
    }
    path
}

fn resolve_save_dir(cfg: &ScreenshotSettings) -> PathBuf {
    cfg.save_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(history::default_save_dir)
}

// ======================= EDITOR WINDOW LIFECYCLE (`D6`, `AD-1`/`AD-9`) =======================

fn restore_previous_foreground_hwnd(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsWindow, IsWindowVisible, SetForegroundWindow,
        };
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() {
            // Legal without AttachThreadInput while PrismBar owns foreground on editor close (`D4`/`D6`).
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn cancel_editor_idle_destroy_timer() -> u64 {
    let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    lc.idle_destroy_gen = lc.idle_destroy_gen.wrapping_add(1);
    lc.idle_destroy_gen
}

fn arm_editor_idle_destroy_timer(app: AppHandle) {
    let target_gen = cancel_editor_idle_destroy_timer();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(EDITOR_IDLE_DESTROY_SECS)).await;
        let still_matches = {
            let lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
            lc.idle_destroy_gen == target_gen
        };
        if !still_matches {
            return;
        }
        let still_hidden = {
            let st = app.state::<AppState>();
            let vis = lock_unpoisoned(&st.coordinator).is_window_visible(SCREENSHOT_EDITOR_LABEL);
            !vis
        };
        if !still_hidden {
            return;
        }
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let recheck_gen = {
                let lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
                lc.idle_destroy_gen == target_gen
            };
            let recheck_hidden = {
                let st = h.state::<AppState>();
                let vis =
                    lock_unpoisoned(&st.coordinator).is_window_visible(SCREENSHOT_EDITOR_LABEL);
                !vis
            };
            if recheck_gen && recheck_hidden {
                crate::destroy_screenshot_editor_window_main_thread(&h);
            }
        });
    });
}

/// Called by `hide_shell_window_internal` whenever `screenshot_editor` becomes hidden (via titlebar
/// Close button, Esc, `copy_close`, or `CloseRequested`), evicting the closed raw RGBA session
/// immediately (`M8`), restoring previous foreground cleanly, and starting the cancellable
/// 5-minute idle destroy timer (`D6`).
pub(crate) fn on_screenshot_editor_hidden(app: &AppHandle) {
    let (prev_fg, evicted_session) = {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        let fg = lc.previous_foreground_hwnd;
        lc.previous_foreground_hwnd = 0;
        let sid = lc.active_session_id.take();
        lc.reveal_gen = lc.reveal_gen.wrapping_add(1);
        lc.awaiting_reveal_ack = false;
        lc.pending_reveal_session_id = None;
        lc.pending_reveal_rect = None;
        (fg, sid)
    };
    if let Some(sid) = evicted_session {
        ShotStore::global().remove(&sid);
    }
    restore_previous_foreground_hwnd(prev_fg);
    arm_editor_idle_destroy_timer(app.clone());
}

/// Arms a pending commit-ack reveal for `screenshot_editor` with a 180ms fallback timer so the
/// window reveals ONLY after the WebView paints the new fitted canvas (zero stale screenshot flash
/// and zero big->small jump).
pub(crate) fn arm_screenshot_editor_reveal_ack(
    app: &AppHandle,
    session_id: Option<String>,
    rect: PixelRect,
) -> u64 {
    let gen = {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        lc.reveal_gen = lc.reveal_gen.wrapping_add(1);
        lc.awaiting_reveal_ack = true;
        lc.pending_reveal_session_id = session_id;
        lc.pending_reveal_rect = Some(rect);
        lc.reveal_gen
    };
    let app_fallback = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(EDITOR_REVEAL_FALLBACK_MS)).await;
        let should_reveal = {
            let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
            if lc.reveal_gen == gen && lc.awaiting_reveal_ack {
                lc.awaiting_reveal_ack = false;
                lc.pending_reveal_rect.take()
            } else {
                None
            }
        };
        if let Some(reveal_rect) = should_reveal {
            let h = app_fallback.clone();
            let _ = app_fallback.run_on_main_thread(move || {
                crate::commit_reveal_screenshot_editor_main_thread(&h, reveal_rect);
            });
        }
    });
    gen
}

/// Immediately cancels any pending commit-ack reveal (used when revealing immediately for gallery).
pub(crate) fn clear_screenshot_editor_reveal_ack() {
    let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    lc.reveal_gen = lc.reveal_gen.wrapping_add(1);
    lc.awaiting_reveal_ack = false;
    lc.pending_reveal_session_id = None;
    lc.pending_reveal_rect = None;
}

/// Immediately destroys the lazy `screenshot_editor` window on the main thread (used when
/// disabling Screenshots, reverting handoff, or on shutdown).
pub(crate) fn destroy_screenshot_editor_window(app: &AppHandle) {
    let evicted_session = {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        lc.idle_destroy_gen = lc.idle_destroy_gen.wrapping_add(1);
        lc.reveal_gen = lc.reveal_gen.wrapping_add(1);
        lc.awaiting_reveal_ack = false;
        lc.pending_reveal_session_id = None;
        lc.pending_reveal_rect = None;
        lc.previous_foreground_hwnd = 0;
        lc.active_session_id.take()
    };
    if let Some(sid) = evicted_session {
        ShotStore::global().remove(&sid);
    }
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        crate::destroy_screenshot_editor_window_main_thread(&h);
    });
}

/// Speculatively creates the hidden `screenshot_editor` WebView2 window on RMB / Alt press during
/// capture so committing to Edit opens immediately (`D6`). Arms the 5-min idle destroy timer so
/// cancelled/copy-only sessions never leave an unused WebView2 resident.
pub(crate) fn speculative_warm_editor(app: &AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        if h.get_webview_window(SCREENSHOT_EDITOR_LABEL).is_none() {
            if crate::ensure_screenshot_editor_window_main_thread(&h).is_ok() {
                arm_editor_idle_destroy_timer(h.clone());
            }
        }
    });
}

/// Opens `screenshot_editor` centered on the selection's monitor for `session_id` (`D6`, `AD-15`).
pub(crate) fn open_screenshot_editor_for_session(app: &AppHandle, session_id: String) {
    let Some(sess) = ShotStore::global().get(&session_id) else {
        return;
    };

    // Determine target monitor from selection center (fallback to primary monitor)
    let monitors = win_shell::enumerate_monitors_with_work_area();
    let cx = sess.origin_desk_rect.left + sess.origin_desk_rect.width() / 2;
    let cy = sess.origin_desk_rect.top + sess.origin_desk_rect.height() / 2;
    let target_mon = monitors
        .iter()
        .find(|m| {
            cx >= m.monitor_rect.left
                && cx < m.monitor_rect.right
                && cy >= m.monitor_rect.top
                && cy < m.monitor_rect.bottom
        })
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first());

    let desired_rect = target_mon.map(|mon| {
        let text_scale = win_shell::windows_text_scale_factor();
        let eff_scale = coordinator::compute_effective_scale(mon.dpi, text_scale);
        compute_screenshot_editor_bounds(sess.width, sess.height, mon.work_area, eff_scale)
    });

    {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        lc.idle_destroy_gen = lc.idle_destroy_gen.wrapping_add(1);
        lc.active_session_id = Some(session_id.clone());
        if sess.previous_foreground_hwnd != 0 {
            lc.previous_foreground_hwnd = sess.previous_foreground_hwnd;
        }
    }

    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let handoff = PendingHandoff::OpenScreenshot {
            session_id: session_id.clone(),
        };
        let payload = serde_json::json!({ "sessionId": session_id });
        let _ = crate::show_screenshot_editor_main_thread(
            &h,
            desired_rect,
            handoff,
            ("screenshot-open", payload),
        );
    });
}

fn open_screenshot_gallery_internal(app: &AppHandle) -> Result<(), String> {
    let prev_fg = win_shell::foreground_window_hwnd();
    {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        lc.idle_destroy_gen = lc.idle_destroy_gen.wrapping_add(1);
        if lc.previous_foreground_hwnd == 0 && prev_fg != 0 {
            let own_editor_hwnd = app
                .get_webview_window(SCREENSHOT_EDITOR_LABEL)
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as isize)
                .unwrap_or(0);
            if prev_fg != own_editor_hwnd {
                lc.previous_foreground_hwnd = prev_fg;
            }
        }
    }

    let h = app.clone();
    app.run_on_main_thread(move || {
        let _ = crate::show_screenshot_editor_main_thread(
            &h,
            None,
            PendingHandoff::OpenScreenshotsGallery,
            ("screenshot-open-gallery", serde_json::json!({})),
        );
    })
    .map_err(|e| format!("Не удалось открыть галерею скриншотов: {e}"))
}

// ======================= LIFECYCLE INIT / SHUTDOWN =======================

/// Builds the Win+V clipboard ingest callback shared by capture fast-path & editor export.
fn build_clipboard_ingest_callback(
    app: AppHandle,
) -> screenshotter::store::ClipboardIngestCallback {
    Arc::new(move |png_bytes: Vec<u8>, w: u32, h: u32, clip_seq: u32| {
        if let Some(entries) = system_widgets::ingest_capture_png(png_bytes, w, h, clip_seq) {
            let st = app.state::<AppState>();
            crate::emit_clipboard_updates_if_visible_crate(&app, &st, &entries);
        }
    })
}

/// Initializes native tool subsystems during Tauri `setup`.
/// When both tools are OFF (default), spawns 0 threads and creates 0 GPU devices (`D1`, §1.2).
pub fn init(app: &AppHandle) {
    // Idempotent crash recovery for any corners left squared by an earlier abnormal exit.
    crate::window_snap::recovery::restore_from_journal();

    let st = app.state::<AppState>();
    let helper_client = SnapHelperClient::new(Arc::clone(&st.helper));

    // Wire Window Snap runtime hooks (zero threads / zero leases until enabled!)
    #[cfg(not(test))]
    let on_own_bounds = Some(crate::window_snap::platform::own_desktop_bounds_from_app(
        app.clone(),
    ));
    #[cfg(test)]
    let on_own_bounds = None;

    let h_learn = app.clone();
    let on_learn: crate::window_snap::LearnSizeCallback =
        Arc::new(move |key: String, learned: LearnedSize| {
            let st_l = h_learn.state::<AppState>();
            let norm_key = key.trim().to_ascii_lowercase();
            if norm_key.is_empty() {
                return;
            }
            let _ = crate::mutate_config_and_emit_crate(&h_learn, &st_l, move |cfg| {
                let mut next_learned = learned.clone();
                next_learned.normalize();
                if cfg.window_snap.learned.get(&norm_key) == Some(&next_learned) {
                    return false;
                }
                cfg.window_snap.learned.insert(norm_key, next_learned);
                cfg.window_snap.normalize();
                true
            });
        });

    let h_preset = app.clone();
    let on_preset_saved: crate::window_snap::PresetSavedCallback =
        Arc::new(move |key: String, preset: crate::tools_config::SnapPreset| {
            let norm_key = key.trim().to_ascii_lowercase();
            if norm_key.is_empty() {
                return;
            }
            // Offload atomic config.json persistence + global emit off `prismbar-snap` so pressing
            // `S` mid-drag never stalls the 60-120Hz DirectComposition snap overlay on disk I/O.
            let app_bg = h_preset.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let st_p = app_bg.state::<AppState>();
                let _ = crate::mutate_config_and_emit_crate(&app_bg, &st_p, move |cfg| {
                    let mut next_preset = preset.clone();
                    next_preset.normalize();
                    if cfg.window_snap.presets.get(&norm_key) == Some(&next_preset) {
                        return false;
                    }
                    cfg.window_snap.presets.insert(norm_key, next_preset);
                    cfg.window_snap.normalize();
                    true
                });
            });
        });

    WindowSnapService::set_helper_client(Some(helper_client.clone()));
    WindowSnapService::set_own_desktop_bounds_callback(on_own_bounds);
    WindowSnapService::set_on_learn_callback(Some(on_learn));
    WindowSnapService::set_on_preset_saved_callback(Some(on_preset_saved));

    // Wire Screenshots runtime hooks (zero threads / zero leases until enabled!)
    let h_warm = app.clone();
    let h_open = app.clone();
    let shot_callbacks = ScreenshotCallbacks {
        on_clipboard_ingest_png: Some(build_clipboard_ingest_callback(app.clone())),
        on_speculative_warm_editor: Some(Arc::new(move || {
            speculative_warm_editor(&h_warm);
        })),
        on_open_editor: Some(Arc::new(move |session_id: String| {
            open_screenshot_editor_for_session(&h_open, session_id);
        })),
    };
    ScreenshotsService::set_runtime_hooks(Some(helper_client), shot_callbacks);

    let (snap_cfg, shot_cfg) = {
        let cfg = lock_unpoisoned(&st.config);
        (cfg.window_snap.clone(), cfg.screenshots.clone())
    };

    if snap_cfg.enabled {
        let standalone_running = companion_migration::has_running_companion(ToolId::WindowSnap);
        WindowSnapService::reconfigure_with_conflict(&snap_cfg, standalone_running);
    } else {
        native_input::SNAP_MODE.store(native_input::SNAP_MODE_OFF, Ordering::Release);
    }

    if shot_cfg.enabled {
        ScreenshotsService::start(&shot_cfg);
    } else {
        native_input::SHOT_HOTKEY.store(0, Ordering::Release);
        native_input::SHOT_SESSION.store(false, Ordering::Release);
    }
}

/// Immediately dismisses all native tool overlays, clears input capture atomics,
/// and cancels active sessions (called on `Ctrl+Alt+Shift+Esc` `EmergencyRestore` and shutdown).
pub fn emergency_dismiss_all() {
    native_input::clear_active_sessions_and_latches();
    WindowSnapService::emergency_dismiss();
    ScreenshotsService::emergency_dismiss();
}

/// Clean shutdown hook invoked during `shutdown_shell_subsystems`.
pub fn shutdown() {
    let _ = cancel_editor_idle_destroy_timer();
    emergency_dismiss_all();
    WindowSnapService::stop();
    ScreenshotsService::stop();
    ShotStore::global().clear();
    native_gfx::shutdown();
}

/// Entrypoint used by `open_screen_snip` / `trigger_screenshot` when built-in Screenshots is ON.
pub fn trigger_builtin_screenshot(_app: &AppHandle, mode: CaptureMode) -> Result<(), String> {
    ScreenshotsService::trigger_capture(mode)
}

// ======================= COMPANION MIGRATION & HANDOFF =======================

#[tauri::command]
pub async fn get_companion_status(
    state: State<'_, AppState>,
    tool: ToolId,
) -> Result<CompanionStatus, String> {
    let helper = Arc::clone(&state.helper);
    tauri::async_runtime::spawn_blocking(move || {
        companion_migration::detect_companion_with_helper(tool, Some(&helper))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
pub async fn enable_tool_with_handoff(
    app: AppHandle,
    state: State<'_, AppState>,
    tool: ToolId,
    opts: Option<HandoffOptions>,
) -> Result<HandoffReport, String> {
    let options = opts.unwrap_or_default();
    let helper = Arc::clone(&state.helper);
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        companion_migration::execute_handoff(tool, options, &app_clone, &helper)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn revert_companion_handoff(
    app: AppHandle,
    state: State<'_, AppState>,
    tool: ToolId,
) -> Result<HandoffReport, String> {
    let helper = Arc::clone(&state.helper);
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        companion_migration::revert_handoff(tool, &app_clone, &helper)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

// ======================= MODULE A: WINDOW SNAP COMMANDS =======================

fn apply_window_snap_exclusion_blocking(
    app: &AppHandle,
    key: String,
    display_name: String,
    excluded: bool,
) -> Result<TestBarConfig, String> {
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Err("Пустой ключ приложения".to_string());
    }
    let name = display_name.trim().to_string();
    let st = app.state::<AppState>();
    let (updated, _) = crate::mutate_config_and_emit_crate(app, &st, move |cfg| {
        if excluded {
            let label = if name.is_empty() { norm.clone() } else { name };
            let prev = cfg.window_snap.exclusions.insert(norm, label.clone());
            prev.as_deref() != Some(label.as_str())
        } else {
            cfg.window_snap.exclusions.remove(&norm).is_some()
        }
    })?;
    WindowSnapService::reconfigure(&updated.window_snap);
    Ok(updated)
}

#[tauri::command]
pub async fn set_window_snap_settings(
    app: AppHandle,
    patch: WindowSnapSettingsPatch,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let st = app_clone.state::<AppState>();
        let mut inner_err: Option<String> = None;
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, |cfg| {
            match apply_window_snap_patch(&mut cfg.window_snap, patch.clone()) {
                Ok(changed) => changed,
                Err(err) => {
                    inner_err = Some(err);
                    false
                }
            }
        })?;
        if let Some(err) = inner_err {
            return Err(err);
        }
        if updated.window_snap.enabled {
            let standalone_running = companion_migration::has_running_companion(ToolId::WindowSnap);
            WindowSnapService::reconfigure_with_conflict(&updated.window_snap, standalone_running);
        } else {
            WindowSnapService::stop();
        }
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn get_window_snap_status(
    state: State<'_, AppState>,
) -> Result<WindowSnapStatus, String> {
    let cfg = lock_unpoisoned(&state.config).window_snap.clone();
    let helper_st = state.helper.status();
    let helper_ready = helper_st.connected && !helper_st.version_mismatch;
    let helper = Arc::clone(&state.helper);
    let standalone = tauri::async_runtime::spawn_blocking(move || {
        companion_migration::detect_companion_with_helper(ToolId::WindowSnap, Some(&helper))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;

    if cfg.enabled {
        WindowSnapService::set_standalone_conflict(!standalone.running_pids.is_empty());
    }
    let mut status = WindowSnapService::status(&cfg, helper_ready);
    status.standalone = standalone;
    status.last_window = WindowSnapService::last_window();
    status.can_undo = WindowSnapService::can_undo();
    Ok(status)
}

#[tauri::command]
pub async fn window_snap_save_preset_for_last_window(
    app: AppHandle,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let (key, preset) = WindowSnapService::save_preset_for_last_window()?;
        let st = app_clone.state::<AppState>();
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, move |cfg| {
            cfg.window_snap.presets.insert(key, preset);
            cfg.window_snap.normalize();
            true
        })?;
        WindowSnapService::reconfigure(&updated.window_snap);
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_save_preset_for_hwnd(
    app: AppHandle,
    hwnd: isize,
) -> Result<TestBarConfig, String> {
    if hwnd == 0 {
        return Err("Некорректный идентификатор окна".to_string());
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let (key, preset) = WindowSnapService::save_preset_for_hwnd(hwnd)?;
        let st = app_clone.state::<AppState>();
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, move |cfg| {
            cfg.window_snap.presets.insert(key, preset);
            cfg.window_snap.normalize();
            true
        })?;
        WindowSnapService::reconfigure(&updated.window_snap);
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_delete_preset(
    app: AppHandle,
    key: String,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let norm = key.trim().to_ascii_lowercase();
        let st = app_clone.state::<AppState>();
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, move |cfg| {
            cfg.window_snap.presets.remove(&norm).is_some()
        })?;
        WindowSnapService::reconfigure(&updated.window_snap);
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_set_exclusion(
    app: AppHandle,
    key: String,
    display_name: String,
    excluded: bool,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        apply_window_snap_exclusion_blocking(&app_clone, key, display_name, excluded)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_exclude_last_window(
    app: AppHandle,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let (key, display_name) = WindowSnapService::exclude_last_window()?;
        apply_window_snap_exclusion_blocking(&app_clone, key, display_name, true)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_exclude_hwnd(
    app: AppHandle,
    hwnd: isize,
) -> Result<TestBarConfig, String> {
    if hwnd == 0 {
        return Err("Некорректный идентификатор окна".to_string());
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let id = crate::window_snap::identity::resolve(hwnd);
        if id.primary.trim().is_empty() {
            return Err("Не удалось определить приложение окна".to_string());
        }
        apply_window_snap_exclusion_blocking(&app_clone, id.primary, id.display_name, true)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_reset_learned(app: AppHandle) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let st = app_clone.state::<AppState>();
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, |cfg| {
            if cfg.window_snap.learned.is_empty() {
                false
            } else {
                cfg.window_snap.learned.clear();
                true
            }
        })?;
        WindowSnapService::reset_learned();
        WindowSnapService::reconfigure(&updated.window_snap);
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_undo_last() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(WindowSnapService::undo_last)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn window_snap_center_last_window() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(WindowSnapService::center_last_window)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

// ======================= MODULE B: SCREENSHOTS COMMANDS =======================

#[tauri::command]
pub async fn set_screenshot_settings(
    app: AppHandle,
    patch: ScreenshotSettingsPatch,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let st = app_clone.state::<AppState>();
        let mut inner_err: Option<String> = None;
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, |cfg| {
            match apply_screenshot_patch(&mut cfg.screenshots, patch.clone()) {
                Ok(changed) => changed,
                Err(err) => {
                    inner_err = Some(err);
                    false
                }
            }
        })?;
        if let Some(err) = inner_err {
            return Err(err);
        }
        ScreenshotsService::reconfigure(&updated.screenshots);
        if !updated.screenshots.enabled {
            ShotStore::global().clear();
            destroy_screenshot_editor_window(&app_clone);
        }
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn set_screenshot_hotkey(
    app: AppHandle,
    binding: HotkeyBinding,
) -> Result<TestBarConfig, String> {
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<TestBarConfig, String> {
        let st = app_clone.state::<AppState>();
        let mut inner_err: Option<String> = None;
        let (updated, _) = crate::mutate_config_and_emit_crate(&app_clone, &st, |cfg| {
            match set_screenshot_hotkey_in_settings(&mut cfg.screenshots, binding) {
                Ok(changed) => changed,
                Err(err) => {
                    inner_err = Some(err);
                    false
                }
            }
        })?;
        if let Some(err) = inner_err {
            return Err(err);
        }
        ScreenshotsService::reconfigure(&updated.screenshots);
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn get_screenshot_status(
    state: State<'_, AppState>,
) -> Result<ScreenshotStatus, String> {
    let cfg = lock_unpoisoned(&state.config).screenshots.clone();
    let helper_st = state.helper.status();
    let helper_ready = helper_st.connected && !helper_st.version_mismatch;
    let helper = Arc::clone(&state.helper);
    let standalone = tauri::async_runtime::spawn_blocking(move || {
        companion_migration::detect_companion_with_helper(ToolId::Screenshots, Some(&helper))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;

    let mut status = ScreenshotsService::status(&cfg, helper_ready);
    if cfg.enabled
        && !standalone.running_pids.is_empty()
        && status.state == ScreenshotServiceState::Active
    {
        status.state = ScreenshotServiceState::Conflict;
    }
    status.standalone = standalone;
    Ok(status)
}

#[tauri::command]
pub fn screenshot_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: CaptureMode,
) -> Result<(), String> {
    let enabled = lock_unpoisoned(&state.config).screenshots.enabled;
    if !enabled {
        return Err("Встроенные скриншоты выключены в настройках".to_string());
    }
    trigger_builtin_screenshot(&app, mode)
}

#[tauri::command]
pub async fn get_screenshot_pixels(session_id: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<tauri::ipc::Response, String> {
        let Some(sess) = ShotStore::global().get(session_id.trim()) else {
            return Err("Сессия скриншота не найдена".to_string());
        };
        let packet = screenshotter::store::encode_pbsh_packet(sess.width, sess.height, &sess.rgba);
        Ok(tauri::ipc::Response::new(packet))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn screenshot_export(
    app: AppHandle,
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<ExportResult, String> {
    let action = request
        .headers()
        .get("x-action")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("copy")
        .trim()
        .to_ascii_lowercase();
    let _session_id = request
        .headers()
        .get("x-session")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let w: u32 = request
        .headers()
        .get("x-w")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let h: u32 = request
        .headers()
        .get("x-h")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    // Validate dimensions & exact RGBA byte length BEFORE cloning the raw body (`L4`)
    // so malformed or oversized IPC payloads never allocate.
    let rgba: Vec<u8> = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => {
            validate_export_rgba_payload(w, h, bytes)?;
            bytes.clone()
        }
        tauri::ipc::InvokeBody::Json(_) => {
            return Err("Ожидался бинарный буфер RGBA для экспорта".to_string());
        }
    };

    let cfg = lock_unpoisoned(&state.config).screenshots.clone();
    let owner_hwnd = ScreenshotsService::owner_hwnd();

    match action.as_str() {
        "copy" | "copy_close" => {
            let should_close = action == "copy_close";
            let ingest_cb = if cfg.feed_clipboard_history {
                Some(build_clipboard_ingest_callback(app.clone()))
            } else {
                None
            };
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let png_cache = Arc::new(OnceLock::new());
                let clip_res = shot_clipboard::copy_rgba_to_clipboard(
                    owner_hwnd,
                    w,
                    h,
                    &rgba,
                    Arc::clone(&png_cache),
                )?;
                screenshotter::store::spawn_post_copy_worker(PostCopyJob {
                    width: w,
                    height: h,
                    rgba,
                    png_cache,
                    keep_history: cfg.keep_history,
                    history_limit: cfg.history_limit,
                    history_days: cfg.history_days,
                    feed_clipboard_history: cfg.feed_clipboard_history,
                    clipboard_seq: clip_res.sequence_number,
                    on_clipboard_ingest_png: ingest_cb,
                });
                Ok(())
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;

            if should_close {
                let h_close = app.clone();
                let _ = app.run_on_main_thread(move || {
                    crate::hide_screenshot_editor_window_crate(&h_close);
                });
            }

            Ok(ExportResult {
                path: None,
                url: None,
                copied: true,
            })
        }
        "save" => {
            let saved_path =
                tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
                    let png = imagefmt::encode_png_fast(w, h, &rgba)?;
                    let save_dir = resolve_save_dir(&cfg);
                    let path = history::save_png_to_dir(&save_dir, &png)?;
                    if cfg.keep_history {
                        let _ = history::add_history_png_with_rgba(
                            &png,
                            w,
                            h,
                            &rgba,
                            cfg.history_limit,
                            cfg.history_days,
                        );
                    }
                    Ok(path.to_string_lossy().into_owned())
                })
                .await
                .map_err(|e| format!("task join error: {e}"))??;

            Ok(ExportResult {
                path: Some(saved_path),
                url: None,
                copied: false,
            })
        }
        "save_as" => {
            let saved_path =
                tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
                    let png = imagefmt::encode_png_fast(w, h, &rgba)?;
                    let default_dir = resolve_save_dir(&cfg);
                    let _ = std::fs::create_dir_all(&default_dir);
                    let default_name = format!("{}.png", history::format_local_timestamp_now());
                    let picked = rfd::FileDialog::new()
                        .set_title("Сохранить скриншот")
                        .set_directory(&default_dir)
                        .set_file_name(&default_name)
                        .add_filter("PNG", &["png"])
                        .save_file();
                    let Some(raw_dest) = picked else {
                        return Ok(None);
                    };
                    let dest = ensure_png_extension(raw_dest);
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!("Не удалось создать папку {}: {e}", parent.display())
                        })?;
                    }
                    std::fs::write(&dest, &png)
                        .map_err(|e| format!("Не удалось сохранить скриншот: {e}"))?;
                    if cfg.keep_history {
                        let _ = history::add_history_png_with_rgba(
                            &png,
                            w,
                            h,
                            &rgba,
                            cfg.history_limit,
                            cfg.history_days,
                        );
                    }
                    Ok(Some(dest.to_string_lossy().into_owned()))
                })
                .await
                .map_err(|e| format!("task join error: {e}"))??;

            Ok(ExportResult {
                path: saved_path,
                url: None,
                copied: false,
            })
        }
        "upload" => {
            let target = UploadTarget::from_screenshot_settings(&cfg).ok_or_else(|| {
                "Не настроен хостинг для загрузки (проверьте URL своего сервера в настройках)"
                    .to_string()
            })?;
            let url = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
                let png = imagefmt::encode_png_fast(w, h, &rgba)?;
                let uploaded_url = screenshotter::upload::upload_png(&png, &target)?;
                if shot_clipboard::copy_text_to_clipboard(&uploaded_url).is_err() {
                    let _ = system_widgets::write_clipboard_text(&uploaded_url);
                }
                Ok(uploaded_url)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;

            Ok(ExportResult {
                path: None,
                url: Some(url),
                copied: true,
            })
        }
        other => Err(format!("Неизвестное действие экспорта: {other}")),
    }
}

#[tauri::command]
pub async fn screenshot_ocr(session_id: String) -> Result<String, String> {
    let Some(sess) = ShotStore::global().get(session_id.trim()) else {
        return Err("Сессия скриншота не найдена".to_string());
    };
    tauri::async_runtime::spawn_blocking(move || {
        let recognized = screenshotter::ocr::recognize_rgba(&sess.rgba, sess.width, sess.height)?;
        let trimmed = recognized.trim();
        if !trimmed.is_empty() {
            if shot_clipboard::copy_text_to_clipboard(trimmed).is_err() {
                let _ = system_widgets::write_clipboard_text(trimmed);
            }
        }
        Ok(recognized)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn screenshot_history_list(
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<Vec<HistoryItem>, String> {
    let off = offset.unwrap_or(0);
    let lim = limit.unwrap_or(100);
    tauri::async_runtime::spawn_blocking(move || history::list_history(off, lim))
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
pub async fn screenshot_history_thumb(name: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<tauri::ipc::Response, String> {
        let bytes = history::read_thumb_png(name.trim())?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn screenshot_history_action(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    action: String,
) -> Result<(), String> {
    let trimmed_name = name.trim().to_string();
    let act = action.trim().to_ascii_lowercase();
    let cfg = lock_unpoisoned(&state.config).screenshots.clone();

    match act.as_str() {
        "copy" => {
            let owner_hwnd = ScreenshotsService::owner_hwnd();
            let ingest_cb = if cfg.feed_clipboard_history {
                Some(build_clipboard_ingest_callback(app.clone()))
            } else {
                None
            };
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let png_bytes = history::read_history_png(&trimmed_name)?;
                let (w, h) = imagefmt::parse_png_dimensions(&png_bytes).unwrap_or((0, 0));
                let clip_res = shot_clipboard::copy_png_bytes_to_clipboard(owner_hwnd, &png_bytes)?;
                if let Some(cb) = ingest_cb {
                    if w > 0 && h > 0 {
                        cb(png_bytes, w, h, clip_res.sequence_number);
                    }
                }
                Ok(())
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        "open" => {
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let path = history::history_item_path(&trimmed_name)?;
                windows_tracker::launch_target_with_args(&path.to_string_lossy(), None, false)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        "save_as" => {
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let _ = history::history_item_path(&trimmed_name)?;
                let default_dir = resolve_save_dir(&cfg);
                let _ = std::fs::create_dir_all(&default_dir);
                let picked = rfd::FileDialog::new()
                    .set_title("Сохранить скриншот")
                    .set_directory(&default_dir)
                    .set_file_name(&trimmed_name)
                    .add_filter("PNG", &["png"])
                    .save_file();
                let Some(raw_dest) = picked else {
                    return Err("Отменено пользователем".to_string());
                };
                let dest = ensure_png_extension(raw_dest);
                history::save_history_item_to(&trimmed_name, &dest)?;
                Ok(())
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        "reveal" => {
            let app_clone = app.clone();
            tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                let path = history::history_item_path(&trimmed_name)?;
                crate::reveal_file_in_obsidian_explorer_crate(&app_clone, Path::new(&path))
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        "delete" => {
            tauri::async_runtime::spawn_blocking(move || history::delete_history_item(&trimmed_name))
                .await
                .map_err(|e| format!("task join error: {e}"))?
        }
        "edit" => {
            let prev_fg = {
                let lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
                lc.previous_foreground_hwnd
            };
            let sess = tauri::async_runtime::spawn_blocking(move || {
                ShotStore::global().load_from_history(&trimmed_name, prev_fg)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;
            open_screenshot_editor_for_session(&app, sess.id.clone());
            Ok(())
        }
        other => Err(format!("Неизвестное действие истории скриншотов: {other}")),
    }
}

#[tauri::command]
pub async fn screenshot_history_clear() -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(history::clear_history)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub fn open_screenshot_gallery(app: AppHandle) -> Result<(), String> {
    open_screenshot_gallery_internal(&app)
}

#[tauri::command]
pub fn close_screenshot_editor(app: AppHandle) -> Result<(), String> {
    let h = app.clone();
    app.run_on_main_thread(move || {
        crate::hide_screenshot_editor_window_crate(&h);
    })
    .map_err(|e| format!("Не удалось скрыть редактор скриншотов: {e}"))
}

#[tauri::command]
pub fn screenshot_editor_ready(app: AppHandle, session_id: Option<String>) -> Result<(), String> {
    let reveal_rect = {
        let mut lc = editor_lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        if !lc.awaiting_reveal_ack {
            None
        } else {
            let incoming = session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let expected = lc
                .pending_reveal_session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let (Some(inc), Some(exp)) = (incoming, expected) {
                if inc != exp {
                    return Ok(());
                }
            }
            lc.awaiting_reveal_ack = false;
            lc.pending_reveal_rect.take()
        }
    };
    if let Some(rect) = reveal_rect {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            crate::commit_reveal_screenshot_editor_main_thread(&h, rect);
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn open_settings_section(
    app: AppHandle,
    section: String,
    toggle: Option<bool>,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    crate::open_settings_section_crate(&app, &state, section, toggle.unwrap_or(true));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_bounds_respect_min_size_90pct_clamp_and_centering() {
        let wa = PixelRect::new(0, 0, 1920, 1040);

        // Small crop clamps up to 720x480 * 1.0 centered
        let small = compute_screenshot_editor_bounds(200, 120, wa, 1.0);
        assert_eq!(small.width(), 720);
        assert_eq!(small.height(), 480);
        assert_eq!(small.left, (1920 - 720) / 2);
        assert_eq!(small.top, (1040 - 480) / 2);

        // Large 4K crop clamps down to 90% of work area
        let huge = compute_screenshot_editor_bounds(3840, 2160, wa, 1.0);
        assert_eq!(huge.width(), (1920.0_f64 * 0.90).round() as i32);
        assert_eq!(huge.height(), (1040.0_f64 * 0.90).round() as i32);
        assert!(huge.left >= wa.left && huge.right <= wa.right);
        assert!(huge.top >= wa.top && huge.bottom <= wa.bottom);

        // High-DPI / TextScale 1.5 scales minimum bounds while staying inside 90% of work area
        let hi_dpi = compute_screenshot_editor_bounds(300, 200, wa, 1.5);
        assert_eq!(hi_dpi.width(), (720.0 * 1.5_f64).round() as i32);
        assert_eq!(hi_dpi.height(), (480.0 * 1.5_f64).round() as i32);

        // Negative-origin secondary monitor preserves monitor offset
        let left_mon = PixelRect::new(-1440, 0, 0, 2508);
        let on_left = compute_screenshot_editor_bounds(800, 600, left_mon, 1.0);
        assert!(on_left.left >= left_mon.left && on_left.right <= left_mon.right);
        assert!(on_left.top >= left_mon.top && on_left.bottom <= left_mon.bottom);
    }

    #[test]
    fn export_rgba_validation_and_png_extension_helpers() {
        let valid = vec![255u8; 4 * 3 * 4];
        assert!(validate_export_rgba_payload(4, 3, &valid).is_ok());
        assert!(validate_export_rgba_payload(0, 3, &[]).is_err());
        assert!(validate_export_rgba_payload(4, 3, &valid[..12]).is_err());
        assert!(validate_export_rgba_payload(20_000, 10, &[]).is_err());

        assert_eq!(
            ensure_png_extension(PathBuf::from(r"C:\Temp\shot")),
            PathBuf::from(r"C:\Temp\shot.png")
        );
        assert_eq!(
            ensure_png_extension(PathBuf::from(r"C:\Temp\shot.PNG")),
            PathBuf::from(r"C:\Temp\shot.PNG")
        );
        assert_eq!(
            ensure_png_extension(PathBuf::from(r"C:\Temp\shot.jpg")),
            PathBuf::from(r"C:\Temp\shot.jpg.png")
        );
    }
}
