//! 본체가 하는 일을 받는 자리([`host`]). 버튼, 단축키, 규칙, 위젯이 다른 데이터소스와 똑같이 시킨다.
//!
//! 런타임은 화면을 모르므로, 화면이 필요한 일은 [`Errand`] 로 줄에 세우고 화면 쪽([`install`])이 꺼내서 한다.
//! 할 수 없는 일은 줄에 세우기 전에 그 자리에서 거절해서, 시킨 쪽이 까닭을 바로 본다.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use corathing_sdk::Field;
use corathing_sdk::corathing_core::text::split_args;
use corathing_sdk::corathing_runtime::{Cx, Reply, Source};
use corathing_sdk::live::{self, ActionInfo, Args, Item, host};
use gpui_kit::{App, ClipboardItem, Global, WeakEntity, Window};

use crate::notices;
use crate::settings_view::MainWindow;
use crate::workspace_view::WorkspaceView;

/// 화면 쪽이 할 일.
#[derive(Debug, Clone, PartialEq)]
enum Errand {
    Notify(String),
    Copy(String),
    Show,
    QuickBar,
    Board(String),
    AddCard { widget: String, board: Option<String>, title: String },
}

/// 고를 수 있는 것: (저장할 값, 보이는 이름).
type Named = Vec<(String, String)>;

/// 런타임 쪽과 화면 쪽이 같이 보는 것.
#[derive(Default)]
struct Desk {
    errands: Vec<Errand>,
    boards: Named,
    widgets: Named,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Desk>>);
impl Global for Shared {}

impl Shared {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 줄에 새 일이 섰다고 화면에 알리는 데만 쓰는 목록.
const BELL: &str = "errands";

struct HostSource {
    shared: Shared,
    rings: u64,
}

fn choice(id: &str, name: &str, from: &Named) -> Field {
    let pairs: Vec<(&str, &str)> = from.iter().map(|(value, name)| (value.as_str(), name.as_str())).collect();
    Field::choice(id, name, &pairs)
}

impl HostSource {
    fn errand(&self, action: &str, args: &Args) -> Result<Option<Errand>, String> {
        let text = |id: &str| args.get(id).map(|v| v.to_arg()).unwrap_or_default().trim().to_string();
        let need = |id: &str, problem: &str| Some(text(id)).filter(|t| !t.is_empty()).ok_or_else(|| problem.to_string());
        let desk = self.shared.desk();
        let board = |id: String| if desk.boards.iter().any(|(b, _)| *b == id) { Ok(id) } else { Err("그 보드가 없어요".to_string()) };
        Ok(Some(match action {
            host::NOTIFY => Errand::Notify(need(host::TEXT, "알릴 글을 적어 주세요")?),
            // 앞뒤 빈칸도 복사할 글이다.
            host::COPY => match args.get(host::TEXT).map(|v| v.to_arg()).filter(|t| !t.is_empty()) {
                Some(text) => Errand::Copy(text),
                None => return Err("복사할 글을 적어 주세요".into()),
            },
            host::OPEN => {
                open::that_detached(need(host::TARGET, "열 것을 적어 주세요")?).map_err(|e| e.to_string())?;
                return Ok(None);
            }
            host::RUN => {
                let app = need(host::APP, "켤 프로그램을 적어 주세요")?;
                std::process::Command::new(app).args(split_args(&text(host::ARGS))).spawn().map_err(|e| e.to_string())?;
                return Ok(None);
            }
            host::SHOW => Errand::Show,
            host::QUICK_BAR => Errand::QuickBar,
            host::BOARD => Errand::Board(board(need(host::BOARD, "열 보드를 골라 주세요")?)?),
            host::ADD_CARD => {
                let widget = need(host::WIDGET, "만들 위젯을 골라 주세요")?;
                if !desk.widgets.iter().any(|(key, _)| *key == widget) {
                    return Err(format!("'{widget}' 위젯이 없어요"));
                }
                let place = Some(text(host::BOARD)).filter(|id| !id.is_empty()).map(board).transpose()?;
                Errand::AddCard { widget, board: place, title: text(host::TITLE) }
            }
            _ => return Err(format!("'{action}' 는 앱이 할 수 없는 일이에요")),
        }))
    }
}

impl Source for HostSource {
    fn actions(&self) -> Vec<ActionInfo> {
        let desk = self.shared.desk();
        vec![
            ActionInfo::new(host::OPEN, "열기", vec![Field::text(host::TARGET, "링크·파일·폴더").hint("https://… 또는 경로")]),
            ActionInfo::new(
                host::RUN,
                "앱 켜기",
                vec![
                    Field::text(host::APP, "실행 파일").hint("예: notepad.exe"),
                    Field::text(host::ARGS, "인자").hint("빈칸이 든 것은 \"큰따옴표\" 로 묶어요"),
                ],
            ),
            ActionInfo::new(host::COPY, "글 복사", vec![Field::text(host::TEXT, "복사할 글")]),
            ActionInfo::new(host::NOTIFY, "알림 띄우기", vec![Field::text(host::TEXT, "알릴 글").hint("예: 회의 시작 5분 전이에요")]),
            ActionInfo::new(host::SHOW, "본 창 보이기", vec![]),
            ActionInfo::new(host::QUICK_BAR, "빠른 실행 바 열기·닫기", vec![]),
            ActionInfo::new(host::BOARD, "보드 열기", vec![choice(host::BOARD, "보드", &desk.boards)]),
            ActionInfo::new(
                host::ADD_CARD,
                "카드 만들기",
                vec![
                    choice(host::WIDGET, "위젯", &desk.widgets),
                    choice(host::BOARD, "보드 (고르지 않으면 지금 보드)", &desk.boards),
                    Field::text(host::TITLE, "제목").hint("비우면 위젯 이름"),
                ],
            ),
        ]
    }

    fn start(&mut self, _cx: &mut Cx) {}

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        match self.errand(action, args) {
            Ok(Some(errand)) => {
                self.shared.desk().errands.push(errand);
                self.rings += 1;
                cx.state_mut().set_items(BELL, vec![Item { id: self.rings.to_string(), title: String::new(), subtitle: None, fields: Default::default(), active: false }]);
                Reply::done()
            }
            Ok(None) => Reply::done(),
            Err(problem) => Reply::fail(problem),
        }
    }
}

/// 본체 자리에 띄울 데이터소스.
pub fn source(cx: &mut App) -> Box<dyn Source> {
    let shared = cx.default_global::<Shared>().clone();
    Box::new(HostSource { shared, rings: 0 })
}

/// 보드를 열거나 카드를 만들어 달라고 할 화면.
struct MainView(WeakEntity<WorkspaceView>);
impl Global for MainView {}

/// 고를 수 있는 보드와 위젯을 알린다. 보드가 늘 때마다 부른다.
pub fn set_choices(boards: Named, widgets: Named, view: WeakEntity<WorkspaceView>, cx: &mut App) {
    let mut desk = cx.default_global::<Shared>().desk();
    desk.boards = boards;
    desk.widgets = widgets;
    drop(desk);
    cx.set_global(MainView(view));
}

/// 데이터소스를 띄운 뒤 한 번 부른다.
pub fn install(cx: &mut App) {
    notices::install(cx);
    let Some(hub) = live::hub(cx, host::ID) else { return };
    cx.observe(&hub, |_, cx| {
        let errands = std::mem::take(&mut cx.default_global::<Shared>().desk().errands);
        for errand in errands {
            perform(errand, cx);
        }
    })
    .detach();
}

fn perform(errand: Errand, cx: &mut App) {
    match errand {
        Errand::Notify(text) => notices::show(text, cx),
        Errand::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
        Errand::Show => show_main(cx),
        Errand::QuickBar => crate::quick_bar::toggle(cx),
        Errand::Board(id) => {
            with_view(cx, |view, window, cx| view.open_board(&id, window, cx));
            show_main(cx);
        }
        Errand::AddCard { widget, board, title } => with_view(cx, |view, window, cx| view.put_card(&widget, board.as_deref(), title, window, cx)),
    }
}

fn with_view(cx: &mut App, f: impl FnOnce(&mut WorkspaceView, &mut Window, &mut gpui_kit::Context<WorkspaceView>)) {
    let (Some(main), Some(view)) = (cx.try_global::<MainWindow>().map(|m| m.0), cx.try_global::<MainView>().map(|v| v.0.clone())) else { return };
    let _ = main.update(cx, |_, window, cx| view.update(cx, |view, cx| f(view, window, cx)));
}

/// 본 창을 앞으로. 트레이에 있으면 다시 보인다.
pub fn show_main(cx: &mut App) {
    let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) else { return };
    let _ = main.update(cx, |_, window, cx| {
        let _ = crate::app_settings::show(window, cx);
    });
    cx.spawn(async move |cx| {
        // 창이 보인 다음에 앞으로 가져온다.
        cx.background_executor().timer(Duration::from_millis(50)).await;
        cx.update(|cx| {
            cx.activate(true);
            let _ = main.update(cx, |_, window, _| window.activate_window());
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use corathing_sdk::corathing_runtime::{Command, Now, Runtime, Status};

    use super::*;

    fn desk() -> (Runtime, Shared) {
        let shared = Shared::default();
        shared.desk().boards = vec![("b1".into(), "일상".into())];
        shared.desk().widgets = vec![("basics.memo".into(), "메모".into())];
        let mut runtime = Runtime::new(Now { utc: 0, elapsed: Duration::ZERO }, || {});
        runtime.add(host::ID, Box::new(HostSource { shared: shared.clone(), rings: 0 }));
        (runtime, shared)
    }

    #[test]
    fn the_list_of_actions_is_whole() {
        let (runtime, _) = desk();
        assert_eq!(runtime.actions(host::ID).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), host::ACTIONS);
    }

    #[test]
    fn errands_wait_for_the_screen_in_order() {
        let (mut runtime, shared) = desk();
        let mut ask = |action: &str, args: &[(&str, &str)]| runtime.command(Command::new(host::ID, action, live::args(args))).1;
        for (action, args) in [
            (host::NOTIFY, vec![(host::TEXT, " 회의 ")]),
            (host::COPY, vec![(host::TEXT, " 글 ")]),
            (host::SHOW, vec![]),
            (host::BOARD, vec![(host::BOARD, "b1")]),
            (host::ADD_CARD, vec![(host::WIDGET, "basics.memo"), (host::TITLE, "장보기")]),
        ] {
            assert_eq!(ask(action, &args), Status::Done(None), "{action}");
        }
        assert_eq!(
            shared.desk().errands,
            [
                Errand::Notify("회의".into()),
                Errand::Copy(" 글 ".into()),
                Errand::Show,
                Errand::Board("b1".into()),
                Errand::AddCard { widget: "basics.memo".into(), board: None, title: "장보기".into() },
            ]
        );
    }

    #[test]
    fn impossible_errands_are_refused_at_once() {
        let (mut runtime, shared) = desk();
        let mut ask = |action: &str, args: &[(&str, &str)]| match runtime.command(Command::new(host::ID, action, live::args(args))).1 {
            Status::Failed(problem) => problem,
            other => panic!("{other:?}"),
        };
        assert_eq!(ask(host::NOTIFY, &[(host::TEXT, " ")]), "알릴 글을 적어 주세요");
        assert_eq!(ask(host::BOARD, &[(host::BOARD, "b9")]), "그 보드가 없어요");
        assert_eq!(ask(host::ADD_CARD, &[(host::WIDGET, "no.widget")]), "'no.widget' 위젯이 없어요");
        assert_eq!(ask(host::ADD_CARD, &[(host::WIDGET, "basics.memo"), (host::BOARD, "b9")]), "그 보드가 없어요");
        assert!(!ask(host::RUN, &[(host::APP, "no-such-program-xyz")]).is_empty());
        assert!(ask("teleport", &[]).contains("teleport"));
        assert!(shared.desk().errands.is_empty());
    }

    #[test]
    fn boards_and_widgets_are_picked_from_what_is_there_now() {
        let (runtime, shared) = desk();
        let boards = |runtime: &Runtime| {
            let actions = runtime.actions(host::ID);
            actions.iter().find(|a| a.id == host::BOARD).unwrap().params[0].fixed_choices().len()
        };
        assert_eq!(boards(&runtime), 1);
        shared.desk().boards.push(("b2".into(), "도구".into()));
        assert_eq!(boards(&runtime), 2);
    }
}
