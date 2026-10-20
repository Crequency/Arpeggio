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

## 已知待办

- 2988 个 emoji SVG 目前作为独立 ES 模块参与构建（生产构建时会打成 sprite）。
  它**不是**本次内存问题的原因，但迁移到 `public/` 可进一步缩短构建时间。
- 若未来升级到已修复该问题的 wails 版本，可恢复 `frontend:dev:watcher: "npm run dev"`
  以获得真正的 HMR（升级后请重新跑一次内存对照再切换）。
