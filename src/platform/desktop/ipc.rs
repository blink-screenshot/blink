//! How other Blink processes reach the one with the tray icon: a socket only this user can
//! open, one line of text per request, answered with "ok".

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

fn file(name: &str) -> PathBuf {
    // The system's folder for sockets of this session; it is private to the user.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_absolute() && d.is_dir());
    dir.unwrap_or_else(super::private_dir).join(name)
}

/// The one running tray process: holds the lock for as long as it lives.
pub struct Server {
    _lock: File,
    listener: UnixListener,
}

/// Becomes the tray process. `None`: another one runs already.
pub fn claim() -> Result<Option<Server>, String> {
    let path = file("blink.lock");
    let lock = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
    }
    // Left behind by a process that was killed.
    let sock = file("blink.sock");
    std::fs::remove_file(&sock).ok();
    let listener = UnixListener::bind(&sock).map_err(|e| format!("{}: {e}", sock.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600)).ok();
    Ok(Some(Server { _lock: lock, listener }))
}

impl Server {
    /// Handles requests on a thread, until the process ends.
    pub fn listen(self, mut on: impl FnMut(&str) + Send + 'static) {
        std::thread::spawn(move || {
            for stream in self.listener.incoming().flatten() {
                stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut line = String::new();
                let mut r = BufReader::new(&stream);
                if r.read_line(&mut line).is_ok() && !line.is_empty() {
                    (&stream).write_all(b"ok\n").ok();
                    on(line.trim());
                }
            }
        });
    }
}

/// Sends a request to the tray process; whether it was there to take it.
pub fn send(request: &str) -> bool {
    let Ok(mut s) = UnixStream::connect(file("blink.sock")) else { return false };
    s.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let mut answer = String::new();
    writeln!(s, "{request}").is_ok() && BufReader::new(s).read_line(&mut answer).is_ok() && answer.trim() == "ok"
}

/// Held during one capture, so a second hotkey press does nothing. `None`: one is running.
pub fn capture_lock() -> Option<File> {
    let f = File::create(file("blink-capture.lock")).ok()?;
    f.try_lock().ok().map(|()| f)
}
