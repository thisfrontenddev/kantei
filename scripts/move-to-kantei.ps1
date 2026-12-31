<#
.SYNOPSIS
  Replace an installed NTE Companion with Kantei, its new name. Needed once.
  Asks for administrator rights once.

.DESCRIPTION
  Closes the running app (a capture in progress ends there), installs the
  Kantei build, creates the "Kantei update" task (see setup-update-task.ps1
  for what that opens), moves the "Start with Windows" task to the new name
  if there is one, and starts Kantei. On that first start the app copies the
  recorded data to its new folder.

  Only when that copy is there does it remove the old program folder, tasks
  and Start menu entry. If anything fails before, it starts the old app
  again. The old data stays in %APPDATA%\dev.ntecompanion.desktop and
  %LOCALAPPDATA%\dev.ntecompanion.desktop: delete those by hand once Kantei
  shows everything.

.PARAMETER Source
  The built executable. Defaults to target\release\kantei.exe in the
  repository.

.PARAMETER Elevated
  Set by the script itself when it restarts with administrator rights.
#>
param(
    [string]$Source = (Join-Path $PSScriptRoot '..\target\release\kantei.exe'),
    [switch]$Elevated
)
$ErrorActionPreference = 'Stop'
$log = Join-Path $env:TEMP 'kantei-move.log'

if (-not $Elevated) {
    if (-not (Test-Path $Source)) { throw "No built app at $Source." }
    $Source = (Resolve-Path $Source).Path
    if (Test-Path $log) { Remove-Item $log -Confirm:$false }
    try {
        Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Source', "`"$Source`"", '-Elevated'
    } catch {
        "The administrator prompt was not approved: $($_.Exception.Message)"
        return
    }
    foreach ($try in 1..300) {
        if ((Test-Path $log) -and (Select-String -Path $log -Pattern '^(done|FAILED)' -Quiet)) { break }
        Start-Sleep -Seconds 1
    }
    if (Test-Path $log) { Get-Content $log } else { 'Nothing was changed.' }
    return
}

$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$oldInstall = Join-Path $programs 'NTE Companion'
$oldApp = Join-Path $oldInstall 'nte-companion.exe'
$install = Join-Path $programs 'Kantei'
$app = Join-Path $install 'kantei.exe'
$oldData = Join-Path $env:APPDATA 'dev.ntecompanion.desktop'
$data = Join-Path $env:APPDATA 'dev.kantei.desktop'
$database = Join-Path $data 'companion.sqlite'

function Note($text) { Add-Content -Path $log -Value $text -Encoding ascii }
function Stop-App($name) {
    foreach ($process in @(Get-Process $name -ErrorAction SilentlyContinue)) {
        Stop-Process -Id $process.Id -Force -Confirm:$false
        if (-not $process.WaitForExit(10000)) { throw "$name (process $($process.Id)) did not exit" }
        Note "closed $name (process $($process.Id))"
    }
}
function Start-App($path) {
    # Kantei writes its own log, app.log in its data folder.
    Start-Process -FilePath $path -ArgumentList '--background' -WorkingDirectory (Split-Path $path) -PassThru
}
function Start-OldApp($path, $folder) {
    # NTE Companion wrote to its output: its log is made here.
    New-Item -ItemType Directory -Force $folder | Out-Null
    Start-Process -FilePath $path -ArgumentList '--background' -WorkingDirectory (Split-Path $path) `
        -RedirectStandardOutput (Join-Path $folder 'app.log') -RedirectStandardError (Join-Path $folder 'app-errors.log') -PassThru
}

$switched = $false
try {
    Stop-App 'nte-companion'
    Stop-App 'kantei'
    & (Join-Path $PSScriptRoot 'install.ps1') -Source $Source | ForEach-Object { Note $_ }

    $setupLog = Join-Path $env:TEMP 'kantei-setup.log'
    if (Test-Path $setupLog) { Remove-Item $setupLog -Confirm:$false }
    & (Join-Path $PSScriptRoot 'setup-update-task.ps1') -Elevated
    if (-not (Select-String -Path $setupLog -Pattern '^done' -Quiet)) { throw "the update task: $(Get-Content $setupLog -Raw)" }
    Note 'created the task "Kantei update"'

    $new = Start-App $app
    $needsData = Test-Path (Join-Path $oldData 'companion.sqlite')
    foreach ($try in 1..240) {
        if ($new.HasExited) { throw "Kantei stopped right after its start: see $data\app.log" }
        if (Test-Path $database) { break }
        Start-Sleep -Seconds 1
    }
    if (-not (Test-Path $database)) { throw 'Kantei did not bring its database in place within 4 minutes' }
    if ($needsData) {
        foreach ($folder in 'captures', 'recordings') {
            $there = @(Get-ChildItem (Join-Path $oldData $folder) -File -Recurse -ErrorAction SilentlyContinue)
            $missing = @($there | Where-Object { -not (Test-Path (Join-Path $data "$folder\$($_.FullName.Substring((Join-Path $oldData $folder).Length + 1))")) })
            if ($missing.Count) { throw "$($missing.Count) of $($there.Count) files in $folder were not copied" }
            Note "$folder`: all $($there.Count) files are in the new folder"
        }
    }
    Start-Sleep -Seconds 4
    if ($new.HasExited) { throw "Kantei stopped after copying the data: see $data\app.log" }
    Note "Kantei runs (process $($new.Id)) with its data in $data"
    $switched = $true

    # From here on Kantei is in charge: what is left is taking the old one away.
    $signIn = Get-ScheduledTask -TaskName 'NTE Companion' -ErrorAction SilentlyContinue
    if ($signIn) {
        $xml = (Export-ScheduledTask -TaskName 'NTE Companion').Replace('nte-companion.exe', 'kantei.exe').Replace('NTE Companion', 'Kantei')
        Register-ScheduledTask -TaskName 'Kantei' -Xml $xml -Force | Out-Null
        Note 'Start with Windows now starts Kantei'
    }
    foreach ($task in 'NTE Companion', 'NTE Companion update') {
        if (Get-ScheduledTask -TaskName $task -ErrorAction SilentlyContinue) {
            Unregister-ScheduledTask -TaskName $task -Confirm:$false
            Note "removed the task `"$task`""
        }
    }
    foreach ($old in (Join-Path ([Environment]::GetFolderPath('Programs')) 'NTE Companion.lnk'), $oldInstall) {
        if (Test-Path $old) {
            Remove-Item $old -Recurse -Force -Confirm:$false
            Note "removed $old"
        }
    }
    Note "kept the old data: $oldData"
    Note 'done'
} catch {
    $reason = $_.Exception.Message
    if (-not $switched -and (Test-Path $oldApp)) {
        try {
            Stop-App 'kantei'
            Start-OldApp $oldApp $oldData | Out-Null
            Note 'started NTE Companion again; nothing of it was removed'
        } catch { Note "could not start NTE Companion again: $($_.Exception.Message)" }
    }
    Note "FAILED: $reason"
}
