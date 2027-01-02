//! Notifications through the desktop's own service (`org.freedesktop.Notifications`), and the file
//! manager.

use super::super::notice::{Act, Notice, KEEP};
use super::APP_ID;
use futures_util::StreamExt;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::zvariant::Value;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Shows the notice and waits for a click. `None`: there is no notification service.
pub fn notify(n: &Notice) -> Option<Option<Act>> {
    let (n, shown) = (n.clone(), Arc::new(Mutex::new(None)));
    let id = shown.clone();
    match super::portal::in_time(KEEP, move || zbus::block_on(show(&n, &id))) {
        Some(answer) => answer,
        None => {
            // Nobody clicked: its buttons stop working when this process ends, so it goes too.
            if let Some(id) = shown.lock().ok().and_then(|s| *s) {
                let close = move || -> zbus::Result<()> {
                    let conn = zbus::blocking::Connection::session()?;
                    zbus::blocking::Proxy::new(&conn, NAME, PATH, NAME)?.call("CloseNotification", &(id,))
                };
                super::portal::in_time(Duration::from_secs(2), close);
            }
            Some(None)
        }
    }
}

async fn show(n: &Notice, shown: &Mutex<Option<u32>>) -> Option<Option<Act>> {
    let conn = zbus::Connection::session().await.ok()?;
    let p = zbus::Proxy::new(&conn, NAME, PATH, NAME).await.ok()?;
    let can: Vec<String> = p.call("GetCapabilities", &()).await.ok()?;
    let has = |c: &str| can.iter().any(|x| x == c);
    // Without buttons the screenshot could not be opened from it: Blink's own card can.
    if !n.buttons.is_empty() && !has("actions") {
        return None;
    }
    let mut actions = Vec::new();
    if let Some(a) = n.click {
        actions.extend(["default".to_string(), a.label().to_string()]);
    }
    for b in &n.buttons {
        actions.extend([b.id(), b.label().to_string()]);
    }
    let mut hints: HashMap<&str, Value> = HashMap::new();
    hints.insert("desktop-entry", APP_ID.into());
    hints.insert("urgency", 1u8.into());
    if let Some(thumb) = n.thumb.as_ref().and_then(|t| t.to_str()) {
        hints.insert("image-path", thumb.into());
    }
    let body = if has("body-markup") { escape(&n.body) } else { n.body.clone() };
    // Listening before it is shown, so no click is missed.
    let mut events = p.receive_all_signals().await.ok()?;
    let icon = if n.warning { "dialog-warning" } else { APP_ID };
    let wait = if n.warning { 12_000i32 } else { 8_000 };
    let args = ("Blink", 0u32, icon, n.title.as_str(), body.as_str(), actions, hints, wait);
    let id: u32 = p.call("Notify", &args).await.ok()?;
    if let Ok(mut s) = shown.lock() {
        *s = Some(id);
    }
    if n.click.is_none() && n.buttons.is_empty() {
        return Some(None);
    }
    while let Some(m) = events.next().await {
        let member = m.header().member().map(|m| m.as_str().to_string()).unwrap_or_default();
        match member.as_str() {
            "ActionInvoked" => match m.body().deserialize::<(u32, String)>() {
                Ok((of, key)) if of == id => {
                    return Some(if key == "default" { n.click } else { Act::from_id(&key) });
                }
                _ => {}
            },
            "NotificationClosed" => match m.body().deserialize::<(u32, u32)>() {
                Ok((of, _)) if of == id => return Some(None),
                _ => {}
            },
            _ => {}
        }
    }
    Some(None)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Shows a file selected in the file manager. False when there is none that can.
pub fn show_in_file_manager(file: &Path) -> bool {
    let Ok(url) = ashpd::url::Url::from_file_path(file) else { return false };
    let show = move || -> zbus::Result<()> {
        let conn = zbus::blocking::Connection::session()?;
        let name = "org.freedesktop.FileManager1";
        let p = zbus::blocking::Proxy::new(&conn, name, "/org/freedesktop/FileManager1", name)?;
        p.call("ShowItems", &(vec![url.as_str()], ""))
    };
    super::portal::in_time(Duration::from_secs(4), show).is_some_and(|r| r.is_ok())
}
