#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Atomically bumps Sling's release version across Cargo.toml, Cargo.lock, Scoop, WinGet, and bilingual changelogs.
.DESCRIPTION
    Single-command release preparation so Git history, workspace lockfile, package manifests, PE VERSIONINFO,
    bilingual changelogs, and Git tags always stay strictly synchronized before pushing `vX.Y.Z` to GitHub.

    Steps performed:
      1. Validates strict SemVer 2.0.0 version format (without +build metadata) and clean Git working tree.
      2. Updates `[workspace.package].version` in Cargo.toml.
      3. Refreshes Cargo.lock offline (`cargo update --workspace --offline`) so `cargo build --locked` passes in CI.
      4. Updates `packaging/scoop/sling.json` (version + concrete download URL, preserving autoupdate `v$version`).
      5. Updates all 4 `packaging/winget/*.yaml` manifests (PackageVersion, ReleaseDate, InstallerUrl, ReleaseNotesUrl).
      6. Archives `## [Unreleased]` into `## [<version>] - <YYYY-MM-DD>` in CHANGELOG.md and CHANGELOG.zh-CN.md.
      7. Runs version-sync unit tests (`sling-core` + `sling-win`) and previews bilingual GitHub Release notes.
      8. With `-Commit`, creates `chore(release): release v<version>` and annotated tag `v<version>`.
.EXAMPLE
    pwsh -File scripts/prepare-release.ps1 -Version 0.2.0 -DryRun
.EXAMPLE
    pwsh -File scripts/prepare-release.ps1 -Version 0.2.0 -Commit
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$ReleaseDate = "",

    [switch]$DryRun,

    [switch]$Commit,

    [switch]$AllowDirty,

    [switch]$SkipVerify
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Test-StrictReleaseSemVer {
    param([string]$Raw)

    # Strict SemVer 2.0.0 without `+build` metadata (WinGet / PE / GitHub asset names disallow +build).
    $pattern = '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?$'
    return ($Raw -cmatch $pattern)
}

function Write-Utf8NoBomLf {
    param(
        [string]$Path,
        [string]$Content
    )

    $normalized = ($Content -replace "`r`n", "`n").TrimEnd("`n") + "`n"
    $fullPath = [System.IO.Path]::GetFullPath($Path)
    [System.IO.File]::WriteAllText($fullPath, $normalized, [System.Text.UTF8Encoding]::new($false))
}

function Update-WorkspaceCargoToml {
    param(
        [string]$Path,
        [string]$NewVersion,
        [bool]$IsDryRun
    )

    $lines = @(Get-Content -LiteralPath $Path -Encoding utf8)
    $inWorkspacePkg = $false
    $updated = $false
    $oldVersion = ""

    for ($i = 0; $i -lt $lines.Count; $i++) {
        $trimmed = $lines[$i].Trim()
        if ($trimmed -match '^\[.+\]$') {
            $inWorkspacePkg = ($trimmed -eq '[workspace.package]')
            continue
        }
        if ($inWorkspacePkg -and $lines[$i] -match '^(\s*version\s*=\s*)"([^"]+)"(.*)$') {
            $oldVersion = $Matches[2]
            $lines[$i] = "$($Matches[1])`"$NewVersion`"$($Matches[3])"
            $updated = $true
            break
        }
    }

    if (-not $updated) {
        throw "Could not find [workspace.package] version in $Path"
    }

    if (-not $IsDryRun) {
        Write-Utf8NoBomLf -Path $Path -Content ($lines -join "`n")
    }
    return $oldVersion
}

function Update-ScoopManifest {
    param(
        [string]$Path,
        [string]$NewVersion,
        [bool]$IsDryRun
    )

    $raw = (Get-Content -LiteralPath $Path -Raw -Encoding utf8) -replace "`r`n", "`n"
    $tag = "v$NewVersion"

    $verPattern = '(?m)^(\s*"version"\s*:\s*)"[^"]+"'
    if ($raw -notmatch $verPattern) {
        throw "Could not find version field in $Path"
    }
    $next = [regex]::Replace($raw, $verPattern, "`${1}`"$NewVersion`"", 1)

    # Match concrete numeric release tags (`v0.1.0`) ONLY so Scoop's `autoupdate` `v$version` template stays intact.
    $urlPattern = '/releases/download/v\d[^/$"]+/sling-v\d[^/$"]+-windows-x64-portable\.zip'
    if ($next -notmatch $urlPattern) {
        throw "Could not find concrete portable release URL in $Path"
    }
    $next = [regex]::Replace(
        $next,
        $urlPattern,
        "/releases/download/$tag/sling-$tag-windows-x64-portable.zip",
        1
    )

    if ($next -notlike '*v$version/sling-v$version-windows-x64-portable.zip*') {
        throw "Scoop autoupdate v`$version template check failed in $Path"
    }

    if (-not $IsDryRun) {
        Write-Utf8NoBomLf -Path $Path -Content $next
    }
}

function Update-WingetManifests {
    param(
        [string]$Dir,
        [string]$NewVersion,
        [string]$DateStamp,
        [bool]$IsDryRun
    )

    $tag = "v$NewVersion"
    $files = @(Get-ChildItem -LiteralPath $Dir -Filter "*.yaml" | Sort-Object Name)
    if ($files.Count -eq 0) {
        throw "No WinGet YAML manifests found in $Dir"
    }

    $installerUrlHits = 0
    $releaseNotesHits = 0

    foreach ($file in $files) {
        $raw = (Get-Content -LiteralPath $file.FullName -Raw -Encoding utf8) -replace "`r`n", "`n"
        if ($raw -notmatch '(?m)^PackageVersion: .*$') {
            throw "Missing PackageVersion field in $($file.Name)"
        }
        $next = [regex]::Replace($raw, '(?m)^PackageVersion: .*$', "PackageVersion: $NewVersion")
        $next = [regex]::Replace($next, '(?m)^ReleaseDate: .*$', "ReleaseDate: $DateStamp")

        $instPattern = '/releases/download/v\d[^/\s]+/sling-v\d[^/\s]+-windows-x64\.zip'
        if ($next -match $instPattern) {
            $installerUrlHits++
            $next = [regex]::Replace(
                $next,
                $instPattern,
                "/releases/download/$tag/sling-$tag-windows-x64.zip"
            )
        }

        $notesPattern = '(?m)^(ReleaseNotesUrl:\s*https://github\.com/[^/\s]+/[^/\s]+/releases/tag/)v[^\s]+$'
        if ($next -match $notesPattern) {
            $releaseNotesHits++
            $next = [regex]::Replace($next, $notesPattern, "`${1}$tag")
        }

        if (-not $IsDryRun) {
            Write-Utf8NoBomLf -Path $file.FullName -Content $next
        }
    }

    if ($installerUrlHits -lt 1 -or $releaseNotesHits -lt 1) {
        throw "Unexpected WinGet manifest structure (installerUrlHits=$installerUrlHits, releaseNotesHits=$releaseNotesHits)"
    }
    return $files.Count
}

function Update-ChangelogFile {
    param(
        [string]$Path,
        [string]$NewVersion,
        [string]$DateStamp,
        [bool]$IsDryRun
    )

    if (-not (Test-Path -LiteralPath $Path)) {
        return "missing"
    }

    $lines = @(Get-Content -LiteralPath $Path -Encoding utf8)
    $escaped = [regex]::Escape($NewVersion)
    # Match exact `[0.2.0]` or `0.2.0` heading (must not match `0.2.0-rc.1`).
    $exactVersionHeading = "(?i)^##\s+(?:\[$escaped\]|$escaped)(?:\s|$)"
    foreach ($line in $lines) {
        if ($line -match $exactVersionHeading) {
            return "already-present"
        }
    }

    $unreleasedIdx = -1
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '(?i)^##\s+\[Unreleased\]\s*$') {
            $unreleasedIdx = $i
            break
        }
    }
    if ($unreleasedIdx -lt 0) {
        return "no-unreleased-heading"
    }

    $nextSectionIdx = $lines.Count
    for ($i = $unreleasedIdx + 1; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^##\s+') {
            $nextSectionIdx = $i
            break
        }
    }

    $unreleasedBody = @()
    if ($nextSectionIdx -gt $unreleasedIdx + 1) {
        $unreleasedBody = @($lines[($unreleasedIdx + 1)..($nextSectionIdx - 1)])
    }
    $nonBlankBody = @($unreleasedBody | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    if ($nonBlankBody.Count -eq 0) {
        return "unreleased-empty"
    }

    $out = [System.Collections.Generic.List[string]]::new()
    for ($i = 0; $i -le $unreleasedIdx; $i++) {
        $out.Add($lines[$i])
    }
    $out.Add("")
    $out.Add("## [$NewVersion] - $DateStamp")

    $startBody = 0
    while ($startBody -lt $unreleasedBody.Count -and [string]::IsNullOrWhiteSpace($unreleasedBody[$startBody])) {
        $startBody++
    }
    $out.Add("")
    for ($i = $startBody; $i -lt $unreleasedBody.Count; $i++) {
        $out.Add($unreleasedBody[$i])
    }
    for ($i = $nextSectionIdx; $i -lt $lines.Count; $i++) {
        $out.Add($lines[$i])
    }

    if (-not $IsDryRun) {
        Write-Utf8NoBomLf -Path $Path -Content ($out -join "`n")
    }
    return "archived"
}

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$notesScript = Join-Path $PSScriptRoot "generate-release-notes.ps1"
$readmeScript = Join-Path $PSScriptRoot "rewrite-release-readme.ps1"
Push-Location $repoRoot
try {
    $cleanVer = $Version.Trim() -replace '^[vV]', ''
    if (-not (Test-StrictReleaseSemVer -Raw $cleanVer)) {
        throw "Invalid SemVer 2.0.0 release version: '$Version' (expected e.g. 0.2.0 or 0.2.0-rc.1; +build is not supported)"
    }
    $tag = "v$cleanVer"

    $dateStamp = if ([string]::IsNullOrWhiteSpace($ReleaseDate)) {
        (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")
    } else {
        $parsedDate = [datetime]::MinValue
        $ok = [datetime]::TryParseExact(
            $ReleaseDate,
            "yyyy-MM-dd",
            [System.Globalization.CultureInfo]::InvariantCulture,
            [System.Globalization.DateTimeStyles]::None,
            [ref]$parsedDate
        )
        if (-not $ok) {
            throw "ReleaseDate must be a valid calendar date YYYY-MM-DD (got '$ReleaseDate')"
        }
        $ReleaseDate
    }

    $null = & git rev-parse --verify --quiet "refs/tags/$tag" 2>$null
    if ($LASTEXITCODE -eq 0) {
        throw "Git tag '$tag' already exists."
    }

    if (-not $DryRun -and -not $AllowDirty) {
        $dirty = @(& git status --porcelain)
        if ($dirty.Count -gt 0) {
            throw "Working tree is not clean. Commit or stash changes first (or pass -AllowDirty / -DryRun)."
        }
    }

    $modeLabel = if ($DryRun) { "DRY-RUN" } else { "APPLY" }
    Write-Host "[$modeLabel] Preparing Sling release $tag ($dateStamp)..." -ForegroundColor Cyan

    $oldVer = Update-WorkspaceCargoToml -Path "Cargo.toml" -NewVersion $cleanVer -IsDryRun:$DryRun
    Write-Host "  Cargo.toml: $oldVer -> $cleanVer"

    Update-ScoopManifest -Path "packaging/scoop/sling.json" -NewVersion $cleanVer -IsDryRun:$DryRun
    Write-Host "  packaging/scoop/sling.json: updated to $cleanVer ($tag)"

    $wingetCount = Update-WingetManifests -Dir "packaging/winget" -NewVersion $cleanVer -DateStamp $dateStamp -IsDryRun:$DryRun
    Write-Host "  packaging/winget/*.yaml: updated $wingetCount manifest(s) to $cleanVer"

    $enStatus = Update-ChangelogFile -Path "CHANGELOG.md" -NewVersion $cleanVer -DateStamp $dateStamp -IsDryRun:$DryRun
    $zhStatus = Update-ChangelogFile -Path "CHANGELOG.zh-CN.md" -NewVersion $cleanVer -DateStamp $dateStamp -IsDryRun:$DryRun
    Write-Host "  CHANGELOG.md: $enStatus | CHANGELOG.zh-CN.md: $zhStatus"

    if ($DryRun) {
        Write-Host "`n[DRY-RUN] Previewing bilingual release notes for ${tag}:" -ForegroundColor Yellow
        & $notesScript -Tag $tag -IncludeCompareLink
        Write-Host "`n[DRY-RUN] Complete. No files were modified." -ForegroundColor Green
        return
    }

    Write-Host "  Refreshing Cargo.lock offline..." -ForegroundColor Cyan
    & cargo update --workspace --offline
    if ($LASTEXITCODE -ne 0) {
        throw "cargo update --workspace --offline failed"
    }

    if (-not $SkipVerify) {
        Write-Host "  Verifying version-sync tests (WinGet + Scoop)..." -ForegroundColor Cyan
        & cargo test -p sling-core repo_deny_toml_and_winget_manifests_stay_valid_and_version_synced --locked
        if ($LASTEXITCODE -ne 0) { throw "sling-core WinGet manifest version sync test failed" }
        & cargo test -p sling-win repo_scoop_manifest_is_valid_and_matches_crate_version --locked
        if ($LASTEXITCODE -ne 0) { throw "sling-win Scoop manifest version sync test failed" }
    }

    Write-Host "  Verifying release notes & packaged README rewrite..." -ForegroundColor Cyan
    $previewOut = Join-Path ([System.IO.Path]::GetTempPath()) "sling-release-notes-$tag-$PID.md"
    $readmePreviewDir = Join-Path ([System.IO.Path]::GetTempPath()) "sling-release-readme-$tag-$PID"
    try {
        & $notesScript -Tag $tag -OutputPath $previewOut -IncludeCompareLink
        foreach ($readme in @("README.md", "README.zh-CN.md")) {
            & $readmeScript -InputPath $readme -OutputPath (Join-Path $readmePreviewDir $readme) -Ref $tag
        }
    } finally {
        Remove-Item -LiteralPath $previewOut -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $readmePreviewDir -Recurse -Force -ErrorAction SilentlyContinue
    }

    if ($Commit) {
        $stagePaths = @(
            "Cargo.toml",
            "Cargo.lock",
            "packaging/scoop/sling.json",
            "packaging/winget",
            "CHANGELOG.md",
            "CHANGELOG.zh-CN.md"
        )
        & git add -- $stagePaths
        if ($LASTEXITCODE -ne 0) { throw "git add failed" }
        & git commit --only -m "chore(release): release $tag" -- $stagePaths
        if ($LASTEXITCODE -ne 0) { throw "git commit failed" }
        & git tag -a $tag -m "Release $tag"
        if ($LASTEXITCODE -ne 0) { throw "git tag failed" }
        Write-Host "`nCreated release commit and annotated tag '$tag'." -ForegroundColor Green
        Write-Host "Next step to publish on GitHub Actions:" -ForegroundColor Cyan
        Write-Host "  git push origin main --follow-tags" -ForegroundColor White
    } else {
        Write-Host "`nRelease files updated for $tag (not committed yet)." -ForegroundColor Green
        Write-Host "Inspect git diff, then commit & tag:" -ForegroundColor Cyan
        Write-Host "  git add Cargo.toml Cargo.lock packaging CHANGELOG.md CHANGELOG.zh-CN.md" -ForegroundColor White
        Write-Host "  git commit -m `"chore(release): release $tag`" && git tag -a $tag -m `"Release $tag`"" -ForegroundColor White
        Write-Host "  git push origin main --follow-tags" -ForegroundColor White
    }
} finally {
    Pop-Location
}
