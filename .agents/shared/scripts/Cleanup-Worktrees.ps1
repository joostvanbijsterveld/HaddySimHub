<#
.SYNOPSIS
  Removes git worktrees whose pull request is merged and whose patches are
  all in the base branch; keeps (and reports) everything else.

.DESCRIPTION
  Prints one line per worktree: REMOVE/KEEP <path> [<branch>] — <reason>.
  With -DryRun nothing is changed. Without it, REMOVE worktrees are deleted
  (git worktree remove, never --force), their local branch is deleted, and
  the run ends with git worktree prune.

  A worktree is removable only when all hold: not the main checkout, the
  branch's PR is MERGED, the tree is clean, and
  `git cherry origin/<base> <branch>` shows no '+' line. See
  .agents/shared/worktree.md.
#>
[CmdletBinding()]
param(
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'

function Normalize-Path([string]$Path) {
    return ($Path -replace '\\', '/').TrimEnd('/')
}

# The main checkout is the parent of the common git dir.
$commonDir = git rev-parse --path-format=absolute --git-common-dir
if ($LASTEXITCODE -ne 0) { throw 'not inside a git repository' }
$mainPath = Normalize-Path (Split-Path $commonDir -Parent)
$currentPath = Normalize-Path (Get-Location).Path

# Parse `git worktree list --porcelain`.
$entries = @()
$entry = $null
foreach ($line in (git worktree list --porcelain)) {
    if ($line -match '^worktree (.+)$') {
        if ($entry) { $entries += $entry }
        $entry = @{ Path = Normalize-Path $Matches[1]; Branch = $null; Locked = $false; Bare = $false }
    }
    elseif ($line -match '^branch refs/heads/(.+)$') { $entry.Branch = $Matches[1] }
    elseif ($line -eq 'locked' -or $line -like 'locked *') { $entry.Locked = $true }
    elseif ($line -eq 'bare') { $entry.Bare = $true }
    elseif ($line -eq '' -and $entry) { $entries += $entry; $entry = $null }
}
if ($entry) { $entries += $entry }

function Get-Pr([string]$Branch) {
    $json = gh pr view $Branch --json number,state,baseRefName 2>$null
    if ($LASTEXITCODE -ne 0 -or -not $json) { return $null }
    return ($json | ConvertFrom-Json)
}

# Fetch each needed base branch once, so `git cherry` judges a current base.
$baseFetchOk = @{}
foreach ($e in $entries) {
    if (-not $e.Branch) { continue }
    $pr = Get-Pr $e.Branch
    $e.Pr = $pr
    if ($pr -and -not $baseFetchOk.ContainsKey($pr.baseRefName)) {
        git fetch --quiet origin $pr.baseRefName 2>$null
        $baseFetchOk[$pr.baseRefName] = ($LASTEXITCODE -eq 0)
    }
}

$removed = 0
$kept = 0
foreach ($e in $entries) {
    $label = if ($e.Branch) { $e.Branch } else { 'detached' }
    $keep = $null

    if ($e.Bare) { $keep = 'bare' }
    elseif ((Normalize-Path $e.Path) -eq $mainPath) { $keep = 'main checkout' }
    elseif ($e.Locked) { $keep = 'locked' }
    elseif (-not (Test-Path $e.Path)) { $keep = 'path missing (prune candidate)' }
    elseif (-not $e.Branch) { $keep = 'detached HEAD' }
    elseif (-not $e.Pr) { $keep = 'no PR for branch' }
    elseif ($e.Pr.state -eq 'CLOSED') { $keep = "PR #$($e.Pr.number) closed without merge" }
    elseif ($e.Pr.state -ne 'MERGED') { $keep = "PR #$($e.Pr.number) $($e.Pr.state)" }
    elseif (-not $baseFetchOk[$e.Pr.baseRefName]) { $keep = "cannot fetch base $($e.Pr.baseRefName)" }
    else {
        $dirty = git -C $e.Path status --porcelain 2>$null
        if ($dirty) { $keep = 'uncommitted changes' }
        else {
            $cherry = git -C $e.Path cherry "origin/$($e.Pr.baseRefName)" $e.Branch 2>$null
            if ($LASTEXITCODE -ne 0) { $keep = 'cherry check failed' }
            elseif ($cherry | Where-Object { $_ -like '+*' }) { $keep = 'patches not in base' }
            elseif ((Normalize-Path $e.Path) -eq $currentPath) { $keep = 'current session is in it' }
        }
    }

    if ($keep) {
        $kept++
        Write-Output "KEEP $($e.Path) [$label] — $keep"
        continue
    }

    if ($DryRun) {
        $removed++
        Write-Output "REMOVE $($e.Path) [$label] — PR #$($e.Pr.number) MERGED, clean, patches in $($e.Pr.baseRefName) (dry run)"
        continue
    }

    git worktree remove $e.Path 2>$null
    if ($LASTEXITCODE -ne 0) {
        $kept++
        Write-Output "KEEP $($e.Path) [$label] — git worktree remove failed"
        continue
    }
    git branch -D $e.Branch 2>$null | Out-Null
    $removed++
    Write-Output "REMOVE $($e.Path) [$label] — PR #$($e.Pr.number) MERGED, clean, patches in $($e.Pr.baseRefName)"
}

if (-not $DryRun -and $removed -gt 0) {
    git worktree prune
    if ($LASTEXITCODE -ne 0) { Write-Output 'KEEP — git worktree prune failed' }
}

if ($DryRun) {
    Write-Output "SUMMARY would-remove=$removed kept=$kept"
} else {
    Write-Output "SUMMARY removed=$removed kept=$kept"
}
