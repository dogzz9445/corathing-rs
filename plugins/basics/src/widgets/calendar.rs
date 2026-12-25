//! 달력 위젯: 한 달을 보여 주고 오늘을 표시한다 (C# 판 CalendarWidget).
//! 일정 데이터소스(iCal)를 고르면 일정 있는 날에 점을 찍고, 누른 날의 일정을 아래에 보여 준다.

use corathing_sdk::corathing_core::calendar;
use corathing_sdk::live::{Binding, Item};
use corathing_sdk::{Field, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, MouseButton, MouseDownEvent, Subscription, Window, div, px};
use serde_json::Value as Json;

use super::common::{Configured, configured, watch};
use crate::sources::ical::{ALL, KIND};

pub struct CalendarFactory;

impl WidgetFactory for CalendarFactory {
    fn key(&self) -> &'static str {
        "basics.calendar"
    }
    fn display_name(&self) -> &'static str {
        "달력"
    }
    fn default_size(&self) -> (u32, u32) {
        (260, 250)
    }
    fn default_state(&self) -> Json {
        serde_json::json!({ "week_start": "sun" })
    }
    fn options(&self) -> Vec<Field> {
        vec![
            Field::choice("week_start", "한 주의 시작", &[("sun", "일요일"), ("mon", "월요일")]),
            Field::source("일정 데이터소스 (고르면 일정 있는 날에 점)", &[KIND]),
        ]
    }
    fn example(&self) -> Json {
        serde_json::json!({ "week_start": "mon", "source": "@plan" })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let (year, month, day) = corathing_sdk::clock::today();
        let (view, instance) = configured(state, window, cx, |_, _| CalendarWidget {
            year,
            month,
            selected: (year, month, day),
            state: Json::Null,
            binding: None,
            watching: None,
        });
        instance.with_save(move |cx| view.read(cx).state.clone())
    }
}

struct CalendarWidget {
    year: i32,
    month: u32,
    selected: (i32, u32, u32),
    state: Json,
    binding: Option<Binding>,
    watching: Option<Subscription>,
}

impl Configured for CalendarWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        self.binding = Binding::from_state(state, cx);
        self.watching = watch(&self.binding, cx);
        self.state = state.clone();
    }
}

/// 일정 항목의 날짜 범위 (YYYY-MM-DD 글자, 사전 순 비교가 곧 날짜 순).
fn span(item: &Item) -> Option<(String, String)> {
    let start = item.fields.get("date")?.clone();
    let end = item.fields.get("end_date").cloned().unwrap_or_else(|| start.clone());
    Some((start, end))
}

fn key(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

impl CalendarWidget {
    fn monday(&self) -> bool {
        self.state.get("week_start").and_then(Json::as_str) == Some("mon")
    }

    fn shift(&mut self, delta: i32, cx: &mut Context<Self>) {
        (self.year, self.month) = if delta == 0 {
            let (y, m, d) = corathing_sdk::clock::today();
            self.selected = (y, m, d);
            (y, m)
        } else {
            calendar::add_months(self.year, self.month, delta)
        };
        cx.notify();
    }

    fn items(&self, cx: &App) -> Vec<Item> {
        self.binding
            .as_ref()
            .and_then(|b| b.hub.clone())
            .map(|h| h.read(cx).state.items(ALL).to_vec())
            .unwrap_or_default()
    }
}

impl Render for CalendarWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (ty, tm, td) = corathing_sdk::clock::today();
        let monday = self.monday();
        let names = if monday { ["월", "화", "수", "목", "금", "토", "일"] } else { ["일", "월", "화", "수", "목", "금", "토"] };
        // 칸 번호 → 요일 (0 = 일요일)
        let weekday_of = |col: usize| if monday { (col + 1) % 7 } else { col };
        let color_of = |col: usize| match weekday_of(col) {
            0 => theme.danger,
            6 => theme.info,
            _ => theme.foreground,
        };
        let items = self.items(cx);
        let spans: Vec<(String, String)> = items.iter().filter_map(span).collect();
        let busy = |d: u32| {
            let k = key(self.year, self.month, d);
            spans.iter().any(|(s, e)| *s <= k && k <= *e)
        };
        let cells: Vec<Option<u32>> = calendar::month_grid(self.year, self.month, u32::from(monday)).into_iter().flatten().collect();
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(format!("{}년 {}월", self.year, self.month)))
            .children([("‹", -1), ("오늘", 0), ("›", 1)].map(|(label, delta)| {
                div()
                    .px_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .hover(|d| d.bg(theme.secondary_hover))
                    .child(label)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.shift(delta, cx)))
            }));
        let row = |items: Vec<gpui_kit::AnyElement>| div().flex().children(items);
        let head = row(names
            .iter()
            .enumerate()
            .map(|(col, n)| div().flex_1().text_center().text_xs().text_color(color_of(col)).opacity(0.8).child(*n).into_any_element())
            .collect());
        let (year, month) = (self.year, self.month);
        let weeks: Vec<gpui_kit::AnyElement> = cells
            .chunks(7)
            .map(|week| {
                row(week
                    .iter()
                    .enumerate()
                    .map(|(col, day)| {
                        let today = *day == Some(td) && year == ty && month == tm;
                        let picked = day.is_some_and(|d| self.selected == (year, month, d));
                        let dot = day.is_some_and(busy);
                        let mut cell = div()
                            .size(px(24.0))
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_xs()
                            .when(today, |d| d.bg(theme.primary).text_color(theme.primary_foreground))
                            .when(!today, |d| d.text_color(color_of(col)))
                            .when(picked && !today, |d| d.border_1().border_color(theme.muted_foreground))
                            .child(day.map(|d| d.to_string()).unwrap_or_default())
                            .when(dot, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .bottom(px(1.0))
                                        .size(px(4.0))
                                        .rounded_full()
                                        .bg(if today { theme.primary_foreground } else { theme.warning }),
                                )
                            });
                        if let Some(d) = *day {
                            cell = cell.cursor_pointer().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                    this.selected = (year, month, d);
                                    cx.notify();
                                }),
                            );
                        }
                        div().flex_1().flex().justify_center().child(cell).into_any_element()
                    })
                    .collect())
                .into_any_element()
            })
            .collect();
        // 고른 날의 일정
        let agenda = self.binding.as_ref().map(|b| {
            let (y, m, d) = self.selected;
            let k = key(y, m, d);
            let day_items: Vec<&Item> = items.iter().filter(|i| span(i).is_some_and(|(s, e)| s <= k && k <= e)).collect();
            let muted = theme.muted_foreground;
            let mut list = div().id("calendar-agenda").flex_1().min_h_0().overflow_y_scroll().pt_1().border_t_1().border_color(theme.border);
            if b.hub.is_none() {
                list = list.child(div().text_xs().text_color(muted).child(format!("데이터소스 '{}' 가 없어요", b.source)));
            } else if day_items.is_empty() {
                list = list.child(div().text_xs().text_color(muted).child(format!("{m}월 {d}일 일정 없음")));
            }
            for i in day_items {
                let time = i.fields.get("time").cloned().filter(|t| !t.is_empty()).unwrap_or_else(|| "종일".into());
                list = list.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_xs()
                        .child(div().w(px(36.0)).flex_none().text_color(theme.muted_foreground).child(time))
                        .child(div().flex_1().truncate().child(i.title.clone())),
                );
            }
            list
        });
        div().size_full().flex().flex_col().gap_1().child(header).child(head).children(weeks).children(agenda)
    }
}
