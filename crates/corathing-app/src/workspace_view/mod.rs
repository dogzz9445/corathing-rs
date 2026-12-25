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
//!   - 그룹: 묶은 카드는 하나를 눌러도 함께 골라지고 함께 옮겨진다. "맞춤" 메뉴로 가장자리·가운데 맞추기, 같은 간격으로 늘어놓기, 같은 크기로 맞추기.
//!   - 끌 때 다른 카드의 가장자리·가운데와 6px 안이면 붙고 안내선이 보인다 (Alt 는 끔).
//! - 되돌리기는 지금 보드의 배치(옮기기·크기·추가·삭제·순서·잠금·숨기기)만 기억한다. 위젯 안의 글은 그대로 둔다.
//! - 목록 순서가 레이어 순서다 (뒤가 위). "레이어" 창에서 순서·잠금·숨기기를 바꾼다.
//! - 보드의 `snap` 이 1보다 크면 놓을 때 그 간격에 맞춘다.
//! - 2초마다, 그리고 앱을 끝낼 때 바뀐 게 있으면 workspace.json 에 저장한다.

mod boards;
mod canvas;
mod drag;
mod edit;
mod from_file;
mod header;
mod history;
mod input;
mod layers;
mod options;
mod to_file;
mod toolbar;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::board::{Board, WidgetPlacement};
use corathing_sdk::corathing_core::datasource;
use corathing_sdk::corathing_core::field;
use corathing_sdk::corathing_core::history::History;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live;
use corathing_sdk::{Registry, Showing, WidgetFactory, WidgetInstance, guard};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Entity, FocusHandle, MouseButton, MouseDownEvent, Pixels, SharedString, Window, div};

use self::boards::TabWork;
use self::drag::Drag;
use self::history::Snapshot;
use self::toolbar::ToolMenu;
use crate::ui::Palette;

enum Card {
    Widget {
        title: SharedString,
        instance: WidgetInstance,
        /// 위젯에 마지막으로 알린, 카드가 보이는 모습.
        told: Option<Showing>,
    },
    /// 등록되지 않은 위젯. 상태는 파일에 그대로 둔다.
    Missing { key: SharedString, why: Option<String> },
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
    /// 한 번 열었던 다른 보드들의 카드. 살려 두어야 타이머가 계속 가고 쓰던 글이 남는다.
    /// 열쇠는 (프로젝트, 보드) 자리다. 보드를 지우면 뒤의 것들을 당긴다.
    parked: HashMap<(usize, usize), Vec<Slot>>,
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
    option_inputs: Vec<(String, Entity<InputState>)>,
    /// 카드 설정에서 고른 일의 인자를 적는 칸들.
    args_form: Option<Entity<crate::field_form::FieldForm>>,
    title_input: Option<Entity<InputState>>,
    /// 같은 칸을 잇달아 고치면 되돌리기 기록을 한 번만 남긴다.
    last_option_key: Option<(u64, String)>,
    store: Option<PathBuf>,
    last_saved: String,
    notice: Option<SharedString>,
    add_menu_open: bool,
    tab_work: Option<TabWork>,
    tool_menu: Option<ToolMenu>,
    /// 켜 두었는데 불러오지 못한 플러그인들.
    plugin_troubles: Vec<SharedString>,
}

/// 저장된 위젯 상태를 지금 모양으로 옮긴 것.
fn upgraded(factory: &dyn WidgetFactory, placement: &WidgetPlacement) -> Result<serde_json::Value, String> {
    let step = |from, state| guard::catch(|| factory.migrate(from, state))?;
    datasource::upgrade(placement.version, factory.config_version(), placement.state.clone(), step)
}

impl WorkspaceView {
    pub fn new(
        ws: Workspace,
        registry: Rc<Registry>,
        store: Option<PathBuf>,
        notice: Option<String>,
        plugin_troubles: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let last_saved = ws.to_json();
        let mut this = Self {
            ws,
            registry,
            slots: Vec::new(),
            parked: HashMap::new(),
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
            args_form: None,
            title_input: None,
            last_option_key: None,
            store,
            last_saved,
            notice: notice.map(Into::into).or_else(|| {
                let locked = crate::data_sources::locked_secrets(cx);
                (locked > 0).then(|| format!("이 PC 에서 열 수 없는 비밀번호나 비공개 주소가 {locked}개 있어요. 데이터소스 창에서 다시 적어 주세요.").into())
            }),
            add_menu_open: false,
            tab_work: None,
            tool_menu: None,
            plugin_troubles: plugin_troubles.into_iter().map(Into::into).collect(),
        };
        this.slots = this.cards_of_board(window, cx);
        this.tell_choices(cx);
        crate::confirm::watch(cx);
        // 데이터소스를 더하거나 지우면, 데이터소스에 붙은 카드를 다시 맞춘다.
        cx.observe_global_in::<live::SourcesGeneration>(window, |this, window, cx| this.refresh_bound_cards(window, cx)).detach();
        // 트레이에 있는 동안에는 그리지 않으므로 따로 지켜본다.
        cx.observe_global::<crate::app_settings::InTray>(|this, cx| {
            this.check_showing(true, cx);
        })
        .detach();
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
        // 마지막 저장 뒤에 바뀐 것과, 데이터소스 창에서 치던 설정까지 저장하고 끝낸다.
        cx.on_app_quit(|this, cx| {
            crate::data_sources::apply_waiting(cx);
            this.autosave(cx);
            async {}
        })
        .detach();
        this
    }

    fn make_card(&self, placement: &WidgetPlacement, window: &mut Window, cx: &mut Context<Self>) -> Card {
        match self.registry.find(&placement.widget) {
            Some(factory) => {
                let created = if placement.version == factory.config_version() {
                    guard::run(cx, |cx| factory.create(&placement.state, window, cx))
                } else {
                    // 옮길 수 있었으면 `upgrade_board` 가 옮겨 두었다. 까닭을 보이려고 다시 해 본다.
                    Err(upgraded(factory, placement).err().unwrap_or_default())
                };
                match created {
                    Ok(instance) => Card::Widget { title: factory.display_name().into(), instance, told: None },
                    Err(error) => Card::Failed { key: placement.widget.clone().into(), error: error.into() },
                }
            }
            None => Card::Missing { key: placement.widget.clone().into(), why: crate::plugins::why_missing(&placement.widget, cx) },
        }
    }

    /// 설정이나 데이터소스가 바뀐 카드를 맞춘다. 위젯이 새 상태를 받으면 그대로 두고(적던 글이 남는다), 아니면 새로 만든다.
    fn renew_card(&self, card: &mut Card, placement: &WidgetPlacement, window: &mut Window, cx: &mut Context<Self>) {
        if let Card::Widget { instance, .. } = card
            && instance.failed().is_none()
        {
            match guard::run(cx, |cx| instance.update(&placement.state, window, cx)) {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => {
                    *card = Card::Failed { key: placement.widget.clone().into(), error: error.into() };
                    return;
                }
            }
        }
        *card = self.make_card(placement, window, cx);
    }

    /// 카드마다 지금 보이는지와 크기. 마지막으로 알린 것과 다르면 위젯에 알린다. 달라진 것이 있었는지 돌려준다.
    /// `tell` 이 거짓이면 보기만 한다.
    fn check_showing(&mut self, tell: bool, cx: &mut App) -> bool {
        let in_tray = cx.try_global::<crate::app_settings::InTray>().is_some_and(|t| t.0);
        let key = self.board_key();
        let mut changed = false;
        let boards = std::iter::once((key, &mut self.slots)).chain(self.parked.iter_mut().map(|(k, slots)| (*k, slots)));
        for ((project, board), slots) in boards {
            let open = !in_tray && (project, board) == key;
            for (slot, placement) in slots.iter_mut().zip(&self.ws.projects[project].workflows[board].widgets) {
                let Card::Widget { instance, told, .. } = &mut slot.card else { continue };
                let now = Showing { visible: open && !placement.hidden, width: placement.rect.width, height: placement.rect.height };
                if *told == Some(now) || instance.failed().is_some() {
                    continue;
                }
                changed = true;
                if tell {
                    *told = Some(now);
                    if let Err(error) = guard::run(cx, |cx| instance.show(now, cx)) {
                        slot.card = Card::Failed { key: placement.widget.clone().into(), error: error.into() };
                    }
                }
            }
        }
        changed
    }

    /// 그릴 때마다 부른다. 그리는 중에는 위젯을 고칠 수 없어서 그린 다음에 알린다.
    fn tell_showing_later(&mut self, cx: &mut Context<Self>) {
        if self.check_showing(false, cx) {
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.check_showing(true, cx));
            });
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

    /// 지금 보드의 자리.
    fn board_key(&self) -> (usize, usize) {
        let project = self.ws.selected_project;
        (project, self.ws.projects[project].selected_workflow)
    }

    /// 지금 보드에 저장된 위젯 상태를 지금 모양으로 옮긴다. 옮기지 못한 것은 저장된 그대로 둔다.
    fn upgrade_board(&mut self) {
        for placement in &mut self.ws.current_board_mut().widgets {
            let Some(factory) = self.registry.find(&placement.widget) else { continue };
            if placement.version != factory.config_version()
                && let Ok(state) = upgraded(factory, placement)
            {
                placement.state = state;
                placement.version = factory.config_version();
            }
        }
    }

    /// 지금 보드의 카드. 전에 열었으면 그때 카드를 그대로 쓴다.
    fn cards_of_board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Slot> {
        if let Some(slots) = self.parked.remove(&self.board_key()) {
            return slots;
        }
        self.upgrade_board();
        let placements = self.ws.current_board().widgets.clone();
        placements.iter().map(|p| self.new_slot(p, window, cx)).collect()
    }

    /// `change` 로 다른 보드를 고르고 그 카드를 보인다. 떠나는 보드의 카드는 살려 두고, 되돌리기 기록은 지운다.
    fn switch_board(&mut self, change: impl FnOnce(&mut Workspace), window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        self.close_options(cx);
        self.end_tab_work(cx);
        let left = self.board_key();
        let slots = std::mem::take(&mut self.slots);
        self.parked.insert(left, slots);
        change(&mut self.ws);
        self.ws.fix_selection();
        self.slots = self.cards_of_board(window, cx);
        self.selected.clear();
        self.history.clear();
        self.nudging = false;
        cx.notify();
    }

    /// 데이터소스에 붙은 카드만 다시 맞춘다 (자리·번호·되돌리기 기록은 그대로). 보이지 않는 보드의 카드도 같이 한다.
    fn refresh_bound_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let slots = std::mem::take(&mut self.slots);
        self.slots = self.rebind(slots, self.board_key(), window, cx);
        for (key, slots) in std::mem::take(&mut self.parked) {
            let slots = self.rebind(slots, key, window, cx);
            self.parked.insert(key, slots);
        }
        cx.notify();
    }

    fn rebind(&self, mut slots: Vec<Slot>, (project, board): (usize, usize), window: &mut Window, cx: &mut Context<Self>) -> Vec<Slot> {
        for (slot, placement) in slots.iter_mut().zip(&self.ws.projects[project].workflows[board].widgets) {
            let fields = self.registry.find(&placement.widget).map(|f| f.options()).unwrap_or_default();
            if field::is_bound(&fields, &placement.state) {
                self.renew_card(&mut slot.card, placement, window, cx);
            }
        }
        slots
    }

    /// 멈춘 위젯을 저장된 상태로 새로 만든다.
    fn restart_card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(placement) = self.ws.current_board().widgets.get(index).cloned() else { return };
        self.slots[index].card = self.make_card(&placement, window, cx);
        cx.notify();
    }

    /// 위젯이 들고 있는 상태를 보드 파일 쪽으로 옮긴다. 보이지 않는 보드의 카드도 같이 한다.
    fn sync_states(&mut self, cx: &Context<Self>) {
        save_cards(&self.slots, self.ws.current_board_mut(), cx);
        for (&(project, board), slots) in &self.parked {
            save_cards(slots, &mut self.ws.projects[project].workflows[board], cx);
        }
    }

    /// 카드, 설정창, 데이터소스가 들고 있는 것을 모두 작업 공간에 옮긴다.
    fn gather(&mut self, cx: &mut Context<Self>) {
        self.sync_states(cx);
        // 설정창에서 바꾼 것도 같이 저장한다.
        self.ws.settings = crate::app_settings::get(cx);
        if let Some(buttons) = cx.try_global::<crate::quick_bar::QuickButtons>() {
            self.ws.quick_buttons = buttons.0.clone();
        }
        self.ws.hotkeys = crate::hotkeys::list(cx);
        if cx.has_global::<corathing_sdk::live::Sources>() {
            let (sources, secrets) = crate::data_sources::collect(cx);
            self.ws.data_sources = sources;
            if let Err(err) = secrets {
                self.notice = Some(format!("비밀번호를 저장하지 못했어요. 다시 켜면 새로 적어야 할 수 있어요: {err}").into());
                cx.notify();
            }
        }
    }

    fn autosave(&mut self, cx: &mut Context<Self>) {
        self.gather(cx);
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
        if index != self.ws.selected_project {
            self.switch_board(|ws| ws.selected_project = index, window, cx);
        }
    }

    fn select_workflow(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (project, board) = self.board_key();
        if index != board {
            self.switch_board(|ws| ws.projects[project].selected_workflow = index, window, cx);
        }
    }

    fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_board(Workspace::add_project, window, cx);
        self.tell_choices(cx);
    }

    fn add_workflow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_board(Workspace::add_workflow, window, cx);
        self.tell_choices(cx);
    }

    /// 버튼과 단축키에서 고를 수 있는 보드와 위젯을 알린다. 프로젝트가 여럿이면 보드 이름 앞에 프로젝트 이름을 붙인다.
    fn tell_choices(&self, cx: &mut Context<Self>) {
        let several = self.ws.projects.len() > 1;
        let name = |project: usize, board: &Board| if several { format!("{} · {}", self.ws.projects[project].name, board.name) } else { board.name.clone() };
        let boards = self.ws.boards().map(|(p, _, board)| (board.id.clone(), name(p, board))).collect();
        let widgets = self.registry.widgets().iter().map(|w| (w.key().to_string(), w.display_name().to_string())).collect();
        crate::host::set_choices(boards, widgets, cx.weak_entity(), cx);
    }

    /// 번호로 보드를 연다.
    pub fn open_board(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((project, board)) = self.ws.find_board(id).filter(|at| *at != self.board_key()) {
            let open = |ws: &mut Workspace| {
                ws.selected_project = project;
                ws.projects[project].selected_workflow = board;
            };
            self.switch_board(open, window, cx);
        }
    }

    /// 카드를 하나 만든다. `board` 가 없으면 지금 보드에. 다른 보드면 그 보드를 열지 않고 넣어 둔다.
    pub fn put_card(&mut self, widget: &str, board: Option<&str>, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = board.and_then(|id| self.ws.find_board(id)).unwrap_or(self.board_key());
        let Some(key) = self.registry.find(widget).map(|f| f.key()) else { return };
        let title = Some(title).filter(|t| !t.is_empty());
        if at == self.board_key() {
            self.add_widget(key, window, cx);
            if let Some(added) = self.ws.current_board_mut().widgets.last_mut() {
                added.title = title;
            }
            return cx.notify();
        }
        let mut placement = self.new_placement(key, &self.ws.projects[at.0].workflows[at.1], window);
        placement.title = title;
        if self.parked.contains_key(&at) {
            let slot = self.new_slot(&placement, window, cx);
            self.parked.entry(at).or_default().push(slot);
        }
        self.ws.projects[at.0].workflows[at.1].widgets.push(placement);
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tell_showing_later(cx);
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
                    if this.add_menu_open || matches!(this.tab_work, Some(TabWork::Menu(_) | TabWork::NewMenu)) {
                        this.add_menu_open = false;
                        this.tab_work = None;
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
            .when(self.notice.is_some() || !self.plugin_troubles.is_empty(), |d| {
                d.child(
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
                        .children(self.notice.clone().map(|n| div().text_color(p.foreground).child(n)))
                        .children(self.plugin_troubles.iter().cloned()),
                )
            })
            .children(self.remove_question(&p, cx))
            .children(self.file_window(window, &p, cx))
            .children(crate::confirm::overlay(window, &p, cx))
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use corathing_sdk::corathing_core::board::Rect;
    use gpui_kit::{Empty, TestAppContext, VisualTestContext};
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::app_settings::InTray;

    /// 만들어진 수, 받은 상태, 받은 신호를 적어 두는 위젯.
    #[derive(Default)]
    struct Seen {
        created: Cell<usize>,
        states: RefCell<Vec<Json>>,
        showing: RefCell<Vec<(bool, u32)>>,
    }

    struct Probe {
        key: &'static str,
        /// 새 상태를 받을 줄 아는가.
        updates: bool,
        seen: Rc<Seen>,
    }

    struct Blank;
    impl Render for Blank {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    impl WidgetFactory for Probe {
        fn key(&self) -> &'static str {
            self.key
        }
        fn display_name(&self) -> &'static str {
            "시험"
        }
        fn create(&self, _state: &Json, _window: &mut Window, cx: &mut App) -> WidgetInstance {
            self.seen.created.set(self.seen.created.get() + 1);
            let (states, showing) = (self.seen.clone(), self.seen.clone());
            let instance = WidgetInstance::new(cx.new(|_| Blank)).with_showing(move |s, _| showing.showing.borrow_mut().push((s.visible, s.width)));
            if !self.updates {
                return instance;
            }
            instance.with_update(move |state, _, _| {
                assert_ne!(state["label"], "고장");
                states.states.borrow_mut().push(state.clone());
            })
        }
    }

    /// 첫 보드에 새 상태를 받는 위젯과 받지 못하는 위젯을 하나씩 둔다.
    fn open(cx: &mut TestAppContext) -> (Entity<WorkspaceView>, &mut VisualTestContext, [Rc<Seen>; 2]) {
        cx.update(gpui_kit::init);
        let seen = [Rc::new(Seen::default()), Rc::new(Seen::default())];
        let mut registry = Registry::default();
        registry.widget(Probe { key: "test.kept", updates: true, seen: seen[0].clone() });
        registry.widget(Probe { key: "test.made", updates: false, seen: seen[1].clone() });
        let mut ws = Workspace::sample();
        ws.data_sources.clear();
        ws.current_board_mut().widgets =
            ["test.kept", "test.made"].iter().enumerate().map(|(i, key)| WidgetPlacement::new(key, Rect::new(i as i32 * 300, 0, 200, 100), json!({}))).collect();
        let (view, cx) = cx.add_window_view(|window, cx| WorkspaceView::new(ws, Rc::new(registry), None, None, Vec::new(), window, cx));
        cx.run_until_parked();
        (view, cx, seen)
    }

    #[test]
    fn a_card_keeps_its_widget_when_its_options_change() {
        let mut cx = TestAppContext::single();
        let (view, cx, [kept, made]) = open(&mut cx);
        let set = |index: usize, label: &str, cx: &mut VisualTestContext| {
            view.update_in(cx, |view, window, cx| {
                let id = view.slots[index].id;
                view.set_option(id, "label", label.into(), window, cx);
            });
            cx.run_until_parked();
        };
        set(0, "이름", cx);
        set(1, "이름", cx);
        assert_eq!((kept.created.get(), made.created.get()), (1, 2));
        assert_eq!(*kept.states.borrow(), [json!({ "label": "이름" })]);
        // 새 상태를 받다가 고장 나면 그 카드만 멈추고, 설정을 고치면 새로 만든다.
        set(0, "고장", cx);
        view.read_with(cx, |view, _| assert!(matches!(view.slots[0].card, Card::Failed { .. }) && matches!(view.slots[1].card, Card::Widget { .. })));
        set(0, "고침", cx);
        assert_eq!(kept.created.get(), 2);
    }

    #[test]
    fn widgets_hear_when_they_are_seen_and_how_big() {
        let mut cx = TestAppContext::single();
        let (view, cx, [seen, _]) = open(&mut cx);
        let heard = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            std::mem::take(&mut *seen.showing.borrow_mut())
        };
        assert_eq!(heard(cx), [(true, 200)]);
        view.update(cx, |_, cx| cx.notify());
        assert_eq!(heard(cx), [], "달라진 것이 없으면 알리지 않는다");
        let widget = |cx: &mut VisualTestContext, change: fn(&mut WidgetPlacement)| {
            view.update(cx, |view, cx| {
                change(&mut view.ws.current_board_mut().widgets[0]);
                cx.notify();
            })
        };
        widget(cx, |w| w.rect.width = 320);
        assert_eq!(heard(cx), [(true, 320)]);
        widget(cx, |w| w.hidden = true);
        assert_eq!(heard(cx), [(false, 320)]);
        widget(cx, |w| w.hidden = false);
        assert_eq!(heard(cx), [(true, 320)]);
        view.update_in(cx, |view, window, cx| view.add_workflow(window, cx));
        assert_eq!(heard(cx), [(false, 320)]);
        view.update_in(cx, |view, window, cx| view.select_workflow(0, window, cx));
        assert_eq!(heard(cx), [(true, 320)]);
        cx.update(|_, cx| cx.set_global(InTray(true)));
        assert_eq!(heard(cx), [(false, 320)]);
        cx.update(|_, cx| cx.set_global(InTray(false)));
        assert_eq!(heard(cx), [(true, 320)]);
        assert_eq!(seen.created.get(), 1);
    }

    #[test]
    fn removing_a_board_keeps_the_cards_of_the_others() {
        let mut cx = TestAppContext::single();
        let (view, cx, [kept, _]) = open(&mut cx);
        let names = |view: &WorkspaceView| view.ws.projects[0].workflows.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        view.update_in(cx, |view, window, cx| {
            // 보드 셋을 모두 열어 카드를 만들어 둔다. 첫 보드의 카드가 시험용이다.
            view.select_workflow(1, window, cx);
            view.select_workflow(2, window, cx);
            assert_eq!(names(view), ["일상", "도구", "연결"]);
            let id = view.slots[0].id;
            view.ask_remove(1, window, cx);
            assert!(matches!(view.tab_work, Some(TabWork::AskRemove(1))), "카드가 있으면 묻는다");
            view.remove_board(1, window, cx);
            assert_eq!((names(view), view.board_key(), view.slots[0].id), (vec!["일상".into(), "연결".into()], (0, 1), id));
            // 보던 보드를 지우면 앞의 보드가, 전에 만든 카드 그대로 열린다.
            view.remove_board(1, window, cx);
            assert_eq!((names(view), view.slots.len(), view.parked.len()), (vec!["일상".into()], 2, 0));
        });
        cx.run_until_parked();
        assert_eq!(kept.created.get(), 1);
        view.update_in(cx, |view, window, cx| {
            view.add_workflow(window, cx);
            view.ask_remove(1, window, cx);
            assert_eq!(names(view), ["일상"], "빈 보드는 묻지 않고 지운다");
        });
    }

    #[test]
    fn a_new_board_name_is_kept_unless_it_is_empty() {
        let mut cx = TestAppContext::single();
        let (view, cx, _) = open(&mut cx);
        let rename = |text: &str, then: fn(&mut WorkspaceView, &mut Window, &mut Context<WorkspaceView>), cx: &mut VisualTestContext| {
            view.update_in(cx, |view, window, cx| view.start_rename(0, window, cx));
            cx.run_until_parked();
            cx.simulate_input(text);
            view.update_in(cx, |view, window, cx| then(view, window, cx));
            cx.run_until_parked();
            view.read_with(cx, |view, _| (view.ws.projects[0].workflows[0].name.clone(), view.tab_work.is_none()))
        };
        assert_eq!(rename("공부방", |view, window, cx| view.select_workflow(1, window, cx), cx), ("공부방".into(), true), "다른 탭을 눌러도 바뀐다");
        assert_eq!(rename("  ", |view, _, cx| view.end_tab_work(cx), cx), ("공부방".into(), true));
        view.update_in(cx, |view, window, cx| view.start_rename(0, window, cx));
        cx.run_until_parked();
        cx.simulate_input("서재");
        cx.simulate_keystrokes("enter");
        view.read_with(cx, |view, _| assert_eq!(view.ws.projects[0].workflows[0].name, "서재"));
    }

    #[test]
    fn a_board_file_is_shown_before_anything_is_made() {
        let mut cx = TestAppContext::single();
        let (view, cx, _) = open(&mut cx);
        let look = |cards: Json, cx: &mut VisualTestContext| {
            let text = json!({ "corathing_board": 1, "name": "새것", "cards": cards }).to_string();
            view.update_in(cx, |view, window, cx| view.look_at_file(Ok(text), window, cx));
            cx.run_until_parked();
        };
        let boards = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.ws.projects[0].workflows.len());
        let before = boards(cx);
        look(json!([{ "widget": "test.none" }]), cx);
        view.update_in(cx, |view, window, cx| {
            assert!(matches!(&view.tab_work, Some(TabWork::FromFile(Err(problems))) if problems.len() == 1));
            view.make_board(window, cx);
        });
        look(json!([{ "widget": "test.kept", "rect": [300, 0, 200, 100] }, { "widget": "test.made", "title": "둘째" }]), cx);
        assert_eq!(boards(cx), before, "보기만 했다");
        view.update_in(cx, |view, window, cx| view.make_board(window, cx));
        view.read_with(cx, |view, _| {
            let board = view.ws.current_board();
            assert_eq!((board.name.as_str(), view.slots.len(), view.tab_work.is_none()), ("새것", 2, true));
            assert_eq!((board.widgets[1].title.as_deref(), board.widgets[1].rect), (Some("둘째"), Rect::new(0, 0, 220, 140)));
        });
        assert_eq!(boards(cx), before + 1);
    }

    #[test]
    fn quitting_saves_what_changed_since_the_last_save() {
        let path = std::env::temp_dir().join(format!("corathing-quit-{}", std::process::id())).join("workspace.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut cx = TestAppContext::single();
        let (view, visual, _) = open(&mut cx);
        view.update(visual, |view, _| view.store = Some(path.clone()));
        view.update(visual, |view, cx| {
            let id = view.slots[0].id;
            view.set_title(id, "방금 바꾼 이름".into(), cx);
        });
        visual.run_until_parked();
        assert!(!path.exists(), "아직 2초가 지나지 않았다");
        cx.quit();
        let saved = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert!(saved.contains("방금 바꾼 이름"));
    }
}
