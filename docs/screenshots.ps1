# Regenerates docs/main.png and docs/settings.png from the running app.
# Usage: start Sundown, then run:  powershell -File docs\screenshots.ps1
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  public struct RECT { public int L, T, R, B; }
}
"@
$out = Join-Path $PSScriptRoot ''
$tray = [W]::FindWindow('SundownWnd', [NullString]::Value)
if ($tray -eq [IntPtr]::Zero) { throw 'Sundown is not running' }

function Shoot($panel, $name) {
  Start-Sleep -Milliseconds 700   # let the opening glide and page fade finish
  $r = New-Object W+RECT; [void][W]::GetWindowRect($panel, [ref]$r)
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  [void][W]::PrintWindow($panel, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose()
  $bmp.Save((Join-Path $out $name), [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  Write-Host "saved docs\$name"
}
function Click($panel, $x, $y) {
  $lp = [IntPtr](([int]$y -shl 16) -bor [int]$x)
  [void][W]::PostMessage($panel, 0x0202, [IntPtr]::Zero, $lp)   # WM_LBUTTONUP
}

$panel = [W]::FindWindow('SundownPanel', [NullString]::Value)
if ($panel -eq [IntPtr]::Zero -or -not [W]::IsWindowVisible($panel)) {
  [void][W]::PostMessage($tray, 0x8001, [IntPtr]::Zero, [IntPtr]0x0202)   # tray click
  Start-Sleep -Milliseconds 300
  $panel = [W]::FindWindow('SundownPanel', [NullString]::Value)
}
$r = New-Object W+RECT; [void][W]::GetWindowRect($panel, [ref]$r)
$s = ($r.R - $r.L) / 360.0                                          # DPI scale (panel is 360 px wide at 100%)
Shoot $panel 'main.png'
Click $panel (($r.R - $r.L) / 2) (($r.B - $r.T) - 64 * $s)             # the Settings row, above the shortcut footer
Shoot $panel 'settings.png'
Click $panel (40 * $s) (26 * $s)                                    # back
