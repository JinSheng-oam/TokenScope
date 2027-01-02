[CmdletBinding()]
param(
    [switch]$SkipSidecars,
    [switch]$BuildZip = $true,
    [switch]$SkipSmokeTest
)

# Usage: pwsh -File scripts/build-native-installer.ps1
# Stages TokenScope Native (Rust + Slint) alongside tokenscope-agent and tokenscope-cli
# into apps/desktop-native/dist/ without modifying apps/desktop/ or Tauri release artifacts.

$ErrorActionPreference = 'Stop'

if ($PSVersionTable.PSVersion.Major -lt 7) {
    throw '请使用 PowerShell 7 运行此脚本: pwsh -File scripts/build-native-installer.ps1'
}
if (-not $IsWindows) {
    throw '此脚本用于 Windows 原生版打包，请在 Windows 上运行。'
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$nativeRoot = Join-Path $repoRoot 'apps\desktop-native'
$nativeManifest = Join-Path $nativeRoot 'Cargo.toml'
$rootManifest = Join-Path $repoRoot 'Cargo.toml'

if (-not (Test-Path -LiteralPath $nativeManifest -PathType Leaf)) {
    throw "未找到原生版 Cargo.toml: $nativeManifest"
}

foreach ($tool in @('cargo.exe', 'rustc.exe')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "未找到构建工具 '$tool'，请先安装 Rust 工具链后重试。"
    }
}

$nativeVersion = ((Get-Content -LiteralPath $nativeManifest -Raw -Encoding UTF8) |
    Select-String -Pattern '(?ms)^\[package\].*?^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$workspaceVersion = ((Get-Content -LiteralPath $rootManifest -Raw -Encoding UTF8) |
    Select-String -Pattern '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

$distRoot = Join-Path $nativeRoot 'dist'
$stageName = "TokenScope-Native-v$nativeVersion-windows-x64"
$stageDir = Join-Path $distRoot $stageName
if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

if (-not $SkipSidecars) {
    Write-Host '构建配套 tokenscope-agent 与 tokenscope-cli (release)...'
    cargo build --manifest-path $rootManifest --locked --release --bin tokenscope-agent --bin tokenscope-cli
    if ($LASTEXITCODE -ne 0) {
        throw "构建 sidecar 失败，退出码 $LASTEXITCODE"
    }
}

Write-Host '构建原生桌面端 tokenscope-desktop-native (release)...'
cargo build --manifest-path $nativeManifest --locked --release --bin tokenscope-desktop-native
if ($LASTEXITCODE -ne 0) {
    throw "构建 tokenscope-desktop-native 失败，退出码 $LASTEXITCODE"
}

$nativeExe = Join-Path $nativeRoot 'target\release\tokenscope-desktop-native.exe'
$agentExe = Join-Path $repoRoot 'target\release\tokenscope-agent.exe'
$cliExe = Join-Path $repoRoot 'target\release\tokenscope-cli.exe'

foreach ($bin in @($nativeExe, $agentExe, $cliExe)) {
    if (-not (Test-Path -LiteralPath $bin -PathType Leaf)) {
        throw "缺少发布产物: $bin"
    }
}

if (-not $SkipSmokeTest) {
    Write-Host '执行无窗口样例自检 (--demo --check-data)...'
    & $nativeExe --demo --check-data
    if ($LASTEXITCODE -ne 0) {
        throw "自检失败，退出码 $LASTEXITCODE"
    }
}

Copy-Item -LiteralPath $nativeExe -Destination (Join-Path $stageDir 'tokenscope-desktop-native.exe') -Force
$resourcesDir = Join-Path $stageDir 'resources'
New-Item -ItemType Directory -Path $resourcesDir -Force | Out-Null
Copy-Item -LiteralPath $agentExe -Destination (Join-Path $resourcesDir 'tokenscope-agent.exe') -Force
Copy-Item -LiteralPath $cliExe -Destination (Join-Path $resourcesDir 'tokenscope-cli.exe') -Force

$nativeReadme = Join-Path $nativeRoot 'README.md'
if (Test-Path -LiteralPath $nativeReadme -PathType Leaf) {
    Copy-Item -LiteralPath $nativeReadme -Destination (Join-Path $stageDir 'README.md') -Force
}
$licenseFile = Join-Path $repoRoot 'LICENSE'
if (Test-Path -LiteralPath $licenseFile -PathType Leaf) {
    Copy-Item -LiteralPath $licenseFile -Destination (Join-Path $stageDir 'LICENSE') -Force
}

$metadata = [ordered]@{
    name = 'TokenScope Native'
    version = $nativeVersion
    workspaceVersion = $workspaceVersion
    platform = 'windows-x86_64'
    builtAt = (Get-Date).ToUniversalTime().ToString('o')
    files = @()
}

$checksumLines = [System.Collections.Generic.List[string]]::new()
$stagedFiles = Get-ChildItem -LiteralPath $stageDir -File -Recurse | Sort-Object FullName
foreach ($file in $stagedFiles) {
    $rel = [System.IO.Path]::GetRelativePath($stageDir, $file.FullName).Replace('\', '/')
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $checksumLines.Add("$hash  $rel")
    $metadata.files += [ordered]@{
        path = $rel
        size = $file.Length
        sha256 = $hash
    }
}

$utf8NoBom = [System.Text.UTF8Encoding]::new($false)
[System.IO.File]::WriteAllText((Join-Path $stageDir 'SHA256SUMS.txt'), (($checksumLines -join "`n") + "`n"), $utf8NoBom)
[System.IO.File]::WriteAllText((Join-Path $stageDir 'manifest.json'), (($metadata | ConvertTo-Json -Depth 5) + "`n"), $utf8NoBom)

Write-Host "已生成便携目录: $stageDir"

if ($BuildZip) {
    $zipPath = Join-Path $distRoot "$stageName.zip"
    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    Compress-Archive -Path (Join-Path $stageDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
    $zipInfo = Get-Item -LiteralPath $zipPath
    $zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "已生成压缩包: $($zipInfo.FullName)"
    Write-Host "  Size: $($zipInfo.Length) bytes"
    Write-Host "  SHA256: $zipHash"
}
