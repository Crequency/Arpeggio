package config

import (
	"path/filepath"
	"testing"
)

func TestLooksLikeDevBinary(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"Arpeggio-dev.exe", true},
		{"Arpeggio-dev", true},
		{"arpeggio-DEV.EXE", true},
		{"Arpeggio.exe", false},
		{"Arpeggio", false},
		{"Arpeggio-developer.exe", false},
		{"my-dev-tool.exe", false},
	}
	for _, c := range cases {
		if got := looksLikeDevBinary(c.name); got != c.want {
			t.Errorf("looksLikeDevBinary(%q) = %v, want %v", c.name, got, c.want)
		}
	}
}

func TestIsDevEnvOverride(t *testing.T) {
	if !IsDev() {
		// 当前测试二进制名不含 -dev，默认应为生产模式。
		t.Log("baseline: production mode")
	}
	for _, v := range []string{"1", "true", "YES", " on "} {
		t.Setenv("ARPEGGIO_DEV", v)
		if !IsDev() {
			t.Fatalf("ARPEGGIO_DEV=%q should be dev", v)
		}
		if DataDirName() != DevAppName {
			t.Fatalf("ARPEGGIO_DEV=%q: DataDirName() = %q, want %q", v, DataDirName(), DevAppName)
		}
	}
	for _, v := range []string{"0", "false", "No", "off"} {
		t.Setenv("ARPEGGIO_DEV", v)
		if IsDev() {
			t.Fatalf("ARPEGGIO_DEV=%q should be production", v)
		}
		if DataDirName() != AppName {
			t.Fatalf("ARPEGGIO_DEV=%q: DataDirName() = %q, want %q", v, DataDirName(), AppName)
		}
	}
	// 无法识别的值回落到后续判定（测试进程名不含 -dev ⇒ 生产）。
	t.Setenv("ARPEGGIO_DEV", "maybe")
	if IsDev() {
		t.Fatal("unrecognized ARPEGGIO_DEV should fall through to auto detection")
	}
}

func TestDevModeFlag(t *testing.T) {
	t.Setenv("ARPEGGIO_DEV", "")
	old := devModeFlag
	devModeFlag = "true"
	t.Cleanup(func() { devModeFlag = old })

	if !IsDev() || DataDirName() != DevAppName {
		t.Fatal("ldflags-injected devModeFlag should switch to dev mode")
	}
}

func TestDisplayName(t *testing.T) {
	t.Setenv("ARPEGGIO_DEV", "1")
	if got, want := DisplayName(), AppName+" (dev)"; got != want {
		t.Fatalf("DisplayName() = %q, want %q", got, want)
	}
	t.Setenv("ARPEGGIO_DEV", "0")
	if got := DisplayName(); got != AppName {
		t.Fatalf("DisplayName() = %q, want %q", got, AppName)
	}
}

func TestDataRootUsesConfigDir(t *testing.T) {
	base := t.TempDir()
	t.Setenv("APPDATA", base)         // windows
	t.Setenv("XDG_CONFIG_HOME", base) // linux
	t.Setenv("HOME", base)            // unix fallback
	t.Setenv("ARPEGGIO_DEV", "1")

	// DataRoot 不创建目录，只解析路径；具体落在哪个基准目录由 os.UserConfigDir 决定，
	// 这里只断言末尾是开发目录名，避免把测试写死到某个平台的路径约定上。
	if got := DataRoot(); filepath.Base(got) != DevAppName {
		t.Fatalf("DataRoot() = %q, want basename %q", got, DevAppName)
	}
	if got := ProductionDataRoot(); filepath.Base(got) != AppName {
		t.Fatalf("ProductionDataRoot() = %q, want basename %q", got, AppName)
	}
	if got := ProductionSettingsPath(); filepath.Base(got) != "settings.json" {
		t.Fatalf("ProductionSettingsPath() = %q", got)
	}
}
