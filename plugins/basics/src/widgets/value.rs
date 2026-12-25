//! 값 타일 위젯: 데이터소스의 값 하나를 크게, 주의·위험 색과 작은 그래프와 함께 (C# 판 ValueTile).
//! 다른 데이터소스의 값을 셋까지 아래에 작게 더할 수 있다.

use corathing_sdk::live::{self, Binding};
use corathing_sdk::{Field, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Hsla, SharedString, Subscription, Window, div};
use serde_json::Value as Json;

use super::common::{Configured, binding_note, configured, flag, note_el, number, sparkline, text, watch, with_age};

/// 아래에 작게 더하는 값: (데이터소스 칸의 id, 이름, 값 칸의 id, 이름).
const MORE: [(&str, &str, &str, &str); 3] = [
    ("source2", "둘째 데이터소스", "point2", "둘째 값"),
    ("source3", "셋째 데이터소스", "point3", "셋째 값"),
    ("source4", "넷째 데이터소스", "point4", "넷째 값"),
];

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
    fn default_state(&self) -> Json {
        serde_json::json!({ "below": false, "graph": true })
    }
    fn options(&self) -> Vec<Field> {
        let mut fields = vec![
            Field::text("label", "이름 (비우면 값 이름)"),
            Field::source("데이터소스", &[]),
            Field::point("point", "보여 줄 값", PointFilter::Any),
            Field::number("decimals", "소수 자리 (비우면 알아서)"),
            Field::number("warn", "주의 기준"),
            Field::number("critical", "위험 기준"),
            Field::boolean("below", "기준보다 낮을 때 알리기"),
            Field::boolean("graph", "그래프 보이기"),
        ];
        for (source, source_name, point, point_name) in MORE {
            fields.push(Field::source(source_name, &[]).named(source));
            fields.push(Field::point(point, point_name, PointFilter::Any).of(source));
        }
        fields
    }
    fn example(&self) -> Json {
        serde_json::json!({ "label": "CPU", "source": "@pc", "point": "cpu", "decimals": 0, "warn": 70, "critical": 90, "below": false, "graph": true })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        configured(state, window, cx, |_, _| ValueWidget::default()).1
    }
}

#[derive(Default)]
struct ValueWidget {
    binding: Option<Binding>,
    /// 아래에 작게 더한 값들: 붙은 데이터소스와 값의 id.
    more: Vec<(Binding, String)>,
    state: Json,
    watching: Vec<Subscription>,
}

impl Configured for ValueWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        self.binding = Binding::from_state(state, cx);
        let more = MORE.iter().filter_map(|(source, _, point, _)| Some((Binding::from_field(state, source, cx)?, text(state, point).unwrap_or_default())));
        self.more = more.collect();
        let added = self.more.iter().map(|(binding, _)| Some(binding.clone()));
        self.watching = std::iter::once(self.binding.clone()).chain(added).filter_map(|binding| watch(&binding, cx)).collect();
        self.state = state.clone();
    }
}

impl ValueWidget {
    /// 더한 값 한 줄씩: "데이터소스 · 값 이름" 과 값. 옛 값은 흐리게 두고 언제 것인지 붙인다.
    fn more_rows(&self, decimals: Option<usize>, foreground: Hsla, muted: Hsla, cx: &App) -> Vec<AnyElement> {
        let rows = self.more.iter().map(|(binding, point)| {
            if let Some(note) = binding_note(&Some(binding.clone()), Some(point), "값") {
                return div().text_xs().text_color(muted).truncate().child(note).into_any_element();
            }
            let info = binding.point(point, cx);
            let (name, unit) = info.map_or_else(|| (point.clone(), None), |p| (p.name, p.unit));
            let source = live::name(cx, &binding.source).unwrap_or_else(|| binding.source.clone());
            let stale = binding.stale_note(point, cx);
            let color = if stale.is_some() { muted.opacity(0.7) } else { foreground };
            let shown = live::format(binding.latest(point, cx).as_ref(), unit.as_deref(), decimals);
            let label = div().min_w_0().truncate().text_xs().text_color(muted).child(format!("{source} · {name}"));
            let value = div().flex_none().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color).child(with_age(shown, stale));
            div().flex().items_center().justify_between().gap_2().text_sm().child(label).child(value).into_any_element()
        });
        rows.collect()
    }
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
        let (foreground, muted, warning, danger) = (theme.foreground, theme.muted_foreground, theme.warning, theme.danger);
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
            _ => foreground,
        };
        let error = reading.as_ref().and_then(|r| r.problem.clone());
        let more = self.more_rows(decimals, foreground, muted, cx);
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
            .children(more)
            .when(flag(&self.state, "graph", true) && history.len() > 1, |d| d.child(sparkline(&history, max_hint, if lvl == 0 { muted } else { color }, 26.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_added_value_has_its_own_source() {
        let fields = ValueFactory.options();
        assert_eq!(corathing_sdk::corathing_core::field::problems(&fields), Vec::<String>::new());
        for (source, _, point, _) in MORE {
            let field = fields.iter().find(|f| f.id == point).unwrap();
            assert_eq!(field.follows(), Some(source));
        }
    }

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
