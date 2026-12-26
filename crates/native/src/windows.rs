use global_hotkey::hotkey::Modifiers;
use windows_sys::Win32::{
    Foundation::HWND,
    System::DataExchange::GetClipboardSequenceNumber,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const SHORTCUT: &str = "Ctrl+Alt+V";
pub const MOD: Modifiers = Modifiers::CONTROL;
pub fn revision() -> Option<u32> {
    let seq = unsafe { GetClipboardSequenceNumber() };
    (seq != 0).then_some(seq)
}
#[derive(PartialEq)]
pub struct Target {
    window: HWND,
    pid: u32,
    thread: u32,
}
impl Target {
    fn identify(window: HWND) -> Option<Self> {
        let mut pid = 0;
        unsafe {
            if window.is_null() || IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
                return None;
            }
            let thread = GetWindowThreadProcessId(window, &mut pid);
            (thread != 0 && pid != 0).then_some(Self {
                window,
                pid,
                thread,
            })
        }
    }
    fn current() -> Option<Self> {
        Self::identify(unsafe { GetForegroundWindow() })
    }
    pub fn capture(_paste: bool) -> Option<Self> {
        Self::current().filter(|t| t.pid != std::process::id())
    }
    pub fn can_paste(&self) -> bool {
        true
    }
    pub fn restore(&self) -> bool {
        Self::current().is_some_and(|t| t.pid == std::process::id())
            && Self::identify(self.window).as_ref() == Some(self)
            && unsafe { SetForegroundWindow(self.window) != 0 }
    }
    pub fn paste(self, seq: u32, valid: impl FnOnce() -> bool) -> bool {
        let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_V];
        if keys
            .into_iter()
            .any(|k| unsafe { GetAsyncKeyState(k.into()) } < 0)
        {
            return false;
        }
        let input = [
            (VK_CONTROL, 0),
            (VK_V, 0),
            (VK_V, KEYEVENTF_KEYUP),
            (VK_CONTROL, KEYEVENTF_KEYUP),
        ]
        .map(|(vk, flags)| INPUT {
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
        });
        if revision() != Some(seq) || Self::current() != Some(self) || !valid() {
            return false;
        }
        let size = std::mem::size_of::<INPUT>() as i32;
        let sent = unsafe { SendInput(4, input.as_ptr(), size) };
        // Release any keys we pressed on a partial send.
        if (1..4).contains(&sent) {
            let release = &input[if sent == 2 { 2 } else { 3 }..];
            unsafe {
                SendInput(release.len() as u32, release.as_ptr(), size);
            }
        }
        sent == 4
    }
}

pub fn allows_history() -> bool {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
            RegisterClipboardFormatW,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    static FORMATS: OnceLock<[u32; 2]> = OnceLock::new();
    let [exclude, allow] = *FORMATS.get_or_init(|| {
        [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
        ]
        .map(|name| {
            let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
            unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
        })
    });
    if exclude == 0 || allow == 0 {
        return false;
    }
    // Read only the documented DWORD opt-in flag while the clipboard is open.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = if IsClipboardFormatAvailable(exclude) != 0 {
            false
        } else if IsClipboardFormatAvailable(allow) == 0 {
            true
        } else {
            let data = GetClipboardData(allow);
            if data.is_null() || GlobalSize(data) < 4 {
                false
            } else {
                let ptr = GlobalLock(data);
                if ptr.is_null() {
                    false
                } else {
                    let value = ptr.cast::<u32>().read_unaligned();
                    GlobalUnlock(data);
                    value == 1
                }
            }
        };
        CloseClipboard();
        ok
    }
}

pub fn is_foreground(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    let Ok(raw) = window.window_handle() else {
        return false;
    };
    let raw_window_handle::RawWindowHandle::Win32(handle) = raw.as_raw() else {
        return false;
    };
    let hwnd = handle.hwnd.get() as HWND;
    unsafe { GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0 }
}

// Use the work area so that the panel never covers the taskbar.
pub fn reposition(
    window: &impl raw_window_handle::HasWindowHandle,
    scale: f32,
    layout: impl FnOnce(f32, f32) -> [f32; 4],
) -> Option<()> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    };
    let raw = window.window_handle().ok()?;
    let raw_window_handle::RawWindowHandle::Win32(handle) = raw.as_raw() else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // GPUI owns the valid handle for the duration of this call.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
        let mut cursor = std::mem::zeroed();
        let monitor = if GetCursorPos(&mut cursor) != 0 {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        };
        // The GPUI window can still report the previous monitor's scale.
        let (mut dpi_x, mut dpi_y) = (0, 0);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0
            && dpi_x > 0
        {
            dpi_x as f32 / 96.
        } else {
            scale
        };
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        let [x, y, w, h] = layout(
            (r.right - r.left) as f32 / scale,
            (r.bottom - r.top) as f32 / scale,
        )
        .map(|v| (v * scale).round() as i32);
        (SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            r.left + x,
            r.top + y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        ) != 0)
            .then_some(())
    }
}
