<#
.SYNOPSIS
  Create the "NTE Companion update" scheduled task. Asks for administrator
  rights once; after that, `scripts\update.ps1` installs new builds with no
  prompt.

.DESCRIPTION
  The app runs with administrator rights (capturing needs them), so replacing
  it does too. This registers a task that runs update-elevated.ps1 with the
  highest privileges, on demand only, as the current user.

  Know what this opens: any program running under your Windows account can
  start that task, and the task installs and runs whatever build is staged,
  from a folder your account can write to. That is administrator rights
  without a prompt for anything that knows about it. Remove the task with:

      schtasks /Delete /TN "NTE Companion update" /F

.PARAMETER Elevated
  Set by the script itself when it restarts with administrator rights.
#>
param([switch]$Elevated)
$ErrorActionPreference = 'Stop'
$taskName = 'NTE Companion update'
$install = Join-Path $env:LOCALAPPDATA 'Programs\NTE Companion'
$log = Join-Path $env:TEMP 'nte-companion-setup.log'

if (-not $Elevated) {
    if (Test-Path $log) { Remove-Item $log -Confirm:$false }
    try {
        Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Elevated'
    } catch {
        "The administrator prompt was not approved: $($_.Exception.Message)"
        return
    }
    foreach ($try in 1..60) {
        if ((Test-Path $log) -and (Select-String -Path $log -Pattern 'done|FAILED' -Quiet)) { break }
        Start-Sleep -Seconds 1
    }
    if (Test-Path $log) { Get-Content $log } else { 'Nothing was changed.' }
    return
}

function Note($text) { Add-Content -Path $log -Value $text -Encoding ascii }
try {
    if (-not (Test-Path (Join-Path $install 'nte-companion.exe'))) { throw "the app is not installed in $install (run scripts\install.ps1 first)" }
    $script = Join-Path $install 'update-elevated.ps1'
    Copy-Item (Join-Path $PSScriptRoot 'update-elevated.ps1') $script -Force
    New-Item -ItemType Directory -Force (Join-Path $install 'staging') | Out-Null
    Note "script: $script"

    $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$script`""
    $principal = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Highest
    # No time limit: the app the task starts keeps running after it.
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal -Settings $settings -Force `
        -Description 'Installs a staged NTE Companion build and restarts the app, with administrator rights. Started by scripts\update.ps1.' | Out-Null
    $task = Get-ScheduledTask -TaskName $taskName
    Note ("task: {0}, run level {1}, state {2}, triggers {3}" -f $task.TaskName, $task.Principal.RunLevel, $task.State, @($task.Triggers).Count)
    Note 'done'
} catch {
    Note "FAILED: $($_.Exception.Message)"
}
