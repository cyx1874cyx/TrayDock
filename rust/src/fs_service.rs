use crate::config::AppConfig;
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::IO::CancelIoEx;
use windows::Win32::UI::Shell::{
    IShellLinkW, SHFileOperationW, ShellLink, FOF_ALLOWUNDO, FO_MOVE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const IGNORED_NAMES: &[&str] = &[
    "desktop.ini",
    "thumbs.db",
    ".ds_store",
    "$recycle.bin",
    "system volume information",
];

const EXECUTABLE_EXTS: &[&str] = &[".exe", ".lnk", ".bat", ".cmd", ".msi", ".ps1", ".com"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockFolder {
    pub path: String,
    pub name: String,
    pub original_name: String,
    pub source: String,
    pub color: Option<String>,
    pub emoji: Option<String>,
    pub icon_preset: Option<String>,
    pub custom_icon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FolderEntry {
    pub path: String,
    pub name: String,
    pub raw_name: String,
    pub is_dir: bool,
    pub ext: String,
    pub is_executable: bool,
    pub mtime_ms: u64,
}

pub fn normalize_path(p: &str) -> String {
    let pb = PathBuf::from(p);
    let abs = if pb.is_absolute() {
        pb
    } else {
        std::env::current_dir().map(|c| c.join(&pb)).unwrap_or(pb)
    };
    let s = abs.to_string_lossy().replace('/', "\\");
    let trimmed = if s.len() > 3 && s.ends_with('\\') {
        &s[..s.len() - 1]
    } else {
        &s
    };
    trimmed.to_lowercase()
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();
    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ca), Some(&cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut na: u64 = 0;
                    while let Some(&d) = ia.peek() {
                        if d.is_ascii_digit() {
                            na = na.saturating_mul(10).saturating_add((d as u8 - b'0') as u64);
                            ia.next();
                        } else {
                            break;
                        }
                    }
                    let mut nb: u64 = 0;
                    while let Some(&d) = ib.peek() {
                        if d.is_ascii_digit() {
                            nb = nb.saturating_mul(10).saturating_add((d as u8 - b'0') as u64);
                            ib.next();
                        } else {
                            break;
                        }
                    }
                    if na != nb {
                        return na.cmp(&nb);
                    }
                } else {
                    let la = ca.to_lowercase().next().unwrap_or(ca);
                    let lb = cb.to_lowercase().next().unwrap_or(cb);
                    if la != lb {
                        return la.cmp(&lb);
                    }
                    ia.next();
                    ib.next();
                }
            }
        }
    }
}

fn get_display_name(file_name: &str, is_dir: bool, config: &AppConfig) -> String {
    if is_dir {
        return file_name.to_string();
    }
    let ext = Path::new(file_name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    if config.hide_all_ext {
        if let Some(stem) = Path::new(file_name).file_stem() {
            let s = stem.to_string_lossy();
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    if config.hide_shortcut_ext && (ext == ".lnk" || ext == ".url") {
        if let Some(stem) = Path::new(file_name).file_stem() {
            let s = stem.to_string_lossy();
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    file_name.to_string()
}

pub fn get_dock_folders(config: &AppConfig) -> Vec<DockFolder> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let hidden_set: HashSet<String> = config
        .hidden_folders
        .iter()
        .map(|p| normalize_path(p))
        .collect();

    if !config.root_folder.is_empty() && Path::new(&config.root_folder).exists() {
        if let Ok(rd) = fs::read_dir(&config.root_folder) {
            let mut dirs: Vec<(String, PathBuf)> = rd
                .flatten()
                .filter_map(|e| {
                    let ft = e.file_type().ok()?;
                    if !ft.is_dir() {
                        return None;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if !config.show_hidden_files && name.starts_with('.') {
                        return None;
                    }
                    if IGNORED_NAMES.contains(&name.to_lowercase().as_str()) {
                        return None;
                    }
                    Some((name, e.path()))
                })
                .collect();

            dirs.sort_by(|a, b| natural_cmp(&a.0, &b.0));

            for (name, full) in dirs {
                let full_str = full.to_string_lossy().to_string();
                let norm = normalize_path(&full_str);
                if hidden_set.contains(&norm) || !seen.insert(norm.clone()) {
                    continue;
                }
                let meta = config.folder_meta.get(&norm);
                result.push(DockFolder {
                    path: full_str,
                    name: meta
                        .and_then(|m| m.label.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| name.clone()),
                    original_name: name,
                    source: "root".to_string(),
                    color: meta.and_then(|m| m.color.clone()),
                    emoji: meta.and_then(|m| m.emoji.clone()),
                    icon_preset: meta.and_then(|m| m.icon_preset.clone()),
                    custom_icon: meta.and_then(|m| m.custom_icon.clone()),
                });
            }
        }
    }

    for pin in &config.pinned_folders {
        if pin.path.is_empty() || !Path::new(&pin.path).exists() {
            continue;
        }
        let norm = normalize_path(&pin.path);
        if !seen.insert(norm.clone()) {
            continue;
        }
        let base = Path::new(&pin.path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| pin.path.clone());
        let meta = config.folder_meta.get(&norm);
        result.push(DockFolder {
            path: pin.path.clone(),
            name: meta
                .and_then(|m| m.label.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| pin.name.clone().filter(|s| !s.is_empty()))
                .unwrap_or_else(|| base.clone()),
            original_name: base,
            source: "pinned".to_string(),
            color: meta
                .and_then(|m| m.color.clone())
                .or_else(|| pin.color.clone()),
            emoji: meta
                .and_then(|m| m.emoji.clone())
                .or_else(|| pin.emoji.clone()),
            icon_preset: meta.and_then(|m| m.icon_preset.clone()),
            custom_icon: meta.and_then(|m| m.custom_icon.clone()),
        });
    }

    if !config.folder_order.is_empty() {
        let mut order_idx = HashMap::new();
        for (i, p) in config.folder_order.iter().enumerate() {
            order_idx.insert(normalize_path(p), i);
        }
        result.sort_by_key(|f| {
            order_idx
                .get(&normalize_path(&f.path))
                .copied()
                .unwrap_or(usize::MAX)
        });
    }

    result
}

pub fn list_folder_entries(folder_path: &str, config: &AppConfig) -> Vec<FolderEntry> {
    if folder_path.is_empty() || !Path::new(folder_path).exists() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(folder_path) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let raw_name = entry.file_name().to_string_lossy().to_string();
        let lower = raw_name.to_lowercase();
        if IGNORED_NAMES.contains(&lower.as_str()) {
            continue;
        }
        if !config.show_hidden_files && raw_name.starts_with('.') {
            continue;
        }
        let full = entry.path();
        let mut is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let mut mtime_ms = 0u64;
        if let Ok(md) = fs::metadata(&full) {
            is_dir = md.is_dir();
            if let Ok(mt) = md.modified() {
                if let Ok(dur) = mt.duration_since(UNIX_EPOCH) {
                    mtime_ms = dur.as_millis() as u64;
                }
            }
        }
        let ext = if is_dir {
            String::new()
        } else {
            Path::new(&raw_name)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                .unwrap_or_default()
        };
        let is_executable = !is_dir && EXECUTABLE_EXTS.contains(&ext.as_str());
        items.push(FolderEntry {
            path: full.to_string_lossy().to_string(),
            name: get_display_name(&raw_name, is_dir, config),
            raw_name,
            is_dir,
            ext,
            is_executable,
            mtime_ms,
        });
    }

    items.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => natural_cmp(&a.name, &b.name),
    });

    let norm_folder = normalize_path(folder_path);
    if let Some(order) = config.flyout_item_order.get(&norm_folder) {
        if !order.is_empty() {
            let mut order_map = HashMap::with_capacity(order.len());
            for (i, name) in order.iter().enumerate() {
                order_map.insert(name.to_lowercase(), i);
            }
            items.sort_by_key(|it| {
                order_map
                    .get(&it.raw_name.to_lowercase())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
    }

    items
}

pub fn move_files_to_folder_async(
    target_folder: String,
    source_paths: Vec<String>,
    notify_hwnd: HWND,
    msg_id: u32,
) {
    if target_folder.is_empty() || !Path::new(&target_folder).is_dir() || source_paths.is_empty() {
        return;
    }
    let target_norm = normalize_path(&target_folder);
    let target_prefix = format!("{target_norm}\\");

    let valid_sources: Vec<String> = source_paths
        .into_iter()
        .filter(|src| {
            if src.is_empty() || !Path::new(src).exists() {
                return false;
            }
            let src_norm = normalize_path(src);
            // Never move a folder into itself or into one of its own descendants
            if src_norm == target_norm || target_prefix.starts_with(&format!("{src_norm}\\")) {
                return false;
            }
            // Skip files already inside target_folder
            if let Some(parent) = Path::new(src).parent() {
                if normalize_path(&parent.to_string_lossy()) == target_norm {
                    return false;
                }
            }
            true
        })
        .collect();

    if valid_sources.is_empty() {
        return;
    }

    let hwnd_raw = notify_hwnd.0 as usize;
    let _ = std::thread::Builder::new()
        .name("file-mover".to_string())
        .spawn(move || {
            // SHFileOperationW requires double-null-terminated UTF-16 lists
            let mut from_w: Vec<u16> = Vec::new();
            for s in &valid_sources {
                from_w.extend(s.encode_utf16());
                from_w.push(0);
            }
            from_w.push(0);

            let mut to_w: Vec<u16> = target_folder.encode_utf16().collect();
            to_w.push(0);
            to_w.push(0);

            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let mut op = SHFILEOPSTRUCTW {
                    hwnd: HWND::default(),
                    wFunc: FO_MOVE,
                    pFrom: PCWSTR(from_w.as_ptr()),
                    pTo: PCWSTR(to_w.as_ptr()),
                    fFlags: FOF_ALLOWUNDO.0 as u16,
                    ..Default::default()
                };
                let res = SHFileOperationW(&mut op);
                CoUninitialize();
                if res == 0 && !op.fAnyOperationsAborted.as_bool() && hwnd_raw != 0 {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        msg_id,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
}

pub fn create_shortcuts_in_folder(target_folder: &str, source_paths: &[String]) -> bool {
    if target_folder.is_empty() || !Path::new(target_folder).exists() {
        return false;
    }
    let target_norm = normalize_path(target_folder);
    let mut changed = false;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    for src in source_paths {
        if src.is_empty() || !Path::new(src).exists() {
            continue;
        }
        if let Some(parent) = Path::new(src).parent() {
            if normalize_path(&parent.to_string_lossy()) == target_norm {
                continue;
            }
        }
        let stem = Path::new(src)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "shortcut".to_string());
        let lnk_path = Path::new(target_folder).join(format!("{stem}.lnk"));
        if create_single_lnk(src, &lnk_path) {
            changed = true;
        }
    }

    unsafe {
        CoUninitialize();
    }
    changed
}

fn create_single_lnk(target: &str, lnk_path: &Path) -> bool {
    unsafe {
        let Ok(link): Result<IShellLinkW, _> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let target_w: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        if link.SetPath(PCWSTR(target_w.as_ptr())).is_err() {
            return false;
        }
        if let Some(dir) = Path::new(target).parent() {
            let dir_w: Vec<u16> = dir
                .to_string_lossy()
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let _ = link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()));
        }
        let Ok(pf): Result<IPersistFile, _> = link.cast() else {
            return false;
        };
        let lnk_w: Vec<u16> = lnk_path
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        pf.Save(PCWSTR(lnk_w.as_ptr()), true).is_ok()
    }
}

pub struct RootWatcher {
    stop: Arc<AtomicBool>,
    dir_handle: usize,
}

impl RootWatcher {
    pub fn start(folder: &str, notify_hwnd: HWND, msg_id: u32) -> Option<Self> {
        if folder.is_empty() || !Path::new(folder).exists() {
            return None;
        }
        let wide: Vec<u16> = folder.encode_utf16().chain(Some(0)).collect();
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
            .ok()?
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let raw_h = handle.0 as usize;
        let hwnd_val = notify_hwnd.0 as usize;

        std::thread::Builder::new()
            .name("root-watcher".to_string())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                let mut bytes_returned = 0u32;
                while !stop_clone.load(AtomicOrdering::Relaxed) {
                    let ok = unsafe {
                        ReadDirectoryChangesW(
                            HANDLE(raw_h as *mut _),
                            buf.as_mut_ptr() as *mut _,
                            buf.len() as u32,
                            false,
                            FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_FILE_NAME,
                            Some(&mut bytes_returned),
                            None,
                            None,
                        )
                    };
                    if ok.is_err() || stop_clone.load(AtomicOrdering::Relaxed) {
                        break;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_val as *mut _),
                            msg_id,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            })
            .ok()?;

        Some(Self {
            stop,
            dir_handle: raw_h,
        })
    }
}

impl Drop for RootWatcher {
    fn drop(&mut self) {
        self.stop.store(true, AtomicOrdering::Relaxed);
        unsafe {
            let h = HANDLE(self.dir_handle as *mut _);
            let _ = CancelIoEx(h, None);
            let _ = CloseHandle(h);
        }
    }
}

pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn pwstr_from_mut(buf: &mut [u16]) -> PWSTR {
    PWSTR(buf.as_mut_ptr())
}
