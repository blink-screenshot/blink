//! macOS and Linux. What both share is in this folder; `sys` is the part that talks to the
//! system (`mac` or `linux`).
//!
//! * `Blink` (the *resident*, `resident.rs`): the tray icon and the hotkeys. It stays small: it
//!   starts another Blink process for everything else.
//! * `Blink --shoot <kind>` (`shoot.rs`): one capture, from freezing the screen to the editor,
//!   the clipboard or the file. The overlay for it is in `overlay/`.
//! * `Blink --notice` (`notice.rs`): a notification with its buttons.
//! * `Blink --popup` (`popup.rs`): the small menus at the mouse pointer.
//! * `Blink --hold-clipboard` (`linux/clip.rs`): keeps what was copied available (Linux).

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod desk;
mod ipc;
mod notice;
mod overlay;
mod popup;
mod resident;
mod shoot;

#[cfg(not(target_os = "macos"))]
#[path = "linux/mod.rs"]
mod sys;
#[cfg(target_os = "macos")]
#[path = "mac/mod.rs"]
mod sys;

use super::{CaptureKind, MonitorInfo};
use notice::Notice;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use resident::run_resident;
#[cfg(not(target_os = "macos"))]
pub use sys::{copy_extract, copy_image, copy_text};
pub use sys::{install_update, ocr_engine, screen_access, update_target, window_id, window_setup, ScreenAccess};
pub use sys::{open_screen_access, set_opacity as set_window_opacity};

#[cfg_attr(test, allow(unused_imports))]
pub use sys::system_caps;
#[cfg(target_os = "macos")]
pub use sys::window_keys;

pub fn init_process() {
    sys::init_process();
}

/// The commands other Blink processes of this folder start. `None`: not one of them.
pub fn helper(args: &[String]) -> Option<Result<(), String>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0)? {
        "--shoot" => Some(shoot::run(CaptureKind::parse(arg(1))?, args.iter().any(|a| a == "--from-menu"))),
        "--notice" => {
            // Not as an error for the user: that would be another notice, which fails as well.
            if let Err(e) = notice::run(arg(1)?) {
                eprintln!("Blink: notice: {e}");
            }
            Some(Ok(()))
        }
        "--popup" => Some(popup::run(arg(1)?)),
        "--history-copy" => Some(shoot::from_history(arg(1)?.parse().ok()?)),
        // For the packages: closes the tray icon before it is replaced or removed.
        "--quit" => {
            ipc::send("quit");
            Some(Ok(()))
        }
        other => sys::helper(other, args),
    }
}

/// This program. After an update put another file in its place, Linux calls the old one
/// "(deleted)": the new one at the same place is meant.
fn own_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = exe.to_string_lossy();
    match name.strip_suffix(" (deleted)") {
        Some(now) if Path::new(now).is_file() => Some(now.into()),
        _ => Some(exe),
    }
}

/// Starts another Blink process. Its end is waited for on a thread, so it leaves no zombie.
fn spawn_self<S: AsRef<std::ffi::OsStr>>(args: &[S]) {
    let Some(exe) = own_exe() else { return };
    if let Ok(mut child) = Command::new(exe).args(args).stdin(Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// Where the hand-off files between Blink processes go. Not the shared temporary folder:
/// other users of the computer can read that one.
pub fn private_dir() -> PathBuf {
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("Blink");
    make_private(&dir);
    dir
}

/// Makes `dir` if needed, readable by this user only.
pub fn make_private(dir: &Path) {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).ok();
    if std::fs::metadata(dir).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).ok();
    }
}

pub fn show_error(title: &str, msg: &str) {
    eprintln!("{title}: {msg}");
    Notice::warning(title, msg).show();
}

/// Tells the user a screenshot was saved; a click opens its folder.
pub fn notify_saved(path: &Path) {
    Notice::saved(path).show();
}

pub fn notify_resident_reload() {
    ipc::send("reload");
}

pub fn resident_running() -> bool {
    ipc::send("ping")
}

/// Starts the tray process, for a window that needs it.
pub fn request_capture(kind: CaptureKind) -> bool {
    ipc::send(&format!("capture {}", kind.name()))
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    sys::set_autostart(enabled)
}

// ---- screens ------------------------------------------------------------------------------

fn monitor(p: &desk::Place) -> MonitorInfo {
    MonitorInfo {
        work_left: p.work.x,
        work_top: p.work.y,
        work_width: p.work.w,
        work_height: p.work.h,
        scale: p.scale.max(0.5),
    }
}

/// The screen the mouse is on. Where the system does not say where the mouse is (Wayland), the
/// smallest one, so a window made to fit it fits everywhere.
pub fn cursor_monitor() -> Option<MonitorInfo> {
    let places = sys::places().ok()?;
    let found = match sys::cursor(&places) {
        Some((x, y)) => places.iter().find(|p| p.rect.contains(x, y)),
        None => None,
    };
    let area = |p: &&desk::Place| (p.work.w as f32 / p.scale) as i64 * (p.work.h as f32 / p.scale) as i64;
    found.or_else(|| places.iter().min_by_key(area)).map(monitor)
}

pub fn monitor_info_at(x: i32, y: i32) -> Option<MonitorInfo> {
    sys::places().ok()?.iter().find(|p| p.rect.contains(x, y)).map(monitor)
}

/// The window of a pin: where it goes, and above the others.
pub fn pin_window(options: &mut eframe::NativeOptions, at: Option<(i32, i32)>, size: eframe::egui::Vec2, bar: f32) {
    sys::small_window(options);
    if let Some(p) = at.and_then(|at| pin_position(at, size, bar)) {
        options.viewport.position = Some(p);
    }
}

/// Where a pin of a screenshot taken at `at` goes, in the points windows are placed in, so the
/// pin covers that spot. `bar`: the height of the bar above the picture, in points.
fn pin_position(at: (i32, i32), size: eframe::egui::Vec2, bar: f32) -> Option<eframe::egui::Pos2> {
    let places = sys::places().ok()?;
    let p = places.iter().find(|p| p.rect.contains(at.0, at.1))?;
    let (x, y) = sys::to_points(p, at.0, at.1);
    let (l, t) = sys::to_points(p, p.work.x, p.work.y);
    let (r, b) = sys::to_points(p, p.work.right(), p.work.bottom());
    let fit = |v: f32, lo: f32, hi: f32| v.min(hi).max(lo);
    Some(eframe::egui::pos2(fit(x, l, r - size.x), fit(y - bar, t, b - size.y)))
}

// ---- folders and links ----------------------------------------------------------------------

pub fn open_folder(path: &Path) {
    sys::open(path.as_os_str());
}

pub fn open_folder_newest(dir: &Path) {
    match crate::naming::newest_file(dir) {
        Some(file) => show_in_folder(&file),
        None => {
            std::fs::create_dir_all(dir).ok();
            open_folder(dir)
        }
    }
}

/// Opens the folder of `file` with the file selected.
pub fn show_in_folder(file: &Path) {
    sys::show_in_folder(file);
}

/// Opens a web link in the browser. Only call it with links checked by `qr::is_web_link`.
fn open_url(url: &str) {
    sys::open(url.as_ref());
}

pub fn system_uses_light_theme() -> bool {
    sys::uses_light_theme()
}

// ---- what only Windows has --------------------------------------------------------------------

/// There is no tray that shows pins itself: the caller opens a window for it.
pub fn pin_in_resident(_path: &Path, _at: Option<(i32, i32)>, _meta: &crate::naming::Meta) -> bool {
    false
}

pub fn print_screen_opens_snipping() -> bool {
    false
}

pub fn open_keyboard_settings() {
    sys::open_keyboard_settings();
}

/// Where text recognition languages are added.
pub fn open_language_settings() {
    sys::open_language_settings();
}

/// Dragging a screenshot into another app.
pub fn drag_file(_img: &image::RgbaImage, _name: &str) -> Option<PathBuf> {
    None
}

pub fn drag_out_file(_file: PathBuf) -> std::sync::mpsc::Receiver<Result<bool, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(Ok(false));
    rx
}

// ---- the internet ----------------------------------------------------------------------------

/// Downloads with the `curl` command: every Mac has it, and the packages for Linux ask for it.
pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    body: &mut dyn FnMut(&[u8], Option<u64>) -> bool,
) -> Result<u16, String> {
    use std::io::Read;
    let mut cmd = Command::new("curl");
    // The status goes to stderr, after the body on stdout.
    cmd.args(["-sS", "-L", "--max-redirs", "5", "--proto", "=https", "--proto-redir", "=https"]);
    cmd.args(["--connect-timeout", "20", "--speed-limit", "200", "--speed-time", "60", "-w", "%{stderr}%{http_code}"]);
    cmd.args(["-A", concat!("Blink-Updater/", env!("CARGO_PKG_VERSION"))]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.arg("--").arg(url).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    let mut out = child.stdout.take().ok_or("curl")?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = out.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if !body(&buf[..n], None) {
            child.kill().ok();
            child.wait().ok();
            return Ok(200);
        }
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&done.stderr).trim().to_string();
    // The last three characters are the status (000: there was no answer).
    let (msg, status) = said.split_at(said.char_indices().rev().nth(2).map_or(0, |(i, _)| i));
    match status.parse::<u16>() {
        Ok(s) if s > 0 && done.status.success() => Ok(s),
        _ => Err(if msg.trim().is_empty() { said.clone() } else { msg.trim().to_string() }),
    }
}

// ---- screen recording (Windows only) -----------------------------------------------------------

const NO_RECORDING: &str = "Screen recording only works on Windows.";

pub fn run_recorder(_dir: &Path) -> Result<(), String> {
    Err(NO_RECORDING.into())
}

pub fn record_test() -> Result<(), String> {
    Err(NO_RECORDING.into())
}

pub fn open_video(
    _path: &Path,
    _size: Option<(u32, u32)>,
) -> Result<Box<dyn crate::rec::export::VideoSource + Send>, String> {
    Err(NO_RECORDING.into())
}

pub fn export_recording(
    _dir: &Path,
    _path: &Path,
    _format: crate::config::VideoFormat,
    _overlays: crate::rec::compose::Overlays,
    _trim: crate::rec::export::Trim,
    _gif_max_width: u32,
    _progress: &mut dyn FnMut(f32) -> bool,
) -> Result<u64, String> {
    Err(NO_RECORDING.into())
}

pub fn export_gif(_dir: &Path) -> Result<(), String> {
    Err(NO_RECORDING.into())
}

pub fn copy_files(_paths: &[PathBuf]) -> Result<(), String> {
    Err(NO_RECORDING.into())
}
