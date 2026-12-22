//! 데이터소스에 붙는 위젯: 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록
//! (C# 판 ValueTile, TextInput, ActionButton, SystemMonitor, ItemList).

use corathing_sdk::live::{self, Args, Binding, Hub, Value, actions};
use corathing_sdk::{OptionField, OptionKind, PointFilter, WidgetFactory, WidgetInstance};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Hsla, MouseButton, MouseDownEvent, SharedString, Window, div, px};
use serde_json::Value as Json;

fn text(state: &Json, key: &str) -> Option<String> {
    state.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn number(state: &Json, key: &str) -> Option<f64> {
    state.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

fn flag(state: &Json, key: &str, default: bool) -> bool {
    state.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

/// 데이터소스를 지켜보며 다시 그리는 위젯을 만든다.
fn watch<T: 'static>(binding: &Option<Binding>, cx: &mut Context<T>) {
    if let Some(hub) = binding.as_ref().and_then(|b| b.hub.clone()) {
        cx.observe(&hub, |_, _, cx| cx.notify()).detach();
    }
}

/// 연결이 비었거나 데이터소스가 없을 때 보여 줄 말.
fn binding_note(binding: &Option<Binding>, need: Option<&str>, what: &str) -> Option<String> {
    match binding {
        None => Some("카드 설정(⚙)에서 데이터소스를 고르세요".into()),
        Some(b) if b.hub.is_none() => Some(b.missing_text()),
        Some(_) if need.is_none_or(str::is_empty) => Some(format!("카드 설정(⚙)에서 {what}을 고르세요")),
        _ => None,
    }
}

fn note_el(note: Option<String>, muted: Hsla) -> Option<AnyElement> {
    note.map(|n| div().text_xs().text_color(muted).child(n).into_any_element())
}

/// 이력을 막대 그래프로 그린다 (숫자가 아닌 칸은 비운다).
fn sparkline(history: &[f64], max_hint: Option<f64>, color: Hsla, height: f32) -> AnyElement {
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

// ───────────────────────────── 값 타일 ─────────────────────────────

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
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "이름 (비우면 값 이름)", OptionKind::Text),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("point", "보여 줄 값", OptionKind::Point(PointFilter::Any)),
            OptionField::new("decimals", "소수 자리 (비우면 알아서)", OptionKind::Number),
            OptionField::new("warn", "주의 기준", OptionKind::Number),
            OptionField::new("critical", "위험 기준", OptionKind::Number),
            OptionField::new("below", "기준보다 낮을 때 알리기", OptionKind::Bool),
            OptionField::new("graph", "그래프 보이기", OptionKind::Bool),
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
        let latest = self.binding.as_ref().and_then(|b| b.latest(&point, cx));
        let history = self.binding.as_ref().and_then(|b| b.hub.clone()).map(|h| h.read(cx).state.history(&point)).unwrap_or_default();
        let decimals = number(&self.state, "decimals").map(|d| d.max(0.0) as usize);
        let unit = info.as_ref().and_then(|p| p.unit.clone());
        let shown = live::format(latest.as_ref(), unit.as_deref(), decimals);
        let label: SharedString = text(&self.state, "label")
            .or_else(|| info.as_ref().map(|p| p.name.clone()))
            .unwrap_or_else(|| "값".into())
            .into();
        let lvl = latest
            .as_ref()
            .map(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| level(v, number(&self.state, "warn"), number(&self.state, "critical"), flag(&self.state, "below", false)))
            .unwrap_or(0);
        let color = match lvl {
            2 => danger,
            1 => warning,
            _ => accent,
        };
        let error = match &latest {
            Some(Value::Error(e)) => Some(e.clone()),
            _ => None,
        };
        let max_hint = info.as_ref().and_then(|p| p.max);
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .gap_1()
            .child(div().text_xs().text_color(muted).child(label))
            .child(div().text_3xl().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color).child(shown))
            .children(error.map(|e| div().text_xs().text_color(danger).child(e)))
            .children(note_el(note, muted))
            .when(flag(&self.state, "graph", true) && history.len() > 1, |d| d.child(sparkline(&history, max_hint, color, 26.0)))
    }
}

// ───────────────────────────── 글 입력 ─────────────────────────────

pub struct TextInputFactory;

impl WidgetFactory for TextInputFactory {
    fn key(&self) -> &'static str {
        "basics.text_input"
    }
    fn display_name(&self) -> &'static str {
        "글 입력"
    }
    fn default_size(&self) -> (u32, u32) {
        (300, 150)
    }
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "이름", OptionKind::Text),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("point", "바꿀 값 (Enter 로 set)", OptionKind::Point(PointFilter::Writable)),
            OptionField::new("action", "또는 시킬 일 (글은 value 인자로)", OptionKind::Action),
            OptionField::new("clear", "보낸 뒤 비우기", OptionKind::Bool),
        ]
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| TextInputWidget::new(binding, state, window, cx));
        WidgetInstance::new(view)
    }
}

struct TextInputWidget {
    binding: Option<Binding>,
    state: Json,
    input: Entity<InputState>,
    log: Vec<(bool, String)>,
}

impl TextInputWidget {
    fn new(binding: Option<Binding>, state: Json, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("입력하고 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let value = input.read(cx).value().to_string();
                if this.send(value, cx) && flag(&this.state, "clear", true) {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                cx.notify();
            }
        })
        .detach();
        watch(&binding, cx);
        Self { binding, state, input, log: Vec::new() }
    }

    fn send(&mut self, value: String, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.binding.clone() else { return false };
        let point = text(&self.state, "point");
        let action = text(&self.state, "action");
        let result = match (&point, &action) {
            (Some(p), _) => b.set(p, &value, cx),
            (None, Some(a)) => {
                let mut args = Args::new();
                args.insert(actions::VALUE.into(), value.clone());
                b.invoke(a, &args, cx)
            }
            _ => return false,
        };
        let line = if result.ok { format!("보냄: {value}") } else { result.message.clone().unwrap_or_default() };
        self.log.push((result.ok, line));
        if self.log.len() > 50 {
            self.log.remove(0);
        }
        result.ok
    }
}

impl Render for TextInputWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, muted, danger) = (theme.primary, theme.muted_foreground, theme.danger);
        let point = text(&self.state, "point");
        let target = point.clone().or_else(|| text(&self.state, "action"));
        let note = binding_note(&self.binding, target.as_deref(), "값이나 할 일");
        let current = point.as_ref().and_then(|p| {
            let b = self.binding.as_ref()?;
            let info = b.point(p, cx);
            Some(live::format(b.latest(p, cx).as_ref(), info.and_then(|i| i.unit).as_deref(), None))
        });
        let label = text(&self.state, "label")
            .or_else(|| point.as_ref().and_then(|p| self.binding.as_ref()?.point(p, cx).map(|i| i.name)))
            .unwrap_or_else(|| "글 입력".into());
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .child(div().text_color(muted).child(label))
                    .children(current.map(|c| div().text_color(accent).truncate().child(c))),
            )
            .child(Input::new(&self.input).small())
            .children(note_el(note, muted))
            .child(
                div().id("text-input-log").flex_1().overflow_y_scroll().flex().flex_col().children(
                    self.log.iter().rev().take(20).map(|(ok, line)| {
                        div().text_xs().text_color(if *ok { muted } else { danger }).child(line.clone())
                    }),
                ),
            )
    }
}

// ───────────────────────────── 실행 버튼 ─────────────────────────────

pub struct ActionFactory;

impl WidgetFactory for ActionFactory {
    fn key(&self) -> &'static str {
        "basics.action"
    }
    fn display_name(&self) -> &'static str {
        "실행 버튼"
    }
    fn default_size(&self) -> (u32, u32) {
        (220, 110)
    }
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("label", "버튼 글", OptionKind::Text),
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("action", "시킬 일", OptionKind::Action),
            OptionField::new("args_text", "인자 (point=lights, item=0 처럼 쉼표로)", OptionKind::Text),
        ]
    }
    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| {
            watch(&binding, cx);
            ActionWidget { binding, state, result: None }
        });
        WidgetInstance::new(view)
    }
}

/// `args` 객체와 `args_text` ("a=1, b=2") 를 합친다. 글이 이긴다.
pub fn action_args(state: &Json) -> Args {
    let mut args = Args::new();
    if let Some(obj) = state.get("args").and_then(|a| a.as_object()) {
        for (k, v) in obj {
            let v = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
            args.insert(k.clone(), v);
        }
    }
    if let Some(t) = state.get("args_text").and_then(|t| t.as_str()) {
        for part in t.split(',') {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                if !k.is_empty() {
                    args.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
    }
    args
}

struct ActionWidget {
    binding: Option<Binding>,
    state: Json,
    result: Option<(bool, String)>,
}

impl Render for ActionWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, on_accent, muted, danger) = (theme.primary, theme.primary_foreground, theme.muted_foreground, theme.danger);
        let action = text(&self.state, "action");
        let note = binding_note(&self.binding, action.as_deref(), "할 일");
        let action_name = action.as_ref().and_then(|a| {
            let b = self.binding.as_ref()?;
            live::actions_of(cx, &b.source).into_iter().find(|x| x.id == *a).map(|x| x.name)
        });
        let label = text(&self.state, "label").or(action_name).unwrap_or_else(|| "실행".into());
        let ready = note.is_none();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .text_sm()
                    .when(ready, |d| d.bg(accent).text_color(on_accent).cursor_pointer().hover(|d| d.opacity(0.85)))
                    .when(!ready, |d| d.border_1().border_color(muted).text_color(muted))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            let (Some(b), Some(action)) = (this.binding.clone(), text(&this.state, "action")) else { return };
                            let result = b.invoke(&action, &action_args(&this.state), cx);
                            this.result = Some((result.ok, result.message.unwrap_or_else(|| if result.ok { "했어요".into() } else { "못 했어요".into() })));
                            cx.notify();
                        }),
                    ),
            )
            .children(note_el(note, muted))
            .children(self.result.clone().map(|(ok, m)| div().text_xs().text_color(if ok { muted } else { danger }).child(m)))
    }
}

// ───────────────────────────── 시스템 모니터 ─────────────────────────────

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

// ───────────────────────────── 항목 목록 ─────────────────────────────

pub struct ItemListFactory;

impl WidgetFactory for ItemListFactory {
    fn key(&self) -> &'static str {
        "basics.item_list"
    }
    fn display_name(&self) -> &'static str {
        "항목 목록"
    }
    fn default_size(&self) -> (u32, u32) {
        (320, 220)
    }
    fn options(&self) -> Vec<OptionField> {
        vec![
            OptionField::new("source", "데이터소스", OptionKind::Source(&[])),
            OptionField::new("collection", "목록", OptionKind::Collection),
            OptionField::new("item_action", "누르면 할 일 (비우면 목록의 기본 동작)", OptionKind::Text),
            OptionField::new("edit", "추가·삭제 보이기", OptionKind::Bool),
        ]
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let binding = Binding::from_state(state, cx);
        let state = state.clone();
        let view = cx.new(|cx| ItemListWidget::new(binding, state, window, cx));
        WidgetInstance::new(view)
    }
}

struct ItemListWidget {
    binding: Option<Binding>,
    state: Json,
    input: Entity<InputState>,
    result: Option<(bool, String)>,
}

impl ItemListWidget {
    fn new(binding: Option<Binding>, state: Json, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("새 항목 이름을 입력하고 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let value = input.read(cx).value().trim().to_string();
                if !value.is_empty() && this.add(&value, cx) {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                cx.notify();
            }
        })
        .detach();
        watch(&binding, cx);
        Self { binding, state, input, result: None }
    }

    fn collection(&self, cx: &App) -> Option<live::CollectionInfo> {
        let hub = self.binding.as_ref()?.hub.clone()?;
        let s = &hub.read(cx).state;
        match text(&self.state, "collection") {
            Some(id) => s.collection(&id).cloned(),
            None => s.collections().first().cloned(),
        }
    }

    fn run(&mut self, action: &str, args: Args, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.binding.clone() else { return false };
        let result = b.invoke(action, &args, cx);
        self.result = result.message.clone().map(|m| (result.ok, m)).or((!result.ok).then(|| (false, "못 했어요".into())));
        result.ok
    }

    fn add(&mut self, title: &str, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.collection(cx) else { return false };
        let mut args = Args::new();
        args.insert(actions::COLLECTION.into(), c.id.clone());
        // 첫 글자 칸에 이름을 넣는다 (할 일은 text, 앱은 name, 변수는 id).
        if let Some(first) = c.fields.iter().find(|f| f.kind != live::ValueKind::Boolean) {
            args.insert(first.id.clone(), title.to_string());
        }
        self.run(actions::ADD, args, cx)
    }
}

impl Render for ItemListWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, muted, danger, hover) = (theme.primary, theme.muted_foreground, theme.danger, theme.secondary_hover);
        let note = binding_note(&self.binding, Some("x"), "");
        let collection = self.collection(cx);
        let items = match (&collection, self.binding.as_ref().and_then(|b| b.hub.clone())) {
            (Some(c), Some(h)) => h.read(cx).state.items(&c.id).to_vec(),
            _ => Vec::new(),
        };
        let editable = collection.as_ref().is_some_and(|c| c.editable) && flag(&self.state, "edit", true);
        let default_action =
            text(&self.state, "item_action").or_else(|| collection.as_ref().and_then(|c| c.item_actions.first().cloned()));
        let rows = items.into_iter().map(|item| {
            let (run_id, remove_id) = (item.id.clone(), item.id.clone());
            let action = default_action.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .hover(|d| d.bg(hover))
                .child(div().size(px(6.0)).rounded_full().bg(if item.active { accent } else { muted.opacity(0.4) }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(div().text_sm().truncate().child(item.title.clone()))
                        .children(item.subtitle.clone().map(|s| div().text_xs().text_color(muted).truncate().child(s)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                if let Some(action) = &action {
                                    let mut args = Args::new();
                                    args.insert(actions::ITEM.into(), run_id.clone());
                                    this.run(action, args, cx);
                                    cx.notify();
                                }
                            }),
                        ),
                )
                .when(editable, |d| {
                    d.child(div().px_1().text_color(muted).cursor_pointer().child("×").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            let mut args = Args::new();
                            args.insert(actions::ITEM.into(), remove_id.clone());
                            this.run(actions::REMOVE, args, cx);
                            cx.notify();
                        }),
                    ))
                })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .children(note_el(note, muted))
            .child(div().id("item-list").flex_1().overflow_y_scroll().children(rows))
            .children(self.result.clone().map(|(ok, m)| div().text_xs().text_color(if ok { muted } else { danger }).child(m)))
            .when(editable, |d| d.child(Input::new(&self.input).small()))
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

    #[test]
    fn action_args_merge_text_over_object() {
        let state = serde_json::json!({ "args": { "point": "a", "n": 3 }, "args_text": "point = b, item=0, junk" });
        let args = action_args(&state);
        assert_eq!(args.get("point").map(String::as_str), Some("b"));
        assert_eq!(args.get("n").map(String::as_str), Some("3"));
        assert_eq!(args.get("item").map(String::as_str), Some("0"));
        assert_eq!(args.len(), 3);
    }
}
