//! 되돌리기·다시 하기: 지금 보드의 배치만 기억한다. 위젯 안의 글은 되돌리지 않는다.

use corathing_sdk::corathing_core::board::WidgetPlacement;
use gpui_kit::{Context, Window};

use super::{Card, WorkspaceView};

/// 되돌리기용 보드 배치. 카드마다 붙인 번호로 화면 카드를 다시 이어 붙인다.
pub(super) type Snapshot = Vec<(u64, WidgetPlacement)>;

impl WorkspaceView {
    /// 지금 배치를 남긴다. 바꾸기 바로 전에 부른다.
    pub(super) fn snapshot(&mut self, cx: &Context<Self>) -> Snapshot {
        self.sync_states(cx);
        self.ids.iter().copied().zip(self.ws.current_board().widgets.iter().cloned()).collect()
    }

    pub(super) fn record(&mut self, cx: &Context<Self>) {
        let snap = self.snapshot(cx);
        self.history.record(snap);
        self.nudging = false;
        self.last_option_key = None;
    }

    /// 남겨 둔 배치로 돌아간다. 남아 있는 카드는 그대로 쓰고(글·타이머 등 지금 상태 유지), 지운 카드만 새로 만든다.
    pub(super) fn restore(&mut self, target: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let current: Vec<WidgetPlacement> = self.ws.current_board().widgets.clone();
        let mut old_cards: Vec<Option<Card>> = self.cards.drain(..).map(Some).collect();
        let old_ids = std::mem::take(&mut self.ids);
        let selected_ids: Vec<u64> = self.selected.iter().filter_map(|&i| old_ids.get(i).copied()).collect();
        let mut placements = Vec::with_capacity(target.len());
        for (id, mut placement) in target {
            let card = match old_ids.iter().position(|&o| o == id) {
                Some(pos) => {
                    placement.state = current[pos].state.clone();
                    old_cards[pos].take().expect("카드 번호가 겹치지 않는다")
                }
                None => self.make_card(&placement, window, cx),
            };
            self.cards.push(card);
            self.ids.push(id);
            placements.push(placement);
        }
        self.ws.current_board_mut().widgets = placements;
        self.selected = self.ids.iter().enumerate().filter(|(_, id)| selected_ids.contains(id)).map(|(i, _)| i).collect();
        self.nudging = false;
        cx.notify();
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        let now = self.snapshot(cx);
        if let Some(before) = self.history.undo(now) {
            self.restore(before, window, cx);
        }
    }

    pub(super) fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        let now = self.snapshot(cx);
        if let Some(after) = self.history.redo(now) {
            self.restore(after, window, cx);
        }
    }
}
