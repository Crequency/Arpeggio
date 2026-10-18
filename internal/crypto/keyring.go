package crypto

import (
	"encoding/hex"
	"errors"
	"fmt"
	"os"
	"path/filepath"

	"github.com/zalando/go-keyring"
)

const (
	keyringService = "arpeggio"
	keyringUser    = "dek" // Data Encryption Key

	// legacyKeyringService 是改名（GoPaste → Arpeggio）之前的钥匙串服务名。
	// 命中时会把密钥顺带写入新服务名完成一次性迁移；旧条目保留不删，便于回滚。
	legacyKeyringService = "gopaste"
)

// LoadOrCreateKey 返回持久化的 32 字节数据密钥。
//
// 优先从系统 Keychain 读取；不可用时落盘到 fallbackPath（应为用户数据目录内权限 0600 的文件）。
// 首次调用会自动生成并持久化。
//
// 读取顺序：新服务名 → 旧服务名（改名迁移）→ 回退文件 → 生成新密钥。
func LoadOrCreateKey(fallbackPath string) ([]byte, error) {
	// 1) 尝试当前 Keychain
	if k, ok := keyFromKeyring(keyringService); ok {
		return k, nil
	}

	// 1b) 尝试旧服务名：改名后首次启动时把 DEK 迁移到新服务名。
	//     旧条目不删除——万一需要回滚到旧版本，密钥仍在。
	if k, ok := keyFromKeyring(legacyKeyringService); ok {
		_ = keyring.Set(keyringService, keyringUser, hex.EncodeToString(k))
		return k, nil
	}

	// 2) 尝试回退文件
	if fallbackPath != "" {
		if data, err := os.ReadFile(fallbackPath); err == nil {
			if k, err := hex.DecodeString(string(data)); err == nil && len(k) == KeySize {
				// 同步到 Keychain（若支持）
				_ = keyring.Set(keyringService, keyringUser, string(data))
				return k, nil
			}
		}
	}

	// 3) 生成新密钥
	k, err := GenerateKey()
	if err != nil {
		return nil, fmt.Errorf("keyring: generate: %w", err)
	}
	hexKey := hex.EncodeToString(k)

	// 优先存 Keychain
	if err := keyring.Set(keyringService, keyringUser, hexKey); err != nil {
		// 回退到文件
		if fallbackPath == "" {
			return nil, fmt.Errorf("keyring: no fallback path and keyring unavailable: %w", err)
		}
		if err := os.MkdirAll(filepath.Dir(fallbackPath), 0o700); err != nil {
			return nil, err
		}
		if err := os.WriteFile(fallbackPath, []byte(hexKey), 0o600); err != nil {
			return nil, fmt.Errorf("keyring: write fallback: %w", err)
		}
	}
	return k, nil
}

// keyFromKeyring 读取并校验指定服务名下的 32 字节密钥。
// 服务名不存在、值非十六进制或长度不符都返回 (nil, false)。
func keyFromKeyring(service string) ([]byte, bool) {
	hexKey, err := keyring.Get(service, keyringUser)
	if err != nil {
		return nil, false
	}
	k, err := hex.DecodeString(hexKey)
	if err != nil || len(k) != KeySize {
		return nil, false
	}
	return k, true
}

// ErrNoKey 表示密钥尚未初始化。
var ErrNoKey = errors.New("crypto: no key loaded")
