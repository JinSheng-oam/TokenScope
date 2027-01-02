# TokenScope 原生桌面端（连接本机数据库）启动脚本
param(
    [switch]$ReadOnly,
    [switch]$CheckData,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ExtraArgs
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$manifest = Join-Path $PSScriptRoot "Cargo.toml"
$localDb = Join-Path $env:LOCALAPPDATA "dev.tokenscope.desktop\tokenscope.db"

if (-not (Test-Path -LiteralPath $localDb -PathType Leaf)) {
    throw "未找到本机数据库：$localDb`n请先确认原版 TokenScope 已生成数据库，或双击 start-dev.bat 使用离线样例。"
}

$mainProc = Get-Process -Name "tokenscope-desktop" -ErrorAction SilentlyContinue
if ($mainProc) {
    Write-Warning "检测到原版 TokenScope (tokenscope-desktop.exe) 正在运行。原生版与原版共用 Win32 小组件类名与本机数据目录，建议先关闭原版以避免冲突。"
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $candidates = @()
    if ($env:CARGO_HOME) { $candidates += (Join-Path $env:CARGO_HOME "bin\cargo.exe") }
    $candidates += "D:\DevTools\Rust\cargo\bin\cargo.exe"
    $candidates += "D:\Rust\cargo\bin\cargo.exe"
    $candidates += (Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe")
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            $env:PATH = "$(Split-Path -Parent $candidate);$env:PATH"
            break
        }
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "未找到 cargo，请先安装 Rust 1.90.0 工具链并加入 PATH。"
}

$appArgs = if ($ReadOnly) { @("--db", $localDb) } else { @("--live") }
if ($CheckData) { $appArgs += "--check-data" }
if ($ExtraArgs) { $appArgs += $ExtraArgs }

$modeLabel = if ($ReadOnly) { "只读 --db" } else { "实时 --live" }
Write-Host "[TokenScope] 正在以 $modeLabel 模式启动原生桌面端（$localDb）..." -ForegroundColor Cyan

Push-Location $PSScriptRoot
try {
    & cargo run --locked --manifest-path $manifest -- $appArgs
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
