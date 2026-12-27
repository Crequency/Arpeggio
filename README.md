<p align="center">
  <img src="./assets/brand/banner-zh.png" width="100%" alt="Arpeggio 横幅海报：深蓝紫色的玻璃剪贴板卡片上方悬浮着青蓝紫渐变的三连音符，左侧是 Arpeggio 字标和“复制过的，都在这里。”">
</p>

<h1 align="center">Arpeggio</h1>

<p align="center">轻量的 Windows 剪贴板历史管理工具，使用 Rust + Slint 原生构建。</p>

<!-- languages:start · node scripts/gen-readme-assets.mjs -->
<p align="center">
  <a href="#arpeggio"><picture><source media="(prefers-color-scheme: dark)" srcset="./assets/readme/languages/zh-active-dark.svg"><img src="./assets/readme/languages/zh-active-light.svg" alt="简体中文" height="32"></picture></a>
  <a href="./README.en.md"><picture><source media="(prefers-color-scheme: dark)" srcset="./assets/readme/languages/en-inactive-dark.svg"><img src="./assets/readme/languages/en-inactive-light.svg" alt="English" height="32"></picture></a>
</p>
<!-- languages:end -->

<!-- badges:start · node scripts/gen-readme-assets.mjs -->
<p align="center">
  <a href="https://github.com/Crequency/Arpeggio/releases/latest"><img src="./assets/readme/badges/version.svg" alt="Version v0.4.1" height="22"></a>
  <img src="./assets/readme/badges/rust.svg" alt="Rust stable" height="22">
  <img src="./assets/readme/badges/slint.svg" alt="Slint 1.19.1" height="22">
  <img src="./assets/readme/badges/windows.svg" alt="Windows 10/11 x64" height="22">
  <img src="./assets/readme/badges/license.svg" alt="License Apache-2.0" height="22">
</p>
<!-- badges:end -->

<p align="center">复制即记，随手找回：文本、图片、链接、代码和文件，都收在本机的一份加密历史里。</p>

<p align="center">
  <a href="https://github.com/Crequency/Arpeggio/releases/latest"><b>下载最新版</b></a> ·
  <a href="#核心功能">核心功能</a> ·
  <a href="#构建与运行">构建</a> ·
  <a href="./docs/INSTALLER.md">安装说明</a> ·
  <a href="./DEV.md">开发文档</a>
</p>

## 为什么选 Arpeggio

- **原生，不臃肿。** 用 Rust + Slint 编写的 Windows 桌面应用，不依赖 Electron / WebView 运行时。
- **复制之后，真的找得回来。** 一个全局热键唤出面板，搜索、筛选、分组和 Emoji 都在一起。
- **默认留在本机。** 历史写入本地 SQLite，内容以 AES-256-GCM 加密，密钥交给 Windows Credential Manager；没有账号，也没有云端同步。

## 核心功能

### 📋 Capture · 复制即记

- 自动监听剪贴板，保存文本、图片、链接、代码与文件；历史写入 SQLite，并兼容旧版 AES-256-GCM 数据。
- 连续图片与文本紧凑分组，每页 20 条滚动加载，可一键回到顶部。

### 🔎 Find · 随手找回

- 全局快捷键（默认 <kbd>Alt</kbd> + <kbd>`</kbd>，可在设置中重录）；<kbd>Alt</kbd> + <kbd>1</kbd>…<kbd>6</kbd> 快速切换分组。
- 搜索与 7 个筛选分组；托盘图标、失焦自动隐藏、单实例。
- 主窗口可拖动，位置支持居中、跟随光标或记住上次位置。

### ⚡ Act · 直接操作

- 右键菜单：粘贴、复制、查看详情、备注、收藏、置顶、在浏览器 / 资源管理器中打开、保存图片、删除；<kbd>Ctrl</kbd> 多选后可批量删除。
- 自动粘贴通过模拟 <kbd>Ctrl</kbd> + <kbd>V</kbd> 发送到目标窗口，目标窗口需能接受输入。
- 详情面板支持文本、图片原图与代码语法高亮（Slint StyledText）。

### 🎨 Personalize · 按你的方式

- 6 个设置页，覆盖主题、语言（简体中文 / 繁體中文 / English）、热键录制、剪贴板行为、数据管理、扩展功能与关于。
- Windows 11 上可选 Mica 云母材质（默认关闭）。
- Emoji 面板：1870 个表情、9 个分类、搜索、12 列网格、6 档肤色。

## 安装与首次使用

[Releases](https://github.com/Crequency/Arpeggio/releases/latest) 提供两种 Windows x64 产物：

| 文件 | 说明 |
| --- | --- |
| `Arpeggio_<version>_windows_x64-setup.exe` | NSIS 安装器（推荐）：程序文件、开始菜单 / 桌面快捷方式、卸载项与开机自启动 |
| `Arpeggio_<version>_windows_x64-portable.zip` | 便携包：解压后直接运行 `Arpeggio.exe`，数据目录同为 `%APPDATA%\Arpeggio` |

安装向导依次经过：语言选择 → **Installation Type** → Welcome → **Additional options** → 安装目录 → 安装 → 完成；完成页默认勾选启动 Arpeggio。

**安装范围一句话：** User Installation（默认）只给当前用户安装，不需要管理员权限；Global Installation 为所有用户安装，需要管理员批准。

语言、更改安装类型、运行中实例的处理、附加选项、自启动、卸载与升级重装，以及旧版 Go/Wails 安装的提示，完整说明见 **[安装器说明](./docs/INSTALLER.md)**。

首次启动后，按 <kbd>Alt</kbd> + <kbd>`</kbd> 唤出面板；输入即搜索，<kbd>Alt</kbd> + <kbd>1</kbd>…<kbd>6</kbd> 切换分组。热键可在设置里重录。

## 构建与运行

要求：Windows 10/11 x64、Rust stable（MSVC 工具链）。当前仅支持 Windows（`platform.rs` 为 `cfg(windows)`）。

```powershell
git clone https://github.com/Crequency/Arpeggio.git
cd Arpeggio
cargo check -j 4
cargo build --release -j 4
.\target\release\arpeggio.exe
```

开发时请用环境变量隔离数据，不要指向真实的 `%APPDATA%\Arpeggio`：

```powershell
$env:ARPEGGIO_DATA_DIR = 'D:\some\testdata'
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

自检会读取测试数据目录并解密前 200 条内容：

```powershell
& .\target\release\arpeggio.exe --selftest
```

发布用 NSIS 安装器由 CI 在 `v*` 标签上构建并上传到 Release；本地构建需要 `makensis`。安装器构建命令、开发约定、数据隔离与渲染 / 性能验证见 [DEV.md](./DEV.md)。

## 数据与隐私

- **本地存储。** 剪贴板历史保存在 `%APPDATA%\Arpeggio` 下的 SQLite 数据库，图片与缩略图也在同一数据目录；可用 `ARPEGGIO_DATA_DIR` 覆盖位置。
- **静态加密。** 历史内容使用 AES-256-GCM 加密；数据密钥由 Windows Credential Manager 保管（`arpeggio:dek`，与旧版共用）。
- **无云端。** 没有账号、同步或遥测，剪贴板内容不会上传。更新检查只访问 GitHub Releases API；发现新版本时提示并打开 Release 页面，不会自动下载或安装。
- **导出与诊断。** 可导出历史为 JSON，或导出诊断 ZIP。诊断包含 `settings.json`、运行日志与系统信息（主机名、路径等），分享前请自行检查。
- **卸载保留数据。** 卸载程序只移除程序文件、快捷方式、卸载项与仍指向本安装的自启动值；`%APPDATA%\Arpeggio` 会保留。

## 技术栈与目录

| 部分 | 实现 |
| --- | --- |
| UI | [Slint](./ui/app.slint) 1.19.1；默认经 FemtoVG / WGPU 使用 Direct3D 12，并提供软件回退 |
| 应用逻辑 | Rust 2021；`src/app.rs` 负责状态与 Slint 绑定 |
| 存储与加密 | SQLite（`rusqlite`）；AES-256-GCM（`aes-gcm`）；密钥经 `keyring` 存入 Windows Credential Manager |
| 系统集成 | `arboard` 剪贴板；`windows-sys` 全局热键 / 托盘 / 单实例 / 窗口行为 |

- `src/`：`app.rs`、`storage.rs`、`crypto.rs`、`clipboard.rs`、`hotkey.rs`、`platform.rs`、`highlight.rs`、`i18n.rs`、`diagnostics.rs`、`config.rs` 等。
- `ui/`：`app.slint`、`icons/*.svg`、`emoji-data.json`、`i18n/{zh,zh-TW,en}/LC_MESSAGES/arpeggio.po`、`assets/` 应用图标。
- `installer/`：NSIS 脚本 `arpeggio.nsi`；`.github/workflows/build.yml`：Windows x64 构建、便携 ZIP 与 tag Release 上传。
- `assets/brand/`：README banner 的 SVG 源文件、PNG 与生成脚本（见 [brand README](./assets/brand/README.md)）；`assets/readme/`：本地语言切换按钮与状态 badges（见 [README assets](./assets/readme/README.md)）；`changelog/`：历史发布说明（含旧版 Wails 记录）。

当前 `main` 是 Rust + Slint 版；旧 Go/Wails 版源码已移除，仍可在 git 历史与 `changelog/` 的早期记录中查看。

## 已知限制

- 仅支持 Windows 10/11 x64；`platform.rs` 为 `cfg(windows)`，没有 macOS / Linux 平台层。
- 本地构建 NSIS 安装器需要 `makensis`；CI 由 GitHub Actions 在 `v*` 标签上生成安装器与便携 ZIP。
- 尚无应用内自动下载更新：只检查并打开 Release 页面。
- 自动粘贴通过模拟 `Ctrl+V` 实现，目标窗口需能接受输入；自动粘贴、热键录制、窗口拖动等真实交互仍需人工验证，本仓库不使用模拟键鼠做验证。

## 参与贡献与许可证

仓库目前没有独立的 `CONTRIBUTING` 文档。问题反馈与改动请通过仓库的 Issue / Pull Request 提交；参与开发前请先阅读 [DEV.md](./DEV.md)，其中记录了构建、数据隔离、渲染与性能验证，以及安装器的测试约定。

项目以 [Apache License 2.0](./LICENSE) 发布。

**更多文档：** [安装器说明](./docs/INSTALLER.md) · [开发指南](./DEV.md) · [发版说明](./RELEASE_NOTES.md) · [v0.4.1 更新日志](./changelog/release_notes_v0.4.1.md)
