package config

import (
	"os"
	"path/filepath"
	"testing"
)

// writeFile 写测试文件，目录不存在时自动创建。
func writeFile(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		t.Fatalf("mkdir %s: %v", filepath.Dir(path), err)
	}
	if err := os.WriteFile(path, []byte(content), 0o600); err != nil {
		t.Fatalf("write %s: %v", path, err)
	}
}

// snapshot 记录目录下所有文件的内容，用于断言"生产目录没被写过"。
func snapshot(t *testing.T, root string) map[string]string {
	t.Helper()
	out := map[string]string{}
	err := filepath.Walk(root, func(path string, info os.FileInfo, err error) error {
		if err != nil {
			return err
		}
		if info.IsDir() {
			return nil
		}
		rel, relErr := filepath.Rel(root, path)
		if relErr != nil {
			return relErr
		}
		data, readErr := os.ReadFile(path)
		if readErr != nil {
			return readErr
		}
		out[rel] = string(data)
		return nil
	})
	if err != nil && !os.IsNotExist(err) {
		t.Fatalf("snapshot %s: %v", root, err)
	}
	return out
}

func assertSnapshotEqual(t *testing.T, want, got map[string]string) {
	t.Helper()
	if len(want) != len(got) {
		t.Fatalf("file set changed: want %d files %v, got %d files %v", len(want), want, len(got), got)
	}
	for k, v := range want {
		if got[k] != v {
			t.Fatalf("file %q content changed: want %q, got %q", k, v, got[k])
		}
	}
}

func TestResolvePathsAtProduction(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "0")

	p, err := resolvePathsAt(base, "")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	wantRoot := filepath.Join(base, AppName)
	if p.Root != wantRoot {
		t.Fatalf("Root = %q, want %q", p.Root, wantRoot)
	}
	for _, d := range []string{p.Root, p.Images} {
		if fi, err := os.Stat(d); err != nil || !fi.IsDir() {
			t.Fatalf("directory %q not created: %v", d, err)
		}
	}
	if p.DB != filepath.Join(wantRoot, "arpeggio.db") ||
		p.Settings != filepath.Join(wantRoot, "settings.json") ||
		p.Key != filepath.Join(wantRoot, "key.hex") {
		t.Fatalf("unexpected paths: %+v", p)
	}
}

func TestResolvePathsAtProductionMigratesLegacyBrand(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "0")

	legacy := filepath.Join(base, legacyAppName)
	writeFile(t, filepath.Join(legacy, legacyDBName), "legacy-db")
	writeFile(t, filepath.Join(legacy, "settings.json"), `{"theme":"light"}`)
	writeFile(t, filepath.Join(legacy, "images", "a.png"), "png")

	p, err := resolvePathsAt(base, "")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	if got, _ := os.ReadFile(p.DB); string(got) != "legacy-db" {
		t.Fatalf("legacy db not migrated, got %q", got)
	}
	if got, _ := os.ReadFile(filepath.Join(p.Images, "a.png")); string(got) != "png" {
		t.Fatalf("legacy image not migrated, got %q", got)
	}
	// 旧目录必须原样保留，作为可回滚备份。
	if _, err := os.Stat(filepath.Join(legacy, legacyDBName)); err != nil {
		t.Fatalf("legacy dir must stay intact: %v", err)
	}
}

func TestResolvePathsAtDevSeedsSettingsOnly(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "1")
	t.Setenv("ARPEGGIO_DEV_COPY_DATA", "")

	prod := filepath.Join(base, AppName)
	writeFile(t, filepath.Join(prod, "settings.json"), `{"theme":"light","hotkeyKey":"`+"`"+`"}`)
	writeFile(t, filepath.Join(prod, "arpeggio.db"), "prod-db")
	writeFile(t, filepath.Join(prod, "key.hex"), "prod-key")
	writeFile(t, filepath.Join(prod, "images", "a.png"), "png")
	writeFile(t, filepath.Join(prod, "arpeggio.log"), "prod-log")
	before := snapshot(t, prod)

	p, err := resolvePathsAt(base, "")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	wantRoot := filepath.Join(base, DevAppName)
	if p.Root != wantRoot {
		t.Fatalf("Root = %q, want %q", p.Root, wantRoot)
	}

	// 配置与回退密钥被继承。
	if got, _ := os.ReadFile(p.Settings); string(got) != `{"theme":"light","hotkeyKey":"`+"`"+`"}` {
		t.Fatalf("settings not seeded, got %q", got)
	}
	if got, _ := os.ReadFile(p.Key); string(got) != "prod-key" {
		t.Fatalf("key.hex not seeded, got %q", got)
	}
	// 数据库与图片属于隐私数据，默认不复制。
	if _, err := os.Stat(p.DB); !os.IsNotExist(err) {
		t.Fatalf("dev db must not be copied by default (err=%v)", err)
	}
	if _, err := os.Stat(filepath.Join(p.Images, "a.png")); !os.IsNotExist(err) {
		t.Fatalf("dev images must not be copied by default (err=%v)", err)
	}

	// 生产目录一个字节都不能变。
	assertSnapshotEqual(t, before, snapshot(t, prod))
}

func TestResolvePathsAtDevSeedCopyData(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "1")
	t.Setenv("ARPEGGIO_DEV_COPY_DATA", "1")

	prod := filepath.Join(base, AppName)
	writeFile(t, filepath.Join(prod, "settings.json"), `{"theme":"dark"}`)
	writeFile(t, filepath.Join(prod, "arpeggio.db"), "prod-db")
	writeFile(t, filepath.Join(prod, "images", "a.png"), "png")
	before := snapshot(t, prod)

	p, err := resolvePathsAt(base, "")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	if got, _ := os.ReadFile(p.DB); string(got) != "prod-db" {
		t.Fatalf("db not copied with ARPEGGIO_DEV_COPY_DATA=1, got %q", got)
	}
	if got, _ := os.ReadFile(filepath.Join(p.Images, "a.png")); string(got) != "png" {
		t.Fatalf("images not copied with ARPEGGIO_DEV_COPY_DATA=1, got %q", got)
	}
	assertSnapshotEqual(t, before, snapshot(t, prod))
}

func TestResolvePathsAtDevNeverOverwritesDevSettings(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "1")

	prod := filepath.Join(base, AppName)
	writeFile(t, filepath.Join(prod, "settings.json"), `{"theme":"light"}`)

	if _, err := resolvePathsAt(base, ""); err != nil {
		t.Fatalf("first resolve: %v", err)
	}
	devSettings := filepath.Join(base, DevAppName, "settings.json")

	// 开发实例自己改过配置：模拟用户把它改成 dark（生产是 light）。
	writeFile(t, devSettings, `{"theme":"dark"}`)

	// 再启动一次：开发实例的配置不能被生产配置覆盖回去。
	if _, err := resolvePathsAt(base, ""); err != nil {
		t.Fatalf("second resolve: %v", err)
	}
	if got, _ := os.ReadFile(devSettings); string(got) != `{"theme":"dark"}` {
		t.Fatalf("dev settings overwritten by production config: %q", got)
	}
	// 生产配置也不能被开发实例的改动覆盖。
	if got, _ := os.ReadFile(filepath.Join(prod, "settings.json")); string(got) != `{"theme":"light"}` {
		t.Fatalf("production settings changed: %q", got)
	}
}

func TestResolvePathsAtDevWithoutProduction(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "1")

	// 生产实例从没跑过：dev 应该正常起一个空配置，且不报错。
	p, err := resolvePathsAt(base, "")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	if _, err := os.Stat(p.Root); err != nil {
		t.Fatalf("dev root not created: %v", err)
	}
	if _, err := os.Stat(p.Settings); !os.IsNotExist(err) {
		t.Fatalf("settings.json should not exist yet (err=%v)", err)
	}
}

func TestResolvePathsAtPrefixedFallback(t *testing.T) {
	base := t.TempDir()
	t.Setenv("ARPEGGIO_DEV", "1")

	// 需要隐藏目录前缀的平台分支（~/.Arpeggio-dev）。
	p, err := resolvePathsAt(base, ".")
	if err != nil {
		t.Fatalf("resolvePathsAt: %v", err)
	}
	if want := filepath.Join(base, "."+DevAppName); p.Root != want {
		t.Fatalf("Root = %q, want %q", p.Root, want)
	}
}
