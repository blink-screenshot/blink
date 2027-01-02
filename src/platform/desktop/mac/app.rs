//! The tray process: the icon in the menu bar and the hotkeys, in an event loop of winit.

use super::super::notice::Notice;
use super::super::resident::{Cmd, Entry, Resident, Send, Then};
use super::super::spawn_self;
use crate::config::{Hotkey, HotkeyState};
use crate::i18n::t;
use crate::platform::CaptureKind;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{ffi, sel, MainThreadMarker};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{IconMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowId;

#[derive(Debug)]
enum Event {
    Do(Cmd),
    /// The mouse came over the icon: the menu may open.
    Hover,
    /// A left click on the icon.
    Click,
}

struct Tray {
    resident: Resident,
    icon: Option<TrayIcon>,
    /// What the items of the menu do.
    items: HashMap<MenuId, Cmd>,
    keys: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    /// What the hotkeys do. The handler of their events reads it.
    actions: Arc<Mutex<HashMap<u32, Cmd>>>,
}

pub fn run(start: impl FnOnce(Send) -> Resident) -> Result<(), String> {
    let mut builder = EventLoop::<Event>::with_user_event();
    builder
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_activate_ignoring_other_apps(false)
        .with_default_menu(false);
    let event_loop = builder.build().map_err(|e| e.to_string())?;
    let proxy = Mutex::new(event_loop.create_proxy());
    let post = Arc::new(move |e: Event| {
        if let Ok(p) = proxy.lock() {
            p.send_event(e).ok();
        }
    });
    let p = post.clone();
    let send: Send = Arc::new(move |c| p(Event::Do(c)));
    let p = post.clone();
    TrayIconEvent::set_event_handler(Some(move |e| match e {
        TrayIconEvent::Enter { .. } => p(Event::Hover),
        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => p(Event::Click),
        _ => {}
    }));
    // The handler gets only the id of an item; `Tray` knows what that does.
    let chosen: Arc<Mutex<HashMap<MenuId, Cmd>>> = Arc::default();
    let (p, c) = (post.clone(), chosen.clone());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Some(cmd) = c.lock().ok().and_then(|c| c.get(&e.id).cloned()) {
            p(Event::Do(cmd));
        }
    }));
    let actions: Arc<Mutex<HashMap<u32, Cmd>>> = Arc::default();
    let (p, a) = (post, actions.clone());
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            if let Some(cmd) = a.lock().ok().and_then(|a| a.get(&e.id).cloned()) {
                p(Event::Do(cmd));
            }
        }
    }));
    answer_the_finder(send.clone());
    let resident = start(send);
    if resident.first_run && super::install::is_temporary() {
        Notice::warning(
            t("Move Blink to your Applications folder"),
            t("Blink now runs from the disk image or your downloads. Quit it from the menu bar, drag it to Applications and start it there: then it can update itself and start when you log in."),
        )
        .show();
    }
    let mut tray = Tray { resident, icon: None, items: HashMap::new(), keys: None, registered: Vec::new(), actions };
    let shared = chosen;
    let mut app = Shared { tray: &mut tray, chosen: shared };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

/// The tray with the table its menu handler reads.
struct Shared<'a> {
    tray: &'a mut Tray,
    chosen: Arc<Mutex<HashMap<MenuId, Cmd>>>,
}

impl ApplicationHandler<Event> for Shared<'_> {
    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        // Not before: AppKit has to run for an icon in the menu bar.
        if cause == StartCause::Init {
            self.tray.show_icon();
            self.tray.keys = GlobalHotKeyManager::new().map_err(|e| eprintln!("Blink: hotkeys: {e}")).ok();
            self.menu();
            self.tray.register(true);
        }
    }

    fn resumed(&mut self, _el: &ActiveEventLoop) {}

    fn user_event(&mut self, el: &ActiveEventLoop, event: Event) {
        let cmd = match event {
            // The history may have changed since the last time.
            Event::Hover => return self.menu(),
            Event::Click if self.tray.resident.cfg.tray_click_captures => Cmd::Capture(CaptureKind::Region),
            Event::Click => return,
            Event::Do(cmd) => cmd,
        };
        match self.tray.resident.handle(cmd) {
            Then::Nothing => {}
            Then::Quit => el.exit(),
            Then::Menu => self.menu(),
            Then::Everything => {
                self.tray.register(false);
                self.menu();
            }
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}
}

impl Shared<'_> {
    fn menu(&mut self) {
        self.tray.build_menu();
        if let Ok(mut c) = self.chosen.lock() {
            c.clone_from(&self.tray.items);
        }
    }
}

impl Tray {
    fn show_icon(&mut self) {
        let made = TrayIconBuilder::new()
            .with_tooltip(t("Blink screenshot"))
            .with_icon_as_template(true)
            .with_icon(match icon() {
                Some(i) => i,
                None => return,
            })
            .build();
        match made {
            Ok(i) => self.icon = Some(i),
            Err(e) => eprintln!("Blink: menu bar: {e}"),
        }
    }

    fn build_menu(&mut self) {
        let Some(icon) = &self.icon else { return };
        let menu = Menu::new();
        let mut items = HashMap::new();
        for e in self.resident.menu() {
            if let Some(i) = item(e, &mut items) {
                menu.append(i.as_ref()).ok();
            }
        }
        icon.set_menu(Some(Box::new(menu)));
        icon.set_show_menu_on_left_click(!self.resident.cfg.tray_click_captures);
        self.items = items;
    }

    fn register(&mut self, startup: bool) {
        let keys = self.resident.hotkeys();
        let mut actions = HashMap::new();
        let mut states = Vec::new();
        if let Some(m) = &self.keys {
            for k in self.registered.drain(..) {
                m.unregister(k).ok();
            }
        }
        for (id, _, hk, cmd) in keys {
            if !hk.is_enabled() {
                states.push((id, HotkeyState::Disabled));
                continue;
            }
            let key = accelerator(hk).and_then(|s| s.parse::<HotKey>().ok());
            let ok = self.keys.as_ref().zip(key).is_some_and(|(m, k)| {
                let ok = m.register(k).is_ok();
                if ok {
                    self.registered.push(k);
                    actions.insert(k.id(), cmd.clone());
                }
                ok
            });
            states.push((id, if ok { HotkeyState::Active } else { HotkeyState::InUse }));
        }
        if let Ok(mut a) = self.actions.lock() {
            *a = actions;
        }
        self.resident.hotkeys_registered(&states, startup);
    }
}

fn item(e: Entry, items: &mut HashMap<MenuId, Cmd>) -> Option<Box<dyn IsMenuItem>> {
    // "&" marks the access key on Windows; menus of a Mac have none.
    let label = |l: &str| l.replace('&', "");
    Some(match e {
        Entry::Line => Box::new(PredefinedMenuItem::separator()),
        Entry::Title(text) => Box::new(MenuItem::new(label(&text), false, None)),
        Entry::Item { label: l, hotkey, cmd } => {
            let keys = Some(hotkey).filter(|h| h.is_enabled()).and_then(accelerator);
            let i = MenuItem::new(label(&l), true, keys.and_then(|k| k.parse::<Accelerator>().ok()));
            items.insert(i.id().clone(), cmd);
            Box::new(i)
        }
        Entry::Shot { label: l, thumb, cmd } => {
            let small = thumb.map(|i| image::imageops::thumbnail(&i, 64, 36));
            let icon = small.and_then(|i| {
                let (w, h) = i.dimensions();
                tray_icon::menu::Icon::from_rgba(i.into_raw(), w, h).ok()
            });
            let i = IconMenuItem::new(label(&l), true, icon, None);
            items.insert(i.id().clone(), cmd);
            Box::new(i)
        }
        Entry::Sub { label: l, entries } => {
            let sub = Submenu::new(label(&l), true);
            for e in entries {
                if let Some(i) = item(e, items) {
                    sub.append(i.as_ref()).ok();
                }
            }
            Box::new(sub)
        }
    })
}

/// The keys as the menu and the hotkeys read them, from the Windows key code the settings keep.
fn accelerator(hk: Hotkey) -> Option<String> {
    let key = match hk.vk {
        0x70..=0x83 => format!("F{}", hk.vk - 0x6F),
        0x30..=0x39 => format!("Digit{}", char::from(hk.vk as u8)),
        0x41..=0x5A => format!("Key{}", char::from(hk.vk as u8)),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        _ => return None,
    };
    let mods = [(hk.ctrl, "Control"), (hk.alt, "Alt"), (hk.shift, "Shift"), (hk.win, "Super")];
    Some(mods.iter().filter(|m| m.0).map(|m| m.1).chain([key.as_str()]).collect::<Vec<_>>().join("+"))
}

/// The glyph of the tray. macOS gives it the colour that goes with the menu bar.
fn icon() -> Option<Icon> {
    const SIZE: u32 = 36;
    let ico = include_bytes!("../../../../assets/blink-tray.ico");
    let img = image::load_from_memory_with_format(ico, image::ImageFormat::Ico).ok()?;
    let small = img.resize_exact(SIZE, SIZE, image::imageops::FilterType::Lanczos3).into_rgba8();
    Icon::from_rgba(small.into_raw(), SIZE, SIZE).ok()
}

// ---- opened again, or with a file -------------------------------------------------------------------

static SEND: OnceLock<Send> = OnceLock::new();

/// Starting Blink while it runs, and *Open With*, do not start another process on a Mac: the
/// running one hears about it. winit has the application delegate and does not pass these on, so
/// they are added to it.
fn answer_the_finder(send: Send) {
    SEND.set(send).ok();
    extern "C-unwind" fn reopen(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, windows: Bool) -> Bool {
        if !windows.as_bool() {
            if let Some(send) = SEND.get() {
                send(Cmd::Settings);
            }
        }
        Bool::YES
    }
    extern "C-unwind" fn open_urls(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, urls: *mut AnyObject) {
        // SAFETY: AppKit passes an array of NSURL.
        let Some(urls) = (unsafe { (urls as *const NSArray<NSURL>).as_ref() }) else { return };
        for path in urls.iter().filter(|u| u.isFileURL()).filter_map(|u| u.path()) {
            spawn_self(&[path.to_string()]);
        }
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let (Some(delegate), Some(class)) = (app.delegate(), AnyClass::get(c"WinitApplicationDelegate")) else { return };
    // SAFETY: the functions take and return what the type strings say ("B": BOOL on arm64; on
    // Intel it is a signed char, "c").
    unsafe {
        let class = class as *const AnyClass as *mut AnyClass;
        let (types_reopen, types_urls) =
            if cfg!(target_arch = "aarch64") { (c"B@:@B", c"v@:@@") } else { (c"c@:@c", c"v@:@@") };
        let reopen: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool = reopen;
        let open_urls: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) = open_urls;
        ffi::class_addMethod(
            class,
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            std::mem::transmute::<*const (), Imp>(reopen as *const ()),
            types_reopen.as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(application:openURLs:),
            std::mem::transmute::<*const (), Imp>(open_urls as *const ()),
            types_urls.as_ptr(),
        );
    }
    // AppKit looks at what a delegate can do when it is set.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_hotkey_is_one_macos_takes() {
        for (_, _, hk) in crate::config::Hotkeys::default().list() {
            if hk.is_enabled() {
                let s = accelerator(hk).expect("a key");
                assert!(s.parse::<HotKey>().is_ok() && s.parse::<Accelerator>().is_ok(), "{s}");
            }
        }
    }
}
