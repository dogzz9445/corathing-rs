//! 클립보드 기록 위젯: 복사한 글을 모아 두고, 누르면 다시 클립보드에 넣는다.
//! (ShareX 의 클립보드 보기에서 떠올린 기능. 코드는 따로 썼다.)
//! 1초마다 클립보드를 확인한다. 글자만 다루고 그림은 건너뛴다.

use std::time::Duration;

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClipboardItem, Context, MouseButton, MouseDownEvent, SharedString, Window, div};
use serde::Deserialize;

const MAX_ITEMS: usize = 30;

#[derive(Deserialize, Default)]
struct ClipboardOption {
    #[serde(default)]
    items: Vec<String>,
    /// 기록을 파일에 남길지. 비밀번호를 복사할 수도 있어서 기본은 끔.
    #[serde(default)]
    keep: bool,
}

pub struct ClipboardFactory;

impl WidgetFactory for ClipboardFactory {
    fn key(&self) -> &'static str {
        "basics.clipboard"
    }

    fn display_name(&self) -> &'static str {
        "클립보드 기록"
    }

    fn default_size(&self) -> (u32, u32) {
        (300, 260)
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "keep": false, "items": [] })
    }

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: ClipboardOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let keep = option.keep;
        let items = if keep { option.items } else { Vec::new() };
        let view = cx.new(|cx| ClipboardWidget::new(items, keep, cx));
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| {
            let w = read.read(cx);
            if w.keep {
                serde_json::json!({ "keep": true, "items": w.items })
            } else {
                serde_json::json!({ "keep": false })
            }
        })
    }
}

struct ClipboardWidget {
    items: Vec<String>,
    keep: bool,
    last_seen: Option<String>,
    copied: Option<usize>,
}

impl ClipboardWidget {
    fn new(items: Vec<String>, keep: bool, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ok = this.update(cx, |this, cx| this.poll(cx)).is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
        Self { items, keep, last_seen: None, copied: None }
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        if self.last_seen.as_deref() == Some(text.as_str()) {
            return;
        }
        self.last_seen = Some(text.clone());
        if text.trim().is_empty() {
            return;
        }
        self.items.retain(|t| *t != text);
        self.items.insert(0, text);
        self.items.truncate(MAX_ITEMS);
        self.copied = None;
        cx.notify();
    }

    fn copy(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(text) = self.items.get(index).cloned() {
            self.last_seen = Some(text.clone());
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.copied = Some(index);
            cx.notify();
        }
    }
}

fn preview(text: &str) -> String {
    let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = one_line.chars();
    let short: String = chars.by_ref().take(60).collect();
    if chars.next().is_some() { format!("{short}…") } else { short }
}

impl Render for ClipboardWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().secondary_hover;
        let foreground = cx.theme().foreground;
        let rows = self.items.iter().enumerate().map(|(i, text)| {
            let copied = self.copied == Some(i);
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_1()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(hover))
                .child(div().flex_1().truncate().text_sm().child(SharedString::from(preview(text))))
                .when(copied, |d| d.child(div().text_xs().text_color(muted).child("복사됨")))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.copy(i, cx)))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(muted)
                    .child(format!("{}개 · 누르면 다시 복사", self.items.len()))
                    .child(
                        div()
                            .cursor_pointer()
                            .hover(|d| d.text_color(foreground))
                            .child("비우기")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                                    this.items.clear();
                                    this.copied = None;
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(div().id("clipboard-list").flex_1().overflow_y_scroll().children(rows).when(self.items.is_empty(), |d| {
                d.child(div().text_sm().text_color(muted).child("아직 복사한 글이 없어요"))
            }))
    }
}
