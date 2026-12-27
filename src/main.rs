#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clipboard;
mod config;
mod crypto;
mod diagnostics;
mod gpu;
mod highlight;
mod hotkey;
mod hover_trail;
mod i18n;
mod logging;
mod perf;
mod platform;
mod storage;

slint::include_modules!();

fn selftest() -> anyhow::Result<()> {
    let paths = config::Paths::resolve();
    let settings = config::Settings::load(&paths.settings);
    println!(
        "data_dir={} theme={} maxItems={}",
        paths.root.display(),
        settings.theme,
        settings.max_items
    );
    let key = crypto::load_or_create_key(&paths.key)?;
    let cipher = crypto::Cipher::new(&key)?;
    let repo = storage::Repo::open(&paths.db, &paths.images, cipher)?;
    let list = repo.list(&storage::ListQuery {
        limit: 200,
        ..Default::default()
    })?;
    println!("total={} listed={}", list.total, list.items.len());
    let mut ok = 0;
    let mut fail = 0;
    for it in &list.items {
        match repo.get_content(it.id) {
            Ok((k, data)) => {
                if k == "image" {
                    if data.is_empty() {
                        fail += 1;
                    } else {
                        ok += 1;
                    }
                } else if std::str::from_utf8(&data).is_ok() {
                    ok += 1;
                } else {
                    println!("id={} kind={} non-utf8 len={}", it.id, k, data.len());
                    fail += 1;
                }
            }
            Err(e) => {
                if fail < 5 {
                    println!("id={} kind={} DECRYPT ERROR: {}", it.id, it.kind, e);
                }
                fail += 1;
            }
        }
    }
    println!("content_ok={} content_fail={}", ok, fail);
    if let Some(it) = list.items.iter().find(|i| i.kind == "text") {
        if let Ok((_, b)) = repo.get_content(it.id) {
            println!(
                "sample_text_len={} preview={}",
                b.len(),
                it.preview.chars().take(30).collect::<String>()
            );
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    // args_os：非 Unicode 命令行参数（未配对代理项）不会让 args() 直接 panic。
    if std::env::args_os().any(|a| a.to_str() == Some("--selftest")) {
        return selftest();
    }
    let dev = std::env::args_os().any(|a| a.to_str() == Some("--dev") || a.to_str() == Some("-d"))
        || std::env::var_os("ARPEGGIO_DEV_MODE")
            .and_then(|v| v.into_string().ok())
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false);
    if dev {
        app::enable_dev_mode();
    }
    // 最后一道兜底：事件循环/主线程上若有未预料到的 panic，不允许它以裸崩溃结束；
    // 记录日志并给用户可见的错误框后，以 Err 退出。FFI 边界与后台线程内另有更细的兜底。
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(app::run));
    match outcome {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => {
            // 顶层兜底：先落日志，再给用户一个可见的错误框（release 无控制台）。
            crate::logging::error(&format!("fatal: {e:#}"));
            eprintln!("fatal: {e:#}");
            show_fatal_error(&format!("{e:#}"));
            Err(e)
        }
        Err(payload) => {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic payload".to_string());
            crate::logging::error(&format!("fatal: unhandled panic: {detail}"));
            eprintln!("fatal: unhandled panic: {detail}");
            show_fatal_error(&format!(
                "Arpeggio 遇到未处理的异常，已记录日志并安全停止。\n\n{detail}"
            ));
            Err(anyhow::anyhow!("unhandled panic: {detail}"))
        }
    }
}

/// 启动/运行失败的可见兜底：release 是 windows 子系统，没有控制台，错误不能只进 stderr。
#[cfg(windows)]
fn show_fatal_error(msg: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let text: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "Arpeggio"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_fatal_error(msg: &str) {
    eprintln!("{msg}");
}
