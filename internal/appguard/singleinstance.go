// Package appguard 提供应用启动阶段的守护能力：
// 目前包含单实例保护与开机自启。
package appguard

import (
	"os"
	"path/filepath"
	"strings"

	singleinstance "github.com/allan-simon/go-singleinstance"

	"github.com/Crequency/Arpeggio/internal/config"
)

// lockFile 在进程生命周期内持有，避免被 GC 关闭导致锁释放。
var lockFile *os.File

// AcquireSingleInstance 尝试获取单实例锁。
// 如果已有实例在运行，返回 false；调用方应当 exit。
// 如果本进程是第一个实例，返回 true，并持有锁到进程结束。
//
// 锁文件位于用户临时目录：
//   - 生产实例 arpeggio.lock
//   - 开发实例 arpeggio-dev.lock
//
// 两者分属不同的锁，因此开发实例与安装版可以同时运行——这正是开发/生产隔离
// 的前提（共用一把锁的话，谁后启动谁直接退出）。
//
// 原理（跨平台，由 allan-simon/go-singleinstance 提供）：
//   - Windows: 创建独占文件（后台互斥体语义）
//   - macOS/Linux: flock 系统调用
func AcquireSingleInstance() bool {
	f, err := singleinstance.CreateLockFile(LockPath())
	if err != nil {
		// 锁已被占用，说明另一实例在运行
		return false
	}
	lockFile = f
	return true
}

// LockPath 返回当前运行模式使用的单实例锁文件路径。
func LockPath() string {
	return filepath.Join(os.TempDir(), LockName())
}

// LockName 返回当前运行模式使用的锁文件名（arpeggio.lock / arpeggio-dev.lock）。
//
// 直接由数据目录名派生，保证"数据目录隔离"与"单实例隔离"永远一致：
// 将来再加第三种模式（比如 portable 版）时只需要改 config.DataDirName。
func LockName() string {
	return strings.ToLower(config.DataDirName()) + ".lock"
}

// Release 显式释放锁（通常进程退出时系统自动回收，无需主动调用）。
func Release() {
	if lockFile != nil {
		_ = lockFile.Close()
		lockFile = nil
	}
}
