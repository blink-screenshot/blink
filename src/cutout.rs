//! Cut out: removes a horizontal or vertical strip from the screenshot and joins the parts on
//! either side of it, seamlessly. The editor's *Cut out* tool uses it; annotations and the crop
//! follow the image (what lies in the strip goes, what lies after it moves up or left).

use crate::annot::{Annotation, Kind};
use eframe::egui::{pos2, Pos2, Rect};
use tiny_skia::Pixmap;

/// Which way the strip runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// A horizontal strip (rows `from..to`): the image gets shorter.
    Rows,
    /// A vertical strip (columns `from..to`): the image gets narrower.
    Cols,
}

/// A strip to remove, in image pixels: `from` included, `to` not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub axis: Axis,
    pub from: u32,
    pub to: u32,
}

impl Cut {
    pub fn len(&self) -> u32 {
        self.to - self.from
    }

    /// The strip a drag from `start` to `cur` (image coordinates) removes, within `bounds`
    /// (the visible part of an image of `w` x `h`): dragging mostly up or down takes rows,
    /// mostly sideways columns. `None` for a strip of less than a pixel, or one that would
    /// leave nothing.
    pub fn from_drag(start: Pos2, cur: Pos2, bounds: Rect, w: u32, h: u32) -> Option<Cut> {
        let rows = (cur.y - start.y).abs() >= (cur.x - start.x).abs();
        let (a, b, lo, hi, size) = if rows {
            (start.y, cur.y, bounds.min.y, bounds.max.y, h)
        } else {
            (start.x, cur.x, bounds.min.x, bounds.max.x, w)
        };
        let lo = lo.max(0.0);
        let hi = hi.min(size as f32);
        let from = a.min(b).clamp(lo, hi).round() as u32;
        let to = a.max(b).clamp(lo, hi).round() as u32;
        (to > from && to - from < size).then_some(Cut { axis: if rows { Axis::Rows } else { Axis::Cols }, from, to })
    }

    /// The strip as a rectangle across the whole of an image of `w` x `h`.
    pub fn rect(&self, w: u32, h: u32) -> Rect {
        match self.axis {
            Axis::Rows => Rect::from_min_max(pos2(0.0, self.from as f32), pos2(w as f32, self.to as f32)),
            Axis::Cols => Rect::from_min_max(pos2(self.from as f32, 0.0), pos2(self.to as f32, h as f32)),
        }
    }

    /// Where a coordinate along the cut's axis ends up: unchanged before the strip, moved back
    /// by its length after it, and on the seam inside it.
    fn shift(&self, v: f32) -> f32 {
        let (from, to) = (self.from as f32, self.to as f32);
        if v <= from {
            v
        } else if v >= to {
            v - self.len() as f32
        } else {
            from
        }
    }

    pub fn shift_pos(&self, p: Pos2) -> Pos2 {
        match self.axis {
            Axis::Rows => pos2(p.x, self.shift(p.y)),
            Axis::Cols => pos2(self.shift(p.x), p.y),
        }
    }

    /// Whether the span `lo..=hi` along the axis lies inside the strip.
    fn holds(&self, lo: f32, hi: f32) -> bool {
        lo >= self.from as f32 && hi <= self.to as f32
    }
}

/// The image without the strip. `None` when the strip is not inside the image.
pub fn cut_pixmap(pm: &Pixmap, cut: Cut) -> Option<Pixmap> {
    let (w, h) = (pm.width(), pm.height());
    let size = if cut.axis == Axis::Rows { h } else { w };
    if cut.to > size || cut.from >= cut.to || cut.len() >= size {
        return None;
    }
    let (nw, nh) = match cut.axis {
        Axis::Rows => (w, h - cut.len()),
        Axis::Cols => (w - cut.len(), h),
    };
    let mut out = Pixmap::new(nw, nh)?;
    let src = pm.data();
    let dst = out.data_mut();
    let row = w as usize * 4;
    match cut.axis {
        Axis::Rows => {
            // Everything above the strip, then everything below it: two copies.
            let (a, b) = (cut.from as usize * row, cut.to as usize * row);
            dst[..a].copy_from_slice(&src[..a]);
            dst[a..].copy_from_slice(&src[b..]);
        }
        Axis::Cols => {
            let nrow = nw as usize * 4;
            let (a, b) = (cut.from as usize * 4, cut.to as usize * 4);
            for (d, s) in dst.chunks_exact_mut(nrow).zip(src.chunks_exact(row)) {
                d[..a].copy_from_slice(&s[..a]);
                d[a..].copy_from_slice(&s[b..]);
            }
        }
    }
    Some(out)
}

/// All points of an annotation that move with the image.
fn points(a: &Annotation) -> Vec<Pos2> {
    let mut pts = vec![a.a, a.b];
    match &a.kind {
        Kind::Freehand(p) => pts.extend(p.iter().copied()),
        Kind::Callout { tail, .. } => pts.push(*tail),
        _ => {}
    }
    pts
}

/// Annotations after the cut: the ones that lie wholly in the strip are gone, the others move
/// with the image (one that runs across the strip gets shorter). Returns whether any went.
pub fn cut_annotations(anns: &mut Vec<Annotation>, cut: Cut) -> bool {
    let before = anns.len();
    anns.retain(|a| {
        let along = points(a).into_iter().map(|p| if cut.axis == Axis::Rows { p.y } else { p.x });
        let (lo, hi) = along.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        !cut.holds(lo, hi)
    });
    for a in anns.iter_mut() {
        a.a = cut.shift_pos(a.a);
        a.b = cut.shift_pos(a.b);
        match &mut a.kind {
            Kind::Freehand(p) => p.iter_mut().for_each(|q| *q = cut.shift_pos(*q)),
            Kind::Callout { tail, .. } => *tail = cut.shift_pos(*tail),
            _ => {}
        }
    }
    anns.len() != before
}

/// The crop after the cut: it follows the image, and is gone when nothing of it is left.
pub fn cut_crop(crop: Option<Rect>, cut: Cut) -> Option<Rect> {
    let r = crop?;
    let r = Rect::from_min_max(cut.shift_pos(r.min), cut.shift_pos(r.max));
    (r.width() >= 1.0 && r.height() >= 1.0).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annot::Style;

    /// A w x h image whose pixel (x, y) holds x in red and y in green.
    fn image(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, p) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            p.copy_from_slice(&[x as u8, y as u8, 0, 255]);
        }
        pm
    }

    fn at(pm: &Pixmap, x: u32, y: u32) -> (u8, u8) {
        let i = ((y * pm.width() + x) * 4) as usize;
        (pm.data()[i], pm.data()[i + 1])
    }

    #[test]
    fn rows_and_columns_are_removed_and_the_rest_joined() {
        let pm = image(10, 20);
        let out = cut_pixmap(&pm, Cut { axis: Axis::Rows, from: 5, to: 12 }).unwrap();
        assert_eq!((out.width(), out.height()), (10, 13));
        assert_eq!(at(&out, 3, 4), (3, 4));
        assert_eq!(at(&out, 3, 5), (3, 12), "the row after the strip joins on");
        assert_eq!(at(&out, 9, 12), (9, 19));

        let out = cut_pixmap(&pm, Cut { axis: Axis::Cols, from: 0, to: 4 }).unwrap();
        assert_eq!((out.width(), out.height()), (6, 20));
        assert_eq!(at(&out, 0, 7), (4, 7));
        assert_eq!(at(&out, 5, 19), (9, 19));

        // Nothing would be left, or the strip is outside the image.
        assert!(cut_pixmap(&pm, Cut { axis: Axis::Cols, from: 0, to: 10 }).is_none());
        assert!(cut_pixmap(&pm, Cut { axis: Axis::Rows, from: 15, to: 21 }).is_none());
    }

    #[test]
    fn the_drag_picks_the_direction() {
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let down = Cut::from_drag(pos2(40.0, 10.2), pos2(45.0, 30.0), all, 100, 80);
        assert_eq!(down, Some(Cut { axis: Axis::Rows, from: 10, to: 30 }));
        let left = Cut::from_drag(pos2(60.0, 10.0), pos2(20.0, 15.0), all, 100, 80);
        assert_eq!(left, Some(Cut { axis: Axis::Cols, from: 20, to: 60 }));
        // Kept inside the visible part (the crop), and never the whole image.
        let crop = Rect::from_min_max(pos2(0.0, 20.0), pos2(100.0, 50.0));
        assert_eq!(
            Cut::from_drag(pos2(5.0, 0.0), pos2(5.0, 40.0), crop, 100, 80),
            Some(Cut { axis: Axis::Rows, from: 20, to: 40 })
        );
        assert_eq!(Cut::from_drag(pos2(5.0, -10.0), pos2(5.0, 90.0), all, 100, 80), None);
        assert_eq!(Cut::from_drag(pos2(5.0, 5.0), pos2(5.2, 5.1), all, 100, 80), None);
    }

    fn ann(kind: Kind, a: Pos2, b: Pos2) -> Annotation {
        Annotation { id: 0, kind, a, b, style: Style::default() }
    }

    #[test]
    fn annotations_follow_the_image() {
        let cut = Cut { axis: Axis::Rows, from: 100, to: 200 };
        let mut anns = vec![
            ann(Kind::Rect, pos2(10.0, 10.0), pos2(50.0, 50.0)),   // above: stays
            ann(Kind::Rect, pos2(10.0, 120.0), pos2(50.0, 180.0)), // in the strip: gone
            ann(Kind::Arrow, pos2(0.0, 250.0), pos2(30.0, 300.0)), // below: moves up
            ann(Kind::Rect, pos2(10.0, 50.0), pos2(50.0, 260.0)),  // across: shorter
            ann(Kind::Callout { text: "x".into(), tail: pos2(5.0, 150.0) }, pos2(0.0, 20.0), pos2(40.0, 40.0)),
            ann(Kind::Freehand(vec![pos2(1.0, 210.0), pos2(2.0, 90.0)]), pos2(1.0, 90.0), pos2(2.0, 210.0)),
        ];
        assert!(cut_annotations(&mut anns, cut));
        assert_eq!(anns.len(), 5);
        assert_eq!((anns[0].a, anns[0].b), (pos2(10.0, 10.0), pos2(50.0, 50.0)));
        assert_eq!((anns[1].a, anns[1].b), (pos2(0.0, 150.0), pos2(30.0, 200.0)));
        assert_eq!((anns[2].a, anns[2].b), (pos2(10.0, 50.0), pos2(50.0, 160.0)));
        assert!(matches!(anns[3].kind, Kind::Callout { tail, .. } if tail == pos2(5.0, 100.0)));
        assert!(matches!(&anns[4].kind, Kind::Freehand(p) if p == &[pos2(1.0, 110.0), pos2(2.0, 90.0)]));
    }

    #[test]
    fn the_crop_follows_the_image() {
        let cut = Cut { axis: Axis::Cols, from: 10, to: 30 };
        let crop = Rect::from_min_max(pos2(5.0, 0.0), pos2(50.0, 40.0));
        assert_eq!(cut_crop(Some(crop), cut), Some(Rect::from_min_max(pos2(5.0, 0.0), pos2(30.0, 40.0))));
        let inside = Rect::from_min_max(pos2(12.0, 0.0), pos2(28.0, 40.0));
        assert_eq!(cut_crop(Some(inside), cut), None);
        assert_eq!(cut_crop(None, cut), None);
    }
}
