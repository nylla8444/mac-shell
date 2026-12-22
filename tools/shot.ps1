# Saves one rectangle of the screen (physical pixels) as a PNG. Used by the tests.
param([int]$X,[int]$Y,[int]$W,[int]$H,[string]$Out)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace N -Name D -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);'
[void][N.D]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
$b=New-Object Drawing.Bitmap $W,$H
$g=[Drawing.Graphics]::FromImage($b)
$g.CopyFromScreen($X,$Y,0,0,$b.Size)
$b.Save($Out,[Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $b.Dispose()
