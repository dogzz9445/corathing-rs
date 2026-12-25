//! 할 일 위젯: 입력칸에서 Enter 로 추가, 체크로 완료, × 로 삭제.
//! "할 일 목록" 데이터소스에 붙이면 여러 위젯이 같은 목록을 본다. 붙이지 않으면 카드 안에 따로 저장한다.

use corathing_sdk::corathing_core::todos;
use corathing_sdk::live::{self, Binding, Outcome, actions};
use corathing_sdk::{Field, WidgetFactory, WidgetInstance};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, MouseDownEvent, SharedString, Subscription, Window, div};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{Configured, configured, problem_el, same, state_object, watch};

#[derive(Serialize, Deserialize, Clone)]
struct Item {
    text: String,
    #[serde(default)]
    done: bool,
}

#[derive(Deserialize, Default)]
struct TodoOption {
    #[serde(default)]
    items: Vec<Item>,
}

pub struct TodoFactory;

impl WidgetFactory for TodoFactory {
    fn key(&self) -> &'static str {
        "basics.todo"
    }

    fn display_name(&self) -> &'static str {
        "할 일"
    }

    fn default_size(&self) -> (u32, u32) {
        (300, 260)
    }

    fn options(&self) -> Vec<Field> {
        vec![Field::source("할 일 목록 (비우면 이 카드에 따로 저장)", &["basics.todos"])]
    }

    fn example(&self) -> Json {
        serde_json::json!({ "items": [{ "text": "단어 외우기", "done": false }] })
    }

    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let (view, instance) = configured(state, window, cx, TodoWidget::new);
        instance.with_save(move |cx| {
            let w = view.read(cx);
            let mut out = state_object(&w.state);
            if w.binding.is_none() {
                out["items"] = serde_json::json!(w.items);
            }
            out
        })
    }
}

/// 화면에 그릴 한 줄 (카드 안 목록이든 데이터소스든).
struct Row {
    key: String,
    text: SharedString,
    done: bool,
}

struct TodoWidget {
    /// 카드 안에 따로 저장하는 할 일.
    items: Vec<Item>,
    state: Json,
    binding: Option<Binding>,
    input: Entity<InputState>,
    outcome: Option<Outcome>,
    watching: Option<Subscription>,
}

impl Configured for TodoWidget {
    fn configure(&mut self, state: &Json, _window: &mut Window, cx: &mut Context<Self>) {
        if !same(&self.state, state, &["source"]) {
            self.outcome = None;
        }
        let option: TodoOption = serde_json::from_value(state.clone()).unwrap_or_default();
        self.items = option.items;
        self.binding = Binding::from_state(state, cx);
        self.watching = watch(&self.binding, cx);
        self.state = state.clone();
    }
}

impl TodoWidget {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("할 일을 입력하고 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = input.read(cx).value().trim().to_string();
                if !text.is_empty() {
                    this.add(text, cx);
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    cx.notify();
                }
            }
        })
        .detach();
        Self { items: Vec::new(), state: Json::Null, binding: None, input, outcome: None, watching: None }
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        match self.binding.as_ref().and_then(|b| b.hub.clone()) {
            Some(hub) => hub
                .read(cx)
                .state
                .items(todos::COLLECTION)
                .iter()
                .map(|i| Row { key: i.id.clone(), text: i.title.clone().into(), done: i.active })
                .collect(),
            None => self
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| Row { key: i.to_string(), text: item.text.clone().into(), done: item.done })
                .collect(),
        }
    }

    fn run(&mut self, action: &str, pairs: &[(&str, &str)], cx: &mut Context<Self>) {
        let Some(b) = self.binding.clone() else { return };
        self.outcome = Some(b.invoke(action, &live::args(pairs), cx));
    }

    fn add(&mut self, text: String, cx: &mut Context<Self>) {
        if self.binding.is_some() {
            self.run(actions::ADD, &[("text", &text)], cx);
        } else {
            self.items.push(Item { text, done: false });
        }
    }

    fn set_done(&mut self, key: &str, done: bool, cx: &mut Context<Self>) {
        if self.binding.is_some() {
            self.run(actions::UPDATE, &[(actions::ITEM, key), ("done", if done { "true" } else { "false" })], cx);
        } else if let Some(item) = key.parse::<usize>().ok().and_then(|i| self.items.get_mut(i)) {
            item.done = done;
        }
        cx.notify();
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.binding.is_some() {
            self.run(actions::REMOVE, &[(actions::ITEM, key)], cx);
        } else if let Some(i) = key.parse::<usize>().ok().filter(|i| *i < self.items.len()) {
            self.items.remove(i);
        }
        cx.notify();
    }
}

impl Render for TodoWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let rows = self.rows(cx);
        let left = rows.iter().filter(|r| !r.done).count();
        let missing = self.binding.as_ref().filter(|b| b.hub.is_none()).map(|b| b.missing_text());
        let lines = rows.into_iter().enumerate().map(|(i, row)| {
            let (k1, k2) = (row.key.clone(), row.key);
            div()
                .flex()
                .items_center()
                .justify_between()
                .py_0p5()
                .child(
                    Checkbox::new(("todo", i))
                        .checked(row.done)
                        .label(row.text)
                        .on_click(cx.listener(move |this, checked: &bool, _w, cx| this.set_done(&k1, *checked, cx))),
                )
                .child(
                    div().px_1().text_color(muted).cursor_pointer().child("×").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.remove(&k2, cx)),
                    ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().text_color(muted).child(format!("남은 일 {left}개")))
            .children(missing.map(|m| div().text_xs().text_color(muted).child(m)))
            .child(div().id("todo-list").flex_1().overflow_y_scroll().children(lines))
            .children(problem_el(self.outcome.as_ref(), danger))
            .child(Input::new(&self.input).small())
    }
}
