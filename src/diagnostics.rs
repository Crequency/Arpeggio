//! 轻量诊断包导出（store-only ZIP，无外部依赖）。

use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
pub fn export(root: &Path) -> anyhow::Result<PathBuf> {
    let bytes = package(root)?;
    let now = Local::now();
    let stamp = now.format("%Y%m%d-%H%M%S").to_string();
    let out = root.join(format!("Arpeggio-diag-{stamp}.zip"));
    fs::write(&out, bytes)?;
    Ok(out)
}

pub fn export_to(root: &Path, out: &Path) -> anyhow::Result<()> {
    fs::write(out, package(root)?)?;
    Ok(())
}

fn package(root: &Path) -> anyhow::Result<Vec<u8>> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let settings = root.join("settings.json");
    if let Ok(data) = fs::read(&settings) {
        entries.push(("settings.json".into(), data));
    }
    for name in ["arpeggio.log", "arpeggio.boot.log", "arpeggio.stderr.log"] {
        if let Ok(data) = fs::read(root.join(name)) {
            entries.push((name.to_string(), data));
        }
    }
    let mut info = String::new();
    info.push_str("=== Arpeggio Diagnostics ===\n");
    info.push_str(&format!(
        "GeneratedAt : {}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S %z")
    ));
    info.push_str(&format!("AppVersion  : {}\n", env!("CARGO_PKG_VERSION")));
    info.push_str(&format!("Runtime     : rustc (Rust + Slint)\n"));
    info.push_str(&format!(
        "OS          : {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    info.push_str(&format!(
        "CPUs        : {}\n",
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0)
    ));
    info.push_str(&format!("DataDir     : {}\n", root.display()));
    if let Ok(exe) = std::env::current_exe() {
        info.push_str(&format!("Executable  : {}\n", exe.display()));
    }
    if let Ok(host) = std::env::var("COMPUTERNAME") {
        info.push_str(&format!("Hostname    : {}\n", host));
    }
    entries.push(("sysinfo.txt".into(), info.into_bytes()));

    let now = Local::now();
    Ok(build_zip(&entries, now))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn build_zip(entries: &[(String, Vec<u8>)], now: chrono::DateTime<Local>) -> Vec<u8> {
    let (h, m, s) = {
        use chrono::Timelike;
        (now.hour() as u16, now.minute() as u16, now.second() as u16)
    };
    let (y, mo, d) = {
        use chrono::Datelike;
        (now.year() as u16, now.month() as u16, now.day() as u16)
    };
    let time = (h << 11) | (m << 5) | (s / 2);
    let date = ((y.saturating_sub(1980)) << 9) | (mo << 5) | d;
    let mut zip = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let nb = name.as_bytes();
        let crc = crc32(data);
        let off = zip.len() as u32;
        put32(&mut zip, 0x0403_4b50);
        put16(&mut zip, 20);
        put16(&mut zip, 0);
        put16(&mut zip, 0);
        put16(&mut zip, time);
        put16(&mut zip, date);
        put32(&mut zip, crc);
        put32(&mut zip, data.len() as u32);
        put32(&mut zip, data.len() as u32);
        put16(&mut zip, nb.len() as u16);
        put16(&mut zip, 0);
        zip.extend_from_slice(nb);
        zip.extend_from_slice(data);

        put32(&mut central, 0x0201_4b50);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, time);
        put16(&mut central, date);
        put32(&mut central, crc);
        put32(&mut central, data.len() as u32);
        put32(&mut central, data.len() as u32);
        put16(&mut central, nb.len() as u16);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0);
        put32(&mut central, off);
        central.extend_from_slice(nb);
    }
    let cd_off = zip.len() as u32;
    let cd_size = central.len() as u32;
    zip.extend_from_slice(&central);
    put32(&mut zip, 0x0605_4b50);
    put16(&mut zip, 0);
    put16(&mut zip, 0);
    put16(&mut zip, entries.len() as u16);
    put16(&mut zip, entries.len() as u16);
    put32(&mut zip, cd_size);
    put32(&mut zip, cd_off);
    put16(&mut zip, 0);
    zip
}

#[allow(dead_code)]
pub fn _unused(_p: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_header_and_crc() {
        let bytes = build_zip(&[("a.txt".to_string(), b"hello".to_vec())], Local::now());
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert!(bytes.windows(5).any(|w| w == b"a.txt"));
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }
}
