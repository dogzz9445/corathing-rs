//! 레이어 창: 위에 있는 카드부터 보여 주고, 줄마다 보임·숨김과 잠김·풀림을 바꾼다.

use corathing_sdk::corathing_core::board::WidgetPlacement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, MouseButton, MouseDownEvent, SharedString, Stateful, div, px};

use super::{Card, WorkspaceView};
use crate::ui::Palette;

/// 줄 오른쪽의 두 상태 버튼. `on` 이면 바탕을 칠한다.
fn switch(id: String, label: &'static str, on: bool, p: &Palette) -> Stateful<Div> {
    let p = *p;
    div()
        .id(SharedString::from(id))
        .px_1p5()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .when(on, |d| d.bg(p.chip).text_color(p.foreground))
        .when(!on, |d| d.text_color(p.muted))
        .hover(move |d| d.bg(p.hover))
        .child(label)
}

impl WorkspaceView {
    pub(super) fn layer_panel(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let widgets = &self.ws.current_board().widgets;
        let rows: Vec<AnyElement> = widgets.iter().enumerate().rev().map(|(i, w)| self.layer_row(i, w, p, cx)).collect();
        div()
            .w(px(250.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap_0p5()
            .p_2()
            .bg(p.chrome)
            .border_l_1()
            .border_color(p.border)
            .child(div().px_2().pb_1().text_xs().text_color(p.muted).child("레이어 (위에 있는 것부터)"))
            .when(rows.is_empty(), |d| d.child(div().px_2().text_sm().text_color(p.muted).child("위젯이 없어요")))
            .children(rows)
    }

    /// 제목, 없으면 위젯 이름, 만들지 못한 위젯은 key.
    fn layer_name(&self, index: usize, placement: &WidgetPlacement) -> SharedString {
        if let Some(title) = &placement.title {
            return title.clone().into();
        }
        match self.slots.get(index).map(|s| &s.card) {
            Some(Card::Widget { title, .. }) => title.clone(),
            Some(Card::Missing { key, .. } | Card::Failed { key, .. }) => key.clone(),
            None => placement.widget.clone().into(),
        }
    }

    fn layer_row(&self, index: usize, placement: &WidgetPlacement, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let p = *p;
        let (hidden, locked) = (placement.hidden, placement.locked);
        let selected = self.selected.contains(&index);
        let hide = switch(format!("hide-{index}"), if hidden { "숨김" } else { "보임" }, hidden, &p).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                this.set_hidden(index, !hidden, cx);
            }),
        );
        let lock = switch(format!("lock-{index}"), if locked { "잠김" } else { "풀림" }, locked, &p).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                this.set_locked(index, !locked, cx);
            }),
        );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .when(selected, |d| d.bg(p.picked))
            .when(!selected, |d| d.hover(move |d| d.bg(p.hover)))
            .when(hidden, |d| d.text_color(p.muted))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| this.select_from_list(index, e.modifiers, w, cx)),
            )
            .children(placement.group.map(|g| {
                div().px_1p5().rounded_md().border_1().border_color(p.border).text_xs().text_color(p.muted).child(format!("그룹 {g}"))
            }))
            .child(div().flex_1().truncate().child(self.layer_name(index, placement)))
            .child(div().flex().gap_0p5().child(hide).child(lock))
            .into_any_element()
    }
}
