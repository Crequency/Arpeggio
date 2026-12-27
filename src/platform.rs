//! Windows 平台粘合：前台窗口捕获/恢复、模拟 Ctrl+V、窗口定位、自动隐藏辅助等。
#![cfg(windows)]

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DestroyWindow, EnumWindows, GetClientRect,
    GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWLP_HWNDPARENT, GWL_EXSTYLE, GWL_STYLE, STYLESTRUCT, SW_SHOW, WS_CAPTION,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};

/// 在 `extern "system"` 回调里兜住 panic：unwind 越过非 unwind ABI 边界会直接 abort 进程，
/// 所以自有逻辑一律经这里执行；Err 记日志后返回调用方给的默认 LRESULT。
fn ffi_guard<R>(what: &str, fallback: R, f: impl FnOnce() -> R) -> R {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(_) => {
            crate::logging::error(&format!(
                "panic caught at FFI boundary: {what} (continuing with fallback result)"
            ));
            fallback
        }
    }
}

/// Let the Windows heap manager decommit unused blocks after shader compilation.
/// This does not evict live working-set pages or change process memory limits.
pub fn release_unused_heap_pages() {
    use windows_sys::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION (winnt.h): version 1, reserved flags zero.
    let info = [1_u32, 0];
    unsafe {
        HeapSetInformation(
            std::ptr::null_mut(),
            HeapOptimizeResources,
            info.as_ptr().cast(),
            std::mem::size_of_val(&info),
        );
    }
}

/// The DX12 swapchain already waits for the next frame. Request a normal
/// WM_PAINT without waiting for a second, rounded Slint refresh timer.
pub fn request_wheel_paint() {
    let hwnd = our_window() as HWND;
    if !hwnd.is_null() {
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

pub fn foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// 找本进程的顶层窗口（Slint 主窗口）：按 PID + 标题 "Arpeggio" 过滤。
/// Slint 还会创建一个用于唤醒事件循环的 "Winit Thread Event Target" 小窗口，必须排除它。
pub fn our_window() -> isize {
    let cached = STYLE_GUARD_HWND.load(std::sync::atomic::Ordering::Relaxed);
    if cached != 0 && unsafe { IsWindow(cached as HWND) } != 0 {
        return cached;
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        ffi_guard("our_window::cb", 1, || {
            let mut wpid: u32 = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut wpid);
            }
            if wpid == std::process::id() {
                let mut buf = [0u16; 64];
                let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
                if n > 0 {
                    // 防御：返回值夹紧到本地缓冲长度再切片。
                    let n = (n as usize).min(buf.len());
                    if String::from_utf16_lossy(&buf[..n]) == "Arpeggio" {
                        unsafe {
                            *(lparam as *mut isize) = hwnd as isize;
                        }
                        return 0;
                    }
                }
            }
            1
        })
    }
    let mut found: isize = 0;
    unsafe {
        EnumWindows(Some(cb), &mut found as *mut isize as LPARAM);
    }
    if found != 0 {
        return found;
    }
    // 退化：同 PID 可见窗口里面积最大的（通常是主窗口）
    unsafe extern "system" fn cb_area(hwnd: HWND, lparam: LPARAM) -> BOOL {
        ffi_guard("our_window::cb_area", 1, || {
            let mut wpid: u32 = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut wpid);
            }
            if wpid == std::process::id() {
                let mut r: RECT = unsafe { std::mem::zeroed() };
                unsafe {
                    GetWindowRect(hwnd, &mut r);
                }
                let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
                let state = lparam as *mut (isize, i64);
                if area > unsafe { (*state).1 } {
                    unsafe {
                        (*state).0 = hwnd as isize;
                        (*state).1 = area;
                    }
                }
            }
            1
        })
    }
    let mut state: (isize, i64) = (0, 0);
    unsafe {
        EnumWindows(Some(cb_area), &mut state as *mut _ as LPARAM);
    }
    state.0
}

/// winit 0.30 lazily builds its keyboard layout table on the first
/// modifier query, normally inside WM_SETFOCUS. An out-of-client move
/// on our hidden HWND uses the same query, without sending a key,
/// changing focus or moving the system pointer.
pub fn warm_modifiers() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindowVisible, SendMessageW, WM_MOUSEMOVE,
    };
    let hwnd = our_window() as HWND;
    if !hwnd.is_null() && unsafe { IsWindowVisible(hwnd) } == 0 {
        let _span = crate::perf::span("warm_modifiers");
        unsafe {
            SendMessageW(hwnd, WM_MOUSEMOVE, 0, -1);
        }
    }
}

pub fn motion_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled: BOOL = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut BOOL).cast(),
            0,
        );
    }
    enabled != 0
}

pub fn activate_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let h = hwnd as HWND;
    unsafe {
        // 保持输入队列独立。临时 AttachThreadInput 后，即使前台 HWND 正确，
        // 面板也可能收不到下一次 WM_ACTIVATE，导致失焦隐藏和材质状态失步。
        ShowWindow(h, SW_SHOW);
        BringWindowToTop(h);
        SetForegroundWindow(h);
    }
}

/// 发送 Ctrl+V 到当前前台窗口。
pub fn simulate_ctrl_v() {
    unsafe {
        keybd_event(0x11, 0, 0, 0); // VK_CONTROL down
        keybd_event(0x56, 0, 0, 0); // 'V' down
        keybd_event(0x56, 0, 0x0002, 0); // 'V' up
        keybd_event(0x11, 0, 0x0002, 0); // VK_CONTROL up
    }
}

pub fn set_topmost(hwnd: isize, on: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    let after: HWND = if on {
        (-1isize) as HWND
    } else {
        (-2isize) as HWND
    };
    // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE。旧 flags 误带 SWP_NOZORDER，
    // 会导致 after=HWND_TOPMOST 被忽略，置顶/取消置顶都无效。
    unsafe { SetWindowPos(hwnd as HWND, after, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010) != 0 }
}

/// 把窗口移动到主屏工作区中央（等价于 windowPosition=center）。
pub fn center_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as HWND, &mut r) == 0 {
            return;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let sw = GetSystemMetrics(0);
        let sh = GetSystemMetrics(1);
        let x = (sw - w) / 2;
        let y = (sh - h) / 2;
        SetWindowPos(
            hwnd as HWND,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            0x0001 | 0x0004 | 0x0010,
        );
    }
}

pub fn get_cursor_pos() -> (i32, i32) {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// 单实例锁：同一数据目录只允许一个进程。若已存在，尝试把已存在窗口带到前台。
/// 返回 true 表示当前进程获得所有权，可以继续启动。
pub fn acquire_single_instance(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE};
    let mut wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wname.as_mut_ptr()) };
    if handle.is_null() {
        return true;
    } // 失败时放行，避免因锁问题完全无法启动
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let mut class: Vec<u16> = "Window Class\0".encode_utf16().collect();
        let mut title: Vec<u16> = "Arpeggio\0".encode_utf16().collect();
        let hwnd = unsafe { FindWindowW(class.as_mut_ptr(), title.as_mut_ptr()) };
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
        false
    } else {
        let _ = handle; // 进程退出时由系统释放
        true
    }
}

pub fn window_origin(hwnd: isize) -> Option<(i32, i32)> {
    if hwnd == 0 {
        return None;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as HWND, &mut r) == 0 {
            return None;
        }
        Some((r.left, r.top))
    }
}

pub fn move_window(hwnd: isize, x: i32, y: i32) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        SetWindowPos(
            hwnd as HWND,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            0x0001 | 0x0004 | 0x0010,
        );
    }
}

/// windowPosition=follow：窗口左上角对齐鼠标位置，并限制在主屏内。
pub fn position_at_cursor(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as HWND, &mut r) == 0 {
            return;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let (mx, my) = get_cursor_pos();
        let sw = GetSystemMetrics(0);
        let sh = GetSystemMetrics(1);
        let x = mx.clamp(0, (sw - w).max(0));
        let y = my.clamp(0, (sh - h).max(0));
        move_window(hwnd, x, y);
    }
}

// ───────────────── 自绘顶层窗口：不是 tool window，也永不进任务栏 ─────────────────
//
// 主窗口是完全自绘的无边框窗口，用户要求它:
//   1. 不带 WS_EX_TOOLWINDOW（在系统看来就是普通顶层窗口，而不是工具窗口）；
//   2. 永远不出现在任务栏里。
//
// 做法：
//   * EXSTYLE 里始终清掉 WS_EX_TOOLWINDOW / WS_EX_APPWINDOW；
//   * 进程内创建一个隐藏的 owner 顶层窗口，把主窗口的 GWLP_HWNDPARENT 指向它。
//     owned window 且没有 WS_EX_APPWINDOW 时，Shell 不会给它任务栏按钮，
//     因此不需要 tool window 这类副作用明显的 hack；
//   * winit 每次 show/hide 都会用 SetWindowLong(GWL_EXSTYLE) 重算样式
//     （其中包含 WS_EX_APPWINDOW），所以装一个窗口子类在 WM_STYLECHANGING
//     里把这两位抹掉，避免窗口出现瞬间任务栏闪出一个按钮。
//
// 副作用（已确认，属于可接受范围）：owned window 不会进 Alt+Tab；对剪贴板
// 弹窗/托盘常驻程序这是期望行为。owner 是隐藏窗口，不影响焦点、置顶、Mica
// 与 Slint 自己的窗口过程。

/// 主窗口 EXSTYLE 中必须始终清除的位。
const CUSTOM_WINDOW_EXSTYLE_MASK: isize = (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW) as isize;

/// 清掉 tool window / app window 位。纯逻辑，单测覆盖。
fn sanitize_exstyle(bits: isize) -> isize {
    bits & !CUSTOM_WINDOW_EXSTYLE_MASK
}

/// 进入 Mica client-only 模式后，主窗口 STYLE 中必须清除的位。
/// 系统只会在带 WS_CAPTION 的窗口上绘制 DWM caption buttons；其余三位与
/// WS_CAPTION 一起构成原生标题栏/系统菜单的状态，保持既有 captionless 约定。
const CUSTOM_WINDOW_STYLE_MASK: isize =
    (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;

/// 清掉 caption 家族样式位，保留 WS_THICKFRAME / WS_VISIBLE / WS_CLIPCHILDREN 等
/// winit 仍需要的位。纯逻辑，单测覆盖。
fn sanitize_window_style(bits: isize) -> isize {
    bits & !CUSTOM_WINDOW_STYLE_MASK
}

/// 隐藏 owner 窗口句柄；进程生命周期内只创建一次，0 表示还没创建或创建失败。
static OWNER_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// 已安装样式守卫子类的窗口句柄；0 表示还没装（或安装失败）。
static STYLE_GUARD_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// 与 Mica（0x4D494341）、滚轮（0x41525057）子类不同的子类 ID。
const STYLE_GUARD_SUBCLASS_ID: usize = 0x41525347; // "ARSG"
/// WM_STYLECHANGING：SetWindowLong 真正写入样式前发给窗口的消息。
const WM_STYLECHANGING_MSG: u32 = 0x007C;

/// 创建（或复用）隐藏的 owner 顶层窗口。失败时返回 0，调用方退回普通窗口
/// （此时任务栏行为回到系统默认，但窗口仍然不是 tool window）。
fn ensure_owner_window() -> isize {
    let existing = OWNER_HWND.load(std::sync::atomic::Ordering::SeqCst);
    if existing != 0 && unsafe { IsWindow(existing as HWND) } != 0 {
        return existing;
    }
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let title: Vec<u16> = "ArpeggioOwner\0".encode_utf16().collect();
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    // WS_POPUP + 不带 WS_VISIBLE：一个永远不显示的普通顶层窗口，用作 owner。
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        crate::logging::info("owner window create failed; main window stays unowned");
        return 0;
    }
    OWNER_HWND.store(hwnd as isize, std::sync::atomic::Ordering::SeqCst);
    crate::logging::info(&format!(
        "hidden owner window created: hwnd={}",
        hwnd as isize
    ));
    hwnd as isize
}

/// 把主窗口塑造成「普通、完全自绘、永不进任务栏」的顶层窗口。幂等。
///
/// 必须在第一次 show() 之前调用一次（app::run 里 AppWindow 创建后立刻调用），
/// 之后每次显示再调用也无副作用（用于兜底和窗口重建）。
pub fn configure_custom_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let h = hwnd as HWND;
    unsafe {
        install_style_guard(h);
        let owner = ensure_owner_window();
        if owner != 0 && GetWindowLongPtrW(h, GWLP_HWNDPARENT) != owner {
            SetWindowLongPtrW(h, GWLP_HWNDPARENT, owner);
            crate::logging::info(&format!(
                "main window owner set: hwnd={hwnd}, owner={owner}"
            ));
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let sanitized = sanitize_exstyle(ex);
        if sanitized != ex {
            SetWindowLongPtrW(h, GWL_EXSTYLE, sanitized);
            crate::logging::info(&format!(
                "main window exstyle sanitized: {ex:#x} -> {sanitized:#x}"
            ));
            // EXSTYLE 变化后刷新一次非客户区，Shell 才会按新样式重新归属窗口。
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020, // NOSIZE|NOMOVE|NOZORDER|NOACTIVATE|FRAMECHANGED
            );
        }
        // show() 时 winit 会用它的 WindowFlags 重写整个 STYLE（含 WS_CAPTION）。
        // 样式守卫通常已经在 WM_STYLECHANGING 里拦住；这里在 show 之后再兜底清一次，
        // 这样即使子类安装失败或 STYLE 在守卫之前被写入，也不会留下原生 caption buttons。
        if MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
            set_mica_captionless(h);
        }
    }
}

/// 进程退出时清理隐藏 owner 窗口。主窗口是它的 owned window，会被系统连带销毁，
/// 因此先解除 owner 关联，避免销毁时连带拆掉 Slint 还持有的主窗口。
pub fn destroy_owner_window() {
    let owner = OWNER_HWND.swap(0, std::sync::atomic::Ordering::SeqCst);
    if owner == 0 {
        return;
    }
    unsafe {
        let main = our_window();
        if main != 0 && GetWindowLongPtrW(main as HWND, GWLP_HWNDPARENT) == owner {
            SetWindowLongPtrW(main as HWND, GWLP_HWNDPARENT, 0);
        }
        if IsWindow(owner as HWND) != 0 {
            DestroyWindow(owner as HWND);
        }
    }
}

thread_local! {
    static ACTIVATION: std::cell::RefCell<Option<std::rc::Rc<dyn Fn(bool)>>> =
        const { std::cell::RefCell::new(None) };
}
pub fn on_activation(f: impl Fn(bool) + 'static) {
    // 存 Rc：派发时先 clone 再释放 RefCell 借用，避免持借用调用用户回调时重入 panic。
    ACTIVATION.with(|cb| *cb.borrow_mut() = Some(std::rc::Rc::new(f)));
}

/// 在 WM_STYLECHANGING 里抹掉 tool window / app window 位：winit 每次
/// show/hide 重写 EXSTYLE 时都会带 WS_EX_APPWINDOW，这里保证它写不进去。
/// 进入 Mica client-only 后还必须同步拦住 STYLE：winit 在 show/hide、DPI 变化、
/// 最大化/还原等 WindowFlags 变化时会用 SetWindowLong(GWL_STYLE) 重算整套 STYLE，
/// 每次都会带回 WS_CAPTION，而 DWM 随后又会在扩展 frame 的右上角画系统按钮。
unsafe extern "system" fn style_guard_subclass(
    hwnd: HWND,
    umsg: u32,
    wparam: usize,
    lparam: isize,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_ACTIVATE, WM_NCDESTROY};
    // 自有逻辑整体兜 panic：panic 越过 extern "system" 边界会 abort 整个进程。
    let _ = ffi_guard("style_guard_subclass", (), || {
        let _message = if crate::perf::enabled() {
            match umsg {
                0x0006 => Some(crate::perf::span("wm_activate")),
                0x0007 => Some(crate::perf::span("wm_setfocus")),
                0x0018 => Some(crate::perf::span("wm_show")),
                0x0086 => Some(crate::perf::span("wm_ncactivate")),
                0x0281 => Some(crate::perf::span("wm_ime_context")),
                0x0047 => Some(crate::perf::span("wm_position")),
                _ => None,
            }
        } else {
            None
        };
        if umsg == WM_ACTIVATE {
            // 只判断“有没有回调”，不在这里执行；try_borrow 防重入。
            let has_cb =
                ACTIVATION.with(|cb| cb.try_borrow().map(|b| b.is_some()).unwrap_or(false));
            if has_cb {
                let active = wparam & 0xffff != 0;
                let dispatched = slint::invoke_from_event_loop(move || {
                    // 先 clone Rc 并释放 RefCell 借用，再调用户回调；回调 panic 也不能掀翻事件循环。
                    let cb = ACTIVATION
                        .with(|cb| cb.try_borrow().ok().and_then(|b| b.as_ref().cloned()));
                    if let Some(f) = cb {
                        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(active)))
                            .is_err()
                        {
                            crate::logging::error(
                            "activation callback panicked; ignored to keep the event loop alive",
                        );
                        }
                    }
                });
                if let Err(e) = dispatched {
                    crate::logging::error(&format!(
                        "activation dispatch to event loop failed: {e}"
                    ));
                }
            }
        }
        if umsg == WM_NCDESTROY {
            for cached in [&STYLE_GUARD_HWND, &WHEEL_SUBCLASS_HWND] {
                let _ = cached.compare_exchange(
                    hwnd as isize,
                    0,
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
        }
        if umsg == WM_STYLECHANGING_MSG {
            let ss = lparam as *mut STYLESTRUCT;
            if !ss.is_null() {
                if wparam as i32 == GWL_EXSTYLE {
                    (*ss).styleNew = sanitize_exstyle((*ss).styleNew as isize) as u32;
                } else if wparam as i32 == GWL_STYLE
                    && MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed)
                {
                    (*ss).styleNew = sanitize_window_style((*ss).styleNew as isize) as u32;
                }
            }
        }
    });
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam)
}

fn install_style_guard(hwnd: HWND) {
    if STYLE_GUARD_HWND.swap(hwnd as isize, std::sync::atomic::Ordering::SeqCst) == hwnd as isize {
        return;
    }
    let ok = unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(
            hwnd,
            Some(style_guard_subclass),
            STYLE_GUARD_SUBCLASS_ID,
            0,
        )
    };
    if ok == 0 {
        STYLE_GUARD_HWND.store(0, std::sync::atomic::Ordering::SeqCst);
        crate::logging::info(&format!(
            "style guard subclass install failed: hwnd={}",
            hwnd as isize
        ));
    }
}

/// Windows 原生“另存为”对话框。filters 传 [(描述, 通配符)]；用户取消返回 None。
pub fn save_file_dialog(
    default_name: &str,
    filters: &[(&str, &str)],
    def_ext: &str,
    title: &str,
) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };
    let mut buf: Vec<u16> = default_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut filt: Vec<u16> = Vec::new();
    for (desc, pat) in filters {
        filt.extend(desc.encode_utf16());
        filt.push(0);
        filt.extend(pat.encode_utf16());
        filt.push(0);
    }
    filt.push(0);
    let ext: Vec<u16> = def_ext.encode_utf16().chain(std::iter::once(0)).collect();
    let ttl: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ofn = OPENFILENAMEW::default();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = our_window() as HWND;
    ofn.lpstrFilter = filt.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.lpstrTitle = ttl.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &buf[..len],
    )))
}

/// Windows 11 无边框窗口：DWM 圆角 + 1px glass frame 让系统绘制窗口阴影。
pub fn apply_window_chrome(hwnd: isize) {
    // Mica 已将整个客户区扩展为玻璃，后续激活不能再把边距缩成 1px。
    if hwnd == 0 || MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    unsafe {
        let corner: i32 = 2; // DWMWCP_ROUND
        let _ = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd as HWND,
            33, // DWMWA_WINDOW_CORNER_PREFERENCE
            &corner as *const i32 as *const std::ffi::c_void,
            4,
        );
        let margins = windows_sys::Win32::UI::Controls::MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        let _ =
            windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea(hwnd as HWND, &margins);
    }
}

/// 当前是否按住鼠标左键（仅读取系统状态，不注入输入）。
pub fn left_mouse_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
}

/// 后台缩略图线程降优先级，避免图片解码抢占 UI/前台程序。
pub fn lower_current_thread_priority() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Windows 11 云母（Mica）背景。attribute 38 为 Win11 22H2+ 的 SYSTEMBACKDROP_TYPE，
/// 旧版本回退到 1029 的 MICA_EFFECT。返回是否成功启用了云母。
pub fn apply_mica(hwnd: isize, enabled: bool, dark: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    use windows_sys::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMNCRP_ENABLED,
        DWMWA_NCRENDERING_POLICY,
    };
    install_mica_subclass(hwnd as HWND);
    unsafe {
        let dark_mode: i32 = if dark { 1 } else { 0 };
        if MICA_LAST_DARK.swap(dark_mode as i8, std::sync::atomic::Ordering::Relaxed)
            != dark_mode as i8
        {
            let _ = DwmSetWindowAttribute(
                hwnd as HWND,
                20, // DWMWA_USE_IMMERSIVE_DARK_MODE
                &dark_mode as *const i32 as *const std::ffi::c_void,
                4,
            );
        }

        // 一旦首次启用过 Mica，就不再切换 backdrop / frame。
        // DWM 在运行中重新设置 SYSTEMBACKDROP_TYPE 或重算 frame 后会再次画标题栏。
        // 关闭时改由不透明 UI 覆盖即可，视觉上等价于关闭。
        if MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }

        let mica: i32 = 4; // DWMSBT_TABBEDWINDOW = Mica Alt（原生 Mica 变体，壁纸层次更明显）
        let margin = if enabled { -1 } else { 1 };
        let margins = windows_sys::Win32::UI::Controls::MARGINS {
            cxLeftWidth: margin,
            cxRightWidth: margin,
            cyTopHeight: margin,
            cyBottomHeight: margin,
        };

        if !enabled {
            let none: i32 = 1; // DWMSBT_NONE
            let _ = DwmSetWindowAttribute(
                hwnd as HWND,
                38,
                &none as *const i32 as *const std::ffi::c_void,
                4,
            );
            let off: i32 = 0;
            let _ = DwmSetWindowAttribute(
                hwnd as HWND,
                1029, // DWMWA_MICA_EFFECT (legacy)
                &off as *const i32 as *const std::ffi::c_void,
                4,
            );
            return true;
        }

        let hr = DwmSetWindowAttribute(
            hwnd as HWND,
            38,
            &mica as *const i32 as *const std::ffi::c_void,
            4,
        );
        let ok = if hr == 0 {
            true
        } else {
            let legacy: i32 = 1;
            DwmSetWindowAttribute(
                hwnd as HWND,
                1029,
                &legacy as *const i32 as *const std::ffi::c_void,
                4,
            ) == 0
        };
        if !ok {
            // 旧系统不支持时恢复 1px glass frame，配合 UI 的不透明回退。
            let fallback = windows_sys::Win32::UI::Controls::MARGINS {
                cxLeftWidth: 1,
                cxRightWidth: 1,
                cyTopHeight: 1,
                cyBottomHeight: 1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd as HWND, &fallback);
        } else {
            MICA_FRAME_CLIENT_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
            set_mica_captionless(hwnd as HWND);
            // 默认 DWMNCRP_USEWINDOWSTYLE 依赖已被清除的窗口样式。显式保留
            // DWM 非客户区渲染，让 Mica 随激活状态更新；按钮仍由样式守卫移除。
            let policy = DWMNCRP_ENABLED;
            let hr = DwmSetWindowAttribute(
                hwnd as HWND,
                DWMWA_NCRENDERING_POLICY as u32,
                (&policy as *const i32).cast(),
                std::mem::size_of_val(&policy) as u32,
            );
            if hr < 0 {
                crate::logging::error(&format!("DWM non-client rendering policy failed: {hr:#x}"));
            }
            let _ = DwmExtendFrameIntoClientArea(hwnd as HWND, &margins);
            refresh_window_frame(hwnd as HWND);
        }
        ok
    }
}

static MICA_FRAME_CLIENT_ONLY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static MICA_LAST_DARK: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
static MICA_SUBCLASS_INSTALLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 客户区占满窗口。WM_NCACTIVATE 保留默认处理，让 DWM 正常更新材质。
unsafe extern "system" fn mica_nc_subclass(
    hwnd: HWND,
    umsg: u32,
    wparam: usize,
    lparam: isize,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    let client_only = ffi_guard("mica_nc_subclass", false, || {
        umsg == windows_sys::Win32::UI::WindowsAndMessaging::WM_NCCALCSIZE
            && wparam != 0
            && MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed)
    });
    if client_only {
        return 0;
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam)
}

fn install_mica_subclass(hwnd: HWND) {
    if MICA_SUBCLASS_INSTALLED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let ok = unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(
            hwnd,
            Some(mica_nc_subclass),
            0x4D494341,
            0,
        )
    };
    if ok != 0 {
        MICA_SUBCLASS_INSTALLED.store(true, std::sync::atomic::Ordering::SeqCst);
    } else {
        // 安装失败不能先把标志置位，否则之后永不重试且无日志。
        crate::logging::error(&format!(
            "mica subclass install failed: hwnd={} err={}",
            hwnd as isize,
            unsafe { windows_sys::Win32::Foundation::GetLastError() }
        ));
    }
}

fn refresh_window_frame(hwnd: HWND) {
    const SWP_NOSIZE_NOMOVE_NOZORDER_NOACTIVATE_FRAMECHANGED: u32 =
        0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020;
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOSIZE_NOMOVE_NOZORDER_NOACTIVATE_FRAMECHANGED,
        );
    }
}

/// 去掉 WS_CAPTION / WS_SYSMENU 等位，让 DWM 在扩展 glass frame 后不再绘制原生标题栏/caption buttons。
/// 一旦进入过 Mica，就保持 captionless，避免开关切换时恢复样式与 DWM 扩展 frame 之间出现标题栏。
fn set_mica_captionless(hwnd: HWND) {
    unsafe {
        let cur = GetWindowLongPtrW(hwnd, GWL_STYLE) as isize;
        let sanitized = sanitize_window_style(cur);
        if sanitized != cur {
            SetWindowLongPtrW(hwnd, GWL_STYLE, sanitized);
        }
    }
}

/// 读取 Windows 用户当前的 AccentColor（注册表 DWORD 为 0xAABBGGRR）。
/// 读取失败时退回到 DWM colorization color（ARGB），再失败返回 None（UI 默认 #0078D4）。
pub fn system_accent_rgb() -> Option<(u8, u8, u8)> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\DWM\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "AccentColor\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut size: u32 = 4;
    let mut ty: u32 = 0;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            &mut ty,
            &mut data as *mut u32 as *mut std::ffi::c_void,
            &mut size,
        )
    };
    if err == 0 && size == 4 {
        return Some((
            (data & 0xff) as u8,
            ((data >> 8) & 0xff) as u8,
            ((data >> 16) & 0xff) as u8,
        ));
    }
    unsafe {
        let mut color: u32 = 0;
        let mut opaque: BOOL = 0;
        let hr =
            windows_sys::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut color, &mut opaque);
        if hr == 0 {
            return Some((
                ((color >> 16) & 0xff) as u8,
                ((color >> 8) & 0xff) as u8,
                (color & 0xff) as u8,
            ));
        }
    }
    None
}

// ─────────────────────────── 鼠标滚轮常驻子类 ───────────────────────────
//
// Slint 的 Flickable 自己在 winit 里处理 WM_MOUSEWHEEL：每个 notch 启动一段固定
// 180ms 的位移动画，连续滚轮时动画彼此覆盖，观感是一跳一跳而不是连续缓动。这里在
// 窗口过程链最外层（SetWindowSubclass 先于 winit 的 wndproc）拦下滚轮，命中主列表
// 时直接吞掉原始消息，交给 App 自己的平滑滚动控制器（见 app.rs）。子类与 Mica 子类
// 并存：两者用不同的 uIdSubclass，未处理的消息都转给 DefSubclassProc 继续往内层传。

/// `WM_MOUSEWHEEL`：滚轮消息。
pub const WM_MOUSEWHEEL_MSG: u32 = 0x020A;
/// Windows 的 `WHEEL_DELTA`：一个滚轮 notch 在 wParam 里的增量。
pub const WHEEL_DELTA_UNIT: i32 = 120;

/// 从 `WM_MOUSEWHEEL` 的 wParam 解码滚轮增量。高 16 位是带符号的 delta：
/// 正 = 向上（远离用户），负 = 向下；精密触控板会给出 |delta| < 120 的分数。
pub fn wheel_delta_from_wparam(wparam: usize) -> i32 {
    (((wparam >> 16) & 0xFFFF) as u16 as i16) as i32
}

/// App 侧的滚轮转发钩子。两个回调都在 UI 线程（窗口过程所在线程）同步调用，
/// 因此实现方可以读写 UI 侧的 thread-local 状态。
pub struct WheelHook {
    /// `(client_x, client_y, client_w, client_h) -> 是否接管这次滚轮`。
    /// 回调里只允许读内存中的状态：此刻位于窗口过程里，不能调用 Slint 的
    /// window/backend API（winit 正在消息分发中持有窗口状态锁），也不能拿 State 锁。
    pub should_intercept: Box<dyn Fn(i32, i32, i32, i32) -> bool>,
    /// 有新滚轮增量入账时通知 App 去消费。实现方只应把一次投递排进事件循环，
    /// 不要在窗口过程里做动画/布局等重活。
    pub wake: Box<dyn Fn()>,
}

thread_local! {
    // Rc：窗口过程里先 clone 再释放 RefCell 借用，之后才调外部回调（防重入 borrow_mut panic）。
    static WHEEL_HOOK: std::cell::RefCell<Option<std::rc::Rc<WheelHook>>> =
        std::cell::RefCell::new(None);
    /// 已接管、尚未被 App 取走的滚轮增量（wParam 尺度）。
    static WHEEL_DELTA_ACCUM: std::cell::Cell<i32> = std::cell::Cell::new(0);
    /// 是否已经投递过一次 wake：连续滚轮只为整段累计投递一次，避免事件风暴。
    static WHEEL_WAKE_PENDING: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

/// 已安装子类的窗口句柄；0 表示还没装（或安装失败）。
static WHEEL_SUBCLASS_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// 子类 ID 必须与 Mica 子类的 0x4D494341 不同，否则其中一个会把另一个顶掉。
const WHEEL_SUBCLASS_ID: usize = 0x41525057;

/// 安装（或更新）滚轮子类与 App 钩子。只在 UI 线程调用；重复调用安全：
/// 同一个窗口只装一次子类，钩子每次都会被替换。
pub fn install_wheel_hook(hwnd: isize, hook: WheelHook) {
    if hwnd == 0 {
        return;
    }
    WHEEL_HOOK.with(|cell| *cell.borrow_mut() = Some(std::rc::Rc::new(hook)));
    let installed = WHEEL_SUBCLASS_HWND.load(std::sync::atomic::Ordering::SeqCst);
    if installed == hwnd {
        return;
    }
    let ok = unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(
            hwnd as HWND,
            Some(wheel_subclass),
            WHEEL_SUBCLASS_ID,
            0,
        )
    };
    if ok != 0 {
        WHEEL_SUBCLASS_HWND.store(hwnd, std::sync::atomic::Ordering::SeqCst);
    } else {
        crate::logging::info(&format!("wheel subclass install failed: hwnd={hwnd}"));
    }
}

/// 取走累计的滚轮增量（wParam 尺度，1 notch = 120）。只应在 UI 线程调用；
/// 同时清掉 wake 挂起标记，让下一次滚轮能再次唤醒。
pub fn take_wheel_delta() -> i32 {
    WHEEL_WAKE_PENDING.with(|cell| cell.set(false));
    WHEEL_DELTA_ACCUM.with(|cell| cell.replace(0))
}

unsafe extern "system" fn wheel_subclass(
    hwnd: HWND,
    umsg: u32,
    wparam: usize,
    lparam: isize,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    // 自有逻辑整体兜 panic（含外部 hook 回调）；true = 这条消息已被接管/吞掉。
    let intercepted = ffi_guard("wheel_subclass", false, || {
        if umsg == WM_MOUSEWHEEL_MSG {
            let delta = wheel_delta_from_wparam(wparam);
            if delta != 0 {
                let (cw, ch) = client_size_of(hwnd);
                let (cx, cy) = wheel_in_client(hwnd, lparam);
                // 先克隆 Rc、释放 RefCell 借用，再调外部回调；回调重入 install_wheel_hook 也不会 borrow_mut panic。
                let hook = WHEEL_HOOK
                    .with(|cell| cell.try_borrow().ok().and_then(|h| h.as_ref().cloned()));
                let intercept = match hook.as_ref() {
                    Some(hook) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        (hook.should_intercept)(cx, cy, cw, ch)
                    }))
                    .unwrap_or_else(|_| {
                        crate::logging::error("wheel should_intercept panicked; ignoring wheel");
                        false
                    }),
                    None => false,
                };
                if intercept {
                    WHEEL_DELTA_ACCUM.with(|cell| cell.set(cell.get().saturating_add(delta)));
                    if !WHEEL_WAKE_PENDING.with(|cell| cell.replace(true)) {
                        if let Some(hook) = hook.as_ref() {
                            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                (hook.wake)()
                            }))
                            .is_err()
                            {
                                // latch 是在调用前置位的；wake panic 后要复位，否则后续滚轮
                                // 事件永远认为已有一次待处理 wake 而不再投递。
                                WHEEL_WAKE_PENDING.with(|cell| cell.set(false));
                                crate::logging::error("wheel wake callback panicked");
                            }
                        }
                    }
                    return true;
                }
            }
        }
        // Pointer samples no longer come from this subclass: they are collected in
        // Slint's official winit window-event hook (on_winit_window_event) before
        // Slint buffers CursorMoved. Keep only the abort conditions that must stay
        // synchronous with the window message itself.
        match umsg {
            WM_SIZE_MSG if wparam == SIZE_MINIMIZED_ARG => {
                pointer_abort_and_wake();
            }
            WM_SHOWWINDOW_MSG if wparam == 0 => {
                pointer_abort_and_wake();
            }
            _ => {}
        }
        false
    });
    if intercepted {
        // 吞掉这次滚轮：否则 Flickable 会按自己的瞬时/180ms 逻辑再滚一次。
        return 0;
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam)
}

// ────────────────── raw pointer trace (FilterTab echo) ──────────────────
//
// The official winit event filter is the place that sees moves before Slint
// buffers/coalesces them. Keep this module-level queue deliberately small and dumb: the
// filter (UI thread) only records (GetMessageTime ms, client physical px, py).
// The app pumps the queue on the UI thread and turns geometry + timestamps
// into tab levels (see hover_trail.rs / app.rs).

const WM_SIZE_MSG: u32 = 0x0005;
const WM_SHOWWINDOW_MSG: u32 = 0x0018;
const SIZE_MINIMIZED_ARG: usize = 1;
const POINTER_RING_CAP: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerSample {
    pub t_ms: u32,
    pub x: i32,
    pub y: i32,
}

/// Convert a winit `CursorMoved` physical-pixel position to a raw pointer
/// sample. Winit 0.30 reports physical client pixels, the same unit as the old
/// WM_MOUSEMOVE lParam path; Slint divides by scale when hit-testing logical rects.
pub fn pointer_sample_from_winit_position(x: f64, y: f64, t_ms: u32) -> PointerSample {
    let round = |v: f64| if v.is_finite() { v.round() as i32 } else { 0 };
    PointerSample {
        t_ms,
        x: round(x),
        y: round(y),
    }
}

/// Official winit-pointer-trace sink. Registered through Slint's
/// `WinitWindowAccessor::on_winit_window_event`, which runs before Slint's
/// `buffer_mouse_move` coalescing. Always return Propagate from the filter.
pub fn pointer_trace_winit_event(event: &slint::winit_030::winit::event::WindowEvent) {
    use slint::winit_030::winit::event::WindowEvent;
    // 从 Slint/winit 的事件分发同步进入：panic 不能往外冒，否则掀翻事件循环/可能跨 FFI。
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
        WindowEvent::CursorMoved { position, .. } => {
            let t_ms =
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime() as u32 };
            let sample = pointer_sample_from_winit_position(position.x, position.y, t_ms);
            POINTER_INSIDE.with(|c| c.set(true));
            POINTER_RING.with(|ring| {
                let mut q = ring.borrow_mut();
                if q.len() >= POINTER_RING_CAP {
                    q.pop_front();
                }
                q.push_back(sample);
            });
            pointer_wake_once();
        }
        WindowEvent::CursorEntered { .. } => {
            POINTER_INSIDE.with(|c| c.set(true));
        }
        WindowEvent::CursorLeft { .. } => {
            POINTER_INSIDE.with(|c| c.set(false));
            pointer_wake_once();
        }
        WindowEvent::Occluded(true) => pointer_abort_and_wake(),
        WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => {
            pointer_abort_and_wake()
        }
        _ => {}
    }));
    if result.is_err() {
        POINTER_WAKE_PENDING.with(|c| c.set(false));
        crate::logging::error("pointer_trace_winit_event panicked; dropping this event");
    }
}

thread_local! {
    static POINTER_RING: std::cell::RefCell<std::collections::VecDeque<PointerSample>> =
        std::cell::RefCell::new(std::collections::VecDeque::new());
    static POINTER_INSIDE: std::cell::Cell<bool> = std::cell::Cell::new(false);
    static POINTER_WAKE: std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>> =
        std::cell::RefCell::new(None);
    static POINTER_WAKE_PENDING: std::cell::Cell<bool> = std::cell::Cell::new(false);
    static POINTER_ABORT: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

/// Installed by app.rs (same UI thread). The winit event filter only invokes it
/// to post one event-loop wake; never call Slint APIs from the event filter.
pub fn set_pointer_trace_wake(wake: Box<dyn Fn()>) {
    POINTER_WAKE.with(|cell| *cell.borrow_mut() = Some(std::rc::Rc::from(wake)));
}

/// Called after an echo cancellation / window hide / layout change: old raw
/// samples must never replay. The next winit CursorMoved re-arms inside state.
pub fn reset_pointer_trace() {
    POINTER_RING.with(|ring| ring.borrow_mut().clear());
    POINTER_INSIDE.with(|c| c.set(false));
    POINTER_WAKE_PENDING.with(|c| c.set(false));
    POINTER_ABORT.with(|c| c.set(false));
}

/// Drain all pending raw samples. Clears the wake-pending latch first so a
/// message arriving right after can schedule the next wake. Returns whether
/// any samples were taken.
pub fn take_pointer_samples(out: &mut Vec<PointerSample>) -> bool {
    POINTER_WAKE_PENDING.with(|c| c.set(false));
    POINTER_RING.with(|ring| {
        let mut q = ring.borrow_mut();
        let had = !q.is_empty();
        out.extend(q.drain(..));
        had
    })
}

pub fn pointer_inside_window() -> bool {
    POINTER_INSIDE.with(|c| c.get())
}

/// One-shot flag raised on minimize / hide (handled as immediate cancel).
pub fn take_pointer_abort() -> bool {
    POINTER_ABORT.with(|c| c.replace(false))
}

/// Current tick in the same millisecond epoch as GetMessageTime.
pub fn pointer_clock_ms() -> u32 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }
}

fn pointer_wake_once() {
    if !POINTER_WAKE_PENDING.with(|c| c.replace(true)) {
        // 先 clone Rc 释放借用再调回调；回调 panic 也不能掀翻事件循环/窗口过程。
        let wake =
            POINTER_WAKE.with(|cell| cell.try_borrow().ok().and_then(|w| w.as_ref().cloned()));
        if let Some(wake) = wake {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wake())).is_err() {
                // 与滚轮相同：wake panic 后复位 latch，避免之后指针事件不再被处理。
                POINTER_WAKE_PENDING.with(|c| c.set(false));
                crate::logging::error("pointer wake callback panicked");
            }
        }
    }
}

fn pointer_abort_and_wake() {
    POINTER_ABORT.with(|c| c.set(true));
    POINTER_INSIDE.with(|c| c.set(false));
    POINTER_RING.with(|ring| ring.borrow_mut().clear());
    pointer_wake_once();
}

fn client_size_of(hwnd: HWND) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetClientRect(hwnd, &mut r) } == 0 {
        return (0, 0);
    }
    ((r.right - r.left).max(0), (r.bottom - r.top).max(0))
}

/// 按事件发生时的屏幕坐标命中，避免消息排队时鼠标已移出列表。
fn wheel_position(lparam: isize) -> POINT {
    POINT {
        x: lparam as i16 as i32,
        y: (lparam >> 16) as i16 as i32,
    }
}

fn wheel_in_client(hwnd: HWND, lparam: isize) -> (i32, i32) {
    let mut client = wheel_position(lparam);
    if unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut client) } == 0 {
        return (-1, -1);
    }
    (client.x, client.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_sample_from_winit_position_rounds_to_physical_pixels_and_keeps_time() {
        let s = pointer_sample_from_winit_position(1039.0, 1040.0, 0xDEAD_BEEF);
        assert_eq!((s.x, s.y), (1039, 1040));
        assert_eq!(s.t_ms, 0xDEAD_BEEF);
        let n = pointer_sample_from_winit_position(-5.4, -7.6, 42);
        assert_eq!((n.x, n.y), (-5, -8));
    }

    #[test]
    fn wheel_position_preserves_negative_monitor_coordinates() {
        let p = wheel_position(((-300isize) << 16) | 0xfffe);
        assert_eq!((p.x, p.y), (-2, -300));
        let p = wheel_position((420 << 16) | 240);
        assert_eq!((p.x, p.y), (240, 420));
    }

    fn wparam_of(delta: i32) -> usize {
        (((delta as u32) << 16) & 0xFFFF_0000) as usize
    }

    #[test]
    fn wheel_delta_reads_signed_high_word() {
        assert_eq!(wheel_delta_from_wparam(wparam_of(120)), 120);
        assert_eq!(wheel_delta_from_wparam(wparam_of(-120)), -120);
        assert_eq!(wheel_delta_from_wparam(wparam_of(240)), 240);
        assert_eq!(wheel_delta_from_wparam(wparam_of(-240)), -240);
        // 精密触控板：|delta| < WHEEL_DELTA
        assert_eq!(wheel_delta_from_wparam(wparam_of(40)), 40);
        assert_eq!(wheel_delta_from_wparam(wparam_of(-15)), -15);
        assert_eq!(wheel_delta_from_wparam(wparam_of(32767)), 32767);
        assert_eq!(wheel_delta_from_wparam(wparam_of(-32768)), -32768);
    }

    #[test]
    fn wheel_delta_ignores_low_word() {
        // 低 16 位是按键/滚轮状态标志，与位移无关。
        let base = wparam_of(120);
        assert_eq!(wheel_delta_from_wparam(base | 0x0001), 120);
        assert_eq!(wheel_delta_from_wparam(base | 0xFFFF), 120);
        assert_eq!(wheel_delta_from_wparam(0), 0);
    }

    #[test]
    fn sanitize_window_style_strips_caption_family_bits_only() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_THICKFRAME,
        };
        let other = (WS_POPUP | WS_THICKFRAME | WS_CLIPSIBLINGS | WS_CLIPCHILDREN) as isize;
        let dirty = other | CUSTOM_WINDOW_STYLE_MASK;
        assert_eq!(sanitize_window_style(dirty), other);
        assert_eq!(sanitize_window_style(other), other);
        assert_eq!(sanitize_window_style(0), 0);
        let once = sanitize_window_style(dirty);
        assert_eq!(sanitize_window_style(once), once);
        assert_eq!(
            CUSTOM_WINDOW_STYLE_MASK,
            (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize
        );
        // WS_THICKFRAME 不在掩码里：是否可缩放仍由 winit 的 resizable 状态决定。
        assert_eq!(sanitize_window_style(other), other);
    }

    #[test]
    fn sanitize_exstyle_strips_tool_and_app_window_bits() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_TOPMOST, WS_EX_WINDOWEDGE};
        let other = (WS_EX_TOPMOST | WS_EX_WINDOWEDGE) as isize;
        let dirty = other | CUSTOM_WINDOW_EXSTYLE_MASK;
        // 两位都清掉，其他扩展样式原样保留。
        assert_eq!(sanitize_exstyle(dirty), other);
        assert_eq!(sanitize_exstyle(other), other);
        assert_eq!(sanitize_exstyle(0), 0);
        // 幂等：守卫会在 winit 每次写样式时重复调用。
        let once = sanitize_exstyle(dirty);
        assert_eq!(sanitize_exstyle(once), once);
        // 掩码必须正好覆盖 WS_EX_TOOLWINDOW(0x80) 与 WS_EX_APPWINDOW(0x40000)。
        assert_eq!(CUSTOM_WINDOW_EXSTYLE_MASK, 0x0000_0080 | 0x0004_0000);
    }

    /// 真实 Win32 校验：configure 后主窗口既不是 tool window / app window，
    /// 又挂在隐藏 owner 上；winit 式的 EXSTYLE 重写会被样式守卫拦掉。
    #[test]
    fn configure_custom_window_clears_exstyle_and_sets_stable_owner() {
        use std::sync::atomic::Ordering;
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "ArpeggioStyleTest\0".encode_utf16().collect();
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                40,
                40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "测试窗口创建失败");
        let h = hwnd as isize;
        unsafe {
            let before = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_ne!(before & CUSTOM_WINDOW_EXSTYLE_MASK, 0, "初始样式应带脏位");

            configure_custom_window(h);
            let after = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_eq!(
                after & CUSTOM_WINDOW_EXSTYLE_MASK,
                0,
                "tool/app window 位应被清掉"
            );
            let owner = GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT);
            assert_ne!(owner, 0, "应挂到隐藏 owner 上");
            assert_ne!(IsWindow(owner as HWND), 0, "owner 必须真实存在");

            // 模拟 winit 在 show/hide 时写回 EXSTYLE：守卫子类必须拦掉。
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, after | CUSTOM_WINDOW_EXSTYLE_MASK);
            let rewritten = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_eq!(
                rewritten & CUSTOM_WINDOW_EXSTYLE_MASK,
                0,
                "WM_STYLECHANGING 守卫应阻止 winit 写回 APPWINDOW/TOOLWINDOW"
            );

            // 进入 Mica client-only 后，winit 的 show/hide/DPI/最大化重写 STYLE
            // 会再次带进 WS_CAPTION；守卫必须在提交前清掉这些 caption 位。
            let before_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as isize;
            let mica_was = MICA_FRAME_CLIENT_ONLY.swap(true, Ordering::SeqCst);
            let dirty_style = before_style | CUSTOM_WINDOW_STYLE_MASK;
            SetWindowLongPtrW(hwnd, GWL_STYLE, dirty_style);
            let guarded_style = GetWindowLongPtrW(hwnd, GWL_STYLE) as isize;
            MICA_FRAME_CLIENT_ONLY.store(mica_was, Ordering::SeqCst);
            assert_eq!(
                guarded_style,
                sanitize_window_style(dirty_style),
                "WM_STYLECHANGING 守卫应阻止 winit 再写回 WS_CAPTION 等 caption 位"
            );

            // show 之后的 configure 兜底：即使 STYLE 已被写脏（例如子类安装失败），
            // 也会在 Mica 模式下重新清干净。
            MICA_FRAME_CLIENT_ONLY.store(false, Ordering::SeqCst);
            SetWindowLongPtrW(hwnd, GWL_STYLE, dirty_style);
            let dirty_now = GetWindowLongPtrW(hwnd, GWL_STYLE) as isize;
            assert_eq!(
                dirty_now & CUSTOM_WINDOW_STYLE_MASK,
                CUSTOM_WINDOW_STYLE_MASK
            );
            MICA_FRAME_CLIENT_ONLY.store(true, Ordering::SeqCst);
            configure_custom_window(h);
            let after_configure = GetWindowLongPtrW(hwnd, GWL_STYLE) as isize;
            MICA_FRAME_CLIENT_ONLY.store(mica_was, Ordering::SeqCst);
            assert_eq!(after_configure, sanitize_window_style(dirty_now));

            // 幂等：再次 configure 复用同一个 owner。
            configure_custom_window(h);
            assert_eq!(GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT), owner);

            DestroyWindow(hwnd);
            destroy_owner_window();
        }
    }
}
