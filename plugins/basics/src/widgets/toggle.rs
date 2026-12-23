//! 토글 위젯. 데이터소스의 참거짓 값(예: 변수 "조명")에 붙이면 그 값을 보여 주고 바꾼다.
//! 붙이지 않으면 자기 상태만 바꾼다.

use corathing_sdk::live::{self, Binding};
use corathing_sdk::{Field, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, SharedString, Window, div};
use serde::Deserialize;

use super::common::{STALE_OPACITY, with_age, bound_label, point_note, state_object, watch};

#[derive(Deserialize, Default)]
struct ToggleOption {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    on: bool,
    #[serde(default)]
    point: Option<String>,
}

pub struct ToggleFactory;

impl WidgetFactory for ToggleFactory {
    fn key(&self) -> &'static str {
        "basics.toggle"
    }

    fn display_name(&self) -> &'static str {
        "토글"
    }

    fn default_size(&self) -> (u32, u32) {
        (220, 124)
    }

    fn options(&self) -> Vec<Field> {
        vec![
            Field::text("label", "이름"),
            Field::source("데이터소스", &[]),
            Field::point("point", "참거짓 값", PointFilter::Boolean),
        ]
    }

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: ToggleOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let binding = Binding::from_state(state, cx);
        let point = option.point.clone().unwrap_or_default();
        let view = cx.new(|cx| {
            watch(&binding, cx);
            ToggleWidget { label: option.label.clone(), on: option.on, binding: binding.clone(), point, error: None }
        });
        let read = view.clone();
        let saved = state.clone();
        WidgetInstance::new(view).with_save(move |cx| {
            let w = read.read(cx);
            let mut out = state_object(&saved);
            out["on"] = serde_json::json!(w.on);
            out
        })
    }
}

struct ToggleWidget {
    label: Option<String>,
    on: bool,
    binding: Option<Binding>,
    point: String,
    error: Option<SharedString>,
}

impl ToggleWidget {
    fn current(&self, cx: &App) -> bool {
        match &self.binding {
            Some(b) => b.latest(&self.point, cx).and_then(|v| v.as_bool()).unwrap_or(false),
            None => self.on,
        }
    }

    fn set(&mut self, on: bool, cx: &mut Context<Self>) {
        match self.binding.clone() {
            Some(b) => {
                let result = b.set(&self.point, if on { "true" } else { "false" }, cx);
                self.error = (!result.ok).then(|| result.message.unwrap_or_default().into());
            }
            None => self.on = on,
        }
        cx.notify();
    }
}

impl Render for ToggleWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let on = self.current(cx);
        let stale = self.binding.as_ref().and_then(|b| b.stale_note(&self.point, cx));
        let label = bound_label(self.label.as_deref(), self.binding.as_ref(), &self.point, "토글", cx);
        let note = point_note(self.binding.as_ref(), &self.point);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .child(
                div().when(stale.is_some(), |d| d.opacity(STALE_OPACITY)).child(
                    Switch::new("toggle")
                        .checked(on)
                        .label(label)
                        .on_click(cx.listener(|this, checked: &bool, _window, cx| this.set(*checked, cx))),
                ),
            )
            .children(note.map(|n| div().text_xs().text_color(muted).child(n)))
            .children(self.error.clone().map(|e| div().text_xs().text_color(danger).child(e)))
            .children(self.binding.as_ref().filter(|b| b.hub.is_some()).and_then(|b| live::name(cx, &b.source)).map(|n| div().text_xs().text_color(muted).child(with_age(n, stale))))
    }
}
