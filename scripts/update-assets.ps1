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
       (crates\nte-engine\data\names.json, instances.json, source.json);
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
if (git status --porcelain) { throw 'The working tree has changes. Commit or stash them first.' }

if (-not $SkipFetch) {
    $before = git rev-parse nte-assets/main
    # Only the newest snapshot: the subtree is kept without upstream's history.
    git fetch --depth 1 --no-tags nte-assets main
    if ($LASTEXITCODE -ne 0) { throw 'Could not fetch from nte-assets.' }
    $after = git rev-parse nte-assets/main
    if ($before -eq $after) {
        "repos\NTE_Assets is up to date ($($after.Substring(0, 7)))."
    }
    else {
        git subtree merge --prefix repos/NTE_Assets nte-assets/main --squash -m "Update repos/NTE_Assets to $($after.Substring(0, 7))"
        if ($LASTEXITCODE -ne 0) { throw 'The subtree merge failed; see the messages above.' }
        "repos\NTE_Assets updated from $($before.Substring(0, 7)) to $($after.Substring(0, 7))."
    }
}

''
if ($Nte) { & $Nte tables } else { cargo run --quiet -p nte-cli -- tables }
if ($LASTEXITCODE -ne 0) { throw 'Generating the tables failed; see the messages above.' }

''
$changed = git status --porcelain -- crates/nte-engine/data
if ($changed) {
    'Changed tables (git diff --stat):'
    git --no-pager diff --stat -- crates/nte-engine/data
    ''
    'Next: look at the diff, rebuild and install the app, then commit the tables.'
}
else {
    'The tables did not change: nothing to rebuild.'
}
