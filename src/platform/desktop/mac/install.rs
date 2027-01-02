//! Blink on this Mac: starting when the user logs in, and updating itself.

use super::super::{ipc, make_private};
use super::APP_ID;
use crate::i18n::tf;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The `Blink.app` this runs from. None for a loose program (a build folder).
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

/// Runs from the disk image, or from the hidden copy macOS makes of an app that was downloaded
/// and not moved: a place that is gone the next time.
pub fn is_temporary() -> bool {
    bundle().is_some_and(|b| b.starts_with("/Volumes") || b.components().any(|c| c.as_os_str() == "AppTranslocation"))
}

pub fn register_app() {
    make_private(&crate::config::config_dir());
}

fn agent_file() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join("Library/LaunchAgents").join(format!("{APP_ID}.plist")))
}

/// On for an app that is there to stay.
pub fn autostart_by_default() -> bool {
    bundle().is_some() && !is_temporary()
}

fn agent(program: &Path) -> String {
    let path = program.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{APP_ID}</string>
    <key>AssociatedBundleIdentifiers</key>
    <string>{APP_ID}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{path}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#
    )
}

/// macOS reads this file at login.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let Some(file) = agent_file() else { return Ok(()) };
    if !enabled {
        if file.exists() {
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    if is_temporary() {
        return Ok(());
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let text = agent(&program);
    if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, text).map_err(|e| e.to_string())
}

/// The file of a release this copy updates itself with.
pub fn update_target() -> Option<&'static str> {
    (bundle().is_some() && !is_temporary()).then_some("Blink-macOS.dmg")
}

fn quietly(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    c
}

fn done(c: &mut Command) -> Result<(), String> {
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Puts the app of the disk image in the place of this one and starts it. When macOS does not
/// allow that, the disk image opens, to drag the app to Applications.
pub fn install_update(dmg: &Path) -> Result<(), String> {
    let target = bundle().ok_or("no app")?;
    if let Err(e) = replace(dmg, &target) {
        super::open(dmg.as_os_str());
        return Err(tf("Cannot write {1}: {0}", &[&e, &target.display()]));
    }
    std::fs::remove_file(dmg).ok();
    forget_old_permissions(&target);
    ipc::send("quit");
    for _ in 0..50 {
        if !ipc::send("ping") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // "-n": also while an editor window of the old version is still open.
    done(quietly("/usr/bin/open").arg("-n").arg(&target))
}

fn replace(dmg: &Path, target: &Path) -> Result<(), String> {
    let id = std::process::id();
    let mount = super::super::private_dir().join(format!("update-{id}"));
    make_private(&mount);
    let args = ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"];
    done(quietly("/usr/bin/hdiutil").args(args).arg(&mount).arg(dmg))?;
    // Next to the old one first: changing places is then quick and cannot stop halfway.
    let beside = |what: &str| target.with_file_name(format!(".Blink-{id}-{what}.app"));
    let (new, old) = (beside("new"), beside("old"));
    let put = || -> Result<(), String> {
        done(quietly("/usr/bin/ditto").arg(mount.join("Blink.app")).arg(&new))?;
        done(quietly("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&new))?;
        std::fs::rename(target, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&new, target) {
            std::fs::rename(&old, target).ok();
            return Err(e.to_string());
        }
        Ok(())
    };
    let result = put();
    done(quietly("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&mount)).ok();
    std::fs::remove_dir(&mount).ok();
    std::fs::remove_dir_all(&new).ok();
    if result.is_ok() {
        std::fs::remove_dir_all(&old).ok();
    }
    result
}

/// macOS ties a permission to the signature of an app. Without a certificate every version has a
/// signature of its own: the switch in System Settings then still looks on, but does nothing.
/// Taking the old one away makes macOS ask again.
fn forget_old_permissions(app: &Path) {
    let out = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(app).stdin(Stdio::null()).output();
    let Ok(out) = out else { return };
    if !String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).contains("cdhash") {
        return;
    }
    for what in ["ScreenCapture", "Accessibility", "PostEvent"] {
        done(quietly("/usr/bin/tccutil").args(["reset", what, APP_ID])).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_item_starts_this_copy() {
        let a = agent(Path::new("/Users/me/A & B/Blink.app/Contents/MacOS/Blink"));
        assert!(a.contains("<string>/Users/me/A &amp; B/Blink.app/Contents/MacOS/Blink</string>"), "{a}");
    }
}
