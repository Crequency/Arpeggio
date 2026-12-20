# 发版说明索引

历史版本（Wails/Go 时期）：

| 版本 | 说明 |
|---|---|
| v0.1.2 | [changelog/release_notes_v0.1.2.md](./changelog/release_notes_v0.1.2.md) |
| v0.1.1 | [changelog/release_notes_v0.1.1.md](./changelog/release_notes_v0.1.1.md) |

## Rust + Slint 重写

`rust-slint-rewrite` 分支仍在迁移，尚未发布带版本号的 Rust Release。新的 CI 以 tag `v*` 触发：Windows x64 `cargo build --release --locked -j 4`，产物为 `Arpeggio_<version>_windows_x64-portable.zip` 与 NSIS 安装器 `Arpeggio_<version>_windows_x64-setup.exe`，两者都上传到 GitHub Release。

保留旧版摘要供追溯：

- v0.1.2：去上游化与品牌重制，开发/生产数据隔离。
- v0.1.1：首个独立版本，Windows Fluent 2 界面。
