//! 시스템 모니터 위젯: CPU·메모리·디스크·네트워크를 막대로 (C# 판 SystemMonitor).

use corathing_sdk::live::{self, Binding, Hub};
use corathing_sdk::{Field, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Hsla, Subscription, Window, div, px};
use serde_json::Value as Json;

use super::common::{Configured, binding_note, configured, flag, note_el, sparkline, text, watch};

pub struct MonitorFactory;

impl WidgetFactory for MonitorFactory {
    fn key(&self) -> &'static str {
        "basics.system_monitor"
    }
    fn display_name(&self) -> &'static str {
        "시스템 모니터"
    }
    fn default_size(&self) -> (u32, u32) {
        (360, 236)
    }
    fn default_state(&self) -> Json {
        serde_json::json!({ "cpu": true, "memory": true, "disk": true, "network": true, "graph": true })
    }
    fn options(&self) -> Vec<Field> {
        vec![
            Field::source("시스템 지표", &["basics.system"]),
            Field::boolean("cpu", "CPU"),
            Field::boolean("memory", "메모리"),
            Field::boolean("disk", "디스크"),
            Field::boolean("network", "네트워크"),
            Field::boolean("graph", "CPU 그래프"),
        ]
    }
    fn example(&self) -> Json {
        serde_json::json!({ "source": "@pc", "cpu": true, "memory": true, "disk": true, "network": true, "graph": true })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        configured(state, window, cx, |_, _| MonitorWidget::default()).1
    }
}

#[derive(Default)]
struct MonitorWidget {
    binding: Option<Binding>,
    state: Json,
    watching: Option<Subscription>,
}

impl Configured for MonitorWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        self.binding = Binding::from_state(state, cx);
        self.watching = watch(&self.binding, cx);
        self.state = state.clone();
    }
}

fn bar_row(label: String, value: Option<f64>, detail: String, color: Hsla, track: Hsla, muted: Hsla) -> AnyElement {
    let pct = value.filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 100.0);
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .child(label)
                .child(div().text_color(muted).child(detail)),
        )
        .child(
            div()
                .h(px(6.0))
                .w_full()
                .rounded_full()
                .bg(track)
                .child(div().h_full().w(gpui_kit::relative((pct / 100.0) as f32)).rounded_full().bg(color)),
        )
        .into_any_element()
}

impl Render for MonitorWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, warning, danger, track) = (theme.muted_foreground, theme.warning, theme.danger, theme.secondary);
        let note = binding_note(&self.binding, Some("x"), "");
        let hub: Option<Entity<Hub>> = self.binding.as_ref().and_then(|b| b.hub.clone());
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut graph = None;
        if let Some(hub) = &hub {
            let s = &hub.read(cx).state;
            let num = |id: &str| s.latest(id).map(|v| v.as_f64()).filter(|v| v.is_finite());
            let color = |v: Option<f64>| match v.unwrap_or(0.0) {
                v if v >= 90.0 => danger,
                v if v >= 70.0 => warning,
                _ => muted,
            };
            if flag(&self.state, "cpu", true) {
                let v = num("cpu");
                rows.push(bar_row("CPU".into(), v, live::format_number(v.unwrap_or(f64::NAN), Some("%"), None), color(v), track, muted));
            }
            if flag(&self.state, "memory", true) {
                let v = num("memory");
                let detail = format!(
                    "{} / {}",
                    live::format_number(num("memory.used").unwrap_or(f64::NAN), Some("B"), None),
                    live::format_number(num("memory.total").unwrap_or(f64::NAN), Some("B"), None)
                );
                rows.push(bar_row("메모리".into(), v, detail, color(v), track, muted));
            }
            if flag(&self.state, "disk", true) {
                let wanted = text(&self.state, "drive").map(|d| format!("disk.{d}"));
                let disk = s
                    .points()
                    .iter()
                    .filter(|p| p.id.starts_with("disk.") && p.id.matches('.').count() == 1)
                    .find(|p| wanted.as_ref().is_none_or(|w| *w == p.id))
                    .cloned();
                if let Some(p) = disk {
                    let v = num(&p.id);
                    let detail = format!("남은 {}", live::format_number(num(&format!("{}.free", p.id)).unwrap_or(f64::NAN), Some("B"), None));
                    rows.push(bar_row(p.name.clone(), v, detail, color(v), track, muted));
                }
            }
            if flag(&self.state, "network", true) {
                let rx = live::format_number(num("net.rx").unwrap_or(f64::NAN), Some("B/s"), None);
                let tx = live::format_number(num("net.tx").unwrap_or(f64::NAN), Some("B/s"), None);
                rows.push(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .child("네트워크")
                        .child(div().text_color(muted).child(format!("↓ {rx}  ↑ {tx}")))
                        .into_any_element(),
                );
            }
            if flag(&self.state, "graph", true) {
                let history = s.history("cpu");
                if history.len() > 1 {
                    graph = Some(sparkline(&history, Some(100.0), muted, 34.0));
                }
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .children(note_el(note, muted))
            .children(rows)
            .children(graph)
    }
}
