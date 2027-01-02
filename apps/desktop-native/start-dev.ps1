# TokenScope 原生总览开发版启动脚本
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$manifest = Join-Path $PSScriptRoot "Cargo.toml"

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

[string[]]$appArgs = if ($args.Count -gt 0) { [string[]]$args } else { @("--demo") }
Write-Host "[TokenScope] 正在启动原生总览开发版..." -ForegroundColor Cyan
Push-Location $PSScriptRoot
try {
    & cargo run --locked --manifest-path $manifest -- $appArgs
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
