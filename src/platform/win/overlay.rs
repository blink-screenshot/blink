//! Full-screen selection overlay on top of a frozen screenshot.
//!
//! One overlay covers the whole virtual desktop (all monitors). Hovering highlights the
//! window under the cursor (click to take it), dragging selects a region, F takes the
//! monitor, A takes all monitors, S switches to scrolling capture. Space cycles through the
//! capture modes (region / window, this screen, all screens, scrolling). The mode bar at the
//! top (see `capture_bar`) shows the active mode, takes a click to switch modes and moves to
//! the bottom of the screen while a dragged region would run under it. Its grip (left side)
//! drags the bar anywhere on the screen, to leave the default spot free for a capture. Holding Ctrl (or
//! being in scrolling mode) snaps to inner panes such as a browser's page area.
//!
//! With *Adjust the selection before capturing* on (or Shift held while letting go), a dragged
//! region or clicked window stays on the screen: drag its edges or corners to resize it, drag
//! inside it to move it, the arrow keys move it a pixel (with Shift: resize it), and a click
//! inside it or Enter captures. L takes the area of the last screenshot at once.
//!
//! In recording mode (R) the selection is what gets recorded: a region, a window or a screen,
//! always on one monitor (a drag is cut off at the edge of the monitor it started on).
//!
//! In text mode (T) the overlay copies text instead of taking a picture. The frozen screen is
//! read on a worker thread as soon as the mode is on; once it is, the text on the screen lights
//! up. Pointing at text picks its line (with Ctrl: its paragraph), dragging picks the text in
//! a region, and a click away from text picks the text of that window. The label next to the
//! selection shows the start of the text that will be copied. A pick made before the reading is
//! done waits for it.

use super::capture::{child_windows, monitor_rects, IRect, Shot, WinInfo};
use super::{monitor_at, wide};
use crate::capture_bar::{self, Hit, Mode};
use crate::i18n::{t, tf};
use crate::ocr::{self, OcrError, Page};
use crate::theme::{self, DARK};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC, GetPixel, GetStockObject,
    InvalidateRect, ReleaseDC, RoundRect, SelectClipRgn, SelectObject, SetStretchBltMode, StretchBlt, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, COLORONCOLOR, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, LoadCursorW,
    PostMessageW, RegisterClassExW, SetCursor, SetCursorPos, SetForegroundWindow, ShowWindow, TranslateMessage,
    HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    IDC_WAIT, MSG, SW_SHOW, WM_APP, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

#[derive(Clone, Debug)]
pub struct Outcome {
    pub rect: IRect,
    pub scroll: bool,
    /// Text mode: the text that was picked (empty when there was none; a table when the
    /// words form one), or why it could not be read.
    pub text: Option<Result<ocr::Extract, OcrError>>,
    /// A click on a QR code: what it says, and whether to open it (Ctrl+click on a web link)
    /// instead of copying it.
    pub qr: Option<(String, bool)>,
    /// Recording mode: record this area (always on one monitor) instead of taking a picture.
    pub record: bool,
}

/// How the overlay behaves (from the settings).
pub struct Options {
    pub magnifier: bool,
    /// Keep a selection on the screen to adjust it before capturing (see the module docs).
    pub adjust: bool,
    /// The area of the last screenshot (screen coordinates), for L.
    pub last: Option<IRect>,
}

/// What the mouse holds of a selection that is kept on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    /// Inside it: moves it (or, without moving, captures it).
    Move,
    /// An edge or corner: (x side, y side), -1 = left / top, 1 = right / bottom, 0 = neither.
    Edge(i8, i8),
}

/// Dragging a kept selection: what was grabbed, where, and the selection at that moment.
#[derive(Clone, Copy, Debug)]
struct Edit {
    grab: Grab,
    from: (i32, i32),
    rect: IRect,
    moved: bool,
}

/// Posted by the reading thread when the text of the screen is read.
const TEXT_READ_MSG: u32 = WM_APP + 40;
/// Posted by the QR thread when the screen has been searched for QR codes.
const QR_READ_MSG: u32 = WM_APP + 41;

/// The text on the frozen screen (text mode).
enum TextState {
    /// Not asked for yet (another mode).
    Off,
    Reading(Receiver<Result<Page, OcrError>>),
    Ready(Page),
    Failed(OcrError),
}

const CLASS: &str = "BlinkOverlayWindow";

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
/// 0xRRGGBB to a GDI color.
const fn hex(c: u32) -> COLORREF {
    rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
const ACCENT: COLORREF = hex(theme::hex::ACCENT);
const RECORD: COLORREF = hex(theme::hex::RECORD);
const PANEL: COLORREF = hex(theme::hex::INK);

struct Gdi {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Gdi {
    unsafe fn release(&self) {
        SelectObject(self.dc, self.old);
        DeleteObject(self.bmp);
        DeleteDC(self.dc);
    }
}

struct State {
    origin: (i32, i32),
    size: (i32, i32),
    bright: Gdi,
    dim: Gdi,
    back: Gdi,
    scale: f32,
    windows: Vec<WinInfo>,
    children: HashMap<isize, Vec<WinInfo>>,
    mode: Mode,
    /// Layout of the mode bar for the current mode.
    bar: capture_bar::Layout,
    /// The part of the mode bar under the mouse.
    bar_hover: Option<Hit>,
    /// Where the user dragged the bar to (its top-left, client coordinates); `None` is the
    /// default spot. Starts over with every capture.
    bar_pos: Option<(i32, i32)>,
    /// While the grip is held: where the mouse is on the bar, relative to its top-left.
    bar_grab: Option<(i32, i32)>,
    magnifier: bool,
    press: Option<(i32, i32)>,
    dragging: bool,
    cur: (i32, i32),
    hover: Option<IRect>,
    dirty: Vec<IRect>,
    result: Option<Option<Outcome>>,
    hwnd: isize,
    /// The screenshot the overlay shows; valid while `select` runs, which is the only time
    /// this state exists.
    shot: *const Shot,
    text: TextState,
    /// Text mode, pointing at text: the lines it picks (client coordinates in `hover`).
    text_hover: Option<Vec<usize>>,
    /// A text pick made while the screen was still being read: the area, and the lines when
    /// a line or paragraph was picked.
    waiting: Option<(IRect, Option<Vec<usize>>)>,
    /// Everything must be painted again (the lit-up text changed).
    redraw_all: bool,
    /// The QR codes on the frozen screen (client coordinates), once they are found.
    qr: Vec<(IRect, String)>,
    qr_rx: Option<Receiver<Vec<(IRect, String)>>>,
    /// Region and text mode, pointing at a QR code: which one.
    qr_hover: Option<usize>,
    /// Text mode: where the tables drawn with lines are (client coordinates), once read.
    tables: Vec<ocr::Bounds>,
    /// Text mode, pointing at the border of a table: which one (a click copies all of it).
    table_hover: Option<usize>,
    /// Keep a selection on the screen to adjust it (the setting).
    adjust: bool,
    /// A selection was kept on the screen this time: the next one is kept too.
    keeping: bool,
    /// The selection kept on the screen (client coordinates).
    pinned: Option<IRect>,
    /// Dragging the kept selection.
    edit: Option<Edit>,
    /// The area of the last screenshot (client coordinates), for L.
    last: Option<IRect>,
    /// C copied the colour under the mouse: which one, while the loupe says so.
    copied_color: Option<String>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static MARKS: RefCell<Option<Marks>> = const { RefCell::new(None) };
    static BAR: RefCell<Option<BarImage>> = const { RefCell::new(None) };
}

/// The rendered mode bar, kept until the mode or the hovered segment changes.
struct BarImage {
    key: (Mode, Option<Hit>, u32),
    gdi: Gdi,
    w: i32,
    h: i32,
}

/// The four corner marks of the selection (square L-shapes, like the square corners of the
/// screenshot itself), pre-rendered with anti-aliasing because plain GDI has none. Rebuilt
/// only when size or color change.
struct Marks {
    key: (i32, i32, COLORREF),
    /// Top-left, top-right, bottom-right, bottom-left; each `arm` x `arm` pixels.
    corners: [Gdi; 4],
}

impl Marks {
    unsafe fn release(&self) {
        for c in &self.corners {
            c.release();
        }
    }
}

/// Shows the overlay and runs a modal loop until the user selects or cancels. It starts in
/// `mode` (region / window, scrolling or text).
pub fn select(shot: &Shot, windows: Vec<WinInfo>, mode: Mode, opts: &Options) -> Option<Outcome> {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_CROSS),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc); // fails harmlessly if already registered

        let r = shot.rect;
        let screen = GetDC(std::ptr::null_mut());
        // The bright screen is the shot's own bitmap (no copy); the dimmed one is written
        // straight into its bitmap (no copy in between). See `cleanup` for why `bmp` is null.
        let bright = {
            let dc = CreateCompatibleDC(screen);
            let old = if dc.is_null() { std::ptr::null_mut() } else { SelectObject(dc, shot.bitmap() as HGDIOBJ) };
            if old.is_null() && !dc.is_null() {
                DeleteDC(dc);
            }
            (!old.is_null()).then_some(Gdi { dc, bmp: std::ptr::null_mut(), old })
        };
        let src = shot.bgra();
        let dim = dib_with(screen, r.w, r.h, |dst| {
            for (d, p) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d.copy_from_slice(&[dim(p[0]), dim(p[1]), dim(p[2]), 255]);
            }
        });
        let back_dc = CreateCompatibleDC(screen);
        let back_bmp = CreateCompatibleBitmap(screen, r.w, r.h);
        let back_old = SelectObject(back_dc, back_bmp);
        ReleaseDC(std::ptr::null_mut(), screen);

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let scale = monitor_at(pt).map_or(1.0, |m| m.2).max(1.0);
        let monitor_w = monitor_at(pt).map_or(r.w, |m| m.0.right - m.0.left);
        let compact = capture_bar::Layout::compact_for(scale, capture_bar::fonts(), monitor_w);
        let (bright, dim) = match (bright, dim) {
            (Some(bright), Some(dim)) => (bright, dim),
            (bright, dim) => {
                // Out of memory: free what was made (and deselect the shot's bitmap).
                for g in [bright, dim].into_iter().flatten() {
                    g.release();
                }
                Gdi { dc: back_dc, bmp: back_bmp, old: back_old }.release();
                return None;
            }
        };
        let state = State {
            origin: (r.x, r.y),
            size: (r.w, r.h),
            bright,
            dim,
            back: Gdi { dc: back_dc, bmp: back_bmp, old: back_old },
            scale,
            windows,
            children: HashMap::new(),
            mode,
            bar: capture_bar::Layout::build(mode, scale, capture_bar::fonts(), compact),
            bar_hover: None,
            bar_pos: None,
            bar_grab: None,
            magnifier: opts.magnifier,
            copied_color: None,
            press: None,
            dragging: false,
            cur: (pt.x - r.x, pt.y - r.y),
            hover: None,
            dirty: Vec::new(),
            result: None,
            hwnd: 0,
            shot: shot as *const Shot,
            text: TextState::Off,
            text_hover: None,
            waiting: None,
            redraw_all: false,
            qr: Vec::new(),
            qr_rx: None,
            qr_hover: None,
            tables: Vec::new(),
            table_hover: None,
            adjust: opts.adjust,
            keeping: false,
            pinned: None,
            edit: None,
            last: opts.last.map(|l| IRect { x: l.x - r.x, y: l.y - r.y, ..l }),
        };
        STATE.with(|s| *s.borrow_mut() = Some(state));

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            r.x,
            r.y,
            r.w,
            r.h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            cleanup();
            return None;
        }
        with_state(|s| {
            s.hwnd = hwnd as isize;
            if s.mode == Mode::Text {
                start_reading(s);
            }
            start_qr(s);
            update_hover(s);
        });
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        InvalidateRect(hwnd, std::ptr::null(), 0);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            if with_state(|s| s.result.is_some()).unwrap_or(true) {
                break;
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let result = with_state(|s| s.result.take().flatten()).flatten();
        DestroyWindow(hwnd);
        cleanup();
        result
    }
}

fn dim(c: u8) -> u8 {
    (c as u32 * 45 / 100 + 6) as u8
}

unsafe fn dib_from_bgra(screen: HDC, w: i32, h: i32, data: &[u8]) -> Option<Gdi> {
    dib_with(screen, w, h, |bits| bits[..data.len()].copy_from_slice(data))
}

/// A `w` x `h` 32-bit DIB section, selected into its own DC; `fill` writes its pixels (BGRA,
/// top-down) straight into the bitmap's memory.
unsafe fn dib_with(screen: HDC, w: i32, h: i32, fill: impl FnOnce(&mut [u8])) -> Option<Gdi> {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        return None;
    }
    // Safe: CreateDIBSection gave `bits` as the bitmap's memory, w * h * 4 bytes, and
    // nothing else uses the new bitmap yet.
    fill(std::slice::from_raw_parts_mut(bits as *mut u8, w as usize * h as usize * 4));
    let dc = CreateCompatibleDC(screen);
    let old = SelectObject(dc, bmp);
    Some(Gdi { dc, bmp, old })
}

fn cleanup() {
    MARKS.with(|m| {
        if let Some(marks) = m.borrow_mut().take() {
            unsafe { marks.release() };
        }
    });
    BAR.with(|b| {
        if let Some(bar) = b.borrow_mut().take() {
            unsafe { bar.gdi.release() };
        }
    });
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().take() {
            unsafe {
                // `bright` selects the shot's own bitmap: its `bmp` is null, so `release`
                // only deselects it and deletes the DC (DeleteObject(null) does nothing), and
                // the shot, which owns the bitmap, deletes it when it is dropped.
                st.bright.release();
                st.dim.release();
                st.back.release();
            }
        }
    });
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

fn lparam_xy(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xFFFF) as u16 as i16 as i32, ((lp >> 16) & 0xFFFF) as u16 as i16 as i32)
}

/// Selection rectangle in client coordinates (drag or hover).
fn selection(s: &State) -> Option<IRect> {
    if s.dragging {
        let (px, py) = s.press?;
        let (cx, cy) = s.cur;
        let r = IRect::from_ltrb(px.min(cx), py.min(cy), px.max(cx) + 1, py.max(cy) + 1);
        // A recording covers one monitor: the one the drag started on.
        Some(if s.mode == Mode::Record { r.intersect(&monitor_rect_at(s, px, py)) } else { r })
    } else {
        s.pinned.or(s.hover)
    }
}

/// Modes whose selection can be kept on the screen and adjusted.
fn adjustable(mode: Mode) -> bool {
    matches!(mode, Mode::Region | Mode::Scroll | Mode::Record)
}

/// Where a selection may go: one monitor for a recording, else all screens.
fn room_for(s: &State, r: IRect) -> IRect {
    if s.mode == Mode::Record {
        monitor_rect_at(s, r.x + r.w / 2, r.y + r.h / 2)
    } else {
        client_bounds(s)
    }
}

/// What of the kept selection is at `(x, y)`: an edge or corner (a few pixels either side of
/// it) or the inside.
fn pin_hit(s: &State, x: i32, y: i32) -> Option<Grab> {
    let p = s.pinned?;
    let tol = ((6.0 * s.scale) as i32).max(4);
    if !grow(p, tol).contains(x, y) {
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

/// The kept selection after dragging `e` to `(x, y)`, kept on the screen(s).
fn edited(s: &State, e: &Edit, x: i32, y: i32) -> IRect {
    let (dx, dy) = (x - e.from.0, y - e.from.1);
    let r = e.rect;
    let room = room_for(s, r);
    match e.grab {
        Grab::Move => {
            let nx = (r.x + dx).clamp(room.x, (room.right() - r.w).max(room.x));
            let ny = (r.y + dy).clamp(room.y, (room.bottom() - r.h).max(room.y));
            IRect { x: nx, y: ny, ..r }
        }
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

/// The cursor over (or dragging) a kept selection.
fn grab_cursor(g: Grab) -> windows_sys::core::PCWSTR {
    match g {
        Grab::Move => IDC_SIZEALL,
        Grab::Edge(-1, -1) | Grab::Edge(1, 1) => IDC_SIZENWSE,
        Grab::Edge(1, -1) | Grab::Edge(-1, 1) => IDC_SIZENESW,
        Grab::Edge(_, 0) => IDC_SIZEWE,
        Grab::Edge(_, _) => IDC_SIZENS,
    }
}

/// Moves (or with `resize`, resizes) the kept selection by a pixel with the arrow keys.
fn nudge_pinned(s: &mut State, dx: i32, dy: i32, resize: bool) {
    let Some(p) = s.pinned else { return };
    let room = room_for(s, p);
    let r = if resize {
        IRect { w: (p.w + dx).max(1), h: (p.h + dy).max(1), ..p }.intersect(&room)
    } else {
        let x = (p.x + dx).clamp(room.x, (room.right() - p.w).max(room.x));
        let y = (p.y + dy).clamp(room.y, (room.bottom() - p.h).max(room.y));
        IRect { x, y, ..p }
    };
    if !r.is_empty() {
        s.pinned = Some(r);
    }
}

/// The monitor at `(x, y)` (client coordinates), in client coordinates.
fn monitor_rect_at(s: &State, x: i32, y: i32) -> IRect {
    match monitor_at(POINT { x: x + s.origin.0, y: y + s.origin.1 }) {
        Some((m, _, _)) => to_client(s, IRect::from_rect(m)),
        None => client_bounds(s),
    }
}

/// The color of the selection in the current mode.
fn mode_color(mode: Mode) -> COLORREF {
    match mode {
        Mode::Record => RECORD,
        _ => ACCENT,
    }
}

fn client_bounds(s: &State) -> IRect {
    IRect { x: 0, y: 0, w: s.size.0, h: s.size.1 }
}

fn to_client(s: &State, r: IRect) -> IRect {
    IRect { x: r.x - s.origin.0, y: r.y - s.origin.1, ..r }
}

/// `r` grown by `d` pixels on every side (shrunk for a negative `d`).
fn grow(r: IRect, d: i32) -> IRect {
    IRect { x: r.x - d, y: r.y - d, w: (r.w + 2 * d).max(0), h: (r.h + 2 * d).max(0) }
}

/// The screens under the corners of `r`, as one rectangle in client coordinates: the outline
/// of a selection stays inside it, so it never falls off the edge of the screen. Inner edges
/// between two monitors are not edges here, so a selection across both keeps its outline.
fn screens_under(s: &State, r: IRect) -> IRect {
    let corners = [(r.x, r.y), (r.right() - 1, r.y), (r.x, r.bottom() - 1), (r.right() - 1, r.bottom() - 1)];
    let mut out: Option<IRect> = None;
    for (x, y) in corners {
        let Some((m, _, _)) = monitor_at(POINT { x: x + s.origin.0, y: y + s.origin.1 }) else { continue };
        let m = to_client(s, IRect::from_rect(m));
        out = Some(match out {
            None => m,
            Some(o) => {
                IRect::from_ltrb(o.x.min(m.x), o.y.min(m.y), o.right().max(m.right()), o.bottom().max(m.bottom()))
            }
        });
    }
    out.unwrap_or_else(|| client_bounds(s)).intersect(&client_bounds(s))
}

/// Monitor containing the cursor, in client coordinates.
fn cursor_monitor_rect(s: &State) -> IRect {
    let pt = POINT { x: s.cur.0 + s.origin.0, y: s.cur.1 + s.origin.1 };
    match monitor_at(pt) {
        Some((m, _, _)) => to_client(s, IRect::from_rect(m)),
        None => client_bounds(s),
    }
}

fn update_hover(s: &mut State) {
    s.text_hover = None;
    s.qr_hover = None;
    s.table_hover = None;
    if s.pinned.is_some() {
        // The kept selection stays; nothing under the mouse is picked.
        return;
    }
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    // On a QR code (region and text mode): the code, to copy what it says.
    if matches!(s.mode, Mode::Region | Mode::Text) {
        let slack = (4.0 * s.scale) as i32;
        if let Some(i) = s.qr.iter().position(|(r, _)| grow(*r, slack).contains(s.cur.0, s.cur.1)) {
            s.hover = Some(grow(s.qr[i].0, slack).intersect(&client_bounds(s)));
            s.qr_hover = Some(i);
            return;
        }
    }
    match s.mode {
        Mode::Screen => {
            s.hover = Some(cursor_monitor_rect(s));
            return;
        }
        Mode::AllScreens => {
            s.hover = Some(client_bounds(s));
            return;
        }
        Mode::Text => {
            // On the border of a table: the whole table. On text: its line, or with Ctrl its
            // paragraph. Elsewhere: the window, as in region mode.
            if let TextState::Ready(page) = &s.text {
                let (x, y) = (s.cur.0 as f32, s.cur.1 as f32);
                let edge = 5.0 * s.scale;
                let on_border = |b: &ocr::Bounds| {
                    b.expand(edge).contains(x, y)
                        && !(b.w > 2.0 * edge && b.h > 2.0 * edge && b.expand(-edge).contains(x, y))
                };
                if let Some(i) = s.tables.iter().position(on_border) {
                    let r = s.tables[i].expand(2.0 * s.scale);
                    let rect = IRect::from_ltrb(
                        r.x.floor() as i32,
                        r.y.floor() as i32,
                        r.right().ceil() as i32,
                        r.bottom().ceil() as i32,
                    );
                    s.hover = Some(rect.intersect(&client_bounds(s)));
                    s.table_hover = Some(i);
                    return;
                }
                if let Some(li) = page.line_at(x, y, 4.0 * s.scale) {
                    let lines: Vec<usize> = if ctrl { page.paragraph(li).collect() } else { vec![li] };
                    let r = lines.iter().map(|&l| page.lines[l].rect()).reduce(|a, b| a.union(&b));
                    if let Some(r) = r {
                        let r = r.expand(3.0 * s.scale);
                        let rect = IRect::from_ltrb(
                            r.x.floor() as i32,
                            r.y.floor() as i32,
                            r.right().ceil() as i32,
                            r.bottom().ceil() as i32,
                        );
                        s.hover = Some(rect.intersect(&client_bounds(s)));
                        s.text_hover = Some(lines);
                        return;
                    }
                }
            }
        }
        Mode::Region | Mode::Scroll | Mode::Record => {}
    }
    let (x, y) = (s.cur.0 + s.origin.0, s.cur.1 + s.origin.1);
    let deep = s.mode == Mode::Scroll || ctrl;
    let top = s.windows.iter().find(|w| w.rect.contains(x, y)).copied();
    let mut hover = top.map(|w| w.rect);
    if let (true, Some(top)) = (deep, top) {
        let kids = s.children.entry(top.hwnd as isize).or_insert_with(|| child_windows(top.hwnd));
        if let Some(c) = kids
            .iter()
            .filter(|c| c.rect.contains(x, y) && c.rect.intersect(&top.rect) == c.rect)
            .min_by_key(|c| c.rect.area())
        {
            hover = Some(c.rect);
        }
    }
    s.hover = Some(match hover {
        // A window that runs onto another monitor is recorded as far as it is on this one.
        Some(r) if s.mode == Mode::Record => to_client(s, r).intersect(&cursor_monitor_rect(s)),
        Some(r) => to_client(s, r).intersect(&client_bounds(s)),
        None => cursor_monitor_rect(s),
    });
}

// ---- QR codes ----------------------------------------------------------------------------

/// Searches the frozen screen for QR codes on a worker thread, one monitor at a time.
fn start_qr(s: &mut State) {
    // Safe: the state, and with it this pointer, only exists while `select` runs.
    let shot = unsafe { &*s.shot };
    let mut parts: Vec<(IRect, Vec<u8>)> = monitor_rects().into_iter().filter_map(|m| shot.crop_bgra(m)).collect();
    if parts.is_empty() {
        parts.extend(shot.crop_bgra(shot.rect));
    }
    let origin = (shot.rect.x, shot.rect.y);
    let hwnd = s.hwnd;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut found = Vec::new();
        // Only the brightness is kept while the (slow) search runs: a quarter of the copies,
        // each copy freed as soon as it is converted.
        let parts: Vec<(IRect, Vec<u8>)> = parts.into_iter().map(|(r, bgra)| (r, crate::qr::luma(&bgra))).collect();
        for (r, gray) in parts {
            for c in crate::qr::find_luma(&gray, r.w as usize, r.h as usize) {
                let (x, y, w, h) = c.rect;
                found.push((IRect { x: x + r.x - origin.0, y: y + r.y - origin.1, w, h }, c.content));
            }
        }
        if !found.is_empty() && tx.send(found).is_ok() {
            unsafe {
                PostMessageW(hwnd as HWND, QR_READ_MSG, 0, 0);
            }
        }
    });
    s.qr_rx = Some(rx);
}

fn qr_read(s: &mut State) {
    if let Some(found) = s.qr_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        s.qr = found;
        if s.press.is_none() {
            update_hover(s);
        }
    }
}

/// What the labels say over a QR code: its content, and what a click does.
fn qr_labels(content: &str) -> (String, &'static str) {
    let hint = if crate::qr::is_web_link(content) {
        t("Click to copy the link \u{b7} Ctrl+click to open it")
    } else {
        t("Click to copy what the QR code says")
    };
    (tf("QR code: {0}", &[&ocr::preview(content, 48)]), hint)
}

// ---- text --------------------------------------------------------------------------------

/// Starts reading the text of the frozen screen on a worker thread, one monitor at a time
/// (each at its own size, so small text stays readable on a wide desktop).
fn start_reading(s: &mut State) {
    if !matches!(s.text, TextState::Off) {
        return;
    }
    // Safe: the state, and with it this pointer, only exists while `select` runs.
    let shot = unsafe { &*s.shot };
    let mut parts: Vec<(IRect, Vec<u8>)> = monitor_rects().into_iter().filter_map(|m| shot.crop_bgra(m)).collect();
    if parts.is_empty() {
        parts.extend(shot.crop_bgra(shot.rect));
    }
    let origin = (shot.rect.x, shot.rect.y);
    let hwnd = s.hwnd;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let read = || -> Result<Page, OcrError> {
            let engine = crate::platform::ocr_engine()?;
            let mut page = Page::default();
            for (r, bgra) in parts {
                let mut part = ocr::read_with(engine.as_ref(), &bgra, r.w as u32, r.h as u32)?;
                part.translate((r.x - origin.0) as f32, (r.y - origin.1) as f32);
                page.append(part);
            }
            Ok(page)
        };
        let _ = tx.send(read());
        unsafe {
            PostMessageW(hwnd as HWND, TEXT_READ_MSG, 0, 0);
        }
    });
    s.text = TextState::Reading(rx);
}

/// The reading thread is done: the text lights up, and a pick that waited for it is finished.
fn text_read(s: &mut State) {
    let TextState::Reading(rx) = &s.text else { return };
    let Ok(result) = rx.try_recv() else { return };
    s.text = match result {
        Ok(page) => {
            s.tables = page.tables().into_iter().map(|(b, _)| b).collect();
            TextState::Ready(page)
        }
        Err(e) => TextState::Failed(e),
    };
    s.redraw_all = true;
    update_hover(s);
    if let Some((rect, lines)) = s.waiting.take() {
        finish_text(s, rect, lines);
    }
}

/// The text a text-mode pick copies: whole lines, or the words inside `rect`; as a table
/// when they form one.
fn picked_text(page: &Page, rect: IRect, lines: Option<&[usize]>) -> ocr::Extract {
    match lines {
        Some(lines) => page.extract(&page.lines_words(lines)),
        None => {
            let b = ocr::Bounds::new(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
            page.extract(&page.words_in(&b))
        }
    }
}

/// What the label next to the selection says in text mode: the start of the text that will
/// be copied, or why there is none (yet).
fn text_label(s: &State, sel: IRect) -> String {
    if s.waiting.is_some() {
        return t("Reading text\u{2026}").to_string();
    }
    match &s.text {
        TextState::Off | TextState::Reading(_) => t("Reading text\u{2026}").to_string(),
        TextState::Failed(_) => t("Text recognition is not available").to_string(),
        TextState::Ready(page) => {
            let lines = if s.dragging { None } else { s.text_hover.as_deref() };
            let picked = picked_text(page, sel, lines);
            if picked.is_empty() {
                t("No text here").to_string()
            } else if let Some(table) = picked.table_label() {
                table
            } else {
                ocr::preview(&picked.text, 48)
            }
        }
    }
}

/// Ends the overlay with the text of a pick, or waits for the reading to finish.
fn finish_text(s: &mut State, rect: IRect, lines: Option<Vec<usize>>) {
    let text = match &s.text {
        TextState::Ready(page) => Ok(picked_text(page, rect, lines.as_deref())),
        TextState::Failed(e) => Err(e.clone()),
        TextState::Off | TextState::Reading(_) => {
            start_reading(s);
            s.waiting = Some((rect, lines));
            return;
        }
    };
    s.result = Some(Some(Outcome {
        rect: IRect { x: rect.x + s.origin.0, y: rect.y + s.origin.1, ..rect },
        scroll: false,
        text: Some(text),
        qr: None,
        record: false,
    }));
}

// ---- corner marks ----------------------------------------------------------------------

/// Renders one corner mark into a premultiplied BGRA buffer. `flip` mirrors the top-left
/// shape horizontally and/or vertically. The outer edges of the mark touch the bitmap edge.
fn render_mark(arm: i32, width: i32, color: COLORREF, flip: (bool, bool)) -> Vec<u8> {
    use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let mut pix = Pixmap::new(arm as u32, arm as u32).expect("mark size");
    let (a, h, w) = (arm as f32, width as f32 / 2.0, width as f32);
    // Centre line: from the end of the horizontal arm, through a sharp corner, to the end of
    // the vertical arm. Butt caps and a miter join keep every corner square.
    let mut pb = PathBuilder::new();
    pb.move_to(a, h);
    pb.line_to(h, h);
    pb.line_to(h, a);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8((color & 0xff) as u8, (color >> 8 & 0xff) as u8, (color >> 16 & 0xff) as u8, 255);
        paint.anti_alias = true;
        let stroke = Stroke { width: w, line_cap: LineCap::Butt, line_join: LineJoin::Miter, ..Stroke::default() };
        let (sx, tx) = if flip.0 { (-1.0, a) } else { (1.0, 0.0) };
        let (sy, ty) = if flip.1 { (-1.0, a) } else { (1.0, 0.0) };
        pix.stroke_path(&path, &paint, &stroke, Transform::from_row(sx, 0.0, 0.0, sy, tx, ty), None);
    }
    // tiny-skia is premultiplied RGBA; the DIB wants premultiplied BGRA.
    let mut data = pix.take();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    data
}

/// Draws the four logo corner marks just outside `sel`, so they never cover the capture.
/// The marks have square corners, matching the (square) screenshot.
/// Draws the corner marks in the corners of `outer`, the selection grown by the marks' width
/// (and kept on the screen).
unsafe fn draw_marks(dc: HDC, outer: IRect, color: COLORREF, scale: f32) {
    let width = (3.0 * scale).round().max(3.0) as i32;
    let sel = grow(outer, -width);
    let arm = ((sel.w.min(sel.h) / 3).clamp((8.0 * scale) as i32, (30.0 * scale) as i32) + width).max(width * 2);
    let key = (arm, width, color);
    MARKS.with(|m| {
        let mut m = m.borrow_mut();
        if m.as_ref().is_none_or(|c| c.key != key) {
            if let Some(old) = m.take() {
                old.release();
            }
            let screen = GetDC(std::ptr::null_mut());
            let mut made = Vec::with_capacity(4);
            for flip in [(false, false), (true, false), (true, true), (false, true)] {
                let data = render_mark(arm, width, color, flip);
                match dib_from_bgra(screen, arm, arm, &data) {
                    Some(g) => made.push(g),
                    None => break,
                }
            }
            ReleaseDC(std::ptr::null_mut(), screen);
            match <[Gdi; 4]>::try_from(made) {
                Ok(corners) => *m = Some(Marks { key, corners }),
                Err(rest) => {
                    for g in rest {
                        g.release();
                    }
                    return;
                }
            }
        }
        let Some(marks) = m.as_ref() else { return };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let spots = [
            (outer.x, outer.y),
            (outer.right() - arm, outer.y),
            (outer.right() - arm, outer.bottom() - arm),
            (outer.x, outer.bottom() - arm),
        ];
        for (g, (x, y)) in marks.corners.iter().zip(spots) {
            AlphaBlend(dc, x, y, arm, arm, g.dc, 0, 0, arm, arm, blend);
        }
    });
}

// ---- painting --------------------------------------------------------------------------

unsafe fn fill(dc: HDC, r: IRect, c: COLORREF) {
    let b = CreateSolidBrush(c);
    let rc = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    FillRect(dc, &rc, b);
    DeleteObject(b);
}

/// Copies a premultiplied RGBA pixmap into a DIB that `AlphaBlend` can draw.
unsafe fn gdi_from_pixmap(pix: &tiny_skia::Pixmap) -> Option<Gdi> {
    let mut data = pix.data().to_vec();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let screen = GetDC(std::ptr::null_mut());
    let g = dib_from_bgra(screen, pix.width() as i32, pix.height() as i32, &data);
    ReleaseDC(std::ptr::null_mut(), screen);
    g
}

unsafe fn blend(dc: HDC, g: &Gdi, x: i32, y: i32, w: i32, h: i32) {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    AlphaBlend(dc, x, y, w, h, g.dc, 0, 0, w, h, blend);
}

/// Draws a pixmap once (for small things that change all the time, like the size label).
unsafe fn blend_pixmap(dc: HDC, pix: &tiny_skia::Pixmap, x: i32, y: i32) {
    if let Some(g) = gdi_from_pixmap(pix) {
        blend(dc, &g, x, y, pix.width() as i32, pix.height() as i32);
        g.release();
    }
}

/// Top-left of the mode bar in client coordinates: where the user dragged it to, else centered
/// at the top of the monitor with the cursor, or at the bottom while a dragged region would
/// run under it.
fn bar_origin(s: &State) -> (i32, i32) {
    if let Some(pos) = s.bar_pos {
        return pos;
    }
    let mon = cursor_monitor_rect(s);
    let (w, h) = (s.bar.w, s.bar.h);
    let gap = (16.0 * s.scale) as i32;
    let x = mon.x + (mon.w - w) / 2;
    let top = mon.y + gap;
    if s.dragging || s.pinned.is_some() {
        if let Some(sel) = selection(s) {
            let room = (8.0 * s.scale) as i32;
            let hits = |y: i32| {
                let area = IRect { x: x - room, y: y - room, w: w + 2 * room, h: h + 2 * room };
                !area.intersect(&sel).is_empty()
            };
            let bottom = mon.bottom() - h - gap;
            if hits(top) && !hits(bottom) {
                return (x, bottom);
            }
        }
    }
    (x, top)
}

/// Moves the bar so the mouse stays at the same spot on it, keeping the bar on the
/// screen.
fn drag_bar(s: &mut State, x: i32, y: i32) {
    let Some((gx, gy)) = s.bar_grab else { return };
    let (w, h) = (s.bar.w, s.bar.h);
    let nx = (x - gx).clamp(0, (s.size.0 - w).max(0));
    let ny = (y - gy).clamp(0, (s.size.1 - h).max(0));
    s.bar_pos = Some((nx, ny));
}

/// What on the mode bar is at `(x, y)` (client coordinates): `None` when not on the bar,
/// `Some(None)` on the bar but not on a button.
fn bar_at(s: &State, x: i32, y: i32) -> Option<Option<Hit>> {
    let (bx, by) = bar_origin(s);
    let (lx, ly) = ((x - bx) as f32, (y - by) as f32);
    s.bar.contains(lx, ly).then(|| s.bar.hit(lx, ly))
}

/// Draws the mode bar with its top-left at `(x, y)`, from a cached image when nothing on it
/// changed.
unsafe fn draw_bar(s: &State, dc: HDC, x: i32, y: i32) {
    let key = (s.mode, s.bar_hover, s.scale.to_bits());
    BAR.with(|b| {
        let mut b = b.borrow_mut();
        if b.as_ref().is_none_or(|c| c.key != key) {
            if let Some(old) = b.take() {
                old.gdi.release();
            }
            let Some(pix) = s.bar.render(s.bar_hover, capture_bar::fonts()) else { return };
            let Some(gdi) = gdi_from_pixmap(&pix) else { return };
            *b = Some(BarImage { key, gdi, w: pix.width() as i32, h: pix.height() as i32 });
        }
        if let Some(c) = b.as_ref() {
            let m = s.bar.margin;
            blend(dc, &c.gdi, x - m, y - m, c.w, c.h);
        }
    });
}

/// Everything drawn on top of the dimmed background, computed (and optionally drawn).
unsafe fn decorations(s: &State, dc: HDC, draw: bool) -> Vec<IRect> {
    let mut regions = Vec::new();
    let sc = s.scale;
    let fonts = capture_bar::fonts();
    // Thin outline (just outside the selection) plus four square corner marks. Where the
    // selection touches the edge of the screen, both are pushed inside it so they stay
    // visible; what is captured does not change.
    let bw = sc.round().max(1.0) as i32;
    let mark_w = (3.0 * sc).round().max(3.0) as i32;
    if let Some(sel) = selection(s) {
        let c = mode_color(s.mode);
        let screens = screens_under(s, sel);
        let line = grow(sel, bw).intersect(&screens);
        let marks = grow(sel, mark_w).intersect(&screens);
        if draw {
            BitBlt(dc, sel.x, sel.y, sel.w, sel.h, s.bright.dc, sel.x, sel.y, SRCCOPY);
            fill(dc, IRect { h: bw, ..line }, c);
            fill(dc, IRect { y: line.bottom() - bw, h: bw, ..line }, c);
            fill(dc, IRect { w: bw, ..line }, c);
            fill(dc, IRect { x: line.right() - bw, w: bw, ..line }, c);
            draw_marks(dc, marks, c, sc);
            // A kept selection: a handle in the middle of every edge, beside the corner marks.
            if s.pinned.is_some() && !s.dragging {
                let len = (16.0 * sc) as i32;
                if sel.w > 3 * len {
                    let x = sel.x + sel.w / 2 - len / 2;
                    fill(dc, IRect { x, y: marks.y, w: len, h: mark_w }, c);
                    fill(dc, IRect { x, y: marks.bottom() - mark_w, w: len, h: mark_w }, c);
                }
                if sel.h > 3 * len {
                    let y = sel.y + sel.h / 2 - len / 2;
                    fill(dc, IRect { x: marks.x, y, w: mark_w, h: len }, c);
                    fill(dc, IRect { x: marks.right() - mark_w, y, w: mark_w, h: len }, c);
                }
            }
        }
        regions.push(marks);
        // Size label above the selection (inside if there is no room), in the same color as
        // the marks like the crop tool in the editor.
        let qr = s.qr_hover.filter(|_| !s.dragging).and_then(|i| s.qr.get(i)).map(|(_, c)| qr_labels(c));
        let text = match &qr {
            Some((content, _)) => content.clone(),
            None if s.mode == Mode::Text => text_label(s, sel),
            None => format!("{} × {}", sel.w, sel.h),
        };
        // What a click does: copy what a QR code says, or a whole table.
        let hint = match qr {
            Some((_, hint)) => Some(hint),
            None if s.table_hover.is_some() && !s.dragging => Some(t("Click to copy the whole table")),
            None if s.pinned.is_some() && !s.dragging && s.edit.is_none() => {
                Some(t("Click inside or press Enter to capture. Drag the edges to adjust."))
            }
            None => None,
        };
        if let Some(hint) = hint {
            // What a click does, under the code or table.
            if let Some(label) = capture_bar::label(hint, DARK.panel, Some(DARK.border), DARK.text, sc, fonts) {
                let (lw, lh) = (label.width() as i32, label.height() as i32);
                let gap = mark_w + (6.0 * sc) as i32;
                let mut ly = sel.bottom() + gap;
                if ly + lh > s.size.1 {
                    ly = sel.bottom() - lh - gap;
                }
                let lx = (sel.x + sel.w / 2 - lw / 2).max(0).min(s.size.0 - lw);
                if draw {
                    blend_pixmap(dc, &label, lx, ly);
                }
                regions.push(IRect { x: lx, y: ly, w: lw, h: lh });
            }
        }
        if let Some(label) = capture_bar::label(&text, s.mode.color(), None, theme::INK, sc, fonts) {
            let (lw, lh) = (label.width() as i32, label.height() as i32);
            let gap = mark_w + (6.0 * sc) as i32;
            let mut ly = sel.y - lh - gap;
            if ly < 0 {
                ly = sel.y + gap;
            }
            let lx = sel.x.max(0).min(s.size.0 - lw);
            if draw {
                blend_pixmap(dc, &label, lx, ly);
            }
            regions.push(IRect { x: lx, y: ly, w: lw, h: lh });
        }
    }

    // The mode bar, with room for its shadow.
    let (bx, by) = bar_origin(s);
    if draw {
        draw_bar(s, dc, bx, by);
    }
    let m = s.bar.margin;
    regions.push(IRect { x: bx - m, y: by - m, w: s.bar.w + 2 * m, h: s.bar.h + 2 * m });

    if s.magnifier {
        let mon = cursor_monitor_rect(s);
        let cells = 15;
        let zoom = (8.0 * sc).round() as i32;
        let size = cells * zoom;
        let off = (24.0 * sc) as i32;
        let (cx, cy) = s.cur;
        let mut mx = cx + off;
        let mut my = cy + off;
        if mx + size > mon.right() {
            mx = cx - off - size;
        }
        if my + size + (30.0 * sc) as i32 > mon.bottom() {
            my = cy - off - size - (30.0 * sc) as i32;
        }
        let frame = IRect { x: mx - 2, y: my - 2, w: size + 4, h: size + 4 };
        if draw {
            // Rounded like the rest of the interface. GDI clips the picture without
            // anti-aliasing, so a smooth rim in the accent color is drawn over its edge.
            let rad = 2 * (theme::radius(120.0) as f32 * sc).round() as i32;
            let brush = CreateSolidBrush(PANEL);
            let pen = CreatePen(PS_SOLID, 1, PANEL);
            let ob = SelectObject(dc, brush);
            let op = SelectObject(dc, pen);
            RoundRect(dc, frame.x + 1, frame.y + 1, frame.right() - 1, frame.bottom() - 1, rad, rad);
            SelectObject(dc, ob);
            SelectObject(dc, op);
            DeleteObject(brush);
            DeleteObject(pen);
            let clip = CreateRoundRectRgn(mx, my, mx + size + 1, my + size + 1, rad - 4, rad - 4);
            SelectClipRgn(dc, clip);
            SetStretchBltMode(dc, COLORONCOLOR);
            StretchBlt(dc, mx, my, size, size, s.bright.dc, cx - cells / 2, cy - cells / 2, cells, cells, SRCCOPY);
            let mid = IRect { x: mx + (cells / 2) * zoom, y: my + (cells / 2) * zoom, w: zoom, h: zoom };
            let pen = CreatePen(PS_SOLID, 1, ACCENT);
            let op = SelectObject(dc, pen);
            let ob = SelectObject(dc, GetStockObject(NULL_BRUSH));
            windows_sys::Win32::Graphics::Gdi::Rectangle(dc, mid.x, mid.y, mid.right(), mid.bottom());
            SelectObject(dc, op);
            SelectObject(dc, ob);
            DeleteObject(pen);
            SelectClipRgn(dc, std::ptr::null_mut());
            DeleteObject(clip);
            let rim_w = (2.5 * sc).max(2.0);
            if let Some(rim) = capture_bar::rim(frame.w, frame.h, rad as f32 / 2.0, theme::ACCENT, rim_w) {
                blend_pixmap(dc, &rim, frame.x, frame.y);
            }
        }
        regions.push(frame);
        // The colour of the pixel under the mouse next to its position; C copies it.
        let hex = pixel_hex(s, cx, cy);
        let coords = match (&s.copied_color, &hex) {
            (Some(c), Some(h)) if c == h => tf("{0} copied", &[h]),
            // Says how to copy it, or nobody finds out.
            (_, Some(h)) => {
                format!("{}, {}  \u{b7}  {h}  ({})", cx + s.origin.0, cy + s.origin.1, t("Press C to copy HEX"))
            }
            _ => format!("{}, {}", cx + s.origin.0, cy + s.origin.1),
        };
        if let Some(label) = capture_bar::label(&coords, DARK.panel, Some(DARK.border), DARK.muted, sc, fonts) {
            let (lx, ly) = (mx, my + size + (6.0 * sc) as i32);
            if draw {
                blend_pixmap(dc, &label, lx, ly);
            }
            regions.push(IRect { x: lx, y: ly, w: label.width() as i32, h: label.height() as i32 });
        }
    }
    regions
}

/// `#RRGGBB` of the frozen screen at `(x, y)` (client coordinates).
unsafe fn pixel_hex(s: &State, x: i32, y: i32) -> Option<String> {
    let c = GetPixel(s.bright.dc, x, y);
    // CLR_INVALID: outside the bitmap.
    if c == 0xFFFF_FFFF {
        return None;
    }
    Some(format!("#{:02X}{:02X}{:02X}", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF))
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    with_state(|s| {
        let p = ps.rcPaint;
        let (w, h) = (p.right - p.left, p.bottom - p.top);
        let back = s.back.dc;
        BitBlt(back, p.left, p.top, w, h, s.dim.dc, p.left, p.top, SRCCOPY);
        // Text mode: the text that was read lights up on the dimmed screen.
        if let (Mode::Text, TextState::Ready(page)) = (s.mode, &s.text) {
            let paint_rect = IRect::from_ltrb(p.left, p.top, p.right, p.bottom);
            let pad = (2.0 * s.scale).round() as i32;
            for line in &page.lines {
                let r = line.rect();
                let r = IRect::from_ltrb(
                    r.x.floor() as i32 - pad,
                    r.y.floor() as i32 - pad,
                    r.right().ceil() as i32 + pad,
                    r.bottom().ceil() as i32 + pad,
                )
                .intersect(&paint_rect);
                if !r.is_empty() {
                    BitBlt(back, r.x, r.y, r.w, r.h, s.bright.dc, r.x, r.y, SRCCOPY);
                }
            }
        }
        decorations(s, back, true);
        BitBlt(hdc, p.left, p.top, w, h, back, p.left, p.top, SRCCOPY);
    });
    EndPaint(hwnd, &ps);
}

/// Invalidates the old and new decoration areas only (keeps 4K/multi-monitor smooth).
fn refresh(hwnd: HWND) {
    let all = with_state(|s| std::mem::take(&mut s.redraw_all)).unwrap_or(false);
    if all {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
    let regions = with_state(|s| {
        let new = unsafe { decorations(s, s.back.dc, false) };
        let mut all = std::mem::replace(&mut s.dirty, new.clone());
        all.extend(new);
        all
    })
    .unwrap_or_default();
    for r in regions {
        let rc = RECT { left: r.x - 4, top: r.y - 4, right: r.right() + 4, bottom: r.bottom() + 4 };
        unsafe {
            InvalidateRect(hwnd, &rc, 0);
        }
    }
}

/// Switches mode: the selection follows (this screen, all screens, ...) and the mode bar
/// shows the new mode.
fn set_mode(s: &mut State, mode: Mode) {
    if s.mode != mode {
        // The lit-up text comes and goes with text mode.
        s.redraw_all = s.mode == Mode::Text || mode == Mode::Text;
        s.mode = mode;
        s.bar = capture_bar::Layout::build(mode, s.scale, capture_bar::fonts(), s.bar.compact);
        if mode == Mode::Text {
            start_reading(s);
        }
        // A kept selection stays in the modes that take an area; a recording keeps the part
        // on one monitor.
        if !adjustable(mode) {
            s.pinned = None;
            s.edit = None;
        } else if let Some(p) = s.pinned {
            let r = p.intersect(&room_for(s, p));
            s.pinned = (!r.is_empty()).then_some(r);
        }
    }
    update_hover(s);
}

/// Whether a selection just made stays on the screen to adjust, instead of being captured:
/// with the setting on (Shift: not this time), with Shift when it is off, and always once a
/// selection was kept this time. Never a click on a QR code, and only in the area modes.
fn keep(s: &State, sel: Option<IRect>) -> bool {
    let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
    let qr_click = s.qr_hover.is_some() && !s.dragging;
    adjustable(s.mode) && sel.is_some_and(|r| !r.is_empty()) && !qr_click && (s.keeping || s.adjust != shift)
}

fn finish(s: &mut State, rect: Option<IRect>) {
    // A click (not a drag) on a QR code copies what it says, or with Ctrl opens its link.
    if let Some(i) = s.qr_hover.filter(|_| !s.dragging && rect.is_some() && rect == s.hover) {
        let content = s.qr[i].1.clone();
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        let open = ctrl && crate::qr::is_web_link(&content);
        let r = s.qr[i].0;
        s.result = Some(Some(Outcome {
            rect: IRect { x: r.x + s.origin.0, y: r.y + s.origin.1, ..r },
            scroll: false,
            text: None,
            qr: Some((content, open)),
            record: false,
        }));
        return;
    }
    if s.mode == Mode::Text {
        let Some(r) = rect.filter(|r| !r.is_empty()) else {
            s.result = Some(None);
            return;
        };
        // A click on text (not a drag) copies the lines it points at.
        let lines = if !s.dragging && Some(r) == s.hover { s.text_hover.clone() } else { None };
        return finish_text(s, r, lines);
    }
    s.result = Some(rect.filter(|r| !r.is_empty()).map(|r| Outcome {
        rect: IRect { x: r.x + s.origin.0, y: r.y + s.origin.1, ..r },
        scroll: s.mode == Mode::Scroll,
        text: None,
        qr: None,
        record: s.mode == Mode::Record,
    }));
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => 0, // keep covering the whole virtual screen, never rescale
        TEXT_READ_MSG => {
            with_state(text_read);
            refresh(hwnd);
            0
        }
        QR_READ_MSG => {
            with_state(qr_read);
            refresh(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lp);
            with_state(|s| {
                s.cur = (x, y);
                if s.bar_grab.is_some() {
                    drag_bar(s, x, y);
                    s.bar_hover = Some(Hit::Grip);
                } else if let Some(mut e) = s.edit {
                    // Moving starts after a few pixels, so a click inside still captures.
                    if e.grab != Grab::Move || (x - e.from.0).abs() > 3 || (y - e.from.1).abs() > 3 {
                        e.moved = true;
                    }
                    if e.moved {
                        s.pinned = Some(edited(s, &e, x, y));
                    }
                    s.edit = Some(e);
                    s.bar_hover = None;
                } else if let Some((px, py)) = s.press {
                    if !s.dragging && ((x - px).abs() > 3 || (y - py).abs() > 3) {
                        s.dragging = true;
                    }
                    s.bar_hover = None;
                } else {
                    update_hover(s);
                    s.bar_hover = bar_at(s, x, y).flatten();
                }
            });
            refresh(hwnd);
            0
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            // An arrow over the mode bar (it has buttons), the cross hair everywhere else.
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let cursor = with_state(|s| {
                if s.waiting.is_some() {
                    return IDC_WAIT;
                }
                if s.bar_grab.is_some() {
                    return IDC_SIZEALL;
                }
                if let Some(e) = s.edit {
                    return grab_cursor(e.grab);
                }
                match if s.press.is_none() { bar_at(s, pt.x - s.origin.0, pt.y - s.origin.1) } else { None } {
                    Some(Some(Hit::Grip)) => IDC_SIZEALL,
                    Some(_) => IDC_ARROW,
                    // A hand over a QR code: a click copies it.
                    None if (s.qr_hover.is_some() || s.table_hover.is_some()) && !s.dragging => IDC_HAND,
                    None if s.press.is_none() => {
                        pin_hit(s, pt.x - s.origin.0, pt.y - s.origin.1).map_or(IDC_CROSS, grab_cursor)
                    }
                    None => IDC_CROSS,
                }
            })
            .unwrap_or(IDC_CROSS);
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            1
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lp);
            // Waiting for the text of a pick: only Esc or a right-click (cancel) count now.
            if with_state(|s| s.waiting.is_some()).unwrap_or(false) {
                return 0;
            }
            // A click on the mode bar switches modes (or cancels) and never starts a capture;
            // on the grip it picks the bar up.
            let capture = with_state(|s| match bar_at(s, x, y) {
                Some(hit) => {
                    match hit {
                        Some(Hit::Mode(m)) => set_mode(s, m),
                        Some(Hit::Close) => s.result = Some(None),
                        Some(Hit::Grip) => {
                            let (bx, by) = bar_origin(s);
                            s.bar_grab = Some((x - bx, y - by));
                            s.bar_hover = Some(Hit::Grip);
                        }
                        None => {}
                    }
                    s.bar_grab.is_some()
                }
                None => {
                    if let (Some(grab), Some(rect)) = (pin_hit(s, x, y), s.pinned) {
                        s.edit = Some(Edit { grab, from: (x, y), rect, moved: false });
                    } else {
                        // Away from a kept selection: a new one (a drag, or the window here).
                        if s.pinned.take().is_some() {
                            s.cur = (x, y);
                            update_hover(s);
                        }
                        s.press = Some((x, y));
                        s.dragging = false;
                    }
                    true
                }
            });
            // Hold on to the mouse for a capture drag and for a bar drag, so both carry on
            // when the pointer leaves the window.
            if capture == Some(true) {
                SetCapture(hwnd);
            }
            refresh(hwnd);
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            with_state(|s| {
                if s.bar_grab.take().is_some() {
                    // Let go of the bar; it stays where it is.
                    let (x, y) = s.cur;
                    s.bar_hover = bar_at(s, x, y).flatten();
                } else if let Some(e) = s.edit.take() {
                    // A click inside the kept selection captures it.
                    if e.grab == Grab::Move && !e.moved {
                        let sel = s.pinned;
                        finish(s, sel);
                    }
                } else if s.press.is_some() {
                    let sel = selection(s);
                    if keep(s, sel) {
                        s.pinned = sel;
                        s.keeping = true;
                        s.qr_hover = None;
                        s.table_hover = None;
                        s.press = None;
                        s.dragging = false;
                    } else {
                        finish(s, sel);
                    }
                }
            });
            // A text pick may wait for the reading: show that.
            refresh(hwnd);
            0
        }
        WM_RBUTTONUP => {
            with_state(|s| s.result = Some(None));
            0
        }
        WM_KEYDOWN => {
            let vk = wp as u32;
            let mut nudge = None;
            let waiting = with_state(|s| s.waiting.is_some()).unwrap_or(false);
            if waiting && vk != 0x1B {
                return 0;
            }
            with_state(|s| match vk {
                0x1B => s.result = Some(None), // Esc
                0x0D => {
                    let sel = selection(s);
                    finish(s, sel)
                }
                0x46 => {
                    let m = cursor_monitor_rect(s);
                    finish(s, Some(m))
                }
                // L: the area of the last screenshot, as a picture.
                0x4C if matches!(s.mode, Mode::Region | Mode::Screen | Mode::AllScreens) => {
                    if let Some(r) = s.last {
                        s.pinned = None;
                        finish(s, Some(r))
                    }
                }
                // All screens: not for a recording, which covers one monitor.
                0x41 if s.mode != Mode::Record => {
                    let all = client_bounds(s);
                    finish(s, Some(all))
                }
                0x53 => {
                    let next = if s.mode == Mode::Scroll { Mode::Region } else { Mode::Scroll };
                    set_mode(s, next);
                }
                0x54 => {
                    let next = if s.mode == Mode::Text { Mode::Region } else { Mode::Text };
                    set_mode(s, next);
                }
                0x52 => {
                    let next = if s.mode == Mode::Record { Mode::Region } else { Mode::Record };
                    set_mode(s, next);
                }
                // W: back to region / window from any mode.
                0x57 => set_mode(s, Mode::Region),
                // C: copy the colour under the mouse (with the loupe on), as #RRGGBB.
                0x43 if s.magnifier => {
                    let (x, y) = s.cur;
                    if let Some(hex) = unsafe { pixel_hex(s, x, y) } {
                        if crate::imageio::copy_text_to_clipboard(&hex).is_ok() {
                            s.copied_color = Some(hex);
                            s.redraw_all = true;
                        }
                    }
                }
                // Space: next mode. Ignore auto-repeat so holding it down does not spin through.
                0x20 if lp & (1 << 30) == 0 => set_mode(s, s.mode.next()),
                0x11 => update_hover(s), // Ctrl pressed: inner panes, or a paragraph of text
                0x25..=0x28 => {
                    let d = [(-1, 0), (0, -1), (1, 0), (0, 1)][(vk - 0x25) as usize];
                    if s.pinned.is_some() && s.edit.is_none() && s.press.is_none() {
                        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                        nudge_pinned(s, d.0, d.1, shift);
                    } else {
                        nudge = Some(d);
                    }
                }
                _ => {}
            });
            if let Some((dx, dy)) = nudge {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetCursorPos(pt.x + dx, pt.y + dy);
            }
            refresh(hwnd);
            0
        }
        WM_KEYUP => {
            if wp as u32 == 0x11 {
                with_state(|s| update_hover(s));
                refresh(hwnd);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
