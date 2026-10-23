package appguard

import "github.com/Crequency/Arpeggio/internal/config"

// 开机自启 API（跨平台，由平台相关文件提供具体实现）：
//   - autostart_windows.go  写入 HKCU\Software\Microsoft\Windows\CurrentVersion\Run（纯 Go，无 cgo）
//   - autostart_unix.go     使用 github.com/emersion/go-autostart
//                           ·macOS: ~/Library/LaunchAgents/arpeggio.plist
//                           ·Linux: ~/.config/autostart/arpeggio.desktop
//
// 启动时附加 --silent-start 参数，配合 main.go 中的静默启动逻辑，
// 开机自启时不会直接弹出窗口，仅加载到后台。
//
// 开发实例（`wails dev`）不参与自启：自启项的路径属于生产实例，
// 一旦被开发实例改写成 build/bin/Arpeggio-dev.exe，装机的生产实例开机就不再启动，
// 而且临时目录里的 dev 产物被清理后该自启项还会变成僵尸项。所以 dev 下
// SetAutoStart 一律是 no-op（见下），设置项保留但不会落盘到系统。

const (
	autostartName        = "arpeggio"
	autostartDisplayName = "Arpeggio"
	autostartSilentArg   = "--silent-start"
)

// IsAutoStartEnabled 返回当前是否已配置开机自启。
//
// 开发实例读的仍是系统里那唯一一条自启项（生产实例写的），
// 这样设置页显示的状态与系统真实状态一致。
func IsAutoStartEnabled() bool {
	return platformIsAutoStartEnabled()
}

// SetAutoStart 切换开机自启设置。enabled=true 启用，false 禁用。
//
// 开发实例直接返回 nil 且不做任何改动：开发实例不允许影响生产实例的开机自启。
func SetAutoStart(enabled bool) error {
	if config.IsDev() {
		return nil
	}
	if enabled {
		if platformIsAutoStartEnabled() {
			return nil
		}
		return platformEnableAutoStart()
	}
	if !platformIsAutoStartEnabled() {
		return nil
	}
	return platformDisableAutoStart()
}
