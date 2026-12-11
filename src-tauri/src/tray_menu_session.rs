//! Native system-tray right-click menu session coordinator (`best-path` Architecture A).
//!
//! Keeps PrismBar's tray overflow popover (`^`) open beneath a tray app's native Windows context
//! menu with deterministic Z-order (`HWND_NOTOPMOST` demotion of `flyout` + DComp backdrop during
//! the session) and zero fallback-menu flicker:
//! - While a session is active, `flyout` blur (`Focused(false)`), `GlobalMouseDown`, and any
//!   `HWND_TOPMOST` re-assertion are suppressed.
//! - A dedicated short-lived thread installs `WINEVENT_OUTOFCONTEXT` hooks
//!   (`EVENT_SYSTEM_MENUPOPUPSTART..END`, `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_DESTROY..HIDE`)
//!   plus a 45ms timer to observe popup lifecycle (including High-IL apps like `v2rayN` via
//!   cross-IL `EnumWindows` / `IsWindowVisible`) with a 120ms anti-debounce for submenus.
//! - When the native menu ends, lock-free `WH_MOUSE_LL` click atomics + last known popup bounds
//!   decide cleanly whether to keep `^` open (clicked inside `flyout` outside the popup) or
//!   dismiss `^` cleanly without stealing foreground focus from whatever the user activated.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId,
    KillTimer, PostThreadMessageW, SetTimer, TranslateMessage, GUITHREADINFO, GUI_INMENUMODE,
    GUI_POPUPMENUMODE, MSG, WM_APP, WM_QUIT, WM_TIMER,
};

use crate::coordinator::PixelRect;
use crate::tray_spy::{self, TrayPopupBaseline};
use crate::win_shell;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MENUPOPUPSTART: u32 = 0x0006;
const EVENT_SYSTEM_MENUPOPUPEND: u32 = 0x0007;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

const WM_APP_TRAY_SESSION_WAKE: u32 = WM_APP + 0x71;
const WATCH_TICK_MS: u32 = 45;
const WAIT_POPUP_TIMEOUT_MS: u64 = 2_000;
const MENU_CLOSE_DEBOUNCE_MS: u64 = 120;
const POST_KEEP_OPEN_SHIELD_MS: u64 = 350;
const CLICK_AFTER_DISPATCH_MARGIN_MS: u64 = 35;

static SESSION_GEN: AtomicU64 = AtomicU64::new(0);
static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static POST_KEEP_OPEN_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static WATCHER_THREAD_ID: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuEndOutcome {
    KeepTrayOpen,
    CloseTrayNoFocusRestore,
}

#[inline]
pub fn is_active() -> bool {
    SESSION_ACTIVE.load(Ordering::Acquire)
}

#[inline]
pub fn should_suppress_flyout_blur() -> bool {
    if SESSION_ACTIVE.load(Ordering::Acquire) {
        return true;
    }
    let until = POST_KEEP_OPEN_UNTIL_MS.load(Ordering::Acquire);
    until != 0 && win_shell::monotonic_tick_ms() < until
}

#[inline]
pub fn on_flyout_focused_true() {
    if !SESSION_ACTIVE.load(Ordering::Acquire) {
        POST_KEEP_OPEN_UNTIL_MS.store(0, Ordering::Release);
    }
}

fn post_quit_watcher() {
    let tid = WATCHER_THREAD_ID.swap(0, Ordering::AcqRel);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Begins a new native tray menu session, invalidating any previous watcher thread.
pub fn begin_session() -> u64 {
    post_quit_watcher();
    POST_KEEP_OPEN_UNTIL_MS.store(0, Ordering::Release);
    let gen = SESSION_GEN.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    SESSION_ACTIVE.store(true, Ordering::Release);
    gen
}

/// Immediately cancels any active native tray menu session (e.g. when `flyout` is explicitly
/// closed, toggled via `^`, or switched to another flyout kind).
pub fn cancel_session() {
    SESSION_GEN.fetch_add(1, Ordering::SeqCst);
    SESSION_ACTIVE.store(false, Ordering::Release);
    POST_KEEP_OPEN_UNTIL_MS.store(0, Ordering::Release);
    tray_spy::clear_active_tray_icon_rect();
    post_quit_watcher();
}

/// Aborts a session only if `gen` is still current (used on callback delivery failure).
pub fn abort_session_if_gen(gen: u64) -> bool {
    if SESSION_GEN.load(Ordering::Acquire) != gen {
        return false;
    }
    SESSION_ACTIVE.store(false, Ordering::Release);
    POST_KEEP_OPEN_UNTIL_MS.store(0, Ordering::Release);
    tray_spy::clear_active_tray_icon_rect();
    post_quit_watcher();
    true
}

/// Pure decision rule determining whether `flyout` (`^`) should remain open or close cleanly
/// once the native tray context menu ends (or times out without appearing).
pub fn decide_tray_after_menu_end(
    popup_ever_appeared: bool,
    fly_rect: PixelRect,
    last_popup_rects: &[PixelRect],
    last_mouse: (i32, i32, u32, u64),
    t_dispatch: u64,
    fg_is_flyout: bool,
    fg_moved_to_other_app: bool,
) -> MenuEndOutcome {
    let (cx, cy, _msg, click_ms) = last_mouse;
    let clicked_after_dispatch = click_ms > t_dispatch.saturating_add(CLICK_AFTER_DISPATCH_MARGIN_MS);
    let clicked_on_popup =
        clicked_after_dispatch && last_popup_rects.iter().any(|r| r.contains(cx, cy));
    let clicked_inside_flyout =
        clicked_after_dispatch && fly_rect.contains(cx, cy) && !clicked_on_popup;

    if !popup_ever_appeared {
        if fg_moved_to_other_app || (clicked_after_dispatch && !fly_rect.contains(cx, cy)) {
            return MenuEndOutcome::CloseTrayNoFocusRestore;
        }
        return MenuEndOutcome::KeepTrayOpen;
    }

    // If the user clicked directly inside the native popup menu (even where it overlapped `flyout`),
    // they selected a menu item -> close tray cleanly without stealing focus.
    if clicked_on_popup {
        return MenuEndOutcome::CloseTrayNoFocusRestore;
    }

    // If the user clicked inside `flyout` outside the popup (e.g., to interact with another icon)
    // or foreground returned directly to `flyout`, keep the tray open and restore TOPMOST.
    if clicked_inside_flyout || fg_is_flyout {
        return MenuEndOutcome::KeepTrayOpen;
    }

    MenuEndOutcome::CloseTrayNoFocusRestore
}

#[derive(Default)]
struct WatcherThreadState {
    tid: u32,
    target_pids: Vec<u32>,
    menu_popup_active: bool,
    saw_menu_start: bool,
}

thread_local! {
    static WATCHER_TLS: RefCell<WatcherThreadState> = RefCell::new(WatcherThreadState::default());
}

unsafe extern "system" fn tray_menu_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _event_time: u32,
) {
    let mut ev_pid = 0u32;
    if !hwnd.0.is_null() {
        GetWindowThreadProcessId(hwnd, Some(&mut ev_pid));
    }
    WATCHER_TLS.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            let matches_target = ev_pid == 0 || st.target_pids.contains(&ev_pid);
            match event {
                EVENT_SYSTEM_MENUPOPUPSTART => {
                    if matches_target {
                        st.menu_popup_active = true;
                        st.saw_menu_start = true;
                    }
                }
                EVENT_SYSTEM_MENUPOPUPEND => {
                    if matches_target {
                        st.menu_popup_active = false;
                    }
                }
                _ => {}
            }
            if st.tid != 0 {
                let _ = PostThreadMessageW(st.tid, WM_APP_TRAY_SESSION_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    });
}

struct WinEventHooksGuard {
    hooks: Vec<HWINEVENTHOOK>,
    timer_id: usize,
}

impl Drop for WinEventHooksGuard {
    fn drop(&mut self) {
        unsafe {
            if self.timer_id != 0 {
                let _ = KillTimer(HWND::default(), self.timer_id);
            }
            for hook in self.hooks.drain(..) {
                if !hook.0.is_null() {
                    let _ = UnhookWinEvent(hook);
                }
            }
        }
    }
}

pub struct TrayMenuWatchParams {
    pub gen: u64,
    pub target_pids: Vec<u32>,
    pub target_hwnd: isize,
    pub fly_hwnd: isize,
    pub fly_rect: PixelRect,
    pub baseline: TrayPopupBaseline,
    pub t_dispatch: u64,
}

/// Spawns the short-lived `SetWinEventHook` watcher thread for an active native tray menu session.
/// - Invokes `on_non_topmost_popup()` at most once if a newly shown target-PID popup window is not
///   `WS_EX_TOPMOST` (e.g. Qt/Telegram menus), allowing async non-blocking Z-order demotion of
///   `flyout` ONLY when actually needed (zero pre-dispatch blocking on topmost `#32768`/WPF menus).
/// - Invokes `on_end(outcome)` strictly once when the menu ends naturally and `params.gen` is still
///   the active session generation (never called if superseded or explicitly cancelled).
pub fn spawn_menu_watcher<FNonTopmost, FEnd>(
    params: TrayMenuWatchParams,
    on_non_topmost_popup: FNonTopmost,
    on_end: FEnd,
) where
    FNonTopmost: FnOnce() + Send + 'static,
    FEnd: FnOnce(MenuEndOutcome) + Send + 'static,
{
    let expected_gen = params.gen;
    let spawn_res = std::thread::Builder::new()
        .name("prismbar-tray-menu-watch".to_string())
        .spawn(move || unsafe {
            let mut on_non_topmost_opt = Some(on_non_topmost_popup);
            if SESSION_GEN.load(Ordering::Acquire) != params.gen {
                return;
            }
            let tid = GetCurrentThreadId();
            let own_pid = GetCurrentProcessId();
            WATCHER_THREAD_ID.store(tid, Ordering::Release);
            if SESSION_GEN.load(Ordering::Acquire) != params.gen {
                let _ = WATCHER_THREAD_ID.compare_exchange(
                    tid,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                return;
            }
            WATCHER_TLS.with(|cell| {
                let mut st = cell.borrow_mut();
                st.tid = tid;
                st.target_pids = params.target_pids.clone();
                st.menu_popup_active = false;
                st.saw_menu_start = false;
            });

            let target_tid = if params.target_hwnd != 0 {
                GetWindowThreadProcessId(HWND(params.target_hwnd as *mut c_void), None)
            } else {
                0
            };

            let mut hooks = Vec::with_capacity(2 + params.target_pids.len().min(6));
            let h_menu = SetWinEventHook(
                EVENT_SYSTEM_MENUPOPUPSTART,
                EVENT_SYSTEM_MENUPOPUPEND,
                None,
                Some(tray_menu_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !h_menu.0.is_null() {
                hooks.push(h_menu);
            }
            let h_fg = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(tray_menu_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if !h_fg.0.is_null() {
                hooks.push(h_fg);
            }
            for &pid in params.target_pids.iter().take(6) {
                if pid != 0 {
                    let h_obj = SetWinEventHook(
                        EVENT_OBJECT_DESTROY,
                        EVENT_OBJECT_HIDE,
                        None,
                        Some(tray_menu_win_event_proc),
                        pid,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    );
                    if !h_obj.0.is_null() {
                        hooks.push(h_obj);
                    }
                }
            }
            let timer_id = SetTimer(HWND::default(), 0, WATCH_TICK_MS, None);
            let _guard = WinEventHooksGuard { hooks, timer_id };

            let mut popup_ever_appeared = false;
            let mut closed_since_ms: Option<u64> = None;
            let mut last_popup_rects: Vec<PixelRect> = Vec::new();
            let mut final_outcome: Option<MenuEndOutcome> = None;

            let mut evaluate = || -> Option<MenuEndOutcome> {
                if SESSION_GEN.load(Ordering::Acquire) != params.gen {
                    return None;
                }
                let now = win_shell::monotonic_tick_ms();
                let elapsed = now.saturating_sub(params.t_dispatch);

                let visible_popups =
                    tray_spy::enumerate_visible_tray_popups_for_pids(&params.target_pids);
                let mut current_new_rects: Vec<PixelRect> = Vec::new();
                let mut saw_non_topmost_new_popup = false;
                for p in &visible_popups {
                    let is_new = if p.is_menu_class {
                        !params.baseline.existing_menus.contains(&p.hwnd)
                    } else {
                        !params.baseline.existing_target_windows.contains(&p.hwnd)
                    };
                    if is_new {
                        if !p.is_topmost {
                            saw_non_topmost_new_popup = true;
                        }
                        current_new_rects.push(PixelRect::new(p.left, p.top, p.right, p.bottom));
                    }
                }
                if saw_non_topmost_new_popup {
                    if let Some(cb) = on_non_topmost_opt.take() {
                        cb();
                    }
                }

                let in_menu_mode = if target_tid != 0 {
                    let mut gti = GUITHREADINFO {
                        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                        ..Default::default()
                    };
                    if GetGUIThreadInfo(target_tid, &mut gti).is_ok() {
                        let mask = GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0;
                        (gti.flags.0 & mask) != 0 || !gti.hwndMenuOwner.0.is_null()
                    } else {
                        false
                    }
                } else {
                    false
                };

                let (menu_ev_active, saw_menu_ev) = WATCHER_TLS.with(|cell| {
                    let st = cell.borrow();
                    (st.menu_popup_active, st.saw_menu_start)
                });

                let popup_visible_now =
                    !current_new_rects.is_empty() || in_menu_mode || menu_ev_active;
                if popup_visible_now || saw_menu_ev {
                    popup_ever_appeared = true;
                }
                if !current_new_rects.is_empty() {
                    last_popup_rects = current_new_rects;
                }

                let fg = GetForegroundWindow();
                let fg_raw = fg.0 as isize;
                let mut fg_pid = 0u32;
                if !fg.0.is_null() {
                    GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                }
                let fg_is_flyout = fg_raw != 0 && fg_raw == params.fly_hwnd;
                let fg_moved_to_other_app =
                    fg_pid != 0 && fg_pid != own_pid && !params.target_pids.contains(&fg_pid);

                if popup_ever_appeared {
                    if popup_visible_now {
                        closed_since_ms = None;
                        return None;
                    }
                    // Foreground moved away to another application while no popup is visible -> ended.
                    if fg_moved_to_other_app {
                        return Some(decide_tray_after_menu_end(
                            true,
                            params.fly_rect,
                            &last_popup_rects,
                            win_shell::last_global_mouse_down(),
                            params.t_dispatch,
                            fg_is_flyout,
                            true,
                        ));
                    }
                    // 120ms anti-debounce for submenu transitions / popup re-creation.
                    let since = *closed_since_ms.get_or_insert(now);
                    if now.saturating_sub(since) >= MENU_CLOSE_DEBOUNCE_MS {
                        return Some(decide_tray_after_menu_end(
                            true,
                            params.fly_rect,
                            &last_popup_rects,
                            win_shell::last_global_mouse_down(),
                            params.t_dispatch,
                            fg_is_flyout,
                            fg_moved_to_other_app,
                        ));
                    }
                    return None;
                }

                // Still waiting for popup to appear (up to 2s).
                let last_mouse = win_shell::last_global_mouse_down();
                let clicked_outside_early = elapsed >= 220
                    && last_mouse.3 > params.t_dispatch.saturating_add(80)
                    && !params.fly_rect.contains(last_mouse.0, last_mouse.1);
                let fg_left_early = elapsed >= 220 && fg_moved_to_other_app;

                if elapsed >= WAIT_POPUP_TIMEOUT_MS || clicked_outside_early || fg_left_early {
                    return Some(decide_tray_after_menu_end(
                        false,
                        params.fly_rect,
                        &last_popup_rects,
                        last_mouse,
                        params.t_dispatch,
                        fg_is_flyout,
                        fg_moved_to_other_app,
                    ));
                }
                None
            };

            // Immediate initial evaluation catches fast menus that already opened during dispatch
            // without waiting 45ms for the first WM_TIMER tick.
            if let Some(outcome) = evaluate() {
                final_outcome = Some(outcome);
            }

            let mut msg = MSG::default();
            while final_outcome.is_none() && GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                if SESSION_GEN.load(Ordering::Acquire) != params.gen {
                    break;
                }
                if msg.message == WM_TIMER || msg.message == WM_APP_TRAY_SESSION_WAKE {
                    if let Some(outcome) = evaluate() {
                        final_outcome = Some(outcome);
                        break;
                    }
                } else {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            let _ = WATCHER_THREAD_ID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire);

            if let Some(outcome) = final_outcome {
                if SESSION_GEN.load(Ordering::Acquire) == params.gen {
                    if outcome == MenuEndOutcome::KeepTrayOpen {
                        POST_KEEP_OPEN_UNTIL_MS.store(
                            win_shell::monotonic_tick_ms()
                                .saturating_add(POST_KEEP_OPEN_SHIELD_MS),
                            Ordering::Release,
                        );
                    } else {
                        POST_KEEP_OPEN_UNTIL_MS.store(0, Ordering::Release);
                    }
                    SESSION_ACTIVE.store(false, Ordering::Release);
                    tray_spy::clear_active_tray_icon_rect();
                    on_end(outcome);
                }
            }
        });
    if spawn_res.is_err() && SESSION_GEN.load(Ordering::Acquire) == expected_gen {
        SESSION_ACTIVE.store(false, Ordering::Release);
        tray_spy::clear_active_tray_icon_rect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_end_closes_when_user_clicked_menu_overlapping_flyout() {
        let fly = PixelRect::new(1500, 820, 1850, 1010);
        let popup = PixelRect::new(1520, 760, 1740, 960);
        // Click at (1600, 880) is geometrically inside BOTH flyout and popup -> it was a menu click!
        let outcome = decide_tray_after_menu_end(
            true,
            fly,
            &[popup],
            (1600, 880, 0x0201, 1500),
            1000,
            false,
            false,
        );
        assert_eq!(outcome, MenuEndOutcome::CloseTrayNoFocusRestore);
    }

    #[test]
    fn menu_end_keeps_tray_open_when_user_clicked_inside_flyout_outside_popup() {
        let fly = PixelRect::new(1500, 820, 1850, 1010);
        let popup = PixelRect::new(1520, 620, 1740, 800);
        // Click at (1800, 920) is inside flyout and outside the popup -> keep tray open!
        let outcome = decide_tray_after_menu_end(
            true,
            fly,
            &[popup],
            (1800, 920, 0x0204, 1500),
            1000,
            false,
            false,
        );
        assert_eq!(outcome, MenuEndOutcome::KeepTrayOpen);
    }

    #[test]
    fn menu_end_closes_on_escape_or_outside_click() {
        let fly = PixelRect::new(1500, 820, 1850, 1010);
        let popup = PixelRect::new(1520, 620, 1740, 800);
        // Esc: last click was BEFORE dispatch
        assert_eq!(
            decide_tray_after_menu_end(true, fly, &[popup], (1600, 900, 0x0204, 990), 1000, false, false),
            MenuEndOutcome::CloseTrayNoFocusRestore
        );
        // Click outside on desktop
        assert_eq!(
            decide_tray_after_menu_end(true, fly, &[popup], (400, 400, 0x0201, 1500), 1000, false, true),
            MenuEndOutcome::CloseTrayNoFocusRestore
        );
    }

    #[test]
    fn silent_timeout_keeps_tray_open_unless_user_left() {
        let fly = PixelRect::new(1500, 820, 1850, 1010);
        assert_eq!(
            decide_tray_after_menu_end(false, fly, &[], (1600, 900, 0x0204, 990), 1000, false, false),
            MenuEndOutcome::KeepTrayOpen
        );
        assert_eq!(
            decide_tray_after_menu_end(false, fly, &[], (200, 200, 0x0201, 1600), 1000, false, false),
            MenuEndOutcome::CloseTrayNoFocusRestore
        );
        assert_eq!(
            decide_tray_after_menu_end(false, fly, &[], (1600, 900, 0x0204, 990), 1000, false, true),
            MenuEndOutcome::CloseTrayNoFocusRestore
        );
    }
}
