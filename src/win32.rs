use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_J,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindow, IsWindowVisible, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SetWindowDisplayAffinity, SetWindowLongPtrW, WDA_EXCLUDEFROMCAPTURE, WM_HOTKEY,
    WS_EX_TOOLWINDOW,
};

const HOTKEY_TOGGLE_ID: i32 = 1;

pub enum HotkeyEvent {
    ToggleOverlay,
    Status { active: bool, message: String },
}

pub fn primary_monitor_size() -> (f32, f32) {
    // SAFETY: GetSystemMetrics takes integer constants and has no pointer side effects.
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w > 0 && h > 0 {
            (w as f32, h as f32)
        } else {
            (1920.0, 1080.0)
        }
    }
}

pub fn hwnd_from_frame(frame: &eframe::Frame) -> Option<HWND> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
        _ => None,
    }
}

/// Prevents Windows Graphics Capture / Desktop Duplication from capturing JSFrameGen itself.
pub fn apply_exclude_from_capture(hwnd: HWND) -> bool {
    // SAFETY: hwnd comes from the active winit window handle on the UI thread.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0 }
}

/// Returns (x, y, width, height) in logical-ish screen pixels for a capture source.
pub fn get_capture_rect(source: &CaptureSource) -> Option<(f32, f32, f32, f32)> {
    unsafe {
        match source {
            CaptureSource::PrimaryMonitor => {
                let (w, h) = primary_monitor_size();
                Some((0.0, 0.0, w, h))
            }
            CaptureSource::Window(raw_hwnd) => {
                let hwnd = *raw_hwnd as HWND;
                if IsWindow(hwnd) == 0 {
                    return None;
                }
                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut rect) == 0 {
                    return None;
                }
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                if w < 64 || h < 64 {
                    return None;
                }
                Some((rect.left as f32, rect.top as f32, w as f32, h as f32))
            }
        }
    }
}

unsafe extern "system" fn exclude_own_windows_proc(hwnd: HWND, _lparam: LPARAM) -> i32 {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        if title == "JSFrameGen Overlay"
            || title == "JSFrameGen Bar"
            || title == "JSFrameGen HUD"
            || title == "JSFrameGen Output"
        {
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let desired = ex_style | (WS_EX_TOOLWINDOW as isize);
            if desired != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
            }
        }
        1
    }
}

/// Applies WDA_EXCLUDEFROMCAPTURE and WS_EX_TOOLWINDOW to ALL JSFrameGen viewports
/// (Sidebar, Top Pill, HUD, and Output Window) so nothing leaks into capture.
pub fn protect_all_jsframegen_windows() {
    unsafe {
        EnumWindows(Some(exclude_own_windows_proc), 0);
    }
}

/// Marks the overlay as a tool window (hidden from Alt-Tab clutter).
pub fn apply_toolwindow_style(hwnd: HWND) {
    // SAFETY: Valid window handle retrieved from eframe.
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let desired = ex_style | (WS_EX_TOOLWINDOW as isize);
        if desired != ex_style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSource {
    PrimaryMonitor,
    Window(isize),
}

#[derive(Debug, Clone)]
pub struct CaptureTarget {
    pub source: CaptureSource,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

impl CaptureTarget {
    pub fn display_label(&self) -> String {
        let short_title = if self.title.chars().count() > 28 {
            let truncated: String = self.title.chars().take(27).collect();
            format!("{truncated}…")
        } else {
            self.title.clone()
        };
        format!("{short_title} ({}×{})", self.width, self.height)
    }
}

struct EnumState {
    self_hwnd: isize,
    targets: Vec<CaptureTarget>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: lparam is a valid pointer to EnumState created in list_capturable_windows.
    unsafe {
        let state = &mut *(lparam as *mut EnumState);
        if (hwnd as isize) == state.self_hwnd {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex_style & (WS_EX_TOOLWINDOW as isize)) != 0 {
            return 1;
        }

        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }

        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_owned();
        if title.is_empty()
            || title == "Program Manager"
            || title == "Windows Input Experience"
            || title.starts_with("JSFrameGen")
        {
            return 1;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }

        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 160 || h < 120 {
            return 1;
        }

        state.targets.push(CaptureTarget {
            source: CaptureSource::Window(hwnd as isize),
            title,
            width: w as u32,
            height: h as u32,
        });
        1
    }
}

/// Returns Primary Monitor followed by visible, non-minimized desktop windows.
pub fn list_capturable_windows(self_hwnd: Option<HWND>) -> Vec<CaptureTarget> {
    let (mw, mh) = primary_monitor_size();
    let mut targets = vec![CaptureTarget {
        source: CaptureSource::PrimaryMonitor,
        title: "Monitor Utama".to_owned(),
        width: mw as u32,
        height: mh as u32,
    }];

    let mut state = EnumState {
        self_hwnd: self_hwnd.map(|h| h as isize).unwrap_or(0),
        targets: Vec::new(),
    };

    // SAFETY: EnumWindows invokes enum_windows_proc synchronously on the current thread.
    unsafe {
        EnumWindows(Some(enum_windows_proc), (&mut state as *mut EnumState) as LPARAM);
    }

    state.targets.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    targets.extend(state.targets);
    targets
}

/// Spawns a dedicated lightweight thread listening for global `Win + J`.
pub fn spawn_win_j_hotkey(ctx: egui::Context) -> Receiver<HotkeyEvent> {
    let (tx, rx) = mpsc::channel();

    thread::Builder::new()
        .name("jsframegen-hotkey".to_owned())
        .spawn(move || {
            // SAFETY: Thread-local message queue created automatically by RegisterHotKey/GetMessageW.
            unsafe {
                let ok = RegisterHotKey(
                    std::ptr::null_mut(),
                    HOTKEY_TOGGLE_ID,
                    MOD_WIN | MOD_NOREPEAT,
                    VK_J as u32,
                );

                if ok == 0 {
                    let _ = tx.send(HotkeyEvent::Status {
                        active: false,
                        message: "Win+J dipakai aplikasi lain".to_owned(),
                    });
                    ctx.request_repaint();
                    return;
                }

                let _ = tx.send(HotkeyEvent::Status {
                    active: true,
                    message: "Win+J aktif".to_owned(),
                });
                ctx.request_repaint();

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_TOGGLE_ID {
                        if tx.send(HotkeyEvent::ToggleOverlay).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }

                UnregisterHotKey(std::ptr::null_mut(), HOTKEY_TOGGLE_ID);
            }
        })
        .expect("Failed to spawn Win+J hotkey thread");

    rx
}
