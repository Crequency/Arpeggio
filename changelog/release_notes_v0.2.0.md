## Arpeggio v0.2.0 — Rust + Slint 重写版

首个面向用户的 Rust + Slint 版本，Windows x64。界面、剪贴板监听、存储与窗口层全部转为原生 Rust，旧版数据目录与数据库继续兼容。

### ✨ 新架构与界面

- 从 Wails/Go 迁移到 **Rust + Slint**：原生无边框自绘窗口，保留 Fluent 2 风格界面与 Mica Alt 云母背景。
- 主列表采用窗口化虚拟滚动与异步加载：`reload`、搜索筛选与 `load_more` 在后台查询，过期结果不会覆盖新列表；分页追加只重建受影响的尾段。
- 图片缩略图只为可见窗口调度，解码与文件路径解析移出 UI 线程；缩略图改为单份 `slint::Image` 缓存，按 24MiB 字节预算 LRU 淘汰。
- 默认走 WGPU / Direct3D 12 的 FemtoVG 渲染路径，保留 OpenGL 与 software 回退。
- 鼠标滚轮改为时间基缓动平滑滚动，连续滚轮累积目标；窗口滑动、选择框与缩略图更新做了局部化，隐藏后延迟释放模型和缓存。
- 支持文本、图片、链接、代码、文件剪贴板内容；搜索筛选、分组列表、详情预览、代码高亮、Emoji 面板、收藏/置顶/备注、多选批量删除、导出与更新检查均保留。
- 剪贴板写回使用 Windows 剪贴板序列号精确抑制自身回环，粘贴前校验目标与版本。

### 📦 安装包

- NSIS 安装器启动时先选择语言：简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español，并记住上次选择。
- 选择 **User Installation**（默认，无需管理员）或 **Global Installation**（按需通过 `runas` 提权安装到 Program Files）。
- 附加选项：开始菜单快捷方式默认勾选；桌面快捷方式与开机自启动默认不勾选。
- 自启动统一写入当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Arpeggio`；App 启动时回读并同步设置页状态。
- 卸载按安装时记录的范围清理程序文件、快捷方式、卸载注册表与自启动项，**保留 `%APPDATA%\Arpeggio` 的配置与剪贴板数据**。

### 🛠 构建与发布

- Windows x64 原生构建（Cargo / Rust stable + Slint 1.19），CI 产出便携 ZIP 与 NSIS 安装器。
- 安装包未做代码签名，首次运行可能出现 SmartScreen 提示。
- 支持 Windows 10/11 x64；暂不支持 macOS 或 Linux。

**完整对比**：`v0.1.2...v0.2.0`
