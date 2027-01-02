# TokenScope 原生桌面端（Rust + Slint）

本目录是独立的 Rust + Slint 原生桌面端实现（`feat/slint-overview` 分支），与原 Tauri + Svelte 桌面端隔离（内层空 `[workspace]` 独立依赖与锁文件），已还原全部 12 个导航页面与核心本机功能，复用 `tokenscope-core-domain`、`tokenscope-local-store`、`tokenscope-local-ipc`、`tokenscope-config` 与 `tokenscope-sync-client`。

## 技术决策

- 固定 Rust 1.90.0、edition 2021，并以内层空 `[workspace]` 隔离依赖与锁文件。
- 固定 `slint` 与 `slint-build` 1.16.1。该版本声明的最低 Rust 版本为 1.88，与本仓库工具链兼容；更高版本要求更新的工具链。
- 锁文件将传递依赖 `parlance` 固定为 0.1.1，因为其 0.1.2 版本把 MSRV 提高到 Rust 1.96；升级 Slint 时必须重新核对完整传递依赖的 MSRV。
- 启用 `backend-winit`、`software-renderer-systemfonts`、`compat-1-2` 和 `unstable-winit-030`，不引入 Qt、WebView 或多个渲染后端。`unstable-winit-030` 只用于接收窗口失焦事件并取消布局编辑；锁文件只让 `slint` 直接列出原本已存在的 `i-slint-backend-winit`，未增加新的包版本。升级 Slint 时必须复核该不稳定特性。
- 产物为桌面可执行文件和普通 Rust 测试库，不生成 `staticlib` 或 `cdylib`。

## 许可核对

Slint 1.16.1 的 crate 元数据提供三选一许可：

1. `GPL-3.0-only`
2. `LicenseRef-Slint-Royalty-free-2.0`
3. `LicenseRef-Slint-Software-3.0`

本试点按桌面应用场景核对免版税许可文本：分发时须在可从顶层菜单访问的 About 界面展示 `AboutSlint`，或在公开下载页展示 Slint attribution badge；不得移除许可声明，也不得把 Slint 单独公开分发。若敝司未接受 GPL 或该署名条件，不得发布该原型，需先取得法务结论或商业许可。本试点不修改 TokenScope 的 MIT 许可证，也不构成发布授权。

## 实现范围（全部 12 个页面）

- **使用总览**：16 张卡片（5 默认 + 11 可选）、24 列分数宽度布局编辑（拖动调序/调宽/吸附/跨行/行数/间距/保存/取消/Esc 与失焦回滚）、曲线图与热力图、共享悬浮提示框、键盘交互。
- **额度与活动**：Codex 与 Antigravity 额度快照、重置顺序倒计时、本机在线刷新额度。
- **会话分析**：筛选/搜索/排序/分页、详情抽屉、历史会话查看/编辑/删除与 `.bak` 备份、本机实时活动与输出速率、删除会话用量。
- **模型 / 工具 / 项目排行**：聚合排行、筛选、钻取分析、同名项目归并口径对齐。
- **设备网络与跨端同步**：设备拓扑、本机设备重命名、WebDAV 云盘同步（连接测试/保存/立即同步/远端设备/重置游标/服务器迁移/断开）、自建 Hub 配对同步（一次性配对码/设备列表/凭证轮换/断开本地连接）。所有密码、Bearer Token 与 AI Key 均仅存于 OS 原生凭据库（Keyring）。
- **指令文件**：统一主稿分发（主稿编辑、差异预览、应用/一键应用/恢复备份、WebDAV 同步与冲突处理）与各工具本地指令（5 工具页签、新建/编辑/重命名/删除/`@` 入口引用、未保存切换保护）。
- **技能库**：卡片/列表切换、筛选、5 工具独立启停与软链接/副本同步方式切换、详情抽屉（`SKILL.md` 等宽编辑器、附属资源预览、AI 中文摘要生成与缓存展示）、批量 AI 分析面板（范围/并发/进度/停止/失败详情）、新建/本地导入/远端安装/检查更新与单技能更新、回收站（预览移除/恢复/彻底清理）、场景预设（保存/应用/删除）、清单导出与差异预览。
- **MCP 配置**：统一库卡片与工具启停/全开/全关、新增/编辑/删除（stdio/http/sse）、批量 JSON 导入、原始配置文件等宽编辑与复制。
- **模型定价与财务**：模型费率目录、手动报价覆写、USD/CNY 汇率、预算规则与 Windows 桌面通知、订阅月费 ROI。
- **系统设置与桌面能力**：主题/字体/字号/导航栏布局（左侧边栏 / 顶部横向胶囊）/组件风格/隐私脱敏、刷新速率、开机自启动与低内存模式、数据源切换（`--demo` / `--live` / `--db`）、后台采集器启停管理、网络代理与项目版本更新检查、AI 助手配置（OpenAI 兼容 API 与本地 Codex CLI 双模式、地址校验/拉取模型/Keyring 密钥）、Win32 任务栏监控条与桌面悬浮窗小组件（原生 GDI+、`WidgetHost` 去 Tauri 化，支持多指标/材质/主题/强调色/置顶/穿透/锁定/吸附与自动同步币种）、诊断与复制、高清分享图导出、关于与 `AboutSlint` 许可展示。
- **离线样例隔离**：`--demo` 模式下工具箱操作在独立临时目录的子进程（`--example-tools`）中运行，不读写本机真实配置或凭据。

当前仍待人工验收的项：真实桌面窗口下的交互与视觉检查（实机 WebDAV/Hub 联调、任务栏监控条与桌面悬浮窗实机显示/拖拽/材质、多 DPI 缩放、真实内存与 CPU 对照）。另注：Slint 1.16.1 传递依赖 `parley` / `icu_segmenter_data` 在启动时会在 stderr 输出 `ICU4X data error: No segmentation model for complex script: Chinese/Japanese`，不影响窗口启动与渲染。

## 真实只读数据覆盖

真实模式只在用户显式传入 `--db <路径>` 时以只读方式打开现有数据库，不创建、迁移、修复或写入数据库，也不启动采集器、同步、额度探测或网络请求。

核心只读数据已接入 **14/16** 张卡片：**12 张完整，2 张部分**；预算与订阅 2 张未接入。

| 卡片 | 当前只读来源 | 状态与缺口 |
| --- | --- | --- |
| 核心用量指标 | 总览快照的本机与远端聚合 | 完整 |
| Token 使用趋势 | 范围快照与独立 all 热力图快照 | 完整 |
| 模型用量分布 | `by_model` 与远端模型聚合 | 完整 |
| 最近会话动态 | 本机会话用量快照 | 部分：活动状态与输出速率未接入；远端会话列表未接入；无活动数据时显示“无活动数据”和“—”，不推断正在运行 |
| 采集源状态 | `source_health` | 完整（本机）；远端采集状态明确显示未接入 |
| 数据精度与时间校验 | 用量精度、响应数、时间有效性字段 | 完整 |
| 工具用量分布 | `by_tool` 与远端工具聚合 | 完整 |
| 项目用量分布 | `by_project` 与远端项目聚合 | 完整 |
| 额度与限额监控 | 持久化 `codex_quota`、`antigravity_quota` 快照 | 完整；只展示已有观察，不触发在线探测，远端范围不展示本机额度 |
| 费用估算分析 | 范围费用、覆盖率、模型费用 | 部分：核心费用与计价覆盖完整；预算焦点和订阅对比依赖未接入的附加数据 |
| Token 构成与效率 | Token 分项与响应统计 | 完整 |
| 多设备与同步 | 本机身份、远端设备用量、outbox 同步状态 | 完整 |
| 日均与峰值统计 | 按设备范围解析的每日用量 | 完整 |
| 额度重置倒计时 | 快照内额度重置时间 | 完整；仅本机持久化观察，过期状态可见 |
| 预算监控 | 无共享只读接口 | 未接入：现有预算配置与计算属于 Tauri 应用模块和独立配置 JSON，本试点不直接耦合其目录结构 |
| 订阅月费 ROI | 无共享只读接口 | 未接入：现有订阅计划属于 Tauri 应用配置，本试点不扫描或复制其非共享存储 |

后续若需补齐预算、订阅和会话活动数据，应先提取不依赖 Tauri、只读且有明确字段契约的共享接口；在完成该设计前保持明确空态，不使用演示值填充真实模式。

## 自动验证

在工作区根目录使用 PowerShell 7 执行：

```powershell
$manifest = 'apps/desktop-native/Cargo.toml'
$nativeTarget = Join-Path (Get-Location) 'apps/desktop-native/target'

cargo fmt --manifest-path $manifest --all -- --check
if ($LASTEXITCODE -ne 0) { throw 'fmt 检查失败' }

cargo clippy --locked --manifest-path $manifest --target-dir $nativeTarget --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { throw 'clippy 检查失败' }

cargo test --locked --manifest-path $manifest --target-dir $nativeTarget
if ($LASTEXITCODE -ne 0) { throw '测试失败' }

cargo build --locked --manifest-path $manifest --target-dir $nativeTarget --release
if ($LASTEXITCODE -ne 0) { throw 'Release 构建失败' }

$nativeExe = Join-Path $nativeTarget 'release/tokenscope-desktop-native.exe'
& $nativeExe --demo --check-data
if ($LASTEXITCODE -ne 0) { throw '无窗口样例校验失败' }

git diff --check
if ($LASTEXITCODE -ne 0) { throw '差异检查失败' }
```

2026-12-31 在 Windows、PowerShell 7、Rust 1.90.0 下完成的验证：

- `cargo fmt --check`：退出码 0。
- `cargo clippy -D warnings`：退出码 0，无告警。
- `cargo test`：退出码 0，5 个测试套件共 90 项通过。
- `cargo build --release`：退出码 0；加入窗口事件特性后的首次 Release 编译耗时 173.226 秒。
- `--demo --check-data`：退出码 0，输出 `mode=demo elapsed_ms=1 rows=324 checksum=ok`。
- `git diff --check`：退出码 0。

测试覆盖合成数据统计口径、临时 SQLite 只读访问、无效路径与不支持 schema、请求去重和迟到响应、曲线与热力图坐标、偏好迁移/损坏恢复/原子替换、布局拖动与调宽、隐藏卡调序、取消回滚及 16 张卡片能力映射。自动化测试不读取用户真实数据库。

## 启动与人工验收

以下命令会创建桌面窗口，须由用户自行执行；本仓库的自动验证没有启动 GUI。

```powershell
$nativeExe = '.\apps\desktop-native\target\release\tokenscope-desktop-native.exe'
& $nativeExe --demo
```

开发版可直接双击 `apps/desktop-native/start-dev.bat`，或在 PowerShell 中运行：

```powershell
.\apps\desktop-native\start-dev.bat
```

该脚本使用 Debug 构建并默认传入 `--demo`，也可以追加 `--db <绝对路径>` 或 `--demo --check-data` 等参数。根目录的 `start-desktop.bat` 启动的是原 Tauri 桌面端，不是本 Slint 原型。

真实数据模式必须由用户确认现有数据库的绝对路径：

```powershell
$dbPath = 'D:\path\to\tokenscope.db'
if (-not (Test-Path -LiteralPath $dbPath -PathType Leaf)) { throw '数据库路径不存在' }
& $nativeExe --db $dbPath
```

人工验收时建议逐项确认：

1. 在 1280×720、1366×768、1920×1080、2560×1440 和 100%/125%/150% 缩放下，页面可滚到底、按钮和弹层不被裁切。
2. 检查浅色/深色、增大字号、长中文名称、数字对齐以及编辑条在窄卡与宽卡之间的布局。
3. 依次切换今天、7 天、自定义、全部和设备范围，确认只有最后一次选择生效。
4. 悬停两张图表的四角，使用方向键与 Home/End，检查提示框翻转、边界和字段一致性。
5. 进入布局编辑，检查拖动、跨行落点、滚动拖动、调宽、隐藏、添加、行数预留、取消/Esc/失焦回滚、保存后重启恢复，并确认原 Tauri 布局未改变。
6. 退出原型，确认只关闭该进程，不停止或修改现有 Agent、同步服务和数据库。

## 性能实测与边界

以下为 2026-12-30 基线测量（Windows NT 10.0.26300.0、PowerShell 7.6.11、Rust/Cargo 1.90.0），使用锁文件且未清理构建缓存。以下构建耗时均由 `Measure-Command` 包裹实际构建命令并另行核对退出码：

| 场景 | Debug | Release |
| --- | ---: | ---: |
| 无改动增量构建 | 0.648 秒 | 0.658 秒 |
| 修改 `app.slint` 一处文案 | 23.520 秒 | 81.135 秒 |
| 修改 `support_card.slint` 一处布局间距 | 23.711 秒 | 77.980 秒 |
| 修改 Rust 轮询间隔 | 12.135 秒 | 77.205 秒 |
| 从 UI 临时改动恢复到原版 | 20.500 秒 | 80.042 秒 |
| 最终恢复态 Release 复建 | — | 76.802 秒 |

无改动构建退出码均为 0；2026-12-31 完成总览还原后的 Debug、Release 构建、测试与 `--demo --check-data` 退出码均为 0，数据校验输出为 `mode=demo elapsed_ms=1 rows=324 checksum=ok`。首次 Release 编译耗时为 173.226 秒，记录在自动验证阶段，未通过清理缓存重测。界面小改的 Debug 构建约需 20–24 秒、Release 约需 77–81 秒，未达到计划书中 `<3 秒` 的参考目标。

最终验证与恢复构建后的磁盘占用如下：

| 项目 | 占用 |
| --- | ---: |
| `apps/desktop-native` 源码（排除 `target`，26 个文件） | 0.74 MiB |
| 整个 worktree 源码（排除 `.git` 和原生 `target`） | 13.75 MiB |
| `apps/desktop-native/target/debug` | 10,932.75 MiB |
| `apps/desktop-native/target/release` | 1,816.51 MiB |
| `apps/desktop-native/target` 合计 | 12,749.29 MiB |
| `tokenscope-desktop-native.exe` | 21.38 MiB（22,416,384 字节） |

测试缓存已混在 `target/debug` 中，未单独清理或拆分统计；项目外新增下载/编译缓存未另行测量。`target` 合计明显超过计划书中单套常用开发构建 `<5 GiB` 的参考目标，且本试点没有删除任何缓存。

本自动验证环境未启动窗口，因此以下运行指标仍为“未测”，不能据此宣称性能或交互达标：

- 窗口私有提交内存、工作集、GPU 内存和进程树占用；
- 空闲 CPU、首帧时间、可交互时间、暖启动；
- 正式 Tauri 构建与 Slint 原型的同机、同数据、同主题/尺寸对照，以及原版 Vite 热更新对照；
- 真实拖动、滚动命中、失焦回滚、视觉裁切和仪表布局。

当前证据支持继续保留独立试点分支，但不足以支持合并、发布或直接替换 Tauri。应先由用户完成人工验收，再结合运行内存和交互结果判断是否值得针对构建耗时、依赖和渲染/数据路径继续优化；在此之前原 Tauri 版保持默认入口。
