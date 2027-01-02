# Changelog

All notable changes to Blink, per version. Every version is on [GitHub](https://github.com/blink-screenshot/blink/releases) with its downloads; the release notes are taken from this file.

## [1.9.0] - 2027-01-02

### New features

- **Blink for macOS.** For macOS 12 and newer, on Apple silicon and Intel. Capture a region, a window, a screen or a whole scrolling page, copy text and tables off the screen, and use the same editor, redaction, backgrounds, mockups, pins and history as on Windows. Press `Cmd+Shift+2` to start. Blink is not notarized by Apple yet, so macOS stops it the first time: choose *Open Anyway* in *System Settings > Privacy & Security*.
- **Blink for Linux.** For 64-bit Linux from Ubuntu 22.04, Debian 12 or Fedora 36, as a .deb package or a .tar.gz that works on any distribution. On X11 it does nearly everything the Windows version does. On Wayland it captures regions, screens and text; Wayland does not let an app see or scroll other windows, so snapping to windows and scrolling capture are not available there.
- **What is still Windows only:** screen recording, capturing one pane inside a window, overriding a hotkey another app has taken, and dragging a screenshot out of the editor. These versions are new, so please [report](https://github.com/blink-screenshot/blink/issues/new/choose) what does not work on your computer.

## [1.8.2] - 2026-12-21

### Improvements

- **Better screenshots of HDR screens (experimental).** With *Tone map HDR screens* on, a few very bright pixels, such as a small sun or a reflection, no longer make every other bright part of the picture duller: they turn white and the rest keeps its brightness. Bright gradients, like a sky, show smoother transitions instead of visible bands. Ordinary apps look exactly as before. `%LOCALAPPDATA%\Blink\hdr.log` now also shows the brightest pixel next to the peak Blink used.

## [1.8.1] - 2026-12-17

### Improvements

- **Snap a pinned screenshot to the side of the screen.** Drag a pin against the left or right edge, into a corner or to the top, or press `Win` + an arrow key, and it snaps into place like any other window. The screenshot is shown whole inside it. Dragging an edge still keeps the screenshot's shape; hold `Shift` while you drag to give the pin any size you like.
- **Scrolling capture starts where you are.** It no longer jumps to the top of the page first, but captures from the part you see and scrolls down from there. Want the whole page? Scroll to the top before you start.

### Bug fixes

- **Even spacing in every explanation.** The explanation behind the **i** next to *Theme* in Settings > General still stretched the spaces between words to fill each line. It now looks like all the others. Reported by @silverwings15 in #36.
- **A sharper "i" on the info buttons.** The dot of the **i** was bolder than the line under it and a little blurry. Both are now equally wide and sit on whole screen pixels, so they look crisp at every scaling. Reported by @silverwings15 in #36.

## [1.8.0] - 2026-12-10

### New features

- **Start a capture from the command line.** `Blink --capture` opens the capture overlay, so a script, a launcher or a key on a macro keyboard can start a screenshot. Add `window`, `screen`, `screens`, `scrolling`, `text`, `record` or `last` for the other kinds of capture (`record` again stops the recording). When Blink is already running it captures at once; otherwise Blink starts and then captures. Suggested by @lollita in #33.
- **Drag a screenshot straight into another app.** Drag the *Copy* button in the editor into a chat, a mail, a document or a folder, and the screenshot lands there as a PNG file. On a pinned screenshot, hold `Ctrl` and drag the image. The other way round works too: drop an image file on the editor, or paste a picture with `Ctrl+V`, and it becomes an object you can move and resize on top of the screenshot.
- **Copy and close in one go.** `Ctrl+Enter` in the editor copies the screenshot and closes the editor: the quickest way out after drawing one arrow. `Ctrl+D` duplicates the selected annotation (a numbered step counts on), and `Ctrl+F` finds private info. When Blink has spotted e-mail addresses, phone numbers or other private info, the status bar says so, and a click shows what to hide.
- **A preview in the notification.** The notification after a capture shows a thumbnail of the screenshot, and a *Copy* button when it was not copied yet.
- **Pick a color from the screen.** The magnifier in the capture overlay shows the color under the mouse as a hex code, with a reminder that `C` copies it.
- **Find a saved screenshot in one click.** When Blink tells you a screenshot was saved (right after the capture, or after *Save* or *Save as* on the notification), click the notification and its folder opens with the file selected. *Save as* on the notification now also confirms where it saved. In the editor, the message after saving has a *Show in folder* button; when the editor closes after saving, the notification takes over. After a capture that was saved straight away, *Edit* on the notification still opens the editor.
- **Minimize and maximize a pin.** A pinned screenshot has minimize and maximize buttons next to close. Maximized, it fills the screen without covering the taskbar.
- **Start with the last background and mockup.** Turn on *Start with the last background and mockup* in Settings > Editor, and a new screenshot opens with the background or device mockup on when the last one had it.
- **Choose how you work on the first start.** The welcome window asks what should happen after a capture: edit first, copy right away, or ask each time.

### Improvements

- **Screenshots go to the clipboard straight away.** New installs copy every capture to the clipboard, like `Win+Shift+S`, also when the editor opens. Your existing setting stays as it was.
- **Click the tray icon to capture.** A left click on Blink's icon in the taskbar corner now starts a region capture; the right button opens the menu. Prefer the old way? Turn off *Click the tray icon to capture a region* in Settings > General.
- **Esc closes the editor without asking once the screenshot is safe.** After you copied or saved it, `Esc` simply closes. Annotations you have not copied or saved are still asked about.
- **The editor opens at 100%.** A screenshot that nearly fits is shown at its real size instead of slightly shrunk and blurry, and the window makes room for the whole toolbar on one row. When you open the background panel, the window grows instead of squeezing the screenshot.
- **A calmer editor.** Tool buttons line up at the same height, with or without labels. The settings bar under the toolbar wraps onto a second row instead of cutting options off, groups are no longer boxed in, and numbers show without decimals. The screenshot gets a thin outline so a white image stands out from the background, and the background panel folds away from its own header.
- **Mockups no longer crop your screenshot.** With *Auto*, the new default, a screenshot fills the device screen unless that would cut off more than a sliver; then it is shown whole.
- **Settings save themselves.** Every change applies right away, so the *Save* button is gone. *Restore defaults* asks first, and the pages have icons. *After capture* is one clear choice (open in editor, pin, only copy or save, or ask each time) with copy and save as extras on top. The explanations behind the **i** buttons are shorter.
- **The ask menu after a capture** puts your usual choice on top, in bold, so `Enter` takes it, and has *Save as...* too.
- **One name per capture mode.** The tray menu, the capture bar and Settings all say *Region / window*, *This screen*, *Scrolling*, *Text* and *Record*. The capture bar is pink for every mode except recording, which stays red, shows `W` for region, and lists `Shift` (adjust) and `L` (last area). On narrower screens it shows only the active mode's name.
- **Saving a recording no longer looks like recording.** The bar shows a progress line and a check mark instead of a red dot. The zoom level on a pin looks like a button, like the opacity next to it.
- **No more restart after fixing Print Screen.** When you switch off the Windows setting that gives Print Screen to the Snipping Tool, Blink takes the key over straight away.
- **Sharper text in the editor, settings and other windows.** Text is drawn with font hinting now, which makes it crisper, most of all at 125% and 150% scaling. Letters and words are also spaced more evenly. It is still not Windows' own ClearType, which these windows cannot use, but it comes closer. Reported by @silverwings15 in #36.
- **Even spacing in explanations.** The text that opens when you click an **i** in Settings no longer stretches the spaces between words to fill each line. Reported by @silverwings15 in #36.
- **Square checkboxes, and a pipette to pick a color.** Checkboxes are small squares with rounded corners now instead of circles. *Pick from screenshot* in the custom color picker shows the same pipette as the eyedropper button next to the colors, instead of a drop.
- **Softer arrows and more room.** The arrows of drop-down lists and of the version list in *What's new* have rounded corners like the other icons, and checkboxes, radio buttons and the Settings menu leave a little more space between icon and text. The icons and names in the Settings menu line up, and the **i** buttons and the *Text* and *Step* tool icons sit exactly in the middle.
- **Tidier release notes.** *What's new* shows the lead of each item in bold and no longer shows stray `*` marks.

### Bug fixes

- **A clear message when the editor cannot start.** On computers without OpenGL 2.0 (often virtual machines and remote desktops) Blink now says so, and puts the screenshot on the clipboard so it is not lost.
- **The "i" sits in the middle of its circle.** The letter on the info buttons in Settings was a little too low or off to the side. Reported by @silverwings15 in #36.

## [1.7.1] - 2026-12-04

### Bug fixes

- **Settings and other windows look right in light mode.** When Windows was set to light mode, the settings, editor, update and welcome windows could open with a plain default look (blue highlights, square checkboxes, tighter spacing) until you switched the theme. They now open with Blink's own look straight away. Reported by @silverwings15 in #30.
- **No more border around window screenshots.** A screenshot of a window on Windows 11 included the thin outline Windows draws around it, with a bit of the desktop showing through on every edge. Blink now leaves that outline out. Maximized windows were not affected. Reported by @silverwings15 in #31.

## [1.7.0] - 2026-12-01

### New features

- **Adjust the selection before you capture.** Turn on *Adjust the selection before capturing* in Settings > Capture, and a region you drag or a window you click stays on the screen. Drag its edges or corners to make it bigger or smaller, drag inside it to move it, or use the arrow keys to move it a pixel at a time (with `Shift`: resize it). Click inside it or press `Enter` to capture. The setting is off, so capturing stays as quick as it was: hold `Shift` while you let go of the mouse to adjust just this once. `F`, `A` and `L` always capture at once. Suggested by @ms-2525 in #28.
- **Repeat the last capture.** *Repeat last capture* in the tray menu takes the same area of the screen again, without the overlay, with the same name and after-capture steps. Give it a hotkey of your own in Settings > Hotkeys (it has none, because every Print Screen combination is taken), or press `L` in the capture overlay. It works after a region, a window, a screen, all screens or the active window. Suggested by @qhoato in #25.
- **Cut out a strip.** The new *Cut out* tool in the editor (`U`, next to Crop) removes a strip from the middle of a screenshot and joins the parts on either side, for example the empty space in a long page. Drag down over the rows you want gone, or sideways for columns: the strip that goes is shaded while you drag. Annotations after the strip move with the image, and `Ctrl+Z` brings it all back. Suggested by @qhoato in #26.
- **Türkçe.** Blink now also speaks Turkish (Settings > General > Language). Thanks to @digitalman53 (#27).

## [1.6.2] - 2026-11-24

### New features

- **Copy a whole table with one click.** In the capture overlay's *Text* mode, move the mouse onto the border of a table: the whole table lights up, and a click copies it as a table. Inside the table, pointing still copies the line under the mouse, as before.

### Improvements

- **Tables with borders come out right.** When a table has lines between its rows and columns, Blink now follows those lines: a cell with two lines of text stays one cell instead of becoming an extra row, and a header that starts to the left of the values under it lands in their column. This works in the capture overlay and when you select text in the editor.

### Bug fixes

- **Headers in the wrong column.** In tables without borders, a long header over centred values (for example a column of crosses) could end up in the column next to it.

## [1.6.1] - 2026-11-24

### Bug fixes

- **Resizing a pin is smooth.** Dragging an edge of a pin or zooming it with `Ctrl` + scroll stuttered, most of all with a large screenshot. The pin now follows the mouse at once and sharpens the screenshot as soon as you let go.
- **No more black screenshots with *Tone map HDR screens* on.** On some PCs the screen came out completely black with this setting. Blink now checks the HDR picture against the normal screenshot and keeps the normal one when the HDR picture is empty, and writes what happened to `%LOCALAPPDATA%\Blink\hdr.log`. If your HDR screenshots still look wrong, please send us that file.

## [1.6.0] - 2026-11-24

### New features

- **Name your screenshots, and sort them into folders.** In Settings > Output, *File name and folders* now takes variables such as `{date}`, `{time}`, `{app}` (the program you captured, like `chrome`), `{mode}`, `{width}`, `{user}` and `{n}` (a number that counts up). Type `\` to make a folder: `{year}-{month}\{app}_{time}` puts every month in a folder of its own. Pick a ready-made pattern (one folder, a folder per month, per app, or both, or numbered), or click a variable to insert it; the example below shows what your next file will be called. Recordings follow the same pattern. Your current names stay exactly as they were. Suggested by @bqoun in #17.
- **Opening your screenshots folder shows the newest one.** *Open screenshots folder* in the tray menu and *Open* in Settings select your newest screenshot in Explorer, also when it is in one of the new folders, so you do not have to scroll down to find it.

### Improvements

- **Pins appear at once.** Pinning a screenshot no longer takes a moment: the pin opens the instant you press it. Drag an edge to resize it (it keeps its shape), and right-click it for every option.
- **A push pin instead of the word.** The notification after a capture and the editor's toolbar show a pin icon for pinning; the *Ask me what to do* menu says *Pin*.
- **More room in the pin's bar**, so its buttons no longer sit cramped together.

### Bug fixes

- **The editor's toolbar in a small window.** The tools now move to a second row instead of running under Copy, Save and the other buttons on the right, and every group of buttons lines up and sits in the middle of the bar.

## [1.5.0] - 2026-11-24

### New features

- **Pin a screenshot to the screen.** Choose *Pin* on the notification after a capture, in the *Ask me what to do* menu, with the Pin button in the editor (`Ctrl` + `P`), or turn on *Pin to the screen* in Settings > General > After capture. The screenshot opens in a small window without a frame that stays above your other windows, right where you took it, so you can keep a value, a design or instructions in view while you work. Its bar has *On top* (Blink remembers your choice for the next pin), *Copy*, *Save as*, *Edit* and the opacity, to see through it to what is below. Drag it anywhere to move it, resize it with `Ctrl` + scroll or the corner, double-click for 100%, `Esc` closes it.
- **Copy tables as tables.** When the text you copy from the screen or select in the editor is a table, Blink keeps its rows and columns: paste it into Excel and every value lands in its own cell; Word, Outlook and Teams make a real table of it. The label in the capture overlay and the notification say when a table was found. In the editor, *As text* next to *Copy table* copies it as plain text instead.

## [1.4.0] - 2026-11-23

### New features

- **Screenshots of HDR screens (experimental).** With HDR on in Windows, bright parts of HDR games, videos and photos came out as flat white in a screenshot. Turn on *Tone map HDR screens* in Settings > Capture and Blink brings them back with their detail and colour. It only does something on screens that have HDR on; on other screens nothing changes. Ordinary apps look the same, though white can come out a little less bright when there is HDR content on the same screen. Not for scrolling captures or recordings. It is off by default: if a screenshot looks wrong with it, turn it off and let us know.

## [1.3.3] - 2026-11-21

### Improvements

- **Blink uses less memory**, most of all with large screenshots and on 4K screens: in the editor (also while you blur or pixelate a large area), in the settings and other windows, while the capture overlay is open and during a scrolling capture. Nothing looks different: every screenshot comes out pixel for pixel the same.
- **Blurring a large area is faster** in the editor: about twice as fast when you blur most of a 4K screenshot.

## [1.3.2] - 2026-11-21

### Improvements

- **Smooth recordings on 4K screens.** Recording kept up badly on high-resolution screens, so videos played back at a few frames per second. Blink now prepares each frame on all processor cores and hands it to the video encoder separately, so capturing never waits for encoding.
- **Half size on sharp screens.** On a screen at 200% scaling or more, recordings are made at half size, which looks like the same screen at 100%: text stays readable, files are four times smaller, and recording and saving are much faster. Choose *Full resolution* in Settings > Recording to keep every pixel.
- **Saving is much faster**, after a recording and in the clip window: the pointer, clicks and keys are now drawn only where they are, instead of converting every whole frame twice.
- **The GIF size estimate is ready sooner.**
- **The clip window starts on GIF** and has a **Save** button that saves straight to your recordings folder, next to *Save as...*.

## [1.3.1] - 2026-11-21

### Bug fixes

- **Screen recording works.** In 1.3.0 the recorder closed as soon as the countdown appeared, and the notification only said it stopped unexpectedly. If a recording ever fails now, the notification and `recorder.log` say why.

## [1.3.0] - 2026-11-21

### New features

- **Record your screen as MP4 or GIF.** Press `Ctrl` + `Alt` + `Shift` + `Print Screen`, or choose *Record* in the capture overlay (key `R`), and pick a region, a window or a screen. After a 3-2-1 countdown a small bar next to the area shows the time, with pause, stop and discard; the tray icon turns into a red dot. Stop with the same hotkey, the stop button or the tray menu. Recordings go to Videos\Blink.
- **A notification after each recording**, like after a screenshot: *Recording saved (0:12, 3.4 MB)* with *Edit*, *As GIF* and *Copy*. Copy puts the file itself on the clipboard, so you can paste it straight into Teams, Slack, an e-mail or a folder.
- **The clip window.** *Edit* opens the recording: play it, drag the handles to cut off the start and the end, switch the mouse pointer, its highlight, the click rings and the keys on or off, and save as MP4 or GIF. Before you save, it shows roughly how large the file will be.
- **Clicks and keys in your recordings.** A ring shows where you click (orange for the left button, blue for the right), and a soft circle can follow the pointer. In Settings > Recording you can also show keys: *Shortcuts and clicks only* shows combinations like `Ctrl` + `C`, keys like `F5` or `Enter` and `Ctrl` + click, but never what you type, so passwords stay out of the video. Off by default.
- **Settings > Recording**: MP4 or GIF, 15 or 30 frames per second, the largest GIF width, the countdown, the highlights, the keys and the folder.

### Improvements

- Blink uses the video encoder that is part of Windows, so the download hardly grew. On Windows N editions recording needs the Media Feature Pack; Blink tells you if it is missing.

## [1.2.0] - 2026-11-21

### New features

- **History.** Your latest screenshots are under *History* in the tray menu, each with a small preview. Click one to copy it again: the same notification as after a capture appears, with *Edit*, *Save* and *Save as*. By default Blink keeps the last 10 screenshots for 24 hours and then deletes them. In Settings > Capture you choose how many it keeps (0 turns History off) and for how many hours or days, or without a time limit, and you can clear it there. They are stored only on your PC.
- **Read QR codes.** In the capture overlay, point at a QR code: it lights up and the label shows what it says. Click to copy it, or `Ctrl` + click to open a link in your browser (only web links open; anything else is copied).
- **Mouse pointer in screenshots.** Turn on *Include the mouse pointer* in Settings > Capture. In the editor the pointer is a separate object you can move, resize or delete; Copy and Save draw it into the screenshot.
- **Deutsch, Français, Español and Português.** Blink now also speaks German, French, Spanish and Brazilian Portuguese (Settings > General > Language).

### Improvements

- **A hand over handles you can drag.** In the editor the pointer turns into a hand over the round end points of arrows and lines and the pointer of a speech bubble, and closes while you drag one, so you can see you are in the right spot.

## [1.1.3] - 2026-11-19

### Improvements

- **Find private info finds shorter keys.** A random-looking run of 12 or more letters and digits (upper case, lower case and digits mixed, like `Xk9mP2vL7qR4tZ` or the end of `pk_test_51H8aBcD2eFgH3iJ`) is now suggested as a key; before, it took 20. Licence names, version numbers and ordinary words with digits are still left alone.

## [1.1.2] - 2026-11-19

### Improvements

- **More text is read in dark mode.** Blink already read dark screens a second time with the colours inverted, but kept only lines the first reading had missed entirely. Now it keeps, line by line, the reading that found the most text, so words that one reading skips (often names) are less likely to go missing when you copy text or use *Find private info*.

## [1.1.1] - 2026-11-19

### Improvements

- **Text in dark mode is read much better.** Light text on a dark background (dark themes, code editors, terminals) often came back as *No text found*. Blink now also reads dark areas inverted, so copying text and *Find private info* work there too.
- **Find private info also finds passwords without a label.** A word like `Winter2026!` or `P@ssw0rd` (upper and lower case, a digit and a symbol) is now suggested even when there is no *Password:* in front of it. Ordinary text and code are left alone.

## [1.1.0] - 2026-11-19

### New features

- **Copy text from the screen.** The capture overlay has a new mode, *Text* (press `T`, or the new hotkey `Ctrl + Alt + Print Screen`, or *Copy text from the screen* in the tray menu). Blink reads the screen while you aim, and the text it found lights up. Click a line to copy it, `Ctrl` + click to copy its whole paragraph, drag to copy all text in a region, or click a window without text under the mouse to copy the text of that window. The label next to the selection shows what will be copied. A notification shows the start of the copied text, with *Open in editor* to select more precisely.
- **Select text (OCR)** in the editor (`X`): drag over text to select it like in a document, or drag a box around it. Double-click selects a line, triple-click a paragraph, `Ctrl + A` everything. Copy it with `Ctrl + C` or the *Copy text* button next to the selection, or hide it with *Hide*, which covers it in the mode of the redaction tool. *Copy all* copies all text in the (cropped) image.
- **Hide text with one click** in the redaction tool: the word under the mouse lights up, or the whole item when it is private info (an e-mail address, a key, an IBAN over several words, ...), and a click hides it. Dragging still hides any area, for things that are not text.
- **Find private info** (in the redaction tool and the text tool): Blink reads the screenshot and suggests what to hide: e-mail addresses, phone numbers, IBANs, card numbers, IP addresses, keys and tokens, passwords and Dutch citizen service numbers (BSN). Click a suggestion to leave it out, pick blur, pixelate or black box, and hide the rest in one step (one undo). It is a suggestion, not a guarantee: check the screenshot yourself.

Text recognition uses the OCR engine built into Windows 10 and 11. It runs on your PC, needs no download and no internet, and reads the languages installed in Windows (Settings > Time & language > Language & region).

## [1.0.0] - 2026-11-19

### New features

- **The first public release of Blink**, a free, open-source screenshot tool for Windows 10 and 11.
- **Capture** a region, a window, an inner pane (Ctrl + click), the screen under the mouse, all screens, the active window, or a whole **scrolling page**.
- **Annotate** with arrows, lines, shapes, freehand, highlighter, text, speech bubbles, numbered steps and emoji stamps, and crop.
- **Redact** with blur, pixelate or a black box. The blur cannot be undone to reveal the text.
- **Present** your screenshot on a background or in a device mockup, with padding, rounded corners and shadow.
- **Save** as PNG, JPEG, WebP or BMP, or copy it. A notification after each screenshot offers Edit, Save and Save as.
- Configurable hotkeys, start with Windows, English and Dutch, dark and light theme.
- **Updates**: Blink checks GitHub once a day (you can turn this off) and installs an update with one click, after verifying its checksum. Settings > Updates shows what changed in each version.
