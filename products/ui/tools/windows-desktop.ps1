# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# What the tests that click find on this machine's desktop: its windows,
# and whether a click sent with SendInput reaches a plain window of ours.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  public delegate bool Each(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
  [StructLayout(LayoutKind.Explicit, Size = 40)] public struct I { [FieldOffset(0)] public uint type; [FieldOffset(20)] public uint flags; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(P p);
  [DllImport("user32.dll", SetLastError = true)] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out P p);
  [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint n, ref I i, int size);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  public static string Name(IntPtr h) { var c = new StringBuilder(200); var t = new StringBuilder(200); GetClassNameW(h, c, 200); GetWindowTextW(h, t, 200); R r; GetWindowRect(h, out r);
    return h + " " + c + " '" + t + "' " + r.l + "," + r.t + " " + (r.r - r.l) + "x" + (r.b - r.t) + ((GetWindowLongW(h, -20) & 8) != 0 ? " topmost" : ""); }
  public static string Click(uint flags) { var i = new I(); i.type = 0; i.flags = flags; uint n = SendInput(1, ref i, 40); return n + (n == 0 ? " error " + Marshal.GetLastWin32Error() : ""); }
}
'@
"screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds), session $((Get-Process -Id $PID).SessionId)"
$each = [W+Each]{ param($h, $l) if ([W]::IsWindowVisible($h)) { Write-Host "  $([W]::Name($h))" }; $true }
[void][W]::EnumWindows($each, [IntPtr]::Zero)
foreach ($top in $false, $true) {
    $script:clicks = 0
    $f = New-Object System.Windows.Forms.Form
    $f.StartPosition = 'Manual'; $f.Location = '120,120'; $f.Size = '300,200'; $f.TopMost = $top
    $f.Add_MouseDown({ $script:clicks++ })
    $f.Show(); [System.Windows.Forms.Application]::DoEvents()
    $front = [W]::SetForegroundWindow($f.Handle)
    $moved = [W]::SetCursorPos(260, 240)
    $p = New-Object W+P; [void][W]::GetCursorPos([ref]$p)
    $down = [W]::Click(2); $up = [W]::Click(4)
    foreach ($n in 1..30) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
    "a window of ours (topmost $top) $($f.Handle): front $front, cursor moved $moved to $($p.x),$($p.y), sent $down and $up, clicks $script:clicks"
    "  under the cursor: $([W]::Name([W]::WindowFromPoint($p)))"
    "  in front: $([W]::Name([W]::GetForegroundWindow()))"
    $f.Close()
}
