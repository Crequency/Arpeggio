//! 极简运行日志：写数据目录的 arpeggio.log，供诊断包读取。

use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, Once, OnceLock};

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();
/// 只安装一次 panic hook；日志文件打不开时也要能记录崩溃。
static PANIC_HOOK: Once = Once::new();

pub fn init(root: &Path) {
    // hook 先于（且独立于）日志文件安装：数据目录不可写时子线程 panic 也不能静默。
    install_panic_hook();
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
        }
        Err(e) => eprintln!("log init: {e}"),
    }
}

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("unnamed").to_string();
            let id = thread.id();
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let backtrace = std::backtrace::Backtrace::force_capture();
            let msg =
                format!("panic: {info}\nthread={name} id={id:?} location={location}\n{backtrace}");
            // 只用 try_lock：panic 可能发生在持日志锁的线程里，阻塞 lock 会自锁死。
            if !write_with_try("ERROR", &msg) {
                eprintln!("{msg}");
            }
            // 继续走原来的 hook（默认 hook 负责 stderr / RUST_BACKTRACE 的常规输出）。
            previous(info);
        }));
    });
}

pub fn info(msg: &str) {
    write("INFO", msg);
}

pub fn error(msg: &str) {
    write("ERROR", msg);
}

/// panic hook 专用：不阻塞、不自杀。锁被占用或中毒时返回 false 由调用方回退到 stderr。
fn write_with_try(level: &str, msg: &str) -> bool {
    let Some(log) = LOG_FILE.get() else {
        return false;
    };
    let Ok(mut f) = log.try_lock() else {
        return false;
    };
    let _ = writeln!(
        f,
        "{} [{}] {}",
        Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        level,
        msg
    );
    let _ = f.flush();
    true
}

fn write(level: &str, msg: &str) {
    if let Some(log) = LOG_FILE.get() {
        // 之前的 panic 可能投毒了日志锁；恢复数据而不是让之后所有日志静默消失。
        let mut f = match log.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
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
