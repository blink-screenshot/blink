//! The frozen screens a capture works on, and the rectangles in them.
//!
//! Everything is in *desk pixels*: whole physical pixels in one plane that holds every screen.
//! On X11 that plane is the root window. macOS and Wayland place screens in scaled points, so
//! there each screen is put at its position times the largest scale: screens never overlap,
//! every screen keeps its own pixels (1:1), and a plane with gaps is no problem.

use image::RgbaImage;

/// A rectangle in desk pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn from_ltrb(l: i32, t: i32, r: i32, b: i32) -> Self {
        let (l, r) = (l.min(r), l.max(r));
        let (t, b) = (t.min(b), t.max(b));
        Self { x: l, y: t, w: r - l, h: b - t }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        let (l, t) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        IRect { x: l, y: t, w: (r - l).max(0), h: (b - t).max(0) }
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect::from_ltrb(self.x.min(o.x), self.y.min(o.y), self.right().max(o.right()), self.bottom().max(o.bottom()))
    }
    /// Grown by `d` pixels on every side (shrunk for a negative `d`).
    pub fn grow(&self, d: i32) -> IRect {
        IRect { x: self.x - d, y: self.y - d, w: (self.w + 2 * d).max(0), h: (self.h + 2 * d).max(0) }
    }
}

/// Where a screen is, without its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// In desk pixels.
    pub rect: IRect,
    /// The part without panels, in desk pixels.
    pub work: IRect,
    /// Position and size in the units the system places windows in (x, y, w, h).
    pub logical: [f64; 4],
    /// How much bigger the interface is drawn on it (1.0 = 96 dpi).
    pub scale: f32,
    /// What the window system calls it.
    pub id: u32,
}

impl Place {
    /// Desk pixels per logical unit.
    pub fn density(&self) -> f64 {
        if self.logical[2] > 0.0 {
            self.rect.w as f64 / self.logical[2]
        } else {
            1.0
        }
    }
    pub fn to_desk(&self, x: f64, y: f64) -> (i32, i32) {
        let d = self.density();
        (
            self.rect.x + ((x - self.logical[0]) * d).round() as i32,
            self.rect.y + ((y - self.logical[1]) * d).round() as i32,
        )
    }
    pub fn to_logical(&self, x: i32, y: i32) -> (f64, f64) {
        let d = self.density();
        (self.logical[0] + (x - self.rect.x) as f64 / d, self.logical[1] + (y - self.rect.y) as f64 / d)
    }
    fn holds(&self, x: f64, y: f64) -> bool {
        let [lx, ly, lw, lh] = self.logical;
        x >= lx && y >= ly && x < lx + lw && y < ly + lh
    }
}

/// Puts screens given in scaled points (position, size, pixels) in desk pixels.
pub fn place_scaled(screens: &[([f64; 4], (u32, u32), f32, u32)]) -> Vec<Place> {
    let density = |s: &([f64; 4], (u32, u32), f32, u32)| s.1 .0 as f64 / s.0[2].max(1.0);
    let most = screens.iter().map(density).fold(1.0, f64::max);
    screens
        .iter()
        .map(|s| {
            let rect = IRect {
                x: (s.0[0] * most).round() as i32,
                y: (s.0[1] * most).round() as i32,
                w: s.1 .0 as i32,
                h: s.1 .1 as i32,
            };
            Place { rect, work: rect, logical: s.0, scale: s.2, id: s.3 }
        })
        .collect()
}

/// The screen at a logical position, or the nearest one.
pub fn place_at_logical(places: &[Place], x: f64, y: f64) -> Option<&Place> {
    places.iter().find(|p| p.holds(x, y)).or_else(|| {
        let d2 = |p: &Place| {
            let [lx, ly, lw, lh] = p.logical;
            let dx = (lx - x).max(x - (lx + lw)).max(0.0);
            let dy = (ly - y).max(y - (ly + lh)).max(0.0);
            dx * dx + dy * dy
        };
        places.iter().min_by(|a, b| d2(a).total_cmp(&d2(b)))
    })
}

/// A window rectangle in logical units, in desk pixels (by the screen its center is on).
pub fn rect_to_desk(places: &[Place], x: f64, y: f64, w: f64, h: f64) -> Option<IRect> {
    let p = place_at_logical(places, x + w / 2.0, y + h / 2.0)?;
    let (l, t) = p.to_desk(x, y);
    let (r, b) = p.to_desk(x + w, y + h);
    Some(IRect::from_ltrb(l, t, r, b))
}

/// One screen with its picture. `img` has exactly the size of `place.rect`.
pub struct Screen {
    pub place: Place,
    pub img: RgbaImage,
}

/// Every screen as it was at the moment of the capture.
pub struct Desk {
    pub screens: Vec<Screen>,
    /// The screens form one plane of pixels (X11, or every screen at the same scale), so a
    /// selection may run from one to the next.
    pub seamless: bool,
}

impl Desk {
    pub fn new(screens: Vec<Screen>) -> Option<Self> {
        let d = screens.first()?.place.density();
        let seamless = screens.iter().all(|s| (s.place.density() - d).abs() < 1e-3);
        Some(Self { screens, seamless })
    }

    pub fn bounds(&self) -> IRect {
        self.screens.iter().fold(IRect::default(), |a, s| a.union(&s.place.rect))
    }

    /// The index of the screen at `(x, y)`, or of the nearest one.
    pub fn screen_at(&self, x: i32, y: i32) -> usize {
        let d2 = |r: &IRect| {
            let dx = (r.x - x).max(x - (r.right() - 1)).max(0) as i64;
            let dy = (r.y - y).max(y - (r.bottom() - 1)).max(0) as i64;
            dx * dx + dy * dy
        };
        (0..self.screens.len()).min_by_key(|&i| d2(&self.screens[i].place.rect)).unwrap_or(0)
    }

    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        let s = self.screens.iter().find(|s| s.place.rect.contains(x, y))?;
        let p = s.img.get_pixel((x - s.place.rect.x) as u32, (y - s.place.rect.y) as u32).0;
        Some([p[0], p[1], p[2]])
    }

    /// The pixels in `rect`. Parts of it that are on no screen are black.
    pub fn crop(&self, rect: IRect) -> Option<RgbaImage> {
        let rect = rect.intersect(&self.bounds());
        if rect.is_empty() {
            return None;
        }
        if !self.seamless && rect == self.bounds() {
            return self.everything();
        }
        let mut out = RgbaImage::from_pixel(rect.w as u32, rect.h as u32, image::Rgba([0, 0, 0, 255]));
        for s in &self.screens {
            let r = s.place.rect.intersect(&rect);
            if r.is_empty() {
                continue;
            }
            let (sw, dw) = (s.img.width() as usize, rect.w as usize);
            let (sx, sy) = ((r.x - s.place.rect.x) as usize, (r.y - s.place.rect.y) as usize);
            let (dx, dy) = ((r.x - rect.x) as usize, (r.y - rect.y) as usize);
            let n = r.w as usize * 4;
            let src = s.img.as_raw();
            let dst: &mut [u8] = &mut out;
            for row in 0..r.h as usize {
                let (a, b) = (((sy + row) * sw + sx) * 4, ((dy + row) * dw + dx) * 4);
                dst[b..b + n].copy_from_slice(&src[a..a + n]);
            }
        }
        Some(out)
    }

    /// Screens at different scales in one picture: as they are placed next to each other, at
    /// the sharpest screen's scale.
    fn everything(&self) -> Option<RgbaImage> {
        let most = self.screens.iter().map(|s| s.place.density()).fold(0.0, f64::max);
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for s in &self.screens {
            let [x, y, w, h] = s.place.logical;
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + w), b.max(y + h));
        }
        let size = |v: f64| (v * most).round().max(1.0) as u32;
        let mut out = RgbaImage::from_pixel(size(r - l), size(b - t), image::Rgba([0, 0, 0, 255]));
        for s in &self.screens {
            let [x, y, w, h] = s.place.logical;
            let (w, h) = (size(w), size(h));
            let (px, py) = (((x - l) * most).round() as i64, ((y - t) * most).round() as i64);
            if (w, h) == s.img.dimensions() {
                image::imageops::replace(&mut out, &s.img, px, py);
            } else {
                let big = image::imageops::resize(&s.img, w, h, image::imageops::FilterType::CatmullRom);
                image::imageops::replace(&mut out, &big, px, py);
            }
        }
        Some(out)
    }
}

/// A window on the screen, in desk pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub rect: IRect,
    /// The program, for `{app}` in the file name.
    pub app: Option<String>,
    pub id: u64,
}

/// The program a selection shows, and whether the selection is exactly one window.
pub fn app_at(rect: IRect, windows: &[Win]) -> (Option<String>, bool) {
    if let Some(w) = windows.iter().find(|w| w.rect == rect) {
        return (w.app.clone(), true);
    }
    let (x, y) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
    (windows.iter().find(|w| w.rect.contains(x, y)).and_then(|w| w.app.clone()), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(place: Place, c: u8) -> Screen {
        let img = RgbaImage::from_pixel(place.rect.w as u32, place.rect.h as u32, image::Rgba([c, c, c, 255]));
        Screen { place, img }
    }

    #[test]
    fn mixed_scales_never_overlap_and_keep_their_pixels() {
        // A 2x laptop with a 1x screen on its left and one on its right.
        let p = place_scaled(&[
            ([0.0, 0.0, 1440.0, 900.0], (2880, 1800), 2.0, 1),
            ([-1920.0, 0.0, 1920.0, 1080.0], (1920, 1080), 1.0, 2),
            ([1440.0, -100.0, 1920.0, 1080.0], (1920, 1080), 1.0, 3),
        ]);
        for (i, a) in p.iter().enumerate() {
            for b in &p[i + 1..] {
                assert!(a.rect.intersect(&b.rect).is_empty());
            }
        }
        // A point goes to the desk and back.
        assert_eq!(p[0].to_desk(10.0, 20.0), (20, 40));
        assert_eq!(p[0].to_logical(20, 40), (10.0, 20.0));
        assert_eq!(p[2].to_desk(1440.0, -100.0), (2880, -200));
        let r = rect_to_desk(&p, 1500.0, 0.0, 200.0, 100.0).unwrap();
        assert_eq!((r.w, r.h), (200, 100), "a window on a 1x screen has 1x pixels");
    }

    #[test]
    fn crops_one_screen_and_across_two() {
        let p =
            place_scaled(&[([0.0, 0.0, 10.0, 10.0], (10, 10), 1.0, 1), ([10.0, 0.0, 10.0, 10.0], (10, 10), 1.0, 2)]);
        let d = Desk::new(vec![screen(p[0], 10), screen(p[1], 20)]).unwrap();
        assert!(d.seamless);
        let c = d.crop(IRect::new(8, 2, 4, 3)).unwrap();
        assert_eq!(c.dimensions(), (4, 3));
        assert_eq!((c.get_pixel(0, 0)[0], c.get_pixel(3, 2)[0]), (10, 20));
        assert!(d.crop(IRect::new(50, 50, 5, 5)).is_none());
        assert_eq!((d.screen_at(3, 3), d.screen_at(15, 3), d.screen_at(99, 99)), (0, 1, 1));
    }

    #[test]
    fn all_screens_at_different_scales_make_one_picture() {
        let p =
            place_scaled(&[([0.0, 0.0, 10.0, 10.0], (10, 10), 1.0, 1), ([10.0, 0.0, 10.0, 10.0], (20, 20), 2.0, 2)]);
        let d = Desk::new(vec![screen(p[0], 10), screen(p[1], 20)]).unwrap();
        assert!(!d.seamless);
        let all = d.crop(d.bounds()).unwrap();
        assert_eq!(all.dimensions(), (40, 20));
        assert_eq!((all.get_pixel(5, 5)[0], all.get_pixel(35, 15)[0]), (10, 20));
    }

    #[test]
    fn finds_the_app_of_a_selection() {
        let w = |x, id: u64, app: &str| Win { rect: IRect::new(x, 0, 100, 100), app: Some(app.into()), id };
        let list = [w(0, 1, "front"), w(50, 2, "back")];
        assert_eq!(app_at(IRect::new(50, 0, 100, 100), &list), (Some("back".into()), true));
        assert_eq!(app_at(IRect::new(60, 10, 10, 10), &list), (Some("front".into()), false));
        assert_eq!(app_at(IRect::new(600, 10, 10, 10), &list), (None, false));
    }
}
