//! 작업 공간 화면: 프로젝트 탭 → 보드 탭 → 캔버스 위 위젯.
//!
//! - 위젯은 1픽셀 단위로 놓인다. 카드 머리를 끌면 옮기고, 오른쪽 아래 모서리를 끌면 크기가 바뀐다.
//! - 파워포인트처럼 다룬다.
//!   - 클릭으로 고르고, Shift 나 Ctrl 을 누르고 클릭하면 더하거나 뺀다. 빈 곳을 끌면 사각형 안의 카드를 고른다.
//!   - 고른 카드는 함께 옮긴다. Shift 로 끌면 가로·세로로만, Ctrl 을 누른 채 놓으면 복제, Alt 는 맞춤 간격을 무시한다.
//!   - 크기: Shift 는 비율 유지, Ctrl 은 가운데 기준, Alt 는 맞춤 간격 무시.
//!   - 방향키 1px (Shift 10px), Delete 삭제, Ctrl+A 모두, Ctrl+D 복제, Ctrl+] / Ctrl+[ 한 칸 앞뒤,
//!     Ctrl+Shift+] / Ctrl+Shift+[ 맨 앞뒤, Ctrl+L 잠금, Esc 고르기 풀기, Ctrl+Z 되돌리기, Ctrl+Y·Ctrl+Shift+Z 다시 하기,
//!     Ctrl+G 그룹 묶기, Ctrl+Shift+G 그룹 풀기.
//!   - 그룹: 묶은 카드는 하나를 눌러도 함께 골라지고 함께 옮겨진다. "맞춤" 메뉴로 가장자리·가운데 맞추기와 같은 간격으로 늘어놓기.
//!   - 끌 때 다른 카드의 가장자리·가운데와 6px 안이면 붙고 안내선이 보인다 (Alt 는 끔).
//! - 되돌리기는 지금 보드의 배치(옮기기·크기·추가·삭제·순서·잠금·숨기기)만 기억한다. 위젯 안의 글은 그대로 둔다.
//! - 목록 순서가 레이어 순서다 (뒤가 위). "레이어" 창에서 순서·잠금·숨기기를 바꾼다.
//! - 보드의 `snap` 이 1보다 크면 놓을 때 그 간격에 맞춘다.
//! - 2초마다 바뀐 게 있으면 workspace.json 에 저장한다.

mod canvas;
mod drag;
mod edit;
mod header;
mod history;
mod input;
mod layers;
mod options;
mod toolbar;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::board::{Board, WidgetPlacement};
use corathing_sdk::corathing_core::history::History;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live;
use corathing_sdk::{Registry, WidgetInstance, guard};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Entity, FocusHandle, MouseButton, MouseDownEvent, Pixels, SharedString, Window, div};

use self::drag::Drag;
use self::history::Snapshot;
use self::toolbar::ToolMenu;
use crate::ui::Palette;

enum Card {
    Widget { title: SharedString, instance: WidgetInstance },
    /// 등록되지 않은 위젯. 상태는 파일에 그대로 둔다.
    Missing { key: SharedString },
    /// 만들다가 panic 이 난 위젯.
    Failed { key: SharedString, error: SharedString },
}

/// 보드 목록의 같은 자리에 있는 위젯의 화면 쪽.
struct Slot {
    /// 앱을 켠 동안만 쓰는 번호. 순서가 바뀌거나 되돌려도 같은 카드를 찾으려고 붙인다.
    id: u64,
    card: Card,
}

pub struct WorkspaceView {
    ws: Workspace,
    registry: Rc<Registry>,
    /// 지금 보드의 `widgets` 와 같은 순서, 같은 개수.
    slots: Vec<Slot>,
    drag: Option<Drag>,
    /// 고른 카드 (보드 목록의 자리).
    selected: Vec<usize>,
    /// 캔버스가 화면에 그려진 자리 (끌어 고르기에서 캔버스 좌표로 바꿀 때 쓴다).
    canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 방향키·Delete 등을 받는다. 카드 안 입력칸에 커서가 있을 때는 받지 않는다.
    focus: FocusHandle,
    layers_open: bool,
    next_id: u64,
    history: History<Snapshot>,
    /// 방향키로 잇달아 옮기는 중이면 한 번으로 기록한다.
    nudging: bool,
    /// 카드 설정 창이 보여 주는 카드 (번호).
    options_for: Option<u64>,
    option_inputs: Vec<(&'static str, Entity<InputState>)>,
    title_input: Option<Entity<InputState>>,
    /// 같은 칸을 잇달아 고치면 되돌리기 기록을 한 번만 남긴다.
    last_option_key: Option<(u64, &'static str)>,
    store: Option<PathBuf>,
    last_saved: String,
    notice: Option<SharedString>,
    add_menu_open: bool,
    tool_menu: Option<ToolMenu>,
    plugin_lines: Vec<SharedString>,
}

impl WorkspaceView {
    pub fn new(
        ws: Workspace,
        registry: Rc<Registry>,
        store: Option<PathBuf>,
        notice: Option<String>,
        plugin_lines: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let last_saved = ws.to_json();
        let mut this = Self {
            ws,
            registry,
            slots: Vec::new(),
            drag: None,
            selected: Vec::new(),
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            focus: cx.focus_handle(),
            layers_open: false,
            next_id: 1,
            history: History::default(),
            nudging: false,
            options_for: None,
            option_inputs: Vec::new(),
            title_input: None,
            last_option_key: None,
            store,
            last_saved,
            notice: notice.map(Into::into),
            add_menu_open: false,
            tool_menu: None,
            plugin_lines: plugin_lines.into_iter().map(Into::into).collect(),
        };
        this.rebuild_cards(window, cx);
        // 데이터소스를 더하거나 지우면, 데이터소스에 붙은 카드를 새로 만든다.
        cx.observe_global_in::<live::SourcesGeneration>(window, |this, window, cx| this.refresh_bound_cards(window, cx)).detach();
        // 창을 옮기거나 크기를 바꾸면 "지난 자리" 로 기억한다.
        cx.observe_window_bounds(window, |_, window, cx| {
            if !window.is_maximized() && !window.is_fullscreen() {
                // bounds() 는 최소화하면 화면 밖을 가리키고, 켤 때 쓰는 셈과 달라 켤 때마다 자리가 밀린다.
                let area = crate::app_settings::from_bounds(window.window_bounds().get_bounds());
                crate::app_settings::update(cx, |s| s.window.last = Some(area));
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if this.update(cx, |this, cx| this.autosave(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn make_card(&self, placement: &WidgetPlacement, window: &mut Window, cx: &mut Context<Self>) -> Card {
        match self.registry.find(&placement.widget) {
            Some(factory) => {
                match guard::run(cx, |cx| factory.create(&placement.state, window, cx)) {
                    Ok(instance) => Card::Widget { title: factory.display_name().into(), instance },
                    Err(error) => Card::Failed { key: placement.widget.clone().into(), error: error.into() },
                }
            }
            None => Card::Missing { key: placement.widget.clone().into() },
        }
    }

    fn new_slot(&mut self, placement: &WidgetPlacement, window: &mut Window, cx: &mut Context<Self>) -> Slot {
        self.next_id += 1;
        Slot { id: self.next_id, card: self.make_card(placement, window, cx) }
    }

    /// 번호로 카드의 지금 자리를 찾는다.
    fn index_of(&self, id: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.id == id)
    }

    /// 보드를 바꾸거나 새로 읽었을 때: 카드를 모두 새로 만들고 되돌리기 기록을 지운다.
    fn rebuild_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placements = self.ws.current_board().widgets.clone();
        self.slots = placements.iter().map(|p| self.new_slot(p, window, cx)).collect();
        self.history.clear();
        self.nudging = false;
        let count = self.slots.len();
        self.selected.retain(|&i| i < count);
    }

    /// 데이터소스에 붙은 카드만 새로 만든다 (자리·번호·되돌리기 기록은 그대로).
    fn refresh_bound_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let placements = self.ws.current_board().widgets.clone();
        for (index, placement) in placements.iter().enumerate() {
            if placement.state.get("source").is_some() && index < self.slots.len() {
                self.slots[index].card = self.make_card(placement, window, cx);
            }
        }
        cx.notify();
    }

    /// 멈춘 위젯을 저장된 상태로 새로 만든다.
    fn restart_card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(placement) = self.ws.current_board().widgets.get(index).cloned() else { return };
        self.slots[index].card = self.make_card(&placement, window, cx);
        cx.notify();
    }

    /// 위젯이 들고 있는 상태를 보드 파일 쪽으로 옮긴다.
    fn sync_states(&mut self, cx: &Context<Self>) {
        save_cards(&self.slots, self.ws.current_board_mut(), cx);
    }

    fn autosave(&mut self, cx: &mut Context<Self>) {
        self.sync_states(cx);
        // 설정창에서 바꾼 것도 같이 저장한다.
        self.ws.settings = crate::app_settings::get(cx);
        if let Some(actions) = cx.try_global::<crate::quick_bar::QuickActions>() {
            self.ws.quick_bar = actions.0.clone();
        }
        if cx.has_global::<corathing_sdk::live::Sources>() {
            self.ws.data_sources = crate::data_sources::collect(cx);
        }
        let Some(path) = self.store.clone() else { return };
        let json = self.ws.to_json();
        if json == self.last_saved {
            return;
        }
        match self.ws.save(&path) {
            Ok(()) => self.last_saved = json,
            Err(err) => {
                self.notice = Some(format!("저장하지 못했다: {err}").into());
                cx.notify();
            }
        }
    }

    fn select_project(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == self.ws.selected_project {
            return;
        }
        self.sync_states(cx);
        self.ws.selected_project = index;
        self.selected.clear();
        self.ws.fix_selection();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn select_workflow(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let project = &mut self.ws.projects[self.ws.selected_project];
        if index == project.selected_workflow {
            return;
        }
        project.selected_workflow = index;
        self.selected.clear();
        self.ws.fix_selection();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        self.selected.clear();
        self.ws.add_project();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn add_workflow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        self.selected.clear();
        self.ws.add_workflow();
        self.rebuild_cards(window, cx);
        cx.notify();
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    if this.add_menu_open {
                        this.add_menu_open = false;
                        cx.notify();
                    }
                }),
            )
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(Self::on_drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_drag_end))
            .child(self.title_row(&p, window, cx))
            .child(self.board_row(&p, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .child(self.canvas(&p, window, cx))
                    .children(self.layers_open.then(|| self.layer_panel(&p, cx)))
                    .children(self.options_panel(&p, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_5()
                    .py_2()
                    .bg(p.chrome)
                    .border_t_1()
                    .border_color(p.border)
                    .text_xs()
                    .text_color(p.muted)
                    .children(self.notice.clone().map(|n| div().text_color(p.accent).child(n)))
                    .children(self.plugin_lines.iter().cloned()),
            )
    }
}

/// 카드마다 지금 상태를 `board` 의 같은 자리에 적는다. 멈춘 위젯은 마지막으로 저장한 상태를 그대로 둔다.
fn save_cards(slots: &[Slot], board: &mut Board, cx: &App) {
    for (placement, slot) in board.widgets.iter_mut().zip(slots) {
        let Card::Widget { instance, .. } = &slot.card else { continue };
        if instance.failed().is_some() {
            continue;
        }
        if let Ok(Some(state)) = guard::catch(|| instance.save(cx)) {
            placement.state = state;
        }
    }
}
