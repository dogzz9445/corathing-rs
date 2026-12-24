//! 항목의 입력칸이 데이터소스를 따라가게 한다. 창 밖에서, 또는 다른 칸을 고쳐서 바뀐 값도 보인다.

use corathing_sdk::live;
use gpui_kit::{Context, Focusable as _, Window};

use super::SourcesView;

impl SourcesView {
    /// 데이터소스가 바꾼 값을 칸에 넣는다. 치고 있는 칸은 건드리지 않는다.
    pub(super) fn follow_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hub) = self.selected.as_ref().and_then(|id| live::hub(cx, id)) else { return };
        let state = hub.read(cx).state.clone();
        for row in &mut self.rows {
            let Some(item) = state.items(&row.collection).iter().find(|i| i.id == row.item) else { continue };
            for typed in &mut row.inputs {
                let now = item.fields.get(&typed.field).cloned().unwrap_or_default();
                if now == typed.known {
                    continue;
                }
                typed.known = now.clone();
                let input = typed.input.read(cx);
                if input.value().trim() != now.trim() && !input.focus_handle(cx).is_focused(window) {
                    typed.input.update(cx, |input, cx| input.set_value(now, window, cx));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use corathing_sdk::corathing_core::datasource::DataSourceDef;
    use corathing_sdk::corathing_core::secrets::Secrets;
    use corathing_sdk::corathing_core::workspace::Workspace;
    use corathing_sdk::corathing_runtime::{Cx, Reply, Source};
    use corathing_sdk::live::{Args, CollectionInfo, DataSourceFactory, Item, actions, args};
    use corathing_sdk::{Field, Registry};
    use gpui_kit::component::input::InputEvent;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::data_sources::{self, tests::Plain};

    /// 칸이 둘인 항목 하나. 이름을 바꾸면 식도 따라 바뀐다.
    struct Pair(BTreeMap<String, String>);

    impl Source for Pair {
        fn start(&mut self, cx: &mut Cx) {
            let fields = vec![Field::text("name", "이름"), Field::text("formula", "식")];
            cx.state_mut().set_collections(vec![CollectionInfo { id: "list".into(), name: "목록".into(), fields, item_actions: vec![], editable: true }]);
            cx.state_mut().set_items("list", vec![Item { id: "one".into(), title: String::new(), subtitle: None, fields: self.0.clone(), active: false }]);
        }
        fn invoke(&mut self, _action: &str, args: &Args, cx: &mut Cx) -> Reply {
            if let Some(name) = args.get("name").map(|v| v.to_arg()) {
                self.0.insert("formula".into(), format!("{name} * 2"));
                self.0.insert("name".into(), name);
            }
            if let Some(formula) = args.get("formula") {
                self.0.insert("formula".into(), formula.to_arg());
            }
            self.start(cx);
            Reply::done()
        }
    }

    struct Pairs;
    impl DataSourceFactory for Pairs {
        fn key(&self) -> &'static str {
            "test.pairs"
        }
        fn display_name(&self) -> &'static str {
            "짝"
        }
        fn source(&self, _config: &Json) -> Box<dyn Source> {
            Box::new(Pair([("name".to_string(), "a".to_string()), ("formula".into(), "a * 2".into())].into()))
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<SourcesView>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let mut registry = Registry::default();
            registry.data_source(Pairs);
            let mut ws = Workspace::sample();
            ws.data_sources = vec![DataSourceDef { id: "ds1".into(), kind: "test.pairs".into(), name: "짝".into(), version: 1, config: json!({}) }];
            data_sources::start_all(&ws, Rc::new(registry), Secrets::new(None, Box::new(Plain)), cx);
        });
        cx.add_window_view(|window, cx| SourcesView::new(Some("ds1".into()), window, cx))
    }

    fn texts(view: &Entity<SourcesView>, cx: &mut VisualTestContext) -> Vec<String> {
        cx.run_until_parked();
        view.read_with(cx, |view, cx| view.rows[0].inputs.iter().map(|i| i.input.read(cx).value().to_string()).collect())
    }

    /// 칸 하나에 커서를 두고 글자를 친다.
    fn type_in(view: &Entity<SourcesView>, index: usize, text: &str, cx: &mut VisualTestContext) {
        let input = view.read_with(cx, |view, _| view.rows[0].inputs[index].input.clone());
        input.update_in(cx, |input, window, cx| {
            input.focus(window, cx);
            input.set_value(text.to_string(), window, cx);
            cx.emit(InputEvent::Change);
        });
    }

    #[test]
    fn a_field_shows_what_another_field_changed() {
        let mut cx = TestAppContext::single();
        let (view, cx) = open(&mut cx);
        assert_eq!(texts(&view, cx), ["a", "a * 2"]);
        type_in(&view, 0, "온도", cx);
        assert_eq!(texts(&view, cx), ["온도", "온도 * 2"]);
        // 치고 있는 칸은 데이터소스가 다르게 알려도 그대로 둔다.
        type_in(&view, 1, "온도 * ", cx);
        cx.update(|_, cx| live::invoke(cx, "ds1", actions::UPDATE, &args(&[("name", "b")])));
        assert_eq!(texts(&view, cx), ["b", "온도 * "]);
    }
}
