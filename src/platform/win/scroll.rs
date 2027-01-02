//! Scrolling capture on Windows: the wheel, the pointer and the grabs for `crate::scroll`.
//!
//! Frames are never tone mapped for HDR screens (the experimental setting): reading the
//! screen as HDR for every scroll step would make each step much slower.

use super::capture::{grab_rgba, IRect};
use crate::config::Config;
use crate::scroll::Host;
use image::RgbaImage;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SetCursorPos, WHEEL_DELTA};

struct Area(IRect);

impl Host for Area {
    fn grab(&mut self) -> Option<RgbaImage> {
        grab_rgba(self.0, false)
    }

    fn wheel(&mut self, notches: i32) {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: (notches * WHEEL_DELTA as i32) as _,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// Near the right edge (scrollbar area) to avoid hover effects.
    fn park_pointer(&mut self) {
        let r = self.0;
        unsafe {
            SetCursorPos(r.right() - (r.w / 4).min(30), r.y + r.h / 2);
        }
    }

    fn escape_pressed(&mut self) -> bool {
        unsafe { (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) != 0 }
    }
}

pub fn capture(rect: IRect, cfg: &Config) -> Option<RgbaImage> {
    crate::scroll::capture(&mut Area(rect), rect.w, rect.h, cfg)
}
