use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToggleShortcut {
    OptionSpace,
    ControlSpace,
    CommandShiftSpace,
    Disabled,
}

impl ToggleShortcut {
    pub fn label(&self) -> &'static str {
        #[cfg(target_os = "windows")]
        {
            match self {
                Self::OptionSpace => "Alt + Space",
                Self::ControlSpace => "Ctrl + Space",
                Self::CommandShiftSpace => "Ctrl + Shift + Space",
                Self::Disabled => "Disabled",
            }
        }
        #[cfg(not(target_os = "windows"))]
        match self {
            Self::OptionSpace => "⌥ Space (Option + Space)",
            Self::ControlSpace => "⌃ Space (Control + Space)",
            Self::CommandShiftSpace => "⌘⇧ Space (Cmd + Shift + Space)",
            Self::Disabled => "Disabled",
        }
    }

    pub fn all() -> &'static [ToggleShortcut] {
        &[
            Self::OptionSpace,
            Self::ControlSpace,
            Self::CommandShiftSpace,
            Self::Disabled,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldKey {
    RightOption,
    RightCommand,
    FnKey,
    Disabled,
}

impl HoldKey {
    pub fn label(&self) -> &'static str {
        #[cfg(target_os = "windows")]
        {
            match self {
                Self::RightOption => "Right Alt",
                Self::RightCommand => "Right Ctrl",
                Self::FnKey => "Right Shift",
                Self::Disabled => "Disabled",
            }
        }
        #[cfg(not(target_os = "windows"))]
        match self {
            Self::RightOption => "Right ⌥ (Option)",
            Self::RightCommand => "Right ⌘ (Command)",
            Self::FnKey => "Fn / 🌐 Globe",
            Self::Disabled => "Disabled",
        }
    }

    pub fn all() -> &'static [HoldKey] {
        &[
            Self::RightOption,
            Self::RightCommand,
            Self::FnKey,
            Self::Disabled,
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub active_model: String,
    pub selected_language: String, // "auto" or language code like "ru", "en", "uk"
    pub toggle_shortcut: ToggleShortcut,
    pub hold_key: HoldKey,
    pub auto_paste: bool,
    pub restore_clipboard: bool,
    pub use_paragraphing: bool,
    pub play_sounds: bool,
    pub input_device: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_model: "en-ru-uk".to_string(),
            selected_language: "ru".to_string(),
            toggle_shortcut: ToggleShortcut::OptionSpace,
            hold_key: HoldKey::RightOption,
            auto_paste: true,
            restore_clipboard: false,
            use_paragraphing: true,
            play_sounds: true,
            input_device: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub timestamp: u64,
    pub language: String,
    pub text: String,
}

pub fn app_support_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("TinyWhisper");
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(profile)
                .join("AppData")
                .join("Roaming")
                .join("TinyWhisper");
        }
        return std::env::temp_dir().join("TinyWhisper");
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        return home
            .join("Library")
            .join("Application Support")
            .join("TinyWhisper");
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("tinywhisper");
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        home.join(".local").join("share").join("tinywhisper")
    }
}

pub fn models_dir() -> PathBuf {
    app_support_dir().join("models")
}

pub fn config_path() -> PathBuf {
    app_support_dir().join("config.json")
}

pub fn history_path() -> PathBuf {
    app_support_dir().join("history.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let data = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write config: {e}"))
}

pub fn load_history() -> Vec<HistoryEntry> {
    let path = history_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn append_history(entry: HistoryEntry) -> Vec<HistoryEntry> {
    let mut items = load_history();
    items.insert(0, entry);
    items.truncate(30);
    let path = history_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(data) = serde_json::to_string_pretty(&items) {
        let _ = fs::write(path, data);
    }
    items
}
