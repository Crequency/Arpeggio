## Arpeggio v0.1.1

Arpeggio 是 GoPaste 的 fork，自 v0.1.1 起作为独立项目发布：历史提交已 squash 为一条基线，版本号重新从 0.1.x 起算。

### ✨ 新特性

- 全新 Windows Fluent 2 视觉：暗 / 亮双主题，颜色、圆角、字号、动效全部走语义化设计令牌
- 设置页 Fluent 化：导航选中条、ToggleSwitch、分段控件、轮廓按钮、标题栏
- 列表排版优化：仍按时间倒序，但连续图片聚合为自适应卡片网格（flex-wrap），连续文本 / 代码聚合为行组，单条记录保持原有卡片样式
- 前端全面 Tailwind 化（class 模式）：样式优先使用工具类，仅复杂组件保留少量组件样式

### 🐛 Bug 修复

- 修复开发环境内存泄漏：`wails dev` 默认拉起的 Vite dev server 在 WebView2 中进入纯 CPU 空转，实测内存以 14–27 GB/小时增长并持续占用约 2 个核心；改为 `vite build --watch` + `-assetdir ./frontend/dist` 加载产物后内存基本持平
- 修复 watch 重建瞬间 `dist/index.html` 缺失导致的窗口报 "index.html not found"
- 修复关闭 Tailwind preflight 后按钮 / 图标继承浏览器默认 ButtonFace 背景造成的配色异常

### 📦 工程改进

- 新增 `scripts/dev.ps1`：脏 watcher 清理、构建就绪等待、内存看门狗、退出自动清理
- 新增 `DEV.md`（开发说明与内存问题排查记录）、`frontend/DESIGN.md`（Fluent 2 设计规范）
- 停止跟踪 wails 构建产物 `frontend/package.json.md5`
- 版本号统一：`wails.json` 的 `info.productVersion` 与 `internal/updater.Version` 同步为 `0.1.1`

### 🖥️ 安装说明

- Windows x64：`Arpeggio_0.1.1_windows_x64-setup.exe`（安装版）或 `Arpeggio_0.1.1_windows_x64-portable.exe`（免安装）
- 安装包未做代码签名，首次运行可能触发 SmartScreen 提示
