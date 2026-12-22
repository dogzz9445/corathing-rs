//! 시스템 모니터 위젯: CPU·메모리·디스크·네트워크를 막대로 (C# 판 SystemMonitor).

use corathing_sdk::live::{self, Binding, Hub};
use corathing_sdk::{OptionField, OptionKind, WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Hsla, Window, div, px};
use serde_json::Value as Json;

use super::common::{binding_note, flag, note_el, sparkline, text, watch};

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
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("source", "시스템 지표", OptionKind::Source(&["basics.system"])),
            OptionField::new("cpu", "CPU", OptionKind::Bool),
            OptionField::new("memory", "메모리", OptionKind::Bool),
            OptionField::new("disk", "디스크", OptionKind::Bool),
            OptionField::new("network", "네트워크", OptionKind::Bool),
            OptionField::new("graph", "CPU 그래프", OptionKind::Bool),
        ]
    }
    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| {
            watch(&binding, cx);
            MonitorWidget { binding, state }
        });
        WidgetInstance::new(view)
    }
}

struct MonitorWidget {
    binding: Option<Binding>,
    state: Json,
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
        let (accent, muted, warning, danger, track) = (theme.primary, theme.muted_foreground, theme.warning, theme.danger, theme.secondary);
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
                _ => accent,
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
                    graph = Some(sparkline(&history, Some(100.0), accent, 34.0));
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
