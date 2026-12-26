// X11-only integration. Wayland compositors must mediate global shortcuts and input.
use anyhow::{Result, ensure};

use std::sync::Arc;
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*, xtest},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub struct Desktop {
    conn: Arc<RustConnection>,
    panel: Window,
    root: Window,
    shortcut: Option<(Keycode, Keycode)>,
    target: Option<Window>,
    toggle_return: Option<Window>,
}

impl Desktop {
    fn identify(marker: &str) -> Result<(RustConnection, Window, Window)> {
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
        let window = found.ok_or_else(|| anyhow::anyhow!("找不到知返窗口"))?;
        Ok((conn, root, window))
    }

    fn set_icon(conn: &RustConnection, window: Window) -> Result<()> {
        // The tray stores network-order ARGB bytes. EWMH expects CARDINALs
        // in the connection's byte order, prefixed by width and height.
        let argb = include_bytes!(concat!(env!("OUT_DIR"), "/tray.argb"));
        let mut icon = Vec::with_capacity(2 + argb.len() / 4);
        icon.extend([112, 112]);
        icon.extend(
            argb.as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_be_bytes),
        );
        let atom = conn.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
        conn.change_property32(PropMode::REPLACE, window, atom, AtomEnum::CARDINAL, &icon)?
            .check()?;
        Ok(())
    }

    fn grab_shortcut(&self) -> Result<(Keycode, Keycode)> {
        let conn = &*self.conn;
        let panel = self.panel;
        let root = self.root;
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
        conn.change_window_attributes(
            panel,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        Ok((ctrl, v))
    }

    pub fn shortcut_ready(&self) -> bool {
        self.shortcut.is_some()
    }

    pub fn install(
        history: bool,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<super::panel::Panel>,
    ) -> Option<Self> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return None;
        }
        let marker = format!("zhifan-panel-{}", std::process::id());
        w.set_window_title(&marker);
        let result = Self::identify(&marker);
        w.set_window_title(if history {
            "知返 · 全部历史"
        } else {
            "知返"
        });
        let (conn, root, window) = result
            .map_err(|e| eprintln!("X11 窗口识别失败: {e}"))
            .ok()?;
        if let Err(e) = Self::set_icon(&conn, window) {
            eprintln!("X11 图标设置失败: {e}");
        }
        if history {
            return None;
        }
        let mut desktop = Self {
            conn: Arc::new(conn),
            panel: window,
            root,
            shortcut: None,
            target: None,
            toggle_return: None,
        };
        desktop.retry_shortcut(w, cx);
        Some(desktop)
    }

    pub fn retry_shortcut(
        &mut self,
        w: &mut gpui::Window,
        cx: &mut gpui::Context<super::panel::Panel>,
    ) {
        if self.shortcut_ready() {
            return;
        }
        let (ctrl, key) = match self.grab_shortcut() {
            Ok(keys) => keys,
            Err(e) => {
                // This dedicated connection owns only our four lock variants.
                // Release partial grabs without touching the other client's keys.
                if let Ok(cookie) = self.conn.ungrab_key(0, self.root, ModMask::ANY) {
                    let _ = cookie.check();
                }
                eprintln!("Ctrl+Alt+V 注册失败: {e}");
                return;
            }
        };
        self.shortcut = Some((ctrl, key));
        let conn = self.conn.clone();
        let (tx, rx) = async_channel::bounded(1);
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
    }

    pub fn reposition(&self, dock: &crate::dock::Dock, scale: f32) -> Result<()> {
        let c = &*self.conn;
        let pointer = c.query_pointer(self.root)?.reply()?;
        let monitors = x11rb::protocol::randr::get_monitors(c, self.root, true)?.reply()?;
        let (mx, my) = (i32::from(pointer.root_x), i32::from(pointer.root_y));
        let monitor = monitors
            .monitors
            .iter()
            // Offset outputs can leave gaps in the X11 root window.
            .filter(|m| m.width > 0 && m.height > 0)
            .min_by_key(|m| {
                let (x, y) = (i32::from(m.x), i32::from(m.y));
                let dx = i64::from(mx - mx.clamp(x, x + i32::from(m.width) - 1));
                let dy = i64::from(my - my.clamp(y, y + i32::from(m.height) - 1));
                dx * dx + dy * dy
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

    /// Return false when pressing the shortcut a second time requests hiding.
    pub fn summon(&mut self, target: Window, w: &gpui::Window) -> Result<bool> {
        let c = &self.conn;
        ensure!(c.get_input_focus()?.reply()?.focus == target, "焦点已改变");
        if target == self.panel {
            if let Some(previous) = self.target.take().or(self.toggle_return.take()) {
                // Even if the old target closed, the toggle still hides us.
                let _ = self.restore(previous, false);
            }
            return Ok(false);
        }
        self.cancel();
        let focus = self.map_raised()?;
        if focus != target && focus != self.panel {
            // Another window won focus during mapping. Withdraw without
            // grabbing focus or leaving an unarmed, empty panel behind.
            return Ok(false);
        }
        w.activate_window();
        self.target = (target > 1 && target != self.root).then_some(target);
        Ok(true)
    }

    pub fn hide(&mut self) -> Result<()> {
        self.cancel();
        self.conn.unmap_window(self.panel)?.check()?;
        Ok(())
    }

    pub fn show(&self, w: &gpui::Window) -> Result<()> {
        self.map_raised()?;
        w.activate_window();
        Ok(())
    }

    fn map_raised(&self) -> Result<Window> {
        let c = &self.conn;
        let mapping = c.map_window(self.panel)?;
        c.configure_window(
            self.panel,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;
        // GPUI activates on a different X connection. A flush alone doesn't
        // order SetInputFocus after MapWindow. Wait for a server round trip.
        let focus = c.get_input_focus()?.reply()?.focus;
        mapping.check()?;
        Ok(focus)
    }

    pub fn cancel(&mut self) {
        self.target = None;
        self.toggle_return = None;
    }

    pub fn blur(&mut self) {
        // GPUI reports FocusOut during a passive shortcut grab as well as
        // actual focus loss. Always disarm paste. Only the second shortcut
        // may use the old target, and only if X still reports panel focus.
        let previous = self.target.take().or(self.toggle_return.take());
        self.toggle_return = previous.filter(|_| {
            self.conn
                .get_input_focus()
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some_and(|reply| reply.focus == self.panel)
        });
    }

    pub fn armed(&self) -> bool {
        self.target.is_some()
    }

    pub fn dismiss(&mut self, paste: bool) -> Result<()> {
        let Some(target) = self.target.take() else {
            return Ok(());
        };
        self.restore(target, paste)
    }

    fn restore(&self, target: Window, paste: bool) -> Result<()> {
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
        let (ctrl, v) = self
            .shortcut
            .ok_or_else(|| anyhow::anyhow!("快捷键不可用"))?;
        xtest::get_version(&**c, 2, 2)?.reply()?;
        // Keep the final focus check and the four key events together. Always ungrab on error.
        c.grab_server()?.check()?;
        let result = (|| -> Result<()> {
            ensure!(c.get_input_focus()?.reply()?.focus == target, "目标已改变");
            let mask = c.query_pointer(self.root)?.reply()?.mask;
            ensure!(u16::from(mask) & 0xed == 0, "请先松开组合键");
            for (ty, key) in [
                (KEY_PRESS_EVENT, ctrl),
                (KEY_PRESS_EVENT, v),
                (KEY_RELEASE_EVENT, v),
                (KEY_RELEASE_EVENT, ctrl),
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
