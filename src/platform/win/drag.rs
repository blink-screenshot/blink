//! Dragging a screenshot out of Blink into another app (a chat, a mail, a document, a folder).
//! The image goes along as a PNG file: the shell builds the data object for it (CF_HDROP and
//! the shell formats that Explorer, browsers, Teams, Slack and Office accept), and
//! `SHDoDragDrop` with no drop source of our own gives the standard drag image and cursor.

use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};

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

/// Runs a drag of `file` until the mouse button is released. Call it while the left button
/// is down, on a thread that is set up for OLE (single-threaded apartment): the editor's
/// window thread is. True when the file was dropped somewhere.
pub fn drag_out_file(file: &Path) -> bool {
    unsafe {
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file.as_os_str()), None) else {
            return false;
        };
        let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return false };
        SHDoDragDrop(HWND::default(), &data, None, DROPEFFECT_COPY).is_ok_and(|e| e.0 != 0)
    }
}

/// The same from a thread that is not set up for OLE (the tray thread is multithreaded for
/// the notifications): on a thread of its own. The button is still down, so the drag
/// follows the mouse from there.
pub fn drag_out_file_threaded(file: PathBuf) {
    std::thread::spawn(move || unsafe {
        if OleInitialize(None).is_ok() {
            drag_out_file(&file);
            OleUninitialize();
        }
    });
}
