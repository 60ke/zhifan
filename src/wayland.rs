// A recording session owns its own Wayland connection. Dropping it wakes the
// worker even when the clipboard is idle. No primary-selection reads.
use super::{Content, Model, Session};
use anyhow::{Result, ensure};
use gpui::{Context, Task};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    collections::HashMap,
    io::Read,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1 as ext_offer,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1 as wlr_offer,
};

pub fn display() -> Option<std::ffi::OsString> {
    std::env::var_os("WAYLAND_DISPLAY").or_else(|| std::env::var_os("ZHIFAN_WAYLAND_DISPLAY"))
}

pub struct Watch {
    _cancel: UnixStream,
    active: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

pub fn start(recording: Session, cx: &mut Context<Model>) -> Result<Watch> {
    let (cancel, stop) = UnixStream::pair()?;
    let active = Arc::new(AtomicBool::new(true));
    let enabled = active.clone();
    let (tx, rx) = async_channel::bounded(2);
    std::thread::Builder::new()
        .name("clipboard-wayland".into())
        .spawn(move || {
            let mut state = State {
                recording,
                stop: Some(stop),
                active: enabled,
                tx,
                ready: false,
                finished: false,
                types: HashMap::new(),
            };
            if let Err(e) = state.run() {
                eprintln!("Wayland clipboard: {e}");
            }
        })?;
    let session = active.clone();
    let task = cx.spawn(async move |weak, cx| {
        while let Ok(value) = rx.recv().await {
            if !session.load(Ordering::Acquire)
                || weak.update(cx, |m, cx| m.capture(value, cx)).is_err()
            {
                return;
            }
        }
        if !session.load(Ordering::Acquire) {
            return;
        }
        let _ = weak.update(cx, |m, cx| {
            if m.expire_recording(cx) {
                return;
            }
            m.recording = Session::Paused;
            m.dedup = Default::default();
            m.status = "后台读取不可用 · 可手动保存".into();
            cx.notify();
        });
    });
    Ok(Watch {
        active,
        _cancel: cancel,
        _task: task,
    })
}

struct State {
    // One-shot paste verification has no recording session to cancel.
    stop: Option<UnixStream>,
    recording: Session,
    active: Arc<AtomicBool>,
    tx: async_channel::Sender<Option<Content>>,
    ready: bool,
    finished: bool,
    types: HashMap<u32, Vec<String>>,
}

impl State {
    fn selection(&mut self, id: u32, conn: &Connection, request: impl FnOnce(String, &UnixStream)) {
        let types = self.types.remove(&id).unwrap_or_default();
        if !self.ready || self.recording.expired() || !self.active.load(Ordering::Acquire) {
            return;
        }
        let Some(mime) = choose(&types) else {
            return;
        };
        let Ok((reader, writer)) = UnixStream::pair() else {
            return;
        };
        request(mime.to_string(), &writer);
        drop(writer);
        if conn.flush().is_ok()
            && let Ok(content) = receive(reader, mime, self.stop.as_ref())
            && !self.recording.expired()
            && self.active.load(Ordering::Acquire)
        {
            let _ = self.tx.send_blocking(Some(content));
        }
    }
    fn connect() -> Result<(Connection, wayland_client::EventQueue<Self>)> {
        let conn = if std::env::var_os("WAYLAND_DISPLAY").is_none()
            && let Some(name) = display()
        {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
            let socket = std::path::PathBuf::from(runtime).join(name);
            ensure!(socket.is_absolute(), "缺少 Wayland 运行目录");
            Connection::from_socket(UnixStream::connect(socket)?)?
        } else {
            Connection::connect_to_env()?
        };
        let (globals, queue) = registry_queue_init::<Self>(&conn)?;
        let q = queue.handle();
        let seat: WlSeat = globals.bind(&q, 1..=1, ())?;
        if let Ok(manager) = globals.bind::<ExtDataControlManagerV1, _, _>(&q, 1..=1, ()) {
            manager.get_data_device(&seat, &q, ());
        } else {
            let manager: ZwlrDataControlManagerV1 = globals.bind(&q, 1..=1, ())?;
            manager.get_data_device(&seat, &q, ());
        }
        Ok((conn, queue))
    }
    fn run(&mut self) -> Result<()> {
        let (conn, mut queue) = Self::connect()?;
        // Initial offers describe the pre-existing clipboard. Do not request their bytes.
        queue.roundtrip(self)?;
        self.ready = true;
        while !self.finished && !self.tx.is_closed() {
            queue.dispatch_pending(self)?;
            if self.finished {
                break;
            }
            conn.flush()?;
            let Some(guard) = queue.prepare_read() else {
                continue;
            };
            let mut fds = [
                PollFd::new(
                    self.stop.as_ref().expect("recording stop socket"),
                    PollFlags::IN,
                ),
                PollFd::from_borrowed_fd(guard.connection_fd(), PollFlags::IN),
            ];
            poll(&mut fds, None)?;
            if !fds[0].revents().is_empty() {
                break;
            }
            guard.read()?;
        }
        Ok(())
    }
}

/// One-shot readback for explicit direct paste. Never insert the result in history.
pub fn verify(expected: &Content) -> Result<()> {
    let (_conn, mut queue) = State::connect()?;
    let (tx, rx) = async_channel::unbounded();
    let mut state = State {
        stop: None,
        recording: Session::Continuous,
        tx,
        ready: true,
        finished: false,
        types: HashMap::new(),
        active: Arc::new(AtomicBool::new(true)),
    };
    queue.roundtrip(&mut state)?;
    ensure!(
        !state.finished && rx.len() == 1 && rx.try_recv()?.as_ref() == Some(expected),
        "剪贴板已变化或读取失败"
    );
    Ok(())
}

fn choose(types: &[String]) -> Option<&'static str> {
    if types.len() >= 128
        || types.iter().any(|v| {
            super::x11_capture::PRIVATE_TARGETS
                .iter()
                .any(|name| name.eq_ignore_ascii_case(v))
        })
    {
        return None;
    }
    [
        "text/plain;charset=utf-8",
        "text/plain;charset=UTF-8",
        "UTF8_STRING",
        "text/plain",
        "image/png",
    ]
    .into_iter()
    .find(|mime| types.iter().any(|v| v == mime))
}

fn receive(mut stream: UnixStream, mime: &str, stop: Option<&UnixStream>) -> Result<Content> {
    let image = mime == "image/png";
    let limit = if image { 8 * 1024 * 1024 } else { 262144 };
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut bytes = Vec::new();
    let mut buf = [0u8; 16384];
    stream.set_nonblocking(true)?;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "剪贴板读取超时");
        // Poll before every chunk. Pause wins even when both sockets are ready.
        let data = PollFd::new(&stream, PollFlags::IN);
        let timeout = Some(&remaining.try_into()?);
        if let Some(stop) = stop {
            let mut fds = [data, PollFd::new(stop, PollFlags::IN)];
            ensure!(poll(&mut fds, timeout)? > 0, "剪贴板读取超时");
            ensure!(fds[1].revents().is_empty(), "采集已取消");
        } else {
            ensure!(poll(&mut [data], timeout)? > 0, "剪贴板读取超时");
        }
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ensure!(bytes.len() + n <= limit, "剪贴板内容过大");
        bytes.extend_from_slice(&buf[..n]);
    }
    if image {
        Content::png(bytes)
    } else {
        let text = String::from_utf8(bytes)?;
        ensure!(!text.trim().is_empty(), "空文本");
        Ok(Content::Text(text))
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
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
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore ExtDataControlManagerV1);
delegate_noop!(State: ignore ZwlrDataControlManagerV1);

// The staging ext and wlroots protocols use the same offer and selection semantics.
macro_rules! protocol {
    ($device:ident, $dev:ident, $offer:ident, $obj:ident) => {
        impl Dispatch<$offer::$obj, ()> for State {
            fn event(
                state: &mut Self, proxy: &$offer::$obj, event: $offer::Event,
                _: &(), _: &Connection, _: &QueueHandle<Self>,
            ) {
                if let $offer::Event::Offer { mime_type } = event {
                    let types = state.types.entry(proxy.id().protocol_id()).or_default();
                    if types.len() < 128 && mime_type.len() < 256 {
                        types.push(mime_type);
                    }
                }
            }
        }
        impl Dispatch<$device::$dev, ()> for State {
            event_created_child!(State, $device::$dev, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$obj, ())
            ]);
            fn event(
                state: &mut Self, _: &$device::$dev, event: $device::Event,
                _: &(), conn: &Connection, _: &QueueHandle<Self>,
            ) {
                match event {
                    $device::Event::Selection { id: Some(offer) } => {
                        state.selection(offer.id().protocol_id(), conn, |mime, writer| {
                            offer.receive(mime, writer.as_fd());
                        });
                        offer.destroy();
                    }
                    $device::Event::Selection { id: None } => {
                        let _ = state.tx.try_send(None);
                    }
                    $device::Event::PrimarySelection { id: Some(offer) } => {
                        state.types.remove(&offer.id().protocol_id());
                        offer.destroy();
                    }
                    $device::Event::Finished => state.finished = true,
                    _ => (),
                }
            }
        }
    };
}
protocol!(
    ext_device,
    ExtDataControlDeviceV1,
    ext_offer,
    ExtDataControlOfferV1
);
protocol!(
    wlr_device,
    ZwlrDataControlDeviceV1,
    wlr_offer,
    ZwlrDataControlOfferV1
);

use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
delegate_noop!(State: ignore XdgActivationV1);

pub fn activate(
    model: &gpui::Entity<Model>,
    request: super::instance::Request,
    cx: &mut gpui::App,
) {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    let Some(token) = request.token else {
        return;
    };
    let index = usize::from(request.mode == super::Launch::History);
    if let Some((handle, _)) = model.read(cx).windows[index].clone() {
        let _ = handle.update(cx, |_, w, _| {
            if let Err(err) = send_activation(w, token) {
                eprintln!("Wayland 窗口激活不可用 · {err}");
            }
        });
    }
}

fn send_activation(w: &gpui::Window, token: String) -> Result<()> {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use wayland_client::{
        backend::{Backend, ObjectId},
        protocol::wl_surface::WlSurface,
    };
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) = (
        w.display_handle()
            .map_err(|_| anyhow::anyhow!("显示器不可用"))?
            .as_raw(),
        HasWindowHandle::window_handle(w)
            .map_err(|_| anyhow::anyhow!("窗口不可用"))?
            .as_raw(),
    ) else {
        return Ok(());
    };
    // Both pointers are borrowed from this GPUI window on its foreground thread.
    // The guest backend and every proxy are dropped before the window borrow ends.
    let (backend, id) = unsafe {
        (
            Backend::from_foreign_display(display.display.as_ptr().cast()),
            ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast())?,
        )
    };
    let connection = Connection::from_backend(backend);
    let surface = WlSurface::from_id(&connection, id)?;
    let (globals, queue) = registry_queue_init::<State>(&connection)?;
    let activation = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ());
    globals.destroy();
    let activation = activation?;
    activation.activate(token, &surface);
    activation.destroy();
    connection.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn pause_interrupts_stalled_transfer() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let (cancel, stop) = UnixStream::pair().unwrap();
        writer.write_all(b"partial").unwrap();
        let worker = std::thread::spawn(move || {
            receive(reader, "text/plain", Some(&stop))
                .err()
                .unwrap()
                .to_string()
        });
        std::thread::sleep(Duration::from_millis(30));
        let start = Instant::now();
        drop(cancel);
        assert_eq!(worker.join().unwrap(), "采集已取消");
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(writer);
    }

    #[test]
    fn cancellation_takes_priority_over_buffered_data() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let (cancel, stop) = UnixStream::pair().unwrap();
        writer.write_all(b"old session").unwrap();
        drop(writer);
        drop(cancel);
        assert_eq!(
            receive(reader, "text/plain", Some(&stop))
                .err()
                .unwrap()
                .to_string(),
            "采集已取消"
        );
    }

    #[test]
    fn completed_transfers_work_with_and_without_recording() {
        let (_cancel, stop) = UnixStream::pair().unwrap();
        for signal in [Some(&stop), None] {
            let (reader, mut writer) = UnixStream::pair().unwrap();
            let expected = "知返".repeat(4096);
            writer.write_all(expected.as_bytes()).unwrap();
            drop(writer);
            assert!(
                matches!(receive(reader, "text/plain", signal), Ok(Content::Text(s)) if s == expected)
            );
        }
    }

    #[test]
    fn paused_transfer_is_never_requested() {
        let (tx, _rx) = async_channel::bounded(1);
        let mut state = State {
            stop: None,
            recording: Session::Continuous,
            tx,
            active: Arc::new(AtomicBool::new(true)),
            ready: true,
            finished: false,
            types: HashMap::new(),
        };
        state.types.insert(3, vec!["text/plain".into()]);
        state.active.store(false, Ordering::Release);
        let (client, _server) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        state.selection(3, &conn, |_, _| {
            panic!("requested content after cancellation")
        });
        assert!(state.types.is_empty());
    }
    #[test]
    fn ignores_sensitive_hints_and_unknown_formats() {
        assert_eq!(
            choose(&["text/plain".into(), "x-kde-passwordManagerHint".into()]),
            None
        );
        assert_eq!(choose(&["text/html".into()]), None);
        assert_eq!(
            choose(&["image/png".into(), "text/plain".into()]),
            Some("text/plain")
        );
    }
}
