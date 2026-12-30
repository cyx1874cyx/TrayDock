use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetAncestor, GetDesktopWindow, GetWindowLongPtrW, SetParent, SetWindowLongPtrW,
    SetWindowPos, GA_PARENT, GWL_EXSTYLE, GWL_STYLE, HWND_TOP, HWND_TOPMOST, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl DockEdge {
    pub fn as_str(&self) -> &'static str {
        match self {
            DockEdge::Left => "left",
            DockEdge::Right => "right",
            DockEdge::Top => "top",
            DockEdge::Bottom => "bottom",
        }
    }

    pub fn is_horizontal(&self) -> bool {
        matches!(self, DockEdge::Top | DockEdge::Bottom)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectI {
    pub fn contains(&self, x: i32, y: i32, pad: i32) -> bool {
        x >= self.x - pad
            && x <= self.x + self.width + pad
            && y >= self.y - pad
            && y <= self.y + self.height + pad
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DisplayMetrics {
    pub bounds: RectI,
    pub work_area: RectI,
}

pub fn get_primary_display_metrics() -> DisplayMetrics {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let b = mi.rcMonitor;
            let w = mi.rcWork;
            return DisplayMetrics {
                bounds: RectI {
                    x: b.left,
                    y: b.top,
                    width: b.right - b.left,
                    height: b.bottom - b.top,
                },
                work_area: RectI {
                    x: w.left,
                    y: w.top,
                    width: w.right - w.left,
                    height: w.bottom - w.top,
                },
            };
        }
    }
    DisplayMetrics {
        bounds: RectI { x: 0, y: 0, width: 1920, height: 1080 },
        work_area: RectI { x: 0, y: 0, width: 1920, height: 1032 },
    }
}

pub fn get_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

pub fn detect_taskbar_edge() -> DockEdge {
    let m = get_primary_display_metrics();
    if m.work_area.x > m.bounds.x {
        return DockEdge::Left;
    }
    if m.work_area.y > m.bounds.y {
        return DockEdge::Top;
    }
    if m.work_area.width < m.bounds.width && m.work_area.x == m.bounds.x {
        return DockEdge::Right;
    }
    if m.work_area.height < m.bounds.height && m.work_area.y == m.bounds.y {
        return DockEdge::Bottom;
    }
    DockEdge::Bottom
}

pub fn resolve_dock_edge(config_edge: &str) -> DockEdge {
    match config_edge {
        "left" => DockEdge::Left,
        "right" => DockEdge::Right,
        "top" => DockEdge::Top,
        "bottom" => DockEdge::Bottom,
        _ => detect_taskbar_edge(),
    }
}

pub fn get_taskbar_rect(edge: DockEdge, scale: f32) -> RectI {
    let m = get_primary_display_metrics();
    let default_thickness = (48.0 * scale).round() as i32;
    match edge {
        DockEdge::Left => {
            let t = if m.work_area.x > m.bounds.x {
                m.work_area.x - m.bounds.x
            } else {
                default_thickness
            };
            RectI {
                x: m.bounds.x,
                y: m.bounds.y,
                width: t,
                height: m.bounds.height,
            }
        }
        DockEdge::Right => {
            let gap = (m.bounds.x + m.bounds.width) - (m.work_area.x + m.work_area.width);
            let t = if gap > 0 { gap } else { default_thickness };
            RectI {
                x: m.bounds.x + m.bounds.width - t,
                y: m.bounds.y,
                width: t,
                height: m.bounds.height,
            }
        }
        DockEdge::Top => {
            let t = if m.work_area.y > m.bounds.y {
                m.work_area.y - m.bounds.y
            } else {
                default_thickness
            };
            RectI {
                x: m.bounds.x,
                y: m.bounds.y,
                width: m.bounds.width,
                height: t,
            }
        }
        DockEdge::Bottom => {
            let gap = (m.bounds.y + m.bounds.height) - (m.work_area.y + m.work_area.height);
            let t = if gap > 0 { gap } else { default_thickness };
            RectI {
                x: m.bounds.x,
                y: m.bounds.y + m.bounds.height - t,
                width: m.bounds.width,
                height: t,
            }
        }
    }
}

pub fn compute_dock_bounds(
    edge: DockEdge,
    width_px: i32,
    height_px: i32,
    offset_dip: Option<i32>,
    gap_dip: i32,
    embed_in_taskbar: bool,
    scale: f32,
) -> RectI {
    let m = get_primary_display_metrics();
    let tb = get_taskbar_rect(edge, scale);
    let wa = m.work_area;
    let offset_px = offset_dip.map(|v| (v as f32 * scale).round() as i32);
    let gap_px = (gap_dip as f32 * scale).round() as i32;
    let pad4 = (4.0 * scale).round() as i32;

    if embed_in_taskbar {
        if !edge.is_horizontal() {
            let w = tb.width;
            let max_h = (tb.height - (60.0 * scale).round() as i32).max(80);
            let h = height_px.min(max_h);
            let default_y = tb.y + (((tb.height - h) as f32) * 0.54).round() as i32;
            let y = match offset_px {
                Some(off) => (tb.y + off).clamp(tb.y + pad4, (tb.y + tb.height - h - pad4).max(tb.y + pad4)),
                None => default_y,
            };
            return RectI { x: tb.x, y, width: w, height: h };
        } else {
            let h = tb.height;
            let max_w = (tb.width - (120.0 * scale).round() as i32).max(80);
            let w = width_px.min(max_w);
            let default_x = tb.x + (((tb.width - w) as f32) * 0.62).round() as i32;
            let x = match offset_px {
                Some(off) => (tb.x + off).clamp(tb.x + pad4, (tb.x + tb.width - w - pad4).max(tb.x + pad4)),
                None => default_x,
            };
            return RectI { x, y: tb.y, width: w, height: h };
        }
    }

    let max_w = (wa.width - gap_px * 2).max(120);
    let max_h = (wa.height - gap_px * 2).max(120);
    let w = width_px.min(max_w);
    let h = height_px.min(max_h);

    match edge {
        DockEdge::Left => {
            let x = wa.x + gap_px;
            let y = match offset_px {
                Some(off) => (wa.y + off).clamp(wa.y + gap_px, (wa.y + wa.height - h - gap_px).max(wa.y + gap_px)),
                None => wa.y + (wa.height - h) / 2,
            };
            RectI { x, y, width: w, height: h }
        }
        DockEdge::Right => {
            let x = wa.x + wa.width - w - gap_px;
            let y = match offset_px {
                Some(off) => (wa.y + off).clamp(wa.y + gap_px, (wa.y + wa.height - h - gap_px).max(wa.y + gap_px)),
                None => wa.y + (wa.height - h) / 2,
            };
            RectI { x, y, width: w, height: h }
        }
        DockEdge::Top => {
            let y = wa.y + gap_px;
            let x = match offset_px {
                Some(off) => (wa.x + off).clamp(wa.x + gap_px, (wa.x + wa.width - w - gap_px).max(wa.x + gap_px)),
                None => wa.x + (wa.width - w) / 2,
            };
            RectI { x, y, width: w, height: h }
        }
        DockEdge::Bottom => {
            let y = wa.y + wa.height - h - gap_px;
            let x = match offset_px {
                Some(off) => (wa.x + off).clamp(wa.x + gap_px, (wa.x + wa.width - w - gap_px).max(wa.x + gap_px)),
                None => wa.x + (wa.width - w) / 2,
            };
            RectI { x, y, width: w, height: h }
        }
    }
}

pub fn find_taskbar_hwnd() -> HWND {
    let cls: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default() }
}

pub fn embed_as_taskbar_child(hwnd: HWND, embed: bool) -> bool {
    unsafe {
        let tray = find_taskbar_hwnd();
        if embed && tray.0.is_null() {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let parent = GetAncestor(hwnd, GA_PARENT);
        if embed {
            if (style & WS_CHILD.0) != 0 && parent == tray {
                return true;
            }
            let new_style = (style & !WS_POPUP.0) | WS_CHILD.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
            let _ = SetParent(hwnd, tray);
            if GetAncestor(hwnd, GA_PARENT) != tray {
                SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                return false;
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            true
        } else {
            if (style & WS_CHILD.0) == 0 {
                return true;
            }
            let _ = SetParent(hwnd, HWND::default());
            if GetAncestor(hwnd, GA_PARENT) != GetDesktopWindow() {
                return false;
            }
            let new_style = (style & !WS_CHILD.0) | WS_POPUP.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            true
        }
    }
}

pub fn harden_overlay_window(hwnd: HWND, no_activate: bool) {
    unsafe {
        let policy = DWMNCRP_DISABLED.0 as i32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &policy as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        style &= !(WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_BORDER.0
            | WS_DLGFRAME.0);
        if (style & WS_CHILD.0) == 0 {
            style |= WS_POPUP.0;
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);

        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ex &= !WS_EX_APPWINDOW.0;
        ex |= WS_EX_TOOLWINDOW.0;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);

        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

pub fn rect_to_rect_i(r: RECT) -> RectI {
    RectI {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

/// Detect whether the Windows 11 taskbar is currently using Light Theme
/// via HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\SystemUsesLightTheme.
pub fn is_taskbar_light_theme() -> bool {
    let subkey: Vec<u16> =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
    let value_name: Vec<u16> = "SystemUsesLightTheme\0".encode_utf16().collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut vtype = REG_VALUE_TYPE::default();
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut vtype),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && vtype == REG_DWORD && val == 1
    }
}
