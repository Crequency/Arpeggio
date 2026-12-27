中文 | [English](./INSTALLER.en.md)

# Arpeggio 安装器说明

Arpeggio 在 Windows 上使用 NSIS 安装器（脚本位于 [installer/arpeggio.nsi](../installer/arpeggio.nsi)）。[Releases](https://github.com/Crequency/Arpeggio/releases/latest) 上的 `Arpeggio_<version>_windows_x64-setup.exe` 由 CI 在 `v*` 标签上构建并上传；同一次构建还会产出 `Arpeggio_<version>_windows_x64-portable.zip`。

返回 [README](../README.md) · 开发与本地构建见 [DEV.md](../DEV.md)。

## 获取与安装流程

- 从 [Releases](https://github.com/Crequency/Arpeggio/releases/latest) 下载安装器或便携 ZIP。
- 便携 ZIP 解压后直接运行 `Arpeggio.exe`；数据目录同为 `%APPDATA%\Arpeggio`。
- 安装流程：语言选择 → **Installation Type** → Welcome → **Additional options** → 安装目录 → 安装 → 完成。
- 完成页默认勾选启动 Arpeggio；静默安装（`/S`）不显示完成页，也不会自动启动。

本地构建需要 NSIS 3.x（Unicode `makensis`）：

```powershell
Set-Location installer
makensis /V3 /DAPP_VERSION=0.4.1 arpeggio.nsi
# 生成 ..\Arpeggio_0.4.1_windows_x64-setup.exe
```

`OUTFILE` 可覆盖输出路径；CI 使用 `makensis /DAPP_VERSION=$env:VERSION arpeggio.nsi`。安装器内部实现与隔离测试见 [DEV.md](../DEV.md) 的 “NSIS installer” 章节。

## 语言

- 启动时（任何页面之前）弹出标准 MUI 语言选择对话框，支持简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español 七种；English 是回退语言。
- 上次选择会被记住并在下次预选，对话框每次仍会显示。
- 语言对话框在尚未选择语言前使用英文标题与提示，选项使用各语言自己的名称。
- 静默安装不显示语言对话框；系统语言不在上述七种内时使用 English。

## 安装范围

- **User Installation（默认）**：只给当前用户安装，不需要也不会请求管理员权限。文件到 `%LOCALAPPDATA%\Programs\Arpeggio`；开始菜单 / 桌面快捷方式、卸载注册表（HKCU）与自启动都按当前用户处理。
- **Global Installation**：为所有用户安装。需要管理员批准，安装器会用 `runas` 以管理员身份重新打开自身；文件到 64 位系统优先的 `Program Files\Arpeggio`；开始菜单、卸载注册表（HKLM）按所有用户处理。卸载时也会再次请求管理员批准。

### 已有安装

- 若检测到已有 NSIS 安装（同时检查 HKCU 与 HKLM 的卸载项），安装类型会锁定为现有范围并禁用两个单选项，同时显示出已安装的类型与路径。
- 若两个范围都已安装，则两项都禁用并列出两处路径。直接继续会升级 User 范围，Global 保留；需要调整范围时，先使用“更改安装类型…”。
- **更改安装类型…** 仅在检测到已有安装时显示：先本地化确认，随后调用现有 `Uninstall.exe /S` 卸载并等待完成（若两个范围都已安装，则两者都会被卸载；保留 `%APPDATA%\Arpeggio` 配置和剪贴板数据）；成功后解除锁定、隐藏按钮并留在当前页，用户可重新选择范围后继续。卸载失败、UAC 取消或超时（60 秒）会保留锁定并提示重试。
- 检测到旧版 Go/Wails 安装（`C:\Program Files\Dynesshely\Arpeggio`，由其自己的卸载程序管理）时仍只会警告，不会自动移除；建议先在“设置 > 应用”中卸载它。

## 运行中的 Arpeggio

- 离开 Installation Type 页前、写入文件前（也覆盖提权重启后的流程）以及卸载器开始时，安装器会检测 Arpeggio 主窗口。
- 若在运行，会弹出本地化 Yes/No 提示说明必须先关闭：确认后关闭该实例并继续，拒绝则留在当前页不安装。
- `/S` 静默安装 / 卸载会自动关闭，不弹 MessageBox；关闭失败会显示本地化错误并以非零码中止。

## 附加选项

- `Create a Start menu shortcut`：默认**勾选**。
- `Create a desktop shortcut`：默认**不勾选**。
- `Start Arpeggio automatically when I sign in`：默认**不勾选**。

取消勾选不会阻止安装。

## 开机自启动

- 沿用 App 的 `apply_auto_start`：两种安装范围都统一写当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 值 `Arpeggio`（带引号的 `Arpeggio.exe` 完整路径），不写 HKLM Run。
- App 启动时会按这个 Run 值是否精确等于当前 exe 的引号路径回填 `settings.autoStart`，所以安装器和设置页的开关状态一致。
- 未勾选时，安装器只删除仍指向本安装（或同范围上一次安装）的 Run 值。

## 卸载

- 按安装时写入 `$INSTDIR\install-scope.txt` 的范围，清理本范围的程序文件、快捷方式、卸载注册表与仍指向本安装的 Run 值；保留 `%APPDATA%\Arpeggio` 用户数据。
- 桌面快捷方式在另一个范围仍有安装时会保留。

## 升级 / 重装

- 同范围直接覆盖安装并沿用原安装目录；重装时取消勾选的快捷方式和自启动会被移除。
- 已有安装的范围会被锁定；需要切换 User / Global 时，请使用安装器中的“更改安装类型…”，或先手动卸载现有版本。

## 相关文档

- [README](../README.md)
- [开发指南 DEV.md](../DEV.md)：安装器内部实现、本地化、测试模式与手动验收范围
- [v0.4.1 更新日志](../changelog/release_notes_v0.4.1.md)
