use super::paste::{copy_to_clipboard, paste_text};
use crate::config::{HoldKey, ToggleShortcut};
use crate::models::{MODEL_CATALOG, is_model_installed, lang_display_name};
use crate::ui_types::{UiCommand, UiEvent, UiSnapshot};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateRoundRectRgn, CreateSolidBrush, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject, HBRUSH,
    HFONT, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, Rectangle, RoundRect, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
    TCIF_TEXT, TCITEMW, TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CB_ADDSTRING,
    CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect,
    GetCursorPos, GetMessageW, HICON, HMENU, IDC_ARROW, IDI_APPLICATION, KillTimer, LB_ADDSTRING,
    LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL, LBN_DBLCLK, LBN_SELCHANGE, LBS_NOINTEGRALHEIGHT,
    LBS_NOTIFY, LWA_ALPHA, MA_NOACTIVATE, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SetForegroundWindow,
    SetLayeredWindowAttributes, SetTimer, SetWindowTextW, ShowWindow, SPI_GETWORKAREA,
    SystemParametersInfoW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NOTIFY, WM_NULL, WM_PAINT,
    WM_RBUTTONUP, WM_SETFONT, WM_TIMER, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_UI_EVENT: u32 = WM_APP + 2;
const TIMER_HUD_ANIM: usize = 1;
const TCN_SELCHANGE: u32 = (-551i32) as u32;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

const BAR_COUNT: usize = 9;
const HUD_LOGICAL_W: i32 = 460;
const HUD_LOGICAL_H: i32 = 84;

const ID_TAB: i32 = 100;
const ID_GEN_STATUS: i32 = 101;
const ID_GEN_TOGGLE_CB: i32 = 102;
const ID_GEN_HOLD_CB: i32 = 103;
const ID_GEN_LANG_CB: i32 = 104;
const ID_GEN_MIC_CB: i32 = 105;
const ID_GEN_AUTOPASTE: i32 = 106;
const ID_GEN_RESTORE_CLIP: i32 = 107;
const ID_GEN_PARAGRAPH: i32 = 108;
const ID_GEN_SOUNDS: i32 = 109;
const ID_GEN_TOGGLE_BTN: i32 = 110;
const ID_GEN_FOLDER_BTN: i32 = 111;

const ID_MOD_HEADER: i32 = 201;
const ID_MOD_LIST: i32 = 202;
const ID_MOD_USE_BTN: i32 = 203;
const ID_MOD_DEL_BTN: i32 = 204;
const ID_MOD_FOLDER_BTN: i32 = 205;

const ID_HIST_HEADER: i32 = 301;
const ID_HIST_LIST: i32 = 302;
const ID_HIST_PREVIEW: i32 = 303;
const ID_HIST_COPY_BTN: i32 = 304;
const ID_HIST_CLEAR_BTN: i32 = 305;

const ES_MULTILINE: u32 = 0x0004;
const ES_READONLY: u32 = 0x0800;
const ES_AUTOVSCROLL: u32 = 0x0040;
const DEFAULT_GUI_FONT: i32 = 17;
const COLOR_BTNFACE: i32 = 15;

#[repr(C)]
struct Nmhdr {
    hwnd_from: HWND,
    id_from: usize,
    code: u32,
}

struct SettingsControls {
    hwnd: HWND,
    tab: HWND,
    font: HFONT,
    general_ctrls: Vec<HWND>,
    models_ctrls: Vec<HWND>,
    history_ctrls: Vec<HWND>,
    status_lbl: HWND,
    toggle_cb: HWND,
    hold_cb: HWND,
    lang_cb: HWND,
    mic_cb: HWND,
    autopaste_chk: HWND,
    restore_clip_chk: HWND,
    para_chk: HWND,
    sounds_chk: HWND,
    toggle_btn: HWND,
    mod_header_lbl: HWND,
    mod_list: HWND,
    hist_list: HWND,
    hist_preview: HWND,
    active_tab: usize,
}

struct WinUiState {
    snapshot: UiSnapshot,
    rms_bits: Arc<AtomicU32>,
    cmd_tx: Sender<UiCommand>,
    event_queue: Arc<Mutex<VecDeque<UiEvent>>>,
    tray_hwnd: HWND,
    hud_hwnd: HWND,
    settings: Option<SettingsControls>,
    hud_visible: bool,
    hud_status: String,
    hud_language: String,
    hud_text: String,
    hud_hint: String,
    hud_bars: [f32; BAR_COUNT],
    last_tick: Instant,
    updating_controls: bool,
    icon_handle: HICON,
}

thread_local! {
    static UI_STATE: RefCell<Option<Rc<RefCell<WinUiState>>>> = const { RefCell::new(None) };
}

pub fn run_app(
    initial_snapshot: UiSnapshot,
    rms_bits: Arc<AtomicU32>,
    cmd_tx: Sender<UiCommand>,
    ev_rx: Receiver<UiEvent>,
) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_TAB_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);
    }

    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let icon_handle = unsafe {
        let custom = windows_sys::Win32::UI::WindowsAndMessaging::LoadImageW(
            hinst,
            1usize as *const u16,
            1, // IMAGE_ICON
            0,
            0,
            0x0000_0040 | 0x0000_8000, // LR_DEFAULTSIZE | LR_SHARED
        );
        if !custom.is_null() {
            custom as HICON
        } else {
            windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW(
                std::ptr::null_mut(),
                IDI_APPLICATION,
            )
        }
    };

    register_classes(hinst, icon_handle);

    let tray_class = wide("TinyWisperTrayClass");
    let tray_title = wide("TinyWisper");
    let tray_hwnd = unsafe {
        CreateWindowExW(
            0,
            tray_class.as_ptr(),
            tray_title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };

    let hud_class = wide("TinyWisperHudClass");
    let hud_title = wide("TinyWisper HUD");
    let hud_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            hud_class.as_ptr(),
            hud_title.as_ptr(),
            WS_POPUP,
            0,
            0,
            HUD_LOGICAL_W,
            HUD_LOGICAL_H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    unsafe {
        SetLayeredWindowAttributes(hud_hwnd, 0, 238, LWA_ALPHA);
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hud_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }

    let event_queue = Arc::new(Mutex::new(VecDeque::new()));
    let state = Rc::new(RefCell::new(WinUiState {
        snapshot: initial_snapshot,
        rms_bits,
        cmd_tx,
        event_queue: Arc::clone(&event_queue),
        tray_hwnd,
        hud_hwnd,
        settings: None,
        hud_visible: false,
        hud_status: String::new(),
        hud_language: String::new(),
        hud_text: String::new(),
        hud_hint: String::new(),
        hud_bars: [0.0; BAR_COUNT],
        last_tick: Instant::now(),
        updating_controls: false,
        icon_handle,
    }));

    UI_STATE.with(|cell| {
        *cell.borrow_mut() = Some(Rc::clone(&state));
    });

    add_tray_icon(tray_hwnd, icon_handle, "TinyWisper — Starting…");

    // Forward UiEvent receiver to the Win32 main thread via PostMessageW.
    let tray_addr = Arc::new(AtomicUsize::new(tray_hwnd as usize));
    let queue_clone = Arc::clone(&event_queue);
    std::thread::Builder::new()
        .name("tinywisper-win-ui-bridge".to_string())
        .spawn(move || {
            while let Ok(ev) = ev_rx.recv() {
                if let Ok(mut q) = queue_clone.lock() {
                    q.push_back(ev);
                }
                let hwnd = tray_addr.load(Ordering::Relaxed) as HWND;
                if !hwnd.is_null() {
                    unsafe {
                        PostMessageW(hwnd, WM_APP_UI_EVENT, 0, 0);
                    }
                }
            }
        })
        .ok();

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    remove_tray_icon(tray_hwnd);
    UI_STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

fn register_classes(hinst: *mut c_void, icon: HICON) {
    unsafe {
        let arrow = windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW(
            std::ptr::null_mut(),
            IDC_ARROW,
        );

        let tray_cls = wide("TinyWisperTrayClass");
        let wc_tray = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: arrow,
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: tray_cls.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc_tray);

        let hud_cls = wide("TinyWisperHudClass");
        let wc_hud = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(hud_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: arrow,
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: hud_cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc_hud);

        let set_cls = wide("TinyWisperSettingsClass");
        let wc_set = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(settings_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: arrow,
            hbrBackground: (COLOR_BTNFACE + 1) as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: set_cls.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc_set);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_UI_EVENT => {
            drain_ui_events();
            0
        }
        WM_APP_TRAY => {
            let ev = lparam as u32;
            if ev == WM_LBUTTONDBLCLK {
                open_settings_window();
            } else if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_TIMER if wparam == TIMER_HUD_ANIM => {
            UI_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    let mut st = state.borrow_mut();
                    let rms = f32::from_bits(st.rms_bits.load(Ordering::Relaxed));
                    let dt = st.last_tick.elapsed().as_secs_f32().clamp(0.01, 0.1);
                    st.last_tick = Instant::now();
                    let t = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f32())
                        .unwrap_or(0.0);
                    let active = st.snapshot.is_recording;
                    for (i, bar) in st.hud_bars.iter_mut().enumerate() {
                        let phase = i as f32 * 0.72;
                        let wave = 0.55 + 0.45 * (t * 6.5 + phase).sin();
                        let target = if active {
                            (0.12 + (rms * 5.2).min(0.88) * wave).clamp(0.1, 1.0)
                        } else {
                            (0.18 + 0.25 * (t * 4.5 + phase).sin().abs()).clamp(0.1, 0.6)
                        };
                        let alpha = (dt * 18.0).clamp(0.15, 0.85);
                        *bar = *bar * (1.0 - alpha) + target * alpha;
                    }
                }
            });
            unsafe {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_PAINT => {
            paint_hud(hwnd);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_CTLCOLORSTATIC => {
            unsafe {
                SetBkMode(wparam as _, TRANSPARENT as i32);
                GetStockObject(NULL_BRUSH) as isize
            }
        }
        WM_NOTIFY => {
            let hdr = unsafe { &*(lparam as *const Nmhdr) };
            if hdr.id_from == ID_TAB as usize && hdr.code == TCN_SELCHANGE {
                UI_STATE.with(|cell| {
                    if let Some(state) = cell.borrow().as_ref() {
                        let mut st = state.borrow_mut();
                        if let Some(ref mut w) = st.settings {
                            let sel = unsafe {
                                windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                                    w.tab,
                                    TCM_GETCURSEL,
                                    0,
                                    0,
                                )
                            } as usize;
                            w.active_tab = sel;
                            apply_tab_visibility(w);
                        }
                    }
                });
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let notif = ((wparam >> 16) & 0xFFFF) as u32;
            handle_settings_command(id, notif);
            0
        }
        WM_DESTROY => {
            UI_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    let mut st = state.borrow_mut();
                    if let Some(w) = st.settings.take() {
                        unsafe { DeleteObject(w.font as _) };
                    }
                }
            });
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn drain_ui_events() {
    let events: Vec<UiEvent> = UI_STATE.with(|cell| {
        let Some(state) = cell.borrow().as_ref().cloned() else {
            return Vec::new();
        };
        let st = state.borrow();
        let Ok(mut q) = st.event_queue.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    });

    for ev in events {
        handle_ui_event(ev);
    }
}

fn handle_ui_event(ev: UiEvent) {
    UI_STATE.with(|cell| {
        let Some(state) = cell.borrow().as_ref().cloned() else {
            return;
        };
        let mut st = state.borrow_mut();
        match ev {
            UiEvent::Snapshot(snap) => {
                let tip = format!("TinyWisper — {}", snap.engine_status);
                update_tray_tooltip(st.tray_hwnd, st.icon_handle, &tip);
                st.snapshot = snap;
                refresh_settings_if_open(&mut st);
            }
            UiEvent::HudShow {
                status,
                language,
                hint,
                play_sound,
            } => {
                st.hud_status = status;
                st.hud_language = language;
                st.hud_text.clear();
                st.hud_hint = hint;
                show_hud(&mut st);
                if play_sound {
                    play_subtle_sound(true);
                }
            }
            UiEvent::HudUpdate {
                text,
                language,
                status,
            } => {
                st.hud_text = text;
                st.hud_language = language;
                if let Some(s) = status {
                    st.hud_status = s;
                }
                if st.hud_visible {
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                            st.hud_hwnd,
                            std::ptr::null(),
                            0,
                        );
                    }
                }
            }
            UiEvent::HudProcessing { status } => {
                st.hud_status = status;
                if st.hud_visible {
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                            st.hud_hwnd,
                            std::ptr::null(),
                            0,
                        );
                    }
                }
            }
            UiEvent::HudHide => {
                hide_hud(&mut st);
            }
            UiEvent::DictationFinished {
                text,
                auto_paste,
                restore_clipboard,
                play_sound,
            } => {
                hide_hud(&mut st);
                if play_sound {
                    play_subtle_sound(false);
                }
                if !text.is_empty() {
                    if auto_paste {
                        paste_text(&text, restore_clipboard);
                    } else {
                        copy_to_clipboard(&text);
                    }
                }
            }
            UiEvent::ErrorBanner(msg) => {
                hide_hud(&mut st);
                let title = wide("TinyWisper");
                let body = wide(&msg);
                unsafe {
                    MessageBoxW(st.tray_hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
                }
            }
        }
    });
}

fn show_hud(st: &mut WinUiState) {
    let dpi = unsafe { GetDpiForWindow(st.hud_hwnd) }.max(96) as i32;
    let scale = |px: i32| (px * dpi) / 96;
    let w = scale(HUD_LOGICAL_W);
    let h = scale(HUD_LOGICAL_H);

    let mut wa = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
    }
    let x = wa.left + ((wa.right - wa.left) - w) / 2;
    let y = wa.bottom - h - scale(28);

    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, scale(18), scale(18));
        SetWindowRgn(st.hud_hwnd, rgn, 1);
        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos(
            st.hud_hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            0x0010 | 0x0004, // SWP_NOACTIVATE | SWP_NOZORDER
        );
        ShowWindow(st.hud_hwnd, SW_SHOWNOACTIVATE);
        SetTimer(st.hud_hwnd, TIMER_HUD_ANIM, 33, None);
    }
    st.hud_visible = true;
}

fn hide_hud(st: &mut WinUiState) {
    if st.hud_visible {
        unsafe {
            KillTimer(st.hud_hwnd, TIMER_HUD_ANIM);
            ShowWindow(st.hud_hwnd, SW_HIDE);
        }
        st.hud_visible = false;
    }
}

fn paint_hud(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    let sc = |px: i32| (px * dpi) / 96;

    unsafe {
        let mem_dc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem_dc, bmp as _);

        let bg_brush = CreateSolidBrush(rgb(24, 26, 34));
        FillRect(mem_dc, &rc, bg_brush);
        DeleteObject(bg_brush as _);

        let border_pen = CreatePen(PS_SOLID as i32, sc(1).max(1), rgb(56, 64, 82));
        let old_pen = SelectObject(mem_dc, border_pen as _);
        let old_br = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
        RoundRect(mem_dc, 0, 0, w, h, sc(18), sc(18));
        SelectObject(mem_dc, old_br);
        SelectObject(mem_dc, old_pen);
        DeleteObject(border_pen as _);

        UI_STATE.with(|cell| {
            let Some(state) = cell.borrow().as_ref().cloned() else {
                return;
            };
            let st = state.borrow();

            // Draw 9 animated waveform bars on the left.
            let bar_brush = CreateSolidBrush(rgb(76, 194, 255));
            let bar_w = sc(4).max(2);
            let bar_gap = sc(4).max(2);
            let start_x = sc(18);
            let center_y = h / 2;
            let max_bar_h = sc(42);
            for (i, &amp) in st.hud_bars.iter().enumerate() {
                let bh = (max_bar_h as f32 * amp).round() as i32;
                let bh = bh.max(sc(6));
                let bx = start_x + (i as i32) * (bar_w + bar_gap);
                let by = center_y - bh / 2;
                let r = RECT {
                    left: bx,
                    top: by,
                    right: bx + bar_w,
                    bottom: by + bh,
                };
                FillRect(mem_dc, &r, bar_brush);
            }
            DeleteObject(bar_brush as _);

            SetBkMode(mem_dc, TRANSPARENT as i32);

            let top_font = make_ui_font(dpi, 10, 600);
            let old_font = SelectObject(mem_dc, top_font as _);
            SetTextColor(mem_dc, rgb(142, 214, 255));
            let lang_label = lang_display_name(&st.hud_language);
            let top_line = format!("{}  •  {}", st.hud_status, lang_label);
            let mut top_w = wide(&top_line);
            let text_x = sc(102);
            let mut top_rc = RECT {
                left: text_x,
                top: sc(14),
                right: w - sc(16),
                bottom: sc(36),
            };
            DrawTextW(
                mem_dc,
                top_w.as_mut_ptr(),
                -1,
                &mut top_rc,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(mem_dc, old_font);
            DeleteObject(top_font as _);

            let body_font = make_ui_font(dpi, 10, 400);
            let old_font2 = SelectObject(mem_dc, body_font as _);
            let (body_str, body_color) = if st.hud_text.trim().is_empty() {
                (st.hud_hint.clone(), rgb(168, 176, 194))
            } else {
                (st.hud_text.clone(), rgb(242, 244, 248))
            };
            SetTextColor(mem_dc, body_color);
            let mut body_w = wide(&body_str);
            let mut body_rc = RECT {
                left: text_x,
                top: sc(38),
                right: w - sc(16),
                bottom: h - sc(14),
            };
            DrawTextW(
                mem_dc,
                body_w.as_mut_ptr(),
                -1,
                &mut body_rc,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(mem_dc, old_font2);
            DeleteObject(body_font as _);
        });

        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(bmp as _);
        DeleteDC(mem_dc);
        EndPaint(hwnd, &ps);
    }
}

fn show_tray_menu(hwnd: HWND) {
    let menu_choice: i32 = UI_STATE.with(|cell| {
        let Some(state) = cell.borrow().as_ref().cloned() else {
            return 0;
        };
        let st = state.borrow();
        let snap = &st.snapshot;

        unsafe {
            let menu = CreatePopupMenu();

            let status_txt = wide(&format!("TinyWisper — {}", snap.engine_status));
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, status_txt.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());

            let rec_txt = if snap.is_recording {
                wide("Stop Dictation")
            } else {
                wide("Start Dictation")
            };
            AppendMenuW(menu, MF_STRING, 1, rec_txt.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());

            // Language submenu
            let lang_menu = CreatePopupMenu();
            let auto_flag = if snap.config.selected_language.eq_ignore_ascii_case("auto") {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let auto_lbl = wide("Auto (Detect via tinylid)");
            AppendMenuW(lang_menu, auto_flag, 100, auto_lbl.as_ptr());
            AppendMenuW(lang_menu, MF_SEPARATOR, 0, std::ptr::null());
            for (idx, code) in snap.available_langs.iter().enumerate() {
                let checked = snap.config.selected_language.eq_ignore_ascii_case(code);
                let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                let lbl = wide(&format!("{} ({code})", lang_display_name(code)));
                AppendMenuW(lang_menu, flags, 101 + idx, lbl.as_ptr());
            }
            let lang_title = wide("Language");
            AppendMenuW(menu, MF_POPUP, lang_menu as usize, lang_title.as_ptr());

            // Model submenu
            let model_menu = CreatePopupMenu();
            for (idx, spec) in MODEL_CATALOG.iter().enumerate() {
                if !is_model_installed(spec.id) && snap.config.active_model != spec.id {
                    continue;
                }
                let flags = if snap.config.active_model == spec.id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let lbl = wide(&format!("{} — {}", spec.id, spec.title));
                AppendMenuW(model_menu, flags, 200 + idx, lbl.as_ptr());
            }
            let model_title = wide("Model");
            AppendMenuW(menu, MF_POPUP, model_menu as usize, model_title.as_ptr());

            // Microphone submenu
            let mic_menu = CreatePopupMenu();
            let def_flags = if snap.config.input_device.is_none() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let def_lbl = wide("System Default");
            AppendMenuW(mic_menu, def_flags, 300, def_lbl.as_ptr());
            AppendMenuW(mic_menu, MF_SEPARATOR, 0, std::ptr::null());
            for (idx, dev) in snap.input_devices.iter().enumerate() {
                let checked = snap.config.input_device.as_deref() == Some(dev.as_str());
                let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                let lbl = wide(dev);
                AppendMenuW(mic_menu, flags, 301 + idx, lbl.as_ptr());
            }
            let mic_title = wide("Microphone");
            AppendMenuW(menu, MF_POPUP, mic_menu as usize, mic_title.as_ptr());

            // Recent Dictations submenu
            let hist_menu = CreatePopupMenu();
            if snap.history.is_empty() {
                let empty_lbl = wide("No dictations yet");
                AppendMenuW(hist_menu, MF_STRING | MF_GRAYED, 0, empty_lbl.as_ptr());
            } else {
                for (idx, item) in snap.history.iter().take(10).enumerate() {
                    let preview: String = item.text.chars().take(48).collect();
                    let suffix = if item.text.chars().count() > 48 { "…" } else { "" };
                    let lbl = wide(&format!("[{}] {preview}{suffix}", item.language));
                    AppendMenuW(hist_menu, MF_STRING, 400 + idx, lbl.as_ptr());
                }
                AppendMenuW(hist_menu, MF_SEPARATOR, 0, std::ptr::null());
                let clr_lbl = wide("Clear History");
                AppendMenuW(hist_menu, MF_STRING, 4, clr_lbl.as_ptr());
            }
            let hist_title = wide("Recent Dictations");
            AppendMenuW(menu, MF_POPUP, hist_menu as usize, hist_title.as_ptr());

            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            let set_lbl = wide("Settings…");
            AppendMenuW(menu, MF_STRING, 2, set_lbl.as_ptr());
            let dir_lbl = wide("Open Models Folder");
            AppendMenuW(menu, MF_STRING, 3, dir_lbl.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            let quit_lbl = wide("Quit TinyWisper");
            AppendMenuW(menu, MF_STRING, 5, quit_lbl.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            cmd
        }
    });

    if menu_choice <= 0 {
        return;
    }

    match menu_choice {
        1 => send_cmd(UiCommand::ToggleDictation),
        2 => open_settings_window(),
        3 => send_cmd(UiCommand::OpenModelsDir),
        4 => send_cmd(UiCommand::ClearHistory),
        5 => unsafe { PostQuitMessage(0) },
        100 => send_cmd(UiCommand::SelectLanguage("auto".to_string())),
        101..=199 => {
            let idx = (menu_choice - 101) as usize;
            UI_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(code) = state.borrow().snapshot.available_langs.get(idx) {
                        let _ = state
                            .borrow()
                            .cmd_tx
                            .send(UiCommand::SelectLanguage(code.clone()));
                    }
                }
            });
        }
        200..=299 => {
            let idx = (menu_choice - 200) as usize;
            if let Some(spec) = MODEL_CATALOG.get(idx) {
                send_cmd(UiCommand::SelectModel(spec.id.to_string()));
            }
        }
        300 => send_cmd(UiCommand::SelectMic(None)),
        301..=399 => {
            let idx = (menu_choice - 301) as usize;
            UI_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(dev) = state.borrow().snapshot.input_devices.get(idx) {
                        let _ = state.borrow().cmd_tx.send(UiCommand::SelectMic(Some(dev.clone())));
                    }
                }
            });
        }
        400..=499 => {
            let idx = (menu_choice - 400) as usize;
            send_cmd(UiCommand::CopyHistory(idx));
        }
        _ => {}
    }
}

fn open_settings_window() {
    UI_STATE.with(|cell| {
        let Some(state) = cell.borrow().as_ref().cloned() else {
            return;
        };
        let mut st = state.borrow_mut();
        if st.settings.is_none() {
            let ctrls = create_settings_window(st.tray_hwnd);
            st.settings = Some(ctrls);
        }
        refresh_settings_if_open(&mut st);
        if let Some(ref w) = st.settings {
            unsafe {
                ShowWindow(w.hwnd, SW_SHOW);
                SetForegroundWindow(w.hwnd);
            }
        }
    });
}

fn create_settings_window(owner_tray: HWND) -> SettingsControls {
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let cls = wide("TinyWisperSettingsClass");
    let title = wide("TinyWisper Settings");

    let base_dpi = unsafe { GetDpiForWindow(owner_tray) }.max(96) as i32;
    let sc0 = |px: i32| (px * base_dpi) / 96;
    let win_w = sc0(590);
    let win_h = sc0(530);

    let mut wa = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
    }
    let wx = wa.left + ((wa.right - wa.left) - win_w) / 2;
    let wy = wa.top + ((wa.bottom - wa.top) - win_h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            wx,
            wy,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };

    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(base_dpi) as i32;
    let sc = |px: i32| (px * dpi) / 96;
    let font = make_ui_font(dpi, 9, 400);

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: win_w,
        bottom: win_h,
    };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let cw = rc.right - rc.left;
    let ch = rc.bottom - rc.top;

    let tab_cls = wide("SysTabControl32");
    let tab = unsafe {
        CreateWindowExW(
            0,
            tab_cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            sc(12),
            sc(10),
            cw - sc(24),
            ch - sc(22),
            hwnd,
            ID_TAB as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(tab, font);

    for (idx, label) in ["General & Hotkeys", "Models (38 Packs)", "History"]
        .iter()
        .enumerate()
    {
        let mut txt = wide(label);
        let item = TCITEMW {
            mask: TCIF_TEXT,
            dwState: 0,
            dwStateMask: 0,
            pszText: txt.as_mut_ptr(),
            cchTextMax: 0,
            iImage: -1,
            lParam: 0,
        };
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                tab,
                TCM_INSERTITEMW,
                idx,
                &item as *const TCITEMW as LPARAM,
            );
        }
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(tab, TCM_SETCURSEL, 0, 0);
    }

    let left = sc(28);
    let ctrl_w = cw - sc(56);
    let lbl_w = sc(160);
    let cb_x = left + lbl_w + sc(8);
    let cb_w = ctrl_w - lbl_w - sc(8);

    // --- Tab 1: General & Hotkeys ---
    let mut general_ctrls = Vec::new();
    let status_lbl = make_static(hwnd, hinst, font, ID_GEN_STATUS, "Status: Starting…", left, sc(52), ctrl_w, sc(22));
    general_ctrls.push(status_lbl);

    let l1 = make_static(hwnd, hinst, font, 0, "Toggle Dictation:", left, sc(90), lbl_w, sc(22));
    let toggle_cb = make_combobox(hwnd, hinst, font, ID_GEN_TOGGLE_CB, cb_x, sc(86), cb_w, sc(160));
    for t in ToggleShortcut::all() {
        cb_add(toggle_cb, t.label());
    }
    general_ctrls.extend([l1, toggle_cb]);

    let l2 = make_static(hwnd, hinst, font, 0, "Hold-to-Talk Key:", left, sc(126), lbl_w, sc(22));
    let hold_cb = make_combobox(hwnd, hinst, font, ID_GEN_HOLD_CB, cb_x, sc(122), cb_w, sc(160));
    for hk in HoldKey::all() {
        cb_add(hold_cb, hk.label());
    }
    general_ctrls.extend([l2, hold_cb]);

    let l3 = make_static(hwnd, hinst, font, 0, "Language:", left, sc(162), lbl_w, sc(22));
    let lang_cb = make_combobox(hwnd, hinst, font, ID_GEN_LANG_CB, cb_x, sc(158), cb_w, sc(220));
    general_ctrls.extend([l3, lang_cb]);

    let l4 = make_static(hwnd, hinst, font, 0, "Microphone:", left, sc(198), lbl_w, sc(22));
    let mic_cb = make_combobox(hwnd, hinst, font, ID_GEN_MIC_CB, cb_x, sc(194), cb_w, sc(200));
    general_ctrls.extend([l4, mic_cb]);

    let autopaste_chk = make_checkbox(
        hwnd,
        hinst,
        font,
        ID_GEN_AUTOPASTE,
        "Auto-paste recognized text into active window (Ctrl+V)",
        left,
        sc(242),
        ctrl_w,
        sc(24),
    );
    let restore_clip_chk = make_checkbox(
        hwnd,
        hinst,
        font,
        ID_GEN_RESTORE_CLIP,
        "Restore previous clipboard contents after pasting",
        left,
        sc(274),
        ctrl_w,
        sc(24),
    );
    let para_chk = make_checkbox(
        hwnd,
        hinst,
        font,
        ID_GEN_PARAGRAPH,
        "Automatic paragraphing for long dictations (tinypar)",
        left,
        sc(306),
        ctrl_w,
        sc(24),
    );
    let sounds_chk = make_checkbox(
        hwnd,
        hinst,
        font,
        ID_GEN_SOUNDS,
        "Play subtle start / finish sound cues",
        left,
        sc(338),
        ctrl_w,
        sc(24),
    );
    general_ctrls.extend([autopaste_chk, restore_clip_chk, para_chk, sounds_chk]);

    let toggle_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_GEN_TOGGLE_BTN,
        "Start Dictation",
        left,
        sc(388),
        sc(160),
        sc(30),
    );
    let gen_folder_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_GEN_FOLDER_BTN,
        "Open Models Folder",
        left + sc(172),
        sc(388),
        sc(160),
        sc(30),
    );
    general_ctrls.extend([toggle_btn, gen_folder_btn]);

    // --- Tab 2: Models ---
    let mut models_ctrls = Vec::new();
    let mod_header_lbl = make_static(
        hwnd,
        hinst,
        font,
        ID_MOD_HEADER,
        "Default: en-ru-uk (~31.9 MB). Select a model below:",
        left,
        sc(52),
        ctrl_w,
        sc(22),
    );
    let mod_list = make_listbox(hwnd, hinst, font, ID_MOD_LIST, left, sc(82), ctrl_w, ch - sc(150));
    let mod_use_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_MOD_USE_BTN,
        "Use / Download Selected",
        left,
        ch - sc(58),
        sc(175),
        sc(30),
    );
    let mod_del_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_MOD_DEL_BTN,
        "Delete Selected",
        left + sc(187),
        ch - sc(58),
        sc(135),
        sc(30),
    );
    let mod_folder_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_MOD_FOLDER_BTN,
        "Open Folder",
        left + sc(334),
        ch - sc(58),
        sc(120),
        sc(30),
    );
    models_ctrls.extend([mod_header_lbl, mod_list, mod_use_btn, mod_del_btn, mod_folder_btn]);

    // --- Tab 3: History ---
    let mut history_ctrls = Vec::new();
    let hist_header_lbl = make_static(
        hwnd,
        hinst,
        font,
        ID_HIST_HEADER,
        "Last 30 dictations (stored locally)",
        left,
        sc(52),
        ctrl_w,
        sc(22),
    );
    let list_h = (ch - sc(160)) / 2;
    let hist_list = make_listbox(hwnd, hinst, font, ID_HIST_LIST, left, sc(82), ctrl_w, list_h);
    let hist_preview = make_readonly_edit(
        hwnd,
        hinst,
        font,
        ID_HIST_PREVIEW,
        left,
        sc(90) + list_h,
        ctrl_w,
        ch - sc(160) - list_h,
    );
    let hist_copy_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_HIST_COPY_BTN,
        "Copy Selected",
        left,
        ch - sc(58),
        sc(140),
        sc(30),
    );
    let hist_clear_btn = make_button(
        hwnd,
        hinst,
        font,
        ID_HIST_CLEAR_BTN,
        "Clear History",
        left + sc(152),
        ch - sc(58),
        sc(130),
        sc(30),
    );
    history_ctrls.extend([
        hist_header_lbl,
        hist_list,
        hist_preview,
        hist_copy_btn,
        hist_clear_btn,
    ]);

    let ctrls = SettingsControls {
        hwnd,
        tab,
        font,
        general_ctrls,
        models_ctrls,
        history_ctrls,
        status_lbl,
        toggle_cb,
        hold_cb,
        lang_cb,
        mic_cb,
        autopaste_chk,
        restore_clip_chk,
        para_chk,
        sounds_chk,
        toggle_btn,
        mod_header_lbl,
        mod_list,
        hist_list,
        hist_preview,
        active_tab: 0,
    };
    apply_tab_visibility(&ctrls);
    ctrls
}

fn apply_tab_visibility(w: &SettingsControls) {
    let show_set = |list: &[HWND], visible: bool| {
        let cmd = if visible { SW_SHOW } else { SW_HIDE };
        for &h in list {
            unsafe { ShowWindow(h, cmd) };
        }
    };
    show_set(&w.general_ctrls, w.active_tab == 0);
    show_set(&w.models_ctrls, w.active_tab == 1);
    show_set(&w.history_ctrls, w.active_tab == 2);
}

fn refresh_settings_if_open(st: &mut WinUiState) {
    let Some(ref w) = st.settings else {
        return;
    };
    st.updating_controls = true;
    let snap = &st.snapshot;

    set_text(
        w.status_lbl,
        &format!("Status: {}  •  Hotkeys active", snap.engine_status),
    );
    set_text(
        w.toggle_btn,
        if snap.is_recording {
            "Stop Dictation"
        } else {
            "Start Dictation"
        },
    );

    if let Some(idx) = ToggleShortcut::all()
        .iter()
        .position(|s| s == &snap.config.toggle_shortcut)
    {
        cb_select(w.toggle_cb, idx);
    }
    if let Some(idx) = HoldKey::all().iter().position(|h| h == &snap.config.hold_key) {
        cb_select(w.hold_cb, idx);
    }

    // Language ComboBox
    cb_reset(w.lang_cb);
    cb_add(w.lang_cb, "Auto (Detect via tinylid)");
    let mut lang_sel = 0usize;
    for (idx, code) in snap.available_langs.iter().enumerate() {
        cb_add(w.lang_cb, &format!("{} ({code})", lang_display_name(code)));
        if snap.config.selected_language.eq_ignore_ascii_case(code) {
            lang_sel = idx + 1;
        }
    }
    cb_select(w.lang_cb, lang_sel);

    // Microphone ComboBox
    cb_reset(w.mic_cb);
    cb_add(w.mic_cb, "System Default");
    let mut mic_sel = 0usize;
    for (idx, dev) in snap.input_devices.iter().enumerate() {
        cb_add(w.mic_cb, dev);
        if snap.config.input_device.as_deref() == Some(dev.as_str()) {
            mic_sel = idx + 1;
        }
    }
    cb_select(w.mic_cb, mic_sel);

    set_check(w.autopaste_chk, snap.config.auto_paste);
    set_check(w.restore_clip_chk, snap.config.restore_clipboard);
    set_check(w.para_chk, snap.config.use_paragraphing);
    set_check(w.sounds_chk, snap.config.play_sounds);

    // Models ListBox
    if let Some((ref id, ref file, prog)) = snap.downloading_model {
        set_text(
            w.mod_header_lbl,
            &format!("Downloading {id} ({file}) — {:.0}%", prog * 100.0),
        );
    } else {
        set_text(
            w.mod_header_lbl,
            "Default: en-ru-uk (~31.9 MB). Select a pack below:",
        );
    }
    let prev_mod_sel = lb_get_sel(w.mod_list);
    lb_reset(w.mod_list);
    let mut active_idx = 0usize;
    for (idx, spec) in MODEL_CATALOG.iter().enumerate() {
        let tag = if snap.config.active_model == spec.id {
            active_idx = idx;
            "[Active]"
        } else if is_model_installed(spec.id) {
            "[Installed]"
        } else {
            "[Download]"
        };
        lb_add(
            w.mod_list,
            &format!("{tag}  {}  ({:.1} MB) — {}", spec.id, spec.gz_size_mb, spec.title),
        );
    }
    lb_select(w.mod_list, prev_mod_sel.unwrap_or(active_idx));

    // History ListBox
    let prev_hist_sel = lb_get_sel(w.hist_list).unwrap_or(0);
    lb_reset(w.hist_list);
    for entry in &snap.history {
        let preview: String = entry.text.replace('\n', " ").chars().take(64).collect();
        let suffix = if entry.text.chars().count() > 64 { "…" } else { "" };
        lb_add(w.hist_list, &format!("[{}] {preview}{suffix}", entry.language));
    }
    if !snap.history.is_empty() {
        let sel = prev_hist_sel.min(snap.history.len() - 1);
        lb_select(w.hist_list, sel);
        set_text(w.hist_preview, &snap.history[sel].text);
    } else {
        set_text(w.hist_preview, "");
    }

    st.updating_controls = false;
}

fn handle_settings_command(id: i32, notif: u32) {
    UI_STATE.with(|cell| {
        let Some(state) = cell.borrow().as_ref().cloned() else {
            return;
        };
        let st = state.borrow();
        if st.updating_controls {
            return;
        }
        let Some(ref w) = st.settings else {
            return;
        };

        match id {
            ID_GEN_TOGGLE_CB if notif == CBN_SELCHANGE => {
                if let Some(idx) = cb_get_sel(w.toggle_cb) {
                    if let Some(t) = ToggleShortcut::all().get(idx) {
                        let _ = st.cmd_tx.send(UiCommand::SetToggleShortcut(t.clone()));
                    }
                }
            }
            ID_GEN_HOLD_CB if notif == CBN_SELCHANGE => {
                if let Some(idx) = cb_get_sel(w.hold_cb) {
                    if let Some(hk) = HoldKey::all().get(idx) {
                        let _ = st.cmd_tx.send(UiCommand::SetHoldKey(hk.clone()));
                    }
                }
            }
            ID_GEN_LANG_CB if notif == CBN_SELCHANGE => {
                if let Some(idx) = cb_get_sel(w.lang_cb) {
                    if idx == 0 {
                        let _ = st.cmd_tx.send(UiCommand::SelectLanguage("auto".to_string()));
                    } else if let Some(code) = st.snapshot.available_langs.get(idx - 1) {
                        let _ = st.cmd_tx.send(UiCommand::SelectLanguage(code.clone()));
                    }
                }
            }
            ID_GEN_MIC_CB if notif == CBN_SELCHANGE => {
                if let Some(idx) = cb_get_sel(w.mic_cb) {
                    if idx == 0 {
                        let _ = st.cmd_tx.send(UiCommand::SelectMic(None));
                    } else if let Some(dev) = st.snapshot.input_devices.get(idx - 1) {
                        let _ = st.cmd_tx.send(UiCommand::SelectMic(Some(dev.clone())));
                    }
                }
            }
            ID_GEN_AUTOPASTE => {
                let _ = st.cmd_tx.send(UiCommand::SetAutoPaste(get_check(w.autopaste_chk)));
            }
            ID_GEN_RESTORE_CLIP => {
                let _ = st
                    .cmd_tx
                    .send(UiCommand::SetRestoreClipboard(get_check(w.restore_clip_chk)));
            }
            ID_GEN_PARAGRAPH => {
                let _ = st.cmd_tx.send(UiCommand::SetParagraphing(get_check(w.para_chk)));
            }
            ID_GEN_SOUNDS => {
                let _ = st.cmd_tx.send(UiCommand::SetPlaySounds(get_check(w.sounds_chk)));
            }
            ID_GEN_TOGGLE_BTN => {
                let _ = st.cmd_tx.send(UiCommand::ToggleDictation);
            }
            ID_GEN_FOLDER_BTN | ID_MOD_FOLDER_BTN => {
                let _ = st.cmd_tx.send(UiCommand::OpenModelsDir);
            }
            ID_MOD_USE_BTN | ID_MOD_LIST if id == ID_MOD_USE_BTN || notif == LBN_DBLCLK => {
                if let Some(idx) = lb_get_sel(w.mod_list) {
                    if let Some(spec) = MODEL_CATALOG.get(idx) {
                        let cmd = if is_model_installed(spec.id) {
                            UiCommand::SelectModel(spec.id.to_string())
                        } else {
                            UiCommand::DownloadModel(spec.id.to_string())
                        };
                        let _ = st.cmd_tx.send(cmd);
                    }
                }
            }
            ID_MOD_DEL_BTN => {
                if let Some(idx) = lb_get_sel(w.mod_list) {
                    if let Some(spec) = MODEL_CATALOG.get(idx) {
                        if spec.id != "en-ru-uk" {
                            let _ = st.cmd_tx.send(UiCommand::DeleteModel(spec.id.to_string()));
                        }
                    }
                }
            }
            ID_HIST_LIST if notif == LBN_SELCHANGE => {
                if let Some(idx) = lb_get_sel(w.hist_list) {
                    if let Some(entry) = st.snapshot.history.get(idx) {
                        set_text(w.hist_preview, &entry.text);
                    }
                }
            }
            ID_HIST_COPY_BTN | ID_HIST_LIST if id == ID_HIST_COPY_BTN || notif == LBN_DBLCLK => {
                if let Some(idx) = lb_get_sel(w.hist_list) {
                    let _ = st.cmd_tx.send(UiCommand::CopyHistory(idx));
                }
            }
            ID_HIST_CLEAR_BTN => {
                let _ = st.cmd_tx.send(UiCommand::ClearHistory);
            }
            _ => {}
        }
    });
}

fn send_cmd(cmd: UiCommand) {
    UI_STATE.with(|cell| {
        if let Some(state) = cell.borrow().as_ref() {
            let _ = state.borrow().cmd_tx.send(cmd);
        }
    });
}

fn add_tray_icon(hwnd: HWND, icon: HICON, tip: &str) {
    let mut nid = make_nid(hwnd, icon, tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid) };
}

fn update_tray_tooltip(hwnd: HWND, icon: HICON, tip: &str) {
    let mut nid = make_nid(hwnd, icon, tip);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut nid) };
}

fn remove_tray_icon(hwnd: HWND) {
    let mut nid = make_nid(hwnd, std::ptr::null_mut(), "");
    unsafe { Shell_NotifyIconW(NIM_DELETE, &mut nid) };
}

fn make_nid(hwnd: HWND, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = icon;
    let tip_w: Vec<u16> = tip.encode_utf16().take(127).collect();
    for (i, &c) in tip_w.iter().enumerate() {
        nid.szTip[i] = c;
    }
    nid
}

fn play_subtle_sound(is_start: bool) {
    unsafe {
        if is_start {
            MessageBeep(0xFFFF_FFFF);
        } else {
            MessageBeep(MB_ICONINFORMATION);
        }
    }
}

fn make_ui_font(dpi: i32, pt: i32, weight: i32) -> HFONT {
    let height = -((pt * dpi) / 72).max(11);
    let face = wide("Segoe UI");
    let f = unsafe { CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    if f.is_null() {
        unsafe { GetStockObject(DEFAULT_GUI_FONT) as HFONT }
    } else {
        f
    }
}

fn set_font(hwnd: HWND, font: HFONT) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
    }
}

fn make_static(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("STATIC");
    let txt = wide(text);
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn make_button(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("BUTTON");
    let txt = wide(text);
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn make_checkbox(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("BUTTON");
    let txt = wide(text);
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn make_combobox(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("COMBOBOX");
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn make_listbox(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("LISTBOX");
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_VSCROLL
                | WS_BORDER
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn make_readonly_edit(
    parent: HWND,
    hinst: *mut c_void,
    font: HFONT,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = wide("EDIT");
    let ctrl = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | WS_BORDER
                | ES_MULTILINE
                | ES_READONLY
                | ES_AUTOVSCROLL,
            x,
            y,
            w,
            h,
            parent,
            id as isize as HMENU,
            hinst,
            std::ptr::null(),
        )
    };
    set_font(ctrl, font);
    ctrl
}

fn set_text(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe { SetWindowTextW(hwnd, w.as_ptr()) };
}

fn set_check(hwnd: HWND, checked: bool) {
    let val = if checked { BST_CHECKED } else { BST_UNCHECKED };
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, BM_SETCHECK, val, 0);
    }
}

fn get_check(hwnd: HWND) -> bool {
    let val = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, BM_GETCHECK, 0, 0)
    };
    val as usize == BST_CHECKED
}

fn cb_reset(hwnd: HWND) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, CB_RESETCONTENT, 0, 0);
    }
}

fn cb_add(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
            hwnd,
            CB_ADDSTRING,
            0,
            w.as_ptr() as LPARAM,
        );
    }
}

fn cb_select(hwnd: HWND, idx: usize) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, CB_SETCURSEL, idx, 0);
    }
}

fn cb_get_sel(hwnd: HWND) -> Option<usize> {
    let r = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, CB_GETCURSEL, 0, 0)
    };
    if r >= 0 { Some(r as usize) } else { None }
}

fn lb_reset(hwnd: HWND) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_RESETCONTENT, 0, 0);
    }
}

fn lb_add(hwnd: HWND, s: &str) {
    let w = wide(s);
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
            hwnd,
            LB_ADDSTRING,
            0,
            w.as_ptr() as LPARAM,
        );
    }
}

fn lb_select(hwnd: HWND, idx: usize) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_SETCURSEL, idx, 0);
    }
}

fn lb_get_sel(hwnd: HWND) -> Option<usize> {
    let r = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_GETCURSEL, 0, 0)
    };
    if r >= 0 { Some(r as usize) } else { None }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
