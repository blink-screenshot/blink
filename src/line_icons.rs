//! Simple line icons on a 24 x 24 grid (the style of Fluent / Lucide icons), rasterized with
//! tiny-skia: the tray menu uses them (as bitmaps, `platform/win/tray_icons.rs`) and the
//! settings window's navigation. The capture modes that are on the overlay's mode bar use the
//! bar's own icons (see `capture_bar::mode_icon`), so a mode looks the same everywhere.

use crate::capture_bar::{self, Mode};
use eframe::egui::Color32;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Region,
    Fullscreen,
    AllScreens,
    Window,
    Scrolling,
    /// Copy text from the screen.
    Text,
    OpenFile,
    Clipboard,
    Folder,
    Settings,
    Exit,
    Update,
    Edit,
    Save,
    /// A sparkle, for "See what's new".
    WhatsNew,
    /// A clock, for History.
    History,
    /// Record the screen (the mode bar's icon).
    Record,
    /// Stop recording: a square.
    Stop,
    /// Pin a screenshot to the screen: a push pin.
    Pin,
    /// Repeat the last capture: an arrow running round.
    Repeat,
    /// Hotkeys (Settings): a keyboard.
    Keyboard,
    /// About (Settings): an "i" in a circle.
    Info,
}

fn rrect(pb: &mut PathBuilder, l: f32, t: f32, r: f32, b: f32, rad: f32) {
    pb.move_to(l + rad, t);
    pb.line_to(r - rad, t);
    pb.quad_to(r, t, r, t + rad);
    pb.line_to(r, b - rad);
    pb.quad_to(r, b, r - rad, b);
    pb.line_to(l + rad, b);
    pb.quad_to(l, b, l, b - rad);
    pb.line_to(l, t + rad);
    pb.quad_to(l, t, l + rad, t);
    pb.close();
}

fn line(pb: &mut PathBuilder, pts: &[(f32, f32)]) {
    pb.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
}

fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, from_deg: f32, to_deg: f32) {
    let n = 24;
    for i in 0..=n {
        let a = (from_deg + (to_deg - from_deg) * i as f32 / n as f32).to_radians();
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
}

/// Path of an icon in 24 x 24 grid units (stroked, not filled).
fn path(icon: Icon) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    match icon {
        // Drawn by the mode bar (see `bitmap`).
        Icon::Region | Icon::Fullscreen | Icon::AllScreens | Icon::Scrolling | Icon::Text | Icon::Record => {
            return None
        }
        Icon::Stop => {
            rrect(&mut pb, 6.0, 6.0, 18.0, 18.0, 2.5);
        }
        Icon::Pin => {
            // A push pin: the cap, the body widening into its base, and the needle.
            rrect(&mut pb, 7.5, 2.5, 16.5, 5.5, 1.5);
            line(
                &mut pb,
                &[
                    (9.0, 5.5),
                    (9.0, 10.5),
                    (5.5, 14.0),
                    (5.5, 17.0),
                    (18.5, 17.0),
                    (18.5, 14.0),
                    (15.0, 10.5),
                    (15.0, 5.5),
                ],
            );
            line(&mut pb, &[(12.0, 17.0), (12.0, 22.0)]);
        }
        Icon::Window => {
            rrect(&mut pb, 2.0, 4.0, 22.0, 20.0, 2.0);
            line(&mut pb, &[(2.0, 9.0), (22.0, 9.0)]);
            line(&mut pb, &[(5.5, 6.5), (5.6, 6.5)]);
            line(&mut pb, &[(8.5, 6.5), (8.6, 6.5)]);
        }
        Icon::OpenFile => {
            rrect(&mut pb, 3.0, 3.0, 21.0, 21.0, 2.0);
            if let Some(c) = PathBuilder::from_circle(9.0, 9.0, 2.0) {
                pb.push_path(&c);
            }
            line(&mut pb, &[(21.0, 15.0), (16.0, 10.0), (5.0, 21.0)]);
        }
        Icon::Clipboard => {
            rrect(&mut pb, 4.0, 4.0, 20.0, 22.0, 2.0);
            rrect(&mut pb, 8.0, 2.0, 16.0, 6.0, 1.0);
            line(&mut pb, &[(8.0, 12.0), (16.0, 12.0)]);
            line(&mut pb, &[(8.0, 16.0), (13.5, 16.0)]);
        }
        Icon::Folder => {
            pb.move_to(4.0, 20.0);
            pb.line_to(20.0, 20.0);
            pb.quad_to(22.0, 20.0, 22.0, 18.0);
            pb.line_to(22.0, 9.0);
            pb.quad_to(22.0, 7.0, 20.0, 7.0);
            pb.line_to(12.5, 7.0);
            pb.line_to(10.0, 4.0);
            pb.line_to(4.0, 4.0);
            pb.quad_to(2.0, 4.0, 2.0, 6.0);
            pb.line_to(2.0, 18.0);
            pb.quad_to(2.0, 20.0, 4.0, 20.0);
            pb.close();
        }
        Icon::Settings => {
            // Gear: eight teeth around a ring, with a hole.
            let (cx, cy) = (12.0, 12.0);
            let teeth = 8;
            for i in 0..teeth * 4 {
                let a = (i as f32 / (teeth * 4) as f32 * 360.0 - 90.0 + 360.0 / (teeth * 8) as f32).to_radians();
                let r = if (i / 2) % 2 == 0 { 9.8 } else { 7.4 };
                let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
                if i == 0 {
                    pb.move_to(x, y);
                } else {
                    pb.line_to(x, y);
                }
            }
            pb.close();
            if let Some(c) = PathBuilder::from_circle(cx, cy, 3.0) {
                pb.push_path(&c);
            }
        }
        Icon::Update => {
            line(&mut pb, &[(12.0, 3.0), (12.0, 15.0)]);
            line(&mut pb, &[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            line(&mut pb, &[(4.0, 16.0), (4.0, 20.0), (20.0, 20.0), (20.0, 16.0)]);
        }
        Icon::Edit => {
            // Pencil.
            line(&mut pb, &[(4.0, 20.0), (4.5, 15.5), (15.5, 4.5), (19.5, 8.5), (8.5, 19.5), (4.0, 20.0)]);
            line(&mut pb, &[(13.0, 7.0), (17.0, 11.0)]);
        }
        Icon::Save => {
            // Floppy disk.
            pb.move_to(5.0, 3.0);
            pb.line_to(16.5, 3.0);
            pb.line_to(21.0, 7.5);
            pb.line_to(21.0, 19.0);
            pb.quad_to(21.0, 21.0, 19.0, 21.0);
            pb.line_to(5.0, 21.0);
            pb.quad_to(3.0, 21.0, 3.0, 19.0);
            pb.line_to(3.0, 5.0);
            pb.quad_to(3.0, 3.0, 5.0, 3.0);
            pb.close();
            line(&mut pb, &[(7.5, 3.0), (7.5, 8.0), (15.0, 8.0), (15.0, 3.0)]);
            rrect(&mut pb, 7.0, 13.0, 17.0, 21.0, 1.0);
        }
        Icon::WhatsNew => {
            // A four-pointed sparkle with a small one beside it.
            let star = |pb: &mut PathBuilder, cx: f32, cy: f32, r: f32| {
                let k = r * 0.28;
                pb.move_to(cx, cy - r);
                pb.quad_to(cx + k, cy - k, cx + r, cy);
                pb.quad_to(cx + k, cy + k, cx, cy + r);
                pb.quad_to(cx - k, cy + k, cx - r, cy);
                pb.quad_to(cx - k, cy - k, cx, cy - r);
                pb.close();
            };
            star(&mut pb, 10.0, 13.0, 8.0);
            star(&mut pb, 19.0, 5.0, 3.0);
        }
        Icon::Exit => {
            line(&mut pb, &[(12.0, 2.5), (12.0, 11.5)]);
            arc(&mut pb, 12.0, 13.0, 8.5, -52.0, 232.0);
        }
        Icon::Repeat => {
            // A circle that runs round into an arrow head (like Lucide's "rotate-cw").
            arc(&mut pb, 12.0, 12.0, 8.5, 0.0, 315.0);
            pb.line_to(20.5, 8.0);
            line(&mut pb, &[(20.5, 3.5), (20.5, 8.0), (16.0, 8.0)]);
        }
        Icon::Keyboard => {
            rrect(&mut pb, 2.5, 6.0, 21.5, 18.0, 2.5);
            for (x, y) in [(6.5, 10.0), (10.0, 10.0), (13.5, 10.0), (17.0, 10.0)] {
                line(&mut pb, &[(x, y), (x + 0.5, y)]);
            }
            line(&mut pb, &[(8.0, 14.0), (16.0, 14.0)]);
        }
        Icon::Info => {
            arc(&mut pb, 12.0, 12.0, 9.0, 0.0, 360.0);
            line(&mut pb, &[(12.0, 11.0), (12.0, 16.5)]);
            line(&mut pb, &[(12.0, 7.5), (12.0, 7.6)]);
        }
        Icon::History => {
            // A clock whose rim runs back into an arrow (like Lucide's "history").
            arc(&mut pb, 12.0, 12.0, 8.5, 180.0, -132.0);
            pb.line_to(3.5, 8.5);
            line(&mut pb, &[(3.5, 3.5), (3.5, 8.5), (8.5, 8.5)]);
            line(&mut pb, &[(12.0, 7.5), (12.0, 12.0), (15.5, 14.0)]);
        }
    }
    pb.finish()
}

/// The icon at `size` pixels square in `color` (premultiplied RGBA).
pub fn render(icon: Icon, size: u32, color: Color32) -> Option<Pixmap> {
    let size = size.max(8);
    let mut pm = Pixmap::new(size, size)?;
    let mode = match icon {
        Icon::Region => Some(Mode::Region),
        Icon::Fullscreen => Some(Mode::Screen),
        Icon::AllScreens => Some(Mode::AllScreens),
        Icon::Scrolling => Some(Mode::Scroll),
        Icon::Text => Some(Mode::Text),
        Icon::Record => Some(Mode::Record),
        _ => None,
    };
    if let Some(mode) = mode {
        // The same line width as the other icons: 1.9 of 24 is 1.425 of 18.
        capture_bar::mode_icon(&mut pm, mode, 0.0, 0.0, size as f32, color, 1.9 * 18.0 / 24.0);
    } else if let Some(p) = path(icon) {
        let s = size as f32 / 24.0;
        let mut paint = Paint::default();
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        paint.set_color_rgba8(r, g, b, a);
        paint.anti_alias = true;
        let stroke = Stroke { width: 1.9, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&p, &paint, &stroke, Transform::from_scale(s, s), None);
    }
    Some(pm)
}
