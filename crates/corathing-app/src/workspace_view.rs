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

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::board::{Align, Arrange, Distribute, Rect, WidgetPlacement};
use corathing_sdk::corathing_core::guides::{self, Edges, Guide};
use corathing_sdk::corathing_core::history::History;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live::{self, ValueKind};
use corathing_sdk::{OptionKind, PointFilter, Registry, WidgetInstance};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, SharedString, Window, canvas, div, px,
};

use crate::chrome;

/// 새 위젯을 둘 때 다른 위젯과 띄울 간격 (px).
const GAP: u32 = 16;
/// 이만큼 움직여야 끌기로 본다 (그 전에는 클릭).
const DRAG_THRESHOLD: f32 = 3.0;
/// 복제할 때 비켜 놓는 거리 (px).
const DUPLICATE_OFFSET: i32 = 16;

enum Card {
    Widget { title: SharedString, instance: WidgetInstance },
    /// 등록되지 않은 위젯. 상태는 파일에 그대로 둔다.
    Missing { key: SharedString },
    Failed { key: SharedString },
}

enum DragKind {
    /// 고른 카드들을 함께 옮긴다. `anchor` 는 잡은 카드.
    Move { anchor: usize, indices: Vec<usize>, origins: Vec<Rect> },
    Resize { index: usize, origin: Rect },
    /// 빈 곳을 끌어 고르는 사각형. `start` 는 캔버스 좌표.
    Marquee { start: (i32, i32), additive: bool, base: Vec<usize> },
}

struct Drag {
    kind: DragKind,
    start: Point<Pixels>,
    delta: Point<Pixels>,
    modifiers: Modifiers,
    /// 문턱을 넘게 움직였는지. 넘지 않으면 클릭으로 본다.
    moved: bool,
    /// 끌지 않고 놓았을 때 할 일: 고른 것에서 빼기(Some(index)) 또는 이것만 고르기.
    click: ClickAction,
}

/// 정렬 도구 줄의 펼침 메뉴.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolMenu {
    Order,
    Align,
}

#[derive(Clone, Copy)]
enum ClickAction {
    Nothing,
    SelectOnly(usize),
    Deselect(usize),
}

fn round(v: Pixels) -> i32 {
    f32::from(v).round() as i32
}

impl Drag {
    fn delta(&self) -> (i32, i32) {
        (round(self.delta.x), round(self.delta.y))
    }

    /// 옮길 때 실제로 쓸 거리. Shift 면 많이 움직인 쪽으로만, Alt 가 아니면 잡은 카드를 snap 에 맞춘다.
    fn move_delta(&self, anchor_origin: Rect, snap: u32) -> (i32, i32) {
        let (mut dx, mut dy) = self.delta();
        if self.modifiers.shift {
            if dx.abs() >= dy.abs() { dy = 0 } else { dx = 0 }
        }
        let snap = if self.modifiers.alt { 1 } else { snap };
        let target = Rect { x: anchor_origin.x + dx, y: anchor_origin.y + dy, ..anchor_origin }.normalized(snap);
        (target.x - anchor_origin.x, target.y - anchor_origin.y)
    }

    /// 크기를 바꿀 때의 사각형. Shift 는 비율 유지, Ctrl 은 가운데 기준.
    fn resized(&self, origin: Rect, snap: u32) -> Rect {
        let (mut dx, mut dy) = self.delta();
        if self.modifiers.shift && origin.height > 0 {
            let ratio = origin.width as f32 / origin.height as f32;
            // 많이 움직인 쪽을 따라간다.
            if (dx as f32).abs() >= (dy as f32 * ratio).abs() {
                dy = (dx as f32 / ratio).round() as i32;
            } else {
                dx = (dy as f32 * ratio).round() as i32;
            }
        }
        let grow = if self.modifiers.control { 2 } else { 1 };
        let width = (origin.width as i32 + dx * grow).max(1) as u32;
        let height = (origin.height as i32 + dy * grow).max(1) as u32;
        let (x, y) = if self.modifiers.control {
            (origin.x - (width as i32 - origin.width as i32) / 2, origin.y - (height as i32 - origin.height as i32) / 2)
        } else {
            (origin.x, origin.y)
        };
        let snap = if self.modifiers.alt { 1 } else { snap };
        Rect { x, y, width, height }.normalized(snap)
    }

    /// 옮길 거리와 맞춤선. 맞춤선은 Alt 가 아닐 때, Shift 로 막은 방향은 빼고 붙인다.
    fn plan_move(&self, widgets: &[WidgetPlacement], snap: u32) -> Option<((i32, i32), Vec<Guide>)> {
        let DragKind::Move { anchor, indices, origins } = &self.kind else { return None };
        if indices.is_empty() {
            return None;
        }
        let anchor_origin = indices.iter().position(|i| i == anchor).map(|p| origins[p]).unwrap_or(origins[0]);
        let (mut dx, mut dy) = self.move_delta(anchor_origin, snap);
        if self.modifiers.alt {
            return Some(((dx, dy), Vec::new()));
        }
        let group = guides::union(origins)?;
        let group = Rect { x: group.x + dx, y: group.y + dy, ..group };
        let (raw_dx, raw_dy) = self.delta();
        let lock_y = self.modifiers.shift && raw_dx.abs() >= raw_dy.abs();
        let lock_x = self.modifiers.shift && !lock_y;
        let x_edges = if lock_x { Edges::NONE } else { Edges::ALL };
        let y_edges = if lock_y { Edges::NONE } else { Edges::ALL };
        // Ctrl 로 복제할 때는 원본도 맞춤 대상이다.
        let skip: &[usize] = if self.modifiers.control { &[] } else { indices };
        let snapped = guides::snap(group, x_edges, y_edges, &others(widgets, skip), guides::THRESHOLD);
        dx += snapped.dx;
        dy += snapped.dy;
        Some(((dx, dy), snapped.guides))
    }

    /// 크기를 바꿀 사각형과 맞춤선. 비율 유지·가운데 기준·Alt 일 때는 붙이지 않는다.
    fn plan_resize(&self, widgets: &[WidgetPlacement], snap: u32) -> Option<(usize, Rect, Vec<Guide>)> {
        let DragKind::Resize { index, origin } = &self.kind else { return None };
        let rect = self.resized(*origin, snap);
        if self.modifiers.alt || self.modifiers.shift || self.modifiers.control {
            return Some((*index, rect, Vec::new()));
        }
        let snapped = guides::snap(rect, Edges::END, Edges::END, &others(widgets, &[*index]), guides::THRESHOLD);
        let rect = Rect {
            width: (rect.width as i32 + snapped.dx).max(1) as u32,
            height: (rect.height as i32 + snapped.dy).max(1) as u32,
            ..rect
        }
        .normalized(1);
        Some((*index, rect, snapped.guides))
    }

    fn marquee(&self) -> Option<Rect> {
        match &self.kind {
            DragKind::Marquee { start, .. } => {
                let (dx, dy) = self.delta();
                Some(Rect::from_points(*start, (start.0 + dx, start.1 + dy)))
            }
            _ => None,
        }
    }
}

/// 되돌리기용 보드 배치. 카드마다 붙인 번호로 화면 카드를 다시 이어 붙인다.
type Snapshot = Vec<(u64, WidgetPlacement)>;

/// 끄는 동안 맞춤에 쓸 다른 카드들: 보이고, 지금 움직이지 않는 카드.
fn others(widgets: &[WidgetPlacement], moving: &[usize]) -> Vec<Rect> {
    widgets
        .iter()
        .enumerate()
        .filter(|(i, w)| !w.hidden && !moving.contains(i))
        .map(|(_, w)| w.rect)
        .collect()
}

/// `order[새 자리] = 옛 자리` 대로 목록을 섞는다.
fn permute<T>(items: &mut Vec<T>, order: &[usize]) {
    if order.len() != items.len() {
        return;
    }
    let mut old: Vec<Option<T>> = items.drain(..).map(Some).collect();
    items.extend(order.iter().filter_map(|&i| old.get_mut(i).and_then(Option::take)));
}

pub struct WorkspaceView {
    ws: Workspace,
    registry: Rc<Registry>,
    cards: Vec<Card>,
    drag: Option<Drag>,
    /// 고른 카드 (보드 목록의 자리).
    selected: Vec<usize>,
    /// 캔버스가 화면에 그려진 자리 (끌어 고르기에서 캔버스 좌표로 바꿀 때 쓴다).
    canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 방향키·Delete 등을 받는다. 카드 안 입력칸에 커서가 있을 때는 받지 않는다.
    focus: FocusHandle,
    layers_open: bool,
    /// 카드마다 붙인 번호 (cards 와 같은 순서). 되돌릴 때 같은 카드를 다시 쓰려고.
    ids: Vec<u64>,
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
            cards: Vec::new(),
            drag: None,
            selected: Vec::new(),
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            focus: cx.focus_handle(),
            layers_open: false,
            ids: Vec::new(),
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
                let made = catch_unwind(AssertUnwindSafe(|| factory.create(&placement.state, window, cx)));
                match made {
                    Ok(instance) => Card::Widget { title: factory.display_name().into(), instance },
                    Err(_) => Card::Failed { key: placement.widget.clone().into() },
                }
            }
            None => Card::Missing { key: placement.widget.clone().into() },
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// 보드를 바꾸거나 새로 읽었을 때: 카드를 모두 새로 만들고 되돌리기 기록을 지운다.
    fn rebuild_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placements = self.ws.current_board().widgets.clone();
        self.cards = placements.iter().map(|p| self.make_card(p, window, cx)).collect();
        self.ids = (0..self.cards.len()).map(|_| self.new_id()).collect();
        self.history.clear();
        self.nudging = false;
        let count = self.cards.len();
        self.selected.retain(|&i| i < count);
    }

    /// 데이터소스에 붙은 카드만 새로 만든다 (자리·번호·되돌리기 기록은 그대로).
    fn refresh_bound_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let placements = self.ws.current_board().widgets.clone();
        for (index, placement) in placements.iter().enumerate() {
            if placement.state.get("source").is_some() && index < self.cards.len() {
                self.cards[index] = self.make_card(placement, window, cx);
            }
        }
        cx.notify();
    }

    /// 지금 배치를 남긴다. 바꾸기 바로 전에 부른다.
    fn snapshot(&mut self, cx: &Context<Self>) -> Snapshot {
        self.sync_states(cx);
        self.ids.iter().copied().zip(self.ws.current_board().widgets.iter().cloned()).collect()
    }

    fn record(&mut self, cx: &Context<Self>) {
        let snap = self.snapshot(cx);
        self.history.record(snap);
        self.nudging = false;
        self.last_option_key = None;
    }

    /// 카드 설정 창을 연다 (레이어 창은 닫는다).
    fn open_options(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&id) = self.ids.get(index) else { return };
        self.sync_states(cx);
        self.options_for = Some(id);
        self.layers_open = false;
        self.selected = vec![index];
        let placement = self.ws.current_board().widgets[index].clone();
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("제목 (비우면 위젯 이름)").default_value(placement.title.clone().unwrap_or_default()));
        cx.subscribe_in(&title, window, move |this, input, event: &InputEvent, _w, cx| {
            if let InputEvent::Change = event {
                let text = input.read(cx).value().trim().to_string();
                this.set_title(id, text, cx);
            }
        })
        .detach();
        self.title_input = Some(title);
        self.option_inputs.clear();
        let fields = self.registry.find(&placement.widget).map(|f| f.options()).unwrap_or_default();
        for field in fields {
            if !matches!(field.kind, OptionKind::Text | OptionKind::Number) {
                continue;
            }
            let value = match placement.state.get(field.key) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.label).default_value(value));
            let (key, kind) = (field.key, field.kind.clone());
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().trim().to_string();
                    let value = if text.is_empty() {
                        serde_json::Value::Null
                    } else if kind == OptionKind::Number {
                        match text.parse::<f64>() {
                            Ok(n) => serde_json::json!(n),
                            Err(_) => return,
                        }
                    } else {
                        serde_json::Value::String(text)
                    };
                    this.set_option(id, key, value, window, cx);
                }
            })
            .detach();
            self.option_inputs.push((field.key, input));
        }
        cx.notify();
    }

    fn close_options(&mut self, cx: &mut Context<Self>) {
        self.options_for = None;
        self.option_inputs.clear();
        self.title_input = None;
        cx.notify();
    }

    fn set_title(&mut self, id: u64, title: String, cx: &mut Context<Self>) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else { return };
        if self.last_option_key != Some((id, "title")) {
            self.record(cx);
            self.last_option_key = Some((id, "title"));
        }
        self.ws.current_board_mut().widgets[index].title = (!title.is_empty()).then_some(title);
        cx.notify();
    }

    /// 카드 설정 한 칸을 바꾸고 위젯을 새로 만든다.
    fn set_option(&mut self, id: u64, key: &'static str, value: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else { return };
        if self.last_option_key != Some((id, key)) {
            self.record(cx);
            self.last_option_key = Some((id, key));
        } else {
            self.sync_states(cx);
        }
        {
            let placement = &mut self.ws.current_board_mut().widgets[index];
            if !placement.state.is_object() {
                placement.state = serde_json::Value::Object(Default::default());
            }
            if value.is_null() {
                if let Some(map) = placement.state.as_object_mut() {
                    map.remove(key);
                }
            } else {
                placement.state[key] = value;
            }
            // 데이터소스를 바꾸면 그 소스에 딸린 고르기(포인트·액션·목록)는 비운다.
            if key == "source"
                && let Some(map) = placement.state.as_object_mut()
            {
                for dependent in ["point", "action", "collection"] {
                    map.remove(dependent);
                }
            }
        }
        let placement = self.ws.current_board().widgets[index].clone();
        self.cards[index] = self.make_card(&placement, window, cx);
        cx.notify();
    }

    /// 남겨 둔 배치로 돌아간다. 남아 있는 카드는 그대로 쓰고(글·타이머 등 지금 상태 유지), 지운 카드만 새로 만든다.
    fn restore(&mut self, target: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let current: Vec<WidgetPlacement> = self.ws.current_board().widgets.clone();
        let mut old_cards: Vec<Option<Card>> = self.cards.drain(..).map(Some).collect();
        let old_ids = std::mem::take(&mut self.ids);
        let selected_ids: Vec<u64> = self.selected.iter().filter_map(|&i| old_ids.get(i).copied()).collect();
        let mut placements = Vec::with_capacity(target.len());
        for (id, mut placement) in target {
            let card = match old_ids.iter().position(|&o| o == id) {
                Some(pos) => {
                    placement.state = current[pos].state.clone();
                    old_cards[pos].take().expect("카드 번호가 겹치지 않는다")
                }
                None => self.make_card(&placement, window, cx),
            };
            self.cards.push(card);
            self.ids.push(id);
            placements.push(placement);
        }
        self.ws.current_board_mut().widgets = placements;
        self.selected = self.ids.iter().enumerate().filter(|(_, id)| selected_ids.contains(id)).map(|(i, _)| i).collect();
        self.nudging = false;
        cx.notify();
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        let now = self.snapshot(cx);
        if let Some(before) = self.history.undo(now) {
            self.restore(before, window, cx);
        }
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        let now = self.snapshot(cx);
        if let Some(after) = self.history.redo(now) {
            self.restore(after, window, cx);
        }
    }

    /// 위젯이 들고 있는 상태를 보드 파일 쪽으로 옮긴다.
    fn sync_states(&mut self, cx: &Context<Self>) {
        let states: Vec<Option<serde_json::Value>> = self
            .cards
            .iter()
            .map(|card| match card {
                Card::Widget { instance, .. } => catch_unwind(AssertUnwindSafe(|| instance.save(cx))).ok().flatten(),
                _ => None,
            })
            .collect();
        let board = self.ws.current_board_mut();
        for (placement, state) in board.widgets.iter_mut().zip(states) {
            if let Some(state) = state {
                placement.state = state;
            }
        }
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

    fn add_widget(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(factory) = self.registry.find(key) else { return };
        let (w, h) = factory.default_size();
        let state = factory.default_state();
        self.record(cx);
        let area = (f32::from(window.viewport_size().width) as u32).saturating_sub(48).max(w);
        let board = self.ws.current_board_mut();
        let rect = board.free_rect(w, h, area, GAP);
        let index = board.add_widget(key, rect, state);
        let placement = board.widgets[index].clone();
        let card = self.make_card(&placement, window, cx);
        self.cards.push(card);
        let id = self.new_id();
        self.ids.push(id);
        self.selected = vec![index];
        cx.notify();
    }

    fn remove_widget(&mut self, index: usize, cx: &mut Context<Self>) {
        self.remove_many(&[index], cx);
    }

    fn remove_many(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        self.record(cx);
        let mut i = 0;
        self.cards.retain(|_| {
            let keep = !indices.contains(&i);
            i += 1;
            keep
        });
        let mut i = 0;
        self.ids.retain(|_| {
            let keep = !indices.contains(&i);
            i += 1;
            keep
        });
        self.ws.current_board_mut().remove_many(indices);
        self.selected.clear();
        cx.notify();
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.selected.clone();
        if !picked.is_empty() {
            self.remove_many(&picked, cx);
        }
    }

    /// 레이어 순서를 바꾸고, 카드와 고른 것도 같이 맞춘다.
    fn arrange(&mut self, how: Arrange, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        let order = self.ws.current_board_mut().arrange(&picked, how);
        permute(&mut self.cards, &order);
        permute(&mut self.ids, &order);
        self.selected = order.iter().enumerate().filter(|(_, old)| picked.contains(old)).map(|(new, _)| new).collect();
        cx.notify();
    }

    /// 고른 카드를 한 그룹으로 묶는다.
    fn group_selected(&mut self, cx: &mut Context<Self>) {
        self.tool_menu = None;
        let picked = self.ws.current_board().expand_groups(&self.selected);
        if picked.len() < 2 {
            self.notice = Some("두 개 이상 골라야 묶을 수 있어요".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().group(&picked);
        self.selected = picked;
        cx.notify();
    }

    fn ungroup_selected(&mut self, cx: &mut Context<Self>) {
        self.tool_menu = None;
        if self.selected.iter().all(|&i| self.ws.current_board().widgets.get(i).is_none_or(|w| w.group.is_none())) {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        self.ws.current_board_mut().ungroup(&picked);
        cx.notify();
    }

    /// 맞추기 (두 덩어리 이상, 그룹은 한 덩어리).
    fn align(&mut self, how: Align, cx: &mut Context<Self>) {
        self.tool_menu = None;
        let picked = self.selected.clone();
        let mut trial = self.ws.current_board().clone();
        if trial.align(&picked, how) == 0 {
            self.notice = Some("맞출 것이 없어요. 잠기지 않은 카드나 그룹을 두 개 이상 골라 주세요".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().align(&picked, how);
        cx.notify();
    }

    /// 같은 간격으로 늘어놓기 (세 덩어리 이상).
    fn distribute(&mut self, how: Distribute, cx: &mut Context<Self>) {
        self.tool_menu = None;
        let picked = self.selected.clone();
        let mut trial = self.ws.current_board().clone();
        if trial.distribute(&picked, how) == 0 {
            self.notice = Some("간격을 맞추려면 잠기지 않은 카드나 그룹을 세 개 이상 골라 주세요 (이미 같은 간격이면 그대로예요)".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.record(cx);
        self.ws.current_board_mut().distribute(&picked, how);
        cx.notify();
    }

    /// 고른 카드를 복제해 맨 위에 둔다. 복제본을 고른다.
    fn duplicate(&mut self, indices: &[usize], dx: i32, dy: i32, window: &mut Window, cx: &mut Context<Self>) {
        if indices.is_empty() {
            return;
        }
        self.record(cx);
        let new = self.ws.current_board_mut().duplicate(indices, dx, dy);
        for &i in &new {
            let placement = self.ws.current_board().widgets[i].clone();
            let card = self.make_card(&placement, window, cx);
            self.cards.push(card);
            let id = self.new_id();
            self.ids.push(id);
        }
        self.selected = new;
        cx.notify();
    }

    fn nudge(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        let picked = self.selected.clone();
        if !picked.iter().any(|&i| self.ws.current_board().widgets.get(i).is_some_and(|w| !w.locked)) {
            return;
        }
        if !self.nudging {
            self.record(cx);
            self.nudging = true;
        }
        self.ws.current_board_mut().move_many(&picked, dx, dy);
        cx.notify();
    }

    /// 고른 카드가 하나라도 풀려 있으면 모두 잠그고, 모두 잠겨 있으면 푼다.
    fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        let picked = self.selected.clone();
        let board = self.ws.current_board_mut();
        let lock = picked.iter().any(|&i| board.widgets.get(i).is_some_and(|w| !w.locked));
        for &i in &picked {
            if let Some(w) = board.widgets.get_mut(i) {
                w.locked = lock;
            }
        }
        cx.notify();
    }

    fn set_locked(&mut self, index: usize, locked: bool, cx: &mut Context<Self>) {
        self.record(cx);
        if let Some(w) = self.ws.current_board_mut().widgets.get_mut(index) {
            w.locked = locked;
            cx.notify();
        }
    }

    /// 숨기면 고른 것에서도 뺀다 (보이지 않는 카드를 방향키로 옮기지 않게).
    fn set_hidden(&mut self, index: usize, hidden: bool, cx: &mut Context<Self>) {
        self.record(cx);
        self.apply_hidden(index, hidden, cx);
    }

    fn apply_hidden(&mut self, index: usize, hidden: bool, cx: &mut Context<Self>) {
        if let Some(w) = self.ws.current_board_mut().widgets.get_mut(index) {
            w.hidden = hidden;
            if hidden {
                self.selected.retain(|&i| i != index);
            }
            cx.notify();
        }
    }

    fn hide_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        self.record(cx);
        for index in self.selected.clone() {
            self.apply_hidden(index, true, cx);
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let board = self.ws.current_board();
        self.selected = (0..board.widgets.len()).filter(|&i| !board.widgets[i].hidden).collect();
        cx.notify();
    }

    /// 레이어 목록에서 한 줄을 눌렀을 때. Shift·Ctrl 이면 더하거나 뺀다.
    fn select_from_list(&mut self, index: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if modifiers.shift || modifiers.control {
            if let Some(pos) = self.selected.iter().position(|&i| i == index) {
                self.selected.remove(pos);
            } else {
                self.selected.push(index);
            }
        } else {
            self.selected = vec![index];
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// 창 좌표를 캔버스 좌표로.
    fn to_canvas(&self, position: Point<Pixels>) -> (i32, i32) {
        let origin = self.canvas_bounds.get().origin;
        (round(position.x - origin.x), round(position.y - origin.y))
    }

    /// 카드 머리를 눌렀을 때: 고르고, 옮기기를 준비한다.
    fn press_card(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.add_menu_open = false;
        window.focus(&self.focus, cx);
        self.tool_menu = None;
        let toggle = event.modifiers.shift || event.modifiers.control;
        let was_selected = self.selected.contains(&index);
        // 그룹에 든 카드는 그룹 전체를 고른다.
        let members = self.ws.current_board().expand_groups(&[index]);
        let click = match (toggle, was_selected) {
            (true, true) => ClickAction::Deselect(index),
            (true, false) => {
                for m in members {
                    if !self.selected.contains(&m) {
                        self.selected.push(m);
                    }
                }
                ClickAction::Nothing
            }
            (false, true) => ClickAction::SelectOnly(index),
            (false, false) => {
                self.selected = members;
                ClickAction::Nothing
            }
        };
        let board = self.ws.current_board();
        let mut indices: Vec<usize> = self.selected.iter().copied().filter(|&i| !board.widgets[i].locked).collect();
        // 잠긴 카드를 잡으면 아무것도 옮기지 않는다 (끌어도 문턱을 넘지 않는다).
        if board.widgets[index].locked {
            indices.clear();
        }
        let origins = indices.iter().map(|&i| board.widgets[i].rect).collect();
        self.drag = Some(Drag {
            kind: DragKind::Move { anchor: index, indices, origins },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click,
        });
        cx.notify();
    }

    fn press_grip(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let placement = &self.ws.current_board().widgets[index];
        if placement.locked {
            return;
        }
        self.selected = vec![index];
        self.drag = Some(Drag {
            kind: DragKind::Resize { index, origin: placement.rect },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click: ClickAction::Nothing,
        });
        cx.notify();
    }

    /// 카드 안(머리가 아닌 곳)을 눌렀을 때: 입력칸은 그대로 쓰게 두고 고르기만 한다.
    fn press_card_body(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.add_menu_open {
            self.add_menu_open = false;
        }
        self.tool_menu = None;
        let members = self.ws.current_board().expand_groups(&[index]);
        if event.modifiers.shift || event.modifiers.control {
            for m in members {
                if !self.selected.contains(&m) {
                    self.selected.push(m);
                }
            }
        } else if !self.selected.contains(&index) || self.selected.len() != members.len() {
            self.selected = members;
        }
        cx.notify();
    }

    /// 빈 곳을 눌렀을 때: 고르기를 풀고(Shift·Ctrl 이면 그대로) 사각형으로 고르기를 시작한다.
    fn press_canvas(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.tool_menu = None;
        let additive = event.modifiers.shift || event.modifiers.control;
        if !additive {
            self.selected.clear();
        }
        self.drag = Some(Drag {
            kind: DragKind::Marquee { start: self.to_canvas(event.position), additive, base: self.selected.clone() },
            start: event.position,
            delta: Point::default(),
            modifiers: event.modifiers,
            moved: false,
            click: ClickAction::Nothing,
        });
        cx.notify();
    }

    fn on_drag_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.delta = event.position - drag.start;
            drag.modifiers = event.modifiers;
            if !drag.moved {
                let (dx, dy) = (f32::from(drag.delta.x), f32::from(drag.delta.y));
                let locked = matches!(&drag.kind, DragKind::Move { indices, .. } if indices.is_empty());
                drag.moved = !locked && dx.hypot(dy) >= DRAG_THRESHOLD;
            }
            if drag.moved {
                cx.notify();
            }
        }
    }

    fn on_drag_end(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut drag) = self.drag.take() else { return };
        drag.modifiers = event.modifiers;
        if !drag.moved {
            match drag.click {
                ClickAction::SelectOnly(i) => self.selected = self.ws.current_board().expand_groups(&[i]),
                ClickAction::Deselect(i) => {
                    let members = self.ws.current_board().expand_groups(&[i]);
                    self.selected.retain(|s| !members.contains(s));
                }
                ClickAction::Nothing => {}
            }
            cx.notify();
            return;
        }
        let snap = self.ws.current_board().snap;
        let widgets = &self.ws.current_board().widgets;
        let planned_move = drag.plan_move(widgets, snap);
        let planned_resize = drag.plan_resize(widgets, snap);
        match &drag.kind {
            DragKind::Move { indices, .. } => {
                if let Some(((dx, dy), _)) = planned_move {
                    if drag.modifiers.control {
                        // Ctrl 을 누른 채 놓으면 원본은 두고 복제본을 그 자리에 놓는다.
                        let indices = indices.clone();
                        self.duplicate(&indices, dx, dy, window, cx);
                    } else if (dx, dy) != (0, 0) {
                        self.record(cx);
                        self.ws.current_board_mut().move_many(indices, dx, dy);
                    }
                }
            }
            DragKind::Resize { index, .. } => {
                if let Some((_, rect, _)) = planned_resize {
                    let index = *index;
                    if self.ws.current_board().widgets.get(index).is_some_and(|w| w.rect != rect) {
                        self.record(cx);
                        self.ws.current_board_mut().widgets[index].rect = rect;
                    }
                }
            }
            DragKind::Marquee { additive, base, .. } => {
                if let Some(area) = drag.marquee() {
                    let hit = self.ws.current_board().hit(&area);
                    let mut picked = if *additive { base.clone() } else { Vec::new() };
                    for i in hit {
                        if !picked.contains(&i) {
                            picked.push(i);
                        }
                    }
                    self.selected = self.ws.current_board().expand_groups(&picked);
                }
            }
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // 카드 안의 입력칸이 키를 받고 있으면 건드리지 않는다.
        if !self.focus.is_focused(window) {
            return;
        }
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        if key == "escape" {
            if self.tool_menu.take().is_some() {
                cx.notify();
                return;
            }
            if self.drag.take().is_none() {
                self.selected.clear();
            }
            cx.notify();
            return;
        }
        if self.drag.is_some() {
            return;
        }
        let step = if m.shift { 10 } else { 1 };
        match (ctrl, key) {
            (false, "left") => self.nudge(-step, 0, cx),
            (false, "right") => self.nudge(step, 0, cx),
            (false, "up") => self.nudge(0, -step, cx),
            (false, "down") => self.nudge(0, step, cx),
            (false, "delete" | "backspace") => self.remove_selected(cx),
            (true, "a") => self.select_all(cx),
            (true, "d") => {
                let picked = self.selected.clone();
                self.duplicate(&picked, DUPLICATE_OFFSET, DUPLICATE_OFFSET, window, cx);
            }
            (true, "l") => self.toggle_lock(cx),
            (true, "g") if m.shift => self.ungroup_selected(cx),
            (true, "g") => self.group_selected(cx),
            (true, "z") if m.shift => self.redo(window, cx),
            (true, "z") => self.undo(window, cx),
            (true, "y") => self.redo(window, cx),
            (true, "]" | "}") => self.arrange(if m.shift { Arrange::ToFront } else { Arrange::Forward }, cx),
            (true, "[" | "{") => self.arrange(if m.shift { Arrange::ToBack } else { Arrange::Backward }, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn rect_px(rect: Rect) -> (Pixels, Pixels, Pixels, Pixels) {
    (px(rect.x as f32), px(rect.y as f32), px(rect.width as f32), px(rect.height as f32))
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let border = theme.border;
        let muted = theme.muted_foreground;
        let background = theme.background;
        let foreground = theme.foreground;
        let accent = theme.primary;
        let danger = theme.danger;
        let card_bg = theme.popover;
        let chrome_bg = theme.title_bar;
        let pill_bg = theme.secondary;
        let radius = px(14.0);

        // 프로젝트 탭: 알약 모양 묶음
        let selected_project = self.ws.selected_project;
        let project_names: Vec<SharedString> = self.ws.projects.iter().map(|p| p.name.clone().into()).collect();
        let mut project_tabs: Vec<AnyElement> = Vec::new();
        for (i, name) in project_names.into_iter().enumerate() {
            let active = i == selected_project;
            project_tabs.push(
                div()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .cursor_pointer()
                    .text_sm()
                    .when(active, |d| d.bg(accent).text_color(theme.primary_foreground))
                    .when(!active, |d| d.text_color(muted).hover(|d| d.text_color(foreground)))
                    .child(name)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select_project(i, w, cx)))
                    .into_any_element(),
            );
        }
        project_tabs.push(
            div()
                .px_2()
                .py_1()
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .text_color(muted)
                .hover(|d| d.text_color(foreground))
                .child("＋")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_project(w, cx)))
                .into_any_element(),
        );

        // 보드 탭: 밑줄
        let project = &self.ws.projects[selected_project];
        let selected_workflow = project.selected_workflow;
        let board_names: Vec<SharedString> = project.workflows.iter().map(|b| b.name.clone().into()).collect();
        let mut board_tabs: Vec<AnyElement> = Vec::new();
        for (i, name) in board_names.into_iter().enumerate() {
            let active = i == selected_workflow;
            board_tabs.push(
                div()
                    .px_3()
                    .pt_1()
                    .pb(px(6.0))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active { accent } else { gpui_kit::transparent_black() })
                    .text_color(if active { foreground } else { muted })
                    .hover(|d| d.text_color(foreground))
                    .child(name)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select_workflow(i, w, cx)))
                    .into_any_element(),
            );
        }
        board_tabs.push(
            div()
                .px_2()
                .pt_1()
                .pb(px(6.0))
                .cursor_pointer()
                .text_color(muted)
                .hover(|d| d.text_color(foreground))
                .child("＋ 보드")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_workflow(w, cx)))
                .into_any_element(),
        );

        // 위젯 추가: "＋ 위젯" 을 누르면 목록이 펼쳐진다.
        let addable: Vec<(&'static str, &'static str)> =
            self.registry.widgets().iter().map(|w| (w.key(), w.display_name())).collect();
        let menu_items: Vec<AnyElement> = addable
            .into_iter()
            .map(|(key, name)| {
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(foreground)
                    .hover(|d| d.bg(theme.secondary_hover))
                    .child(name)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            this.add_menu_open = false;
                            this.add_widget(key, w, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        let add_menu = div()
            .relative()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(pill_bg)
                    .cursor_pointer()
                    .text_xs()
                    .text_color(foreground)
                    .hover(|d| d.bg(theme.secondary_hover))
                    .child("＋ 위젯")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.add_menu_open = !this.add_menu_open;
                            cx.notify();
                        }),
                    ),
            )
            .when(self.add_menu_open, |d| {
                d.child(
                    gpui_kit::deferred(
                        div()
                            .absolute()
                            .top(px(32.0))
                            .right_0()
                            .w(px(180.0))
                            .p_1()
                            .flex()
                            .flex_col()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .rounded(px(12.0))
                            .shadow_lg()
                            .children(menu_items),
                    )
                    .with_priority(1),
                )
            });
        let add_buttons = vec![add_menu.into_any_element()];

        // 카드
        let board = self.ws.current_board();
        let snap = board.snap;
        let (mut extent_w, mut extent_h) = board.extent();
        // 끄는 중이면 카드마다 보일 자리를 정한다.
        let active = self.drag.as_ref().filter(|d| d.moved);
        let mut guide_lines: Vec<Guide> = Vec::new();
        let moving: Option<(Vec<usize>, (i32, i32), bool)> = active.and_then(|d| {
            let (delta, lines) = d.plan_move(&board.widgets, snap)?;
            guide_lines.extend(lines);
            match &d.kind {
                DragKind::Move { indices, .. } => Some((indices.clone(), delta, d.modifiers.control)),
                _ => None,
            }
        });
        let resizing: Option<(usize, Rect)> = active.and_then(|d| {
            let (index, rect, lines) = d.plan_resize(&board.widgets, snap)?;
            guide_lines.extend(lines);
            Some((index, rect))
        });
        let mut cards: Vec<AnyElement> = Vec::new();
        let mut lifted: Vec<AnyElement> = Vec::new();
        for (index, (placement, card)) in board.widgets.iter().zip(&self.cards).enumerate() {
            if placement.hidden {
                continue;
            }
            let selected = self.selected.contains(&index);
            let locked = placement.locked;
            let mut dragging = false;
            let mut shown = placement.rect;
            if let Some((indices, (dx, dy), copy)) = &moving
                && indices.contains(&index)
            {
                dragging = true;
                if !copy {
                    shown = Rect { x: shown.x + dx, y: shown.y + dy, ..shown };
                }
            }
            if let Some((i, rect)) = resizing
                && i == index
            {
                dragging = true;
                shown = rect;
            }
            let (left, top, width, height) = rect_px(shown);
            let (kind_title, body): (SharedString, AnyElement) = match card {
                Card::Widget { title, instance } => (title.clone(), instance.view.clone().into_any_element()),
                Card::Missing { key } => (
                    "없는 위젯".into(),
                    div().text_sm().text_color(muted).child(format!("{key} — 상태는 보존됨")).into_any_element(),
                ),
                Card::Failed { key } => (
                    "오류".into(),
                    div().text_sm().text_color(muted).child(format!("{key} 를 만드는 중 panic")).into_any_element(),
                ),
            };
            let title: SharedString = placement.title.clone().map(Into::into).unwrap_or(kind_title);
            let group = SharedString::from(format!("card-{index}"));
            let header = div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(30.0))
                .pl_3()
                .pr_2()
                .text_xs()
                .text_color(muted)
                .when(!locked, |d| d.cursor_move())
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| this.press_card(index, e, w, cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size(px(6.0)).rounded_full().bg(if locked { muted } else { accent }))
                        .child(title)
                        .when(locked, |d| d.child(div().px_1p5().rounded_md().bg(pill_bg).child("잠김"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .child(
                            div()
                                .id(SharedString::from(format!("gear-{index}")))
                                .invisible()
                                .group_hover(group.clone(), |d| d.visible())
                                .size(px(20.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|d| d.bg(theme.secondary_hover).text_color(foreground))
                                .child("⚙")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                                        cx.stop_propagation();
                                        this.open_options(index, w, cx);
                                    }),
                                ),
                        )
                        .child(
                    div()
                        .invisible()
                        .group_hover(group.clone(), |d| d.visible())
                        .when(locked, |d| d.hidden())
                        .size(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|d| d.bg(danger).text_color(theme.danger_foreground))
                        .child("×")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.remove_widget(index, cx);
                            }),
                        ),
                        ),
                );
            let grip = div()
                .absolute()
                .right(px(4.0))
                .bottom(px(4.0))
                .size(px(12.0))
                .cursor_nwse_resize()
                .when(!selected, |d| d.invisible().group_hover(group.clone(), |d| d.visible()))
                .border_r_2()
                .border_b_2()
                .rounded_br(px(6.0))
                .border_color(if selected { accent } else { muted })
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| this.press_grip(index, e, w, cx)));
            let element = div()
                .group(group)
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .flex()
                .flex_col()
                .bg(card_bg)
                .when(selected, |d| d.border_2().border_color(accent))
                .when(!selected, |d| d.border_1().border_color(if dragging { accent } else { border }))
                .rounded(radius)
                .shadow_md()
                .when(dragging, |d| d.opacity(0.9).shadow_lg())
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _w, cx| this.press_card_body(index, e, cx)))
                .child(header)
                .child(div().flex_1().px_3().pb_3().child(body))
                .when(!locked, |d| d.child(grip))
                .into_any_element();
            // 끄는 카드는 다른 카드 위에 그린다 (놓으면 레이어 순서는 그대로).
            if dragging {
                lifted.push(element);
            } else {
                cards.push(element);
            }
        }
        cards.extend(lifted);

        // 끄는 중이면 놓일 자리와 좌표를 보여 준다.
        let mut previews: Vec<AnyElement> = Vec::new();
        let outline = |rect: Rect, label: Option<String>| {
            let (left, top, width, height) = rect_px(rect);
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .rounded(radius)
                .border_2()
                .border_dashed()
                .border_color(accent)
                .children(label.map(|label| {
                    div()
                        .absolute()
                        .top(px(-26.0))
                        .left_0()
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .bg(accent)
                        .text_xs()
                        .text_color(theme.primary_foreground)
                        .whitespace_nowrap()
                        .child(label)
                }))
                .into_any_element()
        };
        if let (Some((indices, (dx, dy), copy)), Some(drag)) = (&moving, &self.drag) {
            let anchor = match &drag.kind {
                DragKind::Move { anchor, .. } => *anchor,
                _ => indices[0],
            };
            for &i in indices {
                let r = board.widgets[i].rect;
                let target = Rect { x: (r.x + dx).max(0), y: (r.y + dy).max(0), ..r };
                extent_w = extent_w.max(target.right());
                extent_h = extent_h.max(target.bottom());
                let label = (i == anchor).then(|| {
                    let mut text = format!("x {}  y {}", target.x, target.y);
                    if indices.len() > 1 {
                        text.push_str(&format!("  ·  {}개", indices.len()));
                    }
                    if *copy {
                        text.push_str("  ·  복제");
                    }
                    if drag.modifiers.shift {
                        text.push_str("  ·  한 방향");
                    }
                    if drag.modifiers.alt {
                        text.push_str("  ·  맞춤 끔");
                    }
                    text
                });
                previews.push(outline(target, label));
            }
        }
        if let (Some((_, rect)), Some(drag)) = (resizing, &self.drag) {
            extent_w = extent_w.max(rect.right());
            extent_h = extent_h.max(rect.bottom());
            let mut text = format!("{} × {}", rect.width, rect.height);
            if drag.modifiers.shift {
                text.push_str("  ·  비율 유지");
            }
            if drag.modifiers.control {
                text.push_str("  ·  가운데 기준");
            }
            if drag.modifiers.alt {
                text.push_str("  ·  맞춤 끔");
            }
            previews.push(outline(rect, Some(text)));
        }
        if let Some(area) = self.drag.as_ref().filter(|d| d.moved).and_then(Drag::marquee) {
            let (left, top, width, height) = rect_px(area);
            previews.push(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(width)
                    .h(height)
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(accent)
                    .bg(accent.opacity(0.12))
                    .into_any_element(),
            );
        }

        // 고른 카드가 든 그룹은 그룹 전체를 점선으로 감싼다 (끄는 중에는 그리지 않는다).
        if self.drag.as_ref().is_none_or(|d| !d.moved) {
            let mut seen: Vec<u32> = Vec::new();
            for &i in &self.selected {
                let Some(g) = board.widgets.get(i).and_then(|w| w.group) else { continue };
                if seen.contains(&g) {
                    continue;
                }
                seen.push(g);
                let members: Vec<&WidgetPlacement> = board.widgets.iter().filter(|w| w.group == Some(g) && !w.hidden).collect();
                let Some(first) = members.first() else { continue };
                let bounds = members.iter().skip(1).fold(first.rect, |r, w| r.union(&w.rect));
                let (left, top, width, height) = rect_px(bounds);
                previews.push(
                    div()
                        .absolute()
                        .left(left - px(6.0))
                        .top(top - px(6.0))
                        .w(width + px(12.0))
                        .h(height + px(12.0))
                        .rounded(px(18.0))
                        .border_1()
                        .border_dashed()
                        .border_color(accent.opacity(0.7))
                        .child(
                            div()
                                .absolute()
                                .top(px(-20.0))
                                .right(px(8.0))
                                .px_1p5()
                                .rounded_md()
                                .bg(background)
                                .text_xs()
                                .text_color(accent)
                                .child(format!("그룹 {g}")),
                        )
                        .into_any_element(),
                );
            }
        }

        // 맞춤선
        let guide_color = theme.warning;
        for g in &guide_lines {
            let line = if g.vertical {
                div().absolute().left(px(g.pos as f32)).top(px(g.from as f32)).w(px(1.0)).h(px((g.to - g.from).max(1) as f32))
            } else {
                div().absolute().top(px(g.pos as f32)).left(px(g.from as f32)).h(px(1.0)).w(px((g.to - g.from).max(1) as f32))
            };
            previews.push(line.bg(guide_color).into_any_element());
        }

        // 고른 카드가 있으면 정렬 도구를 보여 준다.
        let tool = |label: &'static str, hint: &'static str| {
            div()
                .id(label)
                .px_2()
                .py_0p5()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .text_color(foreground)
                .hover(|d| d.bg(theme.secondary_hover))
                .when(!hint.is_empty(), |d| d.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(hint).build(window, cx)))
                .child(label)
        };
        let any_unlocked = self.selected.iter().any(|&i| board.widgets.get(i).is_some_and(|w| !w.locked));
        let mut tools: Vec<AnyElement> = Vec::new();
        if !self.selected.is_empty() {
            tools.push(div().px_2().text_xs().text_color(accent).child(format!("{}개 고름", self.selected.len())).into_any_element());
            let menu_item = |label: &'static str, hint: &'static str| {
                div()
                    .flex()
                    .justify_between()
                    .gap_4()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(foreground)
                    .hover(|d| d.bg(theme.secondary_hover))
                    .child(label)
                    .child(div().text_color(muted).child(hint))
            };
            let menu = |open: bool, button: gpui_kit::Stateful<gpui_kit::Div>, which: ToolMenu, items: Vec<AnyElement>| {
                div()
                    .relative()
                    .child(button.when(open, |d| d.bg(theme.secondary_hover)).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.tool_menu = if this.tool_menu == Some(which) { None } else { Some(which) };
                            cx.notify();
                        }),
                    ))
                    .when(open, |d| {
                        d.child(
                            gpui_kit::deferred(
                                div()
                                    .absolute()
                                    .top(px(26.0))
                                    .left_0()
                                    .w(px(210.0))
                                    .p_1()
                                    .flex()
                                    .flex_col()
                                    .bg(card_bg)
                                    .border_1()
                                    .border_color(border)
                                    .rounded(px(12.0))
                                    .shadow_lg()
                                    .children(items),
                            )
                            .with_priority(1),
                        )
                    })
                    .into_any_element()
            };
            let order_items = [
                ("맨 앞으로", "Ctrl+Shift+]", Arrange::ToFront),
                ("앞으로", "Ctrl+]", Arrange::Forward),
                ("뒤로", "Ctrl+[", Arrange::Backward),
                ("맨 뒤로", "Ctrl+Shift+[", Arrange::ToBack),
            ]
            .into_iter()
            .map(|(label, hint, how)| {
                menu_item(label, hint)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.tool_menu = None;
                        this.arrange(how, cx);
                    }))
                    .into_any_element()
            })
            .collect();
            tools.push(menu(self.tool_menu == Some(ToolMenu::Order), tool("순서 ▾", ""), ToolMenu::Order, order_items));
            let mut align_items: Vec<AnyElement> = [
                ("왼쪽 맞춤", "", Align::Left),
                ("가로 가운데 맞춤", "", Align::Center),
                ("오른쪽 맞춤", "", Align::Right),
                ("위쪽 맞춤", "", Align::Top),
                ("세로 가운데 맞춤", "", Align::Middle),
                ("아래쪽 맞춤", "", Align::Bottom),
            ]
            .into_iter()
            .map(|(label, hint, how)| {
                menu_item(label, hint)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.align(how, cx);
                    }))
                    .into_any_element()
            })
            .collect();
            align_items.push(div().h(px(1.0)).my_1().bg(border).into_any_element());
            for (label, how) in [("가로 간격 같게", Distribute::Horizontal), ("세로 간격 같게", Distribute::Vertical)] {
                align_items.push(
                    menu_item(label, "3개 이상")
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.distribute(how, cx);
                        }))
                        .into_any_element(),
                );
            }
            tools.push(menu(self.tool_menu == Some(ToolMenu::Align), tool("맞춤 ▾", ""), ToolMenu::Align, align_items));
            let grouped = self.selected.iter().any(|&i| board.widgets.get(i).is_some_and(|w| w.group.is_some()));
            let ungrouped_count = self.selected.iter().filter(|&&i| board.widgets.get(i).is_some_and(|w| w.group.is_none())).count();
            let groups: Vec<u32> = {
                let mut g: Vec<u32> = self.selected.iter().filter_map(|&i| board.widgets.get(i).and_then(|w| w.group)).collect();
                g.sort();
                g.dedup();
                g
            };
            // 한 그룹만 골랐으면 "풀기", 아니면 (둘 이상이면) "묶기".
            if grouped && ungrouped_count == 0 && groups.len() == 1 {
                tools.push(
                    tool("그룹 풀기", "Ctrl+Shift+G")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.ungroup_selected(cx);
                        }))
                        .into_any_element(),
                );
            } else if self.selected.len() >= 2 {
                tools.push(
                    tool("그룹 묶기", "Ctrl+G")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                            cx.stop_propagation();
                            this.group_selected(cx);
                        }))
                        .into_any_element(),
                );
            }
            tools.push(
                tool(if any_unlocked { "잠그기" } else { "잠금 풀기" }, "Ctrl+L")
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.toggle_lock(cx);
                    }))
                    .into_any_element(),
            );
            tools.push(
                tool("숨기기", "레이어 창에서 다시 보이게 해요")
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.hide_selected(cx);
                    }))
                    .into_any_element(),
            );
            tools.push(
                tool("복제", "Ctrl+D, 또는 Ctrl 을 누른 채 끌어 놓기")
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        let picked = this.selected.clone();
                        this.duplicate(&picked, DUPLICATE_OFFSET, DUPLICATE_OFFSET, w, cx);
                    }))
                    .into_any_element(),
            );
            if self.selected.len() == 1 {
                let index = self.selected[0];
                tools.push(
                    tool("카드 설정", "제목·데이터소스 연결")
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            this.open_options(index, w, cx);
                        }))
                        .into_any_element(),
                );
            }
            tools.push(
                tool("삭제", "Delete")
                    .text_color(danger)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        this.remove_selected(cx);
                    }))
                    .into_any_element(),
            );
        }
        let history_tool = |label: &'static str, hint: &'static str, enabled: bool| {
            div()
                .id(label)
                .px_2()
                .py_0p5()
                .rounded_md()
                .text_xs()
                .when(enabled, |d| d.cursor_pointer().text_color(foreground).hover(|d| d.bg(theme.secondary_hover)))
                .when(!enabled, |d| d.text_color(muted).opacity(0.5))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(hint).build(window, cx))
                .child(label)
        };
        tools.push(
            history_tool("↶ 되돌리기", "Ctrl+Z", self.history.can_undo())
                .ml_2()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.undo(w, cx);
                }))
                .into_any_element(),
        );
        tools.push(
            history_tool("↷ 다시", "Ctrl+Y", self.history.can_redo())
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.redo(w, cx);
                }))
                .into_any_element(),
        );
        let layers_open = self.layers_open;
        tools.push(
            div()
                .ml_2()
                .px_3()
                .py_0p5()
                .rounded_full()
                .border_1()
                .border_color(if layers_open { accent } else { border })
                .when(layers_open, |d| d.text_color(accent))
                .cursor_pointer()
                .text_xs()
                .hover(|d| d.bg(theme.secondary_hover))
                .child("레이어")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    this.layers_open = !this.layers_open;
                    if this.layers_open {
                        this.options_for = None;
                    }
                    cx.notify();
                }))
                .into_any_element(),
        );

        // 레이어 창: 위에 있는 카드가 먼저 나온다.
        let layer_panel = self.layers_open.then(|| {
            let rows: Vec<AnyElement> = board
                .widgets
                .iter()
                .enumerate()
                .rev()
                .map(|(index, placement)| {
                    let name: SharedString = placement.title.clone().map(Into::into).unwrap_or_else(|| {
                        match self.cards.get(index) {
                            Some(Card::Widget { title, .. }) => title.clone(),
                            Some(Card::Missing { key }) | Some(Card::Failed { key }) => key.clone(),
                            None => placement.widget.clone().into(),
                        }
                    });
                    let selected = self.selected.contains(&index);
                    let (hidden, locked) = (placement.hidden, placement.locked);
                    let switch = |id: String, label: &'static str, on: bool| {
                        div()
                            .id(SharedString::from(id))
                            .px_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .text_xs()
                            .when(on, |d| d.bg(pill_bg).text_color(foreground))
                            .when(!on, |d| d.text_color(muted))
                            .hover(|d| d.bg(theme.secondary_hover))
                            .child(label)
                    };
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(selected, |d| d.bg(theme.secondary_hover).text_color(accent))
                        .when(hidden, |d| d.text_color(muted))
                        .hover(|d| d.bg(theme.secondary_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                            this.select_from_list(index, e.modifiers, w, cx)
                        }))
                        .children(placement.group.map(|g| {
                            div().px_1p5().rounded_md().border_1().border_color(border).text_xs().text_color(muted).child(format!("그룹 {g}"))
                        }))
                        .child(div().flex_1().truncate().child(name))
                        .child(
                            div()
                                .flex()
                                .gap_0p5()
                                .child(switch(format!("hide-{index}"), if hidden { "숨김" } else { "보임" }, hidden).on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.set_hidden(index, !hidden, cx);
                                    }),
                                ))
                                .child(switch(format!("lock-{index}"), if locked { "잠김" } else { "풀림" }, locked).on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                        cx.stop_propagation();
                                        this.set_locked(index, !locked, cx);
                                    }),
                                )),
                        )
                        .into_any_element()
                })
                .collect();
            div()
                .w(px(250.0))
                .flex_none()
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .bg(chrome_bg)
                .border_l_1()
                .border_color(border)
                .child(div().px_2().pb_1().text_xs().text_color(muted).child("레이어 (위에 있는 것부터)"))
                .when(rows.is_empty(), |d| d.child(div().px_2().text_sm().text_color(muted).child("위젯이 없어요")))
                .children(rows)
        });

        let primary_fg = theme.primary_foreground;
        let hover_bg = theme.secondary_hover;
        // 카드 설정 창: 고른 카드 하나의 제목과 위젯 설정, 데이터소스 연결.
        let options_index = self.options_for.and_then(|id| self.ids.iter().position(|&i| i == id));
        let options_panel = options_index.map(|index| {
            let placement = &board.widgets[index];
            let factory = self.registry.find(&placement.widget);
            let kind_name: SharedString = factory.map(|f| f.display_name().to_string()).unwrap_or_else(|| placement.widget.clone()).into();
            let id = self.ids[index];
            let state = placement.state.clone();
            let get = |key: &str| state.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let source = get("source");
            let hub = (!source.is_empty()).then(|| live::hub(cx, &source)).flatten();
            let label = |text: &'static str| div().pt_2().text_xs().text_color(muted).child(text);
            let chip = |text: SharedString, on: bool| {
                div()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .text_xs()
                    .cursor_pointer()
                    .when(on, |d| d.bg(accent).text_color(primary_fg))
                    .when(!on, |d| d.border_1().border_color(border).hover(|d| d.bg(hover_bg)))
                    .child(text)
            };
            let pick = |key: &'static str, value: serde_json::Value, text: SharedString, on: bool, cx: &mut Context<Self>| {
                chip(text, on)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        this.set_option(id, key, value.clone(), w, cx);
                    }))
                    .into_any_element()
            };
            let mut body: Vec<AnyElement> = Vec::new();
            if let Some(title) = &self.title_input {
                body.push(label("제목").into_any_element());
                body.push(Input::new(title).small().into_any_element());
            }
            let fields = factory.map(|f| f.options()).unwrap_or_default();
            for field in fields {
                body.push(label(field.label).into_any_element());
                let current = get(field.key);
                let mut chips: Vec<AnyElement> = Vec::new();
                match &field.kind {
                    OptionKind::Text | OptionKind::Number => {
                        if let Some((_, input)) = self.option_inputs.iter().find(|(k, _)| *k == field.key) {
                            body.push(Input::new(input).small().into_any_element());
                        }
                        continue;
                    }
                    OptionKind::Bool => {
                        let on = state.get(field.key).and_then(|v| v.as_bool()).unwrap_or(false);
                        chips.push(pick(field.key, serde_json::json!(true), "예".into(), on, cx));
                        chips.push(pick(field.key, serde_json::json!(false), "아니요".into(), !on, cx));
                    }
                    OptionKind::Choice(choices) => {
                        for (value, text) in choices.iter() {
                            chips.push(pick(field.key, serde_json::json!(value), (*text).into(), current == *value, cx));
                        }
                    }
                    OptionKind::Source(kinds) => {
                        for (sid, name, kind) in live::list(cx) {
                            if !kinds.is_empty() && !kinds.contains(&kind.as_str()) {
                                continue;
                            }
                            let on = current == sid;
                            chips.push(pick(field.key, serde_json::json!(sid), name.into(), on, cx));
                        }
                        chips.push(pick(field.key, serde_json::Value::Null, "연결 안 함".into(), current.is_empty(), cx));
                        let open_id = (!current.is_empty()).then(|| current.clone());
                        chips.push(
                            chip("데이터소스 창 열기".into(), false)
                                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                                    cx.stop_propagation();
                                    crate::sources_view::open(open_id.clone(), cx);
                                }))
                                .into_any_element(),
                        );
                    }
                    OptionKind::Point(filter) => match &hub {
                        Some(hub) => {
                            let points: Vec<_> = hub.read(cx).state.points().to_vec();
                            for p in points {
                                let ok = match filter {
                                    PointFilter::Any => true,
                                    PointFilter::Number => p.kind == ValueKind::Number,
                                    PointFilter::Boolean => p.kind == ValueKind::Boolean,
                                    PointFilter::Writable => p.writable,
                                };
                                if ok {
                                    let on = current == p.id;
                                    chips.push(pick(field.key, serde_json::json!(p.id), p.name.clone().into(), on, cx));
                                }
                            }
                            if chips.is_empty() {
                                chips.push(div().text_xs().text_color(muted).child("고를 수 있는 값이 없어요").into_any_element());
                            }
                        }
                        None => chips.push(div().text_xs().text_color(muted).child("먼저 데이터소스를 고르세요").into_any_element()),
                    },
                    OptionKind::Action => {
                        if source.is_empty() {
                            chips.push(div().text_xs().text_color(muted).child("먼저 데이터소스를 고르세요").into_any_element());
                        }
                        for a in live::actions_of(cx, &source) {
                            let on = current == a.id;
                            chips.push(pick(field.key, serde_json::json!(a.id), a.name.clone().into(), on, cx));
                        }
                    }
                    OptionKind::Collection => match &hub {
                        Some(hub) => {
                            let collections: Vec<_> = hub.read(cx).state.collections().to_vec();
                            for c in collections {
                                let on = current == c.id;
                                chips.push(pick(field.key, serde_json::json!(c.id), c.name.clone().into(), on, cx));
                            }
                            if chips.is_empty() {
                                chips.push(div().text_xs().text_color(muted).child("이 데이터소스에는 목록이 없어요").into_any_element());
                            }
                        }
                        None => chips.push(div().text_xs().text_color(muted).child("먼저 데이터소스를 고르세요").into_any_element()),
                    },
                }
                body.push(div().flex().flex_wrap().gap_1().children(chips).into_any_element());
            }
            div()
                .id("card-options")
                .w(px(270.0))
                .flex_none()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .overflow_y_scroll()
                .bg(chrome_bg)
                .border_l_1()
                .border_color(border)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(format!("카드 설정 · {kind_name}")))
                        .child(chip("닫기".into(), false).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                                cx.stop_propagation();
                                this.close_options(cx);
                            }),
                        )),
                )
                .children(body)
        });

        let bounds_cell = self.canvas_bounds.clone();
        let bounds_probe = canvas(move |bounds, _, _| bounds_cell.set(bounds), |_, _, _, _| {}).absolute().size_full();

        let viewport = window.viewport_size();
        let canvas_w = px((extent_w + 40) as f32).max(viewport.width - px(48.0));
        let canvas_h = px((extent_h + 80) as f32).max(viewport.height - px(170.0));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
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
            // 맨 윗줄이 제목줄을 겸한다: 끌기 영역, 탭, 버튼, 오른쪽 끝에 창 버튼.
            .child(
                div()
                    .flex()
                    .items_start()
                    .bg(chrome_bg)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(chrome::drag_area().w_full().h(px(12.0)))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .pt_1()
                                    .pb_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .child(
                                                chrome::drag_area()
                                                    .pl_5()
                                                    .pr_4()
                                                    .text_lg()
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(accent)
                                                    .child("Corathing"),
                                            )
                                            .child(div().flex().items_center().gap_1().p_1().rounded_full().bg(pill_bg).children(project_tabs)),
                                    )
                                    // 탭과 버튼 사이 빈 곳도 잡고 끌 수 있다.
                                    .child(chrome::drag_area().flex_1().min_w(px(24.0)).h(px(34.0)))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .pl_5()
                                            .children(add_buttons)
                                            .child(
                                                div()
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_full()
                                                    .bg(accent)
                                                    .text_color(theme.primary_foreground)
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .child("빠른 실행 바")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::quick_bar::toggle(cx)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_full()
                                                    .border_1()
                                                    .border_color(border)
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .hover(|d| d.bg(theme.secondary_hover))
                                                    .child("데이터소스")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::sources_view::open(None, cx)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_full()
                                                    .border_1()
                                                    .border_color(border)
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .hover(|d| d.bg(theme.secondary_hover))
                                                    .child("설정")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::settings_view::open(cx)),
                                                    ),
                                            ),
                                    ),
                            ),
                    )
                    .child(chrome::main_buttons(window, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap_1()
                    .px_5()
                    .bg(chrome_bg)
                    .border_b_1()
                    .border_color(border)
                    .text_sm()
                    .child(div().flex().items_end().gap_1().children(board_tabs))
                    .child(div().flex().items_center().gap_0p5().pb_1().children(tools)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .child(
                        div()
                            .id("board-scroll")
                            .flex_1()
                            .overflow_scroll()
                            .p_6()
                            .child(
                                div()
                                    .relative()
                                    .w(canvas_w)
                                    .h(canvas_h)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &MouseDownEvent, w, cx| this.press_canvas(e, w, cx)),
                                    )
                                    .child(bounds_probe)
                                    .children(cards)
                                    .children(previews),
                            ),
                    )
                    .children(layer_panel)
                    .children(options_panel),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_5()
                    .py_2()
                    .bg(chrome_bg)
                    .border_t_1()
                    .border_color(border)
                    .text_xs()
                    .text_color(muted)
                    .children(self.notice.clone().map(|n| div().text_color(accent).child(n)))
                    .children(self.plugin_lines.iter().cloned()),
            )
    }
}
