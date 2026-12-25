## Arpeggio v0.4.0

0.3.0 之后的交互体验版本：为现有带 hover 视觉反馈的控件加入基于真实指针轨迹的 Hover Echo，修复系统标题栏按钮复现，并让安装器完成页默认勾选启动 Arpeggio。

### ✨ 界面交互

- 新增 Hover Echo：在 Slint 合并事件之前采集真实指针样本，结合控件的实际布局矩形与经过时间，绘制指针经过后的悬停余晖。覆盖 FilterTab、列表行与图片卡片、操作按钮、右键菜单、Emoji 网格与肤色、设置页及顶栏等现有 hover 目标。
- 悬停进入保持即时响应；离开目标后，余晖按约 180ms 线性渐隐。当前 hover、按下、选中与多选状态不被余晖延迟或覆盖；隐藏窗口、切页、滚动与减少动态效果会清空旧轨迹。
- 结构变化后的 30ms 几何 follow-up 改为非破坏性刷新：只让新布局的控件上报矩形，不再清空滚动或切页后刚积累的指针轨迹，避免悬停余晖延迟。
- 通过官方 `on_winit_window_event` 钩子（`unstable-winit-030`）在应用层采集指针事件，不修改 Slint 源码；仍使用 Slint 1.19.1。

### 🪟 窗口

- 修复系统标题栏的最小化/最大化/关闭按钮在窗口显示后复现的问题：在 `WM_STYLECHANGING` 中过滤 winit 写回的 caption 样式位，并在显示后重新应用无 caption 样式兜底。

### 📦 安装器

- 安装完成页默认勾选“启动 Arpeggio”（`MUI_FINISHPAGE_RUN`），点击完成后启动；静默安装不显示完成页，也不会自动启动。

### 🧪 验证

- `cargo metadata --locked --format-version 1` 通过。
- `cargo test --locked -j 4 -- --test-threads=4`：76 passed。
- `cargo fmt --all -- --check`、`git diff --check` 通过。
