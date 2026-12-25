//! QR 만들기 위젯: 글이나 주소를 넣으면 QR 코드를 그린다. 휴대폰으로 찍어서 옮길 때 쓴다.

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Window, div, px, rgb};
use qrcode::{Color, QrCode};
use serde::Deserialize;

#[derive(Deserialize, Default)]
struct QrOption {
    #[serde(default)]
    text: String,
}

pub struct QrFactory;

impl WidgetFactory for QrFactory {
    fn key(&self) -> &'static str {
        "basics.qr"
    }

    fn display_name(&self) -> &'static str {
        "QR 만들기"
    }

    fn default_size(&self) -> (u32, u32) {
        (240, 300)
    }

    fn default_state(&self) -> serde_json::Value {
        serde_json::json!({ "text": "https://corathing.com" })
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "text": "https://example.com" })
    }

    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: QrOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let view = cx.new(|cx| QrWidget::new(option.text, window, cx));
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "text": read.read(cx).text }))
    }
}

struct QrWidget {
    text: String,
    modules: Option<(usize, Vec<bool>)>,
    input: Entity<InputState>,
}

fn encode(text: &str) -> Option<(usize, Vec<bool>)> {
    if text.is_empty() {
        return None;
    }
    let code = QrCode::new(text.as_bytes()).ok()?;
    let width = code.width();
    let dark = code.to_colors().into_iter().map(|c| c == Color::Dark).collect();
    Some((width, dark))
}

impl QrWidget {
    fn new(text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("글이나 주소").default_value(text.clone()));
        cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.text = input.read(cx).value().to_string();
                this.modules = encode(&this.text);
                cx.notify();
            }
        })
        .detach();
        Self { modules: encode(&text), text, input }
    }
}

impl Render for QrWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let code = self.modules.as_ref().map(|(width, dark)| {
            let width = *width;
            // 한 줄씩, 이어진 검은 칸은 하나로 묶어서 그린다 (요소 수를 줄이려고).
            let cell = 4.0;
            let rows = (0..width).map(move |y| {
                let mut spans = Vec::new();
                let mut x = 0;
                while x < width {
                    let on = dark[y * width + x];
                    let start = x;
                    while x < width && dark[y * width + x] == on {
                        x += 1;
                    }
                    let w = (x - start) as f32 * cell;
                    spans.push(div().w(px(w)).h_full().when(on, |d| d.bg(rgb(0x0b0e14))));
                }
                div().flex().h(px(cell)).children(spans)
            });
            div()
                .p(px(cell * 3.0))
                .bg(rgb(0xffffff))
                .rounded_md()
                .flex()
                .flex_col()
                .children(rows)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(Input::new(&self.input).small())
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(code)
                    .when(self.modules.is_none(), |d| d.child(div().text_sm().text_color(muted).child("글을 넣으면 QR 이 나와요"))),
            )
    }
}
