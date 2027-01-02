# TokenScope 原生总览开发版启动脚本
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$manifest = Join-Path $PSScriptRoot "Cargo.toml"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    if (Test-Path "D:\Rust\cargo\bin\cargo.exe") {
        $env:PATH = "D:\Rust\cargo\bin;$env:PATH"
    } elseif (Test-Path "$env:USERPROFILE\.cargo\bin\cargo.exe") {
        $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "未找到 cargo，请先安装 Rust 1.90.0 工具链并加入 PATH。"
}

[string[]]$appArgs = if ($args.Count -gt 0) { [string[]]$args } else { @("--demo") }
Write-Host "[TokenScope] 正在启动原生总览开发版..." -ForegroundColor Cyan
Push-Location $PSScriptRoot
try {
    & cargo run --locked --manifest-path $manifest -- $appArgs
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
