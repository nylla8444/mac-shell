# Screen recording against real full-screen apps: a frame that lets the mouse through must not send the dock away.
param([string]$Exe = "$PSScriptRoot\..\target\release\mac-shell.exe")
$ErrorActionPreference = 'Stop'
if (Get-Process mac-shell -ErrorAction SilentlyContinue) { 'mac-shell is already running, quit it first'; exit 2 }
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing, System.Drawing.Primitives, System.Windows.Forms.Primitives, System.ComponentModel.Primitives -TypeDefinition @"
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
public class Cover : Form { // Frame: like Snipping Tool's while it records. Otherwise: like a game or a video.
  public bool Frame;
  protected override bool ShowWithoutActivation { get { return Frame; } }
  protected override CreateParams CreateParams { get { var p = base.CreateParams; if (Frame) p.ExStyle |= 0x80000 | 0x20 | 0x8 | 0x80; return p; } }
  public Cover(bool frame) { Frame = frame; FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = !frame; StartPosition = FormStartPosition.Manual; BackColor = Color.Black; if (frame) Opacity = 0.01; }
}
public static class F {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("shell32.dll")] public static extern int SHQueryUserNotificationState(out int s);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
}
"@
[void][F]::SetThreadDpiAwarenessContext([IntPtr]-4)
$dir = Join-Path ([IO.Path]::GetTempPath()) "mac-shell-full-$(Get-Date -Format yyyyMMddHHmmss)"
New-Item -ItemType Directory $dir | Out-Null; $env:MAC_SHELL_CONFIG = $dir
$script:bad = 0
function Check($name, $ok, $more = '') { if (-not $ok) { $script:bad++ }; "{0}  {1} {2}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $more }
function Win($n) { [F]::FindWindow('MacShellWindow', "mac-shell $n") }
function Dock { [F]::IsWindowVisible((Win dock)) }
function Edge { [F]::IsWindowVisible((Win edge)) }
function Bar { ([F]::GetWindowLong((Win bar), -20) -band 8) -ne 0 }
function Says { $s = 0; [void][F]::SHQueryUserNotificationState([ref]$s); $s -in 2, 3 }  # Windows itself: a full-screen app is there
function Rest($ms) { $t = [Diagnostics.Stopwatch]::StartNew(); while ($t.ElapsedMilliseconds -lt $ms) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 } }
function Open($frame) { $f = New-Object Cover $frame; $f.Bounds = $screen; $f.Show(); $f.Bounds = $screen; if (-not $frame) { $f.Activate(); [void][F]::SetForegroundWindow($f.Handle) }; $f }
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$frame = $game = $null
try {
    Start-Process $Exe; Rest 4000
    Check 'dock and menu bar are there' ((Dock) -and (Bar))
    $frame = Open $true; Rest 2500
    Check 'Windows takes the recording frame for a full-screen app' (Says) '(or this test proves nothing)'
    Check 'dock and menu bar stay while recording' ((Dock) -and (Bar)) "dock $(Dock), bar $(Bar)"
    $game = Open $false; Rest 3000
    Check 'they leave a full-screen app alone, also while recording' (-not (Dock) -and -not (Bar)) "dock $(Dock), bar $(Bar)"
    $game.Close(); $game = $null; Rest 3000
    Check 'and come back when it closes, still recording' ((Dock) -and (Bar)) "dock $(Dock), bar $(Bar)"
    $frame.Close(); $frame = $null; Rest 1500
    $game = Open $false; Rest 2500
    Check 'without a recording they leave a full-screen app alone' (-not (Dock) -and -not (Bar)) "dock $(Dock), bar $(Bar)"
    $frame = Open $true; Rest 2500
    Check 'and also when the recording starts later' (-not (Dock) -and -not (Bar)) "dock $(Dock), bar $(Bar)"
    $game.Close(); $game = $null; Rest 3000
    Check 'back again' ((Dock) -and (Bar)) "dock $(Dock), bar $(Bar)"
    & $Exe dock-hiding; Rest 1800
    Check 'a dock that hides waits at the bottom edge while recording' (-not (Dock) -and (Edge)) "dock $(Dock), edge $(Edge)"
    & $Exe dock-edge 1; Rest 900
    Check 'and comes when the mouse rests there' (Dock)
    & $Exe dock-edge 0; Rest 1800
    Check 'and goes again' (-not (Dock))
} finally { foreach ($f in $game, $frame) { if ($f) { $f.Close() } }; & $Exe quit; Start-Sleep 2 }
Check 'no process left behind' (-not (Get-Process mac-shell -ErrorAction SilentlyContinue))
if ($script:bad) { "$script:bad check(s) failed"; exit 1 } else { 'all checks passed' }
