use crate::config::AppConfig;
use crate::drop_target::{effect_move, register_drop_target, revoke_drop_target, DropTargetCallback};
use crate::fs_service::{list_folder_entries, wide_null, FolderEntry};
use crate::icon_service::IconService;
use crate::render::{Color, LayeredSurface, RenderContext};
use crate::taskbar::{
    get_dpi_scale, get_primary_display_metrics, harden_overlay_window, DockEdge, RectI,
};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, DragQueryPoint, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, LoadCursorW, RegisterClassExW, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu,
    GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, MF_SEPARATOR, MF_STRING,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, WM_CHAR, WM_DROPFILES, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const CMD_ITEM_OPEN: u32 = 4201;
pub const CMD_ITEM_RUN_ADMIN: u32 = 4202;
pub const CMD_ITEM_SHOW_EXPLORER: u32 = 4203;
pub const CMD_ITEM_COPY_PATH: u32 = 4204;
pub const CMD_ITEM_PIN_FOLDER: u32 = 4205;

#[derive(Debug, Clone)]
pub enum FlyoutEvent {
    MouseEnter,
    MouseLeave,
    Activity,
    CloseRequested,
    TogglePinned,
    OpenItem { path: String },
    OpenFolder { path: String },
    ContextAction { cmd: u32, path: String, is_dir: bool },
    DropFilesOnColumn { target_folder: String, paths: Vec<String> },
    ReorderItems { folder_path: String, ordered_raw_names: Vec<String> },
    StartExternalDrag { path: String },
}

#[derive(Clone)]
struct ItemPress {
    col_idx: usize,
    entry_idx: usize,
    entry_path: String,
    can_reorder: bool,
    start_x: f32,
    start_y: f32,
    grab_offset: f32,
    since: Instant,
}

#[derive(Clone, Copy)]
struct DragReorder {
    col_idx: usize,
    src_idx: usize,
    target_idx: usize,
    cur_pos: f32,
    grab_offset: f32,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlyoutHit {
    None,
    BtnPin,
    BtnClose,
    BtnSearch(usize),
    BtnExplorer(usize),
    SearchBox(usize),
    Item(usize, usize), // (col_idx, filtered_item_idx)
}

pub struct FlyoutColumn {
    pub folder_path: String,
    pub folder_name: String,
    pub entries: Vec<FolderEntry>,
    pub search_visible: bool,
    pub search_query: String,
    pub open_sub_path: Option<String>,
    pub scroll_pos: f32,
    pub max_scroll: f32,

    // Layout rects (physical window px)
    col_rect: RectF,
    header_rect: RectF,
    btn_pin_rect: RectF,
    btn_search_rect: RectF,
    btn_explorer_rect: RectF,
    btn_close_rect: RectF,
    search_rect: RectF,
    list_rect: RectF,
    item_rects: Vec<RectF>,
    cross_size: f32,
    natural_span: f32,
    target_span: f32,
    current_span: f32,
}

impl FlyoutColumn {
    fn new(folder_path: String, folder_name: String, entries: Vec<FolderEntry>) -> Self {
        Self {
            folder_path,
            folder_name,
            entries,
            search_visible: false,
            search_query: String::new(),
            open_sub_path: None,
            scroll_pos: 0.0,
            max_scroll: 0.0,
            col_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            header_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_pin_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_search_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_explorer_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            btn_close_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            search_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            list_rect: RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            item_rects: Vec::new(),
            cross_size: 108.0,
            natural_span: 160.0,
            target_span: 160.0,
            current_span: 160.0,
        }
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            (0..self.entries.len()).collect()
        } else {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    e.name.to_lowercase().contains(&q) || e.raw_name.to_lowercase().contains(&q)
                })
                .map(|(i, _)| i)
                .collect()
        }
    }
}

struct AcrylicSlot {
    hwnd: HWND,
    visible: bool,
}

unsafe extern "system" fn acrylic_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

impl AcrylicSlot {
    fn create() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            let cls = wide_null("TrayDockNativeAcrylicBg");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(acrylic_wnd_proc),
                hInstance: hinst.into(),
                hbrBackground: CreateSolidBrush(COLORREF(0)),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                -2000,
                -2000,
                100,
                100,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .ok()?;

            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let backdrop = DWMSBT_TRANSIENTWINDOW;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            Some(Self {
                hwnd,
                visible: false,
            })
        }
    }

    fn show_below(&mut self, foreground: HWND, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                foreground,
                x,
                y,
                w.max(10),
                h.max(10),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.visible = true;
    }

    fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }
}

impl Drop for AcrylicSlot {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

pub struct FlyoutWindow {
    pub hwnd: HWND,
    surface: LayeredSurface,
    acrylic_slots: Vec<AcrylicSlot>,
    pub visible: bool,
    pub pinned: bool,
    pub edge: DockEdge,
    pub scale: f32,
    pub window_bounds: RectI,
    pub capsule_screen_rect: RectI,
    pub active_root_path: Option<String>,

    columns: Vec<FlyoutColumn>,
    hover_hit: FlyoutHit,
    drop_hover_item: Option<(usize, usize)>, // (col_idx, entry_idx) when dragging over a subfolder
    drop_hover_col: Option<usize>,
    active_search_col: Option<usize>,
    mouse_inside: bool,
    mouse_pos: Option<(f32, f32)>,

    // Pending sub-column hover trigger
    sub_hover_pending: Option<(usize, Option<usize>, Instant)>, // (col_idx, Some(entry_idx) or None to close)

    // Long-press drag reorder state
    item_press: Option<ItemPress>,
    drag_reorder: Option<DragReorder>,

    // Smooth animation state (main_pos = top_y for vertical, left_x for horizontal)
    current_main_pos: f32,
    target_main_pos: f32,
    alpha: f32,
    target_alpha: f32,
    hiding: bool,
    last_anim_tick: Instant,
    dock_bounds: RectI,
    anchor_rect: RectI,

    pub pending_events: Vec<FlyoutEvent>,
}

impl FlyoutWindow {
    pub fn create(ctx: &RenderContext) -> windows::core::Result<Box<Self>> {
        let surface = LayeredSurface::new(ctx)?;
        let hinst = unsafe { GetModuleHandleW(None)? };
        let cls = wide_null("TrayDockNativeFlyout");
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(flyout_wnd_proc),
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
                -2000,
                -2000,
                160,
                700,
                HWND::default(),
                None,
                hinst,
                None,
            )?
        };

        harden_overlay_window(hwnd, false);

        let scale = get_dpi_scale(hwnd);
        let mut flyout = Box::new(Self {
            hwnd,
            surface,
            acrylic_slots: Vec::new(),
            visible: false,
            pinned: false,
            edge: DockEdge::Left,
            scale,
            window_bounds: RectI { x: -2000, y: -2000, width: 160, height: 700 },
            capsule_screen_rect: RectI::default(),
            active_root_path: None,
            columns: Vec::new(),
            hover_hit: FlyoutHit::None,
            drop_hover_item: None,
            drop_hover_col: None,
            active_search_col: None,
            mouse_inside: false,
            mouse_pos: None,
            sub_hover_pending: None,
            item_press: None,
            drag_reorder: None,
            current_main_pos: 100.0,
            target_main_pos: 100.0,
            alpha: 0.0,
            target_alpha: 0.0,
            hiding: false,
            last_anim_tick: Instant::now(),
            dock_bounds: RectI::default(),
            anchor_rect: RectI::default(),
            pending_events: Vec::new(),
        });

        let ptr = &mut *flyout as *mut Self as isize;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        }
        register_drop_target(hwnd, Box::new(FlyoutDropCb { hwnd }));
        Ok(flyout)
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_reorder.is_some()
    }

    pub fn is_animating(&self) -> bool {
        if !self.visible && !self.hiding {
            return false;
        }
        if self.item_press.is_some() || self.drag_reorder.is_some() {
            return true;
        }
        if (self.alpha - self.target_alpha).abs() > 0.015 {
            return true;
        }
        if (self.current_main_pos - self.target_main_pos).abs() > 0.6 {
            return true;
        }
        for col in &self.columns {
            if (col.current_span - col.target_span).abs() > 0.6 {
                return true;
            }
        }
        self.sub_hover_pending.is_some()
    }

    pub fn show_folder(
        &mut self,
        folder_path: String,
        folder_name: String,
        entries: Vec<FolderEntry>,
        edge: DockEdge,
        dock_bounds: RectI,
        anchor_rect: RectI,
        pinned: bool,
        focus_window: bool,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        let was_visible = self.visible && !self.hiding;
        let orient_changed = self.edge.is_horizontal() != edge.is_horizontal();
        let snap = !was_visible || orient_changed;
        self.edge = edge;
        self.dock_bounds = dock_bounds;
        self.anchor_rect = anchor_rect;
        self.pinned = pinned;
        self.active_root_path = Some(folder_path.clone());
        self.hiding = false;
        self.sub_hover_pending = None;
        self.active_search_col = None;

        let prev_span = self.columns.first().map(|c| c.current_span);
        let mut main_col = FlyoutColumn::new(folder_path, folder_name, entries);
        if was_visible && !orient_changed {
            if let Some(ps) = prev_span {
                main_col.current_span = ps;
            }
        }
        self.columns = vec![main_col];
        self.recompute_layout(ctx, config, snap);

        if snap {
            if !was_visible {
                self.alpha = if pinned { 0.35 } else { 0.05 };
            }
            if let Some(c) = self.columns.first_mut() {
                c.current_span = c.target_span;
            }
            self.current_main_pos = self.target_main_pos;
        }
        self.target_alpha = 1.0;
        self.visible = true;
        self.last_anim_tick = Instant::now();

        self.render_frame(ctx, icons, config);
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if focus_window { SW_SHOW } else { SW_SHOWNOACTIVATE },
            );
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if focus_window {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn update_dock_layout(
        &mut self,
        dock_bounds: RectI,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        if !self.visible {
            return;
        }
        self.dock_bounds = dock_bounds;
        self.recompute_layout(ctx, config, false);
        self.render_frame(ctx, icons, config);
    }

    pub fn begin_hide(&mut self) {
        if !self.visible && !self.hiding {
            return;
        }
        self.cancel_drag_reorder();
        self.hide_all_acrylic();
        self.pinned = false;
        self.active_root_path = None;
        self.sub_hover_pending = None;
        self.active_search_col = None;
        self.mouse_inside = false;
        self.mouse_pos = None;
        self.hiding = true;
        self.target_alpha = 0.0;
        self.last_anim_tick = Instant::now();
    }

    pub fn hide_immediately(&mut self) {
        self.cancel_drag_reorder();
        self.hide_all_acrylic();
        self.visible = false;
        self.hiding = false;
        self.pinned = false;
        self.active_root_path = None;
        self.sub_hover_pending = None;
        self.active_search_col = None;
        self.columns.clear();
        self.alpha = 0.0;
        self.target_alpha = 0.0;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn cancel_drag_reorder(&mut self) {
        self.item_press = None;
        if self.drag_reorder.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn begin_drag_from_press(&mut self, press: ItemPress, cur_pos: f32) {
        self.item_press = None;
        self.sub_hover_pending = None;
        let target_idx = self.compute_drop_slot(press.col_idx, cur_pos);
        self.drag_reorder = Some(DragReorder {
            col_idx: press.col_idx,
            src_idx: press.entry_idx,
            target_idx,
            cur_pos,
            grab_offset: press.grab_offset,
        });
        unsafe {
            SetCapture(self.hwnd);
        }
    }

    fn compute_drop_slot(&self, col_idx: usize, cur_pos: f32) -> usize {
        let Some(col) = self.columns.get(col_idx) else {
            return 0;
        };
        let is_horiz = self.edge.is_horizontal();
        for (i, r) in col.item_rects.iter().enumerate() {
            let mid = if is_horiz {
                r.x + r.w * 0.5
            } else {
                r.y + r.h * 0.5
            };
            if cur_pos < mid {
                return i;
            }
        }
        col.item_rects.len()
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
        let is_horiz = self.edge.is_horizontal();

        // Upgrade sustained long-press (>= 380ms) into drag-reorder mode automatically
        if let Some(press) = self.item_press.clone() {
            if press.can_reorder && press.since.elapsed().as_millis() >= 380 {
                let cpos = if is_horiz {
                    self.mouse_pos.map(|(x, _)| x).unwrap_or(press.start_x)
                } else {
                    self.mouse_pos.map(|(_, y)| y).unwrap_or(press.start_y)
                };
                self.begin_drag_from_press(press, cpos);
            }
        }

        // Auto-scroll when dragging near the start or end edge of the viewport
        if let Some(mut dr) = self.drag_reorder {
            if let Some(col) = self.columns.get_mut(dr.col_idx) {
                let edge_zone = 30.0 * self.scale;
                let lr = col.list_rect;
                if col.max_scroll > 0.0 {
                    let speed = 260.0 * self.scale * dt;
                    if is_horiz {
                        if dr.cur_pos < lr.x + edge_zone {
                            col.scroll_pos = (col.scroll_pos - speed).max(0.0);
                        } else if dr.cur_pos > lr.x + lr.w - edge_zone {
                            col.scroll_pos = (col.scroll_pos + speed).min(col.max_scroll);
                        }
                    } else if dr.cur_pos < lr.y + edge_zone {
                        col.scroll_pos = (col.scroll_pos - speed).max(0.0);
                    } else if dr.cur_pos > lr.y + lr.h - edge_zone {
                        col.scroll_pos = (col.scroll_pos + speed).min(col.max_scroll);
                    }
                }
            }
            dr.target_idx = self.compute_drop_slot(dr.col_idx, dr.cur_pos);
            self.drag_reorder = Some(dr);
        }

        let k_alpha = 1.0 - (-dt * if self.hiding { 22.0 } else { 18.0 }).exp();
        let k_geom = 1.0 - (-dt * 15.0).exp();

        self.alpha += (self.target_alpha - self.alpha) * k_alpha;
        if (self.alpha - self.target_alpha).abs() < 0.015 {
            self.alpha = self.target_alpha;
        }

        self.current_main_pos += (self.target_main_pos - self.current_main_pos) * k_geom;
        if (self.current_main_pos - self.target_main_pos).abs() < 0.5 {
            self.current_main_pos = self.target_main_pos;
        }

        for col in &mut self.columns {
            col.current_span += (col.target_span - col.current_span) * k_geom;
            if (col.current_span - col.target_span).abs() < 0.5 {
                col.current_span = col.target_span;
            }
        }

        if self.hiding && self.alpha <= 0.02 {
            self.hide_immediately();
            return false;
        }

        self.update_capsule_screen_rect();
        self.render_frame(ctx, icons, config);
        self.is_animating()
    }

    fn open_sub_column(
        &mut self,
        parent_idx: usize,
        entry_idx: usize,
        ctx: &RenderContext,
        config: &AppConfig,
    ) {
        if parent_idx >= 2 {
            return;
        }
        let Some(entry) = self
            .columns
            .get(parent_idx)
            .and_then(|c| c.entries.get(entry_idx))
            .cloned()
        else {
            return;
        };
        if !entry.is_dir {
            return;
        }
        if self.columns[parent_idx].open_sub_path.as_deref() == Some(entry.path.as_str()) {
            return;
        }
        self.columns.truncate(parent_idx + 1);
        self.columns[parent_idx].open_sub_path = Some(entry.path.clone());
        let sub_entries = list_folder_entries(&entry.path, config);
        let mut sub_col = FlyoutColumn::new(entry.path, entry.name, sub_entries);
        sub_col.current_span = self.columns[parent_idx].current_span;
        self.columns.push(sub_col);
        self.recompute_layout(ctx, config, false);
    }

    fn close_sub_columns_after(&mut self, col_idx: usize, ctx: &RenderContext, config: &AppConfig) {
        if self.columns.len() <= col_idx + 1 {
            return;
        }
        if let Some(c) = self.columns.get_mut(col_idx) {
            c.open_sub_path = None;
        }
        self.columns.truncate(col_idx + 1);
        self.recompute_layout(ctx, config, false);
    }

    pub fn refresh_column(&mut self, col_idx: usize, ctx: &RenderContext, config: &AppConfig) {
        if let Some(col) = self.columns.get_mut(col_idx) {
            col.entries = list_folder_entries(&col.folder_path, config);
        }
        self.recompute_layout(ctx, config, false);
    }

    pub fn refresh_all_columns(&mut self, ctx: &RenderContext, config: &AppConfig) {
        for col in &mut self.columns {
            col.entries = list_folder_entries(&col.folder_path, config);
        }
        self.recompute_layout(ctx, config, false);
    }

    fn item_icon_dip(config: &AppConfig) -> f32 {
        match config.item_size.as_str() {
            "compact" => 38.0,
            "large" => 50.0,
            _ => 44.0,
        }
    }

    fn item_tile_width_dip(config: &AppConfig) -> f32 {
        match config.item_size.as_str() {
            "compact" => 78.0,
            "large" => 96.0,
            _ => 88.0,
        }
    }

    fn recompute_layout(&mut self, ctx: &RenderContext, config: &AppConfig, snap: bool) {
        self.scale = get_dpi_scale(self.hwnd);
        let s = self.scale;
        let wa = get_primary_display_metrics().work_area;
        let shadow_pad = (14.0 * s).round();
        let show_title = config.show_flyout_title;
        let show_actions = config.show_flyout_actions;
        let icon_px = (Self::item_icon_dip(config) * s).round();
        let font_px = (12.0 * s).round();
        let limit = config.flyout_max_visible_items.max(0) as usize;
        let edge_gap = (config.flyout_offset_x as f32 * s).round() as i32;
        let main_offset = config.flyout_offset_y as f32 * s;

        if self.edge.is_horizontal() {
            // Horizontal edge-hugging strip layout for Top / Bottom dock
            let tile_w = (Self::item_tile_width_dip(config) * s).round();
            let two_line_h = ctx.measure_text_height("一行\n二行", tile_w - 8.0 * s, font_px, 2);
            let tile_pad_top = 8.0 * s;
            let tile_pad_bot = 6.0 * s;
            let tile_gap = 5.0 * s;
            let tile_h = (tile_pad_top + icon_px + tile_gap + two_line_h + tile_pad_bot).ceil();
            let list_pad_v = 8.0 * s;
            let list_pad_h = 10.0 * s;
            let item_gap = 4.0 * s;
            let row_h = (tile_h + list_pad_v * 2.0).max(104.0 * s).ceil();
            let row_gap = (8.0 * s).round();
            let count = self.columns.len().max(1);
            let total_rows_h = row_h + (count.saturating_sub(1) as f32) * (row_h + row_gap);
            let edge_pad = (2.0 * s).round();
            let canvas_w = wa.width;
            let canvas_h = (total_rows_h + shadow_pad + edge_pad).ceil() as i32;

            let canvas_y = match self.edge {
                DockEdge::Bottom => (self.dock_bounds.y - canvas_h - edge_gap).max(wa.y),
                DockEdge::Top => (self.dock_bounds.y + self.dock_bounds.height + edge_gap)
                    .min((wa.y + wa.height - canvas_h).max(wa.y)),
                _ => wa.y,
            };

            self.window_bounds = RectI {
                x: wa.x,
                y: canvas_y,
                width: canvas_w,
                height: canvas_h,
            };

            let available_w = (wa.width as f32 - 24.0 * s).max(160.0);
            let mut max_row_w = 160.0 * s;
            for col in self.columns.iter_mut() {
                let header_w = if !show_title && !show_actions && !col.search_visible {
                    0.0
                } else {
                    (116.0 * s).round()
                };
                let filtered = col.filtered_indices();
                let (total_list_w, vis_list_w) = if filtered.is_empty() {
                    let ew = 140.0 * s;
                    (ew, ew)
                } else {
                    let n = filtered.len();
                    let vis_n = if limit == 0 { n } else { n.min(limit) };
                    let total = list_pad_h * 2.0
                        + (n as f32) * tile_w
                        + (n.saturating_sub(1) as f32) * item_gap;
                    let vis = list_pad_h * 2.0
                        + (vis_n as f32) * tile_w
                        + (vis_n.saturating_sub(1) as f32) * item_gap;
                    (total, vis)
                };
                let natural = (header_w + vis_list_w + 2.0 * s).ceil();
                let w = natural.clamp(160.0 * s, available_w);
                col.cross_size = row_h;
                col.natural_span = natural;
                col.target_span = w;
                if snap {
                    col.current_span = w;
                }
                let actual_list_viewport = (w - header_w).max(60.0);
                col.max_scroll = (total_list_w - actual_list_viewport).max(0.0);
                col.scroll_pos = col.scroll_pos.clamp(0.0, col.max_scroll);

                if w > max_row_w {
                    max_row_w = w;
                }
            }

            let wa_w = wa.width as f32;
            let mut left = match config.flyout_position.as_str() {
                "top" => 14.0 * s + main_offset,
                "bottom" => wa_w - max_row_w - 14.0 * s + main_offset,
                "follow-dock" => {
                    let dock_rel_x = (self.dock_bounds.x - wa.x) as f32;
                    dock_rel_x + (self.dock_bounds.width as f32 - max_row_w) * 0.5 + main_offset
                }
                "follow" => {
                    let anchor_rel_x = (self.anchor_rect.x - wa.x) as f32;
                    anchor_rel_x + (self.anchor_rect.width as f32 - max_row_w) * 0.5 + main_offset
                }
                _ => (wa_w - max_row_w) * 0.5 + main_offset,
            };
            let min_x = 10.0 * s;
            let max_x = (wa_w - max_row_w - 10.0 * s).max(min_x);
            left = left.clamp(min_x, max_x);
            self.target_main_pos = left;
            if snap {
                self.current_main_pos = left;
            }
            self.update_capsule_screen_rect();
            return;
        }

        // Vertical column layout for Left / Right dock
        let col_w = (108.0 * s).round();
        let sub_w = (104.0 * s).round();
        let col_gap = (8.0 * s).round();

        let count = self.columns.len().max(1);
        let total_cols_w = col_w + (count.saturating_sub(1) as f32) * (sub_w + col_gap);
        let canvas_w = (total_cols_w + shadow_pad * 2.0).ceil() as i32;
        let canvas_h = wa.height;

        let canvas_x = match self.edge {
            DockEdge::Right => (self.dock_bounds.x - canvas_w - edge_gap + shadow_pad as i32).max(wa.x),
            DockEdge::Left => (self.dock_bounds.x + self.dock_bounds.width + edge_gap - shadow_pad as i32)
                .min(wa.x + wa.width - canvas_w),
            _ => {
                let cx = self.dock_bounds.x + (self.dock_bounds.width - canvas_w) / 2 + edge_gap;
                cx.clamp(wa.x, (wa.x + wa.width - canvas_w).max(wa.x))
            }
        };

        self.window_bounds = RectI {
            x: canvas_x,
            y: wa.y,
            width: canvas_w,
            height: canvas_h,
        };

        let available_h = (wa.height as f32 - 24.0 * s).max(120.0);

        let mut max_col_h = 110.0 * s;
        for (ci, col) in self.columns.iter_mut().enumerate() {
            let cw = if ci == 0 { col_w } else { sub_w };
            let header_h = if !show_title && !show_actions {
                0.0
            } else {
                let mut h = 14.0 * s;
                if show_title {
                    h += 18.0 * s;
                }
                if show_actions {
                    h += 26.0 * s;
                }
                if show_title && show_actions {
                    h += 4.0 * s;
                }
                h
            };
            let search_h = if col.search_visible { 34.0 * s } else { 0.0 };
            let filtered = col.filtered_indices();
            let list_pad_v = 10.0 * s;
            let row_gap = 4.0 * s;
            let tile_pad_top = 8.0 * s;
            let tile_pad_bot = 6.0 * s;
            let tile_gap = 5.0 * s;

            let mut y_cursor = list_pad_v;
            let mut capped_y = list_pad_v;
            let mut heights = Vec::with_capacity(filtered.len());
            if filtered.is_empty() {
                y_cursor += 64.0 * s;
                capped_y = y_cursor;
            } else {
                for (fi, &ei) in filtered.iter().enumerate() {
                    let th = ctx.measure_text_height(
                        &col.entries[ei].name,
                        cw - 16.0 * s,
                        font_px,
                        2,
                    );
                    let item_h = (tile_pad_top + icon_px + tile_gap + th + tile_pad_bot).ceil();
                    heights.push(item_h);
                    y_cursor += item_h;
                    if fi + 1 < filtered.len() {
                        y_cursor += row_gap;
                    }
                    if limit == 0 || fi < limit {
                        capped_y = y_cursor;
                    }
                }
            }
            let total_list_h = y_cursor + list_pad_v;
            let vis_list_h = capped_y + list_pad_v;
            let natural = (header_h + search_h + vis_list_h + 2.0 * s).ceil();
            let h = natural.clamp(106.0 * s, available_h);
            col.cross_size = cw;
            col.natural_span = natural;
            col.target_span = h;
            if snap {
                col.current_span = h;
            }
            let actual_list_viewport = (h - header_h - search_h).max(40.0);
            col.max_scroll = (total_list_h - actual_list_viewport).max(0.0);
            col.scroll_pos = col.scroll_pos.clamp(0.0, col.max_scroll);

            if h > max_col_h {
                max_col_h = h;
            }
        }

        // Vertical position of capsule inside full-height canvas
        let wa_h = wa.height as f32;
        let mut top = match config.flyout_position.as_str() {
            "top" => 14.0 * s + main_offset,
            "bottom" => wa_h - max_col_h - 14.0 * s + main_offset,
            "follow-dock" => {
                let dock_rel_y = (self.dock_bounds.y - wa.y) as f32;
                dock_rel_y + (self.dock_bounds.height as f32 - max_col_h) * 0.5 + main_offset
            }
            "follow" => {
                let anchor_rel_y = (self.anchor_rect.y - wa.y) as f32;
                anchor_rel_y + (self.anchor_rect.height as f32 - max_col_h) * 0.5 + main_offset
            }
            _ => (wa_h - max_col_h) * 0.5 + main_offset,
        };
        let min_y = 10.0 * s;
        let max_y = (wa_h - max_col_h - 10.0 * s).max(min_y);
        top = top.clamp(min_y, max_y);
        self.target_main_pos = top;
        if snap {
            self.current_main_pos = top;
        }
        self.update_capsule_screen_rect();
    }

    fn update_capsule_screen_rect(&mut self) {
        let s = self.scale;
        let shadow_pad = (14.0 * s).round();
        if self.edge.is_horizontal() {
            let edge_pad = (2.0 * s).round();
            let top_pad = if self.edge == DockEdge::Top { edge_pad } else { shadow_pad };
            let max_w = self
                .columns
                .iter()
                .map(|c| c.current_span)
                .fold(160.0 * s, f32::max);
            self.capsule_screen_rect = RectI {
                x: self.window_bounds.x + self.current_main_pos.round() as i32,
                y: self.window_bounds.y + top_pad as i32,
                width: max_w.round() as i32,
                height: (self.window_bounds.height - (shadow_pad + edge_pad) as i32).max(80),
            };
        } else {
            let max_h = self
                .columns
                .iter()
                .map(|c| c.current_span)
                .fold(106.0 * s, f32::max);
            self.capsule_screen_rect = RectI {
                x: self.window_bounds.x + shadow_pad as i32,
                y: self.window_bounds.y + self.current_main_pos.round() as i32,
                width: (self.window_bounds.width - (shadow_pad as i32) * 2).max(80),
                height: max_h.round() as i32,
            };
        }
    }

    fn hide_all_acrylic(&mut self) {
        for slot in &mut self.acrylic_slots {
            slot.hide();
        }
    }

    fn sync_acrylic_backdrops(&mut self, enable: bool) {
        if !enable || self.hiding || !self.visible || self.columns.is_empty() {
            self.hide_all_acrylic();
            return;
        }
        while self.acrylic_slots.len() < self.columns.len() {
            if let Some(slot) = AcrylicSlot::create() {
                self.acrylic_slots.push(slot);
            } else {
                break;
            }
        }
        let wb = self.window_bounds;
        for (i, slot) in self.acrylic_slots.iter_mut().enumerate() {
            if let Some(col) = self.columns.get(i) {
                let r = col.col_rect;
                slot.show_below(
                    self.hwnd,
                    wb.x + r.x.round() as i32,
                    wb.y + r.y.round() as i32,
                    r.w.round() as i32,
                    r.h.round() as i32,
                );
            } else {
                slot.hide();
            }
        }
    }

    pub fn render_frame(
        &mut self,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        if self.columns.is_empty() {
            return;
        }
        let wb = self.window_bounds;
        if !self.surface.begin(wb.width, wb.height) {
            return;
        }

        if self.edge.is_horizontal() {
            self.render_frame_horizontal(ctx, icons, config);
        } else {
            self.render_frame_vertical(ctx, icons, config);
        }

        let master_alpha = (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.surface.end_and_present(self.hwnd, wb.x, wb.y, master_alpha);
        self.sync_acrylic_backdrops(config.native_acrylic);
    }

    fn render_frame_horizontal(
        &mut self,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        let s = self.scale;
        let wb = self.window_bounds;
        let row_gap = (8.0 * s).round();
        let edge_pad = (2.0 * s).round();
        let show_title = config.show_flyout_title;
        let show_actions = config.show_flyout_actions;
        let icon_px = (Self::item_icon_dip(config) * s).round();
        let tile_w = (Self::item_tile_width_dip(config) * s).round();
        let font_px = (12.0 * s).round();
        let accent = Color::from_hex(&config.accent_color, 1.0);
        let accent_soft = Color::from_hex(&config.accent_color, 0.17);
        let accent_border = Color::from_hex(&config.accent_color, 0.42);
        let max_w = self
            .columns
            .iter()
            .map(|c| c.current_span)
            .fold(160.0 * s, f32::max);
        let col_count = self.columns.len();

        for ci in 0..col_count {
            let ch = self.columns[ci].cross_size.max(104.0 * s);
            let cw = self.columns[ci].current_span;
            let cx = self.current_main_pos + (max_w - cw) * 0.5;
            let cy = if self.edge == DockEdge::Bottom {
                let mut y = wb.height as f32 - edge_pad - ch;
                for prev in 1..=ci {
                    let prev_h = self.columns[prev - 1].cross_size.max(104.0 * s);
                    y -= row_gap + prev_h;
                }
                y
            } else {
                let mut y = edge_pad;
                for prev in 0..ci {
                    let prev_h = self.columns[prev].cross_size.max(104.0 * s);
                    y += prev_h + row_gap;
                }
                y
            };

            let col_rect = RectF { x: cx, y: cy, w: cw, h: ch };
            self.columns[ci].col_rect = col_rect;

            // Glass capsule background (clip shadow on the taskbar-facing side so it never bleeds onto the taskbar)
            let capsule_radius = if config.native_acrylic { 8.0 * s } else { 20.0 * s };
            let col_drop_active = self.drop_hover_col == Some(ci) && self.drop_hover_item.is_none();
            if self.edge == DockEdge::Bottom {
                self.surface.push_clip(0.0, 0.0, wb.width as f32, cy + ch + 1.0 * s);
            } else {
                self.surface.push_clip(0.0, (cy - 1.0 * s).max(0.0), wb.width as f32, wb.height as f32);
            }
            self.surface.fill_glass_capsule(
                cx,
                cy,
                cw,
                ch,
                capsule_radius,
                config.opacity,
                col_drop_active,
                &config.accent_color,
                config.native_acrylic,
            );
            self.surface.pop_clip();

            // Left sidebar header (title + action buttons + optional inline search box)
            let search_vis = self.columns[ci].search_visible;
            let has_header = show_title || show_actions || search_vis;
            let mut inner_x = cx;
            if has_header {
                let header_w = (116.0 * s).round();
                self.columns[ci].header_rect = RectF {
                    x: cx,
                    y: cy,
                    w: header_w,
                    h: ch,
                };

                // Compute total content height to vertically center inside left header
                let mut stack_h = 0.0;
                if show_title {
                    stack_h += 18.0 * s;
                }
                if show_actions {
                    if stack_h > 0.0 {
                        stack_h += 4.0 * s;
                    }
                    stack_h += 24.0 * s;
                }
                if search_vis {
                    if stack_h > 0.0 {
                        stack_h += 6.0 * s;
                    }
                    stack_h += 26.0 * s;
                }
                let mut hy = cy + ((ch - stack_h) * 0.5).max(6.0 * s);

                if show_title {
                    self.surface.draw_text(
                        ctx,
                        &self.columns[ci].folder_name,
                        cx + 6.0 * s,
                        hy,
                        header_w - 12.0 * s,
                        18.0 * s,
                        12.0 * s,
                        Color::rgba(244, 244, 246, 0.96),
                        true,
                        true,
                        true,
                        false,
                    );
                    hy += 22.0 * s;
                }

                if show_actions {
                    let btn_sz = 24.0 * s;
                    let btn_gap = 2.0 * s;
                    let n_btns = if ci == 0 { 4 } else { 2 };
                    let row_w = (n_btns as f32) * btn_sz + ((n_btns - 1) as f32) * btn_gap;
                    let mut bx = cx + (header_w - row_w) * 0.5;

                    if ci == 0 {
                        let r = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                        self.columns[ci].btn_pin_rect = r;
                        if self.pinned {
                            self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, accent_soft);
                            self.surface.stroke_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, accent_border, 1.0);
                        } else if self.hover_hit == FlyoutHit::BtnPin {
                            self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                        }
                        self.surface.draw_fluent_icon(
                            ctx,
                            "\u{E718}",
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            12.5 * s,
                            if self.pinned { accent } else { Color::rgba(161, 167, 181, 1.0) },
                        );
                        bx += btn_sz + btn_gap;
                    } else {
                        self.columns[ci].btn_pin_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    }

                    // Search button
                    let r_search = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                    self.columns[ci].btn_search_rect = r_search;
                    if self.columns[ci].search_visible {
                        self.surface.fill_rounded_rect(r_search.x, r_search.y, r_search.w, r_search.h, 6.0 * s, accent_soft);
                    } else if self.hover_hit == FlyoutHit::BtnSearch(ci) {
                        self.surface.fill_rounded_rect(r_search.x, r_search.y, r_search.w, r_search.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                    }
                    self.surface.draw_fluent_icon(
                        ctx,
                        "\u{E721}",
                        r_search.x,
                        r_search.y,
                        r_search.w,
                        r_search.h,
                        12.5 * s,
                        if self.columns[ci].search_visible { accent } else { Color::rgba(161, 167, 181, 1.0) },
                    );
                    bx += btn_sz + btn_gap;

                    // Explorer button
                    let r_exp = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                    self.columns[ci].btn_explorer_rect = r_exp;
                    if self.hover_hit == FlyoutHit::BtnExplorer(ci) {
                        self.surface.fill_rounded_rect(r_exp.x, r_exp.y, r_exp.w, r_exp.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                    }
                    self.surface.draw_fluent_icon(
                        ctx,
                        "\u{E8B7}",
                        r_exp.x,
                        r_exp.y,
                        r_exp.w,
                        r_exp.h,
                        12.5 * s,
                        Color::rgba(161, 167, 181, 1.0),
                    );
                    bx += btn_sz + btn_gap;

                    if ci == 0 {
                        let r_close = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                        self.columns[ci].btn_close_rect = r_close;
                        if self.hover_hit == FlyoutHit::BtnClose {
                            self.surface.fill_rounded_rect(r_close.x, r_close.y, r_close.w, r_close.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                        }
                        self.surface.draw_fluent_icon(
                            ctx,
                            "\u{E711}",
                            r_close.x,
                            r_close.y,
                            r_close.w,
                            r_close.h,
                            12.0 * s,
                            Color::rgba(161, 167, 181, 1.0),
                        );
                    } else {
                        self.columns[ci].btn_close_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    }
                    hy += 30.0 * s;
                } else {
                    self.columns[ci].btn_pin_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    self.columns[ci].btn_search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    self.columns[ci].btn_explorer_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    self.columns[ci].btn_close_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                }

                if search_vis {
                    let sr = RectF {
                        x: cx + 6.0 * s,
                        y: hy,
                        w: header_w - 12.0 * s,
                        h: 26.0 * s,
                    };
                    self.columns[ci].search_rect = sr;
                    self.surface.fill_rounded_rect(sr.x, sr.y, sr.w, sr.h, 7.0 * s, Color::rgba(0, 0, 0, 0.34));
                    self.surface.stroke_rounded_rect(
                        sr.x,
                        sr.y,
                        sr.w,
                        sr.h,
                        7.0 * s,
                        if self.active_search_col == Some(ci) {
                            accent_border
                        } else {
                            Color::rgba(255, 255, 255, 0.12)
                        },
                        1.0,
                    );
                    let q_text = if self.columns[ci].search_query.is_empty() {
                        "搜索..."
                    } else {
                        self.columns[ci].search_query.as_str()
                    };
                    let q_col = if self.columns[ci].search_query.is_empty() {
                        Color::rgba(113, 119, 135, 1.0)
                    } else {
                        Color::rgba(244, 244, 246, 1.0)
                    };
                    self.surface.draw_text(
                        ctx,
                        q_text,
                        sr.x + 7.0 * s,
                        sr.y,
                        sr.w - 14.0 * s,
                        sr.h,
                        11.5 * s,
                        q_col,
                        false,
                        false,
                        true,
                        false,
                    );
                } else {
                    self.columns[ci].search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                }

                inner_x = cx + header_w;
                self.surface.draw_line(
                    inner_x,
                    cy + 8.0 * s,
                    inner_x,
                    cy + ch - 8.0 * s,
                    Color::rgba(255, 255, 255, 0.07),
                    1.0,
                );
            } else {
                self.columns[ci].header_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_pin_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_explorer_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_close_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            }

            // Horizontal list viewport
            let list_rect = RectF {
                x: inner_x,
                y: cy,
                w: (cx + cw - inner_x).max(10.0),
                h: ch,
            };
            self.columns[ci].list_rect = list_rect;
            self.columns[ci].item_rects.clear();

            self.surface.push_clip(list_rect.x, list_rect.y, list_rect.w, list_rect.h);
            let filtered = self.columns[ci].filtered_indices();
            if filtered.is_empty() {
                let msg = if self.columns[ci].search_query.is_empty() {
                    "空目录\n可拖入文件"
                } else {
                    "无匹配项"
                };
                self.surface.draw_text(
                    ctx,
                    msg,
                    list_rect.x + 8.0 * s,
                    list_rect.y,
                    list_rect.w - 16.0 * s,
                    list_rect.h,
                    11.0 * s,
                    Color::rgba(113, 119, 135, 1.0),
                    false,
                    true,
                    true,
                    true,
                );
            } else {
                let list_pad_v = 8.0 * s;
                let list_pad_h = 10.0 * s;
                let item_gap = 4.0 * s;
                let tile_pad_top = 8.0 * s;
                let tile_gap = 5.0 * s;
                let tile_h = (list_rect.h - list_pad_v * 2.0).max(64.0 * s);
                let mut ix_cursor = list_rect.x + list_pad_h - self.columns[ci].scroll_pos;
                let wave_mouse_x = self.mouse_pos.and_then(|(mx, my)| {
                    if list_rect.contains(mx, my) {
                        Some(mx)
                    } else {
                        None
                    }
                });
                let wave_radius = 135.0 * s;
                let dir_sign = if self.edge == DockEdge::Bottom { -1.0 } else { 1.0 };

                for (fi, &ei) in filtered.iter().enumerate() {
                    let entry = self.columns[ci].entries[ei].clone();
                    let th = ctx.measure_text_height(&entry.name, tile_w - 8.0 * s, font_px, 2);
                    let tile_rect = RectF {
                        x: ix_cursor,
                        y: list_rect.y + list_pad_v,
                        w: tile_w,
                        h: tile_h,
                    };
                    self.columns[ci].item_rects.push(tile_rect);

                    if tile_rect.x + tile_rect.w >= list_rect.x && tile_rect.x <= list_rect.x + list_rect.w {
                        let is_hover = self.hover_hit == FlyoutHit::Item(ci, fi);
                        let is_drop_item = self.drop_hover_item == Some((ci, ei));
                        let is_sub_open = self.columns[ci].open_sub_path.as_deref() == Some(entry.path.as_str());
                        let is_drag_src = self
                            .drag_reorder
                            .map(|dr| dr.col_idx == ci && dr.src_idx == ei)
                            .unwrap_or(false);

                        if is_drop_item {
                            self.surface.fill_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::from_hex(&config.accent_color, 0.28),
                            );
                            self.surface.stroke_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                accent,
                                1.6 * s,
                            );
                        } else if is_drag_src {
                            self.surface.fill_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::rgba(255, 255, 255, 0.04),
                            );
                            self.surface.stroke_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::from_hex(&config.accent_color, 0.35),
                                1.0,
                            );
                        } else if is_sub_open {
                            self.surface.fill_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, accent_soft);
                            self.surface.stroke_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, accent_border, 1.0);
                        } else if is_hover && self.drag_reorder.is_none() {
                            self.surface.fill_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, Color::rgba(255, 255, 255, 0.085));
                            self.surface.stroke_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, Color::rgba(255, 255, 255, 0.09), 1.0);
                        }

                        // macOS Dock magnification wave along horizontal axis
                        let (scale_mul, pop_y) = if self.drag_reorder.is_some() {
                            (1.0, 0.0)
                        } else if let Some(mx) = wave_mouse_x {
                            let center_x = tile_rect.x + tile_rect.w * 0.5;
                            let dist = (mx - center_x).abs();
                            if dist < wave_radius {
                                let t = 0.5 * (1.0 + (std::f32::consts::PI * dist / wave_radius).cos());
                                (1.0 + 0.34 * t, dir_sign * 4.0 * s * t)
                            } else {
                                (1.0, 0.0)
                            }
                        } else {
                            (1.0, 0.0)
                        };

                        let item_opacity = if is_drag_src { 0.25 } else { 1.0 };
                        let dw = icon_px * scale_mul;
                        let dh = icon_px * scale_mul;
                        let ix = tile_rect.x + (tile_rect.w - dw) * 0.5;
                        let icon_base_y = tile_rect.y + tile_pad_top;
                        let icon_y = icon_base_y + (icon_px - dh) * 0.5 + pop_y;

                        let img = icons.get_or_request_shell_icon(&entry.path, entry.mtime_ms, entry.is_dir);
                        self.surface.draw_bgra(&img, ix, icon_y, dw, dh, item_opacity);

                        self.surface.draw_text(
                            ctx,
                            &entry.name,
                            tile_rect.x + 2.0 * s,
                            icon_base_y + icon_px + tile_gap,
                            tile_rect.w - 4.0 * s,
                            th + 2.0 * s,
                            font_px,
                            Color::rgba(244, 244, 246, 0.95 * item_opacity),
                            false,
                            true,
                            false,
                            true,
                        );
                    }

                    ix_cursor += tile_w + item_gap;
                }

                // Draw vertical insertion indicator line & floating dragged tile preview
                if let Some(dr) = self.drag_reorder {
                    if dr.col_idx == ci && !self.columns[ci].item_rects.is_empty() {
                        let rects = &self.columns[ci].item_rects;
                        let line_x = if dr.target_idx == 0 {
                            rects[0].x - item_gap * 0.5
                        } else if dr.target_idx >= rects.len() {
                            let last = rects[rects.len() - 1];
                            last.x + last.w + item_gap * 0.5
                        } else {
                            rects[dr.target_idx].x - item_gap * 0.5
                        };
                        let ly1 = cy + 10.0 * s;
                        let ly2 = cy + ch - 10.0 * s;
                        self.surface.draw_line(line_x, ly1, line_x, ly2, accent, 2.5 * s);
                        let dot_r = 3.5 * s;
                        self.surface.fill_rounded_rect(line_x - dot_r, ly1 - dot_r, dot_r * 2.0, dot_r * 2.0, dot_r, accent);
                        self.surface.fill_rounded_rect(line_x - dot_r, ly2 - dot_r, dot_r * 2.0, dot_r * 2.0, dot_r, accent);

                        if let Some(entry) = self.columns[ci].entries.get(dr.src_idx).cloned() {
                            let th = ctx.measure_text_height(&entry.name, tile_w - 8.0 * s, font_px, 2);
                            let card_w = tile_w;
                            let card_h = tile_h;
                            let card_y = list_rect.y + list_pad_v;
                            let card_x = (dr.cur_pos - dr.grab_offset)
                                .clamp(
                                    list_rect.x + 2.0 * s,
                                    (list_rect.x + list_rect.w - card_w - 2.0 * s).max(list_rect.x + 2.0 * s),
                                );

                            self.surface.fill_rounded_rect(
                                card_x - 2.0 * s,
                                card_y + 3.0 * s,
                                card_w + 4.0 * s,
                                card_h + 2.0 * s,
                                14.0 * s,
                                Color::rgba(0, 0, 0, 0.36),
                            );
                            self.surface.fill_rounded_rect(
                                card_x,
                                card_y,
                                card_w,
                                card_h,
                                12.0 * s,
                                Color::rgba(32, 36, 46, 0.94),
                            );
                            self.surface.stroke_rounded_rect(
                                card_x,
                                card_y,
                                card_w,
                                card_h,
                                12.0 * s,
                                accent,
                                1.4 * s,
                            );
                            let dw = icon_px * 1.06;
                            let dh = icon_px * 1.06;
                            let ix = card_x + (card_w - dw) * 0.5;
                            let icon_base_y = card_y + tile_pad_top;
                            let icon_y = icon_base_y + (icon_px - dh) * 0.5;
                            let img = icons.get_or_request_shell_icon(&entry.path, entry.mtime_ms, entry.is_dir);
                            self.surface.draw_bgra(&img, ix, icon_y, dw, dh, 1.0);
                            self.surface.draw_text(
                                ctx,
                                &entry.name,
                                card_x + 2.0 * s,
                                icon_base_y + icon_px + tile_gap,
                                card_w - 4.0 * s,
                                th + 2.0 * s,
                                font_px,
                                Color::rgba(255, 255, 255, 1.0),
                                false,
                                true,
                                false,
                                true,
                            );
                        }
                    }
                }
            }
            self.surface.pop_clip();
        }
    }

    fn render_frame_vertical(
        &mut self,
        ctx: &RenderContext,
        icons: &mut IconService,
        config: &AppConfig,
    ) {
        let s = self.scale;
        let wb = self.window_bounds;
        let col_w = (108.0 * s).round();
        let sub_w = (104.0 * s).round();
        let col_gap = (8.0 * s).round();
        let shadow_pad = (14.0 * s).round();
        let show_title = config.show_flyout_title;
        let show_actions = config.show_flyout_actions;
        let icon_px = (Self::item_icon_dip(config) * s).round();
        let font_px = (12.0 * s).round();
        let accent = Color::from_hex(&config.accent_color, 1.0);
        let accent_soft = Color::from_hex(&config.accent_color, 0.17);
        let accent_border = Color::from_hex(&config.accent_color, 0.42);
        let max_h = self
            .columns
            .iter()
            .map(|c| c.current_span)
            .fold(106.0 * s, f32::max);
        let col_count = self.columns.len();

        for ci in 0..col_count {
            let cw = if ci == 0 { col_w } else { sub_w };
            let cx = if self.edge == DockEdge::Right {
                let mut x = wb.width as f32 - shadow_pad - col_w;
                for prev in 1..=ci {
                    x -= col_gap + if prev == 0 { col_w } else { sub_w };
                }
                x
            } else {
                let mut x = shadow_pad;
                for prev in 0..ci {
                    x += (if prev == 0 { col_w } else { sub_w }) + col_gap;
                }
                x
            };

            let ch = self.columns[ci].current_span;
            let cy = self.current_main_pos + (max_h - ch) * 0.5;
            let col_rect = RectF { x: cx, y: cy, w: cw, h: ch };
            self.columns[ci].col_rect = col_rect;

            // Glass capsule background
            let capsule_radius = if config.native_acrylic { 8.0 * s } else { 20.0 * s };
            let col_drop_active = self.drop_hover_col == Some(ci) && self.drop_hover_item.is_none();
            self.surface.fill_glass_capsule(
                cx,
                cy,
                cw,
                ch,
                capsule_radius,
                config.opacity,
                col_drop_active,
                &config.accent_color,
                config.native_acrylic,
            );

            // Header
            let mut inner_y = cy;
            if show_title || show_actions {
                let mut header_h = 14.0 * s;
                if show_title {
                    header_h += 18.0 * s;
                }
                if show_actions {
                    header_h += 26.0 * s;
                }
                if show_title && show_actions {
                    header_h += 4.0 * s;
                }
                self.columns[ci].header_rect = RectF {
                    x: cx,
                    y: cy,
                    w: cw,
                    h: header_h,
                };
                let mut hy = cy + 8.0 * s;
                if show_title {
                    self.surface.draw_text(
                        ctx,
                        &self.columns[ci].folder_name,
                        cx + 6.0 * s,
                        hy,
                        cw - 12.0 * s,
                        18.0 * s,
                        12.0 * s,
                        Color::rgba(244, 244, 246, 0.96),
                        true,
                        true,
                        true,
                        false,
                    );
                    hy += 20.0 * s;
                }
                if show_actions {
                    let btn_sz = 24.0 * s;
                    let btn_gap = 2.0 * s;
                    let n_btns = if ci == 0 { 4 } else { 2 };
                    let row_w = (n_btns as f32) * btn_sz + ((n_btns - 1) as f32) * btn_gap;
                    let mut bx = cx + (cw - row_w) * 0.5;

                    if ci == 0 {
                        let r = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                        self.columns[ci].btn_pin_rect = r;
                        if self.pinned {
                            self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, accent_soft);
                            self.surface.stroke_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, accent_border, 1.0);
                        } else if self.hover_hit == FlyoutHit::BtnPin {
                            self.surface.fill_rounded_rect(r.x, r.y, r.w, r.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                        }
                        self.surface.draw_fluent_icon(
                            ctx,
                            "\u{E718}",
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            12.5 * s,
                            if self.pinned { accent } else { Color::rgba(161, 167, 181, 1.0) },
                        );
                        bx += btn_sz + btn_gap;
                    } else {
                        self.columns[ci].btn_pin_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    }

                    // Search button
                    let r_search = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                    self.columns[ci].btn_search_rect = r_search;
                    if self.columns[ci].search_visible {
                        self.surface.fill_rounded_rect(r_search.x, r_search.y, r_search.w, r_search.h, 6.0 * s, accent_soft);
                    } else if self.hover_hit == FlyoutHit::BtnSearch(ci) {
                        self.surface.fill_rounded_rect(r_search.x, r_search.y, r_search.w, r_search.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                    }
                    self.surface.draw_fluent_icon(
                        ctx,
                        "\u{E721}",
                        r_search.x,
                        r_search.y,
                        r_search.w,
                        r_search.h,
                        12.5 * s,
                        if self.columns[ci].search_visible { accent } else { Color::rgba(161, 167, 181, 1.0) },
                    );
                    bx += btn_sz + btn_gap;

                    // Explorer button
                    let r_exp = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                    self.columns[ci].btn_explorer_rect = r_exp;
                    if self.hover_hit == FlyoutHit::BtnExplorer(ci) {
                        self.surface.fill_rounded_rect(r_exp.x, r_exp.y, r_exp.w, r_exp.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                    }
                    self.surface.draw_fluent_icon(
                        ctx,
                        "\u{E8B7}",
                        r_exp.x,
                        r_exp.y,
                        r_exp.w,
                        r_exp.h,
                        12.5 * s,
                        Color::rgba(161, 167, 181, 1.0),
                    );
                    bx += btn_sz + btn_gap;

                    if ci == 0 {
                        let r_close = RectF { x: bx, y: hy, w: btn_sz, h: btn_sz };
                        self.columns[ci].btn_close_rect = r_close;
                        if self.hover_hit == FlyoutHit::BtnClose {
                            self.surface.fill_rounded_rect(r_close.x, r_close.y, r_close.w, r_close.h, 6.0 * s, Color::rgba(255, 255, 255, 0.09));
                        }
                        self.surface.draw_fluent_icon(
                            ctx,
                            "\u{E711}",
                            r_close.x,
                            r_close.y,
                            r_close.w,
                            r_close.h,
                            12.0 * s,
                            Color::rgba(161, 167, 181, 1.0),
                        );
                    } else {
                        self.columns[ci].btn_close_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                    }
                }
                inner_y = cy + header_h;
                self.surface.draw_line(
                    cx + 4.0 * s,
                    inner_y,
                    cx + cw - 4.0 * s,
                    inner_y,
                    Color::rgba(255, 255, 255, 0.07),
                    1.0,
                );
            } else {
                self.columns[ci].header_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_pin_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_explorer_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
                self.columns[ci].btn_close_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            }

            // Optional inline search box
            if self.columns[ci].search_visible {
                let sr = RectF {
                    x: cx + 6.0 * s,
                    y: inner_y + 6.0 * s,
                    w: cw - 12.0 * s,
                    h: 26.0 * s,
                };
                self.columns[ci].search_rect = sr;
                self.surface.fill_rounded_rect(sr.x, sr.y, sr.w, sr.h, 7.0 * s, Color::rgba(0, 0, 0, 0.34));
                self.surface.stroke_rounded_rect(
                    sr.x,
                    sr.y,
                    sr.w,
                    sr.h,
                    7.0 * s,
                    if self.active_search_col == Some(ci) {
                        accent_border
                    } else {
                        Color::rgba(255, 255, 255, 0.12)
                    },
                    1.0,
                );
                let q_text = if self.columns[ci].search_query.is_empty() {
                    "搜索..."
                } else {
                    self.columns[ci].search_query.as_str()
                };
                let q_col = if self.columns[ci].search_query.is_empty() {
                    Color::rgba(113, 119, 135, 1.0)
                } else {
                    Color::rgba(244, 244, 246, 1.0)
                };
                self.surface.draw_text(
                    ctx,
                    q_text,
                    sr.x + 7.0 * s,
                    sr.y,
                    sr.w - 14.0 * s,
                    sr.h,
                    11.5 * s,
                    q_col,
                    false,
                    false,
                    true,
                    false,
                );
                inner_y += 34.0 * s;
            } else {
                self.columns[ci].search_rect = RectF { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            }

            // List viewport
            let list_rect = RectF {
                x: cx,
                y: inner_y,
                w: cw,
                h: (cy + ch - inner_y).max(10.0),
            };
            self.columns[ci].list_rect = list_rect;
            self.columns[ci].item_rects.clear();

            self.surface.push_clip(list_rect.x, list_rect.y, list_rect.w, list_rect.h);
            let filtered = self.columns[ci].filtered_indices();
            if filtered.is_empty() {
                let msg = if self.columns[ci].search_query.is_empty() {
                    "空目录\n可拖入文件"
                } else {
                    "无匹配项"
                };
                self.surface.draw_text(
                    ctx,
                    msg,
                    list_rect.x + 6.0 * s,
                    list_rect.y + 18.0 * s,
                    list_rect.w - 12.0 * s,
                    48.0 * s,
                    11.0 * s,
                    Color::rgba(113, 119, 135, 1.0),
                    false,
                    true,
                    true,
                    true,
                );
            } else {
                let list_pad_v = 10.0 * s;
                let row_gap = 4.0 * s;
                let tile_pad_top = 8.0 * s;
                let tile_pad_bot = 6.0 * s;
                let tile_gap = 5.0 * s;
                let mut iy = list_rect.y + list_pad_v - self.columns[ci].scroll_pos;
                let wave_mouse_y = self.mouse_pos.and_then(|(mx, my)| {
                    if list_rect.contains(mx, my) {
                        Some(my)
                    } else {
                        None
                    }
                });
                let wave_radius = 135.0 * s;
                let dir_sign = if self.edge == DockEdge::Right { -1.0 } else { 1.0 };

                for (fi, &ei) in filtered.iter().enumerate() {
                    let entry = self.columns[ci].entries[ei].clone();
                    let th = ctx.measure_text_height(&entry.name, cw - 16.0 * s, font_px, 2);
                    let item_h = (tile_pad_top + icon_px + tile_gap + th + tile_pad_bot).ceil();
                    let tile_rect = RectF {
                        x: cx + 6.0 * s,
                        y: iy,
                        w: cw - 12.0 * s,
                        h: item_h,
                    };
                    self.columns[ci].item_rects.push(tile_rect);

                    if tile_rect.y + tile_rect.h >= list_rect.y && tile_rect.y <= list_rect.y + list_rect.h {
                        let is_hover = self.hover_hit == FlyoutHit::Item(ci, fi);
                        let is_drop_item = self.drop_hover_item == Some((ci, ei));
                        let is_sub_open = self.columns[ci].open_sub_path.as_deref() == Some(entry.path.as_str());
                        let is_drag_src = self
                            .drag_reorder
                            .map(|dr| dr.col_idx == ci && dr.src_idx == ei)
                            .unwrap_or(false);

                        if is_drop_item {
                            self.surface.fill_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::from_hex(&config.accent_color, 0.28),
                            );
                            self.surface.stroke_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                accent,
                                1.6 * s,
                            );
                        } else if is_drag_src {
                            self.surface.fill_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::rgba(255, 255, 255, 0.04),
                            );
                            self.surface.stroke_rounded_rect(
                                tile_rect.x,
                                tile_rect.y,
                                tile_rect.w,
                                tile_rect.h,
                                12.0 * s,
                                Color::from_hex(&config.accent_color, 0.35),
                                1.0,
                            );
                        } else if is_sub_open {
                            self.surface.fill_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, accent_soft);
                            self.surface.stroke_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, accent_border, 1.0);
                        } else if is_hover && self.drag_reorder.is_none() {
                            self.surface.fill_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, Color::rgba(255, 255, 255, 0.085));
                            self.surface.stroke_rounded_rect(tile_rect.x, tile_rect.y, tile_rect.w, tile_rect.h, 12.0 * s, Color::rgba(255, 255, 255, 0.09), 1.0);
                        }

                        // macOS Dock magnification wave (disabled during drag reorder for clean alignment)
                        let (scale_mul, pop_x) = if self.drag_reorder.is_some() {
                            (1.0, 0.0)
                        } else if let Some(my) = wave_mouse_y {
                            let center_y = tile_rect.y + tile_rect.h * 0.5;
                            let dist = (my - center_y).abs();
                            if dist < wave_radius {
                                let t = 0.5 * (1.0 + (std::f32::consts::PI * dist / wave_radius).cos());
                                (1.0 + 0.34 * t, dir_sign * 4.0 * s * t)
                            } else {
                                (1.0, 0.0)
                            }
                        } else {
                            (1.0, 0.0)
                        };

                        let item_opacity = if is_drag_src { 0.25 } else { 1.0 };
                        let dw = icon_px * scale_mul;
                        let dh = icon_px * scale_mul;
                        let ix = tile_rect.x + (tile_rect.w - dw) * 0.5 + pop_x;
                        let icon_base_y = tile_rect.y + tile_pad_top;
                        let icon_y = icon_base_y + (icon_px - dh) * 0.5;

                        let img = icons.get_or_request_shell_icon(&entry.path, entry.mtime_ms, entry.is_dir);
                        self.surface.draw_bgra(&img, ix, icon_y, dw, dh, item_opacity);

                        self.surface.draw_text(
                            ctx,
                            &entry.name,
                            tile_rect.x + 2.0 * s,
                            icon_base_y + icon_px + tile_gap,
                            tile_rect.w - 4.0 * s,
                            th + 2.0 * s,
                            font_px,
                            Color::rgba(244, 244, 246, 0.95 * item_opacity),
                            false,
                            true,
                            false,
                            true,
                        );
                    }

                    iy += item_h + row_gap;
                }

                // Draw insertion indicator line & floating dragged tile preview
                if let Some(dr) = self.drag_reorder {
                    if dr.col_idx == ci && !self.columns[ci].item_rects.is_empty() {
                        let rects = &self.columns[ci].item_rects;
                        let line_y = if dr.target_idx == 0 {
                            rects[0].y - row_gap * 0.5
                        } else if dr.target_idx >= rects.len() {
                            let last = rects[rects.len() - 1];
                            last.y + last.h + row_gap * 0.5
                        } else {
                            rects[dr.target_idx].y - row_gap * 0.5
                        };
                        let lx1 = cx + 10.0 * s;
                        let lx2 = cx + cw - 10.0 * s;
                        self.surface.draw_line(lx1, line_y, lx2, line_y, accent, 2.5 * s);
                        let dot_r = 3.5 * s;
                        self.surface.fill_rounded_rect(lx1 - dot_r, line_y - dot_r, dot_r * 2.0, dot_r * 2.0, dot_r, accent);
                        self.surface.fill_rounded_rect(lx2 - dot_r, line_y - dot_r, dot_r * 2.0, dot_r * 2.0, dot_r, accent);

                        if let Some(entry) = self.columns[ci].entries.get(dr.src_idx).cloned() {
                            let th = ctx.measure_text_height(&entry.name, cw - 16.0 * s, font_px, 2);
                            let card_h = (tile_pad_top + icon_px + tile_gap + th + tile_pad_bot).ceil();
                            let card_w = cw - 10.0 * s;
                            let card_x = cx + 5.0 * s;
                            let card_y = (dr.cur_pos - dr.grab_offset)
                                .clamp(list_rect.y + 2.0 * s, (list_rect.y + list_rect.h - card_h - 2.0 * s).max(list_rect.y + 2.0 * s));

                            self.surface.fill_rounded_rect(
                                card_x - 2.0 * s,
                                card_y + 3.0 * s,
                                card_w + 4.0 * s,
                                card_h + 2.0 * s,
                                14.0 * s,
                                Color::rgba(0, 0, 0, 0.36),
                            );
                            self.surface.fill_rounded_rect(
                                card_x,
                                card_y,
                                card_w,
                                card_h,
                                12.0 * s,
                                Color::rgba(32, 36, 46, 0.94),
                            );
                            self.surface.stroke_rounded_rect(
                                card_x,
                                card_y,
                                card_w,
                                card_h,
                                12.0 * s,
                                accent,
                                1.4 * s,
                            );
                            let dw = icon_px * 1.06;
                            let dh = icon_px * 1.06;
                            let ix = card_x + (card_w - dw) * 0.5;
                            let icon_base_y = card_y + tile_pad_top;
                            let icon_y = icon_base_y + (icon_px - dh) * 0.5;
                            let img = icons.get_or_request_shell_icon(&entry.path, entry.mtime_ms, entry.is_dir);
                            self.surface.draw_bgra(&img, ix, icon_y, dw, dh, 1.0);
                            self.surface.draw_text(
                                ctx,
                                &entry.name,
                                card_x + 2.0 * s,
                                icon_base_y + icon_px + tile_gap,
                                card_w - 4.0 * s,
                                th + 2.0 * s,
                                font_px,
                                Color::rgba(255, 255, 255, 1.0),
                                false,
                                true,
                                false,
                                true,
                            );
                        }
                    }
                }
            }
            self.surface.pop_clip();
        }
    }

    pub fn contains_screen_point(&self, sx: i32, sy: i32, pad: i32) -> bool {
        if !self.visible || self.columns.is_empty() {
            return false;
        }
        let lx = (sx - self.window_bounds.x) as f32;
        let ly = (sy - self.window_bounds.y) as f32;
        let p = pad as f32;
        self.columns.iter().any(|c| {
            lx >= c.col_rect.x - p
                && lx <= c.col_rect.x + c.col_rect.w + p
                && ly >= c.col_rect.y - p
                && ly <= c.col_rect.y + c.col_rect.h + p
        })
    }

    fn hit_test(&self, px: f32, py: f32) -> FlyoutHit {
        let half_gap = 2.5 * self.scale;
        for (ci, col) in self.columns.iter().enumerate() {
            if !col.col_rect.contains(px, py) {
                continue;
            }
            if ci == 0 && col.btn_pin_rect.contains(px, py) {
                return FlyoutHit::BtnPin;
            }
            if ci == 0 && col.btn_close_rect.contains(px, py) {
                return FlyoutHit::BtnClose;
            }
            if col.btn_search_rect.contains(px, py) {
                return FlyoutHit::BtnSearch(ci);
            }
            if col.btn_explorer_rect.contains(px, py) {
                return FlyoutHit::BtnExplorer(ci);
            }
            if col.search_visible && col.search_rect.contains(px, py) {
                return FlyoutHit::SearchBox(ci);
            }
            if col.list_rect.contains(px, py) {
                let is_horiz = self.edge.is_horizontal();
                for (fi, r) in col.item_rects.iter().enumerate() {
                    if is_horiz {
                        if py >= col.col_rect.y
                            && py <= col.col_rect.y + col.col_rect.h
                            && px >= r.x - half_gap
                            && px <= r.x + r.w + half_gap
                        {
                            return FlyoutHit::Item(ci, fi);
                        }
                    } else if px >= col.col_rect.x
                        && px <= col.col_rect.x + col.col_rect.w
                        && py >= r.y - half_gap
                        && py <= r.y + r.h + half_gap
                    {
                        return FlyoutHit::Item(ci, fi);
                    }
                }
            }
        }
        FlyoutHit::None
    }

    fn show_item_context_menu(&mut self, col_idx: usize, filtered_idx: usize) {
        let Some(col) = self.columns.get(col_idx) else {
            return;
        };
        let filtered = col.filtered_indices();
        let Some(&entry_idx) = filtered.get(filtered_idx) else {
            return;
        };
        let entry = col.entries[entry_idx].clone();

        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let open_lbl = wide_null(if entry.is_dir { "打开文件夹" } else { "打开 / 运行" });
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_ITEM_OPEN as usize, PCWSTR(open_lbl.as_ptr()));
            if entry.is_executable {
                let admin_lbl = wide_null("以管理员身份运行");
                let _ = AppendMenuW(hmenu, MF_STRING, CMD_ITEM_RUN_ADMIN as usize, PCWSTR(admin_lbl.as_ptr()));
            }
            let loc_lbl = wide_null("打开文件所在位置");
            let copy_lbl = wide_null("复制完整路径");
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_ITEM_SHOW_EXPLORER as usize, PCWSTR(loc_lbl.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_ITEM_COPY_PATH as usize, PCWSTR(copy_lbl.as_ptr()));
            if entry.is_dir {
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                let pin_lbl = wide_null("固定此文件夹到收纳条");
                let _ = AppendMenuW(hmenu, MF_STRING, CMD_ITEM_PIN_FOLDER as usize, PCWSTR(pin_lbl.as_ptr()));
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
                self.pending_events.push(FlyoutEvent::ContextAction {
                    cmd: cmd.0 as u32,
                    path: entry.path,
                    is_dir: entry.is_dir,
                });
            }
        }
    }

    pub fn needs_redraw_after_input(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<(LRESULT, bool)> {
        match msg {
            WM_SETCURSOR => {
                let idc = if self.drag_reorder.is_some() {
                    IDC_SIZEALL
                } else {
                    match self.hover_hit {
                        FlyoutHit::None => IDC_ARROW,
                        _ => IDC_HAND,
                    }
                };
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, idc) {
                        SetCursor(cur);
                    }
                }
                return Some((LRESULT(1), false));
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                self.pending_events.push(FlyoutEvent::Activity);
                if let FlyoutHit::Item(ci, fi) = self.hit_test(x, y) {
                    if let Some(col) = self.columns.get(ci) {
                        let filtered = col.filtered_indices();
                        if let Some(&ei) = filtered.get(fi) {
                            let can_reorder = col.search_query.trim().is_empty();
                            let is_horiz = self.edge.is_horizontal();
                            let grab_offset = col
                                .item_rects
                                .get(fi)
                                .map(|r| {
                                    if is_horiz {
                                        (x - r.x).clamp(4.0, r.w - 4.0)
                                    } else {
                                        (y - r.y).clamp(4.0, r.h - 4.0)
                                    }
                                })
                                .unwrap_or(20.0);
                            self.item_press = Some(ItemPress {
                                col_idx: ci,
                                entry_idx: ei,
                                entry_path: col.entries[ei].path.clone(),
                                can_reorder,
                                start_x: x,
                                start_y: y,
                                grab_offset,
                                since: Instant::now(),
                            });
                            self.last_anim_tick = Instant::now();
                            return Some((LRESULT(0), true));
                        }
                    }
                }
                return Some((LRESULT(0), false));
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
                    self.pending_events.push(FlyoutEvent::MouseEnter);
                }
                self.pending_events.push(FlyoutEvent::Activity);

                let is_horiz = self.edge.is_horizontal();
                if let Some(mut dr) = self.drag_reorder {
                    // Pulling orthogonally outside the capsule hands off seamlessly to native Windows OLE drag-drop!
                    if let Some(col) = self.columns.get(dr.col_idx) {
                        let margin = 14.0 * self.scale;
                        let pulled_out = if is_horiz {
                            y < col.col_rect.y - margin || y > col.col_rect.y + col.col_rect.h + margin
                        } else {
                            x < col.col_rect.x - margin || x > col.col_rect.x + col.col_rect.w + margin
                        };
                        if pulled_out {
                            if let Some(entry) = col.entries.get(dr.src_idx) {
                                let path = entry.path.clone();
                                self.cancel_drag_reorder();
                                self.pending_events.push(FlyoutEvent::StartExternalDrag { path });
                                return Some((LRESULT(0), true));
                            }
                        }
                    }
                    dr.cur_pos = if is_horiz { x } else { y };
                    dr.target_idx = self.compute_drop_slot(dr.col_idx, dr.cur_pos);
                    self.drag_reorder = Some(dr);
                    return Some((LRESULT(0), true));
                }

                if let Some(press) = self.item_press.clone() {
                    let dx = (x - press.start_x).abs();
                    let dy = (y - press.start_y).abs();
                    let elapsed = press.since.elapsed().as_millis();
                    // Orthogonal pull-out initiates native file drag-out
                    let pull_out_gesture = if is_horiz {
                        dy >= 24.0 * self.scale && dy > dx * 1.4 && elapsed >= 120
                    } else {
                        dx >= 24.0 * self.scale && dx > dy * 1.4 && elapsed >= 120
                    };
                    if pull_out_gesture {
                        let path = press.entry_path.clone();
                        self.item_press = None;
                        self.pending_events.push(FlyoutEvent::StartExternalDrag { path });
                        return Some((LRESULT(0), true));
                    }
                    let dist = (dx * dx + dy * dy).sqrt();
                    if press.can_reorder && dist >= 10.0 * self.scale && elapsed >= 180 {
                        self.begin_drag_from_press(press, if is_horiz { x } else { y });
                        return Some((LRESULT(0), true));
                    }
                }

                let hit = self.hit_test(x, y);
                if hit != self.hover_hit {
                    self.hover_hit = hit;
                }
                return Some((LRESULT(0), true));
            }
            WM_MOUSELEAVE => {
                if self.drag_reorder.is_some() {
                    return Some((LRESULT(0), false));
                }
                self.item_press = None;
                self.mouse_inside = false;
                self.mouse_pos = None;
                self.hover_hit = FlyoutHit::None;
                self.sub_hover_pending = None;
                self.pending_events.push(FlyoutEvent::MouseLeave);
                return Some((LRESULT(0), true));
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                self.pending_events.push(FlyoutEvent::Activity);

                if let Some(dr) = self.drag_reorder.take() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if let Some(col) = self.columns.get_mut(dr.col_idx) {
                        if dr.src_idx < col.entries.len() {
                            let mut dst = dr.target_idx.min(col.entries.len());
                            if dst != dr.src_idx && dst != dr.src_idx + 1 {
                                let moved = col.entries.remove(dr.src_idx);
                                if dst > dr.src_idx {
                                    dst -= 1;
                                }
                                col.entries.insert(dst, moved);
                                let ordered_raw_names = col
                                    .entries
                                    .iter()
                                    .map(|e| e.raw_name.clone())
                                    .collect();
                                self.pending_events.push(FlyoutEvent::ReorderItems {
                                    folder_path: col.folder_path.clone(),
                                    ordered_raw_names,
                                });
                            }
                        }
                    }
                    return Some((LRESULT(0), true));
                }

                let prev_press = self.item_press.take();
                let hit = self.hit_test(x, y);
                match hit {
                    FlyoutHit::BtnPin => self.pending_events.push(FlyoutEvent::TogglePinned),
                    FlyoutHit::BtnClose => self.pending_events.push(FlyoutEvent::CloseRequested),
                    FlyoutHit::BtnExplorer(ci) => {
                        if let Some(c) = self.columns.get(ci) {
                            self.pending_events.push(FlyoutEvent::OpenFolder {
                                path: c.folder_path.clone(),
                            });
                        }
                    }
                    FlyoutHit::BtnSearch(ci) => {
                        if let Some(c) = self.columns.get_mut(ci) {
                            c.search_visible = !c.search_visible;
                            if c.search_visible {
                                self.active_search_col = Some(ci);
                                unsafe {
                                    let _ = SetForegroundWindow(self.hwnd);
                                }
                            } else {
                                c.search_query.clear();
                                self.active_search_col = None;
                            }
                        }
                        return Some((LRESULT(0), true));
                    }
                    FlyoutHit::SearchBox(ci) => {
                        self.active_search_col = Some(ci);
                        unsafe {
                            let _ = SetForegroundWindow(self.hwnd);
                        }
                    }
                    FlyoutHit::Item(ci, fi) => {
                        if let Some(c) = self.columns.get(ci) {
                            let filtered = c.filtered_indices();
                            if let Some(&ei) = filtered.get(fi) {
                                self.pending_events.push(FlyoutEvent::OpenItem {
                                    path: c.entries[ei].path.clone(),
                                });
                            }
                        }
                    }
                    FlyoutHit::None => {
                        // Fallback: if mouse barely moved from mousedown on an item, still open it!
                        if let Some(press) = prev_press {
                            let dist = ((x - press.start_x).powi(2) + (y - press.start_y).powi(2)).sqrt();
                            if dist <= 14.0 * self.scale {
                                self.pending_events.push(FlyoutEvent::OpenItem {
                                    path: press.entry_path,
                                });
                            }
                        }
                    }
                }
                return Some((LRESULT(0), true));
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if let FlyoutHit::Item(ci, fi) = self.hit_test(x, y) {
                    self.show_item_context_menu(ci, fi);
                }
                return Some((LRESULT(0), false));
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                self.pending_events.push(FlyoutEvent::Activity);
                if let Some((mx, my)) = self.mouse_pos {
                    for col in &mut self.columns {
                        if col.col_rect.contains(mx, my) && col.max_scroll > 0.0 {
                            col.scroll_pos = (col.scroll_pos - delta * 0.45).clamp(0.0, col.max_scroll);
                            return Some((LRESULT(0), true));
                        }
                    }
                }
                return Some((LRESULT(0), false));
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                self.pending_events.push(FlyoutEvent::Activity);
                if vk == VK_ESCAPE.0 {
                    if self.drag_reorder.is_some() || self.item_press.is_some() {
                        self.cancel_drag_reorder();
                        return Some((LRESULT(0), true));
                    }
                    self.pending_events.push(FlyoutEvent::CloseRequested);
                    return Some((LRESULT(0), false));
                }
                if vk == VK_BACK.0 {
                    if let Some(ci) = self.active_search_col {
                        if let Some(c) = self.columns.get_mut(ci) {
                            c.search_query.pop();
                            return Some((LRESULT(0), true));
                        }
                    }
                }
            }
            WM_CHAR => {
                if let Some(ci) = self.active_search_col {
                    if let Some(ch) = char::from_u32(wparam.0 as u32) {
                        if !ch.is_control() {
                            if let Some(c) = self.columns.get_mut(ci) {
                                c.search_query.push(ch);
                                self.pending_events.push(FlyoutEvent::Activity);
                                return Some((LRESULT(0), true));
                            }
                        }
                    }
                }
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
                    let px = pt.x as f32;
                    let py = pt.y as f32;
                    let target = self
                        .columns
                        .iter()
                        .find(|c| c.col_rect.contains(px, py))
                        .or_else(|| self.columns.first())
                        .map(|c| c.folder_path.clone());
                    if let Some(folder) = target {
                        self.pending_events.push(FlyoutEvent::DropFilesOnColumn {
                            target_folder: folder,
                            paths,
                        });
                    }
                }
                return Some((LRESULT(0), false));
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
            ((sx - self.window_bounds.x) as f32, (sy - self.window_bounds.y) as f32)
        }
    }

    fn resolve_drop_target(&self, lx: f32, ly: f32) -> Option<(usize, Option<usize>, String)> {
        if let FlyoutHit::Item(ci, fi) = self.hit_test(lx, ly) {
            if let Some(col) = self.columns.get(ci) {
                let filtered = col.filtered_indices();
                if let Some(&ei) = filtered.get(fi) {
                    if col.entries[ei].is_dir {
                        return Some((ci, Some(ei), col.entries[ei].path.clone()));
                    }
                }
                return Some((ci, None, col.folder_path.clone()));
            }
        }
        for (ci, col) in self.columns.iter().enumerate() {
            if col.col_rect.contains(lx, ly) {
                return Some((ci, None, col.folder_path.clone()));
            }
        }
        None
    }

    fn on_ole_drag_over(&mut self, sx: i32, sy: i32) -> windows::Win32::System::Ole::DROPEFFECT {
        let (lx, ly) = self.screen_to_local(sx, sy);
        self.pending_events.push(FlyoutEvent::Activity);
        let resolved = self.resolve_drop_target(lx, ly);
        let next_col = resolved.as_ref().map(|(ci, _, _)| *ci);
        let next_item = resolved
            .as_ref()
            .and_then(|(ci, ei, _)| ei.map(|e| (*ci, e)));
        if next_col != self.drop_hover_col || next_item != self.drop_hover_item {
            self.drop_hover_col = next_col;
            self.drop_hover_item = next_item;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    crate::main_msg_hwnd(),
                    crate::WM_FLYOUT_DIRTY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if resolved.is_some() {
            effect_move()
        } else {
            windows::Win32::System::Ole::DROPEFFECT_NONE
        }
    }

    fn on_ole_drag_leave(&mut self) {
        if self.drop_hover_col.is_some() || self.drop_hover_item.is_some() {
            self.drop_hover_col = None;
            self.drop_hover_item = None;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    crate::main_msg_hwnd(),
                    crate::WM_FLYOUT_DIRTY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn on_ole_drop(&mut self, sx: i32, sy: i32, paths: Vec<String>) {
        self.drop_hover_col = None;
        self.drop_hover_item = None;
        if paths.is_empty() {
            return;
        }
        let (lx, ly) = self.screen_to_local(sx, sy);
        let target = self
            .resolve_drop_target(lx, ly)
            .map(|(_, _, p)| p)
            .or_else(|| self.columns.first().map(|c| c.folder_path.clone()));
        if let Some(folder) = target {
            self.pending_events.push(FlyoutEvent::DropFilesOnColumn {
                target_folder: folder,
                paths,
            });
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    crate::main_msg_hwnd(),
                    crate::WM_FLYOUT_DIRTY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

struct FlyoutDropCb {
    hwnd: HWND,
}

impl DropTargetCallback for FlyoutDropCb {
    fn on_drag_over(&self, screen_x: i32, screen_y: i32) -> windows::Win32::System::Ole::DROPEFFECT {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutWindow;
            if !ptr.is_null() {
                return (*ptr).on_ole_drag_over(screen_x, screen_y);
            }
        }
        windows::Win32::System::Ole::DROPEFFECT_NONE
    }

    fn on_drag_leave(&self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutWindow;
            if !ptr.is_null() {
                (*ptr).on_ole_drag_leave();
            }
        }
    }

    fn on_drop(&self, screen_x: i32, screen_y: i32, paths: Vec<String>) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut FlyoutWindow;
            if !ptr.is_null() {
                (*ptr).on_ole_drop(screen_x, screen_y, paths);
            }
        }
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        self.hide_all_acrylic();
        unsafe {
            if !self.hwnd.0.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                revoke_drop_target(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutWindow;
    if !ptr.is_null() {
        let flyout = &mut *ptr;
        if let Some((res, _needs_redraw)) = flyout.needs_redraw_after_input(msg, wparam, lparam) {
            // Notify main loop to redraw/animate via WM_APP+6
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                crate::main_msg_hwnd(),
                crate::WM_FLYOUT_DIRTY,
                WPARAM(0),
                LPARAM(0),
            );
            return res;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
