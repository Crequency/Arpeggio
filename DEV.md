# Arpeggio 开发指南

## 快速开始

```powershell
pwsh -File scripts/dev.ps1
```

脚本做的事：

1. 启动 **`vite build --watch`**（持续增量构建到 `frontend/dist`，**没有 dev server**）
2. 等首次构建完成
3. 启动 **`wails dev -assetdir ./frontend/dist`**（wails 用自己的 devserver 提供 dist，
   并在 dist 变化时自动刷新窗口）

热更新行为：

| 改动 | 生效方式 | 耗时 |
|---|---|---|
| `.vue` / `.ts` / `.css` | Vite 增量重建 dist → wails 自动刷新页面 | ~1–2 秒 |
| `.go` | wails 自动重编译并重启应用 | ~20 秒 |
| `wails.json` / 构建配置 | 需手动重启本脚本 | — |

退出：<kbd>Ctrl</kbd>+<kbd>C</kbd>，脚本会清理它启动的构建进程。

> 页面刷新是**整页刷新**而非 HMR 局部热更新——这是为了绕开下面这个问题所付的代价，
> 换来的是内存稳定（~550 MB）而不是每小时涨 20 GB。

## 为什么不用默认的 `wails dev` ← 必读

`wails dev` 默认通过 `wails.json` 的 `frontend:dev:watcher` 自己拉起 `npm run dev`，
让 WebView2 从 **Vite dev server** 加载前端。**该组合会内存失控**（2026-10-19 实测）：

| 场景 | 内存增长 | CPU |
|---|---|---|
| `wails dev` 拉起的 Vite dev server | **14~27 GB/小时** | ~2 核 |
| 同上 + `-noreload` | 24.76 GB/小时 | 1.86 核 |
| 同上 + `server.hmr=false` | 26.38 GB/小时 | 1.99 核 |
| 同上但 Vite 由脚本独立启动（非 wails 子进程） | 17.40 GB/小时 | 1.73 核 |
| 纯 Vite dev server（无 WebView2 加载） | 0.01 GB/小时 | 0 核 |
| 纯 Vite + 重放真实页面的全部 3022 个请求 | ~0 | 0.00 核 |
| **`vite build --watch`（本方案）** | **0.02 GB/小时** | **0.00 核** |

特征：**无任何外部输入、I/O 为 0、句柄与线程恒定，却稳定 2 核 + 内存线性上涨**
→ 判定为「wails dev + WebView2 加载 Vite dev server」组合下的上游异常状态，
与 Arpeggio 代码、Tailwind 配置无关。

已排除的嫌疑（均做过对照实验）：文件监视事件（30 秒 0 事件）、HTTP 请求
（3022 个集中在前 9 秒）、2988 个 emoji SVG 模块数量、Tailwind/CSS 重建、
HMR WebSocket、wails reload 机制、句柄/线程泄漏、I/O、stdin EOF。

因此 `wails.json` 配置为：

```jsonc
"frontend:dev:watcher": "",    // 不让 wails 启动任何前端 dev server
"frontend:dev:serverUrl": ""   // 不使用外部 dev server，走 wails 自己的 devserver
```

> 注意：`frontend:dev:serverUrl` **不能**是 `"auto"`——watcher 为空且 serverUrl 为
> `auto` 时 wails 会直接报错退出（`dev.go:122-124`）。

## 开发实例与生产实例共存

`wails dev` 的产物是 `Arpeggio-dev.exe`，安装版是 `Arpeggio.exe`。两者的**数据、
单实例锁、全局热键、开机自启项全部隔离**，可以同时跑着做对照（比如一边用安装版
记录剪贴板，一边在开发版上改 UI）：

| 资源 | 生产实例 | 开发实例 |
|---|---|---|
| 数据目录 | `%APPDATA%\Arpeggio` | `%APPDATA%\Arpeggio-dev` |
| 日志 | `<数据目录>\arpeggio*.log` | 各自目录，互不覆盖 |
| 单实例锁 | `%TEMP%\arpeggio.lock` | `%TEMP%\arpeggio-dev.lock` |
| 主热键 | 用户配置（默认 <kbd>Alt</kbd>+<kbd>`</kbd>） | 与生产冲突时自动加 <kbd>Shift</kbd> |
| 切分类热键 | <kbd>Alt</kbd>+<kbd>1..6</kbd> | <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>1..6</kbd> |
| 开机自启 | 写 `HKCU\...\Run\arpeggio` | **不写**（`SetAutoStart` 为 no-op） |
| 窗口标题 / 托盘提示 | `Arpeggio` | `Arpeggio (dev)` |
| 关于页版本 | `v0.1.2` | `v0.1.2-dev` |
| 更新检查 | 正常 | 跳过 |

> 热键必须隔离的原因：`RegisterHotKey`（Windows）/ `RegisterEventHotKey`（macOS）/
> `XGrabKey`（X11）对同一组合键都是**独占**的。两个实例抢同一个键时后启动的一方
> 注册失败，现象是"dev 里按热键没反应"，很容易被误判成 hotkey 功能坏了。

### 首次启动会继承生产配置

开发实例目录里没有 `settings.json` 时（第一次跑，或你手动删了它），会从生产实例
复制一份（顺带 `key.hex` 回退密钥）。**生产目录全程只读**，开发实例的任何改动都
不会写回生产，反之亦然；之后开发实例自己的配置不会被生产配置覆盖回去。

这也是验证"配置结构变化 → 迁移逻辑"的最短路径：让生产实例保留旧版本写下的
`settings.json`，开发实例启动时由 `settings.Open` 走一遍默认值合并 + 旧字段回填，
再用新版 UI 读写一遍。相关单测：`internal/settings/settings_test.go`、
`internal/config/config_test.go`。

想连历史数据库一起带过来（会复制 `arpeggio.db` 与 `images/`，属于敏感数据，
**默认不复制**）：

```powershell
$env:ARPEGGIO_DEV_COPY_DATA = '1'
pwsh -File scripts/dev.ps1
```

### 运行模式怎么判定

`config.IsDev()` 依次检查：

1. 环境变量 `ARPEGGIO_DEV`（`1/true/yes/on` 或 `0/false/no/off`）
2. 构建期 `-ldflags "-X github.com/Crequency/Arpeggio/internal/config.devModeFlag=1"`
3. 可执行文件名是否以 `-dev` 结尾（`wails dev` 产物固定如此）

`scripts/dev.ps1` 会显式设置 `ARPEGGIO_DEV=1`，所以就算直接手敲 `wails dev` 也能
正确识别。反过来，想用开发产物模拟生产环境（排查"只有安装版才复现"的问题）：

```powershell
$env:ARPEGGIO_DEV = '0'
.\build\bin\Arpeggio-dev.exe
```

此时它会用 `%APPDATA%\Arpeggio`（生产数据目录）并注册生产热键——**注意别和正在
运行的生产实例同时开**。

## 生产构建

```powershell
$env:GOTOOLCHAIN = 'go1.25.0'
wails build
```

产物：`build\bin\Arpeggio.exe`

> **构建环境约束**：Wails CLI v2.12.0 在 Go 1.27 下无法生成 bindings
> （`internal error: package "syscall" without types`），必须走 go.mod 声明的
> Go 1.25 线。CI 已固定 `go-version: '1.25'`。

## 内存看门狗

`scripts/dev.ps1` 默认每 20 秒检查一次构建进程，超过 1200 MB 会在终端告警：

```powershell
pwsh -File scripts/dev.ps1 -MemoryLimitMB 2000
```

## 本地日志

`.dev/`（已在 `.gitignore`）：

- `buildwatch.log` / `buildwatch.err.log` —— Vite 构建输出

## 图标与品牌资源

所有图标都由 `build/` 下的三份 SVG 生成，不再手工改位图：

| SVG | 用途 |
|---|---|
| `build/arpeggio-logo.svg` | 完整标志：蓝色圆角方块 + 三枚上行的连桁音符 |
| `build/arpeggio-mark.svg` | 纯剪影（无底板），用于 macOS 模板图 / 灰色托盘 |
| `build/arpeggio-mark-small.svg` | 小尺寸简化版（两枚音符），用于 ≤32px 的图标帧 |

改完 SVG 后重新生成全部位图：

```powershell
python scripts/gen-icons.py          # 需要 Inkscape 1.x（默认 C:\Program Files\Inkscape）
python scripts/gen-icons.py --check  # 只校验产物是否存在且尺寸正确
```

产物（全部入库，构建时直接使用）：

| 文件 | 用途 |
|---|---|
| `build/appicon.png` (1024) | Wails 应用图标源 |
| `build/appicon.src.png` (512) | macOS 彩色图标缩放源 |
| `build/windows/icon.ico` (16–256) | Windows exe 图标 |
| `frontend/public/appicon.png` (512) | 关于页图标 |
| `assets/images/icon.png` (512) | README 图标 |
| `internal/tray/icons/tray.png` (512) / `tray.ico` (16–256) | Windows 托盘 |
| `internal/tray/icons/tray-color.png` (44) | macOS 菜单栏（彩色） |
| `internal/tray/icons/tray-gray.png` / `tray-gray.ico` | 灰色托盘风格 |
| `internal/tray/icons/tray-template.png` (44) | macOS 模板图（黑色剪影，系统自动反色） |

> Emoji 资源同理：`frontend/src/assets/emoji-svg/`（2989 个 SVG）与
> `frontend/src/assets/emoji-sprite/`（6 张 webp + `build-meta.json`）都是**入库产物**，
> 构建时直接使用，不依赖任何外部下载。

## 已知待办

- 2988 个 emoji SVG 目前作为独立 ES 模块参与构建（生产构建时会打成 sprite）。
  它**不是**本次内存问题的原因，但迁移到 `public/` 可进一步缩短构建时间。
- 若未来升级到已修复该问题的 wails 版本，可恢复 `frontend:dev:watcher: "npm run dev"`
  以获得真正的 HMR（升级后请重新跑一次内存对照再切换）。

## 已知故障：窗口白屏（devserver 端口 34115 被占）

`wails dev` 的窗口通过 `http://localhost:34115` 加载页面，而这个端口由应用进程
自己绑定。若上一个开发实例/残留进程还没释放端口，新实例会出现：

```
ERR | listen tcp 127.0.0.1:34115: bind: Only one usage of each socket address
```

现象是**窗口一片空白**（看起来像前端编译失败，其实前端没问题）。

处理：<kbd>Ctrl</kbd>+<kbd>C</kbd> 退出后重跑脚本——`scripts/dev.ps1` 现在会在启动前
清理残留的 `Arpeggio-dev.exe` 与 `wails dev` 进程（只清开发实例，绝不动正在运行的
安装版 `Arpeggio.exe`）。仍然失败时确认没有别的程序占用 34115：

```powershell
Get-NetTCPConnection -LocalPort 34115 | Select-Object OwningProcess
```
