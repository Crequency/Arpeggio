# Arpeggio

轻量的 Windows 剪贴板历史管理工具，使用 **Rust + Slint** 原生构建。

> 分支 `rust-slint-rewrite`：当前 Rust + Slint 版为 Windows x64 桌面应用。旧的 Go/Wails/frontend 源码已移除（仍可在 git 历史中查看）。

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

### Windows 安装包（NSIS）

CI 在 tag `v*` 时把 `Arpeggio_<version>_windows_x64-setup.exe` 上传到 Release（本地构建见 [DEV.md](./DEV.md)）。安装器流程为：语言选择 → **Installation Type** → Welcome → **Additional options** → 安装目录 → 安装 → 完成。

- **语言**：启动时（任何页面之前）弹出标准 MUI 语言选择对话框，支持简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español 七种；English 是回退语言。上次选择会被记住并在下次预选，对话框每次仍会显示。
- **安装范围**：
  - `User Installation`（默认）：只给当前用户安装，不需要也不会请求管理员权限；文件到 `%LOCALAPPDATA%\Programs\Arpeggio`，开始菜单/桌面快捷方式、卸载注册表（HKCU）与自启动都按当前用户处理。
  - `Global Installation`：为所有用户安装。需要管理员批准，安装器会用 `runas` 以管理员身份重新打开自身；文件到 64 位系统优先的 `Program Files\Arpeggio`，开始菜单、卸载注册表（HKLM）按所有用户处理；卸载时也会再次请求管理员批准。
  - 若检测到已有 NSIS 安装（同时检查 HKCU 与 HKLM 的卸载项），安装类型会锁定为现有范围并禁用两个单选项，同时显示出已安装的类型与路径；若两个范围都已安装，则两项都禁用并列出两处路径（继续会升级 User 范围，Global 保留），需点“更改安装类型…”先卸载两者。**更改安装类型…** 仅在检测到已有安装时显示：先本地化确认，随后调用现有 `Uninstall.exe /S` 卸载并等待完成（保留 `%APPDATA%\Arpeggio` 配置和剪贴板数据）；成功后解除锁定、隐藏按钮并留在当前页，用户可重新选择范围后继续。卸载失败、UAC 取消或超时（60 秒）会保留锁定并提示重试。检测到旧版 Go/Wails 安装（`C:\Program Files\Dynesshely\Arpeggio`，由其自己的卸载程序管理）仍只会警告，不会自动移除，建议先在“设置 > 应用”中卸载它。
- **运行中的 Arpeggio**：离开 Installation Type 页前、写入文件前（也覆盖提权重启后的流程）以及卸载器开始时，会检测 Arpeggio 主窗口。若在运行，会弹出本地化 Yes/No 提示说明必须先关闭；确认后关闭该实例并继续，拒绝则留在当前页不安装。`/S` 静默安装/卸载会自动关闭，不弹 MessageBox；关闭失败会显示本地化错误并以非零码中止。
- **附加选项**：`Create a Start menu shortcut` 默认**勾选**；`Create a desktop shortcut` 默认**不勾选**；`Start Arpeggio automatically when I sign in` 默认**不勾选**。取消勾选不会阻止安装。
- **开机自启动**：沿用 App 的 `apply_auto_start`，两种范围统一写当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 值 `Arpeggio`（带引号的 `Arpeggio.exe` 完整路径），不写 HKLM Run。App 启动时会按这个 Run 值是否精确等于当前 exe 的引号路径回填 `settings.autoStart`，所以安装器和设置页的开关状态一致。未勾选时安装器只删除仍指向本安装（或同范围上一次安装）的 Run 值。
- **卸载**：按安装时写入 `$INSTDIR\install-scope.txt` 的范围清理本范围的程序文件、快捷方式、卸载注册表与仍指向本安装的 Run 值；保留 `%APPDATA%\Arpeggio` 用户数据。桌面快捷方式在另一个范围仍有安装时会保留。
- **升级/重装**：同范围直接覆盖安装并沿用原安装目录；重装时取消勾选的快捷方式和自启动会被移除。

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
