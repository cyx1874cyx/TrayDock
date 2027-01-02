use crate::taskbar::find_taskbar_hwnd;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetMessageW, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, PostThreadMessageW, SetWindowPos,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, EVENT_SYSTEM_CAPTUREEND,
    EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_FOREGROUND, GA_PARENT, GWL_EXSTYLE, GWL_STYLE,
    GW_HWNDPREV, HHOOK, HWND_TOP, HWND_TOPMOST, MSG, MSLLHOOKSTRUCT, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN,
    WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ForegroundState {
    Normal = 0,
    Taskbar = 1,
    Launcher = 2,
    Fullscreen = 3,
}

static WATCHED_DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static MSG_GLOBAL_MOUSEDOWN: AtomicU32 = AtomicU32::new(0);
static MSG_FG_STATE_CHANGED: AtomicU32 = AtomicU32::new(0);
static FLYOUT_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_FG_STATE: AtomicU32 = AtomicU32::new(0);
static DOCK_PRESS_FG: AtomicIsize = AtomicIsize::new(0);
static DOCK_PRESS_TICK: AtomicUsize = AtomicUsize::new(0);
static MOUSE_HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);

pub fn set_flyout_active(active: bool) {
    FLYOUT_ACTIVE.store(active, Ordering::Relaxed);
}

pub fn set_watched_dock(hwnd: HWND) {
    WATCHED_DOCK_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

pub fn classify_foreground(fg: HWND) -> ForegroundState {
    if fg.0.is_null() {
        return ForegroundState::Normal;
    }
    unsafe {
        if !IsWindowVisible(fg).as_bool() || is_window_cloaked(fg) {
            return ForegroundState::Normal;
        }
        let mut cls_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls_buf) as usize;
        let cls = String::from_utf16_lossy(&cls_buf[..len]);
        if cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd" {
            return ForegroundState::Taskbar;
        }
        if cls == "Progman" || cls == "WorkerW" || cls == "TrayDockNativeDock" || cls == "TrayDockNativeFlyout" {
            return ForegroundState::Normal;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid != 0 {
            if let Some(pname) = query_process_exe_name(pid) {
                if pname.eq_ignore_ascii_case("StartMenuExperienceHost.exe")
                    || pname.eq_ignore_ascii_case("SearchHost.exe")
                    || pname.eq_ignore_ascii_case("SearchApp.exe")
                {
                    return ForegroundState::Launcher;
                }
                if pname.eq_ignore_ascii_case("ShellExperienceHost.exe")
                    || pname.eq_ignore_ascii_case("explorer.exe")
                {
                    return ForegroundState::Taskbar;
                }
            }
        }

        let ex = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
        if (ex & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0)) != 0 {
            return ForegroundState::Normal;
        }

        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_ok() {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            if r.left <= 0 && r.top <= 0 && (r.right - r.left) >= sw && (r.bottom - r.top) >= sh {
                return ForegroundState::Fullscreen;
            }
        }
    }
    ForegroundState::Normal
}

pub fn get_foreground_state() -> ForegroundState {
    classify_foreground(unsafe { GetForegroundWindow() })
}

fn query_process_exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        full.rsplit('\\').next().map(|s| s.to_string())
    }
}

pub fn raise_if_below_taskbar(dock: HWND) -> bool {
    if dock.0.is_null() {
        return false;
    }
    unsafe {
        let tray = find_taskbar_hwnd();
        if tray.0.is_null() {
            return false;
        }
        let style = GetWindowLongPtrW(dock, GWL_STYLE) as u32;
        if (style & WS_CHILD.0) != 0 {
            if GetAncestor(dock, GA_PARENT) != tray {
                return false;
            }
            if GetWindow(dock, GW_HWNDPREV).map(|w| w.0.is_null()).unwrap_or(true) {
                return false;
            }
            return SetWindowPos(dock, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
                .is_ok();
        }
        let mut cur = GetWindow(dock, GW_HWNDPREV).unwrap_or_default();
        let mut guard = 0;
        while !cur.0.is_null() && guard < 64 {
            guard += 1;
            if cur == tray {
                let _ = SetWindowPos(
                    dock,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                return true;
            }
            cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
        }
    }
    false
}

pub fn prepare_dock_click() -> ForegroundState {
    let before = HWND(DOCK_PRESS_FG.swap(0, Ordering::Relaxed) as *mut _);
    let now_tick = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as usize)
        .unwrap_or(0);
    let press_tick = DOCK_PRESS_TICK.load(Ordering::Relaxed);

    let mut target = unsafe { GetForegroundWindow() };
    if classify_foreground(target) != ForegroundState::Launcher {
        if before.0.is_null()
            || now_tick.saturating_sub(press_tick) >= 1500
            || classify_foreground(before) != ForegroundState::Launcher
        {
            return ForegroundState::Normal;
        }
        target = before;
    }

    unsafe {
        if IsWindowVisible(target).as_bool() {
            let _ = PostMessageW(target, WM_KEYDOWN, WPARAM(27), LPARAM(0x00010001));
            let _ = PostMessageW(
                target,
                WM_KEYUP,
                WPARAM(27),
                LPARAM(0xC0010001u32 as i32 as isize),
            );
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(100) && IsWindowVisible(target).as_bool() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    ForegroundState::Launcher
}

unsafe extern "system" fn on_low_level_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let dock = HWND(WATCHED_DOCK_HWND.load(Ordering::Relaxed) as *mut _);
            if msg == WM_LBUTTONDOWN && !dock.0.is_null() {
                let mut r = RECT::default();
                let inside = GetWindowRect(dock, &mut r).is_ok()
                    && info.pt.x >= r.left
                    && info.pt.x < r.right
                    && info.pt.y >= r.top
                    && info.pt.y < r.bottom;
                let fg = if inside {
                    GetForegroundWindow().0 as isize
                } else {
                    0
                };
                DOCK_PRESS_FG.store(fg, Ordering::Relaxed);
                let tick = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as usize)
                    .unwrap_or(0);
                DOCK_PRESS_TICK.store(tick, Ordering::Relaxed);
            }
            if FLYOUT_ACTIVE.load(Ordering::Relaxed) {
                let notify = HWND(NOTIFY_HWND.load(Ordering::Relaxed) as *mut _);
                let msg_id = MSG_GLOBAL_MOUSEDOWN.load(Ordering::Relaxed);
                if !notify.0.is_null() && msg_id != 0 {
                    let packed = ((info.pt.x as i16 as u16 as usize)
                        | ((info.pt.y as i16 as u16 as usize) << 16))
                        as isize;
                    let _ = PostMessageW(notify, msg_id, WPARAM(msg as usize), LPARAM(packed));
                }
            }
        }
    }
    let hhook = HHOOK(MOUSE_HOOK_HANDLE.load(Ordering::Relaxed) as *mut _);
    CallNextHookEx(hhook, code, wparam, lparam)
}

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let dock = HWND(WATCHED_DOCK_HWND.load(Ordering::Relaxed) as *mut _);
    if dock.0.is_null() {
        return;
    }
    let st = get_foreground_state();
    let prev = LAST_FG_STATE.swap(st as u32, Ordering::Relaxed);
    if prev != st as u32 {
        let notify = HWND(NOTIFY_HWND.load(Ordering::Relaxed) as *mut _);
        let msg_id = MSG_FG_STATE_CHANGED.load(Ordering::Relaxed);
        if !notify.0.is_null() && msg_id != 0 {
            let _ = PostMessageW(notify, msg_id, WPARAM(st as usize), LPARAM(0));
        }
    }
    if st != ForegroundState::Fullscreen {
        raise_if_below_taskbar(dock);
    }
}

pub fn start_hooks(
    dock_hwnd: HWND,
    notify_hwnd: HWND,
    msg_global_mousedown: u32,
    msg_fg_state_changed: u32,
) {
    WATCHED_DOCK_HWND.store(dock_hwnd.0 as isize, Ordering::Relaxed);
    NOTIFY_HWND.store(notify_hwnd.0 as isize, Ordering::Relaxed);
    MSG_GLOBAL_MOUSEDOWN.store(msg_global_mousedown, Ordering::Relaxed);
    MSG_FG_STATE_CHANGED.store(msg_fg_state_changed, Ordering::Relaxed);

    if HOOK_THREAD_ID.load(Ordering::Relaxed) != 0 {
        return;
    }

    let _ = std::thread::Builder::new()
        .name("win32-hooks".to_string())
        .spawn(|| unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            HOOK_THREAD_ID.store(tid, Ordering::Relaxed);

            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            let h1 = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_win_event),
                0,
                0,
                flags,
            );
            let h2 = SetWinEventHook(
                EVENT_SYSTEM_CAPTURESTART,
                EVENT_SYSTEM_CAPTUREEND,
                None,
                Some(on_win_event),
                0,
                0,
                flags,
            );
            let hmod = GetModuleHandleW(None).unwrap_or_default();
            let hmouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_low_level_mouse), hmod, 0)
                .unwrap_or_default();
            MOUSE_HOOK_HANDLE.store(hmouse.0 as isize, Ordering::Relaxed);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if !hmouse.0.is_null() {
                let _ = UnhookWindowsHookEx(hmouse);
            }
            if !h1.0.is_null() {
                let _ = UnhookWinEvent(h1);
            }
            if !h2.0.is_null() {
                let _ = UnhookWinEvent(h2);
            }
            HOOK_THREAD_ID.store(0, Ordering::Relaxed);
        });
}

pub fn stop_hooks() {
    WATCHED_DOCK_HWND.store(0, Ordering::Relaxed);
    FLYOUT_ACTIVE.store(false, Ordering::Relaxed);
    let tid = HOOK_THREAD_ID.load(Ordering::Relaxed);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let start = Instant::now();
        while HOOK_THREAD_ID.load(Ordering::Relaxed) != 0
            && start.elapsed() < Duration::from_millis(180)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
