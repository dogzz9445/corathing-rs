//! 실행 버튼 위젯: 누르면 데이터소스에 일 하나를 시킨다 (C# 판 ActionButton).

use corathing_sdk::live::{self, ActionInfo, Args, Binding, Outcome, actions};
use corathing_sdk::{Field, FieldKind, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, MouseButton, MouseDownEvent, Subscription, Window, div};
use serde_json::Value as Json;

use super::common::{Configured, binding_note, configured, note_el, outcome_el, same, text, watch};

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
    fn options(&self) -> Vec<Field> {
        vec![
            Field::text("label", "버튼 글"),
            Field::source("데이터소스", &[]),
            Field::action("action", "시킬 일"),
            Field::args("args", "인자", "action"),
        ]
    }
    fn config_version(&self) -> u32 {
        2
    }
    fn migrate(&self, _from: u32, state: Json) -> Result<Json, String> {
        Ok(split_args_text(state))
    }
    fn example(&self) -> Json {
        serde_json::json!({ "label": "불 켜고 끄기", "source": "@room", "action": "toggle", "args": { "point": "lamp" } })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        configured(state, window, cx, |_, _| ActionWidget::default()).1
    }
}

/// 1 버전은 인자를 "point=lights, value=1" 처럼 한 글에 적었다(`args_text`). 이름마다 나눠 `args` 에 담는다.
/// 이름을 알 수 없는 조각은 지우지 않고 `args_text` 에 남겨 카드에 보인다.
fn split_args_text(mut state: Json) -> Json {
    let Some(text) = state.get("args_text").and_then(Json::as_str).map(str::to_string) else { return state };
    let mut args = state.get("args").and_then(Json::as_object).cloned().unwrap_or_default();
    let mut rest = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some((name, value)) if !name.is_empty() => {
                args.insert(name.to_string(), Json::from(value));
            }
            _ => rest.push(part),
        }
    }
    if let Some(state) = state.as_object_mut() {
        state.insert("args".into(), Json::Object(args));
        if rest.is_empty() { state.remove("args_text") } else { state.insert("args_text".into(), rest.join(", ").into()) };
    }
    state
}

/// 고르지 않으면 할 수 없는 인자(값, 항목)가 비었으면 그 이름.
fn missing_param(info: &ActionInfo, args: &Args) -> Option<String> {
    let given = |id: &str| args.get(id).is_some_and(|v| !v.to_arg().is_empty());
    let need = info.params.iter().find(|f| matches!(f.kind, FieldKind::Point { .. } | FieldKind::Item { .. }))?;
    // 켜고 끄기는 값(point) 대신 항목(item)으로도 할 수 있다.
    (!given(&need.id) && !given(actions::ITEM) && !given(actions::POINT)).then(|| need.name.clone())
}

#[derive(Default)]
struct ActionWidget {
    binding: Option<Binding>,
    state: Json,
    outcome: Option<Outcome>,
    watching: Option<Subscription>,
}

impl Configured for ActionWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        if !same(&self.state, state, &["source", "action", "args"]) {
            self.outcome = None;
        }
        self.binding = Binding::from_state(state, cx);
        self.watching = watch(&self.binding, cx);
        self.state = state.clone();
    }
}

impl Render for ActionWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, on_accent, muted, danger) = (theme.primary, theme.primary_foreground, theme.muted_foreground, theme.danger);
        let action = text(&self.state, "action");
        let info = action.as_ref().and_then(|a| live::actions_of(cx, &self.binding.as_ref()?.source).into_iter().find(|x| x.id == *a));
        let args = live::args_from_json(&self.state["args"]);
        let missing = info.as_ref().and_then(|info| missing_param(info, &args)).map(|name| format!("카드 설정(⚙)에서 '{name}' 을(를) 고르세요"));
        let note = binding_note(&self.binding, action.as_deref(), "할 일").or(missing);
        let unread = text(&self.state, "args_text").map(|t| format!("읽지 못한 예전 인자: {t}"));
        let label = text(&self.state, "label").or(info.map(|i| i.name)).unwrap_or_else(|| "실행".into());
        let running = self.outcome.as_ref().is_some_and(Outcome::running);
        let ready = note.is_none() && !running;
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
                            if this.outcome.as_ref().is_some_and(Outcome::running) {
                                return;
                            }
                            let outcome = b.invoke(&action, &live::args_from_json(&this.state["args"]), cx);
                            this.outcome = Some(if let Outcome::Done(None) = outcome { Outcome::done_with("했어요") } else { outcome });
                            cx.notify();
                        }),
                    ),
            )
            .children(note_el(note, muted))
            .children(note_el(unread, danger))
            .children(outcome_el(self.outcome.as_ref(), muted, danger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_text_arguments_are_split_by_name() {
        let state = serde_json::json!({ "action": "set", "args": { "point": "a", "n": 3 }, "args_text": "point = b, item=0, junk" });
        let state = ActionFactory.migrate(1, state).unwrap();
        assert_eq!(state, serde_json::json!({ "action": "set", "args": { "point": "b", "item": "0", "n": 3 }, "args_text": "junk" }));
        let plain = serde_json::json!({ "action": "set", "args": { "point": "a" } });
        assert_eq!(ActionFactory.migrate(1, plain.clone()), Ok(plain));
        assert_eq!(ActionFactory.migrate(1, Json::Null), Ok(Json::Null));
    }

    #[test]
    fn asks_for_what_must_be_picked() {
        let (set, send) = (ActionInfo::set("값 바꾸기"), ActionInfo::new("send", "보내기", vec![Field::text("value", "글")]));
        assert_eq!(missing_param(&set, &Args::new()), Some("값".into()));
        assert_eq!(missing_param(&set, &live::args(&[("point", "a")])), None);
        assert_eq!(missing_param(&set, &live::args(&[("item", "a")])), None);
        assert_eq!(missing_param(&send, &Args::new()), None);
    }
}
