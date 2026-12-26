// GPUI 0.2.2 on Linux only offers text targets to other applications.
// The X11 owner must stay alive for the lifetime of the selection.
#[derive(Default)]
pub struct ImageWriter {
    #[cfg(target_os = "linux")]
    owner: Option<x11_clipboard::Clipboard>,
}

impl ImageWriter {
    #[cfg(target_os = "linux")]
    pub fn write(&mut self, bytes: &[u8], _: &gpui::App) -> anyhow::Result<()> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            let mut child = Command::new("wl-copy")
                .env_remove("XDG_ACTIVATION_TOKEN")
                .args(["--type", "image/png"])
                .stdin(Stdio::piped())
                .spawn()?;
            let result = child.stdin.take().unwrap().write_all(bytes);
            let status = child.wait()?;
            result?;
            anyhow::ensure!(status.success(), "wl-copy 写入失败");
        } else {
            if self.owner.is_none() {
                self.owner = Some(x11_clipboard::Clipboard::new()?);
            }
            let owner = self.owner.as_ref().unwrap();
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
