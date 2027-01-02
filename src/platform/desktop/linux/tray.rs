//! The tray icon (StatusNotifierItem, which KDE, XFCE, Cinnamon, MATE and others show, and GNOME
//! with its AppIndicator extension) and the loop of the tray process.

use super::super::notice::{Act, Notice};
use super::super::resident::{Cmd, Entry, Resident, Send, Then};
use super::keys::Keys;
use super::portal;
use crate::config::Hotkey;
use crate::i18n::t;
use crate::platform::CaptureKind;
use ksni::blocking::TrayMethods;
use ksni::menu::{StandardItem, SubMenu};
use ksni::MenuItem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Tray {
    resident: Arc<Mutex<Resident>>,
    send: Send,
    icon: Vec<ksni::Icon>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "blink".into()
    }
    fn title(&self) -> String {
        "Blink".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: t("Blink screenshot").into(), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        let captures = self.resident.lock().is_ok_and(|r| r.cfg.tray_click_captures);
        (self.send)(if captures { Cmd::Capture(CaptureKind::Region) } else { Cmd::CaptureMenu });
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let entries = self.resident.lock().map(|r| r.menu()).unwrap_or_default();
        entries.into_iter().map(item).collect()
    }
    /// Having this makes the menu be built again when it opens, with the history of now.
    fn menu_about_to_show(&mut self) {}
}

fn item(e: Entry) -> MenuItem<Tray> {
    // "_" marks the access key here, where Windows has "&".
    let label = |l: &str| l.replace('_', "__").replace('&', "_");
    let act = |cmd: Cmd| -> Box<dyn Fn(&mut Tray) + std::marker::Send> { Box::new(move |t| (t.send)(cmd.clone())) };
    match e {
        Entry::Line => MenuItem::Separator,
        Entry::Title(text) => StandardItem { label: label(&text), enabled: false, ..Default::default() }.into(),
        Entry::Item { label: l, hotkey, cmd } => {
            StandardItem { label: label(&l), shortcut: shortcut(hotkey), activate: act(cmd), ..Default::default() }
                .into()
        }
        Entry::Shot { label: l, thumb, cmd } => {
            StandardItem { label: label(&l), icon_data: picture(thumb), activate: act(cmd), ..Default::default() }
                .into()
        }
        Entry::Sub { label: l, entries } => {
            SubMenu { label: label(&l), submenu: entries.into_iter().map(item).collect(), ..Default::default() }.into()
        }
    }
}

/// The hotkey next to an item, as the menu protocol writes it.
fn shortcut(hk: Hotkey) -> Vec<Vec<String>> {
    if !hk.is_enabled() || !crate::platform::caps().hotkeys {
        return Vec::new();
    }
    let mods = [(hk.ctrl, "Control"), (hk.alt, "Alt"), (hk.shift, "Shift"), (hk.win, "Super")];
    let key = crate::config::key_name(hk.vk).replace("Print Screen", "Print").replace(' ', "_");
    vec![mods.iter().filter(|m| m.0).map(|m| m.1.to_string()).chain([key]).collect()]
}

/// A history picture, as large as menus show one.
fn picture(img: Option<image::RgbaImage>) -> Vec<u8> {
    let Some(img) = img else { return Vec::new() };
    let mut out = std::io::Cursor::new(Vec::new());
    image::imageops::thumbnail(&img, 64, 40).write_to(&mut out, image::ImageFormat::Png).ok();
    out.into_inner()
}

/// The tray glyph, in the sizes panels use.
fn icon() -> Vec<ksni::Icon> {
    let ico = include_bytes!("../../../../assets/blink-tray.ico");
    let Ok(img) = image::load_from_memory_with_format(ico, image::ImageFormat::Ico) else { return Vec::new() };
    [22u32, 32, 48]
        .into_iter()
        .map(|n| {
            let small = img.resize_exact(n, n, image::imageops::FilterType::Lanczos3).into_rgba8();
            let data = small.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            ksni::Icon { width: n as i32, height: n as i32, data }
        })
        .collect()
}

pub fn run(start: impl FnOnce(Send) -> Resident) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
    let tx = Mutex::new(tx);
    let send: Send = Arc::new(move |c| {
        if let Ok(tx) = tx.lock() {
            tx.send(c).ok();
        }
    });
    let resident = start(send.clone());
    let first_run = resident.first_run;
    let resident = Arc::new(Mutex::new(resident));
    let tray = Tray { resident: resident.clone(), send: send.clone(), icon: icon() };
    // Also when nothing shows tray icons yet: it may start later than Blink at login.
    let tray = tray.assume_sni_available(true).spawn().ok();
    let mut keys = Keys::new(send);
    let mut register = |startup: bool| {
        if let Ok(r) = resident.lock() {
            let states = keys.apply(&r.hotkeys());
            r.hotkeys_registered(&states, startup);
        }
    };
    register(true);
    if first_run {
        say_when_there_is_no_tray();
    }
    while let Ok(cmd) = rx.recv() {
        let then = resident.lock().map(|mut r| r.handle(cmd)).unwrap_or(Then::Quit);
        match then {
            Then::Nothing => {}
            Then::Quit => break,
            Then::Menu | Then::Everything => {
                if then == Then::Everything {
                    register(false);
                }
                if let Some(t) = &tray {
                    t.update(|_| {});
                }
            }
        }
    }
    Ok(())
}

/// GNOME shows no tray icons without an extension: then Blink seems to do nothing.
fn say_when_there_is_no_tray() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        let there = || -> zbus::Result<bool> {
            let conn = zbus::blocking::Connection::session()?;
            let name = "org.kde.StatusNotifierWatcher";
            let p = zbus::blocking::Proxy::new(&conn, name, "/StatusNotifierWatcher", name)?;
            p.get_property("IsStatusNotifierHostRegistered")
        };
        if portal::in_time(Duration::from_secs(3), there).and_then(Result::ok) != Some(true) {
            Notice::text(
                t("Blink is running"),
                t("Your desktop shows no tray icons (GNOME needs the AppIndicator extension for that). \
                   Start Blink again to open its settings, or use the hotkeys."),
            )
            .doing(Act::Settings)
            .show();
        }
    });
}
