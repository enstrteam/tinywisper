use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

const CF_UNICODETEXT: u32 = 13;

pub fn copy_to_clipboard(text: &str) {
    let _ = set_clipboard_text(text);
}

pub fn paste_text(text: &str, restore_clipboard: bool) {
    if text.is_empty() {
        return;
    }
    let previous = if restore_clipboard {
        get_clipboard_text()
    } else {
        None
    };

    if set_clipboard_text(text).is_err() {
        return;
    }
    let expected_seq = unsafe { GetClipboardSequenceNumber() };

    std::thread::spawn(move || {
        wait_for_modifiers_released(Duration::from_millis(500));
        std::thread::sleep(Duration::from_millis(30));
        send_ctrl_v();

        if let Some(prev) = previous {
            std::thread::sleep(Duration::from_millis(1200));
            let current_seq = unsafe { GetClipboardSequenceNumber() };
            if current_seq == expected_seq {
                let _ = set_clipboard_text(&prev);
            }
        }
    });
}

fn open_clipboard_with_retry() -> bool {
    for _ in 0..10 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn get_clipboard_text() -> Option<String> {
    if !open_clipboard_with_retry() {
        return None;
    }
    let result = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            None
        } else {
            let ptr = GlobalLock(handle as _) as *const u16;
            if ptr.is_null() {
                None
            } else {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let s = String::from_utf16_lossy(slice);
                GlobalUnlock(handle as _);
                Some(s)
            }
        }
    };
    unsafe { CloseClipboard() };
    result
}

fn set_clipboard_text(text: &str) -> Result<(), ()> {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = utf16.len() * std::mem::size_of::<u16>();

    if !open_clipboard_with_retry() {
        return Err(());
    }
    let res = unsafe {
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return Err(());
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            CloseClipboard();
            return Err(());
        }
        let dst = GlobalLock(hmem) as *mut u16;
        if dst.is_null() {
            CloseClipboard();
            return Err(());
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem as HANDLE).is_null() {
            CloseClipboard();
            return Err(());
        }
        Ok(())
    };
    unsafe { CloseClipboard() };
    res
}

fn wait_for_modifiers_released(timeout: Duration) {
    let modifiers = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN];
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let any_down = modifiers
            .iter()
            .any(|&vk| (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0);
        if !any_down {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn send_ctrl_v() {
    const VK_V: u16 = 0x56;
    let make_input = |vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make_input(VK_CONTROL, 0),
        make_input(VK_V, 0),
        make_input(VK_V, KEYEVENTF_KEYUP),
        make_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
