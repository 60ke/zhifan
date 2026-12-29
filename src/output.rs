// GPUI 0.2.2 on Linux only offers text targets to other applications.
// The X11 owner must stay alive for the lifetime of the selection.
#[derive(Default)]
pub struct ClipboardWriter {
    #[cfg(target_os = "linux")]
    owner: Option<x11_clipboard::Clipboard>,
}

#[cfg(target_os = "linux")]
pub struct Selection {
    pub atom: u32,
    pub owner: u32,
}

impl ClipboardWriter {
    // Retain the actual setter window ID. Sampling the current owner after
    // writing could mistake a replacement clipboard for our own.
    #[cfg(target_os = "linux")]
    pub fn write_x11(&mut self, content: &crate::Content) -> anyhow::Result<Selection> {
        let clipboard = self.x11()?;
        let setter = &clipboard.setter;
        let atom = setter.atoms.clipboard;
        match content {
            crate::Content::Text(text) => {
                clipboard.store(atom, setter.atoms.utf8_string, text.as_bytes())?
            }
            crate::Content::Png(image) => {
                clipboard.store(atom, setter.get_atom("image/png")?, image.bytes())?
            }
        }
        Ok(Selection {
            atom,
            owner: setter.window,
        })
    }

    #[cfg(target_os = "linux")]
    fn x11(&mut self) -> anyhow::Result<&x11_clipboard::Clipboard> {
        if self.owner.is_none() {
            self.owner = Some(x11_clipboard::Clipboard::new()?);
        }
        Ok(self.owner.as_ref().unwrap())
    }

    #[cfg(target_os = "linux")]
    pub fn write(&mut self, bytes: &[u8], _: &gpui::App) -> anyhow::Result<()> {
        if let Some(display) = crate::wayland::display() {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            let mut child = Command::new("wl-copy")
                .env("WAYLAND_DISPLAY", display)
                .env_remove("XDG_ACTIVATION_TOKEN")
                .args(["--type", "image/png"])
                .stdin(Stdio::piped())
                .spawn()?;
            let result = child.stdin.take().unwrap().write_all(bytes);
            let status = child.wait()?;
            result?;
            anyhow::ensure!(status.success(), "wl-copy 写入失败");
        } else {
            let owner = self.x11()?;
            let target = owner.setter.get_atom("image/png")?;
            owner.store(owner.setter.atoms.clipboard, target, bytes.to_vec())?;
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn write(&mut self, bytes: &[u8], cx: &gpui::App) -> anyhow::Result<()> {
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec());
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
        Ok(())
    }
}
