//! What the capture overlay does with the mouse and the keys, without any window system.
//! The behaviour is that of the Windows overlay (`platform/win/overlay.rs`), on the frozen
//! screens of a [`Desk`]. Everything is in desk pixels.

use super::super::desk::{Desk, IRect, Win};
use crate::capture_bar::{self, Hit, Mode};
use crate::i18n::{t, tf};
use crate::ocr::{self, OcrError, Page};
use std::sync::Arc;

/// How the user left the overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub rect: IRect,
    pub scroll: bool,
    /// Text mode: the text that was picked (empty when there was none), or why it could not
    /// be read.
    pub text: Option<Result<ocr::Extract, OcrError>>,
    /// A click on a QR code: what it says, and whether to open it instead of copying it.
    pub qr: Option<(String, bool)>,
}

impl Outcome {
    fn area(rect: IRect) -> Self {
        Self { rect, scroll: false, text: None, qr: None }
    }
}

/// How the overlay behaves (from the settings).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub magnifier: bool,
    /// Keep a selection on the screen to adjust it before capturing.
    pub adjust: bool,
    /// The area of the last screenshot, for L.
    pub last: Option<IRect>,
}

/// What the mouse holds of a selection that is kept on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    /// Inside it: moves it (or, without moving, captures it).
    Move,
    /// An edge or corner: (x side, y side), -1 = left / top, 1 = right / bottom, 0 = neither.
    Edge(i8, i8),
}

#[derive(Clone, Copy, Debug)]
pub struct Edit {
    pub grab: Grab,
    from: (i32, i32),
    rect: IRect,
    moved: bool,
}

/// The text on the frozen screens (text mode).
pub enum TextState {
    /// Not asked for yet (another mode).
    Off,
    Reading,
    Ready(Page),
    Failed(OcrError),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Esc,
    Enter,
    Space,
    Char(char),
    Arrow(i32, i32),
}

/// The modifier keys that mean something here. `cmd` is Ctrl, or Cmd on a Mac.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
}

/// The mouse cursor to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Cross,
    Arrow,
    Hand,
    Wait,
    Grab(Grab),
}

pub struct State {
    pub desk: Arc<Desk>,
    windows: Vec<Win>,
    pub mode: Mode,
    /// The interface scale of the screen with the mouse, and the mode bar built for it.
    pub scale: f32,
    pub bar: capture_bar::Layout,
    pub bar_hover: Option<Hit>,
    bar_pos: Option<(i32, i32)>,
    bar_grab: Option<(i32, i32)>,
    pub magnifier: bool,
    press: Option<(i32, i32)>,
    pub dragging: bool,
    pub cur: (i32, i32),
    pub mods: Mods,
    hover: Option<IRect>,
    pub result: Option<Option<Outcome>>,
    pub text: TextState,
    /// Text mode was switched on: the screens must be read.
    pub want_text: bool,
    text_hover: Option<Vec<usize>>,
    /// A text pick made while the screens were still being read.
    waiting: Option<(IRect, Option<Vec<usize>>)>,
    pub qr: Vec<(IRect, String)>,
    qr_hover: Option<usize>,
    tables: Vec<ocr::Bounds>,
    table_hover: Option<usize>,
    adjust: bool,
    keeping: bool,
    pub pinned: Option<IRect>,
    pub edit: Option<Edit>,
    last: Option<IRect>,
    /// C copied the colour under the mouse: which one, while the loupe says so.
    pub copied_color: Option<String>,
    /// The colour to put on the clipboard (the window does that).
    pub copy_color: Option<String>,
}

impl State {
    pub fn new(desk: Arc<Desk>, windows: Vec<Win>, mode: Mode, opts: &Options, cur: (i32, i32)) -> Self {
        let scr = &desk.screens[desk.screen_at(cur.0, cur.1)];
        let (scale, width) = (scr.place.scale.max(1.0), scr.place.rect.w);
        let mut s = Self {
            windows,
            mode,
            scale,
            bar: build_bar(mode, scale, width),
            bar_hover: None,
            bar_pos: None,
            bar_grab: None,
            magnifier: opts.magnifier,
            press: None,
            dragging: false,
            cur,
            mods: Mods::default(),
            hover: None,
            result: None,
            text: TextState::Off,
            want_text: false,
            text_hover: None,
            waiting: None,
            qr: Vec::new(),
            qr_hover: None,
            tables: Vec::new(),
            table_hover: None,
            adjust: opts.adjust,
            keeping: false,
            pinned: None,
            edit: None,
            last: opts.last,
            copied_color: None,
            copy_color: None,
            desk,
        };
        if mode == Mode::Text {
            s.start_reading();
        }
        s.update_hover();
        s
    }

    fn start_reading(&mut self) {
        if matches!(self.text, TextState::Off) {
            self.text = TextState::Reading;
            self.want_text = true;
        }
    }

    pub fn screen(&self) -> IRect {
        self.desk.screens[self.desk.screen_at(self.cur.0, self.cur.1)].place.rect
    }

    fn screen_of(&self, x: i32, y: i32) -> IRect {
        self.desk.screens[self.desk.screen_at(x, y)].place.rect
    }

    /// The selection: dragged, kept, or what is under the mouse.
    pub fn selection(&self) -> Option<IRect> {
        if self.dragging {
            let (px, py) = self.press?;
            let (cx, cy) = self.cur;
            let r = IRect::from_ltrb(px.min(cx), py.min(cy), px.max(cx) + 1, py.max(cy) + 1);
            Some(r.intersect(&self.room(px, py)))
        } else {
            self.pinned.or(self.hover)
        }
    }

    /// Where a selection that starts at `(x, y)` may go: every screen, or only this one when
    /// the screens have different scales (one picture cannot be 1:1 for both).
    fn room(&self, x: i32, y: i32) -> IRect {
        if self.desk.seamless {
            self.desk.bounds()
        } else {
            self.screen_of(x, y)
        }
    }

    fn room_for(&self, r: IRect) -> IRect {
        self.room(r.x + r.w / 2, r.y + r.h / 2)
    }

    /// The screens under the corners of `r`: the outline of a selection stays inside them.
    pub fn screens_under(&self, r: IRect) -> IRect {
        [(r.x, r.y), (r.right() - 1, r.y), (r.x, r.bottom() - 1), (r.right() - 1, r.bottom() - 1)]
            .into_iter()
            .fold(IRect::default(), |a, (x, y)| a.union(&self.screen_of(x, y)))
    }

    fn update_hover(&mut self) {
        self.text_hover = None;
        self.qr_hover = None;
        self.table_hover = None;
        if self.pinned.is_some() {
            return;
        }
        let (x, y) = self.cur;
        let screen = self.screen();
        if matches!(self.mode, Mode::Region | Mode::Text) {
            let slack = (4.0 * self.scale) as i32;
            if let Some(i) = self.qr.iter().position(|(r, _)| r.grow(slack).contains(x, y)) {
                self.hover = Some(self.qr[i].0.grow(slack).intersect(&self.desk.bounds()));
                self.qr_hover = Some(i);
                return;
            }
        }
        match self.mode {
            Mode::Screen => {
                self.hover = Some(screen);
                return;
            }
            Mode::AllScreens => {
                self.hover = Some(self.desk.bounds());
                return;
            }
            Mode::Text => {
                if let TextState::Ready(page) = &self.text {
                    let (fx, fy) = (x as f32, y as f32);
                    let edge = 5.0 * self.scale;
                    let on_border = |b: &ocr::Bounds| {
                        b.expand(edge).contains(fx, fy)
                            && !(b.w > 2.0 * edge && b.h > 2.0 * edge && b.expand(-edge).contains(fx, fy))
                    };
                    if let Some(i) = self.tables.iter().position(on_border) {
                        self.hover = Some(outer(&self.tables[i].expand(2.0 * self.scale)).intersect(&screen));
                        self.table_hover = Some(i);
                        return;
                    }
                    if let Some(li) = page.line_at(fx, fy, 4.0 * self.scale) {
                        let lines: Vec<usize> = if self.mods.cmd { page.paragraph(li).collect() } else { vec![li] };
                        let b = lines
                            .iter()
                            .map(|&l| page.lines[l].rect())
                            .reduce(|a, b| a.union(&b))
                            .unwrap_or_default()
                            .expand(3.0 * self.scale);
                        self.hover = Some(outer(&b).intersect(&screen));
                        self.text_hover = Some(lines);
                        return;
                    }
                }
            }
            Mode::Region | Mode::Scroll | Mode::Record => {}
        }
        let window = self.windows.iter().find(|w| w.rect.contains(x, y)).map(|w| w.rect);
        self.hover = Some(match window {
            Some(r) => r.intersect(&self.room(x, y)),
            None => screen,
        });
    }

    // ---- the mode bar ----------------------------------------------------------------

    /// Top-left of the mode bar: where the user dragged it to, else centered at the top of the
    /// screen with the mouse, or at the bottom while a selection would run under it.
    pub fn bar_origin(&self) -> (i32, i32) {
        if let Some(pos) = self.bar_pos {
            return pos;
        }
        let mon = self.screen();
        let (w, h) = (self.bar.w, self.bar.h);
        let gap = (16.0 * self.scale) as i32 + self.top_inset(mon);
        let x = mon.x + (mon.w - w) / 2;
        let top = mon.y + gap;
        if self.dragging || self.pinned.is_some() {
            if let Some(sel) = self.selection() {
                let room = (8.0 * self.scale) as i32;
                let hits = |y: i32| !IRect::new(x, y, w, h).grow(room).intersect(&sel).is_empty();
                let bottom = mon.bottom() - h - (16.0 * self.scale) as i32;
                if hits(top) && !hits(bottom) {
                    return (x, bottom);
                }
            }
        }
        (x, top)
    }

    /// The camera housing of a MacBook hides the middle of the top of the screen: the bar
    /// goes under the menu bar there.
    fn top_inset(&self, mon: IRect) -> i32 {
        if !cfg!(target_os = "macos") {
            return 0;
        }
        let place = self.desk.screens.iter().map(|s| &s.place).find(|p| p.rect == mon);
        place.map_or(0, |p| (p.work.y - p.rect.y).max(0))
    }

    fn bar_at(&self, x: i32, y: i32) -> Option<Option<Hit>> {
        let (bx, by) = self.bar_origin();
        let (lx, ly) = ((x - bx) as f32, (y - by) as f32);
        self.bar.contains(lx, ly).then(|| self.bar.hit(lx, ly))
    }

    /// The bar fits the screen the mouse is on.
    fn rescale(&mut self) {
        let p = &self.desk.screens[self.desk.screen_at(self.cur.0, self.cur.1)].place;
        let (scale, width) = (p.scale.max(1.0), p.rect.w);
        if scale != self.scale && self.bar_grab.is_none() {
            self.scale = scale;
            self.bar = build_bar(self.mode, scale, width);
            self.bar_pos = None;
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.bar = capture_bar::Layout::build(mode, self.scale, capture_bar::fonts(), self.bar.compact);
            if mode == Mode::Text {
                self.start_reading();
            }
            if !adjustable(mode) {
                self.pinned = None;
                self.edit = None;
            }
        }
        self.update_hover();
    }

    fn toggle(&mut self, mode: Mode) {
        if mode.available() {
            self.set_mode(if self.mode == mode { Mode::Region } else { mode });
        }
    }

    // ---- reading -----------------------------------------------------------------------

    pub fn text_read(&mut self, result: Result<Page, OcrError>) {
        self.text = match result {
            Ok(page) => {
                self.tables = page.tables().into_iter().map(|(b, _)| b).collect();
                TextState::Ready(page)
            }
            Err(e) => TextState::Failed(e),
        };
        self.update_hover();
        if let Some((rect, lines)) = self.waiting.take() {
            self.finish_text(rect, lines);
        }
    }

    pub fn qr_read(&mut self, found: Vec<(IRect, String)>) {
        self.qr = found;
        if self.press.is_none() {
            self.update_hover();
        }
    }

    fn finish_text(&mut self, rect: IRect, lines: Option<Vec<usize>>) {
        let text = match &self.text {
            TextState::Ready(page) => Ok(picked_text(page, rect, lines.as_deref())),
            TextState::Failed(e) => Err(e.clone()),
            TextState::Off | TextState::Reading => {
                self.start_reading();
                self.waiting = Some((rect, lines));
                return;
            }
        };
        self.result = Some(Some(Outcome { text: Some(text), ..Outcome::area(rect) }));
    }

    // ---- finishing ---------------------------------------------------------------------

    /// Whether a selection just made stays on the screen to adjust, instead of being captured.
    fn keep(&self, sel: Option<IRect>) -> bool {
        let qr_click = self.qr_hover.is_some() && !self.dragging;
        adjustable(self.mode)
            && sel.is_some_and(|r| !r.is_empty())
            && !qr_click
            && (self.keeping || self.adjust != self.mods.shift)
    }

    fn finish(&mut self, rect: Option<IRect>) {
        if let Some(i) = self.qr_hover.filter(|_| !self.dragging && rect.is_some() && rect == self.hover) {
            let (r, content) = self.qr[i].clone();
            let open = self.mods.cmd && crate::qr::is_web_link(&content);
            self.result = Some(Some(Outcome { qr: Some((content, open)), ..Outcome::area(r) }));
            return;
        }
        let Some(r) = rect.filter(|r| !r.is_empty()) else {
            self.result = Some(None);
            return;
        };
        if self.mode == Mode::Text {
            let lines = if !self.dragging && Some(r) == self.hover { self.text_hover.clone() } else { None };
            return self.finish_text(r, lines);
        }
        self.result = Some(Some(Outcome { scroll: self.mode == Mode::Scroll, ..Outcome::area(r) }));
    }

    // ---- the kept selection ------------------------------------------------------------

    fn pin_hit(&self, x: i32, y: i32) -> Option<Grab> {
        let p = self.pinned?;
        let tol = ((6.0 * self.scale) as i32).max(4);
        if !p.grow(tol).contains(x, y) {
            return None;
        }
        // The nearer edge when both are within reach (a narrow selection).
        let side = |v: i32, lo: i32, hi: i32| -> i8 {
            let (dl, dh) = ((v - lo).abs(), (v - hi).abs());
            match (dl <= tol, dh <= tol) {
                (true, true) if dl < dh => -1,
                (true, true) => 1,
                (true, false) => -1,
                (false, true) => 1,
                _ => 0,
            }
        };
        // In a selection too small to hold on to its inside, the inside wins (to move it).
        let inner = p.w > 3 * tol && p.h > 3 * tol;
        let (hx, hy) = (side(x, p.x, p.right() - 1), side(y, p.y, p.bottom() - 1));
        if (hx, hy) == (0, 0) || (!inner && p.contains(x, y)) {
            Some(Grab::Move)
        } else {
            Some(Grab::Edge(hx, hy))
        }
    }

    fn edited(&self, e: &Edit, x: i32, y: i32) -> IRect {
        let (dx, dy) = (x - e.from.0, y - e.from.1);
        let r = e.rect;
        let room = self.room_for(r);
        match e.grab {
            Grab::Move => moved(r, dx, dy, room),
            Grab::Edge(hx, hy) => {
                let (mut l, mut t, mut rt, mut b) = (r.x, r.y, r.right(), r.bottom());
                match hx {
                    -1 => l += dx,
                    1 => rt += dx,
                    _ => {}
                }
                match hy {
                    -1 => t += dy,
                    1 => b += dy,
                    _ => {}
                }
                // Dragged past the other edge: the selection turns over, never vanishes.
                if l == rt {
                    rt += 1;
                }
                if t == b {
                    b += 1;
                }
                let out = IRect::from_ltrb(l, t, rt, b).intersect(&room);
                if out.is_empty() {
                    r
                } else {
                    out
                }
            }
        }
    }

    // ---- input -------------------------------------------------------------------------

    pub fn set_mods(&mut self, mods: Mods) {
        if self.mods != mods {
            self.mods = mods;
            if self.press.is_none() {
                self.update_hover();
            }
        }
    }

    pub fn mouse_moved(&mut self, x: i32, y: i32) {
        self.cur = (x, y);
        self.rescale();
        if let Some((gx, gy)) = self.bar_grab {
            let b = self.screen_of(x, y);
            let nx = (x - gx).clamp(b.x, (b.right() - self.bar.w).max(b.x));
            let ny = (y - gy).clamp(b.y, (b.bottom() - self.bar.h).max(b.y));
            self.bar_pos = Some((nx, ny));
            self.bar_hover = Some(Hit::Grip);
        } else if let Some(mut e) = self.edit {
            // Moving starts after a few pixels, so a click inside still captures.
            if e.grab != Grab::Move || (x - e.from.0).abs() > 3 || (y - e.from.1).abs() > 3 {
                e.moved = true;
            }
            if e.moved {
                self.pinned = Some(self.edited(&e, x, y));
            }
            self.edit = Some(e);
            self.bar_hover = None;
        } else if let Some((px, py)) = self.press {
            if !self.dragging && ((x - px).abs() > 3 || (y - py).abs() > 3) {
                self.dragging = true;
            }
            self.bar_hover = None;
        } else {
            self.update_hover();
            self.bar_hover = self.bar_at(x, y).flatten();
        }
    }

    pub fn mouse_down(&mut self) {
        let (x, y) = self.cur;
        // Waiting for the text of a pick: only Esc or a right-click (cancel) count now.
        if self.waiting.is_some() {
            return;
        }
        match self.bar_at(x, y) {
            // A click on the mode bar never starts a capture.
            Some(Some(Hit::Mode(m))) => self.set_mode(m),
            Some(Some(Hit::Close)) => self.result = Some(None),
            Some(Some(Hit::Grip)) => {
                let (bx, by) = self.bar_origin();
                self.bar_grab = Some((x - bx, y - by));
                self.bar_hover = Some(Hit::Grip);
            }
            Some(None) => {}
            None => {
                if let (Some(grab), Some(rect)) = (self.pin_hit(x, y), self.pinned) {
                    self.edit = Some(Edit { grab, from: (x, y), rect, moved: false });
                } else {
                    // Away from a kept selection: a new one (a drag, or the window here).
                    if self.pinned.take().is_some() {
                        self.update_hover();
                    }
                    self.press = Some((x, y));
                    self.dragging = false;
                }
            }
        }
    }

    pub fn mouse_up(&mut self) {
        if self.bar_grab.take().is_some() {
            self.bar_hover = self.bar_at(self.cur.0, self.cur.1).flatten();
        } else if let Some(e) = self.edit.take() {
            if e.grab == Grab::Move && !e.moved {
                self.finish(self.pinned);
            }
        } else if self.press.is_some() {
            let sel = self.selection();
            if self.keep(sel) {
                self.pinned = sel;
                self.keeping = true;
                self.qr_hover = None;
                self.table_hover = None;
                self.press = None;
                self.dragging = false;
            } else {
                self.finish(sel);
                if self.waiting.is_none() {
                    self.press = None;
                }
            }
        }
    }

    pub fn cancel(&mut self) {
        self.result = Some(None);
    }

    /// A key; returns how far to move the mouse pointer (the arrow keys).
    pub fn key(&mut self, key: Key, repeat: bool) -> Option<(i32, i32)> {
        if self.waiting.is_some() && key != Key::Esc {
            return None;
        }
        match key {
            Key::Esc => self.cancel(),
            Key::Enter => self.finish(self.selection()),
            Key::Char('f') => self.finish(Some(self.screen())),
            Key::Char('a') => self.finish(Some(self.desk.bounds())),
            // The area of the last screenshot, as a picture.
            Key::Char('l') if matches!(self.mode, Mode::Region | Mode::Screen | Mode::AllScreens) => {
                if let Some(r) = self.last {
                    self.pinned = None;
                    self.qr_hover = None;
                    self.finish(Some(r));
                }
            }
            Key::Char('s') => self.toggle(Mode::Scroll),
            Key::Char('t') => self.toggle(Mode::Text),
            Key::Char('w') => self.set_mode(Mode::Region),
            Key::Char('c') if self.magnifier => {
                if let Some(hex) = self.pixel_hex() {
                    self.copied_color = Some(hex.clone());
                    self.copy_color = Some(hex);
                }
            }
            Key::Space if !repeat => self.set_mode(self.mode.next()),
            Key::Arrow(dx, dy) => match self.pinned {
                Some(p) if self.edit.is_none() && self.press.is_none() => {
                    let room = self.room_for(p);
                    self.pinned = Some(if self.mods.shift {
                        IRect { w: (p.w + dx).max(1), h: (p.h + dy).max(1), ..p }.intersect(&room)
                    } else {
                        moved(p, dx, dy, room)
                    });
                }
                _ => return Some((dx, dy)),
            },
            _ => {}
        }
        None
    }

    // ---- what the labels say -----------------------------------------------------------

    pub fn cursor(&self) -> Cursor {
        if self.waiting.is_some() {
            return Cursor::Wait;
        }
        if self.bar_grab.is_some() {
            return Cursor::Grab(Grab::Move);
        }
        if let Some(e) = self.edit {
            return Cursor::Grab(e.grab);
        }
        if self.press.is_some() {
            return Cursor::Cross;
        }
        let (x, y) = self.cur;
        match self.bar_at(x, y) {
            Some(Some(Hit::Grip)) => Cursor::Grab(Grab::Move),
            Some(_) => Cursor::Arrow,
            None if self.qr_hover.is_some() || self.table_hover.is_some() => Cursor::Hand,
            None => self.pin_hit(x, y).map_or(Cursor::Cross, Cursor::Grab),
        }
    }

    /// The label at the top of the selection: its size, or the text it copies.
    pub fn title(&self, sel: IRect) -> String {
        if let Some((_, content)) = self.qr_hover.filter(|_| !self.dragging).and_then(|i| self.qr.get(i)) {
            return tf("QR code: {0}", &[&ocr::preview(content, 48)]);
        }
        if self.mode != Mode::Text {
            return format!("{} \u{d7} {}", sel.w, sel.h);
        }
        match &self.text {
            _ if self.waiting.is_some() => t("Reading text\u{2026}").to_string(),
            TextState::Off | TextState::Reading => t("Reading text\u{2026}").to_string(),
            TextState::Failed(_) => t("Text recognition is not available").to_string(),
            TextState::Ready(page) => {
                let lines = if self.dragging { None } else { self.text_hover.as_deref() };
                let picked = picked_text(page, sel, lines);
                if picked.is_empty() {
                    t("No text here").to_string()
                } else {
                    picked.table_label().unwrap_or_else(|| ocr::preview(&picked.text, 48))
                }
            }
        }
    }

    /// What a click does, under the selection, where that is not obvious.
    pub fn hint(&self) -> Option<&'static str> {
        if self.dragging {
            return None;
        }
        if let Some((_, content)) = self.qr_hover.and_then(|i| self.qr.get(i)) {
            return Some(if crate::qr::is_web_link(content) {
                t("Click to copy the link \u{b7} Ctrl+click to open it")
            } else {
                t("Click to copy what the QR code says")
            });
        }
        if self.table_hover.is_some() {
            return Some(t("Click to copy the whole table"));
        }
        (self.pinned.is_some() && self.edit.is_none())
            .then(|| t("Click inside or press Enter to capture. Drag the edges to adjust."))
    }

    /// `#RRGGBB` under the mouse.
    pub fn pixel_hex(&self) -> Option<String> {
        let [r, g, b] = self.desk.pixel(self.cur.0, self.cur.1)?;
        Some(format!("#{r:02X}{g:02X}{b:02X}"))
    }

    /// The lines of text that light up in text mode.
    pub fn lit(&self) -> Vec<IRect> {
        let (Mode::Text, TextState::Ready(page)) = (self.mode, &self.text) else { return Vec::new() };
        let pad = (2.0 * self.scale).round() as i32;
        page.lines.iter().map(|l| outer(&l.rect()).grow(pad)).collect()
    }
}

fn build_bar(mode: Mode, scale: f32, screen_w: i32) -> capture_bar::Layout {
    let fonts = capture_bar::fonts();
    let compact = capture_bar::Layout::compact_for(scale, fonts, screen_w);
    capture_bar::Layout::build(mode, scale, fonts, compact)
}

/// Modes whose selection can be kept on the screen and adjusted.
fn adjustable(mode: Mode) -> bool {
    matches!(mode, Mode::Region | Mode::Scroll)
}

fn moved(r: IRect, dx: i32, dy: i32, room: IRect) -> IRect {
    IRect {
        x: (r.x + dx).clamp(room.x, (room.right() - r.w).max(room.x)),
        y: (r.y + dy).clamp(room.y, (room.bottom() - r.h).max(room.y)),
        ..r
    }
}

/// The whole pixels around `b`.
fn outer(b: &ocr::Bounds) -> IRect {
    IRect::from_ltrb(b.x.floor() as i32, b.y.floor() as i32, b.right().ceil() as i32, b.bottom().ceil() as i32)
}

/// The text a pick copies: whole lines, or the words inside `rect`; as a table when they
/// form one.
fn picked_text(page: &Page, rect: IRect, lines: Option<&[usize]>) -> ocr::Extract {
    match lines {
        Some(lines) => page.extract(&page.lines_words(lines)),
        None => {
            let b = ocr::Bounds::new(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
            page.extract(&page.words_in(&b))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::super::desk::{place_scaled, Screen};
    use super::*;
    use image::{Rgba, RgbaImage};

    /// Two screens next to each other; the second at `scale2`.
    pub fn desk(scale2: f64) -> Arc<Desk> {
        let p = place_scaled(&[
            ([0.0, 0.0, 1600.0, 900.0], (1600, 900), 1.0, 1),
            ([1600.0, 0.0, 800.0, 600.0], ((800.0 * scale2) as u32, (600.0 * scale2) as u32), scale2 as f32, 2),
        ]);
        let screens = p
            .into_iter()
            .map(|place| {
                let img = RgbaImage::from_fn(place.rect.w as u32, place.rect.h as u32, |x, y| {
                    Rgba([(x / 8) as u8, (y / 4) as u8, 90, 255])
                });
                Screen { place, img }
            })
            .collect();
        Arc::new(Desk::new(screens).unwrap())
    }

    pub fn state(mode: Mode, adjust: bool) -> State {
        let win = |x, y, w, h, id| Win { rect: IRect::new(x, y, w, h), app: Some("app".into()), id };
        let windows = vec![win(200, 300, 600, 400, 1), win(100, 200, 1200, 600, 2)];
        let last = Some(IRect::new(5, 6, 70, 80));
        State::new(desk(1.0), windows, mode, &Options { magnifier: true, adjust, last }, (900, 600))
    }

    fn drag(s: &mut State, from: (i32, i32), to: (i32, i32)) {
        s.mouse_moved(from.0, from.1);
        s.mouse_down();
        s.mouse_moved(to.0, to.1);
        s.mouse_up();
    }

    fn rect(s: &State) -> Option<IRect> {
        s.result.clone().flatten().map(|o| o.rect)
    }

    #[test]
    fn a_click_takes_the_front_window_and_a_drag_a_region() {
        let mut s = state(Mode::Region, false);
        assert_eq!(s.selection(), Some(IRect::new(100, 200, 1200, 600)));
        s.mouse_moved(300, 400);
        s.mouse_down();
        s.mouse_up();
        assert_eq!(rect(&s), Some(IRect::new(200, 300, 600, 400)));

        let mut s = state(Mode::Region, false);
        drag(&mut s, (500, 700), (400, 500));
        assert_eq!(rect(&s), Some(IRect::new(400, 500, 101, 201)));
    }

    #[test]
    fn a_drag_runs_across_screens_only_at_one_scale() {
        let mut s = state(Mode::Region, false);
        drag(&mut s, (1500, 300), (1700, 400));
        assert_eq!(rect(&s), Some(IRect::new(1500, 300, 201, 101)));

        let opts = Options { magnifier: false, adjust: false, last: None };
        let mut s = State::new(desk(2.0), Vec::new(), Mode::Region, &opts, (10, 10));
        // The second screen starts at twice its position.
        drag(&mut s, (1500, 300), (3300, 400));
        assert_eq!(rect(&s), Some(IRect::new(1500, 300, 100, 101)));
    }

    #[test]
    fn a_kept_selection_is_adjusted_then_captured() {
        let mut s = state(Mode::Region, true);
        drag(&mut s, (400, 300), (600, 500));
        assert_eq!((s.result.is_none(), s.pinned), (true, Some(IRect::new(400, 300, 201, 201))));
        assert!(s.hint().is_some());
        // The right edge, 50 pixels further.
        drag(&mut s, (600, 400), (650, 420));
        assert_eq!(s.pinned, Some(IRect::new(400, 300, 251, 201)));
        // Inside: move it. Then the arrow keys.
        drag(&mut s, (500, 400), (510, 420));
        assert_eq!(s.pinned, Some(IRect::new(410, 320, 251, 201)));
        assert_eq!(s.key(Key::Arrow(-1, 0), false), None);
        s.set_mods(Mods { shift: true, cmd: false });
        s.key(Key::Arrow(0, 1), false);
        assert_eq!(s.pinned, Some(IRect::new(409, 320, 251, 202)));
        s.key(Key::Enter, false);
        assert_eq!(rect(&s), Some(IRect::new(409, 320, 251, 202)));
    }

    #[test]
    fn shift_does_the_opposite_of_the_setting_once() {
        let mut s = state(Mode::Region, false);
        s.set_mods(Mods { shift: true, cmd: false });
        drag(&mut s, (400, 300), (600, 500));
        assert!(s.result.is_none() && s.pinned.is_some());
        let mut s = state(Mode::Region, true);
        s.set_mods(Mods { shift: true, cmd: false });
        drag(&mut s, (400, 300), (600, 500));
        assert!(rect(&s).is_some());
    }

    #[test]
    fn keys_take_screens_and_switch_modes() {
        let take = |k| {
            let mut s = state(Mode::Region, false);
            s.key(k, false);
            rect(&s)
        };
        assert_eq!(take(Key::Char('f')), Some(IRect::new(0, 0, 1600, 900)));
        assert_eq!(take(Key::Char('a')), Some(IRect::new(0, 0, 2400, 900)));
        assert_eq!(take(Key::Char('l')), Some(IRect::new(5, 6, 70, 80)));
        let mut s = state(Mode::Region, false);
        s.key(Key::Char('s'), false);
        assert_eq!(s.mode, Mode::Scroll);
        s.key(Key::Char('s'), false);
        assert_eq!(s.mode, Mode::Region);
        s.key(Key::Char('t'), false);
        assert!(s.mode == Mode::Text && s.want_text);
        s.key(Key::Char('w'), false);
        s.key(Key::Space, true);
        assert_eq!(s.mode, Mode::Region, "holding Space down does not spin through the modes");
        s.key(Key::Space, false);
        assert_eq!(s.mode, Mode::Screen);
        assert_eq!(s.key(Key::Arrow(1, 0), false), Some((1, 0)));
        s.key(Key::Char('c'), false);
        assert_eq!(s.copy_color.as_deref(), Some("#70965A"));
        s.key(Key::Esc, false);
        assert_eq!(s.result, Some(None));
    }

    #[test]
    fn the_bar_switches_modes_moves_and_steps_aside() {
        let mut s = state(Mode::Region, false);
        let (bx, by) = s.bar_origin();
        // Its grip: drag the bar 100 pixels down.
        drag(&mut s, (bx + 4, by + 10), (bx + 4, by + 110));
        assert_eq!(s.bar_origin(), (bx, by + 100));
        assert!(s.result.is_none());
        let mut s = state(Mode::Region, false);
        // A region under the bar: it goes to the bottom of the screen.
        s.mouse_moved(200, 5);
        s.mouse_down();
        s.mouse_moved(1400, 300);
        assert!(s.bar_origin().1 > 700);
    }

    #[test]
    fn a_text_pick_waits_for_the_reading() {
        let mut s = state(Mode::Text, false);
        assert!(s.want_text);
        s.mouse_moved(50, 860);
        drag(&mut s, (10, 10 + 800), (300, 890));
        assert!(s.result.is_none());
        assert_eq!(s.cursor(), Cursor::Wait);
        s.text_read(Ok(crate::ocr::tests::page(&[("hello there", 20.0, 820.0)])));
        let o = s.result.clone().flatten().unwrap();
        assert_eq!(o.text.unwrap().unwrap().text, "hello there");
        // Without an engine the reason comes back.
        let mut s = state(Mode::Text, false);
        s.text_read(Err(OcrError::Unsupported));
        drag(&mut s, (10, 810), (300, 890));
        assert_eq!(s.result.flatten().unwrap().text, Some(Err(OcrError::Unsupported)));
    }

    #[test]
    fn a_click_on_a_qr_code_copies_or_opens_it() {
        let click = |cmd| {
            let mut s = state(Mode::Region, false);
            s.qr_read(vec![(IRect::new(1000, 400, 80, 80), "https://example.com".into())]);
            s.set_mods(Mods { cmd, shift: false });
            s.mouse_moved(1040, 440);
            assert_eq!(s.cursor(), Cursor::Hand);
            s.mouse_down();
            s.mouse_up();
            s.result.flatten().unwrap().qr.unwrap()
        };
        assert_eq!(click(false), ("https://example.com".to_string(), false));
        assert_eq!(click(true), ("https://example.com".to_string(), true));
    }
}
