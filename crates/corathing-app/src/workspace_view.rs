//! 작업 공간 화면: 프로젝트 탭 → 보드 탭 → 캔버스 위 위젯.
//!
//! - 위젯은 1픽셀 단위로 놓인다. 카드 머리를 끌면 옮기고, 오른쪽 아래 모서리를 끌면 크기가 바뀐다.
//! - 보드의 `snap` 이 1보다 크면 놓을 때 그 간격에 맞춘다. 위젯끼리 겹쳐도 된다 (레이어는 나중에).
//! - 2초마다 바뀐 게 있으면 workspace.json 에 저장한다.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::board::Rect;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::{Registry, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString,
    Window, div, px,
};

/// 새 위젯을 둘 때 다른 위젯과 띄울 간격 (px).
const GAP: u32 = 16;

enum Card {
    Widget { title: SharedString, instance: WidgetInstance },
    /// 등록되지 않은 위젯. 상태는 파일에 그대로 둔다.
    Missing { key: SharedString },
    Failed { key: SharedString },
}

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Move,
    Resize,
}

struct Drag {
    index: usize,
    kind: DragKind,
    start: Point<Pixels>,
    origin: Rect,
    delta: Point<Pixels>,
}

impl Drag {
    /// 끌고 있는 만큼 바뀐 사각형 (아직 snap 전).
    fn raw(&self) -> Rect {
        let dx = f32::from(self.delta.x).round() as i32;
        let dy = f32::from(self.delta.y).round() as i32;
        let o = self.origin;
        match self.kind {
            DragKind::Move => Rect { x: o.x + dx, y: o.y + dy, ..o },
            DragKind::Resize => Rect {
                width: (o.width as i32 + dx).max(1) as u32,
                height: (o.height as i32 + dy).max(1) as u32,
                ..o
            },
        }
    }
}

pub struct WorkspaceView {
    ws: Workspace,
    registry: Rc<Registry>,
    cards: Vec<Card>,
    drag: Option<Drag>,
    store: Option<PathBuf>,
    last_saved: String,
    notice: Option<SharedString>,
    add_menu_open: bool,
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
            store,
            last_saved,
            notice: notice.map(Into::into),
            add_menu_open: false,
            plugin_lines: plugin_lines.into_iter().map(Into::into).collect(),
        };
        this.rebuild_cards(window, cx);
        // 창을 옮기거나 크기를 바꾸면 "지난 자리" 로 기억한다.
        cx.observe_window_bounds(window, |_, window, cx| {
            if !window.is_maximized() && !window.is_fullscreen() {
                let area = crate::app_settings::from_bounds(window.bounds());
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

    fn rebuild_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let registry = self.registry.clone();
        let placements = self.ws.current_board().widgets.clone();
        self.cards = placements
            .iter()
            .map(|placement| match registry.find(&placement.widget) {
                Some(factory) => {
                    let made = catch_unwind(AssertUnwindSafe(|| factory.create(&placement.state, window, cx)));
                    match made {
                        Ok(instance) => Card::Widget { title: factory.display_name().into(), instance },
                        Err(_) => Card::Failed { key: placement.widget.clone().into() },
                    }
                }
                None => Card::Missing { key: placement.widget.clone().into() },
            })
            .collect();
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
        self.ws.fix_selection();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        self.ws.add_project();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn add_workflow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_states(cx);
        self.ws.add_workflow();
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn add_widget(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(factory) = self.registry.find(key) else { return };
        let (w, h) = factory.default_size();
        let state = factory.default_state();
        self.sync_states(cx);
        let area = (f32::from(window.viewport_size().width) as u32).saturating_sub(48).max(w);
        let board = self.ws.current_board_mut();
        let rect = board.free_rect(w, h, area, GAP);
        board.add_widget(key, rect, state);
        self.rebuild_cards(window, cx);
        cx.notify();
    }

    fn remove_widget(&mut self, index: usize, cx: &mut Context<Self>) {
        self.sync_states(cx);
        let board = self.ws.current_board_mut();
        if index < board.widgets.len() {
            board.widgets.remove(index);
            self.cards.remove(index);
        }
        cx.notify();
    }

    /// C# 판 상태 파일을 가져와 프로젝트로 붙인다.
    pub fn import_csharp(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let result = std::fs::read_to_string(path)
            .map_err(|e| format!("{} 를 읽을 수 없음: {e}", path.display()))
            .and_then(|text| corathing_sdk::corathing_core::csharp_import::import(&text));
        match result {
            Ok((projects, report)) => {
                self.sync_states(cx);
                let (added, skipped) = self.ws.merge_imported(projects);
                let mut line = report.summary();
                if added == 0 && !skipped.is_empty() {
                    line = format!("이미 가져온 보드라 건너뛰었어요: {}", skipped.join(", "));
                } else if !skipped.is_empty() {
                    line = format!("{line} / 이미 가져온 프로젝트라 건너뜀: {}", skipped.join(", "));
                } else if added == 0 {
                    line = "가져올 프로젝트가 없었어요".into();
                }
                self.notice = Some(line.into());
                self.rebuild_cards(window, cx);
            }
            Err(err) => self.notice = Some(format!("C# 보드를 가져오지 못했어요: {err}").into()),
        }
        cx.notify();
    }

    fn pick_csharp_file(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("C# 판 cora-organizer-settings.json 고르기".into()),
        });
        cx.spawn_in(_window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.import_csharp(&path, window, cx));
        })
        .detach();
    }

    fn start_drag(&mut self, index: usize, kind: DragKind, position: Point<Pixels>, cx: &mut Context<Self>) {
        let origin = self.ws.current_board().widgets[index].rect;
        self.drag = Some(Drag { index, kind, start: position, origin, delta: Point::default() });
        cx.stop_propagation();
        cx.notify();
    }

    fn on_drag_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.drag {
            drag.delta = event.position - drag.start;
            cx.notify();
        }
    }

    fn on_drag_end(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            let board = self.ws.current_board_mut();
            board.place(drag.index, drag.raw());
            // 마지막으로 만진 위젯을 맨 위로 (목록 뒤가 위).
            if drag.index + 1 < board.widgets.len() {
                let placement = board.widgets.remove(drag.index);
                board.widgets.push(placement);
                let card = self.cards.remove(drag.index);
                self.cards.push(card);
            }
            cx.notify();
        }
    }

}

fn rect_px(rect: Rect) -> (Pixels, Pixels, Pixels, Pixels) {
    (px(rect.x as f32), px(rect.y as f32), px(rect.width as f32), px(rect.height as f32))
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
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
        let drag_index = self.drag.as_ref().map(|d| d.index);
        let (mut extent_w, mut extent_h) = board.extent();
        let mut cards: Vec<AnyElement> = Vec::new();
        let mut dragged_card: Option<AnyElement> = None;
        for (index, (placement, card)) in board.widgets.iter().zip(&self.cards).enumerate() {
            let dragging = drag_index == Some(index);
            let shown = match (&self.drag, dragging) {
                (Some(drag), true) => drag.raw(),
                _ => placement.rect,
            };
            let (left, top, width, height) = rect_px(shown);
            let (kind_title, body): (SharedString, AnyElement) = match card {
                Card::Widget { title, instance } => (title.clone(), instance.view.clone().into_any_element()),
                Card::Missing { key } => match key.strip_prefix("csharp.") {
                    Some(class) => (
                        "C# 위젯".into(),
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_sm()
                            .text_color(muted)
                            .child("아직 옮기지 않은 위젯이에요. 설정은 그대로 보관돼요.")
                            .child(div().text_xs().truncate().child(class.to_string()))
                            .into_any_element(),
                    ),
                    None => (
                        "없는 위젯".into(),
                        div().text_sm().text_color(muted).child(format!("{key} — 상태는 보존됨")).into_any_element(),
                    ),
                },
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
                .cursor_move()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _w, cx| this.start_drag(index, DragKind::Move, e.position, cx)),
                )
                .child(div().flex().items_center().gap_2().child(div().size(px(6.0)).rounded_full().bg(accent)).child(title))
                .child(
                    div()
                        .invisible()
                        .group_hover(group.clone(), |d| d.visible())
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
                );
            let grip = div()
                .absolute()
                .right(px(4.0))
                .bottom(px(4.0))
                .size(px(12.0))
                .cursor_nwse_resize()
                .invisible()
                .group_hover(group.clone(), |d| d.visible())
                .border_r_2()
                .border_b_2()
                .rounded_br(px(6.0))
                .border_color(muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _w, cx| this.start_drag(index, DragKind::Resize, e.position, cx)),
                );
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
                    .border_1()
                    .border_color(if dragging { accent } else { border })
                    .rounded(radius)
                    .shadow_md()
                    .when(dragging, |d| d.opacity(0.9).shadow_lg())
                    .overflow_hidden()
                    .child(header)
                    .child(div().flex_1().px_3().pb_3().child(body))
                    .child(grip)
                    .into_any_element();
            // 끄는 카드는 다른 카드 위에 그린다.
            if dragging {
                dragged_card = Some(element);
            } else {
                cards.push(element);
            }
        }
        cards.extend(dragged_card);

        // 끄는 중이면 놓일 자리와 좌표를 보여 준다.
        let preview = self.drag.as_ref().map(|drag| {
            let target = drag.raw().normalized(snap);
            extent_w = extent_w.max(target.right());
            extent_h = extent_h.max(target.bottom());
            let (left, top, width, height) = rect_px(target);
            let label = match drag.kind {
                DragKind::Move => format!("x {}  y {}", target.x, target.y),
                DragKind::Resize => format!("{} × {}", target.width, target.height),
            };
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
                .child(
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
                        .child(label),
                )
        });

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
            .on_mouse_move(cx.listener(Self::on_drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_drag_end))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_5()
                    .pt_4()
                    .pb_2()
                    .bg(chrome_bg)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(div().text_lg().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(accent).child("Corathing"))
                            .child(div().flex().items_center().gap_1().p_1().rounded_full().bg(pill_bg).children(project_tabs)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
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
                                    .child("설정")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::settings_view::open(cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(accent)
                                    .text_color(accent)
                                    .cursor_pointer()
                                    .text_xs()
                                    .hover(|d| d.bg(theme.secondary_hover))
                                    .child("C# 보드 가져오기")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, w, cx| this.pick_csharp_file(w, cx)),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_1()
                    .px_5()
                    .bg(chrome_bg)
                    .border_b_1()
                    .border_color(border)
                    .text_sm()
                    .children(board_tabs),
            )
            .child(
                div()
                    .id("board-scroll")
                    .flex_1()
                    .overflow_scroll()
                    .p_6()
                    .child(div().relative().w(canvas_w).h(canvas_h).children(cards).children(preview)),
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
