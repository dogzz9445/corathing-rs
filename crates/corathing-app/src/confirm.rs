//! 하기 전에 묻는 창. 데이터소스가 물어 달라고 한 일(방송 시작, IP 프로필 적용)을 시키면 그 창 위에 뜬다.

use corathing_sdk::live;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, MouseButton, MouseDownEvent, Render, SharedString, Window, div, px};

use crate::ui::{Palette, main_pill, panel, pill};

/// 물음이 뜨거나 없어지면 이 창을 다시 그린다. 창을 만들 때 한 번 부른다.
pub fn watch<T: 'static>(cx: &mut Context<T>) {
    cx.observe_global::<live::Questions>(|_, cx| cx.notify()).detach();
}

/// 이 창에서 시킨 일을 묻는 중이면 창 전체를 덮는 물음. 어느 창에서 시켰는지 모르면 어느 창에나 뜬다.
pub fn overlay<T: Render>(window: &Window, p: &Palette, cx: &Context<T>) -> Option<Div> {
    let question = live::pending_question(cx)?;
    // 시킨 창이 그사이 닫혔으면(빠른 실행 바는 버튼을 누르면 닫힌다) 어느 창에나 뜬다.
    if question.window.is_some_and(|w| w != window.window_handle() && cx.windows().contains(&w)) {
        return None;
    }
    let no = answer_button(pill("그만두기", false, p.border, p), cx, |_, _, cx| live::answer(false, cx));
    let yes = answer_button(main_pill("하기", p), cx, |_, _, cx| live::answer(true, cx));
    let from = question.from_source.then_some("규칙이 시킨 일이에요");
    Some(cover(from, question.text.clone().into(), None, [no, yes], p))
}

/// 물음의 버튼. 아래에 있는 것이 같은 누름을 받지 않게 막는다.
pub fn answer_button<T: 'static>(button: Div, cx: &Context<T>, answer: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static) -> Div {
    button.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            answer(this, window, cx);
        }),
    )
}

/// 창 전체를 덮고 가운데에 물음을 보인다. `from` 은 누가 시켰는지, `note` 는 덧붙이는 말.
pub fn cover(from: Option<&'static str>, text: SharedString, note: Option<SharedString>, buttons: [Div; 2], p: &Palette) -> Div {
    let card = panel(p)
        .w(px(360.0))
        .gap_4()
        .shadow_lg()
        .children(from.map(|from| div().text_xs().text_color(p.muted).child(from)))
        .child(div().text_sm().child(text))
        .children(note.map(|note| div().text_xs().text_color(p.muted).child(note)))
        .child(div().flex().justify_end().gap_2().children(buttons));
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(p.background.opacity(0.7))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(card)
}
