//! Persistent settings, stored as JSON in %APPDATA%\Blink\config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A global hotkey: modifier flags plus a Windows virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual-key code (0 = disabled).
    pub vk: u32,
    /// Take the key combination even when another app registered it (keyboard hook).
    #[serde(default)]
    pub force: bool,
}

pub const VK_SNAPSHOT: u32 = 0x2C;

/// What the modifier keys are called on this system.
pub const CTRL: &str = if cfg!(target_os = "macos") { "Control" } else { "Ctrl" };
pub const ALT: &str = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
pub const WIN: &str = if cfg!(windows) {
    "Win"
} else if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Super"
};

impl Hotkey {
    pub const fn new(ctrl: bool, alt: bool, shift: bool, vk: u32) -> Self {
        Self { ctrl, alt, shift, win: false, vk, force: false }
    }
    pub const fn none() -> Self {
        Self { ctrl: false, alt: false, shift: false, win: false, vk: 0, force: false }
    }
    /// Same key combination (ignoring how it is registered).
    pub fn same_combo(&self, o: &Hotkey) -> bool {
        (self.ctrl, self.alt, self.shift, self.win, self.vk) == (o.ctrl, o.alt, o.shift, o.win, o.vk)
    }
    pub fn is_enabled(&self) -> bool {
        self.vk != 0
    }
    pub fn label(&self) -> String {
        if !self.is_enabled() {
            return crate::i18n::t("(none)").into();
        }
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push(CTRL.to_string());
        }
        if self.alt {
            parts.push(ALT.to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push(WIN.to_string());
        }
        parts.push(key_name(self.vk));
        parts.join(" + ")
    }
}

/// Keys offered in the settings UI, as (virtual-key code, name).
pub fn selectable_keys() -> Vec<(u32, String)> {
    let mut keys = vec![(0, crate::i18n::t("(none)").to_string())];
    // A Mac has no such key.
    if !cfg!(target_os = "macos") {
        keys.push((VK_SNAPSHOT, "Print Screen".to_string()));
    }
    for (i, f) in (0x70..=0x87).enumerate() {
        keys.push((f, format!("F{}", i + 1)));
    }
    for c in b'A'..=b'Z' {
        keys.push((c as u32, (c as char).to_string()));
    }
    for c in b'0'..=b'9' {
        keys.push((c as u32, (c as char).to_string()));
    }
    keys.extend([
        (0x13, "Pause".to_string()),
        (0x91, "Scroll Lock".to_string()),
        (0x2D, "Insert".to_string()),
        (0x24, "Home".to_string()),
        (0x23, "End".to_string()),
        (0x21, "Page Up".to_string()),
        (0x22, "Page Down".to_string()),
    ]);
    keys
}

pub fn key_name(vk: u32) -> String {
    selectable_keys().into_iter().find(|(k, _)| *k == vk).map(|(_, n)| n).unwrap_or_else(|| format!("Key 0x{vk:02X}"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// Region / window selection overlay.
    pub region: Hotkey,
    /// Full monitor under the mouse cursor.
    pub fullscreen: Hotkey,
    /// Foreground window.
    pub active_window: Hotkey,
    /// Scrolling (full page) capture.
    pub scrolling: Hotkey,
    /// Small menu to pick the capture type.
    pub picker: Hotkey,
    /// Copy the text you point at (the overlay in text mode).
    pub text: Hotkey,
    /// Start a screen recording (the overlay in recording mode), or stop the one that runs.
    pub record: Hotkey,
    /// Capture the same area as the last screenshot again, without the overlay. None by
    /// default: every Print Screen combination is taken.
    pub repeat: Hotkey,
}

/// Next to the combinations macOS has for its own screenshots (Cmd + Shift + 3, 4, 5 and 6).
#[cfg(target_os = "macos")]
impl Default for Hotkeys {
    fn default() -> Self {
        let key = |c: char| Hotkey { win: true, ..Hotkey::new(false, false, true, c as u32) };
        Self {
            region: key('2'),
            fullscreen: key('1'),
            active_window: key('7'),
            scrolling: key('8'),
            picker: key('0'),
            text: key('9'),
            record: Hotkey::none(),
            repeat: Hotkey::none(),
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            region: Hotkey::new(false, false, false, VK_SNAPSHOT),
            fullscreen: Hotkey::new(false, false, true, VK_SNAPSHOT),
            active_window: Hotkey::new(false, true, false, VK_SNAPSHOT),
            scrolling: Hotkey::new(true, false, true, VK_SNAPSHOT),
            picker: Hotkey::new(true, false, false, VK_SNAPSHOT),
            text: Hotkey::new(true, true, false, VK_SNAPSHOT),
            // Not Alt + Shift + Print Screen: Left Alt + Left Shift + Print Screen switches
            // High Contrast on in Windows.
            record: Hotkey::new(true, true, true, VK_SNAPSHOT),
            repeat: Hotkey::none(),
        }
    }
}

impl Hotkeys {
    /// (stable id, display name, hotkey) for every capture hotkey.
    pub fn list(&self) -> [(&'static str, &'static str, Hotkey); 8] {
        [
            ("region", crate::i18n::t("Region / window"), self.region),
            ("fullscreen", crate::i18n::t("This screen"), self.fullscreen),
            ("active_window", crate::i18n::t("Active window"), self.active_window),
            ("scrolling", crate::i18n::t("Scrolling"), self.scrolling),
            ("text", crate::i18n::t("Text"), self.text),
            ("record", crate::i18n::t("Record"), self.record),
            ("repeat", crate::i18n::t("Repeat last capture"), self.repeat),
            ("picker", crate::i18n::t("Capture menu"), self.picker),
        ]
    }
    /// The ones this system can do (see `platform::caps`).
    pub fn available(&self) -> Vec<(&'static str, &'static str, Hotkey)> {
        let caps = crate::platform::caps();
        let can = |id: &str| match id {
            "active_window" => caps.windows,
            "scrolling" => caps.scrolling,
            "record" => caps.record,
            _ => true,
        };
        self.list().into_iter().filter(|k| can(k.0)).collect()
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Hotkey> {
        match id {
            "region" => Some(&mut self.region),
            "fullscreen" => Some(&mut self.fullscreen),
            "active_window" => Some(&mut self.active_window),
            "scrolling" => Some(&mut self.scrolling),
            "picker" => Some(&mut self.picker),
            "text" => Some(&mut self.text),
            "record" => Some(&mut self.record),
            "repeat" => Some(&mut self.repeat),
            _ => None,
        }
    }
}

/// The area of the last screenshot, for *Repeat last capture* (`last_capture.json`, apart from
/// the settings so saving the settings never overwrites it). Screen coordinates, physical pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastCapture {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// How it was taken, for `{mode}` in the file name: region, window, screen or screens.
    pub mode: String,
}

impl LastCapture {
    fn path() -> PathBuf {
        config_dir().join("last_capture.json")
    }
    pub fn load() -> Option<Self> {
        Self::parse(&std::fs::read_to_string(Self::path()).ok()?)
    }
    fn parse(json: &str) -> Option<Self> {
        serde_json::from_str::<Self>(json).ok().filter(|l| l.w > 0 && l.h > 0)
    }
    pub fn save(&self) {
        if std::fs::create_dir_all(config_dir()).is_ok() {
            if let Ok(json) = serde_json::to_string(self) {
                std::fs::write(Self::path(), json).ok();
            }
        }
    }
}

/// How a hotkey ended up after the tray process tried to register it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyState {
    Active,
    /// Taken over from another app with the keyboard hook.
    Overriding,
    /// Another app (or Windows) has registered this combination.
    InUse,
    Disabled,
    /// The desktop does not let apps have hotkeys (some Wayland desktops).
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotkeyStatusEntry {
    pub id: String,
    pub hotkey: Hotkey,
    pub state: HotkeyState,
}

/// Written by the tray process after every (re)registration, read by the settings window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyStatus {
    pub entries: Vec<HotkeyStatusEntry>,
}

impl HotkeyStatus {
    pub fn path() -> PathBuf {
        config_dir().join("hotkey_status.json")
    }
    pub fn load() -> Option<Self> {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok())
    }
    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            std::fs::create_dir_all(config_dir()).ok();
            std::fs::write(Self::path(), json).ok();
        }
    }
    pub fn get(&self, id: &str) -> Option<&HotkeyStatusEntry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    Png,
    Jpg,
    /// Lossless WebP.
    Webp,
}

impl ImageFormat {
    pub const ALL: [ImageFormat; 3] = [ImageFormat::Png, ImageFormat::Jpg, ImageFormat::Webp];

    pub fn ext(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpg => "jpg",
            ImageFormat::Webp => "webp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ImageFormat::Png => "PNG",
            ImageFormat::Jpg => "JPG",
            ImageFormat::Webp => "WebP",
        }
    }
}

/// What a screen recording is saved as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoFormat {
    #[default]
    Mp4,
    Gif,
}

impl VideoFormat {
    pub const ALL: [VideoFormat; 2] = [VideoFormat::Mp4, VideoFormat::Gif];

    pub fn ext(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "mp4",
            VideoFormat::Gif => "gif",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "MP4",
            VideoFormat::Gif => "GIF",
        }
    }
}

/// Settings > Recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    /// What a recording is saved as when you stop.
    pub format: VideoFormat,
    /// Frames per second: 15 or 30.
    pub fps: u32,
    /// GIFs wider than this are scaled down.
    pub gif_max_width: u32,
    /// A soft circle around the pointer.
    pub pointer_highlight: bool,
    /// A ring where you click.
    pub click_highlight: bool,
    /// Which keys and clicks to show (and log). Off by default: privacy.
    pub keys: crate::rec::keys::KeyMode,
    /// Count down 3-2-1 before recording starts.
    pub countdown: bool,
    /// Record every pixel of a sharp screen (200% and up). Off: half size there, which looks
    /// like the same screen at 100%, with files four times smaller and a quicker save.
    pub full_resolution: bool,
    /// Where recordings go.
    pub output_dir: PathBuf,
}

/// Frames per second a GIF gets.
pub const GIF_FPS: u32 = 12;

impl Default for Recording {
    fn default() -> Self {
        let videos = dirs::video_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        Self {
            format: VideoFormat::Mp4,
            fps: 30,
            gif_max_width: 960,
            pointer_highlight: false,
            click_highlight: true,
            keys: crate::rec::keys::KeyMode::Off,
            countdown: true,
            full_resolution: false,
            output_dir: videos.join("Blink"),
        }
    }
}

/// Light or dark windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    /// Follow the Windows app mode setting.
    System,
    #[default]
    Dark,
    Light,
}

/// How sharp the editor's preview of a background / mockup is. Copy and Save always use the
/// full resolution; this only changes what the editor draws on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreviewQuality {
    /// Half the screen resolution: the fastest, a little soft.
    Fast,
    /// Screen resolution: sharp on screen, and fast.
    #[default]
    Balanced,
    /// The full output resolution (up to the graphics card's limit): the slowest.
    Full,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkeys: Hotkeys,
    /// Show a small menu at the mouse after each capture to choose what to do with it.
    pub after_capture_ask: bool,
    pub after_capture_open_editor: bool,
    pub after_capture_copy: bool,
    pub after_capture_save: bool,
    /// Pin the screenshot to the screen (a small window that stays on top).
    pub after_capture_pin: bool,
    pub output_dir: PathBuf,
    /// chrono strftime pattern, without extension.
    pub filename_pattern: String,
    pub format: ImageFormat,
    pub jpg_quality: u8,
    pub start_with_windows: bool,
    pub show_magnifier: bool,
    /// After a region is dragged or a window clicked, keep the selection on the screen to
    /// adjust it, and capture on a click inside it or Enter. Shift on letting go does the
    /// opposite of this setting, for one capture.
    pub adjust_selection: bool,
    /// A left click on the tray icon starts a region capture (the right button opens the
    /// menu); off: both buttons open the menu.
    pub tray_click_captures: bool,
    pub close_editor_after_copy: bool,
    pub close_editor_after_save: bool,
    /// Milliseconds to wait for a page to settle after each scroll step.
    pub scroll_delay_ms: u32,
    /// Maximum height (px) of a scrolling capture.
    pub scroll_max_height: u32,
    /// Look for a new version on GitHub once a day.
    pub check_updates: bool,
    /// A version the user chose to skip (no reminders for it).
    pub skipped_version: String,
    /// Version that ran last, to say "updated" once after an update.
    pub last_version: String,
    /// When Blink first ran as `last_version` after an update (Unix seconds, 0 if it was not
    /// an update): the tray menu offers "See what's new" for a day after that.
    pub updated_at: i64,
    pub language: crate::i18n::Language,
    pub theme: ThemeChoice,
    pub preview_quality: PreviewQuality,
    /// Esc in the editor asks before closing it, when the screenshot was not copied or saved.
    pub confirm_escape_close: bool,
    /// The editor starts with the background and mockup on when they were on last time.
    pub remember_frame: bool,
    /// Text labels under the editor's tool icons.
    pub show_tool_labels: bool,
    /// How many screenshots the tray menu's History keeps (0 = off).
    pub history_size: u32,
    /// How long History keeps a screenshot, in hours (0 = no limit).
    pub history_max_age_hours: u32,
    /// Capture the mouse pointer too (a separate, movable object in the editor).
    pub capture_pointer: bool,
    /// Experimental: tone map monitors that have HDR on instead of clipping their highlights
    /// (`platform/win/hdr.rs`). Off by default.
    pub hdr_screenshots: bool,
    /// Screen recording.
    pub recording: Recording,
}

impl Default for Config {
    fn default() -> Self {
        let pictures = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        Self {
            hotkeys: Hotkeys::default(),
            after_capture_ask: false,
            after_capture_open_editor: true,
            // Like Windows' own Win+Shift+S: a capture can be pasted at once, also while the
            // editor opens. Only new installs: a saved config keeps its choice.
            after_capture_copy: true,
            after_capture_save: false,
            after_capture_pin: false,
            output_dir: pictures.join("Blink"),
            filename_pattern: crate::naming::DEFAULT_PATTERN.into(),
            format: ImageFormat::Png,
            jpg_quality: 90,
            start_with_windows: true,
            show_magnifier: true,
            adjust_selection: false,
            // An icon in the menu bar of a Mac opens its menu.
            tray_click_captures: !cfg!(target_os = "macos"),
            close_editor_after_copy: false,
            close_editor_after_save: false,
            scroll_delay_ms: 120,
            scroll_max_height: 30000,
            check_updates: true,
            skipped_version: String::new(),
            last_version: String::new(),
            updated_at: 0,
            language: crate::i18n::Language::English,
            theme: ThemeChoice::Dark,
            preview_quality: PreviewQuality::Balanced,
            // Esc never loses anything that matters: drawn annotations still ask, and the
            // capture is in History.
            confirm_escape_close: false,
            remember_frame: false,
            show_tool_labels: false,
            history_size: 10,
            history_max_age_hours: 24,
            capture_pointer: false,
            hdr_screenshots: false,
            recording: Recording::default(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("Blink")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let mut c: Self =
            std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // The old default reads as the new one (the same names), so Settings shows it as a preset.
        if c.filename_pattern == crate::naming::OLD_DEFAULT_PATTERN {
            c.filename_pattern = crate::naming::DEFAULT_PATTERN.into();
        }
        c
    }

    /// Whether the windows use the light variant.
    pub fn light_theme(&self) -> bool {
        match self.theme {
            ThemeChoice::Dark => false,
            ThemeChoice::Light => true,
            ThemeChoice::System => crate::platform::system_uses_light_theme(),
        }
    }

    /// Applies the language and theme to this process.
    pub fn apply_globals(&self) {
        crate::i18n::set_language(self.language);
        crate::theme::set_light(self.light_theme());
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir())?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = config_path().with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, config_path())
    }

    /// Next free file path for this capture: the pattern's folders and variables filled in.
    pub fn next_output_path_for(&self, meta: &crate::naming::Meta) -> PathBuf {
        crate::naming::path(&self.output_dir, &self.filename_pattern, self.format.ext(), meta)
    }
}

/// `<dir>/<pattern now>.<ext>`, or with " (2)", " (3)", ... when that exists. A recording:
/// the pattern's `{mode}` is "recording".
pub fn next_free_path(dir: &std::path::Path, pattern: &str, ext: &str) -> PathBuf {
    let meta = crate::naming::Meta { mode: Some("recording".into()), ..Default::default() };
    crate::naming::path(dir, pattern, ext, &meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let c = Config::default();
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hotkeys.region, c.hotkeys.region);
        // Missing fields fall back to defaults.
        let partial: Config = serde_json::from_str(r#"{"jpg_quality": 70}"#).unwrap();
        assert_eq!(partial.jpg_quality, 70);
        assert!(partial.after_capture_open_editor && !partial.after_capture_ask);
        // Hotkeys saved before `force` existed still load.
        let old: Hotkey =
            serde_json::from_str(r#"{"ctrl":true,"alt":false,"shift":false,"win":false,"vk":44}"#).unwrap();
        assert!(!old.force && old.same_combo(&Hotkey::new(true, false, false, VK_SNAPSHOT)));
        // Settings saved before recording existed get the defaults.
        let before: Config = serde_json::from_str(
            r#"{"hotkeys":{"region":{"ctrl":false,"alt":false,"shift":false,"win":false,"vk":44}}}"#,
        )
        .unwrap();
        assert_eq!(before.recording, Recording::default());
        assert_eq!(before.hotkeys.record, Hotkeys::default().record);
        assert_eq!(before.recording.keys, crate::rec::keys::KeyMode::Off, "keys are off unless you switch them on");
    }

    #[test]
    fn the_record_hotkey_clashes_with_nothing() {
        let h = Hotkeys::default();
        let list = h.list();
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                let unset = a.2.vk == 0 && b.2.vk == 0;
                assert!(unset || !a.2.same_combo(&b.2), "{} and {}", a.0, b.0);
            }
        }
        // Windows: Left Alt + Left Shift + Print Screen is High Contrast, Win + Shift + R the
        // Snipping Tool, Win + Alt + R the Game Bar.
        let taken = [Hotkey::new(false, true, true, VK_SNAPSHOT)];
        assert!(taken.iter().all(|t| !t.same_combo(&h.record)));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(h.record.label(), "Ctrl + Alt + Shift + Print Screen");
    }

    #[test]
    fn free_paths_count_up() {
        let dir = std::env::temp_dir().join(format!("blink-paths-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = next_free_path(&dir, "rec", "mp4");
        assert_eq!(a, dir.join("rec.mp4"));
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(next_free_path(&dir, "rec", "mp4"), dir.join("rec (2).mp4"));
        // A broken pattern does not panic.
        let p = next_free_path(&dir, "%Q%", "gif");
        assert!(p.extension().is_some_and(|e| e == "gif"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn last_capture_reads_back() {
        let l = LastCapture { x: -1920, y: 40, w: 800, h: 600, mode: "window".into() };
        assert_eq!(LastCapture::parse(&serde_json::to_string(&l).unwrap()), Some(l));
        assert_eq!(LastCapture::parse(r#"{"x":0,"y":0,"w":0,"h":10,"mode":"region"}"#), None);
        assert_eq!(LastCapture::parse("not json"), None);
        // Settings saved before the repeat hotkey existed: none, so it clashes with nothing.
        let before: Config = serde_json::from_str(r#"{"hotkeys":{}}"#).unwrap();
        assert!(!before.hotkeys.repeat.is_enabled());
    }

    #[test]
    fn labels() {
        #[cfg(not(target_os = "macos"))]
        assert_eq!(Hotkeys::default().scrolling.label(), "Ctrl + Shift + Print Screen");
        #[cfg(target_os = "macos")]
        assert_eq!(Hotkeys::default().scrolling.label(), "Shift + Cmd + 8");
        assert_eq!(Hotkey::none().label(), "(none)");
    }
}
