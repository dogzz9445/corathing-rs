//! 보드 화면: 격자 위에 위젯 카드를 놓는다. 0단계라 배치 바꾸기·저장은 아직 없다.

use std::panic::{AssertUnwindSafe, catch_unwind};

use corathing_sdk::Registry;
use corathing_sdk::corathing_core::board::{Board, WidgetPlacement};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, SharedString, Window, div, px};

const CELL_W: f32 = 200.0;
const CELL_H: f32 = 150.0;
const GAP: f32 = 12.0;

enum Card {
    Widget { title: SharedString, view: AnyView },
    /// 등록되지 않은 위젯. 상태는 보드 파일에 그대로 둔다.
    Missing { key: SharedString },
    Failed { key: SharedString },
}

struct Placed {
    placement: WidgetPlacement,
    card: Card,
}

pub struct BoardView {
    name: SharedString,
    placed: Vec<Placed>,
    plugin_lines: Vec<SharedString>,
}

impl BoardView {
    pub fn new(board: Board, registry: &Registry, plugin_lines: Vec<String>, window: &mut Window, cx: &mut App) -> Self {
        let placed = board
            .widgets
            .into_iter()
            .map(|placement| {
                let card = match registry.find(&placement.widget) {
                    Some(factory) => {
                        let made = catch_unwind(AssertUnwindSafe(|| factory.create(&placement.state, window, cx)));
                        match made {
                            Ok(view) => Card::Widget { title: factory.display_name().into(), view },
                            Err(_) => Card::Failed { key: placement.widget.clone().into() },
                        }
                    }
                    None => Card::Missing { key: placement.widget.clone().into() },
                };
                Placed { placement, card }
            })
            .collect();
        Self {
            name: board.name.into(),
            placed,
            plugin_lines: plugin_lines.into_iter().map(Into::into).collect(),
        }
    }
}

impl Render for BoardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let border = theme.border;
        let muted = theme.muted_foreground;
        let background = theme.background;
        let foreground = theme.foreground;

        let cards = self.placed.iter().map(|placed| {
            let p = &placed.placement;
            let (title, body): (SharedString, gpui_kit::AnyElement) = match &placed.card {
                Card::Widget { title, view } => (title.clone(), view.clone().into_any_element()),
                Card::Missing { key } => (
                    "없는 위젯".into(),
                    div().text_color(muted).child(format!("{key} — 상태는 보존됨")).into_any_element(),
                ),
                Card::Failed { key } => (
                    "오류".into(),
                    div().text_color(muted).child(format!("{key} 를 만드는 중 panic")).into_any_element(),
                ),
            };
            div()
                .absolute()
                .left(px(p.column as f32 * (CELL_W + GAP)))
                .top(px(p.row as f32 * (CELL_H + GAP)))
                .w(px(p.width as f32 * CELL_W + (p.width.saturating_sub(1)) as f32 * GAP))
                .h(px(p.height as f32 * CELL_H + (p.height.saturating_sub(1)) as f32 * GAP))
                .flex()
                .flex_col()
                .border_1()
                .border_color(border)
                .rounded_md()
                .overflow_hidden()
                .child(div().px_2().py_1().text_sm().text_color(muted).child(title))
                .child(div().flex_1().p_2().child(body))
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .p_4()
            .gap_3()
            .child(div().text_xl().child(self.name.clone()))
            .child(div().relative().flex_1().children(cards))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .text_xs()
                    .text_color(muted)
                    .children(self.plugin_lines.iter().cloned()),
            )
    }
}
