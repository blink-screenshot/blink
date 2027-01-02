//! Notifications, with buttons to go on with a screenshot. Each is a process of its own, that
//! ends when the notification is gone: the tray process does not have to remember any of it.
//!
//! Linux shows them through the desktop (`linux/notify.rs`). Without a notification service,
//! and on macOS (which only lets apps signed by a registered developer show notifications), Blink
//! draws a card in the corner of the screen itself.

use super::{spawn_self, sys};
use crate::config::Config;
use crate::i18n::{t, tf};
use crate::imageio;
use crate::naming::Meta;
use crate::theme::{self, pal};
use eframe::egui::{self, vec2, RichText, Sense};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What a button, or a click on the notification, does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    Edit,
    /// Opens the editor with its text selection tool.
    EditText,
    Copy,
    Save,
    SaveAs,
    Pin,
    ShowSaved,
    Settings,
    /// Settings > Updates > What's new.
    WhatsNew,
    Update,
    /// The system setting that lets Blink see the screen (macOS).
    ScreenAccess,
    /// The system setting that lets Blink scroll other apps (macOS).
    InputAccess,
}

impl Act {
    #[cfg(any(test, not(target_os = "macos")))]
    pub const ALL: [Act; 12] = [
        Act::Edit,
        Act::EditText,
        Act::Copy,
        Act::Save,
        Act::SaveAs,
        Act::Pin,
        Act::ShowSaved,
        Act::Settings,
        Act::WhatsNew,
        Act::Update,
        Act::ScreenAccess,
        Act::InputAccess,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Act::Edit => t("Edit"),
            Act::EditText => t("Open in editor"),
            Act::Copy => t("Copy"),
            Act::Save => t("Save"),
            Act::SaveAs => t("Save as"),
            Act::Pin => t("Pin"),
            Act::ShowSaved => t("Show in folder"),
            Act::Settings => t("Settings"),
            Act::WhatsNew => t("What's new"),
            Act::Update => t("Update"),
            Act::ScreenAccess | Act::InputAccess => t("Open System Settings"),
        }
    }

    /// Its name on the message bus.
    #[cfg(any(test, not(target_os = "macos")))]
    pub fn id(self) -> String {
        format!("{self:?}")
    }

    #[cfg(any(test, not(target_os = "macos")))]
    pub fn from_id(id: &str) -> Option<Act> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub warning: bool,
    /// What a click on the notification itself does.
    pub click: Option<Act>,
    pub buttons: Vec<Act>,
    /// The screenshot it is about (a hand-off file), deleted with the notification.
    pub raw: Option<PathBuf>,
    /// A small picture of it.
    pub thumb: Option<PathBuf>,
    /// A saved file, for `ShowSaved`.
    pub file: Option<PathBuf>,
    /// Where on the screen the screenshot was taken, for a pin.
    pub at: Option<(i32, i32)>,
    pub app: Option<String>,
    pub mode: Option<String>,
}

impl Notice {
    pub fn text(title: &str, body: &str) -> Self {
        Self { title: title.into(), body: body.into(), ..Self::default() }
    }

    pub fn warning(title: &str, body: &str) -> Self {
        Self { warning: true, ..Self::text(title, body) }
    }

    pub fn saved(file: &Path) -> Self {
        Self {
            click: Some(Act::ShowSaved),
            buttons: vec![Act::ShowSaved],
            file: Some(file.to_path_buf()),
            ..Self::text(t("Screenshot saved"), &tf("Saved as {0}", &[&file.display()]))
        }
    }

    /// With a button that is also what a click does.
    pub fn doing(self, act: Act) -> Self {
        Self { click: Some(act), buttons: vec![act], ..self }
    }

    pub fn with_meta(self, meta: &Meta) -> Self {
        Self { app: meta.app.clone(), mode: meta.mode.clone(), ..self }
    }

    fn meta(&self) -> Meta {
        Meta { app: self.app.clone(), mode: self.mode.clone(), ..Meta::default() }
    }

    /// A small copy of the screenshot next to the text.
    pub fn with_thumbnail(self, img: &RgbaImage) -> Self {
        let (w, h) = crate::toast_xml::thumb_size(img.width(), img.height());
        let path = imageio::temp_raw_path().with_extension("png");
        let saved = image::imageops::thumbnail(img, w, h).save(&path).is_ok();
        Self { thumb: saved.then_some(path), ..self }
    }

    /// Shows it from a process of its own.
    pub fn show(&self) {
        if let Ok(json) = serde_json::to_string(self) {
            spawn_self(&["--notice", &json]);
        }
    }

    fn discard(&self) {
        for f in [&self.raw, &self.thumb].into_iter().flatten() {
            std::fs::remove_file(f).ok();
        }
    }
}

/// How long a notification of the desktop can still be used, when nobody closes it. The
/// screenshot it is about is deleted after that (it is in the history).
#[cfg(not(target_os = "macos"))]
pub const KEEP: Duration = Duration::from_secs(280);

pub fn run(json: &str) -> Result<(), String> {
    let n: Notice = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let chosen = match sys::notify(&n) {
        Some(chosen) => chosen,
        None => card(&n)?,
    };
    if let Some(act) = chosen {
        perform(&n, act);
    }
    n.discard();
    Ok(())
}

/// Does what was chosen. The screenshot goes along to the process that needs it.
fn perform(n: &Notice, act: Act) {
    let raw = || -> Option<PathBuf> {
        // Its own copy: the notification's is deleted when this returns.
        let from = n.raw.as_ref()?;
        let to = imageio::temp_raw_path();
        std::fs::rename(from, &to).ok().map(|()| to)
    };
    let with_raw = |cmd: &str, extra: &[String]| {
        if let Some(p) = raw() {
            let mut args = vec![cmd.to_string(), p.display().to_string()];
            args.extend_from_slice(extra);
            args.extend(n.meta().to_args());
            spawn_self(&args);
        }
    };
    match act {
        Act::Edit => with_raw("--edit-raw", &[]),
        Act::EditText => with_raw("--edit-raw", &["--select-text".into()]),
        Act::SaveAs => with_raw("--save-raw-as", &[]),
        Act::Pin => {
            let at = n.at.map(|(x, y)| vec![x.to_string(), y.to_string()]).unwrap_or_default();
            with_raw("--pin-raw", &at)
        }
        Act::Copy => {
            if let Err(e) = copy(n) {
                Notice::warning(t("Screenshot not copied"), &e).show();
            }
        }
        Act::Save => {
            let c = Config::load();
            let out = c.next_output_path_for(&n.meta());
            let saved = n.raw.as_deref().ok_or_else(String::new).and_then(|raw| {
                let img = imageio::read_capture_flat(raw).map_err(|e| e.to_string())?;
                imageio::save_image(&out, &img, c.format, c.jpg_quality)
            });
            match saved {
                Ok(()) => Notice::saved(&out).show(),
                Err(e) => {
                    with_raw("--edit-raw", &[]);
                    let text = tf("{0}\nIt is open in the editor instead.", &[&e]);
                    Notice::warning(t("Screenshot not saved"), &text).show();
                }
            }
        }
        Act::ShowSaved => {
            if let Some(f) = &n.file {
                super::show_in_folder(f);
            }
        }
        Act::Settings => spawn_self(&["--settings"]),
        Act::WhatsNew => spawn_self(&["--settings", "whats-new"]),
        Act::Update => spawn_self(&["--update"]),
        Act::ScreenAccess => sys::open_screen_access(),
        Act::InputAccess => sys::open_input_access(),
    }
}

fn copy(n: &Notice) -> Result<(), String> {
    let raw = n.raw.as_deref().ok_or("no image")?;
    let img = imageio::read_capture_flat(raw).map_err(|e| e.to_string())?;
    imageio::copy_to_clipboard(&img).map_err(|e| tf("Copy failed: {0}", &[&e]))
}

// ---- Blink's own card ------------------------------------------------------------------------

const WIDTH: f32 = 340.0;
const PICTURE: f32 = 150.0;

extern "C" {
    fn _exit(code: std::ffi::c_int) -> !;
}

/// A card on the screen. A capture or a newer card asks it to go: with a file it looks at, and
/// one that is locked for as long as a card is there.
struct Place {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    watch: Option<std::thread::JoinHandle<()>>,
}

fn go_file() -> PathBuf {
    super::private_dir().join("card.go")
}

fn lock_file() -> Option<std::fs::File> {
    std::fs::File::create(super::private_dir().join("card.lock")).ok()
}

/// Takes Blink's own cards off the screen and waits until they are gone: in a screenshot they would be
/// in the way, and in a scrolling capture they hide part of the page.
pub fn put_away() {
    let Some(lock) = lock_file() else { return };
    if lock.try_lock().is_ok() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    std::fs::write(go_file(), now.as_nanos().to_string()).ok();
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(10));
        if lock.try_lock().is_ok() {
            lock.unlock().ok();
            // The screen is drawn without it.
            return std::thread::sleep(Duration::from_millis(60));
        }
    }
}

impl Place {
    /// On a thread, so that it goes at once, also while the window is slow to draw.
    fn take(n: &Notice) -> Option<Self> {
        put_away();
        let lock = lock_file()?;
        // Shared: two may appear at the same moment. Waits for a `put_away` that just looks.
        lock.lock_shared().ok()?;
        let asked = std::fs::read(go_file()).ok();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stopped, n) = (stop.clone(), n.clone());
        let watch = std::thread::spawn(move || {
            while !stopped.load(std::sync::atomic::Ordering::Relaxed) {
                if std::fs::read(go_file()).ok() != asked {
                    n.discard();
                    // Not `exit`: that waits for the graphics driver, which the window is using.
                    // SAFETY: ends the process; nothing of it is used after.
                    unsafe { _exit(0) }
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            drop(lock);
        });
        Some(Self { stop, watch: Some(watch) })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(w) = self.watch.take() {
            w.join().ok();
        }
    }
}

struct Card {
    notice: Notice,
    picture: Option<egui::TextureHandle>,
    until: Instant,
    copied: bool,
    chosen: std::rc::Rc<std::cell::Cell<Option<Act>>>,
    height: f32,
    corner: Option<egui::Pos2>,
}

/// Shows the notice as a card in the corner of the screen; returns what was chosen.
fn card(n: &Notice) -> Result<Option<Act>, String> {
    let picture = n.thumb.as_ref().and_then(|p| image::open(p).ok()).map(|i| i.into_rgba8());
    let corner = sys::card_corner();
    let chosen = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = chosen.clone();
    let place = Place::take(n);
    let height = 120.0;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Blink")
        .with_inner_size([WIDTH, height])
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false)
        .with_always_on_top()
        .with_window_type(egui::X11WindowType::Notification)
        .with_app_id(sys::APP_ID);
    if let Some(c) = corner {
        viewport = viewport.with_position(place_card(c, height));
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    sys::small_window(&mut options);
    let notice = n.clone();
    eframe::run_native(
        "Blink notification",
        options,
        Box::new(move |cc| {
            crate::editor::setup_theme(&cc.egui_ctx);
            sys::float_window(cc);
            let picture = picture.map(|img| {
                let size = [img.width() as usize, img.height() as usize];
                let img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                cc.egui_ctx.load_texture("shot", img, egui::TextureOptions::LINEAR)
            });
            // Longer for something to read.
            let wait = if notice.warning { 12 } else { 7 };
            let until = Instant::now() + Duration::from_secs(wait);
            Ok(Box::new(Card { notice, picture, until, copied: false, chosen: out, height, corner }))
        }),
    )
    .map_err(|e| e.to_string())?;
    drop(place);
    Ok(chosen.get())
}

/// `corner`: the bottom right of the screen without panels.
fn place_card(corner: egui::Pos2, height: f32) -> egui::Pos2 {
    corner - vec2(WIDTH + 16.0, height + 16.0)
}

impl eframe::App for Card {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        pal().panel_raised.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // It stays while the mouse is on it. (On X11 the mouse is also reported beside it.)
        let on_it = |p: egui::Pos2| ctx.content_rect().contains(p);
        if ctx.input(|i| i.pointer.latest_pos()).is_some_and(on_it) {
            self.until = self.until.max(Instant::now() + Duration::from_secs(3));
        }
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(left.min(Duration::from_millis(500)));
        let mut chosen = None;
        let frame = egui::Frame::NONE
            .fill(pal().panel_raised)
            .stroke(egui::Stroke::new(1.0_f32, pal().border))
            .inner_margin(egui::Margin::same(14));
        let shown = frame.show(ui, |ui| {
            // Both margins and both edges.
            ui.set_width(WIDTH - 30.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal_top(|ui| {
                let title = RichText::new(&self.notice.title).color(pal().text).size(14.0);
                let title = title.family(egui::FontFamily::Name("ui_semibold".into()));
                let row = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(vec2(WIDTH - 62.0, 18.0), row, |ui| {
                    ui.set_min_width(WIDTH - 62.0);
                    ui.add(egui::Label::new(title).truncate());
                });
                let (r, close) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                let ink = if close.hovered() { pal().text } else { pal().muted };
                for (a, b) in [(vec2(-4.0, -4.0), vec2(4.0, 4.0)), (vec2(-4.0, 4.0), vec2(4.0, -4.0))] {
                    ui.painter().line_segment([r.center() + a, r.center() + b], egui::Stroke::new(1.5_f32, ink));
                }
                if close.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            let mut hit = false;
            if let Some(tex) = &self.picture {
                let size = tex.resolution_vec2();
                let k = ((WIDTH - 28.0) / size.x).min(PICTURE / size.y).min(1.0);
                let img = egui::Image::new(tex).fit_to_exact_size(size * k).corner_radius(theme::radius(40.0));
                hit |= ui.add(img.sense(Sense::click())).clicked();
            }
            if !self.notice.body.is_empty() {
                let ink = if self.notice.warning { pal().error } else { pal().muted };
                let text = egui::Label::new(RichText::new(&self.notice.body).color(ink).small()).wrap();
                hit |= ui.add(text.sense(Sense::click())).clicked();
            }
            if hit {
                chosen = self.notice.click;
            }
            if !self.notice.buttons.is_empty() {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for act in self.notice.buttons.clone() {
                        let done = act == Act::Copy && self.copied;
                        let label = if done { t("Copied") } else { act.label() };
                        if ui.button(label).clicked() && !done {
                            chosen = Some(act);
                        }
                    }
                });
            }
        });
        // As high as what is in it.
        let h = shown.response.rect.height().ceil();
        if (h - self.height).abs() > 0.5 {
            self.height = h;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(WIDTH, h)));
            if let Some(c) = self.corner {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(place_card(c, h)));
            }
        }
        match chosen {
            // The card stays, so Edit and Save still work.
            Some(Act::Copy) => match copy(&self.notice) {
                Ok(()) => self.copied = true,
                Err(e) => {
                    self.notice.body = e;
                    self.notice.warning = true;
                }
            },
            Some(act) => {
                self.chosen.set(Some(act));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_and_notices_survive_the_trip_to_another_process() {
        for a in Act::ALL {
            assert_eq!(Act::from_id(&a.id()), Some(a));
            assert!(!a.label().is_empty());
        }
        let n = Notice { at: Some((-5, 9)), raw: Some("/x/y.raw".into()), ..Notice::saved(Path::new("/a/b c.png")) };
        let back: Notice = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!((back.title, back.file, back.raw, back.at), (n.title, n.file, n.raw, n.at));
    }
}
