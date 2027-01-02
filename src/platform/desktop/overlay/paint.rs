//! Draws the capture overlay in software, one screen at a time, into 0RGB pixels: the format
//! the window system takes without another conversion.

use super::super::desk::{IRect, Screen};
use super::state::State;
use crate::capture_bar::{self, Hit};
use crate::i18n::{t, tf};
use crate::theme::{self, DARK};
use eframe::egui::Color32;
use std::cell::RefCell;
use tiny_skia::{FillRule, Paint, Pattern, Pixmap, Rect, SpreadMode, Transform};

/// A picture being drawn. `origin` is the desk pixel at its top left.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: i32,
    pub h: i32,
    pub origin: (i32, i32),
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

fn color(c: Color32) -> u32 {
    rgb(c.r(), c.g(), c.b())
}

impl Canvas<'_> {
    fn local(&self, r: IRect) -> IRect {
        let whole = IRect::new(0, 0, self.w, self.h);
        let r = IRect { x: r.x - self.origin.0, y: r.y - self.origin.1, ..r }.intersect(&whole);
        if r.is_empty() {
            return IRect::default();
        }
        r
    }

    fn rows(&mut self, r: IRect) -> impl Iterator<Item = (usize, &mut [u32])> {
        let r = self.local(r);
        let w = self.w as usize;
        let (x, n) = (r.x as usize, r.w.max(0) as usize);
        self.px
            .chunks_exact_mut(w)
            .enumerate()
            .skip(r.y as usize)
            .take(r.h.max(0) as usize)
            .map(move |(y, row)| (y * w + x, &mut row[x..x + n]))
    }

    pub fn fill(&mut self, r: IRect, c: u32) {
        for (_, row) in self.rows(r) {
            row.fill(c);
        }
    }

    /// Copies `r` from a picture of the same size as this one.
    fn copy(&mut self, r: IRect, from: &[u32]) {
        for (at, row) in self.rows(r) {
            row.copy_from_slice(&from[at..at + row.len()]);
        }
    }

    /// Draws a pixmap with its top left at `(x, y)` (desk pixels).
    fn blend(&mut self, pix: &Pixmap, x: i32, y: i32) {
        let full = IRect::new(x, y, pix.width() as i32, pix.height() as i32);
        let clip = self.local(full);
        let (cw, pw) = (self.w as usize, pix.width() as usize);
        let (dx, dy) = ((x - self.origin.0) as isize, (y - self.origin.1) as isize);
        for row in 0..clip.h.max(0) as usize {
            let dst0 = (clip.y as usize + row) * cw + clip.x as usize;
            let src0 = (clip.y as isize - dy) as usize + row;
            let src0 = src0 * pw + (clip.x as isize - dx) as usize;
            let dst = &mut self.px[dst0..dst0 + clip.w as usize];
            for (d, s) in dst.iter_mut().zip(&pix.pixels()[src0..]) {
                match s.alpha() {
                    0 => {}
                    255 => *d = rgb(s.red(), s.green(), s.blue()),
                    a => {
                        let k = 255 - a as u32;
                        let over = |src: u8, dst: u32| src as u32 + ((dst & 0xFF) * k + 127) / 255;
                        let (r, g, b) = (over(s.red(), *d >> 16), over(s.green(), *d >> 8), over(s.blue(), *d));
                        *d = r.min(255) << 16 | g.min(255) << 8 | b.min(255);
                    }
                }
            }
        }
    }
}

/// The frozen picture of a screen, as it is and dimmed.
pub struct Pane {
    pub rect: IRect,
    bright: Vec<u32>,
    dim: Vec<u32>,
}

fn dim(c: u8) -> u8 {
    (c as u32 * 45 / 100 + 6) as u8
}

impl Pane {
    pub fn new(s: &Screen) -> Self {
        let px = s.img.as_raw();
        let n = px.len() / 4;
        let (mut bright, mut dimmed) = (vec![0u32; n], vec![0u32; n]);
        // A 5K screen is 15 million pixels: on every core.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let part = n.div_ceil(cores).max(1);
        std::thread::scope(|sc| {
            for ((src, b), d) in px.chunks(part * 4).zip(bright.chunks_mut(part)).zip(dimmed.chunks_mut(part)) {
                sc.spawn(move || {
                    for ((p, b), d) in src.chunks_exact(4).zip(b).zip(d) {
                        *b = rgb(p[0], p[1], p[2]);
                        *d = rgb(dim(p[0]), dim(p[1]), dim(p[2]));
                    }
                });
            }
        });
        Self { rect: s.place.rect, bright, dim: dimmed }
    }

    /// Draws this screen with everything on it.
    pub fn draw(&self, s: &State, px: &mut [u32]) {
        px.copy_from_slice(&self.dim);
        let mut c = Canvas { px, w: self.rect.w, h: self.rect.h, origin: (self.rect.x, self.rect.y) };
        for r in s.lit() {
            c.copy(r, &self.bright);
        }
        let sc = s.scale;
        if let Some(sel) = s.selection() {
            self.selection(s, &mut c, sel, sc);
        }
        let (bx, by) = s.bar_origin();
        bar(s, |pix| c.blend(pix, bx - s.bar.margin, by - s.bar.margin));
        if s.magnifier {
            loupe(s, &mut c, sc);
        }
    }

    fn selection(&self, s: &State, c: &mut Canvas, sel: IRect, sc: f32) {
        let fonts = capture_bar::fonts();
        let accent = s.mode.color();
        let ink = color(accent);
        // A thin outline just outside the selection, and the logo's four corners. At the edge
        // of the screen both move inside it, so they stay visible.
        let bw = sc.round().max(1.0) as i32;
        let mark = (3.0 * sc).round().max(3.0) as i32;
        let screens = s.screens_under(sel);
        let line = sel.grow(bw).intersect(&screens);
        let marks = sel.grow(mark).intersect(&screens);
        c.copy(sel, &self.bright);
        frame(c, line, bw, ink);
        let arm = ((sel.w.min(sel.h) / 3).clamp((8.0 * sc) as i32, (30.0 * sc) as i32) + mark).max(mark * 2);
        for (x, y) in [(marks.x, marks.y), (marks.right() - arm, marks.y)] {
            c.fill(IRect::new(x, y, arm, mark), ink);
            c.fill(IRect::new(x, marks.bottom() - mark, arm, mark), ink);
        }
        for (x, y) in [(marks.x, marks.y), (marks.x, marks.bottom() - arm)] {
            c.fill(IRect::new(x, y, mark, arm), ink);
            c.fill(IRect::new(marks.right() - mark, y, mark, arm), ink);
        }
        // A kept selection: a handle in the middle of every edge.
        if s.pinned.is_some() && !s.dragging {
            let len = (16.0 * sc) as i32;
            if sel.w > 3 * len {
                let x = sel.x + sel.w / 2 - len / 2;
                c.fill(IRect::new(x, marks.y, len, mark), ink);
                c.fill(IRect::new(x, marks.bottom() - mark, len, mark), ink);
            }
            if sel.h > 3 * len {
                let y = sel.y + sel.h / 2 - len / 2;
                c.fill(IRect::new(marks.x, y, mark, len), ink);
                c.fill(IRect::new(marks.right() - mark, y, mark, len), ink);
            }
        }
        // The labels stay on the screen the selection starts on.
        let scr = s.desk.screens[s.desk.screen_at(sel.x, sel.y)].place.rect;
        let gap = mark + (6.0 * sc) as i32;
        if let Some(hint) = s.hint() {
            if let Some(l) = capture_bar::label(hint, DARK.panel, Some(DARK.border), DARK.text, sc, fonts) {
                let (lw, lh) = (l.width() as i32, l.height() as i32);
                let below = sel.bottom() + gap;
                let y = if below + lh > scr.bottom() { sel.bottom() - lh - gap } else { below };
                let x = (sel.x + sel.w / 2 - lw / 2).min(scr.right() - lw).max(scr.x);
                c.blend(&l, x, y);
            }
        }
        if let Some(l) = capture_bar::label(&s.title(sel), accent, None, theme::INK, sc, fonts) {
            let (lw, lh) = (l.width() as i32, l.height() as i32);
            let above = sel.y - lh - gap;
            let y = if above < scr.y { sel.y + gap } else { above };
            c.blend(&l, sel.x.min(scr.right() - lw).max(scr.x), y);
        }
    }
}

/// An outline `width` pixels wide on the inside of `r`.
fn frame(c: &mut Canvas, r: IRect, width: i32, ink: u32) {
    c.fill(IRect { h: width, ..r }, ink);
    c.fill(IRect { y: r.bottom() - width, h: width, ..r }, ink);
    c.fill(IRect { w: width, ..r }, ink);
    c.fill(IRect { x: r.right() - width, w: width, ..r }, ink);
}

/// What the picture of the mode bar depends on.
type BarKey = (crate::capture_bar::Mode, Option<Hit>, u32, bool);

/// The mode bar, drawn again only when something on it changed.
fn bar(s: &State, draw: impl FnOnce(&Pixmap)) {
    thread_local! {
        static BAR: RefCell<Option<(BarKey, Pixmap)>> = const { RefCell::new(None) };
    }
    let key = (s.mode, s.bar_hover, s.scale.to_bits(), s.bar.compact);
    BAR.with(|b| {
        let mut b = b.borrow_mut();
        if b.as_ref().is_none_or(|(k, _)| *k != key) {
            *b = s.bar.render(s.bar_hover, capture_bar::fonts()).map(|p| (key, p));
        }
        if let Some((_, p)) = b.as_ref() {
            draw(p);
        }
    });
}

/// The magnifier: the pixels around the mouse, its position and the colour under it.
fn loupe(s: &State, c: &mut Canvas, sc: f32) {
    const CELLS: i32 = 15;
    let mon = s.screen();
    let zoom = (8.0 * sc).round() as i32;
    let size = CELLS * zoom;
    let off = (24.0 * sc) as i32;
    let under = (30.0 * sc) as i32;
    let (cx, cy) = s.cur;
    let x = if cx + off + size > mon.right() { cx - off - size } else { cx + off };
    let y = if cy + off + size + under > mon.bottom() { cy - off - size - under } else { cy + off };
    let side = (size + 4) as u32;
    let (Some(mut cells), Some(mut pix)) = (Pixmap::new(CELLS as u32, CELLS as u32), Pixmap::new(side, side)) else {
        return;
    };
    for (i, p) in cells.pixels_mut().iter_mut().enumerate() {
        let (dx, dy) = (i as i32 % CELLS - CELLS / 2, i as i32 / CELLS - CELLS / 2);
        let [r, g, b] = s.desk.pixel(cx + dx, cy + dy).unwrap_or_default();
        *p = tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
    }
    let rad = (theme::radius(120.0) as f32 * sc).round();
    let area = capture_bar::Area { x: 1.0, y: 1.0, w: side as f32 - 2.0, h: side as f32 - 2.0 };
    if let Some(path) = capture_bar::rrect(area, [rad; 4]) {
        let z = zoom as f32;
        let shader = Pattern::new(
            cells.as_ref(),
            SpreadMode::Pad,
            tiny_skia::FilterQuality::Nearest,
            1.0,
            Transform::from_row(z, 0.0, 0.0, z, 2.0, 2.0),
        );
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    // The pixel under the mouse.
    let mid = (2 + CELLS / 2 * zoom) as f32;
    let paint = capture_bar::paint(theme::ACCENT, 1.0);
    for (x, y, w, h) in [
        (mid, mid, zoom as f32, 1.0),
        (mid, mid + zoom as f32 - 1.0, zoom as f32, 1.0),
        (mid, mid, 1.0, zoom as f32),
        (mid + zoom as f32 - 1.0, mid, 1.0, zoom as f32),
    ] {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            pix.fill_rect(r, &paint, Transform::identity(), None);
        }
    }
    c.blend(&pix, x - 2, y - 2);
    if let Some(rim) = capture_bar::rim(side as i32, side as i32, rad, theme::ACCENT, (2.5 * sc).max(2.0)) {
        c.blend(&rim, x - 2, y - 2);
    }
    let text = match s.pixel_hex() {
        Some(h) if s.copied_color.as_ref() == Some(&h) => tf("{0} copied", &[&h]),
        Some(h) => format!("{cx}, {cy}  \u{b7}  {h}  ({})", t("Press C to copy HEX")),
        None => format!("{cx}, {cy}"),
    };
    let fonts = capture_bar::fonts();
    if let Some(l) = capture_bar::label(&text, DARK.panel, Some(DARK.border), DARK.muted, sc, fonts) {
        let lx = x.min(mon.right() - l.width() as i32).max(mon.x);
        c.blend(&l, lx, y + size + (6.0 * sc) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::tests::{desk, state};
    use super::super::state::{Key, Mods, Options, State};
    use super::*;
    use crate::capture_bar::Mode;

    fn draw(s: &State, screen: usize) -> (Vec<u32>, IRect) {
        let pane = Pane::new(&s.desk.screens[screen]);
        let mut px = vec![0; (pane.rect.w * pane.rect.h) as usize];
        pane.draw(s, &mut px);
        (px, pane.rect)
    }

    #[test]
    fn the_selection_is_bright_and_the_rest_dim() {
        let mut s = state(Mode::Region, false);
        s.magnifier = false;
        s.mouse_moved(500, 500); // the window at 200,300 600x400
        let (px, r) = draw(&s, 0);
        let at = |x: i32, y: i32| px[(y * r.w + x) as usize];
        let [pr, pg, pb] = s.desk.pixel(500, 500).unwrap();
        assert_eq!(at(500, 500), rgb(pr, pg, pb));
        let [pr, pg, pb] = s.desk.pixel(1500, 700).unwrap();
        assert_eq!(at(1500, 700), rgb(dim(pr), dim(pg), dim(pb)));
        // The outline is just outside the window, so it is not in the way.
        assert_eq!(at(500, 299), color(theme::ACCENT));
        assert_ne!(at(500, 300), color(theme::ACCENT));
    }

    #[test]
    fn drawing_off_the_edges_is_safe() {
        // In every corner, in every mode, on both screens (also at two scales).
        for scale in [1.0, 2.0] {
            let d = desk(scale);
            let b = d.bounds();
            for mode in Mode::ALL {
                for at in [(0, 0), (b.right() - 1, 0), (0, b.bottom() - 1), (b.right() - 1, b.bottom() - 1)] {
                    let opts = Options { magnifier: true, adjust: true, last: None };
                    let mut s = State::new(d.clone(), Vec::new(), mode, &opts, at);
                    s.mouse_down();
                    s.mouse_moved(b.right() / 2, b.bottom() / 2);
                    draw(&s, 0);
                    s.mouse_up();
                    draw(&s, 1);
                }
            }
        }
    }

    /// `BLINK_OVERLAY_PREVIEW=<dir> cargo test overlay -- --nocapture` writes PNGs of the
    /// overlay, to look at the design without a desktop.
    #[test]
    fn preview() {
        let Some(dir) = std::env::var_os("BLINK_OVERLAY_PREVIEW") else { return };
        let save = |s: &State, name: &str, screen: usize| {
            let (px, r) = draw(s, screen);
            let img = image::RgbImage::from_fn(r.w as u32, r.h as u32, |x, y| {
                let p = px[(y * r.w as u32 + x) as usize];
                image::Rgb([(p >> 16) as u8, (p >> 8) as u8, p as u8])
            });
            img.save(std::path::Path::new(&dir).join(format!("overlay-{name}.png"))).unwrap();
        };
        let mut s = state(Mode::Region, false);
        s.mouse_moved(500, 500);
        save(&s, "window", 0);
        s.set_mods(Mods { shift: true, cmd: false });
        s.mouse_moved(400, 250);
        s.mouse_down();
        s.mouse_moved(1000, 650);
        s.mouse_up();
        save(&s, "kept", 0);
        s.key(Key::Char('s'), false);
        save(&s, "scroll", 0);
        let opts = Options { magnifier: true, adjust: false, last: None };
        let s = State::new(desk(2.0), Vec::new(), Mode::Region, &opts, (3300, 300));
        save(&s, "second-2x", 1);
    }
}
