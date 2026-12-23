//! 값 타일 위젯: 데이터소스의 값 하나를 크게, 주의·위험 색과 작은 그래프와 함께 (C# 판 ValueTile).

use corathing_sdk::live::{self, Binding};
use corathing_sdk::{Field, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, SharedString, Window, div};
use serde_json::Value as Json;

use super::common::{binding_note, flag, note_el, number, sparkline, text, watch};

pub struct ValueFactory;

impl WidgetFactory for ValueFactory {
    fn key(&self) -> &'static str {
        "basics.value"
    }
    fn display_name(&self) -> &'static str {
        "값 타일"
    }
    fn default_size(&self) -> (u32, u32) {
        (220, 120)
    }
    fn options(&self) -> Vec<Field> {
        vec![
            Field::text("label", "이름 (비우면 값 이름)"),
            Field::source("데이터소스", &[]),
            Field::point("point", "보여 줄 값", PointFilter::Any),
            Field::number("decimals", "소수 자리 (비우면 알아서)"),
            Field::number("warn", "주의 기준"),
            Field::number("critical", "위험 기준"),
            Field::boolean("below", "기준보다 낮을 때 알리기"),
            Field::boolean("graph", "그래프 보이기"),
        ]
    }
    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| {
            watch(&binding, cx);
            ValueWidget { binding, state }
        });
        WidgetInstance::new(view)
    }
}

struct ValueWidget {
    binding: Option<Binding>,
    state: Json,
}

/// 0: 보통, 1: 주의, 2: 위험.
pub fn level(value: f64, warn: Option<f64>, critical: Option<f64>, below: bool) -> u8 {
    let past = |limit: Option<f64>| limit.is_some_and(|l| if below { value <= l } else { value >= l });
    if past(critical) {
        2
    } else if past(warn) {
        1
    } else {
        0
    }
}

impl Render for ValueWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, muted, warning, danger) = (theme.primary, theme.muted_foreground, theme.warning, theme.danger);
        let point = text(&self.state, "point");
        let note = binding_note(&self.binding, point.as_deref(), "값");
        let point = point.unwrap_or_default();
        let info = self.binding.as_ref().and_then(|b| b.point(&point, cx));
        let reading = self.binding.as_ref().and_then(|b| b.reading(&point, cx));
        let latest = reading.as_ref().map(|r| &r.value);
        let stale = self.binding.as_ref().and_then(|b| b.stale_note(&point, cx));
        let history = self.binding.as_ref().and_then(|b| b.hub.clone()).map(|h| h.read(cx).state.history(&point)).unwrap_or_default();
        let decimals = number(&self.state, "decimals").map(|d| d.max(0.0) as usize);
        let unit = info.as_ref().and_then(|p| p.unit.clone());
        let shown = live::format(latest, unit.as_deref(), decimals);
        let label: SharedString = text(&self.state, "label")
            .or_else(|| info.as_ref().map(|p| p.name.clone()))
            .unwrap_or_else(|| "값".into())
            .into();
        let lvl = latest
            .map(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| level(v, number(&self.state, "warn"), number(&self.state, "critical"), flag(&self.state, "below", false)))
            .unwrap_or(0);
        // 옛 값은 흐리게 두고 언제 것인지 적는다. 위험 색도 쓰지 않는다.
        let color = match lvl {
            _ if stale.is_some() => muted.opacity(0.7),
            2 => danger,
            1 => warning,
            _ => accent,
        };
        let error = reading.as_ref().and_then(|r| r.problem.clone());
        let max_hint = info.as_ref().and_then(|p| p.max);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .gap_1()
            .child(div().flex().justify_between().gap_2().text_xs().text_color(muted).child(div().min_w_0().truncate().child(label)).children(stale.map(|note| div().flex_none().child(note))))
            .child(div().text_3xl().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color).child(shown))
            .children(error.map(|e| div().text_xs().text_color(danger).truncate().child(e)))
            .children(note_el(note, muted))
            .when(flag(&self.state, "graph", true) && history.len() > 1, |d| d.child(sparkline(&history, max_hint, color, 26.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_direction() {
        assert_eq!(level(50.0, Some(70.0), Some(90.0), false), 0);
        assert_eq!(level(75.0, Some(70.0), Some(90.0), false), 1);
        assert_eq!(level(95.0, Some(70.0), Some(90.0), false), 2);
        assert_eq!(level(5.0, Some(20.0), Some(10.0), true), 2);
        assert_eq!(level(15.0, Some(20.0), Some(10.0), true), 1);
        assert_eq!(level(15.0, None, None, false), 0);
    }
}
