param([int]$TargetPid, [string]$Out, [int64]$Hwnd = 0)
# Capture one window as it is drawn. PrintWindow first (no focus needed); if the
# window is GPU-composited and comes back blank, grab its screen rectangle.
Add-Type -AssemblyName System.Drawing
Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();' -Name Dpi -Namespace Win
[Win.Dpi]::SetProcessDPIAware() | Out-Null
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win32Capture {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p = Get-Process -Id $TargetPid
$h = if ($Hwnd -ne 0) { [IntPtr]$Hwnd } else { $p.MainWindowHandle }
$r = New-Object Win32Capture+RECT
[Win32Capture]::GetWindowRect($h, [ref]$r) | Out-Null
$w = $r.Right - $r.Left
$ht = $r.Bottom - $r.Top
if ($w -le 0 -or $ht -le 0) { Write-Error "bad window rect"; exit 1 }

function Save-Bitmap($bmp, $path) { $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png) }

$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
[Win32Capture]::PrintWindow($h, $hdc, 2) | Out-Null
$g.ReleaseHdc($hdc)
$g.Dispose()

# PrintWindow on a GPU surface often returns a flat fill; fall back to the screen.
$first = $bmp.GetPixel(0, 0)
$flat = $true
for ($y = 0; $y -lt $ht; $y += 17) {
  for ($x = 0; $x -lt $w; $x += 17) {
    if ($bmp.GetPixel($x, $y) -ne $first) { $flat = $false; break }
  }
  if (-not $flat) { break }
}
$mode = "printwindow"
if ($flat) {
  $g2 = [System.Drawing.Graphics]::FromImage($bmp)
  $g2.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($w, $ht)))
  $g2.Dispose()
  $mode = "screen"
}
Save-Bitmap $bmp $Out
$bmp.Dispose()
Write-Output "$Out ${w}x${ht} via $mode"
