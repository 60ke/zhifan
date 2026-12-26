#![cfg(any(target_os = "macos", target_os = "windows"))]
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
pub use platform::{SHORTCUT, Target, allows_history, is_foreground, reposition, revision};

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

pub struct Registration(GlobalHotKeyManager, HotKey);

/// Install once per process on the main thread with the GPUI message loop.
pub fn install() -> global_hotkey::Result<(Registration, async_channel::Receiver<()>)> {
    let manager = GlobalHotKeyManager::new()?;
    let key = HotKey::new(Some(platform::MOD | Modifiers::ALT), Code::KeyV);
    manager.register(key)?;
    let (send, recv) = async_channel::bounded(1);
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.id() == key.id() && e.state() == HotKeyState::Pressed {
            let _ = send.try_send(());
        }
    }));
    Ok((Registration(manager, key), recv))
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.0.unregister(self.1);
    }
}
