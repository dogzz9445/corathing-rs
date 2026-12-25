//! 맨 위 두 줄: 제목줄을 겸하는 프로젝트 탭 줄과, 보드 탭 줄.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, MouseButton, MouseDownEvent, SharedString, Window, div, px};

use super::WorkspaceView;
use crate::chrome;
use crate::ui::{Palette, dropdown};

impl WorkspaceView {
    /// 맨 윗줄이 제목줄을 겸한다: 끌기 영역, 탭, 버튼, 오른쪽 끝에 창 버튼.
    pub(super) fn title_row(&self, p: &Palette, window: &Window, cx: &Context<Self>) -> Div {
        let logo = chrome::drag_area()
            .pl_5()
            .pr_4()
            .text_lg()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(p.foreground)
            .child("Corathing");
        let tabs = div().flex().items_center().gap_1().p_1().rounded_full().bg(p.chip).children(self.project_tabs(p, cx));
        div()
            .flex()
            .items_start()
            .bg(p.chrome)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(chrome::drag_area().w_full().h(px(12.0)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .pt_1()
                            .pb_2()
                            .child(div().flex().items_center().child(logo).child(tabs))
                            // 탭과 버튼 사이 빈 곳도 잡고 끌 수 있다.
                            .child(chrome::drag_area().flex_1().min_w(px(24.0)).h(px(34.0)))
                            .child(self.window_buttons(p, cx)),
                    ),
            )
            .child(chrome::main_buttons(window, cx))
    }

    /// 보드 탭과, 오른쪽에 정렬 도구.
    pub(super) fn board_row(&self, p: &Palette, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap_1()
            .px_5()
            .bg(p.chrome)
            .border_b_1()
            .border_color(p.border)
            .text_sm()
            .child(div().flex().items_end().gap_1().children(self.board_tabs(p, cx)))
            .child(div().flex().items_center().gap_0p5().pb_1().children(self.toolbar(p, cx)))
    }

    /// 프로젝트 탭: 알약 모양 묶음.
    fn project_tabs(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = *p;
        let tab = || div().py_1().rounded_full().cursor_pointer().text_sm();
        let mut tabs: Vec<AnyElement> = Vec::new();
        for (i, project) in self.ws.projects.iter().enumerate() {
            let active = i == self.ws.selected_project;
            tabs.push(
                tab()
                    .px_3()
                    .when(active, |d| d.bg(p.picked).text_color(p.foreground))
                    .when(!active, |d| d.text_color(p.muted).hover(|d| d.text_color(p.foreground)))
                    .child(SharedString::from(project.name.clone()))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select_project(i, w, cx)))
                    .into_any_element(),
            );
        }
        tabs.push(
            tab()
                .px_2()
                .text_color(p.muted)
                .hover(|d| d.text_color(p.foreground))
                .child("＋")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_project(w, cx)))
                .into_any_element(),
        );
        tabs
    }

    /// 보드 탭: 고른 탭에 밑줄.
    fn board_tabs(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = *p;
        let project = &self.ws.projects[self.ws.selected_project];
        let tab = || div().pt_1().pb(px(6.0)).cursor_pointer().hover(move |d| d.text_color(p.foreground));
        let mut tabs: Vec<AnyElement> = Vec::new();
        for (i, board) in project.workflows.iter().enumerate() {
            let active = i == project.selected_workflow;
            tabs.push(
                tab()
                    .px_3()
                    .border_b_2()
                    .border_color(if active { p.foreground } else { gpui_kit::transparent_black() })
                    .text_color(if active { p.foreground } else { p.muted })
                    .child(SharedString::from(board.name.clone()))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select_workflow(i, w, cx)))
                    .into_any_element(),
            );
        }
        tabs.push(
            tab()
                .px_2()
                .text_color(p.muted)
                .child("＋ 보드")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_workflow(w, cx)))
                .into_any_element(),
        );
        tabs
    }

    /// 윗줄 오른쪽: 위젯 추가, 빠른 실행 바, 데이터소스, 설정.
    fn window_buttons(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let p = *p;
        let button = |label: &'static str| div().px_3().py_1().rounded_full().cursor_pointer().text_xs().child(label);
        let outlined = |label: &'static str| button(label).border_1().border_color(p.border).hover(move |d| d.bg(p.hover));
        div()
            .flex()
            .gap_2()
            .pl_5()
            .child(self.add_menu(&p, cx))
            .child(
                button("빠른 실행 바")
                    .bg(p.chip)
                    .hover(move |d| d.bg(p.hover))
                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::quick_bar::toggle(cx))),
            )
            .child(
                outlined("데이터소스")
                    .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::sources_view::open(None, cx))),
            )
            .child(
                outlined("설정").on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::settings_view::open(cx))),
            )
    }

    /// "＋ 위젯" 을 누르면 등록된 위젯 목록이 펼쳐진다.
    fn add_menu(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let p = *p;
        let button = div()
            .px_3()
            .py_1()
            .rounded_full()
            .bg(p.chip)
            .cursor_pointer()
            .text_xs()
            .text_color(p.foreground)
            .hover(move |d| d.bg(p.hover))
            .child("＋ 위젯")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    this.add_menu_open = !this.add_menu_open;
                    cx.notify();
                }),
            );
        let menu = self.add_menu_open.then(|| {
            let items = self
                .registry
                .widgets()
                .iter()
                .map(|w| (w.key(), w.display_name()))
                .map(|(key, name)| {
                    div()
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(p.foreground)
                        .hover(move |d| d.bg(p.hover))
                        .child(name)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                                cx.stop_propagation();
                                this.add_menu_open = false;
                                this.add_widget(key, w, cx);
                            }),
                        )
                        .into_any_element()
                })
                .collect();
            gpui_kit::deferred(dropdown(32.0, 180.0, items, &p).right_0()).with_priority(1)
        });
        div().relative().child(button).children(menu)
    }
}
