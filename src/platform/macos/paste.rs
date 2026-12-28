use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::time::{Duration, Instant};

pub fn copy_to_clipboard(text: &str) {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    let ns_text = NSString::from_str(text);
    unsafe {
        pb.setString_forType(&ns_text, NSPasteboardTypeString);
    }
}

pub fn paste_text(text: &str, restore_clipboard: bool) {
    if text.is_empty() {
        return;
    }
    let pb = NSPasteboard::generalPasteboard();
    let previous = if restore_clipboard {
        unsafe { pb.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string())
    } else {
        None
    };

    pb.clearContents();
    let ns_text = NSString::from_str(text);
    unsafe {
        pb.setString_forType(&ns_text, NSPasteboardTypeString);
    }
    let expected_change_count = pb.changeCount();

    // Perform modifier wait + Cmd+V + optional restore off the UI thread so the main runloop stays fluid.
    std::thread::spawn(move || {
        wait_for_modifiers_released(Duration::from_millis(500));
        std::thread::sleep(Duration::from_millis(30));
        send_cmd_v();

        if let Some(prev) = previous {
            std::thread::sleep(Duration::from_millis(1200));
            let pb = NSPasteboard::generalPasteboard();
            if pb.changeCount() == expected_change_count {
                pb.clearContents();
                let ns_prev = NSString::from_str(&prev);
                unsafe {
                    pb.setString_forType(&ns_prev, NSPasteboardTypeString);
                }
            }
        }
    });
}

fn wait_for_modifiers_released(timeout: Duration) {
    const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE: i32 = 1;
    const MODIFIER_MASK: u64 = 0x0002_0000 // Shift
        | 0x0004_0000 // Control
        | 0x0008_0000 // Option / Alternate
        | 0x0010_0000; // Command

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let flags = unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE) };
        if (flags & MODIFIER_MASK) == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn send_cmd_v() {
    const K_VK_ANSI_V: u16 = 9;
    const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;

    unsafe {
        // Private event source avoids inheriting any physically held Option/Shift keys.
        let source = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
        let key_down = CGEventCreateKeyboardEvent(source, K_VK_ANSI_V, true);
        let key_up = CGEventCreateKeyboardEvent(source, K_VK_ANSI_V, false);
        if !key_down.is_null() && !key_up.is_null() {
            CGEventSetFlags(key_down, K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventSetFlags(key_up, K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventPost(K_CG_HID_EVENT_TAP, key_down);
            std::thread::sleep(Duration::from_millis(12));
            CGEventPost(K_CG_HID_EVENT_TAP, key_up);
        }
        if !key_down.is_null() {
            CFRelease(key_down);
        }
        if !key_up.is_null() {
            CFRelease(key_up);
        }
        if !source.is_null() {
            CFRelease(source);
        }
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
    fn CGEventSourceFlagsState(state_id: i32) -> u64;
    fn CGEventCreateKeyboardEvent(
        source: *mut c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}
