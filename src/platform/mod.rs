//! Platform layer. Capturing, the tray icon, hotkeys and the selection overlay are
//! Windows-only (raw Win32, no extra runtime). The editor and settings UI are portable,
//! which also lets them be developed and tested on other systems.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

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
    pub fn code(self) -> usize {
        self as usize + 1
    }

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
