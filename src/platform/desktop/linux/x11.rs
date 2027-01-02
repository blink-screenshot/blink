//! The X server: the screens and their pixels, the windows, the pointer, the mouse wheel and
//! the keyboard focus.

use super::super::desk::{Desk, IRect, Place, Screen, Win};
use super::super::shoot::Blocked;
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::OnceLock;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{self, AtomEnum, ConnectionExt as _, ImageFormat, InputFocus, Window};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    atoms: HashMap<&'static str, xproto::Atom>,
    scale: f32,
    depth: u8,
    visual: xproto::Visualid,
}

const ATOMS: [&str; 15] = [
    "_NET_CLIENT_LIST_STACKING",
    "_NET_ACTIVE_WINDOW",
    "_NET_CURRENT_DESKTOP",
    "_NET_WM_DESKTOP",
    "_NET_WM_STATE",
    "_NET_WM_STATE_HIDDEN",
    "_NET_WM_WINDOW_TYPE",
    "_NET_WM_WINDOW_TYPE_DESKTOP",
    "_NET_WM_WINDOW_TYPE_DOCK",
    "_NET_FRAME_EXTENTS",
    "_GTK_FRAME_EXTENTS",
    "_NET_WORKAREA",
    "_NET_WM_WINDOW_OPACITY",
    "_NET_WM_PID",
    "CLIPBOARD",
];

/// The connection of this process. None: there is no X server.
pub fn get() -> Option<&'static X> {
    static X11: OnceLock<Option<X>> = OnceLock::new();
    X11.get_or_init(|| X::open().ok()).as_ref()
}

impl X {
    pub fn open() -> Result<Self> {
        let (conn, n) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[n];
        let (root, depth, visual) = (screen.root, screen.root_depth, screen.root_visual);
        let cookies = ATOMS.map(|a| conn.intern_atom(false, a.as_bytes()));
        let mut atoms = HashMap::new();
        for (name, c) in ATOMS.into_iter().zip(cookies) {
            atoms.insert(name, c?.reply()?.atom);
        }
        // How big the desktop wants text and windows: what GNOME, KDE and others set here.
        let db = x11rb::resource_manager::new_from_default(&conn)?;
        let dpi: Option<f32> = db.get_value("Xft.dpi", "Xft.Dpi").ok().flatten();
        let scale = dpi.map_or(1.0, |d| (d / 96.0).clamp(0.5, 5.0));
        conn.xfixes_query_version(5, 0)?.reply()?;
        Ok(Self { conn, root, atoms, scale, depth, visual })
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn atom(&self, name: &str) -> xproto::Atom {
        self.atoms.get(name).copied().unwrap_or(0)
    }

    fn root_rect(&self) -> Result<IRect> {
        let g = self.conn.get_geometry(self.root)?.reply()?;
        Ok(IRect::new(0, 0, g.width as i32, g.height as i32))
    }

    pub fn places(&self) -> Result<Vec<Place>> {
        let root = self.root_rect()?;
        let monitors = self.conn.randr_get_monitors(self.root, true)?.reply().map(|r| r.monitors).unwrap_or_default();
        let mut rects: Vec<IRect> = monitors
            .iter()
            .map(|m| IRect::new(m.x as i32, m.y as i32, m.width as i32, m.height as i32).intersect(&root))
            .filter(|r| !r.is_empty())
            .collect();
        // Two screens that show the same are one.
        rects.dedup();
        if rects.is_empty() {
            rects.push(root);
        }
        let area = self.numbers(self.root, "_NET_WORKAREA", AtomEnum::CARDINAL.into()).unwrap_or_default();
        let area = match area[..] {
            [x, y, w, h, ..] => IRect::new(x as i32, y as i32, w as i32, h as i32),
            _ => root,
        };
        Ok(rects
            .into_iter()
            .enumerate()
            .map(|(i, rect)| {
                let work = rect.intersect(&area);
                Place {
                    rect,
                    work: if work.is_empty() { rect } else { work },
                    logical: [rect.x as f64, rect.y as f64, rect.w as f64, rect.h as f64],
                    scale: self.scale,
                    id: i as u32,
                }
            })
            .collect())
    }

    fn numbers(&self, w: Window, prop: &str, kind: xproto::Atom) -> Option<Vec<u32>> {
        let r = self.conn.get_property(false, w, self.atom(prop), kind, 0, 4096).ok()?.reply().ok()?;
        let values = r.value32()?.collect();
        Some(values)
    }

    // ---- pixels ------------------------------------------------------------------------------

    pub fn grab(&self) -> std::result::Result<Desk, Blocked> {
        let fail = |e: Error| Blocked::new(e.to_string());
        let mut screens = Vec::new();
        for place in self.places().map_err(fail)? {
            screens.push(Screen { place, img: self.grab_rect(place.rect).map_err(fail)? });
        }
        Desk::new(screens).ok_or_else(|| Blocked::new("no screens"))
    }

    pub fn grab_rect(&self, r: IRect) -> Result<RgbaImage> {
        let r = r.intersect(&self.root_rect()?);
        if r.is_empty() {
            return Err("outside the screen".into());
        }
        let setup = self.conn.setup();
        let format = setup.pixmap_formats.iter().find(|f| f.depth == self.depth).ok_or("no pixel format")?;
        let visual = setup
            .roots
            .iter()
            .flat_map(|s| &s.allowed_depths)
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == self.visual)
            .ok_or("no visual")?;
        let pixel = Pixel {
            bytes: format.bits_per_pixel as usize / 8,
            big: setup.image_byte_order == xproto::ImageOrder::MSB_FIRST,
            masks: [visual.red_mask, visual.green_mask, visual.blue_mask],
        };
        let all = !0u32;
        let (w, h) = (r.w as usize, r.h as usize);
        let image = |y: i32, h: i32| {
            self.conn.get_image(ImageFormat::Z_PIXMAP, self.root, r.x as i16, y as i16, r.w as u16, h as u16, all)
        };
        let pad = format.scanline_pad as usize / 8;
        let stride = (w * pixel.bytes).div_ceil(pad) * pad;
        let mut out = vec![0u8; w * h * 4];
        // In strips: one answer with a big screen in it can be more than the server sends.
        let strip = (8_000_000 / stride.max(1)).clamp(1, h);
        let mut asked = Vec::new();
        for y in (0..h).step_by(strip) {
            asked.push((y, image(r.y + y as i32, strip.min(h - y) as i32)?));
        }
        for (y, cookie) in asked {
            let data = cookie.reply()?.data;
            for (row, line) in data.chunks_exact(stride).enumerate() {
                let at = (y + row) * w * 4;
                let Some(dst) = out.get_mut(at..at + w * 4) else { break };
                pixel.convert(&line[..w * pixel.bytes], dst);
            }
        }
        RgbaImage::from_raw(r.w as u32, r.h as u32, out).ok_or_else(|| "image size".into())
    }

    // ---- the pointer -----------------------------------------------------------------------------

    pub fn cursor(&self) -> Option<(i32, i32)> {
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some((p.root_x as i32, p.root_y as i32))
    }

    /// Its picture, and where that is on the screen.
    pub fn pointer(&self) -> Option<(RgbaImage, i32, i32)> {
        let c = self.conn.xfixes_get_cursor_image().ok()?.reply().ok()?;
        let mut px = Vec::with_capacity(c.cursor_image.len() * 4);
        for v in &c.cursor_image {
            // Premultiplied ARGB.
            let [b, g, r, a] = v.to_le_bytes();
            let full = |c: u8| (c as u32 * 255).checked_div(a as u32).map_or(0, |v| v.min(255) as u8);
            px.extend([full(r), full(g), full(b), a]);
        }
        let img = RgbaImage::from_raw(c.width as u32, c.height as u32, px)?;
        Some((img, c.x as i32 - c.xhot as i32, c.y as i32 - c.yhot as i32))
    }

    pub fn move_pointer(&self, x: i32, y: i32) {
        let _ = self.conn.warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x as i16, y as i16);
        let _ = self.conn.flush();
    }

    /// Turns the mouse wheel where the pointer is: negative is down.
    pub fn wheel(&self, notches: i32) {
        let button = if notches < 0 { 5 } else { 4 };
        for _ in 0..notches.abs() {
            for kind in [xproto::BUTTON_PRESS_EVENT, xproto::BUTTON_RELEASE_EVENT] {
                let _ = self.conn.xtest_fake_input(kind, button, 0, self.root, 0, 0, 0);
            }
        }
        let _ = self.conn.flush();
    }

    pub fn can_scroll(&self) -> bool {
        self.conn.xtest_get_version(2, 2).ok().and_then(|c| c.reply().ok()).is_some()
    }

    /// Whether the key with this symbol is down.
    pub fn key_down(&self, keysym: u32) -> bool {
        let down = self.conn.query_keymap().ok().and_then(|c| c.reply().ok()).map(|r| r.keys);
        let Some(down) = down else { return false };
        self.keycodes(keysym).iter().any(|k| down[*k as usize / 8] & (1 << (k % 8)) != 0)
    }

    /// The keys that type this symbol, without any modifier or with one.
    pub fn keycodes(&self, keysym: u32) -> Vec<u8> {
        let setup = self.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1).ok().and_then(|c| c.reply().ok());
        let Some(map) = map else { return Vec::new() };
        let per = map.keysyms_per_keycode.max(1) as usize;
        let mut plain = Vec::new();
        let mut shifted = Vec::new();
        for (i, syms) in map.keysyms.chunks(per).enumerate() {
            match syms.iter().position(|s| *s == keysym) {
                Some(0) => plain.push(min + i as u8),
                Some(_) => shifted.push(min + i as u8),
                None => {}
            }
        }
        if plain.is_empty() {
            shifted
        } else {
            plain
        }
    }

    // ---- windows -------------------------------------------------------------------------------

    /// The windows on the screen, the front one first.
    pub fn windows(&self) -> Vec<Win> {
        self.list_windows().unwrap_or_default()
    }

    fn stack(&self) -> Result<Vec<Window>> {
        if let Some(mut list) = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING", AtomEnum::WINDOW.into()) {
            if !list.is_empty() {
                list.reverse();
                return Ok(list);
            }
        }
        // Without a window manager that keeps a list: what is on the root.
        let mut list = self.conn.query_tree(self.root)?.reply()?.children;
        list.reverse();
        Ok(list)
    }

    fn list_windows(&self) -> Result<Vec<Win>> {
        let c = &self.conn;
        let card: xproto::Atom = AtomEnum::CARDINAL.into();
        let ask = |w, p: &str, kind: xproto::Atom| c.get_property(false, w, self.atom(p), kind, 0, 64);
        let atom: xproto::Atom = AtomEnum::ATOM.into();
        let desktop = self.numbers(self.root, "_NET_CURRENT_DESKTOP", card).and_then(|v| v.first().copied());
        // Everything is asked first and read after: one round trip instead of one per question.
        let mut asked = Vec::new();
        for w in self.stack()? {
            asked.push((
                w,
                c.get_window_attributes(w)?,
                c.get_geometry(w)?,
                c.translate_coordinates(w, self.root, 0, 0)?,
                ask(w, "_NET_WM_STATE", atom)?,
                ask(w, "_NET_WM_WINDOW_TYPE", atom)?,
                ask(w, "_NET_WM_DESKTOP", card)?,
                ask(w, "_NET_FRAME_EXTENTS", card)?,
                ask(w, "_GTK_FRAME_EXTENTS", card)?,
                c.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)?,
            ));
        }
        let mut out = Vec::new();
        for (w, attrs, geo, pos, state, kind, desk, frame, shadow, class) in asked {
            // A window that closed meanwhile.
            let (Ok(attrs), Ok(geo), Ok(pos)) = (attrs.reply(), geo.reply(), pos.reply()) else { continue };
            let read = |r: std::result::Result<xproto::GetPropertyReply, _>| -> Vec<u32> {
                let r: Option<xproto::GetPropertyReply> = r.ok();
                r.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
            };
            let (state, kind, desk) = (read(state.reply()), read(kind.reply()), read(desk.reply()));
            let (frame, shadow) = (read(frame.reply()), read(shadow.reply()));
            let hidden = attrs.map_state != xproto::MapState::VIEWABLE
                || attrs.class == xproto::WindowClass::INPUT_ONLY
                || state.contains(&self.atom("_NET_WM_STATE_HIDDEN"))
                || kind.contains(&self.atom("_NET_WM_WINDOW_TYPE_DESKTOP"))
                || matches!((desk.first(), desktop), (Some(d), Some(now)) if *d != now && *d != u32::MAX);
            if hidden {
                continue;
            }
            let mut r = IRect::new(pos.dst_x as i32, pos.dst_y as i32, geo.width as i32, geo.height as i32);
            let sides = |v: &[u32]| match v {
                [l, r, t, b, ..] => [*l as i32, *r as i32, *t as i32, *b as i32],
                _ => [0; 4],
            };
            // With the title bar and borders around it, without the shadow an app draws itself.
            let (f, s) = (sides(&frame), sides(&shadow));
            r = IRect::from_ltrb(
                r.x - f[0] + s[0],
                r.y - f[2] + s[2],
                r.right() + f[1] - s[1],
                r.bottom() + f[3] - s[3],
            );
            if r.w < 8 || r.h < 8 {
                continue;
            }
            let app = class.reply().ok().and_then(|c| class_name(&c.value));
            out.push(Win { rect: r, app, id: w as u64 });
        }
        Ok(out)
    }

    fn is_app(&self, w: Window) -> bool {
        let kind = self.numbers(w, "_NET_WM_WINDOW_TYPE", AtomEnum::ATOM.into()).unwrap_or_default();
        !kind.contains(&self.atom("_NET_WM_WINDOW_TYPE_DOCK"))
            && !kind.contains(&self.atom("_NET_WM_WINDOW_TYPE_DESKTOP"))
    }

    /// The window the user works in. `raise`: bring it to the front (a menu was over it).
    pub fn active_window(&self, raise: bool) -> Option<Win> {
        let list = self.windows();
        let id = self.numbers(self.root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW.into());
        let id = id.and_then(|v| v.first().copied()).filter(|w| *w != 0);
        let front = |w: &&Win| self.is_app(w.id as Window) && !w.app.as_deref().is_some_and(is_blink);
        let win =
            list.iter().find(|w| Some(w.id as Window) == id).filter(front).or_else(|| list.iter().find(front))?.clone();
        if raise && Some(win.id as Window) != id {
            let data = [2u32, x11rb::CURRENT_TIME, 0, 0, 0];
            let ev = xproto::ClientMessageEvent::new(32, win.id as Window, self.atom("_NET_ACTIVE_WINDOW"), data);
            let mask = xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY;
            let _ = self.conn.send_event(false, self.root, mask, ev);
            let _ = self.conn.flush();
            std::thread::sleep(std::time::Duration::from_millis(220));
        }
        Some(win)
    }

    /// See-through windows: 255 is solid.
    pub fn set_opacity(&self, w: Window, alpha: u8) {
        let prop = self.atom("_NET_WM_WINDOW_OPACITY");
        let value = (alpha as u32) * 0x0101_0101;
        let kind = AtomEnum::CARDINAL;
        use x11rb::wrapper::ConnectionExt as _;
        let _ = if alpha == 255 {
            self.conn.delete_property(w, prop)
        } else {
            self.conn.change_property32(xproto::PropMode::REPLACE, w, prop, kind, &[value])
        };
        let _ = self.conn.flush();
    }

    /// Whether something blends the windows together, which see-through windows need.
    pub fn composited(&self) -> bool {
        let Ok(c) = self.conn.intern_atom(false, b"_NET_WM_CM_S0") else { return false };
        let Ok(a) = c.reply() else { return false };
        self.owner(a.atom).is_some()
    }

    fn owner(&self, selection: xproto::Atom) -> Option<Window> {
        let owner = self.conn.get_selection_owner(selection).ok()?.reply().ok()?.owner;
        (owner != x11rb::NONE).then_some(owner)
    }

    pub fn clipboard_owner(&self) -> Option<Window> {
        self.owner(self.atom("CLIPBOARD"))
    }

    // ---- the keyboard -----------------------------------------------------------------------------

    pub fn focus(&self) -> Option<Window> {
        self.conn.get_input_focus().ok()?.reply().ok().map(|r| r.focus)
    }

    pub fn set_focus(&self, w: Window) {
        if let Ok(c) = self.conn.set_input_focus(InputFocus::POINTER_ROOT, w, x11rb::CURRENT_TIME) {
            c.ignore_error();
        }
        let _ = self.conn.flush();
    }

    pub fn raise(&self, w: Window) {
        let above = xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE);
        if let Ok(c) = self.conn.configure_window(w, &above) {
            c.ignore_error();
        }
        let _ = self.conn.flush();
    }
}

/// Blink's own windows are not what "Active window" means... unless nothing else is open.
fn is_blink(app: &str) -> bool {
    app == super::APP_ID
}

/// The program of a window, from its class (`instance\0Class\0`).
fn class_name(value: &[u8]) -> Option<String> {
    let mut parts = value.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).trim().to_string());
    let (instance, class) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let name = if class.is_empty() { instance } else { class };
    (!name.is_empty()).then_some(name)
}

/// How the server writes one pixel.
struct Pixel {
    bytes: usize,
    big: bool,
    masks: [u32; 3],
}

impl Pixel {
    fn convert(&self, src: &[u8], dst: &mut [u8]) {
        if self.bytes == 4 && !self.big && self.masks == [0xFF0000, 0xFF00, 0xFF] {
            for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                d.copy_from_slice(&[s[2], s[1], s[0], 255]);
            }
            return;
        }
        for (s, d) in src.chunks_exact(self.bytes.max(1)).zip(dst.chunks_exact_mut(4)) {
            let mut v = 0u32;
            for (i, b) in s.iter().take(4).enumerate() {
                v |= (*b as u32) << (8 * if self.big { s.len().min(4) - 1 - i } else { i });
            }
            for (c, mask) in self.masks.into_iter().enumerate() {
                let (shift, top) = (mask.trailing_zeros().min(31), (mask >> mask.trailing_zeros().min(31)).max(1));
                d[c] = ((((v & mask) >> shift) as u64 * 255 + top as u64 / 2) / top as u64) as u8;
            }
            d[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_of_every_layout_become_rgba() {
        let convert = |p: &Pixel, src: &[u8]| {
            let mut d = [0u8; 4];
            p.convert(src, &mut d);
            d
        };
        let usual = Pixel { bytes: 4, big: false, masks: [0xFF0000, 0xFF00, 0xFF] };
        assert_eq!(convert(&usual, &[30, 20, 10, 0]), [10, 20, 30, 255]);
        // Ten bits a colour (HDR-capable screens), and sixteen bits in all.
        let deep = Pixel { bytes: 4, big: false, masks: [0x3FF00000, 0xFFC00, 0x3FF] };
        let v: u32 = 1023 << 20 | 512 << 10;
        assert_eq!(convert(&deep, &v.to_le_bytes()), [255, 128, 0, 255]);
        let small = Pixel { bytes: 2, big: false, masks: [0xF800, 0x7E0, 0x1F] };
        assert_eq!(convert(&small, &0xF81Fu16.to_le_bytes()), [255, 0, 255, 255]);
        let swapped = Pixel { bytes: 4, big: true, masks: [0xFF0000, 0xFF00, 0xFF] };
        assert_eq!(convert(&swapped, &[0, 10, 20, 30]), [10, 20, 30, 255]);
    }

    #[test]
    fn programs_are_named_by_their_class() {
        assert_eq!(class_name(b"navigator\0firefox\0").as_deref(), Some("firefox"));
        assert_eq!(class_name(b"xterm\0").as_deref(), Some("xterm"));
        assert_eq!(class_name(b""), None);
    }
}
