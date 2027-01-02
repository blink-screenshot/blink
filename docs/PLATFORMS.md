# Blink on Windows, macOS and Linux

Blink started as a Windows app. Since version 1.9.0 there is a macOS and a Linux version, built from the same source. The editor, the renderer, redaction, backgrounds, mockups, history, settings and translations are the same code everywhere. What differs is the part that talks to the system: capturing, the overlay, hotkeys, the tray icon and notifications.

## What works where

| | Windows 10, 11 | macOS 12+ | Linux, X11 | Linux, Wayland |
|---|---|---|---|---|
| Region, screen, all screens | yes | yes | yes | yes |
| Copy text, tables, QR codes | yes, the engine of Windows | yes, Vision | yes, with Tesseract | yes, with Tesseract |
| Snap to windows, active window | yes | yes | yes | no: an app cannot see other windows |
| Inner pane (Ctrl + click) | yes | no | no | no |
| Scrolling capture | yes | yes, needs the Accessibility permission | yes | no: an app cannot scroll other windows |
| Mouse pointer in the screenshot | yes | yes | yes | no: an app cannot see the pointer |
| Hotkeys | yes | yes | yes | through the GlobalShortcuts portal: KDE Plasma, GNOME 48+, Hyprland |
| Override for hotkeys another app has | yes | no | no | no |
| Pins that stay on top, exactly where you took them | yes | yes | yes | through XWayland; the desktop decides |
| Screen recording | yes | no | no | no |
| HDR tone mapping | yes, experimental | no | no | no |
| Drag a screenshot out of the editor | yes | no | no | no |
| Updates itself | yes | yes | the .tar.gz does, the .deb does not | same |

Blink hides what a system cannot do: there is no dead button in the menu or the settings.

## How it is tested

Be aware of what "works" means here. The Windows version has been in use since 1.0. The macOS and Linux versions are new:

- **Linux, X11**: CI installs the packages on Ubuntu 22.04 and makes real captures on a virtual screen (`tools/smoke_linux.sh`).
- **Linux, Wayland**: tried by hand on Sway, with two screens at different scales. GNOME and KDE Plasma use the same portals, but have their own dialogs around them.
- **macOS**: CI installs the disk image on a Mac and makes real captures (`tools/smoke_mac.sh`).

Found something that does not work on your desktop? Please [open an issue](https://github.com/blink-screenshot/blink/issues/new/choose) and name the distribution, the desktop and whether it is X11 or Wayland.

## macOS

- **Not notarized.** That takes a paid Apple Developer account. Without it macOS refuses the app the first time: *System Settings > Privacy & Security > Open Anyway*.
- **Permissions.** *Screen & System Audio Recording* for every capture, *Accessibility* for a scrolling capture only. macOS ties them to the signature of the app. Without a certificate every version has a new signature, so macOS asks again after an update; Blink removes the old entry so the switch does not look on while it does nothing.
- **A question once a month.** macOS 15 and newer ask about once a month whether Blink may still *bypass the system private window picker*. They ask that of every app that captures the screen by itself. Choose *Allow*.
- **Move it to Applications first.** macOS runs an app that is still in Downloads from a hidden, temporary copy. Blink then cannot update itself or start at login, and says so.
- **Hotkeys** sit next to those of macOS itself (Cmd + Shift + 3, 4, 5). A combination that macOS uses wins from Blink: switch it off in *System Settings > Keyboard > Keyboard Shortcuts*.

## Linux

- **What you need**: 64-bit x86, glibc 2.35 or newer, and OpenGL. `curl` for updates, `tesseract` for reading text.
- **Print Screen belongs to the desktop** on GNOME, KDE Plasma, Cinnamon and others. The welcome window checks that and brings you to the keyboard settings.
- **Wayland** captures through the Screenshot portal (`xdg-desktop-portal`). Your desktop may ask for permission the first time. Where no portal answers, Blink uses `grim` if it is installed (Sway and other wlroots compositors).
- **Without the GlobalShortcuts portal**, add a shortcut in the keyboard settings of the desktop: `blink --capture region`, or `screen`, `text` or `last`. If `blink` is not found, use its full path.
- **Tray icon**: a StatusNotifierItem. KDE Plasma, Xfce, Cinnamon, MATE and Waybar show it; GNOME needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/).
- **Files**: settings in `~/.config/Blink`, history in `~/.local/share/Blink`.

## What is missing, and what it takes

| | macOS | Linux |
|---|---|---|
| Screen recording | ScreenCaptureKit and AVAssetWriter behind `src/rec/` | the ScreenCast portal and PipeWire, and a video encoder |
| Drag out of the editor | an `NSDraggingSource` | XDND and the Wayland data device |
| Inner pane | the Accessibility API | AT-SPI |
| ARM | done (universal app) | a build for `aarch64` |

Help is welcome. Open an issue first, so the work can be split up. [DEVELOPMENT.md](DEVELOPMENT.md#macos-and-linux) explains how the code is organized.
