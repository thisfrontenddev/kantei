<#
.SYNOPSIS
  Bring repos\NTE_Assets up to date with its upstream repository.

.DESCRIPTION
  repos\NTE_Assets is a git subtree of github.com/Waifus-Grace/NTE_Assets
  (game data and images extracted by the community), added without its
  history. This fetches what is new on its main branch and merges it into
  the subtree as one commit. Run it after a game patch, then rebuild the
  tables made from it.

  The working tree must be clean (commit or stash your changes first).
#>
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (git status --porcelain) { throw 'The working tree has changes. Commit or stash them first.' }

$before = git rev-parse nte-assets/main
git fetch --no-tags nte-assets main
if ($LASTEXITCODE -ne 0) { throw 'Could not fetch from nte-assets.' }
$after = git rev-parse nte-assets/main
if ($before -eq $after) { "repos\NTE_Assets is up to date ($($after.Substring(0, 7)))."; return }

git subtree merge --prefix repos/NTE_Assets nte-assets/main --squash -m "Update repos/NTE_Assets to $($after.Substring(0, 7))"
if ($LASTEXITCODE -ne 0) { throw 'The subtree merge failed; see the messages above.' }
"repos\NTE_Assets updated from $($before.Substring(0, 7)) to $($after.Substring(0, 7))."
