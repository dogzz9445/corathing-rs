//! 할 일 위젯: 입력칸에서 Enter 로 추가, 체크로 완료, × 로 삭제.
//! (C# 판은 할 일 데이터소스를 여러 위젯이 같이 쓴다. 데이터소스는 2단계에서 옮긴다.)

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, MouseDownEvent, SharedString, Window, div};
use serde::{Deserialize, Serialize};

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

    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: TodoOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let view = cx.new(|cx| TodoWidget::new(option.items, window, cx));
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "items": read.read(cx).items }))
    }
}

struct TodoWidget {
    items: Vec<Item>,
    input: Entity<InputState>,
}

impl TodoWidget {
    fn new(items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("할 일을 입력하고 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = input.read(cx).value().trim().to_string();
                if !text.is_empty() {
                    this.items.push(Item { text, done: false });
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    cx.notify();
                }
            }
        })
        .detach();
        Self { items, input }
    }
}

impl Render for TodoWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let left = self.items.iter().filter(|i| !i.done).count();
        let rows = self.items.iter().enumerate().map(|(i, item)| {
            let text: SharedString = item.text.clone().into();
            div()
                .flex()
                .items_center()
                .justify_between()
                .py_0p5()
                .child(
                    Checkbox::new(("todo", i))
                        .checked(item.done)
                        .label(text)
                        .on_click(cx.listener(move |this, checked: &bool, _w, cx| {
                            if let Some(item) = this.items.get_mut(i) {
                                item.done = *checked;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    div().px_1().text_color(muted).cursor_pointer().child("×").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            if i < this.items.len() {
                                this.items.remove(i);
                                cx.notify();
                            }
                        }),
                    ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xs().text_color(muted).child(format!("남은 일 {left}개")))
            .child(div().id("todo-list").flex_1().overflow_y_scroll().children(rows))
            .child(Input::new(&self.input).small())
    }
}
