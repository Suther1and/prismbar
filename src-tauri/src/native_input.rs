//! Lock-free, allocation-free low-level input routing spine for PrismBar Native Tools (`AD-3`).
//!
//! # Hook-Side Invariant (`AD-3`, Blueprint §1.5)
//! Code executed inside `WH_KEYBOARD_LL` / `WH_MOUSE_LL` (`route_mouse_from_hook`,
//! `route_key_from_hook`, `decide_mouse`, `decide_key`, `post_native_input_to_sink`)
//! MUST ONLY perform:
//! - atomic loads/stores,
//! - pure decision logic, and
//! - non-blocking `PostMessageW` to an own-process `PrismBar.ToolsMsg` sink HWND.
//!
//! NEVER call `SendMessageW`, `SetWindowPos`, Tauri IPC, `OpenProcess`, locks, or heap
//! allocation on the hook path. Mouse movement (`WM_MOUSEMOVE`) is never routed here;
//! tools poll `GetCursorPos` on their own frame tick.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};

use crate::tools_config::{
    HotkeyBinding, HOTKEY_MOD_ALT, HOTKEY_MOD_CTRL, HOTKEY_MOD_SHIFT, HOTKEY_MOD_WIN,
    HOTKEY_PACKED_ENABLED_BIT,
};

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Application message posted to `SNAP_SINK` / `SHOT_SINK` (`WM_APP + 0x240`).
pub const WM_NATIVE_INPUT: u32 = 0x8000 + 0x240;

pub const SNAP_MODE_OFF: u8 = 0;
pub const SNAP_MODE_ARMED: u8 = 1;
pub const SNAP_MODE_PREVIEW: u8 = 2;

/// Win32 message constants kept self-contained so pure decision functions work without Win32 calls.
pub const MSG_KEYDOWN: u32 = 0x0100;
pub const MSG_KEYUP: u32 = 0x0101;
pub const MSG_SYSKEYDOWN: u32 = 0x0104;
pub const MSG_SYSKEYUP: u32 = 0x0105;

pub const MSG_MOUSEMOVE: u32 = 0x0200;
pub const MSG_LBUTTONDOWN: u32 = 0x0201;
pub const MSG_LBUTTONUP: u32 = 0x0202;
pub const MSG_RBUTTONDOWN: u32 = 0x0204;
pub const MSG_RBUTTONUP: u32 = 0x0205;
pub const MSG_MBUTTONDOWN: u32 = 0x0207;
pub const MSG_MBUTTONUP: u32 = 0x0208;
pub const MSG_MOUSEWHEEL: u32 = 0x020A;

pub const VK_ESCAPE_CODE: u16 = 0x1B;
pub const VK_S_CODE: u16 = 0x53;
pub const LLKHF_INJECTED_MASK: u32 = 0x0000_0010 | 0x0000_0002;
pub const LLMHF_INJECTED_MASK: u32 = 0x0000_0001 | 0x0000_0002;

/// Bit flags packed into `NativeInputEvent.flags`.
pub const NATIVE_FLAG_CTRL: u8 = 1 << 0;
pub const NATIVE_FLAG_ALT: u8 = 1 << 1;
pub const NATIVE_FLAG_SHIFT: u8 = 1 << 2;
pub const NATIVE_FLAG_WIN: u8 = 1 << 3;
pub const NATIVE_FLAG_KEY_UP: u8 = 1 << 4;

/// Bit flags for per-tool overlay tracking (`OVERLAY_ACTIVE_MASK`).
pub const OVERLAY_BIT_SNAP: u8 = 1 << 0;
pub const OVERLAY_BIT_SHOT: u8 = 1 << 1;

/// Hook-tracked physical modifier bits (L/R tracked independently so releasing one side never drops the other).
const MOD_BIT_LCTRL: u8 = 1 << 0;
const MOD_BIT_RCTRL: u8 = 1 << 1;
const MOD_BIT_LALT: u8 = 1 << 2;
const MOD_BIT_RALT: u8 = 1 << 3;
const MOD_BIT_LSHIFT: u8 = 1 << 4;
const MOD_BIT_RSHIFT: u8 = 1 << 5;
const MOD_BIT_LWIN: u8 = 1 << 6;
const MOD_BIT_RWIN: u8 = 1 << 7;

// ======================= SHARED LOCK-FREE HOOK ATOMICS =======================

/// Window Snap hook mode: `0` = off, `1` = armed (drag of medium target), `2` = preview active.
pub static SNAP_MODE: AtomicU8 = AtomicU8::new(SNAP_MODE_OFF);

/// `true` while a Screenshots overlay freeze session is visible on screen.
pub static SHOT_SESSION: AtomicBool = AtomicBool::new(false);

/// Packed Screenshots hotkey: `vk | (mods << 16) | (enabled << 31)`. `0` = disabled.
pub static SHOT_HOTKEY: AtomicU32 = AtomicU32::new(0);

/// When `true`, Screenshots hotkey passes through if `FG_FULLSCREEN` is `true` (opt-in; defaults to `false`
/// so screenshots work inside borderless/fullscreen games like Path of Exile out of the box).
pub static SHOT_SKIP_FULLSCREEN: AtomicBool = AtomicBool::new(false);

/// Fed by `WindowCoordinator` fullscreen classifier.
pub static FG_FULLSCREEN: AtomicBool = AtomicBool::new(false);

/// Own-process `PrismBar.ToolsMsg` sink HWND for Window Snap.
pub static SNAP_SINK: AtomicIsize = AtomicIsize::new(0);

/// Own-process `PrismBar.ToolsMsg` sink HWND for Screenshots.
pub static SHOT_SINK: AtomicIsize = AtomicIsize::new(0);

/// Per-tool bitmask backing [`NATIVE_OVERLAY_SESSION_ACTIVE`] so Window Snap and Screenshots
/// never clear each other's topmost suppression flag.
static OVERLAY_ACTIVE_MASK: AtomicU8 = AtomicU8::new(0);

/// `true` while any native DirectComposition overlay session is visible; instructs
/// `WindowCoordinator` / `lib.rs` to skip taskbar/start topmost re-assertion.
pub static NATIVE_OVERLAY_SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);

/// `true` while PrismBar's `WH_KEYBOARD_LL` thread (`prismbar-ll-hooks`) is alive.
pub static HOOK_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Hook-owned physical modifier bitmask updated on every non-injected LL keyboard event BEFORE
/// any swallow verdict (fixes C1/H2: swallowed LL downs never update `GetAsyncKeyState`).
static HOOK_MODS_MASK: AtomicU8 = AtomicU8::new(0);

/// Per-session 256-VK swallowed-down bitset (`4 × 64 = 256` virtual keys, lock-free).
/// Ensures a key-UP during `SHOT_SESSION` is swallowed ONLY if its matching key-DOWN was
/// swallowed, preventing modifier hotkeys (`Win+Shift+S`, `Ctrl+Shift+S`) from sticking (H1).
static SHOT_SWALLOWED_DOWNS: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// Latches so swallowed button-downs / hotkey-downs / Esc-downs also swallow their matching up-events cleanly.
pub static LATCH_SWALLOW_RBUTTONUP: AtomicBool = AtomicBool::new(false);
pub static LATCH_SWALLOW_MBUTTONUP: AtomicBool = AtomicBool::new(false);
pub static LATCH_SWALLOW_HOTKEY_VK: AtomicU16 = AtomicU16::new(0);
pub static HOTKEY_CURRENTLY_DOWN: AtomicBool = AtomicBool::new(false);
pub static LATCH_SWALLOW_ESC_UP: AtomicBool = AtomicBool::new(false);
pub static LATCH_SWALLOW_SAVE_PRESET_UP: AtomicBool = AtomicBool::new(false);

/// Updates one tool's overlay-active bit and derives [`NATIVE_OVERLAY_SESSION_ACTIVE`].
#[inline]
pub fn set_overlay_active_bit(bit: u8, active: bool) {
    let next = if active {
        OVERLAY_ACTIVE_MASK.fetch_or(bit, Ordering::AcqRel) | bit
    } else {
        OVERLAY_ACTIVE_MASK.fetch_and(!bit, Ordering::AcqRel) & !bit
    };
    NATIVE_OVERLAY_SESSION_ACTIVE.store(next != 0, Ordering::Release);
}

/// Clears all per-tool overlay-active bits and [`NATIVE_OVERLAY_SESSION_ACTIVE`].
#[inline]
pub fn clear_all_overlay_active_bits() {
    OVERLAY_ACTIVE_MASK.store(0, Ordering::Release);
    NATIVE_OVERLAY_SESSION_ACTIVE.store(false, Ordering::Release);
}

#[inline]
pub const fn modifier_mask_for_vk(vk: u16) -> u8 {
    match vk {
        0xA2 => MOD_BIT_LCTRL,
        0xA3 => MOD_BIT_RCTRL,
        0x11 => MOD_BIT_LCTRL | MOD_BIT_RCTRL,
        0xA4 => MOD_BIT_LALT,
        0xA5 => MOD_BIT_RALT,
        0x12 => MOD_BIT_LALT | MOD_BIT_RALT,
        0xA0 => MOD_BIT_LSHIFT,
        0xA1 => MOD_BIT_RSHIFT,
        0x10 => MOD_BIT_LSHIFT | MOD_BIT_RSHIFT,
        0x5B => MOD_BIT_LWIN,
        0x5C => MOD_BIT_RWIN,
        _ => 0,
    }
}

/// Pure modifier-mask update for a single non-injected keyboard event.
#[inline]
pub const fn apply_modifier_mask_transition(mask: u8, msg: u32, vk: u16, flags: u32) -> u8 {
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return mask;
    }
    let bit = modifier_mask_for_vk(vk);
    if bit == 0 {
        return mask;
    }
    if msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN {
        mask | bit
    } else if msg == MSG_KEYUP || msg == MSG_SYSKEYUP {
        mask & !bit
    } else {
        mask
    }
}

#[inline]
pub const fn modifiers_from_physical_mask(mask: u8) -> NativeModifiers {
    NativeModifiers {
        ctrl: (mask & (MOD_BIT_LCTRL | MOD_BIT_RCTRL)) != 0,
        alt: (mask & (MOD_BIT_LALT | MOD_BIT_RALT)) != 0,
        shift: (mask & (MOD_BIT_LSHIFT | MOD_BIT_RSHIFT)) != 0,
        win: (mask & (MOD_BIT_LWIN | MOD_BIT_RWIN)) != 0,
    }
}

/// Updates `HOOK_MODS_MASK` on every physical keyboard event BEFORE any swallow verdict (`C1`/`H2`).
#[inline]
pub fn update_hook_modifier_state(msg: u32, vk: u16, flags: u32) {
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return;
    }
    let bit = modifier_mask_for_vk(vk);
    if bit == 0 {
        return;
    }
    if msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN {
        HOOK_MODS_MASK.fetch_or(bit, Ordering::AcqRel);
    } else if msg == MSG_KEYUP || msg == MSG_SYSKEYUP {
        HOOK_MODS_MASK.fetch_and(!bit, Ordering::AcqRel);
    }
}

/// Returns the current hook-tracked physical modifier state (accurate even when LL downs are swallowed).
#[inline]
pub fn current_hook_modifiers() -> NativeModifiers {
    modifiers_from_physical_mask(HOOK_MODS_MASK.load(Ordering::Acquire))
}

#[inline]
pub fn reset_hook_modifier_state() {
    HOOK_MODS_MASK.store(0, Ordering::Release);
}

/// Pure 256-VK swallowed-down bitset used by both medium and helper key decision tables (`H1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SwallowedVkSet {
    pub words: [u64; 4],
}

impl SwallowedVkSet {
    #[inline]
    pub const fn new() -> Self {
        Self { words: [0; 4] }
    }

    #[inline]
    pub fn mark_down(&mut self, vk: u16) {
        if vk < 256 {
            let word = (vk >> 6) as usize;
            let bit = 1u64 << (vk & 63);
            self.words[word] |= bit;
        }
    }

    #[inline]
    pub fn take_if_down(&mut self, vk: u16) -> bool {
        if vk >= 256 {
            return false;
        }
        let word = (vk >> 6) as usize;
        let bit = 1u64 << (vk & 63);
        let was = (self.words[word] & bit) != 0;
        self.words[word] &= !bit;
        was
    }

    #[inline]
    pub fn clear(&mut self) {
        self.words = [0; 4];
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        (self.words[0] | self.words[1] | self.words[2] | self.words[3]) == 0
    }
}

#[inline]
pub fn load_shot_swallowed_downs() -> SwallowedVkSet {
    SwallowedVkSet {
        words: [
            SHOT_SWALLOWED_DOWNS[0].load(Ordering::Acquire),
            SHOT_SWALLOWED_DOWNS[1].load(Ordering::Acquire),
            SHOT_SWALLOWED_DOWNS[2].load(Ordering::Acquire),
            SHOT_SWALLOWED_DOWNS[3].load(Ordering::Acquire),
        ],
    }
}

#[inline]
pub fn mark_shot_swallowed_down(vk: u16) {
    if vk < 256 {
        let word = (vk >> 6) as usize;
        let bit = 1u64 << (vk & 63);
        SHOT_SWALLOWED_DOWNS[word].fetch_or(bit, Ordering::AcqRel);
    }
}

#[inline]
pub fn take_shot_swallowed_down(vk: u16) -> bool {
    if vk >= 256 {
        return false;
    }
    let word = (vk >> 6) as usize;
    let bit = 1u64 << (vk & 63);
    (SHOT_SWALLOWED_DOWNS[word].fetch_and(!bit, Ordering::AcqRel) & bit) != 0
}

#[inline]
pub fn clear_shot_swallowed_downs() {
    for w in &SHOT_SWALLOWED_DOWNS {
        w.store(0, Ordering::Release);
    }
}

#[inline]
pub fn has_any_shot_swallowed_downs() -> bool {
    (SHOT_SWALLOWED_DOWNS[0].load(Ordering::Relaxed)
        | SHOT_SWALLOWED_DOWNS[1].load(Ordering::Relaxed)
        | SHOT_SWALLOWED_DOWNS[2].load(Ordering::Relaxed)
        | SHOT_SWALLOWED_DOWNS[3].load(Ordering::Relaxed))
        != 0
}

/// Updates `SHOT_SESSION` + `OVERLAY_BIT_SHOT` and resets `HOOK_MODS_MASK` on EVERY transition
/// (`HIGH-1`: modifier tracking is strictly scoped to active `SHOT_SESSION` so Secure Desktop /
/// `Win+L` / `Ctrl+Alt+Del` / UAC can never leave stuck modifier bits outside a session).
/// Also resets `SHOT_SWALLOWED_DOWNS` on session start (`H1`).
#[inline]
pub fn set_shot_session_active(active: bool) {
    reset_hook_modifier_state();
    if active {
        clear_shot_swallowed_downs();
    }
    SHOT_SESSION.store(active, Ordering::Release);
    set_overlay_active_bit(OVERLAY_BIT_SHOT, active);
}

// ======================= TYPES =======================

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NativeInputKind {
    SnapRightDown = 1,
    SnapMiddleDown = 2,
    SnapWheel = 3,
    SnapLeftUp = 4,
    SnapEsc = 5,
    ShotHotkey = 6,
    ShotKey = 7,
    ShotWheel = 8,
    SnapSavePreset = 9,
}

impl NativeInputKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::SnapRightDown),
            2 => Some(Self::SnapMiddleDown),
            3 => Some(Self::SnapWheel),
            4 => Some(Self::SnapLeftUp),
            5 => Some(Self::SnapEsc),
            6 => Some(Self::ShotHotkey),
            7 => Some(Self::ShotKey),
            8 => Some(Self::ShotWheel),
            9 => Some(Self::SnapSavePreset),
            _ => None,
        }
    }

    pub const fn is_snap(self) -> bool {
        matches!(
            self,
            Self::SnapRightDown
                | Self::SnapMiddleDown
                | Self::SnapWheel
                | Self::SnapLeftUp
                | Self::SnapEsc
                | Self::SnapSavePreset
        )
    }

    pub const fn is_shot(self) -> bool {
        matches!(self, Self::ShotHotkey | Self::ShotKey | Self::ShotWheel)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookVerdict {
    Pass,
    Swallow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NativeModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl NativeModifiers {
    pub const fn to_flags_bits(self) -> u8 {
        let mut bits = 0u8;
        if self.ctrl {
            bits |= NATIVE_FLAG_CTRL;
        }
        if self.alt {
            bits |= NATIVE_FLAG_ALT;
        }
        if self.shift {
            bits |= NATIVE_FLAG_SHIFT;
        }
        if self.win {
            bits |= NATIVE_FLAG_WIN;
        }
        bits
    }

    pub const fn from_flags_bits(bits: u8) -> Self {
        Self {
            ctrl: (bits & NATIVE_FLAG_CTRL) != 0,
            alt: (bits & NATIVE_FLAG_ALT) != 0,
            shift: (bits & NATIVE_FLAG_SHIFT) != 0,
            win: (bits & NATIVE_FLAG_WIN) != 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeInputEvent {
    pub kind: NativeInputKind,
    pub vk: u16,
    pub flags: u8,
    pub x: i32,
    pub y: i32,
    pub delta: i32,
}

impl NativeInputEvent {
    pub const fn shot_hotkey() -> Self {
        Self {
            kind: NativeInputKind::ShotHotkey,
            vk: 0,
            flags: 0,
            x: 0,
            y: 0,
            delta: 0,
        }
    }

    pub const fn is_key_up(self) -> bool {
        (self.flags & NATIVE_FLAG_KEY_UP) != 0
    }

    pub const fn modifiers(self) -> NativeModifiers {
        NativeModifiers::from_flags_bits(self.flags)
    }

    /// Zero-allocation packing into Win32 `WPARAM`:
    /// - bits `0..8`: `kind as u8`
    /// - bits `8..16`: `flags`
    /// - bits `16..32`: `vk` (for key events) or `delta as i16 as u16` (for wheel events)
    pub const fn pack_wparam(self) -> usize {
        let hi16: u16 = match self.kind {
            NativeInputKind::SnapWheel | NativeInputKind::ShotWheel => (self.delta as i16) as u16,
            _ => self.vk,
        };
        (self.kind as u8 as usize) | ((self.flags as usize) << 8) | ((hi16 as usize) << 16)
    }

    /// Zero-allocation packing of `(x, y)` into Win32 `LPARAM`.
    /// On 64-bit Windows, stores full `i32` coordinates losslessly; on 32-bit, clamps to `i16`.
    pub const fn pack_lparam(self) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            let lo = (self.x as u32) as u64;
            let hi = (self.y as u32) as u64;
            (lo | (hi << 32)) as isize
        }
        #[cfg(not(target_pointer_width = "64"))]
        {
            let x16 = if self.x < i16::MIN as i32 {
                i16::MIN
            } else if self.x > i16::MAX as i32 {
                i16::MAX
            } else {
                self.x as i16
            };
            let y16 = if self.y < i16::MIN as i32 {
                i16::MIN
            } else if self.y > i16::MAX as i32 {
                i16::MAX
            } else {
                self.y as i16
            };
            ((x16 as u16 as u32) | ((y16 as u16 as u32) << 16)) as isize
        }
    }

    /// Reconstructs a `NativeInputEvent` from a received `WM_NATIVE_INPUT` `(wparam, lparam)`.
    pub const fn unpack_message(wparam: usize, lparam: isize) -> Option<Self> {
        let Some(kind) = NativeInputKind::from_u8((wparam & 0xFF) as u8) else {
            return None;
        };
        let flags = ((wparam >> 8) & 0xFF) as u8;
        let hi16 = ((wparam >> 16) & 0xFFFF) as u16;
        let (vk, delta) = match kind {
            NativeInputKind::SnapWheel | NativeInputKind::ShotWheel => (0, (hi16 as i16) as i32),
            _ => (hi16, 0),
        };
        #[cfg(target_pointer_width = "64")]
        let (x, y) = {
            let raw = lparam as u64;
            ((raw & 0xFFFF_FFFF) as u32 as i32, (raw >> 32) as u32 as i32)
        };
        #[cfg(not(target_pointer_width = "64"))]
        let (x, y) = {
            let raw = lparam as u32;
            (
                (raw & 0xFFFF) as u16 as i16 as i32,
                ((raw >> 16) & 0xFFFF) as u16 as i16 as i32,
            )
        };
        Some(Self {
            kind,
            vk,
            flags,
            x,
            y,
            delta,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseModeState {
    pub snap_mode: u8,
    pub shot_session: bool,
    pub swallow_rbutton_up: bool,
    pub swallow_mbutton_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModeState {
    pub snap_mode: u8,
    pub shot_session: bool,
    pub shot_hotkey: u32,
    pub shot_skip_fullscreen: bool,
    pub fg_fullscreen: bool,
    pub alttab_active: bool,
    pub fg_elevated: bool,
    pub swallowed_hotkey_vk: u16,
    pub hotkey_held: bool,
    pub swallowed_esc_up: bool,
    pub swallowed_save_preset_up: bool,
    pub shot_swallowed_downs: SwallowedVkSet,
}

// ======================= PURE DECISION FUNCTIONS (ZERO WIN32 CALLS) =======================

/// Pure, allocation-free mouse routing decision for `WH_MOUSE_LL`.
/// Updates latch booleans in `s` so matched button-up events are swallowed cleanly.
pub fn decide_mouse(
    s: &mut MouseModeState,
    msg: u32,
    x: i32,
    y: i32,
    wheel: i16,
    injected: bool,
) -> (HookVerdict, Option<NativeInputEvent>) {
    if injected || msg == MSG_MOUSEMOVE {
        return (HookVerdict::Pass, None);
    }

    // Always honor latched up-event swallows even if the tool just disarmed.
    if msg == MSG_RBUTTONUP && s.swallow_rbutton_up {
        s.swallow_rbutton_up = false;
        return (HookVerdict::Swallow, None);
    }
    if msg == MSG_MBUTTONUP && s.swallow_mbutton_up {
        s.swallow_mbutton_up = false;
        return (HookVerdict::Swallow, None);
    }

    if s.shot_session {
        if msg == MSG_MOUSEWHEEL {
            return (
                HookVerdict::Swallow,
                Some(NativeInputEvent {
                    kind: NativeInputKind::ShotWheel,
                    vk: 0,
                    flags: 0,
                    x,
                    y,
                    delta: wheel as i32,
                }),
            );
        }
        return (HookVerdict::Pass, None);
    }

    if s.snap_mode == SNAP_MODE_ARMED || s.snap_mode == SNAP_MODE_PREVIEW {
        match msg {
            MSG_RBUTTONDOWN => {
                s.swallow_rbutton_up = true;
                return (
                    HookVerdict::Swallow,
                    Some(NativeInputEvent {
                        kind: NativeInputKind::SnapRightDown,
                        vk: 0,
                        flags: 0,
                        x,
                        y,
                        delta: 0,
                    }),
                );
            }
            MSG_LBUTTONUP => {
                return (
                    HookVerdict::Pass,
                    Some(NativeInputEvent {
                        kind: NativeInputKind::SnapLeftUp,
                        vk: 0,
                        flags: 0,
                        x,
                        y,
                        delta: 0,
                    }),
                );
            }
            MSG_MBUTTONDOWN if s.snap_mode == SNAP_MODE_PREVIEW => {
                s.swallow_mbutton_up = true;
                return (
                    HookVerdict::Swallow,
                    Some(NativeInputEvent {
                        kind: NativeInputKind::SnapMiddleDown,
                        vk: 0,
                        flags: 0,
                        x,
                        y,
                        delta: 0,
                    }),
                );
            }
            MSG_MOUSEWHEEL if s.snap_mode == SNAP_MODE_PREVIEW => {
                return (
                    HookVerdict::Swallow,
                    Some(NativeInputEvent {
                        kind: NativeInputKind::SnapWheel,
                        vk: 0,
                        flags: 0,
                        x,
                        y,
                        delta: wheel as i32,
                    }),
                );
            }
            _ => {}
        }
    }

    (HookVerdict::Pass, None)
}

/// Pure, allocation-free keyboard routing decision for `WH_KEYBOARD_LL`.
///
/// Exact precedence:
/// 1. `Ctrl+Alt+Shift+Esc` ALWAYS `Pass` (emergency native taskbar recovery).
/// 2. Matched swallowed hotkey key-up -> `Swallow` + clear latch.
/// 3. Elevated foreground (`fg_elevated == true`) -> `Pass` (Helper hook owns it; no double-consume).
/// 4. `shot_session` active -> `Swallow` + post `ShotKey`.
/// 5. `snap_mode == SNAP_MODE_PREVIEW` + `VK_ESCAPE` -> `Swallow` + post `SnapEsc` (on down).
/// 6. `shot_hotkey` match (enabled, exact mods, non-repeat, `!alttab_active`,
///    respects `shot_skip_fullscreen && fg_fullscreen`) -> `Swallow` + post `ShotHotkey`.
/// 7. Everything else -> `Pass`.
pub fn decide_key(
    s: &mut KeyModeState,
    msg: u32,
    vk: u16,
    flags: u32,
    mods: NativeModifiers,
) -> (HookVerdict, Option<NativeInputEvent>) {
    let fg_fs = s.fg_fullscreen;
    decide_key_with_fullscreen_probe(s, msg, vk, flags, mods, || fg_fs)
}

/// Pure, allocation-free keyboard routing decision with lazy fullscreen probing so the LL hook
/// only queries `GetForegroundWindow()` fullscreen state when the exact configured screenshot
/// hotkey matches with `shot_skip_fullscreen == true` (zero syscalls on ordinary typing).
pub fn decide_key_with_fullscreen_probe<FFs>(
    s: &mut KeyModeState,
    msg: u32,
    vk: u16,
    flags: u32,
    mods: NativeModifiers,
    probe_fg_fullscreen: FFs,
) -> (HookVerdict, Option<NativeInputEvent>)
where
    FFs: FnOnce() -> bool,
{
    let is_down = msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN;
    let is_up = msg == MSG_KEYUP || msg == MSG_SYSKEYUP;
    if !is_down && !is_up {
        return (HookVerdict::Pass, None);
    }
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return (HookVerdict::Pass, None);
    }

    // (1) Emergency recovery combo ALWAYS passes through untouched.
    if vk == VK_ESCAPE_CODE && mods.ctrl && mods.alt && mods.shift {
        return (HookVerdict::Pass, None);
    }

    // Matched up-event for a previously swallowed hotkey down.
    if is_up && s.swallowed_hotkey_vk != 0 && vk == s.swallowed_hotkey_vk {
        s.swallowed_hotkey_vk = 0;
        s.hotkey_held = false;
        let _ = s.shot_swallowed_downs.take_if_down(vk);
        return (HookVerdict::Swallow, None);
    }

    // Matched up-event for a previously swallowed Snap preview Esc down.
    if is_up && s.swallowed_esc_up && vk == VK_ESCAPE_CODE {
        s.swallowed_esc_up = false;
        return (HookVerdict::Swallow, None);
    }

    // Matched up-event for a previously swallowed Snap preview S (save preset) down.
    if is_up && s.swallowed_save_preset_up && vk == VK_S_CODE {
        s.swallowed_save_preset_up = false;
        return (HookVerdict::Swallow, None);
    }

    // Yield to Elevated Helper when foreground window is High-IL to avoid double handling.
    if s.fg_elevated {
        return (HookVerdict::Pass, None);
    }

    // (2) Active screenshot overlay session captures all keys non-activatingly.
    // On key-UP: swallow ONLY if this VK's key-DOWN was swallowed during the session (`H1`),
    // otherwise Pass to OS (while still posting ShotKey so overlay updates held modifiers).
    if s.shot_session {
        let ev_flags = mods.to_flags_bits() | if is_up { NATIVE_FLAG_KEY_UP } else { 0 };
        let verdict = if is_down {
            s.shot_swallowed_downs.mark_down(vk);
            HookVerdict::Swallow
        } else if s.shot_swallowed_downs.take_if_down(vk) {
            HookVerdict::Swallow
        } else {
            HookVerdict::Pass
        };
        return (
            verdict,
            Some(NativeInputEvent {
                kind: NativeInputKind::ShotKey,
                vk,
                flags: ev_flags,
                x: 0,
                y: 0,
                delta: 0,
            }),
        );
    }

    // Finish swallowing unmatched key-UPs for keys held down when a screenshot session ended.
    if is_up && s.shot_swallowed_downs.take_if_down(vk) {
        return (HookVerdict::Swallow, None);
    }

    // (3) Window Snap preview dismissal on Esc.
    if s.snap_mode == SNAP_MODE_PREVIEW && vk == VK_ESCAPE_CODE {
        if is_down {
            s.swallowed_esc_up = true;
            return (
                HookVerdict::Swallow,
                Some(NativeInputEvent {
                    kind: NativeInputKind::SnapEsc,
                    vk,
                    flags: mods.to_flags_bits(),
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            );
        }
        s.swallowed_esc_up = false;
        return (HookVerdict::Swallow, None);
    }

    // (3b) Window Snap preview save preset on bare S (non-repeat down, no ctrl/alt/win).
    if s.snap_mode == SNAP_MODE_PREVIEW
        && vk == VK_S_CODE
        && !mods.ctrl
        && !mods.alt
        && !mods.win
    {
        if is_down {
            if s.swallowed_save_preset_up {
                return (HookVerdict::Swallow, None);
            }
            s.swallowed_save_preset_up = true;
            return (
                HookVerdict::Swallow,
                Some(NativeInputEvent {
                    kind: NativeInputKind::SnapSavePreset,
                    vk,
                    flags: mods.to_flags_bits(),
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            );
        }
    }

    // (4) Screenshots global hotkey (non-repeat, exact modifiers, not during Alt+Tab, respects FS).
    if let Some(hk) = HotkeyBinding::from_packed_u32(s.shot_hotkey) {
        if vk == hk.vk {
            if is_up && s.hotkey_held {
                s.hotkey_held = false;
                return (HookVerdict::Pass, None);
            }
            if is_down
                && !s.alttab_active
                && mods.ctrl == hk.ctrl
                && mods.alt == hk.alt
                && mods.shift == hk.shift
                && mods.win == hk.win
            {
                if s.hotkey_held {
                    return (HookVerdict::Swallow, None);
                }
                if s.shot_skip_fullscreen && probe_fg_fullscreen() {
                    return (HookVerdict::Pass, None);
                }
                s.hotkey_held = true;
                s.swallowed_hotkey_vk = vk;
                return (
                    HookVerdict::Swallow,
                    Some(NativeInputEvent {
                        kind: NativeInputKind::ShotHotkey,
                        vk,
                        flags: mods.to_flags_bits(),
                        x: 0,
                        y: 0,
                        delta: 0,
                    }),
                );
            }
        }
    }

    (HookVerdict::Pass, None)
}

// ======================= HOOK-SAFE FAST PATHS & SINK POSTING =======================

/// Ultra-fast single-check gate for `ll_mouse_proc`. Returns `false` when both tools are OFF.
#[inline]
pub fn any_mouse_mode() -> bool {
    SNAP_MODE.load(Ordering::Relaxed) != SNAP_MODE_OFF
        || SHOT_SESSION.load(Ordering::Relaxed)
        || LATCH_SWALLOW_RBUTTONUP.load(Ordering::Relaxed)
        || LATCH_SWALLOW_MBUTTONUP.load(Ordering::Relaxed)
}

/// Ultra-fast check gate for `ll_keyboard_proc`. Returns `false` when both tools are OFF.
#[inline]
pub fn any_key_mode() -> bool {
    SHOT_SESSION.load(Ordering::Relaxed)
        || SNAP_MODE.load(Ordering::Relaxed) == SNAP_MODE_PREVIEW
        || (SHOT_HOTKEY.load(Ordering::Relaxed) & HOTKEY_PACKED_ENABLED_BIT) != 0
        || LATCH_SWALLOW_HOTKEY_VK.load(Ordering::Relaxed) != 0
        || LATCH_SWALLOW_ESC_UP.load(Ordering::Relaxed)
        || LATCH_SWALLOW_SAVE_PRESET_UP.load(Ordering::Relaxed)
        || has_any_shot_swallowed_downs()
}

/// Non-blocking `PostMessageW` delivery of a `NativeInputEvent` to a tool's `ToolsMsg` sink HWND.
/// Safe to call from `WH_KEYBOARD_LL`, `WH_MOUSE_LL`, and `HelperRelayAction` handlers.
pub fn post_native_input_to_sink(sink_hwnd: isize, evt: NativeInputEvent) -> bool {
    if sink_hwnd == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        PostMessageW(
            HWND(sink_hwnd as *mut _),
            WM_NATIVE_INPUT,
            WPARAM(evt.pack_wparam()),
            LPARAM(evt.pack_lparam()),
        )
        .is_ok()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = evt;
        false
    }
}

/// Routes a `NativeInputEvent` to `SNAP_SINK` or `SHOT_SINK` based on `evt.kind`.
pub fn dispatch_native_input_event(evt: NativeInputEvent) -> bool {
    let sink = if evt.kind.is_snap() {
        SNAP_SINK.load(Ordering::Acquire)
    } else {
        SHOT_SINK.load(Ordering::Acquire)
    };
    post_native_input_to_sink(sink, evt)
}

/// Hook-safe entry point called from `win_shell::ll_mouse_proc`.
/// Returns `HookVerdict::Swallow` when the hook must return `LRESULT(1)`.
pub fn route_mouse_from_hook(
    msg: u32,
    x: i32,
    y: i32,
    wheel: i16,
    injected: bool,
) -> HookVerdict {
    if msg == MSG_MOUSEMOVE || injected {
        return HookVerdict::Pass;
    }
    let mut state = MouseModeState {
        snap_mode: SNAP_MODE.load(Ordering::Acquire),
        shot_session: SHOT_SESSION.load(Ordering::Acquire),
        swallow_rbutton_up: LATCH_SWALLOW_RBUTTONUP.load(Ordering::Acquire),
        swallow_mbutton_up: LATCH_SWALLOW_MBUTTONUP.load(Ordering::Acquire),
    };
    let prev_r = state.swallow_rbutton_up;
    let prev_m = state.swallow_mbutton_up;

    let (verdict, maybe_evt) = decide_mouse(&mut state, msg, x, y, wheel, injected);

    if state.swallow_rbutton_up != prev_r {
        LATCH_SWALLOW_RBUTTONUP.store(state.swallow_rbutton_up, Ordering::Release);
    }
    if state.swallow_mbutton_up != prev_m {
        LATCH_SWALLOW_MBUTTONUP.store(state.swallow_mbutton_up, Ordering::Release);
    }
    if let Some(evt) = maybe_evt {
        let _ = dispatch_native_input_event(evt);
        // Hook-safe self-heal: once physical LBUTTONUP is relayed, disarm medium SNAP_MODE immediately.
        if evt.kind == NativeInputKind::SnapLeftUp {
            SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
        }
    }
    verdict
}

/// Hook-safe entry point called from `win_shell::ll_keyboard_proc`.
/// `query_mods` is only invoked when the incoming `vk` can actually match a session, preview Esc,
/// emergency combo, or configured hotkey — zero `GetAsyncKeyState` calls on ordinary typing.
pub fn route_key_from_hook<FMods>(
    msg: u32,
    vk: u16,
    flags: u32,
    fg_elevated: bool,
    alttab_active: bool,
    query_mods: FMods,
) -> HookVerdict
where
    FMods: FnOnce() -> NativeModifiers,
{
    route_key_from_hook_with_fullscreen_probe(
        msg,
        vk,
        flags,
        fg_elevated,
        alttab_active,
        query_mods,
        || FG_FULLSCREEN.load(Ordering::Acquire),
    )
}

/// Hook-safe entry point called from `win_shell::ll_keyboard_proc` with lazy zero-alloc
/// `GetForegroundWindow()` fullscreen probing (eliminating both background-monitor Z-order
/// pollution and 650ms Alt-Tab polling lag).
pub fn route_key_from_hook_with_fullscreen_probe<FMods, FFs>(
    msg: u32,
    vk: u16,
    flags: u32,
    fg_elevated: bool,
    alttab_active: bool,
    query_mods: FMods,
    probe_fg_fullscreen: FFs,
) -> HookVerdict
where
    FMods: FnOnce() -> NativeModifiers,
    FFs: FnOnce() -> bool,
{
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return HookVerdict::Pass;
    }

    let shot_session = SHOT_SESSION.load(Ordering::Acquire);
    // HIGH-1: Track swallowed physical modifiers ONLY while `SHOT_SESSION == true` so
    // missed key-UPs on Secure Desktop (`Win+L`, `Ctrl+Alt+Del`, UAC) never pollute global routing.
    if shot_session {
        update_hook_modifier_state(msg, vk, flags);
    }

    let snap_mode = SNAP_MODE.load(Ordering::Acquire);
    let shot_hotkey = SHOT_HOTKEY.load(Ordering::Acquire);
    let latched_vk = LATCH_SWALLOW_HOTKEY_VK.load(Ordering::Acquire);
    let latched_esc_up = LATCH_SWALLOW_ESC_UP.load(Ordering::Acquire);
    let latched_save_preset_up = LATCH_SWALLOW_SAVE_PRESET_UP.load(Ordering::Acquire);
    let has_swallowed = has_any_shot_swallowed_downs();

    let hk_vk = if (shot_hotkey & HOTKEY_PACKED_ENABLED_BIT) != 0 {
        (shot_hotkey & 0xFFFF) as u16
    } else {
        0
    };

    // Fast bailout for unrelated keys during normal typing when no overlay session is open.
    let relevant = shot_session
        || (snap_mode == SNAP_MODE_PREVIEW && (vk == VK_ESCAPE_CODE || vk == VK_S_CODE))
        || (latched_esc_up && vk == VK_ESCAPE_CODE)
        || (latched_save_preset_up && vk == VK_S_CODE)
        || (hk_vk != 0 && vk == hk_vk)
        || (latched_vk != 0 && vk == latched_vk)
        || (has_swallowed && (msg == MSG_KEYUP || msg == MSG_SYSKEYUP));
    if !relevant {
        return HookVerdict::Pass;
    }

    // Outside `SHOT_SESSION`, OS `query_mods()` is authoritative (auto-recovers after Secure Desktop).
    // During `SHOT_SESSION`, merge OS `query_mods()` (pre-held modifiers) with `current_hook_modifiers()`
    // (newly swallowed modifiers whose DOWN never reached `win32k`).
    let q = query_mods();
    let mods = if shot_session {
        let hook_mods = current_hook_modifiers();
        NativeModifiers {
            ctrl: q.ctrl || hook_mods.ctrl,
            alt: q.alt || hook_mods.alt,
            shift: q.shift || hook_mods.shift,
            win: q.win || hook_mods.win,
        }
    } else {
        q
    };

    let mut state = KeyModeState {
        snap_mode,
        shot_session,
        shot_hotkey,
        shot_skip_fullscreen: SHOT_SKIP_FULLSCREEN.load(Ordering::Acquire),
        fg_fullscreen: FG_FULLSCREEN.load(Ordering::Acquire),
        alttab_active,
        fg_elevated,
        swallowed_hotkey_vk: latched_vk,
        hotkey_held: HOTKEY_CURRENTLY_DOWN.load(Ordering::Acquire),
        swallowed_esc_up: latched_esc_up,
        swallowed_save_preset_up: latched_save_preset_up,
        shot_swallowed_downs: load_shot_swallowed_downs(),
    };
    let prev_latched = state.swallowed_hotkey_vk;
    let prev_held = state.hotkey_held;
    let prev_esc_up = state.swallowed_esc_up;
    let prev_save_preset_up = state.swallowed_save_preset_up;
    let prev_swallowed = state.shot_swallowed_downs;

    let (mut verdict, maybe_evt) =
        decide_key_with_fullscreen_probe(&mut state, msg, vk, flags, mods, probe_fg_fullscreen);

    if let Some(evt) = maybe_evt {
        let posted = dispatch_native_input_event(evt);
        // C1(c): if the Screenshots sink HWND is dead/missing, NEVER trap the keyboard!
        if !posted && matches!(evt.kind, NativeInputKind::ShotKey | NativeInputKind::ShotHotkey) {
            SHOT_SESSION.store(false, Ordering::Release);
            set_overlay_active_bit(OVERLAY_BIT_SHOT, false);
            reset_hook_modifier_state();
            clear_shot_swallowed_downs();
            LATCH_SWALLOW_HOTKEY_VK.store(0, Ordering::Release);
            HOTKEY_CURRENTLY_DOWN.store(false, Ordering::Release);
            verdict = HookVerdict::Pass;
            return verdict;
        }
    }

    if state.swallowed_hotkey_vk != prev_latched {
        LATCH_SWALLOW_HOTKEY_VK.store(state.swallowed_hotkey_vk, Ordering::Release);
    }
    if state.hotkey_held != prev_held {
        HOTKEY_CURRENTLY_DOWN.store(state.hotkey_held, Ordering::Release);
    }
    if state.swallowed_esc_up != prev_esc_up {
        LATCH_SWALLOW_ESC_UP.store(state.swallowed_esc_up, Ordering::Release);
    }
    if state.swallowed_save_preset_up != prev_save_preset_up {
        LATCH_SWALLOW_SAVE_PRESET_UP.store(state.swallowed_save_preset_up, Ordering::Release);
    }
    if state.shot_swallowed_downs != prev_swallowed {
        for (i, &w) in state.shot_swallowed_downs.words.iter().enumerate() {
            if w != prev_swallowed.words[i] {
                SHOT_SWALLOWED_DOWNS[i].store(w, Ordering::Release);
            }
        }
    }
    verdict
}

/// Immediately clears all active overlay/session modes and latches (used on `EmergencyRestore`
/// and tool disable/shutdown).
pub fn clear_active_sessions_and_latches() {
    SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
    SHOT_SESSION.store(false, Ordering::Release);
    clear_all_overlay_active_bits();
    reset_hook_modifier_state();
    clear_shot_swallowed_downs();
    LATCH_SWALLOW_RBUTTONUP.store(false, Ordering::Release);
    LATCH_SWALLOW_MBUTTONUP.store(false, Ordering::Release);
    LATCH_SWALLOW_HOTKEY_VK.store(0, Ordering::Release);
    HOTKEY_CURRENTLY_DOWN.store(false, Ordering::Release);
    LATCH_SWALLOW_ESC_UP.store(false, Ordering::Release);
    LATCH_SWALLOW_SAVE_PRESET_UP.store(false, Ordering::Release);
}

/// Convenience helper for converting `HotkeyBinding` modifier flags into `NativeModifiers`.
pub fn packed_hotkey_matches_mods(packed: u32, mods: NativeModifiers) -> bool {
    if (packed & HOTKEY_PACKED_ENABLED_BIT) == 0 {
        return false;
    }
    let m = (packed >> 16) & 0x0F;
    mods.ctrl == ((m & HOTKEY_MOD_CTRL) != 0)
        && mods.alt == ((m & HOTKEY_MOD_ALT) != 0)
        && mods.shift == ((m & HOTKEY_MOD_SHIFT) != 0)
        && mods.win == ((m & HOTKEY_MOD_WIN) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VK_HOME: u16 = 0x24;
    const VK_S: u16 = 0x53;

    #[test]
    fn event_wparam_lparam_round_trip_is_lossless() {
        let samples = [
            NativeInputEvent {
                kind: NativeInputKind::SnapRightDown,
                vk: 0,
                flags: 0,
                x: -1920,
                y: 1080,
                delta: 0,
            },
            NativeInputEvent {
                kind: NativeInputKind::SnapWheel,
                vk: 0,
                flags: 0,
                x: 2560,
                y: -400,
                delta: -120,
            },
            NativeInputEvent {
                kind: NativeInputKind::ShotWheel,
                vk: 0,
                flags: 0,
                x: 500,
                y: 600,
                delta: 240,
            },
            NativeInputEvent {
                kind: NativeInputKind::ShotKey,
                vk: VK_ESCAPE_CODE,
                flags: NATIVE_FLAG_CTRL | NATIVE_FLAG_SHIFT | NATIVE_FLAG_KEY_UP,
                x: 0,
                y: 0,
                delta: 0,
            },
        ];

        for evt in samples {
            let w = evt.pack_wparam();
            let l = evt.pack_lparam();
            let decoded = NativeInputEvent::unpack_message(w, l).expect("valid decode");
            assert_eq!(decoded, evt);
        }
        assert_eq!(NativeInputEvent::unpack_message(0, 0), None);
    }

    #[test]
    fn mouse_off_mode_passes_everything() {
        let mut s = MouseModeState::default();
        for msg in [
            MSG_MOUSEMOVE,
            MSG_LBUTTONDOWN,
            MSG_LBUTTONUP,
            MSG_RBUTTONDOWN,
            MSG_RBUTTONUP,
            MSG_MBUTTONDOWN,
            MSG_MBUTTONUP,
            MSG_MOUSEWHEEL,
        ] {
            let (v, ev) = decide_mouse(&mut s, msg, 100, 200, 120, false);
            assert_eq!(v, HookVerdict::Pass);
            assert_eq!(ev, None);
        }
    }

    #[test]
    fn mouse_snap_armed_and_preview_matrix_with_matched_up_swallow() {
        // Armed: RMB down swallowed + posts SnapRightDown + latches RBUTTONUP
        let mut s = MouseModeState {
            snap_mode: SNAP_MODE_ARMED,
            ..Default::default()
        };
        assert_eq!(
            decide_mouse(&mut s, MSG_MOUSEMOVE, 10, 20, 0, false),
            (HookVerdict::Pass, None)
        );
        // Wheel & MMB ignored in Armed (only active in Preview)
        assert_eq!(
            decide_mouse(&mut s, MSG_MOUSEWHEEL, 10, 20, 120, false),
            (HookVerdict::Pass, None)
        );
        assert_eq!(
            decide_mouse(&mut s, MSG_MBUTTONDOWN, 10, 20, 0, false),
            (HookVerdict::Pass, None)
        );

        let (v, ev) = decide_mouse(&mut s, MSG_RBUTTONDOWN, 120, 240, 0, false);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapRightDown));
        assert!(s.swallow_rbutton_up);

        // Even if snap_mode drops to OFF before RBUTTONUP arrives, matched RBUTTONUP is still swallowed!
        s.snap_mode = SNAP_MODE_OFF;
        assert_eq!(
            decide_mouse(&mut s, MSG_RBUTTONUP, 120, 240, 0, false),
            (HookVerdict::Swallow, None)
        );
        assert!(!s.swallow_rbutton_up);
        // Subsequent unlatched RBUTTONUP passes through
        assert_eq!(
            decide_mouse(&mut s, MSG_RBUTTONUP, 120, 240, 0, false),
            (HookVerdict::Pass, None)
        );

        // Preview mode: MMB down/up swallowed, Wheel swallowed, LBUTTONUP passed + posted
        s.snap_mode = SNAP_MODE_PREVIEW;
        let (v, ev) = decide_mouse(&mut s, MSG_MBUTTONDOWN, 50, 60, 0, false);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapMiddleDown));
        assert!(s.swallow_mbutton_up);
        assert_eq!(
            decide_mouse(&mut s, MSG_MBUTTONUP, 50, 60, 0, false),
            (HookVerdict::Swallow, None)
        );
        assert!(!s.swallow_mbutton_up);

        let (v, ev) = decide_mouse(&mut s, MSG_MOUSEWHEEL, 50, 60, -120, false);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(
            ev,
            Some(NativeInputEvent {
                kind: NativeInputKind::SnapWheel,
                vk: 0,
                flags: 0,
                x: 50,
                y: 60,
                delta: -120,
            })
        );

        let (v, ev) = decide_mouse(&mut s, MSG_LBUTTONUP, 55, 65, 0, false);
        assert_eq!(v, HookVerdict::Pass);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapLeftUp));

        // Injected events always pass
        assert_eq!(
            decide_mouse(&mut s, MSG_RBUTTONDOWN, 50, 60, 0, true),
            (HookVerdict::Pass, None)
        );
    }

    #[test]
    fn mouse_shot_session_swallows_only_wheel() {
        let mut s = MouseModeState {
            shot_session: true,
            ..Default::default()
        };
        let (v, ev) = decide_mouse(&mut s, MSG_MOUSEWHEEL, 300, 400, 120, false);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::ShotWheel));
        assert_eq!(ev.map(|e| e.delta), Some(120));

        // Direct clicks go to ShotOverlay windows (Pass)
        for msg in [MSG_LBUTTONDOWN, MSG_LBUTTONUP, MSG_RBUTTONDOWN, MSG_RBUTTONUP, MSG_MOUSEMOVE]
        {
            assert_eq!(
                decide_mouse(&mut s, msg, 300, 400, 0, false),
                (HookVerdict::Pass, None)
            );
        }
    }

    #[test]
    fn key_emergency_combo_always_passes_even_during_shot_session_and_snap_preview() {
        let emergency_mods = NativeModifiers {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
        };
        let mut s = KeyModeState {
            snap_mode: SNAP_MODE_PREVIEW,
            shot_session: true,
            shot_hotkey: HotkeyBinding::default().to_packed_u32(),
            ..Default::default()
        };
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_ESCAPE_CODE, 0, emergency_mods),
            (HookVerdict::Pass, None)
        );
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_ESCAPE_CODE, 0, emergency_mods),
            (HookVerdict::Pass, None)
        );
    }

    #[test]
    fn key_shot_session_swallows_all_non_emergency_keys_and_marks_up_flag() {
        let mut s = KeyModeState {
            shot_session: true,
            ..Default::default()
        };
        let shift = NativeModifiers {
            shift: true,
            ..Default::default()
        };
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_ESCAPE_CODE, 0, shift);
        assert_eq!(v, HookVerdict::Swallow);
        let ev = ev.expect("ShotKey event");
        assert_eq!(ev.kind, NativeInputKind::ShotKey);
        assert_eq!(ev.vk, VK_ESCAPE_CODE);
        assert!(!ev.is_key_up());
        assert!(ev.modifiers().shift);

        let (v, ev) = decide_key(&mut s, MSG_KEYUP, VK_ESCAPE_CODE, 0, shift);
        assert_eq!(v, HookVerdict::Swallow);
        let ev = ev.expect("ShotKey up event");
        assert!(ev.is_key_up());
    }

    #[test]
    fn key_snap_preview_esc_and_s_save_preset_swallowed_and_posted() {
        const VK_A: u16 = 0x41;
        let mut s = KeyModeState {
            snap_mode: SNAP_MODE_PREVIEW,
            ..Default::default()
        };
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_ESCAPE_CODE, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapEsc));

        // Bare S during Snap preview triggers SnapSavePreset (non-repeat) + latches S up
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_S, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapSavePreset));
        assert!(s.swallowed_save_preset_up);

        // Auto-repeat S while held is swallowed without re-emitting
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_S, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );

        // Matched S up is swallowed even if preview ends before release
        s.snap_mode = SNAP_MODE_OFF;
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_S, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );
        assert!(!s.swallowed_save_preset_up);

        // Ctrl+S / Alt+S / Win+S pass through during Snap preview
        s.snap_mode = SNAP_MODE_PREVIEW;
        assert_eq!(
            decide_key(
                &mut s,
                MSG_KEYDOWN,
                VK_S,
                0,
                NativeModifiers {
                    ctrl: true,
                    ..Default::default()
                }
            ),
            (HookVerdict::Pass, None)
        );

        // Other keys pass in Snap preview
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_A, 0, NativeModifiers::default()),
            (HookVerdict::Pass, None)
        );
    }

    #[test]
    fn key_shot_hotkey_non_repeat_matched_up_fullscreen_alttab_and_elevated_rules() {
        let home = HotkeyBinding::default().to_packed_u32();
        let mut s = KeyModeState {
            shot_hotkey: home,
            shot_skip_fullscreen: true,
            ..Default::default()
        };

        // Exact match -> Swallow + ShotHotkey
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::ShotHotkey));

        // Auto-repeat while held -> Swallow without re-emitting
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );

        // Matched UP -> Swallow + clears latch
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_HOME, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );
        assert_eq!(s.swallowed_hotkey_vk, 0);
        assert!(!s.hotkey_held);

        // Extra modifier -> does NOT match bare Home
        let ctrl = NativeModifiers {
            ctrl: true,
            ..Default::default()
        };
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, ctrl),
            (HookVerdict::Pass, None)
        );

        // Fullscreen game skip
        s.fg_fullscreen = true;
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default()),
            (HookVerdict::Pass, None)
        );
        // When skip_fullscreen is false, fires even in fullscreen
        s.shot_skip_fullscreen = false;
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::ShotHotkey));
        let _ = decide_key(&mut s, MSG_KEYUP, VK_HOME, 0, NativeModifiers::default());

        // Alt+Tab active -> Pass
        s.alttab_active = true;
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default()),
            (HookVerdict::Pass, None)
        );
        s.alttab_active = false;

        // Elevated foreground -> Pass (helper owns it)
        s.fg_elevated = true;
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_HOME, 0, NativeModifiers::default()),
            (HookVerdict::Pass, None)
        );
        s.fg_elevated = false;

        // Chord hotkey Ctrl+Shift+S
        let chord = HotkeyBinding {
            vk: VK_S,
            ctrl: true,
            alt: false,
            shift: true,
            win: false,
        }
        .to_packed_u32();
        s.shot_hotkey = chord;
        let cs = NativeModifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_S, 0, cs);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::ShotHotkey));
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_S, 0, cs),
            (HookVerdict::Swallow, None)
        );
    }

    #[test]
    fn injected_keys_always_pass() {
        let mut s = KeyModeState {
            shot_session: true,
            ..Default::default()
        };
        assert_eq!(
            decide_key(
                &mut s,
                MSG_KEYDOWN,
                VK_ESCAPE_CODE,
                LLKHF_INJECTED_MASK,
                NativeModifiers::default()
            ),
            (HookVerdict::Pass, None)
        );
    }

    #[test]
    fn shot_session_swallowed_down_bitset_never_sticks_pre_session_modifiers_h1() {
        let mut s = KeyModeState {
            shot_session: true,
            ..Default::default()
        };
        const VK_LWIN: u16 = 0x5B;
        const VK_LSHIFT: u16 = 0xA0;
        const VK_C: u16 = 0x43;

        // Win+Shift were pressed BEFORE shot_session started, so their UPs MUST Pass (never stick!)
        // while still posting ShotKey so the overlay clears held modifier state.
        let (v, ev) = decide_key(&mut s, MSG_KEYUP, VK_LWIN, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Pass);
        assert_eq!(ev.map(|e| (e.kind, e.vk, e.is_key_up())), Some((NativeInputKind::ShotKey, VK_LWIN, true)));

        let (v, ev) = decide_key(&mut s, MSG_KEYUP, VK_LSHIFT, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Pass);
        assert_eq!(ev.map(|e| (e.kind, e.vk, e.is_key_up())), Some((NativeInputKind::ShotKey, VK_LSHIFT, true)));

        // Keys pressed DURING shot_session have BOTH down and matching up swallowed cleanly.
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_C, 0, NativeModifiers { ctrl: true, ..Default::default() });
        assert_eq!(v, HookVerdict::Swallow);
        assert!(ev.unwrap().modifiers().ctrl);
        let (v, ev) = decide_key(&mut s, MSG_KEYUP, VK_C, 0, NativeModifiers { ctrl: true, ..Default::default() });
        assert_eq!(v, HookVerdict::Swallow);
        assert!(ev.unwrap().is_key_up());

        // Even if session ends while a key is held down, its subsequent UP is still swallowed cleanly.
        let (v, _) = decide_key(&mut s, MSG_KEYDOWN, VK_C, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        s.shot_session = false;
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_C, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );
        // Subsequent unlatched UP passes
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_C, 0, NativeModifiers::default()),
            (HookVerdict::Pass, None)
        );
    }

    #[test]
    fn hook_modifier_mask_tracks_swallowed_downs_and_enables_emergency_combo_c1_h2() {
        const VK_LCONTROL: u16 = 0xA2;
        const VK_LMENU: u16 = 0xA4;
        const VK_LSHIFT: u16 = 0xA0;
        const VK_RSHIFT: u16 = 0xA1;

        let mut mask = 0u8;
        mask = apply_modifier_mask_transition(mask, MSG_KEYDOWN, VK_LCONTROL, 0);
        mask = apply_modifier_mask_transition(mask, MSG_KEYDOWN, VK_LMENU, 0);
        mask = apply_modifier_mask_transition(mask, MSG_KEYDOWN, VK_LSHIFT, 0);
        mask = apply_modifier_mask_transition(mask, MSG_KEYDOWN, VK_RSHIFT, 0);
        let mods = modifiers_from_physical_mask(mask);
        assert!(mods.ctrl && mods.alt && mods.shift && !mods.win);

        // Releasing only LShift keeps Shift held because RShift is still down
        mask = apply_modifier_mask_transition(mask, MSG_KEYUP, VK_LSHIFT, 0);
        assert!(modifiers_from_physical_mask(mask).shift);

        // Emergency combo during active shot_session sees Ctrl+Alt+Shift from hook mask and Passes!
        let mut s = KeyModeState {
            shot_session: true,
            ..Default::default()
        };
        assert_eq!(
            decide_key(&mut s, MSG_KEYDOWN, VK_ESCAPE_CODE, 0, modifiers_from_physical_mask(mask)),
            (HookVerdict::Pass, None)
        );

        // Releasing RShift clears shift
        mask = apply_modifier_mask_transition(mask, MSG_KEYUP, VK_RSHIFT, 0);
        assert!(!modifiers_from_physical_mask(mask).shift);
    }

    static NATIVE_INPUT_ATOMIC_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn overlay_bitmask_isolates_snap_and_shot_and_esc_up_latch_works() {
        let _guard = NATIVE_INPUT_ATOMIC_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear_all_overlay_active_bits();
        set_overlay_active_bit(OVERLAY_BIT_SHOT, true);
        assert!(NATIVE_OVERLAY_SESSION_ACTIVE.load(Ordering::Acquire));
        // Clearing snap bit must NOT clear shot's active overlay flag!
        set_overlay_active_bit(OVERLAY_BIT_SNAP, false);
        assert!(NATIVE_OVERLAY_SESSION_ACTIVE.load(Ordering::Acquire));
        set_overlay_active_bit(OVERLAY_BIT_SHOT, false);
        assert!(!NATIVE_OVERLAY_SESSION_ACTIVE.load(Ordering::Acquire));

        // Snap preview Esc-down latches Esc-up even after snap_mode drops to OFF
        let mut s = KeyModeState {
            snap_mode: SNAP_MODE_PREVIEW,
            ..Default::default()
        };
        let (v, ev) = decide_key(&mut s, MSG_KEYDOWN, VK_ESCAPE_CODE, 0, NativeModifiers::default());
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::SnapEsc));
        assert!(s.swallowed_esc_up);
        s.snap_mode = SNAP_MODE_OFF;
        assert_eq!(
            decide_key(&mut s, MSG_KEYUP, VK_ESCAPE_CODE, 0, NativeModifiers::default()),
            (HookVerdict::Swallow, None)
        );
        assert!(!s.swallowed_esc_up);
    }

    #[test]
    fn hook_modifier_mask_is_strictly_scoped_to_active_shot_session() {
        let _guard = NATIVE_INPUT_ATOMIC_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        const VK_LWIN_TEST: u16 = 0x5B;
        const VK_LSHIFT_TEST: u16 = 0xA0;
        const VK_LCTRL_TEST: u16 = 0xA2;
        const VK_LALT_TEST: u16 = 0xA4;

        clear_active_sessions_and_latches();
        assert_eq!(current_hook_modifiers(), NativeModifiers::default());

        // Outside SHOT_SESSION: Win+L / Ctrl+Alt+Del DOWNs without UPs must NEVER touch HOOK_MODS_MASK.
        let _ = route_key_from_hook(
            MSG_KEYDOWN,
            VK_LWIN_TEST,
            0,
            false,
            false,
            NativeModifiers::default,
        );
        let _ = route_key_from_hook(
            MSG_KEYDOWN,
            VK_LCTRL_TEST,
            0,
            false,
            false,
            NativeModifiers::default,
        );
        let _ = route_key_from_hook(
            MSG_KEYDOWN,
            VK_LALT_TEST,
            0,
            false,
            false,
            NativeModifiers::default,
        );
        assert_eq!(
            current_hook_modifiers(),
            NativeModifiers::default(),
            "HOOK_MODS_MASK must stay 0 outside SHOT_SESSION so Secure Desktop never leaves stuck bits"
        );

        // Entering SHOT_SESSION resets & tracks swallowed modifier DOWNs; leaving resets back to 0.
        set_shot_session_active(true);
        assert_eq!(current_hook_modifiers(), NativeModifiers::default());
        update_hook_modifier_state(MSG_KEYDOWN, VK_LCTRL_TEST, 0);
        update_hook_modifier_state(MSG_KEYDOWN, VK_LALT_TEST, 0);
        assert!(current_hook_modifiers().ctrl && current_hook_modifiers().alt);

        set_shot_session_active(false);
        assert_eq!(
            current_hook_modifiers(),
            NativeModifiers::default(),
            "leaving SHOT_SESSION must reset HOOK_MODS_MASK to 0"
        );

        // Also cleared by clear_active_sessions_and_latches()
        update_hook_modifier_state(MSG_KEYDOWN, VK_LSHIFT_TEST, 0);
        assert!(current_hook_modifiers().shift);
        clear_active_sessions_and_latches();
        assert_eq!(current_hook_modifiers(), NativeModifiers::default());
    }

    #[test]
    fn shot_hotkey_uses_lazy_foreground_fullscreen_probe_ignoring_background_monitor_flag() {
        let home = HotkeyBinding::default().to_packed_u32();
        let mut s = KeyModeState {
            shot_hotkey: home,
            shot_skip_fullscreen: true,
            // Even if legacy cached flag were true, lazy foreground probe is authoritative!
            fg_fullscreen: true,
            ..Default::default()
        };

        // Ordinary non-hotkey key MUST NOT invoke fullscreen probe
        let mut probe_calls = 0usize;
        let (v, ev) = decide_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            0x41,
            0,
            NativeModifiers::default(),
            || {
                probe_calls += 1;
                true
            },
        );
        assert_eq!((v, ev), (HookVerdict::Pass, None));
        assert_eq!(probe_calls, 0);

        // Home pressed when GetForegroundWindow() is NOT fullscreen (e.g. T3 Code on Monitor 2
        // while PoE2 is fullscreen in background on Monitor 1) -> fires cleanly!
        let (v, ev) = decide_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_HOME,
            0,
            NativeModifiers::default(),
            || {
                probe_calls += 1;
                false
            },
        );
        assert_eq!(probe_calls, 1);
        assert_eq!(v, HookVerdict::Swallow);
        assert_eq!(ev.map(|e| e.kind), Some(NativeInputKind::ShotHotkey));
        let _ = decide_key(&mut s, MSG_KEYUP, VK_HOME, 0, NativeModifiers::default());

        // Home pressed when GetForegroundWindow() IS fullscreen -> passes through!
        let (v, ev) = decide_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_HOME,
            0,
            NativeModifiers::default(),
            || {
                probe_calls += 1;
                true
            },
        );
        assert_eq!(probe_calls, 2);
        assert_eq!((v, ev), (HookVerdict::Pass, None));
    }
}
