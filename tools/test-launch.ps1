# Tests the installed, running copy: opens Calculator from search, uses its dock icon, closes it, and moves the volume by one step.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:USERPROFILE '.config\mac-shell'; $exe = "$dir\mac-shell.exe"
if (-not (Get-Process mac-shell -ErrorAction SilentlyContinue)) { 'mac-shell is not running'; exit 2 }
if (Get-Process CalculatorApp -ErrorAction SilentlyContinue) { 'Calculator is already open, close it first'; exit 2 }
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public static class L {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref I i);
  public struct I { public uint cb, t; }
  public static long Idle() { var i = new I(); i.cb = 8; GetLastInputInfo(ref i); return unchecked((uint)Environment.TickCount - i.t); }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  public struct R { public int L, T, Rr, B; }
  [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class E {}
  [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IE { int a(); int GetDefaultAudioEndpoint(int f, int r, out ID d); }
  [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ID { int Activate(ref Guid i, int c, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
  [Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IV { int a(); int b(); int c(); int d(); int e(); int f(); int GetMasterVolumeLevelScalar(out float v); }
  public static float Volume() { ID d; ((IE)new E()).GetDefaultAudioEndpoint(0, 1, out d); var g = typeof(IV).GUID; object o; d.Activate(ref g, 23, IntPtr.Zero, out o); float v; ((IV)o).GetMasterVolumeLevelScalar(out v); return v * 100; }
}
"@
[void][L]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Win($n) { [L]::FindWindow('MacShellWindow', "mac-shell $n") }
function Tiles { & $exe dock-list; Start-Sleep -Milliseconds 400; @(Get-Content "$dir\dock.txt") }
function Click-Tile($name) {
    $t = Tiles; $i = 0; while ($i -lt $t.Count -and $t[$i] -notlike "$name |*") { $i++ }
    $first = 0; while ($t[$first] -like '*pinned=true*') { $first++; if ($first -ge $t.Count) { break } }
    $cuts = @($t.Count - 1); if ($first -lt $t.Count) { $cuts += $first }
    $left = (1920 - ($t.Count * 62.5 - 12.5 + 25 * $cuts.Count)) / 2
    & $exe dock-hover 0; Start-Sleep -Milliseconds 400; & $exe dock-hover -1; Start-Sleep -Milliseconds 230  # a hidden dock has to come out first
    $q = New-Object L+R; [void][L]::GetWindowRect((Win dock), [ref]$q)
    $x = [int]($left + $i * 62.5 + 25 * @($cuts | Where-Object { $_ -le $i }).Count + 25) - $q.L; $y = $q.B - $q.T - 45
    foreach ($m in 0x200, 0x202) { [void][L]::PostMessage((Win dock), $m, [IntPtr]0, [IntPtr](($y -shl 16) -bor $x)); Start-Sleep -Milliseconds 300 }
    [void][L]::PostMessage((Win dock), 0x2A3, [IntPtr]0, [IntPtr]0); Start-Sleep 1
}
$app = [IntPtr]0
try {
    # The real shortcut: only a program that just received input may bring windows to the front.
    foreach ($e in @(0x12, 0), @(0x20, 0), @(0x20, 2), @(0x12, 2)) { [L]::keybd_event($e[0], 0, $e[1], [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 700; if ([L]::GetForegroundWindow() -ne (Win search)) { throw 'search did not open' }
    foreach ($c in 'calculator'.ToCharArray()) { [void][L]::PostMessage((Win search), 0x102, [IntPtr][int]$c, [IntPtr]0) }
    Start-Sleep -Milliseconds 800; [void][L]::PostMessage((Win search), 0x100, [IntPtr]0x0D, [IntPtr]0); Start-Sleep 4
    $app = [L]::FindWindow('ApplicationFrameWindow', 'Calculator'); Check 'Enter in search opens the app in front' ($app -ne 0 -and [L]::GetForegroundWindow() -eq $app)
    $line = Tiles | Where-Object { $_ -like 'Calculator |*' }; Check 'the dock shows it as open' ($line -like '*windows=1') $line
    $front = [L]::GetForegroundWindow() -eq $app; Click-Tile 'Calculator'; Check 'clicking its icon minimises it' ([L]::IsIconic($app)) "(in front before: $front, last input by a person $([L]::Idle()) ms ago)"
    Click-Tile 'Calculator'; Check 'clicking again brings it back' (-not [L]::IsIconic($app))
} finally { if ($app -ne 0) { [void][L]::PostMessage($app, 0x10, [IntPtr]0, [IntPtr]0) } }
Start-Sleep 2; Check 'its icon leaves the dock when it closes' (-not (Tiles | Where-Object { $_ -like 'Calculator |*' }))
$v0 = [L]::Volume(); $d = $(if ($v0 -gt 90) { -120, 120 } else { 120, -120 })
[void][L]::PostMessage((Win bar), 0x20A, [IntPtr]([int64]$d[0] -shl 16 -band 0xFFFF0000), [IntPtr]0); Start-Sleep -Milliseconds 500; $v1 = [L]::Volume()
[void][L]::PostMessage((Win bar), 0x20A, [IntPtr]([int64]$d[1] -shl 16 -band 0xFFFF0000), [IntPtr]0); Start-Sleep -Milliseconds 500; $v2 = [L]::Volume()
Check 'scrolling on the bar changes the volume' ([math]::Abs($v1 - $v0) -gt 2) ('{0:n0}% to {1:n0}%' -f $v0, $v1)
Check 'and it goes back' ([math]::Abs($v2 - $v0) -lt 1.5) ('{0:n0}%' -f $v2)
Remove-Item "$dir\dock.txt" -ErrorAction SilentlyContinue
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
