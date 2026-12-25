//! 보드 탭에서 하는 일: 이름 바꾸기, 내보내기, 지우기.
//!
//! 고른 탭의 ▾ 나 오른쪽 클릭으로 메뉴를 열고, 두 번 누르면 바로 이름을 고친다.
//! 지운 보드는 되돌릴 수 없어서, 카드가 있으면 먼저 묻는다. 데이터소스는 그대로 남는다.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Window, div, px};

use super::WorkspaceView;
use super::from_file::Checked;
use crate::confirm::{answer_button, cover};
use crate::ui::{Palette, action_pill, dropdown, pill};

/// 지금 프로젝트의 보드 탭 하나에 하고 있는 일. 숫자는 탭의 자리다.
pub(super) enum TabWork {
    Menu(usize),
    Rename(usize, Entity<InputState>),
    AskRemove(usize),
    /// "＋ 보드" 옆의 메뉴.
    NewMenu,
    /// 보드 파일을 살펴본 결과를 보이는 중.
    FromFile(Checked),
}

/// 메뉴의 한 줄.
pub(super) fn menu_item(label: &'static str, color: Hsla, p: &Palette, cx: &Context<WorkspaceView>, run: impl Fn(&mut WorkspaceView, &mut Window, &mut Context<WorkspaceView>) + 'static) -> AnyElement {
    let hover = p.hover;
    let line = div().px_3().py_1p5().rounded_md().cursor_pointer().text_sm().text_color(color).hover(move |d| d.bg(hover)).child(label);
    answer_button(line, cx, run).into_any_element()
}

impl WorkspaceView {
    /// 보드 탭: 고른 탭에 밑줄.
    pub(super) fn board_tabs(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = *p;
        let project = &self.ws.projects[self.ws.selected_project];
        let tab = || div().pt_1().pb(px(6.0)).cursor_pointer().hover(move |d| d.text_color(p.foreground));
        let mut tabs: Vec<AnyElement> = Vec::new();
        for (i, board) in project.workflows.iter().enumerate() {
            let active = i == project.selected_workflow;
            if let Some(TabWork::Rename(at, input)) = &self.tab_work
                && *at == i
            {
                tabs.push(self.name_box(input, cx).into_any_element());
                continue;
            }
            let open_menu = move |this: &mut Self, _: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>| {
                cx.stop_propagation();
                let was_open = matches!(this.tab_work, Some(TabWork::Menu(at)) if at == i);
                this.select_workflow(i, w, cx);
                this.tab_work = (!was_open).then_some(TabWork::Menu(i));
                cx.notify();
            };
            let arrow = active.then(|| {
                div().px_1().text_xs().text_color(p.muted).hover(move |d| d.text_color(p.foreground)).child("▾").on_mouse_down(MouseButton::Left, cx.listener(open_menu))
            });
            let menu = matches!(self.tab_work, Some(TabWork::Menu(at)) if at == i).then(|| self.board_menu(i, &p, cx));
            tabs.push(
                tab()
                    .relative()
                    .flex()
                    .items_center()
                    .px_3()
                    .when(active, |d| d.pr_1())
                    .border_b_2()
                    .border_color(if active { p.foreground } else { gpui_kit::transparent_black() })
                    .text_color(if active { p.foreground } else { p.muted })
                    .child(SharedString::from(board.name.clone()))
                    .children(arrow)
                    .children(menu)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                            if event.click_count == 2 {
                                // 창이 이 누름으로 커서를 도로 가져가지 않게 한다.
                                cx.stop_propagation();
                                this.start_rename(i, w, cx);
                            } else {
                                this.select_workflow(i, w, cx);
                            }
                        }),
                    )
                    .on_mouse_down(MouseButton::Right, cx.listener(open_menu))
                    .into_any_element(),
            );
        }
        let menu = matches!(self.tab_work, Some(TabWork::NewMenu)).then(|| self.new_board_menu(&p, cx));
        tabs.push(
            tab()
                .pl_2()
                .text_color(p.muted)
                .child("＋ 보드")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_workflow(w, cx)))
                .into_any_element(),
        );
        let arrow = tab().relative().px(px(6.0)).text_xs().text_color(p.muted).child("▾").children(menu).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let was_open = matches!(this.tab_work, Some(TabWork::NewMenu));
                this.end_tab_work(cx);
                this.tab_work = (!was_open).then_some(TabWork::NewMenu);
                cx.notify();
            }),
        );
        tabs.push(arrow.into_any_element());
        tabs
    }

    fn board_menu(&self, index: usize, p: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let items = vec![
            menu_item("이름 바꾸기", p.foreground, p, cx, move |this, w, cx| this.start_rename(index, w, cx)),
            menu_item("파일로 복사하기", p.foreground, p, cx, move |this, _, cx| this.copy_board(index, cx)),
            menu_item("파일로 저장하기…", p.foreground, p, cx, move |this, w, cx| this.save_board(index, w, cx)),
            menu_item("지우기", p.danger, p, cx, move |this, w, cx| this.ask_remove(index, w, cx)),
        ];
        gpui_kit::deferred(dropdown(32.0, 160.0, items, p).left_0()).with_priority(1)
    }

    /// 이름을 고치는 칸. 엔터를 누르거나 다른 곳을 누르면 바꾸고, Esc 는 그만둔다.
    fn name_box(&self, input: &Entity<InputState>, cx: &Context<Self>) -> Div {
        div()
            .w(px(150.0))
            .pb_1()
            .child(Input::new(input).small())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.tab_work = None;
                    w.focus(&this.focus, cx);
                    cx.notify();
                }
            }))
    }

    pub(super) fn start_rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_workflow(index, window, cx);
        let name = self.ws.current_board().name.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            let entered = matches!(event, InputEvent::PressEnter { .. });
            if entered || matches!(event, InputEvent::Blur) {
                let name = input.read(cx).value().to_string();
                this.finish_rename(input.entity_id(), &name, cx);
            }
            if entered {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.tab_work = Some(TabWork::Rename(index, input));
        cx.notify();
    }

    /// 탭에서 하던 일을 끝낸다. 고치던 이름은 바꾼다.
    pub(super) fn end_tab_work(&mut self, cx: &mut Context<Self>) {
        if let Some(TabWork::Rename(_, input)) = &self.tab_work {
            let (id, name) = (input.entity_id(), input.read(cx).value().to_string());
            self.finish_rename(id, &name, cx);
        }
        self.tab_work = None;
    }

    /// 빈 이름이면 바꾸지 않는다. 그사이 그만두었거나 다른 칸을 열었으면 아무 일도 하지 않는다.
    fn finish_rename(&mut self, box_id: gpui_kit::EntityId, name: &str, cx: &mut Context<Self>) {
        let Some(TabWork::Rename(index, input)) = &self.tab_work else { return };
        if input.entity_id() != box_id {
            return;
        }
        let (index, name) = (*index, name.trim());
        self.tab_work = None;
        let project = self.ws.selected_project;
        if let Some(board) = self.ws.projects[project].workflows.get_mut(index).filter(|_| !name.is_empty()) {
            board.name = name.to_string();
            self.tell_choices(cx);
        }
        cx.notify();
    }

    /// 지우기를 눌렀다. 빈 보드는 묻지 않는다.
    pub(super) fn ask_remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.ws.projects[self.ws.selected_project].workflows.get(index) else { return };
        if board.widgets.is_empty() {
            return self.remove_board(index, window, cx);
        }
        window.focus(&self.focus, cx);
        self.tab_work = Some(TabWork::AskRemove(index));
        cx.notify();
    }

    /// 지금 프로젝트의 보드를 카드까지 지운다. 마지막 보드를 지우면 빈 보드가 하나 생긴다.
    pub(super) fn remove_board(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_work = None;
        self.drag = None;
        self.close_options(cx);
        // 버튼·단축키·규칙이 가리키는 보드를 알아야 새 보드가 지운 번호를 이어받지 않는다.
        self.gather(cx);
        let (project, open) = self.board_key();
        self.ws.remove_board(project, index);
        // 뒤의 보드들이 한 자리씩 당겨진다.
        self.parked = std::mem::take(&mut self.parked)
            .into_iter()
            .filter(|(key, _)| *key != (project, index))
            .map(|((p, b), slots)| ((p, if p == project && b > index { b - 1 } else { b }), slots))
            .collect();
        if index == open {
            self.slots = self.cards_of_board(window, cx);
            self.selected.clear();
            self.history.clear();
            self.nudging = false;
        }
        self.tell_choices(cx);
        cx.notify();
    }

    /// 보드를 지울지 묻는 창.
    pub(super) fn remove_question(&self, p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let Some(TabWork::AskRemove(index)) = self.tab_work else { return None };
        let board = self.ws.projects[self.ws.selected_project].workflows.get(index)?;
        let text = format!("'{}' 보드와 카드 {}장을 지울까요?", board.name, board.widgets.len());
        let keep = answer_button(pill("그만두기", false, p.border, p), cx, |this: &mut Self, _, cx| {
            this.tab_work = None;
            cx.notify();
        });
        let remove = answer_button(action_pill("지우기", p.danger, p), cx, move |this, w, cx| this.remove_board(index, w, cx));
        Some(cover(None, text.into(), Some("되돌릴 수 없어요. 데이터소스는 그대로 남아요.".into()), [keep, remove], p))
    }
}
