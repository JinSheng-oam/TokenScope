<div align="center">

<img src="apps/desktop/src-tauri/icons/tokenscope-v1/128x128.png" width="88" height="88" alt="TokenScope Logo" />

# TokenScope

**本地优先、低内存的跨设备 AI Token 用量监控与成本分析桌面端**

支持 **Claude Code** · **Codex** · **Antigravity** · **DeepSeek Harness** · **Pi Agent**

[![Release](https://img.shields.io/github/v/release/JinSheng-oam/TokenScope?style=flat-square&color=5b6cf9)](https://github.com/JinSheng-oam/TokenScope/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-22c55e?style=flat-square)](LICENSE)
[![Stack](https://img.shields.io/badge/Tauri_2-Rust_%2B_Svelte_5-orange?style=flat-square)](#技术栈与架构)
[![Platform](https://img.shields.io/badge/Windows-已验证-0078d4?style=flat-square)](#下载与平台支持)
[![Experimental](https://img.shields.io/badge/macOS_%2F_Linux-实验性-f59e0b?style=flat-square)](#下载与平台支持)

[下载安装](#下载与平台支持) · [核心优势](#核心优势) · [界面预览](#界面预览) · [多设备同步](#多设备同步) · [开发与构建](#从源码构建)

</div>

---

> 以下界面截图均使用**模拟测试数据**生成，不含任何真实个人项目或会话信息。

<p align="center">
  <img src="assets/screenshots/overview-light.png" alt="TokenScope 使用总览（浅色模式）" width="100%" />
</p>

## 核心优势

| 能力 | 说明 |
| :--- | :--- |
| **多工具一站式无感采集** | 原生支持 **Claude Code、Codex、Antigravity、DeepSeek Harness、Pi Agent**。独立 Rust Agent 后台增量解析本地日志与状态，**无需配置 API 代理、不劫持请求**。 |
| **本地优先 & 隐私红线** | 所有数据持久化在本机 SQLite（WAL 模式）；**绝不读取或上传 Prompt、源代码、模型回复、Cookie 或账号明文**；同步密钥全程托管于系统原生 Keyring。 |
| **极致轻量与托盘常驻感知** | 基于 **Tauri 2 + Rust + Svelte 5** 构建。支持开机 `--background` 静默采集（不创建 WebView），关闭窗口即释放前端内存；系统托盘支持动态 Tooltip、右键只读实时摘要与无窗口“立即刷新额度”。 |
| **多维用量、缓存节省与 ROI 精算** | 按 **日期、设备、工具、模型、项目、会话** 六维透视；区分精确 / 聚合计量，计算输入/输出、缓存命中率、**缓存节省金额**与推理 Token；内置 Models.dev 公开费率与离线兜底目录，支持美元 / 人民币切换、手动定价与**订阅月费 API 等效 ROI 对比**。 |
| **预算告警、导出与隐私脱敏** | 支持本地**日 / 周 / 月预算上限（全局或按工具）**与 **OS 原生桌面通知**（配额低水位/耗尽/重置、预算 80%/100% 预警）；总览、模型、项目、会话页支持 **CSV / JSON / Markdown 一键导出**；提供全局**隐私脱敏模式**，方便截屏与分享。 |
| **可定制工作台与分组导航** | 总览卡片支持拖拽排序、调整宽度与行数；活跃热力图支持自定义日期范围、档位阈值与主题配色；侧边栏清晰区分「用量与配额监控」与「Agent 配置工具箱」（可在设置中隐藏工具箱）。 |
| **实时额度与会话追踪** | 在「额度活动」集中查看 **Codex** 与 **Antigravity** 的剩余额度、重置倒计时与活跃会话状态；「会话分析」支持时间线浏览、多维筛选与毫秒级多级缓存响应，并支持 **Token 速率口径切换**（`纯解码` / `含首字`，Antigravity 采用同模型多步中位数并过滤工具调用缓冲异常）。 |
| **低内存监控小组件（Windows）** | 提供**任务栏监控条**与**桌面悬浮小面板**，采用独立原生 Win32 + GDI+ 线程绘制（零额外 WebView2 进程）；支持布局切换、主题/强调色、缩放、不透明度、圆角、边缘吸附与全屏自动隐藏，并同步展示实时速率与分软件额度。 |
| **分享图工坊（Share Studio）** | 按指定时间范围与设备范围一键生成高清 PNG 分享卡片，支持多排版模板、主题配色、模块开关、隐私脱敏与自定义底部署名，方便导出或复制分享。 |
| **跨设备同步 & Agent 管理** | 支持通过 **WebDAV 云盘**（去中心化）或 **自建 Go Hub** 在多台电脑间汇总用量；内置技能库、统一指令文件与 MCP 配置管理，并支持指令跨设备同步。 |

---

## 界面预览

### 深色模式 & 自定义活跃热力图
支持自定义时间范围、颜色方案与档位阈值，清晰呈现长期 AI 编码活跃趋势。

<p align="center">
  <img src="assets/screenshots/overview-dark.png" alt="TokenScope 深色模式与热力图" width="100%" />
</p>

### 会话分析 · 额度活动 · 模型定价

<table>
  <tr>
    <td width="50%">
      <strong>会话分析</strong><br/>
      <sub>按时间线聚合每次对话，展示项目、工具、模型、缓存命中率与响应次数</sub>
      <img src="assets/screenshots/sessions.png" alt="会话分析" />
    </td>
    <td width="50%">
      <strong>额度活动</strong><br/>
      <sub>集中追踪 Codex 与 Antigravity 剩余额度及重置顺序</sub>
      <img src="assets/screenshots/quota.png" alt="额度活动" />
    </td>
  </tr>
  <tr>
    <td colspan="2">
      <strong>模型定价</strong><br/>
      <sub>自动同步 Models.dev 公开费率（断网时自动启用内置离线目录），支持手动定价与美元 / 人民币切换</sub>
      <img src="assets/screenshots/pricing.png" alt="模型定价" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>分享图工坊</strong><br/>
      <sub>按时间与设备范围生成高清 PNG 分享卡片，支持多排版、主题配色与模块开关</sub>
      <img src="assets/screenshots/share-studio.png" alt="分享图工坊" />
    </td>
    <td width="50%">
      <strong>监控小组件设置</strong><br/>
      <sub>配置 Windows 任务栏监控条与桌面悬浮小面板的指标、布局、外观与同步选项</sub>
      <img src="assets/screenshots/widgets-settings.png" alt="监控小组件设置" />
    </td>
  </tr>
</table>

> 注：费用为基于公开或手动费率的估算值，不等于服务商实际账单；额度重置时间仅反映配额窗口，不代表订阅续费或到期日期。

---

## 下载与平台支持

前往 [GitHub Releases](https://github.com/JinSheng-oam/TokenScope/releases) 下载对应平台的安装包（附带 `SHA256SUMS.txt` 校验文件）：

| 平台 | 安装包格式 | 支持状态 | 说明 |
| :--- | :--- | :--- | :--- |
| **Windows (x64)** | `.exe` (NSIS) | **正式支持（已真机验证）** | 使用 `x64-setup.exe` 单一安装包，内置同版本采集 Agent，支持托盘常驻与开机静默自启 |
| **macOS (Apple Silicon)** | `.dmg` (`aarch64`) | **实验性（未经真机验证）** | CI 自动构建，暂未配置 Apple 签名与公证，见下方解除隔离说明 |
| **Linux (x64)** | `.deb` / `.AppImage` | **实验性（未经真机验证）** | CI 自动构建，桌面依赖因发行版而异，见下方运行说明 |

在「系统设置 → 关于项目」可开关自动检测更新。默认在窗口打开时每天检查一次，发现新版本后提示。支持应用内更新的正式版可在这里确认下载安装。首次迁移到带更新签名公钥的版本，需要从发布页手动安装一次。未提供签名安装包的版本仍可从发布页下载。

> Windows 发布包已统一为 NSIS 单一安装器（`x64-setup.exe`）。此前通过 MSI 安装的旧版本用户，请从发布页手动下载并运行一次 NSIS 安装包（安装器会自动卸载旧 MSI 并保留数据），之后即可继续使用应用内更新。

> [!WARNING]
> **macOS / Linux 实验性说明**：macOS 与 Linux 安装包由 GitHub Actions 自动编译并通过单元测试，但**尚未经过真机安装、托盘与升级验证**，可能存在环境兼容性问题，欢迎通过 Issue 反馈。
>
> - **macOS 提示“已损坏，无法打开”或无法验证开发者**：由于未进行 Apple 签名公证，拖入「应用程序」后请在终端执行解除隔离属性命令：
>   ```bash
>   xattr -cr /Applications/TokenScope.app
>   ```
> - **Linux 运行提示**：Ubuntu 24.04+ 运行 `.AppImage` 需安装 `libfuse2`；使用 WebDAV / Hub 同步凭据加密存储时，需系统运行 Secret Service（如 `gnome-keyring`）。

---

## 多设备同步

TokenScope 提供两种跨设备用量汇总方案，均通过系统原生 Keyring 加密保存凭据：

1. **WebDAV 同步（推荐，零运维）**：配置任意标准 WebDAV 网盘即可在多设备间同步 Token 用量与统一 Agent 指令。
2. **自建 Hub 同步**：基于 Go + SQLite 的轻量同步服务端，支持一次性配对码与设备令牌轮换。部署方式请参阅 [Hub 部署说明](deploy/README.md)。

---

## 技术栈与架构

- **桌面前端**：Svelte 5 + TypeScript + Vite
- **桌面外壳**：Tauri 2（Rust）
- **采集与存储**：Rust Workspace（`tokenscope-agent`、`core-domain`、`local-store`、`sync-client`）+ SQLite WAL
- **同步服务端**：Go + SQLite（`hub/`）

---

## 从源码构建

### 环境要求

- **Node.js** 22+
- **Rust** 1.90.0（由 [`rust-toolchain.toml`](rust-toolchain.toml) 固定）
- 对应平台的 [Tauri 2 系统构建依赖](https://v2.tauri.app/start/prerequisites/)
- Windows 默认使用 **PowerShell 7 (`pwsh`)**

### 本地开发与打包

Windows 可直接运行 `start-desktop.bat`，或在仓库根目录执行：

```bash
npm --prefix apps/desktop ci
npm --prefix apps/desktop run tauri:dev
```

构建桌面安装包（自动编译并暂存同版本 Agent）：

```bash
npm --prefix apps/desktop run tauri:build
```

> 升级时请配套使用同版本桌面端与 Agent，避免旧版本程序读取新版本数据库 Schema。

### Agent 命令行

```bash
cargo run -p tokenscope-agent -- --scan-all --db ./tokenscope.db
cargo run -p tokenscope-agent -- --sync-status --db ./tokenscope.db
cargo run -p tokenscope-agent -- --help
```

### 验证门禁

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix apps/desktop run check
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

### 发布流程

将桌面端、Agent 与前端清单及锁文件中的版本号统一后合入 `main`，再推送稳定版标签（如 `v0.1.6`）：

```bash
git tag -a v0.1.6 -m "TokenScope v0.1.6"
git push origin v0.1.6
```

发布 CI 会自动核对版本号，构建 Windows（NSIS）、macOS Apple Silicon（DMG）与 Linux（DEB / AppImage）安装包并生成包含 `SHA256SUMS.txt` 的 Release 草稿。

启用应用内更新时，用 `npx tauri signer generate` 生成长期使用的更新签名密钥，私钥保存在仓库之外。在 GitHub Actions 中设置变量 `TOKENSCOPE_UPDATER_PUBLIC_KEY` 为 `.pub` 文件内容，并设置 Secret `TAURI_SIGNING_PRIVATE_KEY` 为私钥文件内容。为私钥设置密码时，同步配置 Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。保留同一密钥对和安全备份，已安装客户端会用内置公钥验证后续更新。签名发布会额外生成 `latest.json` 和签名文件。[Tauri 签名文档](https://v2.tauri.app/plugin/updater/#signing-updates)

---

## 许可证

本项目基于 [MIT License](LICENSE) 开源。
