//! 캔버스: 카드와, 끄는 동안의 놓일 자리·맞춤선·그룹 테두리.

use corathing_sdk::corathing_core::board::{Rect, WidgetPlacement};
use corathing_sdk::corathing_core::guides::Guide;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, Window, canvas, div, px};

use super::drag::{Drag, DragPlan};
use super::{Card, WorkspaceView};
use crate::ui::{Palette, action_pill};

/// 카드 모서리 둥글기.
const RADIUS: Pixels = px(14.0);
/// 그룹 점선을 카드에서 띄우는 거리.
const GROUP_MARGIN: Pixels = px(6.0);

/// 캔버스 좌표의 사각형 자리에 놓이는 빈 요소.
fn at(rect: Rect) -> Div {
    div()
        .absolute()
        .left(px(rect.x as f32))
        .top(px(rect.y as f32))
        .w(px(rect.width as f32))
        .h(px(rect.height as f32))
}

/// 끄는 카드가 놓일 자리와, 그 위에 붙는 좌표 표시.
fn drop_outline(rect: Rect, label: Option<String>, p: &Palette) -> AnyElement {
    at(rect)
        .rounded(RADIUS)
        .border_2()
        .border_dashed()
        .border_color(p.accent)
        .children(label.map(|label| {
            div()
                .absolute()
                .top(px(-26.0))
                .left_0()
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(p.accent)
                .text_xs()
                .text_color(p.on_accent)
                .whitespace_nowrap()
                .child(label)
        }))
        .into_any_element()
}

fn guide_line(g: &Guide, p: &Palette) -> AnyElement {
    let length = px((g.to - g.from).max(1) as f32);
    let (pos, from) = (px(g.pos as f32), px(g.from as f32));
    let line = if g.vertical {
        div().absolute().left(pos).top(from).w(px(1.0)).h(length)
    } else {
        div().absolute().top(pos).left(from).h(px(1.0)).w(length)
    };
    line.bg(p.warning).into_any_element()
}

impl WorkspaceView {
    /// 스크롤되는 보드.
    pub(super) fn canvas(&self, p: &Palette, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let board = self.ws.current_board();
        // 끄는 중이면 카드마다 보일 자리를 정한다.
        let active = self.drag.as_ref().filter(|d| d.moved);
        let plan = active.map(|d| d.plan(&board.widgets, board.snap)).unwrap_or_default();

        let mut cards: Vec<AnyElement> = Vec::new();
        let mut lifted: Vec<AnyElement> = Vec::new();
        for (index, (placement, slot)) in board.widgets.iter().zip(&self.slots).enumerate() {
            if placement.hidden {
                continue;
            }
            let (shown, dragging) = plan.shown(index, placement.rect);
            let element = self.card(index, placement, &slot.card, shown, dragging, p, cx);
            // 끄는 카드는 다른 카드 위에 그린다 (놓으면 레이어 순서는 그대로).
            if dragging { lifted.push(element) } else { cards.push(element) }
        }
        cards.extend(lifted);

        let (mut extent_w, mut extent_h) = board.extent();
        let mut overlays: Vec<AnyElement> = Vec::new();
        match active {
            Some(drag) => {
                for (rect, label) in drop_rects(drag, &plan, &board.widgets) {
                    extent_w = extent_w.max(rect.right());
                    extent_h = extent_h.max(rect.bottom());
                    overlays.push(drop_outline(rect, label, p));
                }
                overlays.extend(drag.marquee().map(|area| {
                    at(area).rounded(px(4.0)).border_1().border_color(p.accent).bg(p.accent.opacity(0.12)).into_any_element()
                }));
            }
            None => overlays.extend(self.group_outlines(p)),
        }
        overlays.extend(plan.guides.iter().map(|g| guide_line(g, p)));

        let bounds_cell = self.canvas_bounds.clone();
        let bounds_probe = canvas(move |bounds, _, _| bounds_cell.set(bounds), |_, _, _, _| {}).absolute().size_full();
        let viewport = window.viewport_size();
        div().id("board-scroll").flex_1().overflow_scroll().p_6().child(
            div()
                .relative()
                .w(px((extent_w + 40) as f32).max(viewport.width - px(48.0)))
                .h(px((extent_h + 80) as f32).max(viewport.height - px(170.0)))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, w, cx| this.press_canvas(e, w, cx)))
                .child(bounds_probe)
                .children(cards)
                .children(overlays),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        index: usize,
        placement: &WidgetPlacement,
        card: &Card,
        shown: Rect,
        dragging: bool,
        p: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let selected = self.selected.contains(&index);
        let locked = placement.locked;
        let group = SharedString::from(format!("card-{index}"));
        let grip = div()
            .absolute()
            .right(px(4.0))
            .bottom(px(4.0))
            .size(px(12.0))
            .cursor_nwse_resize()
            .when(!selected, |d| d.invisible().group_hover(group.clone(), |d| d.visible()))
            .border_r_2()
            .border_b_2()
            .rounded_br(px(6.0))
            .border_color(if selected { p.accent } else { p.muted })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| this.press_grip(index, e, w, cx)));
        at(shown)
            .group(group.clone())
            .flex()
            .flex_col()
            .bg(p.card)
            .when(selected, |d| d.border_2().border_color(p.accent))
            .when(!selected, |d| d.border_1().border_color(if dragging { p.accent } else { p.border }))
            .rounded(RADIUS)
            .shadow_md()
            .when(dragging, |d| d.opacity(0.9).shadow_lg())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _w, cx| this.press_card_body(index, e, cx)))
            .child(self.card_header(index, placement, card.title(placement), group, p, cx))
            .child(div().flex_1().px_3().pb_3().child(self.card_body(index, placement, card, p, cx)))
            .when(!locked, |d| d.child(grip))
            .into_any_element()
    }

    /// 카드 머리: 잡고 옮기는 곳, 제목, 마우스를 올리면 보이는 ⚙ 와 ×.
    fn card_header(
        &self,
        index: usize,
        placement: &WidgetPlacement,
        title: SharedString,
        group: SharedString,
        p: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let p = *p;
        let locked = placement.locked;
        let round_button = || {
            div()
                .invisible()
                .group_hover(group.clone(), |d| d.visible())
                .size(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
        };
        let gear = round_button()
            .id(SharedString::from(format!("gear-{index}")))
            .hover(move |d| d.bg(p.hover).text_color(p.foreground))
            .child("⚙")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.open_options(index, w, cx);
                }),
            );
        let remove = round_button()
            .when(locked, |d| d.hidden())
            .hover(move |d| d.bg(p.danger).text_color(p.on_danger))
            .child("×")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    this.remove_many(&[index], cx);
                }),
            );
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(30.0))
            .pl_3()
            .pr_2()
            .text_xs()
            .text_color(p.muted)
            .when(!locked, |d| d.cursor_move())
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| this.press_card(index, e, w, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(6.0)).rounded_full().bg(if locked { p.muted } else { p.accent }))
                    .child(title)
                    .when(locked, |d| d.child(div().px_1p5().rounded_md().bg(p.chip).child("잠김"))),
            )
            .child(div().flex().items_center().gap_0p5().child(gear).child(remove))
    }

    fn card_body(&self, index: usize, placement: &WidgetPlacement, card: &Card, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let error = match card {
            Card::Missing { key, why } => {
                let text = match why {
                    Some(why) => format!("{why} 보이지 않아요. 내용은 그대로 있어요."),
                    None => format!("{key} — 상태는 보존됨"),
                };
                return div().text_sm().text_color(p.muted).child(text).into_any_element();
            }
            Card::Widget { instance, .. } => match instance.failed() {
                Some(error) => error,
                None => return instance.element(),
            },
            Card::Failed { error, .. } => error.to_string(),
        };
        let retry = action_pill("다시 켜기", p.accent, p).flex_none().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                this.restart_card(index, w, cx);
            }),
        );
        // 작은 카드에서도 버튼이 보이도록 버튼을 위에 둔다.
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_color(p.muted)
            .child(div().flex().items_center().justify_between().gap_2().text_sm().child("오류로 멈췄어요").child(retry))
            .child(div().text_xs().child("저장된 내용은 그대로예요."))
            .child(div().text_xs().child(format!("{}: {error}", placement.widget)))
            .into_any_element()
    }

    /// 고른 카드가 든 그룹은 그룹 전체를 점선으로 감싼다.
    fn group_outlines(&self, p: &Palette) -> Vec<AnyElement> {
        let widgets = &self.ws.current_board().widgets;
        let mut groups: Vec<u32> = Vec::new();
        for g in self.selected.iter().filter_map(|&i| widgets.get(i)?.group) {
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
        groups
            .into_iter()
            .filter_map(|g| {
                let bounds = widgets.iter().filter(|w| w.group == Some(g) && !w.hidden).map(|w| w.rect).reduce(|a, b| a.union(&b))?;
                let outline = div()
                    .absolute()
                    .left(px(bounds.x as f32) - GROUP_MARGIN)
                    .top(px(bounds.y as f32) - GROUP_MARGIN)
                    .w(px(bounds.width as f32) + GROUP_MARGIN * 2.0)
                    .h(px(bounds.height as f32) + GROUP_MARGIN * 2.0)
                    .rounded(px(18.0))
                    .border_1()
                    .border_dashed()
                    .border_color(p.accent.opacity(0.7))
                    .child(
                        div()
                            .absolute()
                            .top(px(-20.0))
                            .right(px(8.0))
                            .px_1p5()
                            .rounded_md()
                            .bg(p.background)
                            .text_xs()
                            .text_color(p.accent)
                            .child(format!("그룹 {g}")),
                    );
                Some(outline.into_any_element())
            })
            .collect()
    }
}

impl Card {
    /// 카드 머리에 쓸 이름: 사용자가 붙인 제목이 먼저다.
    fn title(&self, placement: &WidgetPlacement) -> SharedString {
        if let Some(title) = &placement.title {
            return title.clone().into();
        }
        match self {
            Card::Widget { instance, .. } if instance.failed().is_some() => "오류".into(),
            Card::Widget { title, .. } => title.clone(),
            Card::Missing { .. } => "없는 위젯".into(),
            Card::Failed { .. } => "오류".into(),
        }
    }
}

/// 놓일 자리들과 표시할 글 (옮길 때는 잡은 카드에만 붙인다).
fn drop_rects(drag: &Drag, plan: &DragPlan, widgets: &[WidgetPlacement]) -> Vec<(Rect, Option<String>)> {
    let mut out = Vec::new();
    if let Some(moving) = &plan.moving {
        for &i in &moving.indices {
            let r = widgets[i].rect;
            let target = Rect { x: (r.x + moving.delta.0).max(0), y: (r.y + moving.delta.1).max(0), ..r };
            out.push((target, (i == moving.anchor).then(|| drag.move_label(target, moving))));
        }
    }
    if let Some((_, rect)) = plan.resizing {
        out.push((rect, Some(drag.resize_label(rect))));
    }
    out
}
