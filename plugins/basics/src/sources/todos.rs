//! 할 일 목록 데이터소스 (C# 판 ToDos). 규칙은 `corathing_core::todos` 에 있다.

use corathing_sdk::Field;
use corathing_sdk::corathing_core::todos::{self, Todos};
use corathing_sdk::corathing_runtime::{Cx, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, DataSourceFactory, Vetted, actions, texts};
use serde_json::Value as Json;

use super::common::{arg, first_config, next_config, strict_config, unless, wrong_ids};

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
    fn example(&self) -> Json {
        serde_json::json!({ "items": [{ "id": "t1", "text": "수학 3단원 풀기", "done": false }, { "id": "t2", "text": "단어 외우기", "done": true }] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (data, vetted) = strict_config::<Todos>(config)?;
        unless(wrong_ids("items", data.items.iter().map(|t| t.id.as_str())), vetted.points(Todos::points().into_iter().map(|p| p.id)))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(TodosSource { data: first_config(config) })
    }
}

struct TodosSource {
    data: Todos,
}

impl TodosSource {
    fn publish(&self, cx: &mut Cx) {
        let state = cx.state_mut();
        state.set_points(Todos::points());
        state.set_collections(vec![Todos::collection()]);
        state.set_items(todos::COLLECTION, self.data.items_view());
        for (point, value) in self.data.values() {
            cx.publish(point, value);
        }
    }
}

impl Source for TodosSource {
    fn start(&mut self, cx: &mut Cx) {
        self.publish(cx);
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::TOGGLE, "끝냄 표시 바꾸기", vec![Field::item(actions::ITEM, "할 일", todos::COLLECTION)]),
            ActionInfo::new(CLEAR_DONE, "끝난 일 지우기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        let item = &arg(args, actions::ITEM);
        let result: Result<Option<String>, String> = match action {
            actions::ADD => self.data.add(&texts(args)).map(|_| None),
            actions::TOGGLE => self.data.toggle(item).map(|_| None),
            actions::UPDATE => self.data.update(&texts(args)).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(item) { Ok(None) } else { Err("그런 할 일이 없어요".into()) }
            }
            CLEAR_DONE => Ok(Some(format!("{}개 지웠어요", self.data.clear_done()))),
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 할 일 목록이 할 수 없는 일이에요")),
        };
        if result.is_ok() {
            self.publish(cx);
        }
        result.into()
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.data).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        self.data = next_config(config, &self.data);
        self.publish(cx);
    }
}
