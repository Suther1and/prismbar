//! Pure screenshot capture session state machine, key/mouse input table, 8-handle crop adjuster,
//! idle top-pill hit-testing, and nested smart-block cycling (Blueprint §3.1, §3.4).
//!
//! Completely free of Win32 / D3D11 calls so every shortcut, gesture, modifier combination,
//! handle drag, block cycle, and Escape chain is deterministically unit-tested.

use crate::coordinator::PixelRect;
use crate::native_gfx::display_map::{virtual_desktop_bounds, DisplayInfo};
use crate::screenshotter::blocks::{self, Frame as BlocksFrame};
use crate::screenshotter::winlist::{self, WindowCaptureShape, WindowRectItem};
use crate::tools_config::{CaptureMode, SCREENSHOT_AFTER_SELECT_EDIT};

/// Drag movement threshold (physical pixels) below which LMB/RMB click counts as click-without-drag.
pub const CLICK_DRAG_THRESHOLD_PX: i32 = 4;

/// Minimum width/height (physical pixels) for a committed selection rectangle.
pub const MIN_SELECTION_PX: i32 = 2;

/// Win32 Virtual-Key constants (self-contained so this module stays pure & portable).
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_C: u16 = 0x43;
pub const VK_E: u16 = 0x45;
pub const VK_F: u16 = 0x46;
pub const VK_S: u16 = 0x53;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionPhase {
    #[default]
    Idle,
    Hover,
    Dragging,
    Adjusting,
    Committing(CommitAction),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAction {
    Copy,
    Edit,
    Save,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillButton {
    Blocks,
    FullScreen,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::Nw,
        Self::N,
        Self::Ne,
        Self::E,
        Self::Se,
        Self::S,
        Self::Sw,
        Self::W,
    ];

    pub const fn moves_left(self) -> bool {
        matches!(self, Self::Nw | Self::W | Self::Sw)
    }

    pub const fn moves_right(self) -> bool {
        matches!(self, Self::Ne | Self::E | Self::Se)
    }

    pub const fn moves_top(self) -> bool {
        matches!(self, Self::Nw | Self::N | Self::Ne)
    }

    pub const fn moves_bottom(self) -> bool {
        matches!(self, Self::Sw | Self::S | Self::Se)
    }

    pub const fn cursor_style(self) -> CursorStyle {
        match self {
            Self::Nw | Self::Se => CursorStyle::SizeNwSe,
            Self::Ne | Self::Sw => CursorStyle::SizeNeSw,
            Self::N | Self::S => CursorStyle::SizeNs,
            Self::E | Self::W => CursorStyle::SizeEw,
        }
    }

    pub fn center_point(self, r: PixelRect) -> (i32, i32) {
        let mx = (r.left + r.right) / 2;
        let my = (r.top + r.bottom) / 2;
        match self {
            Self::Nw => (r.left, r.top),
            Self::N => (mx, r.top),
            Self::Ne => (r.right, r.top),
            Self::E => (r.right, my),
            Self::Se => (r.right, r.bottom),
            Self::S => (mx, r.bottom),
            Self::Sw => (r.left, r.bottom),
            Self::W => (r.left, my),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CursorStyle {
    #[default]
    Crosshair,
    Arrow,
    Move,
    SizeNs,
    SizeEw,
    SizeNwSe,
    SizeNeSw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PillLayout {
    pub hmonitor: isize,
    pub pill_rect: PixelRect,
    pub blocks_rect: PixelRect,
    pub full_rect: PixelRect,
    pub close_rect: PixelRect,
}

impl PillLayout {
    pub fn hit_button(&self, x: i32, y: i32) -> Option<PillButton> {
        if self.blocks_rect.contains(x, y) {
            Some(PillButton::Blocks)
        } else if self.full_rect.contains(x, y) {
            Some(PillButton::FullScreen)
        } else if self.close_rect.contains(x, y) {
            Some(PillButton::Close)
        } else {
            None
        }
    }

    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        self.pill_rect.contains(x, y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionInput {
    CursorMove {
        x: i32,
        y: i32,
        mods: Modifiers,
    },
    MouseDown {
        button: MouseButton,
        x: i32,
        y: i32,
        mods: Modifiers,
    },
    MouseUp {
        button: MouseButton,
        x: i32,
        y: i32,
        mods: Modifiers,
    },
    DoubleClick {
        x: i32,
        y: i32,
        mods: Modifiers,
    },
    Wheel {
        delta: i32,
        x: i32,
        y: i32,
        mods: Modifiers,
    },
    KeyDown {
        vk: u16,
        mods: Modifiers,
    },
    KeyUp {
        vk: u16,
        mods: Modifiers,
    },
    EmergencyCancel,
}

/// Side-effect directives emitted by [`ShotSessionMachine`] for `overlay.rs` to execute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionEffects {
    pub dirty: bool,
    /// When `Some(hmonitor)`, `overlay.rs` should lazily read back that monitor's BGRA frame
    /// (if not yet cached) and compute nested UI blocks via `apply_blocks_from_frame`.
    pub need_blocks_for_monitor: Option<isize>,
    /// True when the user signaled edit intent (RMB, Alt, or `after_select == "edit"`),
    /// instructing `mod.rs` to speculatively warm the lazy `screenshot_editor` window (`D6`).
    pub speculative_warm_editor: bool,
    pub commit: Option<(CommitAction, PixelRect)>,
    /// Optional rounded-corner / HRGN shape attached strictly to single-window captures.
    pub commit_shape: Option<WindowCaptureShape>,
    pub cancelled: bool,
    pub cursor_style: CursorStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragKind {
    NewSelection {
        anchor_x: i32,
        anchor_y: i32,
        wants_edit: bool,
        moved: bool,
        button: MouseButton,
    },
    MoveSelection {
        offset_x: i32,
        offset_y: i32,
        width: i32,
        height: i32,
    },
    ResizeSelection {
        handle: ResizeHandle,
        anchor_x: i32,
        anchor_y: i32,
        orig: PixelRect,
    },
}

#[derive(Debug)]
pub struct ShotSessionMachine {
    pub phase: SessionPhase,
    pub selection: Option<PixelRect>,
    pub hover_rect: Option<PixelRect>,
    pub hover_shape: Option<WindowCaptureShape>,
    pub cursor: (i32, i32),
    pub hovered_pill_button: Option<PillButton>,
    pub blocks_toggled: bool,
    pub shift_held: bool,
    pub space_held: bool,
    pub alt_held: bool,
    pub ctrl_held: bool,
    /// Modifier state derived directly from hook KeyDown/KeyUp events so swallowed
    /// modifiers (where `GetAsyncKeyState` stays 0) remain accurate across cursor polls (`H2`).
    key_shift_held: bool,
    key_alt_held: bool,
    key_ctrl_held: bool,
    after_select_edit: bool,
    displays: Vec<DisplayInfo>,
    virtual_bounds: PixelRect,
    windows: Vec<WindowRectItem>,
    pill_layout: Option<PillLayout>,
    drag: Option<DragKind>,
    blocks_stack: Vec<PixelRect>,
    blocks_level_idx: usize,
    blocks_monitor: Option<isize>,
    wheel_acc: i32,
}

impl Default for ShotSessionMachine {
    fn default() -> Self {
        Self {
            phase: SessionPhase::Idle,
            selection: None,
            hover_rect: None,
            hover_shape: None,
            cursor: (0, 0),
            hovered_pill_button: None,
            blocks_toggled: false,
            shift_held: false,
            space_held: false,
            alt_held: false,
            ctrl_held: false,
            key_shift_held: false,
            key_alt_held: false,
            key_ctrl_held: false,
            after_select_edit: false,
            displays: Vec::new(),
            virtual_bounds: PixelRect::new(0, 0, 0, 0),
            windows: Vec::new(),
            pill_layout: None,
            drag: None,
            blocks_stack: Vec::new(),
            blocks_level_idx: 0,
            blocks_monitor: None,
            wheel_acc: 0,
        }
    }
}

impl ShotSessionMachine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            SessionPhase::Hover | SessionPhase::Dragging | SessionPhase::Adjusting
        )
    }

    pub fn blocks_active(&self) -> bool {
        self.phase == SessionPhase::Hover && (self.blocks_toggled || self.shift_held)
    }

    pub fn blocks_level_index(&self) -> usize {
        self.blocks_level_idx
    }

    pub fn blocks_level_count(&self) -> usize {
        self.blocks_stack.len()
    }

    pub fn current_monitor(&self) -> Option<&DisplayInfo> {
        self.monitor_at(self.cursor.0, self.cursor.1)
    }

    pub fn monitor_at(&self, x: i32, y: i32) -> Option<&DisplayInfo> {
        self.displays
            .iter()
            .find(|d| d.desk.contains(x, y))
            .or_else(|| self.displays.first())
    }

    pub fn set_pill_layout(&mut self, layout: Option<PillLayout>) {
        self.pill_layout = layout;
        self.update_pill_hover();
    }

    pub fn pill_layout(&self) -> Option<PillLayout> {
        self.pill_layout
    }

    /// Starts a new capture session for `mode`.
    /// - `CaptureMode::Region`: enters `Hover` and highlights window/monitor under cursor.
    /// - `CaptureMode::Monitor`: immediately commits full cursor monitor rect.
    /// - `CaptureMode::Window`: immediately commits hovered window (or cursor monitor on empty desktop).
    pub fn begin(
        &mut self,
        mode: CaptureMode,
        after_select: &str,
        displays: Vec<DisplayInfo>,
        windows: Vec<WindowRectItem>,
        cursor: (i32, i32),
    ) -> SessionEffects {
        self.after_select_edit = after_select
            .trim()
            .eq_ignore_ascii_case(SCREENSHOT_AFTER_SELECT_EDIT);
        self.virtual_bounds = virtual_desktop_bounds(&displays);
        self.displays = displays;
        self.windows = windows;
        self.cursor = cursor;
        self.selection = None;
        self.hover_rect = None;
        self.hover_shape = None;
        self.hovered_pill_button = None;
        self.pill_layout = None;
        self.drag = None;
        self.blocks_toggled = false;
        self.shift_held = false;
        self.space_held = false;
        self.alt_held = false;
        self.ctrl_held = false;
        self.key_shift_held = false;
        self.key_alt_held = false;
        self.key_ctrl_held = false;
        self.blocks_stack.clear();
        self.blocks_level_idx = 0;
        self.blocks_monitor = None;
        self.wheel_acc = 0;

        let mut fx = SessionEffects {
            dirty: true,
            speculative_warm_editor: self.after_select_edit,
            cursor_style: CursorStyle::Crosshair,
            ..Default::default()
        };

        let default_action = self.default_commit_action();

        match mode {
            CaptureMode::Monitor => {
                if let Some(mon) = self.monitor_at(cursor.0, cursor.1).map(|d| d.desk) {
                    self.commit_with(default_action, mon, None, &mut fx);
                } else {
                    self.phase = SessionPhase::Cancelled;
                    fx.cancelled = true;
                }
            }
            CaptureMode::Window => {
                if let Some((target, shape)) = self.coarse_target_with_shape_at(cursor.0, cursor.1) {
                    self.commit_with(default_action, target, shape, &mut fx);
                } else {
                    self.phase = SessionPhase::Cancelled;
                    fx.cancelled = true;
                }
            }
            CaptureMode::Region => {
                self.phase = SessionPhase::Hover;
                if let Some((rect, shape)) = self.coarse_target_with_shape_at(cursor.0, cursor.1) {
                    self.hover_rect = Some(rect);
                    self.hover_shape = shape;
                } else {
                    self.hover_rect = None;
                    self.hover_shape = None;
                }
                fx.cursor_style = self.compute_cursor_style();
            }
        }

        fx
    }

    /// Resets the state machine back to `Idle` after a commit or cancel has been handled.
    pub fn reset_to_idle(&mut self) {
        self.phase = SessionPhase::Idle;
        self.selection = None;
        self.hover_rect = None;
        self.hover_shape = None;
        self.hovered_pill_button = None;
        self.pill_layout = None;
        self.drag = None;
        self.blocks_toggled = false;
        self.shift_held = false;
        self.space_held = false;
        self.alt_held = false;
        self.ctrl_held = false;
        self.key_shift_held = false;
        self.key_alt_held = false;
        self.key_ctrl_held = false;
        self.blocks_stack.clear();
        self.blocks_level_idx = 0;
        self.blocks_monitor = None;
        self.wheel_acc = 0;
    }

    /// Feeds pre-computed desktop-coordinate nested block levels (smallest -> largest, capped at
    /// `blocks::MAX_LEVELS`) into the session while blocks mode is active.
    pub fn apply_block_levels(&mut self, hmonitor: isize, mut levels: Vec<PixelRect>) -> bool {
        if !self.blocks_active() {
            return false;
        }
        levels.truncate(blocks::MAX_LEVELS);
        self.blocks_monitor = Some(hmonitor);
        if levels.is_empty() {
            self.blocks_stack.clear();
            self.blocks_level_idx = 0;
            if let Some((rect, shape)) = self.coarse_target_with_shape_at(self.cursor.0, self.cursor.1) {
                self.hover_rect = Some(rect);
                self.hover_shape = shape;
            } else {
                self.hover_rect = None;
                self.hover_shape = None;
            }
            return true;
        }
        self.blocks_stack = levels;
        self.blocks_level_idx = self.blocks_level_idx.min(self.blocks_stack.len() - 1);
        self.hover_rect = Some(self.blocks_stack[self.blocks_level_idx]);
        self.hover_shape = None;
        true
    }

    /// Computes nested smart UI blocks directly from a cached monitor `blocks::Frame` at the
    /// current cursor coordinates, bounded by the hovered window (if any) intersected with the monitor.
    pub fn apply_blocks_from_frame(
        &mut self,
        hmonitor: isize,
        mon_desk: PixelRect,
        frame: &BlocksFrame,
    ) -> bool {
        if !self.blocks_active() || !mon_desk.contains(self.cursor.0, self.cursor.1) {
            return false;
        }
        let local_x = self.cursor.0 - mon_desk.left;
        let local_y = self.cursor.1 - mon_desk.top;

        // Bound block search by the window under cursor (clamped to this monitor) when available.
        let search_bounds = if let Some(win) = winlist::window_at(&self.windows, self.cursor.0, self.cursor.1) {
            let l = (win.left.max(mon_desk.left) - mon_desk.left).clamp(0, frame.width as i32);
            let t = (win.top.max(mon_desk.top) - mon_desk.top).clamp(0, frame.height as i32);
            let r = (win.right.min(mon_desk.right) - mon_desk.left).clamp(0, frame.width as i32);
            let b = (win.bottom.min(mon_desk.bottom) - mon_desk.top).clamp(0, frame.height as i32);
            if r > l && b > t {
                PixelRect::new(l, t, r, b)
            } else {
                PixelRect::new(0, 0, frame.width as i32, frame.height as i32)
            }
        } else {
            PixelRect::new(0, 0, frame.width as i32, frame.height as i32)
        };

        let local_levels = frame.levels_pixel_rects(local_x, local_y, search_bounds);
        let desktop_levels: Vec<PixelRect> = local_levels
            .into_iter()
            .take(blocks::MAX_LEVELS)
            .map(|r| {
                PixelRect::new(
                    r.left + mon_desk.left,
                    r.top + mon_desk.top,
                    r.right + mon_desk.left,
                    r.bottom + mon_desk.top,
                )
            })
            .collect();
        self.apply_block_levels(hmonitor, desktop_levels)
    }

    /// Processes a single user/system input event and returns resulting side effects.
    pub fn handle_input(&mut self, input: SessionInput) -> SessionEffects {
        let mut fx = SessionEffects::default();

        if matches!(input, SessionInput::EmergencyCancel) {
            if self.is_active() {
                self.phase = SessionPhase::Cancelled;
                self.drag = None;
                self.selection = None;
                fx.dirty = true;
                fx.cancelled = true;
            }
            return fx;
        }

        if !self.is_active() {
            return fx;
        }

        match input {
            SessionInput::CursorMove { x, y, mods } => self.on_cursor_move(x, y, mods, &mut fx),
            SessionInput::MouseDown {
                button,
                x,
                y,
                mods,
            } => self.on_mouse_down(button, x, y, mods, &mut fx),
            SessionInput::MouseUp {
                button,
                x,
                y,
                mods,
            } => self.on_mouse_up(button, x, y, mods, &mut fx),
            SessionInput::DoubleClick { x, y, mods } => self.on_double_click(x, y, mods, &mut fx),
            SessionInput::Wheel { delta, x, y, mods } => self.on_wheel(delta, x, y, mods, &mut fx),
            SessionInput::KeyDown { vk, mods } => self.on_key_down(vk, mods, &mut fx),
            SessionInput::KeyUp { vk, mods } => self.on_key_up(vk, mods, &mut fx),
            SessionInput::EmergencyCancel => {}
        }

        fx.cursor_style = self.compute_cursor_style();
        fx
    }

    /// Direct helper for invoking a top-pill action (useful in tests and explicit button routing).
    pub fn trigger_pill_button(&mut self, button: PillButton) -> SessionEffects {
        let mut fx = SessionEffects::default();
        if self.phase != SessionPhase::Hover {
            return fx;
        }
        self.execute_pill_button(button, &mut fx);
        fx.cursor_style = self.compute_cursor_style();
        fx
    }

    fn default_commit_action(&self) -> CommitAction {
        if self.after_select_edit {
            CommitAction::Edit
        } else {
            CommitAction::Copy
        }
    }

    fn coarse_target_with_shape_at(
        &self,
        x: i32,
        y: i32,
    ) -> Option<(PixelRect, Option<WindowCaptureShape>)> {
        if let Some((win_rect, win_shape)) = winlist::window_capture_at(&self.windows, x, y) {
            let clamped = clamp_rect_to_bounds(win_rect, self.virtual_bounds)?;
            let clamped_shape = win_shape
                .as_ref()
                .and_then(|s| s.for_trimmed_rect(win_rect, clamped));
            return Some((clamped, clamped_shape));
        }
        self.monitor_at(x, y).map(|d| (d.desk, None))
    }

    fn commit_with(
        &mut self,
        action: CommitAction,
        rect: PixelRect,
        shape: Option<WindowCaptureShape>,
        fx: &mut SessionEffects,
    ) {
        let Some(clamped) = clamp_rect_to_bounds(rect, self.virtual_bounds) else {
            return;
        };
        if clamped.width() < MIN_SELECTION_PX || clamped.height() < MIN_SELECTION_PX {
            return;
        }
        let final_shape = shape
            .as_ref()
            .and_then(|s| s.for_trimmed_rect(rect, clamped));
        self.selection = Some(clamped);
        self.hover_rect = None;
        self.hover_shape = None;
        self.drag = None;
        self.phase = SessionPhase::Committing(action);
        fx.dirty = true;
        fx.commit = Some((action, clamped));
        fx.commit_shape = final_shape;
        if action == CommitAction::Edit {
            fx.speculative_warm_editor = true;
        }
    }

    fn sync_modifiers(&mut self, mods: Modifiers) {
        self.ctrl_held = mods.ctrl || self.key_ctrl_held;
        self.alt_held = mods.alt || self.key_alt_held;
        self.shift_held = mods.shift || self.key_shift_held;
    }

    fn update_pill_hover(&mut self) -> bool {
        let next = if self.phase == SessionPhase::Hover {
            self.pill_layout
                .and_then(|pl| pl.hit_button(self.cursor.0, self.cursor.1))
        } else {
            None
        };
        if next != self.hovered_pill_button {
            self.hovered_pill_button = next;
            true
        } else {
            false
        }
    }

    fn execute_pill_button(&mut self, button: PillButton, fx: &mut SessionEffects) {
        match button {
            PillButton::Blocks => {
                self.blocks_toggled = !self.blocks_toggled;
                self.blocks_stack.clear();
                self.blocks_level_idx = 0;
                fx.dirty = true;
                if self.blocks_active() {
                    self.hover_shape = None;
                    if let Some(mon) = self.current_monitor() {
                        fx.need_blocks_for_monitor = Some(mon.hmonitor);
                    }
                } else {
                    if let Some((rect, shape)) =
                        self.coarse_target_with_shape_at(self.cursor.0, self.cursor.1)
                    {
                        self.hover_rect = Some(rect);
                        self.hover_shape = shape;
                    } else {
                        self.hover_rect = None;
                        self.hover_shape = None;
                    }
                }
            }
            PillButton::FullScreen => {
                if let Some(mon) = self.current_monitor().map(|d| d.desk) {
                    let action = self.default_commit_action();
                    self.commit_with(action, mon, None, fx);
                }
            }
            PillButton::Close => {
                self.phase = SessionPhase::Cancelled;
                self.drag = None;
                self.selection = None;
                fx.dirty = true;
                fx.cancelled = true;
            }
        }
    }

    fn on_cursor_move(&mut self, x: i32, y: i32, mods: Modifiers, fx: &mut SessionEffects) {
        let prev = self.cursor;
        let dx = x - prev.0;
        let dy = y - prev.1;
        self.cursor = (x, y);
        self.sync_modifiers(mods);

        if dx != 0 || dy != 0 {
            fx.dirty = true;
        }

        match self.phase {
            SessionPhase::Hover => {
                if self.update_pill_hover() {
                    fx.dirty = true;
                }
                if self.pill_layout.is_some_and(|pl| pl.contains_point(x, y)) {
                    return;
                }
                if self.blocks_active() {
                    let cur_mon = self.monitor_at(x, y).map(|d| d.hmonitor);
                    let outside_current = self
                        .hover_rect
                        .is_none_or(|r| !r.contains(x, y))
                        || cur_mon != self.blocks_monitor;
                    if outside_current {
                        self.blocks_level_idx = 0;
                        if let Some(hmon) = cur_mon {
                            fx.need_blocks_for_monitor = Some(hmon);
                        }
                    }
                } else {
                    let next_target = self.coarse_target_with_shape_at(x, y);
                    let next_hover = next_target.as_ref().map(|(r, _)| *r);
                    let next_shape = next_target.and_then(|(_, s)| s);
                    if next_hover != self.hover_rect || next_shape != self.hover_shape {
                        self.hover_rect = next_hover;
                        self.hover_shape = next_shape;
                        fx.dirty = true;
                    }
                }
            }
            SessionPhase::Dragging => {
                let Some(drag) = self.drag else {
                    return;
                };
                match drag {
                    DragKind::NewSelection {
                        mut anchor_x,
                        mut anchor_y,
                        mut wants_edit,
                        mut moved,
                        button,
                    } => {
                        if self.alt_held && !wants_edit {
                            wants_edit = true;
                            fx.speculative_warm_editor = true;
                        }
                        if self.space_held {
                            anchor_x += dx;
                            anchor_y += dy;
                        }
                        if (x - anchor_x).abs() >= CLICK_DRAG_THRESHOLD_PX
                            || (y - anchor_y).abs() >= CLICK_DRAG_THRESHOLD_PX
                        {
                            moved = true;
                        }
                        let (bx, by) = if self.shift_held {
                            constrain_square(anchor_x, anchor_y, x, y)
                        } else {
                            (x, y)
                        };
                        let raw = normalize_rect(anchor_x, anchor_y, bx, by);
                        self.selection = clamp_rect_to_bounds_allow_empty(raw, self.virtual_bounds);
                        self.drag = Some(DragKind::NewSelection {
                            anchor_x,
                            anchor_y,
                            wants_edit,
                            moved,
                            button,
                        });
                        fx.dirty = true;
                    }
                    DragKind::MoveSelection {
                        offset_x,
                        offset_y,
                        width,
                        height,
                    } => {
                        let min_x = self.virtual_bounds.left;
                        let max_x = (self.virtual_bounds.right - width).max(min_x);
                        let min_y = self.virtual_bounds.top;
                        let max_y = (self.virtual_bounds.bottom - height).max(min_y);
                        let nx = (x - offset_x).clamp(min_x, max_x);
                        let ny = (y - offset_y).clamp(min_y, max_y);
                        self.selection = Some(PixelRect::new(nx, ny, nx + width, ny + height));
                        fx.dirty = true;
                    }
                    DragKind::ResizeSelection {
                        handle,
                        anchor_x,
                        anchor_y,
                        orig,
                    } => {
                        let horiz = handle.moves_left() || handle.moves_right();
                        let vert = handle.moves_top() || handle.moves_bottom();
                        let x0 = if horiz { anchor_x } else { orig.left };
                        let y0 = if vert { anchor_y } else { orig.top };
                        let x1 = if horiz { x } else { orig.right };
                        let y1 = if vert { y } else { orig.bottom };
                        let mut raw = normalize_rect(x0, y0, x1, y1);
                        raw = enforce_min_rect(raw, MIN_SELECTION_PX, self.virtual_bounds);
                        self.selection = Some(raw);
                        fx.dirty = true;
                    }
                }
            }
            SessionPhase::Adjusting => {
                // Cursor hover feedback (handles / move / crosshair)
            }
            _ => {}
        }
    }

    fn on_mouse_down(
        &mut self,
        button: MouseButton,
        x: i32,
        y: i32,
        mods: Modifiers,
        fx: &mut SessionEffects,
    ) {
        self.cursor = (x, y);
        self.sync_modifiers(mods);

        if button == MouseButton::Middle {
            return;
        }

        // RMB pressed mid-LMB drag: switches commit action to Edit without cancelling drag!
        if self.phase == SessionPhase::Dragging && button == MouseButton::Right {
            if let Some(DragKind::NewSelection {
                anchor_x,
                anchor_y,
                moved,
                button: start_btn,
                ..
            }) = self.drag
            {
                self.drag = Some(DragKind::NewSelection {
                    anchor_x,
                    anchor_y,
                    wants_edit: true,
                    moved,
                    button: start_btn,
                });
                fx.speculative_warm_editor = true;
                fx.dirty = true;
                return;
            }
        }

        // In Hover phase, check top pill first before starting any drag.
        if self.phase == SessionPhase::Hover {
            if let Some(pl) = self.pill_layout {
                if pl.contains_point(x, y) {
                    if button == MouseButton::Left {
                        if let Some(btn) = pl.hit_button(x, y) {
                            self.execute_pill_button(btn, fx);
                        }
                    }
                    return;
                }
            }
        }

        // In Adjusting phase, check 8 resize handles first, then inside-selection move!
        if self.phase == SessionPhase::Adjusting {
            if let Some(sel) = self.selection {
                let scale = self.monitor_at(x, y).map(|d| d.scale).unwrap_or(1.0);
                if button == MouseButton::Left {
                    if let Some(handle) = hit_test_resize_handle(sel, x, y, scale) {
                        let anchor_x = if handle.moves_left() {
                            sel.right
                        } else {
                            sel.left
                        };
                        let anchor_y = if handle.moves_top() {
                            sel.bottom
                        } else {
                            sel.top
                        };
                        self.phase = SessionPhase::Dragging;
                        self.drag = Some(DragKind::ResizeSelection {
                            handle,
                            anchor_x,
                            anchor_y,
                            orig: sel,
                        });
                        fx.dirty = true;
                        return;
                    }
                    if sel.contains(x, y) {
                        self.phase = SessionPhase::Dragging;
                        self.drag = Some(DragKind::MoveSelection {
                            offset_x: x - sel.left,
                            offset_y: y - sel.top,
                            width: sel.width(),
                            height: sel.height(),
                        });
                        fx.dirty = true;
                        return;
                    }
                }
            }
        }

        // Start a fresh selection drag (from Hover, or clicking outside selection in Adjusting).
        let wants_edit =
            self.after_select_edit || button == MouseButton::Right || self.alt_held;
        if wants_edit {
            fx.speculative_warm_editor = true;
        }
        self.phase = SessionPhase::Dragging;
        self.hovered_pill_button = None;
        self.selection = Some(PixelRect::new(x, y, x, y));
        self.drag = Some(DragKind::NewSelection {
            anchor_x: x,
            anchor_y: y,
            wants_edit,
            moved: false,
            button,
        });
        fx.dirty = true;
    }

    fn on_mouse_up(
        &mut self,
        button: MouseButton,
        x: i32,
        y: i32,
        mods: Modifiers,
        fx: &mut SessionEffects,
    ) {
        self.cursor = (x, y);
        self.sync_modifiers(mods);

        if self.phase != SessionPhase::Dragging {
            return;
        }
        let Some(drag) = self.drag else {
            return;
        };

        match drag {
            DragKind::NewSelection {
                anchor_x,
                anchor_y,
                wants_edit,
                moved,
                button: start_btn,
            } => {
                // If user pressed RMB mid-LMB drag and released RMB first, keep dragging LMB!
                if button != start_btn {
                    return;
                }
                self.drag = None;

                let actually_moved = moved
                    || (x - anchor_x).abs() >= CLICK_DRAG_THRESHOLD_PX
                    || (y - anchor_y).abs() >= CLICK_DRAG_THRESHOLD_PX;

                let (final_rect, final_shape) = if !actually_moved {
                    // Click without drag (< 4px): take active block (if Shift/Блоки active),
                    // else window under cursor (with higher-Z overlap trim + rounded shape),
                    // else cursor monitor!
                    if (self.blocks_toggled || self.shift_held) && self.hover_rect.is_some() {
                        (self.hover_rect, None)
                    } else {
                        match self.coarse_target_with_shape_at(anchor_x, anchor_y) {
                            Some((r, s)) => (Some(r), s),
                            None => (None, None),
                        }
                    }
                } else {
                    let (bx, by) = if self.shift_held {
                        constrain_square(anchor_x, anchor_y, x, y)
                    } else {
                        (x, y)
                    };
                    (
                        clamp_rect_to_bounds(
                            normalize_rect(anchor_x, anchor_y, bx, by),
                            self.virtual_bounds,
                        ),
                        None,
                    )
                };

                let Some(rect) = final_rect.filter(|r| {
                    r.width() >= MIN_SELECTION_PX && r.height() >= MIN_SELECTION_PX
                }) else {
                    self.selection = None;
                    self.phase = SessionPhase::Hover;
                    if let Some((hr, hs)) = self.coarse_target_with_shape_at(x, y) {
                        self.hover_rect = Some(hr);
                        self.hover_shape = hs;
                    } else {
                        self.hover_rect = None;
                        self.hover_shape = None;
                    }
                    fx.dirty = true;
                    return;
                };

                // Release with Ctrl held -> enter Adjusting mode (handles + arrow fine-tune)!
                if self.ctrl_held {
                    self.selection = Some(rect);
                    self.hover_rect = None;
                    self.hover_shape = None;
                    self.phase = SessionPhase::Adjusting;
                    fx.dirty = true;
                    return;
                }

                let final_edit = wants_edit || self.alt_held;
                let action = if final_edit {
                    CommitAction::Edit
                } else {
                    CommitAction::Copy
                };
                self.commit_with(action, rect, final_shape, fx);
            }
            DragKind::MoveSelection { .. } | DragKind::ResizeSelection { .. } => {
                if button != MouseButton::Left {
                    return;
                }
                self.drag = None;
                self.phase = SessionPhase::Adjusting;
                fx.dirty = true;
            }
        }
    }

    fn on_double_click(&mut self, x: i32, y: i32, mods: Modifiers, fx: &mut SessionEffects) {
        self.cursor = (x, y);
        self.sync_modifiers(mods);
        if self.phase == SessionPhase::Adjusting {
            if let Some(sel) = self.selection {
                if sel.contains(x, y) {
                    self.commit_with(CommitAction::Copy, sel, None, fx);
                }
            }
        }
    }

    fn on_wheel(&mut self, delta: i32, x: i32, y: i32, mods: Modifiers, fx: &mut SessionEffects) {
        self.cursor = (x, y);
        self.sync_modifiers(mods);

        if !self.blocks_active() || delta == 0 {
            return;
        }

        // Accumulate smooth/high-resolution trackpad deltas cleanly while responding instantly to
        // standard 120-unit mouse wheel notches.
        let step: i32 = if delta.abs() >= 40 {
            self.wheel_acc = 0;
            if delta > 0 { 1 } else { -1 }
        } else {
            self.wheel_acc += delta;
            if self.wheel_acc.abs() >= 36 {
                let s = if self.wheel_acc > 0 { 1 } else { -1 };
                self.wheel_acc = 0;
                s
            } else {
                0
            }
        };

        if step == 0 {
            return;
        }

        if self.blocks_stack.is_empty() {
            if let Some(mon) = self.monitor_at(x, y) {
                fx.need_blocks_for_monitor = Some(mon.hmonitor);
            }
            return;
        }

        let max_idx = self.blocks_stack.len() - 1;
        let next_idx = if step > 0 {
            self.blocks_level_idx.saturating_add(1).min(max_idx)
        } else {
            self.blocks_level_idx.saturating_sub(1)
        };
        if next_idx != self.blocks_level_idx {
            self.blocks_level_idx = next_idx;
            self.hover_rect = Some(self.blocks_stack[next_idx]);
            fx.dirty = true;
        }
    }

    fn on_key_down(&mut self, vk: u16, mods: Modifiers, fx: &mut SessionEffects) {
        self.sync_modifiers(mods);

        // Modifier key tracking
        if is_space_vk(vk) {
            self.space_held = true;
            return;
        }
        if is_shift_vk(vk) {
            self.key_shift_held = true;
            self.shift_held = true;
            if self.phase == SessionPhase::Hover {
                self.blocks_level_idx = 0;
                fx.dirty = true;
                if let Some(mon) = self.current_monitor() {
                    fx.need_blocks_for_monitor = Some(mon.hmonitor);
                }
            }
            return;
        }
        if is_alt_vk(vk) {
            self.key_alt_held = true;
            self.alt_held = true;
            fx.speculative_warm_editor = true;
            if let Some(DragKind::NewSelection {
                anchor_x,
                anchor_y,
                moved,
                button,
                ..
            }) = self.drag
            {
                self.drag = Some(DragKind::NewSelection {
                    anchor_x,
                    anchor_y,
                    wants_edit: true,
                    moved,
                    button,
                });
                fx.dirty = true;
            }
            return;
        }
        if is_ctrl_vk(vk) {
            self.key_ctrl_held = true;
            self.ctrl_held = true;
            return;
        }

        // Escape: deselect in Adjusting first, then cancel session!
        if vk == VK_ESCAPE {
            if self.phase == SessionPhase::Adjusting {
                self.selection = None;
                self.drag = None;
                self.phase = SessionPhase::Hover;
                if let Some((hr, hs)) = self.coarse_target_with_shape_at(self.cursor.0, self.cursor.1) {
                    self.hover_rect = Some(hr);
                    self.hover_shape = hs;
                } else {
                    self.hover_rect = None;
                    self.hover_shape = None;
                }
                fx.dirty = true;
            } else {
                self.phase = SessionPhase::Cancelled;
                self.drag = None;
                self.selection = None;
                fx.dirty = true;
                fx.cancelled = true;
            }
            return;
        }

        // F: capture full cursor monitor immediately
        if vk == VK_F && !self.ctrl_held {
            if let Some(mon) = self.current_monitor().map(|d| d.desk) {
                let action = if self.alt_held {
                    CommitAction::Edit
                } else {
                    self.default_commit_action()
                };
                self.commit_with(action, mon, None, fx);
            }
            return;
        }

        // Enter / Ctrl+C: commit Copy
        if vk == VK_RETURN || (self.ctrl_held && vk == VK_C) {
            if let Some(rect) = self.active_commit_rect() {
                let shape = (self.phase == SessionPhase::Hover && !self.blocks_active())
                    .then(|| self.hover_shape.clone())
                    .flatten();
                self.commit_with(CommitAction::Copy, rect, shape, fx);
            }
            return;
        }

        // E: commit Edit
        if vk == VK_E && !self.ctrl_held {
            if let Some(rect) = self.active_commit_rect() {
                let shape = (self.phase == SessionPhase::Hover && !self.blocks_active())
                    .then(|| self.hover_shape.clone())
                    .flatten();
                self.commit_with(CommitAction::Edit, rect, shape, fx);
            }
            return;
        }

        // Ctrl+S: direct Save
        if self.ctrl_held && vk == VK_S {
            if let Some(rect) = self.active_commit_rect() {
                let shape = (self.phase == SessionPhase::Hover && !self.blocks_active())
                    .then(|| self.hover_shape.clone())
                    .flatten();
                self.commit_with(CommitAction::Save, rect, shape, fx);
            }
            return;
        }

        // Arrows in Adjusting mode:
        // - Arrows: move ±1px (Shift+Arrows: ±10px)
        // - Ctrl+Arrows: resize right/bottom edge ±1px (Ctrl+Shift+Arrows: ±10px)
        if self.phase == SessionPhase::Adjusting {
            if let Some(sel) = self.selection {
                let step = if self.shift_held { 10 } else { 1 };
                let (dx, dy) = match vk {
                    VK_LEFT => (-step, 0),
                    VK_RIGHT => (step, 0),
                    VK_UP => (0, -step),
                    VK_DOWN => (0, step),
                    _ => return,
                };
                let updated = if self.ctrl_held {
                    let new_right = (sel.right + dx)
                        .clamp(sel.left + MIN_SELECTION_PX, self.virtual_bounds.right);
                    let new_bottom = (sel.bottom + dy)
                        .clamp(sel.top + MIN_SELECTION_PX, self.virtual_bounds.bottom);
                    PixelRect::new(sel.left, sel.top, new_right, new_bottom)
                } else {
                    let w = sel.width();
                    let h = sel.height();
                    let min_x = self.virtual_bounds.left;
                    let max_x = (self.virtual_bounds.right - w).max(min_x);
                    let min_y = self.virtual_bounds.top;
                    let max_y = (self.virtual_bounds.bottom - h).max(min_y);
                    let nx = (sel.left + dx).clamp(min_x, max_x);
                    let ny = (sel.top + dy).clamp(min_y, max_y);
                    PixelRect::new(nx, ny, nx + w, ny + h)
                };
                if updated != sel {
                    self.selection = Some(updated);
                    fx.dirty = true;
                }
            }
        }
    }

    fn on_key_up(&mut self, vk: u16, mods: Modifiers, fx: &mut SessionEffects) {
        if is_space_vk(vk) {
            self.space_held = false;
        } else if is_shift_vk(vk) {
            self.key_shift_held = false;
            self.shift_held = mods.shift;
            if self.phase == SessionPhase::Hover && !self.blocks_toggled && !self.shift_held {
                self.blocks_stack.clear();
                self.blocks_level_idx = 0;
                if let Some((hr, hs)) = self.coarse_target_with_shape_at(self.cursor.0, self.cursor.1) {
                    self.hover_rect = Some(hr);
                    self.hover_shape = hs;
                } else {
                    self.hover_rect = None;
                    self.hover_shape = None;
                }
                fx.dirty = true;
            }
        } else if is_alt_vk(vk) {
            self.key_alt_held = false;
            self.alt_held = mods.alt;
        } else if is_ctrl_vk(vk) {
            self.key_ctrl_held = false;
            self.ctrl_held = mods.ctrl;
        }
        self.sync_modifiers(mods);
    }

    fn active_commit_rect(&self) -> Option<PixelRect> {
        match self.phase {
            SessionPhase::Adjusting => self.selection,
            SessionPhase::Hover => self
                .hover_rect
                .or_else(|| self.current_monitor().map(|d| d.desk)),
            _ => None,
        }
    }

    fn compute_cursor_style(&self) -> CursorStyle {
        match self.phase {
            SessionPhase::Hover => {
                if self
                    .pill_layout
                    .is_some_and(|pl| pl.contains_point(self.cursor.0, self.cursor.1))
                {
                    CursorStyle::Arrow
                } else {
                    CursorStyle::Crosshair
                }
            }
            SessionPhase::Dragging => match self.drag {
                Some(DragKind::MoveSelection { .. }) => CursorStyle::Move,
                Some(DragKind::ResizeSelection { handle, .. }) => handle.cursor_style(),
                _ => CursorStyle::Crosshair,
            },
            SessionPhase::Adjusting => {
                if let Some(sel) = self.selection {
                    let scale = self
                        .monitor_at(self.cursor.0, self.cursor.1)
                        .map(|d| d.scale)
                        .unwrap_or(1.0);
                    if let Some(handle) =
                        hit_test_resize_handle(sel, self.cursor.0, self.cursor.1, scale)
                    {
                        return handle.cursor_style();
                    }
                    if sel.contains(self.cursor.0, self.cursor.1) {
                        return CursorStyle::Move;
                    }
                }
                CursorStyle::Crosshair
            }
            _ => CursorStyle::Arrow,
        }
    }
}

/// Hit-tests the 8 resize handles around `sel` using a DPI-scaled grab radius (`>= 8 px`).
pub fn hit_test_resize_handle(
    sel: PixelRect,
    x: i32,
    y: i32,
    scale: f32,
) -> Option<ResizeHandle> {
    let radius = (8.0 * scale.max(1.0)).round() as i32;
    for handle in ResizeHandle::ALL {
        let (hx, hy) = handle.center_point(sel);
        if (x - hx).abs() <= radius && (y - hy).abs() <= radius {
            return Some(handle);
        }
    }
    None
}

fn is_shift_vk(vk: u16) -> bool {
    matches!(vk, VK_SHIFT | VK_LSHIFT | VK_RSHIFT)
}

fn is_ctrl_vk(vk: u16) -> bool {
    matches!(vk, VK_CONTROL | VK_LCONTROL | VK_RCONTROL)
}

fn is_alt_vk(vk: u16) -> bool {
    matches!(vk, VK_MENU | VK_LMENU | VK_RMENU)
}

fn is_space_vk(vk: u16) -> bool {
    vk == VK_SPACE
}

fn constrain_square(ax: i32, ay: i32, x: i32, y: i32) -> (i32, i32) {
    let dx = x - ax;
    let dy = y - ay;
    let side = dx.abs().max(dy.abs());
    let sx = if dx < 0 { -1 } else { 1 };
    let sy = if dy < 0 { -1 } else { 1 };
    (ax + sx * side, ay + sy * side)
}

fn normalize_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> PixelRect {
    PixelRect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
}

fn clamp_rect_to_bounds(r: PixelRect, bounds: PixelRect) -> Option<PixelRect> {
    if bounds.width() <= 0 || bounds.height() <= 0 {
        return Some(r);
    }
    let l = r.left.clamp(bounds.left, bounds.right);
    let t = r.top.clamp(bounds.top, bounds.bottom);
    let ri = r.right.clamp(bounds.left, bounds.right);
    let b = r.bottom.clamp(bounds.top, bounds.bottom);
    if ri > l && b > t {
        Some(PixelRect::new(l, t, ri, b))
    } else {
        None
    }
}

fn clamp_rect_to_bounds_allow_empty(r: PixelRect, bounds: PixelRect) -> Option<PixelRect> {
    if bounds.width() <= 0 || bounds.height() <= 0 {
        return Some(r);
    }
    Some(PixelRect::new(
        r.left.clamp(bounds.left, bounds.right),
        r.top.clamp(bounds.top, bounds.bottom),
        r.right.clamp(bounds.left, bounds.right),
        r.bottom.clamp(bounds.top, bounds.bottom),
    ))
}

fn enforce_min_rect(r: PixelRect, min_sz: i32, bounds: PixelRect) -> PixelRect {
    let mut l = r.left.clamp(bounds.left, bounds.right - min_sz);
    let mut t = r.top.clamp(bounds.top, bounds.bottom - min_sz);
    let mut ri = r.right.clamp(bounds.left + min_sz, bounds.right);
    let mut b = r.bottom.clamp(bounds.top + min_sz, bounds.bottom);
    if ri - l < min_sz {
        if l + min_sz <= bounds.right {
            ri = l + min_sz;
        } else {
            l = ri - min_sz;
        }
    }
    if b - t < min_sz {
        if t + min_sz <= bounds.bottom {
            b = t + min_sz;
        } else {
            t = b - min_sz;
        }
    }
    PixelRect::new(l, t, ri, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool::AdapterKey;
    use crate::native_gfx::display_map::Rotation;

    fn sample_displays() -> Vec<DisplayInfo> {
        vec![
            DisplayInfo {
                hmonitor: 101,
                desk: PixelRect::new(0, 0, 1920, 1080),
                work: PixelRect::new(0, 0, 1920, 1020),
                dpi: 96,
                scale: 1.0,
                text_scale: 1.0,
                rotation: Rotation::Deg0,
                adapter: AdapterKey(1),
                refresh_hz: 144.0,
            },
            DisplayInfo {
                hmonitor: 202,
                desk: PixelRect::new(1920, 0, 3360, 2560),
                work: PixelRect::new(1920, 0, 3360, 2500),
                dpi: 144,
                scale: 1.5,
                text_scale: 1.0,
                rotation: Rotation::Deg90,
                adapter: AdapterKey(1),
                refresh_hz: 60.0,
            },
        ]
    }

    fn sample_windows() -> Vec<WindowRectItem> {
        vec![
            // Higher-Z window partially overlapping the right edge of the lower-Z browser
            WindowRectItem {
                hwnd: 1,
                rect: PixelRect::new(700, 100, 1200, 700),
                corner_radius_px: 8.0,
                shape: WindowCaptureShape::uniform_radius(8.0),
                title: "TopWindow".to_string(),
                class_name: "Chrome_WidgetWin_1".to_string(),
            },
            // Lower-Z window behind it
            WindowRectItem {
                hwnd: 2,
                rect: PixelRect::new(100, 100, 900, 700),
                corner_radius_px: 8.0,
                shape: WindowCaptureShape::uniform_radius(8.0),
                title: "BackWindow".to_string(),
                class_name: "MozillaWindowClass".to_string(),
            },
        ]
    }

    fn start_region(after_select: &str) -> ShotSessionMachine {
        let mut m = ShotSessionMachine::new();
        m.begin(
            CaptureMode::Region,
            after_select,
            sample_displays(),
            sample_windows(),
            (300, 300),
        );
        m
    }

    #[test]
    fn lmb_drag_commits_copy_by_default_and_edit_when_configured() {
        let mut m = start_region("copy");
        assert_eq!(m.phase, SessionPhase::Hover);

        let fx1 = m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 100,
            y: 120,
            mods: Modifiers::default(),
        });
        assert!(!fx1.speculative_warm_editor);
        assert_eq!(m.phase, SessionPhase::Dragging);

        m.handle_input(SessionInput::CursorMove {
            x: 420,
            y: 360,
            mods: Modifiers::default(),
        });
        let fx2 = m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 420,
            y: 360,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx2.commit,
            Some((CommitAction::Copy, PixelRect::new(100, 120, 420, 360)))
        );

        // With after_select = "edit"
        let mut m_edit = start_region("edit");
        m_edit.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 50,
            y: 60,
            mods: Modifiers::default(),
        });
        let fx3 = m_edit.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 250,
            y: 260,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx3.commit,
            Some((CommitAction::Edit, PixelRect::new(50, 60, 250, 260)))
        );
    }

    #[test]
    fn rmb_drag_mid_drag_rmb_and_alt_release_all_commit_edit() {
        // 1. RMB drag
        let mut m = start_region("copy");
        let fx_down = m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Right,
            x: 100,
            y: 100,
            mods: Modifiers::default(),
        });
        assert!(fx_down.speculative_warm_editor);
        let fx_up = m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Right,
            x: 300,
            y: 250,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx_up.commit,
            Some((CommitAction::Edit, PixelRect::new(100, 100, 300, 250)))
        );

        // 2. RMB pressed mid-LMB drag (and released before LMB up)
        let mut m2 = start_region("copy");
        m2.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 10,
            y: 20,
            mods: Modifiers::default(),
        });
        m2.handle_input(SessionInput::CursorMove {
            x: 200,
            y: 220,
            mods: Modifiers::default(),
        });
        let fx_rmb = m2.handle_input(SessionInput::MouseDown {
            button: MouseButton::Right,
            x: 200,
            y: 220,
            mods: Modifiers::default(),
        });
        assert!(fx_rmb.speculative_warm_editor);
        // Releasing RMB must NOT finish the LMB drag early!
        let fx_rmb_up = m2.handle_input(SessionInput::MouseUp {
            button: MouseButton::Right,
            x: 200,
            y: 220,
            mods: Modifiers::default(),
        });
        assert!(fx_rmb_up.commit.is_none());
        assert_eq!(m2.phase, SessionPhase::Dragging);

        let fx_lmb_up = m2.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 210,
            y: 230,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx_lmb_up.commit,
            Some((CommitAction::Edit, PixelRect::new(10, 20, 210, 230)))
        );

        // 3. Alt held on LMB release
        let mut m3 = start_region("copy");
        m3.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 40,
            y: 50,
            mods: Modifiers::default(),
        });
        let fx_alt = m3.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 180,
            y: 190,
            mods: Modifiers {
                alt: true,
                ..Default::default()
            },
        });
        assert_eq!(
            fx_alt.commit,
            Some((CommitAction::Edit, PixelRect::new(40, 50, 180, 190)))
        );
    }

    #[test]
    fn click_without_drag_selects_trimmed_window_or_empty_monitor() {
        // Click at (300, 300) inside BackWindow [100..900, 100..700], whose right edge is
        // overlapped by higher-Z TopWindow [700..1200, 100..700] -> trimmed to [100..700, 100..700]!
        let mut m = start_region("copy");
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 300,
            y: 300,
            mods: Modifiers::default(),
        });
        let fx = m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 302, // < 4px movement
            y: 301,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx.commit,
            Some((CommitAction::Copy, PixelRect::new(100, 100, 700, 700)))
        );

        // Click on empty desktop on monitor 2 (2500, 1200) -> full monitor 2 rect
        let mut m2 = start_region("copy");
        m2.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 2500,
            y: 1200,
            mods: Modifiers::default(),
        });
        let fx2 = m2.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 2500,
            y: 1200,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx2.commit,
            Some((CommitAction::Copy, PixelRect::new(1920, 0, 3360, 2560)))
        );
    }

    #[test]
    fn space_moves_frame_and_shift_locks_square_during_drag() {
        let mut m = start_region("copy");
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 100,
            y: 100,
            mods: Modifiers::default(),
        });
        // Drag to (200, 150) with Shift -> square 100x100 => [100..200, 100..200]
        m.handle_input(SessionInput::CursorMove {
            x: 200,
            y: 150,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(m.selection, Some(PixelRect::new(100, 100, 200, 200)));

        // Hold Space and move (+30, +40) -> anchor moves to (130, 140), selection shifts!
        m.handle_input(SessionInput::KeyDown {
            vk: VK_SPACE,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::CursorMove {
            x: 230,
            y: 190,
            mods: Modifiers::default(),
        });
        assert_eq!(m.selection, Some(PixelRect::new(130, 140, 230, 190)));

        m.handle_input(SessionInput::KeyUp {
            vk: VK_SPACE,
            mods: Modifiers::default(),
        });
    }

    #[test]
    fn ctrl_release_enters_adjusting_with_handles_arrows_commit_and_esc_chain() {
        let mut m = start_region("copy");
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 200,
            y: 200,
            mods: Modifiers::default(),
        });
        let fx_adj = m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 500,
            y: 400,
            mods: Modifiers {
                ctrl: true,
                ..Default::default()
            },
        });
        assert!(fx_adj.commit.is_none());
        assert_eq!(m.phase, SessionPhase::Adjusting);
        assert_eq!(m.selection, Some(PixelRect::new(200, 200, 500, 400)));

        // Arrow right (+1), Shift+Down (+10)
        m.handle_input(SessionInput::KeyDown {
            vk: VK_RIGHT,
            mods: Modifiers::default(),
        });
        assert_eq!(m.selection, Some(PixelRect::new(201, 200, 501, 400)));
        m.handle_input(SessionInput::KeyDown {
            vk: VK_DOWN,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(m.selection, Some(PixelRect::new(201, 210, 501, 410)));

        // Ctrl+Right (+1 width), Ctrl+Shift+Down (+10 height)
        m.handle_input(SessionInput::KeyDown {
            vk: VK_RIGHT,
            mods: Modifiers {
                ctrl: true,
                ..Default::default()
            },
        });
        assert_eq!(m.selection, Some(PixelRect::new(201, 210, 502, 410)));
        m.handle_input(SessionInput::KeyDown {
            vk: VK_DOWN,
            mods: Modifiers {
                ctrl: true,
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(m.selection, Some(PixelRect::new(201, 210, 502, 420)));

        // Drag SE handle at (502, 420) to (600, 500)
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 502,
            y: 420,
            mods: Modifiers::default(),
        });
        assert_eq!(m.phase, SessionPhase::Dragging);
        m.handle_input(SessionInput::CursorMove {
            x: 600,
            y: 500,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 600,
            y: 500,
            mods: Modifiers::default(),
        });
        assert_eq!(m.phase, SessionPhase::Adjusting);
        assert_eq!(m.selection, Some(PixelRect::new(201, 210, 600, 500)));

        // Drag inside selection to move it
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 301,
            y: 310,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::CursorMove {
            x: 321,
            y: 340,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 321,
            y: 340,
            mods: Modifiers::default(),
        });
        assert_eq!(m.selection, Some(PixelRect::new(221, 240, 620, 530)));

        // First Esc deselects (returns to Hover, NOT cancelled!)
        let fx_esc1 = m.handle_input(SessionInput::KeyDown {
            vk: VK_ESCAPE,
            mods: Modifiers::default(),
        });
        assert!(!fx_esc1.cancelled);
        assert_eq!(m.phase, SessionPhase::Hover);
        assert_eq!(m.selection, None);

        // Second Esc cancels session!
        let fx_esc2 = m.handle_input(SessionInput::KeyDown {
            vk: VK_ESCAPE,
            mods: Modifiers::default(),
        });
        assert!(fx_esc2.cancelled);
        assert_eq!(m.phase, SessionPhase::Cancelled);
    }

    #[test]
    fn adjusting_shortcuts_enter_ctrl_c_double_click_e_ctrl_s() {
        let enter_adjust = || {
            let mut m = start_region("copy");
            m.handle_input(SessionInput::MouseDown {
                button: MouseButton::Left,
                x: 100,
                y: 100,
                mods: Modifiers::default(),
            });
            m.handle_input(SessionInput::MouseUp {
                button: MouseButton::Left,
                x: 400,
                y: 300,
                mods: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            });
            m
        };
        let expected = PixelRect::new(100, 100, 400, 300);

        let mut m1 = enter_adjust();
        assert_eq!(
            m1.handle_input(SessionInput::KeyDown {
                vk: VK_RETURN,
                mods: Modifiers::default(),
            })
            .commit,
            Some((CommitAction::Copy, expected))
        );

        let mut m2 = enter_adjust();
        assert_eq!(
            m2.handle_input(SessionInput::KeyDown {
                vk: VK_C,
                mods: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            })
            .commit,
            Some((CommitAction::Copy, expected))
        );

        let mut m3 = enter_adjust();
        assert_eq!(
            m3.handle_input(SessionInput::DoubleClick {
                x: 250,
                y: 200,
                mods: Modifiers::default(),
            })
            .commit,
            Some((CommitAction::Copy, expected))
        );

        let mut m4 = enter_adjust();
        assert_eq!(
            m4.handle_input(SessionInput::KeyDown {
                vk: VK_E,
                mods: Modifiers::default(),
            })
            .commit,
            Some((CommitAction::Edit, expected))
        );

        let mut m5 = enter_adjust();
        assert_eq!(
            m5.handle_input(SessionInput::KeyDown {
                vk: VK_S,
                mods: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            })
            .commit,
            Some((CommitAction::Save, expected))
        );
    }

    #[test]
    fn shift_and_pill_blocks_mode_cycles_up_to_8_levels_with_wheel() {
        let mut m = start_region("copy");
        // Shift down activates blocks mode & requests lazy monitor readback
        let fx_shift = m.handle_input(SessionInput::KeyDown {
            vk: VK_SHIFT,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert!(m.blocks_active());
        assert_eq!(fx_shift.need_blocks_for_monitor, Some(101));

        // Feed 10 synthetic nested levels -> capped at MAX_LEVELS (8)
        let levels: Vec<PixelRect> = (1..=10)
            .map(|i| PixelRect::new(300 - i * 10, 300 - i * 10, 300 + i * 10, 300 + i * 10))
            .collect();
        assert!(m.apply_block_levels(101, levels));
        assert_eq!(m.blocks_level_count(), blocks::MAX_LEVELS);
        assert_eq!(m.blocks_level_index(), 0);
        assert_eq!(m.hover_rect, Some(PixelRect::new(290, 290, 310, 310)));

        // Wheel up steps outward through levels 1..7, clamped at 7
        for expected_idx in 1..=7 {
            m.handle_input(SessionInput::Wheel {
                delta: 120,
                x: 300,
                y: 300,
                mods: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            });
            assert_eq!(m.blocks_level_index(), expected_idx);
        }
        // Extra wheel up stays clamped at 7
        m.handle_input(SessionInput::Wheel {
            delta: 120,
            x: 300,
            y: 300,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(m.blocks_level_index(), 7);

        // Wheel down shrinks inward to 6
        m.handle_input(SessionInput::Wheel {
            delta: -120,
            x: 300,
            y: 300,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(m.blocks_level_index(), 6);

        // Click commits that exact block level!
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 300,
            y: 300,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        let fx_click = m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 300,
            y: 300,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert_eq!(
            fx_click.commit,
            Some((CommitAction::Copy, PixelRect::new(230, 230, 370, 370)))
        );
    }

    #[test]
    fn idle_top_pill_hit_testing_and_f_fullscreen_shortcut() {
        let mut m = start_region("copy");
        let pl = PillLayout {
            hmonitor: 101,
            pill_rect: PixelRect::new(700, 16, 1220, 60),
            blocks_rect: PixelRect::new(706, 20, 860, 56),
            full_rect: PixelRect::new(866, 20, 1050, 56),
            close_rect: PixelRect::new(1056, 20, 1214, 56),
        };
        m.set_pill_layout(Some(pl));

        // Hover over «Блоки» -> cursor becomes Arrow & hovered_pill_button set
        let fx_hov = m.handle_input(SessionInput::CursorMove {
            x: 750,
            y: 36,
            mods: Modifiers::default(),
        });
        assert_eq!(m.hovered_pill_button, Some(PillButton::Blocks));
        assert_eq!(fx_hov.cursor_style, CursorStyle::Arrow);

        // Click «Блоки» toggles blocks mode without starting a drag!
        let fx_blk = m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 750,
            y: 36,
            mods: Modifiers::default(),
        });
        assert!(m.blocks_active());
        assert_eq!(m.phase, SessionPhase::Hover);
        assert_eq!(fx_blk.need_blocks_for_monitor, Some(101));

        // Click «Закрыть» cancels cleanly
        let fx_close = m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 1100,
            y: 36,
            mods: Modifiers::default(),
        });
        assert!(fx_close.cancelled);
        assert_eq!(m.phase, SessionPhase::Cancelled);

        // F shortcut captures full cursor monitor (monitor 2 when cursor is on monitor 2)
        let mut m2 = start_region("copy");
        m2.handle_input(SessionInput::CursorMove {
            x: 2400,
            y: 800,
            mods: Modifiers::default(),
        });
        let fx_f = m2.handle_input(SessionInput::KeyDown {
            vk: VK_F,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx_f.commit,
            Some((CommitAction::Copy, PixelRect::new(1920, 0, 3360, 2560)))
        );
    }

    #[test]
    fn direct_capture_modes_monitor_and_window_commit_immediately() {
        let mut m = ShotSessionMachine::new();
        let fx_mon = m.begin(
            CaptureMode::Monitor,
            "copy",
            sample_displays(),
            sample_windows(),
            (2200, 400),
        );
        assert_eq!(
            fx_mon.commit,
            Some((CommitAction::Copy, PixelRect::new(1920, 0, 3360, 2560)))
        );

        let fx_win = m.begin(
            CaptureMode::Window,
            "edit",
            sample_displays(),
            sample_windows(),
            (300, 300),
        );
        assert_eq!(
            fx_win.commit,
            Some((CommitAction::Edit, PixelRect::new(100, 100, 700, 700)))
        );
    }

    #[test]
    fn all_eight_resize_handles_hit_test_and_preserve_opposite_anchor() {
        let mut m = start_region("copy");
        let orig = PixelRect::new(200, 200, 500, 400);
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: orig.left,
            y: orig.top,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: orig.right,
            y: orig.bottom,
            mods: Modifiers {
                ctrl: true,
                ..Default::default()
            },
        });
        assert_eq!(m.phase, SessionPhase::Adjusting);

        for handle in ResizeHandle::ALL {
            let (hx, hy) = handle.center_point(orig);
            assert_eq!(hit_test_resize_handle(orig, hx, hy, 1.0), Some(handle));

            // Reset selection to orig before testing each handle drag
            m.selection = Some(orig);
            m.phase = SessionPhase::Adjusting;

            let fx_down = m.handle_input(SessionInput::MouseDown {
                button: MouseButton::Left,
                x: hx,
                y: hy,
                mods: Modifiers::default(),
            });
            assert_eq!(fx_down.cursor_style, handle.cursor_style());
            assert_eq!(m.phase, SessionPhase::Dragging);

            m.handle_input(SessionInput::CursorMove {
                x: hx + 20,
                y: hy + 15,
                mods: Modifiers::default(),
            });
            m.handle_input(SessionInput::MouseUp {
                button: MouseButton::Left,
                x: hx + 20,
                y: hy + 15,
                mods: Modifiers::default(),
            });
            assert_eq!(m.phase, SessionPhase::Adjusting);
            let next = m.selection.unwrap();
            assert!(next.width() >= MIN_SELECTION_PX && next.height() >= MIN_SELECTION_PX);
            if !handle.moves_left() {
                assert_eq!(next.left, orig.left, "left unexpectedly moved for {handle:?}");
            }
            if !handle.moves_right() {
                assert_eq!(next.right, orig.right, "right unexpectedly moved for {handle:?}");
            }
            if !handle.moves_top() {
                assert_eq!(next.top, orig.top, "top unexpectedly moved for {handle:?}");
            }
            if !handle.moves_bottom() {
                assert_eq!(
                    next.bottom, orig.bottom,
                    "bottom unexpectedly moved for {handle:?}"
                );
            }
        }
    }

    #[test]
    fn real_blocks_frame_integration_detects_bordered_panel_and_commits_on_click() {
        // Synthesize a 400x300 dark monitor BGRA frame with a bright card [80..260, 60..200]
        let (w, h) = (400u32, 300u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let inside = (80..260).contains(&x) && (60..200).contains(&y);
                let val = if inside { 180u8 } else { 24u8 };
                let off = ((y * w + x) * 4) as usize;
                bgra[off] = val;
                bgra[off + 1] = val;
                bgra[off + 2] = val;
                bgra[off + 3] = 255;
            }
        }
        let frame = BlocksFrame::new(w, h, bgra);

        let disp = vec![DisplayInfo {
            hmonitor: 77,
            desk: PixelRect::new(1000, 500, 1400, 800),
            work: PixelRect::new(1000, 500, 1400, 760),
            dpi: 96,
            scale: 1.0,
            text_scale: 1.0,
            rotation: Rotation::Deg0,
            adapter: AdapterKey(1),
            refresh_hz: 60.0,
        }];

        let mut m = ShotSessionMachine::new();
        m.begin(CaptureMode::Region, "copy", disp.clone(), Vec::new(), (1170, 630));
        m.handle_input(SessionInput::KeyDown {
            vk: VK_SHIFT,
            mods: Modifiers {
                shift: true,
                ..Default::default()
            },
        });
        assert!(m.blocks_active());
        assert!(m.apply_blocks_from_frame(77, disp[0].desk, &frame));
        assert!(m.blocks_level_count() >= 1);

        // Inner detected block should closely match desktop rect [1080..1260, 560..700]
        let detected = m.hover_rect.expect("detected block rect");
        assert!((detected.left - 1080).abs() <= 4, "left={}", detected.left);
        assert!((detected.top - 560).abs() <= 4, "top={}", detected.top);
        assert!((detected.right - 1260).abs() <= 4, "right={}", detected.right);
        assert!((detected.bottom - 700).abs() <= 4, "bottom={}", detected.bottom);
    }

    #[test]
    fn swallowed_key_modifiers_survive_empty_cursor_polls_and_drive_shortcuts() {
        let mut m = start_region("copy");
        // Shift down from hook, followed by CursorMove with empty OS async mods:
        // shift_held and blocks_active must remain true until Shift KeyUp.
        m.handle_input(SessionInput::KeyDown {
            vk: VK_LSHIFT,
            mods: Modifiers::default(),
        });
        assert!(m.shift_held);
        assert!(m.blocks_active());
        m.handle_input(SessionInput::CursorMove {
            x: 320,
            y: 260,
            mods: Modifiers::default(),
        });
        assert!(m.shift_held, "cursor poll with empty mods must not clobber key-held Shift");
        assert!(m.blocks_active());

        // Release Shift -> clears shift_held cleanly
        m.handle_input(SessionInput::KeyUp {
            vk: VK_LSHIFT,
            mods: Modifiers::default(),
        });
        assert!(!m.shift_held);
        assert!(!m.blocks_active());

        // Ctrl down via hook (empty mods on mouse events) -> drag enters Adjusting, Shift+Right moves 10px, Ctrl+C commits Copy
        m.handle_input(SessionInput::KeyDown {
            vk: VK_LCONTROL,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::MouseDown {
            button: MouseButton::Left,
            x: 200,
            y: 200,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::MouseUp {
            button: MouseButton::Left,
            x: 350,
            y: 320,
            mods: Modifiers::default(),
        });
        assert_eq!(m.phase, SessionPhase::Adjusting);
        m.handle_input(SessionInput::KeyUp {
            vk: VK_LCONTROL,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::KeyDown {
            vk: VK_LSHIFT,
            mods: Modifiers::default(),
        });
        m.handle_input(SessionInput::KeyDown {
            vk: VK_RIGHT,
            mods: Modifiers::default(),
        });
        assert_eq!(m.selection, Some(PixelRect::new(210, 200, 360, 320)));
        m.handle_input(SessionInput::KeyUp {
            vk: VK_LSHIFT,
            mods: Modifiers::default(),
        });

        m.handle_input(SessionInput::KeyDown {
            vk: VK_LCONTROL,
            mods: Modifiers::default(),
        });
        let fx_copy = m.handle_input(SessionInput::KeyDown {
            vk: VK_C,
            mods: Modifiers::default(),
        });
        assert_eq!(
            fx_copy.commit,
            Some((CommitAction::Copy, PixelRect::new(210, 200, 360, 320)))
        );
    }
}
