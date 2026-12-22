//! 창들이 함께 쓰는 색과 작은 요소.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Hsla, div, px};

/// 테마에서 자주 쓰는 색만 뽑아 둔 것. 복사해서 쓰므로 `cx` 를 빌린 채로 두지 않아도 된다.
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    pub on_danger: Hsla,
    pub warning: Hsla,
    /// 카드와 펼침 메뉴 바탕.
    pub card: Hsla,
    /// 창 위아래 줄과 옆 창 바탕.
    pub chrome: Hsla,
    /// 작은 버튼·표시 바탕.
    pub chip: Hsla,
    pub hover: Hsla,
}

impl Palette {
    pub fn of(cx: &App) -> Self {
        let t = cx.theme();
        Palette {
            background: t.background,
            foreground: t.foreground,
            muted: t.muted_foreground,
            border: t.border,
            accent: t.primary,
            on_accent: t.primary_foreground,
            danger: t.danger,
            on_danger: t.danger_foreground,
            warning: t.warning,
            card: t.popover,
            chrome: t.title_bar,
            chip: t.secondary,
            hover: t.secondary_hover,
        }
    }
}

/// 버튼 아래에 펼쳐지는 메뉴 바탕. 왼쪽·오른쪽 맞춤은 부르는 쪽이 정한다.
pub fn dropdown(top: f32, width: f32, items: Vec<AnyElement>, p: &Palette) -> Div {
    div()
        .absolute()
        .top(px(top))
        .w(px(width))
        .p_1()
        .flex()
        .flex_col()
        .bg(p.card)
        .border_1()
        .border_color(p.border)
        .rounded(px(12.0))
        .shadow_lg()
        .children(items)
}
