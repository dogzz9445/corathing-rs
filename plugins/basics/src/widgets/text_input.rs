//! 글 입력 위젯: Enter 로 값을 바꾸거나 일을 시킨다 (C# 판 TextInput).

use corathing_sdk::live::{self, Binding, Outcome, Status, Value, actions};
use corathing_sdk::{Field, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, MouseDownEvent, Subscription, Window, div};
use serde_json::Value as Json;

use super::common::{Configured, binding_note, configured, flag, note_el, same, text, watch, with_age};

pub struct TextInputFactory;

impl WidgetFactory for TextInputFactory {
    fn key(&self) -> &'static str {
        "basics.text_input"
    }
    fn display_name(&self) -> &'static str {
        "글 입력"
    }
    fn default_size(&self) -> (u32, u32) {
        (300, 150)
    }
    fn default_state(&self) -> Json {
        serde_json::json!({ "clear": true })
    }
    fn options(&self) -> Vec<Field> {
        vec![
            Field::text("label", "이름"),
            Field::source("데이터소스", &[]),
            Field::point("point", "바꿀 값 (Enter 로 set)", PointFilter::Writable),
            Field::action("action", "또는 시킬 일 (글은 value 인자로)"),
            Field::boolean("clear", "보낸 뒤 비우기"),
        ]
    }
    fn example(&self) -> Json {
        serde_json::json!({ "label": "한 줄 메모", "source": "@room", "point": "memo", "clear": true })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        configured(state, window, cx, TextInputWidget::new).1
    }
}

struct TextInputWidget {
    binding: Option<Binding>,
    state: Json,
    input: Entity<InputState>,
    /// 보낸 글과 그 결과.
    log: Vec<(String, Outcome)>,
    watching: Option<Subscription>,
}

impl Configured for TextInputWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        if !same(&self.state, state, &["source", "point", "action"]) {
            self.log.clear();
        }
        self.binding = Binding::from_state(state, cx);
        self.watching = watch(&self.binding, cx);
        self.state = state.clone();
    }
}

impl TextInputWidget {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("입력하고 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let value = input.read(cx).value().to_string();
                if this.send(value, cx) && flag(&this.state, "clear", true) {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                cx.notify();
            }
        })
        .detach();
        Self { binding: None, state: Json::Null, input, log: Vec::new(), watching: None }
    }

    fn send(&mut self, value: String, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.binding.clone() else { return false };
        let point = text(&self.state, "point");
        let action = text(&self.state, "action");
        let outcome = match (&point, &action) {
            (Some(p), _) => b.set(p, Value::Text(value.clone()), cx),
            (None, Some(a)) => {
                b.invoke(a, &live::args(&[(actions::VALUE, &value)]), cx)
            }
            _ => return false,
        };
        let ok = !outcome.failed();
        self.log.push((value, outcome));
        if self.log.len() > 50 {
            self.log.remove(0);
        }
        ok
    }
}

impl Render for TextInputWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (foreground, picked, muted, danger) = (theme.foreground, theme.secondary_active, theme.muted_foreground, theme.danger);
        let point = text(&self.state, "point");
        let target = point.clone().or_else(|| text(&self.state, "action"));
        let note = binding_note(&self.binding, target.as_deref(), "값이나 할 일");
        let bound = point.as_ref().and_then(|p| Some((self.binding.as_ref()?, p)));
        let info = bound.and_then(|(b, p)| b.point(p, cx));
        let latest = bound.and_then(|(b, p)| b.latest(p, cx));
        let stale = bound.and_then(|(b, p)| b.stale_note(p, cx));
        let current_color = if stale.is_some() { muted } else { foreground };
        let current = bound.map(|_| with_age(live::format(latest.as_ref(), info.as_ref().and_then(|i| i.unit.as_deref()), None), stale));
        // 넣을 수 있는 값이 정해져 있으면(OBS 장면 등) 적지 않고 고른다.
        let choices = info.as_ref().map(|i| i.choices.clone()).unwrap_or_default();
        let picker = (!choices.is_empty()).then(|| {
            let now = latest.as_ref().map(Value::to_arg);
            div().flex().flex_wrap().gap_1().children(choices.into_iter().map(|choice| {
                let on = now.as_deref() == Some(choice.value.as_str());
                div()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .text_xs()
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked))
                    .when(!on, |d| d.border_1().border_color(muted.opacity(0.4)).hover(|d| d.opacity(0.8)))
                    .child(choice.name)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            this.send(choice.value.clone(), cx);
                            cx.notify();
                        }),
                    )
            }))
        });
        let label = text(&self.state, "label")
            .or_else(|| info.map(|i| i.name))
            .unwrap_or_else(|| "글 입력".into());
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(muted).child(label))
                    .children(current.map(|c| div().text_color(current_color).truncate().child(c))),
            )
            .map(|d| match picker {
                Some(picker) => d.child(picker),
                None => d.child(Input::new(&self.input).small()),
            })
            .children(note_el(note, muted))
            .child(
                div().id("text-input-log").flex_1().overflow_y_scroll().flex().flex_col().children(
                    self.log.iter().rev().take(20).filter_map(|(value, outcome)| {
                        let (line, color) = match outcome.status() {
                            Status::Running(_) => (format!("보내는 중: {value}"), muted),
                            Status::Done(_) => (format!("보냄: {value}"), muted),
                            Status::Failed(problem) => (problem, danger),
                            Status::Cancelled => return None,
                        };
                        Some(div().text_xs().text_color(color).child(line))
                    }),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;

    #[test]
    fn typed_text_stays_when_the_card_options_change() {
        let mut cx = TestAppContext::single();
        cx.update(gpui_kit::init);
        let cx = cx.add_empty_window();
        let (view, instance) = cx.update(|window, cx| {
            let (view, instance) = configured(&json!({ "source": "ds1", "point": "message" }), window, cx, TextInputWidget::new);
            view.read(cx).input.clone().update(cx, |input, cx| input.set_value("쓰던 글", window, cx));
            view.update(cx, |w, _| w.log.push(("보낸 글".into(), Outcome::done())));
            (view, instance)
        });
        let update = |state: Json, cx: &mut gpui_kit::VisualTestContext| {
            assert!(cx.update(|window, cx| instance.update(&state, window, cx)));
            cx.read(|cx| {
                let w = view.read(cx);
                (w.input.read(cx).value().to_string(), w.log.len(), w.binding.as_ref().map(|b| b.source.clone()))
            })
        };
        assert_eq!(update(json!({ "source": "ds1", "point": "message", "label": "알림" }), cx), ("쓰던 글".into(), 1, Some("ds1".into())));
        // 보낼 곳이 바뀌면 글은 남기고 앞서 보낸 기록은 지운다.
        assert_eq!(update(json!({ "source": "ds2" }), cx), ("쓰던 글".into(), 0, Some("ds2".into())));
    }
}
