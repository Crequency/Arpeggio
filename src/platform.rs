//! Windows 平台粘合：前台窗口捕获/恢复、模拟 Ctrl+V、窗口定位、自动隐藏辅助等。
#![cfg(windows)]

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThread, GetCurrentThreadId, SetThreadPriority,
    THREAD_PRIORITY_BELOW_NORMAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, ReleaseCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, SendMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, HTCAPTION, SW_SHOW, WM_NCLBUTTONDOWN,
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

/// 让 Windows 自己接管窗口拖动，避免 Slint 事件循环里每帧 SetWindowPos 造成卡顿。
pub fn begin_window_drag(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        ReleaseCapture();
        SendMessageW(hwnd as HWND, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
    }
}

/// 后台缩略图线程降优先级，避免大批图片解码抢占 UI/用户前台程序。
pub fn lower_current_thread_priority() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
