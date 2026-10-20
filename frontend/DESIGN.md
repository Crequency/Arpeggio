# Arpeggio 设计规范（UI 改造基准）

> 本文件是 UI 改造的**唯一真相源**。所有组件改造必须遵守这里的 token 与规则，
> 以保证三个视图（主面板 / 设置 / Emoji）视觉一致。

## 1. 设计语言：Windows Fluent 2

参照 Windows 11 / WinUI 3 的 Fluent 2 规范，四条原则：

1. **分层靠描边，不靠阴影** —— 背景、卡片、控件用 1px 描边 + 灰阶差区分层级；阴影只给浮层。
2. **单一强调色** —— Fluent 蓝只用于：选中态、焦点环、主操作。不做大面积装饰性着色。
3. **类型靠图标与文字** —— 内容类型用图标区分，不再使用彩色色标（原「音级色标 + 波形条」已移除）。
4. **动效短促克制** —— 100–150ms，标准缓动；只表达状态变化，不做装饰动画。

## 2. Token 表（只能用这些，禁止写死色值/尺寸）

### 颜色（全部映射到 `src/style.css` 的 CSS 变量，随 `data-theme` 切换）

| Tailwind 类 | 用途 |
|---|---|
| `bg-surface` / `bg-surface-elevated` / `bg-surface-hover` / `bg-surface-active` / `bg-surface-sidebar` / `bg-surface-statusbar` | 背景分层（base / card / hover / pressed） |
| `border-line` / `border-line-light` | 控件描边 / 分隔线 |
| `text-ink` / `text-ink-secondary` / `text-ink-muted` | 文字三级 |
| `bg-accent` / `text-accent` / `hover:bg-accent-hover` | 强调 |
| `text-danger` / `text-warning` / `text-success` | 状态色 |

深浅主题的实际取值（Fluent 官方色）：

| 变量 | 深色 | 浅色 |
|---|---|---|
| `--bg` | `#202020` | `#f3f3f3` |
| `--bg-elevated` | `#2c2c2c` | `#ffffff` |
| `--bg-hover` | `#383838` | `#f0f0f0` |
| `--bg-active` | `#404040` | `#e5e5e5` |
| `--border` | `#3d3d3d` | `#e0e0e0` |
| `--text` | `#ffffff` | `#1a1a1a` |
| `--text-secondary` | `#c8c8c8` | `#5c5c5c` |
| `--accent` | `#60cdff` | `#0067c0` |

⚠️ **不要使用透明度修饰符**（`bg-accent/50` 等）。颜色值是 hex 变量，生成的值无效。

### 形状

| 类 | 值 | 用途 |
|---|---|---|
| `rounded-chip` | 4px | 按钮、输入框、tab、小控件 |
| `rounded-item` | 8px | 列表卡片、图片卡、文本组 |
| `rounded-panel` | 8px | 浮层、对话框 |
| `rounded-pill` | 9999px | 开关、徽标 |

阴影：`shadow-panel`（浮层）、`shadow-card`（极轻）。

### 字号

`text-2xs`(11px) 元信息 · `text-xs`(12px) 主体 · `text-sm`(13px) 正文 · `text-base`(14px) 输入 · `text-md`(16px) 标题 · `text-lg`(20px) 大标题

### 动效

| 类 | 值 |
|---|---|
| `duration-fast` | 100ms |
| `duration-base` / `duration-slow` | 150ms / 250ms |
| `ease-out` / `ease-spring` | Fluent 标准 / 弹性（仅容器出现） |
| `animate-fade-up` + `stagger-1..6` | 列表首次渲染错峰入场 |
| `animate-panel-in` | 浮层出现 |
| `animate-pulse-soft` | 进行中状态 |

### 焦点

`.focus-ring` = `outline: 2px solid var(--accent); outline-offset: 1px`（Fluent 焦点矩形，不是 ring 阴影）。

## 3. 列表布局规则（核心）

**时间排序不变**，但把「连续同类型」的条目聚合成容器，由 `App.vue` 的 `groupedItems` 计算：

| 连续同类型条目 | 渲染形态 |
|---|---|
| 图片（≥2 条连续） | **换行卡片网格** `.img-grid` / `.img-card`：108×108 缩略图 + 底部「大小 · 时间」，`flex-wrap` 自动排列 |
| 文本 / 代码（≥2 条连续） | **紧凑行组** `.text-group` / `.text-row`：单行截断 + 灰色元信息，行间 1px 分隔线 |
| 其余（单条 / 类型交替） | 原有 `.item` 卡片（元信息 + 操作按钮 + 内容预览） |

关键约束：

- 每个可选中元素必须带 `:data-idx`（滚动定位用 `[data-idx="…"]` 选择器，**不再依赖 `.item` 类**）
- 组内条目必须保留原有事件绑定（click / dblclick / contextmenu / Ctrl 多选）
- 选中态：`bg-surface-active` + `box-shadow: inset 3px 0 0 var(--accent)`（Fluent selected indicator）
- 置顶态：`inset 2px 0 0 var(--accent)`

## 4. 改造规则

1. **组件专属样式写在自己 SFC 的 `<style>` 里，用「普通规则 + `@apply`」**；
   模板中能用 utility 表达的布局/间距/状态，直接写 utility。
   ⚠️ **SFC 的 style 块内禁止写 `@layer`**：Tailwind 3.4 的 `normalizeTailwindDirectives`
   在文件内没有 `@tailwind` 指令时，会对孤立的 `@layer components` **直接抛错**。
   `@layer` 只允许出现在 `src/style.css`（它含 `@tailwind` 指令）。
2. **删除被替换的旧 CSS**——不留「新旧并存」的死代码。
3. **模板改动只做 class / 结构层**，不得改动交互逻辑、事件绑定与 `v-if`/`v-for` 的判断条件。
4. 保持 `<style scoped>` / 非 scoped 的原有作用域形式**不变**。
5. 状态类（选中/禁用/进行中）必须覆盖 hover、active、focus-visible 三种情形。

## 5. 禁区（改了会直接打断功能）

| 名称 | 原因 |
|---|---|
| `data-idx` 属性 | 被 `querySelector('[data-idx="…"]')` 用于键盘滚动定位 |
| `.ep-tone-wrap` / `.ep-tone-popup`（EmojiPicker） | 被 `closest()` 用于点击外部关闭 |
| `.drag-region` | Wails 窗口拖动（`--wails-draggable`） |
| Vue `<Transition>` 生成的类名（`ep-fade-*`、`fade-*`、`save-pop`） | 名字由 `name` 决定，**名字不能改**，样式内容可重写 |
| `.hljs*` | highlight.js 运行时生成，只能覆盖样式 |
| 事件绑定 / `v-if` / `v-for` 条件 | 交互逻辑 |

## 6. 完成标准

- [ ] 该 SFC 的 `<style>` 中不再有硬编码色值（`#rrggbb`、`rgba(...)`）
      —— **两处豁免**（须集中在标明来源的独立区块内）：
      ① `.hljs-*` 语法高亮配色（highlight.js GitHub 主题，第三方视觉）；
      ② emoji 肤色数据（Fitzpatrick 1–6 色值数组，属内容数据）。
- [ ] 只用第 2 节 token；圆角/字号/动效均取自 token 表
- [ ] 深浅两套主题下都可读（`data-theme="dark|light"` 手动切换验证）
- [ ] 交互未回归（搜索/选择/复制/粘贴/开关/切换）
- [ ] 无构建错误（`vite build` 通过）
