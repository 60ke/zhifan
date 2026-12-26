use super::{
    binding::{self, Binding},
    platform,
};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

impl Binding {
    pub fn label(self) -> &'static str {
        #[cfg(target_os = "macos")]
        let labels = ["⌥⌘V", "⌥⌘B", "⌥⌘Z"];
        #[cfg(target_os = "windows")]
        let labels = ["Ctrl+Alt+V", "Ctrl+Alt+B", "Ctrl+Alt+Z"];
        labels[self as usize]
    }

    fn hotkey(self) -> HotKey {
        let key = match self {
            Self::V => Code::KeyV,
            Self::B => Code::KeyB,
            Self::Z => Code::KeyZ,
        };
        HotKey::new(Some(platform::MOD | Modifiers::ALT), key)
    }
}

pub struct Registration {
    manager: GlobalHotKeyManager,
    active: Option<Binding>,
}

/// Install the event handler once, even if the preferred key is occupied.
pub fn install() -> global_hotkey::Result<(Registration, async_channel::Receiver<u32>)> {
    let manager = GlobalHotKeyManager::new()?;
    let (send, recv) = async_channel::bounded(2);
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state() == HotKeyState::Pressed {
            let _ = send.try_send(e.id());
        }
    }));
    Ok((
        Registration {
            manager,
            active: None,
        },
        recv,
    ))
}

impl Registration {
    pub fn active(&self) -> Option<Binding> {
        self.active
    }

    pub fn accepts(&self, id: u32) -> bool {
        self.active.is_some_and(|key| key.hotkey().id() == id)
    }

    pub fn change(
        &mut self,
        next: Binding,
        save: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let manager = &self.manager;
        binding::switch(
            &mut self.active,
            next,
            |key| {
                manager.register(key.hotkey()).map_err(|e| {
                    eprintln!("{} 注册失败 · {e}", key.label());
                    format!("{} 注册失败，请检查快捷键占用", key.label())
                })
            },
            save,
            |key| {
                if let Err(e) = manager.unregister(key.hotkey()) {
                    eprintln!("{} 释放失败 · {e}", key.label());
                }
            },
        )
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(key) = self.active {
            let _ = self.manager.unregister(key.hotkey());
        }
    }
}
