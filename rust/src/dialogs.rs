use crate::fs_service::wide_null;
use base64::Engine;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, ShellExecuteW, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CF_UNICODETEXT: u32 = 13;

/// Run ShellExecuteW on a detached STA thread so it can NEVER deadlock with explorer.exe
/// while our Dock window is embedded as a child of Shell_TrayWnd.
fn shell_execute_async(verb: Option<String>, file: String, params: Option<String>) {
    let _ = std::thread::Builder::new()
        .name("shell-exec".to_string())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let verb_w = verb.as_deref().map(wide_null);
            let file_w = wide_null(&file);
            let params_w = params.as_deref().map(wide_null);
            let _ = ShellExecuteW(
                HWND::default(),
                verb_w.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
                PCWSTR(file_w.as_ptr()),
                params_w.as_ref().map(|p| PCWSTR(p.as_ptr())).unwrap_or(PCWSTR::null()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            CoUninitialize();
        });
}

pub fn open_path(path: &str) {
    // Pass NULL verb so Windows executes the exact same default action as double-clicking in Explorer.
    shell_execute_async(None, path.to_string(), None);
}

pub fn run_as_admin(path: &str) {
    shell_execute_async(Some("runas".to_string()), path.to_string(), None);
}

pub fn show_in_explorer(path: &str) {
    shell_execute_async(
        None,
        "explorer.exe".to_string(),
        Some(format!("/select,\"{path}\"")),
    );
}

pub fn copy_text_to_clipboard(text: &str) {
    let wide = wide_null(text);
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, byte_len);
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0));
            } else {
                let _ = HGLOBAL(hmem.0);
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn pick_folders(owner: HWND, title: &str, multi: bool) -> Vec<String> {
    let mut result = Vec::new();
    unsafe {
        let Ok(dlg): Result<IFileOpenDialog, _> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        else {
            return result;
        };
        let title_w = wide_null(title);
        let _ = dlg.SetTitle(PCWSTR(title_w.as_ptr()));
        let mut opts = dlg.GetOptions().unwrap_or_default() | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM;
        if multi {
            opts |= FOS_ALLOWMULTISELECT;
        }
        let _ = dlg.SetOptions(opts);
        if dlg.Show(owner).is_err() {
            return result;
        }
        if let Ok(items) = dlg.GetResults() {
            let count = items.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(item) = items.GetItemAt(i) {
                    if let Ok(pw) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        if let Ok(s) = pw.to_string() {
                            result.push(s);
                        }
                        CoTaskMemFree(Some(pw.0 as *const _));
                    }
                }
            }
        }
    }
    result
}

pub fn pick_custom_icon_data_url(owner: HWND) -> Option<String> {
    let chosen = unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let title_w = wide_null("选择自定义图标图片 (PNG / SVG / ICO / JPG)");
        let _ = dlg.SetTitle(PCWSTR(title_w.as_ptr()));
        let name_w = wide_null("图标与图片");
        let spec_w = wide_null("*.png;*.svg;*.ico;*.jpg;*.jpeg;*.webp");
        let filters = [COMDLG_FILTERSPEC {
            pszName: PCWSTR(name_w.as_ptr()),
            pszSpec: PCWSTR(spec_w.as_ptr()),
        }];
        let _ = dlg.SetFileTypes(&filters);
        let opts = dlg.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM;
        let _ = dlg.SetOptions(opts);
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let pw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0 as *const _));
        path_str?
    };

    let ext = Path::new(&chosen)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let bytes = std::fs::read(&chosen).ok()?;
    if ext == "svg" {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        return Some(format!("data:image/svg+xml;base64,{b64}"));
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img.resize(64, 64, image::imageops::FilterType::Lanczos3);
    let mut png_buf = std::io::Cursor::new(Vec::new());
    resized
        .write_to(&mut png_buf, image::ImageFormat::Png)
        .ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_buf.into_inner());
    Some(format!("data:image/png;base64,{b64}"))
}
