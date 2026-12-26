// StatusNotifierItem and D-Bus menu. All GPUI mutations run on its foreground executor.
use super::{Model, RecordAction, Session, panel::Panel, recording::LIMITS};
use async_channel::Sender;
use gpui::{Context, Entity, Task, Window};
use ksni::{MenuItem, TrayMethods, menu::StandardItem};

#[derive(Clone, Copy)]
pub enum Event {
    Available(bool),
    Show,
    History,
    Record(RecordAction),
    Recording(Session),
    Quit,
}

struct Tray {
    tx: Sender<Event>,
    recording: Session,
}

impl Tray {
    fn emit(&self, event: Event) {
        let _ = self.tx.try_send(event);
    }
    fn action(label: &str, event: Event) -> MenuItem<Self> {
        StandardItem {
            label: label.into(),
            activate: Box::new(move |tray: &mut Self| tray.emit(event)),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "zhifan".into()
    }
    fn title(&self) -> String {
        format!("知返 · {}", self.recording.label())
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: 112,
            height: 112,
            data: include_bytes!(concat!(env!("OUT_DIR"), "/tray.argb")).to_vec(),
        }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.emit(Event::Show)
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut menu = vec![
            Self::action("打开知返", Event::Show),
            Self::action("全部历史", Event::History),
            Self::action(
                if self.recording.active() {
                    "暂停记录"
                } else {
                    "开启记录"
                },
                Event::Record(self.recording.button()),
            ),
        ];
        if !self.recording.active() {
            menu.extend(LIMITS.map(|(minutes, label)| {
                Self::action(
                    &format!("只记录 {label}"),
                    Event::Record(RecordAction::Minutes(minutes)),
                )
            }));
        } else if let Some(end) = self.recording.end_time() {
            menu.push(
                StandardItem {
                    label: format!("{end} 自动暂停"),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }
        menu.push(MenuItem::Separator);
        menu.push(Self::action("退出知返", Event::Quit));
        menu
    }
    fn watcher_online(&self) {
        self.emit(Event::Available(true));
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.emit(Event::Available(false));
        true
    }
}

struct Service(ksni::Handle<Tray>);
impl Drop for Service {
    fn drop(&mut self) {
        drop(self.0.shutdown());
    }
}

pub fn install(model: &Entity<Model>, w: &Window, cx: &mut Context<Panel>) -> Task<()> {
    let (tx, rx) = async_channel::unbounded();
    let mut recording = model.read(cx).recording;
    let events = tx.clone();
    cx.observe(model, move |_, model, cx| {
        let current = model.read(cx).recording;
        if current != recording {
            recording = current;
            let _ = events.try_send(Event::Recording(current));
        }
    })
    .detach();
    cx.spawn_in(w, async move |weak, cx| {
        let Ok(handle) = (Tray { tx, recording }).spawn().await else {
            return;
        };
        let service = Service(handle);
        if weak
            .update_in(cx, |p, w, cx| p.tray_event(Event::Available(true), w, cx))
            .is_err()
        {
            return;
        }
        while let Ok(event) = rx.recv().await {
            if let Event::Recording(on) = event {
                if service.0.update(|t| t.recording = on).await.is_none() {
                    break;
                }
            } else if weak
                .update_in(cx, |p, w, cx| p.tray_event(event, w, cx))
                .is_err()
            {
                return;
            }
        }
        let _ = weak.update_in(cx, |p, w, cx| p.tray_event(Event::Available(false), w, cx));
    })
}
