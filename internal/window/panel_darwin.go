//go:build darwin

package window

/*
#cgo CFLAGS: -x objective-c -fobjc-arc
#cgo LDFLAGS: -framework Cocoa -framework UniformTypeIdentifiers

#include <stdlib.h>   // for free()

extern void ArpeggioConvertToNonactivatingPanel(const char *title);
extern void ArpeggioOrderOut(const char *title);
extern void ArpeggioOrderFront(const char *title);
extern void ArpeggioResignKey(const char *title);
extern int ArpeggioIsWindowKey(const char *title);
extern void ArpeggioActivateForDialog(void);
extern void ArpeggioDeactivateAfterDialog(void);
extern char *ArpeggioSaveFileDialog(const char *title, const char *defaultName);
*/
import "C"

import "unsafe"

// ConvertToNonactivatingPanel 把 title 指定的 NSWindow 改造成
// NSPanel + NSWindowStyleMaskNonactivatingPanel。调用一次即可，内部幂等。
//
// 必须在 Wails 窗口已创建之后调用（OnStartup 里就已经可以拿到）。
// 见 panel_darwin.m 顶部注释了解为什么要这么做。
func ConvertToNonactivatingPanel(title string) {
	ct := C.CString(title)
	defer C.free(unsafe.Pointer(ct))
	C.ArpeggioConvertToNonactivatingPanel(ct)
}

// OrderOut 以面板化的方式隐藏主窗口（orderOut:）。
// 与 Wails 的 WindowHide 不同：不触发 [NSApp hide] / applicationShould…
// 回调，也不影响当前 active app。NonactivatingPanel 必须用这个。
func OrderOut(title string) {
	ct := C.CString(title)
	defer C.free(unsafe.Pointer(ct))
	C.ArpeggioOrderOut(ct)
}

// OrderFront 以面板化的方式显示主窗口（orderFrontRegardless + makeKeyWindow）。
// 不会调 activateIgnoringOtherApps:，所以下层 app 的 active 状态不受影响。
func OrderFront(title string) {
	ct := C.CString(title)
	defer C.free(unsafe.Pointer(ct))
	C.ArpeggioOrderFront(ct)
}

// ResignKey 让面板交还键盘输入给下面的 active app。粘贴前调用，
// 使 Cmd+V 能被目标应用收到。
func ResignKey(title string) {
	ct := C.CString(title)
	defer C.free(unsafe.Pointer(ct))
	C.ArpeggioResignKey(ct)
}

// IsWindowKey 检查指定 title 的窗口当前是否是 keyWindow。
// 若返回 true，说明用户正在与 Arpeggio 面板交互，
// 此时全局热键不应再触发（避免与前端输入法组合冲突）。
func IsWindowKey(title string) bool {
	ct := C.CString(title)
	defer C.free(unsafe.Pointer(ct))
	return C.ArpeggioIsWindowKey(ct) != 0
}

// ActivateForDialog 在弹出系统对话框（SaveFileDialog 等）前调用。
// NonactivatingPanel 不是 active app，系统对话框需要 active app 才能正常显示。
// 临时调用 activateIgnoringOtherApps: 让 Arpeggio 成为前台应用。
func ActivateForDialog() {
	C.ArpeggioActivateForDialog()
}

// DeactivateAfterDialog 对话框关闭后调用，恢复 NonactivatingPanel 的非激活状态。
func DeactivateAfterDialog() {
	C.ArpeggioDeactivateAfterDialog()
}

// SaveFileDialog 在主线程原子执行"激活 → NSSavePanel → 恢复"。
// 返回用户选择的路径，取消返回空字符串。
func SaveFileDialog(title, defaultName string) string {
	ct := C.CString(title)
	cn := C.CString(defaultName)
	defer C.free(unsafe.Pointer(ct))
	defer C.free(unsafe.Pointer(cn))
	result := C.ArpeggioSaveFileDialog(ct, cn)
	if result == nil {
		return ""
	}
	defer C.free(unsafe.Pointer(result))
	return C.GoString(result)
}
