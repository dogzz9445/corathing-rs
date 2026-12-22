//! 실행 버튼 위젯: 누르면 데이터소스에 일 하나를 시킨다 (C# 판 ActionButton).

use corathing_sdk::live::{self, Args, Binding};
use corathing_sdk::{OptionField, OptionKind, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, MouseButton, MouseDownEvent, Window, div};
use serde_json::Value as Json;

use super::common::{binding_note, note_el, text, watch};

pub struct ActionFactory;

impl WidgetFactory for ActionFactory {
    fn key(&self) -> &'static str {
        "basics.action"
    }
    fn display_name(&self) -> &'static str {
        "실행 버튼"
    }
    fn default_size(&self) -> (u32, u32) {
        (220, 110)
    }
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "버튼 글", OptionKind::Text),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("action", "시킬 일", OptionKind::Action),
            OptionField::new("args_text", "인자 (point=lights, item=0 처럼 쉼표로)", OptionKind::Text),
        ]
    }
    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| {
            watch(&binding, cx);
            ActionWidget { binding, state, result: None }
        });
        WidgetInstance::new(view)
    }
}

/// `args` 객체와 `args_text` ("a=1, b=2") 를 합친다. 글이 이긴다.
pub fn action_args(state: &Json) -> Args {
    let mut args = Args::new();
    if let Some(obj) = state.get("args").and_then(|a| a.as_object()) {
        for (k, v) in obj {
            let v = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
            args.insert(k.clone(), v);
        }
    }
    if let Some(t) = state.get("args_text").and_then(|t| t.as_str()) {
        for part in t.split(',') {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    args.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
    }
    args
}

struct ActionWidget {
    binding: Option<Binding>,
    state: Json,
    result: Option<(bool, String)>,
}

impl Render for ActionWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, on_accent, muted, danger) = (theme.primary, theme.primary_foreground, theme.muted_foreground, theme.danger);
        let action = text(&self.state, "action");
        let note = binding_note(&self.binding, action.as_deref(), "할 일");
        let action_name = action.as_ref().and_then(|a| {
            let b = self.binding.as_ref()?;
            live::actions_of(cx, &b.source).into_iter().find(|x| x.id == *a).map(|x| x.name)
        });
        let label = text(&self.state, "label").or(action_name).unwrap_or_else(|| "실행".into());
        let ready = note.is_none();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .text_sm()
                    .when(ready, |d| d.bg(accent).text_color(on_accent).cursor_pointer().hover(|d| d.opacity(0.85)))
                    .when(!ready, |d| d.border_1().border_color(muted).text_color(muted))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            let (Some(b), Some(action)) = (this.binding.clone(), text(&this.state, "action")) else { return };
                            let result = b.invoke(&action, &action_args(&this.state), cx);
                            this.result = Some((result.ok, result.message.unwrap_or_else(|| if result.ok { "했어요".into() } else { "못 했어요".into() })));
                            cx.notify();
                        }),
                    ),
            )
            .children(note_el(note, muted))
            .children(self.result.clone().map(|(ok, m)| div().text_xs().text_color(if ok { muted } else { danger }).child(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_args_merge_text_over_object() {
        let state = serde_json::json!({ "args": { "point": "a", "n": 3 }, "args_text": "point = b, item=0, junk" });
        let args = action_args(&state);
        assert_eq!(args.get("point").map(String::as_str), Some("b"));
        assert_eq!(args.get("n").map(String::as_str), Some("3"));
        assert_eq!(args.get("item").map(String::as_str), Some("0"));
        assert_eq!(args.len(), 3);
    }
}
