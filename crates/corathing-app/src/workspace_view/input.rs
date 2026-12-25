//! 마우스와 키보드: 카드·빈 곳을 누르고 끌고 놓기, 단축키.

use corathing_sdk::corathing_core::board::Arrange;
use gpui_kit::{Context, KeyDownEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window};

use super::WorkspaceView;
use super::boards::TabWork;
use super::drag::{ClickAction, DRAG_THRESHOLD, Drag, DragKind, Moving, round};

/// 복제할 때 비켜 놓는 거리 (px).
pub(super) const DUPLICATE_OFFSET: i32 = 16;

impl WorkspaceView {
    /// 창 좌표를 캔버스 좌표로.
    fn to_canvas(&self, position: Point<Pixels>) -> (i32, i32) {
        let origin = self.canvas_bounds.get().origin;
        (round(position.x - origin.x), round(position.y - origin.y))
    }

    /// 카드 머리를 눌렀을 때: 고르고, 옮기기를 준비한다.
    pub(super) fn press_card(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.add_menu_open = false;
        window.focus(&self.focus, cx);
        self.tool_menu = None;
        let toggle = event.modifiers.shift || event.modifiers.control;
        let was_selected = self.selected.contains(&index);
        // 그룹에 든 카드는 그룹 전체를 고른다.
        let members = self.ws.current_board().expand_groups(&[index]);
        let click = match (toggle, was_selected) {
            (true, true) => ClickAction::Deselect(index),
            (true, false) => {
                for m in members {
                    if !self.selected.contains(&m) {
                        self.selected.push(m);
                    }
                }
                ClickAction::Nothing
            }
            (false, true) => ClickAction::SelectOnly(index),
            (false, false) => {
                self.selected = members;
                ClickAction::Nothing
            }
        };
        let board = self.ws.current_board();
        let mut indices: Vec<usize> = self.selected.iter().copied().filter(|&i| !board.widgets[i].locked).collect();
        // 잠긴 카드를 잡으면 아무것도 옮기지 않는다 (끌어도 문턱을 넘지 않는다).
        if board.widgets[index].locked {
            indices.clear();
        }
        let origins = indices.iter().map(|&i| board.widgets[i].rect).collect();
        self.drag = Some(Drag {
            kind: DragKind::Move { anchor: index, indices, origins },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click,
        });
        cx.notify();
    }

    pub(super) fn press_grip(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let placement = &self.ws.current_board().widgets[index];
        if placement.locked {
            return;
        }
        self.selected = vec![index];
        self.drag = Some(Drag {
            kind: DragKind::Resize { index, origin: placement.rect },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click: ClickAction::Nothing,
        });
        cx.notify();
    }

    /// 카드 안(머리가 아닌 곳)을 눌렀을 때: 입력칸은 그대로 쓰게 두고 고르기만 한다.
    pub(super) fn press_card_body(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.add_menu_open {
            self.add_menu_open = false;
        }
        self.tool_menu = None;
        let members = self.ws.current_board().expand_groups(&[index]);
        if event.modifiers.shift || event.modifiers.control {
            for m in members {
                if !self.selected.contains(&m) {
                    self.selected.push(m);
                }
            }
        } else if !self.selected.contains(&index) || self.selected.len() != members.len() {
            self.selected = members;
        }
        cx.notify();
    }

    /// 빈 곳을 눌렀을 때: 고르기를 풀고(Shift·Ctrl 이면 그대로) 사각형으로 고르기를 시작한다.
    pub(super) fn press_canvas(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.tool_menu = None;
        let additive = event.modifiers.shift || event.modifiers.control;
        if !additive {
            self.selected.clear();
        }
        self.drag = Some(Drag {
            kind: DragKind::Marquee { start: self.to_canvas(event.position), additive, base: self.selected.clone() },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click: ClickAction::Nothing,
        });
        cx.notify();
    }

    pub(super) fn on_drag_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.delta = event.position - drag.start;
            drag.modifiers = event.modifiers;
            if !drag.moved {
                let (dx, dy) = (f32::from(drag.delta.x), f32::from(drag.delta.y));
                let locked = matches!(&drag.kind, DragKind::Move { indices, .. } if indices.is_empty());
                drag.moved = !locked && dx.hypot(dy) >= DRAG_THRESHOLD;
            }
            if drag.moved {
                cx.notify();
            }
        }
    }

    pub(super) fn on_drag_end(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut drag) = self.drag.take() else { return };
        drag.modifiers = event.modifiers;
        if !drag.moved {
            match drag.click {
                ClickAction::SelectOnly(i) => self.selected = self.ws.current_board().expand_groups(&[i]),
                ClickAction::Deselect(i) => {
                    let members = self.ws.current_board().expand_groups(&[i]);
                    self.selected.retain(|s| !members.contains(s));
                }
                ClickAction::Nothing => {}
            }
            cx.notify();
            return;
        }
        let board = self.ws.current_board();
        let plan = drag.plan(&board.widgets, board.snap);
        if let Some(Moving { indices, delta: (dx, dy), copy, .. }) = plan.moving {
            if copy {
                // Ctrl 을 누른 채 놓으면 원본은 두고 복제본을 그 자리에 놓는다.
                self.duplicate(&indices, dx, dy, window, cx);
            } else if (dx, dy) != (0, 0) {
                self.record(cx);
                self.ws.current_board_mut().move_many(&indices, dx, dy);
            }
        }
        if let Some((index, rect)) = plan.resizing
            && self.ws.current_board().widgets.get(index).is_some_and(|w| w.rect != rect)
        {
            self.record(cx);
            self.ws.current_board_mut().widgets[index].rect = rect;
        }
        if let (DragKind::Marquee { additive, base, .. }, Some(area)) = (&drag.kind, drag.marquee()) {
            let board = self.ws.current_board();
            let mut picked = if *additive { base.clone() } else { Vec::new() };
            for i in board.hit(&area) {
                if !picked.contains(&i) {
                    picked.push(i);
                }
            }
            self.selected = board.expand_groups(&picked);
        }
        cx.notify();
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 묻는 동안에는 Esc 로 그만두는 것 말고는 받지 않는다.
        if corathing_sdk::live::pending_question(cx).is_some() {
            if event.keystroke.key == "escape" {
                corathing_sdk::live::answer(false, cx);
            }
            return;
        }
        if matches!(self.tab_work, Some(TabWork::AskRemove(_) | TabWork::Menu(_) | TabWork::NewMenu | TabWork::FromFile(_))) {
            if event.keystroke.key == "escape" {
                self.tab_work = None;
                cx.notify();
            }
            return;
        }
        // 카드 안의 입력칸이 키를 받고 있으면 건드리지 않는다.
        if !self.focus.is_focused(window) {
            return;
        }
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        if key == "escape" {
            if self.tool_menu.take().is_some() {
                cx.notify();
                return;
            }
            if self.drag.take().is_none() {
                self.selected.clear();
            }
            cx.notify();
            return;
        }
        if self.drag.is_some() {
            return;
        }
        let step = if m.shift { 10 } else { 1 };
        match (ctrl, key) {
            (false, "left") => self.nudge(-step, 0, cx),
            (false, "right") => self.nudge(step, 0, cx),
            (false, "up") => self.nudge(0, -step, cx),
            (false, "down") => self.nudge(0, step, cx),
            (false, "delete" | "backspace") => self.remove_selected(cx),
            (true, "a") => self.select_all(cx),
            (true, "d") => {
                let picked = self.selected.clone();
                self.duplicate(&picked, DUPLICATE_OFFSET, DUPLICATE_OFFSET, window, cx);
            }
            (true, "l") => self.toggle_lock(cx),
            (true, "g") if m.shift => self.ungroup_selected(cx),
            (true, "g") => self.group_selected(cx),
            (true, "z") if m.shift => self.redo(window, cx),
            (true, "z") => self.undo(window, cx),
            (true, "y") => self.redo(window, cx),
            (true, "]" | "}") => self.arrange(if m.shift { Arrange::ToFront } else { Arrange::Forward }, cx),
            (true, "[" | "{") => self.arrange(if m.shift { Arrange::ToBack } else { Arrange::Backward }, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}
