use super::*;
use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, TimeDelta};

fn local(seconds: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(seconds, 0).map(|t| t.with_timezone(&Local))
}

fn label(at: DateTime<Local>, now: DateTime<Local>) -> String {
    let today = now.date_naive();
    let day = at.date_naive();
    let format = if day == today {
        if (0..60).contains(&(now.timestamp() - at.timestamp())) {
            return "刚刚".into();
        }
        "今天 %H:%M"
    } else if Some(day) == today.pred_opt() {
        "昨天 %H:%M"
    } else if day.year() == today.year() {
        "%-m月%-d日 %H:%M"
    } else {
        "%Y年%-m月%-d日"
    };
    at.format(format).to_string()
}

// Search the same newest-first result snapshot as the slider. No database
// reads during a drag, and no assumption that a local day lasts 24 hours.
fn first(times: &[i64], day: NaiveDate) -> Option<usize> {
    let index = times.partition_point(|&t| local(t).is_some_and(|v| v.date_naive() > day));
    (local(*times.get(index)?)?.date_naive() == day).then_some(index)
}

impl Panel {
    fn selected_time(&self) -> Option<DateTime<Local>> {
        if self.location_missing {
            return None;
        }
        local(*self.times.get(self.selected)?)
    }

    pub(super) fn timeline_label(&mut self, cx: &mut Context<Self>) -> String {
        let Some(at) = self.selected_time() else {
            self.recent_until = None;
            return "日期".into();
        };
        let now = Local::now();
        let text = label(at, now);
        if text == "刚刚" {
            let until = at.timestamp() + 60;
            if self.recent_until.as_ref().map(|v| v.0) != Some(until) {
                let delay = Duration::from_secs((until - now.timestamp()).max(1) as u64);
                self.recent_until = Some((
                    until,
                    cx.spawn(async move |weak, cx| {
                        Timer::after(delay).await;
                        let _ = weak.update(cx, |p, cx| {
                            p.recent_until = None;
                            cx.notify();
                        });
                    }),
                ));
            }
        } else {
            self.recent_until = None;
        }
        text
    }

    pub(super) fn date_button(
        &self,
        date: String,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = self.selected_time().map(|at| {
            format!(
                "{} · 第 {} 条，共 {} 条",
                at.format("%Y-%m-%d %H:%M:%S"),
                self.selected + 1,
                self.ids.len()
            )
        });
        div()
            .id(("timeline-date", self.selected))
            .w(px(width))
            .flex_none()
            .rounded_md()
            .child(date)
            .when_some(
                tip.filter(|_| self.list_menu.is_none() && !self.seek.dragging()),
                |s, text| {
                    s.tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(text.clone()).build(w, cx)
                    })
                },
            )
            .when(!self.ids.is_empty(), |s| {
                s.cursor_pointer()
                    .hover(|s| s.bg(rgba(0x77889925)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, e: &MouseDownEvent, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            if e.modifiers.shift {
                                p.begin_number(w, cx);
                                return;
                            }
                            let Some(at) = p.selected_time().or_else(|| local(*p.times.first()?))
                            else {
                                return;
                            };
                            p.focus.focus(w);
                            p.cancel_submit();
                            p.last_frame = None;
                            p.target = p.offset;
                            p.following_wheel = false;
                            p.seek.clear();
                            p.list_menu =
                                Some(ListMenu::Calendar(at.date_naive(), e.position.x.into()));
                            cx.notify();
                        }),
                    )
            })
    }

    fn choose_day(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        if let Some(index) = first(&self.times, day) {
            self.cancel_submit();
            self.seek.clear();
            self.center_on(index);
            self.list_menu = None;
            cx.notify();
        }
    }

    pub(super) fn calendar_key(
        &mut self,
        day: NaiveDate,
        key: &str,
        held: bool,
        cx: &mut Context<Self>,
    ) {
        let next = match key {
            "escape" => {
                self.list_menu = None;
                None
            }
            "enter" | "space" if !held => {
                self.choose_day(day, cx);
                return;
            }
            "left" => day.pred_opt(),
            "right" => day.succ_opt(),
            "up" => day.checked_sub_signed(TimeDelta::days(7)),
            "down" => day.checked_add_signed(TimeDelta::days(7)),
            "pageup" => day.checked_sub_months(Months::new(1)),
            "pagedown" => day.checked_add_months(Months::new(1)),
            "home" => Some(Local::now().date_naive()),
            _ => return,
        };
        if let Some(next) = next
            && let Some(ListMenu::Calendar(day, _)) = &mut self.list_menu
        {
            *day = next;
        }
        cx.notify();
    }

    pub(super) fn calendar(
        &self,
        day: NaiveDate,
        bar: Div,
        accent: u32,
        muted: u32,
        cx: &Context<Self>,
    ) -> Div {
        let start = day.with_day(1).unwrap();
        let offset = start.weekday().num_days_from_monday() as i64;
        let cell = || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(34.))
                .h(px(19.))
                .rounded_sm()
        };
        let nav = |text: &str, key: &'static str| {
            cell()
                .h(px(24.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0x8090aa38)))
                .child(text.to_owned())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        p.calendar_key(day, key, false, cx);
                    }),
                )
        };
        let row = || div().flex().items_center();
        bar.flex_col()
            .gap_0()
            .text_size(px(12.))
            .line_height(px(17.))
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .child(
                row()
                    .child(nav("‹", "pageup"))
                    .child(
                        div()
                            .w(px(102.))
                            .text_center()
                            .child(day.format("%Y年%-m月").to_string()),
                    )
                    .child(nav("›", "pagedown"))
                    .child(nav("今天", "home").text_color(rgb(accent)))
                    .child(nav("×", "escape")),
            )
            .child(
                row()
                    .text_color(rgb(muted))
                    .children(["一", "二", "三", "四", "五", "六", "日"].map(|d| cell().child(d))),
            )
            .children((0..6).map(|week| {
                row().children((0..7).map(|dow| {
                    let n = week * 7 + dow - offset;
                    if n < 0 {
                        return cell();
                    }
                    let Some(date) = start
                        .checked_add_days(Days::new(n as u64))
                        .filter(|d| d.month() == day.month())
                    else {
                        return cell();
                    };
                    let enabled = first(&self.times, date).is_some();
                    cell()
                        .child(date.day().to_string())
                        .when(!enabled, |s| s.text_color(rgba((muted << 8) | 0x80)))
                        .when(date == day, |s| {
                            s.border_1()
                                .border_color(rgb(accent))
                                .bg(rgba((accent << 8) | 0x2a))
                        })
                        .when(enabled, |s| {
                            s.cursor_pointer()
                                .font_weight(FontWeight::SEMIBOLD)
                                .hover(|s| s.bg(rgba((accent << 8) | 0x36)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, w, cx| {
                                        w.prevent_default();
                                        cx.stop_propagation();
                                        p.choose_day(date, cx);
                                    }),
                                )
                        })
                }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{DateTime, Local, TimeDelta, first, label};
    use chrono::TimeZone;

    fn stamp(year: i32, month: u32, day: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, 14, 32, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn date_labels_use_local_days_and_age() {
        let now = stamp(2026, 3, 1);
        assert_eq!(label(now - TimeDelta::seconds(59), now), "刚刚");
        assert_eq!(label(now - TimeDelta::minutes(1), now), "今天 14:31");
        assert_eq!(label(stamp(2026, 2, 28), now), "昨天 14:32");
        assert_eq!(label(stamp(2026, 1, 25), now), "1月25日 14:32");
        assert_eq!(label(stamp(2024, 2, 29), now), "2024年2月29日");
        assert_eq!(label(stamp(2025, 12, 31), stamp(2026, 1, 1)), "昨天 14:32");
    }

    #[test]
    fn seek_uses_newest_result_on_day_and_rejects_gaps() {
        let day = stamp(2024, 2, 29);
        let t = day.timestamp();
        let times = [stamp(2024, 3, 2).timestamp(), t, t, t - 1];
        assert_eq!(first(&times, day.date_naive()), Some(1));
        assert_eq!(first(&times, stamp(2024, 3, 1).date_naive()), None);
        assert_eq!(first(&[], day.date_naive()), None);
    }
}
