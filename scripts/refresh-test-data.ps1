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
  of megabytes. The capture being recorded is not copied.

.PARAMETER Videos
  Also copy the videos of this many of the newest fights that have one.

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
if ($Source) { $arguments += '--source', $Source }
& bun $arguments
exit $LASTEXITCODE
