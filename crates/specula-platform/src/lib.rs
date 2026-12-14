//! Specula platform layer: native windows and input events (keyboard, mouse, touch/pen pointers),
//! gamepads ([`gamepad`], XInput loaded at runtime), key names ([`keys`]) and the system timer's
//! resolution ([`timer`]; the only crate that declares `winmm`), and another process's window as
//! a live check meets it ([`probe`]; the only crate that declares `gdi32`). Mapping input onto
//! game actions is `specula-input`'s job.
//!
//! Windows first (raw Win32 via `#[link(kind = "raw-dylib")]`, no import libraries); Linux and
//! macOS backends come later behind this same API. On other platforms `Window::new` returns
//! `PlatformError` so the rest of the workspace still compiles and headless code still runs.

use std::ffi::c_void;
use std::fmt;

mod decode;
pub mod gamepad;
pub mod keys;
pub mod probe;
pub mod textinput;
pub mod timer;
#[cfg(windows)]
mod win32;

pub use gamepad::{DeadZones, GamepadButton, GamepadEvent, GamepadState, Gamepads, RawGamepad, MAX_GAMEPADS};
#[cfg(windows)]
use win32 as imp;

/// How a native window is presented on its display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowMode {
    /// Standard captioned, framed desktop window.
    #[default]
    Windowed,
    /// Borderless window covering the current monitor's full bounds without exclusive Z-order lock.
    Borderless,
    /// Full-monitor borderless presentation promoted to topmost (DirectFlip on Win10/11).
    Fullscreen,
}

impl WindowMode {
    pub const ALL: [WindowMode; 3] = [WindowMode::Windowed, WindowMode::Borderless, WindowMode::Fullscreen];

    pub fn name(self) -> &'static str {
        match self {
            WindowMode::Windowed => "windowed",
            WindowMode::Borderless => "borderless",
            WindowMode::Fullscreen => "fullscreen",
        }
    }

    pub fn parse(s: &str) -> Option<WindowMode> {
        match s {
            "windowed" => Some(WindowMode::Windowed),
            "borderless" => Some(WindowMode::Borderless),
            "fullscreen" => Some(WindowMode::Fullscreen),
            _ => None,
        }
    }
}

/// Platform-independent outer window rectangle in desktop virtual pixels (origin top-left).
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[cfg(any(windows, test))]
impl WindowRect {
    /// Builds a positive-sized rectangle from `(left, top, right, bottom)` bounds.
    pub(crate) fn from_bounds(left: i32, top: i32, right: i32, bottom: i32) -> WindowRect {
        WindowRect {
            x: left,
            y: top,
            width: (right.saturating_sub(left)).max(1),
            height: (bottom.saturating_sub(top)).max(1),
        }
    }

    /// Clamps a saved windowed rectangle into `work` (the monitor's work area) so restoring after
    /// monitor or resolution changes never strands the window off-screen.
    pub(crate) fn restore_to_work_area(self, work_left: i32, work_top: i32, work_right: i32, work_bottom: i32) -> WindowRect {
        let mut width = self.width.max(1);
        let mut height = self.height.max(1);
        let work_w = work_right.saturating_sub(work_left);
        let work_h = work_bottom.saturating_sub(work_top);
        if work_w <= 0 || work_h <= 0 {
            return WindowRect { x: self.x, y: self.y, width, height };
        }
        width = width.min(work_w);
        height = height.min(work_h);
        let max_x = work_right.saturating_sub(width).max(work_left);
        let max_y = work_bottom.saturating_sub(height).max(work_top);
        WindowRect {
            x: self.x.clamp(work_left, max_x),
            y: self.y.clamp(work_top, max_y),
            width,
            height,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowDesc {
    pub title: String,
    /// Client-area size in physical pixels.
    pub width: u32,
    pub height: u32,
    /// Hidden windows still have a valid surface handle (useful for tests).
    pub visible: bool,
    pub resizable: bool,
    /// Whether showing the window makes it the active one (it takes the keyboard). `false`: it
    /// is shown behind the other windows, and the window the human is in keeps the keyboard and
    /// stays in front: for an engine that an agent or a script starts on a machine someone is
    /// using.
    pub activate: bool,
}

impl Default for WindowDesc {
    fn default() -> Self {
        WindowDesc { title: "Specula".into(), width: 1280, height: 720, visible: true, resizable: true, activate: true }
    }
}

/// Native handles for creating a GPU surface. On Windows: `HINSTANCE` and `HWND`.
#[derive(Clone, Copy, Debug)]
pub struct RawWindow {
    pub hinstance: *mut c_void,
    pub hwnd: *mut c_void,
}

// SAFETY: the handles are plain identifiers, not pointers this crate dereferences. A render thread
// may hold them while another thread owns and pumps the `Window`: surface creation, presentation and
// `client_size_of` are valid from any thread on Win32.
unsafe impl Send for RawWindow {}
// SAFETY: as above; sharing the identifiers grants no access by itself.
unsafe impl Sync for RawWindow {}

/// Client-area size of a window from **any** thread (e.g. a render thread presenting to a window
/// that another thread pumps). `(0, 0)` if the window no longer exists or there is no backend.
pub fn client_size_of(raw: RawWindow) -> (u32, u32) {
    #[cfg(windows)]
    {
        win32::client_size_of(raw.hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        (0, 0)
    }
}

/// The operating system's UI scale for the monitor showing `raw` (Windows: its DPI / 96, so 1.5
/// at 150%), from **any** thread. It changes when the window moves to another monitor or the
/// player changes the setting: ask again now and then. `None` when the window is gone or there
/// is no backend.
pub fn os_scale_of(raw: RawWindow) -> Option<f32> {
    #[cfg(windows)]
    {
        win32::dpi_of(raw.hwnd).map(|d| d as f32 / 96.0)
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        None
    }
}

/// The monitor showing a window, as the operating system reports it: its native size in physical
/// pixels, its raw pixel density (from the monitor's own description of its panel, EDID; `None`
/// when it gives none, as projectors and some TVs don't) and whether the machine has a built-in
/// touch screen. A game reads the panel's physical size from it (handheld profiles: a 7" panel
/// wants larger text than a 27" one at the same resolution).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub size: [u32; 2],
    pub raw_dpi: Option<f32>,
    pub touch: bool,
}

impl Monitor {
    /// The panel's diagonal in inches, when its density is known.
    pub fn diagonal_in(&self) -> Option<f32> {
        let dpi = self.raw_dpi.filter(|d| d.is_finite() && *d >= 20.0)?;
        let (w, h) = (self.size[0] as f32, self.size[1] as f32);
        Some((w * w + h * h).sqrt() / dpi)
    }
}

/// The monitor showing `raw` (the nearest one), from **any** thread: see [`Monitor`]. `None` when
/// there is no backend. Like the OS scale it can change (the window moves): ask again now and then.
pub fn monitor_of(raw: RawWindow) -> Option<Monitor> {
    #[cfg(windows)]
    {
        win32::monitor_of(raw.hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        None
    }
}

/// The refresh rate, in Hz, of the display showing `raw` (the nearest one), from **any** thread.
/// `None` when the driver doesn't say or there is no backend. Variable-refresh displays report
/// their highest rate. It can change (the window moves to another display): ask again now and then.
pub fn refresh_rate_of(raw: RawWindow) -> Option<f64> {
    #[cfg(windows)]
    {
        win32::refresh_rate_of(raw.hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw;
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// What produced a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerKind {
    /// Reserved for backends that report the mouse as a pointer (Win32 reports it through the
    /// `Mouse*` events instead).
    Mouse,
    Touch,
    Pen,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// User clicked close (or Alt+F4). The window stays open until dropped.
    CloseRequested,
    /// New client size in physical pixels (0×0 when minimized).
    Resized {
        width: u32,
        height: u32,
    },
    Focused(bool),
    /// `code` is the platform virtual-key code (Win32 `VK_*`); `repeat` for auto-repeat.
    KeyDown {
        code: u32,
        repeat: bool,
    },
    KeyUp {
        code: u32,
    },
    /// Text input (one Unicode scalar), after keyboard layout processing.
    Char(char),
    /// Client-area pixels, origin top-left.
    MouseMove {
        x: i32,
        y: i32,
    },
    MouseDown {
        button: MouseButton,
        x: i32,
        y: i32,
    },
    MouseUp {
        button: MouseButton,
        x: i32,
        y: i32,
    },
    /// Wheel notches; positive = away from the user.
    MouseWheel {
        delta: f32,
    },
    /// A touch contact or pen tip touched down. `id` is stable for the contact's lifetime and may
    /// be reused afterwards. Client-area pixels, origin top-left. Touch and pen input is reported
    /// only through `Pointer*` events (Win32 does not also synthesise mouse events for it); the
    /// mouse keeps using the `Mouse*` events.
    PointerDown {
        id: u32,
        kind: PointerKind,
        x: i32,
        y: i32,
    },
    /// A contact that is down moved.
    PointerMove {
        id: u32,
        kind: PointerKind,
        x: i32,
        y: i32,
    },
    /// A contact lifted normally.
    PointerUp {
        id: u32,
        kind: PointerKind,
        x: i32,
        y: i32,
    },
    /// A contact ended abnormally (palm rejection, capture lost): treat as lifted, but don't act
    /// on it (no tap).
    PointerCancel {
        id: u32,
        kind: PointerKind,
    },
    /// An IME composition so far (shown at the caret, not yet text) and its caret, in bytes into
    /// `text` (see [`textinput`]).
    ImeComposition {
        text: String,
        caret: u32,
    },
    /// The IME's result. Its characters follow as `Char` events (insert those); this only says
    /// the composition shown at the caret is done.
    ImeCommit(String),
    /// The composition closed (committed or cancelled).
    ImeEnd,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformError {
    pub message: String,
    /// OS error code (Win32 `GetLastError`) when available.
    pub os_code: Option<u32>,
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.os_code {
            Some(code) => write!(f, "{} (OS error {code})", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for PlatformError {}

/// A native top-level window. Not `Send`: create, pump and drop it on one thread.
///
/// Win32 notes: `Resized` is reported only when the size actually changes (the initial size may
/// be reported once while the window is created); `Char` carries text only — control characters
/// (Enter, Backspace, Tab, Esc, Ctrl+letter) are left to `KeyDown`. Alt or F10 alone does not
/// enter the system-menu loop; Alt+F4 and Alt+Space keep their usual meaning.
pub struct Window {
    inner: imp::Window,
    _not_send: std::marker::PhantomData<*mut c_void>,
}

impl Window {
    /// Creates the window. The process is made per-monitor-DPI-aware (v2) on first use so sizes are
    /// physical pixels.
    ///
    /// Each side must be `1..=32767`; the OS may still enforce a minimum width for captioned
    /// windows, so check [`Window::client_size`] for very small requests.
    pub fn new(desc: &WindowDesc) -> Result<Window, PlatformError> {
        Ok(Window { inner: imp::Window::new(desc)?, _not_send: std::marker::PhantomData })
    }

    /// Non-blocking: drain pending OS messages and return the events they produced, in order.
    pub fn poll_events(&mut self) -> Vec<Event> {
        self.inner.poll_events()
    }

    pub fn raw(&self) -> RawWindow {
        self.inner.raw()
    }

    /// Current client-area size in physical pixels.
    pub fn client_size(&self) -> (u32, u32) {
        self.inner.client_size()
    }

    pub fn set_title(&mut self, title: &str) {
        self.inner.set_title(title)
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.inner.set_visible(visible)
    }

    /// Current presentation mode (`Windowed`, `Borderless`, or `Fullscreen`).
    pub fn window_mode(&self) -> WindowMode {
        self.inner.window_mode()
    }

    /// Switches between windowed, borderless, and fullscreen presentation live, saving and
    /// restoring the windowed outer rectangle when leaving and returning to `Windowed`.
    pub fn set_window_mode(&mut self, mode: WindowMode) -> Result<(), PlatformError> {
        self.inner.set_window_mode(mode)
    }

    /// Where the text caret is (client pixels, its top-left and height): the IME puts its
    /// composition and candidate windows there. A no-op where there is no IME.
    pub fn set_ime_position(&mut self, x: i32, y: i32, height: i32) {
        self.inner.set_ime_position(x, y, height)
    }
}

/// Backend for platforms without a native implementation yet: `Window` is uninhabited.
#[cfg(not(windows))]
mod imp {
    use crate::{Event, PlatformError, RawWindow, WindowDesc, WindowMode};

    pub(crate) enum Window {}

    impl Window {
        pub(crate) fn new(_desc: &WindowDesc) -> Result<Window, PlatformError> {
            Err(PlatformError {
                message: format!(
                    "specula-platform: native windows are unsupported on this platform ({}); only Windows (Win32) is implemented",
                    std::env::consts::OS
                ),
                os_code: None,
            })
        }

        pub(crate) fn poll_events(&mut self) -> Vec<Event> {
            match *self {}
        }

        pub(crate) fn raw(&self) -> RawWindow {
            match *self {}
        }

        pub(crate) fn client_size(&self) -> (u32, u32) {
            match *self {}
        }

        pub(crate) fn set_title(&mut self, _title: &str) {
            match *self {}
        }

        pub(crate) fn set_visible(&mut self, _visible: bool) {
            match *self {}
        }

        pub(crate) fn window_mode(&self) -> WindowMode {
            match *self {}
        }

        pub(crate) fn set_window_mode(&mut self, _mode: WindowMode) -> Result<(), PlatformError> {
            Err(PlatformError {
                message: format!(
                    "specula-platform: window mode switching is unsupported on this platform ({}); only Windows (Win32) is implemented",
                    std::env::consts::OS
                ),
                os_code: None,
            })
        }

        pub(crate) fn set_ime_position(&mut self, _x: i32, _y: i32, _height: i32) {
            match *self {}
        }
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::{Monitor, WindowMode, WindowRect};

    #[test]
    fn a_panels_diagonal_comes_from_its_density() {
        // A Steam Deck LCD: 1280x800 at about 216 dpi is a 7" panel.
        let deck = Monitor { size: [1280, 800], raw_dpi: Some(216.0), touch: true };
        assert!((deck.diagonal_in().unwrap() - 6.99).abs() < 0.05, "{:?}", deck.diagonal_in());
        // No density, or a nonsense one: unknown.
        assert_eq!(Monitor { raw_dpi: None, ..deck }.diagonal_in(), None);
        assert_eq!(Monitor { raw_dpi: Some(f32::NAN), ..deck }.diagonal_in(), None);
        assert_eq!(Monitor { raw_dpi: Some(0.0), ..deck }.diagonal_in(), None);
    }

    #[test]
    fn window_mode_names_round_trip() {
        assert_eq!(WindowMode::default(), WindowMode::Windowed);
        for mode in WindowMode::ALL {
            assert_eq!(WindowMode::parse(mode.name()), Some(mode));
        }
        assert_eq!(WindowMode::parse("windowed"), Some(WindowMode::Windowed));
        assert_eq!(WindowMode::parse("borderless"), Some(WindowMode::Borderless));
        assert_eq!(WindowMode::parse("fullscreen"), Some(WindowMode::Fullscreen));
        assert_eq!(WindowMode::parse("exclusive"), None);
        assert_eq!(WindowMode::parse("Windowed"), None);
        assert_eq!(WindowMode::parse(""), None);
    }

    #[test]
    fn window_rect_bounds_and_restore_clamp_to_work_area() {
        // Primary 1080p monitor and secondary negative-origin monitor.
        assert_eq!(WindowRect::from_bounds(0, 0, 1920, 1080), WindowRect { x: 0, y: 0, width: 1920, height: 1080 });
        assert_eq!(WindowRect::from_bounds(-1280, 0, 0, 800), WindowRect { x: -1280, y: 0, width: 1280, height: 800 });
        // Degenerate / inverted bounds clamp to at least 1x1.
        assert_eq!(WindowRect::from_bounds(100, 100, 100, 50), WindowRect { x: 100, y: 100, width: 1, height: 1 });
        // Normal restore inside the work area preserves exact position and size.
        let saved = WindowRect { x: 120, y: 80, width: 1280, height: 720 };
        assert_eq!(saved.restore_to_work_area(0, 0, 1920, 1040), saved);
        // Saved off-screen (disconnected second monitor) slides cleanly into the work area.
        let off = WindowRect { x: 2500, y: -400, width: 1280, height: 720 };
        assert_eq!(off.restore_to_work_area(0, 0, 1920, 1040), WindowRect { x: 640, y: 0, width: 1280, height: 720 });
        // Saved larger than target display (moving from 4K to 800p handheld) clamps to fit.
        let huge = WindowRect { x: 40, y: 40, width: 2560, height: 1440 };
        assert_eq!(huge.restore_to_work_area(0, 0, 1280, 760), WindowRect { x: 0, y: 0, width: 1280, height: 760 });
    }
}
