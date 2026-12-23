#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Rewrites repository-relative image and document links in packaged Release README files.
.DESCRIPTION
    Release ZIP archives intentionally ship only `sling.exe`, `README.md`, `README.zh-CN.md`,
    `LICENSE` (and `portable` for Self-Portable), without bundling `assets/` or repo docs.
    This script copies a source README to a staging output path while rewriting:
      - Unpackaged relative images (`src="./..."`, `srcset="./..."`, `![...](./...)`)
        -> `https://raw.githubusercontent.com/<repo>/<ref>/...`
      - Unpackaged relative links (`href="./..."`, `[...](./...)`)
        -> `https://github.com/<repo>/tree/<ref>/...` (trailing `/`) or `/blob/<ref>/...`
      - Packaged sibling links (`./README.md`, `./README.zh-CN.md`, `./LICENSE`)
        -> preserved as local relative paths.

    Fails fast if any unpackaged `./` link or image reference remains un-rewritten.
.EXAMPLE
    pwsh -File scripts/rewrite-release-readme.ps1 -InputPath README.md -OutputPath dist/standard/README.md -Repo Naza3/Sling -Ref v0.3.5
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$InputPath,

    [Parameter(Mandatory = $true)]
    [string]$OutputPath,

    [Parameter(Mandatory = $true)]
    [string]$Ref,

    [string]$Repo = "",

    [string[]]$PackagedFiles = @("README.md", "README.zh-CN.md", "LICENSE")
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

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

function Write-Utf8NoBomLf {
    param(
        [string]$Path,
        [string]$Content
    )

    $normalized = ($Content -replace "`r`n", "`n").TrimEnd("`n") + "`n"
    $fullPath = [System.IO.Path]::GetFullPath($Path)
    $parent = Split-Path -Path $fullPath -Parent
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    [System.IO.File]::WriteAllText($fullPath, $normalized, [System.Text.UTF8Encoding]::new($false))
}

if (-not (Test-Path -LiteralPath $InputPath)) {
    throw "Input README not found: $InputPath"
}

$cleanRef = $Ref.Trim()
if ([string]::IsNullOrWhiteSpace($cleanRef) -or $cleanRef -match '\s' -or $cleanRef.Contains('..')) {
    throw "Invalid Git ref for Release README rewrite: '$Ref'"
}

$repoSlug = Resolve-RepoSlug -ProvidedRepo $Repo
if ($repoSlug -notmatch '^[^/\s]+/[^/\s]+$') {
    throw "Unable to resolve valid GitHub repo slug (expected 'owner/repo', got '$repoSlug')"
}

$packagedSet = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
foreach ($f in $PackagedFiles) {
    $norm = (($f.Trim() -replace '\\', '/') -replace '^\./', '').TrimStart('/')
    if (-not [string]::IsNullOrWhiteSpace($norm)) {
        $null = $packagedSet.Add($norm)
    }
}

$rawBase = "https://raw.githubusercontent.com/$repoSlug/$cleanRef"
$blobBase = "https://github.com/$repoSlug/blob/$cleanRef"
$treeBase = "https://github.com/$repoSlug/tree/$cleanRef"

$isPackaged = {
    param([string]$RelTarget)
    $cleanPath = (($RelTarget -split '[?#]', 2)[0] -replace '\\', '/').TrimStart('/')
    return $packagedSet.Contains($cleanPath)
}

$toRawUrl = {
    param([string]$RelTarget)
    $clean = $RelTarget.TrimStart('/')
    return "$rawBase/$clean"
}

$toRepoLinkUrl = {
    param([string]$RelTarget)
    $clean = $RelTarget.TrimStart('/')
    $pathOnly = ($clean -split '[?#]', 2)[0]
    if ($pathOnly.EndsWith('/')) {
        return "$treeBase/$clean"
    }
    return "$blobBase/$clean"
}

$content = (Get-Content -LiteralPath $InputPath -Raw -Encoding utf8) -replace "`r`n", "`n"

# 1. HTML `src="./..."` attributes -> raw.githubusercontent.com
$content = [regex]::Replace(
    $content,
    '(?i)(\bsrc=")\./([^"]+)(")',
    {
        param($m)
        $rel = $m.Groups[2].Value
        if (& $isPackaged $rel) { return $m.Value }
        return "$($m.Groups[1].Value)$(& $toRawUrl $rel)$($m.Groups[3].Value)"
    }
)

# 2. HTML `srcset="..."` attributes (supports single or comma-separated candidates) -> raw.githubusercontent.com
$content = [regex]::Replace(
    $content,
    '(?i)(\bsrcset=")([^"]+)(")',
    {
        param($m)
        $rewritten = [regex]::Replace(
            $m.Groups[2].Value,
            '(^|,\s*)\./([^\s,"]+)',
            {
                param($entry)
                $rel = $entry.Groups[2].Value
                if (& $isPackaged $rel) { return $entry.Value }
                return "$($entry.Groups[1].Value)$(& $toRawUrl $rel)"
            }
        )
        return "$($m.Groups[1].Value)$rewritten$($m.Groups[3].Value)"
    }
)

# 3. Markdown images `![alt](./path)` -> raw.githubusercontent.com
$content = [regex]::Replace(
    $content,
    '(!\[[^\]]*\]\()\./([^)\s]+)(\))',
    {
        param($m)
        $rel = $m.Groups[2].Value
        if (& $isPackaged $rel) { return $m.Value }
        return "$($m.Groups[1].Value)$(& $toRawUrl $rel)$($m.Groups[3].Value)"
    }
)

# 4. HTML `href="./..."` links -> github.com blob/tree (preserving packaged siblings)
$content = [regex]::Replace(
    $content,
    '(?i)(\bhref=")\./([^"]+)(")',
    {
        param($m)
        $rel = $m.Groups[2].Value
        if (& $isPackaged $rel) { return $m.Value }
        return "$($m.Groups[1].Value)$(& $toRepoLinkUrl $rel)$($m.Groups[3].Value)"
    }
)

# 5. Markdown links `[label](./path)` (excluding images) -> github.com blob/tree (preserving packaged siblings)
$content = [regex]::Replace(
    $content,
    '((?<!\!)\[[^\]]+\]\()\./([^)\s]+)(\))',
    {
        param($m)
        $rel = $m.Groups[2].Value
        if (& $isPackaged $rel) { return $m.Value }
        return "$($m.Groups[1].Value)$(& $toRepoLinkUrl $rel)$($m.Groups[3].Value)"
    }
)

# Post-rewrite verification: fail fast if any unpackaged `./` link/image reference remains.
$stragglers = [System.Collections.Generic.List[string]]::new()
foreach ($pattern in @(
    '(?i)\b(?:src|href)="\./([^"]+)"',
    '(?i)\bsrcset="(?:[^"]*?(?:^|,\s*))?\./([^\s,"]+)',
    '\]\(\./([^)\s]+)\)'
)) {
    foreach ($match in [regex]::Matches($content, $pattern)) {
        $rel = $match.Groups[1].Value
        if (-not (& $isPackaged $rel)) {
            $stragglers.Add($rel)
        }
    }
}
if ($stragglers.Count -gt 0) {
    throw "Unpackaged relative paths remained after rewriting '$InputPath': $($stragglers -join ', ')"
}

Write-Utf8NoBomLf -Path $OutputPath -Content $content
Write-Host "Rewrote Release README ($InputPath -> $OutputPath, ref=$cleanRef, repo=$repoSlug)"
