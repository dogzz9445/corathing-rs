//! 할 일 목록 데이터소스 (C# 판 ToDos). 규칙은 `corathing_core::todos` 에 있다.

use corathing_sdk::Field;
use corathing_sdk::corathing_core::todos::{self, Todos};
use corathing_sdk::live::{ActionInfo, ActionResult, Args, DataSource, DataSourceFactory, Hub, Value, actions};
use gpui_kit::{App, Entity};
use serde_json::Value as Json;

use super::common::{arg, first_config, next_config};

const CLEAR_DONE: &str = "clear_done";

pub struct TodosFactory;

impl DataSourceFactory for TodosFactory {
    fn key(&self) -> &'static str {
        "basics.todos"
    }
    fn display_name(&self) -> &'static str {
        "할 일 목록"
    }
    fn description(&self) -> &'static str {
        "여러 할 일 위젯이 함께 보는 목록이에요."
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(Todos::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let data: Todos = first_config(config);
        let source = TodosSource { data };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct TodosSource {
    data: Todos,
}

impl TodosSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let values: Vec<(String, Value)> = self.data.values().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let items = self.data.items_view();
        hub.update(cx, |hub, cx| {
            hub.state.set_points(Todos::points());
            hub.state.set_collections(vec![Todos::collection()]);
            hub.state.set_items(todos::COLLECTION, items);
            hub.publish_all(values, cx);
        });
    }
}

impl DataSource for TodosSource {
    fn actions(&self) -> Vec<ActionInfo> {
        let item = || Field::item(actions::ITEM, "할 일", todos::COLLECTION);
        vec![
            ActionInfo::new(actions::ADD, "할 일 추가", vec![Field::text("text", "할 일")]),
            ActionInfo::new(actions::TOGGLE, "끝냄 표시 바꾸기", vec![item()]),
            ActionInfo::new(actions::UPDATE, "할 일 고치기", vec![item(), Field::text("text", "할 일")]),
            ActionInfo::new(actions::REMOVE, "할 일 지우기", vec![item()]),
            ActionInfo::new(CLEAR_DONE, "끝난 일 지우기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let item = arg(args, actions::ITEM);
        let result: Result<Option<String>, String> = match action {
            actions::ADD => self.data.add(args).map(|_| None),
            actions::TOGGLE => self.data.toggle(item).map(|_| None),
            actions::UPDATE => self.data.update(args).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(item) { Ok(None) } else { Err("그런 할 일이 없어요".into()) }
            }
            CLEAR_DONE => Ok(Some(format!("{}개 지웠어요", self.data.clear_done()))),
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 할 일 목록이 할 수 없는 일이에요")),
        };
        match result {
            Ok(message) => {
                self.publish(hub, cx);
                message.map(ActionResult::ok_with).unwrap_or_else(ActionResult::ok)
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.data).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.data = next_config(config, &self.data);
        self.publish(hub, cx);
    }
}
