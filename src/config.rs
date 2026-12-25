use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// 与旧版 settings.json 完全兼容的设置结构（serde camelCase）。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub hotkey_modifiers: Vec<String>,
    pub hotkey_key: String,
    pub max_items: i64,
    pub max_days: i64,
    pub theme: String,
    pub language: String,
    pub auto_paste: bool,
    pub hide_on_paste: bool,
    pub paste_trigger: String,
    pub window_position: String,
    pub scroll_top_on_show: bool,
    pub reset_filter_on_show: bool,
    pub clear_search_on_show: bool,
    pub silent_start: bool,
    pub show_tray_icon: bool,
    /// 旧版「显示任务栏图标」开关。主窗口现在始终不进任务栏，此字段仅为兼容
    /// 旧 settings.json 保留，不再有任何效果。
    pub show_taskbar_icon: bool,
    pub tray_icon_style: String,
    pub auto_start: bool,
    pub tab_hotkeys_enabled: bool,
    pub cmd_q_behavior: String,
    pub cmd_q_confirm_window: i64,
    pub emoji_enabled: bool,
    pub extended_emoji: bool,
    /// Windows 11 Mica 云母材质桌面背景（Windows-only）。
    pub mica_enabled: bool,
    /// Mica 透明层强度（0–100，默认 20；越高越透出原生云母，越低背景越实）。
    pub mica_strength: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey_modifiers: vec!["alt".into()],
            hotkey_key: "`".into(),
            max_items: 1000,
            max_days: 30,
            theme: "dark".into(),
            language: "zh".into(),
            auto_paste: true,
            hide_on_paste: true,
            paste_trigger: "double".into(),
            window_position: "center".into(),
            scroll_top_on_show: true,
            reset_filter_on_show: true,
            clear_search_on_show: true,
            silent_start: false,
            show_tray_icon: true,
            show_taskbar_icon: false,
            tray_icon_style: "color".into(),
            auto_start: false,
            tab_hotkeys_enabled: true,
            cmd_q_behavior: "default".into(),
            cmd_q_confirm_window: 1500,
            emoji_enabled: true,
            extended_emoji: false,
            mica_enabled: false,
            mica_strength: 20,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        match fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str::<Settings>(&s) {
                Ok(mut v) => {
                    if v.paste_trigger.is_empty() {
                        v.paste_trigger = "double".into();
                    }
                    if v.cmd_q_behavior.is_empty() {
                        v.cmd_q_behavior = "default".into();
                    }
                    if v.cmd_q_confirm_window <= 0 {
                        v.cmd_q_confirm_window = 1500;
                    }
                    v.mica_strength = v.mica_strength.clamp(0, 100);
                    v
                }
                Err(e) => {
                    eprintln!("settings parse error: {e}");
                    Settings::default()
                }
            },
            Err(_) => Settings::default(),
        }
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let s = serde_json::to_string_pretty(self)?;
        fs::write(path, s)?;
        Ok(())
    }
    pub fn is_dark(&self) -> bool {
        self.theme != "light"
    }
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub db: PathBuf,
    pub images: PathBuf,
    pub key: PathBuf,
    pub settings: PathBuf,
    pub thumbs: PathBuf,
}

impl Paths {
    pub fn from_root(root: PathBuf) -> Self {
        Self {
            db: root.join("arpeggio.db"),
            images: root.join("images"),
            key: root.join("key.hex"),
            settings: root.join("settings.json"),
            thumbs: root.join("thumbs"),
            root,
        }
    }
    pub fn resolve() -> Self {
        if let Ok(custom) = std::env::var("ARPEGGIO_DATA_DIR") {
            if !custom.is_empty() {
                let p = Self::from_root(PathBuf::from(custom));
                p.ensure();
                return p;
            }
        }
        let dev = std::env::var("ARPEGGIO_DEV")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        let name = if dev { "Arpeggio-dev" } else { "Arpeggio" };
        let p = Self::from_root(base.join(name));
        p.ensure();
        p
    }
    pub fn ensure(&self) {
        let _ = fs::create_dir_all(&self.root);
        let _ = fs::create_dir_all(&self.images);
        let _ = fs::create_dir_all(&self.thumbs);
    }
}
