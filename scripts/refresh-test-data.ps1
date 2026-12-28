<#
.SYNOPSIS
  Copy the installed Kantei's database to data\test, for the test app. Works
  while Kantei runs and records.

.DESCRIPTION
  Only reads the installed app's folder. In the copy, paths to captures and
  videos lead into data\test and automatic capture and recording are off, so
  nothing done with the copy reaches the real files.

  data\test holds account identifiers. Git ignores it: never commit it, share
  it or show it to anyone else.

  In a session of the Claude desktop app, %APPDATA% can be that app's private
  copy: compare the newest fight this prints with the one in Kantei.

.PARAMETER Captures
  Also copy this many finished captures, for "Read again" and the Sessions
  page: the newest ones with fights in them. None by default; one can be tens
  of megabytes. The capture being recorded is not copied. With none, the ones
  copied before stay.

.PARAMETER Videos
  Also copy the videos of this many of the newest fights that have one. With
  none, the ones copied before stay.

.PARAMETER Source
  Copy from this data folder instead of %APPDATA%\dev.kantei.desktop.

.EXAMPLE
  .\scripts\refresh-test-data.ps1 -Captures 2 -Videos 1
#>
param(
    [int]$Captures = 0,
    [int]$Videos = 0,
    [string]$Source
)
$ErrorActionPreference = 'Stop'
$arguments = @((Join-Path $PSScriptRoot 'test-data\copy.ts'), '--captures', $Captures, '--videos', $Videos)
# A backslash at the end would escape the quote PowerShell puts around a path
# with a space.
if ($Source) { $arguments += '--source', $Source.TrimEnd('\') }
# When the caller redirects errors (2>&1), PowerShell 5.1 would stop at the
# first line of one. The exit code says whether it worked.
$ErrorActionPreference = 'Continue'
& bun $arguments
exit $LASTEXITCODE
