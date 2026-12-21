//! 토글 위젯. 0단계에서는 자기 상태만 바꾼다 (데이터소스 연결은 2단계).

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, SharedString, Window, div};
use serde::Deserialize;

#[derive(Deserialize)]
struct ToggleOption {
    #[serde(default = "default_label")]
    label: String,
    #[serde(default)]
    on: bool,
}

fn default_label() -> String {
    "토글".into()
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

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: ToggleOption =
            serde_json::from_value(state.clone()).unwrap_or(ToggleOption { label: default_label(), on: false });
        let view = cx.new(|_| ToggleWidget { label: option.label.into(), on: option.on });
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| {
            let w = read.read(cx);
            serde_json::json!({ "label": w.label.to_string(), "on": w.on })
        })
    }
}

struct ToggleWidget {
    label: SharedString,
    on: bool,
}

impl Render for ToggleWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Switch::new("toggle")
                    .checked(self.on)
                    .label(self.label.clone())
                    .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                        this.on = *checked;
                        cx.notify();
                    })),
            )
    }
}
