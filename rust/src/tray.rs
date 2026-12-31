use crate::fs_service::wide_null;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_SEPARATOR, MF_STRING,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
};

const TRAY_PNG: &[u8] = include_bytes!("../../src/assets/tray-icon.png");

pub const CMD_TRAY_TOGGLE_DOCK: u32 = 4001;
pub const CMD_TRAY_REFRESH: u32 = 4002;
pub const CMD_TRAY_SETTINGS: u32 = 4003;
pub const CMD_TRAY_QUIT: u32 = 4004;

pub struct TrayIcon {
    hwnd: HWND,
    uid: u32,
    callback_msg: u32,
    hicon: HICON,
    removed: bool,
}

impl TrayIcon {
    pub fn create(hwnd: HWND, callback_msg: u32) -> Self {
        let hicon = load_png_as_hicon(TRAY_PNG).unwrap_or_default();
        let tray = Self {
            hwnd,
            uid: 1,
            callback_msg,
            hicon,
            removed: false,
        };
        tray.add_to_shell();
        tray
    }

    pub fn remove_from_shell(&mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        unsafe {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.uid,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    pub fn add_to_shell(&self) {
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.uid,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: self.callback_msg,
                hIcon: self.hicon,
                ..Default::default()
            };
            let tip = "TrayDock · 任务栏文件夹收纳";
            for (i, ch) in tip.encode_utf16().take(127).enumerate() {
                nid.szTip[i] = ch;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    pub fn show_menu(&self, dock_visible: bool) -> u32 {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return 0;
            };
            let toggle_text = if dock_visible {
                wide_null("隐藏收纳条")
            } else {
                wide_null("显示收纳条")
            };
            let refresh_text = wide_null("刷新文件夹与图标");
            let settings_text = wide_null("偏好设置...");
            let quit_text = wide_null("退出 TrayDock");

            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_TRAY_TOGGLE_DOCK as usize,
                PCWSTR(toggle_text.as_ptr()),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_TRAY_REFRESH as usize,
                PCWSTR(refresh_text.as_ptr()),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_TRAY_SETTINGS as usize,
                PCWSTR(settings_text.as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_TRAY_QUIT as usize,
                PCWSTR(quit_text.as_ptr()),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
            cmd.0 as u32
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove_from_shell();
        unsafe {
            if !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

fn load_png_as_hicon(png_bytes: &[u8]) -> Option<HICON> {
    let img = image::load_from_memory(png_bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (i, px) in img.pixels().enumerate() {
        bgra[i * 4] = px[2];
        bgra[i * 4 + 1] = px[1];
        bgra[i * 4 + 2] = px[0];
        bgra[i * 4 + 3] = px[3];
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        let hbm_mask = CreateBitmap(w as i32, h as i32, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        hicon
    }
}
