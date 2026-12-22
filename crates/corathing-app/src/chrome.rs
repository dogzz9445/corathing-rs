//! 창 껍데기: 윈도우 기본 제목줄 대신 앱이 그리는 끌기 영역과 창 버튼(최소화·최대화·닫기).
//!
//! 윈도우에서는 `window_control_area` 로 어느 곳이 제목줄·버튼인지만 알려 준다. 그러면 끌어 옮기기,
//! 두 번 눌러 최대화, 화면 끝에 붙이기(스냅), 가장자리 크기 조절을 윈도우가 원래대로 해 준다.
//! 닫기 버튼도 WM_CLOSE 로 오므로 Alt+F4 나 작업 표시줄의 닫기와 같은 길을 탄다.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Div, MouseButton, MouseDownEvent, Pixels, SharedString, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, px,
};

/// 창 버튼 하나의 크기.
const BUTTON_WIDTH: f32 = 40.0;
const BUTTON_HEIGHT: f32 = 34.0;

/// 기본 제목줄이 없는 창. 작업 표시줄과 Alt+Tab 에는 `title` 이 보인다.
pub fn window_options(bounds: Bounds<Pixels>, title: &'static str) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions { title: Some(title.into()), appears_transparent: true, ..Default::default() }),
        ..Default::default()
    }
}

/// 잡고 끌면 창이 움직이는 영역. 누를 것이 없는 곳에만 쓴다.
pub fn drag_area() -> Div {
    let area = div().window_control_area(WindowControlArea::Drag);
    if cfg!(windows) {
        area
    } else {
        area.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
    }
}

fn button(id: &'static str, icon: IconName, area: WindowControlArea, cx: &App) -> gpui_kit::Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = if matches!(area, WindowControlArea::Close) { theme.danger } else { theme.secondary_hover };
    let hover_fg = theme.foreground;
    div()
        .id(id)
        .window_control_area(area)
        .w(px(BUTTON_WIDTH))
        .h(px(BUTTON_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted_foreground)
        .hover(move |d| d.bg(hover_bg).text_color(hover_fg))
        .child(Icon::new(icon).small())
}

/// 윈도우가 아닌 곳에서는 버튼을 직접 처리한다 (윈도우는 `window_control_area` 가 한다).
fn on_press(button: gpui_kit::Stateful<Div>, f: impl Fn(&mut Window, &mut App) + 'static) -> gpui_kit::Stateful<Div> {
    if cfg!(windows) {
        return button;
    }
    button.on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, window, cx| {
        cx.stop_propagation();
        f(window, cx);
    })
}

/// 본 창의 버튼 셋. 닫기는 끝내지 않고 트레이로 보낸다 (`desktop::close_main`).
pub fn main_buttons(window: &Window, cx: &App) -> Div {
    let max_icon = if window.is_maximized() { IconName::WindowRestore } else { IconName::WindowMaximize };
    div()
        .flex()
        .flex_none()
        .pl_2()
        .child(on_press(button("window-min", IconName::WindowMinimize, WindowControlArea::Min, cx), |window, _| {
            window.minimize_window()
        }))
        .child(on_press(button("window-max", max_icon, WindowControlArea::Max, cx), |window, _| window.zoom_window()))
        .child(on_press(button("window-close", IconName::WindowClose, WindowControlArea::Close, cx), |window, cx| {
            if crate::desktop::close_main(window, cx) {
                window.remove_window();
            }
        }))
}

/// 설정창·데이터소스 창 맨 위 줄: 제목, 알림 한 줄, 닫기. 이 창들은 닫으면 그냥 닫힌다.
pub fn sub_window_bar(title: &'static str, message: Option<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .flex_none()
        .items_center()
        .bg(theme.title_bar)
        .border_b_1()
        .border_color(theme.border)
        .child(
            drag_area()
                .flex_1()
                .min_w_0()
                .h(px(BUTTON_HEIGHT))
                .pl_5()
                .pr_3()
                .flex()
                .items_center()
                .gap_4()
                .child(div().flex_none().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(theme.primary).child(title))
                .children(message.map(|m| div().min_w_0().truncate().text_xs().text_color(theme.primary).child(m))),
        )
        .child(on_press(button("window-close", IconName::WindowClose, WindowControlArea::Close, cx), |window, _| {
            window.remove_window()
        }))
}

/// 윈도우 11 이 창 둘레에 긋는 강조색 테두리를 앱 테두리 색으로 바꾼다. 윈도우 10 에는 이 설정이 없다.
pub fn soften_border(window: &Window, cx: &App) {
    crate::app_settings::set_border_color(window, cx.theme().border);
}
