//! 极简运行日志：写数据目录的 arpeggio.log，供诊断包读取。

use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

pub fn init(root: &Path) {
    if LOG_FILE.get().is_some() {
        return;
    }
    let path = root.join("arpeggio.log");
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(file) => {
            let _ = LOG_FILE.set(Mutex::new(file));
            info(&format!(
                "=== Arpeggio v{} (Rust + Slint) starting ===",
                env!("CARGO_PKG_VERSION")
            ));
            info(&format!("data_dir={}", root.display()));
            std::panic::set_hook(Box::new(|info| {
                error(&format!("panic: {info}"));
                eprintln!("{info}");
            }));
        }
        Err(e) => eprintln!("log init: {e}"),
    }
}

pub fn info(msg: &str) {
    write("INFO", msg);
}

pub fn error(msg: &str) {
    write("ERROR", msg);
}

fn write(level: &str, msg: &str) {
    if let Some(log) = LOG_FILE.get() {
        if let Ok(mut f) = log.lock() {
            let _ = writeln!(
                f,
                "{} [{}] {}",
                Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                level,
                msg
            );
            let _ = f.flush();
        }
    }
}
