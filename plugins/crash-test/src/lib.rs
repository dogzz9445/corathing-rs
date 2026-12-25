//! 일부러 오류를 내는 플러그인. 앱이 다시 켜지는지 볼 때만 쓴다 (`scripts/crash-check.sh`, `scripts/windows-crash-check.ps1`).
//!
//! 카드 상태의 `when` 이 언제 오류를 낼지 정한다.
//! - `click`: 누른 순간, `spawn`: 누르면 띄운 일에서, `paint`: 누르면 직접 칠하는 함수에서, `later`: 누르고 3초 뒤
//! - `memory`, `stack`: 누른 순간 메모리 오류와 스택 넘침. panic 이 아니라서 앱을 지켜보는 프로세스가 다시 켠다 (윈도우)
//! - `start`: 카드를 만들고 곧바로. 켤 때마다 그렇다.

use std::time::Duration;

use corathing_sdk::{Plugin, Registry, WidgetFactory, WidgetInstance};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, MouseButton, MouseDownEvent, Window, canvas, div};
use serde_json::Value as Json;

struct CrashPlugin;

impl Plugin for CrashPlugin {
    fn name(&self) -> &'static str {
        "crash-test"
    }

    fn register(&self, registry: &mut Registry) {
        registry.widget(CrashFactory);
    }
}

corathing_sdk::declare_plugin!(CrashPlugin);

struct CrashFactory;

impl WidgetFactory for CrashFactory {
    fn key(&self) -> &'static str {
        "crash.card"
    }

    fn display_name(&self) -> &'static str {
        "오류 내기"
    }

    fn create(&self, state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
        let when = state["when"].as_str().unwrap_or("click").to_string();
        if when == "start" {
            fail_after(500, "켜자마자 낸 오류", cx);
        }
        WidgetInstance::new(cx.new(|_| Crash { when, paint: false }))
    }
}

fn fail_after(ms: u64, text: &'static str, cx: &App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
        panic!("{text}");
    })
    .detach();
}

/// 스택이 넘칠 때까지 자기를 부른다.
#[inline(never)]
fn dig(depth: u64) -> u64 {
    let room = std::hint::black_box([depth; 64]);
    if depth == u64::MAX { 0 } else { dig(depth + 1) + room[depth as usize % 64] }
}

struct Crash {
    when: String,
    paint: bool,
}

impl Crash {
    fn press(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match self.when.as_str() {
            "spawn" => fail_after(100, "띄운 일에서 낸 오류", cx),
            "later" => fail_after(3000, "누르고 한참 뒤에 낸 오류", cx),
            "paint" => {
                self.paint = true;
                cx.notify();
            }
            // SAFETY: 안전하지 않다. 쓸 수 없는 곳에 써서 일부러 메모리 오류를 낸다.
            "memory" => unsafe { std::ptr::without_provenance_mut::<u8>(8).write_volatile(1) },
            "stack" => {
                dig(0);
            }
            _ => panic!("누를 때 낸 오류"),
        }
    }
}

impl Render for Crash {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = self.paint;
        div()
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .child(self.when.clone())
            .child(canvas(|_, _, _| (), move |_, _, _, _| assert!(!paint, "칠할 때 낸 오류")).size_4())
    }
}
