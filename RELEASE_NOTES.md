# 发版说明索引

历史版本（Wails/Go 时期）：

| 版本 | 说明 |
|---|---|
| v0.1.2 | [changelog/release_notes_v0.1.2.md](./changelog/release_notes_v0.1.2.md) |
| v0.1.1 | [changelog/release_notes_v0.1.1.md](./changelog/release_notes_v0.1.1.md) |

## Rust + Slint 重写

`rust-slint-rewrite` 分支仍在迁移，尚未发布带版本号的 Rust Release。新的 CI 以 tag `v*` 触发：Windows x64 `cargo build --release --locked -j 4`，产物为 `Arpeggio_<version>_windows_x64-portable.zip` 与 NSIS 安装器 `Arpeggio_<version>_windows_x64-setup.exe`，两者都上传到 GitHub Release。

安装器流程更新（未发布）：启动时先选择安装语言（简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español，记住上次选择并预选），再选择 `User Installation`（默认，无需管理员）或 `Global Installation`（UAC 按需提升，Program Files）。附加选项：开始菜单快捷方式默认勾选，桌面快捷方式与开机自启动默认不勾选；自启动统一使用 App 的 HKCU Run 项 `Arpeggio`，App 启动时回读并同步设置页状态。卸载按安装时记录的范围清理文件、快捷方式、卸载注册表与仍指向本安装的 Run 值，保留用户数据。详见 [DEV.md](./DEV.md) 的 NSIS installer 一节与 README。

保留旧版摘要供追溯：

- v0.1.2：去上游化与品牌重制，开发/生产数据隔离。
- v0.1.1：首个独立版本，Windows Fluent 2 界面。
