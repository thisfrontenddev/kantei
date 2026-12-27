<#
.SYNOPSIS
  What the "NTE Companion update" scheduled task runs, with administrator
  rights: put the staged build in place of the installed app and restart it.

.DESCRIPTION
  Lives next to the installed app. It closes the running NTE Companion,
  moves staging\nte-companion.exe over nte-companion.exe, and starts the app
  again in the notification area (the app keeps the administrator rights it
  needs to capture). What it did is written to update.log beside it; the
  app's own log goes to app.log in the data folder.

  Do not run it by hand: `scripts\update.ps1` stages a build and starts the
  task. `scripts\setup-update-task.ps1` creates the task.
#>
$ErrorActionPreference = 'Stop'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
$log = Join-Path $dir 'update.log'
function Note($text) { Add-Content -Path $log -Value ("{0:HH:mm:ss} {1}" -f (Get-Date), $text) -Encoding ascii }
try {
    $source = Join-Path $dir 'staging\nte-companion.exe'
    $target = Join-Path $dir 'nte-companion.exe'
    if (-not (Test-Path $source)) { throw "no staged build at $source" }
    $staged = (Get-FileHash $source).Hash
    foreach ($old in @(Get-Process nte-companion -ErrorAction SilentlyContinue)) {
        Note "closing the running copy (process $($old.Id), started $($old.StartTime.ToString('HH:mm:ss')))"
        Stop-Process -Id $old.Id -Force -Confirm:$false
        if (-not $old.WaitForExit(10000)) { throw "process $($old.Id) did not exit" }
    }
    Move-Item $source $target -Force
    $installed = Get-Item $target
    Note ("installed {0} ({1:N1} MB, built {2:HH:mm:ss}), same as the staged build: {3}" -f $installed.FullName, ($installed.Length / 1MB), $installed.LastWriteTime, ((Get-FileHash $target).Hash -eq $staged))

    $data = Join-Path $env:APPDATA 'dev.ntecompanion.desktop'
    New-Item -ItemType Directory -Force $data | Out-Null
    $new = Start-Process -FilePath $target -ArgumentList '--background' -WorkingDirectory $dir `
        -RedirectStandardOutput (Join-Path $data 'app.log') -RedirectStandardError (Join-Path $data 'app-errors.log') -PassThru
    Start-Sleep -Seconds 4
    Note ("started the new copy in the notification area (process {0}), still running: {1}" -f $new.Id, (-not $new.HasExited))
    Note 'done'
} catch {
    Note "FAILED: $($_.Exception.Message)"
}
