// Package config 管理 Arpeggio 的数据目录与运行配置。
package config

import (
	"io"
	"os"
	"path/filepath"
)

// AppName 数据目录名。
const AppName = "Arpeggio"

// legacyAppName 是改名（GoPaste → Arpeggio）之前的数据目录名。
// 首次运行会把该目录下的用户数据复制到新目录；旧目录原样保留，作为可回滚的备份。
const legacyAppName = "GoPaste"

// legacyDBName 是改名之前的数据库文件名（新名为 arpeggio.db）。
const legacyDBName = "gopaste.db"

// Website 官网地址（程序内所有引用官网链接的地方都从这里读取）。
//
// TODO(fork): 该地址仍指向上游项目的官网，自有发行版应替换为自己的站点。
const Website = "https://gopaste.wetools.cc/"

// Paths 运行期路径集合。
// root 的取值：生产实例 <config>/Arpeggio，开发实例 <config>/Arpeggio-dev。
type Paths struct {
	Root     string // <config>/Arpeggio(-dev)
	DB       string // <root>/arpeggio.db
	Images   string // <root>/images
	Key      string // <root>/key.hex
	Settings string // <root>/settings.json
	Lock     string // <root>/.lock（预留；单实例锁实际落在临时目录，见 appguard）
}

// configBaseDir 返回数据目录的父目录，以及数据目录名前缀。
//
// 优先使用系统约定的配置目录（Windows: %APPDATA%，macOS: ~/Library/Application
// Support，Linux: $XDG_CONFIG_HOME 或 ~/.config）；取不到时退回家目录，此时目录名
// 加 "." 前缀（~/.Arpeggio）。
func configBaseDir() (base, prefix string, err error) {
	if ucd, err := os.UserConfigDir(); err == nil {
		return ucd, "", nil
	}
	home, err := os.UserHomeDir()
	if err != nil {
		return "", "", err
	}
	return home, ".", nil
}

// ResolvePaths 计算用户数据目录；如不存在则创建。
func ResolvePaths() (*Paths, error) {
	base, prefix, err := configBaseDir()
	if err != nil {
		return nil, err
	}
	return resolvePathsAt(base, prefix)
}

// resolvePathsAt 在给定基目录下解析数据目录（baseDir/prefix+数据目录名）。
//
// 数据目录名由运行模式决定（生产 Arpeggio / 开发 Arpeggio-dev），见 devmode.go。
//
// baseDir/prefix 做成参数而不是直接读取环境，是为了让生产、开发两条解析路径都能
// 在临时目录里被单元测试完整覆盖。
func resolvePathsAt(baseDir, prefix string) (*Paths, error) {
	root := filepath.Join(baseDir, prefix+DataDirName())
	if IsDev() {
		// 开发实例：首次启动继承生产实例的配置（生产目录只读）。
		seedDevData(baseDir, prefix, root)
	} else {
		migrateLegacyData(baseDir, root)
	}

	p := &Paths{
		Root:     root,
		DB:       filepath.Join(root, "arpeggio.db"),
		Images:   filepath.Join(root, "images"),
		Key:      filepath.Join(root, "key.hex"),
		Settings: filepath.Join(root, "settings.json"),
		Lock:     filepath.Join(root, ".lock"),
	}
	for _, d := range []string{p.Root, p.Images} {
		if err := os.MkdirAll(d, 0o700); err != nil {
			return nil, err
		}
	}
	return p, nil
}

// migrateLegacyData 把旧品牌目录（baseDir/GoPaste）里的用户数据复制到新目录。
//
// 语义边界（修改前请三思）：
//   - 只复制，从不移动或删除旧目录——旧目录始终保留为可回滚的备份；
//   - 目标已存在同名文件时绝不覆盖（依赖 O_EXCL）；
//   - 任何失败都静默返回，交由下次启动重试——迁移绝不能阻断应用启动。
func migrateLegacyData(baseDir, newRoot string) {
	legacyRoot := filepath.Join(baseDir, legacyAppName)
	if fi, err := os.Stat(legacyRoot); err != nil || !fi.IsDir() {
		return
	}
	// 新目录里已经有数据库，说明迁移过了或本来就是全新安装。
	if _, err := os.Stat(filepath.Join(newRoot, "arpeggio.db")); err == nil {
		return
	}
	if err := os.MkdirAll(newRoot, 0o700); err != nil {
		return
	}
	// 数据库同时改名：gopaste.db → arpeggio.db
	copyFileIfAbsent(filepath.Join(legacyRoot, legacyDBName), filepath.Join(newRoot, "arpeggio.db"))
	// 以下文件名保持不变
	copyFileIfAbsent(filepath.Join(legacyRoot, "key.hex"), filepath.Join(newRoot, "key.hex"))
	copyFileIfAbsent(filepath.Join(legacyRoot, "settings.json"), filepath.Join(newRoot, "settings.json"))
	copyDirIfAbsent(filepath.Join(legacyRoot, "images"), filepath.Join(newRoot, "images"))
}

// copyFileIfAbsent 复制单个文件；目标已存在或任何一步失败都静默跳过。
func copyFileIfAbsent(src, dst string) {
	if _, err := os.Stat(dst); err == nil {
		return
	}
	in, err := os.Open(src)
	if err != nil {
		return
	}
	defer in.Close()
	// O_EXCL 兜底：即便上面 Stat 之后被并发创建，也不会覆盖既有文件。
	out, err := os.OpenFile(dst, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
	if err != nil {
		return
	}
	if _, err := io.Copy(out, in); err != nil {
		_ = out.Close()
		_ = os.Remove(dst)
		return
	}
	_ = out.Close()
}

// copyDirIfAbsent 递归复制目录，只补目标里缺失的文件。
func copyDirIfAbsent(srcDir, dstDir string) {
	entries, err := os.ReadDir(srcDir)
	if err != nil {
		return
	}
	if err := os.MkdirAll(dstDir, 0o700); err != nil {
		return
	}
	for _, e := range entries {
		s := filepath.Join(srcDir, e.Name())
		d := filepath.Join(dstDir, e.Name())
		if e.IsDir() {
			copyDirIfAbsent(s, d)
			continue
		}
		copyFileIfAbsent(s, d)
	}
}
