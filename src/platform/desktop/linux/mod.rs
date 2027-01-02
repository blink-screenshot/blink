//! Linux: X11 directly, Wayland through the desktop portals.
//!
//! Wayland does not let an app look at the screen, place windows, listen to keys or send mouse
//! input. Blink asks the desktop for what it does allow (a screenshot, shortcuts), and leaves
//! out the rest (`system_caps`).

mod clip;
mod install;
mod keys;
mod notify;
mod ocr;
mod portal;
mod tray;
mod wayland;
mod x11;

pub use clip::{copy_extract, copy_image, copy_text};
pub use install::{autostart_by_default, install_update, register_app, set_autostart, update_target};
pub use notify::notify;
pub use ocr::{ocr_engine, open_language_settings};
pub use tray::run;

use super::desk::{Desk, IRect, Place, Win};
use super::shoot::Blocked;
use crate::platform::Caps;
use image::RgbaImage;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::window::{Window, WindowAttributes};

/// What the desktop knows Blink by: the name of its `.desktop` file.
pub const APP_ID: &str = "io.github.blink_screenshot.Blink";

/// Whether this is a Wayland session (X11 apps may run in it too).
pub fn on_wayland() -> bool {
    static W: OnceLock<bool> = OnceLock::new();
    *W.get_or_init(|| std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()))
}

pub fn init_process() {
    // Every window at the scale the desktop asks for (as GTK and Qt do), instead of one guessed
    // from the size of the screen in millimeters.
    const SCALE: &str = "WINIT_X11_SCALE_FACTOR";
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os(SCALE).is_none() {
        if let Some(x) = x11::get() {
            std::env::set_var(SCALE, x.scale().to_string());
        }
    }
}

pub fn helper(cmd: &str, args: &[String]) -> Option<Result<(), String>> {
    match cmd {
        "--hold-clipboard" => Some(clip::hold(args.get(1)?, Path::new(args.get(2)?))),
        _ => None,
    }
}

#[cfg_attr(test, allow(dead_code))]
pub fn system_caps() -> Caps {
    static CAPS: OnceLock<Caps> = OnceLock::new();
    *CAPS.get_or_init(|| {
        let x = !on_wayland();
        Caps {
            record: false,
            scrolling: x && x11::get().is_some_and(x11::X::can_scroll),
            windows: x,
            panes: false,
            hotkeys: x || portal::has_shortcuts(),
            force_hotkeys: false,
            pointer: x,
            hdr: false,
            drag_out: false,
            opacity: x11::get().is_some_and(x11::X::composited),
        }
    })
}

// ---- the screen -----------------------------------------------------------------------------

pub fn places() -> Result<Vec<Place>, String> {
    if on_wayland() {
        return wayland::places();
    }
    x11::get().ok_or("There is no X server or Wayland compositor.")?.places().map_err(|e| e.to_string())
}

/// Where the mouse is. Wayland does not tell.
pub fn cursor(_places: &[Place]) -> Option<(i32, i32)> {
    if on_wayland() {
        return None;
    }
    x11::get()?.cursor()
}

/// The picture of the mouse pointer and where it is.
pub fn pointer() -> Option<(RgbaImage, i32, i32)> {
    if on_wayland() {
        return None;
    }
    x11::get()?.pointer()
}

pub fn grab() -> Result<Desk, Blocked> {
    if on_wayland() {
        return portal::grab();
    }
    x11::get().ok_or_else(|| Blocked::new("There is no X server or Wayland compositor."))?.grab()
}

pub fn windows(_places: &[Place]) -> Vec<Win> {
    if on_wayland() {
        return Vec::new();
    }
    x11::get().map(|x| x.windows()).unwrap_or_default()
}

pub fn active_window(raise: bool) -> Option<Win> {
    if on_wayland() {
        return None;
    }
    x11::get()?.active_window(raise)
}

/// A desk position in points, for a window of Blink. Such windows are X11 windows, also in a
/// Wayland session (see [`small_window`]): a Wayland window cannot be placed.
pub fn to_points(p: &Place, x: i32, y: i32) -> (f32, f32) {
    let Some(server) = x11::get() else { return (0.0, 0.0) };
    let s = server.scale() as f64;
    let (x, y) = if on_wayland() {
        // The X server in a Wayland session has the same screens, maybe at another scale.
        let (lx, ly) = p.to_logical(x, y);
        let all = |list: Vec<Place>| {
            let [mut l, mut t, mut r, mut b] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for p in list {
                let [x, y, w, h] = p.logical;
                (l, t, r, b) = (l.min(x), t.min(y), r.max(x + w), b.max(y + h));
            }
            [l, t, (r - l).max(1.0), (b - t).max(1.0)]
        };
        let from = all(wayland::places().unwrap_or_default());
        let to = all(server.places().unwrap_or_default());
        (to[0] + (lx - from[0]) * to[2] / from[2], to[1] + (ly - from[1]) * to[3] / from[3])
    } else {
        (x as f64, y as f64)
    };
    ((x / s) as f32, (y / s) as f32)
}

// ---- scrolling ------------------------------------------------------------------------------------

/// Nothing to ask for on X11.
pub fn scroll_access() -> Result<(), Blocked> {
    Ok(())
}

pub struct ScrollHost(IRect);

pub fn scroll_host(rect: IRect, _places: &[Place]) -> Option<ScrollHost> {
    (!on_wayland() && x11::get().is_some()).then_some(ScrollHost(rect))
}

impl crate::scroll::Host for ScrollHost {
    fn grab(&mut self) -> Option<RgbaImage> {
        x11::get()?.grab_rect(self.0).ok()
    }
    fn wheel(&mut self, notches: i32) {
        if let Some(x) = x11::get() {
            x.wheel(notches);
        }
    }
    fn park_pointer(&mut self) {
        // Near the right edge, in the middle: over the page, seldom over a link.
        let r = self.0;
        if let Some(x) = x11::get() {
            x.move_pointer(r.right() - (r.w / 20).clamp(4, 40), r.y + r.h / 2);
        }
    }
    fn escape_pressed(&mut self) -> bool {
        const ESCAPE: u32 = 0xFF1B;
        x11::get().is_some_and(|x| x.key_down(ESCAPE))
    }
}

// ---- the overlay -----------------------------------------------------------------------------------

pub fn overlay_event_loop<T: 'static>(builder: &mut EventLoopBuilder<T>) {
    use winit::platform::{wayland::EventLoopBuilderExtWayland, x11::EventLoopBuilderExtX11};
    if on_wayland() {
        builder.with_wayland();
    } else {
        builder.with_x11();
    }
}

pub fn overlay_window(attrs: WindowAttributes, place: &Place, el: &ActiveEventLoop) -> WindowAttributes {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::platform::{wayland::MonitorHandleExtWayland, x11::WindowAttributesExtX11};
    if on_wayland() {
        let monitor = el.available_monitors().find(|m| MonitorHandleExtWayland::native_id(m) == place.id);
        let full = winit::window::Fullscreen::Borderless(monitor);
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, APP_ID, "");
        return attrs.with_fullscreen(Some(full));
    }
    // Outside the window manager: exactly over the screen, panels included.
    attrs
        .with_position(PhysicalPosition::new(place.rect.x, place.rect.y))
        .with_inner_size(PhysicalSize::new(place.rect.w as u32, place.rect.h as u32))
        .with_override_redirect(true)
}

/// Gives the overlay the keyboard, and gives it back when dropped.
pub struct OverlayGuard {
    ours: u32,
    before: Option<u32>,
    tries: u32,
}

pub fn overlay_shown(windows: &[&Window], _desk: &Desk, first: usize) -> OverlayGuard {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let id = |w: &Window| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    };
    let none = OverlayGuard { ours: 0, before: None, tries: 0 };
    if on_wayland() {
        return none;
    }
    let (Some(x), Some(ours)) = (x11::get(), windows.get(first).and_then(|w| id(w))) else { return none };
    for w in windows.iter().filter_map(|w| id(w)) {
        x.raise(w);
    }
    let before = x.focus().filter(|w| *w > 1);
    x.set_focus(ours);
    OverlayGuard { ours, before, tries: 40 }
}

impl OverlayGuard {
    /// After every frame: a window only takes the keyboard once it is on the screen.
    pub fn drawn(&mut self, focused: bool) {
        if !focused && self.tries > 0 {
            self.tries -= 1;
            if let Some(x) = x11::get() {
                x.set_focus(self.ours);
            }
        }
    }
}

impl Drop for OverlayGuard {
    fn drop(&mut self) {
        if let (Some(w), Some(x)) = (self.before, x11::get()) {
            x.set_focus(w);
        }
    }
}

// ---- Blink's other windows --------------------------------------------------------------------------

/// For every window: the icon and the name the desktop shows come from Blink's `.desktop` file.
pub fn window_setup(options: &mut eframe::NativeOptions) {
    options.viewport.app_id = Some(APP_ID.into());
}

/// For the windows that have to be somewhere, or on top (pins, menus, cards): an X11 window, also
/// in a Wayland session, when there is an X server.
pub fn small_window(options: &mut eframe::NativeOptions) {
    window_setup(options);
    if on_wayland() && x11::get().is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            winit::platform::x11::EventLoopBuilderExtX11::with_x11(b);
        }));
    }
}

pub fn float_window(_cc: &eframe::CreationContext<'_>) {}

/// The bottom right of the screen without panels, for a card.
pub fn card_corner() -> Option<eframe::egui::Pos2> {
    let places = places().ok()?;
    let at = cursor(&places).and_then(|(x, y)| places.iter().find(|p| p.rect.contains(x, y)));
    let p = at.or(places.first())?;
    let (x, y) = to_points(p, p.work.right(), p.work.bottom());
    Some(eframe::egui::pos2(x, y))
}

/// The X11 window of an eframe window, for `set_opacity`.
pub fn window_id(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as isize),
        RawWindowHandle::Xcb(h) => Some(h.window.get() as isize),
        _ => None,
    }
}

/// Brings a window of Blink to the front, with the keyboard.
pub fn take_focus(window: isize) {
    if let Some(x) = x11::get() {
        x.raise(window as u32);
        x.set_focus(window as u32);
    }
}

pub fn set_opacity(window: isize, alpha: u8) {
    if let Some(x) = x11::get() {
        x.set_opacity(window as u32, alpha);
    }
}

// ---- the desktop -------------------------------------------------------------------------------------

/// Starts a program of the system, without what an AppImage set for Blink itself.
fn system_command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if std::env::var_os("APPIMAGE").is_some() {
        for v in ["LD_LIBRARY_PATH", "APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
            c.env_remove(v);
        }
    }
    c
}

fn start(mut c: Command) -> bool {
    match c.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

/// Opens a folder, a file or a web address with its own app.
pub fn open(what: &OsStr) {
    let mut c = system_command("xdg-open");
    c.arg(what);
    start(c);
}

pub fn show_in_folder(file: &Path) {
    if !notify::show_in_file_manager(file) {
        if let Some(dir) = file.parent() {
            open(dir.as_os_str());
        }
    }
}

pub fn uses_light_theme() -> bool {
    !portal::prefers_dark()
}

pub fn open_keyboard_settings() {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let tries: &[(&str, &[&str])] = if desktop.contains("kde") {
        &[("systemsettings", &["kcm_keys"]), ("systemsettings5", &["kcm_keys"])]
    } else if desktop.contains("xfce") {
        &[("xfce4-keyboard-settings", &[])]
    } else if desktop.contains("cinnamon") {
        &[("cinnamon-settings", &["keyboard"])]
    } else if desktop.contains("mate") {
        &[("mate-keybinding-properties", &[])]
    } else {
        &[("gnome-control-center", &["keyboard"])]
    };
    for (program, args) in tries {
        let mut c = system_command(program);
        c.args(*args);
        if start(c) {
            return;
        }
    }
}

/// Whether the user lets Blink see the screen: something macOS keeps (see `mac`).
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScreenAccess {
    /// The system has no such setting.
    NotNeeded,
    Allowed,
    Denied,
}

pub fn screen_access() -> ScreenAccess {
    ScreenAccess::NotNeeded
}

/// Only macOS has these settings.
pub fn open_screen_access() {}
pub fn open_input_access() {}
