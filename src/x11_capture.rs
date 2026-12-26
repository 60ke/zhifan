//! X11 clipboard transfers run off the UI thread. One session owns its
//! selection listener, requestor, cancellation socket and bounded delivery queue.
use super::{Content, Model, Session};
use anyhow::{Result, ensure};
use gpui::{Context, Task};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    hash::{BuildHasher, RandomState},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};
use x11_clipboard::Context as Selection;
use x11rb::{
    connection::Connection,
    protocol::{
        Event, xfixes,
        xproto::{Atom, AtomEnum, ConnectionExt, GetPropertyReply, Property},
    },
};
use zeroize::Zeroize;

pub(crate) const PRIVATE_TARGETS: &[&str] = &[
    "x-kde-passwordManagerHint",
    "application/x-kde-passwordManagerHint",
    "application/x-kde-onlyReplaceEmpty",
    "application/x-keepassxc",
    "application/x-qt-windows-mime;value=\"Clipboard Viewer Ignore\"",
    "application/x-qt-windows-mime;value=\"ExcludeClipboardContentFromMonitorProcessing\"",
];

const TEXT_LIMIT: usize = 256 * 1024;
const PNG_LIMIT: usize = 8 * 1024 * 1024;

pub struct Watch {
    _cancel: UnixStream,
    _task: Task<()>,
}

impl Watch {
    pub fn start(session: Session, cx: &mut Context<Model>) -> Result<Self> {
        let (cancel, stop) = UnixStream::pair()?;
        let (tx, rx) = async_channel::bounded(2);
        std::thread::Builder::new()
            .name("clipboard-x11".into())
            .spawn(move || {
                if let Err(err) = monitor(stop, tx, session) {
                    eprintln!("X11 clipboard: {err}");
                }
            })?;
        let task = cx.spawn(async move |weak, cx| {
            while let Ok(content) = rx.recv().await {
                if weak
                    .update(cx, |m, cx| {
                        if m.recording == session && !m.expire_recording(cx) && m.x11.is_some() {
                            m.capture(Some(content), cx);
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = weak.update(cx, |m, cx| {
                if m.recording != session || m.expire_recording(cx) {
                    return;
                }
                m.recording = Session::Paused;
                m.last = None;
                m.status = "X11 后台读取不可用 · 可手动保存".into();
                cx.notify();
            });
        });
        Ok(Self {
            _cancel: cancel,
            _task: task,
        })
    }
}

fn subscribe(ctx: &Selection) -> Result<()> {
    let c = &ctx.connection;
    xfixes::query_version(c, 5, 0)?.reply()?;
    xfixes::select_selection_input(
        c,
        ctx.window,
        ctx.atoms.clipboard,
        xfixes::SelectionEventMask::SET_SELECTION_OWNER,
    )?
    .check()?;
    Ok(())
}

// Tk can change its clipboard without reclaiming ownership. Compare polls
// against the existing selection locally, without queueing its bytes for UI.
#[derive(Default)]
struct Baseline {
    key: RandomState,
    fingerprint: Option<u64>,
}

impl Baseline {
    fn suppress(&mut self, initial: bool, content: &mut Content) -> bool {
        if !initial && self.fingerprint.is_none() {
            return false;
        }
        let fingerprint = match content {
            Content::Text(text) => self.key.hash_one((0u8, text.as_bytes())),
            Content::Png(png) => self.key.hash_one((1u8, png.bytes())),
        };
        if !initial && self.fingerprint != Some(fingerprint) {
            self.fingerprint = None;
            return false;
        }
        self.fingerprint = Some(fingerprint);
        if let Content::Text(text) = content {
            text.zeroize();
        }
        true
    }
}

fn monitor(stop: UnixStream, tx: async_channel::Sender<Content>, session: Session) -> Result<()> {
    let listener = Selection::new(None)?;
    let events = subscribe(&listener).is_ok();
    let mut reader = Reader::new(&listener, &stop)?;
    let mut initial = true;
    let mut baseline = Baseline::default();
    let mut png_owner = None;
    let mut private_owner = None;
    let mut notified = false;
    while !tx.is_closed() && !session.expired() {
        let owner = listener
            .connection
            .get_selection_owner(listener.atoms.clipboard)?
            .reply()?
            .owner;
        if notified || private_owner != Some(owner) {
            private_owner = None;
        }
        if owner == 0 {
            png_owner = None;
            initial = false;
        } else if private_owner.is_none() {
            // Owners that replace text without claiming the selection (Tk)
            // need a periodic check. For PNG, don't pull megabytes repeatedly.
            let skip_png = events && (initial || (!notified && png_owner == Some(owner)));
            let result = reader.read(skip_png);
            let current = listener
                .connection
                .get_selection_owner(listener.atoms.clipboard)?
                .reply()?
                .owner;
            // A client may reclaim the selection with the same window ID
            // while a conversion is pending. Never mix two generations.
            if changed(&listener)? || current != owner {
                reader = Reader::new(&listener, &stop)?;
                notified = true;
                initial = false;
                continue;
            }

            match result {
                Ok(Sample::Value(mut content)) => {
                    png_owner = matches!(content, Content::Png(_)).then_some(owner);
                    if !baseline.suppress(initial, &mut content)
                        && tx.send_blocking(content).is_err()
                    {
                        break;
                    }
                    initial = false;
                }
                Ok(Sample::SkippedPng) => {
                    png_owner = Some(owner);
                    initial = false;
                }
                Ok(Sample::Private) => {
                    // Sticky for this ownership period: even if TARGETS later
                    // drops the hint, never request these bytes on a retry.
                    private_owner = Some(owner);
                    png_owner = None;
                }
                Ok(Sample::Ignore) => {
                    // An unsupported initial offer is not a baseline.
                    // A later retry on the same owner must not backfill it.
                    png_owner = None;
                }
                Err(_) => {
                    if tx.is_closed() {
                        break;
                    }
                    // A late reply to a timed-out transfer must not authorize
                    // or supply bytes for a subsequent clipboard item.
                    reader = Reader::new(&listener, &stop)?;
                }
            }
        }
        let interval = if !events {
            500
        } else if png_owner.is_some() {
            5000
        } else {
            1000
        };
        let deadline = Instant::now() + Duration::from_millis(interval);
        loop {
            notified = changed(&listener)?;
            if notified || Instant::now() >= deadline {
                break;
            }
            let mut fds = [
                PollFd::new(&stop, PollFlags::IN),
                PollFd::new(listener.connection.stream(), PollFlags::IN),
            ];
            poll(
                &mut fds,
                Some(
                    &deadline
                        .saturating_duration_since(Instant::now())
                        .try_into()?,
                ),
            )?;
            if !fds[0].revents().is_empty() {
                return Ok(());
            }
        }
        if notified {
            initial = false;
        }
    }
    Ok(())
}

fn changed(listener: &Selection) -> Result<bool> {
    let mut changed = false;
    while let Some(event) = listener.connection.poll_for_event()? {
        changed |= matches!(event, Event::XfixesSelectionNotify(_));
    }
    Ok(changed)
}

enum Sample {
    Private,
    Ignore,
    SkippedPng,
    Value(Content),
}

struct Reader<'a> {
    listener: &'a Selection,
    stop: &'a UnixStream,
    ctx: Selection,
    private: Vec<Atom>,
    formats: Vec<Atom>,
    png: Atom,
}

impl<'a> Reader<'a> {
    fn new(listener: &'a Selection, stop: &'a UnixStream) -> Result<Self> {
        let ctx = Selection::new(None)?;
        let atoms = |names: &[&str]| {
            names
                .iter()
                .map(|s| ctx.get_atom(s))
                .collect::<Result<Vec<_>, _>>()
        };
        let private = atoms(PRIVATE_TARGETS)?;
        let formats = atoms(&[
            "image/png",
            "UTF8_STRING",
            "text/plain;charset=utf-8",
            "text/plain;charset=UTF-8",
            "STRING",
            "TEXT",
            "text/plain",
        ])?;
        Ok(Self {
            listener,
            stop,
            png: formats[0],
            ctx,
            private,
            formats,
        })
    }

    fn wait(&self, deadline: Instant, accepts: impl Fn(Event) -> bool) -> Result<()> {
        let c = &self.ctx.connection;
        while Instant::now() < deadline {
            if let Some(event) = c.poll_for_event()? {
                if accepts(event) {
                    return Ok(());
                }
                continue;
            }
            let mut fds = [
                PollFd::new(self.stop, PollFlags::IN),
                PollFd::new(self.listener.connection.stream(), PollFlags::IN),
                PollFd::new(c.stream(), PollFlags::IN),
            ];
            poll(
                &mut fds,
                Some(
                    &deadline
                        .saturating_duration_since(Instant::now())
                        .try_into()?,
                ),
            )?;
            ensure!(
                fds[0].revents().is_empty() && fds[1].revents().is_empty(),
                "采集已取消"
            );
        }
        anyhow::bail!("剪贴板读取超时")
    }

    fn property(&self, limit: usize) -> Result<GetPropertyReply> {
        let ctx = &self.ctx;
        let r = ctx
            .connection
            .get_property(
                true,
                ctx.window,
                ctx.atoms.property,
                AtomEnum::ANY,
                0,
                limit.div_ceil(4) as u32,
            )?
            .reply()?;
        ensure!(
            r.bytes_after == 0 && r.value.len() <= limit,
            "剪贴板内容过大"
        );
        Ok(r)
    }

    fn convert(&self, target: Atom, limit: usize, deadline: Instant) -> Result<GetPropertyReply> {
        let ctx = &self.ctx;
        let a = &ctx.atoms;
        ctx.connection
            .convert_selection(
                ctx.window,
                a.clipboard,
                target,
                a.property,
                x11rb::CURRENT_TIME,
            )?
            .check()?;
        self.wait(deadline,|event|matches!(event,Event::SelectionNotify(e)
            if e.requestor==ctx.window && e.target==target && e.selection==a.clipboard && e.property==a.property))?;
        self.property(limit)
    }

    fn read(&self, skip_png: bool) -> Result<Sample> {
        let ctx = &self.ctx;
        let a = &ctx.atoms;
        let targets = self.convert(a.targets, 512, Instant::now() + Duration::from_millis(250))?;
        ensure!(
            targets.type_ == u32::from(AtomEnum::ATOM) && targets.format == 32,
            "无效的剪贴板格式"
        );
        let offered: Vec<_> = targets.value32().unwrap().collect();
        if offered.len() >= 128 || self.private.iter().any(|t| offered.contains(t)) {
            return Ok(Sample::Private);
        }
        let Some(&target) = self.formats.iter().find(|t| offered.contains(t)) else {
            return Ok(Sample::Ignore);
        };
        let image = target == self.png;
        if image && skip_png {
            return Ok(Sample::SkippedPng);
        }
        let limit = if image { PNG_LIMIT } else { TEXT_LIMIT };
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut reply = self.convert(target, limit, deadline)?;
        let incremental = reply.type_ == a.incr;
        let mut bytes = Vec::new();
        if incremental {
            ensure!(
                reply.format == 32
                    && reply.value32().unwrap().next().unwrap_or(0) as usize <= limit,
                "剪贴板内容过大"
            );
        }
        loop {
            if incremental {
                self.wait(deadline, |e| {
                    matches!(e,Event::PropertyNotify(p)
                    if p.window==ctx.window && p.atom==a.property && p.state==Property::NEW_VALUE)
                })?;
                reply = self.property(limit - bytes.len())?;
            }
            ensure!(
                reply.format == 8
                    && (reply.type_ == target
                        || (!image && self.formats[1..].contains(&reply.type_))),
                "剪贴板格式变化"
            );
            if !incremental {
                bytes = reply.value;
                break;
            }
            if reply.value.is_empty() {
                break;
            }
            bytes.extend_from_slice(&reply.value);
        }
        if image {
            return Ok(match Content::png(bytes) {
                Ok(content) => Sample::Value(content),
                Err(_) => Sample::SkippedPng,
            });
        }
        let text = if reply.type_ == u32::from(AtomEnum::STRING) {
            bytes.into_iter().map(char::from).collect()
        } else {
            String::from_utf8(bytes)?
        };
        if text.trim().is_empty() || text.len() > TEXT_LIMIT {
            return Ok(Sample::Ignore);
        }
        Ok(Sample::Value(Content::Text(text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_text_is_cleared_and_never_forwarded() {
        let mut baseline = Baseline::default();
        for initial in [true, false, false] {
            let mut old = Content::Text("暂停期间".into());
            assert!(baseline.suppress(initial, &mut old));
            assert!(matches!(old, Content::Text(s) if s.is_empty()));
        }
        for text in ["恢复之后", "暂停期间"] {
            let mut next = Content::Text(text.into());
            assert!(!baseline.suppress(false, &mut next));
            assert!(matches!(next, Content::Text(s) if s == text));
        }
    }

    #[test]
    fn empty_start_does_not_swallow_first_copy() {
        let mut baseline = Baseline::default();
        let mut first = Content::Text("first".into());
        assert!(!baseline.suppress(false, &mut first));
        assert!(matches!(first, Content::Text(s) if s == "first"));
    }
}
