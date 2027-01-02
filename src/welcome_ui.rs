//! First-start window (`Blink --welcome`, opened once by the tray process): the capture
//! hotkey, the Windows 11 Print Screen setting with a button to fix it, what happens after a
//! capture, and a test capture.

use crate::config::Config;
#[cfg(windows)]
use crate::config::VK_SNAPSHOT;
#[cfg(not(windows))]
use crate::config::{HotkeyState, HotkeyStatus};
use crate::i18n::{t, tf, Language};
use crate::platform;
use crate::theme::{self, pal};
use eframe::egui::{self, vec2, RichText};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn run() -> Result<(), String> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(t("Welcome to Blink"))
        .with_inner_size([540.0, if cfg!(windows) { 590.0 } else { 640.0 }])
        .with_min_inner_size([480.0, 560.0])
        .with_app_id("blink-welcome");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/blink.png")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let mut options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    platform::window_setup(&mut options);
    eframe::run_native(
        "Blink welcome",
        options,
        Box::new(|cc| {
            crate::editor::setup_theme(&cc.egui_ctx);
            crate::editor::style_title_bar(cc);
            Ok(Box::new(WelcomeApp {
                cfg: Config::load(),
                checked: Instant::now(),
                #[cfg(windows)]
                snipping: platform::print_screen_opens_snipping(),
                #[cfg(not(windows))]
                access: platform::screen_access(),
                #[cfg(not(windows))]
                hotkeys: HotkeyStatus::load(),
                logo: crate::editor::logo_texture(&cc.egui_ctx),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

struct WelcomeApp {
    cfg: Config,
    /// When the Print Screen setting was read last (the user may change it in Windows).
    checked: Instant,
    #[cfg(windows)]
    snipping: bool,
    #[cfg(not(windows))]
    access: platform::ScreenAccess,
    #[cfg(not(windows))]
    hotkeys: Option<HotkeyStatus>,
    logo: egui::TextureHandle,
}

/// The three ways of working the welcome window offers.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Edit,
    Copy,
    Ask,
}

impl WelcomeApp {
    fn after(&self) -> After {
        if self.cfg.after_capture_ask {
            After::Ask
        } else if self.cfg.after_capture_open_editor {
            After::Edit
        } else {
            After::Copy
        }
    }

    /// Saves the choice right away: the tray process reads it on the next capture.
    fn set_after(&mut self, a: After) {
        let mut c = Config::load();
        c.after_capture_ask = a == After::Ask;
        c.after_capture_open_editor = a == After::Edit;
        c.after_capture_pin = false;
        if a != After::Ask {
            // Both promise the screenshot is on the clipboard.
            c.after_capture_copy = true;
        }
        if c.save().is_ok() {
            platform::notify_resident_reload();
        }
        self.cfg = c;
    }
}

impl WelcomeApp {
    /// Looks again at what the user may have changed in the settings of the system.
    fn check_system(&mut self) {
        #[cfg(windows)]
        {
            let was = self.snipping;
            self.snipping = platform::print_screen_opens_snipping();
            if was && !self.snipping {
                // The user switched the Windows setting off: have the tray process register
                // Print Screen again, so no restart is needed.
                platform::notify_resident_reload();
            }
        }
        #[cfg(not(windows))]
        {
            self.access = platform::screen_access();
            self.hotkeys = HotkeyStatus::load();
        }
    }
}

/// The step about what the system itself has to allow or stop doing.
#[cfg(windows)]
impl WelcomeApp {
    fn system_title(&self) -> Option<&'static str> {
        Some(t("Print Screen on Windows 11"))
    }

    fn system_step(&self, ui: &mut egui::Ui) {
        if self.cfg.hotkeys.region.vk != VK_SNAPSHOT {
            ui.label(
                RichText::new(t("Your capture key is not Print Screen, so nothing to do here.")).color(pal().muted),
            );
        } else if self.snipping {
            ui.label(RichText::new(t("Windows opens the Snipping Tool with Print Screen, so Blink does not get the key. Turn off \"Use the Print screen key to open screen capture\".")).color(pal().warn));
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new(t("Fix it")).strong().color(theme::INK)).fill(theme::ACCENT))
                    .on_hover_text(t("Opens the Windows setting"))
                    .clicked()
                {
                    platform::open_keyboard_settings();
                }
                ui.label(RichText::new(t("Blink picks up the key as soon as it is off.")).small().color(pal().muted));
            });
        } else {
            ui.label(RichText::new(format!("\u{2714} {}", t("Print Screen goes to Blink. All set."))).color(pal().ok));
        }
    }
}

/// Whether macOS lets Blink see the screen, and whether the capture key reaches Blink.
#[cfg(not(windows))]
impl WelcomeApp {
    fn key_state(&self) -> Option<HotkeyState> {
        let hk = self.cfg.hotkeys.region;
        let e = self.hotkeys.as_ref()?.get("region").filter(|e| e.hotkey == hk)?;
        Some(e.state)
    }

    fn system_title(&self) -> Option<&'static str> {
        if self.access != platform::ScreenAccess::NotNeeded {
            return Some(t("Let Blink see the screen"));
        }
        match self.key_state() {
            Some(HotkeyState::InUse) => Some(t("Free the capture key")),
            Some(HotkeyState::Unavailable) => Some(t("Set a capture key")),
            _ => None,
        }
    }

    fn system_step(&self, ui: &mut egui::Ui) {
        let button = |ui: &mut egui::Ui, text: &str| {
            ui.add(egui::Button::new(RichText::new(text).strong().color(theme::INK)).fill(theme::ACCENT)).clicked()
        };
        match self.access {
            platform::ScreenAccess::Allowed => {
                ui.label(
                    RichText::new(format!("\u{2714} {}", t("Blink may capture the screen. All set."))).color(pal().ok),
                );
            }
            platform::ScreenAccess::Denied => {
                ui.label(RichText::new(t("macOS asks for your permission: switch Blink on under Screen & System Audio Recording, then let macOS reopen Blink.")).color(pal().warn));
                if button(ui, t("Open System Settings")) {
                    platform::open_screen_access();
                }
            }
            platform::ScreenAccess::NotNeeded => {
                let text = if self.key_state() == Some(HotkeyState::Unavailable) {
                    t("Your desktop gave Blink no shortcut. Add one in its keyboard settings, with the command: blink --capture region")
                } else {
                    t("Your desktop uses this key for its own screenshots, so Blink does not get it. Switch that off in the keyboard settings, or choose another key in the settings of Blink.")
                };
                ui.label(RichText::new(text).color(pal().warn));
                ui.horizontal(|ui| {
                    if button(ui, t("Keyboard settings")) {
                        platform::open_keyboard_settings();
                    }
                    if ui.button(t("Try again")).clicked() {
                        platform::notify_resident_reload();
                    }
                });
            }
        }
    }
}

fn step(ui: &mut egui::Ui, n: u32, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 12.0, theme::ACCENT);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            egui::FontId::new(13.0, egui::FontFamily::Name("ui_semibold".into())),
            theme::INK,
        );
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title).family(egui::FontFamily::Name("ui_semibold".into())).size(15.0).color(pal().text),
            );
            add(ui);
        });
    });
    ui.add_space(12.0);
}

impl eframe::App for WelcomeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        if self.checked.elapsed() > Duration::from_secs(1) {
            self.checked = Instant::now();
            self.check_system();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal().panel_raised).inner_margin(egui::Margin::same(24)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(40.0, 40.0)));
                    ui.label(
                        RichText::new(t("Welcome to Blink"))
                            .size(22.0)
                            .family(egui::FontFamily::Name("ui_semibold".into()))
                            .color(pal().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let before = self.cfg.language;
                        egui::ComboBox::from_id_salt("lang").icon(crate::editor::combo_icon).selected_text(self.cfg.language.native_name()).show_ui(ui, |ui| {
                            for l in Language::ALL {
                                ui.selectable_value(&mut self.cfg.language, l, l.native_name());
                            }
                        });
                        if self.cfg.language != before {
                            // Saved right away: the tray menu and every window use it.
                            let mut c = Config::load();
                            c.language = self.cfg.language;
                            c.save().ok();
                            c.apply_globals();
                            platform::notify_resident_reload();
                        }
                    });
                });
                ui.label(RichText::new(t("A few things to know, then you are ready.")).color(pal().muted));
                ui.add_space(16.0);

                let hk = self.cfg.hotkeys.region;
                step(ui, 1, t("Your capture key"), |ui| {
                    ui.label(if cfg!(windows) {
                        tf("Press {0} to select a region or window. Right-click the Blink icon in the taskbar corner for everything else.", &[&hk.label()])
                    } else if platform::caps().hotkeys {
                        tf("Press {0} to select a part of the screen. The menu of the Blink icon in the bar of your desktop has everything else.", &[&hk.label()])
                    } else {
                        t("Everything is in the menu of the Blink icon in the bar of your desktop.").into()
                    });
                });

                let mut n = 2;
                if let Some(title) = self.system_title() {
                    step(ui, n, title, |ui| self.system_step(ui));
                    n += 1;
                }

                let current = self.after();
                let mut chosen = current;
                step(ui, n, t("After a capture"), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (a, label, hint) in [
                        (After::Edit, t("Edit first"), t("The editor opens, the screenshot is already copied.")),
                        (After::Copy, t("Copy right away"), if cfg!(windows) { t("Like Win+Shift+S. The notification can still open the editor.") } else { t("The notification can still open the editor.") }),
                        (After::Ask, t("Ask me each time"), t("A menu: edit, copy, save or pin.")),
                    ] {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut chosen, a, label);
                            ui.label(RichText::new(hint).small().color(pal().muted));
                        });
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("You can change this later in Settings > General.")).small().color(pal().muted));
                });
                if chosen != current {
                    self.set_after(chosen);
                }

                step(ui, n + 1, t("Try it"), |ui| {
                    ui.label(t("Take a capture now: drag over part of the screen, then draw on it in the editor and press Copy."));
                    ui.add_space(4.0);
                    if ui
                        .add(egui::Button::new(RichText::new(t("Take a test capture")).strong().color(theme::INK)).fill(theme::ACCENT))
                        .clicked()
                        && platform::request_capture(platform::CaptureKind::Region)
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(t("Close")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button(t("Open settings")).clicked() {
                            if let Ok(exe) = std::env::current_exe() {
                                let _ = std::process::Command::new(exe).arg("--settings").spawn();
                            }
                        }
                    });
                });
            });
    }
}
