## Arpeggio v0.4.1

修复 0.4.0 的 Mica 材质回归：窗口重新显示或失焦后再次激活时，Mica 会消失或变得不稳定。本次为窗口修复版本。

### 🪟 窗口

- Mica 材质在重新显示及失焦后再次激活时保持稳定；窗口继续保持 captionless，不显示系统标题栏的最小化、最大化、关闭按钮。
- 显式启用 DWM 非客户区渲染（`DWMWA_NCRENDERING_POLICY=DWMNCRP_ENABLED`），让激活/失焦消息正常更新材质；`WM_NCACTIVATE` 交由默认窗口过程处理，使 DWM 随激活状态更新 Mica。
- 取消在激活窗口时临时调用 `AttachThreadInput`，保持输入队列独立，避免面板收不到后续的激活/失焦消息。
- 移除 800ms 的 frame margin 刷新 timer 及相关状态，不再依赖延迟刷新恢复材质。

### 🧪 验证

- `cargo metadata --locked --format-version 1` 通过，`arpeggio` 版本为 `0.4.1`。
- `cargo test --locked -j 4 -- --test-threads=4`：76 passed。
- `cargo fmt --all -- --check`、`git diff --check` 通过。
- Windows 11 25H2 主桌面 release 验收：20/20 次唤出 Mica 材质正常，10 次失焦后自动隐藏；未发现系统标题栏三按钮。
