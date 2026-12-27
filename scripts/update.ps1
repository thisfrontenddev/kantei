<#
.SYNOPSIS
  Install a new build of NTE Companion over the running one, with no
  administrator prompt, through the "NTE Companion update" scheduled task.

.DESCRIPTION
  Copies the build to the staging folder next to the installed app, starts
  the task, and prints what the task did. The task closes the running app
  (a capture in progress ends there) and starts the new build in the
  notification area. Needs `scripts\setup-update-task.ps1` to have run once.

.PARAMETER Source
  The built executable. Defaults to target\release\nte-companion.exe in the
  repository; pass it when CARGO_TARGET_DIR points elsewhere.

.EXAMPLE
  .\scripts\update.ps1 -Source D:\build\release\nte-companion.exe
#>
param(
    [string]$Source = (Join-Path $PSScriptRoot '..\target\release\nte-companion.exe')
)
$ErrorActionPreference = 'Stop'
$taskName = 'NTE Companion update'
$install = Join-Path $env:LOCALAPPDATA 'Programs\NTE Companion'
$log = Join-Path $install 'update.log'

if (-not (Test-Path $Source)) { throw "No built app at $Source." }
if (-not (Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue)) {
    throw "The task `"$taskName`" does not exist. Create it once with scripts\setup-update-task.ps1."
}
$staging = Join-Path $install 'staging'
New-Item -ItemType Directory -Force $staging | Out-Null
Copy-Item $Source (Join-Path $staging 'nte-companion.exe') -Force
if (Test-Path $log) { Remove-Item $log -Confirm:$false }

Start-ScheduledTask -TaskName $taskName
foreach ($try in 1..60) {
    if ((Test-Path $log) -and (Select-String -Path $log -Pattern 'done|FAILED' -Quiet)) { break }
    Start-Sleep -Seconds 1
}
if (Test-Path $log) { Get-Content $log } else { "The task wrote no log within a minute. Its state: $((Get-ScheduledTask -TaskName $taskName).State)" }
