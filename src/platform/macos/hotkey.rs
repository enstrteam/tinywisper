use crate::config::{HoldKey, ToggleShortcut};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyCommand {
    Toggle,
    HoldStart,
    HoldStop,
    Cancel,
}

#[derive(Clone)]
pub struct HotkeySettings {
    pub toggle: ToggleShortcut,
    pub hold: HoldKey,
}

pub struct HotkeyHandle {
    shared: Arc<HotkeyShared>,
}

struct HotkeyShared {
    settings: Mutex<HotkeySettings>,
    recording_active: Arc<AtomicBool>,
    tx: Sender<HotkeyCommand>,
    hold_down: AtomicBool,
    hold_aborted: AtomicBool,
    tap_port: Mutex<Option<usize>>, // CFMachPortRef as usize
}

impl HotkeyHandle {
    pub fn update_settings(&self, toggle: ToggleShortcut, hold: HoldKey) {
        if let Ok(mut s) = self.shared.settings.lock() {
            s.toggle = toggle;
            s.hold = hold;
        }
        self.shared.hold_down.store(false, Ordering::SeqCst);
        self.shared.hold_aborted.store(false, Ordering::SeqCst);
    }
}

pub fn is_accessibility_trusted(prompt: bool) -> bool {
    if !prompt {
        return unsafe { AXIsProcessTrusted() };
    }
    unsafe {
        let key = kAXTrustedCheckOptionPrompt;
        let val = kCFBooleanTrue;
        let keys = [key];
        let vals = [val];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        let trusted = AXIsProcessTrustedWithOptions(dict);
        if !dict.is_null() {
            CFRelease(dict);
        }
        trusted
    }
}

pub fn start_hotkey_listener(
    settings: HotkeySettings,
    recording_active: Arc<AtomicBool>,
    tx: Sender<HotkeyCommand>,
) -> Result<HotkeyHandle, String> {
    let shared = Arc::new(HotkeyShared {
        settings: Mutex::new(settings),
        recording_active,
        tx,
        hold_down: AtomicBool::new(false),
        hold_aborted: AtomicBool::new(false),
        tap_port: Mutex::new(None),
    });

    let thread_shared = Arc::clone(&shared);
    let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), String>>();

    std::thread::Builder::new()
        .name("tinywhisper-hotkey-tap".to_string())
        .spawn(move || {
            let mask: u64 = (1 << K_CG_EVENT_KEY_DOWN)
                | (1 << K_CG_EVENT_KEY_UP)
                | (1 << K_CG_EVENT_FLAGS_CHANGED);

            let raw_ptr = Arc::into_raw(Arc::clone(&thread_shared)) as *mut c_void;
            let tap = unsafe {
                CGEventTapCreate(
                    K_CG_HID_EVENT_TAP,
                    K_CG_HEAD_INSERT_EVENT_TAP,
                    K_CG_EVENT_TAP_OPTION_DEFAULT,
                    mask,
                    event_tap_callback,
                    raw_ptr,
                )
            };

            if tap.is_null() {
                unsafe { drop(Arc::from_raw(raw_ptr as *const HotkeyShared)) };
                let _ = init_tx.send(Err(
                    "Accessibility permission required for global hotkeys".to_string(),
                ));
                return;
            }

            if let Ok(mut guard) = thread_shared.tap_port.lock() {
                *guard = Some(tap as usize);
            }

            let source = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0) };
            if source.is_null() {
                let _ = init_tx.send(Err("CFMachPortCreateRunLoopSource failed".to_string()));
                return;
            }

            unsafe {
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                let _ = init_tx.send(Ok(()));
                CFRunLoopRun();
                CFRelease(source);
                CFRelease(tap);
            }
        })
        .map_err(|e| format!("spawn hotkey thread: {e}"))?;

    match init_rx.recv() {
        Ok(Ok(())) => Ok(HotkeyHandle { shared }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("hotkey thread exited unexpectedly".to_string()),
    }
}

unsafe extern "C" fn event_tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void {
    if user_info.is_null() || event.is_null() {
        return event;
    }
    let shared = unsafe { &*(user_info as *const HotkeyShared) };

    if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        if let Ok(guard) = shared.tap_port.lock() {
            if let Some(port) = *guard {
                unsafe { CGEventTapEnable(port as *mut c_void, true) };
            }
        }
        return event;
    }

    let settings = match shared.settings.lock() {
        Ok(g) => g.clone(),
        Err(_) => return event,
    };

    let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
    let flags = unsafe { CGEventGetFlags(event) };

    // Escape cancels active recording.
    if event_type == K_CG_EVENT_KEY_DOWN
        && keycode == KEY_ESCAPE
        && shared.recording_active.load(Ordering::Relaxed)
    {
        let _ = shared.tx.send(HotkeyCommand::Cancel);
        return std::ptr::null_mut();
    }

    // If user is holding the Hold-to-Talk modifier and presses another normal key, abort Hold-to-Talk
    // so normal modifier combinations (like Option+Arrow or Cmd+C) still work seamlessly.
    if event_type == K_CG_EVENT_KEY_DOWN && shared.hold_down.load(Ordering::Relaxed) {
        shared.hold_aborted.store(true, Ordering::Relaxed);
        let _ = shared.tx.send(HotkeyCommand::Cancel);
        return event;
    }

    // Toggle shortcut check on KeyDown (ignore autorepeat).
    if event_type == K_CG_EVENT_KEY_DOWN && matches_toggle(&settings.toggle, keycode, flags) {
        let is_repeat =
            unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) } != 0;
        if !is_repeat {
            let _ = shared.tx.send(HotkeyCommand::Toggle);
        }
        return std::ptr::null_mut();
    }

    // Swallow matching KeyUp for toggle shortcut as well.
    if event_type == K_CG_EVENT_KEY_UP && matches_toggle(&settings.toggle, keycode, flags) {
        return std::ptr::null_mut();
    }

    // Hold-to-Talk modifier tracking via FlagsChanged.
    if event_type == K_CG_EVENT_FLAGS_CHANGED {
        match settings.hold {
            HoldKey::Disabled => {}
            HoldKey::RightOption => {
                if keycode == KEY_RIGHT_OPTION {
                    let pressed = (flags & FLAG_ALTERNATE) != 0;
                    handle_hold_transition(shared, pressed);
                }
            }
            HoldKey::RightCommand => {
                if keycode == KEY_RIGHT_COMMAND {
                    let pressed = (flags & FLAG_COMMAND) != 0;
                    handle_hold_transition(shared, pressed);
                }
            }
            HoldKey::FnKey => {
                if keycode == KEY_FN || keycode == KEY_GLOBE {
                    let pressed = (flags & FLAG_SECONDARY_FN) != 0;
                    handle_hold_transition(shared, pressed);
                }
            }
        }
    }

    event
}

fn handle_hold_transition(shared: &HotkeyShared, pressed: bool) {
    if pressed {
        if !shared.hold_down.swap(true, Ordering::SeqCst) {
            shared.hold_aborted.store(false, Ordering::SeqCst);
            let _ = shared.tx.send(HotkeyCommand::HoldStart);
        }
    } else if shared.hold_down.swap(false, Ordering::SeqCst) {
        if !shared.hold_aborted.swap(false, Ordering::SeqCst) {
            let _ = shared.tx.send(HotkeyCommand::HoldStop);
        }
    }
}

fn matches_toggle(shortcut: &ToggleShortcut, keycode: i64, flags: u64) -> bool {
    if keycode != KEY_SPACE {
        return false;
    }
    let relevant = flags & (FLAG_SHIFT | FLAG_CONTROL | FLAG_ALTERNATE | FLAG_COMMAND);
    match shortcut {
        ToggleShortcut::Disabled => false,
        ToggleShortcut::OptionSpace => relevant == FLAG_ALTERNATE,
        ToggleShortcut::ControlSpace => relevant == FLAG_CONTROL,
        ToggleShortcut::CommandShiftSpace => relevant == (FLAG_COMMAND | FLAG_SHIFT),
    }
}

const KEY_SPACE: i64 = 49;
const KEY_ESCAPE: i64 = 53;
const KEY_RIGHT_COMMAND: i64 = 54;
const KEY_RIGHT_OPTION: i64 = 61;
const KEY_FN: i64 = 63;
const KEY_GLOBE: i64 = 179;

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;

const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;

const FLAG_SHIFT: u64 = 0x0002_0000;
const FLAG_CONTROL: u64 = 0x0004_0000;
const FLAG_ALTERNATE: u64 = 0x0008_0000;
const FLAG_COMMAND: u64 = 0x0010_0000;
const FLAG_SECONDARY_FN: u64 = 0x0080_0000;

type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetFlags(event: *mut c_void) -> u64;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFRunLoopCommonModes: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const u8,
        value_callbacks: *const u8,
    ) -> *const c_void;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRelease(cf: *const c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: *const c_void;
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
}
