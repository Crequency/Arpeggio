#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Arpeggio 开发启动器 —— 用 "vite build --watch" 替代 Vite dev server

.DESCRIPTION
    背景（2026-10-19 实测排查结论）：
      在 `wails dev` 环境下被 WebView2 加载过的 Vite **dev server** 会进入
      「无外部输入、无 I/O、句柄线程不变」的纯 CPU 自旋：
        内存 14~27 GB/小时，CPU 稳定 ~2 核（纯 Vite 空跑 0.01 GB/小时、0 核）。
      已逐一排除：文件监视事件、HTTP 请求、模块数量、Tailwind/CSS、
      HMR WebSocket、wails reload、句柄/线程泄漏、I/O、stdin EOF。
      即使 Vite 由本脚本独立启动（非 wails 子进程），只要被 WebView2 加载仍会自旋。

    因此本脚本改用「无 dev server」的方案：
      1) `vite build --watch` 持续增量构建到 frontend/dist
         （实测空闲 0.02 GB/小时、CPU 0 核；首次构建约 10 秒，增量 1~2 秒）
      2) `wails dev -assetdir ./frontend/dist` 让 wails 用它自己的 devserver 提供
         这份 dist，并在 dist 变化时自动刷新页面
      结果：窗口内可开发、前端改动 1~2 秒生效、内存稳定在 ~550 MB。

.PARAMETER MemoryLimitMB
    Vite 构建进程内存告警阈值（MB），默认 1200。超过即在终端告警。传 0 关闭。

.PARAMETER BuildTimeoutSec
    等待首次构建完成的最长秒数，默认 90。

.EXAMPLE
    pwsh -File scripts/dev.ps1
#>
[CmdletBinding()]
param(
    [int]$MemoryLimitMB = 1200,
    [int]$BuildTimeoutSec = 90
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$frontendDir = Join-Path $repoRoot 'frontend'
$distDir = Join-Path $frontendDir 'dist'
$logDir = Join-Path $repoRoot '.dev'
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$bwLog = Join-Path $logDir 'buildwatch.log'
$bwErr = Join-Path $logDir 'buildwatch.err.log'

# 项目要求 Go 1.25 线（Wails CLI v2.12.0 在 Go 1.27 下无法生成 bindings）
$env:GOTOOLCHAIN = 'go1.25.0'
# 让 vite.config.ts 在 watch 构建时保留旧产物（禁用 emptyOutDir）：
# 否则每次重建的瞬间 dist/index.html 缺失，窗口会闪 "index.html not found"
$env:ARPEGGIO_WATCH = '1'
# 显式声明"这是开发实例"：数据目录切到 %APPDATA%\Arpeggio-dev、单实例锁换成
# arpeggio-dev.lock、不写开机自启、主热键与生产实例冲突时自动加 Shift。
# （即使不设，wails dev 的产物名 Arpeggio-dev.exe 也会被 config.IsDev 识别，
#   这里显式设置是为了在改产物名的场景下也不会退化成"和生产实例抢同一份数据"。）
$env:ARPEGGIO_DEV = '1'

function Get-WailsExe {
    $cmd = Get-Command wails -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $gopath = (go env GOPATH 2>$null)
    if ($gopath) {
        $candidate = Join-Path $gopath 'bin\wails.exe'
        if (Test-Path $candidate) { return $candidate }
    }
    throw '找不到 wails CLI。请先执行: go install github.com/wailsapp/wails/v2/cmd/wails@v2.12.0'
}

function Stop-ViteBuildWatchers {
    foreach ($c in (Get-CimInstance Win32_Process -Filter "Name='node.exe'" -ErrorAction SilentlyContinue)) {
        if ($c.CommandLine -like '*vite*' -and $c.CommandLine -like '*build*' -and $c.CommandLine -like '*watch*') {
            Stop-Process -Id $c.ProcessId -Force -ErrorAction SilentlyContinue
        }
    }
}

function Stop-StaleDevInstances {
    # 上一次 Ctrl+C / 崩溃可能留下两个东西：
    #   - build/bin/Arpeggio-dev.exe：占着 arpeggio-dev.lock 和 devserver 端口 34115
    #   - 残留的 wails dev 进程
    # 新实例启动时 bind 34115 会失败，日志里是
    #   "listen tcp 127.0.0.1:34115: bind: Only one usage of each socket address"
    # 表现是窗口一片空白（看起来像前端崩了，其实是端口被占）。
    # 只清理开发实例，绝不动正在运行的安装版 Arpeggio.exe。
    foreach ($p in (Get-Process -Name 'Arpeggio-dev' -ErrorAction SilentlyContinue)) {
        Write-Host "[dev] 清理残留的开发实例 (PID $($p.Id))" -ForegroundColor DarkYellow
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    }
    foreach ($c in (Get-CimInstance Win32_Process -Filter "Name='wails.exe'" -ErrorAction SilentlyContinue)) {
        if ($c.CommandLine -and $c.CommandLine -match '\bdev\b') {
            Write-Host "[dev] 清理残留的 wails dev (PID $($c.ProcessId))" -ForegroundColor DarkYellow
            Stop-Process -Id $c.ProcessId -Force -ErrorAction SilentlyContinue
        }
    }
}

# ---------- 1) 清理上次残留的构建监视进程与开发实例 ----------
Stop-ViteBuildWatchers
Stop-StaleDevInstances
Start-Sleep -Milliseconds 800

# ---------- 2) 启动 vite build --watch ----------
Remove-Item $bwLog, $bwErr -Force -ErrorAction SilentlyContinue
Write-Host "[dev] 启动 vite build --watch（无 dev server）..." -ForegroundColor Cyan
$bwProc = Start-Process -FilePath 'npm.cmd' -ArgumentList 'exec', '--', 'vite', 'build', '--watch' `
    -WorkingDirectory $frontendDir `
    -RedirectStandardOutput $bwLog -RedirectStandardError $bwErr `
    -WindowStyle Hidden -PassThru

# ---------- 3) 等首次构建完成 ----------
Write-Host "[dev] 等待首次构建（最多 $BuildTimeoutSec 秒）..." -ForegroundColor Cyan
$deadline = (Get-Date).AddSeconds($BuildTimeoutSec)
$built = $false
while ((Get-Date) -lt $deadline) {
    if (Test-Path $bwLog) {
        $content = Get-Content $bwLog -Raw -ErrorAction SilentlyContinue
        if ($content -match 'built in') { $built = $true; break }
    }
    Start-Sleep -Milliseconds 700
}
if (-not $built) {
    Write-Host "[dev][ERROR] 首次构建未完成，请检查 $bwErr" -ForegroundColor Red
    Stop-Process -Id $bwProc.Id -Force -ErrorAction SilentlyContinue
    Stop-ViteBuildWatchers
    exit 1
}
if (-not (Test-Path (Join-Path $distDir 'index.html'))) {
    Write-Host "[dev][ERROR] dist/index.html 不存在" -ForegroundColor Red
    exit 1
}
Write-Host "[dev] 首次构建完成 → $distDir" -ForegroundColor Green

# ---------- 4) 内存看门狗 ----------
$watchdog = $null
if ($MemoryLimitMB -gt 0) {
    $watchdog = Start-Job -ArgumentList $MemoryLimitMB -ScriptBlock {
        param($limit)
        $warned = $false
        while ($true) {
            Start-Sleep -Seconds 20
            foreach ($c in (Get-CimInstance Win32_Process -Filter "Name='node.exe'" -ErrorAction SilentlyContinue)) {
                if ($c.CommandLine -like '*vite*' -and $c.CommandLine -like '*build*') {
                    $p = Get-Process -Id $c.ProcessId -ErrorAction SilentlyContinue
                    if ($p) {
                        $mb = [math]::Round($p.WorkingSet64 / 1MB)
                        if ($mb -gt $limit -and -not $warned) {
                            Write-Output "[dev][WARN] vite build --watch RSS=${mb}MB 超过阈值 ${limit}MB"
                            $warned = $true
                        }
                    }
                }
            }
        }
    }
}

# ---------- 5) 启动 wails dev（assetdir 指向 dist）----------
$wailsExe = Get-WailsExe
Write-Host "[dev] wails: $wailsExe" -ForegroundColor Cyan
Write-Host "[dev] 开发实例隔离：数据目录 %APPDATA%\Arpeggio-dev（生产实例的 Arpeggio 目录只读继承配置）" -ForegroundColor DarkGray
Write-Host "[dev]   主热键若与生产实例相同会自动加 Shift（首次启动改写并持久化）" -ForegroundColor DarkGray
Write-Host "[dev] 启动 wails dev -assetdir ./frontend/dist" -ForegroundColor Cyan
Write-Host "[dev]   前端改动 → dist 重建（1~2s）→ wails 自动刷新窗口" -ForegroundColor DarkGray
Write-Host "[dev]   Go 改动   → 自动重编译并重启应用" -ForegroundColor DarkGray
Write-Host "[dev]   窗口白屏   → 多半是 devserver 端口 34115 被残留进程占用，Ctrl+C 重跑即可" -ForegroundColor DarkGray
Write-Host "[dev]   退出：Ctrl+C" -ForegroundColor DarkGray
Write-Host ""

$exitCode = 0
try {
    Push-Location $repoRoot
    & $wailsExe dev -assetdir './frontend/dist'
    $exitCode = $LASTEXITCODE
}
finally {
    Pop-Location
    if ($watchdog) {
        Stop-Job $watchdog -ErrorAction SilentlyContinue
        Receive-Job $watchdog -ErrorAction SilentlyContinue | Write-Host
        Remove-Job $watchdog -Force -ErrorAction SilentlyContinue
    }
    Write-Host "[dev] 清理 vite build --watch ..." -ForegroundColor DarkGray
    Stop-Process -Id $bwProc.Id -Force -ErrorAction SilentlyContinue
    Stop-ViteBuildWatchers
}
exit $exitCode
