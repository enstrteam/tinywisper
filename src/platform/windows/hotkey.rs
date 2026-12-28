use crate::config::{HoldKey, ToggleShortcut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN,
    LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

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
    thread_id: AtomicU32,
}

impl HotkeyHandle {
    pub fn update_settings(&self, toggle: ToggleShortcut, hold: HoldKey) {
        if let Ok(mut s) = self.shared.settings.lock() {
            s.toggle = toggle;
            s.hold = hold;
        }
        self.shared.hold_down.store(false, Ordering::SeqCst);
        self.shared.hold_aborted.store(false, Ordering::SeqCst);
        self.shared.toggle_down.store(false, Ordering::SeqCst);
        self.shared.swallow_toggle_up.store(false, Ordering::SeqCst);
    }
}

impl Drop for HotkeyHandle {
    fn drop(&mut self) {
        let tid = self.thread_id.load(Ordering::Relaxed);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
    }
}

struct HotkeyShared {
    settings: Mutex<HotkeySettings>,
    recording_active: Arc<AtomicBool>,
    tx: Sender<HotkeyCommand>,
    hold_down: AtomicBool,
    hold_aborted: AtomicBool,
    toggle_down: AtomicBool,
    swallow_toggle_up: AtomicBool,
}

static HOOK_SHARED: OnceLock<Mutex<Option<Arc<HotkeyShared>>>> = OnceLock::new();

pub fn is_accessibility_trusted(_prompt: bool) -> bool {
    true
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
        toggle_down: AtomicBool::new(false),
        swallow_toggle_up: AtomicBool::new(false),
    });

    let slot = HOOK_SHARED.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(Arc::clone(&shared));
    }

    let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    std::thread::Builder::new()
        .name("tinywhisper-hotkey-hook".to_string())
        .spawn(move || unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), std::ptr::null_mut(), 0);
            if hook.is_null() {
                let _ = init_tx.send(Err("SetWindowsHookExW(WH_KEYBOARD_LL) failed".to_string()));
                return;
            }
            let tid = GetCurrentThreadId();
            let _ = init_tx.send(Ok(tid));

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        })
        .map_err(|e| format!("spawn hotkey hook thread: {e}"))?;

    match init_rx.recv() {
        Ok(Ok(tid)) => Ok(HotkeyHandle {
            shared,
            thread_id: AtomicU32::new(tid),
        }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("hotkey hook thread exited unexpectedly".to_string()),
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || lparam == 0 {
        return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
    }

    let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
    // Ignore synthetic events injected by our own SendInput (e.g., Ctrl+V paste).
    if (kb.flags & LLKHF_INJECTED) != 0 {
        return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
    }

    let msg = wparam as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if !is_down && !is_up {
        return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
    }

    let shared = {
        let Some(slot) = HOOK_SHARED.get() else {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        };
        let Ok(guard) = slot.lock() else {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        };
        let Some(s) = guard.as_ref().map(Arc::clone) else {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        };
        s
    };

    let settings = match shared.settings.lock() {
        Ok(g) => g.clone(),
        Err(_) => return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) },
    };

    let vk = kb.vkCode as u16;

    // Escape cancels active recording.
    if is_down && vk == VK_ESCAPE && shared.recording_active.load(Ordering::Relaxed) {
        let _ = shared.tx.send(HotkeyCommand::Cancel);
        return 1;
    }

    // Abort Hold-to-Talk if user presses any non-modifier key while holding the push-to-talk key.
    if is_down
        && shared.hold_down.load(Ordering::Relaxed)
        && !is_modifier_vk(vk)
        && Some(vk) != hold_target_vk(&settings.hold)
    {
        shared.hold_aborted.store(true, Ordering::Relaxed);
        let _ = shared.tx.send(HotkeyCommand::Cancel);
        return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
    }

    // Swallow key-up of a previously swallowed toggle shortcut.
    if is_up && vk == VK_SPACE && shared.swallow_toggle_up.swap(false, Ordering::SeqCst) {
        shared.toggle_down.store(false, Ordering::SeqCst);
        return 1;
    }

    // Toggle shortcut check on Space keydown.
    if vk == VK_SPACE {
        if is_down && matches_toggle(&settings.toggle, kb.flags) {
            if !shared.toggle_down.swap(true, Ordering::SeqCst) {
                let _ = shared.tx.send(HotkeyCommand::Toggle);
            }
            shared.swallow_toggle_up.store(true, Ordering::SeqCst);
            return 1;
        }
        if is_up {
            shared.toggle_down.store(false, Ordering::SeqCst);
        }
    }

    // Hold-to-Talk key check.
    if let Some(target_vk) = hold_target_vk(&settings.hold) {
        if vk == target_vk {
            if is_down {
                if !shared.hold_down.swap(true, Ordering::SeqCst) {
                    shared.hold_aborted.store(false, Ordering::SeqCst);
                    let _ = shared.tx.send(HotkeyCommand::HoldStart);
                }
            } else if is_up && shared.hold_down.swap(false, Ordering::SeqCst) {
                if !shared.hold_aborted.swap(false, Ordering::SeqCst) {
                    let _ = shared.tx.send(HotkeyCommand::HoldStop);
                }
            }
            // Swallow Right Alt so Windows does not activate the active window's menu bar.
            if target_vk == VK_RMENU {
                return 1;
            }
        }
    }

    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn hold_target_vk(hold: &HoldKey) -> Option<u16> {
    match hold {
        HoldKey::RightOption => Some(VK_RMENU),
        HoldKey::RightCommand => Some(VK_RCONTROL),
        HoldKey::FnKey => Some(VK_RSHIFT),
        HoldKey::Disabled => None,
    }
}

fn is_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

fn key_is_down(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

fn matches_toggle(shortcut: &ToggleShortcut, flags: u32) -> bool {
    let alt = (flags & LLKHF_ALTDOWN) != 0 || key_is_down(VK_MENU);
    let ctrl = key_is_down(VK_CONTROL);
    let shift = key_is_down(VK_SHIFT);
    let win = key_is_down(VK_LWIN) || key_is_down(VK_RWIN);
    if win {
        return false;
    }
    match shortcut {
        ToggleShortcut::Disabled => false,
        ToggleShortcut::OptionSpace => alt && !ctrl && !shift,
        ToggleShortcut::ControlSpace => ctrl && !alt && !shift,
        ToggleShortcut::CommandShiftSpace => ctrl && shift && !alt,
    }
}
