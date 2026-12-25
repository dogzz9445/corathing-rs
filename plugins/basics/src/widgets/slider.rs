//! 슬라이더 위젯. 데이터소스의 숫자 값(예: 변수 "밝기")에 붙이면 그 값을 보여 주고 바꾼다.
//! 붙이지 않으면 자기 값만 바꾼다. 범위는 붙은 값의 최소·최대를 따른다.

use corathing_sdk::live::{self, Binding, Outcome, Value};
use corathing_sdk::{Field, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Subscription, Window, div};
use serde::Deserialize;
use serde_json::Value as Json;

use super::common::{Configured, STALE_OPACITY, bound_label, configured, point_note, problem_el, same, state_object, with_age};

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

    fn options(&self) -> Vec<Field> {
        vec![
            Field::text("label", "이름"),
            Field::number("min", "최소 (연결하면 값의 범위를 씀)"),
            Field::number("max", "최대"),
            Field::number("step", "한 칸"),
            Field::source("데이터소스", &[]),
            Field::point("point", "숫자 값", PointFilter::Number),
        ]
    }

    fn example(&self) -> Json {
        serde_json::json!({ "label": "목표 시간", "min": 0, "max": 12, "step": 1, "value": 3, "source": "@room", "point": "goal" })
    }

    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let (view, instance) = configured(state, window, cx, |_, cx| SliderWidget {
            label: None,
            state: Json::Null,
            slider: cx.new(|_| SliderState::new()),
            binding: None,
            point: String::new(),
            unit: None,
            outcome: None,
            watching: Vec::new(),
        });
        instance.with_save(move |cx| {
            let w = view.read(cx);
            let mut out = state_object(&w.state);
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
    state: Json,
    slider: Entity<SliderState>,
    binding: Option<Binding>,
    point: String,
    unit: Option<String>,
    outcome: Option<Outcome>,
    watching: Vec<Subscription>,
}

impl Configured for SliderWidget {
    fn configure(&mut self, state: &Json, window: &mut Window, cx: &mut Context<Self>) {
        if !same(&self.state, state, &["source", "point"]) {
            self.outcome = None;
        }
        let option: SliderOption = serde_json::from_value(state.clone()).unwrap_or(SliderOption {
            label: None,
            value: 0.0,
            min: 0.0,
            max: default_max(),
            step: default_step(),
            point: None,
        });
        let binding = Binding::from_state(state, cx);
        let point = option.point.unwrap_or_default();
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
        let mut watching = vec![cx.subscribe(&slider, |this: &mut Self, slider, _: &SliderEvent, cx| {
            if let Some(b) = this.binding.clone() {
                // f32 를 그대로 넓히면 0.1 이 0.10000000149 가 된다.
                let value = format!("{}", current(&slider, cx)).parse().unwrap_or_default();
                this.outcome = Some(b.set(&this.point, Value::Number(value), cx));
            }
            cx.notify();
        })];
        if let Some(hub) = binding.as_ref().and_then(|b| b.hub.clone()) {
            // 다른 곳(변수 창, 다른 위젯)에서 값을 바꾸면 따라간다.
            watching.push(cx.observe_in(&hub, window, |this, _, window, cx| {
                let Some(b) = this.binding.clone() else { return };
                let Some(value) = b.latest(&this.point, cx).map(|v| v.as_f64() as f32).filter(|v| v.is_finite()) else { return };
                if (current(&this.slider, cx) - value).abs() > 0.001 {
                    this.slider.update(cx, |s, cx| s.set_value(value, window, cx));
                }
                cx.notify();
            }));
        }
        self.label = option.label;
        self.unit = info.and_then(|p| p.unit);
        (self.slider, self.binding, self.point, self.watching) = (slider, binding, point, watching);
        self.state = state.clone();
    }
}

impl Render for SliderWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = current(&self.slider, cx);
        let theme = cx.theme();
        let (foreground, muted, danger) = (theme.foreground, theme.muted_foreground, theme.danger);
        let label = bound_label(self.label.as_deref(), self.binding.as_ref(), &self.point, "값", cx);
        let stale = self.binding.as_ref().and_then(|b| b.stale_note(&self.point, cx));
        let shown = with_age(live::format_number(value as f64, self.unit.as_deref(), Some(0)), stale.clone());
        let color = if stale.is_some() { muted } else { foreground };
        let note = point_note(self.binding.as_ref(), &self.point);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap_3()
            .child(div().flex().justify_between().child(label).child(div().text_color(color).child(shown)))
            .map(|d| {
                let slider = Slider::new(&self.slider);
                if stale.is_some() { d.child(div().opacity(STALE_OPACITY).child(slider)) } else { d.child(slider) }
            })
            .children(note.map(|n| div().text_xs().text_color(muted).child(n)))
            .children(problem_el(self.outcome.as_ref(), danger))
    }
}
