use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    string::{CFString, CFStringRef},
};
use global_hotkey::hotkey::Modifiers;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSRunningApplication, NSWorkspace,
};
pub const MOD: Modifiers = Modifiers::META;
pub const SHORTCUT: &str = "⌥⌘V";
pub fn revision() -> Option<isize> {
    Some(NSPasteboard::generalPasteboard().changeCount())
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(app: CFTypeRef, key: CFStringRef, out: *mut CFTypeRef) -> i32;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventCreateKeyboardEvent(
        source: *const std::ffi::c_void,
        key: u16,
        down: bool,
    ) -> CFTypeRef;
    fn CGEventSetFlags(event: CFTypeRef, flags: u64);
    fn CGEventPostToPid(pid: i32, event: CFTypeRef);
}
fn current() -> Option<Retained<NSRunningApplication>> {
    NSWorkspace::sharedWorkspace().frontmostApplication()
}

// All Create/Copy results carry a +1 reference. Never trigger a permission prompt.
fn owned(ptr: CFTypeRef) -> Option<CFType> {
    (!ptr.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(ptr) })
}
fn focused(pid: i32) -> Option<CFType> {
    if !unsafe { AXIsProcessTrusted() } {
        return None;
    }
    let app = owned(unsafe { AXUIElementCreateApplication(pid) })?;
    let key = CFString::new("AXFocusedWindow");
    let mut out = std::ptr::null();
    let status = unsafe {
        AXUIElementCopyAttributeValue(app.as_CFTypeRef(), key.as_concrete_TypeRef(), &mut out)
    };
    if status != 0 {
        return None;
    }
    owned(out)
}
pub struct Target {
    app: Retained<NSRunningApplication>,
    pid: i32,
    window: Option<CFType>,
}
impl Target {
    pub fn capture(paste: bool) -> Option<Self> {
        let app = current()?;
        let pid = app.processIdentifier();
        if pid <= 0 || pid as u32 == std::process::id() {
            return None;
        }
        Some(Self {
            app,
            pid,
            window: if paste { focused(pid) } else { None },
        })
    }
    pub fn can_paste(&self) -> bool {
        self.window.is_some()
    }
    #[allow(deprecated)]
    pub fn restore(&self) -> bool {
        current().is_some_and(|a| a.processIdentifier() as u32 == std::process::id())
            && !self.app.isTerminated()
            && self.app.processIdentifier() == self.pid
            && self
                .app
                .activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps)
    }
    pub fn paste(self, seq: isize) -> bool {
        let Some(window) = self.window else {
            return false;
        };
        let event = |down| owned(unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), 9, down) });
        let (Some(down), Some(up)) = (event(true), event(false)) else {
            return false;
        };
        if focused(self.pid) != Some(window)
            || self.app.isTerminated()
            || current().is_none_or(|a| a != self.app)
            || revision() != Some(seq)
        {
            return false;
        }
        unsafe {
            // Combined session state, Shift / Control / Option / Command.
            if CGEventSourceFlagsState(0) & (0xf << 17) != 0 {
                return false;
            }
            for e in [down, up] {
                CGEventSetFlags(e.as_CFTypeRef(), 1 << 20);
                CGEventPostToPid(self.pid, e.as_CFTypeRef());
            }
        }
        true
    }
}
