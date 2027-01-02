#![windows_subsystem = "windows"]

mod config;
mod dialogs;
mod dock_win;
mod drop_target;
mod flyout_win;
mod fs_service;
mod hooks;
mod icon_service;
mod render;
mod settings_win;
mod taskbar;
mod tray;
mod updater;

use crate::config::{set_auto_start, ConfigStore, PinnedFolder};
use crate::dialogs::{
    copy_text_to_clipboard, open_path, pick_custom_icon_data_url, pick_folders, run_as_admin,
    show_in_explorer,
};
use crate::dock_win::{
    DockEvent, DockWindow, CMD_DOCK_CHANGE_ICON, CMD_DOCK_COPY_PATH, CMD_DOCK_OPEN_EXPLORER,
    CMD_DOCK_REMOVE, CMD_DOCK_SETTINGS,
};
use crate::drop_target::start_shell_file_drag;
use crate::flyout_win::{
    FlyoutEvent, FlyoutWindow, CMD_ITEM_COPY_PATH, CMD_ITEM_OPEN, CMD_ITEM_PIN_FOLDER,
    CMD_ITEM_RUN_ADMIN, CMD_ITEM_SHOW_EXPLORER,
};
use crate::fs_service::{
    get_dock_folders, list_folder_entries, move_files_to_folder_async, normalize_path, wide_null,
    DockFolder, RootWatcher,
};
use crate::hooks::{
    get_foreground_state, prepare_dock_click, set_flyout_active, start_hooks, stop_hooks,
    ForegroundState,
};
use crate::icon_service::IconService;
use crate::render::RenderContext;
use crate::settings_win::SettingsWindow;
use crate::taskbar::{detect_taskbar_edge, resolve_dock_edge, RectI};
use crate::tray::{
    TrayIcon, CMD_TRAY_QUIT, CMD_TRAY_REFRESH, CMD_TRAY_SETTINGS, CMD_TRAY_TOGGLE_DOCK,
};
use crate::updater::{
    check_latest_release, cleanup_old_exe, download_update_to_staged, replace_current_exe,
    UpdateProgress, CURRENT_VERSION,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetCursorPos, GetMessageW, GetWindowLongPtrW, IsWindow, KillTimer, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer,
    SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG, MSGFLT_ALLOW, PM_REMOVE,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
pub const WM_ROOT_CHANGED: u32 = WM_APP + 2;
pub const WM_GLOBAL_MOUSEDOWN: u32 = WM_APP + 3;
pub const WM_FG_STATE_CHANGED: u32 = WM_APP + 4;
pub const WM_ICON_READY: u32 = WM_APP + 5;
pub const WM_FLYOUT_DIRTY: u32 = WM_APP + 6;
pub const WM_SETTINGS_IPC: u32 = WM_APP + 7;
pub const WM_SETTINGS_CLOSED: u32 = WM_APP + 8;
pub const WM_SETTINGS_RESIZED: u32 = WM_APP + 9;
pub const WM_DOCK_DIRTY: u32 = WM_APP + 10;
pub const WM_FILES_MOVED: u32 = WM_APP + 11;
pub const WM_ACTIVATE_INSTANCE: u32 = WM_APP + 12;
pub const WM_UPDATE_EVENT: u32 = WM_APP + 13;

const TIMER_ANIM: usize = 1;
const TIMER_HOVER_OPEN: usize = 2;
const TIMER_HOVER_CLOSE: usize = 3;
const TIMER_PINNED_IDLE: usize = 4;
const TIMER_WATCHDOG: usize = 5;

const PINNED_IDLE_MS: u32 = 15_000;

static MAIN_MSG_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn main_msg_hwnd() -> HWND {
    HWND(MAIN_MSG_HWND.load(Ordering::Relaxed) as *mut _)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FullState<'a> {
    app_version: &'static str,
    config: &'a config::AppConfig,
    edge: &'static str,
    detected_taskbar_edge: &'static str,
    folders: &'a [DockFolder],
}

enum UpdateWorkerMsg {
    Progress(UpdateProgress),
    ReadyToRestart(PathBuf),
}

struct PendingHover {
    index: usize,
    anchor: RectI,
}

struct AppController {
    msg_hwnd: HWND,
    wm_taskbar_created: u32,
    config_store: ConfigStore,
    ctx: RenderContext,
    icons: IconService,
    dock: Box<DockWindow>,
    flyout: Box<FlyoutWindow>,
    tray: TrayIcon,
    root_watcher: Option<RootWatcher>,
    settings_win: Option<SettingsWindow>,
    settings_ipc_queue: Arc<Mutex<Vec<String>>>,
    update_queue: Arc<Mutex<Vec<UpdateWorkerMsg>>>,
    update_busy: bool,
    restart_exe_after_quit: Option<PathBuf>,

    folders: Vec<DockFolder>,
    is_mouse_in_dock: bool,
    is_mouse_in_flyout: bool,
    is_external_dragging: bool,
    was_fullscreen: bool,
    anim_timer_active: bool,
    pending_hover: Option<PendingHover>,
    last_press_time: Option<(usize, Instant)>,
    pending_focus_icon: Option<String>,
}

impl AppController {
    fn new(msg_hwnd: HWND) -> Result<Box<Self>, String> {
        let config_store = ConfigStore::load();
        let ctx = RenderContext::new().map_err(|e| e.to_string())?;
        let icons = IconService::new(msg_hwnd, WM_ICON_READY);
        let dock = DockWindow::create(&ctx, &config_store.data).map_err(|e| e.to_string())?;
        let flyout = FlyoutWindow::create(&ctx).map_err(|e| e.to_string())?;
        let tray = TrayIcon::create(msg_hwnd, WM_TRAY_CALLBACK);
        let folders = get_dock_folders(&config_store.data);
        let root_watcher =
            RootWatcher::start(&config_store.data.root_folder, msg_hwnd, WM_ROOT_CHANGED);

        let tb_msg = unsafe {
            let name = wide_null("TaskbarCreated");
            let m = RegisterWindowMessageW(PCWSTR(name.as_ptr()));
            if m != 0 {
                let _ = ChangeWindowMessageFilterEx(msg_hwnd, m, MSGFLT_ALLOW, None);
            }
            let _ = ChangeWindowMessageFilterEx(msg_hwnd, WM_ACTIVATE_INSTANCE, MSGFLT_ALLOW, None);
            SetTimer(msg_hwnd, TIMER_WATCHDOG, 2500, None);
            m
        };

        let mut app = Box::new(Self {
            msg_hwnd,
            wm_taskbar_created: tb_msg,
            config_store,
            ctx,
            icons,
            dock,
            flyout,
            tray,
            root_watcher,
            settings_win: None,
            settings_ipc_queue: Arc::new(Mutex::new(Vec::new())),
            update_queue: Arc::new(Mutex::new(Vec::new())),
            update_busy: false,
            restart_exe_after_quit: None,
            folders,
            is_mouse_in_dock: false,
            is_mouse_in_flyout: false,
            is_external_dragging: false,
            was_fullscreen: false,
            anim_timer_active: false,
            pending_hover: None,
            last_press_time: None,
            pending_focus_icon: None,
        });

        app.dock.set_folders(app.folders.clone());
        app.dock
            .relayout_and_render(&app.ctx, &mut app.icons, &app.config_store.data);
        app.dock.show();

        start_hooks(
            app.dock.hwnd,
            msg_hwnd,
            WM_GLOBAL_MOUSEDOWN,
            WM_FG_STATE_CHANGED,
        );

        Ok(app)
    }

    fn full_state_json(&self) -> String {
        let edge = resolve_dock_edge(&self.config_store.data.dock_edge);
        let detected = detect_taskbar_edge();
        let st = FullState {
            app_version: CURRENT_VERSION,
            config: &self.config_store.data,
            edge: edge.as_str(),
            detected_taskbar_edge: detected.as_str(),
            folders: &self.folders,
        };
        serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_string())
    }

    fn refresh_folders_and_ui(&mut self) {
        self.folders = get_dock_folders(&self.config_store.data);
        self.dock.set_folders(self.folders.clone());
        self.dock.sync_parent(&self.config_store.data);
        self.dock
            .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
        if self.flyout.visible {
            if let Some(active_path) = self.flyout.active_root_path.clone() {
                if let Some(idx) = self.folders.iter().position(|f| f.path == active_path) {
                    let f = self.folders[idx].clone();
                    let entries = list_folder_entries(&f.path, &self.config_store.data);
                    let dock_b = self.dock.screen_bounds;
                    self.flyout.show_folder(
                        f.path,
                        f.name,
                        entries,
                        self.dock.edge,
                        dock_b,
                        dock_b,
                        self.flyout.pinned,
                        false,
                        &self.ctx,
                        &mut self.icons,
                        &self.config_store.data,
                    );
                }
            }
        }
        if let Some(ref sw) = self.settings_win {
            sw.push_state(&self.full_state_json());
        }
    }

    fn reset_root_watcher(&mut self) {
        self.root_watcher = None;
        self.root_watcher = RootWatcher::start(
            &self.config_store.data.root_folder,
            self.msg_hwnd,
            WM_ROOT_CHANGED,
        );
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_active && (self.dock.is_animating() || self.flyout.is_animating()) {
            unsafe {
                SetTimer(self.msg_hwnd, TIMER_ANIM, 16, None);
            }
            self.anim_timer_active = true;
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_timer_active {
            unsafe {
                let _ = KillTimer(self.msg_hwnd, TIMER_ANIM);
            }
            self.anim_timer_active = false;
        }
    }

    fn cancel_close_timer(&mut self) {
        unsafe {
            let _ = KillTimer(self.msg_hwnd, TIMER_HOVER_CLOSE);
        }
    }

    fn cancel_open_timer(&mut self) {
        self.pending_hover = None;
        unsafe {
            let _ = KillTimer(self.msg_hwnd, TIMER_HOVER_OPEN);
        }
    }

    fn reset_pinned_idle_timer(&mut self) {
        unsafe {
            let _ = KillTimer(self.msg_hwnd, TIMER_PINNED_IDLE);
            if self.flyout.pinned && self.flyout.visible {
                SetTimer(self.msg_hwnd, TIMER_PINNED_IDLE, PINNED_IDLE_MS, None);
            }
        }
    }

    fn schedule_hide_flyout(&mut self, custom_ms: Option<u32>) {
        if !self.flyout.visible || self.flyout.pinned {
            return;
        }
        let delay = custom_ms.unwrap_or(self.config_store.data.hover_close_delay).max(40);
        unsafe {
            SetTimer(self.msg_hwnd, TIMER_HOVER_CLOSE, delay, None);
        }
    }

    fn hide_flyout(&mut self) {
        self.cancel_open_timer();
        self.cancel_close_timer();
        unsafe {
            let _ = KillTimer(self.msg_hwnd, TIMER_PINNED_IDLE);
        }
        self.is_mouse_in_flyout = false;
        self.dock.set_active_folder(None);
        self.dock
            .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
        self.flyout.begin_hide();
        set_flyout_active(false);
        self.ensure_anim_timer();
    }

    fn show_flyout_for_index(
        &mut self,
        index: usize,
        anchor: RectI,
        pinned: bool,
        focus_window: bool,
    ) {
        let Some(folder) = self.folders.get(index).cloned() else {
            return;
        };
        self.cancel_close_timer();
        let entries = list_folder_entries(&folder.path, &self.config_store.data);
        self.dock.set_active_folder(Some(folder.path.clone()));
        self.dock
            .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);

        let dock_bounds = self.dock.screen_bounds;
        self.flyout.show_folder(
            folder.path,
            folder.name,
            entries,
            self.dock.edge,
            dock_bounds,
            anchor,
            pinned,
            focus_window,
            &self.ctx,
            &mut self.icons,
            &self.config_store.data,
        );
        set_flyout_active(true);
        self.reset_pinned_idle_timer();
        self.ensure_anim_timer();
    }

    fn open_settings(&mut self, focus_folder: Option<String>) {
        self.hide_flyout();
        if let Some(ref sw) = self.settings_win {
            sw.focus();
            if let Some(fp) = focus_folder {
                sw.focus_folder_icon(&fp);
            }
            return;
        }
        self.pending_focus_icon = focus_folder;
        match SettingsWindow::open(
            self.settings_ipc_queue.clone(),
            self.msg_hwnd,
            WM_SETTINGS_IPC,
            WM_SETTINGS_CLOSED,
        ) {
            Ok(sw) => {
                self.settings_win = Some(sw);
            }
            Err(_) => {
                self.pending_focus_icon = None;
            }
        }
    }

    fn drain_dock_events(&mut self) {
        let events: Vec<DockEvent> = self.dock.pending_events.drain(..).collect();
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                DockEvent::MouseEnter => {
                    self.is_mouse_in_dock = true;
                    self.cancel_close_timer();
                }
                DockEvent::MouseLeave => {
                    self.is_mouse_in_dock = false;
                    self.cancel_open_timer();
                    self.schedule_hide_flyout(None);
                }
                DockEvent::HoverFolder {
                    index,
                    anchor_screen,
                } => {
                    self.is_mouse_in_dock = true;
                    self.cancel_close_timer();
                    if self.flyout.pinned {
                        continue;
                    }
                    let delay = if self.flyout.visible {
                        self.config_store.data.hover_open_delay.max(95)
                    } else {
                        self.config_store.data.hover_open_delay
                    };
                    self.pending_hover = Some(PendingHover {
                        index,
                        anchor: anchor_screen,
                    });
                    unsafe {
                        SetTimer(self.msg_hwnd, TIMER_HOVER_OPEN, delay.max(10), None);
                    }
                }
                DockEvent::PressFolder { index } => {
                    self.cancel_close_timer();
                    self.cancel_open_timer();
                    self.last_press_time = Some((index, Instant::now()));
                }
                DockEvent::ClickFolder {
                    index,
                    anchor_screen,
                } => {
                    self.is_mouse_in_dock = true;
                    self.cancel_close_timer();
                    self.cancel_open_timer();
                    if let Some(f) = self.folders.get(index) {
                        if self.flyout.pinned
                            && self.flyout.visible
                            && self.flyout.active_root_path.as_deref() == Some(f.path.as_str())
                        {
                            self.hide_flyout();
                            continue;
                        }
                    }
                    let fg = prepare_dock_click();
                    let focus = fg == ForegroundState::Launcher;
                    self.show_flyout_for_index(index, anchor_screen, true, focus);
                }
                DockEvent::ClickAddFolder => {
                    let chosen = pick_folders(self.dock.hwnd, "选择要固定到收纳条的文件夹", true);
                    if !chosen.is_empty() {
                        for p in chosen {
                            self.pin_folder_path(&p);
                        }
                        self.refresh_folders_and_ui();
                    }
                }
                DockEvent::ClickPickRoot => {
                    let chosen = pick_folders(
                        self.dock.hwnd,
                        "选择收纳根目录（该目录下的所有子文件夹将固定到收纳条）",
                        false,
                    );
                    if let Some(first) = chosen.into_iter().next() {
                        self.config_store.data.root_folder = first;
                        self.config_store.save();
                        self.reset_root_watcher();
                        self.refresh_folders_and_ui();
                    }
                }
                DockEvent::ClickSettings => {
                    self.open_settings(None);
                }
                DockEvent::DragOffsetChanged { new_offset_dip } => {
                    self.config_store.data.dock_offset = Some(new_offset_dip);
                    self.dock
                        .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
                    if self.flyout.visible
                        && self.config_store.data.flyout_position == "follow-dock"
                    {
                        let db = self.dock.screen_bounds;
                        self.flyout.update_dock_layout(
                            db,
                            &self.ctx,
                            &mut self.icons,
                            &self.config_store.data,
                        );
                    }
                }
                DockEvent::DragEnded => {
                    self.config_store.save();
                }
                DockEvent::ContextAction {
                    cmd,
                    folder_path,
                    folder_source,
                } => match cmd {
                    CMD_DOCK_CHANGE_ICON => self.open_settings(Some(folder_path)),
                    CMD_DOCK_OPEN_EXPLORER => open_path(&folder_path),
                    CMD_DOCK_COPY_PATH => copy_text_to_clipboard(&folder_path),
                    CMD_DOCK_REMOVE => {
                        self.unpin_folder(&folder_path, folder_source == "root");
                        self.hide_flyout();
                        self.refresh_folders_and_ui();
                    }
                    CMD_DOCK_SETTINGS => self.open_settings(None),
                    _ => {}
                },
                DockEvent::DropPinFolders { paths } => {
                    let mut changed = false;
                    for p in paths {
                        if Path::new(&p).is_dir() {
                            self.pin_folder_path(&p);
                            changed = true;
                        }
                    }
                    if changed {
                        self.refresh_folders_and_ui();
                    }
                }
                DockEvent::DropFilesOnFolder {
                    target_folder,
                    paths,
                } => {
                    move_files_to_folder_async(target_folder, paths, self.msg_hwnd, WM_FILES_MOVED);
                }
            }
        }
        self.dock
            .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
    }

    fn drain_flyout_events(&mut self) {
        let events: Vec<FlyoutEvent> = self.flyout.pending_events.drain(..).collect();
        for ev in events {
            match ev {
                FlyoutEvent::MouseEnter => {
                    self.is_mouse_in_flyout = true;
                    self.cancel_close_timer();
                }
                FlyoutEvent::MouseLeave => {
                    self.is_mouse_in_flyout = false;
                    self.schedule_hide_flyout(None);
                }
                FlyoutEvent::Activity => {
                    self.cancel_close_timer();
                    self.reset_pinned_idle_timer();
                }
                FlyoutEvent::CloseRequested => {
                    self.hide_flyout();
                }
                FlyoutEvent::TogglePinned => {
                    self.flyout.pinned = !self.flyout.pinned;
                    self.reset_pinned_idle_timer();
                }
                FlyoutEvent::OpenItem { path } | FlyoutEvent::OpenFolder { path } => {
                    if self.config_store.data.close_after_launch {
                        self.hide_flyout();
                    }
                    open_path(&path);
                }
                FlyoutEvent::ContextAction { cmd, path, is_dir } => match cmd {
                    CMD_ITEM_OPEN => {
                        if self.config_store.data.close_after_launch {
                            self.hide_flyout();
                        }
                        open_path(&path);
                    }
                    CMD_ITEM_RUN_ADMIN => {
                        if self.config_store.data.close_after_launch {
                            self.hide_flyout();
                        }
                        run_as_admin(&path);
                    }
                    CMD_ITEM_SHOW_EXPLORER => {
                        if self.config_store.data.close_after_launch {
                            self.hide_flyout();
                        }
                        show_in_explorer(&path);
                    }
                    CMD_ITEM_COPY_PATH => copy_text_to_clipboard(&path),
                    CMD_ITEM_PIN_FOLDER if is_dir => {
                        self.pin_folder_path(&path);
                        self.refresh_folders_and_ui();
                    }
                    _ => {}
                },
                FlyoutEvent::DropFilesOnColumn {
                    target_folder,
                    paths,
                } => {
                    move_files_to_folder_async(target_folder, paths, self.msg_hwnd, WM_FILES_MOVED);
                }
                FlyoutEvent::ReorderItems {
                    folder_path,
                    ordered_raw_names,
                } => {
                    let norm = normalize_path(&folder_path);
                    self.config_store
                        .data
                        .flyout_item_order
                        .insert(norm, ordered_raw_names);
                    self.config_store.save();
                }
                FlyoutEvent::StartExternalDrag { path } => {
                    self.is_external_dragging = true;
                    self.cancel_close_timer();
                    let _ = start_shell_file_drag(&path);
                    self.is_external_dragging = false;
                    // Drain any dock drop event that happened while dragging onto another Dock icon
                    self.drain_dock_events();
                    if self.flyout.visible {
                        self.flyout
                            .refresh_all_columns(&self.ctx, &self.config_store.data);
                        self.flyout
                            .render_frame(&self.ctx, &mut self.icons, &self.config_store.data);
                        self.schedule_hide_flyout(None);
                    }
                }
            }
        }
        if self.flyout.visible {
            self.flyout
                .render_frame(&self.ctx, &mut self.icons, &self.config_store.data);
            self.ensure_anim_timer();
        }
    }

    fn pin_folder_path(&mut self, folder_path: &str) {
        if folder_path.is_empty() || !Path::new(folder_path).is_dir() {
            return;
        }
        let norm = normalize_path(folder_path);
        self.config_store
            .data
            .hidden_folders
            .retain(|h| normalize_path(h) != norm);
        if !self
            .config_store
            .data
            .pinned_folders
            .iter()
            .any(|p| normalize_path(&p.path) == norm)
        {
            let name = Path::new(folder_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string());
            self.config_store.data.pinned_folders.push(PinnedFolder {
                path: folder_path.to_string(),
                name,
                color: None,
                emoji: None,
            });
        }
        self.config_store.save();
    }

    fn unpin_folder(&mut self, folder_path: &str, force_hide_root: bool) {
        let norm = normalize_path(folder_path);
        self.config_store
            .data
            .pinned_folders
            .retain(|p| normalize_path(&p.path) != norm);
        let is_from_root = force_hide_root
            || (!self.config_store.data.root_folder.is_empty()
                && Path::new(folder_path)
                    .parent()
                    .map(|p| {
                        normalize_path(&p.to_string_lossy())
                            == normalize_path(&self.config_store.data.root_folder)
                    })
                    .unwrap_or(false));
        if is_from_root
            && !self
                .config_store
                .data
                .hidden_folders
                .iter()
                .any(|h| normalize_path(h) == norm)
        {
            self.config_store
                .data
                .hidden_folders
                .push(folder_path.to_string());
        }
        self.config_store.save();
    }

    fn process_settings_ipc(&mut self) {
        let msgs: Vec<String> = if let Ok(mut q) = self.settings_ipc_queue.lock() {
            q.drain(..).collect()
        } else {
            return;
        };

        for raw in msgs {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
            let method = v.get("method").and_then(|x| x.as_str()).unwrap_or("");
            let args = v
                .get("args")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();

            let owner = self
                .settings_win
                .as_ref()
                .map(|s| s.hwnd)
                .unwrap_or_default();

            let resp_json: String = match method {
                "app:get-state" => {
                    let st = self.full_state_json();
                    if let Some(fp) = self.pending_focus_icon.take() {
                        if let Some(ref sw) = self.settings_win {
                            sw.focus_folder_icon(&fp);
                        }
                    }
                    st
                }
                "config:update" => {
                    if let Some(patch) = args.first() {
                        let prev_root = self.config_store.data.root_folder.clone();
                        let auto_start_changed = patch.get("autoStart").is_some();
                        self.config_store.apply_patch(patch);
                        if self.config_store.data.root_folder != prev_root {
                            self.reset_root_watcher();
                        }
                        if auto_start_changed {
                            set_auto_start(self.config_store.data.auto_start);
                        }
                        self.refresh_folders_and_ui();
                    }
                    self.full_state_json()
                }
                "dialog:pick-root-folder" => {
                    let chosen = pick_folders(
                        owner,
                        "选择收纳根目录（该目录下的所有子文件夹将固定到收纳条）",
                        false,
                    );
                    if let Some(first) = chosen.into_iter().next() {
                        self.config_store.data.root_folder = first;
                        self.config_store.save();
                        self.reset_root_watcher();
                        self.refresh_folders_and_ui();
                        self.full_state_json()
                    } else {
                        "null".to_string()
                    }
                }
                "dialog:pin-folder" => {
                    let chosen = pick_folders(owner, "选择要固定到收纳条的文件夹", true);
                    if !chosen.is_empty() {
                        for p in chosen {
                            self.pin_folder_path(&p);
                        }
                        self.refresh_folders_and_ui();
                        self.full_state_json()
                    } else {
                        "null".to_string()
                    }
                }
                "folder:pin-path" => {
                    if let Some(p) = args.first().and_then(|x| x.as_str()) {
                        self.pin_folder_path(p);
                        self.refresh_folders_and_ui();
                    }
                    self.full_state_json()
                }
                "folder:unpin" => {
                    if let Some(p) = args.first().and_then(|x| x.as_str()) {
                        self.unpin_folder(p, false);
                        self.refresh_folders_and_ui();
                    }
                    self.full_state_json()
                }
                "folder:reorder" => {
                    if let Some(arr) = args.first().and_then(|x| x.as_array()) {
                        self.config_store.data.folder_order = arr
                            .iter()
                            .filter_map(|x| x.as_str())
                            .map(normalize_path)
                            .collect();
                        self.config_store.save();
                        self.refresh_folders_and_ui();
                    }
                    self.full_state_json()
                }
                "folder:update-meta" => {
                    if let (Some(fp), Some(meta_patch)) = (
                        args.first().and_then(|x| x.as_str()),
                        args.get(1).and_then(|x| x.as_object()),
                    ) {
                        let norm = normalize_path(fp);
                        let entry = self
                            .config_store
                            .data
                            .folder_meta
                            .entry(norm)
                            .or_default();
                        if let Some(v) = meta_patch.get("label") {
                            entry.label = v.as_str().map(|s| s.to_string());
                        }
                        if let Some(v) = meta_patch.get("color") {
                            entry.color = v.as_str().map(|s| s.to_string());
                        }
                        if let Some(v) = meta_patch.get("emoji") {
                            entry.emoji = v.as_str().map(|s| s.to_string());
                        }
                        if let Some(v) = meta_patch.get("iconPreset") {
                            entry.icon_preset = v.as_str().map(|s| s.to_string());
                        }
                        if let Some(v) = meta_patch.get("customIcon") {
                            entry.custom_icon = v.as_str().map(|s| s.to_string());
                        }
                        self.config_store.save();
                        self.refresh_folders_and_ui();
                    }
                    self.full_state_json()
                }
                "dialog:pick-custom-icon" => {
                    if let Some(fp) = args.first().and_then(|x| x.as_str()) {
                        if let Some(data_url) = pick_custom_icon_data_url(owner) {
                            let norm = normalize_path(fp);
                            let entry = self
                                .config_store
                                .data
                                .folder_meta
                                .entry(norm)
                                .or_default();
                            entry.custom_icon = Some(data_url);
                            self.config_store.save();
                            self.refresh_folders_and_ui();
                            self.full_state_json()
                        } else {
                            "null".to_string()
                        }
                    } else {
                        "null".to_string()
                    }
                }
                "app:refresh" => {
                    self.icons.clear_shell_cache();
                    self.refresh_folders_and_ui();
                    self.full_state_json()
                }
                "app:check-update" => {
                    self.start_check_update();
                    "true".to_string()
                }
                "app:install-update" => {
                    if let Some(url) = args.first().and_then(|x| x.as_str()) {
                        let size = args.get(1).and_then(|x| x.as_u64()).unwrap_or(0);
                        self.start_install_update(url.to_string(), size);
                    }
                    "true".to_string()
                }
                "app:open-url" => {
                    if let Some(url) = args.first().and_then(|x| x.as_str()) {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            open_path(url);
                        }
                    }
                    "true".to_string()
                }
                _ => "null".to_string(),
            };

            if let Some(ref sw) = self.settings_win {
                sw.resolve_ipc(id, &resp_json);
            }
        }
    }

    fn emit_update_progress(&self, p: &UpdateProgress) {
        if let Some(ref sw) = self.settings_win {
            if let Ok(json) = serde_json::to_string(p) {
                sw.push_update_status(&json);
            }
        }
    }

    fn start_check_update(&mut self) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.emit_update_progress(&UpdateProgress::Checking);
        let queue = self.update_queue.clone();
        let hwnd_raw = self.msg_hwnd.0 as usize;
        let _ = std::thread::Builder::new()
            .name("update-check".to_string())
            .spawn(move || {
                let msg = match check_latest_release() {
                    Ok(info) if info.has_update => UpdateProgress::Available { info },
                    Ok(info) => UpdateProgress::UpToDate {
                        current_version: info.current_version,
                        latest_version: info.latest_version,
                    },
                    Err(message) => UpdateProgress::Error { message },
                };
                if let Ok(mut q) = queue.lock() {
                    q.push(UpdateWorkerMsg::Progress(msg));
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_UPDATE_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    fn start_install_update(&mut self, download_url: String, asset_size: u64) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.emit_update_progress(&UpdateProgress::Downloading {
            downloaded: 0,
            total: asset_size,
            percent: 0,
        });
        let queue = self.update_queue.clone();
        let hwnd_raw = self.msg_hwnd.0 as usize;
        let _ = std::thread::Builder::new()
            .name("update-download".to_string())
            .spawn(move || {
                let push = |m: UpdateWorkerMsg| {
                    if let Ok(mut q) = queue.lock() {
                        q.push(m);
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_UPDATE_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                };
                match download_update_to_staged(&download_url, asset_size, |dl, tot, pct| {
                    push(UpdateWorkerMsg::Progress(UpdateProgress::Downloading {
                        downloaded: dl,
                        total: tot,
                        percent: pct,
                    }));
                }) {
                    Ok(staged) => push(UpdateWorkerMsg::ReadyToRestart(staged)),
                    Err(message) => push(UpdateWorkerMsg::Progress(UpdateProgress::Error { message })),
                }
            });
    }

    fn process_update_events(&mut self) {
        let msgs: Vec<UpdateWorkerMsg> = if let Ok(mut q) = self.update_queue.lock() {
            q.drain(..).collect()
        } else {
            return;
        };
        for m in msgs {
            match m {
                UpdateWorkerMsg::Progress(p) => {
                    if !matches!(p, UpdateProgress::Checking | UpdateProgress::Downloading { .. } | UpdateProgress::Installing) {
                        self.update_busy = false;
                    }
                    self.emit_update_progress(&p);
                }
                UpdateWorkerMsg::ReadyToRestart(staged) => {
                    self.emit_update_progress(&UpdateProgress::Installing);
                    match replace_current_exe(&staged) {
                        Ok(new_exe) => {
                            self.restart_exe_after_quit = Some(new_exe);
                            self.prepare_quit();
                            unsafe {
                                PostQuitMessage(0);
                            }
                            return;
                        }
                        Err(message) => {
                            self.update_busy = false;
                            self.emit_update_progress(&UpdateProgress::Error { message });
                        }
                    }
                }
            }
        }
    }

    fn prepare_quit(&mut self) {
        // 1. Stop global hooks first so no background thread touches dock/taskbar during teardown
        stop_hooks();
        // 2. Kill timers and close secondary windows
        self.stop_anim_timer();
        self.cancel_open_timer();
        self.cancel_close_timer();
        unsafe {
            let _ = KillTimer(self.msg_hwnd, TIMER_PINNED_IDLE);
            let _ = KillTimer(self.msg_hwnd, TIMER_WATCHDOG);
        }
        self.flyout.hide_immediately();
        self.settings_win = None;
        // 3. Detach DockWindow from Shell_TrayWnd and destroy it while our message queue is still active
        self.dock.cleanup();
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..16 {
                if !PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // 4. Remove tray icon cleanly after detaching from Shell_TrayWnd
        self.tray.remove_from_shell();
    }

    fn ensure_dock_alive(&mut self) -> bool {
        let dock_alive = unsafe { IsWindow(self.dock.hwnd).as_bool() };
        if !dock_alive {
            if let Ok(new_dock) = DockWindow::create(&self.ctx, &self.config_store.data) {
                self.dock = new_dock;
                self.dock.set_folders(self.folders.clone());
                hooks::set_watched_dock(self.dock.hwnd);
                self.dock.sync_parent(&self.config_store.data);
                self.dock
                    .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
                if self.dock.visible {
                    self.dock.show();
                }
                return true;
            }
        }
        false
    }

    fn handle_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        if self.wm_taskbar_created != 0 && msg == self.wm_taskbar_created {
            self.tray.add_to_shell();
            self.ensure_dock_alive();
            self.dock.sync_parent(&self.config_store.data);
            self.dock
                .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
            if self.dock.visible {
                self.dock.show();
            }
            return true;
        }
        match msg {
            WM_ACTIVATE_INSTANCE => {
                self.tray.add_to_shell();
                self.ensure_dock_alive();
                self.dock.sync_parent(&self.config_store.data);
                self.dock
                    .relayout_and_render(&self.ctx, &mut self.icons, &self.config_store.data);
                self.dock.show();
                self.open_settings(None);
                return true;
            }
            WM_TRAY_CALLBACK => {
                let ev = lparam.0 as u32;
                if ev == WM_RBUTTONUP {
                    let cmd = self.tray.show_menu(self.dock.visible);
                    match cmd {
                        CMD_TRAY_TOGGLE_DOCK => {
                            if self.dock.visible {
                                self.hide_flyout();
                                self.dock.hide();
                            } else {
                                self.dock.relayout_and_render(
                                    &self.ctx,
                                    &mut self.icons,
                                    &self.config_store.data,
                                );
                                self.dock.show();
                            }
                        }
                        CMD_TRAY_REFRESH => {
                            self.icons.clear_shell_cache();
                            self.refresh_folders_and_ui();
                        }
                        CMD_TRAY_SETTINGS => self.open_settings(None),
                        CMD_TRAY_QUIT => {
                            self.prepare_quit();
                            unsafe {
                                PostQuitMessage(0);
                            }
                        }
                        _ => {}
                    }
                } else if ev == WM_LBUTTONUP {
                    self.ensure_dock_alive();
                    self.dock.sync_parent(&self.config_store.data);
                    self.dock.relayout_and_render(
                        &self.ctx,
                        &mut self.icons,
                        &self.config_store.data,
                    );
                    self.dock.show();
                }
                return true;
            }
            WM_ROOT_CHANGED => {
                self.refresh_folders_and_ui();
                return true;
            }
            WM_ICON_READY => {
                if self.flyout.visible {
                    self.flyout
                        .render_frame(&self.ctx, &mut self.icons, &self.config_store.data);
                }
                return true;
            }
            WM_FLYOUT_DIRTY => {
                self.drain_flyout_events();
                return true;
            }
            WM_DOCK_DIRTY => {
                self.drain_dock_events();
                self.ensure_anim_timer();
                return true;
            }
            WM_FILES_MOVED => {
                if self.flyout.visible {
                    self.flyout
                        .refresh_all_columns(&self.ctx, &self.config_store.data);
                    self.flyout
                        .render_frame(&self.ctx, &mut self.icons, &self.config_store.data);
                }
                return true;
            }
            WM_GLOBAL_MOUSEDOWN => {
                if self.flyout.visible && !self.flyout.is_dragging() && !self.is_external_dragging {
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let in_dock = self.dock.screen_bounds.contains(x, y, 6);
                    let in_cap = self.flyout.contains_screen_point(x, y, 8);
                    if !in_dock && !in_cap {
                        self.is_mouse_in_dock = false;
                        self.dock.clear_hover();
                        self.hide_flyout();
                    }
                }
                return true;
            }
            WM_FG_STATE_CHANGED => {
                let is_fs = wparam.0 as u32 == ForegroundState::Fullscreen as u32;
                // Embedded dock is a child of Shell_TrayWnd (Windows already hides the taskbar in true fullscreen).
                // Never make an embedded dock click-through, otherwise visible icons stop responding to hover.
                let want_click_through = is_fs && !self.dock.embedded;
                if want_click_through && !self.was_fullscreen {
                    self.was_fullscreen = true;
                    self.dock.set_click_through(true);
                    if self.flyout.visible {
                        self.hide_flyout();
                    }
                } else if !want_click_through && self.was_fullscreen {
                    self.was_fullscreen = false;
                    self.dock.set_click_through(false);
                }
                return true;
            }
            WM_SETTINGS_IPC => {
                self.process_settings_ipc();
                return true;
            }
            WM_SETTINGS_RESIZED => {
                if let Some(ref sw) = self.settings_win {
                    sw.sync_size();
                }
                return true;
            }
            WM_SETTINGS_CLOSED => {
                self.settings_win = None;
                return true;
            }
            WM_UPDATE_EVENT => {
                self.process_update_events();
                return true;
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                self.ensure_dock_alive();
                self.refresh_folders_and_ui();
                return true;
            }
            WM_TIMER => {
                match wparam.0 {
                    TIMER_ANIM => {
                        let dock_still = if self.dock.is_animating() {
                            self.dock.tick_animation(
                                &self.ctx,
                                &mut self.icons,
                                &self.config_store.data,
                            )
                        } else {
                            false
                        };
                        let flyout_still = if self.flyout.is_animating() {
                            self.flyout.tick_animation(
                                &self.ctx,
                                &mut self.icons,
                                &self.config_store.data,
                            )
                        } else {
                            false
                        };
                        if !dock_still && !flyout_still {
                            self.stop_anim_timer();
                        }
                    }
                    TIMER_HOVER_OPEN => {
                        unsafe {
                            let _ = KillTimer(self.msg_hwnd, TIMER_HOVER_OPEN);
                        }
                        if let Some(ph) = self.pending_hover.take() {
                            if self.is_mouse_in_dock
                                && !self.flyout.pinned
                                && get_foreground_state() != ForegroundState::Launcher
                            {
                                self.show_flyout_for_index(ph.index, ph.anchor, false, false);
                            }
                        }
                    }
                    TIMER_HOVER_CLOSE => {
                        unsafe {
                            let _ = KillTimer(self.msg_hwnd, TIMER_HOVER_CLOSE);
                        }
                        if !self.flyout.pinned && !self.flyout.is_dragging() && !self.is_external_dragging {
                            let mut pt = POINT::default();
                            unsafe {
                                let _ = GetCursorPos(&mut pt);
                            }
                            let in_dock = self.dock.screen_bounds.contains(pt.x, pt.y, 6);
                            let in_cap = self.flyout.contains_screen_point(pt.x, pt.y, 8);
                            if !in_dock && !in_cap {
                                self.hide_flyout();
                            }
                        }
                    }
                    TIMER_PINNED_IDLE => {
                        unsafe {
                            let _ = KillTimer(self.msg_hwnd, TIMER_PINNED_IDLE);
                        }
                        if self.flyout.pinned {
                            self.hide_flyout();
                        }
                    }
                    TIMER_WATCHDOG => {
                        if self.ensure_dock_alive() {
                            self.tray.add_to_shell();
                        } else if self.dock.visible {
                            hooks::raise_if_below_taskbar(self.dock.hwnd);
                        }
                    }
                    _ => {}
                }
                return true;
            }
            _ => {}
        }
        false
    }
}

fn main() {
    cleanup_old_exe();
    let mutex = unsafe {
        let mutex_name = wide_null("Local\\TrayDock_Rust_SingleInstance_Mutex");
        let h = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(handle) = h {
                let _ = CloseHandle(handle);
            }
            let cls = wide_null("TrayDockMsgHost");
            if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_ACTIVATE_INSTANCE, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
        let _ = OleInitialize(None);
        h
    };

    let msg_hwnd = create_message_window();
    MAIN_MSG_HWND.store(msg_hwnd.0 as isize, Ordering::Relaxed);

    let Ok(mut app) = AppController::new(msg_hwnd) else {
        unsafe {
            if let Ok(handle) = mutex {
                let _ = CloseHandle(handle);
            }
            OleUninitialize();
        }
        return;
    };

    unsafe {
        SetWindowLongPtrW(msg_hwnd, GWLP_USERDATA, &mut *app as *mut AppController as isize);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            app.drain_dock_events();
            if !app.flyout.pending_events.is_empty() {
                app.drain_flyout_events();
            }
        }
        SetWindowLongPtrW(msg_hwnd, GWLP_USERDATA, 0);
        let restart_exe = app.restart_exe_after_quit.take();
        app.prepare_quit();
        drop(app);
        let _ = DestroyWindow(msg_hwnd);
        OleUninitialize();
        if let Ok(handle) = mutex {
            let _ = CloseHandle(handle);
        }
        if let Some(exe) = restart_exe {
            let _ = Command::new(&exe).spawn();
        }
    }
    std::process::exit(0);
}

fn create_message_window() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = wide_null("TrayDockMsgHost");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(msg_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .unwrap_or_default()
    }
}

unsafe extern "system" fn msg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
    if !ptr.is_null() {
        let app = &mut *ptr;
        if app.handle_message(msg, wparam, lparam) {
            return LRESULT(0);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
