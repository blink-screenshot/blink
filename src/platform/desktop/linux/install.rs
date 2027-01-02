//! Blink in the desktop: its entry in the app menu, starting with the session, and updating
//! itself (a copy from the `.tar.gz`, which is nothing but the program).

use super::super::{ipc, make_private};
use super::APP_ID;
use crate::i18n::tf;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What starts this copy of Blink.
fn program() -> Option<PathBuf> {
    super::super::own_exe()
}

/// Installed by a package of the distribution.
fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|e| ["/usr", "/opt", "/nix", "/app"].iter().any(|d| e.starts_with(d)))
}

/// In a folder Cargo builds in: a copy of someone who works on Blink.
fn in_build_folder() -> bool {
    program().is_some_and(|p| p.with_file_name(".cargo-lock").exists())
}

/// Started by hand in a terminal: goes on apart from it, so closing the terminal does not end
/// Blink. True when another process took over.
pub fn leave_terminal() -> bool {
    use std::io::IsTerminal;
    use std::os::unix::process::CommandExt;
    if !std::io::stdin().is_terminal() || in_build_folder() {
        return false;
    }
    let Some(program) = program() else { return false };
    let mut c = super::system_command(&program.to_string_lossy());
    c.args(std::env::args_os().skip(1)).process_group(0).spawn().is_ok()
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
    !in_build_folder()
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
    (!packaged() && !in_build_folder()).then_some("Blink-linux-x86_64.tar.gz")
}

/// Puts the program in the new `.tar.gz` in the place of this one and starts it. Open editor
/// windows go on with the old one until they are closed.
pub fn install_update(new: &Path) -> Result<(), String> {
    let target = program().ok_or("no program")?;
    let fail = |e: std::io::Error| tf("Cannot write {1}: {0}", &[&e, &target.display()]);
    // Next to it first: replacing it is then one step that cannot stop halfway.
    let part = target.with_extension(format!("{}.new", std::process::id()));
    let put = || -> std::io::Result<()> {
        unpack(new, &part)?;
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

/// Writes the program in a `.tar.gz` of a release to `to`.
fn unpack(archive: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let file = std::fs::File::create(to)?;
    let status = std::process::Command::new("tar").arg("-xzOf").arg(archive).arg("blink").stdout(file).status()?;
    if !status.success() || !std::fs::read(to)?.starts_with(b"\x7fELF") {
        return Err(std::io::Error::other("no program in the download"));
    }
    std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_entry_starts_this_copy() {
        let e = entry(Path::new("/home/me/My Apps/Blink $1 100%"));
        assert!(e.contains("\nExec=\"/home/me/My Apps/Blink \\\\$1 100%%\" %f\n"), "{e}");
        assert!(e.contains(" --capture region\n"), "{e}");
        assert!(!e.contains("Exec=blink"), "{e}");
    }

    #[test]
    fn an_update_is_the_program_from_the_archive() {
        let dir = std::env::temp_dir().join(format!("blink-unpack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pack = |data: &[u8]| {
            std::fs::write(dir.join("blink"), data).unwrap();
            let tar = std::process::Command::new("tar").args(["-czf", "a.tar.gz", "blink"]).current_dir(&dir).status();
            assert!(tar.unwrap().success());
            unpack(&dir.join("a.tar.gz"), &dir.join("new"))
        };
        pack(b"\x7fELF and the rest").unwrap();
        assert_eq!(std::fs::read(dir.join("new")).unwrap(), b"\x7fELF and the rest");
        assert!(pack(b"<html>not found</html>").is_err());
        std::fs::write(dir.join("a.tar.gz"), b"broken").unwrap();
        assert!(unpack(&dir.join("a.tar.gz"), &dir.join("new")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
