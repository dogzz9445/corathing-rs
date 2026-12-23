//! 변수 데이터소스: 직접 정한 값 (C# 판 Variables). 규칙은 `corathing_core::variables` 에 있다.

use corathing_sdk::Field;
use corathing_sdk::corathing_core::variables::{self, Variables};
use corathing_sdk::live::{ActionInfo, ActionResult, Args, DataSource, DataSourceFactory, Hub, Value, actions};
use gpui_kit::{App, Entity};
use serde_json::Value as Json;

use super::common::{arg, first_config, next_config};

pub struct VariablesFactory;

impl DataSourceFactory for VariablesFactory {
    fn key(&self) -> &'static str {
        "basics.variables"
    }
    fn display_name(&self) -> &'static str {
        "변수"
    }
    fn description(&self) -> &'static str {
        "직접 정한 값(참거짓·숫자·글자). 토글·슬라이더·글 입력 위젯이 바꾸고, 값 타일이 보여 줘요."
    }
    fn default_name(&self) -> &'static str {
        "새 변수"
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(Variables::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let data: Variables = first_config(config);
        let source = VariablesSource { data };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct VariablesSource {
    data: Variables,
}

impl VariablesSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let mut problems = Vec::new();
        let valid: Vec<(String, Result<Value, String>)> =
            self.data.valid(&mut problems).into_iter().map(|v| (v.id.clone(), v.current())).collect();
        let points = self.data.points();
        let items = self.data.items();
        hub.update(cx, |hub, cx| {
            hub.state.set_points(points);
            hub.state.set_collections(vec![Variables::collection()]);
            hub.state.set_items(variables::COLLECTION, items);
            hub.state.status = (!problems.is_empty()).then(|| problems.join(" / "));
            hub.publish_results(valid, cx);
        });
    }
}

impl DataSource for VariablesSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("켜고 끄기"),
            ActionInfo::new(actions::ADD, "변수 추가", vec![Field::text("id", "id"), Field::text("name", "이름"), Field::text("kind", "종류 (숫자·글자·참거짓)"), Field::text("value", "값")]),
            ActionInfo::new(actions::UPDATE, "변수 고치기", vec![Field::item(actions::ITEM, "변수", variables::COLLECTION)]),
            ActionInfo::new(actions::REMOVE, "변수 지우기", vec![Field::item(actions::ITEM, "변수", variables::COLLECTION)]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        // 항목 목록의 기본 동작(toggle)은 item 인자로 온다.
        let point = if args.contains_key(actions::POINT) { arg(args, actions::POINT) } else { arg(args, actions::ITEM) };
        let result = match action {
            actions::SET => self.data.set(point, arg(args, actions::VALUE)).map(|_| None),
            actions::TOGGLE => self.data.toggle(point).map(|_| None),
            actions::ADD => self.data.add(args).map(|id| Some(format!("'{id}' 를 더했어요"))),
            actions::UPDATE => self.data.update(args).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(arg(args, actions::ITEM)) { Ok(None) } else { Err("그런 변수가 없어요".into()) }
            }
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 변수가 할 수 없는 일이에요")),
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
