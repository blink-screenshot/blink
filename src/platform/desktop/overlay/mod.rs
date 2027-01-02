//! The capture overlay on macOS and Linux: a window over every screen that shows the frozen
//! picture of that screen, with the selection, the mode bar and the magnifier on top.
//!
//! `state` holds the behaviour and `paint` the drawing (both without a window system, and
//! tested); this file is the windows, the mouse and the keyboard.

mod paint;
mod state;

pub use state::{Options, Outcome};

use super::desk::{Desk, IRect, Win};
use super::sys;
use crate::capture_bar::Mode;
use crate::ocr::{OcrError, Page};
use paint::Pane;
use state::{Cursor, Grab, Key, Mods, State};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{Key as WKey, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Window, WindowId};

/// From the threads that read the screens.
enum Ready {
    Text(Result<Page, OcrError>),
    Qr(Vec<(IRect, String)>),
}

struct View {
    window: Rc<Window>,
    surface: softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>,
    pane: Pane,
    /// For a window that is not exactly as big as the picture of its screen.
    scratch: Vec<u32>,
    focused: bool,
}

struct App {
    state: State,
    views: Vec<View>,
    proxy: EventLoopProxy<Ready>,
    error: Option<String>,
    guard: Option<sys::OverlayGuard>,
}

/// Shows the overlay until the user selects or cancels. `cur`: where the mouse is.
pub fn select(
    desk: Arc<Desk>,
    windows: Vec<Win>,
    mode: Mode,
    opts: &Options,
    cur: (i32, i32),
) -> Result<Option<Outcome>, String> {
    let mut builder = EventLoop::<Ready>::with_user_event();
    sys::overlay_event_loop(&mut builder);
    let event_loop = builder.build().map_err(|e| e.to_string())?;
    let proxy = event_loop.create_proxy();
    find_qr(desk.clone(), proxy.clone());
    let state = State::new(desk, windows, mode, opts, cur);
    let mut app = App { state, views: Vec::new(), proxy, error: None, guard: None };
    app.start_reading();
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(app.state.result.flatten()),
    }
}

/// Searches every screen for QR codes on a thread of its own.
fn find_qr(desk: Arc<Desk>, proxy: EventLoopProxy<Ready>) {
    std::thread::spawn(move || {
        let mut found = Vec::new();
        for s in &desk.screens {
            let r = s.place.rect;
            let gray = crate::qr::luma(&bgra(&s.img));
            for c in crate::qr::find_luma(&gray, r.w as usize, r.h as usize) {
                let (x, y, w, h) = c.rect;
                found.push((IRect { x: x + r.x, y: y + r.y, w, h }, c.content));
            }
        }
        if !found.is_empty() {
            proxy.send_event(Ready::Qr(found)).ok();
        }
    });
}

fn bgra(img: &image::RgbaImage) -> Vec<u8> {
    let mut v = img.as_raw().clone();
    for p in v.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    v
}

impl App {
    /// Reads the text on every screen once text mode asks for it.
    fn start_reading(&mut self) {
        if !std::mem::take(&mut self.state.want_text) {
            return;
        }
        let (desk, proxy) = (self.state.desk.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let read = || -> Result<Page, OcrError> {
                let engine = crate::platform::ocr_engine()?;
                let mut page = Page::default();
                for s in &desk.screens {
                    let r = s.place.rect;
                    let mut part = crate::ocr::read_with(engine.as_ref(), &bgra(&s.img), r.w as u32, r.h as u32)?;
                    part.translate(r.x as f32, r.y as f32);
                    page.append(part);
                }
                Ok(page)
            };
            proxy.send_event(Ready::Text(read())).ok();
        });
    }

    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let context = softbuffer::Context::new(el.owned_display_handle()).map_err(|e| e.to_string())?;
        for s in &self.state.desk.screens {
            let attrs = Window::default_attributes().with_title("Blink").with_decorations(false);
            let window =
                Rc::new(el.create_window(sys::overlay_window(attrs, &s.place, el)).map_err(|e| e.to_string())?);
            let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
            self.views.push(View { window, surface, pane: Pane::new(s), scratch: Vec::new(), focused: false });
        }
        let first = self.state.desk.screen_at(self.state.cur.0, self.state.cur.1);
        let windows: Vec<&Window> = self.views.iter().map(|v| v.window.as_ref()).collect();
        self.guard = Some(sys::overlay_shown(&windows, &self.state.desk, first));
        Ok(())
    }

    /// After anything happened: closes, or shows the new state.
    fn update(&mut self, el: &ActiveEventLoop) {
        self.start_reading();
        if let Some(hex) = self.state.copy_color.take() {
            crate::imageio::copy_text_to_clipboard(&hex).ok();
        }
        if self.state.result.is_some() {
            // Off the screen before the rest of the work (saving, encoding) starts.
            self.guard = None;
            self.views.clear();
            el.exit();
            return;
        }
        let icon = match self.state.cursor() {
            Cursor::Cross => CursorIcon::Crosshair,
            Cursor::Arrow => CursorIcon::Default,
            Cursor::Hand => CursorIcon::Pointer,
            Cursor::Wait => CursorIcon::Wait,
            Cursor::Grab(Grab::Move) => CursorIcon::Move,
            Cursor::Grab(Grab::Edge(-1, -1) | Grab::Edge(1, 1)) => CursorIcon::NwseResize,
            Cursor::Grab(Grab::Edge(1, -1) | Grab::Edge(-1, 1)) => CursorIcon::NeswResize,
            Cursor::Grab(Grab::Edge(_, 0)) => CursorIcon::EwResize,
            Cursor::Grab(Grab::Edge(_, _)) => CursorIcon::NsResize,
        };
        for v in &self.views {
            v.window.set_cursor(icon);
            v.window.request_redraw();
        }
    }

    fn mouse_at(&mut self, view: usize, p: PhysicalPosition<f64>) {
        let v = &self.views[view];
        let size = v.window.inner_size();
        let r = v.pane.rect;
        let (fx, fy) = (r.w as f64 / size.width.max(1) as f64, r.h as f64 / size.height.max(1) as f64);
        let b = self.state.desk.bounds();
        let x = (r.x as f64 + p.x * fx).floor() as i32;
        let y = (r.y as f64 + p.y * fy).floor() as i32;
        self.state.mouse_moved(x.clamp(b.x, b.right() - 1), y.clamp(b.y, b.bottom() - 1));
    }
}

impl View {
    fn draw(&mut self, state: &State) -> Result<(), softbuffer::SoftBufferError> {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()) };
        self.surface.resize(w, h)?;
        let mut buf = self.surface.buffer_mut()?;
        let (pw, ph) = (self.pane.rect.w as usize, self.pane.rect.h as usize);
        let (w, h) = (w.get() as usize, h.get() as usize);
        if (w, h) == (pw, ph) {
            self.pane.draw(state, &mut buf);
        } else {
            self.scratch.resize(pw * ph, 0);
            self.pane.draw(state, &mut self.scratch);
            for (y, row) in buf.chunks_exact_mut(w).enumerate() {
                let src = &self.scratch[y * ph / h * pw..][..pw];
                for (x, d) in row.iter_mut().enumerate() {
                    *d = src[x * pw / w];
                }
            }
        }
        self.window.pre_present_notify();
        buf.present()
    }
}

impl ApplicationHandler<Ready> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.views.is_empty() {
            if let Err(e) = self.open(el) {
                self.error = Some(e);
                self.views.clear();
                el.exit();
                return;
            }
            self.update(el);
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ready: Ready) {
        match ready {
            Ready::Text(r) => self.state.text_read(r),
            Ready::Qr(found) => self.state.qr_read(found),
        }
        self.update(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(i) = self.views.iter().position(|v| v.window.id() == id) else { return };
        match event {
            WindowEvent::RedrawRequested => {
                let v = &mut self.views[i];
                if let Err(e) = v.draw(&self.state) {
                    self.error = Some(e.to_string());
                    self.state.cancel();
                    self.update(el);
                    return;
                }
                if let Some(g) = &mut self.guard {
                    g.drawn(self.views.iter().any(|v| v.focused));
                }
                return;
            }
            // Wayland only says how large a full screen is after the first picture.
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {}
            WindowEvent::Focused(on) => self.views[i].focused = on,
            WindowEvent::CloseRequested => self.state.cancel(),
            WindowEvent::ModifiersChanged(m) => {
                let m = m.state();
                let cmd = if cfg!(target_os = "macos") { m.super_key() } else { m.control_key() };
                self.state.set_mods(Mods { cmd, shift: m.shift_key() });
            }
            WindowEvent::CursorMoved { position, .. } => self.mouse_at(i, position),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => self.state.mouse_down(),
                ElementState::Released => self.state.mouse_up(),
            },
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                self.state.cancel()
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let Some(key) = key_of(&event.logical_key, event.physical_key) else { return };
                if let Some((dx, dy)) = self.state.key(key, event.repeat) {
                    let (x, y) = (self.state.cur.0 + dx, self.state.cur.1 + dy);
                    self.state.mouse_moved(x, y);
                    // The system's pointer follows, where an app may move it (not on Wayland).
                    let v = &self.views[self.state.desk.screen_at(x, y)];
                    let at = ((x - v.pane.rect.x) as f64 + 0.5, (y - v.pane.rect.y) as f64 + 0.5);
                    v.window.set_cursor_position(PhysicalPosition::new(at.0, at.1)).ok();
                }
            }
            _ => return,
        }
        self.update(el);
    }
}

/// The key, by what it types; on a keyboard without Latin letters by where it is.
fn key_of(logical: &WKey, physical: PhysicalKey) -> Option<Key> {
    match logical {
        WKey::Named(NamedKey::Escape) => return Some(Key::Esc),
        WKey::Named(NamedKey::Enter) => return Some(Key::Enter),
        WKey::Named(NamedKey::Space) => return Some(Key::Space),
        WKey::Named(NamedKey::ArrowLeft) => return Some(Key::Arrow(-1, 0)),
        WKey::Named(NamedKey::ArrowRight) => return Some(Key::Arrow(1, 0)),
        WKey::Named(NamedKey::ArrowUp) => return Some(Key::Arrow(0, -1)),
        WKey::Named(NamedKey::ArrowDown) => return Some(Key::Arrow(0, 1)),
        WKey::Character(s) => {
            let c = s.chars().next()?.to_ascii_lowercase();
            if c == ' ' {
                return Some(Key::Space);
            }
            if c.is_ascii() {
                return Some(Key::Char(c));
            }
        }
        _ => {}
    }
    let PhysicalKey::Code(code) = physical else { return None };
    Some(Key::Char(match code {
        KeyCode::KeyF => 'f',
        KeyCode::KeyA => 'a',
        KeyCode::KeyL => 'l',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyW => 'w',
        KeyCode::KeyC => 'c',
        _ => return None,
    }))
}
