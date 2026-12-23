//! 창들이 함께 쓰는 색과 작은 요소: 알약 버튼, 구역, 펼침 메뉴.

use corathing_sdk::corathing_core::quick::QuickKind;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Hsla, SharedString, div, px};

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

/// 둥근 알약 모양 고르기 버튼. 켜지면 강조색으로 채우고, 꺼지면 `border` 색 테두리만 긋는다.
pub fn pill(label: impl Into<SharedString>, on: bool, border: Hsla, p: &Palette) -> Div {
    let d = div().px_3().py_1().rounded_full().text_xs().cursor_pointer().child(label.into());
    if on { d.bg(p.accent).text_color(p.on_accent) } else { d.border_1().border_color(border) }
}

/// 누르면 일을 하는 알약 버튼: 글자와 테두리가 같은 색.
pub fn action_pill(label: impl Into<SharedString>, color: Hsla, p: &Palette) -> Div {
    pill(label, false, color, p).text_color(color)
}

/// 옆 창에 들어가는 작은 고르기 칩. 켜지면 강조색으로 채운다.
pub fn chip(text: impl Into<SharedString>, on: bool, p: &Palette) -> Div {
    let p = *p;
    div()
        .px_2()
        .py_0p5()
        .rounded_full()
        .text_xs()
        .cursor_pointer()
        .when(on, |d| d.bg(p.accent).text_color(p.on_accent))
        .when(!on, |d| d.border_1().border_color(p.border).hover(move |d| d.bg(p.hover)))
        .child(text.into())
}

/// 둥근 카드 모양 구역의 바탕.
pub fn panel(p: &Palette) -> Div {
    div().flex().flex_col().p_4().rounded(px(14.0)).bg(p.card).border_1().border_color(p.border)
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

/// 빠른 실행 바 버튼 종류의 이름.
pub fn quick_kind_label(kind: QuickKind) -> &'static str {
    match kind {
        QuickKind::Link => "링크",
        QuickKind::File => "파일",
        QuickKind::Folder => "폴더",
        QuickKind::App => "앱",
        QuickKind::Copy => "복사",
    }
}
