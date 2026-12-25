//! 보드 탭 오른쪽의 정렬 도구: 고른 카드에 할 일, 되돌리기, 레이어 창 여닫기.

use corathing_sdk::corathing_core::board::{Align, Arrange, Distribute, SameSize};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, MouseButton, MouseDownEvent, Stateful, Window, div, px};

use super::WorkspaceView;
use super::input::DUPLICATE_OFFSET;
use crate::ui::{Palette, dropdown};

/// 정렬 도구 줄의 펼침 메뉴.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolMenu {
    Order,
    Align,
}

const ORDER_ITEMS: [(&str, &str, Arrange); 4] = [
    ("맨 앞으로", "Ctrl+Shift+]", Arrange::ToFront),
    ("앞으로", "Ctrl+]", Arrange::Forward),
    ("뒤로", "Ctrl+[", Arrange::Backward),
    ("맨 뒤로", "Ctrl+Shift+[", Arrange::ToBack),
];

const ALIGN_ITEMS: [(&str, Align); 6] = [
    ("왼쪽 맞춤", Align::Left),
    ("가로 가운데 맞춤", Align::Center),
    ("오른쪽 맞춤", Align::Right),
    ("위쪽 맞춤", Align::Top),
    ("세로 가운데 맞춤", Align::Middle),
    ("아래쪽 맞춤", Align::Bottom),
];

const DISTRIBUTE_ITEMS: [(&str, Distribute); 2] = [("가로 간격 같게", Distribute::Horizontal), ("세로 간격 같게", Distribute::Vertical)];

const SIZE_ITEMS: [(&str, SameSize); 3] = [("같은 너비로", SameSize::Width), ("같은 높이로", SameSize::Height), ("같은 크기로", SameSize::Both)];

/// 도구를 눌렀을 때 할 일. 아래에 있는 캔버스가 같은 누름을 받지 않게 막는다.
fn act(
    cx: &Context<WorkspaceView>,
    f: impl Fn(&mut WorkspaceView, &mut Window, &mut Context<WorkspaceView>) + 'static,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
        cx.stop_propagation();
        f(this, window, cx);
    })
}

/// 도구 버튼. `hint` 가 있으면 마우스를 올렸을 때 보여 준다.
fn tool(label: &'static str, hint: &'static str, p: &Palette) -> Stateful<Div> {
    let p = *p;
    div()
        .id(label)
        .px_2()
        .py_0p5()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(p.foreground)
        .hover(move |d| d.bg(p.hover))
        .when(!hint.is_empty(), |d| d.tooltip(move |window, cx| Tooltip::new(hint).build(window, cx)))
        .child(label)
}

/// 되돌리기·다시 버튼. 할 수 없으면 흐리게.
fn history_tool(label: &'static str, hint: &'static str, enabled: bool, p: &Palette) -> Stateful<Div> {
    let p = *p;
    div()
        .id(label)
        .px_2()
        .py_0p5()
        .rounded_md()
        .text_xs()
        .when(enabled, |d| d.cursor_pointer().text_color(p.foreground).hover(move |d| d.bg(p.hover)))
        .when(!enabled, |d| d.text_color(p.muted).opacity(0.5))
        .tooltip(move |window, cx| Tooltip::new(hint).build(window, cx))
        .child(label)
}

fn menu_item(label: &'static str, hint: &'static str, p: &Palette) -> Div {
    let p = *p;
    div()
        .flex()
        .justify_between()
        .gap_4()
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(p.foreground)
        .hover(move |d| d.bg(p.hover))
        .child(label)
        .child(div().text_color(p.muted).child(hint))
}

impl WorkspaceView {
    pub(super) fn toolbar(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut tools = if self.selected.is_empty() { Vec::new() } else { self.selection_tools(p, cx) };
        tools.push(
            history_tool("↶ 되돌리기", "Ctrl+Z", self.history.can_undo(), p)
                .ml_2()
                .on_mouse_down(MouseButton::Left, act(cx, |this, w, cx| this.undo(w, cx)))
                .into_any_element(),
        );
        tools.push(
            history_tool("↷ 다시", "Ctrl+Y", self.history.can_redo(), p)
                .on_mouse_down(MouseButton::Left, act(cx, |this, w, cx| this.redo(w, cx)))
                .into_any_element(),
        );
        tools.push(self.layers_button(p, cx));
        tools
    }

    /// 고른 카드가 있을 때만 보이는 도구.
    fn selection_tools(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let widgets = &self.ws.current_board().widgets;
        let picked = || self.selected.iter().filter_map(|&i| widgets.get(i));
        let mut tools: Vec<AnyElement> = Vec::new();
        let mut add = |tool: Stateful<Div>, on_press: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>| {
            tools.push(tool.on_mouse_down(MouseButton::Left, on_press).into_any_element());
        };

        // 한 그룹만 골랐으면 "풀기", 아니면 (둘 이상이면) "묶기".
        let mut groups: Vec<Option<u32>> = picked().map(|w| w.group).collect();
        groups.sort();
        groups.dedup();
        if matches!(groups[..], [Some(_)]) {
            add(tool("그룹 풀기", "Ctrl+Shift+G", p), Box::new(act(cx, |this, _, cx| this.ungroup_selected(cx))));
        } else if self.selected.len() >= 2 {
            add(tool("그룹 묶기", "Ctrl+G", p), Box::new(act(cx, |this, _, cx| this.group_selected(cx))));
        }
        let lock = if picked().any(|w| !w.locked) { "잠그기" } else { "잠금 풀기" };
        add(tool(lock, "Ctrl+L", p), Box::new(act(cx, |this, _, cx| this.toggle_lock(cx))));
        add(tool("숨기기", "레이어 창에서 다시 보이게 해요", p), Box::new(act(cx, |this, _, cx| this.hide_selected(cx))));
        add(
            tool("복제", "Ctrl+D, 또는 Ctrl 을 누른 채 끌어 놓기", p),
            Box::new(act(cx, |this, w, cx| {
                let picked = this.selected.clone();
                this.duplicate(&picked, DUPLICATE_OFFSET, DUPLICATE_OFFSET, w, cx);
            })),
        );
        if let [index] = self.selected[..] {
            add(tool("카드 설정", "제목·데이터소스 연결", p), Box::new(act(cx, move |this, w, cx| this.open_options(index, w, cx))));
        }
        add(tool("삭제", "Delete", p).text_color(p.danger), Box::new(act(cx, |this, _, cx| this.remove_selected(cx))));

        let count = div().px_2().text_xs().text_color(p.accent).child(format!("{}개 고름", self.selected.len()));
        let mut all = vec![count.into_any_element(), self.order_menu(p, cx), self.align_menu(p, cx)];
        all.append(&mut tools);
        all
    }

    fn order_menu(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let items = ORDER_ITEMS.map(|(label, hint, how)| {
            menu_item(label, hint, p)
                .on_mouse_down(
                    MouseButton::Left,
                    act(cx, move |this, _, cx| {
                        this.tool_menu = None;
                        this.arrange(how, cx);
                    }),
                )
                .into_any_element()
        });
        self.tool_menu_button("순서 ▾", ToolMenu::Order, items.into(), p, cx)
    }

    fn align_menu(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let align = ALIGN_ITEMS.map(|(label, how)| {
            menu_item(label, "", p).on_mouse_down(MouseButton::Left, act(cx, move |this, _, cx| this.align(how, cx))).into_any_element()
        });
        let distribute = DISTRIBUTE_ITEMS.map(|(label, how)| {
            menu_item(label, "3개 이상", p)
                .on_mouse_down(MouseButton::Left, act(cx, move |this, _, cx| this.distribute(how, cx)))
                .into_any_element()
        });
        let size = SIZE_ITEMS.map(|(label, how)| {
            menu_item(label, "마지막에 고른 것", p)
                .on_mouse_down(MouseButton::Left, act(cx, move |this, _, cx| this.same_size(how, cx)))
                .into_any_element()
        });
        let line = || div().h(px(1.0)).my_1().bg(p.border).into_any_element();
        let mut items: Vec<AnyElement> = align.into();
        items.push(line());
        items.extend(distribute);
        items.push(line());
        items.extend(size);
        self.tool_menu_button("맞춤 ▾", ToolMenu::Align, items, p, cx)
    }

    /// 누르면 `items` 가 펼쳐지는 도구 버튼.
    fn tool_menu_button(&self, label: &'static str, which: ToolMenu, items: Vec<AnyElement>, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let open = self.tool_menu == Some(which);
        let button = tool(label, "", p).when(open, |d| d.bg(p.hover)).on_mouse_down(
            MouseButton::Left,
            act(cx, move |this, _, cx| {
                this.tool_menu = if this.tool_menu == Some(which) { None } else { Some(which) };
                cx.notify();
            }),
        );
        let menu = open.then(|| gpui_kit::deferred(dropdown(26.0, 210.0, items, p).left_0()).with_priority(1));
        div().relative().child(button).children(menu).into_any_element()
    }

    fn layers_button(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let p = *p;
        let open = self.layers_open;
        div()
            .ml_2()
            .px_3()
            .py_0p5()
            .rounded_full()
            .border_1()
            .border_color(if open { p.accent } else { p.border })
            .when(open, |d| d.text_color(p.accent))
            .cursor_pointer()
            .text_xs()
            .hover(move |d| d.bg(p.hover))
            .child("레이어")
            .on_mouse_down(
                MouseButton::Left,
                act(cx, |this, _, cx| {
                    this.layers_open = !this.layers_open;
                    if this.layers_open {
                        this.options_for = None;
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }
}
