#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod asr;
mod audio;
mod config;
mod models;
mod platform;
mod ui_types;

use crate::asr::{DictationStream, LoadedEngine};
use crate::audio::{AudioCapture, list_input_devices};
use crate::config::{
    AppConfig, HistoryEntry, HoldKey, ToggleShortcut, append_history, load_config, load_history,
    models_dir, save_config,
};
use crate::models::{
    are_support_files_installed, delete_model, ensure_model_and_support, find_spec,
    installed_model_ids, is_model_installed,
};
use crate::platform::hotkey::{
    HotkeyCommand, HotkeyHandle, HotkeySettings, is_accessibility_trusted, start_hotkey_listener,
};
use crate::platform::paste::copy_to_clipboard;
use crate::platform::ui::run_app;
use crate::ui_types::{UiCommand, UiEvent, UiSnapshot};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

enum ControllerMsg {
    Hotkey(HotkeyCommand),
    Ui(UiCommand),
    EngineLoaded {
        model_id: String,
        result: Result<LoadedEngine, String>,
    },
    DownloadProgress {
        model_id: String,
        file: String,
        progress: f32,
    },
    DownloadDone {
        model_id: String,
        select_after: bool,
        result: Result<(), String>,
    },
    LiveText {
        text: String,
        language: String,
    },
    DictationDone {
        result: Result<(String, String), String>,
    },
}

struct ActiveRecording {
    _capture: AudioCapture,
    _audio_tx: Sender<Vec<f32>>,
    cancel_flag: Arc<AtomicBool>,
}

fn main() {
    let cfg = load_config();
    let history = load_history();
    let rms_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let recording_active = Arc::new(AtomicBool::new(false));

    let (ui_cmd_tx, ui_cmd_rx) = mpsc::channel::<UiCommand>();
    let (ui_ev_tx, ui_ev_rx) = mpsc::channel::<UiEvent>();
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<ControllerMsg>();

    // Forward UiCommand -> ControllerMsg
    {
        let tx = ctrl_tx.clone();
        std::thread::Builder::new()
            .name("tinywhisper-ui-bridge".to_string())
            .spawn(move || {
                while let Ok(cmd) = ui_cmd_rx.recv() {
                    if tx.send(ControllerMsg::Ui(cmd)).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn ui bridge");
    }

    let initial_langs = find_spec(&cfg.active_model)
        .map(|s| s.languages.iter().map(|l| l.to_string()).collect())
        .unwrap_or_else(|| vec!["en".to_string(), "ru".to_string(), "uk".to_string()]);

    let ax_ok = is_accessibility_trusted(false);
    let initial_snapshot = UiSnapshot {
        config: cfg.clone(),
        available_langs: initial_langs,
        installed_models: installed_model_ids(),
        input_devices: list_input_devices(),
        history: history.clone(),
        accessibility_ok: ax_ok,
        is_recording: false,
        is_processing: false,
        engine_status: "Starting…".to_string(),
        downloading_model: None,
    };

    let ctrl_rms = Arc::clone(&rms_bits);
    let ctrl_rec = Arc::clone(&recording_active);
    let ctrl_tx_clone = ctrl_tx.clone();
    std::thread::Builder::new()
        .name("tinywhisper-controller".to_string())
        .spawn(move || {
            run_controller(
                cfg,
                history,
                ctrl_rms,
                ctrl_rec,
                ctrl_tx_clone,
                ctrl_rx,
                ui_ev_tx,
            );
        })
        .expect("spawn controller");

    run_app(initial_snapshot, rms_bits, ui_cmd_tx, ui_ev_rx);
}

fn run_controller(
    mut cfg: AppConfig,
    mut history: Vec<HistoryEntry>,
    rms_bits: Arc<AtomicU32>,
    recording_active: Arc<AtomicBool>,
    ctrl_tx: Sender<ControllerMsg>,
    ctrl_rx: Receiver<ControllerMsg>,
    ui_tx: Sender<UiEvent>,
) {
    let mut engine: Option<Arc<Mutex<LoadedEngine>>> = None;
    let mut active_rec: Option<ActiveRecording> = None;
    let mut is_processing = false;
    let mut downloading: Option<(String, String, f32)> = None;
    let mut engine_status;
    let mut hotkey_handle: Option<HotkeyHandle> = None;
    let mut ax_ok = is_accessibility_trusted(false);

    try_start_hotkeys(&cfg, &recording_active, &ctrl_tx, &mut hotkey_handle, &mut ax_ok);

    // Ensure default en-ru-uk model is ready or downloaded in background on first launch.
    if is_model_installed(&cfg.active_model) && are_support_files_installed() {
        engine_status = "Loading model…".to_string();
        spawn_load_engine(cfg.active_model.clone(), cfg.use_paragraphing, ctrl_tx.clone());
    } else {
        let model_id = cfg.active_model.clone();
        downloading = Some((model_id.clone(), "Starting download…".to_string(), 0.0));
        engine_status = format!("Downloading {model_id}…");
        spawn_download(model_id, true, ctrl_tx.clone());
    }

    push_snapshot(
        &ui_tx,
        &cfg,
        &engine,
        &history,
        ax_ok,
        false,
        is_processing,
        &engine_status,
        &downloading,
    );

    // Poll accessibility periodically while not granted so granting in System Settings activates hotkeys automatically.
    loop {
        let msg = match ctrl_rx.recv_timeout(Duration::from_millis(if ax_ok { 5000 } else { 1500 })) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !ax_ok && is_accessibility_trusted(false) {
                    try_start_hotkeys(&cfg, &recording_active, &ctrl_tx, &mut hotkey_handle, &mut ax_ok);
                    push_snapshot(
                        &ui_tx,
                        &cfg,
                        &engine,
                        &history,
                        ax_ok,
                        active_rec.is_some(),
                        is_processing,
                        &engine_status,
                        &downloading,
                    );
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        match msg {
            ControllerMsg::Hotkey(cmd) => match cmd {
                HotkeyCommand::Toggle => {
                    if active_rec.is_some() {
                        stop_recording(&mut active_rec, &recording_active, &mut is_processing, &ui_tx);
                    } else if !is_processing {
                        start_recording(
                            &cfg,
                            &engine,
                            &mut active_rec,
                            &recording_active,
                            &rms_bits,
                            &ctrl_tx,
                            &ui_tx,
                        );
                    }
                }
                HotkeyCommand::HoldStart => {
                    if active_rec.is_none() && !is_processing {
                        start_recording(
                            &cfg,
                            &engine,
                            &mut active_rec,
                            &recording_active,
                            &rms_bits,
                            &ctrl_tx,
                            &ui_tx,
                        );
                    }
                }
                HotkeyCommand::HoldStop => {
                    if active_rec.is_some() {
                        stop_recording(&mut active_rec, &recording_active, &mut is_processing, &ui_tx);
                    }
                }
                HotkeyCommand::Cancel => {
                    if let Some(rec) = active_rec.take() {
                        rec.cancel_flag.store(true, Ordering::SeqCst);
                        recording_active.store(false, Ordering::SeqCst);
                        drop(rec);
                        let _ = ui_tx.send(UiEvent::HudHide);
                    }
                }
            },

            ControllerMsg::Ui(cmd) => match cmd {
                UiCommand::ToggleDictation => {
                    if active_rec.is_some() {
                        stop_recording(&mut active_rec, &recording_active, &mut is_processing, &ui_tx);
                    } else if !is_processing {
                        start_recording(
                            &cfg,
                            &engine,
                            &mut active_rec,
                            &recording_active,
                            &rms_bits,
                            &ctrl_tx,
                            &ui_tx,
                        );
                    }
                }
                UiCommand::SelectLanguage(lang) => {
                    cfg.selected_language = lang;
                    let _ = save_config(&cfg);
                }
                UiCommand::SelectModel(model_id) => {
                    if cfg.active_model != model_id || engine.is_none() {
                        cfg.active_model = model_id.clone();
                        let _ = save_config(&cfg);
                        if is_model_installed(&model_id) && are_support_files_installed() {
                            engine_status = format!("Loading {model_id}…");
                            spawn_load_engine(model_id, cfg.use_paragraphing, ctrl_tx.clone());
                        } else if downloading.is_none() {
                            downloading = Some((model_id.clone(), "Starting…".to_string(), 0.0));
                            engine_status = format!("Downloading {model_id}…");
                            spawn_download(model_id, true, ctrl_tx.clone());
                        }
                    }
                }
                UiCommand::DownloadModel(model_id) => {
                    if downloading.is_none() {
                        downloading = Some((model_id.clone(), "Starting…".to_string(), 0.0));
                        engine_status = format!("Downloading {model_id}…");
                        spawn_download(model_id, false, ctrl_tx.clone());
                    }
                }
                UiCommand::DeleteModel(model_id) => {
                    if model_id != cfg.active_model {
                        let _ = delete_model(&model_id);
                    }
                }
                UiCommand::SelectMic(dev) => {
                    cfg.input_device = dev;
                    let _ = save_config(&cfg);
                }
                UiCommand::SetToggleShortcut(t) => {
                    cfg.toggle_shortcut = t;
                    let _ = save_config(&cfg);
                    if let Some(ref h) = hotkey_handle {
                        h.update_settings(cfg.toggle_shortcut.clone(), cfg.hold_key.clone());
                    }
                }
                UiCommand::SetHoldKey(hk) => {
                    cfg.hold_key = hk;
                    let _ = save_config(&cfg);
                    if let Some(ref h) = hotkey_handle {
                        h.update_settings(cfg.toggle_shortcut.clone(), cfg.hold_key.clone());
                    }
                }
                UiCommand::SetAutoPaste(v) => {
                    cfg.auto_paste = v;
                    let _ = save_config(&cfg);
                }
                UiCommand::SetRestoreClipboard(v) => {
                    cfg.restore_clipboard = v;
                    let _ = save_config(&cfg);
                }
                UiCommand::SetParagraphing(v) => {
                    cfg.use_paragraphing = v;
                    let _ = save_config(&cfg);
                    if let Some(ref eng) = engine {
                        if let Ok(mut guard) = eng.lock() {
                            let _ = guard.set_paragraphing(v);
                        }
                    }
                }
                UiCommand::SetPlaySounds(v) => {
                    cfg.play_sounds = v;
                    let _ = save_config(&cfg);
                }
                UiCommand::CopyHistory(idx) => {
                    if let Some(entry) = history.get(idx) {
                        copy_to_clipboard(&entry.text);
                    }
                }
                UiCommand::ClearHistory => {
                    history.clear();
                    let _ = std::fs::remove_file(crate::config::history_path());
                }
                UiCommand::RefreshPermissions => {
                    try_start_hotkeys(&cfg, &recording_active, &ctrl_tx, &mut hotkey_handle, &mut ax_ok);
                }
                UiCommand::PromptAccessibility => {
                    platform::open_accessibility_settings();
                    try_start_hotkeys(&cfg, &recording_active, &ctrl_tx, &mut hotkey_handle, &mut ax_ok);
                }
                UiCommand::OpenModelsDir => {
                    platform::open_folder(&models_dir());
                }
            },

            ControllerMsg::EngineLoaded { model_id, result } => {
                match result {
                    Ok(loaded) => {
                        let langs = loaded.langs.clone();
                        if !cfg.selected_language.eq_ignore_ascii_case("auto")
                            && !langs.iter().any(|l| l.eq_ignore_ascii_case(&cfg.selected_language))
                        {
                            cfg.selected_language = "auto".to_string();
                            let _ = save_config(&cfg);
                        }
                        engine = Some(Arc::new(Mutex::new(loaded)));
                        engine_status = "Ready".to_string();
                        let _ = model_id;
                    }
                    Err(e) => {
                        engine_status = format!("Load error: {e}");
                        let _ = ui_tx.send(UiEvent::ErrorBanner(format!("Model load failed: {e}")));
                    }
                }
            }

            ControllerMsg::DownloadProgress {
                model_id,
                file,
                progress,
            } => {
                downloading = Some((model_id.clone(), file.clone(), progress));
                engine_status = format!("Downloading {model_id}… {:.0}%", progress * 100.0);
            }

            ControllerMsg::DownloadDone {
                model_id,
                select_after,
                result,
            } => {
                downloading = None;
                match result {
                    Ok(()) => {
                        if select_after || cfg.active_model == model_id {
                            cfg.active_model = model_id.clone();
                            let _ = save_config(&cfg);
                            engine_status = format!("Loading {model_id}…");
                            spawn_load_engine(model_id, cfg.use_paragraphing, ctrl_tx.clone());
                        } else {
                            engine_status = if engine.is_some() {
                                "Ready".to_string()
                            } else {
                                "Model downloaded".to_string()
                            };
                        }
                    }
                    Err(e) => {
                        engine_status = format!("Download failed: {e}");
                        let _ = ui_tx.send(UiEvent::ErrorBanner(format!("Download failed: {e}")));
                    }
                }
            }

            ControllerMsg::LiveText { text, language } => {
                if active_rec.is_some() {
                    let _ = ui_tx.send(UiEvent::HudUpdate {
                        text,
                        language,
                        status: None,
                    });
                }
            }

            ControllerMsg::DictationDone { result } => {
                is_processing = false;
                match result {
                    Ok((text, lang)) => {
                        if !text.is_empty() {
                            let ts = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            history = append_history(HistoryEntry {
                                timestamp: ts,
                                language: lang.clone(),
                                text: text.clone(),
                            });
                            let _ = ui_tx.send(UiEvent::DictationFinished {
                                text,
                                auto_paste: cfg.auto_paste,
                                restore_clipboard: cfg.restore_clipboard,
                                play_sound: cfg.play_sounds,
                            });
                        } else {
                            let _ = ui_tx.send(UiEvent::HudHide);
                        }
                    }
                    Err(e) => {
                        let _ = ui_tx.send(UiEvent::ErrorBanner(format!("ASR error: {e}")));
                    }
                }
            }
        }

        push_snapshot(
            &ui_tx,
            &cfg,
            &engine,
            &history,
            ax_ok,
            active_rec.is_some(),
            is_processing,
            &engine_status,
            &downloading,
        );
    }
}

fn try_start_hotkeys(
    cfg: &AppConfig,
    recording_active: &Arc<AtomicBool>,
    ctrl_tx: &Sender<ControllerMsg>,
    hotkey_handle: &mut Option<HotkeyHandle>,
    ax_ok: &mut bool,
) {
    *ax_ok = is_accessibility_trusted(false);
    if hotkey_handle.is_some() || !*ax_ok {
        return;
    }

    let (hk_tx, hk_rx) = mpsc::channel::<HotkeyCommand>();
    let settings = HotkeySettings {
        toggle: cfg.toggle_shortcut.clone(),
        hold: cfg.hold_key.clone(),
    };
    match start_hotkey_listener(settings, Arc::clone(recording_active), hk_tx) {
        Ok(handle) => {
            *hotkey_handle = Some(handle);
            let tx = ctrl_tx.clone();
            std::thread::Builder::new()
                .name("tinywhisper-hk-bridge".to_string())
                .spawn(move || {
                    while let Ok(cmd) = hk_rx.recv() {
                        if tx.send(ControllerMsg::Hotkey(cmd)).is_err() {
                            break;
                        }
                    }
                })
                .ok();
        }
        Err(_) => {
            *ax_ok = false;
        }
    }
}

fn start_recording(
    cfg: &AppConfig,
    engine: &Option<Arc<Mutex<LoadedEngine>>>,
    active_rec: &mut Option<ActiveRecording>,
    recording_active: &Arc<AtomicBool>,
    rms_bits: &Arc<AtomicU32>,
    ctrl_tx: &Sender<ControllerMsg>,
    ui_tx: &Sender<UiEvent>,
) {
    let Some(eng_arc) = engine.as_ref().map(Arc::clone) else {
        let _ = ui_tx.send(UiEvent::ErrorBanner(
            "Model is still loading or downloading…".to_string(),
        ));
        return;
    };

    let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let capture_active = Arc::new(AtomicBool::new(true));

    let capture = match AudioCapture::start(
        cfg.input_device.as_deref(),
        audio_tx.clone(),
        Arc::clone(rms_bits),
        capture_active,
    ) {
        Ok(c) => c,
        Err(e) => {
            let _ = ui_tx.send(UiEvent::ErrorBanner(format!("Microphone error: {e}")));
            return;
        }
    };

    recording_active.store(true, Ordering::SeqCst);
    *active_rec = Some(ActiveRecording {
        _capture: capture,
        _audio_tx: audio_tx,
        cancel_flag: Arc::clone(&cancel_flag),
    });

    let hint = format_hotkey_hint(&cfg.toggle_shortcut, &cfg.hold_key);
    let _ = ui_tx.send(UiEvent::HudShow {
        status: "Listening…".to_string(),
        language: cfg.selected_language.clone(),
        hint,
        play_sound: cfg.play_sounds,
    });

    let req_lang = cfg.selected_language.clone();
    let tx = ctrl_tx.clone();
    std::thread::Builder::new()
        .name("tinywhisper-asr-worker".to_string())
        .spawn(move || {
            let res = run_asr_session(&eng_arc, &req_lang, audio_rx, &cancel_flag, &tx);
            if !cancel_flag.load(Ordering::SeqCst) {
                let _ = tx.send(ControllerMsg::DictationDone { result: res });
            }
        })
        .expect("spawn asr worker");
}

fn stop_recording(
    active_rec: &mut Option<ActiveRecording>,
    recording_active: &Arc<AtomicBool>,
    is_processing: &mut bool,
    ui_tx: &Sender<UiEvent>,
) {
    recording_active.store(false, Ordering::SeqCst);
    if let Some(rec) = active_rec.take() {
        drop(rec); // Closes cpal stream and drops audio_tx so audio_rx sees EOF.
        *is_processing = true;
        let _ = ui_tx.send(UiEvent::HudProcessing {
            status: "Finalizing…".to_string(),
        });
    }
}

fn run_asr_session(
    eng_arc: &Arc<Mutex<LoadedEngine>>,
    requested_lang: &str,
    audio_rx: Receiver<Vec<f32>>,
    cancel_flag: &AtomicBool,
    ctrl_tx: &Sender<ControllerMsg>,
) -> Result<(String, String), String> {
    let guard = eng_arc
        .lock()
        .map_err(|_| "ASR engine lock poisoned".to_string())?;
    let mut stream = DictationStream::new(&guard, requested_lang)?;

    const CHUNK_TARGET: usize = 2560; // 160 ms at 16 kHz
    let mut batch: Vec<f32> = Vec::with_capacity(CHUNK_TARGET * 2);

    while let Ok(samples) = audio_rx.recv() {
        if cancel_flag.load(Ordering::SeqCst) {
            return Ok((String::new(), String::new()));
        }
        batch.extend_from_slice(&samples);
        while let Ok(more) = audio_rx.try_recv() {
            batch.extend_from_slice(&more);
        }
        if batch.len() >= CHUNK_TARGET {
            if let Some(update) = stream.push_audio(&batch)? {
                let _ = ctrl_tx.send(ControllerMsg::LiveText {
                    text: update.text,
                    language: update.language,
                });
            }
            batch.clear();
        }
    }

    if cancel_flag.load(Ordering::SeqCst) {
        return Ok((String::new(), String::new()));
    }
    if !batch.is_empty() {
        let _ = stream.push_audio(&batch)?;
    }

    stream.finish()
}

fn spawn_load_engine(model_id: String, use_paragraphing: bool, ctrl_tx: Sender<ControllerMsg>) {
    std::thread::Builder::new()
        .name("tinywhisper-model-loader".to_string())
        .spawn(move || {
            let res = LoadedEngine::load(&model_id, use_paragraphing);
            let _ = ctrl_tx.send(ControllerMsg::EngineLoaded {
                model_id,
                result: res,
            });
        })
        .ok();
}

fn spawn_download(model_id: String, select_after: bool, ctrl_tx: Sender<ControllerMsg>) {
    std::thread::Builder::new()
        .name("tinywhisper-downloader".to_string())
        .spawn(move || {
            let tx_prog = ctrl_tx.clone();
            let id_prog = model_id.clone();
            let res = ensure_model_and_support(&model_id, &move |file, progress| {
                let _ = tx_prog.send(ControllerMsg::DownloadProgress {
                    model_id: id_prog.clone(),
                    file: file.to_string(),
                    progress,
                });
            });
            let _ = ctrl_tx.send(ControllerMsg::DownloadDone {
                model_id,
                select_after,
                result: res,
            });
        })
        .ok();
}

#[allow(clippy::too_many_arguments)]
fn push_snapshot(
    ui_tx: &Sender<UiEvent>,
    cfg: &AppConfig,
    engine: &Option<Arc<Mutex<LoadedEngine>>>,
    history: &[HistoryEntry],
    accessibility_ok: bool,
    is_recording: bool,
    is_processing: bool,
    engine_status: &str,
    downloading_model: &Option<(String, String, f32)>,
) {
    let available_langs = engine
        .as_ref()
        .and_then(|e| e.try_lock().ok().map(|g| g.langs.clone()))
        .or_else(|| {
            find_spec(&cfg.active_model)
                .map(|s| s.languages.iter().map(|l| l.to_string()).collect())
        })
        .unwrap_or_else(|| vec!["en".to_string(), "ru".to_string(), "uk".to_string()]);

    let _ = ui_tx.send(UiEvent::Snapshot(UiSnapshot {
        config: cfg.clone(),
        available_langs,
        installed_models: installed_model_ids(),
        input_devices: list_input_devices(),
        history: history.to_vec(),
        accessibility_ok,
        is_recording,
        is_processing,
        engine_status: engine_status.to_string(),
        downloading_model: downloading_model.clone(),
    }));
}

fn format_hotkey_hint(toggle: &ToggleShortcut, hold: &HoldKey) -> String {
    let mut parts = Vec::new();
    if *toggle != ToggleShortcut::Disabled {
        parts.push(format!("{} stop", short_toggle(toggle)));
    }
    if *hold != HoldKey::Disabled {
        parts.push(format!("Release {} stop", short_hold(hold)));
    }
    parts.push("Esc cancel".to_string());
    parts.join("  •  ")
}

fn short_toggle(t: &ToggleShortcut) -> &'static str {
    #[cfg(target_os = "windows")]
    {
        match t {
            ToggleShortcut::OptionSpace => "Alt+Space",
            ToggleShortcut::ControlSpace => "Ctrl+Space",
            ToggleShortcut::CommandShiftSpace => "Ctrl+Shift+Space",
            ToggleShortcut::Disabled => "",
        }
    }
    #[cfg(not(target_os = "windows"))]
    match t {
        ToggleShortcut::OptionSpace => "⌥Space",
        ToggleShortcut::ControlSpace => "⌃Space",
        ToggleShortcut::CommandShiftSpace => "⌘⇧Space",
        ToggleShortcut::Disabled => "",
    }
}

fn short_hold(h: &HoldKey) -> &'static str {
    #[cfg(target_os = "windows")]
    {
        match h {
            HoldKey::RightOption => "Right Alt",
            HoldKey::RightCommand => "Right Ctrl",
            HoldKey::FnKey => "Right Shift",
            HoldKey::Disabled => "",
        }
    }
    #[cfg(not(target_os = "windows"))]
    match h {
        HoldKey::RightOption => "Right ⌥",
        HoldKey::RightCommand => "Right ⌘",
        HoldKey::FnKey => "Fn",
        HoldKey::Disabled => "",
    }
}
