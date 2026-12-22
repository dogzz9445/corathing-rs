//! Corathing 0단계 시험판.
//!
//! 확인하는 것: GPUI 창, 격자 위 위젯, dylib 플러그인 불러오기(버전 확인 포함),
//! 한글 입력(메모 위젯), 트레이·전역 핫키(윈도우).
//!
//! `corathing --check-plugins` 는 창을 띄우지 않고 플러그인만 불러 보고 끝낸다 (CI 용).
//! `corathing --show-quickbar` 는 켜자마자 빠른 실행 바를 연다 (화면 캡처용).
//! `corathing --show-settings` 는 켜자마자 설정창을 연다 (화면 캡처용).
//! `corathing --show-sources` 는 켜자마자 데이터소스 창을 연다 (화면 캡처용).
//! `corathing --smoke` 는 창을 띄웠다가 2초 뒤 끝낸다 (CI 용).

mod app_settings;
mod chrome;
mod data_sources;
mod desktop;
mod plugins;
mod quick_bar;
mod settings_view;
mod sources_view;
mod theme;
mod ui;
mod workspace_view;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::workspace::Workspace;
use gpui_kit::*;
use workspace_view::WorkspaceView;

/// 작업 공간 파일 위치. `CORATHING_HOME` 이 있으면 그 폴더를 쓴다 (시험·캡처용).
fn workspace_path() -> Option<PathBuf> {
    let dir = match std::env::var_os("CORATHING_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()?.join("corathing-rs"),
    };
    Some(dir.join("workspace.json"))
}

/// 파일이 없으면 예제로 시작한다.
/// 읽다 실패하면 원본을 덮어쓰지 않도록 저장을 끈다.
fn load_workspace() -> (Workspace, Option<PathBuf>, Option<String>) {
    let Some(path) = workspace_path() else {
        return (Workspace::sample(), None, Some("설정 폴더를 찾지 못해 저장하지 않는다".into()));
    };
    if !path.exists() {
        return (Workspace::sample(), Some(path), None);
    }
    match Workspace::load(&path) {
        Ok(ws) => (ws, Some(path), None),
        Err(err) => (
            Workspace::sample(),
            None,
            Some(format!("{} 를 읽지 못해 예제로 시작함 (원본은 그대로 둠): {err}", path.display())),
        ),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let loaded = plugins::load_all();
    let lines: Vec<String> = loaded.reports.iter().map(|r| r.summary()).collect();

    if args.iter().any(|a| a == "--describe") {
        println!("{:#}", loaded.registry.describe());
        return;
    }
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
    let show_quickbar = args.iter().any(|a| a == "--show-quickbar");
    let show_settings = args.iter().any(|a| a == "--show-settings");
    let show_sources = args.iter().any(|a| a == "--show-sources");

    // 닫기를 눌러도 트레이에 남으므로, 다시 실행하면 새로 켜지 않고 켜져 있는 창을 보인다.
    // 둘이 같이 켜지면 같은 workspace.json 을 서로 덮어쓴다.
    if !smoke && !desktop::claim_single_instance(workspace_path().as_deref()) {
        println!("이미 켜져 있어서 그 창을 보였다");
        return;
    }

    let registry = Rc::new(loaded.registry);
    let (mut workspace, store, notice) = load_workspace();
    if workspace.quick_bar.is_empty() {
        workspace.quick_bar = corathing_sdk::corathing_core::quick::default_actions(dirs::home_dir().as_deref());
    }

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        theme::apply_neon(cx);
        cx.set_global(quick_bar::QuickActions(workspace.quick_bar.clone()));
        cx.set_global(app_settings::AppSettings(workspace.settings.clone()));
        data_sources::start_all(&workspace, registry.clone(), cx);

        let bounds = app_settings::startup_bounds(&workspace.settings, cx);
        let options = chrome::window_options(bounds, "Corathing");
        let task = gpui_kit::open_window(options, cx, move |window, cx| {
            window.on_window_should_close(cx, desktop::close_main);
            chrome::soften_border(window, cx);
            cx.new(|cx| WorkspaceView::new(workspace, registry, store, notice, lines, window, cx))
        });

        cx.spawn(async move |cx| {
            let Ok((window, _view)) = task.await else {
                eprintln!("창을 열지 못했다");
                let _ = cx.update(|cx| cx.quit());
                return;
            };
            let _ = cx.update(|cx| {
                cx.set_global(settings_view::MainWindow(window));
                let _ = window.update(cx, |_, w, cx| {
                    app_settings::settle(w, cx);
                    app_settings::apply_topmost(w, cx);
                });
                desktop::install(window, cx);
            });
            if show_settings {
                let _ = cx.update(settings_view::open);
            }
            if show_sources {
                let _ = cx.update(|cx| sources_view::open(None, cx));
            }
            if show_quickbar {
                let _ = cx.update(quick_bar::open_bar);
            }
            if smoke {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
