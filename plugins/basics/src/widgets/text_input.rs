//! 글 입력 위젯: Enter 로 값을 바꾸거나 일을 시킨다 (C# 판 TextInput).

use corathing_sdk::live::{self, Args, Binding, actions};
use corathing_sdk::{OptionField, OptionKind, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Window, div};
use serde_json::Value as Json;

use super::common::{binding_note, flag, note_el, text, watch};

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
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "이름", OptionKind::Text),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("point", "바꿀 값 (Enter 로 set)", OptionKind::Point(PointFilter::Writable)),
            OptionField::new("action", "또는 시킬 일 (글은 value 인자로)", OptionKind::Action),
            OptionField::new("clear", "보낸 뒤 비우기", OptionKind::Bool),
        ]
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| TextInputWidget::new(binding, state, window, cx));
        WidgetInstance::new(view)
    }
}

struct TextInputWidget {
    binding: Option<Binding>,
    state: Json,
    input: Entity<InputState>,
    log: Vec<(bool, String)>,
}

impl TextInputWidget {
    fn new(binding: Option<Binding>, state: Json, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        watch(&binding, cx);
        Self { binding, state, input, log: Vec::new() }
    }

    fn send(&mut self, value: String, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.binding.clone() else { return false };
        let point = text(&self.state, "point");
        let action = text(&self.state, "action");
        let result = match (&point, &action) {
            (Some(p), _) => b.set(p, &value, cx),
            (None, Some(a)) => {
                let mut args = Args::new();
                args.insert(actions::VALUE.into(), value.clone());
                b.invoke(a, &args, cx)
            }
            _ => return false,
        };
        let line = if result.ok { format!("보냄: {value}") } else { result.message.clone().unwrap_or_default() };
        self.log.push((result.ok, line));
        if self.log.len() > 50 {
            self.log.remove(0);
        }
        result.ok
    }
}

impl Render for TextInputWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, muted, danger) = (theme.primary, theme.muted_foreground, theme.danger);
        let point = text(&self.state, "point");
        let target = point.clone().or_else(|| text(&self.state, "action"));
        let note = binding_note(&self.binding, target.as_deref(), "값이나 할 일");
        let current = point.as_ref().and_then(|p| {
            let b = self.binding.as_ref()?;
            let info = b.point(p, cx);
            Some(live::format(b.latest(p, cx).as_ref(), info.and_then(|i| i.unit).as_deref(), None))
        });
        let label = text(&self.state, "label")
            .or_else(|| point.as_ref().and_then(|p| self.binding.as_ref()?.point(p, cx).map(|i| i.name)))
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
                    .children(current.map(|c| div().text_color(accent).truncate().child(c))),
            )
            .child(Input::new(&self.input).small())
            .children(note_el(note, muted))
            .child(
                div().id("text-input-log").flex_1().overflow_y_scroll().flex().flex_col().children(
                    self.log.iter().rev().take(20).map(|(ok, line)| {
                        div().text_xs().text_color(if *ok { muted } else { danger }).child(line.clone())
                    }),
                ),
            )
    }
}
