//! Platform layer: capturing, the tray icon, hotkeys and the selection overlay. On Windows this
//! is raw Win32 without an extra runtime (`win`); macOS and Linux share `desktop`. The editor,
//! the settings and everything else in `src` are the same everywhere.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod desktop;
#[cfg(not(windows))]
pub use desktop::*;

/// What Blink can do on this system. The interface leaves out what it cannot.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    /// Screen recording.
    pub record: bool,
    /// Scrolling captures: an app may turn the mouse wheel over another window.
    pub scrolling: bool,
    /// Blink knows where the windows are, to capture one with a click.
    pub windows: bool,
    /// Also the panes inside a window (Ctrl+click).
    pub panes: bool,
    /// Hotkeys: Blink registers them. `false` when the desktop hands them out itself and has
    /// no way for Blink to ask.
    pub hotkeys: bool,
    /// A hotkey can be taken from another app (keyboard hook).
    pub force_hotkeys: bool,
    /// The pointer in a screenshot.
    pub pointer: bool,
    /// Screenshots of HDR screens.
    pub hdr: bool,
    /// Dragging a screenshot out of the editor into another app.
    pub drag_out: bool,
    /// See-through pins.
    pub opacity: bool,
}

impl Caps {
    #[cfg(any(windows, test))]
    const ALL: Caps = Caps {
        record: true,
        scrolling: true,
        windows: true,
        panes: true,
        hotkeys: true,
        force_hotkeys: true,
        pointer: true,
        hdr: true,
        drag_out: true,
        opacity: true,
    };
}

pub fn caps() -> Caps {
    #[cfg(any(windows, test))]
    return Caps::ALL;
    #[cfg(not(any(windows, test)))]
    desktop::system_caps()
}

/// What `Blink --capture <kind>` captures. The tray process does the capture: a running
/// one is asked to, otherwise Blink starts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum CaptureKind {
    Region,
    Window,
    Screen,
    Screens,
    Scrolling,
    Text,
    Record,
    Last,
}

impl CaptureKind {
    pub const ALL: [CaptureKind; 8] = [
        CaptureKind::Region,
        CaptureKind::Window,
        CaptureKind::Screen,
        CaptureKind::Screens,
        CaptureKind::Scrolling,
        CaptureKind::Text,
        CaptureKind::Record,
        CaptureKind::Last,
    ];

    /// The word on the command line.
    pub fn name(self) -> &'static str {
        match self {
            CaptureKind::Region => "region",
            CaptureKind::Window => "window",
            CaptureKind::Screen => "screen",
            CaptureKind::Screens => "screens",
            CaptureKind::Scrolling => "scrolling",
            CaptureKind::Text => "text",
            CaptureKind::Record => "record",
            CaptureKind::Last => "last",
        }
    }

    /// The kind after `--capture`; without one, a region. `None` for an unknown word.
    pub fn parse(arg: Option<&str>) -> Option<CaptureKind> {
        match arg {
            None => Some(CaptureKind::Region),
            Some(a) => {
                let a = a.trim().to_ascii_lowercase();
                Self::ALL.into_iter().find(|k| k.name() == a)
            }
        }
    }

    /// Sent as the `WPARAM` of the capture request. 0 (what older senders send) is a region.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn code(self) -> usize {
        self as usize + 1
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn from_code(code: usize) -> CaptureKind {
        code.checked_sub(1).and_then(|i| Self::ALL.get(i).copied()).unwrap_or(CaptureKind::Region)
    }

    /// The words for an error message: `region, window, ..., last`.
    pub fn names_list() -> String {
        Self::ALL.map(|k| k.name()).join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::CaptureKind;

    #[test]
    fn capture_kind_parses_and_round_trips() {
        assert_eq!(CaptureKind::parse(None), Some(CaptureKind::Region));
        assert_eq!(CaptureKind::parse(Some("Screen")), Some(CaptureKind::Screen));
        assert_eq!(CaptureKind::parse(Some(" last ")), Some(CaptureKind::Last));
        assert_eq!(CaptureKind::parse(Some("everything")), None);
        for k in CaptureKind::ALL {
            assert_eq!(CaptureKind::parse(Some(k.name())), Some(k));
            assert_eq!(CaptureKind::from_code(k.code()), k);
        }
        assert_eq!(CaptureKind::from_code(0), CaptureKind::Region);
        assert_eq!(CaptureKind::from_code(999), CaptureKind::Region);
    }
}

/// Work area of the monitor under the cursor, in physical pixels, plus its scale factor.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct MonitorInfo {
    pub work_left: i32,
    pub work_top: i32,
    pub work_width: i32,
    pub work_height: i32,
    pub scale: f32,
}
