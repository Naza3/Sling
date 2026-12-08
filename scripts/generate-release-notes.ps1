#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Generates bilingual (Chinese + English) Markdown release notes for a Sling GitHub Release tag.
.DESCRIPTION
    Resolves release highlights from CHANGELOG.zh-CN.md and CHANGELOG.md in priority order so
    GitHub Releases are always rich and never blank:
      1. Matching version section `## [<version>]`
      2. Matching base version section `## [<base-version>]` (for pre-releases like v0.2.0-rc.1)
      3. Non-empty `## [Unreleased]` section
      4. Conventional Commits summary from `git log <prev-tag>..<target>` (when neither changelog matches)

    Rewrites repository-relative links (`./...`) to absolute tag URLs, appends a bilingual Windows x64
    package guide (Standard vs Self-Portable ZIP, Scoop, WinGet), and embeds SHA256SUMS.txt when provided.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Tag,

    [string]$ChangelogPath = "CHANGELOG.md",

    [string]$ZhChangelogPath = "CHANGELOG.zh-CN.md",

    [string]$Sha256SumsPath = "",

    [string]$Repo = "",

    [string]$OutputPath = "",

    [switch]$IncludeCompareLink
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Get-ChangelogSection {
    param(
        [string[]]$Lines,
        [string]$HeadingName
    )

    $escaped = [regex]::Escape($HeadingName)
    $startPattern = "(?i)^##\s+\[?$escaped\]?(?:\s|$|-)"
    $collecting = $false
    $collected = [System.Collections.Generic.List[string]]::new()

    foreach ($line in $Lines) {
        if (-not $collecting) {
            if ($line -match $startPattern) {
                $collecting = $true
            }
            continue
        }

        if ($line -match '^##\s+') {
            break
        }
        $collected.Add($line)
    }

    if (-not $collecting) {
        return $null
    }

    while ($collected.Count -gt 0 -and [string]::IsNullOrWhiteSpace($collected[0])) {
        $collected.RemoveAt(0)
    }
    while ($collected.Count -gt 0 -and [string]::IsNullOrWhiteSpace($collected[$collected.Count - 1])) {
        $collected.RemoveAt($collected.Count - 1)
    }

    if ($collected.Count -eq 0) {
        return $null
    }
    return ($collected -join "`n")
}

function Resolve-ChangelogHighlights {
    param(
        [string]$Path,
        [string]$Version,
        [string]$BaseVersion
    )

    if ([string]::IsNullOrWhiteSpace($Path) -or -not (Test-Path -LiteralPath $Path)) {
        return $null
    }

    $lines = @(Get-Content -LiteralPath $Path -Encoding utf8)
    $leaf = Split-Path -Path $Path -Leaf

    $text = Get-ChangelogSection -Lines $lines -HeadingName $Version
    if ($text) {
        return [pscustomobject]@{ Text = $text; Source = "$leaf [$Version]" }
    }

    if ($BaseVersion -ne $Version) {
        $text = Get-ChangelogSection -Lines $lines -HeadingName $BaseVersion
        if ($text) {
            return [pscustomobject]@{ Text = $text; Source = "$leaf [$BaseVersion]" }
        }
    }

    $text = Get-ChangelogSection -Lines $lines -HeadingName "Unreleased"
    if ($text) {
        return [pscustomobject]@{ Text = $text; Source = "$leaf [Unreleased]" }
    }

    return $null
}

function Resolve-TargetRefAndPreviousTag {
    param([string]$ReleaseTag)

    $targetRef = "HEAD"
    $null = & git rev-parse --verify --quiet "refs/tags/$ReleaseTag" 2>$null
    if ($LASTEXITCODE -eq 0) {
        $targetRef = $ReleaseTag
    }

    $mergedTags = @(& git tag --merged $targetRef --list "v*" --sort=-v:refname 2>$null | Where-Object { $_ -and $_ -ne $ReleaseTag })
    $prevTag = if ($mergedTags.Count -gt 0) { $mergedTags[0] } else { "" }

    return [pscustomobject]@{
        TargetRef = $targetRef
        PrevTag   = $prevTag
    }
}

function Get-ConventionalCommitSummary {
    param(
        [string]$TargetRef,
        [string]$PrevTag
    )

    $range = if ($PrevTag) { "$PrevTag..$TargetRef" } else { $TargetRef }
    $rawCommits = @(& git log --no-merges --pretty=format:"%h`t%s" $range 2>$null | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    if ($rawCommits.Count -eq 0) {
        return "Maintenance release."
    }

    $groups = [ordered]@{
        "Features"                  = [System.Collections.Generic.List[string]]::new()
        "Bug Fixes"                 = [System.Collections.Generic.List[string]]::new()
        "Performance"               = [System.Collections.Generic.List[string]]::new()
        "Refactoring & Maintenance" = [System.Collections.Generic.List[string]]::new()
        "Documentation & Tests"     = [System.Collections.Generic.List[string]]::new()
        "Other Changes"             = [System.Collections.Generic.List[string]]::new()
    }

    foreach ($row in $rawCommits) {
        $parts = $row -split "`t", 2
        if ($parts.Count -lt 2) { continue }
        $sha = $parts[0].Trim()
        $subject = $parts[1].Trim()

        if ($subject -match '^(?<type>[a-zA-Z]+)(?:\((?<scope>[^)]+)\))?(?<breaking>!)?:\s*(?<desc>.+)$') {
            $type = $Matches['type'].ToLowerInvariant()
            $scope = if ($Matches['scope']) { $Matches['scope'].Trim() } else { "" }
            $breaking = if ($Matches['breaking']) { "**[BREAKING]** " } else { "" }
            $desc = $Matches['desc'].Trim()
            $bullet = if ($scope) {
                "- $breaking**$scope**: $desc (``$sha``)"
            } else {
                "- $breaking$desc (``$sha``)"
            }

            switch ($type) {
                "feat" { $groups["Features"].Add($bullet) }
                "fix"  { $groups["Bug Fixes"].Add($bullet) }
                "perf" { $groups["Performance"].Add($bullet) }
                { $_ -in @("refactor", "build", "chore", "ci") } { $groups["Refactoring & Maintenance"].Add($bullet) }
                { $_ -in @("docs", "test") } { $groups["Documentation & Tests"].Add($bullet) }
                default { $groups["Other Changes"].Add($bullet) }
            }
        } else {
            $groups["Other Changes"].Add("- $subject (``$sha``)")
        }
    }

    $sections = [System.Collections.Generic.List[string]]::new()
    foreach ($entry in $groups.GetEnumerator()) {
        if ($entry.Value.Count -gt 0) {
            $sections.Add("### $($entry.Key)`n$($entry.Value -join "`n")")
        }
    }
    return ($sections -join "`n`n")
}

function Resolve-RepoSlug {
    param([string]$ProvidedRepo)

    if (-not [string]::IsNullOrWhiteSpace($ProvidedRepo)) {
        return $ProvidedRepo.Trim()
    }

    $remote = (& git remote get-url origin 2>$null)
    if ($LASTEXITCODE -eq 0 -and $remote) {
        if ($remote -match 'github\.com[:/](?<slug>[^/\s]+/[^/\s]+?)(?:\.git)?$') {
            return $Matches['slug']
        }
    }
    return ""
}

function Convert-RelativeLinks {
    param(
        [string]$Markdown,
        [string]$RepoSlug,
        [string]$ReleaseTag
    )

    if ([string]::IsNullOrWhiteSpace($RepoSlug) -or [string]::IsNullOrWhiteSpace($Markdown)) {
        return $Markdown
    }

    return [regex]::Replace(
        $Markdown,
        '\]\(\./([^)\s]+)\)',
        { param($m) "](https://github.com/$RepoSlug/blob/$ReleaseTag/$($m.Groups[1].Value))" }
    )
}

$ver = $Tag.TrimStart('v')
$baseVer = ($ver -split '-', 2)[0]
$gitInfo = Resolve-TargetRefAndPreviousTag -ReleaseTag $Tag
$repoSlug = Resolve-RepoSlug -ProvidedRepo $Repo

$zhMatch = Resolve-ChangelogHighlights -Path $ZhChangelogPath -Version $ver -BaseVersion $baseVer
$enMatch = Resolve-ChangelogHighlights -Path $ChangelogPath -Version $ver -BaseVersion $baseVer

$parts = [System.Collections.Generic.List[string]]::new()
$sources = [System.Collections.Generic.List[string]]::new()

if ($zhMatch -and $enMatch) {
    $zhBody = Convert-RelativeLinks -Markdown $zhMatch.Text -RepoSlug $repoSlug -ReleaseTag $Tag
    $enBody = Convert-RelativeLinks -Markdown $enMatch.Text -RepoSlug $repoSlug -ReleaseTag $Tag
    $parts.Add("## 更新说明（简体中文）`n`n$zhBody")
    $parts.Add("---")
    $parts.Add("## Release Notes (English)`n`n$enBody")
    $sources.Add($zhMatch.Source)
    $sources.Add($enMatch.Source)
} elseif ($zhMatch) {
    $zhBody = Convert-RelativeLinks -Markdown $zhMatch.Text -RepoSlug $repoSlug -ReleaseTag $Tag
    $parts.Add("## 更新说明（简体中文）`n`n$zhBody")
    $sources.Add($zhMatch.Source)
} elseif ($enMatch) {
    $enBody = Convert-RelativeLinks -Markdown $enMatch.Text -RepoSlug $repoSlug -ReleaseTag $Tag
    $parts.Add("## Release Notes (English)`n`n$enBody")
    $sources.Add($enMatch.Source)
} else {
    $fallback = Get-ConventionalCommitSummary -TargetRef $gitInfo.TargetRef -PrevTag $gitInfo.PrevTag
    $parts.Add($fallback)
    $sources.Add("git log fallback")
}

$parts.Add("---")

$downloadsSection = @"
### 下载包说明 / Downloads (Windows x64)

| 文件 / Package | 存储模式 / Storage | 适用场景 / Recommended For |
| :--- | :--- | :--- |
| ``sling-$Tag-windows-x64.zip`` | 标准模式（``%LOCALAPPDATA%\Sling``） | 日常 Windows 安装与 WinGet 升级 / Standard install & WinGet upgrades |
| ``sling-$Tag-windows-x64-portable.zip`` | 5A 自便携模式（内置 ``portable`` 标记） | U 盘与网盘便携工具箱，配置与索引随身存放 / USB & portable toolkits |
| ``sling.json`` / ``winget/*.yaml`` | 包管理器清单 / Package manifests | Scoop 与 WinGet 安装清单 |
"@
$parts.Add($downloadsSection.TrimEnd())

if (-not [string]::IsNullOrWhiteSpace($Sha256SumsPath) -and (Test-Path -LiteralPath $Sha256SumsPath)) {
    $sumsText = (Get-Content -LiteralPath $Sha256SumsPath -Raw).Trim()
    if (-not [string]::IsNullOrWhiteSpace($sumsText)) {
        $parts.Add("### 文件校验 / Checksums (SHA-256)`n`n``````text`n$sumsText`n``````")
    }
}

if ($IncludeCompareLink -and $repoSlug -and $gitInfo.PrevTag) {
    $parts.Add("**Full Changelog**: https://github.com/$repoSlug/compare/$($gitInfo.PrevTag)...$Tag")
}

$markdown = (($parts -join "`n`n") -replace "`r`n", "`n").TrimEnd() + "`n"
$sourceLabel = $sources -join " + "

if (-not [string]::IsNullOrWhiteSpace($OutputPath)) {
    $parent = Split-Path -Path $OutputPath -Parent
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    $fullOut = [System.IO.Path]::GetFullPath($OutputPath)
    [System.IO.File]::WriteAllText($fullOut, $markdown, [System.Text.UTF8Encoding]::new($false))
    Write-Host "Generated release notes for $Tag ($sourceLabel) -> $OutputPath"
} else {
    Write-Output $markdown
}
