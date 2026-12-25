//! 카드 설정 창: 고른 카드 하나의 제목과 위젯 설정, 데이터소스 연결.

use corathing_sdk::corathing_core::field::SOURCE;
use corathing_sdk::live;
use corathing_sdk::{Field, FieldKind};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, px};
use serde_json::Value as Json;

use super::{Card, WorkspaceView};
use crate::field_form::{Changed, FieldForm};
use crate::picks::{self, Pick};
use crate::ui::{Palette, chip};

impl WorkspaceView {
    /// 카드 설정 창을 연다 (레이어 창은 닫는다).
    pub(super) fn open_options(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.slots.get(index).map(|s| s.id) else { return };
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
            if !field.is_typed() {
                continue;
            }
            let text = field.to_text(placement.state.get(&field.id));
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.name.clone()).default_value(text));
            let key = field.id.clone();
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    // 비운 칸은 상태에서 뺀다.
                    let Some(value) = field.parse(&input.read(cx).value()) else { return };
                    let value = if value == "" { Json::Null } else { value };
                    this.set_option(id, &field.id, value, window, cx);
                }
            })
            .detach();
            self.option_inputs.push((key, input));
        }
        self.build_args_form(id, window, cx);
        cx.notify();
    }

    /// 고른 일의 인자를 적는 칸을 만든다. 일이나 데이터소스가 바뀌면 다시 만든다.
    fn build_args_form(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.args_form = None;
        let Some(index) = self.index_of(id) else { return };
        let placement = &self.ws.current_board().widgets[index];
        let fields = self.registry.find(&placement.widget).map(|f| f.options()).unwrap_or_default();
        let text = |key: &str| placement.state.get(key).and_then(Json::as_str).unwrap_or("").to_string();
        let Some((field, action)) = fields.iter().find_map(|f| match &f.kind {
            FieldKind::Args { action } => Some((f.id.clone(), action.clone())),
            _ => None,
        }) else {
            return;
        };
        let source = fields.iter().find(|f| f.id == action).and_then(|f| f.follows()).map(text).unwrap_or_default();
        let picked = text(&action);
        let Some(info) = live::actions_of(cx, &source).into_iter().find(|a| a.id == picked) else { return };
        let values = placement.state.get(&field).cloned().unwrap_or_default();
        let form = cx.new(|cx| FieldForm::new(source, info.params, &values, window, cx));
        cx.subscribe_in(&form, window, move |this, form, _: &Changed, window, cx| {
            let values = form.read(cx).json();
            this.set_option(id, &field, values, window, cx);
        })
        .detach();
        self.args_form = Some(form);
    }

    pub(super) fn close_options(&mut self, cx: &mut Context<Self>) {
        self.options_for = None;
        self.option_inputs.clear();
        self.args_form = None;
        self.title_input = None;
        cx.notify();
    }

    pub(super) fn set_title(&mut self, id: u64, title: String, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else { return };
        if !self.is_last_option(id, "title") {
            self.record(cx);
            self.last_option_key = Some((id, "title".into()));
        }
        self.ws.current_board_mut().widgets[index].title = (!title.is_empty()).then_some(title);
        cx.notify();
    }

    /// 바로 앞에 고친 칸과 같은 칸인가.
    fn is_last_option(&self, id: u64, key: &str) -> bool {
        self.last_option_key.as_ref().is_some_and(|(last, k)| *last == id && k == key)
    }

    /// 카드 설정 한 칸을 바꾸고 위젯에 알린다.
    pub(super) fn set_option(&mut self, id: u64, key: &str, value: Json, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else { return };
        if !self.is_last_option(id, key) {
            self.record(cx);
            self.last_option_key = Some((id, key.to_string()));
        } else {
            self.sync_states(cx);
        }
        let widget = &self.ws.current_board().widgets[index].widget;
        let fields = self.registry.find(widget).map(|f| f.options()).unwrap_or_default();
        let followers = all_followers(&fields, key);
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
            // 데이터소스를 바꾸면 그 소스에 딸린 고르기(포인트·액션·목록)는 비우고, 액션을 비우면 그 인자도 비운다.
            if let Some(map) = placement.state.as_object_mut() {
                for follower in &followers {
                    map.remove(follower);
                }
            }
        }
        if !followers.is_empty() && self.options_for == Some(id) {
            self.build_args_form(id, window, cx);
        }
        let placement = self.ws.current_board().widgets[index].clone();
        let mut card = std::mem::replace(&mut self.slots[index].card, Card::Missing { key: "".into(), why: None });
        self.renew_card(&mut card, &placement, window, cx);
        self.slots[index].card = card;
        cx.notify();
    }
}

/// 둘째 이후의 데이터소스를 아직 고르지 않아 숨겨 둘 칸인가. 첫째([`SOURCE`])를 따르는 칸은 늘 보인다.
fn waits_for_source(field: &Field, fields: &[Field], is_empty: &dyn Fn(&str) -> bool) -> bool {
    let is_source = |id: &str| fields.iter().any(|f| f.id == id && matches!(f.kind, FieldKind::Source { .. }));
    field.follows().is_some_and(|leader| leader != SOURCE && is_source(leader) && is_empty(leader))
}

/// `key` 칸을 따르는 칸들과, 그 칸들을 따르는 칸들.
fn all_followers(fields: &[Field], key: &str) -> Vec<String> {
    let mut found = vec![key.to_string()];
    let mut next = 0;
    while next < found.len() {
        let leader = found[next].clone();
        let more = fields.iter().filter(|f| f.follows() == Some(&leader) && !found.contains(&f.id)).map(|f| f.id.clone());
        let more: Vec<String> = more.collect();
        found.extend(more);
        next += 1;
    }
    found.split_off(1)
}

fn section_label(text: impl Into<SharedString>, p: &Palette) -> AnyElement {
    div().pt_2().text_xs().text_color(p.muted).child(text.into()).into_any_element()
}

fn note(text: &'static str, p: &Palette) -> AnyElement {
    div().text_xs().text_color(p.muted).child(text).into_any_element()
}

/// 설정 창이 보여 주는 카드의 지금 값.
struct CardOptions<'a> {
    /// 카드 번호 (자리가 아니라 `Slot::id`).
    id: u64,
    state: &'a Json,
    /// 위젯을 새로 만들 때의 상태. 고른 적 없는 칸은 이 값으로 보인다.
    defaults: &'a Json,
    /// 카드의 설정 칸 모두.
    fields: &'a [Field],
}

impl CardOptions<'_> {
    fn get(&self, key: &str) -> &str {
        self.state.get(key).and_then(Json::as_str).unwrap_or("")
    }

    /// 고르기 칸에서 `value` 가 지금 고른 것인가. 고른 적이 없으면 처음 값으로 본다.
    fn is_picked(&self, key: &str, value: &Json) -> bool {
        let now = self.state.get(key).or_else(|| self.defaults.get(key)).unwrap_or(&Json::Null);
        now == value || (*value == Json::Bool(false) && *now != Json::Bool(true))
    }

    /// 누르면 설정 한 칸을 `value` 로 바꾸는 칩.
    fn pick(&self, key: &str, value: Json, text: impl Into<SharedString>, on: bool, p: &Palette, cx: &Context<WorkspaceView>) -> AnyElement {
        let (id, key) = (self.id, key.to_string());
        chip(text.into(), on, p)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.set_option(id, &key, value.clone(), w, cx);
                }),
            )
            .into_any_element()
    }

    /// 칩으로 고르는 칸의 칩들. 글자·숫자 칸은 입력칸이라 여기로 오지 않는다.
    fn chips(&self, field: &Field, p: &Palette, cx: &Context<WorkspaceView>) -> Vec<AnyElement> {
        let key = field.id.as_str();
        match &field.kind {
            FieldKind::Boolean | FieldKind::Choice { .. } => {
                field.fixed_choices().into_iter().map(|(value, name)| self.pick(key, value.clone(), name, self.is_picked(key, &value), p, cx)).collect()
            }
            FieldKind::Source { .. } => self.source_chips(field, p, cx),
            FieldKind::Point { .. } => self.picked_chips(field, "고를 수 있는 값이 없어요", p, cx),
            FieldKind::Action { .. } => self.picked_chips(field, "이 데이터소스에 시킬 일이 없어요", p, cx),
            FieldKind::Collection { .. } => self.picked_chips(field, "이 데이터소스에는 목록이 없어요", p, cx),
            // 글자·숫자는 입력칸이고, 비밀 값은 데이터소스 설정에만, 인자는 따로 그리고, 항목과 새 값은 할 일의 인자에만 쓴다.
            FieldKind::Secret { .. } | FieldKind::Args { .. } => Vec::new(),
            FieldKind::Text | FieldKind::Number { .. } | FieldKind::Item { .. } | FieldKind::ValueOf { .. } => Vec::new(),
        }
    }

    fn choices(&self, field: &Field, cx: &App) -> Option<Vec<Pick>> {
        picks::choices(field, self.fields, &|key| self.get(key).to_string(), cx)
    }

    /// 고른 데이터소스 안에서 고르는 칩. 고를 것이 없으면 `none` 을 보인다.
    fn picked_chips(&self, field: &Field, none: &'static str, p: &Palette, cx: &Context<WorkspaceView>) -> Vec<AnyElement> {
        let Some(choices) = self.choices(field, cx) else { return vec![note("먼저 데이터소스를 고르세요", p)] };
        let current = self.get(&field.id);
        let chips = choices.into_iter().map(|(id, name)| self.pick(&field.id, Json::from(id.as_str()), name, current == id, p, cx)).collect();
        or_note(chips, none, p)
    }

    fn source_chips(&self, field: &Field, p: &Palette, cx: &Context<WorkspaceView>) -> Vec<AnyElement> {
        let key = field.id.as_str();
        let current = self.get(key);
        let choices = self.choices(field, cx).unwrap_or_default();
        let mut chips: Vec<AnyElement> = choices.into_iter().map(|(id, name)| self.pick(key, Json::from(id.as_str()), name, current == id, p, cx)).collect();
        chips.push(self.pick(key, Json::Null, "연결 안 함", current.is_empty(), p, cx));
        // 둘째부터는 비워 둘 때가 많아서 고른 뒤에만 보인다.
        if key != SOURCE && current.is_empty() {
            return chips;
        }
        let open_id = (!current.is_empty()).then(|| current.to_string());
        chips.push(
            chip("데이터소스 창 열기", false, p)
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
        let index = self.index_of(id)?;
        let placement = &self.ws.current_board().widgets[index];
        let factory = self.registry.find(&placement.widget);
        let kind_name = factory.map(|f| f.display_name()).unwrap_or(&placement.widget);
        let fields = factory.map(|f| f.options()).unwrap_or_default();
        let defaults = factory.map(|f| f.default_state()).unwrap_or_default();
        let card = CardOptions { id, state: &placement.state, defaults: &defaults, fields: &fields };

        let mut body: Vec<AnyElement> = Vec::new();
        if let Some(title) = &self.title_input {
            body.push(section_label("제목", p));
            body.push(Input::new(title).small().into_any_element());
        }
        for field in &fields {
            if waits_for_source(field, &fields, &|key| card.get(key).is_empty()) {
                continue;
            }
            if let FieldKind::Args { .. } = field.kind {
                body.extend(self.args_form.clone().filter(|f| !f.read(cx).is_empty()).map(|f| div().pt_2().child(f).into_any_element()));
                continue;
            }
            body.push(section_label(field.name.clone(), p));
            if field.is_typed() {
                let input = self.option_inputs.iter().find(|(k, _)| *k == field.id);
                body.extend(input.map(|(_, input)| Input::new(input).small().into_any_element()));
            } else {
                body.push(div().flex().flex_wrap().gap_1().children(card.chips(field, p, cx)).into_any_element());
            }
        }

        let close = chip("닫기", false, p).on_mouse_down(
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

#[cfg(test)]
mod tests {
    use super::*;
    use corathing_sdk::PointFilter;
    use serde_json::json;

    #[test]
    fn changing_the_source_clears_everything_below_it() {
        let fields = [
            Field::source("데이터소스", &[]),
            Field::action("action", "일"),
            Field::args("args", "인자", "action"),
            Field::point("point", "값", PointFilter::Any),
            Field::text("label", "이름"),
        ];
        assert_eq!(all_followers(&fields, "source"), ["action", "point", "args"]);
        assert_eq!(all_followers(&fields, "action"), ["args"]);
        assert!(all_followers(&fields, "label").is_empty());
    }

    #[test]
    fn a_second_source_is_on_its_own() {
        let fields = [
            Field::source("데이터소스", &[]),
            Field::point("point", "값", PointFilter::Any),
            Field::source("둘째 데이터소스", &[]).named("source2"),
            Field::point("point2", "둘째 값", PointFilter::Any).of("source2"),
        ];
        assert_eq!(all_followers(&fields, "source"), ["point"]);
        assert_eq!(all_followers(&fields, "source2"), ["point2"]);
        let hidden = |picked: &[&str]| fields.iter().filter(|f| waits_for_source(f, &fields, &|key| !picked.contains(&key))).map(|f| f.id.as_str()).collect::<Vec<_>>();
        assert_eq!(hidden(&[]), ["point2"]);
        assert!(hidden(&["source2"]).is_empty());
    }

    #[test]
    fn a_switch_nobody_touched_shows_how_it_starts() {
        let (yes, no) = (Json::Bool(true), Json::Bool(false));
        let defaults = json!({ "graph": true, "below": false });
        let shown = |state: Json| {
            let card = CardOptions { id: 1, state: &state, defaults: &defaults, fields: &[] };
            ["graph", "below", "unknown"].map(|key| (card.is_picked(key, &yes), card.is_picked(key, &no)))
        };
        let (on, off) = ((true, false), (false, true));
        assert_eq!(shown(Json::Null), [on, off, off]);
        assert_eq!(shown(json!({ "graph": false, "below": true })), [off, on, off]);
    }
}
