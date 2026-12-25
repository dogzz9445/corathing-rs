//! 열기 위젯: 파일·폴더·링크·실행 앱을 모아 두고 한 번에 또는 하나씩 연다.
//! C# 판 OpenerWidget 과 같은 역할이다.

use corathing_sdk::corathing_core::text::split_args;
use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    File,
    Folder,
    Link,
    App,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    kind: Kind,
    target: String,
    /// 실행 앱일 때 명령줄 인자.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    args: String,
}

#[derive(Deserialize, Default)]
struct OpenerOption {
    #[serde(default)]
    entries: Vec<Entry>,
}

pub struct OpenerFactory;

impl WidgetFactory for OpenerFactory {
    fn key(&self) -> &'static str {
        "basics.opener"
    }

    fn display_name(&self) -> &'static str {
        "열기"
    }

    fn default_size(&self) -> (u32, u32) {
        (248, 184)
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "entries": [{ "kind": "link", "target": "https://example.com" }, { "kind": "folder", "target": "C:\\공부" }, { "kind": "app", "target": "notepad.exe", "args": "할일.txt" }] })
    }

    fn runs(&self, state: &serde_json::Value) -> Vec<String> {
        let option: OpenerOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let one = |e: &Entry| format!("누르면 {}: {} {}", if e.kind == Kind::App { "켜요" } else { "열어요" }, e.target, e.args).trim_end().to_string();
        option.entries.iter().map(one).collect()
    }

    fn create(&self, state: &serde_json::Value, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: OpenerOption = serde_json::from_value(state.clone()).unwrap_or_default();
        let view = cx.new(|_| OpenerWidget { entries: option.entries, error: None });
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "entries": read.read(cx).entries }))
    }
}

struct OpenerWidget {
    entries: Vec<Entry>,
    error: Option<SharedString>,
}

fn label(entry: &Entry) -> String {
    match entry.kind {
        Kind::Link => entry.target.trim_start_matches("https://").trim_start_matches("http://").to_string(),
        _ => entry
            .target
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&entry.target)
            .to_string(),
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::File => "파일",
        Kind::Folder => "폴더",
        Kind::Link => "링크",
        Kind::App => "앱",
    }
}

fn open_entry(entry: &Entry) -> Result<(), String> {
    match entry.kind {
        Kind::App => {
            std::process::Command::new(&entry.target).args(split_args(&entry.args)).spawn().map(|_| ()).map_err(|e| e.to_string())
        }
        _ => open::that_detached(&entry.target).map_err(|e| e.to_string()),
    }
}

impl OpenerWidget {
    fn open_one(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(index) {
            self.error = open_entry(entry).err().map(|e| format!("{} 를 열지 못함: {e}", label(entry)).into());
            cx.notify();
        }
    }

    fn open_all(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let failed: Vec<String> = self
            .entries
            .iter()
            .filter_map(|e| open_entry(e).err().map(|err| format!("{}: {err}", label(e))))
            .collect();
        self.error = (!failed.is_empty()).then(|| format!("열지 못함 — {}", failed.join(", ")).into());
        cx.notify();
    }
}

impl Render for OpenerWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().secondary_hover;
        let pill = cx.theme().secondary;
        let rows = self.entries.iter().enumerate().map(|(i, entry)| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_1()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|d| d.bg(hover))
                .child(
                    div()
                        .px_1p5()
                        .rounded_md()
                        .bg(pill)
                        .text_xs()
                        .text_color(muted)
                        .child(kind_label(entry.kind)),
                )
                .child(div().flex_1().truncate().text_sm().child(label(entry)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.open_one(i, cx)))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().id("opener-list").flex_1().overflow_y_scroll().children(rows).when(self.entries.is_empty(), |d| {
                d.child(div().text_sm().text_color(muted).child("열 파일·폴더·링크가 없어요"))
            }))
            .children(self.error.clone().map(|e| div().text_xs().text_color(cx.theme().danger).child(e)))
            .when(!self.entries.is_empty(), |d| {
                d.child(
                    Button::new("opener-all")
                        .small()
                        .primary()
                        .label(format!("모두 열기 ({})", self.entries.len()))
                        .on_click(cx.listener(Self::open_all)),
                )
            })
    }
}
