<#
.SYNOPSIS
  Copy a built NTE Companion to its place under the user's programs folder.

.DESCRIPTION
  "Start with Windows" registers the executable that is running when the
  switch is turned on, so the app should run from a place that stays put
  rather than from a build folder. This copies the standalone executable
  (built with `bun run tauri build --no-bundle` in apps/desktop) to
  %LOCALAPPDATA%\Programs\NTE Companion and adds a Start menu entry. Nothing
  else is touched: no registry entries, no startup task.

.PARAMETER Source
  The built executable. Defaults to target\release\nte-companion.exe in the
  repository; pass it when CARGO_TARGET_DIR points elsewhere.

.EXAMPLE
  .\scripts\install.ps1 -Source D:\build\release\nte-companion.exe
#>
param(
    [string]$Source = (Join-Path $PSScriptRoot '..\target\release\nte-companion.exe')
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Source)) {
    throw "No built app at $Source. Build it first: bun run tauri build --no-bundle (in apps/desktop)."
}
if (Get-Process nte-companion -ErrorAction SilentlyContinue) {
    throw 'NTE Companion is running. Quit it first (Settings, or its icon next to the clock).'
}

$folder = Join-Path $env:LOCALAPPDATA 'Programs\NTE Companion'
New-Item -ItemType Directory -Force $folder | Out-Null
$target = Join-Path $folder 'nte-companion.exe'
Copy-Item $Source $target -Force
$installed = Get-Item $target
"Installed {0} ({1:N1} MB, built {2:yyyy-MM-dd HH:mm})" -f $installed.FullName, ($installed.Length / 1MB), $installed.LastWriteTime

# A Start menu entry, so the app can be found by name.
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'NTE Companion.lnk'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
$link.TargetPath = $target
$link.WorkingDirectory = $folder
$link.Description = 'Companion for Neverness to Everness: records and decodes the game''s traffic'
$link.Save()
"Start menu entry: $shortcut"
