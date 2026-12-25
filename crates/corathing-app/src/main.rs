//! Corathing 0단계 시험판.
//!
//! 확인하는 것: GPUI 창, 격자 위 위젯, dylib 플러그인 불러오기(버전 확인 포함),
//! 한글 입력(메모 위젯), 트레이·전역 핫키(윈도우).
//!
//! `corathing --check-plugins` 는 창을 띄우지 않고 플러그인만 불러 보고 끝낸다 (CI 용).
//! `corathing --check-board 파일` 은 보드 파일에 틀린 곳이 있는지만 알리고 끝낸다. 아무것도 만들거나 띄우지 않는다.
//! `corathing --show-quickbar` 는 켜자마자 빠른 실행 바를 연다 (화면 캡처용).
//! `corathing --show-settings` 는 켜자마자 설정창을 연다 (화면 캡처용).
//! `corathing --show-sources` 는 켜자마자 데이터소스 창을 연다 (화면 캡처용).
//! `corathing --smoke` 는 창을 띄웠다가 2초 뒤 끝낸다 (CI 용).
//! `--after-crash`, `--tell-crash` 는 오류로 꺼진 앱이 스스로 붙이고, `--watch` 는 앱이 지켜볼 프로세스를 켤 때 붙인다 ([`restart`]).

// 켤 때 명령 창이 함께 열리지 않게 한다.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app_settings;
mod board_check;
mod chrome;
mod command_editor;
mod commands;
mod confirm;
mod data_sources;
mod desktop;
mod field_form;
mod host;
mod hotkeys;
mod notices;
mod picks;
mod plugins;
mod quick_bar;
mod restart;
mod settings_view;
mod sources_view;
mod storage;
mod theme;
mod ui;
mod workspace_view;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use workspace_view::WorkspaceView;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if restart::watch(&args) {
        return;
    }
    desktop::use_the_terminal();
    if restart::tell(&args, plugin_list().as_deref()) {
        return;
    }
    // 확인만 하고 끝내는 것은 다시 켜지 않는다. 실패했다고 알려야 한다.
    if args.iter().any(|a| ["--describe", "--check-plugins", "--check-board", "--smoke"].contains(&a.as_str())) {
        return start(args, None);
    }
    let crash = restart::after_crash(&args);
    restart::run(crash.clone().as_ref(), || start(args, crash));
}

/// 꺼 둔 플러그인을 적은 파일.
fn plugin_list() -> Option<std::path::PathBuf> {
    storage::workspace_path().map(|p| p.with_file_name("plugins.json"))
}

/// `crash` 는 앞의 앱이 오류로 꺼지면서 넘긴 것.
fn start(args: Vec<String>, crash: Option<restart::Crash>) {
    let workspace_path = storage::workspace_path();
    let plugins::LoadedPlugins { registry, mut plugins } = plugins::load_all(plugin_list(), restart::without_plugins(&args));

    if args.iter().any(|a| a == "--describe") {
        println!("{:#}", registry.describe());
        return;
    }
    if args.iter().any(|a| a == "--check-plugins") {
        println!("본체 ABI: {}", corathing_sdk::ABI_LINE);
        for report in &plugins.reports {
            println!("{}", report.summary());
        }
        let widgets: Vec<_> = registry.widgets().iter().map(|w| w.key()).collect();
        println!("등록된 위젯: {}", widgets.join(", "));
        let ok = plugins.reports.iter().any(|r| matches!(r.outcome, plugins::Outcome::Loaded { .. }));
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(at) = args.iter().position(|a| a == "--check-board") {
        std::process::exit(board_check::run(args.get(at + 1).map(String::as_str), &registry, workspace_path.as_deref()));
    }
    let by_hand = restart::by_hand(&args);
    let smoke = args.iter().any(|a| a == "--smoke");
    let show_quickbar = args.iter().any(|a| a == "--show-quickbar");
    let show_settings = args.iter().any(|a| a == "--show-settings");
    let show_sources = args.iter().any(|a| a == "--show-sources");

    // 닫기를 눌러도 트레이에 남으므로, 다시 실행하면 새로 켜지 않고 켜져 있는 창을 보인다.
    // 둘이 같이 켜지면 같은 workspace.json 을 서로 덮어쓴다.
    // 앞의 앱이 끝나면서 켠 것이면 그 앱이 다 끝나기를 기다린다.
    let patience = if restart::is_restart(&args) { Duration::from_secs(15) } else { Duration::ZERO };
    if !smoke && !desktop::claim_single_instance(workspace_path.as_deref(), patience) {
        println!("이미 켜져 있어서 그 창을 보였다");
        return;
    }

    let registry = Rc::new(registry);
    let plugins_notice = plugins.remember();
    let storage::Opened { mut workspace, secrets, store, notice } = storage::open(workspace_path, &registry);
    let left_out = plugins
        .is_left_out()
        .then(|| "이번에는 기본 플러그인만으로 켰어요. 설정창에서 말썽인 플러그인을 끄고 \"지금 다시 켜기\" 를 눌러 주세요.".to_string());
    let notices: Vec<String> = [crash.as_ref().map(restart::Crash::notice), left_out, notice, plugins_notice].into_iter().flatten().collect();
    let notice = (!notices.is_empty()).then(|| notices.join(" / "));
    if workspace.quick_buttons.is_empty() {
        workspace.quick_buttons = corathing_sdk::corathing_core::quick::default_buttons(dirs::home_dir().as_deref());
    }

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        cx.on_app_quit(|_| {
            restart::leaving();
            async {}
        })
        .detach();
        gpui_kit::init(cx);
        theme::apply_neon(cx);
        cx.set_global(quick_bar::QuickButtons(workspace.quick_buttons.clone()));
        cx.set_global(hotkeys::Hotkeys(workspace.hotkeys.clone()));
        cx.set_global(app_settings::AppSettings(workspace.settings.clone()));
        let troubles = plugins.reports.iter().filter_map(plugins::PluginReport::trouble).collect();
        cx.set_global(plugins);
        data_sources::start_all(&workspace, registry.clone(), secrets, cx);
        host::install(cx);

        let bounds = app_settings::startup_bounds(&workspace.settings, cx);
        let options = chrome::window_options(bounds, "Corathing");
        let task = gpui_kit::open_window(options, cx, move |window, cx| {
            window.on_window_should_close(cx, |window, cx| {
                desktop::close_main(window, cx);
                false
            });
            chrome::soften_border(window, cx);
            cx.new(|cx| WorkspaceView::new(workspace, registry, store, notice, troubles, window, cx))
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
                    if by_hand {
                        w.activate_window();
                    }
                });
                desktop::install(cx);
                if let Some(crash) = crash {
                    if crash.in_tray {
                        let _ = window.update(cx, |_, w, cx| desktop::send_to_tray(w, cx));
                    }
                    notices::show("오류가 나서 앱을 다시 켰어요. 까닭은 창 아래에 적어 뒀어요.".into(), cx);
                }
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
