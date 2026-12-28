<#
.SYNOPSIS
  Bring repos\NTE_Assets up to date and rebuild the name tables from it.

.DESCRIPTION
  repos\NTE_Assets is a git subtree of github.com/Waifus-Grace/NTE_Assets
  (game data and images extracted by the community), added without its
  history. Run this after a game update:

    1. it fetches the newest snapshot of upstream's main branch and, when
       there is one, merges it into the subtree (a squashed commit and its
       merge). This is committed before the tables are made;
    2. it runs `nte tables`, which rewrites the tables the app embeds
       (crates\nte-engine\data\names.json, instances.json, source.json, kits.json),
       and `nte tables --icons`, which copies the pictures the app shows
       (apps\desktop\src\assets\game);
    3. it writes repos\CLAUDE.md, a short map of the folder;
    4. it lists what changed in the tables and the map.

  The tables and the map are left uncommitted for you to look at. Rebuild and install
  the app afterwards to use them.

  The working tree must be clean (commit or stash your changes first), and
  the remote must be known. In a new clone, add it once:
    git remote add nte-assets https://github.com/Waifus-Grace/NTE_Assets.git

.PARAMETER Nte
  A built nte.exe to generate the tables with. Without it the tool is
  built and run with cargo.

.PARAMETER SkipFetch
  Only regenerate the tables and the map from the folder as it is.

.PARAMETER MapOnly
  Only write repos\CLAUDE.md. The working tree need not be clean.

.PARAMETER Assets
  With -MapOnly: the game data folder to describe. A worktree without
  repos\NTE_Assets can name the one of the main checkout.

.EXAMPLE
  .\scripts\update-assets.ps1 -MapOnly
#>
param(
    [string]$Nte,
    [switch]$SkipFetch,
    [switch]$MapOnly,
    [string]$Assets = (Join-Path $PSScriptRoot '..\repos\NTE_Assets')
)
$ErrorActionPreference = 'Stop'
if (-not $MapOnly -and $PSBoundParameters.ContainsKey('Assets')) { throw '-Assets goes with -MapOnly.' }
$Assets = (Resolve-Path $Assets).ProviderPath
# Before the folder changes, and before anything is merged.
if ($Nte) { $Nte = (Resolve-Path $Nte).ProviderPath }
Set-Location (Join-Path $PSScriptRoot '..')

# What each folder of the game data holds. A new one is listed without words.
$about = @{
    'DataTable'    = 'the game''s data tables; `nte tables --find` lists them'
    'DataTable_4N' = 'a few more data tables'
    'Localization' = 'every text the game shows: `<language>/game.json`; `nte tables --text` searches the English one'
    'Text'         = 'dialogue and interface text tables'
    'UI'           = 'interface images'
    'UI_Icon'      = 'item, skill and character icons'
}

# A map of the game data: its folders two levels deep, no file names.
function Write-AssetMap {
    $lines = @(
        '# Game data: map of NTE_Assets'
        ''
        'Written by `scripts/update-assets.ps1`: change the script, not this file.'
        ''
        '1. Ask `nte tables` first (`--find`, `--describe`, `--text`; see the skill `game-data`).'
        '2. Only when that cannot answer, open one known file. Read a part of it: some have many MB.'
        '3. Never search or list the whole folder, and never edit it.'
    )
    foreach ($folder in Get-ChildItem -LiteralPath $Assets -Directory | Sort-Object Name) {
        $files = @(Get-ChildItem -LiteralPath $folder.FullName -Recurse -File)
        $size = ($files | Measure-Object Length -Sum).Sum / 1MB
        $kind = ($files | Group-Object Extension | Sort-Object Count -Descending | Select-Object -First 1).Name
        # The same digits on every machine, whatever its language.
        $facts = [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0:N0} files, mostly `{1}`, {2:N0} MB', $files.Count, $kind, $size)
        $lines += ''
        $lines += "## $($folder.Name)"
        $lines += ''
        $words = $about[$folder.Name]
        $lines += if ($words) { "$($words.Substring(0, 1).ToUpper())$($words.Substring(1)). $facts." } else { "$facts." }
        $inside = @(Get-ChildItem -LiteralPath $folder.FullName -Directory | Sort-Object Name | ForEach-Object Name)
        if ($inside) {
            $lines += ''
            $lines += "Folders: $($inside -join ', ')."
        }
    }
    # Line feeds and no byte order mark: git keeps repos/ byte for byte.
    $text = ($lines -join "`n") + "`n"
    [IO.File]::WriteAllText((Join-Path (Get-Location).ProviderPath 'repos\CLAUDE.md'), $text, (New-Object Text.UTF8Encoding $false))
    'Map written: repos\CLAUDE.md'
}

if ($MapOnly) {
    Write-AssetMap
    return
}

# Programs also write progress and warnings to their error stream, which
# Windows PowerShell can treat as a failure. Only the exit code counts here.
function Invoke-Git {
    $ErrorActionPreference = 'Continue'
    $messages = @()
    & git @args 2>&1 | ForEach-Object {
        if ($_ -is [Management.Automation.ErrorRecord]) { $messages += "$($_.Exception.Message)" } else { $_ }
    }
    if ($LASTEXITCODE -ne 0) { throw "git $($args[0]) failed: $($messages -join "`n")" }
}
function Invoke-Nte {
    $ErrorActionPreference = 'Continue'
    if ($Nte) { & $Nte @args } else { cargo run --quiet -p nte-cli -- @args }
}

if (Invoke-Git status --porcelain) { throw 'The working tree has changes. Commit or stash them first.' }

$updated = $false
if (-not $SkipFetch) {
    # What the folder holds is in the message of its last merge. The remote's
    # own branch in this checkout can be missing, or ahead of the folder.
    $merged = (Invoke-Git log -1 --format=%B '--grep=^git-subtree-dir: repos/NTE_Assets/*$') -join "`n"
    if ($merged -notmatch 'git-subtree-split: ([0-9a-f]{40})') { throw 'No commit says which version repos\NTE_Assets is.' }
    $before = $Matches[1]
    $newest = Invoke-Git ls-remote --exit-code nte-assets refs/heads/main | Where-Object { $_ -match '^[0-9a-f]{40}\s' }
    $after = "$newest".Substring(0, 40)
    if ($before -eq $after) {
        "repos\NTE_Assets is up to date ($($after.Substring(0, 7)))."
    }
    else {
        # Only the newest snapshot: the subtree is kept without upstream's history.
        Invoke-Git fetch --quiet --depth 1 --no-tags nte-assets main
        # Upstream can have moved on since it was asked: take what arrived.
        $after = Invoke-Git rev-parse FETCH_HEAD
        # What `git subtree merge --squash` does, without the old upstream commit
        # it asks for: that one was never kept here.
        $squash = Invoke-Git log -1 --format=%H '--grep=^git-subtree-dir: repos/NTE_Assets/*$'
        $new = Invoke-Git commit-tree "$after^{tree}" -p $squash -m "Squashed 'repos/NTE_Assets/' changes from $($before.Substring(0, 8))..$($after.Substring(0, 8))" -m "git-subtree-dir: repos/NTE_Assets`ngit-subtree-split: $after"
        try {
            Invoke-Git merge --quiet --no-ff --no-stat '-Xsubtree=repos/NTE_Assets' -m "Update repos/NTE_Assets to $($after.Substring(0, 7))" $new
        }
        catch {
            $why = "$_"
            try { Invoke-Git merge --abort } catch { $why += "`n$_" }
            throw "The new game data could not be merged, and nothing was changed. Was a file in repos\NTE_Assets edited here?`n$why"
        }
        "repos\NTE_Assets updated from $($before.Substring(0, 7)) to $($after.Substring(0, 7))."
        $updated = $true
    }
}

# The rule of a clean tree is why the generator is committed first.
$next = if ($updated) { ' The game data is updated and committed, the app''s tables are not: teach the generator, commit that, then run this again with -SkipFetch.' }

''
Invoke-Nte tables
if ($LASTEXITCODE -ne 0) { throw "Generating the tables failed; see the messages above.$next" }
$icons = 'apps/desktop/src/assets/game'
Invoke-Nte tables --icons $icons
if ($LASTEXITCODE -ne 0) { throw 'Copying the pictures failed; see the messages above.' }
Write-AssetMap

''
$changed = Invoke-Git status --porcelain -- crates/nte-engine/data $icons repos/CLAUDE.md
if ($changed) {
    'Changed tables, pictures and map (git diff --stat):'
    $changed
    Invoke-Git --no-pager diff --stat -- crates/nte-engine/data $icons repos/CLAUDE.md
    ''
    'Next: look at the diff, rebuild and install the app, then commit the tables and the map.'
}
else {
    'Neither the tables nor the map changed: nothing to rebuild.'
}
