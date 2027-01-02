//! Blink in the desktop: its entry in the app menu, starting with the session, and updating
//! itself (the AppImage).

use super::super::{ipc, make_private};
use super::APP_ID;
use crate::i18n::tf;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The AppImage this runs from.
fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

/// What starts this copy of Blink.
fn program() -> Option<PathBuf> {
    appimage().or_else(|| super::super::own_exe())
}

/// Installed by a package of the distribution.
fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|e| e.starts_with("/usr") || e.starts_with("/opt") || e.starts_with("/nix"))
        && appimage().is_none()
}

/// A path as the `Exec` line of a `.desktop` file wants it.
fn quoted(path: &Path) -> String {
    let mut out = String::from("\"");
    for c in path.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => out.extend(['\\', '\\', c]),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Blink's `.desktop` file, for this copy.
fn entry(program: &Path) -> String {
    include_str!("../../../../packaging/linux/io.github.blink_screenshot.Blink.desktop")
        .replace("Exec=blink", &format!("Exec={}", quoted(program)))
}

fn write_if_new(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|now| now == data) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, data)
}

/// Puts a copy that was not installed by a package in the app menu. The desktop also needs this
/// to know whose windows and permissions these are.
pub fn register_app() {
    make_private(&crate::config::config_dir());
    if packaged() {
        return;
    }
    let (Some(data), Some(program)) = (dirs::data_dir(), program()) else { return };
    let icon = data.join("icons/hicolor/256x256/apps").join(format!("{APP_ID}.png"));
    write_if_new(&icon, include_bytes!("../../../../assets/blink.png")).ok();
    let file = data.join("applications").join(format!("{APP_ID}.desktop"));
    write_if_new(&file, entry(&program).as_bytes()).ok();
}

fn autostart_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join(format!("{APP_ID}.desktop")))
}

/// On for a copy that is there to stay; off for one from a build folder.
pub fn autostart_by_default() -> bool {
    packaged() || appimage().is_some()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let Some(file) = autostart_file() else { return Ok(()) };
    if !enabled {
        if file.exists() {
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let program = program().ok_or("no program")?;
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Blink\nIcon={APP_ID}\nExec={}\nTerminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        quoted(&program)
    );
    write_if_new(&file, text.as_bytes()).map_err(|e| e.to_string())
}

/// The file of a release this copy updates itself with. `None`: it does not (a package does).
pub fn update_target() -> Option<&'static str> {
    appimage().map(|_| "Blink-x86_64.AppImage")
}

/// Puts the new AppImage in the place of this one and starts it. Open editor windows go on with
/// the old one until they are closed.
pub fn install_update(new: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let target = appimage().ok_or("no AppImage")?;
    let fail = |e: std::io::Error| tf("Cannot write {1}: {0}", &[&e, &target.display()]);
    // Next to it first: replacing it is then one step that cannot stop halfway.
    let part = target.with_extension(format!("{}.new", std::process::id()));
    let put = || -> std::io::Result<()> {
        std::fs::copy(new, &part)?;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&part, &target)
    };
    if let Err(e) = put() {
        std::fs::remove_file(&part).ok();
        return Err(fail(e));
    }
    std::fs::remove_file(new).ok();
    ipc::send("quit");
    for _ in 0..50 {
        if !ipc::send("ping") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut c = super::system_command(&target.to_string_lossy());
    c.spawn().map_err(fail)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_entry_starts_this_copy() {
        let e = entry(Path::new("/home/me/My Apps/Blink $1 100%.AppImage"));
        assert!(e.contains("\nExec=\"/home/me/My Apps/Blink \\\\$1 100%%.AppImage\" %f\n"), "{e}");
        assert!(e.contains(" --capture region\n"), "{e}");
        assert!(!e.contains("Exec=blink"), "{e}");
    }
}
