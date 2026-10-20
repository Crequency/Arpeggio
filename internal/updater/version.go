package updater

// Version 是当前应用版本号（semver），用于关于页显示与更新检查。
// CI 构建时会从 tag 读取版本号并通过
// -ldflags "-X github.com/Crequency/Arpeggio/internal/updater.Version=x.y.z" 覆盖此默认值；
// 这里的字面量只是本地 `wails build` 的兜底，发版时应与 wails.json 的
// info.productVersion 保持一致。
var Version = "0.1.1"
