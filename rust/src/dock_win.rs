use crate::config::AppConfig;
use crate::drop_target::{effect_link, effect_move, register_drop_target, revoke_drop_target, DropTargetCallback};
use crate::fs_service::{wide_null, DockFolder};
use crate::icon_service::IconService;
use crate::render::{Color, LayeredSurface, RenderContext};
use crate::taskbar::{
    compute_dock_bounds, detect_taskbar_edge, embed_as_taskbar_child, find_taskbar_hwnd,
    get_dpi_scale, get_primary_display_metrics, get_taskbar_rect, harden_overlay_window,
    is_taskbar_light_theme, resolve_dock_edge, DockEdge, RectI,
};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, DragQueryPoint, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsWindow, LoadCursorW, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenu, GWLP_USERDATA, GWL_STYLE, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL,
    MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, WM_DROPFILES, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const CMD_DOCK_CHANGE_ICON: u32 = 4101;
pub const CMD_DOCK_OPEN_EXPLORER: u32 = 4102;
pub const CMD_DOCK_COPY_PATH: u32 = 4103;
pub const CMD_DOCK_REMOVE: u32 = 4104;
pub const CMD_DOCK_SETTINGS: u32 = 4105;

#[derive(Debug, Clone)]
pub enum DockEvent {
    HoverFolder { index: usize, anchor_screen: RectI },
    PressFolder { index: usize },
    ClickFolder { index: usize, anchor_screen: RectI },
    MouseEnter,
    MouseLeave,
    ClickAddFolder,
    ClickPickRoot,
    ClickSettings,
    DragOffsetChanged { new_offset_dip: i32 },
    DragEnded,
    ContextAction { cmd: u32, folder_path: String, folder_source: String },
    DropPinFolders { paths: Vec<String> },
    DropFilesOnFolder { target_folder: String, paths: Vec<String> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    None,
    DragHandle,
    Folder(usize),
    EmptyPickRoot,
    BtnAdd,
    BtnSettings,
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct DockWindow {
    pub hwnd: HWND,
    surface: LayeredSurface,
    pub screen_bounds: RectI,
    pub embedded: bool,
    pub edge: DockEdge,
    pub scale: f32,
    pub visible: bool,
    folders: Vec<DockFolder>,
    active_folder: Option<String>,
    hover_target: HitTarget,
    pressed_target: HitTarget,
    drop_hover_index: Option<usize>,
    mouse_inside: bool,
    mouse_pos: Option<(f32, f32)>,
    scroll_offset: f32,
    max_scroll: f32,

    // Cached config flags & smooth macOS wave scales
    wave_enabled: bool,
    expand_hit: bool,
    last_gap_px: f32,
    icon_scales: Vec<f32>,
    target_scales: Vec<f32>,
    last_anim_tick: Instant,

    // Layout rects in physical window pixels
    drag_rect: RectF,
    list_viewport: RectF,
    folder_rects: Vec<RectF>,
    folder_hit_rects: Vec<RectF>,
    empty_rect: RectF,
    btn_add_rect: RectF,
    btn_settings_rect: RectF,

    // Dragging state
    dragging: bool,
    drag_start_cursor: POINT,
    drag_start_offset_px: i32,

    // Event queue drained by main controller
    pub pending_events: Vec<DockEvent>,
}

impl DockWindow {
    pub fn create(ctx: &RenderContext, config: &AppConfig) -> windows::core::Result<Box<Self>> {
        let surface = LayeredSurface::new(ctx)?;
        let edge = resolve_dock_edge(&config.dock_edge);
        let hinst = unsafe { GetModuleHandleW(None)? };
        let cls = wide_null("TrayDockNativeDock");
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(dock_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                48,
                300,
                HWND::default(),
                None,
                hinst,
                None,
            )?
        };

        harden_overlay_window(hwnd, true);

        let scale = get_dpi_scale(hwnd);
        let mut dock = Box::new(Self {
            hwnd,
            surface,
            screen_bounds: RectI { x: 0, y: 0, width: 48, height: 300 },
            embedded: false,
            edge,
            scale,
            visible: true,
            folders: Vec::new(),
            active_folder: None,
            hover_target: HitTarget::None,
            pressed_target: HitTarget::None,
            drop_hover_index: None,
            mouse_inside: false,
            mouse_pos: None,
            scroll_offset: 0.0,
            max_scroll: 0.0,
            wave_enabled: config.dock_wave_animation,
            expand_hit: config.dock_expand_hit_area,
            last_gap_px: (config.dock_icon_gap.clamp(0, 16) as f32 * scale).round(),
            icon_scales: Vec::new(),
            target_scales: Vec::new(),
            last_anim_tick: Instant::now(),
            drag_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            list_viewport: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            folder_rects: Vec::new(),
            folder_hit_rects: Vec::new(),
            empty_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_add_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_settings_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            dragging: false,
            drag_start_cursor: POINT::default(),
            drag_start_offset_px: 0,
            pending_events: Vec::new(),
        });

        let ptr = &mut *dock as *mut Self as isize;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        }

        dock.sync_parent(config);
        register_drop_target(hwnd, Box::new(DockDropCb { hwnd }));
        Ok(dock)
    }

    pub fn sync_parent(&mut self, config: &AppConfig) {
        self.scale = get_dpi_scale(self.hwnd);
        self.edge = resolve_dock_edge(&config.dock_edge);
        let want_embed = config.embed_in_taskbar && self.edge == detect_taskbar_edge();
        let actual_embedded = unsafe {
            let tray = find_taskbar_hwnd();
            !tray.0.is_null()
                && windows::Win32::UI::WindowsAndMessaging::GetAncestor(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GA_PARENT,
                ) == tray
        };
        if want_embed != actual_embedded || want_embed != self.embedded {
            if embed_as_taskbar_child(self.hwnd, want_embed) {
                self.embedded = want_embed;
                // Re-bind OLE drop target after reparenting so ole32 sees the updated hierarchy
                revoke_drop_target(self.hwnd);
                register_drop_target(self.hwnd, Box::new(DockDropCb { hwnd: self.hwnd }));
            }
        }
        if !self.embedded && config.always_on_top {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn set_folders(&mut self, folders: Vec<DockFolder>) {
        let n = folders.len();
        self.folders = folders;
        self.icon_scales.resize(n, 1.0);
        self.target_scales.resize(n, 1.0);
    }

    pub fn is_animating(&self) -> bool {
        if !self.visible {
            return false;
        }
        self.icon_scales
            .iter()
            .zip(self.target_scales.iter())
            .any(|(cur, tgt)| (*cur - *tgt).abs() > 0.004)
    }

    pub fn recompute_target_scales(&mut self) {
        let n = self.folders.len();
        if self.icon_scales.len() != n {
            self.icon_scales.resize(n, 1.0);
        }
        self.target_scales.resize(n, 1.0);
        let is_horiz = self.edge.is_horizontal();
        let wave_mouse = if self.wave_enabled && !self.dragging {
            self.mouse_pos.filter(|(mx, my)| self.list_viewport.contains(*mx, *my))
        } else {
            None
        };

        let radius = (self.folder_rects.first().map(|r| if is_horiz { r.w } else { r.h }).unwrap_or(40.0) * 2.35)
            .max(92.0 * self.scale);

        for i in 0..n {
            if self.pressed_target == HitTarget::Folder(i) {
                self.target_scales[i] = 0.90;
                continue;
            }
            if let Some((mx, my)) = wave_mouse {
                if let Some(r) = self.folder_rects.get(i) {
                    let dist = if is_horiz {
                        (mx - (r.x + r.w * 0.5)).abs()
                    } else {
                        (my - (r.y + r.h * 0.5)).abs()
                    };
                    if dist < radius {
                        let t = 0.5 * (1.0 + (std::f32::consts::PI * dist / radius).cos());
                        self.target_scales[i] = 1.0 + 0.34 * t;
                    } else {
                        self.target_scales[i] = 1.0;
                    }
                } else {
                    self.target_scales[i] = 1.0;
                }
            } else if self.hover_target == HitTarget::Folder(i) {
                self.target_scales[i] = 1.08;
            } else {
                self.target_scales[i] = 1.0;
            }
        }
    }

    pub fn tick_animation(
        &mut self,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last_anim_tick).as_secs_f32().clamp(0.001, 0.05);
        self.last_anim_tick = now;

        self.recompute_target_scales();
        let k = 1.0 - (-dt * 20.0).exp();
        let mut any_moving = false;
        for (cur, tgt) in self.icon_scales.iter_mut().zip(self.target_scales.iter()) {
            *cur += (*tgt - *cur) * k;
            if (*cur - *tgt).abs() <= 0.004 {
                *cur = *tgt;
            } else {
                any_moving = true;
            }
        }
        self.relayout_and_render(ctx, icons, config);
        any_moving
    }

    pub fn set_active_folder(&mut self, path: Option<String>) {
        self.active_folder = path;
    }

    pub fn clear_hover(&mut self) {
        self.hover_target = HitTarget::None;
        self.pressed_target = HitTarget::None;
        self.mouse_inside = false;
        self.mouse_pos = None;
        self.recompute_target_scales();
    }

    pub fn set_click_through(&self, ignore: bool) {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, WS_EX_TRANSPARENT};
            let mut ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            if ignore {
                ex |= WS_EX_TRANSPARENT.0;
            } else {
                ex &= !WS_EX_TRANSPARENT.0;
            }
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
        }
    }

    pub fn show(&mut self) {
        self.visible = true;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn hide(&mut self) {
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn btn_and_icon_dip(&self, config: &AppConfig) -> (f32, f32) {
        match config.dock_icon_size.as_str() {
            "small" => (34.0, 20.0),
            "large" => (44.0, 26.0),
            _ => (40.0, 23.0),
        }
    }

    pub fn relayout_and_render(
        &mut self,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        self.scale = get_dpi_scale(self.hwnd);
        let s = self.scale;
        self.edge = resolve_dock_edge(&config.dock_edge);
        let is_horiz = self.edge.is_horizontal();
        let (btn_dip, icon_dip) = self.btn_and_icon_dip(config);
        let btn_px = (btn_dip * s).round();
        let icon_px = (icon_dip * s).round();
        let gap_px = (config.dock_icon_gap.clamp(0, 16) as f32 * s).round();
        self.wave_enabled = config.dock_wave_animation;
        self.expand_hit = config.dock_expand_hit_area;
        self.last_gap_px = gap_px;
        let handle_span = (14.0 * s).round();
        let action_btn_main = (24.0 * s).round();
        let action_btn_cross = (28.0 * s).round();
        let actions_span = action_btn_main * 2.0 + (4.0 * s).round();
        let pad = if self.embedded { (2.0 * s).round() } else { (8.0 * s).round() };

        let count = self.folders.len();
        let max_vis = config.max_visible_icons.max(0) as usize;
        let vis_count = if count == 0 {
            1
        } else if max_vis > 0 {
            count.min(max_vis)
        } else {
            count
        };
        let list_vis_span = (vis_count as f32) * btn_px + (vis_count.saturating_sub(1) as f32) * gap_px;
        let list_total_span = if count == 0 {
            btn_px
        } else {
            (count as f32) * btn_px + (count.saturating_sub(1) as f32) * gap_px
        };

        let desired_main = (pad * 2.0 + handle_span + list_vis_span + actions_span + 10.0 * s).ceil() as i32;
        let desired_cross = (btn_px + pad * 2.0 + 4.0 * s).ceil() as i32;

        let (req_w, req_h) = if is_horiz {
            (desired_main, desired_cross)
        } else {
            (desired_cross, desired_main)
        };

        let bounds = compute_dock_bounds(
            self.edge,
            req_w,
            req_h,
            config.dock_offset,
            config.dock_gap,
            self.embedded,
            s,
        );
        self.screen_bounds = bounds;

        // Compute internal layout rects
        let w = bounds.width as f32;
        let h = bounds.height as f32;
        let actual_list_span = if is_horiz {
            (w - pad * 2.0 - handle_span - actions_span - 8.0 * s).max(btn_px)
        } else {
            (h - pad * 2.0 - handle_span - actions_span - 8.0 * s).max(btn_px)
        };
        self.max_scroll = (list_total_span - actual_list_span).max(0.0);
        self.scroll_offset = self.scroll_offset.clamp(0.0, self.max_scroll);

        self.folder_rects.clear();
        self.folder_hit_rects.clear();
        let half_gap = gap_px * 0.5;
        if !is_horiz {
            self.drag_rect = RectF {
                x: if self.expand_hit { 0.0 } else { (w - 34.0 * s) * 0.5 },
                y: pad,
                w: if self.expand_hit { w } else { 34.0 * s },
                h: handle_span,
            };
            let list_y = self.drag_rect.y + self.drag_rect.h + 2.0 * s;
            self.list_viewport = RectF {
                x: 0.0,
                y: list_y,
                w,
                h: actual_list_span,
            };
            if count == 0 {
                self.empty_rect = RectF {
                    x: (w - btn_px) * 0.5,
                    y: list_y,
                    w: btn_px,
                    h: btn_px,
                };
            } else {
                self.empty_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                for i in 0..count {
                    let y = list_y + (i as f32) * (btn_px + gap_px) - self.scroll_offset;
                    let vr = RectF {
                        x: (w - btn_px) * 0.5,
                        y,
                        w: btn_px,
                        h: btn_px,
                    };
                    let hr = if self.expand_hit {
                        RectF {
                            x: 0.0,
                            y: y - half_gap,
                            w,
                            h: btn_px + gap_px,
                        }
                    } else {
                        vr
                    };
                    self.folder_rects.push(vr);
                    self.folder_hit_rects.push(hr);
                }
            }
            let act_y = list_y + actual_list_span + 4.0 * s;
            self.btn_add_rect = RectF {
                x: (w - action_btn_cross) * 0.5,
                y: act_y,
                w: action_btn_cross,
                h: action_btn_main,
            };
            self.btn_settings_rect = RectF {
                x: (w - action_btn_cross) * 0.5,
                y: act_y + action_btn_main + 2.0 * s,
                w: action_btn_cross,
                h: action_btn_main,
            };
        } else {
            self.drag_rect = RectF {
                x: pad,
                y: if self.expand_hit { 0.0 } else { (h - 34.0 * s) * 0.5 },
                w: handle_span,
                h: if self.expand_hit { h } else { 34.0 * s },
            };
            let list_x = self.drag_rect.x + self.drag_rect.w + 2.0 * s;
            self.list_viewport = RectF {
                x: list_x,
                y: 0.0,
                w: actual_list_span,
                h,
            };
            if count == 0 {
                self.empty_rect = RectF {
                    x: list_x,
                    y: (h - btn_px) * 0.5,
                    w: btn_px,
                    h: btn_px,
                };
            } else {
                self.empty_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                for i in 0..count {
                    let x = list_x + (i as f32) * (btn_px + gap_px) - self.scroll_offset;
                    let vr = RectF {
                        x,
                        y: (h - btn_px) * 0.5,
                        w: btn_px,
                        h: btn_px,
                    };
                    let hr = if self.expand_hit {
                        RectF {
                            x: x - half_gap,
                            y: 0.0,
                            w: btn_px + gap_px,
                            h,
                        }
                    } else {
                        vr
                    };
                    self.folder_rects.push(vr);
                    self.folder_hit_rects.push(hr);
                }
            }
            let act_x = list_x + actual_list_span + 4.0 * s;
            self.btn_add_rect = RectF {
                x: act_x,
                y: (h - action_btn_cross) * 0.5,
                w: action_btn_main,
                h: action_btn_cross,
            };
            self.btn_settings_rect = RectF {
                x: act_x + action_btn_main + 2.0 * s,
                y: (h - action_btn_cross) * 0.5,
                w: action_btn_main,
                h: action_btn_cross,
            };
        }
        self.recompute_target_scales();

        // Paint frame
        if !self.surface.begin(bounds.width, bounds.height) {
            return;
        }

        if !self.embedded {
            self.surface.fill_glass_capsule(
                4.0 * s,
                4.0 * s,
                w - 8.0 * s,
                h - 8.0 * s,
                14.0 * s,
                config.opacity,
                false,
                &config.accent_color,
                false,
            );
        } else if self.expand_hit {
            // UpdateLayeredWindow passes clicks through alpha=0 pixels;
            // a 1/255 invisible fill captures mouse across the entire taskbar width & icon gaps.
            self.surface
                .fill_rounded_rect(0.0, 0.0, w, h, 0.0, Color::rgba(0, 0, 0, 1.0 / 255.0));
        } else {
            let hit_fill = Color::rgba(0, 0, 0, 1.0 / 255.0);
            self.surface.fill_rounded_rect(
                self.drag_rect.x,
                self.drag_rect.y,
                self.drag_rect.w,
                self.drag_rect.h,
                4.0 * s,
                hit_fill,
            );
            for r in &self.folder_rects {
                self.surface
                    .fill_rounded_rect(r.x, r.y, r.w, r.h, 7.0 * s, hit_fill);
            }
            for r in [self.btn_add_rect, self.btn_settings_rect] {
                self.surface
                    .fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, hit_fill);
            }
        }

        // Detect Windows 11 light taskbar theme so controls stay crisp & legible on light backgrounds
        let light_tb = self.embedded && is_taskbar_light_theme();

        // Subtle drag handle pill
        let handle_alpha = if self.hover_target == HitTarget::DragHandle || self.dragging {
            0.92
        } else if self.mouse_inside {
            if light_tb { 0.72 } else { 0.62 }
        } else if light_tb {
            0.46
        } else {
            0.34
        };
        let handle_col = if light_tb {
            Color::rgba(24, 28, 36, handle_alpha)
        } else {
            Color::rgba(255, 255, 255, handle_alpha)
        };
        if !is_horiz {
            let gw = 18.0 * s;
            let gh = 3.0 * s;
            self.surface.fill_rounded_rect(
                self.drag_rect.x + (self.drag_rect.w - gw) * 0.5,
                self.drag_rect.y + (self.drag_rect.h - gh) * 0.5,
                gw,
                gh,
                gh * 0.5,
                handle_col,
            );
        } else {
            let gw = 3.0 * s;
            let gh = 18.0 * s;
            self.surface.fill_rounded_rect(
                self.drag_rect.x + (self.drag_rect.w - gw) * 0.5,
                self.drag_rect.y + (self.drag_rect.h - gh) * 0.5,
                gw,
                gh,
                gw * 0.5,
                handle_col,
            );
        }

        // Clip folder list viewport
        self.surface.push_clip(
            self.list_viewport.x,
            self.list_viewport.y,
            self.list_viewport.w,
            self.list_viewport.h,
        );

        let accent = Color::from_hex(&config.accent_color, 1.0);
        if count == 0 {
            let r = self.empty_rect;
            let bg_a = if self.hover_target == HitTarget::EmptyPickRoot { 0.28 } else { 0.14 };
            self.surface
                .fill_rounded_rect(r.x, r.y, r.w, r.h, 8.0 * s, Color::from_hex(&config.accent_color, bg_a));
            self.surface
                .stroke_rounded_rect(r.x, r.y, r.w, r.h, 8.0 * s, Color::from_hex(&config.accent_color, 0.6), 1.0 * s);
            self.surface
                .draw_fluent_icon(ctx, "\u{E710}", r.x, r.y, r.w, r.h, 18.0 * s, accent);
        } else {
            let icon_render_px = (icon_px * 2.0).round().max(32.0) as u32;
            for (i, folder) in self.folders.iter().enumerate() {
                let r = self.folder_rects[i];
                if !is_horiz && (r.y + r.h < self.list_viewport.y || r.y > self.list_viewport.y + self.list_viewport.h) {
                    continue;
                }
                if is_horiz && (r.x + r.w < self.list_viewport.x || r.x > self.list_viewport.x + self.list_viewport.w) {
                    continue;
                }
                let is_hover = self.hover_target == HitTarget::Folder(i);
                let is_drop_target = self.drop_hover_index == Some(i);
                let is_active = self.active_folder.as_deref() == Some(folder.path.as_str());

                if is_drop_target {
                    self.surface.fill_rounded_rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        7.0 * s,
                        Color::from_hex(&config.accent_color, 0.30),
                    );
                    self.surface.stroke_rounded_rect(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        7.0 * s,
                        accent,
                        1.5 * s,
                    );
                } else if is_active {
                    let active_bg = if light_tb {
                        Color::rgba(0, 0, 0, 0.11)
                    } else {
                        Color::rgba(255, 255, 255, 0.13)
                    };
                    let active_bd = if light_tb {
                        Color::rgba(0, 0, 0, 0.12)
                    } else {
                        Color::rgba(255, 255, 255, 0.10)
                    };
                    self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 7.0 * s, active_bg);
                    self.surface.stroke_rounded_rect(r.x, r.y, r.w, r.h, 7.0 * s, active_bd, 1.0);
                    // Active accent pill indicator
                    let pill_t = 3.0 * s;
                    let pill_l = 18.0 * s;
                    if !is_horiz {
                        let px = if self.edge == DockEdge::Right {
                            (r.x + r.w).min(w - pill_t)
                        } else {
                            (r.x - pill_t).max(0.0)
                        };
                        self.surface.fill_rounded_rect(
                            px,
                            r.y + (r.h - pill_l) * 0.5,
                            pill_t,
                            pill_l,
                            pill_t * 0.5,
                            accent,
                        );
                    } else {
                        let py = if self.edge == DockEdge::Top {
                            (r.y - pill_t).max(0.0)
                        } else {
                            (r.y + r.h).min(h - pill_t)
                        };
                        self.surface.fill_rounded_rect(
                            r.x + (r.w - pill_l) * 0.5,
                            py,
                            pill_l,
                            pill_t,
                            pill_t * 0.5,
                            accent,
                        );
                    }
                } else if is_hover {
                    let hover_bg = if light_tb {
                        Color::rgba(0, 0, 0, 0.075)
                    } else {
                        Color::rgba(255, 255, 255, 0.09)
                    };
                    let hover_bd = if light_tb {
                        Color::rgba(0, 0, 0, 0.08)
                    } else {
                        Color::rgba(255, 255, 255, 0.06)
                    };
                    self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 7.0 * s, hover_bg);
                    self.surface.stroke_rounded_rect(r.x, r.y, r.w, r.h, 7.0 * s, hover_bd, 1.0);
                }

                let scale_mul = self.icon_scales.get(i).copied().unwrap_or(1.0);
                let max_fit = if is_horiz {
                    (h - 4.0 * s).max(icon_px)
                } else {
                    (w - 4.0 * s).max(icon_px)
                };
                let dw = (icon_px * scale_mul).min(max_fit);
                let dh = (icon_px * scale_mul).min(max_fit);
                let pop = ((scale_mul - 1.0).max(0.0) * 6.0 * s).min(2.5 * s);
                let (pop_x, pop_y) = match self.edge {
                    DockEdge::Left => (pop, 0.0),
                    DockEdge::Right => (-pop, 0.0),
                    DockEdge::Top => (0.0, pop),
                    DockEdge::Bottom => (0.0, -pop),
                };
                let ix = r.x + (r.w - dw) * 0.5 + pop_x;
                let iy = r.y + (r.h - dh) * 0.5 + pop_y;

                let bmp = if let Some(ref custom) = folder.custom_icon {
                    icons.get_custom_icon(custom, icon_render_px)
                } else {
                    icons.get_preset_icon(
                        folder.icon_preset.as_deref(),
                        folder.color.as_deref(),
                        &folder.name,
                        icon_render_px,
                    )
                };
                if let Some(img) = bmp {
                    self.surface.draw_bgra(&img, ix, iy, dw, dh, 1.0);
                }
            }
        }
        self.surface.pop_clip();

        // Bottom quiet utility buttons (+ and Settings)
        let util_alpha = if self.mouse_inside {
            if light_tb { 0.96 } else { 0.95 }
        } else if light_tb {
            0.80
        } else {
            0.76
        };
        let util_col = if light_tb {
            Color::rgba(24, 28, 36, util_alpha)
        } else {
            Color::rgba(240, 240, 244, util_alpha)
        };
        let util_hover_bg = if light_tb {
            Color::rgba(0, 0, 0, 0.09)
        } else {
            Color::rgba(255, 255, 255, 0.12)
        };
        for (target, rect, glyph) in [
            (HitTarget::BtnAdd, self.btn_add_rect, "\u{E710}"),
            (HitTarget::BtnSettings, self.btn_settings_rect, "\u{E713}"),
        ] {
            if self.hover_target == target {
                self.surface
                    .fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 6.0 * s, util_hover_bg);
            }
            self.surface.draw_fluent_icon(
                ctx,
                glyph,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                14.5 * s,
                util_col,
            );
        }

        // Compute parent-relative position when embedded as child of Shell_TrayWnd
        let (win_x, win_y) = if self.embedded {
            let tb = get_taskbar_rect(self.edge, s);
            (bounds.x - tb.x, bounds.y - tb.y)
        } else {
            (bounds.x, bounds.y)
        };
        self.surface.end_and_present(self.hwnd, win_x, win_y, 255);
    }

    fn hit_test(&self, px: f32, py: f32) -> HitTarget {
        if self.drag_rect.contains(px, py) {
            return HitTarget::DragHandle;
        }
        if self.btn_add_rect.contains(px, py) {
            return HitTarget::BtnAdd;
        }
        if self.btn_settings_rect.contains(px, py) {
            return HitTarget::BtnSettings;
        }
        if self.folders.is_empty() && self.empty_rect.contains(px, py) {
            return HitTarget::EmptyPickRoot;
        }
        if self.list_viewport.contains(px, py) {
            for (i, r) in self.folder_hit_rects.iter().enumerate() {
                if r.contains(px, py) {
                    return HitTarget::Folder(i);
                }
            }
        }
        HitTarget::None
    }

    fn folder_screen_rect(&self, idx: usize) -> RectI {
        if let Some(r) = self.folder_rects.get(idx) {
            RectI {
                x: self.screen_bounds.x + r.x.round() as i32,
                y: self.screen_bounds.y + r.y.round() as i32,
                width: r.w.round() as i32,
                height: r.h.round() as i32,
            }
        } else {
            self.screen_bounds
        }
    }

    fn show_folder_context_menu(&mut self, idx: usize) {
        let Some(folder) = self.folders.get(idx).cloned() else {
            return;
        };
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let items = [
                (CMD_DOCK_CHANGE_ICON, "更改图标..."),
                (CMD_DOCK_OPEN_EXPLORER, "在资源管理器中打开"),
                (CMD_DOCK_COPY_PATH, "复制文件夹路径"),
                (0, ""),
                (CMD_DOCK_REMOVE, "从收纳条移除"),
                (CMD_DOCK_SETTINGS, "打开偏好设置..."),
            ];
            for (id, label) in items {
                if id == 0 {
                    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                } else {
                    let w = wide_null(label);
                    let _ = AppendMenuW(hmenu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
                }
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
            if cmd.0 != 0 {
                self.pending_events.push(DockEvent::ContextAction {
                    cmd: cmd.0 as u32,
                    folder_path: folder.path,
                    folder_source: folder.source,
                });
            }
        }
    }

    fn handle_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_SETCURSOR => {
                let idc = match self.hover_target {
                    HitTarget::DragHandle => IDC_SIZEALL,
                    HitTarget::None => IDC_ARROW,
                    _ => IDC_HAND,
                };
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, idc) {
                        SetCursor(cur);
                    }
                }
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                self.mouse_pos = Some((x, y));

                if !self.mouse_inside {
                    self.mouse_inside = true;
                    unsafe {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: self.hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    self.pending_events.push(DockEvent::MouseEnter);
                }

                if self.dragging {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    let delta = if self.edge.is_horizontal() {
                        pt.x - self.drag_start_cursor.x
                    } else {
                        pt.y - self.drag_start_cursor.y
                    };
                    let area = if self.embedded {
                        get_taskbar_rect(self.edge, self.scale)
                    } else {
                        get_primary_display_metrics().work_area
                    };
                    let max_off = if self.edge.is_horizontal() {
                        (area.width - self.screen_bounds.width - 4).max(4)
                    } else {
                        (area.height - self.screen_bounds.height - 4).max(4)
                    };
                    let next_px = (self.drag_start_offset_px + delta).clamp(4, max_off);
                    let next_dip = (next_px as f32 / self.scale.max(0.5)).round() as i32;
                    self.pending_events
                        .push(DockEvent::DragOffsetChanged { new_offset_dip: next_dip });
                    return Some(LRESULT(0));
                }

                let hit = self.hit_test(x, y);
                if hit != self.hover_target {
                    self.hover_target = hit;
                    if let HitTarget::Folder(idx) = hit {
                        let anchor_screen = self.folder_screen_rect(idx);
                        self.pending_events.push(DockEvent::HoverFolder {
                            index: idx,
                            anchor_screen,
                        });
                    }
                }
                self.recompute_target_scales();
                self.last_anim_tick = Instant::now();
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                        crate::main_msg_hwnd(),
                        crate::WM_DOCK_DIRTY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                return Some(LRESULT(0));
            }
            WM_MOUSELEAVE => {
                self.mouse_inside = false;
                self.mouse_pos = None;
                self.hover_target = HitTarget::None;
                self.pressed_target = HitTarget::None;
                self.recompute_target_scales();
                self.last_anim_tick = Instant::now();
                self.pending_events.push(DockEvent::MouseLeave);
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                        crate::main_msg_hwnd(),
                        crate::WM_DOCK_DIRTY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                return Some(LRESULT(0));
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let hit = self.hit_test(x, y);
                self.pressed_target = hit;
                match hit {
                    HitTarget::DragHandle => {
                        self.dragging = true;
                        unsafe {
                            let _ = GetCursorPos(&mut self.drag_start_cursor);
                            SetCapture(self.hwnd);
                        }
                        let area = if self.embedded {
                            get_taskbar_rect(self.edge, self.scale)
                        } else {
                            get_primary_display_metrics().work_area
                        };
                        self.drag_start_offset_px = if self.edge.is_horizontal() {
                            self.screen_bounds.x - area.x
                        } else {
                            self.screen_bounds.y - area.y
                        };
                    }
                    HitTarget::Folder(idx) => {
                        self.pending_events.push(DockEvent::PressFolder { index: idx });
                    }
                    _ => {}
                }
                return Some(LRESULT(0));
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if self.dragging {
                    self.dragging = false;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.pending_events.push(DockEvent::DragEnded);
                    self.pressed_target = HitTarget::None;
                    return Some(LRESULT(0));
                }
                let hit = self.hit_test(x, y);
                if hit == self.pressed_target {
                    match hit {
                        HitTarget::Folder(idx) => {
                            let anchor_screen = self.folder_screen_rect(idx);
                            self.pending_events.push(DockEvent::ClickFolder {
                                index: idx,
                                anchor_screen,
                            });
                        }
                        HitTarget::BtnAdd => self.pending_events.push(DockEvent::ClickAddFolder),
                        HitTarget::EmptyPickRoot => {
                            self.pending_events.push(DockEvent::ClickPickRoot)
                        }
                        HitTarget::BtnSettings => self.pending_events.push(DockEvent::ClickSettings),
                        _ => {}
                    }
                }
                self.pressed_target = HitTarget::None;
                return Some(LRESULT(0));
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let HitTarget::Folder(idx) = self.hit_test(x, y) {
                    self.show_folder_context_menu(idx);
                }
                return Some(LRESULT(0));
            }
            WM_MOUSEWHEEL => {
                if self.max_scroll > 0.0 {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    self.scroll_offset = (self.scroll_offset - delta * 0.35).clamp(0.0, self.max_scroll);
                }
                return Some(LRESULT(0));
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut _);
                let mut pt = POINT::default();
                let mut paths = Vec::new();
                unsafe {
                    let _ = DragQueryPoint(hdrop, &mut pt);
                    let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, None);
                        if len > 0 {
                            let mut buf = vec![0u16; (len + 1) as usize];
                            DragQueryFileW(hdrop, i, Some(&mut buf));
                            paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                        }
                    }
                    DragFinish(hdrop);
                }
                if !paths.is_empty() {
                    if let HitTarget::Folder(idx) = self.hit_test(pt.x as f32, pt.y as f32) {
                        if let Some(f) = self.folders.get(idx) {
                            self.pending_events.push(DockEvent::DropFilesOnFolder {
                                target_folder: f.path.clone(),
                                paths,
                            });
                            return Some(LRESULT(0));
                        }
                    }
                    self.pending_events.push(DockEvent::DropPinFolders { paths });
                }
                return Some(LRESULT(0));
            }
            _ => {}
        }
        None
    }

    fn screen_to_local(&self, sx: i32, sy: i32) -> (f32, f32) {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut r).is_ok() } {
            ((sx - r.left) as f32, (sy - r.top) as f32)
        } else {
            ((sx - self.screen_bounds.x) as f32, (sy - self.screen_bounds.y) as f32)
        }
    }

    fn folder_index_at_screen(&self, sx: i32, sy: i32) -> Option<usize> {
        let (lx, ly) = self.screen_to_local(sx, sy);
        if let HitTarget::Folder(idx) = self.hit_test(lx, ly) {
            return Some(idx);
        }
        // Fallback when hovering slightly inside list_viewport gaps/edges
        if !self.folders.is_empty() && self.list_viewport.contains(lx, ly) {
            let is_horiz = self.edge.is_horizontal();
            let mut best: Option<(usize, f32)> = None;
            for (i, r) in self.folder_rects.iter().enumerate() {
                let d = if is_horiz {
                    (lx - (r.x + r.w * 0.5)).abs()
                } else {
                    (ly - (r.y + r.h * 0.5)).abs()
                };
                if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((i, d));
                }
            }
            if let Some((idx, _)) = best {
                return Some(idx);
            }
        }
        None
    }

    fn on_ole_drag_over(&mut self, sx: i32, sy: i32) -> windows::Win32::System::Ole::DROPEFFECT {
        let (lx, ly) = self.screen_to_local(sx, sy);
        let next_idx = self.folder_index_at_screen(sx, sy);
        self.mouse_pos = Some((lx, ly));
        if next_idx != self.drop_hover_index || self.wave_enabled {
            self.drop_hover_index = next_idx;
            self.recompute_target_scales();
            self.last_anim_tick = Instant::now();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    crate::main_msg_hwnd(),
                    crate::WM_DOCK_DIRTY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if next_idx.is_some() {
            effect_move()
        } else {
            effect_link()
        }
    }

    fn on_ole_drag_leave(&mut self) {
        if self.drop_hover_index.is_some() || self.mouse_pos.is_some() {
            self.drop_hover_index = None;
            self.mouse_pos = None;
            self.recompute_target_scales();
            self.last_anim_tick = Instant::now();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    crate::main_msg_hwnd(),
                    crate::WM_DOCK_DIRTY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn on_ole_drop(&mut self, sx: i32, sy: i32, paths: Vec<String>) {
        self.drop_hover_index = None;
        self.mouse_pos = None;
        if paths.is_empty() {
            return;
        }
        if let Some(idx) = self.folder_index_at_screen(sx, sy) {
            if let Some(f) = self.folders.get(idx) {
                self.pending_events.push(DockEvent::DropFilesOnFolder {
                    target_folder: f.path.clone(),
                    paths,
                });
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                        crate::main_msg_hwnd(),
                        crate::WM_DOCK_DIRTY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                return;
            }
        }
        self.pending_events.push(DockEvent::DropPinFolders { paths });
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                crate::main_msg_hwnd(),
                crate::WM_DOCK_DIRTY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    /// Cleanly detach from Shell_TrayWnd and destroy the dock window before process teardown.
    /// Prevents cross-process input-queue deadlock with explorer.exe on exit.
    pub fn cleanup(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let hwnd = self.hwnd;
        self.hwnd = HWND::default();
        self.visible = false;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if IsWindow(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
                revoke_drop_target(hwnd);
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                if self.embedded || (style & WS_CHILD.0) != 0 {
                    let _ = SetParent(hwnd, HWND::default());
                    let new_style = (style & !WS_CHILD.0) | WS_POPUP.0;
                    SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
                    self.embedded = false;
                }
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Drop for DockWindow {
    fn drop(&mut self) {
        self.cleanup();
    }
}

struct DockDropCb {
    hwnd: HWND,
}

impl DropTargetCallback for DockDropCb {
    fn on_drag_over(&self, client_x: i32, client_y: i32) -> windows::Win32::System::Ole::DROPEFFECT {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut DockWindow;
            if !ptr.is_null() {
                return (*ptr).on_ole_drag_over(client_x, client_y);
            }
        }
        effect_move()
    }

    fn on_drag_leave(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut DockWindow;
            if !ptr.is_null() {
                (*ptr).on_ole_drag_leave();
            }
        }
    }

    fn on_drop(&self, client_x: i32, client_y: i32, paths: Vec<String>) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut DockWindow;
            if !ptr.is_null() {
                (*ptr).on_ole_drop(client_x, client_y, paths);
            }
        }
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockWindow;
    if !ptr.is_null() {
        let dock = &mut *ptr;
        if let Some(res) = dock.handle_message(msg, wparam, lparam) {
            return res;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
