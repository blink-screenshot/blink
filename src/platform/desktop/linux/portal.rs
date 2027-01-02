//! The desktop portals (xdg-desktop-portal): the way GNOME, KDE and others let an app take a
//! screenshot or have global shortcuts under Wayland, after asking the user.

use super::super::desk::{Desk, Place, Screen};
use super::super::shoot::Blocked;
use super::{wayland, APP_ID};
use crate::i18n::{t, tf};
use ashpd::desktop::{screenshot::Screenshot, ResponseError};
use ashpd::Error;
use image::RgbaImage;
use std::time::Duration;

/// Tells the portal which app this is, so it can remember what the user allowed. Older portals
/// do not know this call; then the portal works it out itself, or asks again.
pub async fn introduce() {
    if let Ok(id) = ashpd::AppID::try_from(APP_ID) {
        ashpd::register_host_app(id).await.ok();
    }
}

pub fn grab() -> Result<Desk, Blocked> {
    let places = wayland::places().map_err(Blocked::new)?;
    let uri = zbus::block_on(async {
        introduce().await;
        let request = Screenshot::request().interactive(false).modal(false).send().await?;
        request.response().map(|s| s.uri().clone())
    });
    let img = match uri {
        Ok(uri) => {
            let path = uri.to_file_path().map_err(|()| Blocked::new("The portal gave no file."))?;
            let img = crate::imageio::load_image_file(&path).map_err(Blocked::new);
            // The portal leaves its picture in the Pictures folder: it was only for this.
            std::fs::remove_file(&path).ok();
            img?
        }
        Err(Error::Response(ResponseError::Cancelled)) => {
            return Err(Blocked::new(t(
                "Your desktop did not allow the screenshot. Allow it when it asks, or in its settings.",
            )));
        }
        // Small compositors (sway and others) may have no portal, but often have `grim`.
        Err(e) => grim().ok_or_else(|| {
            Blocked::new(tf(
                "Blink asks your desktop for the screenshot (xdg-desktop-portal), and that failed: {0}",
                &[&e],
            ))
        })?,
    };
    split(&img, &places).ok_or_else(|| Blocked::new("no screens"))
}

fn grim() -> Option<RgbaImage> {
    let out = std::process::Command::new("grim").args(["-t", "png", "-l", "0", "-"]).output().ok()?;
    let img = image::load_from_memory(&out.stdout).ok()?;
    Some(img.into_rgba8())
}

/// Cuts the picture of the whole desktop into the screens, each in its own pixels.
fn split(img: &RgbaImage, places: &[Place]) -> Option<Desk> {
    let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in places {
        let [x, y, w, h] = p.logical;
        (l, t, r, b) = (l.min(x), t.min(y), r.max(x + w), b.max(y + h));
    }
    let (kx, ky) = (img.width() as f64 / (r - l), img.height() as f64 / (b - t));
    let screens = places
        .iter()
        .map(|p| {
            let [x, y, w, h] = p.logical;
            let at = |v: f64, k: f64, max: u32| ((v * k).round().max(0.0) as u32).min(max);
            let (x0, y0) = (at(x - l, kx, img.width() - 1), at(y - t, ky, img.height() - 1));
            let (x1, y1) = (at(x - l + w, kx, img.width()), at(y - t + h, ky, img.height()));
            let (w, h) = ((x1 - x0).max(1), (y1 - y0).max(1));
            let part = image::imageops::crop_imm(img, x0, y0, w, h).to_image();
            let size = (p.rect.w as u32, p.rect.h as u32);
            let mut part = if part.dimensions() == size {
                part
            } else {
                // The desktop drew this screen at another scale than its own. By a whole number of
                // times, the nearest pixel is exact.
                let whole = w % size.0 == 0 && h % size.1 == 0;
                let filter =
                    if whole { image::imageops::FilterType::Nearest } else { image::imageops::FilterType::CatmullRom };
                image::imageops::resize(&part, size.0, size.1, filter)
            };
            for px in part.pixels_mut() {
                px.0[3] = 255;
            }
            Screen { place: *p, img: part }
        })
        .collect();
    Desk::new(screens)
}

/// Whether the desktop can give Blink hotkeys.
pub fn has_shortcuts() -> bool {
    version("org.freedesktop.portal.GlobalShortcuts") > 0
}

fn version(interface: &'static str) -> u32 {
    let read = move || -> zbus::Result<u32> {
        let conn = zbus::blocking::Connection::session()?;
        let p = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            interface,
        )?;
        p.get_property("version")
    };
    in_time(Duration::from_secs(3), read).and_then(Result::ok).unwrap_or(0)
}

/// The result of `f`, or `None` when it takes too long (a desktop service that hangs).
pub fn in_time<T: Send + 'static>(max: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(f()).ok());
    rx.recv_timeout(max).ok()
}

/// The dark or light choice of the desktop. Dark when it has none, like Blink itself.
pub fn prefers_dark() -> bool {
    let read = || -> zbus::Result<u32> {
        let conn = zbus::blocking::Connection::session()?;
        let p = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )?;
        let v: zbus::zvariant::OwnedValue = p.call("Read", &("org.freedesktop.appearance", "color-scheme"))?;
        // A value in a value.
        let mut v: zbus::zvariant::Value = v.into();
        while let zbus::zvariant::Value::Value(inner) = v {
            v = *inner;
        }
        Ok(u32::try_from(v)?)
    };
    // 1 is dark, 2 is light, 0 is no preference.
    in_time(Duration::from_millis(700), read).and_then(Result::ok) != Some(2)
}

#[cfg(test)]
mod tests {
    use super::super::super::desk::place_scaled;
    use super::*;
    use image::Rgba;

    #[test]
    fn the_portals_picture_is_cut_into_screens() {
        // A 2x screen of 10x10 points next to a 1x one: the desktop draws both at 2x.
        let p =
            place_scaled(&[([0.0, 0.0, 10.0, 10.0], (20, 20), 2.0, 1), ([10.0, 0.0, 10.0, 10.0], (10, 10), 1.0, 2)]);
        let img = RgbaImage::from_fn(40, 20, |x, _| if x < 20 { Rgba([1, 1, 1, 0]) } else { Rgba([2, 2, 2, 0]) });
        let d = split(&img, &p).unwrap();
        assert_eq!((d.screens[0].img.dimensions(), d.screens[1].img.dimensions()), ((20, 20), (10, 10)));
        assert!(d.screens[0].img.pixels().all(|p| p.0 == [1, 1, 1, 255]));
        assert!(d.screens[1].img.pixels().all(|p| p.0 == [2, 2, 2, 255]));
    }
}
