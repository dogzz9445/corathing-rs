//! 메모 위젯. 여러 줄 입력칸이라 한글 IME 조합·후보창 위치를 여기서 시험한다.

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Window, div};
use serde::Deserialize;

#[derive(Deserialize, Default)]
struct MemoOption {
    #[serde(default)]
    text: String,
}

pub struct MemoFactory;

impl WidgetFactory for MemoFactory {
    fn key(&self) -> &'static str {
        "basics.memo"
    }

    fn display_name(&self) -> &'static str {
        "메모"
    }

    fn default_size(&self) -> (u32, u32) {
        (360, 260)
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "text": "수학 3단원 복습" })
    }

    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: MemoOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let view = cx.new(|cx| MemoWidget::new(option.text, window, cx));
        let input = view.read(cx).input.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "text": input.read(cx).value().to_string() }))
    }
}

struct MemoWidget {
    input: Entity<TextareaState>,
}

impl MemoWidget {
    fn new(text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("메모를 입력하세요")
                .default_value(text)
        });
        Self { input }
    }
}

impl Render for MemoWidget {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(Textarea::new(&self.input).h_full())
    }
}
