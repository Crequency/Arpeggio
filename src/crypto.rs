use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, Context, Result};
use std::fs;
use std::path::Path;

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

/// 读取已有 DEK（系统凭据管理器 → key.hex）；没有则生成并保存。
/// 与 Go 的 zalando/go-keyring 使用相同的 service/user 与十六进制字符串。

/// Go 版 zalando/go-keyring 在 Windows 上使用 target = "service:user"（ASCII hex blob）。
/// Rust keyring 4.x 默认的目标名是 "user.service" —— 与 Go 的条目不是同一条，必须显式读取 Go 的条目。
#[cfg(windows)]
fn read_go_credential(target: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    let w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) };
    if ok == 0 || ptr.is_null() {
        return None;
    }
    let cred = unsafe { &*ptr };
    let size = cred.CredentialBlobSize as usize;
    let blob: Vec<u8> = if size > 0 && !cred.CredentialBlob.is_null() {
        unsafe { std::slice::from_raw_parts(cred.CredentialBlob, size).to_vec() }
    } else {
        Vec::new()
    };
    unsafe {
        CredFree(ptr as *const core::ffi::c_void);
    }
    // Go 写的是 ASCII/UTF-8 字节；也兼容 UTF-16（Rust keyring 的写法）。
    if let Ok(s) = String::from_utf8(blob.clone()) {
        let t = s.trim().trim_matches('\0').to_string();
        if hex::decode(&t)
            .map(|b| b.len() == KEY_SIZE)
            .unwrap_or(false)
        {
            return Some(t);
        }
    }
    if blob.len() % 2 == 0 {
        let u16s: Vec<u16> = blob
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16s) {
            let t = s.trim().trim_matches('\0').to_string();
            if hex::decode(&t)
                .map(|b| b.len() == KEY_SIZE)
                .unwrap_or(false)
            {
                return Some(t);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn read_go_credential(_target: &str) -> Option<String> {
    None
}

pub fn load_or_create_key(key_path: &Path) -> Result<[u8; KEY_SIZE]> {
    // 1) 优先读取 Go 版使用的 Windows Credential Manager 条目 arpeggio:dek（字节级兼容旧 DEK）
    if let Some(h) = read_go_credential(&format!("{SERVICE}:{USER}")) {
        if let Ok(bytes) = hex::decode(h.trim()) {
            if bytes.len() == KEY_SIZE {
                let mut k = [0u8; KEY_SIZE];
                k.copy_from_slice(&bytes);
                return Ok(k);
            }
        }
    }
    if let Ok(entry) = keyring::Entry::new(SERVICE, USER) {
        if let Ok(hexkey) = entry.get_password() {
            if let Ok(bytes) = hex::decode(hexkey.trim()) {
                if bytes.len() == KEY_SIZE {
                    let mut k = [0u8; KEY_SIZE];
                    k.copy_from_slice(&bytes);
                    return Ok(k);
                }
            }
        }
    }
    if let Ok(s) = fs::read_to_string(key_path) {
        if let Ok(bytes) = hex::decode(s.trim()) {
            if bytes.len() == KEY_SIZE {
                let mut k = [0u8; KEY_SIZE];
                k.copy_from_slice(&bytes);
                return Ok(k);
            }
        }
    }
    let mut key = [0u8; KEY_SIZE];
    for b in key.iter_mut() {
        *b = rand::random::<u8>();
    }
    let hexkey = hex::encode(key);
    let stored = keyring::Entry::new(SERVICE, USER)
        .ok()
        .and_then(|e| e.set_password(&hexkey).ok())
        .is_some();
    if !stored {
        if let Some(parent) = key_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(key_path, &hexkey).context("write key.hex")?;
    }
    Ok(key)
}
