//! 빠른 실행 바: 핫키(윈도우: Ctrl+Alt+Space)나 위쪽 버튼으로 화면 위 가운데에 뜨는 버튼 줄.
//! 버튼을 누르면 그 일을 하고 바는 닫힌다. Esc 를 누르거나 다른 곳을 눌러도 닫힌다.
//! 버튼 목록은 workspace.json 의 `quick_bar` 에 있고, 설정창에서 고친다. 띄울 자리(위·가운데·아래)도 설정창에서 고른다.

use corathing_sdk::corathing_core::quick::{QUICK_BAR_COLUMNS, QuickAction, QuickKind};
use corathing_sdk::corathing_core::settings::bar_origin;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, ClipboardItem, Context, FocusHandle, Global, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Window, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

const BUTTON: f32 = 84.0;
const GAP: f32 = 8.0;
const PAD: f32 = 12.0;

/// 바에 놓을 버튼들.
pub struct QuickActions(pub Vec<QuickAction>);
impl Global for QuickActions {}

/// 열려 있는 바 창.
#[derive(Default)]
struct OpenBar(Option<AnyWindowHandle>);
impl Global for OpenBar {}

pub fn run(action: &QuickAction, cx: &mut App) -> Result<(), String> {
    match action.kind {
        QuickKind::Copy => {
            cx.write_to_clipboard(ClipboardItem::new_string(action.target.clone()));
            Ok(())
        }
        QuickKind::App => {
            let args: Vec<&str> = action.args.split_whitespace().collect();
            std::process::Command::new(&action.target).args(args).spawn().map(|_| ()).map_err(|e| e.to_string())
        }
        QuickKind::Link | QuickKind::File | QuickKind::Folder => {
            open::that_detached(&action.target).map_err(|e| e.to_string())
        }
    }
}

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
    let actions = cx.try_global::<QuickActions>().map(|a| a.0.clone()).unwrap_or_default();
    let columns = actions.len().clamp(1, QUICK_BAR_COLUMNS);
    let rows = actions.len().div_ceil(QUICK_BAR_COLUMNS).max(1);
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
    let task = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| QuickBar::new(actions, window, cx)));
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
    actions: Vec<QuickAction>,
    focus: FocusHandle,
    error: Option<SharedString>,
}

impl QuickBar {
    fn new(actions: Vec<QuickAction>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        Self { actions, focus, error: None }
    }

    fn press(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.actions.get(index).cloned() else { return };
        match run(&action, cx) {
            Ok(()) => {
                window.remove_window();
                cx.set_global(OpenBar(None));
            }
            Err(err) => {
                self.error = Some(format!("{} 를 실행하지 못했어요: {err}", action.label).into());
                cx.notify();
            }
        }
    }
}

fn kind_label(kind: QuickKind) -> &'static str {
    match kind {
        QuickKind::Link => "링크",
        QuickKind::File => "파일",
        QuickKind::Folder => "폴더",
        QuickKind::App => "앱",
        QuickKind::Copy => "복사",
    }
}

impl Render for QuickBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let accent = theme.primary;
        let muted = theme.muted_foreground;
        let card = theme.popover;
        let border = theme.border;
        let hover = theme.secondary_hover;
        let buttons = self.actions.iter().enumerate().map(|(i, action)| {
            let shortcut = if i < 10 { format!("{}", (i + 1) % 10) } else { String::new() };
            div()
                .size(px(BUTTON))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .rounded(px(14.0))
                .bg(card)
                .border_1()
                .border_color(border)
                .cursor_pointer()
                .hover(|d| d.bg(hover).border_color(accent))
                .relative()
                .child(div().absolute().top(px(4.0)).left(px(7.0)).text_xs().text_color(muted).child(shortcut))
                .child(div().text_xs().text_color(accent).child(kind_label(action.kind)))
                .child(div().px_1().text_sm().truncate().max_w(px(BUTTON - 8.0)).child(action.label.clone()))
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
            .bg(theme.background)
            .border_1()
            .border_color(accent)
            .rounded(px(18.0))
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(muted)
                    .child("빠른 실행 · 숫자키 1~0 또는 클릭 · Esc 닫기")
                    .children(self.error.clone().map(|e| div().text_color(theme.danger).child(e))),
            )
            .child(div().flex().flex_wrap().gap(px(GAP)).children(buttons))
    }
}
