//! The always-running part: the tray icon, the hotkeys and the requests of other Blink
//! processes. What the system needs for it is in `sys`; what happens is here.

use super::{ipc, popup, spawn_self, sys, CaptureKind};
use crate::config::{config_path, Config, Hotkey, HotkeyState, HotkeyStatus, HotkeyStatusEntry};
use crate::i18n::{t, tf};
use crate::platform::desktop::notice::{Act, Notice};
use std::sync::Arc;
use std::time::Duration;

/// Something for the tray process to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Capture(CaptureKind),
    /// From the tray menu: that has to disappear first.
    CaptureFromMenu(CaptureKind),
    CaptureMenu,
    History(u64),
    OpenFile,
    OpenClipboard,
    OpenFolder,
    Settings,
    WhatsNew,
    Update,
    /// A newer version is out.
    UpdateFound(String),
    /// The desktop answered which hotkeys Blink gets (Linux).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    HotkeyStates(Vec<(&'static str, HotkeyState)>),
    /// The settings were saved.
    Reload,
    Quit,
}

pub type Send = Arc<dyn Fn(Cmd) + std::marker::Send + Sync>;

/// What `sys` has to do after a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// The menu changed.
    Menu,
    /// The settings changed: the hotkeys and the menu.
    Everything,
    Quit,
}

/// A line of the tray menu.
pub enum Entry {
    Title(String),
    Line,
    Item {
        label: String,
        hotkey: Hotkey,
        cmd: Cmd,
    },
    /// A screenshot of the history, with its small picture.
    Shot {
        label: String,
        thumb: Option<image::RgbaImage>,
        cmd: Cmd,
    },
    Sub {
        label: String,
        entries: Vec<Entry>,
    },
}

pub struct Resident {
    pub cfg: Config,
    update: Option<String>,
    /// Blink never ran here before.
    pub first_run: bool,
}

/// `capture`: a capture to start as soon as the tray runs (`Blink --capture`).
pub fn run_resident(capture: Option<CaptureKind>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if sys::leave_terminal() {
        return Ok(());
    }
    let Some(server) = ipc::claim()? else {
        // Already running: it takes the capture, or opens its settings. It may have started only
        // just now.
        let request = capture.map_or("settings".to_string(), |k| format!("capture {}", k.name()));
        for _ in 0..40 {
            if ipc::send(&request) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        return Ok(());
    };
    sys::run(move |send| Resident::start(server, send, capture))
}

impl Resident {
    fn start(server: ipc::Server, send: Send, capture: Option<CaptureKind>) -> Self {
        crate::imageio::remove_stale_raw_files();
        let first_run = !config_path().exists();
        if first_run {
            Config { start_with_windows: sys::autostart_by_default(), ..Config::default() }.save().ok();
        }
        let mut cfg = Config::load();
        sys::register_app();
        // Keeps the path right if the app was moved.
        sys::set_autostart(cfg.start_with_windows).ok();
        if first_run {
            spawn_self(&["--welcome"]);
        }
        let version = crate::update::CURRENT;
        if cfg.last_version != version {
            if !first_run {
                Notice::text(&tf("Blink updated to {0}", &[&version]), t("Click here to see what is new."))
                    .doing(Act::WhatsNew)
                    .show();
            }
            cfg.last_version = version.to_string();
            cfg.updated_at = if first_run { 0 } else { now_secs() };
            cfg.save().ok();
        }
        let s = send.clone();
        server.listen(move |request| match request.split_once(' ') {
            Some(("capture", kind)) => {
                if let Some(kind) = CaptureKind::parse(Some(kind)) {
                    s(Cmd::Capture(kind));
                }
            }
            _ => match request {
                "reload" => s(Cmd::Reload),
                "settings" => s(Cmd::Settings),
                "quit" => s(Cmd::Quit),
                _ => {}
            },
        });
        update_checks(send.clone());
        history_cleanup();
        if let Some(kind) = capture {
            send(Cmd::Capture(kind));
        }
        Self { cfg, update: None, first_run }
    }

    pub fn handle(&mut self, cmd: Cmd) -> Then {
        match cmd {
            Cmd::Capture(kind) => spawn_self(&["--shoot", kind.name()]),
            Cmd::CaptureFromMenu(kind) => spawn_self(&["--shoot", kind.name(), "--from-menu"]),
            Cmd::CaptureMenu => spawn_self(&["--popup", "capture"]),
            Cmd::History(id) => spawn_self(&["--history-copy", &id.to_string()]),
            Cmd::OpenFile => spawn_self(&["--open-dialog"]),
            Cmd::OpenClipboard => spawn_self(&["--clipboard"]),
            Cmd::OpenFolder => super::open_folder_newest(&self.cfg.output_dir),
            Cmd::Settings => spawn_self(&["--settings"]),
            Cmd::WhatsNew => spawn_self(&["--settings", "whats-new"]),
            Cmd::Update => spawn_self(&["--update"]),
            Cmd::UpdateFound(v) => {
                Notice::text(&tf("Blink {0} is available", &[&v]), t("Click here to see what is new and install it."))
                    .doing(Act::Update)
                    .show();
                self.update = Some(v);
                return Then::Menu;
            }
            Cmd::HotkeyStates(states) => self.hotkeys_registered(&states, false),
            Cmd::Reload => {
                self.cfg = Config::load();
                self.cfg.apply_globals();
                return Then::Everything;
            }
            Cmd::Quit => return Then::Quit,
        }
        Then::Nothing
    }

    /// The capture hotkeys of this system with what they do, in the order of `Hotkeys::list`.
    pub fn hotkeys(&self) -> Vec<(&'static str, &'static str, Hotkey, Cmd)> {
        self.cfg.hotkeys.list().into_iter().filter_map(|(id, name, hk)| Some((id, name, hk, hotkey_cmd(id)?))).collect()
    }

    /// Writes down how registering the hotkeys went, for the settings window, and says so when
    /// another app has them. `startup`: later on, the settings window shows it itself.
    pub fn hotkeys_registered(&self, states: &[(&'static str, HotkeyState)], startup: bool) {
        let mut status = HotkeyStatus::default();
        let mut taken = Vec::new();
        for (id, name, hotkey, _) in self.hotkeys() {
            let Some((_, state)) = states.iter().find(|(s, _)| *s == id) else { continue };
            if *state == HotkeyState::InUse {
                taken.push(format!("{} ({name})", hotkey.label()));
            }
            status.entries.push(HotkeyStatusEntry { id: id.to_string(), hotkey, state: *state });
        }
        status.save();
        if startup && !taken.is_empty() {
            Notice::warning(
                t("Some Blink hotkeys are in use"),
                &tf("Taken by another app or by the system: {0}. Choose others in Settings.", &[&taken.join(", ")]),
            )
            .doing(Act::Settings)
            .show();
        }
    }

    pub fn menu(&self) -> Vec<Entry> {
        let c = &self.cfg;
        let item = |label: &str, cmd: Cmd| Entry::Item { label: label.to_string(), hotkey: Hotkey::none(), cmd };
        let mut m = Vec::new();
        let age = now_secs() - c.updated_at;
        if c.updated_at > 0 && (0..24 * 60 * 60).contains(&age) {
            m.push(item(&tf("Blink {0} - See what's new", &[&crate::update::CURRENT]), Cmd::WhatsNew));
        } else {
            m.push(Entry::Title(format!("Blink {}", crate::update::CURRENT)));
        }
        m.push(Entry::Line);
        if let Some(v) = &self.update {
            m.push(item(&tf("&Update to Blink {0}...", &[v]), Cmd::Update));
            m.push(Entry::Line);
        }
        let keys = self.hotkeys();
        for it in popup::capture_items(c, crate::config::LastCapture::load().is_some()) {
            let Some(kind) = CaptureKind::parse(Some(it.id)) else { continue };
            let of = |k: &(_, _, Hotkey, Cmd)| (k.3 == Cmd::Capture(kind)).then_some(k.2);
            let hotkey = keys.iter().find_map(of).unwrap_or(Hotkey::none());
            m.push(Entry::Item { label: it.label, hotkey, cmd: Cmd::CaptureFromMenu(kind) });
        }
        m.push(Entry::Line);
        if c.history_size > 0 {
            m.push(Entry::Sub { label: t("&History").into(), entries: history_menu(c) });
        }
        m.push(item(t("&Open image from file..."), Cmd::OpenFile));
        m.push(item(t("Open image from &clipboard"), Cmd::OpenClipboard));
        m.push(Entry::Line);
        m.push(item(t("Open screenshots &folder"), Cmd::OpenFolder));
        m.push(item(t("S&ettings"), Cmd::Settings));
        if self.update.is_none() {
            m.push(item(t("Check for &updates..."), Cmd::Update));
        }
        m.push(Entry::Line);
        m.push(item(t("E&xit"), Cmd::Quit));
        m
    }
}

fn hotkey_cmd(id: &str) -> Option<Cmd> {
    let caps = crate::platform::caps();
    Some(match id {
        "region" => Cmd::Capture(CaptureKind::Region),
        "fullscreen" => Cmd::Capture(CaptureKind::Screen),
        "active_window" if caps.windows => Cmd::Capture(CaptureKind::Window),
        "scrolling" if caps.scrolling => Cmd::Capture(CaptureKind::Scrolling),
        "text" => Cmd::Capture(CaptureKind::Text),
        "repeat" => Cmd::Capture(CaptureKind::Last),
        "picker" => Cmd::CaptureMenu,
        _ => return None,
    })
}

fn history_menu(c: &Config) -> Vec<Entry> {
    let entries = crate::history::list(crate::history::Limits::from_config(c));
    if entries.is_empty() {
        return vec![Entry::Title(t("No screenshots yet").into())];
    }
    entries
        .iter()
        .map(|e| Entry::Shot {
            label: e.label().replace('\t', "   "),
            thumb: crate::history::thumbnail(e.id),
            cmd: Cmd::History(e.id),
        })
        .collect()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Checks GitHub shortly after start and then once a day, in the background.
fn update_checks(send: Send) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(45));
        let mut told = String::new();
        loop {
            let c = Config::load();
            if c.check_updates {
                if let Ok(crate::update::Check::Available(r)) = crate::update::check() {
                    let v = r.version.to_string();
                    if v != told && v != c.skipped_version {
                        told = v.clone();
                        send(Cmd::UpdateFound(v));
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(24 * 3600));
        }
    });
}

/// Removes expired History screenshots at start and every ten minutes after.
fn history_cleanup() {
    std::thread::spawn(|| loop {
        crate::history::prune(crate::history::Limits::from_config(&Config::load()));
        std::thread::sleep(Duration::from_secs(600));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_has_every_capture_with_its_hotkey() {
        let r = Resident { cfg: Config::default(), update: Some("9.9.9".into()), first_run: false };
        let menu = r.menu();
        let has = |want: &Cmd| menu.iter().any(|e| matches!(e, Entry::Item { cmd, .. } if cmd == want));
        for cmd in [
            Cmd::CaptureFromMenu(CaptureKind::Region),
            Cmd::CaptureFromMenu(CaptureKind::Text),
            Cmd::Settings,
            Cmd::Update,
            Cmd::Quit,
        ] {
            assert!(has(&cmd), "{cmd:?}");
        }
        let region = menu.iter().find_map(|e| match e {
            Entry::Item { hotkey, cmd: Cmd::CaptureFromMenu(CaptureKind::Region), .. } => Some(*hotkey),
            _ => None,
        });
        assert_eq!(region, Some(Config::default().hotkeys.region));
    }

    #[test]
    fn recording_has_no_hotkey_here() {
        assert_eq!(hotkey_cmd("record"), None);
        assert_eq!(hotkey_cmd("picker"), Some(Cmd::CaptureMenu));
    }
}
