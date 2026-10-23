## Arpeggio v0.1.2

v0.1.1 之后的第二个版本，主题是**去上游化与品牌重制**：项目不再引用也不依赖任何
上游项目的名字、地址与资源，标识、图标与文档全部换成 Arpeggio 自己的。

### 🎨 品牌与标识

- 全新标识：**三枚上行的连桁音符**（琶音 = 和弦音依次奏出），蓝色圆角方块 + 白色音符，
  另有纯剪影版与 ≤32px 的简化版（两枚音符）
- 图标体系全部重绘并纳入源码管理：`build/arpeggio-logo.svg`、`arpeggio-mark.svg`、
  `arpeggio-mark-small.svg`，由 `scripts/gen-icons.py` 一次生成 appicon / exe 图标 /
  Windows 托盘 / macOS 彩色·灰色·模板图标（自写 ICO 打包，16·32px 用简化版母版）
- 关于页、安装包、托盘、README 的图标同步更新

### 🧹 去上游化

- 抹除全部上游品牌引用：README 徽章与链接、`wails.json` 作者/公司/版权/官网、LICENSE、
  `config.Website`、`updater.Repo`（→ `Crequency/Arpeggio`）、Emoji 的 localStorage 前缀、
  数据导出文件名前缀
- macOS 侧 Objective-C/C 符号 `GoPaste*` → `Arpeggio*`，日志前缀同步
- 开机自启项名 `gopaste` → `arpeggio`（Windows Run 值 / LaunchAgents / autostart desktop）
- 删除旧品牌兼容逻辑：GoPaste → Arpeggio 数据目录迁移、legacy keyring 服务名回退、
  诊断包中的旧日志名与旧目录收集
- 删除失联的上游工具引用：npm script `build:emoji`（其生成器从未随仓库迁入）
- 资源改名：`assets/images/gopaste_emoji.png` → `emoji-picker.png`

### ✨ 新特性

- 开发实例与生产实例共存：`wails dev` 产物与安装版使用各自的数据目录
  （`Arpeggio` / `Arpeggio-dev`）、单实例锁、全局热键与开机自启项；开发实例首次启动
  从生产实例复制配置（生产目录只读），并且在关于页/窗口标题/托盘提示中标注 `(dev)`
- 版本号自检：`internal/updater/version_test.go` 在 `go test ./...` 时强制
  `wails.json`、`updater.Version`、`frontend/package.json` 三处版本一致且为 X.Y.Z

### 🐛 修复

- Windows exe 文件属性为空：`build/windows/info.json` 的版本信息资源语言块从 `"0000"`
  （中性）改为 `"0409"`，并补 `product_version` / `FileVersion` / `OriginalFilename`
- 构建产物不再入库：`frontend/package.json.md5`、`build/windows/installer/wails_tools.nsh`
  （后者每次 `-nsis` 构建都会被内嵌模板覆盖渲染，入库会把版本号写死）

### ⚠️ 升级须知

- **安装目录变化**：公司名已从上游作者改为 `Dynesshely`，新版安装到
  `%ProgramFiles%\Dynesshely\Arpeggio`。升级前请先卸载旧版
  （`%ProgramFiles%\<旧公司名>\Arpeggio\uninstall.exe`），两者不会自动互相覆盖。
- **数据目录不变**：仍是 `%APPDATA%\Arpeggio`（Windows）/ `~/Library/Application Support/Arpeggio`
  （macOS）/ `~/.config/Arpeggio`（Linux），卸载旧版不会删除数据。
- **不再自动迁移旧品牌目录**：若机器上还留着更早版本写下的旧品牌数据目录，请自行备份后
  合并，程序不会再自动读取它。

### 🖥️ 安装包

- Windows x64：`Arpeggio_0.1.2_windows_x64-setup.exe`（安装版）
  / `Arpeggio_0.1.2_windows_x64-portable.exe`（免安装）
- 安装包未做代码签名，首次运行可能触发 SmartScreen 提示
