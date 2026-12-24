//! 위젯들이 함께 쓰는 것: 상태 JSON 읽기, 데이터소스 지켜보기, 안내 글과 작은 그래프.

use corathing_sdk::WidgetInstance;
use corathing_sdk::live::{Binding, Outcome, Status};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Hsla, SharedString, Subscription, Window, div, px};
use serde_json::Value as Json;

pub fn text(state: &Json, key: &str) -> Option<String> {
    state.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

pub fn number(state: &Json, key: &str) -> Option<f64> {
    state.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

pub fn flag(state: &Json, key: &str, default: bool) -> bool {
    state.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

/// 카드 설정이 바뀌어도 새로 만들지 않고 고쳐 쓰는 위젯. 적던 글이 남는다.
pub trait Configured: Render + Sized {
    /// 상태에서 설정을 읽고 데이터소스에 붙는다. 만들 때와, 설정이나 데이터소스가 바뀔 때마다 부른다.
    /// 적던 글처럼 상태에 없는 것은 그대로 둔다.
    fn configure(&mut self, state: &Json, window: &mut Window, cx: &mut Context<Self>);
}

/// [`Configured`] 위젯 `empty` 에 상태를 읽혀 카드에 놓는다.
pub fn configured<V: Configured>(state: &Json, window: &mut Window, cx: &mut App, empty: impl FnOnce(&mut Window, &mut Context<V>) -> V) -> (Entity<V>, WidgetInstance) {
    let view = cx.new(|cx| {
        let mut widget = empty(window, cx);
        widget.configure(state, window, cx);
        widget
    });
    let target = view.clone();
    let instance = WidgetInstance::new(view.clone()).with_update(move |state, window, cx| {
        target.update(cx, |widget, cx| {
            widget.configure(state, window, cx);
            cx.notify();
        })
    });
    (view, instance)
}

/// 두 상태에서 `keys` 가 모두 같은가. 시킬 곳이 바뀌었으면 앞서 시킨 결과를 지우는 데 쓴다.
pub fn same(a: &Json, b: &Json, keys: &[&str]) -> bool {
    keys.iter().all(|key| a.get(key) == b.get(key))
}

/// 데이터소스가 바뀌면 다시 그린다. 돌려받은 것을 들고 있는 동안만 지켜본다.
#[must_use]
pub fn watch<T: 'static>(binding: &Option<Binding>, cx: &mut Context<T>) -> Option<Subscription> {
    let hub = binding.as_ref()?.hub.clone()?;
    Some(cx.observe(&hub, |_, _, cx| cx.notify()))
}

/// 옛 값을 보이는 부분의 흐린 정도.
pub const STALE_OPACITY: f32 = 0.45;

/// 옛 값이면 글 뒤에 언제 것인지 붙인다: "거실 장치 · 3분 전".
pub fn with_age(text: String, stale: Option<String>) -> String {
    match stale {
        Some(age) => format!("{text} · {age}"),
        None => text,
    }
}

/// 시킨 일의 결과 한 줄. 실패는 눈에 띄는 색으로, 하는 중과 성공은 흐린 색으로.
pub fn outcome_el(outcome: Option<&Outcome>, muted: Hsla, danger: Hsla) -> Option<AnyElement> {
    let (text, color) = match outcome?.status() {
        Status::Running(note) => (note, muted),
        Status::Done(message) => (message?, muted),
        Status::Failed(problem) => (problem, danger),
        Status::Cancelled => return None,
    };
    Some(div().text_xs().text_color(color).child(text).into_any_element())
}

/// 결과 가운데 실패만 보인다. 바꾼 값이 바로 보이는 위젯(토글, 슬라이더)에 쓴다.
pub fn problem_el(outcome: Option<&Outcome>, danger: Hsla) -> Option<AnyElement> {
    outcome?.problem().map(|e| div().text_xs().text_color(danger).child(e).into_any_element())
}

/// 연결이 비었거나 데이터소스가 없을 때 보여 줄 말.
pub fn binding_note(binding: &Option<Binding>, need: Option<&str>, what: &str) -> Option<String> {
    match binding {
        None => Some("카드 설정(⚙)에서 데이터소스를 고르세요".into()),
        Some(b) if b.hub.is_none() => Some(b.missing_text()),
        Some(_) if need.is_none_or(str::is_empty) => Some(format!("카드 설정(⚙)에서 {what}을 고르세요")),
        _ => None,
    }
}

pub fn note_el(note: Option<String>, muted: Hsla) -> Option<AnyElement> {
    note.map(|n| div().text_xs().text_color(muted).child(n).into_any_element())
}

/// 이력을 막대 그래프로 그린다 (숫자가 아닌 칸은 비운다).
pub fn sparkline(history: &[f64], max_hint: Option<f64>, color: Hsla, height: f32) -> AnyElement {
    let shown: Vec<f64> = history.iter().rev().take(60).rev().copied().collect();
    let finite: Vec<f64> = shown.iter().copied().filter(|v| v.is_finite()).collect();
    let max = max_hint.unwrap_or_else(|| finite.iter().copied().fold(f64::MIN, f64::max)).max(1e-9);
    let min = if max_hint.is_some() { 0.0 } else { finite.iter().copied().fold(f64::MAX, f64::min).min(0.0) };
    let span = (max - min).max(1e-9);
    div()
        .h(px(height))
        .w_full()
        .flex()
        .items_end()
        .gap(px(1.0))
        .children(shown.into_iter().map(|v| {
            let ratio = if v.is_finite() { ((v - min) / span).clamp(0.02, 1.0) } else { 0.0 };
            div().flex_1().h(px(height * ratio as f32)).rounded_t(px(1.5)).bg(color.opacity(0.75))
        }))
        .into_any_element()
}

/// 저장할 상태의 바탕: 원래 상태를 이어받아 모르는 칸도 잃지 않는다.
pub fn state_object(state: &Json) -> Json {
    if state.is_object() { state.clone() } else { serde_json::json!({}) }
}

/// 토글·슬라이더의 이름: 적은 이름, 없으면 붙은 값의 이름, 그것도 없으면 `fallback`.
pub fn bound_label(label: Option<&str>, binding: Option<&Binding>, point: &str, fallback: &str, cx: &App) -> SharedString {
    if let Some(label) = label.filter(|l| !l.trim().is_empty()) {
        return label.to_string().into();
    }
    binding.and_then(|b| b.point(point, cx)).map(|p| p.name).unwrap_or_else(|| fallback.to_string()).into()
}

/// 토글·슬라이더의 안내 글. 붙이지 않아도 쓸 수 있는 위젯이라, 붙였는데 값이 없을 때만 보인다.
pub fn point_note(binding: Option<&Binding>, point: &str) -> Option<String> {
    let binding = binding?;
    if binding.hub.is_none() {
        Some(binding.missing_text())
    } else {
        point.is_empty().then(|| "카드 설정에서 값을 고르세요".into())
    }
}
