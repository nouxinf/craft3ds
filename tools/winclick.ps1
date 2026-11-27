param([int]$TargetPid, [int]$X, [int]$Y, [switch]$Client, [switch]$SendInput, [int]$HoldMs = 600, [int64]$Hwnd = 0, [switch]$Release)
# Click into the emulator window at X/Y of the captured frame (window
# coordinates, title bar included, unless -Client). The emulator is raised to
# the front first: a click aimed at the game must never land in whatever window
# happens to be on top, and Windows refuses SetForegroundWindow from a
# background process unless its thread is attached to the foreground thread.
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
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool f);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@
$p = Get-Process -Id $TargetPid
$h = if ($Hwnd -ne 0) { [IntPtr]$Hwnd } else { $p.MainWindowHandle }
if ($Release) {
    # Clear a touch the emulator still thinks is held: a press whose release was
    # lost (window raised mid-press) leaves the touch screen stuck down and the
    # game ignores every later tap.
    [Win32Input]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 150
    "released mouse button"
    exit 0
}

# Raise the window, then measure it: restoring a maximised window changes its
# rect, so a rect taken before the raise would put the click in the wrong place.
$fg = [Win32Input]::GetForegroundWindow()
$fgPid = 0
$fgThread = [Win32Input]::GetWindowThreadProcessId($fg, [ref]$fgPid)
$myThread = [Win32Input]::GetCurrentThreadId()
if ($fgThread -ne $myThread) { [Win32Input]::AttachThreadInput($myThread, $fgThread, $true) | Out-Null }
if ([Win32Input]::IsIconic($h)) { [Win32Input]::ShowWindow($h, 9) | Out-Null }
[Win32Input]::BringWindowToTop($h) | Out-Null
[Win32Input]::SetForegroundWindow($h) | Out-Null
if ($fgThread -ne $myThread) { [Win32Input]::AttachThreadInput($myThread, $fgThread, $false) | Out-Null }
Start-Sleep -Milliseconds 250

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
$sp = New-Object Win32Input+POINT
$sp.X = $wr.Left + $offX + $cx
$sp.Y = $wr.Top + $offY + $cy
$target = [Win32Input]::WindowFromPoint($sp)
$owner = 0
[Win32Input]::GetWindowThreadProcessId($target, [ref]$owner) | Out-Null
if ($owner -ne $TargetPid) {
  Write-Error "click would land on pid $owner, not the emulator $TargetPid"
  exit 1
}
$lp = [IntPtr](($cy -shl 16) -bor ($cx -band 0xffff))
if ($SendInput) {
  # Real input path: a genuine cursor move and click, cursor restored afterwards.
  $saved = New-Object Win32Input+POINT
  [Win32Input]::GetCursorPos([ref]$saved) | Out-Null
  [Win32Input]::SetCursorPos($sp.X, $sp.Y) | Out-Null
  Start-Sleep -Milliseconds 150
  # The game renders a few tens of frames a second, so hold the press long
  # enough for a frame to sample the touch; a quick click can fall between frames.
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
