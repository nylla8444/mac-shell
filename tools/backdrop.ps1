# Test helper: covers the screen with a plain gradient so screenshots never show the user's windows.
param([int]$Seconds = 20, [switch]$Light, [string]$Picture = '')
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace N -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);'
[void][N.D]::SetProcessDpiAwarenessContext([IntPtr]::new(-4))
$f = New-Object Windows.Forms.Form
$f.FormBorderStyle = 'None'; $f.StartPosition = 'Manual'; $f.Text = 'mac-shell test backdrop'
$f.ShowInTaskbar = $false  # so it does not get an icon in the dock
$b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$f.SetBounds(0, 0, $b.Width, $b.Height - 2)  # not quite full screen, so it is not treated as a game
$dark = [Drawing.Color]::FromArgb(24, 32, 92), [Drawing.Color]::FromArgb(230, 110, 90)
$lite = [Drawing.Color]::FromArgb(245, 240, 225), [Drawing.Color]::FromArgb(150, 205, 250)
$c = if ($Light) { $lite } else { $dark }
if ($Picture) { $f.BackgroundImage = [Drawing.Image]::FromFile($Picture); $f.BackgroundImageLayout = 'Stretch' } else { $f.Add_Paint({ param($s, $e)
    $g = New-Object Drawing.Drawing2D.LinearGradientBrush $f.ClientRectangle, $c[0], $c[1], 60
    $e.Graphics.FillRectangle($g, $f.ClientRectangle)
    0..9 | ForEach-Object { $e.Graphics.FillEllipse((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(90, 255, 220 - 20 * $_, 60 + 18 * $_))), 60 + 190 * $_, 120 + 90 * ($_ % 3) + 700 * ($_ % 2), 210, 210) }
}) }
$t = New-Object Windows.Forms.Timer; $t.Interval = $Seconds * 1000; $t.Add_Tick({ $f.Close() }); $t.Start()
[Windows.Forms.Application]::Run($f)
