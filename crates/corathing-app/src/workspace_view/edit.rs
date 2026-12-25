//! 보드 고치기: 위젯 추가·삭제·복제, 순서, 그룹, 맞춤, 잠금·숨기기와 고르기.
//! 바꾸기 바로 전에 `record` 로 되돌리기 기록을 남긴다.

use corathing_sdk::corathing_core::board::{Align, Arrange, Board, Distribute, SameSize, WidgetPlacement, permute, remove_indices};
use gpui_kit::{Context, Modifiers, Window};

use super::WorkspaceView;

/// 새 위젯을 둘 때 다른 위젯과 띄울 간격 (px).
pub(super) const GAP: u32 = 16;

/// 새 카드를 늘어놓을 너비 (px).
pub(super) fn board_width(window: &Window) -> u32 {
    (f32::from(window.viewport_size().width) as u32).saturating_sub(48)
}

impl WorkspaceView {
    /// `board` 의 빈 자리에 놓을 새 카드.
    pub(super) fn new_placement(&self, key: &'static str, board: &Board, window: &Window) -> WidgetPlacement {
        let factory = self.registry.find(key).expect("등록된 위젯이다");
        let (w, h) = factory.default_size();
        let rect = board.free_rect(w, h, board_width(window).max(w), GAP);
        let mut placement = WidgetPlacement::new(key, rect.normalized(board.snap), factory.default_state());
        placement.version = factory.config_version();
        placement
    }

    pub(super) fn add_widget(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.record(cx);
        let placement = self.new_placement(key, self.ws.current_board(), window);
        let slot = self.new_slot(&placement, window, cx);
        self.slots.push(slot);
        self.ws.current_board_mut().widgets.push(placement);
        self.selected = vec![self.slots.len() - 1];
        cx.notify();
    }

    pub(super) fn remove_many(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        self.record(cx);
        remove_indices(&mut self.slots, indices);
        self.ws.current_board_mut().remove_many(indices);
        self.selected.clear();
        cx.notify();
    }

    pub(super) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.selected.clone();
        if !picked.is_empty() {
            self.remove_many(&picked, cx);
        }
    }

    /// 레이어 순서를 바꾸고, 카드와 고른 것도 같이 맞춘다.
    pub(super) fn arrange(&mut self, how: Arrange, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        let order = self.ws.current_board_mut().arrange(&picked, how);
        permute(&mut self.slots, &order);
        self.selected = order.iter().enumerate().filter(|(_, old)| picked.contains(old)).map(|(new, _)| new).collect();
        cx.notify();
    }

    /// 고른 카드를 한 그룹으로 묶는다.
    pub(super) fn group_selected(&mut self, cx: &mut Context<Self>) {
        self.tool_menu = None;
        let picked = self.ws.current_board().expand_groups(&self.selected);
        if picked.len() < 2 {
            self.notice = Some("두 개 이상 골라야 묶을 수 있어요".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().group(&picked);
        self.selected = picked;
        cx.notify();
    }

    pub(super) fn ungroup_selected(&mut self, cx: &mut Context<Self>) {
        self.tool_menu = None;
        if self.selected.iter().all(|&i| self.ws.current_board().widgets.get(i).is_none_or(|w| w.group.is_none())) {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        self.ws.current_board_mut().ungroup(&picked);
        cx.notify();
    }

    /// 맞추기 (두 덩어리 이상, 그룹은 한 덩어리).
    pub(super) fn align(&mut self, how: Align, cx: &mut Context<Self>) {
        self.tidy("맞출 것이 없어요. 잠기지 않은 카드나 그룹을 두 개 이상 골라 주세요", |board, picked| board.align(picked, how), cx);
    }

    /// 같은 간격으로 늘어놓기 (세 덩어리 이상).
    pub(super) fn distribute(&mut self, how: Distribute, cx: &mut Context<Self>) {
        self.tidy(
            "간격을 맞추려면 잠기지 않은 카드나 그룹을 세 개 이상 골라 주세요 (이미 같은 간격이면 그대로예요)",
            |board, picked| board.distribute(picked, how),
            cx,
        );
    }

    /// 마지막에 고른 카드와 같은 크기로.
    pub(super) fn same_size(&mut self, how: SameSize, cx: &mut Context<Self>) {
        self.tidy(
            "크기를 바꿀 카드가 없어요. 카드를 두 개 이상 골라 주세요 (잠긴 카드와 그룹에 든 카드는 바꾸지 않아요)",
            |board, picked| board.same_size(picked, how),
            cx,
        );
    }

    /// `change` 가 바꾼 것이 있을 때만 되돌리기 기록을 남기고 보드에 넣는다. 없으면 `nothing` 을 알린다.
    fn tidy(&mut self, nothing: &'static str, change: impl Fn(&mut Board, &[usize]) -> usize, cx: &mut Context<Self>) {
        self.tool_menu = None;
        if change(&mut self.ws.current_board().clone(), &self.selected) == 0 {
            self.notice = Some(nothing.into());
        } else {
            self.notice = None;
            self.record(cx);
            change(self.ws.current_board_mut(), &self.selected);
        }
        cx.notify();
    }

    /// 고른 카드를 복제해 맨 위에 둔다. 복제본을 고른다.
    pub(super) fn duplicate(&mut self, indices: &[usize], dx: i32, dy: i32, window: &mut Window, cx: &mut Context<Self>) {
        if indices.is_empty() {
            return;
        }
        self.record(cx);
        let new = self.ws.current_board_mut().duplicate(indices, dx, dy);
        for &i in &new {
            let placement = self.ws.current_board().widgets[i].clone();
            let slot = self.new_slot(&placement, window, cx);
            self.slots.push(slot);
        }
        self.selected = new;
        cx.notify();
    }

    pub(super) fn nudge(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        let picked = self.selected.clone();
        if !picked.iter().any(|&i| self.ws.current_board().widgets.get(i).is_some_and(|w| !w.locked)) {
            return;
        }
        if !self.nudging {
            self.record(cx);
            self.nudging = true;
        }
        self.ws.current_board_mut().move_many(&picked, dx, dy);
        cx.notify();
    }

    /// 고른 카드가 하나라도 풀려 있으면 모두 잠그고, 모두 잠겨 있으면 푼다.
    pub(super) fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        let board = self.ws.current_board_mut();
        let lock = picked.iter().any(|&i| board.widgets.get(i).is_some_and(|w| !w.locked));
        for &i in &picked {
            if let Some(w) = board.widgets.get_mut(i) {
                w.locked = lock;
            }
        }
        cx.notify();
    }

    pub(super) fn set_locked(&mut self, index: usize, locked: bool, cx: &mut Context<Self>) {
        self.record(cx);
        if let Some(w) = self.ws.current_board_mut().widgets.get_mut(index) {
            w.locked = locked;
            cx.notify();
        }
    }

    /// 숨기면 고른 것에서도 뺀다 (보이지 않는 카드를 방향키로 옮기지 않게).
    pub(super) fn set_hidden(&mut self, index: usize, hidden: bool, cx: &mut Context<Self>) {
        self.record(cx);
        self.apply_hidden(index, hidden, cx);
    }

    pub(super) fn apply_hidden(&mut self, index: usize, hidden: bool, cx: &mut Context<Self>) {
        if let Some(w) = self.ws.current_board_mut().widgets.get_mut(index) {
            w.hidden = hidden;
            if hidden {
                self.selected.retain(|&i| i != index);
            }
            cx.notify();
        }
    }

    pub(super) fn hide_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        for index in self.selected.clone() {
            self.apply_hidden(index, true, cx);
        }
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let board = self.ws.current_board();
        self.selected = (0..board.widgets.len()).filter(|&i| !board.widgets[i].hidden).collect();
        cx.notify();
    }

    /// 레이어 목록에서 한 줄을 눌렀을 때. Shift·Ctrl 이면 더하거나 뺀다.
    pub(super) fn select_from_list(&mut self, index: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if modifiers.shift || modifiers.control {
            if let Some(pos) = self.selected.iter().position(|&i| i == index) {
                self.selected.remove(pos);
            } else {
                self.selected.push(index);
            }
        } else {
            self.selected = vec![index];
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
}
