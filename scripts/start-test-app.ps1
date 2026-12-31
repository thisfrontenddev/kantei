<#
.SYNOPSIS
  Build this checkout's Kantei and open it on test data, next to the
  installed one.

.DESCRIPTION
  The test app is the real program in its test mode (`--test-data <folder>`):
  it never captures, deletes no videos, has no overlay, does not touch the
  sign-in task, and refuses the installed app's folder. Its window's title in
  the task bar starts with "Kantei test". A test app started from this
  checkout before is closed first; the installed Kantei is left alone.

  While the game runs, the window opens behind all others and does not take
  the keyboard.

.PARAMETER Seed
  Open made-up data instead of the copy of the real data: empty (no
  database), old (the first build's), gaps (missing values), quiet (no
  damage), short, long, crowd (many enemies) or mixed. Written anew each time
  to data\seeds\<name> of this checkout.

.PARAMETER NoBuild
  Start the program as it was last built.

.PARAMETER Front
  Open in front even while the game runs.

.PARAMETER Port
  Let a tool on this computer look at the page and use it through this port
  (WebView2's remote debugging), without the mouse. Anything on this computer
  can use it while the test app runs. When the port is taken (a test app of
  another worktree), the first free one above it is used, and the last line
  says which.

.PARAMETER Stop
  Only close the test app.

.EXAMPLE
  .\scripts\start-test-app.ps1
  .\scripts\start-test-app.ps1 -Seed long -NoBuild
#>
param(
    [string]$Seed,
    [switch]$NoBuild,
    [switch]$Front,
    [int]$Port,
    [switch]$Stop
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$app = Join-Path $target 'release\kantei.exe'
$data = Join-Path $root 'data\test'

# Only test apps of this very build. The command line tells them apart from
# the same program started on the real data.
Get-CimInstance Win32_Process -Filter "Name = 'kantei.exe'" |
    Where-Object { $_.ExecutablePath -eq $app -and $_.CommandLine -like '*--test-data*' } |
    ForEach-Object {
        Stop-Process -Id $_.ProcessId -Force -Confirm:$false
        Wait-Process -Id $_.ProcessId -Timeout 10 -ErrorAction SilentlyContinue
        'Closed the test app that was open.'
    }
if ($Stop) { exit 0 }

# When the caller redirects errors (2>&1), PowerShell 5.1 takes whatever a
# program writes there for a failure and would stop: bun does, also when all
# is well. The exit codes say what failed.
$ErrorActionPreference = 'Continue'
if (-not $NoBuild) {
    & bun run --cwd (Join-Path $root 'apps\desktop') tauri build --no-bundle
    if ($LASTEXITCODE) { throw 'The build failed.' }
}
if (-not (Test-Path $app)) { throw "No built app at $app. Leave out -NoBuild." }

if ($Seed) {
    & bun (Join-Path $PSScriptRoot 'test-data\seeds.ts') --seed $Seed | Out-Null
    if ($LASTEXITCODE) { exit 1 }
    $data = Join-Path $root "data\seeds\$Seed"
}
elseif (-not (Test-Path (Join-Path $data 'companion.sqlite'))) {
    & (Join-Path $PSScriptRoot 'refresh-test-data.ps1')
    if ($LASTEXITCODE) { exit 1 }
}

$ErrorActionPreference = 'Stop'

$arguments = @('--test-data', "`"$data`"")
$game = Get-Process -Name HTGame -ErrorAction SilentlyContinue
if ($game -and -not $Front) { $arguments += '--behind' }

$log = Join-Path $data 'app.log'
$before = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
if ($Port) {
    $ErrorActionPreference = 'Continue'
    $free = & bun (Join-Path $PSScriptRoot 'ports.ts') $Port
    if ($LASTEXITCODE) { throw "No free port from $Port." }
    $ErrorActionPreference = 'Stop'
    $Port = [int]$free
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$Port"
}
try {
    $process = Start-Process $app -ArgumentList $arguments -PassThru
}
finally { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $before }

foreach ($try in 1..20) {
    Start-Sleep -Milliseconds 250
    $process.Refresh()
    if ($process.HasExited -or $process.MainWindowHandle -ne 0) { break }
}
if ($process.HasExited) {
    # The exit codes of apps\desktop\src-tauri\src\test_mode.rs.
    if ($process.ExitCode -eq 2) { throw "The app refused $data. It must be an ordinary folder on this computer, with no links, away from the installed app's data." }
    if ($process.ExitCode -eq 3) { throw "Another test app has $data open. Close its window first." }
    if (Test-Path $log) { Get-Content $log -Tail 20 }
    throw "The test app ended with code $($process.ExitCode)."
}
"The test app runs (process $($process.Id)) on $data; its log is app.log there."
if ($Port) { "Its page answers on port $Port." }
if ($game -and -not $Front) { 'The game runs, so its window is behind the others.' }
