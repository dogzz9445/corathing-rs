//! 타이머 위젯: 분 단위로 맞추고 시작·멈춤·처음으로.

use std::time::Duration;

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Task, Window, div};
use serde::Deserialize;

#[derive(Deserialize)]
struct TimerOption {
    #[serde(default = "default_minutes")]
    minutes: u32,
}

fn default_minutes() -> u32 {
    25
}

pub struct TimerFactory;

impl WidgetFactory for TimerFactory {
    fn key(&self) -> &'static str {
        "basics.timer"
    }

    fn display_name(&self) -> &'static str {
        "타이머"
    }

    fn default_size(&self) -> (u32, u32) {
        (220, 124)
    }

    fn default_state(&self) -> serde_json::Value {
        serde_json::json!({ "minutes": 25 })
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "minutes": 50 })
    }

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: TimerOption =
            serde_json::from_value(state.clone()).unwrap_or(TimerOption { minutes: default_minutes() });
        let total = option.minutes.max(1) * 60;
        let view = cx.new(|_| TimerWidget { total, left: total, ticking: None });
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "minutes": read.read(cx).total / 60 }))
    }
}

struct TimerWidget {
    total: u32,
    left: u32,
    ticking: Option<Task<()>>,
}

impl TimerWidget {
    fn toggle(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.ticking.take().is_some() {
            cx.notify();
            return;
        }
        if self.left == 0 {
            self.left = self.total;
        }
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let done = this
                    .update(cx, |this, cx| {
                        this.left = this.left.saturating_sub(1);
                        cx.notify();
                        this.left == 0
                    })
                    .unwrap_or(true);
                if done {
                    let _ = this.update(cx, |this, cx| {
                        this.ticking = None;
                        cx.notify();
                    });
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn reset(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.ticking = None;
        self.left = self.total;
        cx.notify();
    }
}

impl Render for TimerWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.ticking.is_some();
        let finished = self.left == 0;
        let color = if finished { cx.theme().danger } else if running { cx.theme().primary } else { cx.theme().foreground };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .text_3xl()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(format!("{:02}:{:02}", self.left / 60, self.left % 60)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Button::new("timer-toggle")
                            .small()
                            .primary()
                            .label(if running { "멈춤" } else { "시작" })
                            .on_click(cx.listener(Self::toggle)),
                    )
                    .child(Button::new("timer-reset").small().ghost().label("처음으로").on_click(cx.listener(Self::reset))),
            )
    }
}
