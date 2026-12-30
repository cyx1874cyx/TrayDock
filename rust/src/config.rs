use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedFolder {
    pub path: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderMeta {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub icon_preset: Option<String>,
    #[serde(default)]
    pub custom_icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub root_folder: String,
    pub pinned_folders: Vec<PinnedFolder>,
    pub hidden_folders: Vec<String>,
    pub folder_order: Vec<String>,
    pub flyout_item_order: HashMap<String, Vec<String>>,
    pub folder_meta: HashMap<String, FolderMeta>,
    pub dock_edge: String,
    pub dock_offset: Option<i32>,
    pub dock_gap: i32,
    pub embed_in_taskbar: bool,
    pub max_visible_icons: i32,
    pub dock_icon_size: String,
    pub dock_icon_gap: i32,
    pub dock_wave_animation: bool,
    pub dock_expand_hit_area: bool,
    pub dock_style: String,
    pub always_on_top: bool,
    pub hover_open_delay: u32,
    pub hover_close_delay: u32,
    pub opacity: f32,
    pub native_acrylic: bool,
    pub accent_color: String,
    pub item_size: String,
    pub show_flyout_title: bool,
    pub show_flyout_actions: bool,
    pub flyout_max_visible_items: i32,
    pub flyout_position: String,
    pub flyout_offset_x: i32,
    pub flyout_offset_y: i32,
    pub show_hidden_files: bool,
    pub hide_shortcut_ext: bool,
    pub hide_all_ext: bool,
    pub close_after_launch: bool,
    pub auto_start: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            root_folder: String::new(),
            pinned_folders: Vec::new(),
            hidden_folders: Vec::new(),
            folder_order: Vec::new(),
            flyout_item_order: HashMap::new(),
            folder_meta: HashMap::new(),
            dock_edge: "auto".to_string(),
            dock_offset: None,
            dock_gap: 6,
            embed_in_taskbar: true,
            max_visible_icons: 0,
            dock_icon_size: "normal".to_string(),
            dock_icon_gap: 3,
            dock_wave_animation: true,
            dock_expand_hit_area: true,
            dock_style: "icon-only".to_string(),
            always_on_top: true,
            hover_open_delay: 70,
            hover_close_delay: 260,
            opacity: 0.86,
            native_acrylic: false,
            accent_color: "#38bdf8".to_string(),
            item_size: "normal".to_string(),
            show_flyout_title: true,
            show_flyout_actions: true,
            flyout_max_visible_items: 0,
            flyout_position: "center".to_string(),
            flyout_offset_x: 0,
            flyout_offset_y: 0,
            show_hidden_files: false,
            hide_shortcut_ext: true,
            hide_all_ext: false,
            close_after_launch: true,
            auto_start: false,
        }
    }
}

pub struct ConfigStore {
    pub path: PathBuf,
    pub data: AppConfig,
}

impl ConfigStore {
    pub fn load() -> Self {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        let path = Path::new(&appdata)
            .join("traydock-menu")
            .join("traydock-config.json");
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppConfig>(&raw).ok())
            .unwrap_or_default();
        Self { path, data }
    }

    pub fn save(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.data) {
            let _ = fs::write(&self.path, json);
        }
    }

    /// Merge a JSON object patch from the Settings WebView into AppConfig.
    pub fn apply_patch(&mut self, patch: &serde_json::Value) {
        let Ok(mut current) = serde_json::to_value(&self.data) else {
            return;
        };
        if let (Some(dst), Some(src)) = (current.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        if let Ok(next) = serde_json::from_value::<AppConfig>(current) {
            self.data = next;
            self.save();
        }
    }
}

pub fn set_auto_start(enable: bool) {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "TrayDock\0".encode_utf16().collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"\0", exe.to_string_lossy());
                    let wide: Vec<u16> = cmd.encode_utf16().collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * 2,
                    );
                    let _ = RegSetValueExW(
                        hkey,
                        PCWSTR(value_name.as_ptr()),
                        0,
                        REG_SZ,
                        Some(bytes),
                    );
                }
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}
