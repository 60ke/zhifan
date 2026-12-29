// X11-only integration. Wayland compositors must mediate global shortcuts and input.
use crate::output::Selection;
use anyhow::{Result, ensure};

use std::sync::Arc;
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*, xtest},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

// KWin chooses the position of normal xdg_toplevels. Use XWayland for
// geometry only, keeping clipboard capture on the native Wayland socket.
pub fn select_panel_backend() -> Result<()> {
    use std::{env, os::unix::process::CommandExt, process::Command};
    let Some(display) = env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let kde = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("KDE"))
        || env::var("KDE_FULL_SESSION").as_deref() == Ok("true");
    if !kde
        || env::var_os("SWAYSOCK").is_some()
        || env::var_os("WAYLAND_SOCKET").is_some()
        || env::var("ZHIFAN_BACKEND").as_deref() == Ok("wayland")
        || env::var_os("DISPLAY").is_none_or(|v| v.is_empty())
        || x11rb::connect(None).is_err()
    {
        return Ok(());
    }
    // Re-exec before opening the history or starting any worker. Never
    // mutate the process environment from a running GUI.
    Err(Command::new(env::current_exe()?)
        .args(env::args_os().skip(1))
        .env("ZHIFAN_WAYLAND_DISPLAY", display)
        .env_remove("WAYLAND_DISPLAY")
        .exec()
        .into())
}

const CONTROL_L: Keysym = 0xffe3;
const V_KEYSYM: Keysym = b'v' as Keysym;

pub const SHORTCUTS: [&str; 3] = ["Ctrl+Alt+V", "Ctrl+Alt+B", "Ctrl+Alt+Z"];

#[derive(Clone, Copy)]
struct Shortcut {
    key: Keycode,
    ctrl: Keycode,
    v: Keycode,
}

pub struct Desktop {
    conn: Arc<RustConnection>,
    panel: Window,
    root: Window,
    shortcut: Option<Shortcut>,
    pub binding: &'static str,
    target: Option<Window>,
    toggle_return: Option<Window>,
}

// Root properties use physical pixels. Clip before scaling so adjacent
// displays and their taskbars cannot extend the chosen output.
fn intersect_area([x, y, w, h]: [i32; 4], area: &[u32]) -> Option<[i32; 4]> {
    let &[left, top, width, height] = area else {
        return None;
    };
    let [left, top] = [left as i32, top as i32];
    let right = left.checked_add(i32::try_from(width).ok()?)?.min(x + w);
    let bottom = top.checked_add(i32::try_from(height).ok()?)?.min(y + h);
    let (left, top) = (left.max(x), top.max(y));
    // Ignore stale slivers after a monitor is moved or disconnected.
    if right < left.saturating_add(w.min(320)) || bottom < top.saturating_add(h.min(215)) {
        return None;
    }
    Some([left, top, right - left, bottom - top])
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

    fn register(&mut self, binding: &'static str, save: impl FnOnce() -> Result<()>) -> Result<()> {
        let conn = &*self.conn;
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
        let v = lookup(V_KEYSYM)?;
        let ctrl = lookup(CONTROL_L)?;
        let key = lookup(match binding {
            "Ctrl+Alt+B" => 0x62,
            "Ctrl+Alt+Z" => 0x7a,
            "Ctrl+Alt+V" => V_KEYSYM,
            _ => anyhow::bail!("不支持的快捷键"),
        })?;
        if self.accepts(key) {
            save()?;
            self.binding = binding;
            return Ok(());
        }
        // Keep the previous grab until all lock variants and persistence succeed.
        let release = |code| {
            if let Ok(cookie) = conn.ungrab_key(code, root, ModMask::ANY) {
                let _ = cookie.check();
            }
        };
        let result = (|| -> Result<()> {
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
                    key,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )?
                .check()
                .map_err(|_| anyhow::anyhow!("{binding} 注册失败，请检查快捷键占用"))?;
            }
            save()
        })();
        if let Err(e) = result {
            release(key);
            return Err(e);
        }
        if let Some(old) = self.shortcut {
            release(old.key);
        }
        self.shortcut = Some(Shortcut { key, ctrl, v });
        self.binding = binding;
        self.cancel();
        Ok(())
    }

    pub fn set_shortcut(&mut self, binding: &'static str, db: &zhifan::History) -> Result<()> {
        self.register(binding, || db.set("x11_shortcut", binding))
    }

    pub fn accepts(&self, key: Keycode) -> bool {
        self.shortcut.is_some_and(|active| active.key == key)
    }

    pub fn shortcut_ready(&self) -> bool {
        self.shortcut.is_some()
    }

    pub fn install(
        history: bool,
        saved: Option<String>,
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
        // GPUI falls back to server decorations on non-composited X11.
        // Explicitly opt this panel out even when no compositor is running.
        if let Ok(cookie) = conn.intern_atom(false, b"_MOTIF_WM_HINTS")
            && let Ok(atom) = cookie.reply()
        {
            let _ = conn
                .change_property32(
                    PropMode::REPLACE,
                    window,
                    atom.atom,
                    atom.atom,
                    &[2, 0, 0, 0, 0],
                )
                .map(|cookie| cookie.check());
        }
        conn.change_window_attributes(
            window,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )
        .ok()?
        .check()
        .ok()?;
        let binding = SHORTCUTS
            .into_iter()
            .find(|key| Some(*key) == saved.as_deref())
            .unwrap_or(SHORTCUTS[0]);
        let mut desktop = Self {
            binding,
            conn: Arc::new(conn),
            panel: window,
            root,
            shortcut: None,
            target: None,
            toggle_return: None,
        };
        if crate::wayland::display().is_some() {
            return Some(desktop);
        }
        desktop.retry_shortcut();
        let conn = desktop.conn.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            while let Ok(event) = conn.wait_for_event() {
                if matches!(event, Event::DestroyNotify(_)) {
                    break;
                }
                if let Event::KeyPress(e) = event
                    && let Ok(cookie) = conn.get_input_focus()
                    && let Ok(reply) = cookie.reply()
                    && tx.send_blocking((e.detail, reply.focus)).is_err()
                {
                    break;
                }
            }
        });
        cx.spawn_in(w, async move |weak, cx| {
            while let Ok((key, target)) = rx.recv().await {
                if weak
                    .update_in(cx, |panel, w, cx| panel.summon(key, target, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(desktop)
    }

    pub fn retry_shortcut(&mut self) {
        if crate::wayland::display().is_none()
            && !self.shortcut_ready()
            && let Err(e) = self.register(self.binding, || Ok(()))
        {
            eprintln!("{e}");
        }
    }

    fn cardinals(&self, name: &str, offset: u32, count: u32) -> Option<Vec<u32>> {
        let atom = self
            .conn
            .intern_atom(true, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom;
        if atom == x11rb::NONE {
            return None;
        }
        let reply = self
            .conn
            .get_property(false, self.root, atom, AtomEnum::CARDINAL, offset, count)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.collect())
    }

    fn work_area(&self, monitor: [i32; 4]) -> Option<[i32; 4]> {
        let desktop = self
            .cardinals("_NET_CURRENT_DESKTOP", 0, 1)
            .and_then(|v| v.first().copied())
            .unwrap_or(0);
        // GNOME exposes individual rectangles. EWMH supplies one rectangle
        // per virtual desktop, potentially spanning several monitors.
        if let Some(values) = self.cardinals(&format!("_GTK_WORKAREAS_D{desktop}"), 0, 256)
            && values.len() % 4 == 0
            && let Some(area) = values
                .chunks_exact(4)
                .filter_map(|rect| intersect_area(monitor, rect))
                .max_by_key(|r| i64::from(r[2]) * i64::from(r[3]))
        {
            return Some(area);
        }
        let rect = self.cardinals("_NET_WORKAREA", desktop.checked_mul(4)?, 4)?;
        intersect_area(monitor, &rect)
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
        let bounds = [
            i32::from(monitor.x),
            i32::from(monitor.y),
            i32::from(monitor.width),
            i32::from(monitor.height),
        ];
        let work = self.work_area(bounds);
        let [left, top, width, height] = work.unwrap_or(bounds);
        let (w, h) = (width as f32 / scale, height as f32 / scale);
        let [x, y, panel_w, panel_h] = if work.is_some() {
            dock.layout(w, h, 0.)
        } else {
            dock.rect(w, h)
        };
        // Independent rounding can put a right or bottom edge one pixel outside.
        let size = |v: f32, limit| ((v * scale).round() as i32).clamp(1, limit);
        let pw = size(panel_w, width);
        let ph = size(panel_h, height);
        c.configure_window(
            self.panel,
            &ConfigureWindowAux::new()
                .x(left + ((x * scale).round() as i32).clamp(0, width - pw))
                .y(top + ((y * scale).round() as i32).clamp(0, height - ph))
                .width(pw as u32)
                .height(ph as u32),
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
                let _ = self.restore(previous, None);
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

    pub fn dismiss(&mut self, paste: Option<Selection>) -> Result<()> {
        let Some(target) = self.target.take() else {
            return Ok(());
        };
        self.restore(target, paste)
    }

    fn restore(&self, target: Window, paste: Option<Selection>) -> Result<()> {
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
        let Some(selection) = paste else {
            return Ok(());
        };
        let Shortcut { ctrl, v, key } = self
            .shortcut
            .ok_or_else(|| anyhow::anyhow!("快捷键不可用"))?;
        xtest::get_version(&**c, 2, 2)?.reply()?;
        // Keep the final focus check and the four key events together. Always ungrab on error.
        c.grab_server()?.check()?;
        let result = (|| -> Result<()> {
            ensure!(c.get_input_focus()?.reply()?.focus == target, "目标已改变");
            // A saved physical keycode can now mean Cut or a plain letter.
            // Check the live core mapping under the same grab as the key events.
            let ctrl_map = c.get_keyboard_mapping(ctrl, 1)?;
            let v_map = c.get_keyboard_mapping(v, 1)?;
            let modifiers = c.get_modifier_mapping()?.reply()?;
            let stride = usize::from(modifiers.keycodes_per_modifier());
            // X11 modifier order is Shift, Lock, Control, Mod1 through Mod5.
            ensure!(
                ctrl_map.reply()?.keysyms.first() == Some(&CONTROL_L)
                    && v_map.reply()?.keysyms.first() == Some(&V_KEYSYM)
                    && modifiers.keycodes[2 * stride..3 * stride].contains(&ctrl)
                    && !modifiers.keycodes[..2 * stride].contains(&ctrl)
                    && !modifiers.keycodes[3 * stride..].contains(&ctrl)
                    && !modifiers.keycodes.contains(&v),
                "键位映射已改变，请手动粘贴"
            );
            let mask = c.query_pointer(self.root)?.reply()?.mask;
            ensure!(u16::from(mask) & 0xed == 0, "请先松开组合键");
            // Pointer masks only cover modifiers. A held V would otherwise
            // be released by our synthetic Ctrl+V, even for a B/Z binding.
            let down = c.query_keymap()?.reply()?.keys;
            for code in [key, v] {
                ensure!(
                    down[usize::from(code / 8)] & (1 << (code % 8)) == 0,
                    "请先松开唤醒键和 V"
                );
            }
            // Use this connection while the server is grabbed. Reading the
            // payload via another X client here would deadlock the server.
            ensure!(
                c.get_selection_owner(selection.atom)?.reply()?.owner == selection.owner,
                "剪贴板已改变，已取消粘贴"
            );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Content, output::ClipboardWriter};

    #[test]
    fn work_area_clips_signed_origins_and_rejects_stale_outputs() {
        let screen = [-1280, 56, 1280, 1024];
        assert_eq!(
            intersect_area(screen, &[(-1200i32) as u32, 0, 3120, 1032]),
            Some([-1200, 56, 1200, 976])
        );
        for area in [
            [0, 0, 1920, 1080],
            [u32::MAX, 0, 1920, 1080],
            [0, 0, u32::MAX, 1080],
            [0, 0, 0, 0],
        ] {
            assert_eq!(intersect_area(screen, &area), None);
        }
    }

    #[test]
    #[ignore = "requires a dedicated Xvfb with ZHIFAN_TEST_DISPLAY set"]
    fn replaced_clipboard_cancels_paste() -> Result<()> {
        let display = std::env::var("ZHIFAN_TEST_DISPLAY")?;
        ensure!(!display.is_empty() && display == std::env::var("DISPLAY")?);
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let (other, _) = x11rb::connect(None)?;
        let window = |c: &RustConnection| -> Result<Window> {
            let id = c.generate_id()?;
            c.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                id,
                root,
                0,
                0,
                100,
                100,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new().event_mask(EventMask::KEY_PRESS),
            )?
            .check()?;
            c.map_window(id)?.check()?;
            Ok(id)
        };
        let panel = window(&conn)?;
        let target = window(&other)?;
        let mut desktop = Desktop {
            conn: Arc::new(conn),
            panel,
            root,
            shortcut: None,
            binding: SHORTCUTS[0],
            target: None,
            toggle_return: None,
        };
        desktop.register(SHORTCUTS[0], || Ok(()))?;
        let mut writer = ClipboardWriter::default();
        for content in [
            Content::Text("知返".into()),
            Content::png(include_bytes!("../design/B0.png").to_vec())?,
        ] {
            other
                .set_input_focus(InputFocus::PARENT, panel, x11rb::CURRENT_TIME)?
                .check()?;
            let selection = writer.write_x11(&content)?;
            let atom = selection.atom;
            other
                .set_selection_owner(target, atom, x11rb::CURRENT_TIME)?
                .check()?;
            desktop.target = Some(target);
            let err = desktop.dismiss(Some(selection)).unwrap_err();
            assert!(err.to_string().contains("剪贴板已改变"), "{err}");
            assert!(!desktop.armed());
            assert_eq!(other.get_selection_owner(atom)?.reply()?.owner, target);
            assert_eq!(other.get_input_focus()?.reply()?.focus, target);
            while let Some(event) = other.poll_for_event()? {
                assert!(!matches!(event, Event::KeyPress(_)));
            }

            // A fresh, explicit selection can still paste after cancellation.
            other
                .set_input_focus(InputFocus::PARENT, panel, x11rb::CURRENT_TIME)?
                .check()?;
            let selection = writer.write_x11(&content)?;
            desktop.target = Some(target);
            desktop.dismiss(Some(selection))?;
            desktop.conn.get_input_focus()?.reply()?;
            let shortcut = desktop.shortcut.unwrap();
            let mut pressed = Vec::new();
            while let Some(event) = other.poll_for_event()? {
                if let Event::KeyPress(key) = event {
                    pressed.push(key.detail);
                }
            }
            assert_eq!(pressed, [shortcut.ctrl, shortcut.v]);
        }
        Ok(())
    }
}
