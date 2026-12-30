use crate::fs_service::wide_null;
use crate::render::icons_preset::{build_preset_svg, fallback_entry_svg, render_svg_to_bgra};
use base64::Engine;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone)]
pub struct BgraImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA32 pixels
    pub data: Arc<Vec<u8>>,
}

const MAX_SHELL_CACHE: usize = 600;

struct SharedCache {
    shell_icons: HashMap<String, BgraImage>,
    shell_order: VecDeque<String>,
    in_flight: HashSet<String>,
}

pub struct IconService {
    cache: Arc<Mutex<SharedCache>>,
    tx: Sender<(String, String)>, // (cache_key, file_path)
    preset_cache: HashMap<String, BgraImage>,
    custom_cache: HashMap<String, BgraImage>,
    fallback_dir: BgraImage,
    fallback_file: BgraImage,
}

impl IconService {
    pub fn new(notify_hwnd: HWND, msg_icon_ready: u32) -> Self {
        let cache = Arc::new(Mutex::new(SharedCache {
            shell_icons: HashMap::new(),
            shell_order: VecDeque::new(),
            in_flight: HashSet::new(),
        }));
        let (tx, rx) = mpsc::channel::<(String, String)>();
        let cache_bg = cache.clone();
        let hwnd_raw = notify_hwnd.0 as usize;

        let _ = std::thread::Builder::new()
            .name("shell-icon-worker".to_string())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                while let Ok((key, path)) = rx.recv() {
                    let extracted = extract_shell_icon_bgra(&path, 64);
                    let mut should_notify = false;
                    if let Ok(mut guard) = cache_bg.lock() {
                        guard.in_flight.remove(&key);
                        if let Some(img) = extracted {
                            if guard.shell_icons.len() >= MAX_SHELL_CACHE {
                                if let Some(old) = guard.shell_order.pop_front() {
                                    guard.shell_icons.remove(&old);
                                }
                            }
                            guard.shell_order.push_back(key.clone());
                            guard.shell_icons.insert(key, img);
                            should_notify = true;
                        }
                    }
                    if should_notify && hwnd_raw != 0 {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            msg_icon_ready,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                CoUninitialize();
            });

        let fallback_dir = BgraImage {
            width: 64,
            height: 64,
            data: Arc::new(render_svg_to_bgra(fallback_entry_svg(true), 64).unwrap_or_default()),
        };
        let fallback_file = BgraImage {
            width: 64,
            height: 64,
            data: Arc::new(render_svg_to_bgra(fallback_entry_svg(false), 64).unwrap_or_default()),
        };

        Self {
            cache,
            tx,
            preset_cache: HashMap::new(),
            custom_cache: HashMap::new(),
            fallback_dir,
            fallback_file,
        }
    }

    pub fn clear_shell_cache(&mut self) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.shell_icons.clear();
            guard.shell_order.clear();
            guard.in_flight.clear();
        }
    }

    pub fn get_or_request_shell_icon(&self, path: &str, mtime_ms: u64, is_dir: bool) -> BgraImage {
        let key = format!("{path}|{mtime_ms}");
        if let Ok(mut guard) = self.cache.lock() {
            if let Some(img) = guard.shell_icons.get(&key) {
                return img.clone();
            }
            if guard.in_flight.insert(key.clone()) {
                let _ = self.tx.send((key, path.to_string()));
            }
        }
        if is_dir {
            self.fallback_dir.clone()
        } else {
            self.fallback_file.clone()
        }
    }

    pub fn get_preset_icon(
        &mut self,
        preset_id: Option<&str>,
        color: Option<&str>,
        fallback_name: &str,
        size_px: u32,
    ) -> Option<BgraImage> {
        let key = format!(
            "{}|{}|{}|{}",
            preset_id.unwrap_or(""),
            color.unwrap_or(""),
            fallback_name,
            size_px
        );
        if let Some(img) = self.preset_cache.get(&key) {
            return Some(img.clone());
        }
        let svg = build_preset_svg(preset_id, color, fallback_name);
        let data = render_svg_to_bgra(&svg, size_px)?;
        let img = BgraImage {
            width: size_px,
            height: size_px,
            data: Arc::new(data),
        };
        self.preset_cache.insert(key, img.clone());
        Some(img)
    }

    pub fn get_custom_icon(&mut self, data_url: &str, size_px: u32) -> Option<BgraImage> {
        let key = format!("{}|{}", data_url.len(), &data_url[..data_url.len().min(64)]);
        if let Some(img) = self.custom_cache.get(&key) {
            return Some(img.clone());
        }
        let comma = data_url.find(',')?;
        let header = &data_url[..comma];
        let payload = &data_url[comma + 1..];
        let raw = base64::engine::general_purpose::STANDARD
            .decode(payload.as_bytes())
            .ok()?;

        let img = if header.contains("svg") {
            let svg_str = std::str::from_utf8(&raw).ok()?;
            let data = render_svg_to_bgra(svg_str, size_px)?;
            BgraImage {
                width: size_px,
                height: size_px,
                data: Arc::new(data),
            }
        } else {
            let decoded = image::load_from_memory(&raw).ok()?.to_rgba8();
            let resized = image::imageops::resize(
                &decoded,
                size_px,
                size_px,
                image::imageops::FilterType::Lanczos3,
            );
            let mut bgra = vec![0u8; (size_px * size_px * 4) as usize];
            for (i, p) in resized.pixels().enumerate() {
                let a = p[3] as u32;
                bgra[i * 4] = ((p[2] as u32 * a + 127) / 255) as u8;
                bgra[i * 4 + 1] = ((p[1] as u32 * a + 127) / 255) as u8;
                bgra[i * 4 + 2] = ((p[0] as u32 * a + 127) / 255) as u8;
                bgra[i * 4 + 3] = p[3];
            }
            BgraImage {
                width: size_px,
                height: size_px,
                data: Arc::new(bgra),
            }
        };

        self.custom_cache.insert(key, img.clone());
        Some(img)
    }
}

fn extract_shell_icon_bgra(path: &str, size: i32) -> Option<BgraImage> {
    unsafe {
        let wide = wide_null(path);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbmp: HBITMAP = factory
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY,
            )
            .ok()?;
        if hbmp.0.is_null() {
            return None;
        }
        let result = hbitmap_to_bgra(hbmp);
        let _ = DeleteObject(hbmp);
        result
    }
}

unsafe fn hbitmap_to_bgra(hbmp: HBITMAP) -> Option<BgraImage> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbmp,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) == 0
        || bm.bmWidth <= 0
        || bm.bmHeight <= 0
    {
        return None;
    }

    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let mut bmi = BITMAPINFO {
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

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let hdc = GetDC(HWND::default());
    let lines = GetDIBits(
        hdc,
        hbmp,
        0,
        h,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = ReleaseDC(HWND::default(), hdc);
    if lines == 0 {
        return None;
    }

    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha {
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
    } else {
        // Ensure premultiplied alpha for Direct2D / UpdateLayeredWindow
        // Shell icons from IShellItemImageFactory are straight ARGB; premultiply if needed.
        let needs_premul = pixels
            .chunks_exact(4)
            .any(|px| px[0] > px[3] || px[1] > px[3] || px[2] > px[3]);
        if needs_premul {
            for px in pixels.chunks_exact_mut(4) {
                let a = px[3] as u32;
                px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
            }
        }
    }

    Some(BgraImage {
        width: w,
        height: h,
        data: Arc::new(pixels),
    })
}
