//! 알림: 화면 오른쪽 아래에 잠깐 뜨는 작은 창. 앱이 트레이에 있어도 보인다.
//!
//! 알림을 띄우는 일은 본체 자리([`crate::host`])의 할 일 `notify` 라서 규칙과 실행 버튼이 다른 일과 똑같이 시킨다.
//! 규칙이 먼저 묻는 일을 시켰거나 시킨 일이 실패했을 때도 여기서 알린다.

use std::time::Duration;

use corathing_sdk::live;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, Global, MouseButton, MouseDownEvent, SharedString, Window, WindowBounds, WindowKind, WindowOptions, div, point,
    px, size,
};

use crate::host::show_main;
use crate::ui::Palette;

/// 떠 있는 알림. 자리는 아래에서부터 센다.
struct Shown {
    slot: usize,
    number: u64,
    text: String,
    window: Option<AnyWindowHandle>,
}

#[derive(Default)]
struct Board {
    /// 마지막으로 띄운 알림의 번호.
    last: u64,
    shown: Vec<Shown>,
    /// 알림으로 알린 물음.
    asked: Option<String>,
}
impl Global for Board {}

const SLOTS: usize = 3;
const WIDTH: f32 = 340.0;
const HEIGHT: f32 = 92.0;
const GAP: f32 = 8.0;
const MARGIN: f32 = 16.0;
const STAYS: Duration = Duration::from_secs(8);

/// 규칙이 묻는 것과 실패한 것을 지켜본다. [`crate::host::install`] 이 부른다.
pub fn install(cx: &mut App) {
    cx.set_global(Board::default());
    // 규칙이 시킨 일은 보고 있는 창이 없을 수 있어서, 물음과 실패를 알림으로도 알린다.
    cx.observe_global::<live::Questions>(|cx| {
        let asked = live::pending_question(cx).filter(|q| q.from_source).map(|q| q.text.clone());
        if cx.global::<Board>().asked == asked {
            return;
        }
        cx.global_mut::<Board>().asked = asked.clone();
        if let Some(text) = asked {
            show(format!("규칙이 시킨 일을 할지 물어요. {text}"), cx);
        }
    })
    .detach();
    cx.observe_global::<live::Failures>(|cx| {
        if cx.global::<live::Failures>().0.is_empty() {
            return;
        }
        for (source, problem) in std::mem::take(&mut cx.global_mut::<live::Failures>().0) {
            let name = live::name(cx, &source).unwrap_or(source);
            show(format!("규칙이 시킨 일을 하지 못했어요. {name}: {problem}"), cx);
        }
    })
    .detach();
}

/// 아래에서부터 빈 자리. 다 찼으면 가장 오래된 것의 자리.
fn free_slot(shown: &[Shown]) -> Option<usize> {
    (0..SLOTS).find(|slot| shown.iter().all(|s| s.slot != *slot))
}

pub fn show(text: String, cx: &mut App) {
    // 같은 글이 이미 떠 있으면 겹쳐 띄우지 않는다.
    if cx.global::<Board>().shown.iter().any(|s| s.text == text) {
        return;
    }
    cx.global_mut::<Board>().last += 1;
    let number = cx.global::<Board>().last;
    let slot = match free_slot(&cx.global::<Board>().shown) {
        Some(slot) => slot,
        None => {
            let (oldest, slot) = cx.global::<Board>().shown.iter().map(|s| (s.number, s.slot)).min().expect("다 찼다");
            close(oldest, cx);
            slot
        }
    };
    cx.global_mut::<Board>().shown.push(Shown { slot, number, text: text.clone(), window: None });

    let screen = crate::app_settings::screen_area(cx);
    let x = screen.x + screen.width - MARGIN - WIDTH;
    let y = screen.y + screen.height - MARGIN - HEIGHT - slot as f32 * (HEIGHT + GAP);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(x), px(y)), size: size(px(WIDTH), px(HEIGHT)) })),
        titlebar: None,
        kind: WindowKind::PopUp,
        // 치던 글이 끊기지 않게 초점을 가져오지 않는다.
        focus: false,
        is_movable: false,
        ..Default::default()
    };
    let task = gpui_kit::open_window(options, cx, move |_window, cx| cx.new(|_| Notice { number, text: text.into() }));
    cx.spawn(async move |cx| {
        let opened = task.await;
        cx.update(|cx| {
            let place = cx.global_mut::<Board>().shown.iter_mut().find(|s| s.number == number);
            match (opened, place) {
                (Ok((window, _)), Some(place)) => place.window = Some(window),
                // 여는 동안 자리를 내줬다.
                (Ok((window, _)), None) => drop(window.update(cx, |_, window, _| window.remove_window())),
                (Err(err), _) => {
                    eprintln!("알림 창: {err}");
                    close(number, cx);
                }
            }
        });
        cx.background_executor().timer(STAYS).await;
        cx.update(|cx| close(number, cx));
    })
    .detach();
}

fn close(number: u64, cx: &mut App) {
    let shown = &mut cx.global_mut::<Board>().shown;
    let Some(index) = shown.iter().position(|s| s.number == number) else { return };
    if let Some(window) = shown.remove(index).window {
        // 그 창에서 부르는 중이면 다 그린 뒤에 닫는다.
        cx.defer(move |cx| drop(window.update(cx, |_, window, _| window.remove_window())));
    }
}

struct Notice {
    number: u64,
    text: SharedString,
}

impl Render for Notice {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let number = self.number;
        let dismiss = div().px_1().text_xs().text_color(p.muted).cursor_pointer().hover(move |d| d.text_color(p.foreground)).child("✕").on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                close(number, cx);
            }),
        );
        div()
            .size_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .bg(p.card)
            .border_1()
            .border_color(p.accent)
            .rounded(px(10.0))
            .text_color(p.foreground)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                    close(number, cx);
                    cx.defer(show_main);
                }),
            )
            .child(div().flex().justify_between().child(div().text_xs().text_color(p.accent).child("Corathing")).child(dismiss))
            .child(div().text_sm().line_clamp(2).child(self.text.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_takes_the_lowest_free_place() {
        let shown = |slots: &[usize]| slots.iter().map(|slot| Shown { slot: *slot, number: 0, text: String::new(), window: None }).collect::<Vec<_>>();
        assert_eq!(free_slot(&shown(&[])), Some(0));
        assert_eq!(free_slot(&shown(&[0, 2])), Some(1));
        assert_eq!(free_slot(&shown(&[2, 0, 1])), None);
    }
}
