<#
.SYNOPSIS
    Zero-dependency Windows runtime performance benchmark for Sling.
.DESCRIPTION
    Measures end-to-end cold-start milestones (empty-DB first run & cached daily runs),
    foreground & background-tray memory footprint (exact Task Manager Private Working Set,
    Private Commit, Working Set, Peak Working Set), kernel/GDI/USER handle counts,
    idle CPU %, memory/handle drift at rest, and tray-to-window wake latency.

    Runs in an isolated temporary Self-Portable directory so your real %LOCALAPPDATA%\Sling
    or repository data/ is never touched.
.EXAMPLE
    pwsh -File scripts/bench-runtime.ps1
    pwsh -File scripts/bench-runtime.ps1 -Build -Runs 5 -IdleSeconds 5 -JsonOut bench.json
#>
[CmdletBinding()]
param(
    [string]$BinaryPath = "target\release\sling.exe",
    [ValidateRange(1, 20)]
    [int]$Runs = 5,
    [ValidateRange(2, 30)]
    [int]$IdleSeconds = 5,
    [switch]$Build,
    [switch]$StopExisting,
    [string]$JsonOut = "",
    [switch]$KeepTemp
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")

# Locale-independent Win32 P/Invoke helpers for exact Private Working Set, GDI/USER objects,
# hidden shell host signaling (WM_COMMAND MENU_QUIT / MENU_TOGGLE), and window visibility timing.
if (-not ("SlingBenchWin32" -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class SlingBenchWin32 {
    public const uint WM_COMMAND = 0x0111;
    public const int MENU_TOGGLE = 1001;
    public const int MENU_QUIT = 1006;
    public const uint GR_GDIOBJECTS = 0;
    public const uint GR_USEROBJECTS = 1;

    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_MEMORY_COUNTERS_EX {
        public uint cb;
        public uint PageFaultCount;
        public UIntPtr PeakWorkingSetSize;
        public UIntPtr WorkingSetSize;
        public UIntPtr QuotaPeakPagedPoolUsage;
        public UIntPtr QuotaPagedPoolUsage;
        public UIntPtr QuotaPeakNonPagedPoolUsage;
        public UIntPtr QuotaNonPagedPoolUsage;
        public UIntPtr PagefileUsage;
        public UIntPtr PeakPagefileUsage;
        public UIntPtr PrivateUsage;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_MEMORY_COUNTERS_EX2 {
        public uint cb;
        public uint PageFaultCount;
        public UIntPtr PeakWorkingSetSize;
        public UIntPtr WorkingSetSize;
        public UIntPtr QuotaPeakPagedPoolUsage;
        public UIntPtr QuotaPagedPoolUsage;
        public UIntPtr QuotaPeakNonPagedPoolUsage;
        public UIntPtr QuotaNonPagedPoolUsage;
        public UIntPtr PagefileUsage;
        public UIntPtr PeakPagefileUsage;
        public UIntPtr PrivateUsage;
        public UIntPtr PrivateWorkingSetSize;
        public ulong SharedCommitUsage;
    }

    public struct MemSnapshot {
        public ulong PrivateWorkingSetBytes;
        public ulong WorkingSetBytes;
        public ulong PeakWorkingSetBytes;
        public ulong PrivateCommitBytes;
        public uint GdiObjects;
        public uint UserObjects;
        public bool HasExactPrivateWs;
    }

    [DllImport("psapi.dll", SetLastError = true)]
    private static extern bool GetProcessMemoryInfo(IntPtr hProcess, out PROCESS_MEMORY_COUNTERS_EX2 counters, uint cb);

    [DllImport("psapi.dll", SetLastError = true)]
    private static extern bool GetProcessMemoryInfo(IntPtr hProcess, out PROCESS_MEMORY_COUNTERS_EX counters, uint cb);

    [DllImport("user32.dll")]
    private static extern uint GetGuiResources(IntPtr hProcess, uint uiFlags);

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

    public static MemSnapshot SampleMemory(IntPtr hProcess) {
        var snap = new MemSnapshot();
        var ex2 = new PROCESS_MEMORY_COUNTERS_EX2 { cb = (uint)Marshal.SizeOf<PROCESS_MEMORY_COUNTERS_EX2>() };
        if (GetProcessMemoryInfo(hProcess, out ex2, ex2.cb)) {
            snap.PrivateWorkingSetBytes = ex2.PrivateWorkingSetSize.ToUInt64();
            snap.WorkingSetBytes = ex2.WorkingSetSize.ToUInt64();
            snap.PeakWorkingSetBytes = ex2.PeakWorkingSetSize.ToUInt64();
            snap.PrivateCommitBytes = ex2.PrivateUsage.ToUInt64();
            snap.HasExactPrivateWs = true;
        } else {
            var ex = new PROCESS_MEMORY_COUNTERS_EX { cb = (uint)Marshal.SizeOf<PROCESS_MEMORY_COUNTERS_EX>() };
            if (GetProcessMemoryInfo(hProcess, out ex, ex.cb)) {
                snap.WorkingSetBytes = ex.WorkingSetSize.ToUInt64();
                snap.PeakWorkingSetBytes = ex.PeakWorkingSetSize.ToUInt64();
                snap.PrivateCommitBytes = ex.PrivateUsage.ToUInt64();
                snap.PrivateWorkingSetBytes = ex.PrivateUsage.ToUInt64();
                snap.HasExactPrivateWs = false;
            }
        }
        snap.GdiObjects = GetGuiResources(hProcess, GR_GDIOBJECTS);
        snap.UserObjects = GetGuiResources(hProcess, GR_USEROBJECTS);
        return snap;
    }

    public static IntPtr FindWindowByClassForPid(int pid, string targetClass) {
        IntPtr found = IntPtr.Zero;
        var sb = new StringBuilder(128);
        EnumWindows((hWnd, lParam) => {
            GetWindowThreadProcessId(hWnd, out uint winPid);
            if (winPid != (uint)pid) return true;
            sb.Clear();
            GetClassNameW(hWnd, sb, sb.Capacity);
            if (string.Equals(sb.ToString(), targetClass, StringComparison.Ordinal)) {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static IntPtr FindMainWindowForPid(int pid) {
        IntPtr found = IntPtr.Zero;
        var cls = new StringBuilder(128);
        var title = new StringBuilder(128);
        EnumWindows((hWnd, lParam) => {
            GetWindowThreadProcessId(hWnd, out uint winPid);
            if (winPid != (uint)pid) return true;
            cls.Clear();
            GetClassNameW(hWnd, cls, cls.Capacity);
            if (string.Equals(cls.ToString(), "SlingHiddenShellWindowClass", StringComparison.Ordinal)) {
                return true;
            }
            title.Clear();
            GetWindowTextW(hWnd, title, title.Capacity);
            if (string.Equals(title.ToString(), "Sling", StringComparison.Ordinal)) {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
}

function Get-Percentile {
    param([double[]]$Values, [double]$Pct)
    if (-not $Values -or $Values.Count -eq 0) { return 0.0 }
    $sorted = $Values | Sort-Object
    if ($sorted.Count -eq 1) { return [double]$sorted[0] }
    $rank = ($Pct / 100.0) * ($sorted.Count - 1)
    $lo = [int][Math]::Floor($rank)
    $hi = [int][Math]::Ceiling($rank)
    if ($lo -eq $hi) { return [double]$sorted[$lo] }
    $frac = $rank - $lo
    return [double]($sorted[$lo] + ($sorted[$hi] - $sorted[$lo]) * $frac)
}

function Stop-SlingGracefully {
    param([System.Diagnostics.Process]$Proc)
    if (-not $Proc -or $Proc.HasExited) { return }
    try {
        $shellHwnd = [SlingBenchWin32]::FindWindowByClassForPid($Proc.Id, "SlingHiddenShellWindowClass")
        if ($shellHwnd -ne [IntPtr]::Zero) {
            [void][SlingBenchWin32]::PostMessageW(
                $shellHwnd,
                [SlingBenchWin32]::WM_COMMAND,
                [IntPtr][SlingBenchWin32]::MENU_QUIT,
                [IntPtr]::Zero
            )
            if ($Proc.WaitForExit(4000)) { return }
        }
    } catch {}
    try {
        if (-not $Proc.HasExited) {
            $Proc.Kill()
            [void]$Proc.WaitForExit(3000)
        }
    } catch {}
}

# Preflight: ensure no existing sling.exe holds target\release\sling.exe or the single-instance Mutex.
$Existing = Get-Process -Name "sling" -ErrorAction SilentlyContinue
if ($Existing) {
    if ($StopExisting) {
        Write-Host "Stopping existing sling.exe process(es) gracefully..." -ForegroundColor DarkYellow
        foreach ($p in $Existing) {
            Stop-SlingGracefully -Proc $p
        }
        Start-Sleep -Milliseconds 300
    } else {
        $pids = ($Existing | ForEach-Object { $_.Id }) -join ", "
        throw "Detected running sling.exe process(es) (PID: $pids). Close existing Sling (or pass -StopExisting) before building/benchmarking to avoid file lock and single-instance exit."
    }
}

if ($Build) {
    Write-Host "[0/3] Building locked Release binary..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    try {
        cargo build --release --bin sling --locked
        if ($LASTEXITCODE -ne 0) { throw "Release build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}

$ResolvedBin = if ([System.IO.Path]::IsPathRooted($BinaryPath)) {
    $BinaryPath
} else {
    Join-Path $RepoRoot $BinaryPath
}
if (-not (Test-Path -LiteralPath $ResolvedBin -PathType Leaf)) {
    throw "Sling binary not found at '$ResolvedBin'. Pass -Build or run 'cargo build --release --bin sling --locked'."
}
$ResolvedBin = (Resolve-Path -LiteralPath $ResolvedBin).Path

function Read-LogLinesSafe {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return @() }
    try {
        $fs = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        try {
            $sr = New-Object System.IO.StreamReader($fs, [System.Text.Encoding]::UTF8)
            $content = $sr.ReadToEnd()
            if ([string]::IsNullOrEmpty($content)) { return @() }
            return @($content -split "`r?`n" | Where-Object { $_ -ne "" })
        } finally {
            $fs.Dispose()
        }
    } catch {
        return @()
    }
}

function Sample-ProcessMetrics {
    param([System.Diagnostics.Process]$Proc)
    $Proc.Refresh()
    $mem = [SlingBenchWin32]::SampleMemory($Proc.Handle)
    return [pscustomobject]@{
        PrivateWsMB    = [Math]::Round($mem.PrivateWorkingSetBytes / 1MB, 2)
        WorkingSetMB   = [Math]::Round($mem.WorkingSetBytes / 1MB, 2)
        PeakWsMB       = [Math]::Round($mem.PeakWorkingSetBytes / 1MB, 2)
        PrivateCommitMB = [Math]::Round($mem.PrivateCommitBytes / 1MB, 2)
        Handles        = $Proc.HandleCount
        GdiObjects     = $mem.GdiObjects
        UserObjects    = $mem.UserObjects
        CpuMs          = [Math]::Round($Proc.TotalProcessorTime.TotalMilliseconds, 1)
        ExactPrivateWs = $mem.HasExactPrivateWs
    }
}

function Invoke-ColdStartRun {
    param(
        [string]$ExePath,
        [string]$LogPath,
        [string]$Arguments = "",
        [switch]$WaitForIconWarmup,
        [int]$TimeoutMs = 30000
    )
    $prevCount = (Read-LogLinesSafe -Path $LogPath).Count
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ExePath
    $psi.WorkingDirectory = Split-Path -Parent $ExePath
    $psi.Arguments = $Arguments
    $psi.UseShellExecute = $false

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = [System.Diagnostics.Process]::Start($psi)
    $startupLine = $null
    $scanLine = $null
    $warmupLine = $null
    $wallWindowMs = $null
    $wallScanMs = $null

    while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
        if ($proc.HasExited) {
            throw "sling.exe exited unexpectedly during startup (exit code $($proc.ExitCode))"
        }
        $lines = Read-LogLinesSafe -Path $LogPath
        if ($lines.Count -gt $prevCount) {
            for ($i = $prevCount; $i -lt $lines.Count; $i++) {
                $line = $lines[$i]
                if (-not $startupLine -and $line -match "startup_ready:\s+bootstrap_ms=(\d+)\s+shell_ms=(\d+)\s+window_ready_ms=(\d+)\s+cached_entries=(\d+)\s+hidden=(true|false)") {
                    $startupLine = $Matches
                    $wallWindowMs = [Math]::Round($sw.Elapsed.TotalMilliseconds, 1)
                }
                if (-not $scanLine -and $line -match "first_scan_done:\s+total_since_boot_ms=(\d+)\s+scan_duration_ms=(\d+)\s+entries=(\d+)") {
                    $scanLine = $Matches
                    $wallScanMs = [Math]::Round($sw.Elapsed.TotalMilliseconds, 1)
                }
                if (-not $warmupLine -and $line -match "icon_warmup_done:\s+total_since_boot_ms=(\d+)\s+duration_ms=(\d+)\s+extracted=(\d+)") {
                    $warmupLine = $Matches
                }
            }
        }
        if ($startupLine -and $scanLine -and (-not $WaitForIconWarmup -or $warmupLine)) { break }
        Start-Sleep -Milliseconds 15
    }

    if (-not $startupLine -or -not $scanLine -or ($WaitForIconWarmup -and -not $warmupLine)) {
        Stop-SlingGracefully -Proc $proc
        throw "Timed out waiting for startup milestones in '$LogPath' after ${TimeoutMs}ms."
    }

    return [pscustomobject]@{
        Process         = $proc
        BootstrapMs     = [int]$startupLine[1]
        ShellMs         = [int]$startupLine[2]
        WindowReadyMs   = [int]$startupLine[3]
        CachedEntries   = [int]$startupLine[4]
        Hidden          = ($startupLine[5] -eq "true")
        WallWindowMs    = $wallWindowMs
        FirstScanBootMs = [int]$scanLine[1]
        ScanDurationMs  = [int]$scanLine[2]
        Entries         = [int]$scanLine[3]
        WallScanMs      = $wallScanMs
        IconWarmupMs    = if ($warmupLine) { [int]$warmupLine[2] } else { $null }
        IconsExtracted  = if ($warmupLine) { [int]$warmupLine[3] } else { $null }
    }
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("sling-bench-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$ActiveProc = $null

try {
    New-Item -ItemType Directory -Force -Path $TempDir | Out-Null
    $BenchExe = Join-Path $TempDir "sling.exe"
    Copy-Item -LiteralPath $ResolvedBin -Destination $BenchExe -Force
    New-Item -ItemType File -Force -Path (Join-Path $TempDir "portable") | Out-Null
    $LogPath = Join-Path $TempDir "data\logs\sling.log"
    $BinSizeMB = [Math]::Round((Get-Item -LiteralPath $ResolvedBin).Length / 1MB, 2)

    Write-Host ""
    Write-Host "=== Sling Windows Runtime Performance Benchmark ===" -ForegroundColor Cyan
    Write-Host "Binary : $ResolvedBin ($BinSizeMB MB)"
    Write-Host "Sandbox: $TempDir (isolated Self-Portable)"
    Write-Host ""

    # Phase 1: First-run empty-DB cold start (wait for full icon cache extraction)
    Write-Host "[1/3] Measuring First-Run Cold Start (empty SQLite & icon cache)..." -ForegroundColor Yellow
    $firstRun = Invoke-ColdStartRun -ExePath $BenchExe -LogPath $LogPath -WaitForIconWarmup
    $ActiveProc = $firstRun.Process
    Start-Sleep -Milliseconds 500
    $fgFirstMem = Sample-ProcessMetrics -Proc $ActiveProc
    Stop-SlingGracefully -Proc $ActiveProc
    $ActiveProc = $null
    Start-Sleep -Milliseconds 400

    # Phase 2: N cached cold starts (realistic daily launch with populated SQLite + icon cache)
    Write-Host "[2/3] Measuring Cached Cold Starts ($Runs runs)..." -ForegroundColor Yellow
    $cachedRuns = @()
    $fgSample = $null
    for ($r = 1; $r -le $Runs; $r++) {
        $isLast = ($r -eq $Runs)
        $run = Invoke-ColdStartRun -ExePath $BenchExe -LogPath $LogPath -WaitForIconWarmup:$isLast
        $ActiveProc = $run.Process
        if ($isLast) {
            Start-Sleep -Milliseconds 500
            $fgSample = Sample-ProcessMetrics -Proc $ActiveProc
        }
        $cachedRuns += [pscustomobject]@{
            Run             = $r
            BootstrapMs     = $run.BootstrapMs
            ShellMs         = $run.ShellMs
            WindowReadyMs   = $run.WindowReadyMs
            WallWindowMs    = $run.WallWindowMs
            ScanDurationMs  = $run.ScanDurationMs
            FirstScanBootMs = $run.FirstScanBootMs
            Entries         = $run.Entries
        }
        Stop-SlingGracefully -Proc $ActiveProc
        $ActiveProc = $null
        Start-Sleep -Milliseconds 350
    }

    # Phase 3: Background tray residency (--background) -> wait for warmup -> steady-state idle -> wake latency
    Write-Host "[3/3] Measuring Background Tray Residency (${IdleSeconds}s steady-state idle) & Wake Latency..." -ForegroundColor Yellow
    $bgRun = Invoke-ColdStartRun -ExePath $BenchExe -LogPath $LogPath -Arguments "--background" -WaitForIconWarmup
    $ActiveProc = $bgRun.Process
    Start-Sleep -Milliseconds 800 # let GPUI post-warmup frame & worker threads settle completely
    $idleStart = Sample-ProcessMetrics -Proc $ActiveProc
    $idleWall = [System.Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $IdleSeconds
    $idleWall.Stop()
    $idleEnd = Sample-ProcessMetrics -Proc $ActiveProc

    $cpuDeltaMs = [Math]::Max(0.0, $idleEnd.CpuMs - $idleStart.CpuMs)
    $idleCpuPct = [Math]::Round(($cpuDeltaMs / ($idleWall.Elapsed.TotalMilliseconds * [Environment]::ProcessorCount)) * 100.0, 3)
    $memDriftMB = [Math]::Round($idleEnd.PrivateWsMB - $idleStart.PrivateWsMB, 2)
    $handleDrift = $idleEnd.Handles - $idleStart.Handles

    # Measure tray-to-window wake latency (3 toggle cycles)
    $wakeSamples = @()
    $shellHwnd = [SlingBenchWin32]::FindWindowByClassForPid($ActiveProc.Id, "SlingHiddenShellWindowClass")
    $mainHwnd = [SlingBenchWin32]::FindMainWindowForPid($ActiveProc.Id)
    if ($shellHwnd -ne [IntPtr]::Zero -and $mainHwnd -ne [IntPtr]::Zero) {
        for ($w = 1; $w -le 3; $w++) {
            $wsw = [System.Diagnostics.Stopwatch]::StartNew()
            [void][SlingBenchWin32]::PostMessageW($shellHwnd, [SlingBenchWin32]::WM_COMMAND, [IntPtr][SlingBenchWin32]::MENU_TOGGLE, [IntPtr]::Zero)
            while ($wsw.ElapsedMilliseconds -lt 2000 -and -not [SlingBenchWin32]::IsWindowVisible($mainHwnd)) {
                Start-Sleep -Milliseconds 1
            }
            if ([SlingBenchWin32]::IsWindowVisible($mainHwnd)) {
                $wakeSamples += [Math]::Round($wsw.Elapsed.TotalMilliseconds, 1)
            }
            Start-Sleep -Milliseconds 200
            # Hide back to tray
            [void][SlingBenchWin32]::PostMessageW($shellHwnd, [SlingBenchWin32]::WM_COMMAND, [IntPtr][SlingBenchWin32]::MENU_TOGGLE, [IntPtr]::Zero)
            $hsw = [System.Diagnostics.Stopwatch]::StartNew()
            while ($hsw.ElapsedMilliseconds -lt 2000 -and [SlingBenchWin32]::IsWindowVisible($mainHwnd)) {
                Start-Sleep -Milliseconds 5
            }
            Start-Sleep -Milliseconds 200
        }
    }

    Stop-SlingGracefully -Proc $ActiveProc
    $ActiveProc = $null

    # Aggregate statistics
    $winReadyArr = [double[]]($cachedRuns | ForEach-Object { $_.WindowReadyMs })
    $wallWinArr  = [double[]]($cachedRuns | ForEach-Object { $_.WallWindowMs })
    $bootArr     = [double[]]($cachedRuns | ForEach-Object { $_.BootstrapMs })
    $shellArr    = [double[]]($cachedRuns | ForEach-Object { $_.ShellMs })
    $scanArr     = [double[]]($cachedRuns | ForEach-Object { $_.ScanDurationMs })

    $summary = [ordered]@{
        timestamp_utc = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
        binary_size_mb = $BinSizeMB
        indexed_entries = $firstRun.Entries
        first_run_cold_start = [ordered]@{
            bootstrap_ms      = $firstRun.BootstrapMs
            shell_ms          = $firstRun.ShellMs
            window_ready_ms   = $firstRun.WindowReadyMs
            wall_to_ready_ms  = $firstRun.WallWindowMs
            first_scan_ms     = $firstRun.ScanDurationMs
            icon_warmup_ms    = $firstRun.IconWarmupMs
            icons_extracted   = $firstRun.IconsExtracted
            private_ws_mb     = $fgFirstMem.PrivateWsMB
        }
        cached_cold_start = [ordered]@{
            runs                  = $Runs
            bootstrap_p50_ms      = [Math]::Round((Get-Percentile $bootArr 50), 1)
            shell_p50_ms          = [Math]::Round((Get-Percentile $shellArr 50), 1)
            window_ready_p50_ms   = [Math]::Round((Get-Percentile $winReadyArr 50), 1)
            window_ready_p95_ms   = [Math]::Round((Get-Percentile $winReadyArr 95), 1)
            wall_to_ready_p50_ms  = [Math]::Round((Get-Percentile $wallWinArr 50), 1)
            wall_to_ready_p95_ms  = [Math]::Round((Get-Percentile $wallWinArr 95), 1)
            first_scan_p50_ms     = [Math]::Round((Get-Percentile $scanArr 50), 1)
        }
        foreground_active = [ordered]@{
            private_ws_mb     = $fgSample.PrivateWsMB
            working_set_mb    = $fgSample.WorkingSetMB
            peak_ws_mb        = $fgSample.PeakWsMB
            private_commit_mb = $fgSample.PrivateCommitMB
            handles           = $fgSample.Handles
            gdi_objects       = $fgSample.GdiObjects
            user_objects      = $fgSample.UserObjects
        }
        background_tray_idle = [ordered]@{
            idle_seconds      = $IdleSeconds
            private_ws_mb     = $idleEnd.PrivateWsMB
            working_set_mb    = $idleEnd.WorkingSetMB
            private_commit_mb = $idleEnd.PrivateCommitMB
            handles           = $idleEnd.Handles
            gdi_objects       = $idleEnd.GdiObjects
            user_objects      = $idleEnd.UserObjects
            idle_cpu_percent  = $idleCpuPct
            mem_drift_mb      = $memDriftMB
            handle_drift      = $handleDrift
            wake_p50_ms       = if ($wakeSamples.Count -gt 0) { [Math]::Round((Get-Percentile ([double[]]$wakeSamples) 50), 1) } else { $null }
            wake_samples_ms   = $wakeSamples
        }
    }

    Write-Host ""
    Write-Host "### Sling Runtime Benchmark Summary ($($firstRun.Entries) indexed entries)" -ForegroundColor Green
    Write-Host ""
    Write-Host "| Metric | Value |"
    Write-Host "| --- | --- |"
    Write-Host "| Release Binary Size | **$BinSizeMB MB** |"
    Write-Host "| First-Run Cold Start (empty DB) | **$($firstRun.WindowReadyMs) ms** internal ($($firstRun.WallWindowMs) ms wall; bootstrap=$($firstRun.BootstrapMs)ms, shell=$($firstRun.ShellMs)ms, first_scan=$($firstRun.ScanDurationMs)ms, icon_warmup=$($firstRun.IconWarmupMs)ms/$($firstRun.IconsExtracted) icons) |"
    Write-Host "| Cached Cold Start (P50 / P95, $Runs runs) | **$($summary.cached_cold_start.window_ready_p50_ms) ms / $($summary.cached_cold_start.window_ready_p95_ms) ms** internal ($($summary.cached_cold_start.wall_to_ready_p50_ms) ms / $($summary.cached_cold_start.wall_to_ready_p95_ms) ms wall) |"
    Write-Host "| Cached Startup Breakdown (P50) | bootstrap=$($summary.cached_cold_start.bootstrap_p50_ms)ms, shell=$($summary.cached_cold_start.shell_p50_ms)ms, bg_scan=$($summary.cached_cold_start.first_scan_p50_ms)ms |"
    Write-Host "| Active Window Memory | **$($fgSample.PrivateWsMB) MB** Private WS / $($fgSample.WorkingSetMB) MB WS / $($fgSample.PrivateCommitMB) MB Commit (Peak $($fgSample.PeakWsMB) MB) |"
    Write-Host "| Active Window OS Resources | $($fgSample.Handles) Handles / $($fgSample.GdiObjects) GDI / $($fgSample.UserObjects) USER |"
    Write-Host "| Background Tray Residency (${IdleSeconds}s idle) | **$($idleEnd.PrivateWsMB) MB** Private WS / $($idleEnd.WorkingSetMB) MB WS / $($idleEnd.PrivateCommitMB) MB Commit |"
    Write-Host "| Background Tray OS Resources | $($idleEnd.Handles) Handles (drift $handleDrift) / $($idleEnd.GdiObjects) GDI / $($idleEnd.UserObjects) USER |"
    Write-Host "| Idle CPU / Memory Drift (${IdleSeconds}s) | **$idleCpuPct % CPU** / **${memDriftMB} MB** drift |"
    if ($wakeSamples.Count -gt 0) {
        Write-Host "| Tray-to-Window Wake Latency (P50) | **$($summary.background_tray_idle.wake_p50_ms) ms** (samples: $($wakeSamples -join ', ') ms) |"
    }
    Write-Host ""

    if (-not [string]::IsNullOrWhiteSpace($JsonOut)) {
        $summary | ConvertTo-Json -Depth 6 | Set-Content -Path $JsonOut -Encoding utf8
        Write-Host "Saved JSON benchmark report to: $JsonOut" -ForegroundColor Cyan
    }
} finally {
    if ($ActiveProc) {
        Stop-SlingGracefully -Proc $ActiveProc
    }
    if (-not $KeepTemp -and (Test-Path -LiteralPath $TempDir)) {
        Start-Sleep -Milliseconds 200
        Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
