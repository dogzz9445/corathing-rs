//! 달력 위젯: 한 달을 보여 주고 오늘을 표시한다 (C# 판 CalendarWidget).

use corathing_sdk::corathing_core::calendar;
use corathing_sdk::{OptionField, OptionKind, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, MouseButton, MouseDownEvent, Window, div, px};
use serde_json::Value as Json;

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
    fn options(&self) -> Vec<OptionField> {
        vec![OptionField::new("week_start", "한 주의 시작", OptionKind::Choice(&[("sun", "일요일"), ("mon", "월요일")]))]
    }
    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let monday = state.get("week_start").and_then(Json::as_str) == Some("mon");
        let (year, month, _) = corathing_sdk::clock::today();
        let view = cx.new(|_| CalendarWidget { year, month, monday });
        let read = view.clone();
        WidgetInstance::new(view)
            .with_save(move |cx| serde_json::json!({ "week_start": if read.read(cx).monday { "mon" } else { "sun" } }))
    }
}

struct CalendarWidget {
    year: i32,
    month: u32,
    monday: bool,
}

impl CalendarWidget {
    fn shift(&mut self, delta: i32, cx: &mut Context<Self>) {
        (self.year, self.month) = if delta == 0 {
            let (y, m, _) = corathing_sdk::clock::today();
            (y, m)
        } else {
            calendar::add_months(self.year, self.month, delta)
        };
        cx.notify();
    }
}

impl Render for CalendarWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let (ty, tm, td) = corathing_sdk::clock::today();
        let names = if self.monday { ["월", "화", "수", "목", "금", "토", "일"] } else { ["일", "월", "화", "수", "목", "금", "토"] };
        // 칸 번호 → 요일 (0 = 일요일)
        let weekday_of = |col: usize| if self.monday { (col + 1) % 7 } else { col };
        let color_of = |col: usize| match weekday_of(col) {
            0 => theme.danger,
            6 => theme.info,
            _ => theme.foreground,
        };
        let cells: Vec<Option<u32>> = calendar::month_grid(self.year, self.month, u32::from(self.monday)).into_iter().flatten().collect();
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
        let weeks = cells.chunks(7).map(|week| {
            row(week
                .iter()
                .enumerate()
                .map(|(col, day)| {
                    let today = *day == Some(td) && self.year == ty && self.month == tm;
                    div()
                        .flex_1()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .size(px(24.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .text_xs()
                                .when(today, |d| d.bg(theme.primary).text_color(theme.primary_foreground))
                                .when(!today, |d| d.text_color(color_of(col)))
                                .child(day.map(|d| d.to_string()).unwrap_or_default()),
                        )
                        .into_any_element()
                })
                .collect())
        });
        div().size_full().flex().flex_col().gap_1().child(header).child(head).children(weeks)
    }
}
