use crate::fs_service::wide_null;
use raw_window_handle::{
    HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics,
    GetWindowLongPtrW, LoadCursorW, PostMessageW, RegisterClassExW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
    WINDOW_EX_STYLE, WM_CLOSE, WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

const SETTINGS_HTML: &str = include_str!("../../src/renderer/settings.html");
const COMMON_CSS: &str = include_str!("../../src/renderer/common.css");
const SETTINGS_CSS: &str = include_str!("../../src/renderer/settings.css");
const ICONS_JS: &str = include_str!("../../src/renderer/icons.js");
const SETTINGS_JS: &str = include_str!("../../src/renderer/settings.js");

const BRIDGE_JS: &str = r#"
(function() {
  let reqSeq = 1;
  const pending = new Map();
  const stateListeners = [];
  const focusIconListeners = [];
  const updateListeners = [];

  window.__trayDockResolve = function(id, jsonStr) {
    const cb = pending.get(id);
    if (!cb) return;
    pending.delete(id);
    try { cb(JSON.parse(jsonStr)); } catch { cb(null); }
  };

  window.__trayDockEmitState = function(jsonStr) {
    let data = null;
    try { data = JSON.parse(jsonStr); } catch { return; }
    stateListeners.forEach(fn => { try { fn(data); } catch {} });
  };

  window.__trayDockEmitFocusIcon = function(pathStr) {
    focusIconListeners.forEach(fn => { try { fn(pathStr); } catch {} });
  };

  window.__trayDockEmitUpdate = function(jsonStr) {
    let data = null;
    try { data = JSON.parse(jsonStr); } catch { return; }
    updateListeners.forEach(fn => { try { fn(data); } catch {} });
  };

  function invoke(method, args) {
    return new Promise((resolve) => {
      const id = reqSeq++;
      pending.set(id, resolve);
      window.ipc.postMessage(JSON.stringify({ id, method, args: args || [] }));
    });
  }

  window.trayDock = {
    getState: () => invoke('app:get-state'),
    updateConfig: (partial) => invoke('config:update', [partial]),
    pickRootFolder: () => invoke('dialog:pick-root-folder'),
    pinFolderDialog: () => invoke('dialog:pin-folder'),
    pinFolderPath: (p) => invoke('folder:pin-path', [p]),
    unpinFolder: (p) => invoke('folder:unpin', [p]),
    toggleHideFolder: (p) => invoke('folder:toggle-hide', [p]),
    reorderFolders: (paths) => invoke('folder:reorder', [paths]),
    updateFolderMeta: (p, meta) => invoke('folder:update-meta', [p, meta]),
    pickCustomIcon: (p) => invoke('dialog:pick-custom-icon', [p]),
    refreshAll: () => invoke('app:refresh'),
    checkUpdate: () => invoke('app:check-update'),
    installUpdate: (downloadUrl, assetSize) => invoke('app:install-update', [downloadUrl, assetSize || 0]),
    openUrl: (url) => invoke('app:open-url', [url]),
    onStateUpdated: (cb) => { stateListeners.push(cb); return () => {}; },
    onFocusFolderIcon: (cb) => { focusIconListeners.push(cb); return () => {}; },
    onUpdateStatus: (cb) => { updateListeners.push(cb); return () => {}; }
  };
})();
"#;

struct HwndWrapper(HWND);

impl HasWindowHandle for HwndWrapper {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        let nz = NonZeroIsize::new(self.0 .0 as isize)
            .ok_or(raw_window_handle::HandleError::Unavailable)?;
        let handle = Win32WindowHandle::new(nz);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

pub struct SettingsWindow {
    pub hwnd: HWND,
    webview: WebView,
}

impl SettingsWindow {
    pub fn open(
        ipc_queue: Arc<Mutex<Vec<String>>>,
        notify_hwnd: HWND,
        msg_ipc: u32,
        msg_closed: u32,
    ) -> Result<Self, String> {
        let hinst = unsafe { GetModuleHandleW(None).map_err(|e| e.to_string())? };
        let cls = wide_null("TrayDockNativeSettings");
        let title = wide_null("TrayDock 偏好设置");

        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }

        let w = 940;
        let h = 740;
        let (x, y) = unsafe {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            ((sw - w) / 2, (sh - h) / 2)
        };

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
                x,
                y,
                w,
                h,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .map_err(|e| e.to_string())?
        };

        unsafe {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, msg_closed as isize);
        }

        let html = build_bundled_settings_html();
        let notify_raw = notify_hwnd.0 as usize;

        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        let cw = (rc.right - rc.left).max(100) as f64;
        let ch = (rc.bottom - rc.top).max(100) as f64;

        let webview = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(cw, ch).into(),
            })
            .with_background_color((17, 19, 24, 255))
            .with_html(html)
            .with_ipc_handler(move |req| {
                let body = req.body().to_string();
                if let Ok(mut q) = ipc_queue.lock() {
                    q.push(body);
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(notify_raw as *mut _),
                        msg_ipc,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
            .build_as_child(&HwndWrapper(hwnd))
            .map_err(|e| e.to_string())?;

        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }

        Ok(Self { hwnd, webview })
    }

    pub fn focus(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn sync_size(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let cw = (rc.right - rc.left).max(100) as f64;
        let ch = (rc.bottom - rc.top).max(100) as f64;
        let _ = self.webview.set_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(cw, ch).into(),
        });
    }

    pub fn resolve_ipc(&self, id: u64, json_value: &str) {
        let escaped = serde_json::to_string(json_value).unwrap_or_else(|_| "\"null\"".to_string());
        let script = format!("window.__trayDockResolve({id}, {escaped});");
        let _ = self.webview.evaluate_script(&script);
    }

    pub fn push_state(&self, state_json: &str) {
        let escaped = serde_json::to_string(state_json).unwrap_or_else(|_| "\"{}\"".to_string());
        let script = format!("window.__trayDockEmitState({escaped});");
        let _ = self.webview.evaluate_script(&script);
    }

    pub fn focus_folder_icon(&self, folder_path: &str) {
        let escaped = serde_json::to_string(folder_path).unwrap_or_else(|_| "\"\"".to_string());
        let script = format!("window.__trayDockEmitFocusIcon({escaped});");
        let _ = self.webview.evaluate_script(&script);
    }

    pub fn push_update_status(&self, status_json: &str) {
        let escaped = serde_json::to_string(status_json).unwrap_or_else(|_| "\"{}\"".to_string());
        let script = format!("window.__trayDockEmitUpdate({escaped});");
        let _ = self.webview.evaluate_script(&script);
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn build_bundled_settings_html() -> String {
    let mut html = SETTINGS_HTML.to_string();
    html = html.replace(
        r#"<link rel="stylesheet" href="common.css" />"#,
        &format!("<style>{COMMON_CSS}</style>"),
    );
    html = html.replace(
        r#"<link rel="stylesheet" href="settings.css" />"#,
        &format!("<style>{SETTINGS_CSS}\n.md-topbar {{ padding-right: 20px; }}</style>"),
    );
    html = html.replace(
        r#"<script src="icons.js"></script>"#,
        &format!("<script>{BRIDGE_JS}\n{ICONS_JS}</script>"),
    );
    html = html.replace(
        r#"<script src="settings.js"></script>"#,
        &format!("<script>{SETTINGS_JS}</script>"),
    );
    html
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let _ = PostMessageW(
                crate::main_msg_hwnd(),
                crate::WM_SETTINGS_RESIZED,
                WPARAM(0),
                LPARAM(0),
            );
            return LRESULT(0);
        }
        WM_CLOSE => {
            let msg_closed = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
            if msg_closed != 0 {
                let _ = PostMessageW(
                    crate::main_msg_hwnd(),
                    msg_closed,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
