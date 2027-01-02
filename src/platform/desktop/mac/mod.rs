//! macOS: Core Graphics for the screen, AppKit for the windows, Vision for text.
//!
//! macOS asks the user before an app may see the screen or scroll a page. Blink asks for that
//! when it needs it, and says what to do (`Blocked`).

mod app;
mod install;
mod ocr;

pub use app::run;
pub use install::{autostart_by_default, install_update, register_app, set_autostart, update_target};
pub use ocr::ocr_engine;

use super::desk::{place_at_logical, place_scaled, rect_to_desk, Desk, IRect, Place, Screen, Win};
use super::notice::{Act, Notice};
use super::shoot::Blocked;
use crate::i18n::t;
use crate::platform::Caps;
use image::RgbaImage;
use objc2::rc::Retained;
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSCursor, NSMenu, NSMenuItem,
    NSRunningApplication, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics as cg;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSUserDefaults};
use std::ffi::{c_void, OsStr};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS};
use winit::window::{Window, WindowAttributes};

/// The bundle identifier in `packaging/mac/Info.plist`.
pub const APP_ID: &str = "io.github.blink_screenshot.Blink";

pub fn init_process() {}

pub fn helper(_cmd: &str, _args: &[String]) -> Option<Result<(), String>> {
    None
}

#[cfg_attr(test, allow(dead_code))]
pub fn system_caps() -> Caps {
    Caps {
        record: false,
        scrolling: true,
        windows: true,
        panes: false,
        hotkeys: true,
        force_hotkeys: false,
        pointer: true,
        hdr: false,
        drag_out: false,
        opacity: true,
    }
}

// ---- the screen -----------------------------------------------------------------------------

/// Where each screen is, in points from the top left of the first one.
fn displays() -> Vec<(u32, CGRect)> {
    let mut ids = [0u32; 16];
    let mut n = 0;
    // SAFETY: `ids` has room for the number of displays that is passed.
    let e = unsafe { cg::CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut n) };
    if e != cg::CGError::Success {
        return Vec::new();
    }
    ids[..n as usize].iter().map(|&id| (id, cg::CGDisplayBounds(id))).collect()
}

pub fn places() -> Result<Vec<Place>, String> {
    let list: Vec<_> = displays()
        .into_iter()
        .map(|(id, b)| {
            let mode = cg::CGDisplayCopyDisplayMode(id);
            let px = cg::CGDisplayMode::pixel_width(mode.as_deref());
            let density = if px > 0 { px as f64 / b.size.width.max(1.0) } else { 1.0 };
            let size = ((b.size.width * density).round() as u32, (b.size.height * density).round() as u32);
            ([b.origin.x, b.origin.y, b.size.width, b.size.height], size, density as f32, id)
        })
        .collect();
    let mut places = place_scaled(&list);
    if places.is_empty() {
        return Err("There is no screen.".into());
    }
    without_menu_bar_and_dock(&mut places);
    Ok(places)
}

/// AppKit knows the part of a screen without the menu bar and the Dock. It counts from the
/// bottom left of the first screen, and only answers on the main thread.
fn without_menu_bar_and_dock(places: &mut [Place]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let height = cg::CGDisplayBounds(cg::CGMainDisplayID()).size.height;
    for s in NSScreen::screens(mtm).iter() {
        let (f, v) = (s.frame(), s.visibleFrame());
        let top = height - f.origin.y - f.size.height;
        let same = |p: &&mut Place| (p.logical[0] - f.origin.x).abs() < 1.0 && (p.logical[1] - top).abs() < 1.0;
        let Some(p) = places.iter_mut().find(same) else { continue };
        let (l, t) = p.to_desk(v.origin.x, height - v.origin.y - v.size.height);
        let (r, b) = p.to_desk(v.origin.x + v.size.width, height - v.origin.y);
        let work = IRect::from_ltrb(l, t, r, b).intersect(&p.rect);
        if !work.is_empty() {
            p.work = work;
        }
    }
}

fn mouse() -> Option<CGPoint> {
    let e = cg::CGEvent::new(None)?;
    Some(cg::CGEvent::location(Some(&e)))
}

pub fn cursor(places: &[Place]) -> Option<(i32, i32)> {
    let m = mouse()?;
    Some(place_at_logical(places, m.x, m.y)?.to_desk(m.x, m.y))
}

/// The picture of the mouse pointer and where it is.
pub fn pointer() -> Option<(RgbaImage, i32, i32)> {
    let places = places().ok()?;
    let m = mouse()?;
    let p = place_at_logical(&places, m.x, m.y)?;
    #[allow(deprecated)] // There is nothing else that tells what the pointer looks like.
    let cursor = NSCursor::currentSystemCursor()?;
    let (image, hot) = (cursor.image(), cursor.hotSpot());
    let size = image.size();
    let d = p.density();
    let (w, h) = ((size.width * d).round(), (size.height * d).round());
    if !(1.0..=1024.0).contains(&w) || !(1.0..=1024.0).contains(&h) {
        return None;
    }
    // Asking for it this large picks the sharp version on a Retina screen.
    let mut want = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h));
    // SAFETY: the rectangle lives through the call; no context and no hints.
    let pic = unsafe { image.CGImageForProposedRect_context_hints(&mut want, None, None) }?;
    let mut img = to_rgba(&pic, w as u32, h as u32, true)?;
    for px in img.pixels_mut() {
        let a = px.0[3] as u32;
        for c in &mut px.0[..3] {
            *c = (*c as u32 * 255).checked_div(a).map_or(0, |v| v.min(255) as u8);
        }
    }
    let (x, y) = p.to_desk(m.x - hot.x, m.y - hot.y);
    Some((img, x, y))
}

/// Draws a system picture at `w` x `h` in plain sRGB. With `alpha` the colours are premultiplied.
fn to_rgba(pic: &cg::CGImage, w: u32, h: u32, alpha: bool) -> Option<RgbaImage> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let kind = if alpha { cg::CGImageAlphaInfo::PremultipliedLast } else { cg::CGImageAlphaInfo::NoneSkipLast };
    // SAFETY: a name that is part of the system.
    let space = cg::CGColorSpace::with_name(Some(unsafe { cg::kCGColorSpaceSRGB }))?;
    let info = kind.0 | cg::CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: `px` is as large as these sizes say and outlives the context.
    let ctx = unsafe {
        cg::CGBitmapContextCreate(
            px.as_mut_ptr() as *mut c_void,
            w as usize,
            h as usize,
            8,
            w as usize * 4,
            Some(&space),
            info,
        )
    }?;
    let all = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
    cg::CGContext::draw_image(Some(&ctx), all, Some(pic));
    drop(ctx);
    if !alpha {
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    RgbaImage::from_raw(w, h, px)
}

/// One screen, as it looks now.
fn picture(p: &Place) -> Option<RgbaImage> {
    let (w, h) = (p.rect.w as u32, p.rect.h as u32);
    #[allow(deprecated)] // Its successor (ScreenCaptureKit) needs macOS 14 and a second permission.
    let direct = cg::CGDisplayCreateImage(p.id).and_then(|i| to_rgba(&i, w, h, false));
    direct.or_else(|| {
        // The tool of macOS itself, for the day the call above is gone.
        let n = displays().iter().position(|d| d.0 == p.id)? + 1;
        let file = crate::imageio::temp_raw_path().with_extension("png");
        let mut c = Command::new("/usr/sbin/screencapture");
        c.args(["-x", "-t", "png", "-D", &n.to_string()]).arg(&file);
        let done = c.stdin(Stdio::null()).status().is_ok_and(|s| s.success());
        let img = done.then(|| image::open(&file).ok()).flatten().map(|i| i.into_rgba8());
        std::fs::remove_file(&file).ok();
        img.filter(|i| i.dimensions() == (w, h))
    })
}

pub fn grab() -> Result<Desk, Blocked> {
    if !cg::CGPreflightScreenCaptureAccess() {
        // Puts Blink in the list of the settings, and the first time shows a question of macOS.
        cg::CGRequestScreenCaptureAccess();
        return Err(Blocked {
            text: t("macOS asks for your permission: switch Blink on under Screen & System Audio Recording, then let macOS reopen Blink.").into(),
            act: Some(Act::ScreenAccess),
        });
    }
    let places = places().map_err(Blocked::new)?;
    // All at the same moment, as far as possible.
    let screens: Option<Vec<Screen>> = std::thread::scope(|s| {
        let jobs: Vec<_> = places.iter().map(|p| s.spawn(move || picture(p))).collect();
        places.iter().zip(jobs).map(|(p, j)| Some(Screen { place: *p, img: j.join().ok().flatten()? })).collect()
    });
    screens.and_then(Desk::new).ok_or_else(|| Blocked::new("macOS gave no picture of the screen."))
}

/// A window as the window server lists it.
struct Listed {
    id: u32,
    pid: i32,
    app: Option<String>,
    /// In points.
    frame: CGRect,
}

/// The ordinary windows on the screen that are not Blink's overlay, from front to back.
fn listed() -> Vec<Listed> {
    let which = cg::CGWindowListOption::OptionOnScreenOnly | cg::CGWindowListOption::ExcludeDesktopElements;
    let Some(all) = cg::CGWindowListCopyWindowInfo(which, 0) else { return Vec::new() };
    let me = std::process::id() as i32;
    let mut out = Vec::new();
    for i in 0..all.len() {
        // SAFETY: this list holds dictionaries with text keys; `all` keeps them alive.
        let d: &CFDictionary<CFString, CFType> =
            unsafe { &*(all.value_at_index(i as isize) as *const CFDictionary<CFString, CFType>) };
        let number = |key: &CFString| d.get(key).and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_f64());
        // SAFETY: names that are part of the system.
        let (id, layer, alpha, pid, name, bounds) = unsafe {
            (
                number(cg::kCGWindowNumber),
                number(cg::kCGWindowLayer),
                number(cg::kCGWindowAlpha),
                number(cg::kCGWindowOwnerPID),
                d.get(cg::kCGWindowOwnerName).and_then(|v| v.downcast::<CFString>().ok()).map(|s| s.to_string()),
                d.get(cg::kCGWindowBounds).and_then(|v| v.downcast::<CFDictionary>().ok()),
            )
        };
        let (Some(id), Some(pid), Some(bounds)) = (id, pid, bounds) else { continue };
        // The Dock, the menu bar and menus are on higher layers than windows and palettes.
        if !(0.0..20.0).contains(&layer.unwrap_or(0.0)) || alpha.unwrap_or(1.0) < 0.05 || pid as i32 == me {
            continue;
        }
        let mut frame = CGRect::default();
        // SAFETY: fills in the rectangle from the dictionary.
        if !unsafe { cg::CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut frame) } {
            continue;
        }
        if frame.size.width < 24.0 || frame.size.height < 24.0 {
            continue;
        }
        out.push(Listed { id: id as u32, pid: pid as i32, app: name, frame });
    }
    out
}

fn to_win(places: &[Place], l: &Listed) -> Option<Win> {
    let f = l.frame;
    let rect = rect_to_desk(places, f.origin.x, f.origin.y, f.size.width, f.size.height)?;
    Some(Win { rect, app: l.app.clone(), id: l.id as u64 })
}

pub fn windows(places: &[Place]) -> Vec<Win> {
    listed().iter().filter_map(|l| to_win(places, l)).collect()
}

fn front_app() -> Option<Retained<NSRunningApplication>> {
    NSWorkspace::sharedWorkspace().frontmostApplication()
}

fn pid_of(app: &NSRunningApplication) -> i32 {
    // SAFETY: a property that is a pid_t.
    unsafe { msg_send![app, processIdentifier] }
}

/// The window being worked in. A menu of the menu bar leaves it in front, so `raise` has nothing
/// to do here.
pub fn active_window(_raise: bool) -> Option<Win> {
    let places = places().ok()?;
    let list = listed();
    let front = front_app().map(|a| pid_of(&a));
    let of_front = list.iter().find(|l| Some(l.pid) == front);
    to_win(&places, of_front.or(list.first())?)
}

/// A desk position in points, for a window of Blink.
pub fn to_points(p: &Place, x: i32, y: i32) -> (f32, f32) {
    let (x, y) = p.to_logical(x, y);
    (x as f32, y as f32)
}

// ---- scrolling ------------------------------------------------------------------------------------

pub fn scroll_access() -> Result<(), Blocked> {
    if cg::CGPreflightPostEventAccess() || cg::CGRequestPostEventAccess() {
        return Ok(());
    }
    Err(Blocked {
        text: t("To scroll the page for you, Blink needs your permission: switch Blink on under Accessibility, then try again.").into(),
        act: Some(Act::InputAccess),
    })
}

extern "C" {
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

pub struct ScrollHost {
    rect: IRect,
    place: Place,
}

pub fn scroll_host(rect: IRect, places: &[Place]) -> Option<ScrollHost> {
    let (x, y) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
    let place = *places.iter().find(|p| p.rect.contains(x, y))?;
    Some(ScrollHost { rect: rect.intersect(&place.rect), place })
}

impl crate::scroll::Host for ScrollHost {
    fn grab(&mut self) -> Option<RgbaImage> {
        let (r, p) = (self.rect, &self.place);
        let (w, h) = (r.w as u32, r.h as u32);
        let d = p.density();
        // In points, from the top left of this screen.
        let part = CGRect::new(
            CGPoint::new((r.x - p.rect.x) as f64 / d, (r.y - p.rect.y) as f64 / d),
            CGSize::new(r.w as f64 / d, r.h as f64 / d),
        );
        #[allow(deprecated)]
        let pic = cg::CGDisplayCreateImageForRect(p.id, part);
        let exact =
            |i: &cg::CGImage| (cg::CGImage::width(Some(i)), cg::CGImage::height(Some(i))) == (w as usize, h as usize);
        if let Some(i) = pic.filter(|i| exact(i)) {
            return to_rgba(&i, w, h, false);
        }
        let all = picture(p)?;
        Some(image::imageops::crop_imm(&all, (r.x - p.rect.x) as u32, (r.y - p.rect.y) as u32, w, h).to_image())
    }

    fn wheel(&mut self, notches: i32) {
        // A mouse wheel: in pixels, so every app scrolls the same distance.
        const NOTCH: i32 = 40;
        let down = notches.signum() * NOTCH;
        for _ in 0..notches.abs() {
            let e = cg::CGEvent::new_scroll_wheel_event2(None, cg::CGScrollEventUnit::Pixel, 1, down, 0, 0);
            cg::CGEvent::post(cg::CGEventTapLocation::HIDEventTap, e.as_deref());
        }
    }

    fn park_pointer(&mut self) {
        // Near the right edge, in the middle: over the page, seldom over a link.
        let r = self.rect;
        let (x, y) = self.place.to_logical(r.right() - (r.w / 20).clamp(4, 40), r.y + r.h / 2);
        cg::CGWarpMouseCursorPosition(CGPoint::new(x, y));
        // Without this macOS ignores the mouse for a moment after moving the pointer.
        // SAFETY: as Core Graphics declares it.
        unsafe { CGAssociateMouseAndMouseCursorPosition(1) };
    }

    fn escape_pressed(&mut self) -> bool {
        const ESCAPE: u16 = 53;
        cg::CGEventSource::key_state(cg::CGEventSourceStateID::CombinedSessionState, ESCAPE)
    }
}

// ---- the overlay -----------------------------------------------------------------------------------

/// The app that was in front before the overlay.
static BEFORE: AtomicI32 = AtomicI32::new(0);

pub fn overlay_event_loop<T: 'static>(builder: &mut EventLoopBuilder<T>) {
    BEFORE.store(front_app().map_or(0, |a| pid_of(&a)), Ordering::Relaxed);
    // No icon in the Dock and no menu bar: the overlay is not an app to switch to.
    builder.with_activation_policy(ActivationPolicy::Accessory).with_default_menu(false);
}

pub fn overlay_window(attrs: WindowAttributes, place: &Place, _el: &ActiveEventLoop) -> WindowAttributes {
    use winit::dpi::{LogicalPosition, LogicalSize};
    let [x, y, w, h] = place.logical;
    attrs
        .with_position(LogicalPosition::new(x, y))
        .with_inner_size(LogicalSize::new(w, h))
        .with_has_shadow(false)
        .with_accepts_first_mouse(true)
        .with_visible(false)
}

/// On every space, over the menu bar, the Dock and apps that fill the screen.
fn above_everything(w: &NSWindow) {
    const SCREEN_SAVER: isize = 1000;
    w.setLevel(SCREEN_SAVER);
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// The window of a winit window or an eframe window.
fn ns_window(handle: raw_window_handle::RawWindowHandle) -> Option<Retained<NSWindow>> {
    let raw_window_handle::RawWindowHandle::AppKit(h) = handle else { return None };
    // SAFETY: the handle of a window that is there, used on the main thread.
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Brings Blink in front with the keyboard.
fn activate() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    #[allow(deprecated)] // `activate` only asks, and there is no window yet to ask for.
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// Gives the keyboard back to the app that had it when dropped.
pub struct OverlayGuard {
    first: Option<Retained<NSWindow>>,
    tries: u32,
}

pub fn overlay_shown(windows: &[&Window], desk: &Desk, first: usize) -> OverlayGuard {
    use raw_window_handle::HasWindowHandle;
    let height = cg::CGDisplayBounds(cg::CGMainDisplayID()).size.height;
    let mut front = None;
    for (i, (w, s)) in windows.iter().zip(&desk.screens).enumerate() {
        let Some(ns) = w.window_handle().ok().and_then(|h| ns_window(h.as_raw())) else { continue };
        above_everything(&ns);
        // Exactly over the screen: macOS likes to keep windows below the menu bar.
        let [x, y, w, h] = s.place.logical;
        ns.setFrame_display(NSRect::new(NSPoint::new(x, height - y - h), NSSize::new(w, h)), false);
        ns.orderFrontRegardless();
        if i == first {
            front = Some(ns);
        }
    }
    activate();
    if let Some(w) = &front {
        w.makeKeyAndOrderFront(None);
    }
    OverlayGuard { first: front, tries: 40 }
}

impl OverlayGuard {
    /// After every frame: Blink may become the active app a little later.
    pub fn drawn(&mut self, focused: bool) {
        if !focused && self.tries > 0 {
            self.tries -= 1;
            activate();
            if let Some(w) = &self.first {
                w.makeKeyAndOrderFront(None);
            }
        }
    }
}

impl Drop for OverlayGuard {
    fn drop(&mut self) {
        if let Some(w) = &self.first {
            w.orderOut(None);
        }
        let pid = BEFORE.load(Ordering::Relaxed);
        if pid != 0 && pid != std::process::id() as i32 {
            // SAFETY: looks up a running app by its number; there may be none.
            let app: Option<Retained<NSRunningApplication>> =
                unsafe { msg_send![objc2::class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid] };
            if let Some(app) = app {
                app.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        }
    }
}

// ---- Blink's other windows --------------------------------------------------------------------------

/// For the editor, the settings and so on: an app with an icon in the Dock. The tray process,
/// the overlay and the small windows have none.
pub fn window_setup(options: &mut eframe::NativeOptions) {
    options.event_loop_builder = Some(Box::new(|b| {
        // Without the menu of winit: its Quit would close a window without asking to save.
        // `window_keys` has the keys instead.
        b.with_activation_policy(ActivationPolicy::Regular).with_default_menu(false);
    }));
}

/// The menu bar of a window: without a menu of its own it keeps showing that of another app.
fn app_menu() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        return;
    }
    let (bar, menu, item) = (NSMenu::new(mtm), NSMenu::new(mtm), NSMenuItem::new(mtm));
    for (title, action, key) in [(t("Hide"), sel!(hide:), "h"), (t("Close"), sel!(performClose:), "w")] {
        let (title, key) = (NSString::from_str(title), NSString::from_str(key));
        // SAFETY: both are actions of AppKit itself, which every app and window answers to.
        unsafe { menu.addItemWithTitle_action_keyEquivalent(&title, Some(action), &key) };
    }
    item.setSubmenu(Some(&menu));
    bar.addItem(&item);
    app.setMainMenu(Some(&bar));
}

/// Blink starts as an app without a menu bar. One that gets windows later only has its own shown
/// when the menu bar is drawn anew. False: not yet, it is not the active app.
fn show_menu_bar() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return true };
    let app = NSApplication::sharedApplication(mtm);
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        return true;
    }
    if !app.isActive() {
        return false;
    }
    NSMenu::setMenuBarVisible(false, mtm);
    NSMenu::setMenuBarVisible(true, mtm);
    true
}

/// The keys every Mac window has. Small windows, like a pin, have no menu bar to get them from.
pub fn window_keys(ctx: &eframe::egui::Context) {
    app_menu();
    let start = std::time::Instant::now();
    let shown = std::sync::atomic::AtomicBool::new(false);
    use eframe::egui::{Key, Modifiers, ViewportCommand};
    ctx.on_begin_pass(
        "mac keys",
        std::sync::Arc::new(move |ui: &mut eframe::egui::Ui| {
            let ctx = ui.ctx().clone();
            if !shown.load(std::sync::atomic::Ordering::Relaxed) {
                let late = start.elapsed().as_millis() > 250;
                shown.store(late && show_menu_bar(), std::sync::atomic::Ordering::Relaxed);
                ctx.request_repaint_after(std::time::Duration::from_millis(260));
            }
            if std::env::var_os("BLINK_DEBUG").is_some() {
                let (e, v) = ctx.input(|i| (i.events.clone(), i.viewport().events.clone()));
                let keys: Vec<_> = e
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            eframe::egui::Event::Key { .. }
                                | eframe::egui::Event::Copy
                                | eframe::egui::Event::WindowFocused(_)
                        )
                    })
                    .collect();
                let active = MainThreadMarker::new().map(|m| NSApplication::sharedApplication(m).isActive());
                eprintln!("{:?} {keys:?} {v:?} active {active:?}", start.elapsed());
            }
            let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
            if pressed(Key::W) || pressed(Key::Q) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            if pressed(Key::M) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            if pressed(Key::H) {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).hide(None);
                }
            }
        }),
    );
}

/// For pins, menus and cards.
pub fn small_window(options: &mut eframe::NativeOptions) {
    // A card that appears does not take the keyboard from what the user is doing.
    let active = options.viewport.active != Some(false);
    options.event_loop_builder = Some(Box::new(move |b| {
        b.with_activation_policy(ActivationPolicy::Accessory)
            .with_default_menu(false)
            .with_activate_ignoring_other_apps(active);
    }));
}

/// Menus and cards: above other windows, also where an app fills the screen.
pub fn float_window(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::HasWindowHandle;
    const POP_UP_MENU: isize = 101;
    let Some(w) = cc.window_handle().ok().and_then(|h| ns_window(h.as_raw())) else { return };
    w.setLevel(POP_UP_MENU);
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    w.orderFrontRegardless();
}

/// The bottom right of the screen without the Dock, for a card.
pub fn card_corner() -> Option<eframe::egui::Pos2> {
    let places = places().ok()?;
    let at = cursor(&places).and_then(|(x, y)| places.iter().find(|p| p.rect.contains(x, y)));
    let p = at.or(places.first())?;
    let (x, y) = to_points(p, p.work.right(), p.work.bottom());
    Some(eframe::egui::pos2(x, y))
}

/// The view of an eframe window, for `take_focus` and `set_opacity`.
pub fn window_id(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as isize),
        _ => None,
    }
}

fn window_of(view: isize) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    // SAFETY: from `window_id`, for a window that is still open, on the main thread.
    unsafe { (view as *const NSView).as_ref() }?.window()
}

/// Brings a window of Blink to the front, with the keyboard.
pub fn take_focus(window: isize) {
    activate();
    if let Some(w) = window_of(window) {
        w.makeKeyAndOrderFront(None);
    }
}

pub fn set_opacity(window: isize, alpha: u8) {
    if let Some(w) = window_of(window) {
        w.setAlphaValue(alpha as f64 / 255.0);
    }
}

// ---- the system ---------------------------------------------------------------------------------------

/// Blink shows its own card: the notifications of macOS need an app that Apple knows.
pub fn notify(_n: &Notice) -> Option<Option<Act>> {
    None
}

fn start(args: &[&OsStr]) {
    let mut c = Command::new("/usr/bin/open");
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// Opens a folder, a file or a web address with its own app.
pub fn open(what: &OsStr) {
    start(&[what]);
}

pub fn show_in_folder(file: &Path) {
    start(&["-R".as_ref(), file.as_os_str()]);
}

pub fn uses_light_theme() -> bool {
    let key = NSString::from_str("AppleInterfaceStyle");
    !NSUserDefaults::standardUserDefaults().stringForKey(&key).is_some_and(|s| s.to_string() == "Dark")
}

/// A page of System Settings.
fn settings(page: &str) {
    open(format!("x-apple.systempreferences:{page}").as_ref());
}

pub fn open_keyboard_settings() {
    settings("com.apple.preference.keyboard?Shortcuts");
}

/// Vision reads the languages of macOS: the page with those.
pub fn open_language_settings() {
    settings("com.apple.Localization");
}

/// Whether the user lets Blink see the screen.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScreenAccess {
    NotNeeded,
    Allowed,
    Denied,
}

pub fn screen_access() -> ScreenAccess {
    if cg::CGPreflightScreenCaptureAccess() {
        ScreenAccess::Allowed
    } else {
        ScreenAccess::Denied
    }
}

pub fn open_screen_access() {
    cg::CGRequestScreenCaptureAccess();
    settings("com.apple.preference.security?Privacy_ScreenCapture");
}

pub fn open_input_access() {
    settings("com.apple.preference.security?Privacy_Accessibility");
}
