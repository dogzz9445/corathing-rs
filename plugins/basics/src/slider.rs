//! 슬라이더 위젯: 0~100 값. 0단계에서는 자기 값만 바꾼다 (데이터소스 연결은 2단계).

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Window, div};
use serde::Deserialize;

#[derive(Deserialize)]
struct SliderOption {
    #[serde(default = "default_label")]
    label: String,
    #[serde(default)]
    value: f32,
    #[serde(default)]
    min: f32,
    #[serde(default = "default_max")]
    max: f32,
    #[serde(default = "default_step")]
    step: f32,
}

fn default_max() -> f32 {
    100.0
}

fn default_step() -> f32 {
    1.0
}

fn default_label() -> String {
    "값".into()
}

pub struct SliderFactory;

impl WidgetFactory for SliderFactory {
    fn key(&self) -> &'static str {
        "basics.slider"
    }

    fn display_name(&self) -> &'static str {
        "슬라이더"
    }

    fn default_size(&self) -> (u32, u32) {
        (320, 110)
    }

    fn default_state(&self) -> serde_json::Value {
        serde_json::json!({ "label": "값", "value": 50 })
    }

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: SliderOption = serde_json::from_value(state.clone()).unwrap_or(SliderOption {
            label: default_label(),
            value: 0.0,
            min: 0.0,
            max: default_max(),
            step: default_step(),
        });
        let view = cx.new(|cx| SliderWidget::new(option, cx));
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| {
            let w = read.read(cx);
            serde_json::json!({
                "label": w.label.to_string(),
                "value": current(&w.slider, cx),
                "min": w.min,
                "max": w.max,
                "step": w.step,
            })
        })
    }
}

fn current(slider: &Entity<SliderState>, cx: &App) -> f32 {
    match slider.read(cx).value() {
        SliderValue::Single(v) => v,
        SliderValue::Range(_, end) => end,
    }
}

struct SliderWidget {
    label: SharedString,
    slider: Entity<SliderState>,
    min: f32,
    max: f32,
    step: f32,
}

impl SliderWidget {
    fn new(option: SliderOption, cx: &mut Context<Self>) -> Self {
        let min = option.min;
        let max = option.max.max(min + 1.0);
        let step = if option.step > 0.0 { option.step } else { 1.0 };
        let slider = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(option.value.clamp(min, max)));
        cx.subscribe(&slider, |_, _, _: &SliderEvent, cx| cx.notify()).detach();
        Self { label: option.label.into(), slider, min, max, step }
    }
}

impl Render for SliderWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = current(&self.slider, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(self.label.clone())
                    .child(div().text_color(cx.theme().primary).child(format!("{value:.0}"))),
            )
            .child(Slider::new(&self.slider))
    }
}
