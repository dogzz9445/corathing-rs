//! 보드 고치기: 위젯 추가·삭제·복제, 순서, 그룹, 맞춤, 잠금·숨기기와 고르기.
//! 바꾸기 바로 전에 `record` 로 되돌리기 기록을 남긴다.

use corathing_sdk::corathing_core::board::{Align, Arrange, Distribute};
use gpui_kit::{Context, Modifiers, Window};

use super::WorkspaceView;

/// 새 위젯을 둘 때 다른 위젯과 띄울 간격 (px).
const GAP: u32 = 16;

/// `order[새 자리] = 옛 자리` 대로 목록을 섞는다.
fn permute<T>(items: &mut Vec<T>, order: &[usize]) {
    if order.len() != items.len() {
        return;
    }
    let mut old: Vec<Option<T>> = items.drain(..).map(Some).collect();
    items.extend(order.iter().filter_map(|&i| old.get_mut(i).and_then(Option::take)));
}

impl WorkspaceView {
    pub(super) fn add_widget(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(factory) = self.registry.find(key) else { return };
        let (w, h) = factory.default_size();
        let state = factory.default_state();
        self.record(cx);
        let area = (f32::from(window.viewport_size().width) as u32).saturating_sub(48).max(w);
        let board = self.ws.current_board_mut();
        let rect = board.free_rect(w, h, area, GAP);
        let index = board.add_widget(key, rect, state);
        let placement = board.widgets[index].clone();
        let card = self.make_card(&placement, window, cx);
        self.cards.push(card);
        let id = self.new_id();
        self.ids.push(id);
        self.selected = vec![index];
        cx.notify();
    }

    pub(super) fn remove_many(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        self.record(cx);
        let mut i = 0;
        self.cards.retain(|_| {
            let keep = !indices.contains(&i);
            i += 1;
            keep
        });
        let mut i = 0;
        self.ids.retain(|_| {
            let keep = !indices.contains(&i);
            i += 1;
            keep
        });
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
        permute(&mut self.cards, &order);
        permute(&mut self.ids, &order);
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
        self.tool_menu = None;
        let picked = self.selected.clone();
        let mut trial = self.ws.current_board().clone();
        if trial.align(&picked, how) == 0 {
            self.notice = Some("맞출 것이 없어요. 잠기지 않은 카드나 그룹을 두 개 이상 골라 주세요".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().align(&picked, how);
        cx.notify();
    }

    /// 같은 간격으로 늘어놓기 (세 덩어리 이상).
    pub(super) fn distribute(&mut self, how: Distribute, cx: &mut Context<Self>) {
        self.tool_menu = None;
        let picked = self.selected.clone();
        let mut trial = self.ws.current_board().clone();
        if trial.distribute(&picked, how) == 0 {
            self.notice = Some("간격을 맞추려면 잠기지 않은 카드나 그룹을 세 개 이상 골라 주세요 (이미 같은 간격이면 그대로예요)".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().distribute(&picked, how);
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
            let card = self.make_card(&placement, window, cx);
            self.cards.push(card);
            let id = self.new_id();
            self.ids.push(id);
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
