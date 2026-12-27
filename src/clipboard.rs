//! Windows 剪贴板捕获/写入（其他平台后续用同 trait 适配）。
use crate::storage::{format_size, ClipItem};
// Serialize notifications with the operation that owns a clipboard change.
// An unrelated copy gets a new sequence even if it happens immediately afterwards.
static OWN_SEQUENCE: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
pub fn sequence() -> u32 {
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}
fn matches_write(own: u32, current: u32) -> bool {
    own != 0 && own == current
}
pub fn should_suppress() -> bool {
    // 锁被之前的 panic 投毒时也要继续工作：监听线程不能因此死掉。
    let own = OWN_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner());
    matches_write(*own, sequence())
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;

    const CF_HDROP: u32 = 15;

    pub fn has_files() -> bool {
        unsafe { IsClipboardFormatAvailable(CF_HDROP) != 0 }
    }

    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    fn open() -> Option<OpenGuard> {
        for _ in 0..5 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(OpenGuard);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    pub fn read_file_paths() -> Vec<String> {
        if !has_files() {
            return Vec::new();
        }
        let Some(_g) = open() else {
            return Vec::new();
        };
        let h = unsafe { GetClipboardData(CF_HDROP) };
        if h.is_null() {
            return Vec::new();
        }
        let hdrop = h as *mut core::ffi::c_void;
        let count = unsafe { DragQueryFileW(hdrop as _, 0xFFFF_FFFF, std::ptr::null_mut(), 0) };
        let mut out = Vec::new();
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop as _, i, std::ptr::null_mut(), 0) };
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let n = unsafe { DragQueryFileW(hdrop as _, i, buf.as_mut_ptr(), buf.len() as u32) };
            if n > 0 {
                // 防御：第二次调用返回的长度若超过本地缓冲，夹紧而不是切片 panic。
                let n = (n as usize).min(buf.len());
                out.push(String::from_utf16_lossy(&buf[..n]));
            }
        }
        out
    }

    /// 写 text 到剪贴板（用 Win32 直接写 CF_UNICODETEXT）。
    pub fn set_text(text: &str) -> bool {
        use windows_sys::Win32::Foundation::GlobalFree;
        use windows_sys::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
        use windows_sys::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
        let _g = match open() {
            Some(g) => g,
            None => return false,
        };
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        let h = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
        if h.is_null() {
            return false;
        }
        let p = unsafe { GlobalLock(h as _) };
        if p.is_null() {
            // GlobalLock 失败时内存所有权仍在我们手里，必须释放，否则每次失败泄漏一块 GMEM。
            unsafe { GlobalFree(h) };
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p as *mut u16, wide.len());
            GlobalUnlock(h as _);
        }
        if unsafe { EmptyClipboard() } == 0 {
            unsafe { GlobalFree(h) };
            return false;
        }
        let r = unsafe { SetClipboardData(13, h as HANDLE) };
        if r.is_null() {
            // SetClipboardData 失败不会接管内存，同样需要自己释放。
            unsafe { GlobalFree(h) };
            return false;
        }
        true
    }

    /// 写文件列表到剪贴板（CF_HDROP）。
    pub fn set_files(paths: &[String]) -> bool {
        use windows_sys::Win32::Foundation::GlobalFree;
        use windows_sys::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
        use windows_sys::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
        let _g = match open() {
            Some(g) => g,
            None => return false,
        };
        // DROPFILES(20 bytes) + UTF-16 path list + double NUL
        let mut wides: Vec<u16> = Vec::new();
        for p in paths {
            wides.extend(p.encode_utf16());
            wides.push(0);
        }
        if wides.last() != Some(&0) {
            wides.push(0);
        }
        wides.push(0);
        let bytes = 20 + wides.len() * 2;
        let h = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
        if h.is_null() {
            return false;
        }
        let p = unsafe { GlobalLock(h as _) } as *mut u8;
        if p.is_null() {
            unsafe { GlobalFree(h) };
            return false;
        }
        unsafe {
            std::ptr::write_bytes(p, 0, 20);
            *(p as *mut u32) = 20; // pFiles
            *(p.add(16) as *mut i32) = 1; // fWide
            std::ptr::copy_nonoverlapping(wides.as_ptr() as *const u8, p.add(20), wides.len() * 2);
            GlobalUnlock(h as _);
        }
        if unsafe { EmptyClipboard() } == 0 {
            unsafe { GlobalFree(h) };
            return false;
        }
        let r = unsafe { SetClipboardData(CF_HDROP, h as HANDLE) };
        if r.is_null() {
            unsafe { GlobalFree(h) };
            return false;
        }
        true
    }
}

#[cfg(not(windows))]
mod win {
    pub fn has_files() -> bool {
        false
    }
    pub fn read_file_paths() -> Vec<String> {
        vec![]
    }
    pub fn set_text(_t: &str) -> bool {
        false
    }
    pub fn set_files(_p: &[String]) -> bool {
        false
    }
}

fn prepare_image(png: &[u8]) -> Option<arboard::ImageData<'static>> {
    let rgba = image::load_from_memory(png).ok()?.into_rgba8();
    let (w, h) = rgba.dimensions();
    Some(arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: std::borrow::Cow::Owned(rgba.into_raw()),
    })
}

pub struct Captured {
    pub kind: String,
    pub content: Vec<u8>,
    pub preview: String,
    pub size: i64,
    pub char_count: i64,
    pub language: String,
}

fn looks_like_url(s: &str) -> bool {
    (s.starts_with("http://") || s.starts_with("https://")) && !s.chars().any(|c| c.is_whitespace())
}

fn detect_language(s: &str) -> String {
    // 简化版的 chroma 语言检测：只覆盖常见语言，命中不了返回空（显示 Code）。
    let t = s.trim_start();
    if t.starts_with("package main") || (t.contains("func ") && t.contains(":= ")) {
        return "go".into();
    }
    if t.contains("def ") && t.contains(':') {
        return "python".into();
    }
    if t.contains("fn ") && (t.contains("let ") || t.contains("->")) {
        return "rust".into();
    }
    if t.contains("function ") || t.contains("=>") || t.contains("const ") {
        return "javascript".into();
    }
    if t.contains("interface ") && t.contains(':') && (t.contains("type ") || t.contains("export "))
    {
        return "typescript".into();
    }
    if t.trim_start().starts_with('{') && t.contains("\":") {
        return "json".into();
    }
    if s.contains("</") && s.contains(">") {
        return "html".into();
    }
    if s.contains("SELECT ") && s.contains(" FROM ") {
        return "sql".into();
    }
    if t.starts_with("#!/bin/") || t.starts_with("#!/usr/") {
        return "shell".into();
    }
    if t.starts_with("<svg") {
        return "xml".into();
    }
    String::new()
}

fn classify_text(s: &str) -> (String, String) {
    let t = s.trim();
    if t.is_empty() {
        return ("text".into(), String::new());
    }
    if looks_like_url(t) {
        return ("link".into(), String::new());
    }
    // 中文为主的笔记不要判成 code
    let cjk = t
        .chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count();
    if cjk * 3 < t.chars().count() {
        if t.contains('\n')
            && (t.contains('{') || t.contains('}') || t.contains(';') || t.contains('='))
        {
            return ("code".into(), detect_language(t));
        }
        if t.starts_with("package ")
            || t.starts_with("def ")
            || t.starts_with("fn ")
            || t.starts_with("function ")
        {
            return ("code".into(), detect_language(t));
        }
    }
    ("text".into(), String::new())
}

fn truncate_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// 读一次当前剪贴板；返回 None 表示空或未识别。
pub fn capture() -> Option<Captured> {
    // 1) 文件优先（避免 CF_HDROP 伴随的文本被当成文本）
    if win::has_files() {
        let paths = win::read_file_paths();
        if !paths.is_empty() {
            let names: Vec<String> = paths
                .iter()
                .map(|p| {
                    std::path::Path::new(p)
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.clone())
                })
                .collect();
            let size: i64 = paths
                .iter()
                .map(|p| std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0))
                .sum();
            return Some(Captured {
                kind: "file".into(),
                content: paths.join("\n").into_bytes(),
                preview: names.join("\n"),
                size,
                char_count: paths.len() as i64,
                language: String::new(),
            });
        }
    }
    // 2) 文本
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(text) = cb.get_text() {
            if !text.is_empty() {
                let s = text.trim().to_string();
                let (kind, lang) = classify_text(&s);
                let size = text.len() as i64;
                let char_count = text.chars().count() as i64;
                return Some(Captured {
                    kind,
                    content: text.into_bytes(),
                    preview: truncate_chars(&s, 200),
                    size,
                    char_count,
                    language: lang,
                });
            }
        }
    }
    // 3) 图片
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(img) = cb.get_image() {
            let (w, h) = (img.width as u32, img.height as u32);
            if w == 0 || h == 0 {
                return None;
            }
            let rgba = image::RgbaImage::from_raw(w, h, img.bytes.into_owned())?;
            let mut png = Vec::new();
            let ok = image::DynamicImage::ImageRgba8(rgba)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .is_ok();
            if !ok || png.is_empty() {
                return None;
            }
            let sz = png.len() as i64;
            let preview = format!("[image] {}x{} · {}", w, h, format_size(sz));
            return Some(Captured {
                kind: "image".into(),
                content: png,
                preview,
                size: sz,
                char_count: 0,
                language: String::new(),
            });
        }
    }
    None
}

/// Return the exact revision used for focus-confirmed paste.
pub fn write_item(kind: &str, content: &[u8], current: impl FnOnce() -> bool) -> Option<u32> {
    // 写剪贴板在后台线程执行；任何 panic（图片解码 / arboard / 外部 current()）都收敛成
    // 写入失败（None），不要把这条工作线程带走、也不要投毒 OWN_SEQUENCE。
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        write_item_inner(kind, content, current)
    })) {
        Ok(v) => v,
        Err(_) => {
            crate::logging::error("clipboard write panicked; treated as write failure");
            None
        }
    }
}

fn write_item_inner(kind: &str, content: &[u8], current: impl FnOnce() -> bool) -> Option<u32> {
    if content.is_empty() {
        return None;
    }
    // Image decode must not hold the listener gate or delay a newer operation.
    let image = if kind == "image" {
        Some(prepare_image(content)?)
    } else {
        None
    };
    // current() 是调用方回调（可能拿 State 锁）；先求值，再进 OWN_SEQUENCE 临界区，
    // 避免持锁回调导致的锁序问题/投毒级联。
    if !current() {
        return None;
    }
    let mut own = OWN_SEQUENCE.lock().unwrap_or_else(|e| e.into_inner());
    let ok = match kind {
        "image" => arboard::Clipboard::new().ok()?.set_image(image?).is_ok(),
        "file" => {
            let paths: Vec<_> = String::from_utf8_lossy(content)
                .lines()
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect();
            !paths.is_empty() && win::set_files(&paths)
        }
        _ => win::set_text(&String::from_utf8_lossy(content)),
    };
    if !ok {
        return None;
    }
    *own = sequence();
    Some(*own)
}

#[test]
fn only_the_exact_nonzero_self_write_is_suppressed() {
    assert!(matches_write(7, 7));
    assert!(!matches_write(7, 8));
    assert!(!matches_write(0, 0));
    assert!(!matches_write(u32::MAX, 1));
}

/// 供 app/统计使用：返回预览（已使用 clip 模块构造）。
pub fn _unused(_it: &ClipItem) {}

/// 事件驱动的剪贴板监听：创建一个 message-only 窗口并注册 AddClipboardFormatListener。
/// 回调在本监听线程上执行（不要在里面直接操作 UI；通过 invoke_from_event_loop 回主线程）。
#[cfg(windows)]
pub fn spawn_listener<F: Fn() + Send + 'static>(cb: F) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::DataExchange::{
        AddClipboardFormatListener, RemoveClipboardFormatListener,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE, WNDCLASSW,
    };

    // Builder：线程创建失败可记录（不再 panic 到调用方/主线程）；命名便于 panic 日志定位。
    let spawned = std::thread::Builder::new()
        .name("clipboard-listener".into())
        .spawn(move || unsafe {
            unsafe extern "system" fn wndproc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            let class_name: Vec<u16> = "ArpeggioClipboardListener\0".encode_utf16().collect();
            let hinstance = GetModuleHandleW(std::ptr::null());
            let mut wc = WNDCLASSW::default();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinstance;
            wc.lpszClassName = class_name.as_ptr();
            RegisterClassW(&wc); // 同一进程仅注册一次；已存在也无妨

            let title: Vec<u16> = "Arpeggio Clipboard Listener\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                crate::logging::error("clipboard listener: CreateWindowExW failed");
                return;
            }
            if AddClipboardFormatListener(hwnd) == 0 {
                crate::logging::error(&format!(
                    "clipboard listener: AddClipboardFormatListener failed: err={}",
                    windows_sys::Win32::Foundation::GetLastError()
                ));
                DestroyWindow(hwnd);
                return;
            }
            let mut msg = MSG::default();
            loop {
                let r = GetMessageW(&mut msg, hwnd, 0, 0);
                if r == -1 {
                    crate::logging::error(&format!(
                        "clipboard listener: GetMessageW failed: err={}",
                        windows_sys::Win32::Foundation::GetLastError()
                    ));
                    break;
                }
                if r == 0 {
                    break;
                }
                if msg.message == WM_CLIPBOARDUPDATE {
                    // 回调 panic 不能带走监听线程：记日志后继续收下一条 WM_CLIPBOARDUPDATE。
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb())).is_err() {
                        crate::logging::error(
                            "clipboard listener: callback panicked; listener keeps running",
                        );
                    }
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            RemoveClipboardFormatListener(hwnd);
            DestroyWindow(hwnd);
        });
    if let Err(e) = spawned {
        crate::logging::error(&format!("clipboard listener thread spawn failed: {e}"));
    }
}

#[cfg(not(windows))]
pub fn spawn_listener<F: Fn() + Send + 'static>(_cb: F) {}
