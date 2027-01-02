//! Global hotkeys: grabbed from the X server, or asked from the desktop (the GlobalShortcuts
//! portal) under Wayland.

use super::super::resident::{Cmd, Send};
use super::x11::X;
use super::{on_wayland, portal};
use crate::config::{Hotkey, HotkeyState};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, Mapping, ModMask};
use x11rb::protocol::Event;

/// A hotkey to register: its id, its name, the keys and what it does.
type Key = (&'static str, &'static str, Hotkey, Cmd);

/// The symbol a key types (as X11 numbers and names it), from the Windows key code the settings
/// keep.
fn symbol(vk: u32) -> Option<(u32, String)> {
    let named = |code: u32, name: &str| Some((code, name.to_string()));
    match vk {
        crate::config::VK_SNAPSHOT => named(0xFF61, "Print"),
        0x70..=0x87 => named(0xFFBE + vk - 0x70, &format!("F{}", vk - 0x6F)),
        0x30..=0x39 => named(vk, &char::from(vk as u8).to_string()),
        0x41..=0x5A => named(vk + 32, &char::from(vk as u8 + 32).to_string()),
        0x13 => named(0xFF13, "Pause"),
        0x91 => named(0xFF14, "Scroll_Lock"),
        0x2D => named(0xFF63, "Insert"),
        0x24 => named(0xFF50, "Home"),
        0x23 => named(0xFF57, "End"),
        0x21 => named(0xFF55, "Page_Up"),
        0x22 => named(0xFF56, "Page_Down"),
        _ => None,
    }
}

/// The keys as the portal writes them: `CTRL+SHIFT+Print`.
fn trigger(hk: Hotkey) -> Option<String> {
    let (_, name) = symbol(hk.vk)?;
    let mods = [(hk.ctrl, "CTRL"), (hk.alt, "ALT"), (hk.shift, "SHIFT"), (hk.win, "LOGO")];
    Some(mods.iter().filter(|m| m.0).map(|m| m.1).chain([name.as_str()]).collect::<Vec<_>>().join("+"))
}

/// Num Lock, Caps Lock and both: X11 sees a key with one of those on as another combination.
const LOCKS: [u16; 4] = [0, 2, 16, 18];
/// Shift, Ctrl, Alt and the logo key.
const MODS: u16 = 1 | 4 | 8 | 64;

type Grabbed = Arc<Mutex<Vec<(u8, u16, Cmd)>>>;

pub struct Keys {
    x: Option<(Arc<X>, Grabbed)>,
    send: Send,
    /// Counts up at every change, so the thread of an older set of shortcuts ends.
    portal_run: Arc<AtomicU32>,
}

impl Keys {
    pub fn new(send: Send) -> Self {
        let x = if on_wayland() { None } else { X::open().ok().map(|x| (Arc::new(x), Grabbed::default())) };
        if let Some((x, grabbed)) = &x {
            let (x, grabbed, send) = (x.clone(), grabbed.clone(), send.clone());
            std::thread::spawn(move || listen(&x, &grabbed, &send));
        }
        Self { x, send, portal_run: Arc::default() }
    }

    /// Registers these instead of the ones before, and says how that went.
    pub fn apply(&mut self, keys: &[Key]) -> Vec<(&'static str, HotkeyState)> {
        match &self.x {
            Some((x, grabbed)) => grab(x, grabbed, keys),
            None if crate::platform::caps().hotkeys => self.ask_portal(keys),
            None => keys.iter().map(|k| (k.0, off_or(k.2, HotkeyState::Unavailable))).collect(),
        }
    }

    fn ask_portal(&self, keys: &[Key]) -> Vec<(&'static str, HotkeyState)> {
        let run = self.portal_run.fetch_add(1, Ordering::SeqCst) + 1;
        let (keys, current, send) = (keys.to_vec(), self.portal_run.clone(), self.send.clone());
        let states = keys.iter().map(|k| (k.0, off_or(k.2, HotkeyState::Active))).collect();
        std::thread::spawn(move || {
            let states = |got: &dyn Fn(&str) -> bool| {
                let state = |k: &Key| if got(k.0) { HotkeyState::Active } else { HotkeyState::Unavailable };
                keys.iter().map(|k| (k.0, off_or(k.2, state(k)))).collect::<Vec<_>>()
            };
            let done = zbus::block_on(shortcuts(&keys, &send, &|| current.load(Ordering::SeqCst) == run, &states));
            if let Err(e) = done {
                eprintln!("Blink: global shortcuts: {e}");
                send(Cmd::HotkeyStates(states(&|_| false)));
            }
        });
        states
    }
}

fn off_or(hk: Hotkey, state: HotkeyState) -> HotkeyState {
    if hk.is_enabled() {
        state
    } else {
        HotkeyState::Disabled
    }
}

fn grab(x: &X, grabbed: &Grabbed, keys: &[Key]) -> Vec<(&'static str, HotkeyState)> {
    let Ok(mut now) = grabbed.lock() else { return Vec::new() };
    for (code, mods, _) in now.drain(..) {
        for lock in LOCKS {
            if let Ok(c) = x.conn.ungrab_key(code, x.root, ModMask::from(mods | lock)) {
                c.ignore_error();
            }
        }
    }
    let mut out = Vec::new();
    for (id, _, hk, cmd) in keys {
        let mut state = off_or(*hk, HotkeyState::InUse);
        if let Some((sym, _)) = symbol(hk.vk).filter(|_| hk.is_enabled()) {
            let mods = [(hk.shift, 1u16), (hk.ctrl, 4), (hk.alt, 8), (hk.win, 64)];
            let mods = mods.iter().filter(|m| m.0).map(|m| m.1).sum::<u16>();
            // Some keyboards have a symbol on more than one key (often one that is not there):
            // another app that has one of them has the key.
            let codes = x.keycodes(sym);
            let mut got = 0;
            for &code in &codes {
                let asked = LOCKS.map(|lock| {
                    let mods = ModMask::from(mods | lock);
                    x.conn.grab_key(false, x.root, mods, code, GrabMode::ASYNC, GrabMode::ASYNC)
                });
                let ok = asked
                    .into_iter()
                    .filter(|c| c.is_ok())
                    .map(|c| c.map(|c| c.check()))
                    .all(|r| matches!(r, Ok(Ok(()))));
                if ok {
                    now.push((code, mods, cmd.clone()));
                    got += 1;
                } else {
                    // Another app has it: not half of it either.
                    for lock in LOCKS {
                        if let Ok(c) = x.conn.ungrab_key(code, x.root, ModMask::from(mods | lock)) {
                            c.ignore_error();
                        }
                    }
                }
            }
            if got > 0 && got == codes.len() {
                state = HotkeyState::Active;
            }
        }
        out.push((*id, state));
    }
    let _ = x.conn.flush();
    out
}

fn listen(x: &X, grabbed: &Grabbed, send: &Send) {
    // The last key that came up, and when: a key that is held down comes up and goes down again
    // at the same moment.
    let mut up = (0u8, 0u32);
    while let Ok(event) = x.conn.wait_for_event() {
        match event {
            Event::KeyRelease(e) => up = (e.detail, e.time),
            Event::KeyPress(e) => {
                if up.0 == e.detail && e.time.wrapping_sub(up.1) < 3 {
                    continue;
                }
                let mods = u16::from(e.state) & MODS;
                let cmd = grabbed
                    .lock()
                    .ok()
                    .and_then(|g| g.iter().find(|(c, m, _)| *c == e.detail && *m == mods).map(|g| g.2.clone()));
                if let Some(cmd) = cmd {
                    send(cmd);
                }
            }
            // Another keyboard layout: the same key may have another code now.
            Event::MappingNotify(e) if e.request == Mapping::KEYBOARD => send(Cmd::Reload),
            _ => {}
        }
    }
}

/// Asks the desktop for the shortcuts and passes them on, for as long as `current` says so. The
/// user can change them in the settings of the desktop.
async fn shortcuts(
    keys: &[Key],
    send: &Send,
    current: &(dyn Fn() -> bool + Sync),
    states: &dyn Fn(&dyn Fn(&str) -> bool) -> Vec<(&'static str, HotkeyState)>,
) -> ashpd::Result<()> {
    portal::introduce().await;
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session().await?;
    let mut pressed = std::pin::pin!(portal.receive_activated().await?);
    let wanted: Vec<NewShortcut> = keys
        .iter()
        .filter(|k| k.2.is_enabled())
        .map(|(id, name, hk, _)| NewShortcut::new(*id, *name).preferred_trigger(trigger(*hk).as_deref()))
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let bound = portal.bind_shortcuts(&session, &wanted, None).await?.response()?;
    send(Cmd::HotkeyStates(states(&|id| bound.shortcuts().iter().any(|s| s.id() == id))));
    while let Some(p) = pressed.next().await {
        if !current() {
            break;
        }
        if let Some(k) = keys.iter().find(|k| k.0 == p.shortcut_id()) {
            send(k.3.clone());
        }
    }
    session.close().await.ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{selectable_keys, Hotkeys};

    #[test]
    fn every_key_of_the_settings_exists_here() {
        for (vk, name) in selectable_keys() {
            assert_eq!(symbol(vk).is_some(), vk != 0, "{name}");
        }
        assert_eq!(symbol(0x7B), Some((0xFFC9, "F12".into())));
    }

    #[test]
    fn shortcuts_are_written_like_the_portal_wants() {
        let h = Hotkeys::default();
        assert_eq!(trigger(Hotkey::new(true, false, true, 0x41)).as_deref(), Some("CTRL+SHIFT+a"));
        assert_eq!(trigger(Hotkey::none()), None);
        assert!(trigger(h.region).is_some());
    }
}
