use crate::fs_service::wide_null;
use serde::Serialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/cyx1874cyx/TrayDock/releases/latest";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_title: String,
    pub release_notes: String,
    pub release_url: String,
    pub download_url: String,
    pub asset_size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum UpdateProgress {
    Checking,
    UpToDate {
        current_version: String,
        latest_version: String,
    },
    Available {
        info: UpdateCheckResult,
    },
    Downloading {
        downloaded: u64,
        total: u64,
        percent: u8,
    },
    Installing,
    Error {
        message: String,
    },
}

/// Remove leftover `.old` binary from a previous self-update, if any.
pub fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(&old);
        }
        let staged = new_exe_path(&exe);
        if staged.exists() {
            let _ = fs::remove_file(&staged);
        }
    }
}

pub fn old_exe_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

pub fn new_exe_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(".new");
    PathBuf::from(s)
}

fn parse_semver(v: &str) -> (u32, u32, u32) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let clean = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = clean.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

struct ParsedUrl {
    host: String,
    port: u16,
    path_and_query: String,
    is_https: bool,
}

fn crack_url(url: &str) -> Result<ParsedUrl, String> {
    let wide = wide_null(url);
    let mut host_buf = vec![0u16; 256];
    let mut path_buf = vec![0u16; 2048];
    let mut extra_buf = vec![0u16; 2048];

    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        lpszExtraInfo: windows::core::PWSTR(extra_buf.as_mut_ptr()),
        dwExtraInfoLength: extra_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut comps)
            .map_err(|e| format!("解析地址失败: {e}"))?;
    }

    let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
    let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
    let extra = String::from_utf16_lossy(&extra_buf[..comps.dwExtraInfoLength as usize]);
    let mut path_and_query = format!("{path}{extra}");
    if path_and_query.is_empty() {
        path_and_query = "/".to_string();
    }
    let is_https = comps.nScheme.0 == 2; // INTERNET_SCHEME_HTTPS
    Ok(ParsedUrl {
        host,
        port: comps.nPort,
        path_and_query,
        is_https,
    })
}

fn winhttp_get<F>(url: &str, accept: &str, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[u8], u64, u64) -> Result<(), String>,
{
    let parsed = crack_url(url)?;
    let ua = wide_null(&format!("TrayDock/{CURRENT_VERSION}"));
    let host_w = wide_null(&parsed.host);
    let verb_w = wide_null("GET");
    let path_w = wide_null(&parsed.path_and_query);
    let headers_w = wide_null(&format!("Accept: {accept}\r\n"));

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("无法初始化 WinHTTP 网络会话".to_string());
        }

        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            Some(session),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                &policy as *const u32 as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), parsed.port, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err(format!("无法连接到 {}", parsed.host));
        }

        let flags = if parsed.is_https {
            WINHTTP_FLAG_SECURE
        } else {
            Default::default()
        };
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("创建 HTTP 请求失败".to_string());
        }

        let send_res = WinHttpSendRequest(
            request,
            Some(&headers_w[..headers_w.len() - 1]),
            None,
            0,
            0,
            0,
        );
        if let Err(e) = send_res {
            let _ = WinHttpCloseHandle(request);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("网络请求失败（请检查网络或代理）: {e}"));
        }

        if let Err(e) = WinHttpReceiveResponse(request, std::ptr::null_mut()) {
            let _ = WinHttpCloseHandle(request);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("接收服务器响应失败: {e}"));
        }

        let mut status_code: u32 = 0;
        let mut status_size = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut _),
            &mut status_size,
            std::ptr::null_mut(),
        );
        if status_code < 200 || status_code >= 300 {
            let _ = WinHttpCloseHandle(request);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("GitHub 返回 HTTP {status_code}"));
        }

        let mut content_len: u32 = 0;
        let mut cl_size = std::mem::size_of::<u32>() as u32;
        let has_cl = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut content_len as *mut u32 as *mut _),
            &mut cl_size,
            std::ptr::null_mut(),
        )
        .is_ok();
        let total = if has_cl { content_len as u64 } else { 0 };

        let mut downloaded: u64 = 0;
        let mut buf = vec![0u8; 32 * 1024];
        let mut loop_err: Option<String> = None;

        loop {
            let mut avail: u32 = 0;
            if let Err(e) = WinHttpQueryDataAvailable(request, &mut avail) {
                loop_err = Some(format!("读取网络数据失败: {e}"));
                break;
            }
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(buf.len()) as u32;
            let mut read: u32 = 0;
            if let Err(e) =
                WinHttpReadData(request, buf.as_mut_ptr() as *mut _, to_read, &mut read)
            {
                loop_err = Some(format!("下载中断: {e}"));
                break;
            }
            if read == 0 {
                break;
            }
            downloaded += read as u64;
            if let Err(e) = on_chunk(&buf[..read as usize], downloaded, total) {
                loop_err = Some(e);
                break;
            }
        }

        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);

        if let Some(e) = loop_err {
            return Err(e);
        }
    }

    Ok(())
}

pub fn check_latest_release() -> Result<UpdateCheckResult, String> {
    let mut body = Vec::new();
    winhttp_get(
        LATEST_RELEASE_API,
        "application/vnd.github+json",
        |chunk, _, _| {
            body.extend_from_slice(chunk);
            Ok(())
        },
    )?;

    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("解析发布信息失败: {e}"))?;

    let tag_name = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "未找到最新版本号".to_string())?;
    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let release_title = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or(tag_name)
        .to_string();
    let release_notes = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let release_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("https://github.com/cyx1874cyx/TrayDock/releases/latest")
        .to_string();

    let mut download_url = String::new();
    let mut asset_size: u64 = 0;
    if let Some(assets) = v.get("assets").and_then(|x| x.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            if name.eq_ignore_ascii_case("TrayDock.exe") {
                download_url = a
                    .get("browser_download_url")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                asset_size = a.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
                break;
            }
        }
    }

    let has_update = is_newer_version(&latest_version, CURRENT_VERSION);
    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        has_update,
        release_title,
        release_notes,
        release_url,
        download_url,
        asset_size,
    })
}

/// Download the new TrayDock.exe to `<current_exe>.new` and verify PE header + size.
pub fn download_update_to_staged<F>(
    download_url: &str,
    expected_size: u64,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64, u8),
{
    if download_url.is_empty() {
        return Err("该版本未包含 TrayDock.exe 下载附件".to_string());
    }
    let current_exe =
        std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let staged = new_exe_path(&current_exe);

    let mut file = File::create(&staged)
        .map_err(|e| format!("无法写入更新文件（请确认程序目录有写权限）: {e}"))?;

    let mut last_pct: u8 = 255;
    let mut header_bytes = Vec::with_capacity(2);
    let mut total_written: u64 = 0;

    let res = winhttp_get(
        download_url,
        "application/octet-stream",
        |chunk, downloaded, total| {
            if header_bytes.len() < 2 {
                let need = 2 - header_bytes.len();
                header_bytes.extend_from_slice(&chunk[..chunk.len().min(need)]);
            }
            file.write_all(chunk)
                .map_err(|e| format!("写入更新文件失败: {e}"))?;
            total_written = downloaded;
            let denom = if total > 0 { total } else { expected_size };
            let pct = if denom > 0 {
                ((downloaded.saturating_mul(100)) / denom).min(100) as u8
            } else {
                0
            };
            if pct != last_pct {
                last_pct = pct;
                on_progress(downloaded, denom, pct);
            }
            Ok(())
        },
    );

    if let Err(e) = res {
        drop(file);
        let _ = fs::remove_file(&staged);
        return Err(e);
    }
    let _ = file.flush();
    drop(file);

    if header_bytes != b"MZ" || total_written < 200_000 {
        let _ = fs::remove_file(&staged);
        return Err("下载的文件不是有效的 Windows 可执行程序，已中止替换".to_string());
    }
    if expected_size > 0 && total_written != expected_size {
        let _ = fs::remove_file(&staged);
        return Err(format!(
            "下载文件大小不匹配（期望 {expected_size} 字节，实际 {total_written} 字节）"
        ));
    }

    Ok(staged)
}

/// Atomically replace the running executable with `staged_path` using Windows rename-while-running.
/// Returns the path of the replaced executable ready to be spawned.
pub fn replace_current_exe(staged_path: &Path) -> Result<PathBuf, String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let backup = old_exe_path(&current_exe);

    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }

    // Windows allows renaming a running executable while it is in use.
    fs::rename(&current_exe, &backup)
        .map_err(|e| format!("重命名旧版本失败: {e}"))?;

    if let Err(e) = fs::rename(staged_path, &current_exe) {
        // Roll back if moving the new binary fails
        let _ = fs::rename(&backup, &current_exe);
        return Err(format!("替换为新版本失败: {e}"));
    }

    Ok(current_exe)
}
