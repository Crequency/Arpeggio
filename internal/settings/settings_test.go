package settings

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"testing"
)

// 这一组测试锁定"配置结构变化时的迁移能力"：
// 开发实例会从生产实例复制 settings.json，旧版本写下的配置必须能被新版本正确解释。

func loadFrom(t *testing.T, body string) Settings {
	t.Helper()
	dir := t.TempDir()
	path := filepath.Join(dir, "settings.json")
	if err := os.WriteFile(path, []byte(body), 0o600); err != nil {
		t.Fatalf("write settings: %v", err)
	}
	s, err := Open(path)
	if err != nil {
		t.Fatalf("Open: %v", err)
	}
	return s.Get()
}

func TestOpenMissingFileWritesDefaults(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "settings.json")

	s, err := Open(path)
	if err != nil {
		t.Fatalf("Open: %v", err)
	}
	if got := s.Get(); !reflect.DeepEqual(got, Default()) {
		t.Fatalf("Get() = %+v, want defaults %+v", got, Default())
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("defaults should be persisted: %v", err)
	}
	var onDisk Settings
	if err := json.Unmarshal(data, &onDisk); err != nil {
		t.Fatalf("persisted settings is not valid json: %v", err)
	}
	if !reflect.DeepEqual(onDisk, Default()) {
		t.Fatalf("persisted settings = %+v, want %+v", onDisk, Default())
	}
}

// TestOpenLegacyConfigGetsNewFieldDefaults 模拟"旧版配置 + 新版程序"：
// 旧文件里没有的字段必须落回默认值，而不是变成零值。
func TestOpenLegacyConfigGetsNewFieldDefaults(t *testing.T) {
	// v0.1.0 时代的配置：没有 pasteTrigger / clearSearchOnShow / showTrayIcon /
	// tabHotkeysEnabled / emojiEnabled / extendedEmoji / cmdQ* 等后加字段。
	legacy := `{
  "hotkeyModifiers": ["alt"],
  "hotkeyKey": "` + "`" + `",
  "maxItems": 500,
  "maxDays": 7,
  "theme": "light",
  "language": "en",
  "autoPaste": false,
  "hideOnPaste": true,
  "windowPosition": "center",
  "scrollTopOnShow": false,
  "resetFilterOnShow": true
}`
	got := loadFrom(t, legacy)
	def := Default()

	// 用户显式配置的字段：原样保留。
	if got.MaxItems != 500 || got.MaxDays != 7 || got.Theme != "light" || got.Language != "en" {
		t.Fatalf("legacy explicit fields lost: %+v", got)
	}
	if got.ScrollTopOnShow {
		t.Fatal("scrollTopOnShow=false should survive migration")
	}
	// 已废弃但仍保留反序列化的字段：不能丢，否则用户回滚版本会觉得配置被重置。
	if got.AutoPaste || !got.HideOnPaste {
		t.Fatalf("deprecated fields must be preserved: autoPaste=%v hideOnPaste=%v", got.AutoPaste, got.HideOnPaste)
	}
	// 旧版没有的字段：取默认值。
	if got.PasteTrigger != "double" {
		t.Fatalf("PasteTrigger backfill failed: %q", got.PasteTrigger)
	}
	if got.CmdQBehavior != def.CmdQBehavior || got.CmdQConfirmWindow != def.CmdQConfirmWindow {
		t.Fatalf("CmdQ backfill failed: %q/%d", got.CmdQBehavior, got.CmdQConfirmWindow)
	}
	if !got.ClearSearchOnShow || !got.ShowTrayIcon || !got.TabHotkeysEnabled || !got.EmojiEnabled {
		t.Fatalf("new bool fields should fall back to defaults(true): %+v", got)
	}
	if got.ExtendedEmoji {
		t.Fatal("ExtendedEmoji should fall back to default false")
	}
}

// TestOpenExplicitFalseBeatsDefaultTrue 确认"缺字段取默认"与"显式 false"能区分开。
func TestOpenExplicitFalseBeatsDefaultTrue(t *testing.T) {
	got := loadFrom(t, `{"showTrayIcon": false, "emojiEnabled": false, "clearSearchOnShow": false}`)
	if got.ShowTrayIcon || got.EmojiEnabled || got.ClearSearchOnShow {
		t.Fatalf("explicit false should not be replaced by default true: %+v", got)
	}
}

// TestOpenZeroValuesAreBackfilled 处理"字段存在但是零值"的旧写法。
func TestOpenZeroValuesAreBackfilled(t *testing.T) {
	got := loadFrom(t, `{"pasteTrigger": "", "cmdQBehavior": "", "cmdQConfirmWindow": 0}`)
	if got.PasteTrigger != "double" {
		t.Fatalf("PasteTrigger = %q, want double", got.PasteTrigger)
	}
	if got.CmdQBehavior != "default" {
		t.Fatalf("CmdQBehavior = %q, want default", got.CmdQBehavior)
	}
	if got.CmdQConfirmWindow != 1500 {
		t.Fatalf("CmdQConfirmWindow = %d, want 1500", got.CmdQConfirmWindow)
	}
}

// TestOpenCorruptFileKeepsDefaultsWithoutOverwriting 损坏的配置文件只回退默认值，
// 不覆盖原文件——留给用户/诊断包保留现场。
func TestOpenCorruptFileKeepsDefaultsWithoutOverwriting(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "settings.json")
	const broken = `{"theme": "light",` // 截断
	if err := os.WriteFile(path, []byte(broken), 0o600); err != nil {
		t.Fatalf("write: %v", err)
	}
	s, err := Open(path)
	if err != nil {
		t.Fatalf("Open should not fail on corrupt file: %v", err)
	}
	if got := s.Get(); !reflect.DeepEqual(got, Default()) {
		t.Fatalf("corrupt file should fall back to defaults, got %+v", got)
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read back: %v", err)
	}
	if string(data) != broken {
		t.Fatalf("corrupt file must not be rewritten, got %q", data)
	}
}

// TestOpenIgnoresUnknownFields 反向兼容：新版本写下的多余字段不应让旧版本解析失败。
func TestOpenIgnoresUnknownFields(t *testing.T) {
	got := loadFrom(t, `{"theme": "dark", "someFutureField": 42, "nested": {"a": 1}}`)
	if got.Theme != "dark" {
		t.Fatalf("known field lost: %+v", got)
	}
}

// TestSetPersistsRoundTrip 确认写入后能从磁盘读回同样的值（迁移后再写回不会丢字段）。
func TestSetPersistsRoundTrip(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "settings.json")
	s, err := Open(path)
	if err != nil {
		t.Fatalf("Open: %v", err)
	}
	next := s.Get()
	next.Theme = "light"
	next.HotkeyModifiers = []string{"alt", "shift"}
	next.HotkeyKey = "`"
	next.MaxItems = 42
	if err := s.Set(next); err != nil {
		t.Fatalf("Set: %v", err)
	}

	again, err := Open(path)
	if err != nil {
		t.Fatalf("reopen: %v", err)
	}
	got := again.Get()
	if got.Theme != "light" || got.MaxItems != 42 || len(got.HotkeyModifiers) != 2 || got.HotkeyKey != "`" {
		t.Fatalf("round trip mismatch: %+v", got)
	}
}
