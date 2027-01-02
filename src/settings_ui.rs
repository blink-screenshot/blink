//! Settings window (separate process, opened from the tray menu): a sidebar with General,
//! Hotkeys, Capture, Editor, Output, Updates (with What's new) and About.

use crate::config::{
    selectable_keys, Config, Hotkey, HotkeyState, HotkeyStatus, ImageFormat, PreviewQuality, ThemeChoice, VK_SNAPSHOT,
};
use crate::i18n::{t, tf, Language};
use crate::platform;
use crate::theme::{self, pal};
use eframe::egui::{self, vec2, Color32, RichText};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Opens the settings; `page` "whats-new" starts on the Updates page, scrolled to What's new.
pub fn run(page: Option<&str>) -> Result<(), String> {
    let whats_new = page == Some("whats-new");
    let page = if whats_new { Page::Updates } else { Page::General };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(t("Blink settings"))
        .with_inner_size([820.0, 600.0])
        .with_min_inner_size([680.0, 440.0])
        .with_app_id("blink-settings");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/blink.png")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let mut options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    platform::window_setup(&mut options);
    eframe::run_native(
        "Blink settings",
        options,
        Box::new(|cc| {
            crate::editor::setup_theme(&cc.egui_ctx);
            crate::editor::style_title_bar(cc);
            let cfg = Config::load();
            let history_unit = AgeUnit::of(cfg.history_max_age_hours);
            Ok(Box::new(SettingsApp {
                saved: cfg.clone(),
                cfg,
                page,
                scroll_to_whats_new: whats_new,
                status: None,
                hotkeys: HotkeyStatus::load(),
                hotkeys_read: Instant::now(),
                running: platform::resident_running(),
                editing: None,
                recording: None,
                history_cleared: false,
                history_unit,
                logo: crate::editor::logo_texture(&cc.egui_ctx),
                changed_at: None,
                saved_at: None,
                confirm_defaults: false,
                nav_icons: Vec::new(),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Hotkeys,
    Capture,
    Recording,
    Editor,
    Output,
    Updates,
    About,
}

impl Page {
    const ALL: [Page; 8] = [
        Page::General,
        Page::Hotkeys,
        Page::Capture,
        Page::Recording,
        Page::Editor,
        Page::Output,
        Page::Updates,
        Page::About,
    ];
    fn name(self) -> &'static str {
        match self {
            Page::General => t("General"),
            Page::Hotkeys => t("Hotkeys"),
            Page::Capture => t("Capture"),
            Page::Recording => t("Recording"),
            Page::Editor => t("Editor"),
            Page::Output => t("Output"),
            Page::Updates => t("Updates"),
            Page::About => t("About"),
        }
    }

    /// The icon in the navigation: the tray menu's icon for the same thing.
    fn icon(self) -> crate::line_icons::Icon {
        use crate::line_icons::Icon;
        match self {
            Page::General => Icon::Settings,
            Page::Hotkeys => Icon::Keyboard,
            Page::Capture => Icon::Region,
            Page::Recording => Icon::Record,
            Page::Editor => Icon::Edit,
            Page::Output => Icon::Folder,
            Page::Updates => Icon::Update,
            Page::About => Icon::Info,
        }
    }
}

/// How long History keeps a screenshot is entered in hours or days, or not limited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AgeUnit {
    Hours,
    Days,
    Unlimited,
}

impl AgeUnit {
    fn of(hours: u32) -> Self {
        match hours {
            0 => AgeUnit::Unlimited,
            h if h.is_multiple_of(24) => AgeUnit::Days,
            _ => AgeUnit::Hours,
        }
    }
    fn name(self) -> &'static str {
        match self {
            AgeUnit::Hours => t("hours"),
            AgeUnit::Days => t("days"),
            AgeUnit::Unlimited => t("Unlimited"),
        }
    }
}

struct SettingsApp {
    cfg: Config,
    /// The configuration as last saved (what the tray process uses).
    saved: Config,
    page: Page,
    /// Opened from "See what's new": scroll the Updates page to What's new once.
    scroll_to_whats_new: bool,
    status: Option<(String, bool)>,
    /// Per-hotkey registration results, written by the tray process.
    hotkeys: Option<HotkeyStatus>,
    hotkeys_read: Instant,
    /// The tray process runs (looked up now and then, not in every frame).
    running: bool,
    /// The hotkey whose keys are being changed.
    editing: Option<&'static str>,
    /// The hotkey that takes the next key press.
    recording: Option<&'static str>,
    /// "Clear history" was pressed (shows that it worked).
    history_cleared: bool,
    /// The unit the History age is entered in.
    history_unit: AgeUnit,
    logo: egui::TextureHandle,
    /// Since when the settings differ from what was saved: they are saved shortly after the
    /// last change, so nothing is lost on closing and there is no Save button to forget.
    changed_at: Option<Instant>,
    /// When the settings were last saved by themselves (shows "Saved" for a moment).
    saved_at: Option<Instant>,
    /// "Restore defaults" was pressed: asks once more.
    confirm_defaults: bool,
    /// The navigation icons, per page, for the current theme.
    nav_icons: Vec<(Page, bool, egui::TextureHandle)>,
}

/// A small "i" that explains a setting when clicked.
fn info(ui: &mut egui::Ui, id: &str, text: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    let c = rect.center();
    p.circle_stroke(c, 7.5, egui::Stroke::new(1.2_f32, if hovered { pal().text } else { pal().muted }));
    // The "i" is drawn, not set in a font: a letter's place in its line depends on the font,
    // its hinting and the scaling, and sat low or off-centre at some sizes (#36). Its dot and
    // stem are whole pixels, equally wide, so neither looks bold or blurry.
    let color = if hovered { pal().text } else { pal().muted };
    let (dot, stem) = info_glyph(c, ui.ctx().pixels_per_point());
    p.rect_filled(dot, 0.0, color);
    p.rect_filled(stem, 0.0, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("More information")));
    let popup = ui.make_persistent_id(("info", id));
    let resp = resp.on_hover_text(t("What does this do?"));
    egui::Popup::from_toggle_button_response(&resp)
        .id(popup)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_max_width(320.0);
            // A label takes over the alignment of the layout it is in, and in a grid (Theme on
            // the General page) that stretched the spaces to fill each line (#36).
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add(egui::Label::new(RichText::new(text).color(pal().text)).wrap());
            });
        });
}

/// The dot and stem of the info "i" around `c`, on whole physical pixels at `ppp` pixels per
/// point: the same width, a gap between them, and together centred on `c`.
fn info_glyph(c: egui::Pos2, ppp: f32) -> (egui::Rect, egui::Rect) {
    let px = |pt: f32| (pt * ppp).round().max(1.0);
    let (w, gap, stem) = (px(1.4), px(1.2), px(6.0));
    let left = (c.x * ppp - w / 2.0).round();
    let top = (c.y * ppp - (w + gap + stem) / 2.0).round();
    let rect = |x: f32, y: f32, h: f32| egui::Rect::from_min_size(egui::pos2(x / ppp, y / ppp), vec2(w / ppp, h / ppp));
    (rect(left, top, w), rect(left, top + w + gap, stem))
}

/// A small square button with the "opens in the browser" icon (a box with an arrow out of
/// its top-right corner), with `url` as its tooltip.
fn external_link(ui: &mut egui::Ui, url: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), egui::Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect, theme::radius(20.0), pal().control_hover);
    }
    let c = if hovered { pal().text } else { pal().muted };
    let stroke = egui::Stroke::new(1.3_f32, c);
    let b = egui::Rect::from_center_size(rect.center(), vec2(11.0, 11.0));
    // The box, open at the top-right where the arrow leaves it.
    let (l, t_, r, bo) = (b.left(), b.top(), b.right(), b.bottom());
    p.line_segment([egui::pos2(l + 4.5, t_), egui::pos2(l, t_)], stroke);
    p.line_segment([egui::pos2(l, t_), egui::pos2(l, bo)], stroke);
    p.line_segment([egui::pos2(l, bo), egui::pos2(r, bo)], stroke);
    p.line_segment([egui::pos2(r, bo), egui::pos2(r, bo - 4.5)], stroke);
    // The arrow.
    let tip = egui::pos2(r + 1.0, t_ - 1.0);
    p.line_segment([egui::pos2(l + 4.5, bo - 4.5), tip], stroke);
    p.line_segment([tip, egui::pos2(tip.x - 4.5, tip.y)], stroke);
    p.line_segment([tip, egui::pos2(tip.x, tip.y + 4.5)], stroke);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Open website")));
    resp.on_hover_text(url).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A page in the side menu: its icon and name, drawn here rather than as an egui button so
/// both sit exactly on the middle line. A line of text has room for descenders below, so
/// centring its box puts the letters a little low next to the icon.
fn nav_item(ui: &mut egui::Ui, icon: &egui::TextureHandle, name: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 30.0), egui::Sense::click());
    let fg = if on { theme::INK } else { pal().text };
    let p = ui.painter();
    let radius = ui.visuals().widgets.inactive.corner_radius;
    if on {
        p.rect_filled(rect, radius, theme::ACCENT);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let ppp = ui.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let cy = rect.center().y;
    let icon_rect = egui::Rect::from_min_size(egui::pos2(snap(rect.left() + 10.0), snap(cy - 8.0)), vec2(16.0, 16.0));
    p.image(icon.id(), icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = p.layout_no_wrap(name.to_string(), font.clone(), fg);
    // Lifted by about a tenth of the font size: the room for descenders below the letters.
    let y = snap(cy - galley.size().y / 2.0 - font.size * 0.09);
    p.galley(egui::pos2(icon_rect.right() + 10.0, y), galley, fg);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A checkbox with an optional explanation.
fn check(ui: &mut egui::Ui, value: &mut bool, label: &str, help: Option<(&str, &str)>) {
    ui.horizontal(|ui| {
        ui.checkbox(value, label);
        if let Some((id, text)) = help {
            info(ui, id, text);
        }
    });
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).family(egui::FontFamily::Name("ui_semibold".into())).size(15.0).color(pal().text));
    ui.add_space(4.0);
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(pal().muted)).wrap());
}

fn status_label(ui: &mut egui::Ui, color: Color32, text: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, color);
        ui.label(RichText::new(text).color(color));
    })
    .response
}

/// What the user can do about a hotkey's status.
enum HotkeyAction {
    None,
    Override(bool),
    OpenWindowsSetting,
}

fn hotkey_status(
    ui: &mut egui::Ui,
    hk: Hotkey,
    saved: Option<Hotkey>,
    state: Option<HotkeyState>,
    running: bool,
) -> HotkeyAction {
    let mut action = HotkeyAction::None;
    if saved != Some(hk) {
        ui.label(RichText::new(t("Checking...")).color(pal().muted));
        return action;
    }
    if !hk.is_enabled() {
        ui.label(RichText::new(t("Off")).color(pal().muted));
        return action;
    }
    if !running {
        ui.label(RichText::new(t("Not active")).color(pal().muted))
            .on_hover_text(t("Blink is not running, so no hotkeys work. Start Blink at the top of this page."));
        return action;
    }
    ui.horizontal(|ui| match state {
        None => {
            ui.label(RichText::new(t("Checking...")).color(pal().muted));
        }
        Some(HotkeyState::Disabled) => {
            ui.label(RichText::new(t("Off")).color(pal().muted));
        }
        Some(HotkeyState::Active) => {
            status_label(ui, pal().ok, t("Active"));
        }
        Some(HotkeyState::Overriding) => {
            status_label(ui, pal().accent_text, t("Active (overriding)"))
                .on_hover_text(t("Blink takes this combination before other apps that registered it."));
            if ui.small_button(t("Stop override")).clicked() {
                action = HotkeyAction::Override(false);
            }
        }
        Some(HotkeyState::Unavailable) => {
            status_label(ui, pal().warn, t("Not available")).on_hover_text(t(
                "Your desktop gave Blink no such shortcut. You can add one in its keyboard settings, with a command such as: blink --capture region",
            ));
        }
        Some(HotkeyState::InUse) => {
            let windows = hk.vk == VK_SNAPSHOT && platform::print_screen_opens_snipping();
            let text = if windows { t("In use by Windows (Snipping Tool)") } else { t("In use by another app") };
            status_label(ui, pal().warn, text);
            if platform::caps().force_hotkeys
                && ui
                .add(
                    egui::Button::new(RichText::new(t("Override")).strong().color(theme::INK))
                        .fill(theme::ACCENT)
                        .small(),
                )
                .on_hover_text(t("Take this hotkey anyway (saves the settings)"))
                .clicked()
            {
                action = HotkeyAction::Override(true);
            }
            if windows
                && ui
                    .small_button(t("Windows setting"))
                    .on_hover_text(t("Turn off \"Use the Print screen key to open screen capture\""))
                    .clicked()
            {
                action = HotkeyAction::OpenWindowsSetting;
            }
        }
    });
    action
}

/// Windows virtual-key code of an egui key, for the keys the hotkey list offers.
fn vk_of(key: egui::Key) -> Option<u32> {
    use egui::Key;
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x6F + n);
        }
    }
    match key {
        Key::Insert => Some(0x2D),
        Key::Home => Some(0x24),
        Key::End => Some(0x23),
        Key::PageUp => Some(0x21),
        Key::PageDown => Some(0x22),
        _ => None,
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        // The tray process rewrites the status after every (re)registration.
        if self.hotkeys_read.elapsed() > Duration::from_millis(800) {
            self.hotkeys = HotkeyStatus::load();
            self.hotkeys_read = Instant::now();
            self.running = platform::resident_running();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.record_keys(ctx);
        self.autosave(ctx);
        egui::Panel::bottom("buttons")
            .frame(egui::Frame::NONE.fill(pal().panel).inner_margin(egui::Margin::symmetric(16, 10)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Restore defaults on the left, apart, and only after a second click;
                    // Close on the right, as in Windows. Changes apply by themselves.
                    if self.confirm_defaults {
                        ui.label(RichText::new(t("Restore all settings to their defaults?")).color(pal().text));
                        if ui.button(t("Restore")).clicked() {
                            self.restore_defaults(ctx);
                            self.confirm_defaults = false;
                        }
                        if ui.button(t("Cancel")).clicked() {
                            self.confirm_defaults = false;
                        }
                    } else if ui.button(t("Restore defaults")).clicked() {
                        self.confirm_defaults = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t("Close")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if let Some((msg, err)) = &self.status {
                            let c = if *err { pal().error } else { pal().ok };
                            ui.label(RichText::new(msg).color(c));
                        } else if self.saved_at.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
                            ui.label(RichText::new(t("Changes are saved")).color(pal().muted));
                        }
                    });
                });
            });
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(170.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(pal().panel).inner_margin(egui::Margin::symmetric(10, 14)))
            .show(ui, |ui| {
                crate::editor::brand_header(ui, &self.logo, "Blink", &format!("v{}", crate::update::CURRENT));
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for page in Page::ALL.into_iter().filter(|p| *p != Page::Recording || platform::caps().record) {
                    let on = self.page == page;
                    let icon = self.nav_icon(ctx, page, on);
                    if nav_item(ui, &icon, page.name(), on).clicked() {
                        self.page = page;
                    }
                }
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal().panel_raised).inner_margin(egui::Margin::symmetric(22, 8)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // Room between the text and the scroll bar.
                    egui::Frame::NONE.inner_margin(egui::Margin { right: 18, ..Default::default() }).show(ui, |ui| {
                        ui.set_max_width(620.0);
                        match self.page {
                            Page::General => self.general(ui, ctx),
                            Page::Hotkeys => self.hotkeys_page(ui),
                            Page::Capture => self.capture(ui),
                            Page::Recording => self.recording_page(ui),
                            Page::Editor => self.editor(ui),
                            Page::Output => self.output(ui),
                            Page::Updates => self.updates(ui),
                            Page::About => self.about(ui),
                        }
                        ui.add_space(12.0);
                    });
                });
            });
    }
}

impl SettingsApp {
    /// The page's icon in the text colour (`on`: in ink, on the accent), made once.
    fn nav_icon(&mut self, ctx: &egui::Context, page: Page, on: bool) -> egui::TextureHandle {
        if let Some((_, _, t)) = self.nav_icons.iter().find(|(p, o, _)| *p == page && *o == on) {
            return t.clone();
        }
        let color = if on { theme::INK } else { pal().text };
        let px = 32;
        let img = match crate::line_icons::render(page.icon(), px, color) {
            Some(pm) => egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data()),
            None => egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
        };
        let tex = ctx.load_texture(format!("nav_{}_{on}", page.name()), img, egui::TextureOptions::LINEAR);
        self.nav_icons.push((page, on, tex.clone()));
        tex
    }

    /// Saves the settings a moment after the last change, and at once when the window closes.
    /// A setting that cannot be saved (a hotkey used twice) says so and waits to be fixed.
    fn autosave(&mut self, ctx: &egui::Context) {
        let dirty = format!("{:?}", self.cfg) != format!("{:?}", self.saved);
        if !dirty {
            self.changed_at = None;
            return;
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        let since = *self.changed_at.get_or_insert_with(Instant::now);
        // Not while a hotkey is being typed: half a combination is no setting.
        let typing_hotkey = self.recording.is_some();
        if closing || (since.elapsed() > Duration::from_millis(400) && !typing_hotkey) {
            self.changed_at = None;
            match self.save() {
                Ok(()) => {
                    self.status = None;
                    self.saved_at = Some(Instant::now());
                }
                Err(e) => {
                    self.status = Some((e, true));
                    if closing {
                        // Keep the window open, so the problem can be fixed.
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                }
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn restore_defaults(&mut self, ctx: &egui::Context) {
        let keep = (
            self.cfg.output_dir.clone(),
            self.cfg.skipped_version.clone(),
            self.cfg.last_version.clone(),
            self.cfg.updated_at,
            self.cfg.recording.output_dir.clone(),
        );
        let mut fresh = Config {
            output_dir: keep.0,
            skipped_version: keep.1,
            last_version: keep.2,
            updated_at: keep.3,
            ..Config::default()
        };
        fresh.recording.output_dir = keep.4;
        self.cfg = fresh;
        self.apply_look(ctx);
    }

    /// Shows the language and theme choice in this window right away.
    fn apply_look(&self, ctx: &egui::Context) {
        self.cfg.apply_globals();
        crate::editor::setup_theme(ctx);
    }

    fn general(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, t("Appearance"));
        let before = (self.cfg.language, self.cfg.theme);
        egui::Grid::new("look").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Language"));
            egui::ComboBox::from_id_salt("lang").icon(crate::editor::combo_icon).selected_text(self.cfg.language.native_name()).show_ui(ui, |ui| {
                for l in Language::ALL {
                    ui.selectable_value(&mut self.cfg.language, l, l.native_name());
                }
            });
            ui.end_row();
            ui.label(t("Theme"));
            ui.horizontal(|ui| {
                for (th, name) in [(ThemeChoice::Dark, t("Dark")), (ThemeChoice::Light, t("Light")), (ThemeChoice::System, if cfg!(windows) { t("Like Windows") } else { t("Like the system") })]
                {
                    ui.selectable_value(&mut self.cfg.theme, th, name);
                }
                info(ui, "theme", if cfg!(windows) { t("Dark or light windows for the editor, settings and update windows. \"Like Windows\" follows the app mode in the Windows color settings. The capture overlay always stays dark.") } else { t("Dark or light windows for the editor, settings and update windows. \"Like the system\" follows the choice in the settings of your system. The capture overlay always stays dark.") });
            });
            ui.end_row();
        });
        if (self.cfg.language, self.cfg.theme) != before {
            self.apply_look(ctx);
        }
        note(ui, t("Open editor windows change the next time they open."));

        section(ui, t("After capture"));
        let c = &mut self.cfg;
        // One main choice, so no combination contradicts itself, and what always happens on
        // top of it.
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Main {
            Editor,
            Pin,
            Nothing,
            Ask,
        }
        let before = if c.after_capture_ask {
            Main::Ask
        } else if c.after_capture_open_editor {
            Main::Editor
        } else if c.after_capture_pin {
            Main::Pin
        } else {
            Main::Nothing
        };
        let mut main = before;
        ui.radio_value(&mut main, Main::Editor, t("Open in editor"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut main, Main::Pin, t("Pin to the screen"));
            info(ui, "pin", t("The screenshot opens in a small window that stays above other windows, to keep it in view while you work. Its bar has Copy, Save as, Edit and opacity."));
        });
        ui.radio_value(&mut main, Main::Nothing, t("Only copy or save"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut main, Main::Ask, t("Ask me each time"));
            info(ui, "ask", t("A small menu at the mouse pointer after each capture: open in editor, copy, save, save as or pin. Enter takes the first choice, Esc discards the screenshot."));
        });
        if main != before {
            c.after_capture_ask = main == Main::Ask;
            c.after_capture_open_editor = main == Main::Editor;
            c.after_capture_pin = main == Main::Pin;
            if main == Main::Nothing && !c.after_capture_save {
                c.after_capture_copy = true;
            }
        }
        ui.add_space(6.0);
        ui.add_enabled_ui(main != Main::Ask, |ui| {
            ui.label(RichText::new(t("And also:")).color(pal().muted));
            ui.checkbox(&mut c.after_capture_copy, t("Copy to clipboard"));
            ui.checkbox(&mut c.after_capture_save, t("Save to output folder"));
        });
        if main == Main::Nothing && !c.after_capture_copy && !c.after_capture_save {
            note(ui, t("With neither copy nor save, the editor opens, so a screenshot is never lost."));
        }

        section(ui, t("System"));
        let start = if cfg!(windows) { t("Start Blink when Windows starts") } else { t("Start Blink when you log in") };
        ui.checkbox(&mut c.start_with_windows, start);
        check(
            ui,
            &mut c.tray_click_captures,
            t("Click the tray icon to capture a region"),
            Some((
                "trayclick",
                if cfg!(windows) {
                    t("A left click on Blink's icon in the taskbar starts a capture; the right button opens the menu. Off: both open the menu.")
                } else {
                    t("A left click on the Blink icon starts a capture; the right button opens the menu. Off: both open the menu.")
                },
            )),
        );
        if !self.running {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Blink is not running, so no hotkeys work.")).color(pal().warn));
                if ui.button(t("Start Blink")).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                }
            });
        }
    }

    fn hotkeys_page(&mut self, ui: &mut egui::Ui) {
        section(ui, t("Hotkeys"));
        if !self.running {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Blink is not running, so no hotkeys work.")).color(pal().warn));
                if ui.button(t("Start Blink")).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                }
            });
            ui.add_space(6.0);
        }
        let mut action: Option<(&'static str, HotkeyAction)> = None;
        egui::Grid::new("hk").num_columns(4).spacing([14.0, 10.0]).show(ui, |ui| {
            for (id, name, _) in self.saved.hotkeys.available() {
                ui.label(name);
                let hk = *self.cfg.hotkeys.get_mut(id).expect("known hotkey");
                let recording = self.recording == Some(id);
                let chip = if recording { t("Press the keys...").to_string() } else { hk.label() };
                let chip = egui::Button::new(RichText::new(chip))
                    .fill(if recording { theme::ACCENT.gamma_multiply(0.25) } else { pal().input_bg })
                    .stroke(egui::Stroke::new(1.0_f32, if recording { theme::ACCENT } else { pal().border }));
                // One width for every chip, so the column is calm.
                if ui
                    .add_sized(vec2(236.0, 26.0), chip)
                    .on_hover_text(t("Click and press the new key combination"))
                    .clicked()
                {
                    self.recording = if recording { None } else { Some(id) };
                }
                let open = self.editing == Some(id);
                if ui
                    .selectable_label(open, t("More..."))
                    .on_hover_text(if cfg!(windows) {
                        t("Win key, Print Screen and other keys")
                    } else {
                        t("Other keys")
                    })
                    .clicked()
                {
                    self.editing = if open { None } else { Some(id) };
                }
                let saved = self.saved.hotkeys.list().into_iter().find(|e| e.0 == id).map(|e| e.2);
                let entry = self.hotkeys.as_ref().and_then(|s| s.get(id)).filter(|e| Some(e.hotkey) == saved);
                let a = hotkey_status(ui, hk, saved, entry.map(|e| e.state), self.running);
                if !matches!(a, HotkeyAction::None) {
                    action = Some((id, a));
                }
                ui.end_row();
                if open {
                    ui.label("");
                    let hk = self.cfg.hotkeys.get_mut(id).expect("known hotkey");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut hk.ctrl, crate::config::CTRL);
                        ui.checkbox(&mut hk.alt, crate::config::ALT);
                        ui.checkbox(&mut hk.shift, "Shift");
                        ui.checkbox(&mut hk.win, crate::config::WIN);
                        egui::ComboBox::from_id_salt(id)
                            .icon(crate::editor::combo_icon)
                            .width(120.0)
                            .selected_text(crate::config::key_name(hk.vk))
                            .height(320.0)
                            .show_ui(ui, |ui| {
                                for (vk, name) in selectable_keys() {
                                    ui.selectable_value(&mut hk.vk, vk, name);
                                }
                            });
                    });
                    ui.end_row();
                }
            }
        });
        match action {
            Some((id, HotkeyAction::Override(on))) => {
                if let Some(h) = self.cfg.hotkeys.get_mut(id) {
                    h.force = on;
                }
                self.status = Some(match self.save() {
                    Ok(()) => (
                        if on {
                            t("Saved. Blink now takes this hotkey even though another app registered it.")
                        } else {
                            t("Saved. The hotkey is registered normally again.")
                        }
                        .into(),
                        false,
                    ),
                    Err(e) => (e, true),
                });
            }
            Some((_, HotkeyAction::OpenWindowsSetting)) => platform::open_keyboard_settings(),
            _ => {}
        }
        ui.add_space(8.0);
        if !cfg!(windows) {
            note(ui, t("Click a combination and press the new keys. Keys that cannot be recorded are under More. Backspace while recording turns a hotkey off."));
            note(
                ui,
                if platform::caps().windows {
                    t("\"In use\" means another app or the system has the same combination. Turn it off there, or pick another one.")
                } else {
                    t("Your desktop manages these shortcuts: it may ask you to allow them, and you can change them in its settings.")
                },
            );
            return;
        }
        note(ui, t("Click a combination and press the new keys. Print Screen, Pause, Scroll Lock and the Win key cannot be recorded: choose those under More. Backspace while recording turns a hotkey off."));
        ui.horizontal(|ui| {
            note(ui, t("\"In use\" means another app (or Windows) registered the same combination first."));
            info(ui, "inuse", t("Override makes Blink catch the keys before that app does; the other app then no longer gets them. Or pick another combination. On Windows 11, Print Screen opens the Snipping Tool unless you turn that off: use the \"Windows setting\" button."));
        });
    }

    /// Takes the next key press for the hotkey being recorded.
    fn record_keys(&mut self, ctx: &egui::Context) {
        let Some(id) = self.recording else { return };
        let mut done = false;
        ctx.input(|i| {
            for e in &i.events {
                if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                    if *key == egui::Key::Escape {
                        done = true;
                    } else if *key == egui::Key::Backspace {
                        if let Some(hk) = self.cfg.hotkeys.get_mut(id) {
                            hk.vk = 0;
                        }
                        done = true;
                    } else if let Some(vk) = vk_of(*key) {
                        if let Some(hk) = self.cfg.hotkeys.get_mut(id) {
                            hk.vk = vk;
                            hk.ctrl = modifiers.ctrl;
                            hk.alt = modifiers.alt;
                            hk.shift = modifiers.shift;
                            hk.win = modifiers.mac_cmd;
                        }
                        done = true;
                    }
                }
            }
        });
        if done {
            self.recording = None;
        }
    }

    fn capture(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cfg;
        section(ui, t("Selecting"));
        check(
            ui,
            &mut c.show_magnifier,
            t("Show magnifier while selecting"),
            Some(("magnifier", t("A zoomed view of the pixels around the mouse pointer, to start and end a selection on exactly the right pixel."))),
        );
        check(
            ui,
            &mut c.adjust_selection,
            t("Adjust the selection before capturing"),
            Some(("adjust", t("The region you drag or the window you click stays on the screen, so you can drag its edges or move it before capturing; Enter or a click inside captures. Turn it on if you often need a second try. Holding Shift as you let go does the opposite, once."))),
        );
        let caps = platform::caps();
        if caps.pointer {
            section(ui, t("Mouse pointer"));
            check(
            ui,
            &mut c.capture_pointer,
            t("Include the mouse pointer"),
            Some(("pointer", t("Captures the mouse pointer too. In the editor it is a separate object you can move or delete. Not for captures from the tray menu or scrolling captures."))),
        );
        }
        if caps.hdr {
            section(ui, t("HDR screens"));
            check(
            ui,
            &mut c.hdr_screenshots,
            t("Tone map HDR screens (experimental)"),
            Some(("hdr", t("For screens with HDR on in Windows: bright parts of HDR games, videos and photos keep their detail instead of turning flat white. Screens without HDR are not affected. Experimental: turn it off if a screenshot looks wrong."))),
        );
        }
        if caps.scrolling {
            section(ui, t("Scrolling capture"));
            egui::Grid::new("scroll").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Wait per scroll step"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut c.scroll_delay_ms).range(30..=2000).suffix(" ms"));
                info(ui, "delay", t("How long Blink waits after each scroll step for the page to settle. Raise it for pages that load images or animate while scrolling; lower it for faster captures."));
            });
            ui.end_row();
            ui.label(t("Maximum height"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut c.scroll_max_height).range(1000..=100_000).suffix(" px"));
                info(ui, "maxh", t("Scrolling stops at this height. Very long pages take a lot of memory: each copy of a 1920 px wide page of 30,000 px is about 230 MB, and stitching and editing keep several copies."));
            });
            ui.end_row();
        });
            // Rough peak memory: about three full copies of the page while stitching and editing.
            let mb = 1920.0 * c.scroll_max_height as f64 * 4.0 * 3.0 / 1_048_576.0;
            if c.scroll_max_height > 30_000 {
                ui.label(
                RichText::new(tf("A page this long can use about {0} MB of memory (1920 px wide). On a PC with 8 GB that may be too much.", &[&format!("{mb:.0}")]))
                    .color(pal().warn),
            );
            }
        }
        section(ui, t("History"));
        egui::Grid::new("history").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Number of screenshots"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.cfg.history_size).range(0..=crate::history::MAX_KEEP));
                info(ui, "history", t("Your latest screenshots, under History in the tray menu: click one to copy it again. They are kept only on this PC. 0 turns History off and deletes them."));
            });
            ui.end_row();
            ui.label(t("Keep them for"));
            ui.horizontal(|ui| {
                let h = &mut self.cfg.history_max_age_hours;
                // Follows the setting when it changed elsewhere (Restore defaults).
                let fits = match self.history_unit {
                    AgeUnit::Unlimited => *h == 0,
                    AgeUnit::Days => *h != 0 && h.is_multiple_of(24),
                    AgeUnit::Hours => *h != 0,
                };
                if !fits {
                    self.history_unit = AgeUnit::of(*h);
                }
                match self.history_unit {
                    AgeUnit::Hours => {
                        ui.add(egui::DragValue::new(h).range(1..=999));
                    }
                    AgeUnit::Days => {
                        let mut days = *h / 24;
                        ui.add(egui::DragValue::new(&mut days).range(1..=365));
                        *h = days * 24;
                    }
                    AgeUnit::Unlimited => {}
                }
                let before = self.history_unit;
                egui::ComboBox::from_id_salt("history_unit").icon(crate::editor::combo_icon).selected_text(before.name()).show_ui(ui, |ui| {
                    for u in [AgeUnit::Hours, AgeUnit::Days, AgeUnit::Unlimited] {
                        ui.selectable_value(&mut self.history_unit, u, u.name());
                    }
                });
                if self.history_unit != before {
                    *h = match self.history_unit {
                        AgeUnit::Unlimited => 0,
                        AgeUnit::Days => (((*h).max(1) + 12) / 24).max(1) * 24,
                        AgeUnit::Hours if *h == 0 => 24,
                        AgeUnit::Hours => *h,
                    };
                }
            });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button(t("Clear history")).clicked() {
                crate::history::clear();
                self.history_cleared = true;
            }
            if self.history_cleared {
                ui.label(RichText::new(t("History cleared.")).color(pal().muted));
            }
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cfg;
        section(ui, t("Closing"));
        check(
            ui,
            &mut c.close_editor_after_copy,
            t("Close editor after copying"),
            Some(("closecopy", t("Ctrl+Enter always copies and closes, whatever you choose here."))),
        );
        ui.checkbox(&mut c.close_editor_after_save, t("Close editor after saving"));
        check(
            ui,
            &mut c.confirm_escape_close,
            t("Ask before Esc closes the editor"),
            Some(("esc", t("Esc first cancels what you are doing. With nothing left to cancel it closes the editor; with this on, Blink asks first if the screenshot was not copied or saved yet. Annotations you did not copy or save are always asked about."))),
        );
        section(ui, t("Background and mockup"));
        check(
            ui,
            &mut c.remember_frame,
            t("Start with the last background and mockup"),
            Some(("frame", t("A new screenshot opens with the background or device mockup on if the last one had it. For when every screenshot gets the same frame."))),
        );
        section(ui, t("Toolbar"));
        check(
            ui,
            &mut c.show_tool_labels,
            t("Show labels under the tool icons"),
            Some(("labels", t("Writes the name under every tool. The toolbar gets taller; the tooltips and shortcuts stay the same."))),
        );
        section(ui, t("Preview quality"));
        ui.horizontal(|ui| {
            for (q, name) in [
                (PreviewQuality::Fast, t("Fast")),
                (PreviewQuality::Balanced, t("Balanced")),
                (PreviewQuality::Full, t("Full resolution")),
            ] {
                ui.selectable_value(&mut c.preview_quality, q, name);
            }
            info(ui, "quality", t("How sharp the editor shows a screenshot with a background or mockup. Balanced is sharp on screen and quick. Copy and Save always use the full resolution."));
        });
        note(
            ui,
            match c.preview_quality {
                PreviewQuality::Fast => t("Quickest, a little soft on screen."),
                PreviewQuality::Balanced => t("Sharp on screen and quick. Recommended."),
                PreviewQuality::Full => t("Exact, but slow with large screenshots or long pages."),
            },
        );
    }

    fn output(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cfg;
        section(ui, t("Saving"));
        egui::Grid::new("save").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Output folder"));
            ui.horizontal(|ui| {
                let mut s = c.output_dir.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut s).desired_width(260.0)).changed() {
                    c.output_dir = s.into();
                }
                if ui.button(t("Browse...")).clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_directory(&c.output_dir).pick_folder() {
                        c.output_dir = d;
                    }
                }
                if ui.button(t("Open")).clicked() {
                    std::fs::create_dir_all(&c.output_dir).ok();
                    platform::open_folder_newest(&c.output_dir);
                }
            });
            ui.end_row();
            // Next to a tall block the label goes at its top, not halfway down.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add_space(4.0);
                ui.label(t("File name and folders"));
            });
            ui.vertical(|ui| {
                ui.set_max_width(420.0);
                ui.horizontal(|ui| {
                    let presets = crate::naming::presets();
                    let current = presets
                        .iter()
                        .find(|(_, p)| *p == c.filename_pattern)
                        .map_or(t("Your own"), |(name, _)| *name);
                    egui::ComboBox::from_id_salt("pattern_preset").icon(crate::editor::combo_icon).selected_text(current).width(220.0).show_ui(ui, |ui| {
                        for (name, pattern) in presets {
                            if ui.selectable_label(c.filename_pattern == pattern, name).clicked() {
                                c.filename_pattern = pattern.to_string();
                            }
                        }
                    });
                });
                let edit_id = egui::Id::unique("filename_pattern");
                let out = egui::TextEdit::singleline(&mut c.filename_pattern).id(edit_id).desired_width(400.0).show(ui);
                // Where a variable button inserts: the cursor, or the end.
                let cursor_id = edit_id.with("cursor");
                if let Some(r) = out.cursor_range {
                    ui.ctx().data_mut(|d| d.insert_temp(cursor_id, r.primary.index.0));
                }
                note(ui, t("Type \\ to make a folder: everything before it becomes a folder in the output folder, made when the first screenshot goes in. {year}-{month}\\{app}_{time} saves each month in a folder of its own, with the program you captured in the name. Recordings are named the same way."));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    ui.label(RichText::new(t("Insert:")).small().color(pal().muted));
                    for var in crate::naming::VARIABLES {
                        let chip = egui::Button::new(RichText::new(var)).small();
                        if ui.add(chip).on_hover_text(crate::naming::describe(var)).clicked() {
                            let len = c.filename_pattern.chars().count();
                            let at = ui.ctx().data(|d| d.get_temp::<usize>(cursor_id)).unwrap_or(len).min(len);
                            let byte = c.filename_pattern.char_indices().nth(at).map_or(c.filename_pattern.len(), |(i, _)| i);
                            c.filename_pattern.insert_str(byte, var);
                            let after = at + var.chars().count();
                            ui.ctx().data_mut(|d| d.insert_temp(cursor_id, after));
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                                let cursor = egui::text::CCursor::new(after);
                                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                                state.store(ui.ctx(), edit_id);
                            }
                            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
                        }
                    }
                });
                // An example with a made-up capture, as a path inside the output folder.
                let sample = crate::naming::Meta {
                    app: Some("chrome".into()),
                    mode: Some("region".into()),
                    width: 1280,
                    height: 720,
                };
                let preview = c.next_output_path_for(&sample);
                let shown = preview.strip_prefix(&c.output_dir).unwrap_or(&preview).display().to_string();
                ui.label(RichText::new(tf("e.g. {0}", &[&shown])).color(pal().text).monospace().small());
            });
            ui.end_row();
            ui.label(t("Format"));
            ui.horizontal(|ui| {
                for f in ImageFormat::ALL {
                    ui.selectable_value(&mut c.format, f, f.name());
                }
                if c.format == ImageFormat::Jpg {
                    ui.add(egui::Slider::new(&mut c.jpg_quality, 50..=100).text(t("quality")));
                }
                info(ui, "format", t("PNG: lossless and sharp, the safe choice for text and interfaces. JPG: the smallest files for photos, but text gets a little blurry. WebP: lossless and smaller than PNG, though some older programs cannot open it. Copy always puts a lossless image on the clipboard."));
            });
            ui.end_row();
        });
    }

    fn recording_page(&mut self, ui: &mut egui::Ui) {
        use crate::config::VideoFormat;
        use crate::rec::keys::KeyMode;
        let r = &mut self.cfg.recording;
        section(ui, t("Recording"));
        note(ui, &tf("Press {0}, or choose Record in the capture overlay (key R), then pick a region, window or screen. Stop with the same hotkey, the stop button or the tray menu.", &[&self.cfg.hotkeys.record.label()]));
        ui.add_space(8.0);
        egui::Grid::new("rec").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label(t("Save as"));
            ui.horizontal(|ui| {
                for f in VideoFormat::ALL {
                    ui.selectable_value(&mut r.format, f, f.name());
                }
                info(ui, "rec-format", t("MP4: small, sharp and smooth, plays everywhere. The choice for longer recordings and for chat apps that play video.\n\nGIF: plays by itself anywhere an image can go (documentation, tickets, older chat apps), but files are larger and colors are limited. Best for a few seconds.\n\nThe notification after a recording can always make the other one too."));
            });
            ui.end_row();
            ui.label(t("Frames per second"));
            ui.horizontal(|ui| {
                for fps in [15, 30] {
                    ui.selectable_value(&mut r.fps, fps, fps.to_string());
                }
                info(ui, "rec-fps", t("30 is smooth. 15 makes smaller files and is enough for most screen work. A GIF always gets 12."));
            });
            ui.end_row();
            ui.label(t("Video size"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut r.full_resolution, false, t("Half on sharp screens"));
                ui.selectable_value(&mut r.full_resolution, true, t("Full resolution"));
                info(ui, "rec-size", t("On a screen at 200% scaling or more (such as a 4K laptop), half size looks like the same screen at 100%: text stays readable, files are four times smaller, and recording and saving are much faster. Full resolution keeps every pixel, at the cost of size and speed. Other screens are always recorded at full resolution."));
            });
            ui.end_row();
            ui.label(t("Largest GIF width"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut r.gif_max_width).range(320..=1920).speed(10.0).suffix(" px"));
                info(ui, "rec-gifw", t("Wider recordings are scaled down for a GIF, which keeps files small. 960 px reads well in chat and documentation."));
            });
            ui.end_row();
            ui.label(t("Folder"));
            ui.horizontal(|ui| {
                let mut s = r.output_dir.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut s).desired_width(260.0)).changed() {
                    r.output_dir = s.into();
                }
                if ui.button(t("Browse...")).clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_directory(&r.output_dir).pick_folder() {
                        r.output_dir = d;
                    }
                }
                if ui.button(t("Open")).clicked() {
                    std::fs::create_dir_all(&r.output_dir).ok();
                    platform::open_folder_newest(&r.output_dir);
                }
            });
            ui.end_row();
        });

        section(ui, t("While recording"));
        check(ui, &mut r.countdown, t("Count down 3, 2, 1 before recording starts"), None);
        check(
            ui,
            &mut r.pointer_highlight,
            t("Highlight the mouse pointer"),
            Some(("rec-ptr", t("A soft yellow circle around the pointer, so viewers can follow it."))),
        );
        check(
            ui,
            &mut r.click_highlight,
            t("Show clicks"),
            Some(("rec-click", t("A ring where you click: orange for the left button, blue for the right."))),
        );
        note(ui, t("The pointer and these highlights are added when the recording is saved, so you can still switch them off afterwards in the clip window."));

        section(ui, t("Show keys and clicks in recordings"));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("rec-keys").icon(crate::editor::combo_icon).selected_text(r.keys.label()).width(320.0).show_ui(ui, |ui| {
                for k in KeyMode::ALL {
                    ui.selectable_value(&mut r.keys, k, k.label());
                }
            });
            info(ui, "rec-keys", t("Shortcuts and clicks only: combinations with Ctrl, Alt or Win (Ctrl+C, Alt+Tab, Win+E), keys like F1 to F12, Esc, Enter, Tab, the arrows and Delete, and clicks with a modifier (Ctrl+click). Typing, with or without Shift, is never shown.\n\nAll keys and clicks: also everything you type.\n\nKeys are kept only with the recording, on this PC, and are deleted with it after a day. Blink sends nothing anywhere."));
        });
        match r.keys {
            KeyMode::All => {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(t("Careful: everything you type while recording ends up in the video, passwords included. Use this only for a demo where you type nothing private.")).color(pal().warn)).wrap());
            }
            KeyMode::Shortcuts => note(ui, t("Typing never shows, so passwords stay out of the video.")),
            KeyMode::Off => note(ui, t("Off: Blink does not watch the keyboard while recording.")),
        }
    }

    fn updates(&mut self, ui: &mut egui::Ui) {
        section(ui, t("Updates"));
        ui.horizontal(|ui| {
            ui.label(tf("Version {0}", &[&crate::update::CURRENT]));
            if ui.button(t("Check for updates...")).clicked() {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--update").spawn();
                }
            }
        });
        check(
            ui,
            &mut self.cfg.check_updates,
            t("Check for updates automatically (once a day)"),
            Some(("updates", t("Blink asks GitHub once a day whether there is a newer version, and shows a notification if there is. Nothing is installed without your click. No personal data or screenshots are sent."))),
        );
        if !self.cfg.skipped_version.is_empty() {
            ui.horizontal(|ui| {
                note(ui, &tf("Skipped version: {0}", &[&self.cfg.skipped_version]));
                if ui.small_button(t("Remind me again")).clicked() {
                    self.cfg.skipped_version.clear();
                }
            });
        }
        self.whats_new(ui);
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        crate::editor::brand_header(ui, &self.logo, "Blink", &tf("Version {0}", &[&crate::update::CURRENT]));
        note(ui, t("Lightweight screenshot tool with an annotation editor."));
        section(ui, t("Privacy"));
        note(ui, t("Blink works on your PC. Screenshots are never uploaded: they only leave your PC when you paste or share them yourself. The only network traffic is the daily update check with GitHub (Updates page), which you can turn off."));
        section(ui, t("License"));
        note(ui, t("Blink is free, open-source software under the GNU General Public License, version 3 or later. The source code, the license and the notices of every component it includes are on GitHub."));
        let repo = format!("https://github.com/{}", crate::update::REPO);
        if external_link(ui, &repo).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&repo));
        }
        section(ui, t("Third-party software"));
        note(ui, t("Blink is built with these open-source components, under their licenses:"));
        ui.add_space(4.0);
        egui::Grid::new("notices").num_columns(3).spacing([16.0, 3.0]).show(ui, |ui| {
            for (name, license, url) in [
                ("egui / eframe", "MIT OR Apache-2.0", "https://github.com/emilk/egui"),
                ("image", "MIT OR Apache-2.0", "https://github.com/image-rs/image"),
                ("tiny-skia", "BSD-3-Clause", "https://github.com/linebender/tiny-skia"),
                ("resvg / usvg", "Apache-2.0 OR MIT", "https://github.com/linebender/resvg"),
                ("ab_glyph", "Apache-2.0", "https://github.com/alexheretic/ab-glyph"),
                ("serde / serde_json", "MIT OR Apache-2.0", "https://github.com/serde-rs/serde"),
                ("arboard", "MIT OR Apache-2.0", "https://github.com/1Password/arboard"),
                ("rfd", "MIT", "https://github.com/PolyMeilex/rfd"),
                ("chrono", "MIT OR Apache-2.0", "https://github.com/chronotope/chrono"),
                ("dirs", "MIT OR Apache-2.0", "https://github.com/dirs-dev/dirs-rs"),
                ("sha2", "MIT OR Apache-2.0", "https://github.com/RustCrypto/hashes"),
                #[cfg(windows)]
                ("windows-rs", "MIT OR Apache-2.0", "https://github.com/microsoft/windows-rs"),
                #[cfg(not(windows))]
                ("winit", "Apache-2.0", "https://github.com/rust-windowing/winit"),
                #[cfg(not(windows))]
                ("softbuffer", "MIT OR Apache-2.0", "https://github.com/rust-windowing/softbuffer"),
                #[cfg(target_os = "linux")]
                ("x11rb", "MIT OR Apache-2.0", "https://github.com/psychon/x11rb"),
                #[cfg(target_os = "linux")]
                ("wayland-rs", "MIT", "https://github.com/Smithay/wayland-rs"),
                #[cfg(target_os = "linux")]
                ("ashpd", "MIT", "https://github.com/bilelmoussaoui/ashpd"),
                #[cfg(target_os = "linux")]
                ("ksni", "Unlicense", "https://github.com/iovxw/ksni"),
                #[cfg(target_os = "macos")]
                ("objc2", "MIT", "https://github.com/madsmtm/objc2"),
                #[cfg(target_os = "macos")]
                ("tray-icon / global-hotkey", "MIT OR Apache-2.0", "https://github.com/tauri-apps/tray-icon"),
                (
                    "Twemoji (emoji stamps)",
                    "CC-BY 4.0, (c) Twitter, Inc. and other contributors",
                    "https://github.com/jdecked/twemoji",
                ),
            ] {
                ui.label(RichText::new(name).color(pal().text));
                ui.label(RichText::new(license).color(pal().muted));
                if external_link(ui, url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                ui.end_row();
            }
        });
    }

    fn whats_new(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        let heading = ui.label(
            RichText::new(t("What's new"))
                .family(egui::FontFamily::Name("ui_semibold".into()))
                .size(15.0)
                .color(pal().text),
        );
        ui.add_space(4.0);
        if std::mem::take(&mut self.scroll_to_whats_new) {
            heading.scroll_to_me(Some(egui::Align::TOP));
        }
        note(ui, t("What changed in each version of Blink."));
        ui.add_space(6.0);
        for (i, e) in crate::changelog::entries().iter().enumerate() {
            let current = e.version == crate::update::CURRENT;
            let mut title = tf("Version {0}", &[&e.version]);
            if current {
                title = format!("{title}  ({})", t("this version"));
            }
            let header = RichText::new(title).family(egui::FontFamily::Name("ui_semibold".into())).color(pal().text);
            egui::CollapsingHeader::new(header)
                .icon(crate::editor::collapsing_icon)
                .id_salt(("version", e.version))
                .default_open(i == 0)
                .show(ui, |ui| {
                    if !e.date.is_empty() {
                        note(ui, e.date);
                    }
                    crate::update_ui::release_notes(ui, &e.notes);
                    ui.add_space(4.0);
                });
        }
    }

    fn save(&mut self) -> Result<(), String> {
        let all: Vec<Hotkey> = self.cfg.hotkeys.available().into_iter().map(|e| e.2).collect();
        for (i, a) in all.iter().enumerate() {
            if a.is_enabled() && all[i + 1..].iter().any(|b| b.same_combo(a)) {
                return Err(tf("{0} is assigned twice.", &[&a.label()]));
            }
        }
        self.cfg.save().map_err(|e| tf("Could not save settings: {0}", &[&e]))?;
        self.saved = self.cfg.clone();
        platform::set_autostart(self.cfg.start_with_windows)?;
        platform::notify_resident_reload();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_glyph_sits_on_whole_pixels() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            for c in [egui::pos2(100.0, 50.0), egui::pos2(100.3, 50.7), egui::pos2(17.55, 9.1)] {
                let (dot, stem) = info_glyph(c, ppp);
                for v in [
                    dot.left(),
                    dot.right(),
                    dot.top(),
                    dot.bottom(),
                    stem.left(),
                    stem.right(),
                    stem.top(),
                    stem.bottom(),
                ] {
                    assert!((v * ppp - (v * ppp).round()).abs() < 1e-3, "{v} at {ppp}");
                }
                assert!((dot.width() - stem.width()).abs() < 1e-4 && (dot.width() - dot.height()).abs() < 1e-4);
                assert!(dot.bottom() < stem.top());
                let mid = (dot.top() + stem.bottom()) / 2.0;
                assert!((mid - c.y).abs() <= 0.5 / ppp + 1e-3 && (dot.center().x - c.x).abs() <= 0.5 / ppp + 1e-3);
            }
        }
    }
}
