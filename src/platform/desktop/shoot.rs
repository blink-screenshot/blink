//! One capture, in a process of its own (`Blink --shoot <kind>`): freezes the screens, shows the
//! overlay when something has to be picked, and brings the result to the editor, the clipboard,
//! the screenshots folder or a pin.

use super::desk::{app_at, Desk, IRect};
use super::notice::{Act, Notice};
use super::overlay::{self, Options};
use super::{ipc, popup, spawn_self, sys, CaptureKind};
use crate::capture_bar::Mode;
use crate::config::{Config, LastCapture};
use crate::i18n::{t, tf};
use crate::imageio::{self, Pointer};
use crate::naming::Meta;
use crate::ocr::{self, OcrError};
use image::RgbaImage;
use std::sync::Arc;
use std::time::Duration;

/// How long a menu gets to disappear from the screen.
const AFTER_MENU: Duration = Duration::from_millis(280);

/// Why the screen could not be captured, and what to do about it.
#[derive(Debug)]
pub struct Blocked {
    pub text: String,
    pub act: Option<Act>,
}

impl Blocked {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), act: None }
    }
}

/// A screenshot, before it goes anywhere.
struct Shot {
    img: RgbaImage,
    /// What it shows, in desk pixels. None when that is not one place (a scrolling capture).
    area: Option<IRect>,
    meta: Meta,
}

pub fn run(kind: CaptureKind, from_menu: bool) -> Result<(), String> {
    let Some(lock) = ipc::capture_lock() else { return Ok(()) };
    let c = Config::load();
    if from_menu {
        std::thread::sleep(AFTER_MENU);
    }
    // The pointer where it is now. From a menu it would only show where that menu was.
    let pointer = (c.capture_pointer && !from_menu).then(|| sys::pointer()).flatten();
    super::notice::put_away();
    let taken = take(kind, from_menu, &c);
    // The next one may start while this one is being saved.
    drop(lock);
    match taken {
        Ok(Some(shot)) => {
            let pointer = pointer.zip(shot.area).and_then(|((img, x, y), r)| {
                let p = Pointer { img, x: x - r.x, y: y - r.y };
                p.overlaps(shot.img.width(), shot.img.height()).then_some(p)
            });
            let meta = shot.meta.sized(shot.img.width(), shot.img.height());
            deliver(shot.img, pointer, shot.area.map(|r| (r.x, r.y)), &meta, &c);
        }
        Ok(None) => {}
        Err(b) => {
            eprintln!("Blink: {}", b.text);
            let n = Notice::warning(t("Blink cannot capture the screen"), &b.text);
            match b.act {
                Some(act) => n.doing(act).show(),
                None => n.show(),
            }
        }
    }
    Ok(())
}

/// The area of the last screenshot, as far as it is on the screens now, with how it was taken.
fn last_area(desk: &Desk) -> Option<(IRect, String)> {
    let l = LastCapture::load()?;
    let r = IRect::new(l.x, l.y, l.w, l.h).intersect(&desk.bounds());
    (!r.is_empty()).then_some((r, l.mode))
}

fn take(kind: CaptureKind, from_menu: bool, c: &Config) -> Result<Option<Shot>, Blocked> {
    let caps = crate::platform::caps();
    // The window to capture comes to the front first, when a menu was over it.
    let active = (kind == CaptureKind::Window && caps.windows).then(|| sys::active_window(from_menu)).flatten();
    let desk = Arc::new(sys::grab()?);
    let places: Vec<_> = desk.screens.iter().map(|s| s.place).collect();
    let cursor = sys::cursor(&places);
    let whole = |r: IRect, mode: &str, app: Option<String>| {
        remember(r, mode);
        let meta = Meta { app, mode: Some(mode.into()), ..Meta::default() };
        Ok(desk.crop(r).map(|img| Shot { img, area: Some(r), meta }))
    };
    let front = || sys::active_window(false).and_then(|w| w.app);
    let mode = match kind {
        CaptureKind::Screens => return whole(desk.bounds(), "screens", front()),
        CaptureKind::Screen if desk.screens.len() == 1 => return whole(desk.bounds(), "screen", front()),
        CaptureKind::Screen => match cursor {
            Some((x, y)) => return whole(desk.screens[desk.screen_at(x, y)].place.rect, "screen", front()),
            // Nobody says which screen is meant: point at it.
            None => Mode::Screen,
        },
        CaptureKind::Window => match active.map(|w| (w.rect.intersect(&desk.bounds()), w.app)) {
            Some((r, app)) if !r.is_empty() => return whole(r, "window", app),
            _ => Mode::Region,
        },
        CaptureKind::Last => match last_area(&desk) {
            Some((r, mode)) => {
                let app = app_at(r, &sys::windows(&places)).0;
                let meta = Meta { app, mode: Some(mode).filter(|m| !m.is_empty()), ..Meta::default() };
                return Ok(desk.crop(r).map(|img| Shot { img, area: Some(r), meta }));
            }
            None => Mode::Region,
        },
        CaptureKind::Scrolling if caps.scrolling => {
            sys::scroll_access()?;
            Mode::Scroll
        }
        CaptureKind::Text => Mode::Text,
        CaptureKind::Region | CaptureKind::Scrolling | CaptureKind::Record => Mode::Region,
    };
    pick(desk, mode, cursor, c)
}

/// For *Repeat last capture*.
fn remember(r: IRect, mode: &str) {
    LastCapture { x: r.x, y: r.y, w: r.w, h: r.h, mode: mode.into() }.save();
}

/// Shows the overlay, and takes what was picked there.
fn pick(desk: Arc<Desk>, mode: Mode, cursor: Option<(i32, i32)>, c: &Config) -> Result<Option<Shot>, Blocked> {
    let places: Vec<_> = desk.screens.iter().map(|s| s.place).collect();
    let windows = sys::windows(&places);
    let opts =
        Options { magnifier: c.show_magnifier, adjust: c.adjust_selection, last: last_area(&desk).map(|(r, _)| r) };
    let middle = |r: IRect| (r.x + r.w / 2, r.y + r.h / 2);
    let cur = cursor.unwrap_or_else(|| middle(desk.screens[0].place.rect));
    let Some(out) = overlay::select(desk.clone(), windows.clone(), mode, &opts, cur).map_err(Blocked::new)? else {
        return Ok(None);
    };
    if let Some((content, open)) = out.qr {
        deliver_qr(&content, open);
        return Ok(None);
    }
    if let Some(text) = out.text {
        deliver_text(text, desk.crop(out.rect), (out.rect.x, out.rect.y));
        return Ok(None);
    }
    let (app, window) = app_at(out.rect, &windows);
    if out.scroll {
        sys::scroll_access()?;
        drop(desk);
        // The overlay must be gone, and the window under it back in front.
        std::thread::sleep(Duration::from_millis(220));
        let Some(mut host) = sys::scroll_host(out.rect, &places) else {
            return Err(Blocked::new(t("Scrolling captures do not work on this system.")));
        };
        let img = crate::scroll::capture(&mut host, out.rect.w, out.rect.h, c);
        let meta = Meta { app, mode: Some("scroll".into()), ..Meta::default() };
        return Ok(img.map(|img| Shot { img, area: None, meta }));
    }
    let mode = if window { "window" } else { "region" };
    remember(out.rect, mode);
    let meta = Meta { app, mode: Some(mode.into()), ..Meta::default() };
    Ok(desk.crop(out.rect).map(|img| Shot { img, area: Some(out.rect), meta }))
}

// ---- where it goes ------------------------------------------------------------------------------

/// Writes a hand-off file and starts Blink with it. Returns why that did not work.
fn hand_over(
    cmd: &str,
    img: &RgbaImage,
    pointer: Option<&Pointer>,
    extra: Vec<String>,
    meta: &Meta,
) -> Result<(), String> {
    let path = imageio::temp_raw_path();
    if let Err(e) = imageio::write_capture(&path, img, pointer) {
        std::fs::remove_file(&path).ok();
        return Err(e.to_string());
    }
    let mut args = vec![cmd.to_string(), path.display().to_string()];
    args.extend(extra);
    args.extend(meta.to_args());
    spawn_self(&args);
    Ok(())
}

fn deliver(img: RgbaImage, pointer: Option<Pointer>, at: Option<(i32, i32)>, meta: &Meta, c: &Config) {
    let mut c = c.clone();
    if c.after_capture_ask {
        let Some(choice) = popup::ask_after_capture(img.width(), img.height()) else { return };
        if choice == "saveas" {
            if let Err(e) = hand_over("--save-raw-as", &img, pointer.as_ref(), Vec::new(), meta) {
                Notice::warning(t("Screenshot not saved"), &e).show();
            }
            return;
        }
        c.after_capture_open_editor = choice == "edit";
        c.after_capture_copy = choice == "copy";
        c.after_capture_save = choice == "save";
        c.after_capture_pin = choice == "pin";
    }
    // Copy and Save get the pointer drawn in; the editor gets it as a separate object.
    let flat = pointer.as_ref().map(|p| {
        let mut f = img.clone();
        imageio::flatten(&mut f, p);
        f
    });
    let out: &RgbaImage = flat.as_ref().unwrap_or(&img);
    let mut lines = Vec::new();
    let mut warning = false;
    let (mut copied, mut pinned) = (false, false);
    let mut saved = None;
    // The editor first: the rest takes a moment, and the editor should not wait for it.
    let open = c.after_capture_open_editor || (!c.after_capture_copy && !c.after_capture_save && !c.after_capture_pin);
    if open {
        if let Err(e) = hand_over("--edit-raw", &img, pointer.as_ref(), Vec::new(), meta) {
            lines.push(tf("Could not open the editor: {0}", &[&e]));
            warning = true;
        }
    }
    if c.after_capture_pin {
        let spot = at.map(|(x, y)| vec![x.to_string(), y.to_string()]).unwrap_or_default();
        match hand_over("--pin-raw", out, None, spot, meta) {
            Ok(()) => pinned = true,
            Err(e) => {
                lines.push(tf("Could not pin it: {0}", &[&e]));
                warning = true;
            }
        }
    }
    if c.after_capture_copy {
        match imageio::copy_to_clipboard(out) {
            Ok(()) => copied = true,
            Err(e) => {
                lines.push(tf("Copy failed: {0}", &[&e]));
                warning = true;
            }
        }
    }
    if c.after_capture_save {
        let path = c.next_output_path_for(meta);
        match imageio::save_image(&path, out, c.format, c.jpg_quality) {
            Ok(()) => {
                lines.push(tf("Saved as {0}", &[&path.display()]));
                saved = Some(path);
            }
            Err(e) => {
                lines.push(tf("Save failed: {0}", &[&e]));
                warning = true;
            }
        }
    }
    // The editor, or the pin, says enough; only a failure needs a word.
    let quiet = open || (pinned && !copied && saved.is_none());
    if !quiet || warning {
        let title = match (copied, saved.is_some()) {
            (true, true) => t("Screenshot copied and saved"),
            (true, false) => t("Screenshot copied to clipboard"),
            (false, true) => t("Screenshot saved"),
            (false, false) => t("Screenshot taken"),
        };
        let mut n = about(title, &lines.join("\n"), &img, pointer.as_ref(), at, meta);
        n.warning = warning;
        n.buttons = buttons(copied, saved.is_some(), pinned);
        if saved.is_some() {
            n.click = Some(Act::ShowSaved);
            n.file = saved;
        }
        if open && n.raw.is_some() {
            n.buttons.retain(|b| *b != Act::Edit);
        }
        n.show();
    }
    // Last: this process may take its time for it.
    if c.history_size > 0 {
        let limits = crate::history::Limits::from_config(&c);
        crate::history::add(&img, flat.as_ref(), pointer.as_ref(), limits).ok();
    }
}

fn buttons(copied: bool, saved: bool, pinned: bool) -> Vec<Act> {
    let mut b = vec![Act::Edit];
    if !copied {
        b.push(Act::Copy);
    }
    if !saved {
        b.push(Act::Save);
    }
    b.push(Act::SaveAs);
    if !pinned {
        b.push(Act::Pin);
    }
    b
}

/// A notification about a screenshot, that can go on with it.
fn about(
    title: &str,
    body: &str,
    img: &RgbaImage,
    pointer: Option<&Pointer>,
    at: Option<(i32, i32)>,
    meta: &Meta,
) -> Notice {
    let path = imageio::temp_raw_path();
    let raw = match imageio::write_capture(&path, img, pointer) {
        Ok(()) => Some(path),
        Err(_) => {
            std::fs::remove_file(&path).ok();
            None
        }
    };
    let n = Notice { click: raw.as_ref().map(|_| Act::Edit), raw, at, ..Notice::text(title, body) };
    n.with_meta(meta).with_thumbnail(img)
}

/// Text mode: puts the text on the clipboard and says so with its first words.
fn deliver_text(text: Result<ocr::Extract, OcrError>, img: Option<RgbaImage>, at: (i32, i32)) {
    let (title, body) = match text {
        Ok(text) if !text.is_empty() => match imageio::copy_extract_to_clipboard(&text) {
            Ok(()) => match text.table_label() {
                Some(table) => (t("Table copied"), format!("{table}\n{}", ocr::preview(&text.text, 120))),
                None => (t("Text copied"), ocr::preview(&text.text, 160)),
            },
            Err(e) => return Notice::warning(t("Text not copied"), &tf("Copy failed: {0}", &[&e])).show(),
        },
        Ok(_) => (t("No text found"), t("Blink could not read any text there.").to_string()),
        Err(e) => return Notice::warning(t("Text recognition is not available"), &e.message()).show(),
    };
    let n = match &img {
        Some(img) => about(title, &body, img, None, Some(at), &Meta::default()),
        None => Notice::text(title, &body),
    };
    if n.raw.is_some() {
        n.doing(Act::EditText).show();
    } else {
        n.show();
    }
}

/// A click on a QR code in the overlay: copies what it says, or opens its link.
fn deliver_qr(content: &str, open: bool) {
    if open && crate::qr::is_web_link(content) {
        return super::open_url(content);
    }
    match imageio::copy_text_to_clipboard(content) {
        Ok(()) => {
            let title = if crate::qr::is_web_link(content) { t("Link copied") } else { t("QR code copied") };
            Notice::text(title, &ocr::preview(content, 160)).show();
        }
        Err(e) => Notice::warning(t("QR code not copied"), &tf("Copy failed: {0}", &[&e])).show(),
    }
}

/// A screenshot picked in History: copied again, with the same notification as a new capture.
pub fn from_history(id: u64) -> Result<(), String> {
    let (img, pointer) = match crate::history::load(id) {
        Ok(v) => v,
        Err(e) => {
            Notice::warning(t("Screenshot not found"), &e).show();
            return Ok(());
        }
    };
    let mut flat = img.clone();
    if let Some(p) = &pointer {
        imageio::flatten(&mut flat, p);
    }
    let copied = imageio::copy_to_clipboard(&flat);
    let (title, body) = match &copied {
        Ok(()) => (t("Screenshot copied to clipboard"), t("From your history.").to_string()),
        Err(e) => (t("Screenshot taken"), tf("Copy failed: {0}", &[e])),
    };
    let mut n = about(title, &body, &img, pointer.as_ref(), None, &Meta::default());
    n.warning = copied.is_err();
    n.buttons = buttons(copied.is_ok(), false, false);
    n.show();
    Ok(())
}
