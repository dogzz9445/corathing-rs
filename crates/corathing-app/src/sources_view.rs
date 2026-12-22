//! 데이터소스 창: 데이터소스를 더하고, 이름·설정·항목(변수, 할 일, 앱 …)을 고친다.
//! 바꾸면 바로 데이터소스에 들어가고, 본 창이 2초마다 workspace.json 에 저장한다.

use corathing_sdk::live::{self, Args, Hub, ValueKind, actions};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, Global, Hsla, MouseButton, MouseDownEvent, SharedString,
    Subscription, Window, div, px, size,
};
use serde_json::Value as Json;

use crate::data_sources;

#[derive(Default)]
struct OpenSources(Option<AnyWindowHandle>);
impl Global for OpenSources {}

/// 데이터소스 창을 연다. `select` 를 주면 그 데이터소스를 고른 채로 연다.
pub fn open(select: Option<String>, cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenSources>().and_then(|s| s.0) {
        let ok = handle
            .update(cx, |view, window, cx| {
                window.activate_window();
                if let (Some(id), Ok(view)) = (select.clone(), view.downcast::<SourcesView>()) {
                    view.update(cx, |v, cx| v.select(id, window, cx));
                }
            })
            .is_ok();
        if ok {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(900.0), px(720.0)), cx);
    let options = crate::chrome::window_options(bounds, "Corathing 데이터소스");
    let task = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| SourcesView::new(select, window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| cx.set_global(OpenSources(Some(handle))));
        }
    })
    .detach();
}

struct ItemRow {
    collection: String,
    item: String,
    inputs: Vec<(String, Entity<InputState>)>,
}

pub struct SourcesView {
    selected: Option<String>,
    name: Option<Entity<InputState>>,
    config: Vec<(&'static str, Entity<InputState>)>,
    /// 값 하나를 받는 액션(보내기 등)의 입력칸.
    action_inputs: Vec<(String, Entity<InputState>)>,
    /// 설정 글자를 고치면 잠깐 기다렸다가 넣는다 (치는 동안 다시 연결하지 않게).
    pending: Option<gpui_kit::Task<()>>,
    scroll: gpui_kit::ScrollHandle,
    rows: Vec<ItemRow>,
    add_open: bool,
    message: Option<SharedString>,
    watch: Option<Subscription>,
}

fn row_ids(hub: &Hub) -> Vec<(String, String)> {
    hub.state
        .collections()
        .iter()
        .filter(|c| c.editable)
        .flat_map(|c| hub.state.items(&c.id).iter().map(|i| (c.id.clone(), i.id.clone())))
        .collect()
}

impl SourcesView {
    fn new(select: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::chrome::soften_border(window, cx);
        let mut this =
            Self {
            selected: None,
            name: None,
            config: Vec::new(),
            action_inputs: Vec::new(),
            pending: None,
            scroll: gpui_kit::ScrollHandle::new(),
            rows: Vec::new(),
            add_open: false,
            message: None,
            watch: None,
        };
        let first = select.or_else(|| live::list(cx).first().map(|(id, _, _)| id.clone()));
        if let Some(id) = first {
            this.select(id, window, cx);
        }
        this
    }

    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(id.as_str()) {
            self.scroll.set_offset(gpui_kit::point(px(0.0), px(0.0)));
        }
        self.selected = Some(id.clone());
        self.message = None;
        let name = live::name(cx, &id).unwrap_or_default();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("이름").default_value(name));
        let watched = id.clone();
        cx.subscribe_in(&name_input, window, move |_, input, event: &InputEvent, _w, cx| {
            if let InputEvent::Change = event {
                let text = input.read(cx).value().to_string();
                data_sources::rename(&watched, text.trim(), cx);
            }
        })
        .detach();
        self.name = Some(name_input);

        // 설정 입력칸
        self.config.clear();
        let kind = live::list(cx).into_iter().find(|(i, _, _)| *i == id).map(|(_, _, k)| k).unwrap_or_default();
        let fields = data_sources::registry(cx).and_then(|r| r.find_source(&kind).map(|f| f.config_fields())).unwrap_or_default();
        let config = data_sources::config(&id, cx);
        for field in fields {
            // 고르는 칸과 참거짓은 칩으로 그린다.
            if !field.choices.is_empty() || field.kind == ValueKind::Boolean {
                continue;
            }
            let value = match config.get(field.key) {
                Some(Json::String(s)) => s.clone(),
                Some(Json::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.hint.unwrap_or("")).default_value(value));
            let (sid, key, kind) = (id.clone(), field.key, field.kind);
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().trim().to_string();
                    let value = match kind {
                        ValueKind::Number if text.is_empty() => Json::Null,
                        ValueKind::Number => match text.parse::<f64>() {
                            Ok(n) if n.fract() == 0.0 => Json::from(n as i64),
                            Ok(n) => Json::from(n),
                            Err(_) => return,
                        },
                        ValueKind::Boolean => Json::Bool(matches!(text.as_str(), "true" | "1" | "on")),
                        ValueKind::Text => Json::String(text),
                    };
                    let sid = sid.clone();
                    this.pending = Some(cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(700)).await;
                        cx.update(|cx| data_sources::set_config_value(&sid, key, value, cx));
                    }));
                }
            })
            .detach();
            self.config.push((field.key, input));
        }

        // 값 하나를 받는 액션 (보내기 같은 것)
        self.action_inputs.clear();
        for action in live::actions_of(cx, &id) {
            if action.params != [actions::VALUE] {
                continue;
            }
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(format!("{} — 적고 Enter", action.name)));
            let (sid, aid) = (id.clone(), action.id.clone());
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let value = input.read(cx).value().to_string();
                    this.run(&sid, &aid, live::args(&[(actions::VALUE, &value)]), cx);
                }
            })
            .detach();
            self.action_inputs.push((action.id, input));
        }

        self.watch = live::hub(cx, &id).map(|hub| {
            cx.observe_in(&hub, window, |this, hub, window, cx| {
                let now = row_ids(hub.read(cx));
                let have: Vec<(String, String)> = this.rows.iter().map(|r| (r.collection.clone(), r.item.clone())).collect();
                if now != have {
                    this.build_rows(window, cx);
                }
                cx.notify();
            })
        });
        self.build_rows(window, cx);
        cx.notify();
    }

    fn build_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rows.clear();
        let Some(id) = self.selected.clone() else { return };
        let Some(hub) = live::hub(cx, &id) else { return };
        let collections: Vec<_> = hub.read(cx).state.collections().iter().filter(|c| c.editable).cloned().collect();
        for collection in collections {
            let items = hub.read(cx).state.items(&collection.id).to_vec();
            for item in items {
                let mut inputs = Vec::new();
                for field in collection.fields.iter().filter(|f| f.kind != ValueKind::Boolean) {
                    let value = item.fields.get(&field.id).cloned().unwrap_or_default();
                    let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.name.clone()).default_value(value));
                    let (sid, field_id) = (id.clone(), field.id.clone());
                    let row_index = self.rows.len();
                    cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                        if let InputEvent::Change = event {
                            let text = input.read(cx).value().to_string();
                            this.update_field(row_index, &sid, &field_id, text, cx);
                        }
                    })
                    .detach();
                    inputs.push((field.id.clone(), input));
                }
                self.rows.push(ItemRow { collection: collection.id.clone(), item: item.id.clone(), inputs });
            }
        }
    }

    fn update_field(&mut self, row: usize, source: &str, field: &str, value: String, cx: &mut Context<Self>) {
        let Some(item) = self.rows.get(row).map(|r| r.item.clone()) else { return };
        let mut args = Args::new();
        args.insert(actions::ITEM.into(), item);
        args.insert(field.into(), value.clone());
        let result = live::invoke(cx, source, actions::UPDATE, &args);
        if result.ok {
            // id 를 바꿨으면 이 줄이 가리키는 항목도 바꾼다.
            if field == "id"
                && let Some(r) = self.rows.get_mut(row)
            {
                r.item = value.trim().to_string();
            }
            self.message = None;
        } else {
            self.message = result.message.map(Into::into);
        }
        cx.notify();
    }

    fn run(&mut self, source: &str, action: &str, args: Args, cx: &mut Context<Self>) {
        let result = live::invoke(cx, source, action, &args);
        self.message = result.message.map(Into::into);
        cx.notify();
    }

    fn add_source(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.add_open = false;
        if let Some(id) = data_sources::add(kind, cx) {
            self.select(id, window, cx);
        }
    }

    fn remove_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.take() else { return };
        data_sources::remove(&id, cx);
        self.name = None;
        self.pending = None;
        self.action_inputs.clear();
        self.config.clear();
        self.rows.clear();
        self.watch = None;
        if let Some((next, _, _)) = live::list(cx).first().cloned() {
            self.select(next, window, cx);
        }
        self.message = Some("지웠어요. 이 데이터소스를 쓰던 카드는 다시 골라 주세요.".into());
        cx.notify();
    }
}

fn pill(label: impl Into<SharedString>, on: bool, accent: Hsla, fg_on: Hsla, border: Hsla) -> gpui_kit::Div {
    let d = div().px_3().py_1().rounded_full().text_xs().cursor_pointer().child(label.into());
    if on { d.bg(accent).text_color(fg_on) } else { d.border_1().border_color(border) }
}

impl Render for SourcesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let accent = theme.primary;
        let on_accent = theme.primary_foreground;
        let muted = theme.muted_foreground;
        let border = theme.border;
        let card = theme.popover;
        let background = theme.background;
        let foreground = theme.foreground;
        let danger = theme.danger;
        let hover = theme.secondary_hover;

        // 왼쪽: 목록과 추가
        let described = data_sources::described(cx);
        let list: Vec<AnyElement> = described
            .iter()
            .map(|(id, name, kind)| {
                let on = self.selected.as_deref() == Some(id.as_str());
                let id = id.clone();
                div()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(hover))
                    .hover(|d| d.bg(hover))
                    .child(div().text_sm().when(on, |d| d.text_color(accent)).child(name.clone()))
                    .child(div().text_xs().text_color(muted).child(kind.clone()))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.select(id.clone(), w, cx)))
                    .into_any_element()
            })
            .collect();
        let kinds: Vec<(&'static str, &'static str, &'static str)> = data_sources::registry(cx)
            .map(|r| r.data_sources().iter().map(|f| (f.key(), f.display_name(), f.description())).collect())
            .unwrap_or_default();
        let add_menu: Vec<AnyElement> = if self.add_open {
            kinds
                .iter()
                .map(|&(key, name, description)| {
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|d| d.bg(hover))
                        .child(div().text_sm().child(name))
                        .child(div().text_xs().text_color(muted).child(description))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| this.add_source(key, w, cx)))
                        .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };
        let left = div()
            .w(px(250.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(border)
            .children(list)
            .child(
                div()
                    .mt_2()
                    .child(pill(if self.add_open { "닫기" } else { "＋ 데이터소스 추가" }, false, accent, on_accent, accent).text_color(accent))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| {
                        this.add_open = !this.add_open;
                        cx.notify();
                    })),
            )
            .children(add_menu);

        // 오른쪽: 고른 데이터소스
        let section = |title: SharedString| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded(px(14.0))
                .bg(card)
                .border_1()
                .border_color(border)
                .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
        };
        let mut right: Vec<AnyElement> = Vec::new();
        if let Some(id) = self.selected.clone()
            && let Some(hub) = live::hub(cx, &id)
        {
            let state = hub.read(cx).state.clone();
            let kind_name = described.iter().find(|(i, _, _)| *i == id).map(|(_, _, k)| k.clone()).unwrap_or_default();
            let mut head = section(format!("{kind_name} · {id}").into());
            if let Some(name) = &self.name {
                head = head.child(div().flex().items_center().gap_2().child(div().w(px(60.0)).text_xs().text_color(muted).child("이름")).child(div().flex_1().child(Input::new(name).small())));
            }
            for (key, input) in &self.config {
                let label = data_sources::registry(cx)
                    .and_then(|r| {
                        let kind = live::list(cx).into_iter().find(|(i, _, _)| *i == id).map(|(_, _, k)| k)?;
                        r.find_source(&kind)?.config_fields().into_iter().find(|f| f.key == *key).map(|f| f.label)
                    })
                    .unwrap_or(key);
                head = head.child(div().flex().items_center().gap_2().child(div().w(px(140.0)).text_xs().text_color(muted).child(label)).child(div().flex_1().child(Input::new(input).small())));
            }
            let fields = live::list(cx)
                .into_iter()
                .find(|(i, _, _)| *i == id)
                .and_then(|(_, _, kind)| data_sources::registry(cx)?.find_source(&kind).map(|f| f.config_fields()))
                .unwrap_or_default();
            let config = data_sources::config(&id, cx);
            for field in fields.into_iter().filter(|f| !f.choices.is_empty() || f.kind == ValueKind::Boolean) {
                let current = config.get(field.key).cloned().unwrap_or(Json::Null);
                let mut chips = div().flex().flex_wrap().gap_1();
                let options: Vec<(String, Json)> = if field.choices.is_empty() {
                    vec![("예".into(), Json::Bool(true)), ("아니요".into(), Json::Bool(false))]
                } else {
                    field.choices.iter().map(|c| (c.to_string(), Json::String(c.to_string()))).collect()
                };
                for (label, value) in options {
                    let on = current == value || (value == Json::Bool(false) && current.is_null());
                    let (sid, key) = (id.clone(), field.key);
                    chips = chips.child(pill(label, on, accent, on_accent, border).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                            data_sources::set_config_value(&sid, key, value.clone(), cx);
                            cx.notify();
                        }),
                    ));
                }
                head = head.child(
                    div().flex().items_center().gap_2().child(div().w(px(140.0)).text_xs().text_color(muted).child(field.label)).child(div().flex_1().child(chips)),
                );
            }
            if let Some(status) = state.status.clone() {
                head = head.child(div().text_xs().text_color(theme.warning).child(status));
            }
            head = head.child(
                div()
                    .flex()
                    .justify_end()
                    .child(pill("이 데이터소스 지우기", false, accent, on_accent, danger).text_color(danger).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, w, cx| this.remove_source(w, cx)),
                    )),
            );
            right.push(head.into_any_element());

            // 할 수 있는 일: 인자가 없는 것은 버튼, 값 하나를 받는 것은 입력칸
            let source_actions = live::actions_of(cx, &id);
            let buttons: Vec<AnyElement> = source_actions
                .iter()
                .filter(|a| a.params.is_empty())
                .map(|a| {
                    let (sid, aid) = (id.clone(), a.id.clone());
                    pill(a.name.clone(), false, accent, on_accent, accent)
                        .text_color(accent)
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.run(&sid, &aid, Args::new(), cx)))
                        .into_any_element()
                })
                .collect();
            if !buttons.is_empty() || !self.action_inputs.is_empty() {
                let mut block = section("할 수 있는 일".into()).child(div().flex().flex_wrap().gap_2().children(buttons));
                for (aid, input) in &self.action_inputs {
                    let name = source_actions.iter().find(|a| &a.id == aid).map(|a| a.name.clone()).unwrap_or_else(|| aid.clone());
                    block = block.child(div().flex().items_center().gap_2().child(div().w(px(140.0)).text_xs().text_color(muted).child(name)).child(div().flex_1().child(Input::new(input).small())));
                }
                right.push(block.into_any_element());
            }

            // 항목 목록
            for collection in state.collections().iter().filter(|c| c.editable) {
                let mut block = section(format!("{} ({}개)", collection.name, state.items(&collection.id).len()).into());
                // 필드가 많으면 한 줄에 다 넣지 않고 칸마다 이름을 붙여 줄바꿈한다.
                let wide = collection.fields.len() > 5;
                let header: Vec<AnyElement> = collection
                    .fields
                    .iter()
                    .map(|f| div().flex_1().text_xs().text_color(muted).child(f.name.clone()).into_any_element())
                    .collect();
                if !wide {
                    block = block.child(div().flex().gap_2().children(header).child(div().w(px(60.0))));
                }
                for (row_index, row) in self.rows.iter().enumerate().filter(|(_, r)| r.collection == collection.id) {
                    let item = state.items(&collection.id).iter().find(|i| i.id == row.item).cloned();
                    let mut line = div().flex().items_center().gap_2().when(wide, |d| d.flex_wrap().pb_2().border_b_1().border_color(border));
                    let cell = |inner: AnyElement, name: &str| {
                        if wide {
                            div().w(px(150.0)).flex().flex_col().gap_0p5().child(div().text_xs().text_color(muted).child(name.to_string())).child(inner).into_any_element()
                        } else {
                            div().flex_1().child(inner).into_any_element()
                        }
                    };
                    if let Some(item) = &item
                        && item.active
                    {
                        line = line.child(div().text_xs().text_color(accent).child("●"));
                    }
                    for field in &collection.fields {
                        if field.kind == ValueKind::Boolean {
                            let on = item.as_ref().and_then(|i| i.fields.get(&field.id)).is_some_and(|v| v == "true");
                            let (sid, item_id, fid) = (id.clone(), row.item.clone(), field.id.clone());
                            let chip = pill(if on { "예" } else { "아니요" }, on, accent, on_accent, border).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                    let mut a = Args::new();
                                    a.insert(actions::ITEM.into(), item_id.clone());
                                    a.insert(fid.clone(), (!on).to_string());
                                    this.run(&sid, actions::UPDATE, a, cx);
                                }),
                            );
                            line = line.child(cell(div().flex().child(chip).into_any_element(), &field.name));
                        } else if let Some((_, input)) = row.inputs.iter().find(|(f, _)| *f == field.id) {
                            line = line.child(cell(Input::new(input).small().into_any_element(), &field.name));
                        }
                    }
                    for action in &collection.item_actions {
                        let (sid, item_id, aid) = (id.clone(), row.item.clone(), action.clone());
                        let label = source_actions.iter().find(|a| &a.id == action).map(|a| a.name.clone()).unwrap_or_else(|| action.clone());
                        line = line.child(pill(label, false, accent, on_accent, accent).text_color(accent).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                this.run(&sid, &aid, live::args(&[(actions::ITEM, &item_id)]), cx);
                            }),
                        ));
                    }
                    let (sid, item_id) = (id.clone(), row.item.clone());
                    line = line.child(
                        div()
                            .w(px(60.0))
                            .flex()
                            .justify_end()
                            .child(pill("지우기", false, accent, on_accent, border).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                                    let mut a = Args::new();
                                    a.insert(actions::ITEM.into(), item_id.clone());
                                    this.run(&sid, actions::REMOVE, a, cx);
                                }),
                            )),
                    );
                    let _ = row_index;
                    block = block.child(line);
                }
                let (sid, cid) = (id.clone(), collection.id.clone());
                block = block.child(
                    div().child(pill(format!("＋ {} 추가", collection.name), false, accent, on_accent, accent).text_color(accent).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| {
                            let mut a = Args::new();
                            a.insert(actions::COLLECTION.into(), cid.clone());
                            a.insert("text".into(), "새 할 일".into());
                            a.insert("name".into(), "새 항목".into());
                            this.run(&sid, actions::ADD, a, cx);
                        }),
                    )),
                );
                right.push(block.into_any_element());
            }

            // 포인트 (지금 값)
            if !state.points().is_empty() {
                let mut block = section("값 (위젯이 읽는 포인트)".into());
                for point in state.points() {
                    let value = live::format(state.latest(&point.id), point.unit.as_deref(), None);
                    block = block.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_xs()
                            .child(div().w(px(150.0)).text_color(muted).child(point.id.clone()))
                            .child(div().flex_1().child(point.name.clone()))
                            .child(div().w(px(120.0)).text_color(accent).child(value))
                            .child(if point.writable && point.kind == ValueKind::Boolean {
                                let (sid, pid) = (id.clone(), point.id.clone());
                                div()
                                    .w(px(80.0))
                                    .child(pill("뒤집기", false, accent, on_accent, accent).text_color(accent).on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.run(&sid, actions::TOGGLE, live::args(&[(actions::POINT, &pid)]), cx)),
                                    ))
                                    .into_any_element()
                            } else {
                                div().w(px(80.0)).text_color(muted).child(if point.writable { "바꿀 수 있음" } else { "" }).into_any_element()
                            }),
                    );
                }
                right.push(block.into_any_element());
            }
        } else {
            right.push(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("왼쪽 아래 ＋ 로 데이터소스를 더하세요. 변수, 할 일, 시스템 지표, 실행 앱, 소켓, 시리얼, HTTP 장치, 지표, OBS, 네트워크 프로필이 있어요.")
                    .into_any_element(),
            );
        }

        let content = div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(left)
            .child(
                div()
                    .id("source-detail")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(self.message.clone().map(|m| div().text_xs().text_color(accent).child(m)))
                    .children(right),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .child(crate::chrome::sub_window_bar("데이터소스", None, cx))
            .child(content)
    }
}
