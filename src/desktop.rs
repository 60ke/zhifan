// X11-only integration. Wayland compositors must mediate global shortcuts and input.
use anyhow::{Result, ensure};

use std::sync::Arc;
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*, xtest},
    rust_connection::RustConnection,
};

pub struct Desktop {
    conn: Arc<RustConnection>,
    panel: Window,
    root: Window,
    ctrl: Keycode,
    v: Keycode,
    target: Option<Window>,
}

impl Desktop {
    fn connect(marker: &str) -> Result<Self> {
        // GPUI 0.2.2's X11 HasWindowHandle panics. Identify our temporary title,
        // including the extra frame a reparenting window manager may have added.
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let mut candidates = conn.query_tree(root)?.reply()?.children;
        let mut found = None;
        for _ in 0..3 {
            let mut next = vec![];
            for id in candidates.into_iter().rev() {
                if let Ok(title) = conn
                    .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64)?
                    .reply()
                    && title.value == marker.as_bytes()
                {
                    found = Some(id);
                    break;
                }
                if let Ok(tree) = conn.query_tree(id)?.reply() {
                    next.extend(tree.children);
                }
            }
            if found.is_some() {
                break;
            }
            candidates = next;
        }
        let panel = found.ok_or_else(|| anyhow::anyhow!("找不到面板"))?;
        conn.change_window_attributes(
            panel,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        let min = conn.setup().min_keycode;
        let keys = conn
            .get_keyboard_mapping(min, conn.setup().max_keycode - min + 1)?
            .reply()?;
        let lookup = |sym| -> Result<u8> {
            let index = keys
                .keysyms
                .chunks(keys.keysyms_per_keycode as usize)
                .position(|k| k.first() == Some(&sym))
                .ok_or_else(|| anyhow::anyhow!("缺少快捷键"))?;
            Ok(min + index as u8)
        };
        let v = lookup(0x76)?;
        let ctrl = lookup(0xffe3)?;
        for lock in [
            ModMask::default(),
            ModMask::LOCK,
            ModMask::M2,
            ModMask::LOCK | ModMask::M2,
        ] {
            conn.grab_key(
                false,
                root,
                ModMask::CONTROL | ModMask::M1 | lock,
                v,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )?
            .check()?;
        }
        Ok(Self {
            conn: Arc::new(conn),
            panel,
            root,
            ctrl,
            v,
            target: None,
        })
    }

    pub fn install(
        w: &mut gpui::Window,
        cx: &mut gpui::Context<super::panel::Panel>,
    ) -> Option<Self> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return None;
        }
        let marker = format!("zhifan-panel-{}", std::process::id());
        w.set_window_title(&marker);
        let result = Self::connect(&marker);
        w.set_window_title("知返");
        let desktop = result
            .map_err(|e| eprintln!("Ctrl+Alt+V 注册失败: {e}"))
            .ok()?;
        let conn = desktop.conn.clone();
        let (tx, rx) = async_channel::bounded(1);
        let key = desktop.v;
        std::thread::spawn(move || {
            while let Ok(event) = conn.wait_for_event() {
                if matches!(event, Event::DestroyNotify(_)) {
                    break;
                }
                if let Event::KeyPress(e) = event
                    && e.detail == key
                    && let Ok(cookie) = conn.get_input_focus()
                    && let Ok(reply) = cookie.reply()
                    && tx.send_blocking(reply.focus).is_err()
                {
                    break;
                }
            }
        });
        cx.spawn_in(w, async move |weak, cx| {
            while let Ok(target) = rx.recv().await {
                if weak
                    .update_in(cx, |panel, w, cx| panel.summon(target, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(desktop)
    }

    pub fn reposition(&self, dock: &crate::dock::Dock, scale: f32) -> Result<()> {
        let c = &*self.conn;
        let pointer = c.query_pointer(self.root)?.reply()?;
        let monitors = x11rb::protocol::randr::get_monitors(c, self.root, true)?.reply()?;
        let (mx, my) = (i32::from(pointer.root_x), i32::from(pointer.root_y));
        let monitor = monitors
            .monitors
            .iter()
            .find(|m| {
                let (x, y) = (i32::from(m.x), i32::from(m.y));
                mx >= x && my >= y && mx < x + i32::from(m.width) && my < y + i32::from(m.height)
            })
            .ok_or_else(|| anyhow::anyhow!("无法定位显示器"))?;
        let [x, y, width, height] = dock.rect(
            f32::from(monitor.width) / scale,
            f32::from(monitor.height) / scale,
        );
        c.configure_window(
            self.panel,
            &ConfigureWindowAux::new()
                .x(i32::from(monitor.x) + (x * scale).round() as i32)
                .y(i32::from(monitor.y) + (y * scale).round() as i32)
                .width((width * scale).round() as u32)
                .height((height * scale).round() as u32),
        )?
        .check()?;
        Ok(())
    }

    pub fn summon(&mut self, target: Window, w: &gpui::Window) -> Result<()> {
        let c = &self.conn;
        ensure!(c.get_input_focus()?.reply()?.focus == target, "焦点已改变");
        if target == self.panel {
            self.dismiss(false)?;
            w.minimize_window();
            return Ok(());
        }
        self.target = (target > 1 && target != self.root).then_some(target);
        self.show(w)
    }

    pub fn hide(&mut self) -> Result<()> {
        self.cancel();
        self.conn.unmap_window(self.panel)?.check()?;
        Ok(())
    }

    pub fn show(&self, w: &gpui::Window) -> Result<()> {
        let c = &self.conn;
        c.map_window(self.panel)?;
        c.configure_window(
            self.panel,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;
        c.flush()?;
        w.activate_window();
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.target = None;
    }
    pub fn armed(&self) -> bool {
        self.target.is_some()
    }

    pub fn dismiss(&mut self, paste: bool) -> Result<()> {
        let Some(target) = self.target.take() else {
            return Ok(());
        };
        let c = &self.conn;
        ensure!(
            c.get_input_focus()?.reply()?.focus == self.panel,
            "面板已失焦"
        );
        ensure!(
            c.get_window_attributes(target)?.reply()?.map_state == MapState::VIEWABLE,
            "目标已关闭"
        );
        c.set_input_focus(InputFocus::POINTER_ROOT, target, x11rb::CURRENT_TIME)?
            .check()?;
        if !paste {
            return Ok(());
        }
        xtest::get_version(&**c, 2, 2)?.reply()?;
        // Keep the final focus check and the four key events together. Always ungrab on error.
        c.grab_server()?.check()?;
        let result = (|| -> Result<()> {
            ensure!(c.get_input_focus()?.reply()?.focus == target, "目标已改变");
            let mask = c.query_pointer(self.root)?.reply()?.mask;
            ensure!(u16::from(mask) & 0xed == 0, "请先松开组合键");
            for (ty, key) in [
                (KEY_PRESS_EVENT, self.ctrl),
                (KEY_PRESS_EVENT, self.v),
                (KEY_RELEASE_EVENT, self.v),
                (KEY_RELEASE_EVENT, self.ctrl),
            ] {
                xtest::fake_input(&**c, ty, key, 0, self.root, 0, 0, 0)?;
            }
            Ok(())
        })();
        c.ungrab_server()?;
        c.flush()?;
        result
    }
}

/// Subscribe only to CLIPBOARD, never the primary selection. No payload travels
/// through this channel. The foreground reads the latest value if recording is on.
pub fn clipboard_changes() -> Result<async_channel::Receiver<()>> {
    use x11rb::protocol::xfixes;
    ensure!(std::env::var_os("WAYLAND_DISPLAY").is_none(), "非 X11 会话");
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    xfixes::query_version(&conn, 5, 0)?.reply()?;
    let atom = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    xfixes::select_selection_input(
        &conn,
        root,
        atom,
        xfixes::SelectionEventMask::SET_SELECTION_OWNER,
    )?
    .check()?;
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        while let Ok(event) = conn.wait_for_event() {
            if matches!(event, Event::XfixesSelectionNotify(_))
                && tx.try_send(()).is_err()
                && tx.is_closed()
            {
                break;
            }
        }
    });
    Ok(rx)
}
