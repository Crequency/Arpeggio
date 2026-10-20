package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/Crequency/Arpeggio/internal/config"
	"github.com/Crequency/Arpeggio/internal/settings"
)

func writeTestFile(path, content string) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	return os.WriteFile(path, []byte(content), 0o600)
}

func TestNormalizeMods(t *testing.T) {
	cases := []struct {
		in   []string
		want []string
	}{
		{[]string{"ALT", " alt", "Shift"}, []string{"alt", "shift"}},
		{[]string{"ctrl", "", "  "}, []string{"ctrl"}},
		{nil, []string{}},
	}
	for _, c := range cases {
		if got := normalizeMods(c.in); !reflect.DeepEqual(got, c.want) {
			t.Errorf("normalizeMods(%v) = %v, want %v", c.in, got, c.want)
		}
	}
}

func TestHotkeyEqual(t *testing.T) {
	tests := []struct {
		name      string
		aMods     []string
		aKey      string
		bMods     []string
		bKey      string
		wantEqual bool
	}{
		{"同键同修饰", []string{"alt"}, "`", []string{"alt"}, "`", true},
		{"修饰键顺序无关", []string{"alt", "shift"}, "`", []string{"shift", "alt"}, "`", true},
		{"修饰键大小写无关", []string{"ALT", "Shift"}, "`", []string{"alt", "shift"}, "`", true},
		{"主键大小写无关", []string{"alt"}, "A", []string{"alt"}, "a", true},
		{"缺一个修饰键", []string{"alt"}, "`", []string{"alt", "shift"}, "`", false},
		{"主键不同", []string{"alt"}, "`", []string{"alt"}, "space", false},
	}
	for _, c := range tests {
		if got := hotkeyEqual(c.aMods, c.aKey, c.bMods, c.bKey); got != c.wantEqual {
			t.Errorf("%s: hotkeyEqual = %v, want %v", c.name, got, c.wantEqual)
		}
	}
}

func TestShiftHotkey(t *testing.T) {
	// 优先加 shift；已占则加 alt，再加 ctrl。
	cases := []struct {
		mods     []string
		wantAdd  string
		wantDiff bool
	}{
		{[]string{"alt"}, "shift", true},
		{[]string{"alt", "shift"}, "alt", true},
		{[]string{"shift"}, "alt", true},
		{[]string{"alt", "shift", "ctrl"}, "", false}, // 无修饰键可加：原样返回
	}
	for _, c := range cases {
		gotMods, gotKey := shiftHotkey(c.mods, "`")
		if gotKey != "`" {
			t.Fatalf("shiftHotkey(%v) changed key to %q", c.mods, gotKey)
		}
		if !c.wantDiff {
			if !hotkeyEqual(gotMods, gotKey, c.mods, "`") {
				t.Fatalf("shiftHotkey(%v) should return input when no modifier is free, got %v", c.mods, gotMods)
			}
			continue
		}
		if hotkeyEqual(gotMods, gotKey, c.mods, "`") {
			t.Fatalf("shiftHotkey(%v) returned an unchanged binding", c.mods)
		}
		found := false
		for _, m := range gotMods {
			if m == c.wantAdd {
				found = true
			}
		}
		if !found {
			t.Fatalf("shiftHotkey(%v) = %v, want it to add %q", c.mods, gotMods, c.wantAdd)
		}
	}
}

func TestShiftHotkeyDedupesExistingModifier(t *testing.T) {
	// 输入里已有 alt（大小写/重复混写）时不能加出两个 alt。
	gotMods, _ := shiftHotkey([]string{"ALT", "alt"}, "`")
	count := 0
	for _, m := range gotMods {
		if m == "alt" {
			count++
		}
	}
	if count != 1 {
		t.Fatalf("modifiers not deduped: %v", gotMods)
	}
}

func TestFormatHotkey(t *testing.T) {
	if got := formatHotkey([]string{"ALT", "shift"}, "`"); got != "alt+shift+`" {
		t.Fatalf("formatHotkey = %q", got)
	}
	if got := formatHotkey(nil, "space"); got != "space" {
		t.Fatalf("formatHotkey with no modifiers = %q", got)
	}
}

func TestBuildMode(t *testing.T) {
	t.Setenv("ARPEGGIO_DEV", "1")
	if got := buildMode(); got != "dev" {
		t.Fatalf("buildMode = %q, want dev", got)
	}
	t.Setenv("ARPEGGIO_DEV", "0")
	if got := buildMode(); got != "production" {
		t.Fatalf("buildMode = %q, want production", got)
	}
}

// TestReadSettingsFileFallsBackToDefaults 确认"生产实例还没跑过 / 配置损坏"时
// 热键比较不会 panic，且以默认值为基准。
func TestReadSettingsFileFallsBackToDefaults(t *testing.T) {
	def := settings.Default()

	if got := readSettingsFile(""); !reflect.DeepEqual(got, def) {
		t.Fatalf("missing path should fall back to defaults, got %+v", got)
	}

	dir := t.TempDir()
	bad := filepath.Join(dir, "settings.json")
	if err := writeTestFile(bad, "{not json"); err != nil {
		t.Fatalf("write: %v", err)
	}
	if got := readSettingsFile(bad); !reflect.DeepEqual(got, def) {
		t.Fatalf("corrupt settings should fall back to defaults, got %+v", got)
	}

	good := filepath.Join(dir, "good.json")
	if err := writeTestFile(good, `{"hotkeyModifiers":["ctrl"],"hotkeyKey":"space"}`); err != nil {
		t.Fatalf("write: %v", err)
	}
	got := readSettingsFile(good)
	if !reflect.DeepEqual(got.HotkeyModifiers, []string{"ctrl"}) || got.HotkeyKey != "space" {
		t.Fatalf("unexpected settings: %+v", got)
	}
	// 缺省字段仍按默认值补齐——这正是开发实例能"用旧配置验证迁移"的前提。
	if got.MaxItems != def.MaxItems || got.PasteTrigger != def.PasteTrigger {
		t.Fatalf("missing fields should use defaults, got %+v", got)
	}
}

// TestDevAndProductionPathsDiffer 保证开发实例的配置与生产实例永远落在不同文件上。
func TestDevAndProductionPathsDiffer(t *testing.T) {
	t.Setenv("ARPEGGIO_DEV", "1")
	if filepath.Base(config.ProductionDataRoot()) != config.AppName {
		t.Fatalf("production data root = %s", config.ProductionDataRoot())
	}
	if config.ProductionDataRoot() == config.DataRoot() {
		t.Fatalf("production and dev data roots must differ: %s", config.DataRoot())
	}
	if config.ProductionSettingsPath() == filepath.Join(config.DataRoot(), "settings.json") {
		t.Fatal("production settings path must differ from the dev instance's settings path")
	}
}
