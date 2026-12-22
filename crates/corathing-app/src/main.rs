//! Corathing 0단계 시험판.
//!
//! 확인하는 것: GPUI 창, 격자 위 위젯, dylib 플러그인 불러오기(버전 확인 포함),
//! 한글 입력(메모 위젯), 트레이·전역 핫키(윈도우).
//!
//! `corathing --check-plugins` 는 창을 띄우지 않고 플러그인만 불러 보고 끝낸다 (CI 용).
//! `corathing --import-csharp <파일>` 은 C# 판 상태 파일을 가져와 프로젝트로 붙인다.
//!   `--no-window` 를 같이 주면 가져와서 저장만 하고 끝낸다.
//! `corathing --show-quickbar` 는 켜자마자 빠른 실행 바를 연다 (화면 캡처용).
//! `corathing --show-settings` 는 켜자마자 설정창을 연다 (화면 캡처용).
//! `corathing --smoke` 는 창을 띄웠다가 2초 뒤 끝낸다 (CI 용).

mod app_settings;
mod desktop;
mod plugins;
mod quick_bar;
mod settings_view;
mod theme;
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

/// C# 판이 전역 설정(UseGlobalConfiguration)일 때 상태 파일을 두는 곳.
/// 기본값(UseAppPathConfiguration)이면 C# 실행 파일 옆 AppData\Current 에 있어서 찾을 수 없다.
fn csharp_global_state() -> Option<PathBuf> {
    let path = dirs::config_dir()?.join("Corathing").join("AppData").join("Current").join("cora-organizer-settings.json");
    path.exists().then_some(path)
}

/// C# 상태 파일을 가져와 붙인다. 요약 한 줄을 돌려준다.
fn import_into(ws: &mut Workspace, path: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{} 를 읽을 수 없음: {e}", path.display()))?;
    let (projects, report) = corathing_sdk::corathing_core::csharp_import::import(&text)?;
    for warning in &report.warnings {
        eprintln!("가져오기 경고: {warning}");
    }
    let (added, skipped) = ws.merge_imported(projects);
    let mut line = report.summary();
    if added == 0 && !skipped.is_empty() {
        line = format!("이미 가져온 보드라 건너뛰었어요: {}", skipped.join(", "));
    } else if !skipped.is_empty() {
        line = format!("{line} / 이미 가져온 프로젝트라 건너뜀: {}", skipped.join(", "));
    }
    Ok(line)
}

/// 파일이 없으면 예제로 시작한다 (C# 판 전역 상태 파일이 있으면 그걸 가져온다).
/// 읽다 실패하면 원본을 덮어쓰지 않도록 저장을 끈다.
fn load_workspace() -> (Workspace, Option<PathBuf>, Option<String>) {
    let Some(path) = workspace_path() else {
        return (Workspace::sample(), None, Some("설정 폴더를 찾지 못해 저장하지 않는다".into()));
    };
    if !path.exists() {
        let mut ws = Workspace::sample();
        let notice = csharp_global_state().map(|csharp| match import_into(&mut ws, &csharp) {
            Ok(line) => line,
            Err(err) => format!("C# 보드를 가져오지 못했어요: {err}"),
        });
        return (ws, Some(path), notice);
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

    let registry = Rc::new(loaded.registry);
    let (mut workspace, store, mut notice) = load_workspace();
    if workspace.quick_bar.is_empty() {
        workspace.quick_bar = corathing_sdk::corathing_core::quick::default_actions(dirs::home_dir().as_deref());
    }

    if let Some(pos) = args.iter().position(|a| a == "--import-csharp") {
        let Some(file) = args.get(pos + 1) else {
            eprintln!("--import-csharp 뒤에 C# 상태 파일 경로가 필요하다");
            std::process::exit(2);
        };
        match import_into(&mut workspace, std::path::Path::new(file)) {
            Ok(line) => {
                println!("{line}");
                if let Some(path) = &store {
                    if let Err(err) = workspace.save(path) {
                        eprintln!("저장하지 못했다: {err}");
                        std::process::exit(1);
                    }
                    println!("저장: {}", path.display());
                }
                notice = Some(line);
            }
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        if args.iter().any(|a| a == "--no-window") {
            return;
        }
    }
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        theme::apply_neon(cx);
        cx.set_global(quick_bar::QuickActions(workspace.quick_bar.clone()));
        cx.set_global(app_settings::AppSettings(workspace.settings.clone()));

        let bounds = app_settings::startup_bounds(&workspace.settings, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let task = gpui_kit::open_window(options, cx, move |window, cx| {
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
                let _ = window.update(cx, |_, w, cx| app_settings::apply_topmost(w, cx));
                if let Err(reason) = desktop::install(window, cx) {
                    eprintln!("트레이·핫키: {reason}");
                }
            });
            if show_settings {
                let _ = cx.update(settings_view::open);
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
