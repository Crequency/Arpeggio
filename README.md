# Arpeggio

轻量的剪贴板历史管理工具，当前正在从 Wails/Go 迁移到 **Rust + Slint**。

> 分支 `rust-slint-rewrite`：Rust 版为 Windows x64 桌面应用。旧的 Go/Wails/frontend 源码已于本轮清理（仍可在 git 历史中查看）。

## 功能

- 自动监听剪贴板，支持文本、图片、链接、代码、文件；SQLite 存储并兼容旧版 AES-256-GCM 数据。
- 全局快捷键 / Alt+1..6 分组切换 / 托盘 / 失焦隐藏 / 单实例。
- 搜索与 7 个筛选分组；连续图片与文本紧凑分组；每页 20 条的滚动加载；回到顶部。
- 右键菜单：粘贴、复制、详情、备注、收藏、置顶、浏览器/资源管理器打开、保存图片、删除；Ctrl 多选与批量删除。
- 详情预览：文本、图片原图、代码语法高亮（Slint StyledText）。
- Emoji 面板：1870 个表情、9 个分类、搜索、12 列网格、6 档肤色。
- 设置：6 个 tab，主题/语言（zh / zh-TW / en）/热键录制/剪贴板行为/数据管理/扩展功能/关于。
- 导出 JSON、导出诊断 ZIP、检查 GitHub Releases 更新。
- 主窗口可拖动；windowPosition 支持 center / follow cursor / remember。
- 自动粘贴使用模拟 Ctrl+V（需要目标窗口可接受输入）。

## 构建与运行

需要 Rust stable 工具链（MSVC）和 Windows 10/11。当前仅支持 Windows（`platform.rs` 为 `cfg(windows)`）。

```powershell
cargo check -j 4
cargo build --release -j 4
.\target\release\arpeggio.exe
```

默认数据目录为 `%APPDATA%\Arpeggio`（与旧版兼容）。开发时务必用环境变量隔离数据：

```powershell
$env:ARPEGGIO_DATA_DIR = 'D:\some\testdata'
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

自检（读取测试数据目录并解密前 200 条内容）：

```powershell
& .\target\release\arpeggio.exe --selftest
```

## 目录

- `src/`：`app.rs` 状态与 Slint 绑定、`storage.rs` SQLite、`crypto.rs` AES-GCM + Windows 凭据、`clipboard.rs`、`hotkey.rs`、`platform.rs`、`highlight.rs`、`i18n.rs`、`diagnostics.rs`、`config.rs`。
- `ui/`：`app.slint`、`icons/*.svg`、`emoji-data.json`、`i18n/{zh,zh-TW,en}/LC_MESSAGES/arpeggio.po`、`assets/appicon.png`。
- `.github/workflows/build.yml`：Windows x64 构建、便携 ZIP、tag Release 上传。
- `changelog/`：历史发布说明（旧版 Wails 记录）。

## 已知限制

- 仅 Windows x64；CI 生成 NSIS 安装器（本地需 makensis）。尚无自动下载更新（只检查并打开 Release 页面）、macOS/Linux 平台层。
- 自动粘贴、录制快捷键、拖动等交互需要真实鼠标键盘确认；本仓库不接受用模拟输入做验证。

## License

Apache-2.0。
