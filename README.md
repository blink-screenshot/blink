<div align="center">

<img src="site/img/logo-256.png" width="96" height="96" alt="Blink logo">

# Blink

**Screenshots that look finished the moment you take them.**

A free, open-source screenshot tool for Windows, macOS and Linux: capture a region, a window or a whole scrolling page, mark it up, black out what is private, and put it on a background or a device mockup. On Windows it also records the screen to MP4 or GIF.

[![Download for Windows](https://img.shields.io/badge/Download-Windows%2010%20%26%2011-FF2E93?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-Setup.exe)
[![Download for macOS](https://img.shields.io/badge/Download-macOS%2012%2B-FF2E93?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-macOS.dmg)
[![Download for Linux](https://img.shields.io/badge/Download-Linux-FF2E93?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/blink-screenshot/blink#linux)

[![Latest release](https://img.shields.io/github/v/release/blink-screenshot/blink?color=FF2E93)](https://github.com/blink-screenshot/blink/releases/latest)
[![Build](https://github.com/blink-screenshot/blink/actions/workflows/build.yml/badge.svg)](https://github.com/blink-screenshot/blink/actions/workflows/build.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-buy%20me%20a%20coffee-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/blinkscreenshot)

[Website](https://blink-screenshot.github.io/blink/) · [Download](https://github.com/blink-screenshot/blink/releases/latest) · [Changelog](CHANGELOG.md) · [Report a bug](https://github.com/blink-screenshot/blink/issues/new/choose)

<img src="site/img/promo.png" width="860" alt="Blink: from screenshot to share-ready in one go. Capture a region, window or scrolling page; annotate with arrows, numbered steps, callouts and emoji; let offline OCR find e-mail addresses, phone numbers, API keys and secrets and blur them; present the result on one of 17 backgrounds or in one of 18 device mockups. Native code, written in Rust.">

</div>

## Why Blink

Most screenshot tools stop at "capture and draw an arrow". Blink goes one step further: the screenshot you copy is ready to paste into a bug report, a how-to, a slide or a social post. No second app to add a background, no worrying whether your blur can be undone.

- **Capture exactly what you point at.** Windows snap to their real visible edge, also on GPU-rendered apps (Chrome, Edge, Electron). 1:1 pixels on mixed-scaling multi-monitor setups.
- **Redaction that holds.** Blink's blur reduces the area to blocks, blurs it three times and adds noise, so text cannot be reconstructed. For passwords there is a black box. *Find private info* reads the screenshot and suggests what to hide: e-mail addresses, phone numbers, IBANs, card numbers, keys and passwords.
- **Copy text from anything on the screen.** Point at a line, Ctrl + click a paragraph or drag over a region, and the text is on your clipboard. Tables come along as tables: paste them into Excel, Word or Teams. Or select text in a screenshot in the editor. It works offline, with the text recognition built into Windows and macOS, or with Tesseract on Linux.
- **Present it.** 17 backgrounds and 18 device frames (iPhone, Pixel, iPad, MacBook, Surface, monitors, browser and app windows), with padding, rounded corners and shadow. Copy and Save include the frame at full resolution.
- **Small and private.** A native app written in Rust: no Electron, no browser engine. No account, no cloud, no telemetry. The only network request is a daily update check on GitHub, which you can turn off.

## Features

This is everything Blink does on Windows. macOS and Linux have almost all of it; what they miss is in [Differences per system](#differences-per-system).

| | |
|---|---|
| **Capture** | Region, window (hover and click), inner pane (Ctrl + click, for example a browser's page), screen under the mouse, all screens, active window, and **scrolling capture** of a whole page. One overlay over all monitors, with a magnifier and a mode bar. Optionally keep the selection on the screen to adjust it before capturing, and repeat the last capture with one hotkey. Optionally with the mouse pointer, as a separate object in the editor. |
| **Annotate** | Arrows (five head styles), lines, rectangles, ellipses, shapes (star, hexagon, flowchart shapes), freehand, highlighter, text (bold, italic, underline, strikethrough, background), speech bubbles, **numbered steps**, 54 **emoji stamps**, crop, and **cut out** a strip to join the parts on either side. Colour picker with eyedropper. Every tool has a one-key shortcut and remembers its last settings. |
| **Redact** | Blur, pixelate or black box. Click a word, key or e-mail address to hide it, or drag over anything. **Find private info** suggests what to hide (e-mail addresses, phone numbers, IBANs, card numbers, IP addresses, keys and tokens, passwords, BSN), you confirm. |
| **Record** (Windows) | A video of a region, window or screen, as **MP4 or GIF**: a 3-2-1 countdown, a small bar with time, pause, stop and discard. The mouse pointer, a highlight around it, rings where you click and (if you want) the shortcuts you press are added when you save, so you can switch them off afterwards. Trim the start and end in the clip window, with a size estimate before you save. Uses the video encoder in Windows, so the download hardly grew. |
| **Text (OCR)** | **Copy text from the screen**: a text mode in the capture overlay that copies the line you point at, a paragraph (Ctrl + click) or all text in a region. Text that forms a **table** is copied as a table (HTML and tab-separated), so Excel, Word, Outlook and Teams paste real rows and columns; the borders of a table decide its rows and columns, and a click on the border copies the whole table. In the editor: select text like in a document, copy it, or hide it. Offline. **QR codes**: point at one in the overlay to copy what it says, or Ctrl + click to open its link. |
| **Present** | Backgrounds (gradients, mesh, waves, solid, transparent, your own), canvas ratios and exact sizes for social media and slides, device mockups that pick the device fitting your screenshot. |
| **Output** | Copy, Save to a fixed folder, Save as (PNG, JPEG, WebP), or **drag** the screenshot from the editor (or a pin, with Ctrl) straight into another app. `Ctrl + Enter` copies and closes the editor. File names with variables (`{date}`, `{time}`, `{app}`, `{n}`, ...) and folders per month or per app. After a capture: open the editor, copy, save, **pin to the screen**, or ask with a small menu at the mouse; new installs copy every capture to the clipboard. Notification with a thumbnail and Edit, Copy, Save, Save as and Pin. A left click on the tray icon starts a capture. A **pinned screenshot** appears at once and stays above other windows in a small frameless window with Copy, Save as, Edit, opacity and zoom. **History** in the tray menu: your latest screenshots, to copy or edit again. |
| **Everything else** | Configurable hotkeys (on Windows with an Override for keys other apps have taken), start when you log in, automatic updates with checksum verification, English, Dutch, German, French, Spanish, Portuguese and Turkish, dark and light theme. |

<p align="center">
  <img src="site/img/shot-mockup-warm.png" width="420" alt="An annotated screenshot in a monitor mockup on a warm gradient">
  <img src="site/img/shot-background.png" width="420" alt="An annotated screenshot on a hot pink gradient, with the API key blurred">
</p>

<p align="center">
  <img src="site/img/capture-bar.png" width="700" alt="The mode bar of the capture overlay">
</p>

## Differences per system

| | Windows | macOS | Linux (X11) | Linux (Wayland) |
|---|:---:|:---:|:---:|:---:|
| Region, screen, all screens, text, QR codes | ✓ | ✓ | ✓ | ✓ |
| Editor, redaction, backgrounds, mockups, pins, history | ✓ | ✓ | ✓ | ✓ |
| Snap to windows, active window | ✓ | ✓ | ✓ | – |
| Scrolling capture, mouse pointer in the screenshot | ✓ | ✓ | ✓ | – |
| Hotkeys | ✓ | ✓ | ✓ | if the desktop supports it ¹ |
| Screen recording (MP4, GIF) | ✓ | – | – | – |
| Inner pane, Override for taken hotkeys, HDR, drag out of the editor | ✓ | – | – | – |

¹ KDE Plasma, GNOME 48 and newer and Hyprland have the *global shortcuts portal* Blink needs. On other Wayland desktops, add a shortcut in the keyboard settings of the desktop with the command `blink --capture region`.

The macOS and Linux versions are new. Wayland does not let any app see other windows or scroll them, so those parts cannot work there. [docs/PLATFORMS.md](docs/PLATFORMS.md) has the details.

## Install

### Windows

For Windows 10 and 11, 64-bit.

1. Download **[Blink-Setup.exe](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-Setup.exe)** (or the [portable exe](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-portable.exe)).
2. Run it. Blink installs per user in `%LOCALAPPDATA%\Programs\Blink`, without admin rights, and starts with Windows (you can switch that off).
3. Press **Print Screen**.

The installer is not code-signed yet, so Windows SmartScreen warns the first time: choose *More info*, then *Run anyway*. Signing is on its way: see the [code signing policy](https://blink-screenshot.github.io/blink/code-signing.html).

**Windows 11:** turn off *Settings > Accessibility > Keyboard > Use the Print Screen key to open screen capture*, or Windows keeps Print Screen for the Snipping Tool. Blink's settings show for each hotkey whether it works, with a button to that Windows setting and an **Override** button.

### macOS

For macOS 12 and newer, on Apple silicon and Intel.

1. Download **[Blink-macOS.dmg](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-macOS.dmg)**, open it and drag Blink to Applications.
2. Start Blink. It is not notarized by Apple, so macOS refuses the first time. Open *System Settings > Privacy & Security*, scroll down and choose **Open Anyway** next to Blink. (On macOS 14 and older: right-click Blink in Applications and choose *Open*.)
3. Press **Cmd + Shift + 2**. macOS asks whether Blink may record the screen: every screenshot app needs that permission. Switch Blink on under *Screen & System Audio Recording* and let macOS reopen it.

A scrolling capture also needs the *Accessibility* permission, which Blink asks for the first time you make one. As long as Blink is not signed with an Apple certificate, macOS asks for these permissions again after every update. macOS 15 and newer also ask about once a month whether Blink may still capture the screen: choose *Allow*.

### Linux

For 64-bit PCs with glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 and later.

- **Debian, Ubuntu, Mint:** download **[Blink-amd64.deb](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-amd64.deb)** and install it with `sudo apt install ./Blink-amd64.deb`. Blink tells you when there is a new version; you install that the same way.
- **Any other distribution:** download **[Blink-linux-x86_64.tar.gz](https://github.com/blink-screenshot/blink/releases/latest/download/Blink-linux-x86_64.tar.gz)**. Blink is one program without an installer: unpack it in a place where it can stay and run it. It adds itself to your app menu and updates itself.

  ```
  mkdir -p ~/.local/bin
  tar -xzf Blink-linux-x86_64.tar.gz -C ~/.local/bin blink
  ~/.local/bin/blink
  ```

Then press **Print Screen**. Many desktops use that key for their own screenshot tool: the welcome window says so, and brings you to the keyboard settings to free it.

- **Reading text** needs Tesseract: `sudo apt install tesseract-ocr` (with, for example, `tesseract-ocr-deu` for German), or `tesseract` on other distributions. The .deb installs it along.
- **GNOME** shows tray icons only with the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/), which Ubuntu has on by default. Without it Blink still works: start it again to open its settings.

Every release is built by GitHub Actions from this repository, and the release page lists the SHA-256 checksum of each file. Blink checks for updates once a day. Installing an update is one click (not for the .deb); the download is verified against the checksum GitHub publishes.

## Default hotkeys

| Action | Windows and Linux | macOS |
|---|---|---|
| Region / window | `Print Screen` | `Cmd + Shift + 2` |
| Screen under the mouse | `Shift + Print Screen` | `Cmd + Shift + 1` |
| Active window | `Alt + Print Screen` | `Cmd + Shift + 7` |
| Scrolling | `Ctrl + Shift + Print Screen` | `Cmd + Shift + 8` |
| Text (copy it from the screen) | `Ctrl + Alt + Print Screen` | `Cmd + Shift + 9` |
| Record (again to stop), Windows only | `Ctrl + Alt + Shift + Print Screen` | – |
| Capture menu | `Ctrl + Print Screen` | `Cmd + Shift + 0` |
| Repeat last capture | none: choose one in Settings > Hotkeys | none |

On a Mac, use `Cmd` wherever this page says `Ctrl`.

**From the command line** (for scripts, launchers or a key on a macro keyboard): `Blink --capture` starts a region capture, and `Blink --capture window`, `screen`, `screens`, `scrolling`, `text`, `record` (Windows) or `last` the others. A running Blink takes it at once; otherwise Blink starts and then captures. On Linux the command is `blink`; on a Mac it is `/Applications/Blink.app/Contents/MacOS/Blink`.

**In the capture overlay:** drag = region · click = window · hold Ctrl = inner pane · `W` region / window · `F` this screen · `A` all screens · `S` scrolling · `T` copy text (click = line, Ctrl + click = paragraph, drag = region) · `R` record (drag = region, click = window, `F` = screen) · `L` last area · `C` copy the colour under the mouse (hex) · Space = next mode · arrow keys = move the mouse 1 px · `Esc` or right-click = cancel.

**In the editor:** `V` select, `X` select text (OCR), `R` rectangle, `E` ellipse, `S` shapes, `L` line, `A` arrow, `P` freehand, `H` highlighter, `T` text, `O` speech bubble, `N` step, `M` emoji, `B` blur, `C` crop, `U` cut out · hold `Ctrl` to select with any tool · `Shift` = straight/square · `Ctrl+Z / Ctrl+Y` · `Ctrl+C` copy, `Ctrl+S` save, `Ctrl+Shift+S` save as, `Ctrl+P` pin to the screen · `F1` or `?` lists every shortcut.

## Limitations

- **macOS and Linux have less than Windows**: no screen recording, and on Wayland no window snapping or scrolling capture. See [Differences per system](#differences-per-system).
- **Screen recording** (Windows) has no sound yet, records one monitor at a time, and a window is recorded as the area it had when you started (it does not follow the window if you move it). Windows N editions need the Media Feature Pack for it.
- **Text recognition reads the languages your system has**: those installed in Windows (Settings > Time & language > Language & region), those macOS supports, or the Tesseract languages you installed on Linux. It reads printed screen text well and handwriting poorly, and it can misread characters: *Find private info* is a help, not a guarantee.
- **Scrolling capture** starts where you are on the page and scrolls down from there, with simulated mouse wheel steps. It works in browsers, editors, chat apps and file managers; it can stop early on content that changes while scrolling (video, animations, lazy loading).

## Support Blink

Blink is free and stays free. If it saves you time:

- ⭐ **Star the repository**, it helps others find it.
- ☕ **Buy me a coffee** on [Ko-fi](https://ko-fi.com/blinkscreenshot).
- 🐛 **Report bugs and ideas** in [Issues](https://github.com/blink-screenshot/blink/issues/new/choose).

## Contributing

Pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test Blink on Windows, macOS and Linux, and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) describes the architecture, the release process and the design system.

## License

Blink is free software under the [GNU General Public License v3.0 or later](LICENSE). Components Blink includes, and their licenses, are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). The emoji stamps are [Twemoji](https://github.com/jdecked/twemoji) (CC-BY 4.0); the device mockups follow the proportions of [devices.css](https://github.com/picturepan2/devices.css) (MIT).
