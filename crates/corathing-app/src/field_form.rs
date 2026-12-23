//! 할 일의 인자를 적는 입력칸 묶음. 카드 설정의 실행 버튼과 데이터소스 창이 같이 쓴다.
//!
//! 칸은 할 일이 내놓은 [`Field`] 를 따른다. 값·항목은 그 데이터소스에 지금 있는 것 가운데 고르고,
//! 새 값은 고른 값의 종류(참거짓, 정해진 값, 숫자, 글자)에 맞는 칸이 나온다.

use corathing_sdk::live::{self, Args, PointInfo, Value, ValueKind};
use corathing_sdk::{Field, FieldKind};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, EventEmitter, MouseButton, MouseDownEvent, SharedString, Window, div};
use serde_json::{Map, Value as Json};

use crate::ui::{Palette, chip};

/// 칸을 고쳤다.
pub struct Changed;

pub struct FieldForm {
    source: String,
    fields: Vec<Field>,
    values: Map<String, Json>,
    inputs: Vec<(String, Entity<InputState>)>,
    problem: Option<SharedString>,
}

impl EventEmitter<Changed> for FieldForm {}

/// 칸 하나를 어떻게 보일지.
enum Control {
    /// 쳐서 넣는다. 설명은 숫자의 범위를 본다.
    Typed(Field),
    /// (값, 보이는 이름) 중 고른다.
    Pick(Vec<(Json, String)>),
    /// 다른 칸을 먼저 골라야 한다.
    Wait,
}

impl FieldForm {
    /// `values` 는 저장된 인자(JSON 객체). 모르는 이름의 값도 잃지 않고 그대로 둔다.
    pub fn new(source: String, fields: Vec<Field>, values: &Json, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { source, fields, values: values.as_object().cloned().unwrap_or_default(), inputs: Vec::new(), problem: None };
        this.build_inputs(window, cx);
        if let Some(hub) = live::hub(cx, &this.source) {
            cx.observe(&hub, |_, _, cx| cx.notify()).detach();
        }
        this
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn json(&self) -> Json {
        Json::Object(self.values.clone())
    }

    pub fn args(&self) -> Args {
        live::args_from_json(&self.json())
    }

    fn text_of(&self, id: &str) -> String {
        self.values.get(id).map(|v| Value::from_json(v).to_arg()).unwrap_or_default()
    }

    /// 칸 `point` 에서 고른 값의 설명.
    fn picked_point(&self, point: &str, cx: &App) -> Option<PointInfo> {
        live::hub(cx, &self.source)?.read(cx).state.point(&self.text_of(point)).cloned()
    }

    fn control(&self, field: &Field, cx: &App) -> Control {
        let named = |id: &str, name: &str| (Json::from(id), name.to_string());
        let hub = live::hub(cx, &self.source);
        let state = hub.as_ref().map(|h| &h.read(cx).state);
        match &field.kind {
            FieldKind::Boolean | FieldKind::Choice { .. } => Control::Pick(field.fixed_choices()),
            // 인자로 고르는 값은 바꿀 값이라 읽기만 하는 것은 뺀다.
            FieldKind::Point { filter, .. } => {
                let points = state.map(|s| s.points()).unwrap_or_default();
                Control::Pick(points.iter().filter(|p| filter.accepts(p.kind, p.writable) && p.writable).map(|p| named(&p.id, &p.name)).collect())
            }
            FieldKind::Item { collection } => {
                Control::Pick(state.map(|s| s.items(collection)).unwrap_or_default().iter().map(|i| named(&i.id, &i.title)).collect())
            }
            FieldKind::ValueOf { point } => match self.picked_point(point, cx) {
                Some(p) if !p.choices.is_empty() => Control::Pick(p.choices.iter().map(|c| named(&c.value, &c.name)).collect()),
                Some(p) if p.kind == ValueKind::Boolean => Control::Pick(vec![(Json::Bool(true), "켬".into()), (Json::Bool(false), "끔".into())]),
                Some(p) if p.kind == ValueKind::Number => {
                    let mut typed = Field::number(&field.id, &field.name);
                    typed.kind = FieldKind::Number { min: p.min, max: p.max };
                    if let (Some(min), Some(max)) = (p.min, p.max) {
                        typed = typed.hint(&format!("{min} ~ {max}"));
                    }
                    Control::Typed(typed)
                }
                None => Control::Wait,
                _ => Control::Typed(Field::text(&field.id, &field.name)),
            },
            _ => Control::Typed(field.clone()),
        }
    }

    fn build_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inputs.clear();
        for field in self.fields.clone() {
            let Control::Typed(typed) = self.control(&field, cx) else { continue };
            let hint = typed.hint.clone().unwrap_or_default();
            let text = self.text_of(&typed.id);
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text));
            let id = typed.id.clone();
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                let InputEvent::Change = event else { return };
                let text = input.read(cx).value().to_string();
                let Some(value) = typed.parse(&text) else {
                    this.problem = Some(format!("{}: 숫자로 적어 주세요", typed.name).into());
                    return cx.notify();
                };
                this.problem = typed.check(&value).err().map(Into::into);
                if this.problem.is_none() {
                    this.put(&typed.id, if value == "" { Json::Null } else { value }, cx);
                }
                cx.notify();
            })
            .detach();
            self.inputs.push((id, input));
        }
    }

    /// 비운 칸은 뺀다.
    fn put(&mut self, id: &str, value: Json, cx: &mut Context<Self>) {
        if value.is_null() {
            self.values.remove(id);
        } else {
            self.values.insert(id.to_string(), value);
        }
        cx.emit(Changed);
    }

    fn pick(&mut self, id: &str, value: Json, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        // 고른 값이 바뀌면 거기에 넣을 새 값은 더 맞지 않는다.
        let followers: Vec<String> = self.fields.iter().filter(|f| f.follows() == Some(id)).map(|f| f.id.clone()).collect();
        for follower in &followers {
            self.values.remove(follower);
        }
        self.put(id, value, cx);
        if !followers.is_empty() {
            self.build_inputs(window, cx);
        }
        cx.notify();
    }
}

impl Render for FieldForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let rows: Vec<Div> = self
            .fields
            .iter()
            .map(|field| {
                let content = match self.control(field, cx) {
                    Control::Typed(_) => {
                        let input = self.inputs.iter().find(|(id, _)| *id == field.id);
                        div().children(input.map(|(_, input)| Input::new(input).small()))
                    }
                    Control::Wait => div().text_xs().text_color(p.muted).child("바꿀 값을 먼저 고르세요"),
                    Control::Pick(choices) if choices.is_empty() => div().text_xs().text_color(p.muted).child("고를 것이 없어요"),
                    Control::Pick(choices) => {
                        let now = self.values.get(&field.id).map(|_| self.text_of(&field.id));
                        div().flex().flex_wrap().gap_1().children(choices.into_iter().map(|(value, name)| {
                            let on = now.as_ref().is_some_and(|now| *now == Value::from_json(&value).to_arg());
                            let id = field.id.clone();
                            chip(name, on, &p).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                                    cx.stop_propagation();
                                    // 고른 것을 다시 누르면 비운다.
                                    this.pick(&id, if on { Json::Null } else { value.clone() }, w, cx);
                                }),
                            )
                        }))
                    }
                };
                div().flex().flex_col().gap_1().child(div().text_xs().text_color(p.muted).child(field.name.clone())).child(content)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(rows)
            .children(self.problem.clone().map(|text| div().text_xs().text_color(p.warning).child(text)))
    }
}
