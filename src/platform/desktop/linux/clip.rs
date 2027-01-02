//! The clipboard. On Linux the app that copied something has to be there when it is pasted, so a
//! small Blink process stays behind with the picture or text until something else is copied.

use super::{on_wayland, wayland, x11};
use crate::imageio;
use crate::ocr::Extract;
use image::RgbaImage;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

pub fn copy_image(img: &RgbaImage) -> Result<(), String> {
    let path = imageio::temp_raw_path();
    imageio::write_raw(&path, img).map_err(|e| e.to_string())?;
    hand_over("image", &path)
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let path = imageio::temp_raw_path();
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    hand_over("text", &path)
}

/// A table also as HTML, which office apps paste as a table.
pub fn copy_extract(e: &Extract) -> Result<(), String> {
    let Some(table) = &e.table else { return copy_text(&e.text) };
    let path = imageio::temp_raw_path();
    let both = serde_json::to_string(&(table.html(), &e.text)).map_err(|e| e.to_string())?;
    std::fs::write(&path, both).map_err(|e| e.to_string())?;
    hand_over("table", &path)
}

/// Starts the process that keeps it, and waits until it has it.
fn hand_over(kind: &str, path: &Path) -> Result<(), String> {
    let start = || -> Result<String, String> {
        let exe = super::super::own_exe().ok_or("no program")?;
        let mut child = Command::new(exe)
            .arg("--hold-clipboard")
            .arg(kind)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut line = String::new();
        if let Some(out) = child.stdout.take() {
            BufReader::new(out).read_line(&mut line).map_err(|e| e.to_string())?;
        }
        std::thread::spawn(move || child.wait());
        Ok(line.trim().to_string())
    };
    let said = start();
    std::fs::remove_file(path).ok();
    match said?.as_str() {
        "ok" => Ok(()),
        "" => Err("the clipboard is not available".into()),
        e => Err(e.to_string()),
    }
}

/// `Blink --hold-clipboard <kind> <file>`. Says "ok" (or what went wrong) on the first line.
pub fn hold(kind: &str, path: &Path) -> Result<(), String> {
    if let Err(e) = try_hold(kind, path) {
        say(&e);
    }
    Ok(())
}

fn say(line: &str) {
    let mut out = std::io::stdout();
    writeln!(out, "{}", line.replace('\n', " ")).ok();
    out.flush().ok();
}

enum Content {
    Image(RgbaImage),
    Text(String),
    Table(String, String),
}

impl Content {
    fn set(&self, to: arboard::Set<'_>) -> Result<(), String> {
        match self {
            Content::Image(i) => to.image(arboard::ImageData {
                width: i.width() as usize,
                height: i.height() as usize,
                bytes: std::borrow::Cow::Borrowed(i.as_raw()),
            }),
            Content::Text(text) => to.text(text),
            Content::Table(html, text) => to.html(html, Some(text)),
        }
        .map_err(|e| e.to_string())
    }
}

fn try_hold(kind: &str, path: &Path) -> Result<(), String> {
    use arboard::SetExtLinux;
    let content = match kind {
        "image" => Content::Image(imageio::read_raw(path).map_err(|e| e.to_string())?),
        kind => {
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            if kind == "table" {
                let (html, text) = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                Content::Table(html, text)
            } else {
                Content::Text(text)
            }
        }
    };
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    if on_wayland() && wayland::has_data_control() {
        say("ok");
        return content.set(cb.set().wait());
    }
    content.set(cb.set())?;
    say("ok");
    // The X server knows whose the clipboard is: when that changes, this copy is done.
    let Some(x) = x11::get() else { return Ok(()) };
    let ours = x.clipboard_owner();
    while ours.is_some() && x.clipboard_owner() == ours {
        std::thread::sleep(Duration::from_millis(700));
    }
    Ok(())
}
