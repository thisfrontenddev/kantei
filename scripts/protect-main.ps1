# Applies the ruleset of .github/rulesets/main.json to the repository on
# GitHub: nothing reaches main without a PR and green CI. Run it again at
# any time; it updates the ruleset with the same name or creates it.
# Needs gh, signed in as the owner. Windows PowerShell 5.1.
#
#   scripts\protect-main.ps1            apply, then show the rules of main
#   scripts\protect-main.ps1 -Show      only show the rules in effect on main

param([switch]$Show)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$file = Join-Path $root ".github\rulesets\main.json"

function Invoke-Gh {
  $out = & gh @args
  if ($LASTEXITCODE -ne 0) { throw "gh $($args -join ' ') failed with code $LASTEXITCODE" }
  return ($out -join "`n")
}

if (-not $Show) {
  $wanted = (Get-Content $file -Raw | ConvertFrom-Json)
  $existing = Invoke-Gh api "repos/{owner}/{repo}/rulesets" | ConvertFrom-Json
  $same = @($existing | Where-Object { $_.name -eq $wanted.name })
  if ($same.Count -gt 0) {
    $id = $same[0].id
    Invoke-Gh api -X PUT "repos/{owner}/{repo}/rulesets/$id" --input $file | Out-Null
    Write-Output "Ruleset '$($wanted.name)' ($id) updated."
  } else {
    $made = Invoke-Gh api -X POST "repos/{owner}/{repo}/rulesets" --input $file | ConvertFrom-Json
    Write-Output "Ruleset '$($wanted.name)' ($($made.id)) created."
  }
}

# The rules in effect on main, as the server applies them.
$rules = Invoke-Gh api "repos/{owner}/{repo}/rules/branches/main" | ConvertFrom-Json
$types = @($rules | ForEach-Object { $_.type })
Write-Output "Rules in effect on main: $($types -join ', ')"
foreach ($need in @("deletion", "non_fast_forward", "pull_request", "required_status_checks")) {
  if ($types -notcontains $need) {
    Write-Output "MISSING: $need is not in effect. A private repository needs GitHub Pro for rulesets."
    exit 1
  }
}
$checks = @($rules | Where-Object { $_.type -eq "required_status_checks" } |
  ForEach-Object { $_.parameters.required_status_checks } | ForEach-Object { $_.context })
Write-Output "Required checks: $($checks -join '; ')"
