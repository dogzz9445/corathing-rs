//! 웹 열기 위젯: 주소 여러 개를 한 번에 연다. 주소에 `{query}` 가 있으면 입력칸이 생기고, 적은 글로 채워 연다
//! (C# 판 WebQueryWidget: 주소 목록을 한 번에 여는 버튼).
//!
//! 예: `https://www.google.com/search?q={query} | https://search.naver.com/search.naver?query={query}`

use corathing_sdk::corathing_core::http_line::url_encode;
use corathing_sdk::{Field, WidgetFactory, WidgetInstance};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, SharedString, Window, div};
use serde_json::Value as Json;

use super::common::{Configured, configured};

pub struct WebQueryFactory;

/// 옵션의 주소 글자를 주소 목록으로. ` | ` 나 줄바꿈으로 나눈다.
pub fn parse_urls(text: &str) -> Vec<String> {
    text.split(['\n', '|']).map(str::trim).filter(|u| !u.is_empty()).map(String::from).collect()
}

/// 열 주소: `{query}` 를 URL 인코딩한 글로 채운다. http(s) 가 아니면 https:// 를 붙인다.
pub fn fill(url: &str, query: &str) -> String {
    let url = url.replace("{query}", &url_encode(query.trim()));
    let lower = url.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") { url } else { format!("https://{url}") }
}

impl WidgetFactory for WebQueryFactory {
    fn key(&self) -> &'static str {
        "basics.web_query"
    }
    fn display_name(&self) -> &'static str {
        "웹 열기"
    }
    fn default_size(&self) -> (u32, u32) {
        (300, 150)
    }
    fn default_state(&self) -> Json {
        serde_json::json!({ "urls": "https://www.google.com/search?q={query} | https://search.naver.com/search.naver?query={query}" })
    }
    fn options(&self) -> Vec<Field> {
        vec![Field::text("urls", "주소 (| 로 나눔, {query} 에 적은 글)")]
    }
    fn example(&self) -> Json {
        serde_json::json!({ "urls": "https://www.google.com/search?q={query}" })
    }
    fn create(&self, state: &Json, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let (view, instance) = configured(state, window, cx, |_, _| WebQueryWidget::default());
        instance.with_save(move |cx| serde_json::json!({ "urls": view.read(cx).raw }))
    }
}

#[derive(Default)]
struct WebQueryWidget {
    /// 카드 설정에 적은 주소 글자 그대로.
    raw: String,
    urls: Vec<String>,
    input: Option<Entity<InputState>>,
    message: Option<(bool, SharedString)>,
}

impl Configured for WebQueryWidget {
    fn configure(&mut self, state: &Json, window: &mut Window, cx: &mut Context<Self>) {
        let raw = state.get("urls").and_then(Json::as_str).unwrap_or("");
        if self.raw != raw {
            self.message = None;
        }
        self.raw = raw.to_string();
        self.urls = parse_urls(raw);
        // 주소를 고치는 동안 `{query}` 가 잠깐 없어져도 적던 글은 버리지 않는다.
        if self.asks() && self.input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("찾을 글을 적고 Enter"));
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _w, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.open_all(cx);
                }
            })
            .detach();
            self.input = Some(input);
        }
    }
}

impl WebQueryWidget {
    /// 찾을 글을 적는 칸이 있어야 하는가.
    fn asks(&self) -> bool {
        self.urls.iter().any(|u| u.contains("{query}"))
    }

    fn open_all(&mut self, cx: &mut Context<Self>) {
        let query = self.input.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        if self.asks() && query.trim().is_empty() {
            self.message = Some((false, "찾을 글을 적어 주세요".into()));
            cx.notify();
            return;
        }
        let failed: Vec<String> = self.urls.iter().map(|u| fill(u, &query)).filter_map(|u| open::that_detached(&u).err().map(|e| format!("{u}: {e}"))).collect();
        self.message = Some(if failed.is_empty() {
            (true, format!("{}개를 열었어요", self.urls.len()).into())
        } else {
            (false, format!("열지 못함: {}", failed.join(", ")).into())
        });
        cx.notify();
    }
}

fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or(url).trim_start_matches("www.").to_string()
}

impl Render for WebQueryWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let hosts = self.urls.iter().map(|u| host(u)).collect::<Vec<_>>().join(" · ");
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .when(self.urls.is_empty(), |d| d.child(div().text_sm().text_color(theme.muted_foreground).child("카드 설정(⚙)에서 열 주소를 적어 주세요")))
            .when(!self.urls.is_empty(), |d| d.child(div().text_xs().text_color(theme.muted_foreground).truncate().child(hosts)))
            .children(self.input.as_ref().filter(|_| self.asks()).map(|i| Input::new(i).small()))
            .when(!self.urls.is_empty(), |d| {
                d.child(
                    Button::new("web-open")
                        .small()
                        .primary()
                        .label(if self.asks() { "찾기".to_string() } else { format!("모두 열기 ({})", self.urls.len()) })
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.open_all(cx))),
                )
            })
            .children(self.message.clone().map(|(ok, m)| div().text_xs().text_color(if ok { theme.muted_foreground } else { theme.danger }).child(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_queries() {
        let urls = parse_urls("https://a.test/?q={query} | b.test\n");
        assert_eq!(urls.len(), 2);
        assert_eq!(fill(&urls[0], "한 글"), "https://a.test/?q=%ED%95%9C%20%EA%B8%80");
        assert_eq!(fill(&urls[1], ""), "https://b.test");
        assert_eq!(host("https://www.google.com/search?q=x"), "google.com");
    }
}
