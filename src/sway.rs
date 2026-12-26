// xdg-toplevel cannot position a window. On Sway use its IPC only for this
// process's quick panel, never the separate history window or another client.
use crate::dock::Dock;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

pub fn available() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("SWAYSOCK").is_some()
}
fn request<T: serde::de::DeserializeOwned>(kind: u32, body: &str) -> Result<T> {
    let mut socket =
        UnixStream::connect(std::env::var_os("SWAYSOCK").context("Sway unavailable")?)?;
    socket.set_read_timeout(Some(Duration::from_millis(150)))?;
    socket.set_write_timeout(Some(Duration::from_millis(150)))?;
    socket.write_all(b"i3-ipc")?;
    socket.write_all(&(body.len() as u32).to_ne_bytes())?;
    socket.write_all(&kind.to_ne_bytes())?;
    socket.write_all(body.as_bytes())?;
    let mut header = [0; 14];
    socket.read_exact(&mut header)?;
    ensure!(
        &header[..6] == b"i3-ipc" && header[10..] == kind.to_ne_bytes(),
        "unexpected IPC response"
    );
    let len = u32::from_ne_bytes(header[6..10].try_into()?) as usize;
    ensure!(len <= 1024 * 1024, "oversized IPC response");
    let mut json = vec![0; len];
    socket.read_exact(&mut json)?;
    Ok(serde_json::from_slice(&json)?)
}

#[derive(Deserialize)]
struct Reply {
    success: bool,
}
fn command(action: &str) -> Result<()> {
    let pid = std::process::id();
    let replies: Vec<Reply> = request(
        0,
        &format!(r#"[pid={pid} app_id="^zhifan$" title="^知返$"] {action}"#),
    )?;
    ensure!(
        !replies.is_empty() && replies.iter().all(|r| r.success),
        "Sway 未找到知返面板"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Output {
    focused: bool,
    rect: Rect,
}
#[derive(Deserialize)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

pub fn place(dock: &Dock, show: bool) -> Result<()> {
    let outputs: Vec<Output> = request(3, "")?;
    let rect = outputs
        .into_iter()
        .find(|o| o.focused)
        .context("no focused output")?
        .rect;
    let [dx, dy, width, height] = dock.rect(rect.width as f32, rect.height as f32);
    let (x, y) = (rect.x + dx.round() as i32, rect.y + dy.round() as i32);
    let reveal = if show {
        "move container to workspace current, focus, "
    } else {
        ""
    };
    command(&format!(
        "{reveal}floating enable, border none, resize set {width:.0} px {height:.0} px, move absolute position {x} px {y} px"
    ))
}

pub fn hide() -> Result<()> {
    command("move scratchpad")
}

/// Only remember the Sway container and process IDs, never window titles or text.
#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub struct Target {
    id: u64,
    pid: u32,
}

#[derive(Deserialize)]
struct Node {
    id: u64,
    pid: Option<u32>,
    focused: bool,
    visible: Option<bool>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    floating_nodes: Vec<Node>,
}

impl Node {
    fn focused(&self) -> Option<Target> {
        if self.focused && self.visible == Some(true) {
            return self
                .pid
                .filter(|p| *p > 0)
                .map(|pid| Target { id: self.id, pid });
        }
        self.nodes
            .iter()
            .chain(&self.floating_nodes)
            .find_map(Self::focused)
    }
}

fn focused() -> Result<Target> {
    request::<Node>(4, "")?
        .focused()
        .context("无法确认活动窗口")
}

pub fn panel_focused() -> bool {
    focused().is_ok_and(|t| t.pid == std::process::id())
}

impl Target {
    pub fn capture() -> Option<Self> {
        if !available() {
            return None;
        }
        focused()
            .ok()
            .filter(|target| target.pid != std::process::id())
    }

    pub fn leave_panel(self) -> Result<()> {
        ensure!(focused()?.pid == std::process::id(), "知返已失去焦点");
        // Hiding the panel lets Sway restore the previous window. Never forcibly
        // focus a remembered container: another window may now be active.
        // The paste worker checks the restored target after the compositor
        // has had time to switch focus, and again immediately before input.
        hide()
    }

    fn check(self) -> Result<()> {
        ensure!(focused()? == self, "原窗口未获得焦点");
        Ok(())
    }

    pub fn paste(self, expected: crate::Content, ticket: crate::paste::Ticket) -> Result<()> {
        self.check()?;
        paste_key::send(self, expected, ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focused_visible_leaf_only() {
        let mut tree:Node=serde_json::from_str(r#"{"id":1,"focused":false,"floating_nodes":[{"id":7,"pid":42,"visible":true,"focused":true}]}"#).unwrap();
        assert_eq!(tree.focused(), Some(Target { id: 7, pid: 42 }));
        tree.floating_nodes[0].visible = Some(false);
        assert!(tree.focused().is_none());
        tree.floating_nodes[0].visible = Some(true);
        tree.floating_nodes[0].focused = false;
        assert!(tree.focused().is_none());
    }
}

// Only the fixed paste chord, only after a user selects a clip in a summoned panel.
mod paste_key {
    use super::Target;
    use anyhow::{Context, Result};
    use std::{
        fs::File,
        io::{Seek, Write},
        os::fd::AsFd,
    };
    use wayland_client::{
        Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
    };
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    };
    use xkbcommon::xkb;

    struct Keyboard;
    impl Dispatch<WlRegistry, GlobalListContents> for Keyboard {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    delegate_noop!(Keyboard: ignore WlSeat);
    delegate_noop!(Keyboard: ignore ZwpVirtualKeyboardManagerV1);
    delegate_noop!(Keyboard: ignore ZwpVirtualKeyboardV1);

    pub(super) fn send(
        target: Target,
        expected: crate::Content,
        ticket: crate::paste::Ticket,
    ) -> Result<()> {
        anyhow::ensure!(ticket.valid(), "粘贴已取消或超时");
        let conn = Connection::connect_to_env()?;
        let (registry, mut queue) = registry_queue_init::<Keyboard>(&conn)?;
        let q = queue.handle();
        let seat: WlSeat = registry.bind(&q, 1..=1, ())?;
        let manager: ZwpVirtualKeyboardManagerV1 = registry
            .bind(&q, 1..=1, ())
            .context("合成器未提供虚拟键盘")?;
        let map =
            xkb::Keymap::new_from_names(&xkb::Context::new(0), "evdev", "pc105", "us", "", None, 0)
                .context("无法加载按键映射")?;
        let control = 1u32
            .checked_shl(map.mod_get_index("Control"))
            .context("缺少 Ctrl")?;
        let key = map.key_by_name("AB04").context("缺少 V")?.raw() - 8;
        let bytes = std::ffi::CString::new(map.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1))?;
        let mut fd = File::from(rustix::fs::memfd_create(
            "zhifan-keymap",
            rustix::fs::MemfdFlags::CLOEXEC,
        )?);
        fd.write_all(bytes.as_bytes_with_nul())?;
        fd.rewind()?;
        let keyboard = manager.create_virtual_keyboard(&seat, &q, ());
        keyboard.keymap(1, fd.as_fd(), bytes.as_bytes_with_nul().len() as u32);
        queue.roundtrip(&mut Keyboard)?;
        crate::wayland::verify(&expected)?;
        target.check()?;
        anyhow::ensure!(ticket.valid(), "确认粘贴超时");
        keyboard.modifiers(control, 0, 0, 0);
        keyboard.key(0, key, 1);
        keyboard.key(1, key, 0);
        keyboard.modifiers(0, 0, 0, 0);
        queue.roundtrip(&mut Keyboard)?;
        keyboard.destroy();
        conn.flush()?;
        Ok(())
    }
}
