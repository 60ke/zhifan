use crate::focus::Focus;
use global_hotkey::hotkey::Modifiers;
use windows_sys::Win32::{
    Foundation::HWND,
    System::DataExchange::GetClipboardSequenceNumber,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const MOD: Modifiers = Modifiers::CONTROL;
pub fn revision() -> Option<u32> {
    let seq = unsafe { GetClipboardSequenceNumber() };
    (seq != 0).then_some(seq)
}
#[derive(PartialEq)]
struct WindowId {
    window: HWND,
    pid: u32,
    thread: u32,
}
impl WindowId {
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
    fn focus(&self) -> Option<Focus<HWND>> {
        let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let busy = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE | GUI_INMOVESIZE;
        if unsafe { GetGUIThreadInfo(self.thread, &mut info) } == 0
            || info.flags & busy != 0
            || info.hwndActive != self.window
            || info.hwndFocus.is_null()
            || unsafe { GetAncestor(info.hwndFocus, GA_ROOT) } != self.window
        {
            return None;
        }
        Some(Focus {
            window: info.hwndActive,
            control: info.hwndFocus,
        })
    }
}

pub struct Target {
    original: WindowId,
    focus: Option<Focus<HWND>>,
}
impl Target {
    pub fn capture(paste: bool) -> Option<Self> {
        let original = WindowId::current().filter(|t| t.pid != std::process::id())?;
        let focus = if paste { original.focus() } else { None };
        Some(Self { original, focus })
    }
    pub fn can_paste(&self) -> bool {
        self.focus.is_some()
    }
    pub fn restore(&self) -> bool {
        WindowId::current().is_some_and(|t| t.pid == std::process::id())
            && WindowId::identify(self.original.window).as_ref() == Some(&self.original)
            && unsafe { SetForegroundWindow(self.original.window) != 0 }
    }
    pub fn paste(self, seq: u32, valid: impl FnOnce() -> bool) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        let keys = [
            VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_V, VK_B, VK_Z,
        ];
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
        if !focus.unchanged(self.original.focus())
            || WindowId::current() != Some(self.original)
            || revision() != Some(seq)
            || !valid()
        {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn switching_edit_controls_invalidates_paste() {
        struct Dialog(HWND);
        impl Drop for Dialog {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        // Use built-in controls on this test thread. Never send keys or
        // touch the real clipboard, even if another app takes the focus.
        unsafe {
            let create = |class, style, y, parent| {
                let hwnd = CreateWindowExW(
                    0,
                    class,
                    std::ptr::null(),
                    style,
                    0,
                    y,
                    260,
                    110,
                    parent,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                assert!(!hwnd.is_null());
                hwnd
            };
            let dialog = Dialog(create(
                windows_sys::w!("STATIC"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                std::ptr::null_mut(),
            ));
            let edit = |y| create(windows_sys::w!("EDIT"), WS_CHILD | WS_VISIBLE, y, dialog.0);
            let first = edit(0);
            let second = edit(32);
            SetFocus(first);
            let window = WindowId::identify(dialog.0).unwrap();
            let original = window.focus().unwrap();
            assert_eq!(original.control, first);
            SetFocus(second);
            assert_eq!(window.focus().unwrap().control, second);
            assert!(!original.unchanged(window.focus()));
            SetFocus(first);
            assert!(original.unchanged(window.focus()));
        }
    }
}
