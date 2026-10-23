package updater

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

// 版本号在三个地方各写一份，历来是漂移重灾区：
//   - wails.json        → info.productVersion，安装包与 exe 文件属性的来源
//   - 本包的 Version     → 关于页显示 / 更新检查的兜底值（CI 会用 ldflags 覆盖）
//   - frontend/package.json → 前端包元信息
//
// 这个测试在 `go test ./...` 时把三者对齐，任何一处漏改都会直接失败。

func readJSONField(t *testing.T, path string, pick func(map[string]any) (string, bool)) string {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read %s: %v", path, err)
	}
	var doc map[string]any
	if err := json.Unmarshal(data, &doc); err != nil {
		t.Fatalf("parse %s: %v", path, err)
	}
	v, ok := pick(doc)
	if !ok || v == "" {
		t.Fatalf("%s: version field missing", path)
	}
	return v
}

func TestVersionMatchesProjectMetadata(t *testing.T) {
	root := filepath.Join("..", "..")

	wailsVersion := readJSONField(t, filepath.Join(root, "wails.json"), func(doc map[string]any) (string, bool) {
		info, ok := doc["info"].(map[string]any)
		if !ok {
			return "", false
		}
		v, ok := info["productVersion"].(string)
		return v, ok
	})
	if Version != wailsVersion {
		t.Fatalf("updater.Version = %q, wails.json info.productVersion = %q（必须一致）", Version, wailsVersion)
	}

	frontendVersion := readJSONField(t, filepath.Join(root, "frontend", "package.json"), func(doc map[string]any) (string, bool) {
		v, ok := doc["version"].(string)
		return v, ok
	})
	if Version != frontendVersion {
		t.Fatalf("updater.Version = %q, frontend/package.json version = %q（必须一致）", Version, frontendVersion)
	}
}

// TestVersionIsSemver 版本号必须能被更新检查比较，所以只允许 X.Y.Z。
func TestVersionIsSemver(t *testing.T) {
	parts := 0
	seg := ""
	for _, r := range Version {
		switch {
		case r >= '0' && r <= '9':
			seg += string(r)
		case r == '.':
			if seg == "" {
				t.Fatalf("Version %q 有空的版本段", Version)
			}
			parts++
			seg = ""
		default:
			t.Fatalf("Version %q 含非法字符 %q", Version, r)
		}
	}
	if seg == "" || parts != 2 {
		t.Fatalf("Version %q 不是 X.Y.Z 形式", Version)
	}
}
