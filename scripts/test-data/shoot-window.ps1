<#
.SYNOPSIS
  Take a picture of the test app's window with its frame and corners, also
  while other windows cover it. No mouse, no keyboard, no other window.

.PARAMETER Out
  The PNG file. Pictures of the copy show real data: keep them in data\test.

.EXAMPLE
  .\scripts\test-data\shoot-window.ps1 -Out data\test\shots\window.png
#>
param([string]$Out = (Join-Path $PSScriptRoot '..\..\data\test\shots\window.png'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class TestWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    delegate bool Each(IntPtr window, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr unused);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    // By its title: the app also has a nameless window that Windows calls its main one.
    public static IntPtr Find(string start) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, unused) => {
            var text = new StringBuilder(300);
            GetWindowText(window, text, text.Capacity);
            if (!text.ToString().StartsWith(start)) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }
}
'@
[void][TestWindow]::SetProcessDPIAware()
$window = [TestWindow]::Find('Kantei test: ')
if ($window -eq [IntPtr]::Zero) { throw 'No test app window is open. Start one with scripts\start-test-app.ps1.' }
$rect = New-Object TestWindow+Rect
[void][TestWindow]::GetWindowRect($window, [ref]$rect)
$bitmap = New-Object Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
$graphics = [Drawing.Graphics]::FromImage($bitmap)
$dc = $graphics.GetHdc()
# 2: also what the page draws with the graphics card.
$drawn = [TestWindow]::PrintWindow($window, $dc, 2)
$graphics.ReleaseHdc($dc)
if (-not $drawn) { throw 'Windows did not draw the window.' }
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
$bitmap.Save($path, [Drawing.Imaging.ImageFormat]::Png)
$path
