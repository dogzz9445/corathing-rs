//! Corathing 0단계 시험판.
//!
//! 확인하는 것: GPUI 창, 격자 위 위젯, dylib 플러그인 불러오기(버전 확인 포함),
//! 한글 입력(메모 위젯), 트레이·전역 핫키(윈도우).
//!
//! `corathing --check-plugins` 는 창을 띄우지 않고 플러그인만 불러 보고 끝낸다 (CI 용).
//! `corathing --smoke` 는 창을 띄웠다가 2초 뒤 끝낸다 (CI 용).

mod board_view;
mod desktop;
mod plugins;

use std::time::Duration;

use board_view::BoardView;
use corathing_sdk::corathing_core::board::Board;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let loaded = plugins::load_all();
    let lines: Vec<String> = loaded.reports.iter().map(|r| r.summary()).collect();

    if args.iter().any(|a| a == "--check-plugins") {
        println!("본체 ABI: {}", corathing_sdk::ABI_LINE);
        for line in &lines {
            println!("{line}");
        }
        let widgets: Vec<_> = loaded.registry.widgets().iter().map(|w| w.key()).collect();
        println!("등록된 위젯: {}", widgets.join(", "));
        let ok = loaded.reports.iter().any(|r| matches!(r.outcome, plugins::Outcome::Loaded { .. }));
        std::process::exit(if ok { 0 } else { 1 });
    }
    let smoke = args.iter().any(|a| a == "--smoke");

    let registry = loaded.registry;
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);

        let bounds = Bounds::centered(None, size(px(960.0), px(640.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let task = gpui_kit::open_window(options, cx, move |window, cx| {
            let board = Board::sample();
            cx.new(|cx| BoardView::new(board, &registry, lines, window, cx))
        });

        cx.spawn(async move |cx| {
            let Ok((window, _view)) = task.await else {
                eprintln!("창을 열지 못했다");
                let _ = cx.update(|cx| cx.quit());
                return;
            };
            let _ = cx.update(|cx| {
                if let Err(reason) = desktop::install(window, cx) {
                    eprintln!("트레이·핫키: {reason}");
                }
            });
            if smoke {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
