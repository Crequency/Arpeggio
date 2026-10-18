# Arpeggio 设计规范（UI 改造基准）

> 本文件是 UI 改造的**唯一真相源**。所有组件改造必须遵守这里的 token 与规则，
> 以保证三个视图（主面板 / 设置 / Emoji）视觉一致。

## 1. 设计语言：音乐意象（琶音）

三条原则，按优先级排序：

1. **克制为先**——这是键盘驱动的高频工具，动效只用于「状态变化」，不做装饰性动画。
2. **音级着色**——内容类型＝音高。7 个类型各有一个 `--pitch-*` 色标，只出现在**类型标识**处（tab 激活态、条目波形条、类型圆点），不做大面积铺色。
3. **谱线质地**——背景有极低对比度的五线谱暗纹（已在 `style.css` 的 `body::before` 实现），组件不得再叠加背景纹理。

## 2. Token 表（只能用这些，禁止写死色值/尺寸）

### 颜色（全部映射到 CSS 变量，随 `data-theme` 自动切换）

| Tailwind 类 | 用途 |
|---|---|
| `bg-surface` / `bg-surface-elevated` / `bg-surface-hover` / `bg-surface-active` / `bg-surface-sidebar` / `bg-surface-statusbar` | 各层背景 |
| `border-line` / `border-line-light` | 边框（`line-light` 用于分隔线） |
| `text-ink` / `text-ink-secondary` / `text-ink-muted` | 三级文字 |
| `bg-accent` / `text-accent` / `hover:bg-accent-hover` | 主强调 |
| `text-danger` / `text-warning` / `text-success` | 状态色 |
| `bg-pitch-all`·`fav`·`text`·`image`·`file`·`link`·`code` / `text-pitch-*` | **音级色标**（仅用于类型标识） |
| `bg-wave-rest` | 波形条静止色 |

⚠️ **不要使用透明度修饰符**（`bg-accent/50`、`ring-accent/70` 等）。颜色值是 hex 变量，生成的值无效。

### 形状

| 类 | 值 | 用途 |
|---|---|---|
| `rounded-chip` | 8px | 按钮、输入框、小控件 |
| `rounded-item` | 10px | 列表项、卡片 |
| `rounded-panel` | 14px | 面板、弹层、对话框 |
| `rounded-pill` | 9999px | tab、标签、圆点 |

阴影：`shadow-panel`（浮层）、`shadow-card`（卡片）、`shadow-glow-pitch`（音级发光，配合 `text-pitch-*` 使用）。

### 字号（比 Tailwind 默认更紧凑）

`text-2xs`(11px) 元信息/计数 · `text-xs`(12px) 次要文字 · `text-sm`(13px) 正文 · `text-base`(14px) 标题 · `text-md`(15px) 大标题 · `text-lg`(16px) 面板标题

### 动效

| 类 | 效果 |
|---|---|
| `transition-colors duration-fast` | hover 等即时反馈（120ms） |
| `duration-base` / `duration-slow` | 布局变化 / 展开收起（180/260ms） |
| `ease-out` / `ease-spring` | 标准缓动 / 弹性（仅用于容器出现） |
| `animate-fade-up` + `stagger-1..6` | 列表项错峰入场（**仅首次渲染列表时用，滚动加载不要用**） |
| `animate-panel-in` | 弹层/对话框出现 |
| `animate-bar-grow` | 波形条生长 |
| `animate-pulse-soft` | 进行中状态（更新检查等） |

### 间距
用 Tailwind 默认刻度；另有 `4.5`(18px)、`13`(52px) 两个紧凑刻度。

## 3. 标志性元素（必须在指定位置出现）

### 波形条 `.waveform-bar`
列表项左侧标识，高度由数据驱动（内容长度/文件大小），通过内联样式给两个变量：

```html
<span
  class="waveform-bar"
  :class="{ 'waveform-bar--active': isSelected(it) }"
  :style="{ '--bar-h': barHeight(it) + 'px', '--bar-color': pitchOf(it.type) }"
/>
```

- 高度映射：`Math.round(8 + 20 * Math.min(1, Math.log10(len + 1) / 3))` → 8~28px
- 类型 → 色标：`all/text/image/file/link/code/fav` 对应 `pitchOf()` 映射表（改造时可定义在组件内）

### 音级圆点 `.pitch-dot`
用于 tab 激活态与类型标签，`--bar-color` 决定颜色。

## 4. 改造规则

1. **组件专属样式写在自己 SFC 的 `<style>` 里，用「普通规则 + `@apply`」**；
   模板中能用 utility 表达的布局/间距/状态，直接写 utility。
   ⚠️ **SFC 的 style 块内禁止写 `@layer`**：Tailwind 3.4 的 `normalizeTailwindDirectives`
   在文件内没有 `@tailwind` 指令时，会对孤立的 `@layer components` **直接抛错**
   （`` `@layer components` is used but no matching `@tailwind components` directive is present ``），
   而 SFC 的 style 块恰好不含 `@tailwind` 指令。`@layer` 只允许出现在 `src/style.css`（它含 `@tailwind` 指令）。
2. **删除被替换的旧 CSS**——不留「新旧并存」的死代码。改完后 `<style>` 里不应再有裸 CSS 声明块
   （允许保留 `@keyframes`、`@apply` 无法表达的复杂选择器，如伪元素与父子联动）。
3. **模板改动只做 class 层面**，不得改动交互逻辑、事件绑定与 `v-if`/`v-for` 结构。
4. 保持 `<style scoped>` / 非 scoped 的原有作用域形式**不变**（改了会串味）。
5. 状态类（选中/禁用/进行中）必须覆盖 hover、active、focus-visible 三种情形。

## 5. 禁区（改了会直接打断功能）

| 名称 | 原因 |
|---|---|
| `.item`（`App.vue:153`） | 被 `querySelector('.item[data-idx="…"]')` 用于滚动定位 |
| `.ep-tone-wrap` / `.ep-tone-popup`（`EmojiPicker.vue:226-227`） | 被 `closest()` 用于点击外部关闭 |
| `.drag-region` | Wails 窗口拖动（`--wails-draggable`） |
| Vue `<Transition>` 生成的类名（如 `ep-fade-enter-active`、`save-pop`） | 名字由 `name="…"` 决定，**名字不能改**，样式内容可重写 |
| `.hljs*` | highlight.js 在运行时生成，只能覆盖样式 |
| `data-idx` / `data-*` 属性 | JS 逻辑依赖 |

## 6. 完成标准（每个组件都要满足）

- [ ] 该 SFC 的 `<style>` 中不再有硬编码色值（`#rrggbb`、`rgba(...)` 一律不得出现）
      —— **两处豁免**（都必须集中在标明来源的独立区块内，不得散落）：
      ① `.hljs-*` 语法高亮配色（引入自 highlight.js 的 GitHub 主题，属第三方视觉）；
      ② emoji 肤色数据（Fitzpatrick 1–6 的色值数组，属内容数据而非 UI 配色）。
- [ ] 只用第 2 节的 token；字号/圆角/动效均取自 token 表
- [ ] 深浅两套主题下都可读（`data-theme="dark|light"` 手动切换验证）
- [ ] 交互未回归：该视图的关键操作（搜索/选择/复制/开关/切换）行为与改造前一致
- [ ] 无新增控制台报错（Tailwind 未解析的类会在构建时暴露）
