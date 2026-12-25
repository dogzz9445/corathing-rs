//! 데이터소스 창 그리기: 왼쪽은 목록과 추가, 오른쪽은 고른 데이터소스의 설정·할 수 있는 일·항목·값.

use corathing_sdk::{Choice, Field, FieldKind, SecretShape};
use corathing_sdk::live::{self, ActionInfo, Args, CollectionInfo, Item, LiveState, Outcome, Status, ValueKind, actions};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div, px};
use serde_json::Value as Json;

use super::{ItemRow, SourcesView};
use crate::data_sources;
use crate::picks;
use crate::ui::{Palette, action_pill, chip, panel, pill};

/// 항목의 칸이 이보다 많으면 한 줄에 다 넣지 않고 칸마다 이름을 붙여 줄바꿈한다.
const MAX_FIELDS_IN_LINE: usize = 5;

fn section(title: impl Into<SharedString>, p: &Palette) -> Div {
    panel(p).gap_2().child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title.into()))
}

/// 이름표와 그 오른쪽 내용 한 줄.
fn labeled(label: impl Into<SharedString>, width: f32, content: impl IntoElement, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(px(width)).text_xs().text_color(p.muted).child(label.into()))
        .child(div().flex_1().child(content))
}

fn input(state: &Entity<InputState>) -> Input {
    Input::new(state).small()
}

/// 목록의 한 줄: 이름과 그 아래 설명.
fn list_entry(name: impl Into<SharedString>, detail: impl Into<SharedString>, on: bool, p: &Palette) -> Div {
    let p = *p;
    div()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .when(on, |d| d.bg(p.hover))
        .hover(move |d| d.bg(p.hover))
        .child(div().text_sm().when(on, |d| d.text_color(p.accent)).child(name.into()))
        .child(div().text_xs().text_color(p.muted).child(detail.into()))
}

/// 액션 id 의 보이는 이름. 데이터소스가 알려 주지 않으면 id 그대로.
fn action_name(list: &[ActionInfo], id: &str) -> String {
    list.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string())
}

/// 누르면 데이터소스에 일 하나를 시킨다.
fn run_on_press(
    cx: &Context<SourcesView>,
    source: &str,
    action: &str,
    args: Args,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let (source, action) = (source.to_string(), action.to_string());
    cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.run(&source, &action, args.clone(), cx))
}

/// 시킨 일의 결과 한 줄.
fn outcome_line(outcome: &Outcome, p: &Palette) -> Option<Div> {
    let (text, color) = match outcome.status() {
        Status::Running(note) => (note, p.muted),
        Status::Done(message) => (message?, p.accent),
        Status::Failed(problem) => (problem, p.warning),
        Status::Cancelled => return None,
    };
    Some(div().text_xs().text_color(color).child(text))
}

impl Render for SourcesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let detail = div()
            .id("source-detail")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.message.clone().map(|m| div().text_xs().text_color(p.accent).child(m)))
            .children(self.outcome.as_ref().and_then(|o| outcome_line(o, &p)))
            .children(self.detail(&p, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            .child(crate::chrome::sub_window_bar("데이터소스", None, cx))
            .child(div().flex_1().min_h_0().flex().child(self.source_list(&p, cx)).child(detail))
            .children(crate::confirm::overlay(window, &p, cx))
    }
}

impl SourcesView {
    fn source_list(&self, p: &Palette, cx: &Context<Self>) -> Stateful<Div> {
        let entries = data_sources::described(cx).into_iter().map(|(id, name, kind)| {
            let on = self.selected.as_deref() == Some(id.as_str());
            list_entry(name, kind, on, p)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select(id.clone(), w, cx)))
        });
        let toggle = div()
            .mt_2()
            .child(action_pill(if self.add_open { "닫기" } else { "＋ 데이터소스 추가" }, p.accent, p))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    this.add_open = !this.add_open;
                    cx.notify();
                }),
            );
        let registry = data_sources::registry(cx).filter(|_| self.add_open);
        let kinds = registry.iter().flat_map(|r| r.data_sources()).map(|f| {
            let key = f.key();
            list_entry(f.display_name(), f.description(), false, p)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.add_source(key, w, cx)))
        });
        div()
            .id("source-list")
            .w(px(250.0))
            .flex_none()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(p.border)
            .children(entries)
            .child(toggle)
            .children(kinds)
    }

    /// 오른쪽: 고른 데이터소스.
    fn detail(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let Some((id, hub)) = self.selected.as_deref().and_then(|id| Some((id, live::hub(cx, id)?))) else {
            let help = "왼쪽 아래 ＋ 로 데이터소스를 더하세요. 변수, 할 일, 시스템 지표, 실행 앱, 소켓, 시리얼, HTTP 장치, 지표, OBS, 네트워크 프로필, 일정, 계산, 규칙이 있어요.";
            return vec![div().text_sm().text_color(p.muted).child(help).into_any_element()];
        };
        let state = &hub.read(cx).state;
        let source_actions = live::actions_of(cx, id);
        let mut out = vec![self.config_section(id, state, p, cx).into_any_element()];
        out.extend(self.actions_section(id, &source_actions, p, cx).map(Div::into_any_element));
        for collection in state.collections().iter().filter(|c| c.editable) {
            out.push(self.items_section(id, collection, state, &source_actions, p, cx).into_any_element());
        }
        if !state.points().is_empty() {
            out.push(points_section(id, state, p, cx).into_any_element());
        }
        out
    }

    /// 이름, 설정 칸, 상태 한 줄, 지우기.
    fn config_section(&self, id: &str, state: &LiveState, p: &Palette, cx: &Context<Self>) -> Div {
        let kind_name = data_sources::described(cx).into_iter().find(|(i, _, _)| i == id).map(|(_, _, k)| k).unwrap_or_default();
        let fields = data_sources::config_fields(id, cx);
        let config = data_sources::config(id, cx);
        // 칸은 플러그인이 적은 순서대로, 칩으로 고르는 칸은 그 뒤에 모은다.
        let inputs = fields.iter().filter_map(|field| {
            if let Some((_, new)) = self.secrets.iter().find(|(f, _)| f.id == field.id) {
                return Some(self.secret_row(id, field, new, config.get(&field.id), p, cx));
            }
            let (_, state) = self.config.iter().find(|(key, _)| *key == field.id)?;
            let row = labeled(field.name.clone(), 140.0, input(state), p);
            let Some((_, found)) = self.suggested.iter().find(|(f, _)| f.id == field.id) else { return Some(row) };
            Some(div().flex().flex_col().gap_1().child(row).child(labeled("", 140.0, self.suggestion_row(field, found, state, p, cx), p)))
        });
        let choices = fields.iter().filter(|f| !f.fixed_choices().is_empty()).map(|field| {
            let current = config.get(&field.id).unwrap_or(&Json::Null);
            let chips = field.fixed_choices().into_iter().map(|(value, label)| {
                let on = *current == value || (value == Json::Bool(false) && current.is_null());
                let (id, field) = (id.to_string(), field.clone());
                pill(label, on, p.border, p).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                        data_sources::set_config_value(&id, &field, value.clone(), cx);
                        cx.notify();
                    }),
                )
            });
            labeled(field.name.clone(), 140.0, div().flex().flex_wrap().gap_1().children(chips), p)
        });
        let remove = action_pill("이 데이터소스 지우기", p.danger, p)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.remove_source(w, cx)));
        section(format!("{kind_name} · {id}"), p)
            .children(self.name.as_ref().map(|name| labeled("이름", 60.0, input(name), p)))
            .children(inputs)
            .children(choices)
            .children(self.stopped_row(id, p, cx))
            .children(state.link().trouble().map(str::to_string).into_iter().chain(state.status.clone()).map(|text| div().text_xs().text_color(p.warning).child(text)))
            .child(div().flex().justify_end().child(remove))
    }

    /// 입력칸 아래의 고를 것과 "다시 찾기".
    fn suggestion_row(&self, field: &Field, found: &[Choice], state: &Entity<InputState>, p: &Palette, cx: &Context<Self>) -> Div {
        let typed = state.read(cx).value();
        let chips = found.iter().map(|choice| {
            let (field, choice) = (field.clone(), choice.clone());
            pill(choice.name.clone(), typed.trim() == choice.value, p.border, p).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| this.pick_suggested(&field, &choice, window, cx)),
            )
        });
        let nothing = found.is_empty().then(|| div().text_xs().text_color(p.muted).child("찾은 것이 없어요. 위에 직접 적어도 돼요"));
        let key = field.id.clone();
        let again = action_pill("다시 찾기", p.accent, p)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.find_again(&key, cx)));
        div().flex().flex_wrap().items_center().gap_1().children(chips).children(nothing).child(again)
    }

    /// 오류로 멈춘 데이터소스를 다시 켜는 버튼. 까닭은 바로 아래 상태 줄에 나온다.
    fn stopped_row(&self, id: &str, p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let source = id.to_string();
        data_sources::is_stopped(id, cx).then(|| {
            let button = action_pill("다시 켜기", p.accent, p).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                    data_sources::restart(&source, cx);
                    cx.notify();
                }),
            );
            div().flex().child(button)
        })
    }

    /// 비밀 값 한 칸: 저장된 값은 알아볼 만큼만 보이고, 새로 적거나 지울 수 있다.
    fn secret_row(&self, id: &str, field: &Field, new: &Entity<InputState>, value: Option<&Json>, p: &Palette, cx: &Context<Self>) -> Div {
        let FieldKind::Secret { shape } = field.kind else { return div() };
        let locked = data_sources::is_locked(id, field, cx);
        let shown = value.map(|v| shape.shown(v)).unwrap_or_default();
        let many = shape == SecretShape::Addresses;
        let typing = many || locked || shown.is_empty() || self.replacing.as_deref() == Some(&field.id);
        let set = |label: &'static str, value: Json| {
            let (id, field) = (id.to_string(), field.clone());
            pill(label, false, p.border, p)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.set_secret(&id, &field, value.clone(), cx)))
        };
        let without = |index: usize| {
            let mut rest = value.and_then(Json::as_array).cloned().unwrap_or_default();
            rest.remove(index);
            Json::Array(rest)
        };
        let replace = |field: &Field| {
            let field = field.id.clone();
            pill("바꾸기", false, p.border, p).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    this.replacing = Some(field.clone());
                    cx.notify();
                }),
            )
        };
        let rows = shown.into_iter().enumerate().map(|(i, text)| {
            let row = div().flex().items_center().gap_2().child(div().flex_1().min_w_0().truncate().text_sm().child(text));
            if many { row.child(set("지우기", without(i))) } else { row.child(replace(field)).child(set("지우기", Json::Null)) }
        });
        let warning = locked.then(|| {
            let text = div().flex_1().text_xs().text_color(p.warning).child("이 PC 에서는 저장된 값을 열 수 없어요. 다시 적어 주세요.");
            div().flex().items_center().gap_2().child(text).child(set("지우기", Json::Null))
        });
        let content = div().flex().flex_col().gap_1().children(rows).children(warning).when(typing, |d| d.child(input(new)));
        labeled(field.name.clone(), 140.0, content, p)
    }

    /// 할 수 있는 일: 인자가 없는 것은 버튼, 값 하나를 받는 것은 입력칸, 나머지는 누르면 칸이 펼쳐지는 버튼.
    /// 항목을 더하고 고치고 지우는 일은 아래 항목 목록에서 한다.
    fn actions_section(&self, id: &str, source_actions: &[ActionInfo], p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let buttons: Vec<Div> = source_actions
            .iter()
            .filter(|a| a.params.is_empty())
            .map(|a| action_pill(a.name.clone(), p.accent, p).on_mouse_down(MouseButton::Left, run_on_press(cx, id, &a.id, Args::new())))
            .collect();
        let open = self.action_form.as_ref().map(|(id, _)| id.as_str());
        let forms: Vec<Div> = source_actions
            .iter()
            .filter(|a| !a.params.is_empty() && !a.takes_one_value() && ![actions::ADD, actions::UPDATE, actions::REMOVE].contains(&a.id.as_str()))
            .map(|a| {
                let (id, action) = (id.to_string(), a.clone());
                pill(format!("{} …", a.name), open == Some(&a.id), p.accent, p)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.toggle_action(&id, &action, w, cx)))
            })
            .collect();
        if buttons.is_empty() && forms.is_empty() && self.action_inputs.is_empty() {
            return None;
        }
        let inputs = self.action_inputs.iter().map(|(action, state)| labeled(action_name(source_actions, action), 140.0, input(state), p));
        let opened = self.action_form.as_ref().map(|(action, form)| {
            let (source, action, form_of) = (id.to_string(), action.clone(), form.clone());
            let run = action_pill("하기", p.accent, p).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    let args = form_of.read(cx).args();
                    this.run(&source, &action, args, cx);
                }),
            );
            let form = form.clone();
            div().flex().flex_col().gap_2().p_3().rounded_md().border_1().border_color(p.border).child(form).child(div().flex().justify_end().child(run))
        });
        Some(section("할 수 있는 일", p).child(div().flex().flex_wrap().gap_2().children(buttons).children(forms)).children(opened).children(inputs))
    }

    /// 고칠 수 있는 항목 목록 하나.
    fn items_section(
        &self,
        id: &str,
        collection: &CollectionInfo,
        state: &LiveState,
        source_actions: &[ActionInfo],
        p: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let items = state.items(&collection.id);
        let wide = collection.fields.len() > MAX_FIELDS_IN_LINE;
        let header = (!wide).then(|| {
            let names = collection.fields.iter().map(|f| div().flex_1().text_xs().text_color(p.muted).child(f.name.clone()));
            div().flex().gap_2().children(names).child(div().w(px(60.0)))
        });
        let rows = self.rows.iter().filter(|r| r.collection == collection.id).map(|row| {
            let item = items.iter().find(|i| i.id == row.item);
            self.item_row(id, collection, row, item, source_actions, p, cx)
        });
        let new_item = live::args(&[(actions::COLLECTION, &collection.id), ("text", "새 할 일"), ("name", live::NEW_ITEM_NAME)]);
        let add = action_pill(format!("＋ {} 추가", collection.name), p.accent, p)
            .on_mouse_down(MouseButton::Left, run_on_press(cx, id, actions::ADD, new_item));
        section(format!("{} ({}개)", collection.name, items.len()), p).children(header).children(rows).child(div().child(add))
    }

    #[allow(clippy::too_many_arguments)]
    fn item_row(
        &self,
        id: &str,
        collection: &CollectionInfo,
        row: &ItemRow,
        item: Option<&Item>,
        source_actions: &[ActionInfo],
        p: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let wide = collection.fields.len() > MAX_FIELDS_IN_LINE;
        let cell = |content: AnyElement, name: &str| {
            if wide {
                let name = div().text_xs().text_color(p.muted).child(name.to_string());
                div().w(px(150.0)).flex().flex_col().gap_0p5().child(name).child(content)
            } else {
                div().flex_1().child(content)
            }
        };
        let mut line = div()
            .flex()
            .items_center()
            .gap_2()
            .when(wide, |d| d.flex_wrap())
            .when(item.is_some_and(|i| i.active), |d| d.child(div().text_xs().text_color(p.accent).child("●")));
        for field in &collection.fields {
            if field.kind == FieldKind::Boolean {
                let on = item.and_then(|i| i.fields.get(&field.id)).is_some_and(|v| v == "true");
                let args = live::args(&[(actions::COLLECTION, &collection.id), (actions::ITEM, &row.item), (&field.id, if on { "false" } else { "true" })]);
                let chip = pill(if on { "예" } else { "아니요" }, on, p.border, p)
                    .on_mouse_down(MouseButton::Left, run_on_press(cx, id, actions::UPDATE, args));
                line = line.child(cell(div().flex().child(chip).into_any_element(), &field.name));
            } else if picks::is_picked(field) {
                let pick = self.pick_button(collection, row, item, field, p, cx);
                line = line.child(cell(div().flex().child(pick).into_any_element(), &field.name));
            } else if let Some(typed) = row.inputs.iter().find(|i| i.field == field.id) {
                line = line.child(cell(input(&typed.input).into_any_element(), &field.name));
            }
        }
        let this_item = || live::args(&[(actions::COLLECTION, &collection.id), (actions::ITEM, &row.item)]);
        let buttons = collection.item_actions.iter().map(|action| {
            action_pill(action_name(source_actions, action), p.accent, p)
                .on_mouse_down(MouseButton::Left, run_on_press(cx, id, action, this_item()))
        });
        let remove = pill("지우기", false, p.border, p).on_mouse_down(MouseButton::Left, run_on_press(cx, id, actions::REMOVE, this_item()));
        let line = line.children(buttons).child(div().w(px(60.0)).flex().justify_end().child(remove));
        let open = self.picking.as_ref().filter(|(c, i, _)| *c == collection.id && *i == row.item);
        let picking = open.and_then(|(_, _, open)| collection.fields.iter().find(|f| f.id == *open));
        let args = row.args.as_ref().map(|args| div().p_2().rounded_md().border_1().border_color(p.border).child(args.form.clone()));
        // 고를 것과 인자 칸까지가 항목 하나다.
        let whole = div().flex().flex_col().gap_2().when(wide, |d| d.pb_2().border_b_1().border_color(p.border));
        whole.child(line).children(picking.map(|field| self.pick_list(id, collection, row, item, field, p, cx))).children(args)
    }

    /// 항목의 고르는 칸: 지금 고른 것의 이름. 누르면 고를 것들이 줄 아래에 펼쳐진다.
    fn pick_button(&self, collection: &CollectionInfo, row: &ItemRow, item: Option<&Item>, field: &Field, p: &Palette, cx: &Context<Self>) -> Div {
        let value = |key: &str| item.and_then(|i| i.fields.get(key)).cloned().unwrap_or_default();
        let now = value(&field.id);
        let name = picks::choices(field, &collection.fields, &value, cx).into_iter().flatten().find(|(id, _)| *id == now).map(|(_, name)| name);
        let (text, color) = match name {
            Some(name) => (name, p.foreground),
            None if now.is_empty() => ("고르기".into(), p.muted),
            None => (format!("찾을 수 없음: {now}"), p.warning),
        };
        let (collection, item, field) = (collection.id.clone(), row.item.clone(), field.id.clone());
        pill(format!("{text} ▾"), false, p.border, p)
            .text_color(color)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.toggle_picking(&collection, &item, &field, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn pick_list(&self, id: &str, collection: &CollectionInfo, row: &ItemRow, item: Option<&Item>, field: &Field, p: &Palette, cx: &Context<Self>) -> Div {
        let value = |key: &str| item.and_then(|i| i.fields.get(key)).cloned().unwrap_or_default();
        let now = value(&field.id);
        let note = |text: &str| div().text_xs().text_color(p.muted).child(text.to_string());
        let list = div().flex().flex_wrap().items_center().gap_1().p_2().rounded_md().border_1().border_color(p.border).child(note(&field.name));
        let Some(mut choices) = picks::choices(field, &collection.fields, &value, cx) else { return list.child(note("먼저 데이터소스를 고르세요")) };
        if matches!(field.kind, FieldKind::Source { .. }) {
            // 자기 값을 다시 쓰면 끝없이 돈다.
            choices.retain(|(source, _)| source != id);
        }
        if choices.is_empty() {
            return list.child(note("고를 것이 없어요"));
        }
        list.children(choices.into_iter().map(|(value, name)| {
            let (source, collection, item, field) = (id.to_string(), collection.clone(), row.item.clone(), field.id.clone());
            chip(name, value == now, p)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.pick(&source, &collection, &item, &field, &value, cx)))
        }))
    }
}

/// 지금 값. 바꿀 수 있는 참거짓은 뒤집을 수 있다.
fn points_section(id: &str, state: &LiveState, p: &Palette, cx: &Context<SourcesView>) -> Div {
    let rows = state.points().iter().map(|point| {
        let value = live::format(state.latest(&point.id), point.unit.as_deref(), None);
        let stale = live::stale_note(state, &point.id);
        let color = if stale.is_some() { p.muted } else { p.accent };
        let change = if point.writable && point.kind == ValueKind::Boolean {
            let args = live::args(&[(actions::POINT, &point.id)]);
            div().child(
                action_pill("뒤집기", p.accent, p).on_mouse_down(MouseButton::Left, run_on_press(cx, id, actions::TOGGLE, args)),
            )
        } else {
            div().text_color(p.muted).child(if point.writable { "바꿀 수 있음" } else { "" })
        };
        div()
            .flex()
            .gap_2()
            .text_xs()
            .child(div().w(px(150.0)).text_color(p.muted).child(point.id.clone()))
            .child(div().flex_1().child(point.name.clone()))
            .child(div().w(px(120.0)).text_color(color).child(value).children(stale.map(|note| div().text_color(p.muted).child(note))))
            .child(change.w(px(80.0)))
    });
    section("값 (위젯이 읽는 포인트)", p).children(rows)
}
