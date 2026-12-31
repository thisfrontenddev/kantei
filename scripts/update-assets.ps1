<#
.SYNOPSIS
  Bring the game data up to date, back it up and rebuild the name tables from it.

.DESCRIPTION
  The game data is a clone of github.com/Waifus-Grace/NTE_Assets (game data
  and images extracted by the community). It is kept outside this
  repository, in one folder that the main checkout and every worktree
  share: the one KANTEI_ASSETS names (a full path), else Projects\nte-assets
  in your home folder. Run this after a game update:

    1. it clones the folder when it is not there yet (about 7.5 GB to
       fetch, 12 GB on disk), else it fetches upstream's main branch and
       moves the clone forward to it. When upstream cannot be reached, it
       clones from the mirror instead, or keeps the folder as it is;
    2. it pushes the branch to the mirror, the private backup;
    3. it runs `nte tables`, which rewrites the tables the app embeds
       (crates\nte-engine\data\*.json; source.json says which commit of the
       game data they were made from), and `nte tables --icons`, which
       copies the pictures the app shows (apps\desktop\src\assets\game);
    4. it writes .claude\skills\game-data\map.md, a short map of the folder;
    5. it lists what changed in the tables, the pictures and the map.

  The tables, the pictures and the map are left uncommitted for you to look
  at. Rebuild and install the app afterwards to use them.

  The mirror is a private repository: git must be signed in to GitHub as
  somebody who can read and write it.

.PARAMETER Nte
  A built nte.exe to generate the tables with. Without it the tool is
  built and run with cargo.

.PARAMETER SkipFetch
  Fetch and push nothing: only regenerate the tables and the map from the
  folder as it is.

.PARAMETER MapOnly
  Only write the map.

.PARAMETER Assets
  The folder of the game data, when it is not the usual one.

.PARAMETER Mirror
  The address of the private backup. It is also where the folder is cloned
  from when upstream is gone. -Mirror '' uses none.

.PARAMETER Upstream
  Where the game data comes from.

.EXAMPLE
  .\scripts\update-assets.ps1 -MapOnly
#>
param(
    [string]$Nte,
    [switch]$SkipFetch,
    [switch]$MapOnly,
    [string]$Assets,
    [string]$Mirror = 'https://github.com/thisfrontenddev/nte-assets-mirror.git',
    [string]$Upstream = 'https://github.com/Waifus-Grace/NTE_Assets.git'
)
$ErrorActionPreference = 'Stop'
if (-not $Assets) { $Assets = $env:KANTEI_ASSETS }
if (-not $Assets) { $Assets = Join-Path $HOME 'Projects\nte-assets' }
# Before the folder changes: a relative path is the caller's.
$Assets = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Assets)
if ($Nte) { $Nte = (Resolve-Path $Nte).ProviderPath }
Set-Location (Join-Path $PSScriptRoot '..')
$Map = '.claude\skills\game-data\map.md'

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
        'The folder is outside the project: the one `KANTEI_ASSETS` names, else'
        '`Projects/nte-assets` in the home folder (`~/Projects/nte-assets`).'
        ''
        '1. Ask `nte tables` first (`--find`, `--describe`, `--text`; see the skill `game-data`).'
        '2. Only when that cannot answer, open one known file. Read a part of it: some have many MB.'
        '3. Never search or list the whole folder, and never edit it.'
    )
    foreach ($folder in Get-ChildItem -LiteralPath $Assets -Directory | Where-Object Name -ne '.git' | Sort-Object Name) {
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
    # Line feeds and no byte order mark, as git stores it.
    $text = ($lines -join "`n") + "`n"
    [IO.File]::WriteAllText((Join-Path (Get-Location).ProviderPath $Map), $text, (New-Object Text.UTF8Encoding $false))
    "Map written: $Map"
}

if ($MapOnly) {
    if (-not (Test-Path -LiteralPath $Assets -PathType Container)) { throw "The game data is not in $Assets." }
    Write-AssetMap
    return
}

$isClone = Test-Path -LiteralPath (Join-Path $Assets '.git')
if (-not $SkipFetch) {
    if (-not $isClone) {
        if ((Test-Path -LiteralPath $Assets) -and @(Get-ChildItem -LiteralPath $Assets -Force).Count -gt 0) {
            throw "$Assets is not empty and is no git clone. Move it away, or name another folder with -Assets."
        }
        "Cloning the game data into $Assets (several GB, this takes a while)."
        # The files as upstream has them, byte for byte, also the long paths.
        $clone = @('clone', '--quiet', '-c', 'core.autocrlf=false', '-c', 'core.longpaths=true', '--branch', 'main')
        $from = 'upstream'
        try {
            Invoke-Git @clone $Upstream $Assets
        }
        catch {
            # git takes a failed clone away itself. A folder that stays was
            # fetched and could not be checked out: the mirror would fail alike.
            if ((Test-Path -LiteralPath $Assets) -and @(Get-ChildItem -LiteralPath $Assets -Force).Count -gt 0) {
                throw "The game data was fetched into $Assets, but its files could not be written (a full disk, a path that is too long?). Mend the cause, then run: git -C `"$Assets`" restore --source=HEAD :/`n$_"
            }
            if (-not $Mirror) { throw }
            "WARNING: upstream ($Upstream) could not be cloned. Cloning the mirror instead.`n$_"
            Invoke-Git @clone $Mirror $Assets
            # The same names as in a clone of upstream.
            Invoke-Git -C $Assets remote set-url origin $Upstream
            $from = 'the mirror'
        }
        # Nothing is ever pushed to upstream.
        Invoke-Git -C $Assets remote set-url --push origin no-pushing-to-upstream
        $after = Invoke-Git -C $Assets rev-parse HEAD
        "Game data cloned from $from at $($after.Substring(0, 7))."
    }
    else {
        if (Invoke-Git -C $Assets status --porcelain) {
            throw "The game data in $Assets has changes of its own, and nothing was fetched. It is never edited here: look at 'git -C `"$Assets`" status' and take them back."
        }
        $before = Invoke-Git -C $Assets rev-parse HEAD
        $after = $before
        try {
            Invoke-Git -C $Assets fetch --quiet --no-tags $Upstream main
            $after = Invoke-Git -C $Assets rev-parse FETCH_HEAD
        }
        catch {
            "WARNING: upstream ($Upstream) could not be reached. The game data stays at $($before.Substring(0, 7)).`n$_"
        }
        if ($before -eq $after) {
            "The game data is up to date ($($after.Substring(0, 7)))."
        }
        else {
            try {
                Invoke-Git -C $Assets merge --quiet --ff-only FETCH_HEAD
            }
            catch {
                throw "The game data could not be moved forward from $($before.Substring(0, 7)) to $($after.Substring(0, 7)), and nothing was changed. Did upstream rewrite its history?`n$_"
            }
            if ((Invoke-Git -C $Assets rev-parse HEAD) -eq $after) {
                "Game data updated from $($before.Substring(0, 7)) to $($after.Substring(0, 7))."
            }
            else {
                "WARNING: the game data ($($before.Substring(0, 7))) has commits that upstream ($($after.Substring(0, 7))) does not have. Nothing was changed."
            }
        }
    }

    # The backup. A failure here loses nothing: the next run pushes again.
    $remotes = @(Invoke-Git -C $Assets remote)
    if ($Mirror) {
        if ($remotes -contains 'mirror') { Invoke-Git -C $Assets remote set-url mirror $Mirror }
        else { Invoke-Git -C $Assets remote add mirror $Mirror }
        $remotes += 'mirror'
    }
    if ($remotes -contains 'mirror') {
        try {
            Invoke-Git -C $Assets push --quiet mirror HEAD:refs/heads/main
            "Mirror up to date: $(Invoke-Git -C $Assets remote get-url mirror)"
        }
        catch {
            "WARNING: the mirror was NOT updated. Run this again later.`n$_"
        }
    }
    else {
        'No mirror: nothing is backed up (see -Mirror).'
    }
}
elseif (-not (Test-Path -LiteralPath $Assets -PathType Container)) {
    throw "The game data is not in $Assets. Run this without -SkipFetch to clone it."
}

$next = ' The game data is updated, the app''s tables are not: teach the generator, then run this again with -SkipFetch.'

''
Invoke-Nte tables --assets $Assets
if ($LASTEXITCODE -ne 0) { throw "Generating the tables failed; see the messages above.$next" }
$icons = 'apps/desktop/src/assets/game'
Invoke-Nte tables --assets $Assets --icons $icons
if ($LASTEXITCODE -ne 0) { throw 'Copying the pictures failed; see the messages above.' }
Write-AssetMap

''
$mapPath = $Map.Replace('\', '/')
$changed = Invoke-Git status --porcelain -- crates/nte-engine/data $icons $mapPath
if ($changed) {
    'Changed tables, pictures and map (git diff --stat):'
    $changed
    Invoke-Git --no-pager diff --stat -- crates/nte-engine/data $icons $mapPath
    ''
    'Next: look at the diff, rebuild and install the app, then commit the tables, the pictures and the map.'
}
else {
    'Neither the tables nor the map changed: nothing to rebuild.'
}
