param([int]$TargetPid, [int]$Vk, [int]$HoldMs = 300, [int64]$Hwnd = 0, [int]$Taps = 1, [int]$Vk2 = 0, [switch]$KeyUp)
# Press one emulated 3DS button by sending a real keyboard event for the key
# Azahar has bound to it. Posted WM_KEYDOWN messages are ignored by the Qt
# frontend, so this goes through keybd_event: the window has to be foreground,
# which is what the focus call below is for.
# Default Azahar mapping: A=65(65) L=81(Q) R=87(W) Start=77(M) Select=78(N)
# and the circle pad on the arrow keys, so Up=38 walks forward.
Add-Type -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
[DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
[DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool f);
[DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
'@ -Name K -Namespace Win
$p = Get-Process -Id $TargetPid
$h = if ($Hwnd -ne 0) { [IntPtr]$Hwnd } else { $p.MainWindowHandle }
# SetForegroundWindow is refused while another app owns the foreground, so
# restore first: a restored window can take focus.
$fg = [Win.K]::GetForegroundWindow()
$fgThread = [Win.K]::GetWindowThreadProcessId($fg, [IntPtr]::Zero)
$myThread = [Win.K]::GetCurrentThreadId()
if ($fgThread -ne $myThread) { [Win.K]::AttachThreadInput($myThread, $fgThread, $true) | Out-Null }
[Win.K]::ShowWindow($h, 9) | Out-Null
[Win.K]::BringWindowToTop($h) | Out-Null
[Win.K]::SetForegroundWindow($h) | Out-Null
if ($fgThread -ne $myThread) { [Win.K]::AttachThreadInput($myThread, $fgThread, $false) | Out-Null }
Start-Sleep -Milliseconds 200
if ($KeyUp) {
    [Win.K]::keybd_event([byte]$Vk, 0, 2, [UIntPtr]::Zero)
    if ($Vk2 -ne 0) { [Win.K]::keybd_event([byte]$Vk2, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 80
    "key up $Vk (extra $Vk2) on hwnd $h"
    exit 0
}
if ($Vk2 -ne 0) { [Win.K]::keybd_event([byte]$Vk2, 0, 0, [UIntPtr]::Zero) }
for ($i = 0; $i -lt $Taps; $i++) {
    [Win.K]::keybd_event([byte]$Vk, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds $HoldMs
    [Win.K]::keybd_event([byte]$Vk, 0, 2, [UIntPtr]::Zero)
    if ($i -lt $Taps - 1) { Start-Sleep -Milliseconds 60 }
}
if ($Vk2 -ne 0) { [Win.K]::keybd_event([byte]$Vk2, 0, 2, [UIntPtr]::Zero) }
Start-Sleep -Milliseconds 80
"key $Vk held ${HoldMs}ms x$Taps (extra $Vk2) on hwnd $h"
