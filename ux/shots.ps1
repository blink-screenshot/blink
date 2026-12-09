# Drives Blink on a Windows runner and takes a screenshot after every step.
$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int l, t, r, b; }
  [StructLayout(LayoutKind.Sequential)] public struct NID { public uint cbSize; public IntPtr hWnd; public uint uID; public Guid guid; }
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref NID id, out RECT r);
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Ansi)] public struct DEVMODE {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmDeviceName;
    public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra; public int dmFields;
    public int dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
    public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string dmFormName;
    public short dmLogPixels; public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
    public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight; }
  [DllImport("user32.dll")] public static extern int EnumDisplaySettings(string d, int m, ref DEVMODE dm);
  [DllImport("user32.dll")] public static extern int ChangeDisplaySettings(ref DEVMODE dm, int f);
  public static int SetRes(int w, int h) { var dm = new DEVMODE(); dm.dmSize = (short)Marshal.SizeOf(dm);
    EnumDisplaySettings(null, -1, ref dm); dm.dmPelsWidth = w; dm.dmPelsHeight = h; dm.dmFields = 0x80000 | 0x100000;
    return ChangeDisplaySettings(ref dm, 0); }
}
"@
[U]::SetProcessDPIAware() | Out-Null
$root = Split-Path $PSScriptRoot
$out = Join-Path $PSScriptRoot 'out'
New-Item -ItemType Directory -Force $out | Out-Null
$log = Join-Path $out 'log.txt'
function Log($m) { "$(Get-Date -Format HH:mm:ss) $m" | Tee-Object -Append -FilePath $log }
Log "SetRes 1920x1080: $([U]::SetRes(1920,1080))"
# GDI screen copies come out black on the runner (no active console session); Desktop
# Duplication works, so the whole session is recorded with ffmpeg's ddagrab and each shot
# is taken from that video afterwards, at the time logged here.
$ff = (Get-Command ffmpeg -ErrorAction SilentlyContinue).Source
Log "ffmpeg: $ff"
$video = Join-Path $out 'session.mkv'
$ffp = Start-Process $ff -ArgumentList '-hide_banner','-loglevel','error','-f','lavfi','-i','ddagrab=output_idx=0:framerate=10:draw_mouse=1','-vf','hwdownload,format=bgra','-c:v','ffv1','-t','240',"`"$video`"" -PassThru -RedirectStandardError (Join-Path $out 'ffmpeg.txt')
$t0 = Get-Date
Start-Sleep 3
$marks = @()
$exe = Join-Path $root 'target\release\Blink.exe'
$sample = Join-Path $PSScriptRoot 'sample.png'
$cfgDir = Join-Path $env:APPDATA 'Blink'

function Shot($name) {
  $script:marks += [pscustomobject]@{ name = $name; t = ((Get-Date) - $t0).TotalSeconds }
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $op = [System.Drawing.CopyPixelOperation]::SourceCopy -bor [System.Drawing.CopyPixelOperation]::CaptureBlt
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size, $op)
  $bmp.Save((Join-Path $out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose(); Log "shot $name"
}
Add-Type -AssemblyName System.Windows.Forms
function Move($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 150 }
function Down { [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero) }
function Up { [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
function RDown { [U]::mouse_event(8, 0, 0, 0, [UIntPtr]::Zero) }
function RUp { [U]::mouse_event(16, 0, 0, 0, [UIntPtr]::Zero) }
function Key([byte]$vk) { [U]::keybd_event($vk, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40; [U]::keybd_event($vk, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 300 }
function KeyDown([byte]$vk) { [U]::keybd_event($vk, 0, 0, [UIntPtr]::Zero) }
function KeyUp([byte]$vk) { [U]::keybd_event($vk, 0, 2, [UIntPtr]::Zero) }
function Drag($x1, $y1, $x2, $y2) { Move $x1 $y1; Down; for ($i = 1; $i -le 12; $i++) { Move ($x1 + ($x2 - $x1) * $i / 12) ($y1 + ($y2 - $y1) * $i / 12) } }
function StopBlink { Get-Process Blink -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1 }
function Cfg($json) { New-Item -ItemType Directory -Force $cfgDir | Out-Null; Set-Content (Join-Path $cfgDir 'config.json') $json }
function Tray { Start-Process $exe; Start-Sleep 4 }
function Capture($kind) { if ($kind) { Start-Process $exe -ArgumentList '--capture', $kind } else { Start-Process $exe -ArgumentList '--capture' }; Start-Sleep 2 }
$VK_ESC = 0x1B; $VK_SHIFT = 0x10; $VK_CTRL = 0x11; $VK_SNAP = 0x2C

# Something to capture: the sample page in a browser window, and Notepad with text.
$chrome = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
$prof = Join-Path $env:TEMP 'chr'
Start-Process $chrome -ArgumentList "--user-data-dir=$prof", '--no-first-run', '--no-default-browser-check', '--new-window', '--window-position=120,140', '--window-size=1250,820', "file:///$($sample -replace '\\','/')"
$txt = Join-Path $env:TEMP 'notes.txt'
Set-Content $txt "Release checklist`r`n`r`n1. Bump the version in Cargo.toml`r`n2. Add the changelog section`r`n3. Merge to main and test the pre-release`r`n4. Run Actions > Promote"
Start-Process notepad $txt
Start-Sleep 4
Shot '00-desktop'

# 1. First start: welcome window.
Remove-Item -Recurse -Force $cfgDir -ErrorAction SilentlyContinue
Tray
Start-Sleep 3
Shot '01-welcome'
Get-CimInstance Win32_Process -Filter "Name='Blink.exe'" | Where-Object { $_.CommandLine -like '*--welcome*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Start-Sleep 1

# 2. Capture overlay in every mode.
Capture $null
Move 700 500; Start-Sleep 1
Shot '02-overlay-hover-window'
Drag 300 300 900 650; Start-Sleep 1
Shot '03-overlay-dragging'
KeyDown $VK_SHIFT; Up; KeyUp $VK_SHIFT; Start-Sleep 1
Shot '04-overlay-adjust'
Key $VK_ESC; Key $VK_ESC; Start-Sleep 1
Capture $null
Key 0x54; Start-Sleep 3; Move 560 420; Start-Sleep 2
Shot '05-overlay-text'
Key 0x53; Move 700 500; Start-Sleep 1
Shot '06-overlay-scroll'
Key 0x52; Move 700 500; Start-Sleep 1
Shot '07-overlay-record'
Key $VK_ESC; Key $VK_ESC; Start-Sleep 1

# 3. Notification after a capture (copy only), and the capture menu / tray menu.
StopBlink
Cfg '{"last_version":"1.8.0","after_capture_open_editor":false,"after_capture_copy":true}'
Tray
Capture 'window'; Start-Sleep 2
Shot '08-toast-copied'
Start-Sleep 6
$h = [U]::FindWindow('BlinkResidentWindow', $null)
$nid = New-Object U+NID; $nid.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($nid); $nid.hWnd = $h; $nid.uID = 1
$r = New-Object U+RECT
$hr = [U]::Shell_NotifyIconGetRect([ref]$nid, [ref]$r)
Log "tray rect hr=$hr $($r.l),$($r.t),$($r.r),$($r.b)"
if ($hr -eq 0) { Move ([int](($r.l + $r.r) / 2)) ([int](($r.t + $r.b) / 2)); RDown; RUp; Start-Sleep 2; Shot '09-tray-menu'; Key $VK_ESC }
Move 900 500; KeyDown $VK_CTRL; Key $VK_SNAP; KeyUp $VK_CTRL; Start-Sleep 2
Shot '10-capture-menu'
Key $VK_ESC

# 4. "Ask me what to do".
StopBlink
Cfg '{"last_version":"1.8.0","after_capture_ask":true}'
Tray
Move 900 500; Capture 'window'; Start-Sleep 1
Shot '11-ask-menu'
Key $VK_ESC

# 5. Pin.
Start-Process $exe -ArgumentList '--pin', $sample; Start-Sleep 4
Move 400 300; Start-Sleep 1
Shot '12-pin'
Get-CimInstance Win32_Process -Filter "Name='Blink.exe'" | Where-Object { $_.CommandLine -like '*--pin*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }

# 6. Recording: countdown, bar, saving, notification.
StopBlink
Cfg '{"last_version":"1.8.0","after_capture_open_editor":false,"after_capture_copy":true}'
Tray
Capture 'record'; Start-Sleep 1
Move 700 500; Drag 300 250 1100 750; Up; Start-Sleep 1
Shot '13-record-countdown'
Start-Sleep 4
Shot '14-record-bar'
Capture 'record'; Start-Sleep 0.4
Shot '15-record-saving'
Start-Sleep 5
Shot '16-record-toast'
Get-ChildItem (Join-Path $env:LOCALAPPDATA 'Blink\recordings') -Recurse -Filter *.log -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_.FullName $out }

# 7. Editor and settings with the real Windows fonts.
StopBlink
Start-Process $exe -ArgumentList '--open', $sample; Start-Sleep 5
Shot '17-editor'
StopBlink
Start-Process $exe -ArgumentList '--settings'; Start-Sleep 4
Shot '18-settings'
StopBlink
Log 'stopping ffmpeg'
Start-Sleep 2
Stop-Process -Id $ffp.Id -ErrorAction SilentlyContinue
Start-Sleep 3
foreach ($m in $marks) {
  $ts = [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:0.00}', [Math]::Max(0, $m.t - 0.15))
  & $ff -hide_banner -loglevel error -y -ss $ts -i $video -frames:v 1 (Join-Path $out "$($m.name)-dda.png")
}
Get-ChildItem (Join-Path $env:USERPROFILE 'Videos\Blink') -Filter *.mp4 -ErrorAction SilentlyContinue | Copy-Item -Destination $out
Remove-Item $video -ErrorAction SilentlyContinue
Log 'done' 
