//! The small menus at the mouse pointer: what to capture (the capture menu hotkey), and what to
//! do with a new screenshot ("Ask me each time"). A window of its own process, so it can be
//! opened while the tray process goes on.

use super::{spawn_self, sys};
use crate::config::{Config, Hotkey};
use crate::i18n::{t, tf};
use crate::theme::pal;
use eframe::egui::{self, pos2, vec2, Key, RichText, Sense};
use std::cell::Cell;
use std::rc::Rc;

pub struct Item {
    pub id: &'static str,
    pub label: String,
    pub hint: String,
}

fn item(id: &'static str, label: &str) -> Item {
    Item { id, label: plain(label), hint: String::new() }
}

/// A menu text without the mark of its access key (`&Region` is `Region`).
pub fn plain(label: &str) -> String {
    label.replace('&', "")
}

/// The capture modes of this system, for a menu. `repeat`: there is an area to repeat.
pub fn capture_items(c: &Config, repeat: bool) -> Vec<Item> {
    let caps = crate::platform::caps();
    let h = &c.hotkeys;
    let mut v = vec![
        ("region", t("&Region / window"), h.region),
        ("screen", t("This scr&een"), h.fullscreen),
        ("screens", t("&All screens"), Hotkey::none()),
    ];
    if caps.windows {
        v.push(("window", t("Active &window"), h.active_window));
    }
    if caps.scrolling {
        v.push(("scrolling", t("&Scrolling"), h.scrolling));
    }
    v.push(("text", t("&Text"), h.text));
    if repeat {
        v.push(("last", t("Repeat &last capture"), h.repeat));
    }
    v.into_iter().map(|(id, label, hk)| Item { hint: hint(hk), ..item(id, label) }).collect()
}

fn hint(hk: Hotkey) -> String {
    if hk.is_enabled() && crate::platform::caps().hotkeys {
        hk.label()
    } else {
        String::new()
    }
}

/// `Blink --popup capture`: shows the capture menu and does what was chosen.
/// `Blink --popup ask:<w>x<h>`: prints what to do with a screenshot of that size.
pub fn run(what: &str) -> Result<(), String> {
    let c = Config::load();
    if let Some(size) = what.strip_prefix("ask:") {
        let (w, h) = size.split_once('x').unwrap_or((size, ""));
        let title = tf("Screenshot {0} \u{d7} {1}", &[&w, &h]);
        let mut items = vec![
            item("edit", t("Open in &editor")),
            item("copy", t("&Copy to clipboard")),
            item("save", t("&Save to screenshots folder")),
            item("saveas", t("Save &as...")),
            item("pin", t("&Pin")),
        ];
        // The usual choice on top, so Enter takes it.
        let usual = usual(&c);
        let at = items.iter().position(|i| i.id == usual).unwrap_or(0);
        let first = items.remove(at);
        items.insert(0, first);
        if let Some(id) = menu(&title, items, usize::MAX)? {
            println!("{id}");
        }
        return Ok(());
    }
    let mut items = capture_items(&c, crate::config::LastCapture::load().is_some());
    let line = items.len();
    items.push(item("open", t("&Open image from file...")));
    items.push(item("clipboard", t("Open image from &clipboard")));
    match menu("Blink", items, line)? {
        Some("open") => spawn_self(&["--open-dialog"]),
        Some("clipboard") => spawn_self(&["--clipboard"]),
        Some(kind) => spawn_self(&["--shoot", kind, "--from-menu"]),
        None => {}
    }
    Ok(())
}

fn usual(c: &Config) -> &'static str {
    match () {
        _ if c.after_capture_open_editor => "edit",
        _ if c.after_capture_pin => "pin",
        _ if c.after_capture_copy => "copy",
        _ if c.after_capture_save => "save",
        _ => "edit",
    }
}

/// Asks what to do with a screenshot, from the capture process. `None`: nothing.
pub fn ask_after_capture(w: u32, h: u32) -> Option<String> {
    let exe = super::own_exe()?;
    let out = std::process::Command::new(exe)
        .args(["--popup", &format!("ask:{w}x{h}")])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .output()
        .ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty()).then_some(id)
}

const ROW: f32 = 28.0;
const WIDTH: f32 = 300.0;
const TITLE: f32 = 30.0;
const LINE: f32 = 9.0;
const PAD: f32 = 6.0;

/// Shows the menu at the mouse pointer; returns the chosen id. `line`: where a separator goes.
fn menu(title: &str, items: Vec<Item>, line: usize) -> Result<Option<&'static str>, String> {
    let height = PAD * 2.0 + TITLE + ROW * items.len() as f32 + if line < items.len() { LINE } else { 0.0 };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Blink")
        .with_inner_size([WIDTH, height])
        .with_decorations(false)
        .with_resizable(false)
        .with_taskbar(false)
        .with_always_on_top()
        .with_window_type(egui::X11WindowType::Dialog)
        .with_app_id(sys::APP_ID);
    let at = sys::places().ok().and_then(|places| {
        let (x, y) = sys::cursor(&places)?;
        let p = places.iter().find(|p| p.rect.contains(x, y))?;
        let (mx, my) = sys::to_points(p, x, y);
        let (r, b) = sys::to_points(p, p.work.right(), p.work.bottom());
        Some(pos2(mx.min(r - WIDTH), my.min(b - height)))
    });
    if let Some(at) = at {
        viewport = viewport.with_position(at);
    }
    let mut options = eframe::NativeOptions { viewport, centered: at.is_none(), ..Default::default() };
    sys::small_window(&mut options);
    let chosen = Rc::new(Cell::new(None));
    let out = chosen.clone();
    let title = title.to_string();
    eframe::run_native(
        "Blink menu",
        options,
        Box::new(move |cc| {
            crate::editor::setup_theme(&cc.egui_ctx);
            sys::float_window(cc);
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            let window = sys::window_id(cc);
            Ok(Box::new(Menu {
                title,
                items,
                line,
                at: 0,
                window,
                tries: 40,
                had_focus: false,
                moved: false,
                chosen: out,
            }))
        }),
    )
    .map_err(|e| e.to_string())?;
    Ok(chosen.get())
}

struct Menu {
    title: String,
    items: Vec<Item>,
    line: usize,
    /// The highlighted item.
    at: usize,
    window: Option<isize>,
    /// How often it may still ask for the keyboard.
    tries: u32,
    had_focus: bool,
    /// The mouse moved: before that, the item that happens to be under it is not meant.
    moved: bool,
    chosen: Rc<Cell<Option<&'static str>>>,
}

impl eframe::App for Menu {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        pal().panel_raised.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let n = self.items.len();
        let (esc, enter, down, up, focused, moved) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::Tab),
                i.key_pressed(Key::ArrowUp),
                i.focused,
                i.pointer.delta() != egui::Vec2::ZERO,
            )
        });
        self.moved |= moved;
        if down {
            self.at = (self.at + 1) % n;
        }
        if up {
            self.at = (self.at + n - 1) % n;
        }
        // A click somewhere else closes it, like any menu.
        let left = self.had_focus && !focused;
        self.had_focus |= focused;
        // Window managers may keep the keyboard with the app in front: a menu needs it.
        if !self.had_focus && self.tries > 0 {
            self.tries -= 1;
            if let Some(w) = self.window {
                sys::take_focus(w);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(25));
        }
        let mut done = esc || left;
        if enter {
            self.chosen.set(Some(self.items[self.at].id));
            done = true;
        }
        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, pal().panel_raised);
        painter.rect_stroke(full, 0.0, egui::Stroke::new(1.0_f32, pal().border), egui::StrokeKind::Inside);
        let mut y = full.top() + PAD;
        let head = pos2(full.left() + PAD + 10.0, y + TITLE / 2.0);
        painter.text(head, egui::Align2::LEFT_CENTER, &self.title, egui::FontId::proportional(12.0), pal().muted);
        y += TITLE;
        for (i, it) in self.items.iter().enumerate() {
            if i == self.line {
                painter.hline(full.x_range().shrink(PAD), y + LINE / 2.0, egui::Stroke::new(1.0_f32, pal().border));
                y += LINE;
            }
            let r = egui::Rect::from_min_size(pos2(full.left() + PAD, y), vec2(full.width() - 2.0 * PAD, ROW));
            let resp = ui.interact(r, ui.scope_id().with(i), Sense::click());
            if resp.hovered() && self.moved {
                self.at = i;
            }
            if self.at == i {
                painter.rect_filled(r, crate::theme::radius(ROW), pal().control_hover);
            }
            let ink = pal().text;
            painter.text(
                r.left_center() + vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &it.label,
                egui::FontId::proportional(13.5),
                ink,
            );
            let hint = RichText::new(&it.hint).small().color(pal().muted);
            ui.put(
                egui::Rect::from_min_max(pos2(r.left() + 130.0, r.top()), r.max - vec2(10.0, 0.0)),
                |ui: &mut egui::Ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(hint).selectable(false).sense(Sense::hover()))
                    })
                    .response
                },
            );
            if resp.clicked() {
                self.chosen.set(Some(it.id));
                done = true;
            }
            y += ROW;
        }
        if done {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capture_menu_only_has_what_can_be_captured() {
        let c = Config::default();
        for it in capture_items(&c, true) {
            assert!(crate::platform::CaptureKind::parse(Some(it.id)).is_some(), "{}", it.id);
            assert!(!it.label.contains('&'));
        }
        assert!(capture_items(&c, true).len() > capture_items(&c, false).len());
        assert_eq!(usual(&c), "edit");
        let copy = Config { after_capture_open_editor: false, ..c };
        assert_eq!(usual(&copy), "copy");
    }
}
