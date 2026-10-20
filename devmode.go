package main

import (
	"encoding/json"
	"os"
	"sort"
	"strings"

	"github.com/Crequency/Arpeggio/internal/config"
	"github.com/Crequency/Arpeggio/internal/settings"
)

// 开发实例的运行期隔离策略。
//
// 数据目录、单实例锁、开机自启项分别在 internal/config、internal/appguard 里按
// 运行模式分流；本文件只处理"两个实例同时活着才会撞车"的东西：全局热键。
//
// 为什么热键必须隔离：Windows 的 RegisterHotKey、macOS 的 RegisterEventHotKey、
// X11 的 XGrabKey 对同一个组合键都是独占的。开发实例如果沿用了生产实例的热键
// （默认 Alt+`），后启动的一方注册失败——表现就是"dev 里按热键毫无反应"，
// 而且失败信息只在日志里，很容易被误判成热键功能坏了。

// applyDevHotkeyIsolation 在开发实例里把与生产实例相同的主热键改成"加修饰键"的变体。
//
// 只在 dev 模式下生效；只在两个实例的热键确实相同时才改写（改写结果会持久化到
// 开发实例自己的 settings.json，之后用户在 dev 里改过热键就不再干预）。
// 返回是否发生了改写。
func (a *App) applyDevHotkeyIsolation() bool {
	if !config.IsDev() || a.settings == nil {
		return false
	}
	cur := a.settings.Get()
	prod := readSettingsFile(config.ProductionSettingsPath())
	if !hotkeyEqual(cur.HotkeyModifiers, cur.HotkeyKey, prod.HotkeyModifiers, prod.HotkeyKey) {
		return false
	}
	mods, key := shiftHotkey(cur.HotkeyModifiers, cur.HotkeyKey)
	if hotkeyEqual(mods, key, cur.HotkeyModifiers, cur.HotkeyKey) {
		// 能加的修饰键都占满了，没法再错开。
		a.log.Warn("dev mode: cannot isolate hotkey from production instance",
			"hotkey", formatHotkey(cur.HotkeyModifiers, cur.HotkeyKey))
		return false
	}

	next := cur
	next.HotkeyModifiers = mods
	next.HotkeyKey = key
	if err := a.settings.Set(next); err != nil {
		a.log.Warn("dev mode: persist isolated hotkey failed", "err", err)
		return false
	}
	a.log.Info("dev mode: hotkey isolated from production instance",
		"prod", formatHotkey(cur.HotkeyModifiers, cur.HotkeyKey),
		"dev", formatHotkey(mods, key))
	return true
}

// readSettingsFile 读取指定 settings.json 并按 settings.Open 相同的规则合并默认值；
// 读不到或解析失败时返回默认设置（用于"生产实例还没跑过"或文件损坏的情形）。
func readSettingsFile(path string) settings.Settings {
	merged := settings.Default()
	data, err := os.ReadFile(path)
	if err != nil {
		return merged
	}
	if err := json.Unmarshal(data, &merged); err != nil {
		return settings.Default()
	}
	return merged
}

// hotkeyEqual 比较两个热键绑定：修饰键顺序、大小写不敏感，主键大小写不敏感。
func hotkeyEqual(modsA []string, keyA string, modsB []string, keyB string) bool {
	if !strings.EqualFold(strings.TrimSpace(keyA), strings.TrimSpace(keyB)) {
		return false
	}
	a, b := normalizeMods(modsA), normalizeMods(modsB)
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

// normalizeMods 把修饰键规整为小写、去空、去重、排序后的切片。
func normalizeMods(mods []string) []string {
	seen := make(map[string]bool, len(mods))
	out := make([]string, 0, len(mods))
	for _, m := range mods {
		m = strings.ToLower(strings.TrimSpace(m))
		if m == "" || seen[m] {
			continue
		}
		seen[m] = true
		out = append(out, m)
	}
	sort.Strings(out)
	return out
}

// shiftHotkey 返回"再加一个修饰键"的热键变体：优先 shift，其次 alt，最后 ctrl。
// 三个都已被占用时原样返回（保证返回值可能与入参相同，调用方需自行判断）。
func shiftHotkey(mods []string, key string) ([]string, string) {
	norm := normalizeMods(mods)
	have := make(map[string]bool, len(norm))
	for _, m := range norm {
		have[m] = true
	}
	for _, cand := range []string{"shift", "alt", "ctrl"} {
		if !have[cand] {
			return append(norm, cand), key
		}
	}
	return mods, key
}

// buildMode 返回诊断包/日志里使用的构建模式标识。
func buildMode() string {
	if config.IsDev() {
		return "dev"
	}
	return "production"
}

// formatHotkey 把绑定格式化成 "alt+shift+`" 形式，便于日志阅读。
func formatHotkey(mods []string, key string) string {
	norm := normalizeMods(mods)
	if key == "" {
		return strings.Join(norm, "+")
	}
	return strings.Join(append(norm, key), "+")
}
