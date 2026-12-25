//! 데이터소스 창: 데이터소스를 더하고, 이름·설정·항목(변수, 할 일, 앱 …)을 고친다.
//! 바꾸면 바로 데이터소스에 들어가고, 본 창이 2초마다 workspace.json 에 저장한다.

mod render;
mod rows;

use corathing_sdk::{Choice, Field, FieldKind, SecretShape};
use corathing_sdk::live::{self, ActionInfo, Args, CollectionInfo, Hub, Outcome, actions, host};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, App, Bounds, Context, Entity, Global, SharedString, Subscription, Window, px, size};
use serde_json::Value as Json;

use crate::data_sources;
use crate::field_form::{Changed, FieldForm};
use crate::picks;

#[derive(Default)]
struct OpenSources(Option<AnyWindowHandle>);
impl Global for OpenSources {}

/// 데이터소스 창을 연다. `select` 를 주면 그 데이터소스를 고른 채로 연다.
pub fn open(select: Option<String>, cx: &mut App) {
    // 본체 자리는 이 창에 없다.
    let select = select.filter(|id| id != host::ID);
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
    inputs: Vec<RowInput>,
    /// 고른 일의 인자를 적는 칸들.
    args: Option<ArgsForm>,
}

/// 항목의 칸 하나.
struct RowInput {
    field: String,
    input: Entity<InputState>,
    /// 데이터소스가 마지막으로 알린 값.
    known: String,
}

struct ArgsForm {
    /// 어느 데이터소스의 어느 일인지. 바뀌면 칸을 다시 만든다.
    of: (String, String),
    form: Entity<FieldForm>,
}

pub struct SourcesView {
    selected: Option<String>,
    name: Option<Entity<InputState>>,
    config: Vec<(String, Entity<InputState>)>,
    /// 입력칸 아래에 함께 보일 고를 것. 데이터소스를 고를 때와 "다시 찾기" 를 누를 때 찾는다.
    suggested: Vec<(Field, Vec<Choice>)>,
    /// 비밀 값 칸과 새 값을 적는 입력칸. 저장된 값은 입력칸에 넣지 않는다.
    secrets: Vec<(Field, Entity<InputState>)>,
    /// "바꾸기" 를 눌러 입력칸을 연 비밀 값 칸.
    replacing: Option<String>,
    /// 값 하나를 받는 액션(보내기 등)의 입력칸.
    action_inputs: Vec<(String, Entity<InputState>)>,
    /// 설정 글자를 고치면 잠깐 기다렸다가 넣는다 (치는 동안 다시 연결하지 않게). 고친 칸은 `data_sources` 가 들고 있다.
    pending: Option<gpui_kit::Task<()>>,
    scroll: gpui_kit::ScrollHandle,
    rows: Vec<ItemRow>,
    /// 고를 것을 펼친 항목의 칸: (목록, 항목, 칸).
    picking: Option<(String, String, String)>,
    add_open: bool,
    message: Option<SharedString>,
    /// 마지막으로 시킨 일의 결과.
    outcome: Option<Outcome>,
    /// 인자를 적으려고 펼친 일.
    action_form: Option<(String, Entity<FieldForm>)>,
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
        crate::confirm::watch(cx);
        cx.on_release(|_, cx| {
            data_sources::apply_waiting(cx);
        })
        .detach();
        let mut this = Self {
            selected: None,
            name: None,
            config: Vec::new(),
            suggested: Vec::new(),
            secrets: Vec::new(),
            replacing: None,
            action_inputs: Vec::new(),
            pending: None,
            scroll: gpui_kit::ScrollHandle::new(),
            rows: Vec::new(),
            picking: None,
            add_open: false,
            message: None,
            outcome: None,
            action_form: None,
            watch: None,
        };
        let first = select.or_else(|| data_sources::described(cx).first().map(|(id, _, _)| id.clone()));
        if let Some(id) = first {
            this.select(id, window, cx);
        }
        this
    }

    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        let problem = data_sources::apply_waiting(cx);
        if self.selected.as_deref() != Some(id.as_str()) {
            self.scroll.set_offset(gpui_kit::point(px(0.0), px(0.0)));
        }
        self.selected = Some(id.clone());
        self.message = problem.map(Into::into);
        self.outcome = None;
        self.action_form = None;
        self.picking = None;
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
        self.suggested.clear();
        self.secrets.clear();
        self.replacing = None;
        let fields = data_sources::config_fields(&id, cx);
        let config = data_sources::config(&id, cx);
        for field in fields {
            if let FieldKind::Secret { shape } = field.kind {
                let input = self.secret_input(&id, &field, shape, window, cx);
                self.secrets.push((field, input));
                continue;
            }
            if !field.is_typed() {
                continue;
            }
            if let Some(found) = data_sources::suggestions(&id, &field, cx) {
                self.suggested.push((field.clone(), found));
            }
            let text = field.to_text(config.get(&field.id));
            let hint = field.hint.clone().unwrap_or_default();
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text));
            let (sid, key) = (id.clone(), field.id.clone());
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                if let InputEvent::Change = event {
                    let Some(value) = field.parse(&input.read(cx).value()) else { return };
                    data_sources::put_off(&sid, &field, value, cx);
                    this.pending = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(700)).await;
                        let _ = this.update(cx, |this, cx| {
                            this.message = data_sources::apply_waiting(cx).map(Into::into);
                            cx.notify();
                        });
                    }));
                }
            })
            .detach();
            self.config.push((key, input));
        }

        // 값 하나를 받는 액션 (보내기 같은 것)
        self.action_inputs.clear();
        for action in live::actions_of(cx, &id) {
            if !action.takes_one_value() {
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
                } else {
                    this.follow_items(window, cx);
                }
                this.build_args(window, cx);
                cx.notify();
            })
        });
        self.build_rows(window, cx);
        cx.notify();
    }

    /// 고를 것을 다시 찾는다.
    fn find_again(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        if let Some((field, found)) = self.suggested.iter_mut().find(|(f, _)| f.id == key) {
            *found = data_sources::suggestions(&id, field, cx).unwrap_or_default();
        }
        cx.notify();
    }

    /// 고른 것을 입력칸에 적고 바로 넣는다.
    fn pick_suggested(&mut self, field: &Field, choice: &Choice, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(value)) = (self.selected.clone(), field.parse(&choice.value)) else { return };
        if let Some((_, input)) = self.config.iter().find(|(key, _)| *key == field.id) {
            input.update(cx, |input, cx| input.set_value(choice.value.clone(), window, cx));
        }
        data_sources::put_off(&id, field, value, cx);
        self.pending = None;
        self.message = data_sources::apply_waiting(cx).map(Into::into);
        cx.notify();
    }

    /// 새 비밀 값을 적는 칸. Enter 를 누르거나 칸을 떠나면 넣고 비운다.
    fn secret_input(&self, id: &str, field: &Field, shape: SecretShape, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let hint = field.hint.as_ref().map_or("적고 Enter".to_string(), |hint| format!("{hint} — 적고 Enter"));
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).masked(shape == SecretShape::Password));
        let (id, field) = (id.to_string(), field.clone());
        cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
            if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let text = input.read(cx).value().trim().trim_matches('"').to_string();
            if text.is_empty() {
                return;
            }
            let value = match shape {
                SecretShape::Addresses => {
                    let mut all = data_sources::config(&id, cx)[&field.id].as_array().cloned().unwrap_or_default();
                    all.push(text.into());
                    Json::Array(all)
                }
                SecretShape::Password | SecretShape::Headers => text.into(),
            };
            input.update(cx, |input, cx| input.set_value("", window, cx));
            this.set_secret(&id, &field, value, cx);
        })
        .detach();
        input
    }

    fn set_secret(&mut self, id: &str, field: &Field, value: Json, cx: &mut Context<Self>) {
        self.replacing = None;
        self.message = data_sources::set_secret(id, field, value, cx).map(Into::into);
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
                for field in collection.fields.iter().filter(|f| f.kind != FieldKind::Boolean && !picks::is_picked(f) && !matches!(f.kind, FieldKind::Args { .. })) {
                    let value = item.fields.get(&field.id).cloned().unwrap_or_default();
                    let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.hint.clone().unwrap_or_else(|| field.name.clone())).default_value(value.clone()));
                    let (sid, field_id) = (id.clone(), field.id.clone());
                    let row_index = self.rows.len();
                    cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _w, cx| {
                        if let InputEvent::Change = event {
                            let text = input.read(cx).value().to_string();
                            this.update_field(row_index, &sid, &field_id, text, cx);
                        }
                    })
                    .detach();
                    inputs.push(RowInput { field: field.id.clone(), input, known: value });
                }
                self.rows.push(ItemRow { collection: collection.id.clone(), item: item.id.clone(), inputs, args: None });
            }
        }
        self.build_args(window, cx);
    }

    /// 항목마다 고른 일에 맞는 인자 칸을 만든다. 고른 일이 그대로면 치던 칸을 그대로 둔다.
    fn build_args(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let Some(hub) = live::hub(cx, &id) else { return };
        let state = hub.read(cx).state.clone();
        for row in &mut self.rows {
            let Some(collection) = state.collection(&row.collection) else { continue };
            let Some((field, action)) = collection.fields.iter().find_map(|f| if let FieldKind::Args { action } = &f.kind { Some((f, action)) } else { None }) else { continue };
            let Some(item) = state.items(&collection.id).iter().find(|i| i.id == row.item) else { continue };
            let value = |key: &str| item.fields.get(key).cloned().unwrap_or_default();
            let source = collection.fields.iter().find(|f| f.id == *action).and_then(Field::follows).map(value).unwrap_or_default();
            let of = (source, value(action));
            if row.args.as_ref().is_some_and(|a| a.of == of) {
                continue;
            }
            row.args = None;
            let Some(info) = live::actions_of(cx, &of.0).into_iter().find(|a| a.id == of.1 && !a.params.is_empty()) else { continue };
            let values = serde_json::from_str(&value(&field.id)).unwrap_or(Json::Null);
            let form = cx.new(|cx| FieldForm::new(of.0.clone(), info.params, &values, window, cx));
            let (source, collection, item, field) = (id.clone(), collection.id.clone(), item.id.clone(), field.id.clone());
            cx.subscribe(&form, move |this, form, _: &Changed, cx| {
                let values = form.read(cx).json().to_string();
                this.run(&source, actions::UPDATE, live::args(&[(actions::COLLECTION, &collection), (actions::ITEM, &item), (&field, &values)]), cx);
            })
            .detach();
            row.args = Some(ArgsForm { of, form });
        }
    }

    fn update_field(&mut self, row: usize, source: &str, field: &str, value: String, cx: &mut Context<Self>) {
        let Some((collection, item)) = self.rows.get(row).map(|r| (r.collection.clone(), r.item.clone())) else { return };
        let args = live::args(&[(actions::COLLECTION, &collection), (actions::ITEM, &item), (field, &value)]);
        let outcome = live::invoke(cx, source, actions::UPDATE, &args);
        let problem = outcome.problem();
        if problem.is_none() {
            // id 를 바꿨으면 이 줄이 가리키는 항목도 바꾼다.
            if field == "id"
                && let Some(r) = self.rows.get_mut(row)
            {
                r.item = value.trim().to_string();
            }
        }
        self.outcome = None;
        self.message = problem.map(Into::into);
        cx.notify();
    }

    /// 항목의 칸에서 고를 것을 펼치거나 접는다.
    fn toggle_picking(&mut self, collection: &str, item: &str, field: &str, cx: &mut Context<Self>) {
        let place = (collection.to_string(), item.to_string(), field.to_string());
        self.picking = (self.picking.as_ref() != Some(&place)).then_some(place);
        cx.notify();
    }

    /// 항목의 칸에 고른 것을 넣는다. 그 칸을 따르는 칸은 비우고 이어서 고르게 펼친다.
    fn pick(&mut self, source: &str, collection: &CollectionInfo, item: &str, field: &str, value: &str, cx: &mut Context<Self>) {
        let followers: Vec<&Field> = collection.fields.iter().filter(|f| f.follows() == Some(field)).collect();
        let mut pairs = vec![(actions::COLLECTION, collection.id.as_str()), (actions::ITEM, item), (field, value)];
        pairs.extend(followers.iter().map(|f| (f.id.as_str(), "")));
        self.run(source, actions::UPDATE, live::args(&pairs), cx);
        self.picking = followers.iter().find(|f| picks::is_picked(f)).map(|next| (collection.id.clone(), item.to_string(), next.id.clone()));
    }

    fn run(&mut self, source: &str, action: &str, args: Args, cx: &mut Context<Self>) {
        self.message = None;
        self.outcome = Some(live::invoke(cx, source, action, &args));
        cx.notify();
    }

    /// 인자가 있는 일을 펼치거나 접는다.
    fn toggle_action(&mut self, source: &str, action: &ActionInfo, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.action_form.take().is_some_and(|(id, _)| id == action.id);
        if !open {
            let (source, params) = (source.to_string(), action.params.clone());
            let form = cx.new(|cx| FieldForm::new(source, params, &Json::Null, window, cx));
            self.action_form = Some((action.id.clone(), form));
        }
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
        self.action_form = None;
        self.outcome = None;
        self.config.clear();
        self.suggested.clear();
        self.secrets.clear();
        self.rows.clear();
        self.picking = None;
        self.watch = None;
        if let Some((next, _, _)) = data_sources::described(cx).first().cloned() {
            self.select(next, window, cx);
        }
        self.message = Some("지웠어요. 이 데이터소스를 쓰던 카드와 계산은 다시 골라 주세요.".into());
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{TestAppContext, VisualTestContext};
    use serde_json::json;

    use super::*;

    fn open_view(cx: &mut TestAppContext) -> (Entity<SourcesView>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        cx.update(data_sources::tests::open);
        cx.add_window_view(|window, cx| SourcesView::new(Some("ds1".into()), window, cx))
    }

    /// 설정 칸 하나에 글자를 친다.
    fn type_in(view: &Entity<SourcesView>, key: &str, text: &str, cx: &mut VisualTestContext) {
        let input = view.read_with(cx, |view, _| view.config.iter().find(|(k, _)| k == key).unwrap().1.clone());
        input.update_in(cx, |input, window, cx| {
            input.set_value(text.to_string(), window, cx);
            cx.emit(InputEvent::Change);
        });
    }

    fn pass(milliseconds: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(milliseconds));
        cx.run_until_parked();
    }

    #[test]
    fn two_settings_changed_in_a_row_are_both_kept() {
        let mut cx = TestAppContext::single();
        let (view, cx) = open_view(&mut cx);
        type_in(&view, "n", "5", cx);
        pass(300, cx);
        type_in(&view, "note", "메모", cx);
        pass(300, cx);
        assert_eq!(cx.update(|_, cx| data_sources::config("ds1", cx)), json!({ "n": 1.0 }), "치는 동안에는 넣지 않는다");
        pass(500, cx);
        assert_eq!(cx.update(|_, cx| data_sources::config("ds1", cx)), json!({ "n": 5, "note": "메모" }));
    }

    #[test]
    fn a_suggestion_fills_the_field_and_is_used_at_once() {
        let mut cx = TestAppContext::single();
        let (view, cx) = open_view(&mut cx);
        let shown = view.read_with(cx, |view, _| view.suggested.iter().map(|(f, found)| (f.id.clone(), found.len())).collect::<Vec<_>>());
        assert_eq!(shown, [("note".to_string(), 2)], "목록을 찾다가 고장 난 칸은 적기만 된다");
        type_in(&view, "note", "하", cx);
        view.update_in(cx, |view, window, cx| {
            let (field, found) = view.suggested[0].clone();
            view.pick_suggested(&field, &found[0], window, cx);
        });
        let note = |cx: &mut VisualTestContext| {
            let typed = view.read_with(cx, |view, cx| view.config.iter().find(|(k, _)| k == "note").unwrap().1.read(cx).value().to_string());
            (typed, cx.update(|_, cx| data_sources::config("ds1", cx)["note"].clone()))
        };
        assert_eq!(note(cx), ("하나".to_string(), json!("하나")));
        pass(1000, cx);
        assert_eq!(note(cx), ("하나".to_string(), json!("하나")), "먼저 치던 글이 덮지 않는다");
        type_in(&view, "note", "셋", cx);
        pass(1000, cx);
        assert_eq!(note(cx).1, json!("셋"), "목록에 없는 것도 적을 수 있다");
        view.update(cx, |view, cx| view.find_again("note", cx));
        assert_eq!(view.read_with(cx, |view, _| view.suggested[0].1.len()), 2);
    }

    #[test]
    fn a_setting_is_kept_when_the_window_closes_or_shows_another_source() {
        let mut cx = TestAppContext::single();
        let (view, cx) = open_view(&mut cx);
        type_in(&view, "n", "5", cx);
        view.update_in(cx, |view, window, cx| view.select("ds2".into(), window, cx));
        type_in(&view, "n", "6", cx);
        cx.update(|window, _| window.remove_window());
        drop(view);
        cx.run_until_parked();
        let config = |id: &str, cx: &mut VisualTestContext| cx.cx.update(|cx| data_sources::config(id, cx)["n"].clone());
        assert_eq!((config("ds1", cx), config("ds2", cx)), (json!(5), json!(6)));
    }
}
