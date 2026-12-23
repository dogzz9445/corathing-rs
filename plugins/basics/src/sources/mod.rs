//! 데이터소스. 파일 하나가 종류 하나이고, 연결이 복잡한 것(소켓·시리얼, OBS)은 폴더로 나눴다.

mod command;
mod common;
mod device_points;

pub mod apps;
pub mod http_device;
pub mod ical;
pub mod link;
pub mod metric;
pub mod net_profiles;
pub mod obs;
pub mod system;
pub mod todos;
pub mod variables;

/// 런타임에서 도는 데이터소스를 창 없이 띄워 시험한다.
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use corathing_sdk::corathing_runtime::{Command, Now, Runtime, Status};
    use corathing_sdk::live::{DataSourceFactory, LiveState, NEW_ITEM_NAME, Value, actions, args};
    use serde_json::{Value as Json, json};

    struct Bench(Runtime);

    impl Bench {
        fn new(factory: impl DataSourceFactory, config: Json) -> Self {
            let mut runtime = Runtime::new(Now { utc: 100, elapsed: Duration::ZERO }, || {});
            runtime.add("ds1", factory.source(&config).expect("런타임에서 도는 종류"));
            Bench(runtime)
        }
        fn run(&mut self, action: &str, pairs: &[(&str, &str)]) -> Status {
            self.0.command(Command::new("ds1", action, args(pairs))).1
        }
        fn state(&self) -> std::sync::Arc<LiveState> {
            self.0.snapshot("ds1").unwrap()
        }
        fn value(&self, point: &str) -> Option<Value> {
            self.state().latest(point).cloned()
        }
        fn titles(&self, collection: &str) -> Vec<String> {
            self.state().items(collection).iter().map(|i| i.title.clone()).collect()
        }
        fn actions(&self) -> Vec<String> {
            self.0.actions("ds1").into_iter().map(|a| a.id).collect()
        }
        fn config(&self) -> Json {
            self.0.config("ds1").unwrap()
        }
    }

    fn failed(status: Status) -> String {
        match status {
            Status::Failed(problem) => problem,
            other => panic!("실패해야 한다: {other:?}"),
        }
    }

    const DONE: Status = Status::Done(None);

    #[test]
    fn variables_change_and_save() {
        let config = json!({ "variables": [
            { "id": "lights", "kind": "boolean", "value": "false" },
            { "id": "level", "kind": "number", "value": "70", "min": 0.0, "max": 100.0 },
        ] });
        let mut b = Bench::new(super::variables::VariablesFactory, config);
        assert_eq!((b.value("lights"), b.value("level")), (Some(Value::Boolean(false)), Some(Value::Number(70.0))));
        assert_eq!(b.actions(), ["set", "toggle", "add", "update", "remove"]);
        assert_eq!(b.run(actions::SET, &[("point", "level"), ("value", "30")]), DONE);
        // 값 타일은 point 로, 항목 목록은 item 으로 뒤집는다.
        assert_eq!(b.run(actions::TOGGLE, &[("point", "lights")]), DONE);
        assert_eq!(b.value("lights"), Some(Value::Boolean(true)));
        assert_eq!(b.run(actions::TOGGLE, &[("item", "lights")]), DONE);
        assert_eq!((b.value("lights"), b.value("level")), (Some(Value::Boolean(false)), Some(Value::Number(30.0))));
        failed(b.run(actions::SET, &[("point", "level"), ("value", "밝게")]));
        assert_eq!(failed(b.run(actions::REMOVE, &[("item", "none")])), "그런 변수가 없어요");
        assert_eq!(failed(b.run("fly", &[])), "'fly' 는 변수가 할 수 없는 일이에요");
        assert_eq!(b.config()["variables"][1]["value"], "30");

        let Status::Done(Some(added)) = b.run(actions::ADD, &[("name", NEW_ITEM_NAME)]) else { panic!("더하지 못했다") };
        assert!(added.contains("더했어요"));
        assert_eq!(b.state().items("variables").len(), 3);
        assert_eq!(b.run(actions::REMOVE, &[("item", "lights")]), DONE);
        assert_eq!((b.value("lights"), b.state().items("variables").len()), (None, 2));

        // 설정을 통째로 바꿔도 맞지 않는 칸 때문에 지금 값을 잃지 않는다.
        b.0.reconfigure("ds1", &json!({ "variables": "틀림" })).unwrap();
        assert_eq!(b.value("level"), Some(Value::Number(30.0)));
    }

    #[test]
    fn todos_count_what_is_left() {
        let mut b = Bench::new(super::todos::TodosFactory, Json::Null);
        assert_eq!(b.actions(), ["toggle", "clear_done", "add", "update", "remove"]);
        for text in ["하나", "둘"] {
            assert_eq!(b.run(actions::ADD, &[("text", text)]), DONE);
        }
        let first = b.state().items("items").first().map(|i| i.id.clone()).unwrap();
        assert_eq!(b.run(actions::TOGGLE, &[("item", &first)]), DONE);
        assert_eq!((b.value("count"), b.value("remaining")), (Some(Value::Number(2.0)), Some(Value::Number(1.0))));
        assert_eq!(b.run("clear_done", &[]), Status::Done(Some("1개 지웠어요".into())));
        assert_eq!(b.titles("items"), ["둘"]);
        assert_eq!(failed(b.run(actions::REMOVE, &[("item", &first)])), "그런 할 일이 없어요");
        assert_eq!(b.config()["items"][0]["text"], "둘");
    }

    #[test]
    fn apps_are_edited_and_started() {
        let mut b = Bench::new(super::apps::AppsFactory, json!({ "apps": [{ "name": "없는 앱", "path": "/no/such/program" }] }));
        assert_eq!(b.actions(), ["run", "add", "update", "remove"]);
        assert!(failed(b.run(actions::RUN, &[("item", "0")])).starts_with("켜지 못했어요"));
        assert_eq!(failed(b.run(actions::RUN, &[("item", "7")])), "켤 앱을 찾지 못했어요");
        assert_eq!(failed(b.run(actions::ADD, &[("name", "빈 앱")])), "경로가 비었어요");
        let this = std::env::current_exe().unwrap().display().to_string();
        assert_eq!(b.run(actions::ADD, &[("name", "시험"), ("path", &this), ("args", "--list")]), DONE);
        assert_eq!((b.value("count"), b.titles("apps")), (Some(Value::Number(2.0)), vec!["없는 앱".to_string(), "시험".to_string()]));
        assert_eq!(b.run(actions::RUN, &[("item", "시험")]), Status::Done(Some("'시험' 를 켰어요".into())));
        assert_eq!(b.run(actions::REMOVE, &[("item", "0")]), DONE);
        assert_eq!(b.config()["apps"].as_array().unwrap().len(), 1);
    }
}
