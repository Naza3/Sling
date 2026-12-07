#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Enforces Sling architectural guardrails (L0 deterministic review gate).
.DESCRIPTION
    Checks:
      1. Strict unidirectional Workspace DAG & zero GPUI/Win32 in pure crates
      2. `unsafe` isolation strictly inside `crates/sling-win/src`
      3. File modularity budget (warn > 450 lines, fail > 600 lines)
      4. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$failed = $false

Write-Host "[1/4] Checking strict Workspace DAG..." -ForegroundColor Cyan
$allowedDeps = @{
    "sling-core"     = @()
    "sling-portable" = @("sling-core")
    "sling-search"   = @("sling-core")
    "sling-win"      = @("sling-core")
    "sling-engine"   = @("sling-core", "sling-portable", "sling-search")
    "sling-ui"       = @("sling-core", "sling-engine")
    "sling"          = @("sling-core", "sling-engine", "sling-ui", "sling-win")
}
$pureCrates = @("sling-core", "sling-portable", "sling-search", "sling-engine")

$meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
foreach ($pkg in $meta.packages) {
    $name = $pkg.name
    if (-not $allowedDeps.ContainsKey($name)) {
        Write-Error "Unexpected workspace member: $name"
        $failed = $true
        continue
    }
    $internal = @($pkg.dependencies | Where-Object { ($_.PSObject.Properties['path']) -and $_.path -ne $null -and $_.kind -eq $null } | ForEach-Object { $_.name })
    foreach ($dep in $internal) {
        if ($allowedDeps[$name] -notcontains $dep) {
            Write-Host "  FAIL: Disallowed internal dependency: $name -> $dep" -ForegroundColor Red
            $failed = $true
        }
    }
    if ($pureCrates -contains $name) {
        $forbidden = @($pkg.dependencies | Where-Object { $_.kind -eq $null -and ($_.name -like "gpui*" -or $_.name -like "windows*" -or $_.name -eq "winreg") })
        if ($forbidden.Count -gt 0) {
            Write-Host "  FAIL: Pure crate '$name' depends on UI/Win32 crate(s): $($forbidden.name -join ', ')" -ForegroundColor Red
            $failed = $true
        }
    }
}
Write-Host "  OK: Workspace DAG verified." -ForegroundColor Green

Write-Host "[2/4] Checking unsafe isolation (crates/sling-win only)..." -ForegroundColor Cyan
$nonWinFiles = Get-ChildItem -Recurse -Include *.rs -Path apps,crates | Where-Object { $_.FullName -notlike "*\crates\sling-win\*" }
foreach ($f in $nonWinFiles) {
    $hits = @(Select-String -Path $f.FullName -Pattern '\bunsafe\b')
    if ($hits.Count -gt 0) {
        Write-Host "  FAIL: unsafe found outside sling-win in $($f.FullName)" -ForegroundColor Red
        $failed = $true
    }
}
Write-Host "  OK: All unsafe code is strictly isolated inside sling-win." -ForegroundColor Green

Write-Host "[3/4] Checking production file modularity budget (excluding #[cfg(test)] blocks)..." -ForegroundColor Cyan
$allRs = Get-ChildItem -Recurse -Include *.rs -Path apps,crates | Where-Object { $_.FullName -notlike "*\tests\*" }
foreach ($f in $allRs) {
    $lines = @(Get-Content $f.FullName)
    $prodCount = $lines.Count
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i].Trim() -eq '#[cfg(test)]') {
            $prodCount = $i
            break
        }
    }
    $rel = $f.FullName.Replace((Get-Location).Path + '\', '')
    if ($prodCount -gt 600) {
        Write-Host "  FAIL: $rel has $prodCount production lines (> 600 hard cap)" -ForegroundColor Red
        $failed = $true
    } elseif ($prodCount -gt 450) {
        Write-Host "  WARN: $rel has $prodCount production lines (> 450 soft target)" -ForegroundColor Yellow
    }
}

Write-Host "[4/4] Running cargo fmt & clippy (-D warnings)..." -ForegroundColor Cyan
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { $failed = $true }
cargo clippy --workspace --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { $failed = $true }

if ($failed) {
    Write-Host "GUARDRAIL CHECK FAILED." -ForegroundColor Red
    exit 1
}
Write-Host "ALL SLING GUARDRAILS PASSED." -ForegroundColor Green
