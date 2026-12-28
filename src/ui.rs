use crate::config::{AppConfig, HistoryEntry, HoldKey, ToggleShortcut};
use crate::models::{MODEL_CATALOG, is_model_installed, lang_display_name};
use crate::paste::{copy_to_clipboard, paste_text};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBezelStyle, NSButton,
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont, NSFontWeightMedium,
    NSFontWeightSemibold, NSImage, NSMenu, NSMenuItem, NSPanel, NSPopUpButton, NSScreen,
    NSScrollView, NSSound, NSStatusBar, NSStatusItem, NSStatusWindowLevel, NSSwitch, NSTabView,
    NSTabViewItem, NSTextAlignment, NSTextField, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDefaultRunLoopMode, NSMutableArray, NSObject, NSObjectProtocol, NSPoint, NSRect,
    NSRunLoop, NSSize, NSString, NSTimer, NSURL,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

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

const HUD_WIDTH: f64 = 460.0;
const HUD_HEIGHT: f64 = 84.0;
const BAR_COUNT: usize = 9;

struct TargetIvars {
    state: Rc<RefCell<UiState>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TargetIvars]
    struct ActionTarget;

    unsafe impl NSObjectProtocol for ActionTarget {}

    impl ActionTarget {
        #[unsafe(method(onToggleDictation:))]
        fn on_toggle_dictation(&self, _sender: Option<&AnyObject>) {
            let _ = self.ivars().state.borrow().cmd_tx.send(UiCommand::ToggleDictation);
        }

        #[unsafe(method(onSelectLanguage:))]
        fn on_select_language(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            let st = self.ivars().state.borrow();
            if tag < 0 {
                let _ = st.cmd_tx.send(UiCommand::SelectLanguage("auto".to_string()));
            } else if let Some(lang) = st.snapshot.available_langs.get(tag as usize) {
                let _ = st.cmd_tx.send(UiCommand::SelectLanguage(lang.clone()));
            }
        }

        #[unsafe(method(onPopupSelectLanguage:))]
        fn on_popup_select_language(&self, sender: &NSPopUpButton) {
            let idx = sender.indexOfSelectedItem();
            let st = self.ivars().state.borrow();
            if idx <= 0 {
                let _ = st.cmd_tx.send(UiCommand::SelectLanguage("auto".to_string()));
            } else if let Some(lang) = st.snapshot.available_langs.get((idx - 1) as usize) {
                let _ = st.cmd_tx.send(UiCommand::SelectLanguage(lang.clone()));
            }
        }

        #[unsafe(method(onSelectModelMenu:))]
        fn on_select_model_menu(&self, sender: &NSMenuItem) {
            let tag = sender.tag() as usize;
            let st = self.ivars().state.borrow();
            if let Some(spec) = MODEL_CATALOG.get(tag) {
                let _ = st.cmd_tx.send(UiCommand::SelectModel(spec.id.to_string()));
            }
        }

        #[unsafe(method(onSelectOrDownloadModel:))]
        fn on_select_or_download_model(&self, sender: &NSButton) {
            let tag = sender.tag() as usize;
            let st = self.ivars().state.borrow();
            if let Some(spec) = MODEL_CATALOG.get(tag) {
                if is_model_installed(spec.id) {
                    let _ = st.cmd_tx.send(UiCommand::SelectModel(spec.id.to_string()));
                } else {
                    let _ = st.cmd_tx.send(UiCommand::DownloadModel(spec.id.to_string()));
                }
            }
        }

        #[unsafe(method(onDeleteModel:))]
        fn on_delete_model(&self, sender: &NSButton) {
            let tag = sender.tag() as usize;
            let st = self.ivars().state.borrow();
            if let Some(spec) = MODEL_CATALOG.get(tag) {
                let _ = st.cmd_tx.send(UiCommand::DeleteModel(spec.id.to_string()));
            }
        }

        #[unsafe(method(onSelectMicMenu:))]
        fn on_select_mic_menu(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            let st = self.ivars().state.borrow();
            if tag < 0 {
                let _ = st.cmd_tx.send(UiCommand::SelectMic(None));
            } else if let Some(dev) = st.snapshot.input_devices.get(tag as usize) {
                let _ = st.cmd_tx.send(UiCommand::SelectMic(Some(dev.clone())));
            }
        }

        #[unsafe(method(onPopupSelectMic:))]
        fn on_popup_select_mic(&self, sender: &NSPopUpButton) {
            let idx = sender.indexOfSelectedItem();
            let st = self.ivars().state.borrow();
            if idx <= 0 {
                let _ = st.cmd_tx.send(UiCommand::SelectMic(None));
            } else if let Some(dev) = st.snapshot.input_devices.get((idx - 1) as usize) {
                let _ = st.cmd_tx.send(UiCommand::SelectMic(Some(dev.clone())));
            }
        }

        #[unsafe(method(onPopupToggleShortcut:))]
        fn on_popup_toggle_shortcut(&self, sender: &NSPopUpButton) {
            let idx = sender.indexOfSelectedItem() as usize;
            if let Some(shortcut) = ToggleShortcut::all().get(idx) {
                let _ = self
                    .ivars()
                    .state
                    .borrow()
                    .cmd_tx
                    .send(UiCommand::SetToggleShortcut(shortcut.clone()));
            }
        }

        #[unsafe(method(onPopupHoldKey:))]
        fn on_popup_hold_key(&self, sender: &NSPopUpButton) {
            let idx = sender.indexOfSelectedItem() as usize;
            if let Some(hold) = HoldKey::all().get(idx) {
                let _ = self
                    .ivars()
                    .state
                    .borrow()
                    .cmd_tx
                    .send(UiCommand::SetHoldKey(hold.clone()));
            }
        }

        #[unsafe(method(onSwitchAutoPaste:))]
        fn on_switch_auto_paste(&self, sender: &NSSwitch) {
            let on = sender.state() == NSControlStateValueOn;
            let _ = self.ivars().state.borrow().cmd_tx.send(UiCommand::SetAutoPaste(on));
        }

        #[unsafe(method(onSwitchRestoreClipboard:))]
        fn on_switch_restore_clipboard(&self, sender: &NSSwitch) {
            let on = sender.state() == NSControlStateValueOn;
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::SetRestoreClipboard(on));
        }

        #[unsafe(method(onSwitchParagraphing:))]
        fn on_switch_paragraphing(&self, sender: &NSSwitch) {
            let on = sender.state() == NSControlStateValueOn;
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::SetParagraphing(on));
        }

        #[unsafe(method(onSwitchPlaySounds:))]
        fn on_switch_play_sounds(&self, sender: &NSSwitch) {
            let on = sender.state() == NSControlStateValueOn;
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::SetPlaySounds(on));
        }

        #[unsafe(method(onCopyHistory:))]
        fn on_copy_history(&self, sender: &AnyObject) {
            let tag: isize = unsafe { msg_send![sender, tag] };
            if tag >= 0 {
                let _ = self
                    .ivars()
                    .state
                    .borrow()
                    .cmd_tx
                    .send(UiCommand::CopyHistory(tag as usize));
            }
        }

        #[unsafe(method(onClearHistory:))]
        fn on_clear_history(&self, _sender: Option<&AnyObject>) {
            let _ = self.ivars().state.borrow().cmd_tx.send(UiCommand::ClearHistory);
        }

        #[unsafe(method(onOpenSettings:))]
        fn on_open_settings(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            show_settings_window(&self.ivars().state, 0, mtm);
        }

        #[unsafe(method(onOpenModelsTab:))]
        fn on_open_models_tab(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            show_settings_window(&self.ivars().state, 1, mtm);
        }

        #[unsafe(method(onPromptAccessibility:))]
        fn on_prompt_accessibility(&self, _sender: Option<&AnyObject>) {
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::PromptAccessibility);
        }

        #[unsafe(method(onOpenMicPrivacy:))]
        fn on_open_mic_privacy(&self, _sender: Option<&AnyObject>) {
            let url_str = NSString::from_str(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            );
            if let Some(url) = NSURL::URLWithString(&url_str) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(onRefreshPermissions:))]
        fn on_refresh_permissions(&self, _sender: Option<&AnyObject>) {
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::RefreshPermissions);
        }

        #[unsafe(method(onOpenModelsFolder:))]
        fn on_open_models_folder(&self, _sender: Option<&AnyObject>) {
            let _ = self
                .ivars()
                .state
                .borrow()
                .cmd_tx
                .send(UiCommand::OpenModelsDir);
        }

        #[unsafe(method(onQuitApp:))]
        fn on_quit_app(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let app = NSApplication::sharedApplication(mtm);
            app.terminate(None);
        }
    }
);

impl ActionTarget {
    fn new(state: Rc<RefCell<UiState>>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TargetIvars { state });
        unsafe { msg_send![super(this), init] }
    }
}

struct HudWidgets {
    panel: Retained<NSPanel>,
    bars: Vec<Retained<NSView>>,
    status_label: Retained<NSTextField>,
    lang_label: Retained<NSTextField>,
    timer_label: Retained<NSTextField>,
    text_label: Retained<NSTextField>,
    hint_label: Retained<NSTextField>,
    visible: bool,
    processing: bool,
    started_at: Instant,
    smoothed_bars: [f32; BAR_COUNT],
}

struct SettingsWidgets {
    window: Retained<NSWindow>,
    tabs: Retained<NSTabView>,
    toggle_popup: Retained<NSPopUpButton>,
    hold_popup: Retained<NSPopUpButton>,
    lang_popup: Retained<NSPopUpButton>,
    mic_popup: Retained<NSPopUpButton>,
    auto_paste_switch: Retained<NSSwitch>,
    restore_clip_switch: Retained<NSSwitch>,
    para_switch: Retained<NSSwitch>,
    sound_switch: Retained<NSSwitch>,
    ax_status_label: Retained<NSTextField>,
    models_doc_view: Retained<NSView>,
    models_header_label: Retained<NSTextField>,
    history_doc_view: Retained<NSView>,
    model_row_buttons: HashMap<String, (Retained<NSButton>, Option<Retained<NSButton>>)>,
}

struct UiState {
    cmd_tx: Sender<UiCommand>,
    rms_bits: Arc<AtomicU32>,
    snapshot: UiSnapshot,
    status_item: Option<Retained<NSStatusItem>>,
    target: Option<Retained<ActionTarget>>,
    hud: Option<HudWidgets>,
    settings: Option<SettingsWidgets>,
}

pub fn run_app(
    initial_snapshot: UiSnapshot,
    rms_bits: Arc<AtomicU32>,
    cmd_tx: Sender<UiCommand>,
    ui_rx: Receiver<UiEvent>,
) {
    let mtm = MainThreadMarker::new().expect("run_app must run on main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let state = Rc::new(RefCell::new(UiState {
        cmd_tx,
        rms_bits,
        snapshot: initial_snapshot,
        status_item: None,
        target: None,
        hud: None,
        settings: None,
    }));

    let target = ActionTarget::new(Rc::clone(&state), mtm);
    let status_item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    let hud = create_hud_panel(mtm);

    {
        let mut st = state.borrow_mut();
        st.target = Some(target);
        st.status_item = Some(status_item);
        st.hud = Some(hud);
    }

    rebuild_tray_menu(&state, mtm);

    let state_for_timer = Rc::clone(&state);
    let timer_block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        while let Ok(ev) = ui_rx.try_recv() {
            handle_ui_event(&state_for_timer, ev, mtm);
        }
        tick_hud_animation(&state_for_timer);
    });

    unsafe {
        let timer = NSTimer::scheduledTimerWithTimeInterval_repeats_block(
            0.04,
            true,
            &timer_block,
        );
        NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSDefaultRunLoopMode);
    }

    app.run();
}

fn handle_ui_event(state: &Rc<RefCell<UiState>>, ev: UiEvent, mtm: MainThreadMarker) {
    match ev {
        UiEvent::Snapshot(snap) => {
            {
                let mut st = state.borrow_mut();
                st.snapshot = snap;
            }
            rebuild_tray_menu(state, mtm);
            refresh_settings_if_open(state, mtm);
        }
        UiEvent::HudShow {
            status,
            language,
            hint,
            play_sound,
        } => {
            if play_sound {
                play_system_sound("Tink");
            }
            let mut st = state.borrow_mut();
            if let Some(ref mut hud) = st.hud {
                hud.visible = true;
                hud.processing = false;
                hud.started_at = Instant::now();
                hud.smoothed_bars = [0.08; BAR_COUNT];
                hud.status_label.setStringValue(&NSString::from_str(&status));
                hud.lang_label
                    .setStringValue(&NSString::from_str(&language.to_uppercase()));
                hud.timer_label.setStringValue(&NSString::from_str("00:00"));
                hud.text_label
                    .setStringValue(&NSString::from_str("Speak now…"));
                hud.hint_label.setStringValue(&NSString::from_str(&hint));
                position_hud_on_active_screen(&hud.panel, mtm);
                hud.panel.orderFrontRegardless();
            }
        }
        UiEvent::HudUpdate {
            text,
            language,
            status,
        } => {
            let mut st = state.borrow_mut();
            if let Some(ref mut hud) = st.hud {
                if let Some(s) = status {
                    hud.status_label.setStringValue(&NSString::from_str(&s));
                }
                hud.lang_label
                    .setStringValue(&NSString::from_str(&language.to_uppercase()));
                if !text.is_empty() {
                    hud.text_label.setStringValue(&NSString::from_str(&text));
                }
            }
        }
        UiEvent::HudProcessing { status } => {
            let mut st = state.borrow_mut();
            if let Some(ref mut hud) = st.hud {
                hud.processing = true;
                hud.status_label.setStringValue(&NSString::from_str(&status));
            }
        }
        UiEvent::HudHide => {
            let mut st = state.borrow_mut();
            if let Some(ref mut hud) = st.hud {
                hud.visible = false;
                hud.processing = false;
                hud.panel.orderOut(None);
            }
        }
        UiEvent::DictationFinished {
            text,
            auto_paste,
            restore_clipboard,
            play_sound,
        } => {
            {
                let mut st = state.borrow_mut();
                if let Some(ref mut hud) = st.hud {
                    hud.visible = false;
                    hud.processing = false;
                    hud.panel.orderOut(None);
                }
            }
            if play_sound {
                play_system_sound("Pop");
            }
            if auto_paste {
                paste_text(&text, restore_clipboard);
            } else {
                copy_to_clipboard(&text);
            }
        }
        UiEvent::ErrorBanner(msg) => {
            let mut st = state.borrow_mut();
            if let Some(ref mut hud) = st.hud {
                hud.visible = true;
                hud.processing = false;
                hud.status_label
                    .setStringValue(&NSString::from_str("Notice"));
                hud.lang_label.setStringValue(&NSString::from_str("ERR"));
                hud.text_label.setStringValue(&NSString::from_str(&msg));
                hud.hint_label
                    .setStringValue(&NSString::from_str("Open Settings from menu bar"));
                position_hud_on_active_screen(&hud.panel, mtm);
                hud.panel.orderFrontRegardless();
            }
        }
    }
}

fn tick_hud_animation(state: &Rc<RefCell<UiState>>) {
    let mut st = state.borrow_mut();
    let rms = f32::from_bits(st.rms_bits.load(Ordering::Relaxed));
    let Some(ref mut hud) = st.hud else {
        return;
    };
    if !hud.visible {
        return;
    }

    let elapsed = hud.started_at.elapsed().as_secs();
    let mins = elapsed / 60;
    let secs = elapsed % 60;
    if !hud.processing {
        hud.timer_label
            .setStringValue(&NSString::from_str(&format!("{mins:02}:{secs:02}")));
    }

    let t = hud.started_at.elapsed().as_secs_f32();
    let level = (rms * 7.5).clamp(0.06, 1.0);
    let accent = if hud.processing {
        NSColor::systemOrangeColor()
    } else {
        NSColor::systemMintColor()
    };
    let cg_accent = accent.CGColor();

    for (i, bar) in hud.bars.iter().enumerate() {
        let phase = (t * 8.0 + i as f32 * 0.7).sin() * 0.5 + 0.5;
        let center_bias = 1.0 - ((i as f32 - 4.0).abs() / 5.0) * 0.45;
        let target_h = if hud.processing {
            0.22 + phase * 0.45
        } else {
            (0.12 + level * center_bias * (0.5 + 0.5 * phase)).clamp(0.10, 1.0)
        };
        hud.smoothed_bars[i] = hud.smoothed_bars[i] * 0.55 + target_h * 0.45;
        let h = 4.0 + (hud.smoothed_bars[i] as f64) * 28.0;
        let y = 38.0 - h / 2.0;
        let x = 18.0 + (i as f64) * 6.0;
        bar.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(3.5, h)));
        if let Some(layer) = bar.layer() {
            layer.setBackgroundColor(Some(&cg_accent));
        }
    }
}

fn rebuild_tray_menu(state: &Rc<RefCell<UiState>>, mtm: MainThreadMarker) {
    let st = state.borrow();
    let Some(ref status_item) = st.status_item else {
        return;
    };
    let Some(ref target) = st.target else {
        return;
    };

    if let Some(button) = status_item.button(mtm) {
        let symbol_name = if st.snapshot.downloading_model.is_some() {
            "arrow.down.circle"
        } else if st.snapshot.is_processing {
            "ellipsis.circle"
        } else if st.snapshot.is_recording {
            "waveform.circle.fill"
        } else {
            "waveform"
        };
        let ns_sym = NSString::from_str(symbol_name);
        let acc = NSString::from_str("TinyWisper");
        if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns_sym, Some(&acc))
        {
            img.setTemplate(true);
            button.setImage(Some(&img));
        } else {
            button.setTitle(&NSString::from_str("MW"));
        }
    }

    let menu = NSMenu::new(mtm);
    let target_obj: &AnyObject = target;

    // Status line
    let status_text = if let Some((ref id, ref file, prog)) = st.snapshot.downloading_model {
        format!("Downloading {id} ({file})… {:.0}%", prog * 100.0)
    } else {
        format!(
            "{} • {} ({})",
            st.snapshot.engine_status,
            st.snapshot.config.active_model,
            lang_display_name(&st.snapshot.config.selected_language)
        )
    };
    let status_item_row = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&status_text),
            None,
            &NSString::from_str(""),
        )
    };
    status_item_row.setEnabled(false);
    menu.addItem(&status_item_row);

    if !st.snapshot.accessibility_ok {
        let ax_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str("⚠ Grant Accessibility Permission…"),
                Some(sel!(onPromptAccessibility:)),
                &NSString::from_str(""),
            )
        };
        unsafe { ax_item.setTarget(Some(target_obj)) };
        menu.addItem(&ax_item);
    }

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // Start / Stop Dictation
    let toggle_label = if st.snapshot.is_recording {
        "Stop Dictation"
    } else {
        "Start Dictation"
    };
    let toggle_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(toggle_label),
            Some(sel!(onToggleDictation:)),
            &NSString::from_str(""),
        )
    };
    unsafe { toggle_item.setTarget(Some(target_obj)) };
    menu.addItem(&toggle_item);

    // Language submenu
    let lang_menu = NSMenu::new(mtm);
    let auto_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Auto (Detect via tinylid)"),
            Some(sel!(onSelectLanguage:)),
            &NSString::from_str(""),
        )
    };
    auto_item.setTag(-1);
    unsafe { auto_item.setTarget(Some(target_obj)) };
    if st.snapshot.config.selected_language.eq_ignore_ascii_case("auto") {
        auto_item.setState(NSControlStateValueOn);
    }
    lang_menu.addItem(&auto_item);
    lang_menu.addItem(&NSMenuItem::separatorItem(mtm));

    for (idx, code) in st.snapshot.available_langs.iter().enumerate() {
        let title = format!("{} ({code})", lang_display_name(code));
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&title),
                Some(sel!(onSelectLanguage:)),
                &NSString::from_str(""),
            )
        };
        item.setTag(idx as isize);
        unsafe { item.setTarget(Some(target_obj)) };
        if st
            .snapshot
            .config
            .selected_language
            .eq_ignore_ascii_case(code)
        {
            item.setState(NSControlStateValueOn);
        }
        lang_menu.addItem(&item);
    }

    let lang_parent = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&format!(
                "Language: {}",
                lang_display_name(&st.snapshot.config.selected_language)
            )),
            None,
            &NSString::from_str(""),
        )
    };
    lang_parent.setSubmenu(Some(&lang_menu));
    menu.addItem(&lang_parent);

    // Active Model submenu
    let model_menu = NSMenu::new(mtm);
    for (idx, spec) in MODEL_CATALOG.iter().enumerate() {
        if st.snapshot.installed_models.iter().any(|m| m == spec.id) {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(&format!("{} — {}", spec.id, spec.title)),
                    Some(sel!(onSelectModelMenu:)),
                    &NSString::from_str(""),
                )
            };
            item.setTag(idx as isize);
            unsafe { item.setTarget(Some(target_obj)) };
            if st.snapshot.config.active_model == spec.id {
                item.setState(NSControlStateValueOn);
            }
            model_menu.addItem(&item);
        }
    }
    model_menu.addItem(&NSMenuItem::separatorItem(mtm));
    let more_models = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Download More Languages…"),
            Some(sel!(onOpenModelsTab:)),
            &NSString::from_str(""),
        )
    };
    unsafe { more_models.setTarget(Some(target_obj)) };
    model_menu.addItem(&more_models);

    let model_parent = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&format!("Model: {}", st.snapshot.config.active_model)),
            None,
            &NSString::from_str(""),
        )
    };
    model_parent.setSubmenu(Some(&model_menu));
    menu.addItem(&model_parent);

    // Microphone submenu
    let mic_menu = NSMenu::new(mtm);
    let default_mic = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("System Default"),
            Some(sel!(onSelectMicMenu:)),
            &NSString::from_str(""),
        )
    };
    default_mic.setTag(-1);
    unsafe { default_mic.setTarget(Some(target_obj)) };
    if st.snapshot.config.input_device.is_none() {
        default_mic.setState(NSControlStateValueOn);
    }
    mic_menu.addItem(&default_mic);
    mic_menu.addItem(&NSMenuItem::separatorItem(mtm));

    for (idx, dev) in st.snapshot.input_devices.iter().enumerate() {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(dev),
                Some(sel!(onSelectMicMenu:)),
                &NSString::from_str(""),
            )
        };
        item.setTag(idx as isize);
        unsafe { item.setTarget(Some(target_obj)) };
        if st.snapshot.config.input_device.as_deref() == Some(dev.as_str()) {
            item.setState(NSControlStateValueOn);
        }
        mic_menu.addItem(&item);
    }

    let mic_parent = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Microphone"),
            None,
            &NSString::from_str(""),
        )
    };
    mic_parent.setSubmenu(Some(&mic_menu));
    menu.addItem(&mic_parent);

    // History submenu
    let hist_menu = NSMenu::new(mtm);
    if st.snapshot.history.is_empty() {
        let empty = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str("No dictations yet"),
                None,
                &NSString::from_str(""),
            )
        };
        empty.setEnabled(false);
        hist_menu.addItem(&empty);
    } else {
        for (idx, h) in st.snapshot.history.iter().take(10).enumerate() {
            let preview: String = h.text.chars().take(48).collect();
            let suffix = if h.text.chars().count() > 48 { "…" } else { "" };
            let title = format!("[{}] {}{}", h.language.to_uppercase(), preview, suffix);
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(&title),
                    Some(sel!(onCopyHistory:)),
                    &NSString::from_str(""),
                )
            };
            item.setTag(idx as isize);
            unsafe { item.setTarget(Some(target_obj)) };
            hist_menu.addItem(&item);
        }
        hist_menu.addItem(&NSMenuItem::separatorItem(mtm));
        let clear = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str("Clear History"),
                Some(sel!(onClearHistory:)),
                &NSString::from_str(""),
            )
        };
        unsafe { clear.setTarget(Some(target_obj)) };
        hist_menu.addItem(&clear);
    }

    let hist_parent = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Recent Dictations (Click to Copy)"),
            None,
            &NSString::from_str(""),
        )
    };
    hist_parent.setSubmenu(Some(&hist_menu));
    menu.addItem(&hist_parent);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let settings_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Settings & Models…"),
            Some(sel!(onOpenSettings:)),
            &NSString::from_str(","),
        )
    };
    unsafe { settings_item.setTarget(Some(target_obj)) };
    menu.addItem(&settings_item);

    let quit_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("Quit TinyWisper"),
            Some(sel!(onQuitApp:)),
            &NSString::from_str("q"),
        )
    };
    unsafe { quit_item.setTarget(Some(target_obj)) };
    menu.addItem(&quit_item);

    status_item.setMenu(Some(&menu));
}

fn create_hud_panel(mtm: MainThreadMarker) -> HudWidgets {
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(HUD_WIDTH, HUD_HEIGHT));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        rect,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    panel.setFloatingPanel(true);
    panel.setHidesOnDeactivate(false);
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setIgnoresMouseEvents(true);

    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect);
    effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::Active);
    effect.setWantsLayer(true);
    if let Some(layer) = effect.layer() {
        layer.setCornerRadius(18.0);
        layer.setMasksToBounds(true);
    }

    let mut bars = Vec::with_capacity(BAR_COUNT);
    let mint = NSColor::systemMintColor().CGColor();
    for i in 0..BAR_COUNT {
        let x = 18.0 + (i as f64) * 6.0;
        let bar = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(x, 30.0), NSSize::new(3.5, 16.0)),
        );
        bar.setWantsLayer(true);
        if let Some(layer) = bar.layer() {
            layer.setCornerRadius(1.75);
            layer.setBackgroundColor(Some(&mint));
        }
        effect.addSubview(&bar);
        bars.push(bar);
    }

    let status_label = make_label("Listening…", 11.5, true, NSColor::secondaryLabelColor(), mtm);
    status_label.setFrame(NSRect::new(NSPoint::new(82.0, 56.0), NSSize::new(220.0, 16.0)));
    effect.addSubview(&status_label);

    let lang_label = make_label("AUTO", 10.5, true, NSColor::systemMintColor(), mtm);
    lang_label.setAlignment(NSTextAlignment::Right);
    lang_label.setFrame(NSRect::new(NSPoint::new(320.0, 56.0), NSSize::new(66.0, 16.0)));
    effect.addSubview(&lang_label);

    let timer_label = make_label("00:00", 11.0, false, NSColor::tertiaryLabelColor(), mtm);
    timer_label.setAlignment(NSTextAlignment::Right);
    timer_label.setFrame(NSRect::new(NSPoint::new(392.0, 56.0), NSSize::new(50.0, 16.0)));
    effect.addSubview(&timer_label);

    let text_label = make_label("Speak now…", 13.5, false, NSColor::labelColor(), mtm);
    text_label.setMaximumNumberOfLines(2);
    text_label.setFrame(NSRect::new(NSPoint::new(82.0, 18.0), NSSize::new(360.0, 36.0)));
    effect.addSubview(&text_label);

    let hint_label = make_label("", 10.0, false, NSColor::tertiaryLabelColor(), mtm);
    hint_label.setFrame(NSRect::new(NSPoint::new(82.0, 4.0), NSSize::new(360.0, 14.0)));
    effect.addSubview(&hint_label);

    panel.setContentView(Some(&effect));

    HudWidgets {
        panel,
        bars,
        status_label,
        lang_label,
        timer_label,
        text_label,
        hint_label,
        visible: false,
        processing: false,
        started_at: Instant::now(),
        smoothed_bars: [0.1; BAR_COUNT],
    }
}

fn position_hud_on_active_screen(panel: &NSPanel, mtm: MainThreadMarker) {
    let screen = NSScreen::mainScreen(mtm).or_else(|| NSScreen::screens(mtm).firstObject());
    if let Some(screen) = screen {
        let vf = screen.visibleFrame();
        let x = vf.origin.x + (vf.size.width - HUD_WIDTH) / 2.0;
        let y = vf.origin.y + 42.0;
        panel.setFrameOrigin(NSPoint::new(x, y));
    }
}

fn show_settings_window(state: &Rc<RefCell<UiState>>, tab_index: isize, mtm: MainThreadMarker) {
    let need_create = state.borrow().settings.is_none();
    if need_create {
        let widgets = create_settings_window(state, mtm);
        state.borrow_mut().settings = Some(widgets);
    }
    refresh_settings_if_open(state, mtm);

    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);

    if let Some(ref settings) = state.borrow().settings {
        settings.tabs.selectTabViewItemAtIndex(tab_index);
        settings.window.center();
        settings.window.makeKeyAndOrderFront(None);
    }
}

fn create_settings_window(state: &Rc<RefCell<UiState>>, mtm: MainThreadMarker) -> SettingsWidgets {
    let win_rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 520.0));
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable;
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            win_rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    window.setTitle(&NSString::from_str("TinyWisper — Settings & Models"));
    unsafe { window.setReleasedWhenClosed(false) };

    let tabs = NSTabView::initWithFrame(
        NSTabView::alloc(mtm),
        NSRect::new(NSPoint::new(12.0, 12.0), NSSize::new(576.0, 496.0)),
    );

    let st = state.borrow();
    let target = st.target.as_ref().expect("target initialized").clone();
    let target_obj: &AnyObject = &target;

    // --- Tab 1: General & Hotkeys ---
    let general_view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(560.0, 450.0)),
    );

    let mut y = 408.0;
    let title = make_label("Hotkeys & Dictation", 15.0, true, NSColor::labelColor(), mtm);
    title.setFrame(NSRect::new(NSPoint::new(20.0, y), NSSize::new(300.0, 22.0)));
    general_view.addSubview(&title);

    y -= 36.0;
    let toggle_lbl = make_label("Toggle Dictation Shortcut:", 13.0, false, NSColor::labelColor(), mtm);
    toggle_lbl.setFrame(NSRect::new(NSPoint::new(20.0, y + 3.0), NSSize::new(200.0, 20.0)));
    general_view.addSubview(&toggle_lbl);

    let toggle_popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(230.0, y), NSSize::new(300.0, 26.0)),
        false,
    );
    let toggle_titles = make_nsstring_array(
        &ToggleShortcut::all()
            .iter()
            .map(|t| t.label())
            .collect::<Vec<_>>(),
    );
    toggle_popup.addItemsWithTitles(&toggle_titles);
    unsafe {
        toggle_popup.setTarget(Some(target_obj));
        toggle_popup.setAction(Some(sel!(onPopupToggleShortcut:)));
    }
    general_view.addSubview(&toggle_popup);

    y -= 34.0;
    let hold_lbl = make_label("Hold-to-Talk Key:", 13.0, false, NSColor::labelColor(), mtm);
    hold_lbl.setFrame(NSRect::new(NSPoint::new(20.0, y + 3.0), NSSize::new(200.0, 20.0)));
    general_view.addSubview(&hold_lbl);

    let hold_popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(230.0, y), NSSize::new(300.0, 26.0)),
        false,
    );
    let hold_titles =
        make_nsstring_array(&HoldKey::all().iter().map(|h| h.label()).collect::<Vec<_>>());
    hold_popup.addItemsWithTitles(&hold_titles);
    unsafe {
        hold_popup.setTarget(Some(target_obj));
        hold_popup.setAction(Some(sel!(onPopupHoldKey:)));
    }
    general_view.addSubview(&hold_popup);

    y -= 34.0;
    let lang_lbl = make_label("Recognition Language:", 13.0, false, NSColor::labelColor(), mtm);
    lang_lbl.setFrame(NSRect::new(NSPoint::new(20.0, y + 3.0), NSSize::new(200.0, 20.0)));
    general_view.addSubview(&lang_lbl);

    let lang_popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(230.0, y), NSSize::new(300.0, 26.0)),
        false,
    );
    unsafe {
        lang_popup.setTarget(Some(target_obj));
        lang_popup.setAction(Some(sel!(onPopupSelectLanguage:)));
    }
    general_view.addSubview(&lang_popup);

    y -= 34.0;
    let mic_lbl = make_label("Microphone:", 13.0, false, NSColor::labelColor(), mtm);
    mic_lbl.setFrame(NSRect::new(NSPoint::new(20.0, y + 3.0), NSSize::new(200.0, 20.0)));
    general_view.addSubview(&mic_lbl);

    let mic_popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(230.0, y), NSSize::new(300.0, 26.0)),
        false,
    );
    unsafe {
        mic_popup.setTarget(Some(target_obj));
        mic_popup.setAction(Some(sel!(onPopupSelectMic:)));
    }
    general_view.addSubview(&mic_popup);

    // Switches
    y -= 42.0;
    let behavior_title = make_label("Behavior", 15.0, true, NSColor::labelColor(), mtm);
    behavior_title.setFrame(NSRect::new(NSPoint::new(20.0, y), NSSize::new(200.0, 20.0)));
    general_view.addSubview(&behavior_title);

    y -= 30.0;
    let auto_paste_switch = add_switch_row(
        &general_view,
        "Auto-paste at cursor (⌘V)",
        y,
        target_obj,
        sel!(onSwitchAutoPaste:),
        mtm,
    );
    y -= 28.0;
    let restore_clip_switch = add_switch_row(
        &general_view,
        "Restore previous clipboard after paste",
        y,
        target_obj,
        sel!(onSwitchRestoreClipboard:),
        mtm,
    );
    y -= 28.0;
    let para_switch = add_switch_row(
        &general_view,
        "Smart paragraphing (tinypar)",
        y,
        target_obj,
        sel!(onSwitchParagraphing:),
        mtm,
    );
    y -= 28.0;
    let sound_switch = add_switch_row(
        &general_view,
        "Play subtle start/stop sounds",
        y,
        target_obj,
        sel!(onSwitchPlaySounds:),
        mtm,
    );

    // Permissions
    y -= 40.0;
    let perm_title = make_label("macOS Permissions", 15.0, true, NSColor::labelColor(), mtm);
    perm_title.setFrame(NSRect::new(NSPoint::new(20.0, y), NSSize::new(250.0, 20.0)));
    general_view.addSubview(&perm_title);

    y -= 30.0;
    let ax_status_label = make_label("Checking Accessibility…", 12.5, false, NSColor::secondaryLabelColor(), mtm);
    ax_status_label.setFrame(NSRect::new(NSPoint::new(20.0, y + 4.0), NSSize::new(260.0, 18.0)));
    general_view.addSubview(&ax_status_label);

    let ax_btn = make_button(
        "Accessibility…",
        NSRect::new(NSPoint::new(280.0, y), NSSize::new(115.0, 26.0)),
        target_obj,
        sel!(onPromptAccessibility:),
        0,
        mtm,
    );
    general_view.addSubview(&ax_btn);

    let mic_btn = make_button(
        "Microphone…",
        NSRect::new(NSPoint::new(400.0, y), NSSize::new(100.0, 26.0)),
        target_obj,
        sel!(onOpenMicPrivacy:),
        0,
        mtm,
    );
    general_view.addSubview(&mic_btn);

    let refresh_btn = make_button(
        "↻",
        NSRect::new(NSPoint::new(505.0, y), NSSize::new(30.0, 26.0)),
        target_obj,
        sel!(onRefreshPermissions:),
        0,
        mtm,
    );
    general_view.addSubview(&refresh_btn);

    let tab1 = unsafe {
        NSTabViewItem::initWithIdentifier(
            NSTabViewItem::alloc(),
            Some(&NSString::from_str("general")),
        )
    };
    tab1.setLabel(&NSString::from_str("General & Hotkeys"));
    tab1.setView(Some(&general_view));
    tabs.addTabViewItem(&tab1);

    // --- Tab 2: Models (en-ru-uk default + 37 other language packs) ---
    let models_view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(560.0, 450.0)),
    );
    let models_header_label = make_label(
        "Default: en-ru-uk (~32 MB). Download additional language packs below:",
        12.5,
        false,
        NSColor::secondaryLabelColor(),
        mtm,
    );
    models_header_label.setFrame(NSRect::new(NSPoint::new(12.0, 420.0), NSSize::new(430.0, 20.0)));
    models_view.addSubview(&models_header_label);

    let folder_btn = make_button(
        "Open Folder",
        NSRect::new(NSPoint::new(448.0, 416.0), NSSize::new(100.0, 26.0)),
        target_obj,
        sel!(onOpenModelsFolder:),
        0,
        mtm,
    );
    models_view.addSubview(&folder_btn);

    let models_scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(12.0, 12.0), NSSize::new(536.0, 396.0)),
    );
    models_scroll.setHasVerticalScroller(true);
    models_scroll.setDrawsBackground(false);

    let row_h = 46.0;
    let total_h = (MODEL_CATALOG.len() as f64) * row_h + 8.0;
    let models_doc_view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, total_h)),
    );

    let mut model_row_buttons = HashMap::new();
    for (idx, spec) in MODEL_CATALOG.iter().enumerate() {
        let row_y = total_h - ((idx + 1) as f64) * row_h;
        let name_lbl = make_label(
            &format!("{}  ({:.1} MB)", spec.id, spec.gz_size_mb),
            13.0,
            true,
            NSColor::labelColor(),
            mtm,
        );
        name_lbl.setFrame(NSRect::new(NSPoint::new(8.0, row_y + 22.0), NSSize::new(320.0, 18.0)));
        models_doc_view.addSubview(&name_lbl);

        let desc_lbl = make_label(
            spec.title,
            11.5,
            false,
            NSColor::secondaryLabelColor(),
            mtm,
        );
        desc_lbl.setFrame(NSRect::new(NSPoint::new(8.0, row_y + 4.0), NSSize::new(330.0, 16.0)));
        models_doc_view.addSubview(&desc_lbl);

        let action_btn = make_button(
            "Download",
            NSRect::new(NSPoint::new(348.0, row_y + 10.0), NSSize::new(96.0, 26.0)),
            target_obj,
            sel!(onSelectOrDownloadModel:),
            idx as isize,
            mtm,
        );
        models_doc_view.addSubview(&action_btn);

        let del_btn = if spec.id != "en-ru-uk" {
            let b = make_button(
                "Delete",
                NSRect::new(NSPoint::new(448.0, row_y + 10.0), NSSize::new(66.0, 26.0)),
                target_obj,
                sel!(onDeleteModel:),
                idx as isize,
                mtm,
            );
            models_doc_view.addSubview(&b);
            Some(b)
        } else {
            None
        };

        model_row_buttons.insert(spec.id.to_string(), (action_btn, del_btn));
    }

    models_scroll.setDocumentView(Some(&models_doc_view));
    models_doc_view.scrollPoint(NSPoint::new(0.0, total_h));
    models_view.addSubview(&models_scroll);

    let tab2 = unsafe {
        NSTabViewItem::initWithIdentifier(
            NSTabViewItem::alloc(),
            Some(&NSString::from_str("models")),
        )
    };
    tab2.setLabel(&NSString::from_str("Models (38 Packs)"));
    tab2.setView(Some(&models_view));
    tabs.addTabViewItem(&tab2);

    // --- Tab 3: History ---
    let hist_view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(560.0, 450.0)),
    );
    let hist_lbl = make_label(
        "Last 30 dictations (stored locally)",
        12.5,
        false,
        NSColor::secondaryLabelColor(),
        mtm,
    );
    hist_lbl.setFrame(NSRect::new(NSPoint::new(12.0, 420.0), NSSize::new(350.0, 20.0)));
    hist_view.addSubview(&hist_lbl);

    let clear_btn = make_button(
        "Clear History",
        NSRect::new(NSPoint::new(438.0, 416.0), NSSize::new(110.0, 26.0)),
        target_obj,
        sel!(onClearHistory:),
        0,
        mtm,
    );
    hist_view.addSubview(&clear_btn);

    let hist_scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(12.0, 12.0), NSSize::new(536.0, 396.0)),
    );
    hist_scroll.setHasVerticalScroller(true);
    hist_scroll.setDrawsBackground(false);

    let history_doc_view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, 396.0)),
    );
    hist_scroll.setDocumentView(Some(&history_doc_view));
    hist_view.addSubview(&hist_scroll);

    let tab3 = unsafe {
        NSTabViewItem::initWithIdentifier(
            NSTabViewItem::alloc(),
            Some(&NSString::from_str("history")),
        )
    };
    tab3.setLabel(&NSString::from_str("History"));
    tab3.setView(Some(&hist_view));
    tabs.addTabViewItem(&tab3);

    if let Some(content) = window.contentView() {
        content.addSubview(&tabs);
    }

    SettingsWidgets {
        window,
        tabs,
        toggle_popup,
        hold_popup,
        lang_popup,
        mic_popup,
        auto_paste_switch,
        restore_clip_switch,
        para_switch,
        sound_switch,
        ax_status_label,
        models_doc_view,
        models_header_label,
        history_doc_view,
        model_row_buttons,
    }
}

fn refresh_settings_if_open(state: &Rc<RefCell<UiState>>, mtm: MainThreadMarker) {
    let st = state.borrow();
    let Some(ref w) = st.settings else {
        return;
    };
    let Some(ref target) = st.target else {
        return;
    };
    let target_obj: &AnyObject = target;
    let snap = &st.snapshot;

    if let Some(idx) = ToggleShortcut::all()
        .iter()
        .position(|s| s == &snap.config.toggle_shortcut)
    {
        w.toggle_popup.selectItemAtIndex(idx as isize);
    }
    if let Some(idx) = HoldKey::all()
        .iter()
        .position(|h| h == &snap.config.hold_key)
    {
        w.hold_popup.selectItemAtIndex(idx as isize);
    }

    // Language popup
    w.lang_popup.removeAllItems();
    let mut lang_titles = vec!["Auto (Detect via tinylid)".to_string()];
    for code in &snap.available_langs {
        lang_titles.push(format!("{} ({code})", lang_display_name(code)));
    }
    let refs: Vec<&str> = lang_titles.iter().map(|s| s.as_str()).collect();
    w.lang_popup.addItemsWithTitles(&make_nsstring_array(&refs));
    if snap.config.selected_language.eq_ignore_ascii_case("auto") {
        w.lang_popup.selectItemAtIndex(0);
    } else if let Some(pos) = snap
        .available_langs
        .iter()
        .position(|c| c.eq_ignore_ascii_case(&snap.config.selected_language))
    {
        w.lang_popup.selectItemAtIndex((pos + 1) as isize);
    }

    // Mic popup
    w.mic_popup.removeAllItems();
    let mut mic_titles = vec!["System Default".to_string()];
    mic_titles.extend(snap.input_devices.iter().cloned());
    let mic_refs: Vec<&str> = mic_titles.iter().map(|s| s.as_str()).collect();
    w.mic_popup.addItemsWithTitles(&make_nsstring_array(&mic_refs));
    if let Some(ref selected_mic) = snap.config.input_device {
        if let Some(pos) = snap.input_devices.iter().position(|d| d == selected_mic) {
            w.mic_popup.selectItemAtIndex((pos + 1) as isize);
        }
    } else {
        w.mic_popup.selectItemAtIndex(0);
    }

    w.auto_paste_switch.setState(if snap.config.auto_paste {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    w.restore_clip_switch
        .setState(if snap.config.restore_clipboard {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    w.para_switch.setState(if snap.config.use_paragraphing {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    w.sound_switch.setState(if snap.config.play_sounds {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });

    if snap.accessibility_ok {
        w.ax_status_label
            .setStringValue(&NSString::from_str("Accessibility: Granted ✓"));
        w.ax_status_label
            .setTextColor(Some(&NSColor::systemGreenColor()));
    } else {
        w.ax_status_label
            .setStringValue(&NSString::from_str("Accessibility: Required for hotkeys & paste"));
        w.ax_status_label
            .setTextColor(Some(&NSColor::systemOrangeColor()));
    }

    // Update Models tab status
    if let Some((ref dl_id, ref file, prog)) = snap.downloading_model {
        w.models_header_label.setStringValue(&NSString::from_str(&format!(
            "Downloading {dl_id} ({file})… {:.0}%",
            prog * 100.0
        )));
    } else {
        w.models_header_label.setStringValue(&NSString::from_str(&format!(
            "Active model: {} • {} installed",
            snap.config.active_model,
            snap.installed_models.len()
        )));
    }

    for spec in MODEL_CATALOG {
        if let Some((action_btn, del_btn)) = w.model_row_buttons.get(spec.id) {
            let installed = snap.installed_models.iter().any(|m| m == spec.id);
            let active = snap.config.active_model == spec.id;
            let downloading_this = snap
                .downloading_model
                .as_ref()
                .is_some_and(|(id, _, _)| id == spec.id);

            if downloading_this {
                let p = snap.downloading_model.as_ref().map(|x| x.2).unwrap_or(0.0);
                action_btn.setTitle(&NSString::from_str(&format!("{:.0}%", p * 100.0)));
                action_btn.setEnabled(false);
            } else if active {
                action_btn.setTitle(&NSString::from_str("Active ✓"));
                action_btn.setEnabled(false);
            } else if installed {
                action_btn.setTitle(&NSString::from_str("Use"));
                action_btn.setEnabled(snap.downloading_model.is_none());
            } else {
                action_btn.setTitle(&NSString::from_str("Download"));
                action_btn.setEnabled(snap.downloading_model.is_none());
            }

            if let Some(del) = del_btn {
                del.setHidden(!installed || active);
                del.setEnabled(snap.downloading_model.is_none());
            }
        }
    }
    let _ = &w.models_doc_view;

    // Rebuild history rows
    let subviews = w.history_doc_view.subviews();
    for view in subviews {
        view.removeFromSuperview();
    }
    let row_h = 54.0;
    let total_h = ((snap.history.len().max(1) as f64) * row_h + 10.0).max(396.0);
    w.history_doc_view.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(520.0, total_h),
    ));

    if snap.history.is_empty() {
        let empty = make_label(
            "No dictations yet. Press ⌥Space or hold Right ⌥ to start.",
            13.0,
            false,
            NSColor::secondaryLabelColor(),
            mtm,
        );
        empty.setFrame(NSRect::new(
            NSPoint::new(12.0, total_h - 40.0),
            NSSize::new(480.0, 20.0),
        ));
        w.history_doc_view.addSubview(&empty);
    } else {
        for (idx, h) in snap.history.iter().enumerate() {
            let row_y = total_h - ((idx + 1) as f64) * row_h;
            let meta = make_label(
                &format!("[{}]", h.language.to_uppercase()),
                11.0,
                true,
                NSColor::systemMintColor(),
                mtm,
            );
            meta.setFrame(NSRect::new(
                NSPoint::new(8.0, row_y + 28.0),
                NSSize::new(64.0, 16.0),
            ));
            w.history_doc_view.addSubview(&meta);

            let txt = make_label(&h.text, 12.5, false, NSColor::labelColor(), mtm);
            txt.setMaximumNumberOfLines(2);
            txt.setFrame(NSRect::new(
                NSPoint::new(76.0, row_y + 8.0),
                NSSize::new(355.0, 38.0),
            ));
            w.history_doc_view.addSubview(&txt);

            let copy_btn = make_button(
                "Copy",
                NSRect::new(NSPoint::new(440.0, row_y + 14.0), NSSize::new(68.0, 26.0)),
                target_obj,
                sel!(onCopyHistory:),
                idx as isize,
                mtm,
            );
            w.history_doc_view.addSubview(&copy_btn);
        }
    }
    w.history_doc_view.scrollPoint(NSPoint::new(0.0, total_h));
}

fn add_switch_row(
    parent: &NSView,
    title: &str,
    y: f64,
    target: &AnyObject,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSSwitch> {
    let lbl = make_label(title, 13.0, false, NSColor::labelColor(), mtm);
    lbl.setFrame(NSRect::new(NSPoint::new(20.0, y + 2.0), NSSize::new(360.0, 20.0)));
    parent.addSubview(&lbl);

    let sw = NSSwitch::initWithFrame(
        NSSwitch::alloc(mtm),
        NSRect::new(NSPoint::new(488.0, y), NSSize::new(42.0, 24.0)),
    );
    unsafe {
        sw.setTarget(Some(target));
        sw.setAction(Some(action));
    }
    parent.addSubview(&sw);
    sw
}

fn make_label(
    text: &str,
    size: f64,
    bold: bool,
    color: Retained<NSColor>,
    mtm: MainThreadMarker,
) -> Retained<NSTextField> {
    let lbl = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let weight = unsafe {
        if bold {
            NSFontWeightSemibold
        } else {
            NSFontWeightMedium
        }
    };
    lbl.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    lbl.setTextColor(Some(&color));
    lbl
}

fn make_button(
    title: &str,
    frame: NSRect,
    target: &AnyObject,
    action: Sel,
    tag: isize,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let btn = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    btn.setFrame(frame);
    btn.setBezelStyle(NSBezelStyle::Push);
    btn.setTag(tag);
    btn
}

fn make_nsstring_array(items: &[&str]) -> Retained<NSArray<NSString>> {
    let arr = NSMutableArray::<NSString>::new();
    for &s in items {
        arr.addObject(&NSString::from_str(s));
    }
    Retained::into_super(arr)
}

fn play_system_sound(name: &str) {
    if let Some(sound) = NSSound::soundNamed(&NSString::from_str(name)) {
        sound.play();
    }
}
