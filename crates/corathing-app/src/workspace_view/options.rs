//! 카드 설정 창: 고른 카드 하나의 제목과 위젯 설정, 데이터소스 연결.

use corathing_sdk::live::{self, Hub, ValueKind};
use corathing_sdk::{OptionField, OptionKind, PointFilter};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, px};
use serde_json::Value as Json;

use super::WorkspaceView;
use crate::ui::Palette;

impl WorkspaceView {
    /// 카드 설정 창을 연다 (레이어 창은 닫는다).
    pub(super) fn open_options(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&id) = self.ids.get(index) else { return };
        self.sync_states(cx);
        self.options_for = Some(id);
        self.layers_open = false;
        self.selected = vec![index];
        let placement = self.ws.current_board().widgets[index].clone();
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("제목 (비우면 위젯 이름)").default_value(placement.title.clone().unwrap_or_default()));
        cx.subscribe_in(&title, window, move |this, input, event: &InputEvent, _w, cx| {
            if let InputEvent::Change = event {
                let text = input.read(cx).value().trim().to_string();
                this.set_title(id, text, cx);
            }
        })
        .detach();
        self.title_input = Some(title);
        self.option_inputs.clear();
        let fields = self.registry.find(&placement.widget).map(|f| f.options()).unwrap_or_default();
        for field in fields {
            if !matches!(field.kind, OptionKind::Text | OptionKind::Number) {
                continue;
            }
            let value = match placement.state.get(field.key) {
                Some(Json::String(s)) => s.clone(),
                Some(Json::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.label).default_value(value));
            let (key, kind) = (field.key, field.kind.clone());
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().trim().to_string();
                    let value = if text.is_empty() {
                        Json::Null
                    } else if kind == OptionKind::Number {
                        match text.parse::<f64>() {
                            Ok(n) => serde_json::json!(n),
                            Err(_) => return,
                        }
                    } else {
                        Json::String(text)
                    };
                    this.set_option(id, key, value, window, cx);
                }
            })
            .detach();
            self.option_inputs.push((field.key, input));
        }
        cx.notify();
    }

    pub(super) fn close_options(&mut self, cx: &mut Context<Self>) {
        self.options_for = None;
        self.option_inputs.clear();
        self.title_input = None;
        cx.notify();
    }

    pub(super) fn set_title(&mut self, id: u64, title: String, cx: &mut Context<Self>) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else { return };
        if self.last_option_key != Some((id, "title")) {
            self.record(cx);
            self.last_option_key = Some((id, "title"));
        }
        self.ws.current_board_mut().widgets[index].title = (!title.is_empty()).then_some(title);
        cx.notify();
    }

    /// 카드 설정 한 칸을 바꾸고 위젯을 새로 만든다.
    pub(super) fn set_option(&mut self, id: u64, key: &'static str, value: Json, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else { return };
        if self.last_option_key != Some((id, key)) {
            self.record(cx);
            self.last_option_key = Some((id, key));
        } else {
            self.sync_states(cx);
        }
        {
            let placement = &mut self.ws.current_board_mut().widgets[index];
            if !placement.state.is_object() {
                placement.state = Json::Object(Default::default());
            }
            if value.is_null() {
                if let Some(map) = placement.state.as_object_mut() {
                    map.remove(key);
                }
            } else {
                placement.state[key] = value;
            }
            // 데이터소스를 바꾸면 그 소스에 딸린 고르기(포인트·액션·목록)는 비운다.
            if key == "source"
                && let Some(map) = placement.state.as_object_mut()
            {
                for dependent in ["point", "action", "collection"] {
                    map.remove(dependent);
                }
            }
        }
        let placement = self.ws.current_board().widgets[index].clone();
        self.cards[index] = self.make_card(&placement, window, cx);
        cx.notify();
    }
}

fn section_label(text: &'static str, p: &Palette) -> AnyElement {
    div().pt_2().text_xs().text_color(p.muted).child(text).into_any_element()
}

fn note(text: &'static str, p: &Palette) -> AnyElement {
    div().text_xs().text_color(p.muted).child(text).into_any_element()
}

/// 고르기 칩. 켜지면 강조색으로 채운다.
fn chip(text: SharedString, on: bool, p: &Palette) -> Div {
    let p = *p;
    div()
        .px_2()
        .py_0p5()
        .rounded_full()
        .text_xs()
        .cursor_pointer()
        .when(on, |d| d.bg(p.accent).text_color(p.on_accent))
        .when(!on, |d| d.border_1().border_color(p.border).hover(move |d| d.bg(p.hover)))
        .child(text)
}

fn matches_filter(filter: &PointFilter, kind: ValueKind, writable: bool) -> bool {
    match filter {
        PointFilter::Any => true,
        PointFilter::Number => kind == ValueKind::Number,
        PointFilter::Boolean => kind == ValueKind::Boolean,
        PointFilter::Writable => writable,
    }
}

/// 설정 창이 보여 주는 카드의 지금 값.
struct CardOptions<'a> {
    /// 카드 번호 (자리가 아니라 `ids` 의 값).
    id: u64,
    state: &'a Json,
    /// 고른 데이터소스 id. 없으면 빈 글자.
    source: &'a str,
    hub: Option<Entity<Hub>>,
}

impl CardOptions<'_> {
    fn get(&self, key: &str) -> &str {
        self.state.get(key).and_then(Json::as_str).unwrap_or("")
    }

    /// 누르면 설정 한 칸을 `value` 로 바꾸는 칩.
    fn pick(&self, key: &'static str, value: Json, text: impl Into<SharedString>, on: bool, p: &Palette, cx: &Context<WorkspaceView>) -> AnyElement {
        let id = self.id;
        chip(text.into(), on, p)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.set_option(id, key, value.clone(), w, cx);
                }),
            )
            .into_any_element()
    }

    /// 칩으로 고르는 칸의 칩들. 글자·숫자 칸은 입력칸이라 여기로 오지 않는다.
    fn chips(&self, field: &OptionField, p: &Palette, cx: &Context<WorkspaceView>) -> Vec<AnyElement> {
        let key = field.key;
        let current = self.get(key);
        let pick_id = |id: &str, name: &str| self.pick(key, Json::from(id), name.to_string(), current == id, p, cx);
        match &field.kind {
            OptionKind::Text | OptionKind::Number => Vec::new(),
            OptionKind::Bool => {
                let on = self.state.get(key).and_then(Json::as_bool).unwrap_or(false);
                vec![self.pick(key, Json::Bool(true), "예", on, p, cx), self.pick(key, Json::Bool(false), "아니요", !on, p, cx)]
            }
            OptionKind::Choice(choices) => choices.iter().map(|(value, text)| pick_id(value, text)).collect(),
            OptionKind::Source(kinds) => self.source_chips(key, kinds, p, cx),
            OptionKind::Point(filter) => {
                let Some(hub) = &self.hub else { return vec![note("먼저 데이터소스를 고르세요", p)] };
                let points = hub.read(cx).state.points();
                let chips = points.iter().filter(|x| matches_filter(filter, x.kind, x.writable)).map(|x| pick_id(&x.id, &x.name)).collect();
                or_note(chips, "고를 수 있는 값이 없어요", p)
            }
            OptionKind::Action => {
                if self.source.is_empty() {
                    return vec![note("먼저 데이터소스를 고르세요", p)];
                }
                live::actions_of(cx, self.source).iter().map(|a| pick_id(&a.id, &a.name)).collect()
            }
            OptionKind::Collection => {
                let Some(hub) = &self.hub else { return vec![note("먼저 데이터소스를 고르세요", p)] };
                let chips = hub.read(cx).state.collections().iter().map(|c| pick_id(&c.id, &c.name)).collect();
                or_note(chips, "이 데이터소스에는 목록이 없어요", p)
            }
        }
    }

    fn source_chips(&self, key: &'static str, kinds: &[&str], p: &Palette, cx: &Context<WorkspaceView>) -> Vec<AnyElement> {
        let current = self.get(key);
        let mut chips: Vec<AnyElement> = live::list(cx)
            .into_iter()
            .filter(|(_, _, kind)| kinds.is_empty() || kinds.contains(&kind.as_str()))
            .map(|(id, name, _)| {
                let on = current == id;
                self.pick(key, Json::String(id), name, on, p, cx)
            })
            .collect();
        chips.push(self.pick(key, Json::Null, "연결 안 함", current.is_empty(), p, cx));
        let open_id = (!current.is_empty()).then(|| current.to_string());
        chips.push(
            chip("데이터소스 창 열기".into(), false, p)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        crate::sources_view::open(open_id.clone(), cx);
                    }),
                )
                .into_any_element(),
        );
        chips
    }
}

fn or_note(chips: Vec<AnyElement>, text: &'static str, p: &Palette) -> Vec<AnyElement> {
    if chips.is_empty() { vec![note(text, p)] } else { chips }
}

impl WorkspaceView {
    /// 열려 있으면 그린다. 보여 주던 카드가 지워졌으면 그리지 않는다.
    pub(super) fn options_panel(&self, p: &Palette, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let id = self.options_for?;
        let index = self.ids.iter().position(|&i| i == id)?;
        let placement = &self.ws.current_board().widgets[index];
        let factory = self.registry.find(&placement.widget);
        let kind_name = factory.map(|f| f.display_name()).unwrap_or(&placement.widget);
        let source = placement.state.get("source").and_then(Json::as_str).unwrap_or("");
        let hub = if source.is_empty() { None } else { live::hub(cx, source) };
        let card = CardOptions { id, state: &placement.state, source, hub };

        let mut body: Vec<AnyElement> = Vec::new();
        if let Some(title) = &self.title_input {
            body.push(section_label("제목", p));
            body.push(Input::new(title).small().into_any_element());
        }
        for field in factory.map(|f| f.options()).unwrap_or_default() {
            body.push(section_label(field.label, p));
            if matches!(field.kind, OptionKind::Text | OptionKind::Number) {
                let input = self.option_inputs.iter().find(|(k, _)| *k == field.key);
                body.extend(input.map(|(_, input)| Input::new(input).small().into_any_element()));
            } else {
                body.push(div().flex().flex_wrap().gap_1().children(card.chips(&field, p, cx)).into_any_element());
            }
        }

        let close = chip("닫기".into(), false, p).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                this.close_options(cx);
            }),
        );
        let panel = div()
            .id("card-options")
            .w(px(270.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .overflow_y_scroll()
            .bg(p.chrome)
            .border_l_1()
            .border_color(p.border)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(format!("카드 설정 · {kind_name}")))
                    .child(close),
            )
            .children(body);
        Some(panel)
    }
}
