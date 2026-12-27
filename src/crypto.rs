use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const KEY_SIZE: usize = 32;
const SERVICE: &str = "arpeggio";
const USER: &str = "dek";

pub struct Cipher {
    aead: Aes256Gcm,
}

impl Cipher {
    pub fn new(key: &[u8; KEY_SIZE]) -> Result<Self> {
        let aead = Aes256Gcm::new_from_slice(key).map_err(|e| anyhow!("new cipher: {e}"))?;
        Ok(Self { aead })
    }
    /// 返回 nonce(12) || ciphertext（含 16 字节 tag），与 Go 版格式字节级兼容。
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let mut nonce_bytes = [0u8; 12];
        for b in nonce_bytes.iter_mut() {
            *b = rand::random::<u8>();
        }
        let nonce = Nonce::from(nonce_bytes);
        let ct = self
            .aead
            .encrypt(&nonce, plaintext)
            .map_err(|e| anyhow!("encrypt: {e:?}"))?;
        let mut out = Vec::with_capacity(12 + ct.len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ct);
        Ok(out)
    }
    pub fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() < 12 {
            return Err(anyhow!("crypto: data too short"));
        }
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes.copy_from_slice(&data[..12]);
        let nonce = Nonce::from(nonce_bytes);
        self.aead
            .decrypt(&nonce, &data[12..])
            .map_err(|e| anyhow!("decrypt: {e:?}"))
    }
}

fn decode_key_hex(hex_text: &str, source: &str) -> Result<[u8; KEY_SIZE]> {
    let bytes = hex::decode(hex_text.trim()).map_err(|e| {
        anyhow!(
            "{source} contains an invalid hex key ({e}); refusing to generate or overwrite a replacement key"
        )
    })?;
    if bytes.len() != KEY_SIZE {
        return Err(anyhow!(
            "{source} contains a {}-byte key, expected {KEY_SIZE} bytes; refusing to generate or overwrite a replacement key",
            bytes.len()
        ));
    }
    let mut key = [0u8; KEY_SIZE];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// 读取已有 DEK（系统凭据管理器 → key.hex）；只有所有来源都明确为“不存在”时才生成并保存。
/// 与 Go 的 zalando/go-keyring 使用相同的 service/user 与十六进制字符串。

/// Go 版 zalando/go-keyring 在 Windows 上使用 target = "service:user"（ASCII hex blob）。
/// Rust keyring 4.x 默认的目标名是 "user.service" —— 与 Go 的条目不是同一条，必须显式读取 Go 的条目。
#[cfg(windows)]
fn read_go_credential(target: &str) -> std::result::Result<Option<String>, String> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(None);
        }
        return Err(format!("CredReadW failed with Win32 error {code}"));
    }
    if ptr.is_null() {
        return Err("CredReadW returned a null credential pointer".to_string());
    }
    let blob: Vec<u8> = {
        let cred = unsafe { &*ptr };
        let size = cred.CredentialBlobSize as usize;
        if size > 0 && !cred.CredentialBlob.is_null() {
            unsafe { std::slice::from_raw_parts(cred.CredentialBlob, size).to_vec() }
        } else {
            Vec::new()
        }
    };
    unsafe {
        CredFree(ptr as *const core::ffi::c_void);
    }
    // Go 写的是 ASCII/UTF-8 字节；也兼容 UTF-16（旧 Rust keyring 的写法）。
    if let Ok(s) = std::str::from_utf8(&blob) {
        let t = s.trim().trim_matches('\0').to_string();
        if !t.is_empty() && !t.contains('\0') {
            return Ok(Some(t));
        }
    }
    if !blob.is_empty() && blob.len() % 2 == 0 {
        let u16s: Vec<u16> = blob
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16s) {
            let t = s.trim().trim_matches('\0').to_string();
            if !t.is_empty() && !t.contains('\0') {
                return Ok(Some(t));
            }
        }
    }
    Err(format!(
        "credential {target} exists but does not contain a readable UTF-8/UTF-16 hex key"
    ))
}

#[cfg(not(windows))]
fn read_go_credential(_target: &str) -> std::result::Result<Option<String>, String> {
    Ok(None)
}

fn read_keyring_credential() -> std::result::Result<Option<String>, String> {
    let entry = keyring::Entry::new(SERVICE, USER)
        .map_err(|e| format!("open keyring entry {SERVICE}/{USER}: {e}"))?;
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("read keyring entry {SERVICE}/{USER}: {e}")),
    }
}

fn store_keyring_credential(hexkey: &str) -> std::result::Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, USER)
        .map_err(|e| format!("open keyring entry {SERVICE}/{USER}: {e}"))?;
    entry
        .set_password(hexkey)
        .map_err(|e| format!("store keyring entry {SERVICE}/{USER}: {e}"))
}

fn temp_sibling_path(path: &Path, tag: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    os.push(format!(".{tag}-{}-{nanos}", std::process::id()));
    PathBuf::from(os)
}

fn write_key_file_atomic(key_path: &Path, hexkey: &str) -> std::io::Result<()> {
    if let Some(parent) = key_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    if key_path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "refusing to overwrite existing key file {}",
                key_path.display()
            ),
        ));
    }
    let tmp = temp_sibling_path(key_path, "tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(hexkey.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if key_path.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "key file {} appeared while saving; refusing to overwrite it",
                    key_path.display()
                ),
            ));
        }
        fs::rename(&tmp, key_path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn read_key_file(key_path: &Path) -> Result<Option<[u8; KEY_SIZE]>> {
    let raw = match fs::read(key_path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(anyhow!(
                "read key file {} failed: {e}; refusing to generate or overwrite a replacement key",
                key_path.display()
            ))
        }
    };
    let text = std::str::from_utf8(&raw).map_err(|e| {
        anyhow!(
            "key file {} is not valid UTF-8 ({e}); refusing to generate or overwrite a replacement key",
            key_path.display()
        )
    })?;
    decode_key_hex(text, &format!("key file {}", key_path.display())).map(Some)
}

fn load_or_create_key_with<G, K, S>(
    key_path: &Path,
    read_go: G,
    read_keyring: K,
    store_keyring: S,
) -> Result<[u8; KEY_SIZE]>
where
    G: FnOnce() -> std::result::Result<Option<String>, String>,
    K: FnOnce() -> std::result::Result<Option<String>, String>,
    S: FnOnce(&str) -> std::result::Result<(), String>,
{
    // 各来源独立尝试并收集错误：某个来源临时不可用（例如 Windows 凭据管理器
    // 被锁）时，只要还有另一个有效来源（典型是以前回退保存的 key.hex）就继续
    // 使用它；只有“没有任何有效来源”时才报错，且绝不生成新密钥覆盖旧数据。
    let mut source_errors: Vec<String> = Vec::new();
    let mut valid_key: Option<[u8; KEY_SIZE]> = None;

    match read_go() {
        Ok(Some(h)) => match decode_key_hex(
            &h,
            &format!("Windows Credential Manager entry {SERVICE}:{USER}"),
        ) {
            Ok(k) => valid_key = Some(k),
            Err(e) => source_errors.push(format!("{e:#}")),
        },
        Ok(None) => {}
        Err(e) => source_errors.push(format!(
            "read Windows Credential Manager entry {SERVICE}:{USER} failed: {e}"
        )),
    }
    if valid_key.is_none() {
        match read_keyring() {
            Ok(Some(h)) => match decode_key_hex(&h, &format!("keyring entry {SERVICE}/{USER}")) {
                Ok(k) => valid_key = Some(k),
                Err(e) => source_errors.push(format!("{e:#}")),
            },
            Ok(None) => {}
            Err(e) => {
                source_errors.push(format!("read keyring entry {SERVICE}/{USER} failed: {e}"))
            }
        }
    }
    if valid_key.is_none() {
        match read_key_file(key_path) {
            Ok(Some(k)) => valid_key = Some(k),
            Ok(None) => {}
            Err(e) => source_errors.push(format!("{e:#}")),
        }
    }
    if let Some(key) = valid_key {
        if !source_errors.is_empty() {
            crate::logging::info(&format!(
                "key source fallback: using an available valid DEK despite earlier error(s): {}",
                source_errors.join("; ")
            ));
        }
        return Ok(key);
    }
    if !source_errors.is_empty() {
        return Err(anyhow!(
            "could not read an existing DEK; refusing to generate or overwrite a replacement key: {}",
            source_errors.join("; ")
        ));
    }
    // 所有来源都明确返回 NotFound，才允许生成新的 DEK。
    let mut key = [0u8; KEY_SIZE];
    for b in key.iter_mut() {
        *b = rand::random::<u8>();
    }
    let hexkey = hex::encode(key);
    match store_keyring(&hexkey) {
        Ok(()) => Ok(key),
        Err(keyring_err) => {
            write_key_file_atomic(key_path, &hexkey).map_err(|e| {
                anyhow!(
                    "could not save new DEK to keyring ({keyring_err}) or key file {}: {e}",
                    key_path.display()
                )
            })?;
            Ok(key)
        }
    }
}

pub fn load_or_create_key(key_path: &Path) -> Result<[u8; KEY_SIZE]> {
    let go_target = format!("{SERVICE}:{USER}");
    load_or_create_key_with(
        key_path,
        || read_go_credential(&go_target),
        read_keyring_credential,
        store_keyring_credential,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_credential() -> std::result::Result<Option<String>, String> {
        Ok(None)
    }

    fn must_not_store(_hexkey: &str) -> std::result::Result<(), String> {
        Err("must not be called".to_string())
    }

    fn temp_key_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arpeggio-crypto-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("key.hex")
    }

    #[test]
    fn corrupt_key_file_is_reported_and_not_overwritten() {
        let path = temp_key_path("corrupt");
        let corrupt = "this-is-not-a-valid-key";
        fs::write(&path, corrupt).unwrap();
        let err = load_or_create_key_with(&path, no_credential, no_credential, must_not_store)
            .expect_err("corrupt key.hex must be an error, not a missing key");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("refusing to generate"),
            "unexpected error: {msg}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), corrupt);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn valid_key_file_is_used_without_creating_a_new_key() {
        let path = temp_key_path("valid");
        let mut raw = [0u8; KEY_SIZE];
        for (i, b) in raw.iter_mut().enumerate() {
            *b = i as u8;
        }
        let hexkey = hex::encode(raw);
        fs::write(&path, &hexkey).unwrap();
        let key = load_or_create_key_with(&path, no_credential, no_credential, must_not_store)
            .expect("valid key.hex should load");
        assert_eq!(key, raw);
        assert_eq!(fs::read_to_string(&path).unwrap(), hexkey);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn invalid_keyring_credential_is_error_without_generating_a_key() {
        let path = temp_key_path("keyring-invalid");
        let err = load_or_create_key_with(
            &path,
            no_credential,
            || -> std::result::Result<Option<String>, String> { Ok(Some("zz".to_string())) },
            must_not_store,
        )
        .expect_err("invalid keyring credential must be an error");
        assert!(format!("{err:#}").contains("invalid hex key"), "{err:#}");
        assert!(
            !path.exists(),
            "must not create key.hex on a corrupt credential"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn keyring_read_error_is_propagated_without_generating_a_key() {
        let path = temp_key_path("keyring-error");
        let err = load_or_create_key_with(
            &path,
            no_credential,
            || -> std::result::Result<Option<String>, String> { Err("keyring locked".to_string()) },
            must_not_store,
        )
        .expect_err("keyring error must not be treated as NotFound");
        assert!(format!("{err:#}").contains("keyring locked"), "{err:#}");
        assert!(!path.exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn invalid_go_credential_is_error_without_generating_a_key() {
        let path = temp_key_path("go-invalid");
        let err = load_or_create_key_with(
            &path,
            || -> std::result::Result<Option<String>, String> { Ok(Some("1234".to_string())) },
            no_credential,
            must_not_store,
        )
        .expect_err("short Go credential must be an error");
        assert!(format!("{err:#}").contains("expected 32 bytes"), "{err:#}");
        assert!(!path.exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_key_is_generated_and_persisted_when_keyring_store_fails() {
        let path = temp_key_path("generate");
        let key = load_or_create_key_with(
            &path,
            no_credential,
            no_credential,
            |_: &str| -> std::result::Result<(), String> { Err("keyring unavailable".to_string()) },
        )
        .expect("missing key should generate and fall back to key.hex");
        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(saved, hex::encode(key));
        let loaded = load_or_create_key_with(&path, no_credential, no_credential, must_not_store)
            .expect("saved key should load again");
        assert_eq!(loaded, key);
        let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(
            entries.iter().all(|n| n == "key.hex"),
            "temp files left: {entries:?}"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn valid_key_file_fallback_survives_keyring_read_error() {
        let path = temp_key_path("keyring-error-file-fallback");
        let raw = [0x5Au8; KEY_SIZE];
        let hexkey = hex::encode(raw);
        fs::write(&path, &hexkey).unwrap();
        let key = load_or_create_key_with(
            &path,
            no_credential,
            || -> std::result::Result<Option<String>, String> { Err("keyring locked".to_string()) },
            must_not_store,
        )
        .expect("a valid key.hex must remain usable when keyring is temporarily unavailable");
        assert_eq!(key, raw);
        assert_eq!(fs::read_to_string(&path).unwrap(), hexkey);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
