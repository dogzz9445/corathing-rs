//! 변수 데이터소스: 직접 정한 값 (C# 판 Variables). 규칙은 `corathing_core::variables` 에 있다.

use corathing_sdk::corathing_core::variables::{self, Variables};
use corathing_sdk::corathing_runtime::{Cx, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, DataSourceFactory, Value, actions, texts};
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
    fn source(&self, config: &Json) -> Option<Box<dyn Source>> {
        Some(Box::new(VariablesSource { data: first_config(config) }))
    }
}

struct VariablesSource {
    data: Variables,
}

impl VariablesSource {
    fn publish(&self, cx: &mut Cx) {
        let mut problems = Vec::new();
        let valid: Vec<(String, Result<Value, String>)> =
            self.data.valid(&mut problems).into_iter().map(|v| (v.id.clone(), v.current())).collect();
        let state = cx.state_mut();
        state.set_points(self.data.points());
        state.set_collections(vec![Variables::collection()]);
        state.set_items(variables::COLLECTION, self.data.items());
        state.status = (!problems.is_empty()).then(|| problems.join(" / "));
        cx.publish_results(valid);
    }
}

impl Source for VariablesSource {
    fn start(&mut self, cx: &mut Cx) {
        self.publish(cx);
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("켜고 끄기"),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        // 항목 목록의 기본 동작(toggle)은 item 인자로 온다.
        let point = &arg(args, if args.contains_key(actions::POINT) { actions::POINT } else { actions::ITEM });
        let result = match action {
            actions::SET => self.data.set(point, &arg(args, actions::VALUE)).map(|_| None),
            actions::TOGGLE => self.data.toggle(point).map(|_| None),
            actions::ADD => self.data.add(&texts(args)).map(|id| Some(format!("'{id}' 를 더했어요"))),
            actions::UPDATE => self.data.update(&texts(args)).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(&arg(args, actions::ITEM)) { Ok(None) } else { Err("그런 변수가 없어요".into()) }
            }
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 변수가 할 수 없는 일이에요")),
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
