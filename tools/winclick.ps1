param([int]$TargetPid, [int]$X, [int]$Y, [switch]$Client, [switch]$SendInput, [int]$HoldMs = 600, [int64]$Hwnd = 0)
# Post a left click into a window without touching the user's real cursor.
# X/Y are client coordinates of the window (including non-client offset when
# -Client is not given, i.e. the same frame tools/winshot.ps1 captures).
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win32Input {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@
$p = Get-Process -Id $TargetPid
$h = if ($Hwnd -ne 0) { [IntPtr]$Hwnd } else { $p.MainWindowHandle }
$wr = New-Object Win32Input+RECT
$cr = New-Object Win32Input+RECT
[Win32Input]::GetWindowRect($h, [ref]$wr) | Out-Null
[Win32Input]::GetClientRect($h, [ref]$cr) | Out-Null
$w = $wr.Right - $wr.Left
$ht = $wr.Bottom - $wr.Top
$cw = $cr.Right - $cr.Left
$ch = $cr.Bottom - $cr.Top
# Client origin inside the captured frame.
$origin = New-Object Win32Input+POINT
$origin.X = 0
$origin.Y = 0
[Win32Input]::ClientToScreen($h, [ref]$origin) | Out-Null
$offX = $origin.X - $wr.Left
$offY = $origin.Y - $wr.Top
if ($Client) { $cx = $X; $cy = $Y } else { $cx = $X - $offX; $cy = $Y - $offY }
if ($cx -lt 0 -or $cy -lt 0 -or $cx -ge $cw -or $cy -ge $ch) {
  Write-Error "click ($cx,$cy) outside client ${cw}x${ch}"
  exit 1
}
# Screen point, then the child window actually under it (Qt render surface).
$sp = New-Object Win32Input+POINT
$sp.X = $wr.Left + $offX + $cx
$sp.Y = $wr.Top + $offY + $cy
$target = [Win32Input]::WindowFromPoint($sp)
$pt = New-Object Win32Input+POINT
$pt.X = $cx
$pt.Y = $cy
$lp = [IntPtr](($cy -shl 16) -bor ($cx -band 0xffff))
[Win32Input]::SetForegroundWindow($h) | Out-Null
if ($SendInput) {
  # Real input path: a genuine cursor move and click, cursor restored afterwards.
  $saved = New-Object Win32Input+POINT
  [Win32Input]::GetCursorPos([ref]$saved) | Out-Null
  [Win32Input]::SetCursorPos($sp.X, $sp.Y) | Out-Null
  Start-Sleep -Milliseconds 150
  # The game renders a few frames a second, so hold the press long enough for
  # a frame to sample the touch; a quick click can fall between frames.
  [Win32Input]::mouse_event(0x0002, 0, 0, 0, [IntPtr]::Zero)
  Start-Sleep -Milliseconds $HoldMs
  [Win32Input]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)
  Start-Sleep -Milliseconds 120
  [Win32Input]::SetCursorPos($saved.X, $saved.Y) | Out-Null
  $how = "sendinput"
} else {
  [Win32Input]::PostMessage($target, 0x0200, [IntPtr]::Zero, $lp) | Out-Null
  [Win32Input]::PostMessage($target, 0x0201, [IntPtr]1, $lp) | Out-Null
  Start-Sleep -Milliseconds $HoldMs
  [Win32Input]::PostMessage($target, 0x0202, [IntPtr]::Zero, $lp) | Out-Null
  $how = "postmessage"
}
"$how click client ($cx,$cy) screen ($($sp.X),$($sp.Y)) hwnd $target window ${w}x${ht} client ${cw}x${ch} offset ($offX,$offY)"
