# Regenerates the README screenshots (main and settings pages, dark and light)
# from the installed app, then starts it again as usual.
# Usage:  powershell -File docs\screenshots.ps1
param([string]$Exe = "$env:LOCALAPPDATA\Programs\Sundown\sundown.exe")
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  public struct RECT { public int L, T, R, B; }
}
"@
if (-not (Test-Path $Exe)) { throw "Sundown isn't installed at $Exe" }

function Stop-Sundown {
  $tray = [W]::FindWindow('SundownWnd', [NullString]::Value)
  if ($tray -ne [IntPtr]::Zero) { [void][W]::PostMessage($tray, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2 }   # WM_CLOSE
}
function Shoot($panel, $name) {
  Start-Sleep -Milliseconds 700   # let the opening glide and page fade finish
  $r = New-Object W+RECT; [void][W]::GetWindowRect($panel, [ref]$r)
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  [void][W]::PrintWindow($panel, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose()
  $bmp.Save((Join-Path $PSScriptRoot $name), [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  Write-Host "saved docs\$name"
}
function Click($panel, $x, $y) {
  [void][W]::PostMessage($panel, 0x0202, [IntPtr]::Zero, [IntPtr](([int]$y -shl 16) -bor [int]$x))   # WM_LBUTTONUP
}

Stop-Sundown
foreach ($theme in 'dark', 'light') {
  $env:SUNDOWN_THEME = $theme          # read by the app at start; see src/platform/theme.rs
  Start-Process $Exe                   # opened by hand, so it shows its panel
  Start-Sleep 3
  $panel = [W]::FindWindow('SundownPanel', [NullString]::Value)
  if ($panel -eq [IntPtr]::Zero) { throw 'the panel did not open' }
  $r = New-Object W+RECT; [void][W]::GetWindowRect($panel, [ref]$r)
  $s = ($r.R - $r.L) / 360.0           # DPI scale (the panel is 360 px wide at 100%)
  Shoot $panel "main-$theme.png"
  Click $panel (($r.R - $r.L) / 2) (($r.B - $r.T) - 64 * $s)   # the Settings row, above the shortcut hints
  Shoot $panel "settings-$theme.png"
  Stop-Sundown
}
Remove-Item Env:SUNDOWN_THEME
Start-Process $Exe -ArgumentList '--startup'   # back to normal, quietly in the tray
