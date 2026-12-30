# TokenScope 原生总览试点

本目录是独立的 Rust + Slint 只读原型，用于验证现有「使用总览」的数据、交互与资源收益。它不修改原 Tauri 应用、根工作区或现有安装流程。

## 技术决策

- 固定 Rust 1.90.0、edition 2021，并以内层空 `[workspace]` 隔离依赖与锁文件。
- 固定 `slint` 与 `slint-build` 1.16.1。该版本声明的最低 Rust 版本为 1.88，与本仓库工具链兼容；更高版本要求更新的工具链。
- 锁文件将传递依赖 `parlance` 固定为 0.1.1，因为其 0.1.2 版本把 MSRV 提高到 Rust 1.96；升级 Slint 时必须重新核对完整传递依赖的 MSRV。
- 仅启用 `backend-winit`、`software-renderer-systemfonts` 和基础标准库特性，不引入 Qt、WebView 或多个渲染后端。
- 产物为桌面可执行文件和普通 Rust 测试库，不生成 `staticlib` 或 `cdylib`。

## 许可核对

Slint 1.16.1 的 crate 元数据提供三选一许可：

1. `GPL-3.0-only`
2. `LicenseRef-Slint-Royalty-free-2.0`
3. `LicenseRef-Slint-Software-3.0`

本试点按桌面应用场景核对免版税许可文本：分发时须在可从顶层菜单访问的 About 界面展示 `AboutSlint`，或在公开下载页展示 Slint attribution badge；不得移除许可声明，也不得把 Slint 单独公开分发。若敝司未接受 GPL 或该署名条件，不得发布该原型，需先取得法务结论或商业许可。本试点不修改 TokenScope 的 MIT 许可证，也不构成发布授权。

## 无窗口校验

```powershell
$manifest = 'apps/desktop-native/Cargo.toml'
$nativeTarget = Join-Path (Get-Location) 'apps/desktop-native/target'
cargo check --manifest-path $manifest --target-dir $nativeTarget
cargo test --locked --manifest-path $manifest --target-dir $nativeTarget
cargo build --locked --manifest-path $manifest --target-dir $nativeTarget --release
& (Join-Path $nativeTarget 'release/tokenscope-desktop-native.exe') --demo --check-data
```
