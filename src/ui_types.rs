use crate::config::{AppConfig, HistoryEntry, HoldKey, ToggleShortcut};

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub config: AppConfig,
    pub available_langs: Vec<String>,
    pub installed_models: Vec<String>,
    pub input_devices: Vec<String>,
    pub history: Vec<HistoryEntry>,
    pub accessibility_ok: bool,
    pub is_recording: bool,
    pub is_processing: bool,
    pub engine_status: String,
    pub downloading_model: Option<(String, String, f32)>,
}

#[derive(Clone, Debug)]
pub enum UiEvent {
    Snapshot(UiSnapshot),
    HudShow {
        status: String,
        language: String,
        hint: String,
        play_sound: bool,
    },
    HudUpdate {
        text: String,
        language: String,
        status: Option<String>,
    },
    HudProcessing {
        status: String,
    },
    HudHide,
    DictationFinished {
        text: String,
        auto_paste: bool,
        restore_clipboard: bool,
        play_sound: bool,
    },
    ErrorBanner(String),
}

#[derive(Clone, Debug)]
pub enum UiCommand {
    ToggleDictation,
    SelectLanguage(String),
    SelectModel(String),
    DownloadModel(String),
    DeleteModel(String),
    SelectMic(Option<String>),
    SetToggleShortcut(ToggleShortcut),
    SetHoldKey(HoldKey),
    SetAutoPaste(bool),
    SetRestoreClipboard(bool),
    SetParagraphing(bool),
    SetPlaySounds(bool),
    CopyHistory(usize),
    ClearHistory,
    RefreshPermissions,
    PromptAccessibility,
    OpenModelsDir,
}
