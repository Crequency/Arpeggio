package config

import (
	"os"
	"path/filepath"
	"strings"
)

// 开发实例隔离。
//
// 背景：`wails dev` 的产物固定叫 <outputfilename>-dev[.exe]，与安装版
// （Arpeggio.exe）是两个不同路径的进程。改名前它们共用一个数据目录、
// 一个单实例锁、一个全局热键，结果是谁后启动谁抢不到锁/热键，而且开发
// 实例一改设置就把生产实例的配置覆盖掉。
//
// 现在按"运行模式"分流：
//
//	        数据目录             单实例锁              全局热键         自启项
//	生产  %APPDATA%\Arpeggio     %TEMP%\arpeggio.lock   用户配置原值     HKCU Run: arpeggio
//	开发  %APPDATA%\Arpeggio-dev %TEMP%\arpeggio-dev.lock 用户配置 +Shift  不写（跳过）
//
// 开发实例首次启动时会从生产实例复制一份 settings.json（见 seedDevData），
// 这样"配置结构变化 → 迁移逻辑"这条路径可以用真实配置来验证。
// 生产目录全程只读，开发实例绝不写它。

// DevAppName 是开发实例的数据目录名，与生产实例的 AppName 完全隔离。
const DevAppName = AppName + "-dev"

// devModeFlag 允许构建期强制指定运行模式：
//
//	wails dev -ldflags "-X github.com/Crequency/Arpeggio/internal/config.devModeFlag=1"
//
// scripts/dev.ps1 会注入它；不注入也能识别（见 IsDev 的判定顺序）。
var devModeFlag = ""

// IsDev 报告当前进程是否为开发实例。判定顺序（先命中者胜）：
//
//  1. 环境变量 ARPEGGIO_DEV（1/true/yes/on 或 0/false/no/off）—— 显式覆盖，
//     方便脚本、单元测试和手工实验；
//  2. 构建期 ldflags 注入的 devModeFlag；
//  3. 可执行文件名以 -dev 结尾 —— `wails dev` 的产物固定是
//     <wails.json:outputfilename>-dev[.exe]，所以直接手敲 `wails dev` 也能识别。
func IsDev() bool {
	if v, ok := parseBool(os.Getenv("ARPEGGIO_DEV")); ok {
		return v
	}
	if v, ok := parseBool(devModeFlag); ok {
		return v
	}
	exe, err := os.Executable()
	if err != nil {
		return false
	}
	return looksLikeDevBinary(filepath.Base(exe))
}

// DataDirName 返回当前实例使用的数据目录名（Arpeggio / Arpeggio-dev）。
func DataDirName() string {
	if IsDev() {
		return DevAppName
	}
	return AppName
}

// DisplayName 返回面向用户的实例名：生产实例 "Arpeggio"，开发实例 "Arpeggio (dev)"。
// 用于窗口标题与菜单栏/托盘提示，避免两个实例同时开着时认不出哪个是哪个。
func DisplayName() string {
	if IsDev() {
		return AppName + " (dev)"
	}
	return AppName
}

// DataRoot 返回当前实例的数据目录绝对路径（不创建任何目录）。
//
// 主要给 main / logger 这类"在 ResolvePaths 之前就要落日志"的早期代码用：
// 此前它们直接拼 os.UserConfigDir() + AppName，会把开发实例的 panic 栈写进
// 生产实例的日志文件里。
func DataRoot() string {
	base, prefix, err := configBaseDir()
	if err != nil {
		return os.TempDir()
	}
	return filepath.Join(base, prefix+DataDirName())
}

// ProductionDataRoot 返回生产实例的数据目录（开发实例需要对比/继承它时用）。
// 与当前进程是不是开发实例无关。
func ProductionDataRoot() string {
	base, prefix, err := configBaseDir()
	if err != nil {
		return os.TempDir()
	}
	return filepath.Join(base, prefix+AppName)
}

// ProductionSettingsPath 返回生产实例 settings.json 的路径。
func ProductionSettingsPath() string {
	return filepath.Join(ProductionDataRoot(), "settings.json")
}

// seedDevData 让开发实例首次启动时继承生产实例的配置。
//
// 语义边界（修改前请三思）：
//   - 生产目录只读：这里只做 Read/Stat，绝不写、绝不删生产实例的任何文件；
//   - 只在开发实例的 settings.json 不存在时播种（首次启动，或你手动删掉它），
//     之后开发实例自己的改动不会被生产配置覆盖；
//   - 复制用 O_EXCL，目标已存在则跳过；
//   - 默认只复制配置（settings.json）与可能存在的回退密钥文件 key.hex；
//     数据库与图片属于隐私数据，只有显式设置 ARPEGGIO_DEV_COPY_DATA=1 才复制；
//   - 任何失败静默返回，绝不阻断启动（与 migrateLegacyData 的约定一致）。
func seedDevData(baseDir, prefix, devRoot string) {
	prodRoot := filepath.Join(baseDir, prefix+AppName)
	if fi, err := os.Stat(prodRoot); err != nil || !fi.IsDir() {
		return
	}
	if _, err := os.Stat(filepath.Join(devRoot, "settings.json")); err == nil {
		return
	}
	if err := os.MkdirAll(devRoot, 0o700); err != nil {
		return
	}

	copyFileIfAbsent(filepath.Join(prodRoot, "settings.json"), filepath.Join(devRoot, "settings.json"))
	// key.hex 是 Keychain 不可用时的回退密钥；一起带过来，开发实例才解得开
	// 生产实例写过的数据（同一台机器上两者共用同一个系统钥匙串条目）。
	copyFileIfAbsent(filepath.Join(prodRoot, "key.hex"), filepath.Join(devRoot, "key.hex"))

	if !devCopyDataEnabled() {
		return
	}
	copyFileIfAbsent(filepath.Join(prodRoot, "arpeggio.db"), filepath.Join(devRoot, "arpeggio.db"))
	copyDirIfAbsent(filepath.Join(prodRoot, "images"), filepath.Join(devRoot, "images"))
}

// devCopyDataEnabled 报告是否把生产实例的数据库与图片也复制给开发实例。
// 默认关闭：剪贴板历史属于敏感数据，不该在开发实例里凭空多出一份。
func devCopyDataEnabled() bool {
	v, _ := parseBool(os.Getenv("ARPEGGIO_DEV_COPY_DATA"))
	return v
}

// parseBool 解析布尔风格的配置值；无法识别或为空返回 ok=false。
func parseBool(s string) (value bool, ok bool) {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "1", "true", "yes", "on":
		return true, true
	case "0", "false", "no", "off":
		return false, true
	}
	return false, false
}

// looksLikeDevBinary 判断可执行文件名是否属于开发实例（...-dev / ...-dev.exe）。
func looksLikeDevBinary(name string) bool {
	name = strings.ToLower(name)
	name = strings.TrimSuffix(name, ".exe")
	return strings.HasSuffix(name, "-dev")
}
