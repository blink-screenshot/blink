//! Dragging a screenshot out of Blink into another app (a chat, a mail, a document, a folder).
//! The image goes along as a PNG file: the shell builds the data object for it (CF_HDROP and
//! the shell formats that Explorer, browsers, Teams, Slack and Office accept), and
//! `SHDoDragDrop` with no drop source of our own gives the standard drag image and cursor.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};

/// Where dragged screenshots are written. Old ones are cleared on the next drag: the target
/// app may read the file after the drop, so it cannot be removed right away.
fn drag_dir() -> PathBuf {
    std::env::temp_dir().join("Blink drag")
}

/// Writes `img` as a PNG to drop, named like a saved screenshot.
pub fn drag_file(img: &image::RgbaImage, name: &str) -> Option<PathBuf> {
    let dir = drag_dir();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{name}.png"));
    img.save_with_format(&path, image::ImageFormat::Png).ok()?;
    Some(path)
}

/// Runs a drag of `file` until the mouse button is released. True when it was dropped
/// somewhere, false when the drag was cancelled.
unsafe fn run_drag(file: &Path) -> Result<bool, String> {
    let item = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file.as_os_str()), None)
        .map_err(|e| format!("SHCreateItemFromParsingName: {e}"))?;
    let data =
        item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject).map_err(|e| format!("BindToHandler: {e}"))?;
    let effect = SHDoDragDrop(HWND::default(), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)
        .map_err(|e| format!("SHDoDragDrop: {e}"))?;
    Ok(effect.0 != 0)
}

/// Starts dragging `file`. Call it while the left mouse button is down, from the thread of
/// the window the button went down in (the editor's window thread, the tray thread for a
/// pin). The drag runs on a thread of its own, set up for OLE and sharing that thread's input
/// (mouse capture and button state), so it neither depends on how the calling thread is set
/// up nor runs inside the caller's message handling. The result arrives on the receiver.
pub fn drag_out_file(file: PathBuf) -> Receiver<Result<bool, String>> {
    let (tx, rx) = channel();
    let owner = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || unsafe {
        let result = match OleInitialize(None) {
            Ok(()) => {
                let me = GetCurrentThreadId();
                let attached = AttachThreadInput(me, owner, 1) != 0;
                let r = run_drag(&file);
                if attached {
                    AttachThreadInput(me, owner, 0);
                }
                OleUninitialize();
                r
            }
            Err(e) => Err(format!("OleInitialize: {e}")),
        };
        let _ = tx.send(result);
    });
    rx
}
