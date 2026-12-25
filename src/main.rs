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
    if std::env::args().any(|a| a == "--selftest") {
        return selftest();
    }
    let dev = std::env::args().any(|a| a == "--dev" || a == "-d")
        || std::env::var("ARPEGGIO_DEV_MODE")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false);
    if dev {
        app::enable_dev_mode();
    }
    app::run()
}
