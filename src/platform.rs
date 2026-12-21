//! Windows 平台粘合：前台窗口捕获/恢复、模拟 Ctrl+V、窗口定位、自动隐藏辅助等。
#![cfg(windows)]

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThread, GetCurrentThreadId, SetThreadPriority,
    THREAD_PRIORITY_BELOW_NORMAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_STYLE, SW_SHOW, WS_CAPTION, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_SYSMENU,
};

pub fn foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// 找本进程的顶层窗口（Slint 主窗口）：按 PID + 标题 "Arpeggio" 过滤。
/// Slint 还会创建一个用于唤醒事件循环的 "Winit Thread Event Target" 小窗口，必须排除它。
pub fn our_window() -> isize {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut wpid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut wpid);
        }
        if wpid == std::process::id() {
            let mut buf = [0u16; 64];
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == "Arpeggio" {
                unsafe {
                    *(lparam as *mut isize) = hwnd as isize;
                }
                return 0;
            }
        }
        1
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
    }
    let mut state: (isize, i64) = (0, 0);
    unsafe {
        EnumWindows(Some(cb_area), &mut state as *mut _ as LPARAM);
    }
    state.0
}

pub fn activate_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let h = hwnd as HWND;
    unsafe {
        let fg = GetForegroundWindow();
        let cur = GetCurrentThreadId();
        let mut fg_tid = 0u32;
        if !fg.is_null() {
            fg_tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
        }
        let attached = fg_tid != 0 && fg_tid != cur && AttachThreadInput(cur, fg_tid, 1) != 0;
        ShowWindow(h, SW_SHOW);
        BringWindowToTop(h);
        SetForegroundWindow(h);
        if attached {
            AttachThreadInput(cur, fg_tid, 0);
        }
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

pub fn set_taskbar_visible(hwnd: isize, show: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, SWP_FRAMECHANGED, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW,
    };
    if hwnd == 0 {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE);
        let new = if show {
            (ex & !(WS_EX_TOOLWINDOW as isize)) | (WS_EX_APPWINDOW as isize)
        } else {
            (ex & !(WS_EX_APPWINDOW as isize)) | (WS_EX_TOOLWINDOW as isize)
        };
        if new != ex {
            SetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE, new);
            SetWindowPos(
                hwnd as HWND,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                0x0001 | 0x0002 | 0x0004 | 0x0010 | SWP_FRAMECHANGED,
            );
        }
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
    if hwnd == 0 {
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
    use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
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

/// 扩展 DWM 云母到客户区后，系统会按非客户区规则画一套原生右上角 caption buttons。
/// 返回 0 清掉整个非客户区，只保留 Slint 自绘的标题栏。
unsafe extern "system" fn mica_nc_subclass(
    hwnd: HWND,
    umsg: u32,
    wparam: usize,
    lparam: isize,
    _uidsubclass: usize,
    _dwrefdata: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    if MICA_FRAME_CLIENT_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
        if umsg == 0x0083 /* WM_NCCALCSIZE */ && wparam != 0 {
            return 0;
        }
        if umsg == 0x0086
        /* WM_NCACTIVATE */
        {
            // 正确修法：wParam 原样传递（DWM 收到真实 active/inactive 状态），
            // lParam=-1 告诉 DefWindowProc 只更新状态、不重画非客户区标题栏。
            let result = windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, -1);
            // lParam=-1 不重画非客户区；主动刷新一次客户区，让 DWM 应用新的 Mica 状态。
            windows_sys::Win32::Graphics::Gdi::RedrawWindow(
                hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                0x0001 | 0x0100 | 0x0080,
            );
            return result;
        }
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam)
}

fn install_mica_subclass(hwnd: HWND) {
    if !MICA_SUBCLASS_INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        unsafe {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(
                hwnd,
                Some(mica_nc_subclass),
                0x4D494341,
                0,
            );
        }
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
        let bits = (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;
        if cur & WS_CAPTION as isize != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, cur & !bits);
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
