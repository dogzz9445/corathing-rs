//! 설정창: 창 자리(켤 때 자리, 크기, 항상 위)와 빠른 실행 바(자리, 버튼 목록).
//! 바꾸면 바로 전역 설정에 들어가고, 본 창이 2초마다 workspace.json 에 저장한다.

use corathing_sdk::corathing_core::quick::{QuickAction, QuickKind};
use corathing_sdk::corathing_core::settings::{BarPosition, Placement};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, Global, Hsla, MouseButton, MouseDownEvent, SharedString,
    Window, WindowBounds, WindowOptions, div, px, size,
};

use crate::app_settings;
use crate::quick_bar::QuickActions;

/// 쉽게 고를 수 있게 버튼 수를 묶어 둔다 (한 줄 10개 × 2줄).
const MAX_ACTIONS: usize = 20;

/// 본 창. "지금 적용" 이 옮길 창.
pub struct MainWindow(pub AnyWindowHandle);
impl Global for MainWindow {}

#[derive(Default)]
struct OpenSettings(Option<AnyWindowHandle>);
impl Global for OpenSettings {}

pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenSettings>().and_then(|s| s.0) {
        if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(680.0), px(760.0)), cx);
    let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
    let task = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| SettingsView::new(window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| cx.set_global(OpenSettings(Some(handle))));
        }
    })
    .detach();
}

struct Row {
    action: QuickAction,
    label: Entity<InputState>,
    target: Entity<InputState>,
}

pub struct SettingsView {
    width: Entity<InputState>,
    height: Entity<InputState>,
    rows: Vec<Row>,
    message: Option<SharedString>,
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

fn next_kind(kind: QuickKind) -> QuickKind {
    match kind {
        QuickKind::Folder => QuickKind::File,
        QuickKind::File => QuickKind::Link,
        QuickKind::Link => QuickKind::App,
        QuickKind::App => QuickKind::Copy,
        QuickKind::Copy => QuickKind::Folder,
    }
}

fn target_hint(kind: QuickKind) -> &'static str {
    match kind {
        QuickKind::Link => "https://…",
        QuickKind::File => "열 파일 경로",
        QuickKind::Folder => "열 폴더 경로",
        QuickKind::App => "실행 파일 (예: notepad.exe)",
        QuickKind::Copy => "복사할 글",
    }
}

impl SettingsView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.set_window_title("Corathing 설정");
        let prefs = app_settings::get(cx).window;
        let width = Self::number_input(prefs.width, window, cx);
        let height = Self::number_input(prefs.height, window, cx);
        let actions = cx.try_global::<QuickActions>().map(|a| a.0.clone()).unwrap_or_default();
        let rows = actions.into_iter().map(|a| Self::make_row(a, window, cx)).collect();
        Self { width, height, rows, message: None }
    }

    fn number_input(value: f32, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(format!("{}", value.round() as i32)));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _window, cx| {
            if let InputEvent::Change = event {
                this.store_size(cx);
            }
        })
        .detach();
        input
    }

    fn make_row(action: QuickAction, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("이름").default_value(action.label.clone()));
        let target = cx.new(|cx| {
            InputState::new(window, cx).placeholder(target_hint(action.kind)).default_value(action.target.clone())
        });
        for input in [&label, &target] {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    this.store_actions(cx);
                }
            })
            .detach();
        }
        Row { action, label, target }
    }

    fn store_size(&mut self, cx: &mut Context<Self>) {
        let w = self.width.read(cx).value().trim().parse::<f32>().ok();
        let h = self.height.read(cx).value().trim().parse::<f32>().ok();
        app_settings::update(cx, |s| {
            if let Some(w) = w {
                s.window.width = w;
            }
            if let Some(h) = h {
                s.window.height = h;
            }
        });
    }

    /// 입력칸 내용을 버튼 목록에 옮기고 전역에 넣는다.
    fn store_actions(&mut self, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            row.action.label = row.label.read(cx).value().to_string();
            row.action.target = row.target.read(cx).value().to_string();
        }
        let actions = self.rows.iter().map(|r| r.action.clone()).collect();
        cx.set_global(QuickActions(actions));
        cx.notify();
    }

    fn set_placement(&mut self, placement: Placement, cx: &mut Context<Self>) {
        app_settings::update(cx, |s| s.window.placement = placement);
        self.message = Some(format!("다음에 켤 때 {} 에 놓아요", placement.label()).into());
        cx.notify();
    }

    fn set_topmost(&mut self, on: bool, cx: &mut Context<Self>) {
        app_settings::update(cx, |s| s.window.always_on_top = on);
        self.apply_now(cx);
    }

    fn apply_now(&mut self, cx: &mut Context<Self>) {
        self.store_size(cx);
        let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) else { return };
        let line = main.update(cx, |_, window, cx| app_settings::apply_now(window, cx)).unwrap_or_else(|_| "본 창이 없어요".into());
        self.message = Some(line.into());
        cx.notify();
    }

    fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rows.len() >= MAX_ACTIONS {
            self.message = Some(format!("버튼은 {MAX_ACTIONS}개까지예요").into());
        } else {
            let action = QuickAction { label: "새 버튼".into(), kind: QuickKind::Link, target: String::new(), args: String::new() };
            let row = Self::make_row(action, window, cx);
            self.rows.push(row);
        }
        self.store_actions(cx);
    }

    fn remove_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.rows.len() {
            self.rows.remove(index);
        }
        self.store_actions(cx);
    }

    fn move_row(&mut self, index: usize, up: bool, cx: &mut Context<Self>) {
        let other = if up { index.checked_sub(1) } else { Some(index + 1) };
        if let Some(other) = other.filter(|&o| o < self.rows.len()) {
            self.rows.swap(index, other);
        }
        self.store_actions(cx);
    }

    fn cycle_kind(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(index) {
            row.action.kind = next_kind(row.action.kind);
            let hint = target_hint(row.action.kind);
            row.target.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        }
        self.store_actions(cx);
    }
}

/// 둥근 알약 모양 고르기 버튼.
fn pill(label: &'static str, on: bool, accent: Hsla, fg_on: Hsla, border: Hsla) -> gpui_kit::Div {
    let d = div().px_3().py_1().rounded_full().text_xs().cursor_pointer().child(label);
    if on { d.bg(accent).text_color(fg_on) } else { d.border_1().border_color(border) }
}

fn small_button(label: &'static str, border: Hsla) -> gpui_kit::Div {
    div()
        .w(px(26.0))
        .h(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(border)
        .text_xs()
        .cursor_pointer()
        .child(label)
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = app_settings::get(cx);
        let theme = cx.theme();
        let accent = theme.primary;
        let on_accent = theme.primary_foreground;
        let muted = theme.muted_foreground;
        let border = theme.border;
        let card = theme.popover;
        let background = theme.background;
        let foreground = theme.foreground;

        let section = |title: &'static str, hint: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(px(14.0))
                .bg(card)
                .border_1()
                .border_color(border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
                        .child(div().text_xs().text_color(muted).child(hint)),
                )
        };
        let field = |label: &'static str| div().w(px(84.0)).text_xs().text_color(muted).child(label);

        let placements = Placement::ALL.map(|p| {
            pill(p.label(), settings.window.placement == p, accent, on_accent, border)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.set_placement(p, cx)))
        });
        let bar_positions = BarPosition::ALL.map(|p| {
            pill(p.label(), settings.quick_bar_position == p, accent, on_accent, border).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                    app_settings::update(cx, |s| s.quick_bar_position = p);
                    cx.notify();
                }),
            )
        });

        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let number = if i < 10 { format!("{}", (i + 1) % 10) } else { "·".into() };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(14.0)).text_xs().text_color(muted).child(number))
                    .child(
                        div()
                            .w(px(46.0))
                            .py_1()
                            .flex()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(accent)
                            .text_xs()
                            .text_color(accent)
                            .cursor_pointer()
                            .child(kind_label(row.action.kind))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.cycle_kind(i, w, cx))),
                    )
                    .child(div().w(px(120.0)).child(Input::new(&row.label).small()))
                    .child(div().flex_1().child(Input::new(&row.target).small()))
                    .child(small_button("↑", border).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.move_row(i, true, cx)),
                    ))
                    .child(small_button("↓", border).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.move_row(i, false, cx)),
                    ))
                    .child(small_button("×", border).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.remove_row(i, cx)),
                    ))
                    .into_any_element()
            })
            .collect();

        div()
            .id("settings")
            .size_full()
            .overflow_y_scroll()
            .bg(background)
            .text_color(foreground)
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(accent).child("설정"))
                    .children(self.message.clone().map(|m| div().text_xs().text_color(accent).child(m))),
            )
            .child(
                section("창 자리", "켤 때 본 창을 어디에 둘지 고르고, 지금 적용으로 바로 옮겨 볼 수 있어요")
                    .child(div().flex().flex_wrap().gap_2().children(placements))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(field("크기 (px)"))
                            .child(div().w(px(90.0)).child(Input::new(&self.width).small()))
                            .child(div().text_xs().text_color(muted).child("×"))
                            .child(div().w(px(90.0)).child(Input::new(&self.height).small()))
                            .child(div().text_xs().text_color(muted).child("절반·채우기는 크기를 무시해요")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                Switch::new("always-on-top")
                                    .checked(settings.window.always_on_top)
                                    .label("항상 위 (윈도우)")
                                    .on_click(cx.listener(|this, checked: &bool, _w, cx| this.set_topmost(*checked, cx))),
                            )
                            .child(
                                div()
                                    .px_4()
                                    .py_1()
                                    .rounded_full()
                                    .bg(accent)
                                    .text_color(on_accent)
                                    .text_xs()
                                    .cursor_pointer()
                                    .child("지금 적용")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| this.apply_now(cx))),
                            ),
                    ),
            )
            .child(
                section("빠른 실행 바", "Ctrl+Alt+Space 로 여는 버튼 줄. 종류를 누르면 바뀌고, 숫자는 단축키예요")
                    .child(div().flex().items_center().gap_2().child(field("띄울 자리")).children(bar_positions))
                    .child(div().flex().flex_col().gap_2().children(rows))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(pill("＋ 버튼 추가", false, accent, on_accent, border).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_row(w, cx)),
                            ))
                            .child(pill("바 열어 보기", true, accent, on_accent, border).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::quick_bar::toggle(cx)),
                            )),
                    ),
            )
    }
}
