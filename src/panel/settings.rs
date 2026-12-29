use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) const BUILD_COPIED: &str = "版本已复制";
pub(super) const MCP_COPIED: &str = "配置已复制";

actions!(zhifan_settings, [NextControl, PreviousControl]);

pub(crate) fn bind_settings_keys(cx: &mut App) {
    // The component root consumes Tab before on_key_down is called.
    cx.bind_keys([
        KeyBinding::new("tab", NextControl, Some("ZhifanSettings")),
        KeyBinding::new("shift-tab", PreviousControl, Some("ZhifanSettings")),
    ]);
}

pub(super) fn keyboard(root: Div, cx: &Context<Panel>) -> Div {
    root.key_context("ZhifanSettings")
        .on_action(cx.listener(|p, _: &NextControl, _, cx| {
            p.navigation.advance(false);
            cx.notify();
        }))
        .on_action(cx.listener(|p, _: &PreviousControl, _, cx| {
            p.navigation.advance(true);
            cx.notify();
        }))
}

struct Control {
    command: Command,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    fixed: bool,
}

#[derive(Default)]
pub(super) struct Navigation {
    // Rebuild in display order so hidden platform options are never actionable.
    controls: RefCell<Vec<Control>>,
    cursor: Option<Command>,
    scroll: ScrollHandle,
}

impl Navigation {
    pub(super) fn reset(&mut self, action: Command) {
        self.cursor = None;
        self.controls.get_mut().clear();
        if matches!(
            action,
            Section(_) | Cleanup(_) | ConfirmCleanup | CancelCleanup | Back
        ) {
            self.scroll.set_offset(Point::default());
        }
    }

    fn button(&self, button: Div, command: Command, accent: u32) -> Div {
        let bounds = Rc::new(Cell::new(None));
        self.controls.borrow_mut().push(Control {
            command,
            bounds: bounds.clone(),
            fixed: matches!(command, Back | Quit | Section(_)),
        });
        button
            .on_children_prepainted(move |children, _, _| {
                bounds.set(children.into_iter().reduce(|a, b| a.union(&b)));
            })
            .when(self.cursor == Some(command), |s| {
                s.relative().child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_md()
                        .border_2()
                        .border_color(rgb(accent)),
                )
            })
    }

    fn advance(&mut self, reverse: bool) {
        let buttons = self.controls.get_mut();
        if buttons.is_empty() {
            return;
        }
        let current = buttons.iter().position(|b| Some(b.command) == self.cursor);
        let next = if reverse {
            current
                .unwrap_or(0)
                .checked_sub(1)
                .unwrap_or(buttons.len() - 1)
        } else {
            current.map_or(0, |n| (n + 1) % buttons.len())
        };
        let control = &buttons[next];
        self.cursor = Some(control.command);
        if !control.fixed
            && let Some(bounds) = control.bounds.get()
        {
            let view = self.scroll.bounds();
            let mut offset = self.scroll.offset();
            let above = view.top() + px(8.) - bounds.top();
            let below = view.bottom() - px(8.) - bounds.bottom();
            offset.y += above.max(px(0.)) + below.min(px(0.));
            self.scroll.set_offset(offset);
        }
    }

    fn active(&self) -> Option<Command> {
        let controls = self.controls.borrow();
        let control = controls.iter().find(|c| Some(c.command) == self.cursor)?;
        let bounds = control.bounds.get()?;
        let view = self.scroll.bounds();
        // Scrolling away from a focused action must not allow blind activation.
        (control.fixed || (bounds.top() >= view.top() && bounds.bottom() <= view.bottom()))
            .then_some(control.command)
    }
}

impl Panel {
    pub(super) fn settings_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = e.keystroke.modifiers;
        if mods.alt || mods.platform {
            return;
        }
        match e.keystroke.key.as_str() {
            "tab" if mods.control => {
                let tabs = [Tab::Appearance, Tab::Recording, Tab::Storage, Tab::Sharing];
                let next =
                    tabs[(self.section as usize + if mods.shift { 3 } else { 1 }) % tabs.len()];
                if self
                    .navigation
                    .controls
                    .borrow()
                    .iter()
                    .any(|b| b.command == Section(next))
                {
                    self.trigger(Section(next), w, cx);
                }
            }
            "enter" | "space" if mods == Modifiers::default() && !e.is_held => {
                if let Some(action) = self.navigation.active() {
                    self.trigger(action, w, cx);
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tab {
    Appearance,
    Recording,
    Storage,
    Sharing,
}

pub(super) struct Palette {
    pub accent: u32,
    pub muted: u32,
    pub card: u32,
    pub edge: u32,
    pub surface: (u32, u32),
}

fn gradient(a: u32, b: u32) -> Background {
    linear_gradient(
        145.,
        linear_color_stop(rgba(a), 0.),
        linear_color_stop(rgba(b), 1.),
    )
}

// The same normalized 16:9 display for all themes lets users compare placement.
fn miniature(theme: usize, dock: &dock::Dock) -> Div {
    let (a, b, base, ink) = [
        (0xb2d8ffff, 0x88a5e8ff, 0xf8fcffff, 0x116cdd),
        (0x302571ff, 0x9a54d1ff, 0x47387aff, 0xe3aeff),
        (0x304255ff, 0x11171fff, 0x10151aff, 0x4bf7be),
    ][theme];
    let [x, y, width, height] = dock.rect(1920., 1080.);
    let screen = div()
        .relative()
        .w(px(128.))
        .h(px(72.))
        .rounded_md()
        .overflow_hidden()
        .bg(gradient(a, b))
        .child(
            div()
                .absolute()
                .left(px(19.))
                .top(px(10.))
                .w(px(90.))
                .h(px(52.))
                .rounded_sm()
                .bg(rgba(base))
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .children([32., 68., 52., 62.].into_iter().map(|v| {
                    div()
                        .h(px(3.))
                        .w(px(v))
                        .rounded_sm()
                        .bg(rgba((ink << 8) | 0x55))
                })),
        );
    screen.child(
        div()
            .absolute()
            .left(px(x / 15.))
            .top(px(y / 15.))
            .w(px(width / 15.))
            .h(px(height / 15.))
            .rounded_sm()
            .bg(rgb(ink))
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .when(dock.side(), |s| s.flex_col())
            .children((0..5).map(|_| div().flex_1().rounded_sm().bg(rgba(base)))),
    )
}

impl Panel {
    #[cfg(target_os = "linux")]
    fn x11_shortcut(&self, cx: &App) -> Option<(&'static str, bool)> {
        if crate::wayland::display().is_some() {
            return None;
        }
        if self.history {
            let panel = self.model.read(cx).windows[0].as_ref()?.1.upgrade()?;
            panel
                .read(cx)
                .desktop
                .as_ref()
                .map(|d| (d.binding, d.shortcut_ready()))
        } else {
            self.desktop
                .as_ref()
                .map(|d| (d.binding, d.shortcut_ready()))
        }
    }

    fn paste_option(&self, cx: &App) -> Option<(&'static str, &'static str)> {
        #[cfg(target_os = "linux")]
        {
            if let Some((binding, true)) = self.x11_shortcut(cx) {
                return Some(("paste", binding));
            }
            if sway::available() {
                return Some(("sway_paste", "Sway · zhifan --summon"));
            }
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(binding) = self
            .model
            .read(cx)
            .shortcut
            .as_ref()
            .and_then(|r| r.active())
        {
            return Some(("native_paste", binding.label()));
        }
        None
    }

    pub(super) fn settings_view(
        &self,
        btn: impl Fn(&str, Command) -> Div,
        palette: Palette,
        msg: &str,
        w: &Window,
        cx: &App,
    ) -> Div {
        use Tab::*;
        let Palette {
            accent,
            muted,
            card,
            edge,
            surface,
        } = palette;
        let nav = &self.navigation;
        nav.controls.borrow_mut().clear();
        let btn = |label: &str, action| nav.button(btn(label, action), action, accent);
        let m = self.model.read(cx);
        let db = &m.db;
        let size = w.viewport_size();
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let wide = width >= 1000. && height >= 510.;
        let narrow = width < 580.;
        let danger = danger_color(m.theme());
        let row = || div().flex().items_center().flex_wrap().gap_1();
        let help = |text: &str| {
            div()
                .text_color(rgb(muted))
                .text_size(px(13.))
                .child(text.to_owned())
        };
        let selected = |text: &str, cmd, active| {
            btn(text, cmd).when(active, |s| {
                s.bg(rgba((accent << 8) | 0x21))
                    .text_color(rgb(accent))
                    .font_weight(FontWeight::SEMIBOLD)
            })
        };
        let link = |text: &str, cmd| {
            btn(text, cmd)
                .bg(rgb(card))
                .text_color(rgb(accent))
                .border_1()
                .border_color(rgba(edge))
        };
        let group = |title: &str| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_none()
                .gap_1()
                .when(wide, |s| {
                    s.rounded_xl()
                        .border_1()
                        .border_color(rgba(edge))
                        .bg(gradient(surface.0, surface.1))
                        .p_5()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title.to_string()),
                        )
                })
        };
        let label = |title: &str| {
            div()
                .w(px(if narrow { 68. } else { 88. }))
                .text_color(rgb(muted))
                .child(title.to_owned())
        };
        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .max_w(px(1032.))
            .mx_auto()
            .gap_2()
            .when(wide, |s| s.py_4().px_3().gap_4());
        if let Some(plan) = &self.pending {
            let (question, explain, button) = match plan.action() {
                "clear" => (
                    format!("永久删除 {} 条未收藏记录？", plan.count()),
                    "图片、共享文本和关联草稿也会删除。收藏记录保留，此操作无法撤销。",
                    "确认清空",
                ),
                "revoke" => (
                    format!("撤销全部 {} 条 MCP 共享？", plan.count()),
                    "本地记录会保留，客户端已读取的副本无法收回。",
                    "确认撤销",
                ),
                days => (
                    format!("仅保留最近 {days} 天的未收藏记录？"),
                    "立即删除过期记录及关联草稿，以后按此期限自动清理。收藏记录不受影响。",
                    "确认并应用",
                ),
            };
            return root.child(
                div()
                    .id("cleanup")
                    .overflow_y_scroll()
                    .track_scroll(&nav.scroll)
                    .max_h_full()
                    .w(px(500.))
                    .max_w_full()
                    .m_auto()
                    .p_4()
                    .rounded_xl()
                    .bg(gradient(surface.0, surface.1))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(question))
                    .when(!matches!(plan.action(), "clear" | "revoke"), |s| {
                        s.child(format!("本次将删除 {} 条记录", plan.count()))
                    })
                    .child(help(explain).my_2())
                    .child(
                        row()
                            .child(btn("取消", CancelCleanup))
                            .child(btn(button, ConfirmCleanup).text_color(rgb(danger))),
                    ),
            );
        }
        let tabs = [
            ("外观", Appearance),
            ("记录", Recording),
            ("数据", Storage),
            ("共享", Sharing),
        ];
        root = root.child(
            row()
                .flex_none()
                .child(btn("‹ 返回", Back))
                .when(wide, |s| {
                    s.child(img(m.icon.clone()).size(px(27.))).child(
                        div()
                            .ml_1()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(21.))
                            .child("知返设置"),
                    )
                })
                .when(!wide, |s| {
                    s.children(
                        tabs.into_iter()
                            .map(|(name, t)| selected(name, Section(t), self.section == t)),
                    )
                })
                .child(div().flex_1())
                .when(!narrow, |s| s.child(help(&m.recording.label())))
                .child(btn(if narrow { "退出" } else { "退出知返" }, Quit).text_color(rgb(muted))),
        );
        if !msg.is_empty() && !matches!(msg, MCP_COPIED | BUILD_COPIED) {
            root = root.child(help(msg).text_color(rgb(accent)))
        }
        let mut page = div()
            .id(("settings", self.section as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&nav.scroll);
        let options = |title: &str, key: &'static str, items: &[(&'static str, &'static str)]| {
            let current = db.setting(key).unwrap_or_else(|| items[0].0.into());
            row()
                .child(label(title))
                .children(items.iter().map(|&(value, name)| {
                    let command = if key == "retention" && value != "forever" {
                        Cleanup(value)
                    } else {
                        Set(key, value)
                    };
                    selected(name, command, current == value)
                }))
        };
        let appearance = || {
            let mut area = group("外观与停靠");
            let horizontal = !wide && width >= 850.;
            let mut previews = None;
            if horizontal || height >= 460. {
                let dock = dock::Dock::load(db);
                let theme = m.theme();
                previews = Some(
                    row().justify_between().children(
                        ["雾白", "浮岛", "夜航"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, name)| {
                                btn("", Set("theme", name))
                                    .p_1()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_1()
                                    .border_1()
                                    .border_color(if i == theme { rgb(accent) } else { rgba(edge) })
                                    .when(i == theme, |s| {
                                        s.bg(rgba((accent << 8) | 0x18)).text_color(rgb(accent))
                                    })
                                    .child(miniature(i, &dock))
                                    .child(name)
                            }),
                    ),
                );
                if !horizontal {
                    area = area.child(previews.take().unwrap());
                }
            } else {
                area = area.child(options(
                    "主题",
                    "theme",
                    &[("雾白", "雾白"), ("浮岛", "浮岛"), ("夜航", "夜航")],
                ));
            }
            let controls = area
                .child(options(
                    "停靠位置",
                    "edge",
                    &[
                        ("底部", "底部"),
                        ("顶部", "顶部"),
                        ("左侧", "左侧"),
                        ("右侧", "右侧"),
                    ],
                ))
                .child(options(
                    "面板厚度",
                    "ratio",
                    &[("0.29", "29%"), ("0.22", "22%"), ("0.35", "35%")],
                ))
                .child(options(
                    "沿边长度",
                    "length",
                    &[("1.0", "100%"), ("0.8", "80%"), ("0.6", "60%")],
                ))
                .child(
                    row().child(label("滚轮步幅")).children(
                        [("fine", "精细"), ("normal", "标准"), ("fast", "快速")]
                            .into_iter()
                            .map(|(key, name)| {
                                selected(
                                    name,
                                    Set("wheel_step", key),
                                    self.wheel_line == wheel_line(Some(key)),
                                )
                            }),
                    ),
                );
            if let Some(previews) = previews {
                row()
                    .justify_center()
                    .gap_8()
                    .child(previews)
                    .child(controls)
            } else {
                controls
            }
        };
        let recording = || {
            // Keep shortcut and paste controls stationary when changing policy.
            let policy = match db.setting("repeat").as_deref() {
                Some("recent") => Some(
                    "重复内容 · 检查最近 100 条，更新时间并重新计算保留天数。已共享文本会显示新时间，共享截止时间不变。",
                ),
                Some("keep") => Some(
                    "重复内容 · 最近 100 条内有相同内容时，保留原位置、时间和保留期限。手动保存仍会新增记录。",
                ),
                _ => None,
            };
            let with_policy = |area: Div| area.when_some(policy, |s, text| s.child(help(text)));
            let controls = row()
                .child(label("自动记录"))
                .child(link(
                    if m.recording.active() {
                        "暂停记录"
                    } else {
                        "开启记录"
                    },
                    Record(m.recording.button()),
                ))
                .when(!m.recording.active(), |s| {
                    s.child(help("只记录")).children(
                        recording::LIMITS
                            .map(|(n, label)| link(label, Record(RecordAction::Minutes(n)))),
                    )
                });
            let notice = match m.recording.end_time() {
                Some(end) => {
                    format!("{end} 自动暂停。文本和 PNG 明文保存在本机，复制密码前请暂停。")
                }
                None => "仅本次运行有效。文本和 PNG 明文保存在本机，复制密码前请暂停。".into(),
            };
            let mut area = group("记录与粘贴")
                .child(controls)
                .child(help(&notice))
                .child(options(
                    "重复内容",
                    "repeat",
                    &[
                        ("new", "新增记录"),
                        ("recent", "移到最前"),
                        ("keep", "保持原位"),
                    ],
                ));
            #[cfg(target_os = "linux")]
            if let Some((binding, ready)) = self.x11_shortcut(cx) {
                area = area.child(
                    row().child(label("唤醒键")).children(
                        crate::desktop::SHORTCUTS
                            .map(|key| selected(key, Set("x11_shortcut", key), key == binding)),
                    ),
                );
                if !ready {
                    return with_policy(area.child(help(&format!(
                        "{binding} 注册失败。请改选其他组合，或解除占用后点原组合重试。"
                    ))));
                }
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if let Some(registration) = &m.shortcut {
                use zhifan_native::Binding;
                let active = registration.active();
                area = area.child(
                    row()
                        .child(label("唤醒键"))
                        .children(Binding::ALL.map(|key| {
                            selected(
                                key.label(),
                                Set("native_shortcut", key.value()),
                                active == Some(key),
                            )
                        })),
                );
                if active.is_none() {
                    let key = Binding::load(db.setting("native_shortcut").as_deref());
                    return with_policy(area.child(help(&format!(
                        "{} 注册失败。请改选其他组合，或解除占用后点原组合重试。",
                        key.label()
                    ))));
                }
            }
            if let Some((key, shortcut)) = self.paste_option(cx) {
                area = area
                    .child(options(
                        "唤醒后",
                        key,
                        &[("off", "只复制"), ("on", "直接粘贴")],
                    ))
                    .child(help(&format!(
                        "{shortcut} 唤醒快捷面板后生效。无法确认目标窗口时请手动粘贴。"
                    )));
            } else {
                area = area.child(help("当前没有可用的全局快捷键，选择内容后请手动粘贴。"))
            }
            with_policy(area)
        };
        let storage = || {
            group("数据与备份")
                .child(options(
                    "未收藏",
                    "retention",
                    &[
                        ("forever", "永久"),
                        ("7", "7 天"),
                        ("30", "30 天"),
                        ("90", "90 天"),
                    ],
                ))
                .child(
                    row()
                        .child(label("本地备份"))
                        .child(link("导入 JSON", Archive(ArchiveAction::Import)))
                        .child(link("导出 JSON", Archive(ArchiveAction::Export)))
                        .child(link("校验备份", Archive(ArchiveAction::Verify)))
                        .child(link("跳过坏图导出", Archive(ArchiveAction::Recoverable))),
                )
                .child(help(
                    "备份为明文，包含正文、图片、标签和收藏，不包含设置、草稿和共享授权。",
                ))
                .child(row().child(btn("清空未收藏", Cleanup("clear")).text_color(rgb(danger))))
        };
        let about = || {
            use self_test::State;
            let status = match &m.check {
                State::Idle => help("仅使用临时数据，不读取个人历史或剪贴板。"),
                State::Running => help("正在检查搜索、图片和备份恢复…"),
                State::Passed => {
                    help("自检通过 · 搜索、图片、备份恢复和共享隔离正常").text_color(rgb(accent))
                }
                State::Failed(reason) => help(reason).text_color(rgb(danger)),
            };
            group("关于知返")
                .when(wide, |s| s.p_3().gap_1())
                .child(help(&build_info()))
                .child(status)
                .child(
                    row()
                        .child(
                            link(
                                if msg == BUILD_COPIED {
                                    "版本已复制"
                                } else {
                                    "复制版本"
                                },
                                CopyBuild,
                            )
                            .w(px(92.)),
                        )
                        .child(link(
                            if matches!(m.check, State::Running) {
                                "自检中…"
                            } else {
                                "离线自检"
                            },
                            SelfTest,
                        )),
                )
        };
        let sharing = || {
            let on = db.setting("mcp").as_deref() == Some("on");
            group("MCP 共享")
                .child(row().child(label("本机服务")).child(selected("关闭",Mcp(false),!on)).child(selected("启用",Mcp(true),on)))
                .child(help("仅提供手动授权的文本。所有连接本机数据库的 MCP 客户端都能读取。关闭服务会隐藏记录，重新启用时有效授权仍可用。"))
                .child(row().child(if msg == MCP_COPIED { label("已复制").text_color(rgb(accent)) } else { label("连接配置") })
                    .child(link("复制 JSON", CopyMcp(crate::mcp::ConfigFormat::Json)))
                    .child(link("复制 TOML", CopyMcp(crate::mcp::ConfigFormat::Toml))))
                .child(help("JSON 用于 mcpServers，TOML 用于 Codex。配置含 --mcp 参数，复制不会启用共享。"))
                .child(row().child(btn("撤销全部共享",Cleanup("revoke")).text_color(rgb(danger))))
        };
        if wide {
            let column = || div().flex().flex_col().gap_4().min_w_0().flex_1();
            page = page.child(
                div()
                    .flex()
                    .gap_4()
                    .items_start()
                    .child(column().child(appearance()).child(storage()).child(about()))
                    .child(column().child(recording()).child(sharing())),
            );
        } else {
            page = page.child(match self.section {
                Appearance => appearance(),
                Recording => recording(),
                Storage => div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(storage())
                    .child(about()),
                Sharing => sharing(),
            });
        }
        root.child(page)
    }
}
