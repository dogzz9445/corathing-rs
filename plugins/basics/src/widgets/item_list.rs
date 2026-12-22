//! 항목 목록 위젯: 데이터소스의 목록을 보여 주고, 누르면 기본 동작을 한다 (C# 판 ItemList).

use corathing_sdk::live::{self, Args, Binding, actions};
use corathing_sdk::{OptionField, OptionKind, WidgetFactory, WidgetInstance};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, MouseDownEvent, Window, div, px};
use serde_json::Value as Json;

use super::common::{binding_note, flag, note_el, text, watch};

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
