// Request TARGETS before asking GPUI for clipboard bytes. Run the conversion
// off the UI thread: this process can itself own the selection.
use super::Model;
use gpui::{AppContext, Context, Task};
use std::time::{Duration, Instant};
use x11_clipboard::Context as Selection;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{AtomEnum, ConnectionExt},
    },
};

pub(crate) const PRIVATE_TARGETS: &[&str] = &[
    "x-kde-passwordManagerHint",
    "application/x-kde-passwordManagerHint",
    "application/x-kde-onlyReplaceEmpty",
    "application/x-keepassxc",
    "application/x-qt-windows-mime;value=\"Clipboard Viewer Ignore\"",
    "application/x-qt-windows-mime;value=\"ExcludeClipboardContentFromMonitorProcessing\"",
];

struct Permit(Selection, u32);
impl Permit {
    fn current(&self) -> bool {
        self.0
            .connection
            .get_selection_owner(self.0.atoms.clipboard)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|r| r.owner == self.1)
    }
}

fn probe() -> anyhow::Result<Option<Permit>> {
    // A fresh requestor prevents a late reply from authorizing the next copy.
    let ctx = Selection::new(None)?;
    let c = &ctx.connection;
    let a = &ctx.atoms;
    let owner = c.get_selection_owner(a.clipboard)?.reply()?.owner;
    if owner == 0 {
        return Ok(None);
    }
    c.convert_selection(
        ctx.window,
        a.clipboard,
        a.targets,
        a.property,
        x11rb::CURRENT_TIME,
    )?
    .check()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(250) {
        match c.poll_for_event()? {
            Some(Event::SelectionNotify(e))
                if e.requestor == ctx.window
                    && e.selection == a.clipboard
                    && e.target == a.targets =>
            {
                if e.property != a.property {
                    break;
                }
                let reply = c
                    .get_property(true, ctx.window, a.property, AtomEnum::ATOM, 0, 128)?
                    .reply()?;
                if reply.type_ != u32::from(AtomEnum::ATOM)
                    || reply.bytes_after != 0
                    || !(1..128).contains(&reply.value_len)
                {
                    break;
                }
                let Some(atoms) = reply.value32() else { break };
                let targets: Vec<_> = atoms.collect();
                for name in PRIVATE_TARGETS {
                    if targets.contains(&ctx.get_atom(name)?) {
                        return Ok(None);
                    }
                }
                return Ok(Some(Permit(ctx, owner)));
            }
            None => std::thread::sleep(Duration::from_millis(2)),
            _ => {}
        }
    }
    Ok(None)
}

pub struct Watch {
    tx: async_channel::Sender<()>,
    _task: Task<()>,
}

impl Watch {
    pub fn start(cx: &mut Context<Model>) -> Self {
        let (tx, rx) = async_channel::bounded(1);
        let task = cx.spawn(async move |weak, cx| {
            let mut first = true;
            while rx.recv().await.is_ok() {
                let permit = cx.background_spawn(async { probe().ok().flatten() }).await;
                if weak
                    .update(cx, |model, cx| {
                        if model.recording
                            && model.x11.is_some()
                            && let Some(p) = permit
                            && p.current()
                        {
                            let value = super::read(cx);
                            if p.current() {
                                if first {
                                    model.last = value;
                                } else {
                                    model.capture(value, cx);
                                }
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
                first = false;
            }
        });
        let watch = Self { tx, _task: task };
        watch.check();
        watch
    }
    pub fn check(&self) {
        let _ = self.tx.try_send(());
    }
}
