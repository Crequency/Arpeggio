use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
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

fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn log_settings_error(msg: &str) {
    crate::logging::error(msg);
    eprintln!("{msg}");
}

fn write_corrupt_backup(path: &Path, raw: &[u8]) -> std::io::Result<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    for attempt in 0u32..100 {
        let suffix = if attempt == 0 {
            format!(".corrupt-{stamp}")
        } else {
            format!(".corrupt-{stamp}-{attempt}")
        };
        let candidate = path_with_suffix(path, &suffix);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                let write_result = file.write_all(raw).and_then(|_| file.sync_all());
                if let Err(e) = write_result {
                    drop(file);
                    let _ = fs::remove_file(&candidate);
                    return Err(e);
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a unique corrupt-settings backup path",
    ))
}

fn temp_save_path(path: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    path_with_suffix(path, &format!(".tmp-{}-{nanos}", std::process::id()))
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let raw = match fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
            Err(e) => {
                log_settings_error(&format!(
                    "settings read error ({}): {e}; leaving the existing file untouched",
                    path.display()
                ));
                return Settings::default();
            }
        };
        match serde_json::from_slice::<Settings>(&raw) {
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
                // Keep persisted limits in the same range as the settings UI
                // (commit_setting_number clamps to 0..=100000). This also keeps
                // chrono::TimeDelta math in storage::Repo::prune within range.
                v.max_items = v.max_items.clamp(0, 100_000);
                v.max_days = v.max_days.clamp(0, 100_000);
                v
            }
            Err(e) => {
                log_settings_error(&format!(
                    "settings parse error ({}): {e}; preserving a .corrupt backup and using defaults",
                    path.display()
                ));
                match write_corrupt_backup(path, &raw) {
                    Ok(backup) => log_settings_error(&format!(
                        "settings corrupt backup written to {}",
                        backup.display()
                    )),
                    Err(be) => log_settings_error(&format!(
                        "settings corrupt backup failed for {}: {be}",
                        path.display()
                    )),
                }
                Settings::default()
            }
        }
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let s = serde_json::to_string_pretty(self)?;
        let tmp = temp_save_path(path);
        let result = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            file.write_all(s.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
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
        if let Some(custom) = std::env::var_os("ARPEGGIO_DATA_DIR") {
            if !custom.is_empty() {
                let p = Self::from_root(PathBuf::from(custom));
                p.ensure();
                return p;
            }
        }
        let dev = std::env::var_os("ARPEGGIO_DEV")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        let name = if dev { "Arpeggio-dev" } else { "Arpeggio" };
        let p = Self::from_root(base.join(name));
        p.ensure();
        p
    }
    pub fn ensure(&self) {
        for dir in [&self.root, &self.images, &self.thumbs] {
            if let Err(e) = fs::create_dir_all(dir) {
                log_settings_error(&format!(
                    "config: create data directory {} failed: {e}",
                    dir.display()
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arpeggio-config-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn corrupt_backups(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("settings.json.corrupt-"))
            .collect()
    }

    #[test]
    fn load_clamps_max_items_and_max_days_to_ui_range() {
        let dir = temp_dir("clamp");
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"maxItems":-7,"maxDays":999999999999999999}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.max_items, 0);
        assert_eq!(s.max_days, 100_000);
        assert_eq!(corrupt_backups(&dir).len(), 0);

        fs::write(&path, r#"{"maxItems":9223372036854775807,"maxDays":-30}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.max_items, 100_000);
        assert_eq!(s.max_days, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_keeps_defaults_for_missing_limit_fields() {
        let dir = temp_dir("defaults");
        let path = dir.join("settings.json");
        fs::write(&path, "{}").unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.max_items, 1000);
        assert_eq!(s.max_days, 30);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_are_backed_up_and_left_untouched() {
        let dir = temp_dir("corrupt-json");
        let path = dir.join("settings.json");
        let original = "{ this is not valid json";
        fs::write(&path, original).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.max_items, Settings::default().max_items);
        assert_eq!(s.max_days, Settings::default().max_days);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let backups = corrupt_backups(&dir);
        assert_eq!(backups.len(), 1, "backups={backups:?}");
        assert_eq!(fs::read_to_string(dir.join(&backups[0])).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_utf8_settings_are_backed_up_byte_for_byte() {
        let dir = temp_dir("corrupt-utf8");
        let path = dir.join("settings.json");
        let original = [0xffu8, 0xfe, 0x00, 0x80];
        fs::write(&path, original).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.max_items, Settings::default().max_items);
        assert_eq!(s.max_days, Settings::default().max_days);
        assert_eq!(fs::read(&path).unwrap(), original);
        let backups = corrupt_backups(&dir);
        assert_eq!(backups.len(), 1, "backups={backups:?}");
        assert_eq!(fs::read(dir.join(&backups[0])).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_is_atomic_and_roundtrips_over_an_existing_file() {
        let dir = temp_dir("save");
        let path = dir.join("nested").join("settings.json");
        let mut s = Settings::default();
        s.max_items = 42;
        s.max_days = 7;
        s.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.max_items, 42);
        assert_eq!(loaded.max_days, 7);

        s.max_items = 43;
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).max_items, 43);
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
