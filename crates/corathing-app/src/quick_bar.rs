//! 빠른 실행 바: 단축키(처음에는 Ctrl+Alt+Space)나 위쪽 버튼으로 화면 위 가운데에 뜨는 버튼 줄.
//! 버튼을 누르면 데이터소스나 본체에 일을 시키고 바는 닫힌다. Esc 를 누르거나 다른 곳을 눌러도 닫힌다.
//! 버튼 목록은 workspace.json 의 `quick_buttons` 에 있고, 설정창에서 고친다. 띄울 자리(위·가운데·아래)도 설정창에서 고른다.

use corathing_sdk::corathing_core::quick::{Kept, QUICK_BAR_COLUMNS, QuickButton};
use corathing_sdk::corathing_core::settings::bar_origin;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, FocusHandle, Global, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Window, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

use crate::commands;
use crate::ui::Palette;

const BUTTON: f32 = 84.0;
const GAP: f32 = 8.0;
const PAD: f32 = 12.0;

/// 바에 놓을 버튼들. 설정창이 바꾸고, 본 창이 저장한다.
pub struct QuickButtons(pub Vec<Kept<QuickButton>>);
impl Global for QuickButtons {}

/// 열려 있는 바 창.
#[derive(Default)]
struct OpenBar(Option<AnyWindowHandle>);
impl Global for OpenBar {}

pub fn is_open(cx: &App) -> bool {
    cx.try_global::<OpenBar>().is_some_and(|b| b.0.is_some())
}

pub fn close(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenBar>().and_then(|b| b.0) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    cx.set_global(OpenBar(None));
}

/// 열려 있으면 닫고, 닫혀 있으면 연다.
pub fn toggle(cx: &mut App) {
    if is_open(cx) {
        close(cx);
    } else {
        open_bar(cx);
    }
}

pub fn open_bar(cx: &mut App) {
    let buttons = cx.try_global::<QuickButtons>().map(|b| b.0.clone()).unwrap_or_default();
    let columns = buttons.len().clamp(1, QUICK_BAR_COLUMNS);
    let rows = buttons.len().div_ceil(QUICK_BAR_COLUMNS).max(1);
    // 테두리(1px 양쪽)와 반올림 때문에 마지막 버튼이 다음 줄로 넘어가지 않게 조금 넉넉히.
    let width = px(PAD * 2.0 + columns as f32 * BUTTON + (columns - 1) as f32 * GAP + 6.0);
    let height = px(PAD * 2.0 + 22.0 + rows as f32 * BUTTON + (rows - 1) as f32 * GAP);

    let screen = crate::app_settings::screen_area(cx);
    let position = crate::app_settings::get(cx).quick_bar_position;
    let (x, y) = bar_origin(position, f32::from(width), f32::from(height), screen);
    let origin = point(px(x), px(y));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin, size: size(width, height) })),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: true,
        is_movable: false,
        ..Default::default()
    };
    let task = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| QuickBar::new(buttons, window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| {
                cx.set_global(OpenBar(Some(handle)));
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            });
        }
    })
    .detach();
}

struct QuickBar {
    buttons: Vec<Kept<QuickButton>>,
    focus: FocusHandle,
    error: Option<SharedString>,
}

impl QuickBar {
    fn new(buttons: Vec<Kept<QuickButton>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // 다른 곳을 누르면(창이 비활성) 닫는다.
        cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                window.remove_window();
                cx.set_global(OpenBar(None));
            }
        })
        .detach();
        Self { buttons, focus, error: None }
    }

    fn press(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (label, result) = match self.buttons.get(index) {
            Some(Kept::Known(button)) => (button.label.clone(), commands::run(&button.label, &button.command, cx)),
            Some(Kept::Unknown(_)) => (UNKNOWN.to_string(), Err("이 판에서는 할 수 없는 버튼이에요".to_string())),
            None => return,
        };
        match result {
            Ok(()) => {
                window.remove_window();
                cx.set_global(OpenBar(None));
            }
            Err(problem) => {
                self.error = Some(commands::failed(&label, &problem).into());
                cx.notify();
            }
        }
    }
}

/// 더 새 판이 적은, 모양을 모르는 버튼.
pub const UNKNOWN: &str = "모르는 버튼";

impl Render for QuickBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let buttons = self.buttons.iter().enumerate().map(|(i, button)| {
            let (kind, label) = match button {
                Kept::Known(b) => (commands::kind_label(&b.command, cx), b.label.clone()),
                Kept::Unknown(_) => ("모름".into(), UNKNOWN.to_string()),
            };
            let shortcut = if i < 10 { format!("{}", (i + 1) % 10) } else { String::new() };
            div()
                .size(px(BUTTON))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .rounded(px(14.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(move |d| d.bg(p.hover).border_color(p.accent))
                .relative()
                .child(div().absolute().top(px(4.0)).left(px(7.0)).text_xs().text_color(p.muted).child(shortcut))
                .child(div().px_1().text_xs().truncate().max_w(px(BUTTON - 8.0)).text_color(p.accent).child(kind))
                .child(div().px_1().text_sm().truncate().max_w(px(BUTTON - 8.0)).child(label))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.press(i, w, cx)))
        });
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let key = e.keystroke.key.as_str();
                if key == "escape" {
                    window.remove_window();
                    cx.set_global(OpenBar(None));
                } else if let Some(n) = key.parse::<usize>().ok().filter(|_| key.len() == 1) {
                    // 숫자 1~9, 0 은 10번째
                    let index = if n == 0 { 9 } else { n - 1 };
                    this.press(index, window, cx);
                }
            }))
            .size_full()
            .p(px(PAD))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .bg(p.background)
            .border_1()
            .border_color(p.accent)
            .rounded(px(18.0))
            .text_color(p.foreground)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(p.muted)
                    .child("빠른 실행 · 숫자키 1~0 또는 클릭 · Esc 닫기")
                    .children(self.error.clone().map(|e| div().text_color(p.danger).child(e))),
            )
            .child(div().flex().flex_wrap().gap(px(GAP)).children(buttons))
    }
}
