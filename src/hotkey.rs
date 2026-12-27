//! 事件驱动的全局热键（Win32 RegisterHotKey + 阻塞 GetMessageW，单个线程，无轮询）。
#![cfg(windows)]

use std::sync::mpsc;
use std::thread;

#[derive(Clone, Debug)]
pub struct HotkeySpec {
    pub id: u32,
    pub mods: u32,
    pub vk: u32,
}

pub fn parse_mods(names: &[String]) -> u32 {
    let mut m = 0u32;
    for n in names {
        match n.to_lowercase().as_str() {
            "alt" => m |= 0x0001, // MOD_ALT
            "ctrl" | "control" => m |= 0x0002,
            "shift" => m |= 0x0004,
            "win" | "super" | "cmd" | "meta" => m |= 0x0008,
            _ => {}
        }
    }
    m
}

pub fn vk_from_name(key: &str) -> Option<u32> {
    let k = key.trim();
    if k.len() == 1 {
        let c = k.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase() as u32);
        }
        return match c {
            '\u{60}' | '~' => Some(0xC0),
            '-' | '_' => Some(0xBD),
            '=' | '+' => Some(0xBB),
            '[' | '{' => Some(0xDB),
            ']' | '}' => Some(0xDD),
            '\\' | '|' => Some(0xDC),
            ';' | ':' => Some(0xBA),
            '\'' | '"' => Some(0xDE),
            ',' | '<' => Some(0xBC),
            '.' | '>' => Some(0xBE),
            '/' | '?' => Some(0xBF),
            ' ' => Some(0x20),
            _ => None,
        };
    }
    match k.to_lowercase().as_str() {
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "enter" | "return" => Some(0x0D),
        "esc" | "escape" => Some(0x1B),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        other => {
            if let Some(num) = other.strip_prefix('f') {
                if let Ok(n) = num.parse::<u32>() {
                    if (1..=24).contains(&n) {
                        return Some(0x6F + n);
                    }
                }
            }
            None
        }
    }
}

pub fn parse_hotkey(mod_names: &[String], key: &str) -> Option<(u32, u32)> {
    let mods = parse_mods(mod_names);
    if mods == 0 {
        return None;
    }
    let vk = vk_from_name(key)?;
    Some((mods, vk))
}

pub struct HotkeyService {
    tid: u32,
}

impl Drop for HotkeyService {
    fn drop(&mut self) {
        if self.tid != 0 {
            let ok = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    self.tid, 0x0012, /* WM_QUIT */
                    0, 0,
                )
            };
            if ok == 0 {
                crate::logging::error(&format!(
                    "hotkey: PostThreadMessageW(WM_QUIT) failed: tid={} err={}",
                    self.tid,
                    unsafe { windows_sys::Win32::Foundation::GetLastError() }
                ));
            }
        }
    }
}

/// 在一条专用线程上注册全部热键；GetMessageW 阻塞等待 WM_HOTKEY（零空转）。
pub fn spawn_hotkeys(specs: Vec<HotkeySpec>, cb: impl Fn(u32) + Send + 'static) -> HotkeyService {
    let (tx, rx) = mpsc::channel::<u32>();
    let spawned = thread::Builder::new()
        .name("hotkey-listener".into())
        .spawn(move || {
            use windows_sys::Win32::Foundation::GetLastError;
            use windows_sys::Win32::System::Threading::GetCurrentThreadId;
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

            let tid = unsafe { GetCurrentThreadId() };
            let _ = tx.send(tid);
            let mut registered: Vec<i32> = Vec::new();
            for s in &specs {
                let ok = unsafe {
                    RegisterHotKey(
                        std::ptr::null_mut(),
                        s.id as i32,
                        s.mods | 0x4000, /* MOD_NOREPEAT */
                        s.vk,
                    )
                };
                if ok != 0 {
                    registered.push(s.id as i32);
                } else {
                    crate::logging::error(&format!(
                        "hotkey register failed: id={} mods={:#x} vk={:#x} err={}",
                        s.id,
                        s.mods,
                        s.vk,
                        unsafe { GetLastError() }
                    ));
                }
            }
            loop {
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                if r == -1 {
                    crate::logging::error(&format!("hotkey: GetMessageW failed: err={}", unsafe {
                        GetLastError()
                    }));
                    break;
                }
                if r == 0 {
                    break;
                }
                if msg.message == WM_HOTKEY {
                    let id = msg.wParam as u32;
                    // 回调 panic 不能带走整条热键线程（否则之后热键全部失效）。
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(id))).is_err() {
                        crate::logging::error(&format!(
                            "hotkey callback panicked: id={id}; listener keeps running"
                        ));
                    }
                }
            }
            for id in registered {
                let ok = unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
                if ok == 0 {
                    crate::logging::error(&format!(
                        "hotkey unregister failed: id={id} err={}",
                        unsafe { GetLastError() }
                    ));
                }
            }
        });
    if let Err(e) = spawned {
        crate::logging::error(&format!("hotkey listener thread spawn failed: {e}"));
        return HotkeyService { tid: 0 };
    }
    let tid = match rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(tid) => tid,
        Err(e) => {
            crate::logging::error(&format!("hotkey listener startup handshake failed: {e}"));
            0
        }
    };
    HotkeyService { tid }
}
