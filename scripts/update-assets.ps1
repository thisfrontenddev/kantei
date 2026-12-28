<#
.SYNOPSIS
  Bring repos\NTE_Assets up to date and rebuild the name tables from it.

.DESCRIPTION
  repos\NTE_Assets is a git subtree of github.com/Waifus-Grace/NTE_Assets
  (game data and images extracted by the community), added without its
  history. Run this after a game update:

    1. it fetches the newest snapshot of upstream's main branch and, when
       there is one, merges it into the subtree as one commit;
    2. it runs `nte tables`, which rewrites the tables the app embeds
       (crates\nte-engine\data\names.json, instances.json, source.json, kits.json),
       and `nte tables --icons`, which copies the pictures the app shows
       (apps\desktop\src\assets\game);
    3. it lists what changed in those tables.

  The tables are left uncommitted for you to look at. Rebuild and install
  the app afterwards to use them.

  The working tree must be clean (commit or stash your changes first).

.PARAMETER Nte
  A built nte.exe to generate the tables with. Without it the tool is
  built and run with cargo.

.PARAMETER SkipFetch
  Only regenerate the tables from the folder as it is.
#>
param(
    [string]$Nte,
    [switch]$SkipFetch
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

# git reports progress on its error stream, which Windows PowerShell treats
# as a failure when errors stop the script. Only the exit code counts here.
function Invoke-Git {
    $ErrorActionPreference = 'Continue'
    & git @args 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE -ne 0) { throw "git $($args[0]) failed; see the messages above." }
}

if (Invoke-Git status --porcelain) { throw 'The working tree has changes. Commit or stash them first.' }

if (-not $SkipFetch) {
    $before = Invoke-Git rev-parse nte-assets/main
    # Only the newest snapshot: the subtree is kept without upstream's history.
    Invoke-Git fetch --quiet --depth 1 --no-tags nte-assets main
    $after = Invoke-Git rev-parse nte-assets/main
    if ($before -eq $after) {
        "repos\NTE_Assets is up to date ($($after.Substring(0, 7)))."
    }
    else {
        Invoke-Git subtree merge --prefix repos/NTE_Assets nte-assets/main --squash -m "Update repos/NTE_Assets to $($after.Substring(0, 7))"
        "repos\NTE_Assets updated from $($before.Substring(0, 7)) to $($after.Substring(0, 7))."
    }
}

''
if ($Nte) { & $Nte tables } else { cargo run --quiet -p nte-cli -- tables }
if ($LASTEXITCODE -ne 0) { throw 'Generating the tables failed; see the messages above.' }
$icons = 'apps/desktop/src/assets/game'
if ($Nte) { & $Nte tables --icons $icons } else { cargo run --quiet -p nte-cli -- tables --icons $icons }
if ($LASTEXITCODE -ne 0) { throw 'Copying the pictures failed; see the messages above.' }

''
$changed = Invoke-Git status --porcelain -- crates/nte-engine/data $icons
if ($changed) {
    'Changed tables (git diff --stat):'
    $changed
    Invoke-Git --no-pager diff --stat -- crates/nte-engine/data $icons
    ''
    'Next: look at the diff, rebuild and install the app, then commit the tables.'
}
else {
    'The tables did not change: nothing to rebuild.'
}
