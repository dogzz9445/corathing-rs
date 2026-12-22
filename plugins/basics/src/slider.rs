//! 슬라이더 위젯. 데이터소스의 숫자 값(예: 변수 "밝기")에 붙이면 그 값을 보여 주고 바꾼다.
//! 붙이지 않으면 자기 값만 바꾼다. 범위는 붙은 값의 최소·최대를 따른다.

use corathing_sdk::live::{self, Binding};
use corathing_sdk::{OptionField, OptionKind, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Window, div};
use serde::Deserialize;

#[derive(Deserialize)]
struct SliderOption {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    value: f32,
    #[serde(default)]
    min: f32,
    #[serde(default = "default_max")]
    max: f32,
    #[serde(default = "default_step")]
    step: f32,
    #[serde(default)]
    point: Option<String>,
}

fn default_max() -> f32 {
    100.0
}

fn default_step() -> f32 {
    1.0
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

    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "이름", OptionKind::Text),
            OptionField::new("min", "최소 (연결하면 값의 범위를 씀)", OptionKind::Number),
            OptionField::new("max", "최대", OptionKind::Number),
            OptionField::new("step", "한 칸", OptionKind::Number),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("point", "숫자 값", OptionKind::Point(PointFilter::Number)),
        ]
    }

    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: SliderOption = serde_json::from_value(state.clone()).unwrap_or(SliderOption {
            label: None,
            value: 0.0,
            min: 0.0,
            max: default_max(),
            step: default_step(),
            point: None,
        });
        let binding = Binding::from_state(state, cx);
        let view = cx.new(|cx| SliderWidget::new(option, binding, window, cx));
        let read = view.clone();
        let saved = state.clone();
        WidgetInstance::new(view).with_save(move |cx| {
            let w = read.read(cx);
            let mut out = if saved.is_object() { saved.clone() } else { serde_json::json!({}) };
            if w.binding.is_none() {
                out["value"] = serde_json::json!(current(&w.slider, cx));
            }
            out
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
    label: Option<String>,
    slider: Entity<SliderState>,
    binding: Option<Binding>,
    point: String,
    unit: Option<String>,
    error: Option<SharedString>,
}

impl SliderWidget {
    fn new(option: SliderOption, binding: Option<Binding>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let point = option.point.clone().unwrap_or_default();
        let info = binding.as_ref().and_then(|b| b.point(&point, cx));
        let min = info.as_ref().and_then(|p| p.min).map(|v| v as f32).unwrap_or(option.min);
        let max = info.as_ref().and_then(|p| p.max).map(|v| v as f32).unwrap_or(option.max).max(min + 1.0);
        let step = if option.step > 0.0 { option.step } else { 1.0 };
        let start = binding
            .as_ref()
            .and_then(|b| b.latest(&point, cx))
            .map(|v| v.as_f64() as f32)
            .filter(|v| v.is_finite())
            .unwrap_or(option.value);
        let slider = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(start.clamp(min, max)));
        cx.subscribe(&slider, |this: &mut Self, slider, _: &SliderEvent, cx| {
            if let Some(b) = this.binding.clone() {
                let value = current(&slider, cx);
                let result = b.set(&this.point, &format!("{value}"), cx);
                this.error = (!result.ok).then(|| result.message.unwrap_or_default().into());
            }
            cx.notify();
        })
        .detach();
        if let Some(hub) = binding.as_ref().and_then(|b| b.hub.clone()) {
            // 다른 곳(변수 창, 다른 위젯)에서 값을 바꾸면 따라간다.
            cx.observe_in(&hub, window, |this, _, window, cx| {
                let Some(b) = this.binding.clone() else { return };
                let Some(value) = b.latest(&this.point, cx).map(|v| v.as_f64() as f32).filter(|v| v.is_finite()) else { return };
                if (current(&this.slider, cx) - value).abs() > 0.001 {
                    this.slider.update(cx, |s, cx| s.set_value(value, window, cx));
                }
                cx.notify();
            })
            .detach();
        }
        let unit = info.and_then(|p| p.unit);
        Self { label: option.label, slider, binding, point, unit, error: None }
    }

    fn label(&self, cx: &App) -> SharedString {
        if let Some(l) = self.label.as_ref().filter(|l| !l.trim().is_empty()) {
            return l.clone().into();
        }
        self.binding
            .as_ref()
            .and_then(|b| b.point(&self.point, cx))
            .map(|p| p.name)
            .unwrap_or_else(|| "값".into())
            .into()
    }
}

impl Render for SliderWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = current(&self.slider, cx);
        let theme = cx.theme();
        let (accent, muted, danger) = (theme.primary, theme.muted_foreground, theme.danger);
        let label = self.label(cx);
        let shown = live::format_number(value as f64, self.unit.as_deref(), Some(0));
        let note = match &self.binding {
            Some(b) if b.hub.is_none() => Some(b.missing_text()),
            Some(_) if self.point.is_empty() => Some("카드 설정에서 값을 고르세요".to_string()),
            _ => None,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap_3()
            .child(div().flex().justify_between().child(label).child(div().text_color(accent).child(shown)))
            .child(Slider::new(&self.slider))
            .children(note.map(|n| div().text_xs().text_color(muted).child(n)))
            .children(self.error.clone().map(|e| div().text_xs().text_color(danger).child(e)))
    }
}
