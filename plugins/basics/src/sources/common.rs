//! 데이터소스들이 함께 쓰는 것: 인자 꺼내기, 설정 읽기와 기본값, 연결 상태 바꾸기.

use corathing_sdk::live::{Args, Hub, Link, NEW_ITEM_NAME, Texts, Value, actions, texts};
use gpui_kit::{App, Entity};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json};

/// 글자나 요청 하나를 보내는 액션.
pub const SEND: &str = "send";

/// 인자 하나를 글자로. 앞뒤 공백은 그대로 둔다. 없으면 빈 글자.
pub fn arg(args: &Args, key: &str) -> String {
    args.get(key).map(Value::to_arg).unwrap_or_default()
}

/// 새 항목을 더할 때 넘어온 필드들. 데이터소스 창이 채워 보내는 임시 이름과 목록 id 는 뺀다.
pub fn new_item_fields(args: &Args) -> Texts {
    let mut fields = texts(args);
    fields.retain(|k, v| k != actions::COLLECTION && k != "text" && !(k == "name" && v == NEW_ITEM_NAME));
    fields
}

/// 설정 JSON 을 읽는다. 맞지 않는 칸이 있어도 나머지는 그대로 살린다.
///
/// - 빈 칸(null)이나 없는 칸은 그 칸의 기본값을 쓴다.
/// - 맞지 않는 칸은 `previous` 에 있던 값을 쓴다 (처음 읽을 때는 `{}` 를 줘서 기본값이 된다).
/// - 목록 칸은 맞지 않는 항목만 뺀다.
pub fn read_config<T: DeserializeOwned>(config: &Json, previous: &Json) -> T {
    let mut given = config.as_object().cloned().unwrap_or_default();
    given.retain(|_, v| !v.is_null());
    if let Ok(all) = serde_json::from_value(Json::Object(given.clone())) {
        return all;
    }
    let read = |fields: &Map<String, Json>| serde_json::from_value::<T>(Json::Object(fields.clone()));
    let mut good = previous.as_object().cloned().unwrap_or_default();
    good.retain(|key, _| given.contains_key(key));
    for (key, value) in given {
        let mut with = |value: Json| {
            let mut trial = good.clone();
            trial.insert(key.clone(), value);
            let ok = read(&trial).is_ok();
            if ok {
                good = trial;
            }
            ok
        };
        if with(value.clone()) {
            continue;
        }
        if let Json::Array(items) = value {
            let mut kept = Vec::new();
            for item in items {
                kept.push(item);
                if !with(Json::Array(kept.clone())) {
                    kept.pop();
                }
            }
        }
    }
    read(&good).unwrap_or_else(|_| read(&Map::new()).expect("설정 칸마다 기본값이 있다"))
}

/// 처음 읽는 설정.
pub fn first_config<T: DeserializeOwned>(config: &Json) -> T {
    read_config(config, &Json::Null)
}

/// 설정을 바꿀 때. 맞지 않는 칸은 지금 값을 그대로 둔다.
pub fn next_config<T: DeserializeOwned + Serialize>(config: &Json, now: &T) -> T {
    read_config(config, &serde_json::to_value(now).unwrap_or_default())
}

/// 연결 상태를 바꾼다.
pub fn set_link(hub: &Entity<Hub>, link: Link, cx: &mut App) {
    hub.update(cx, |hub, cx| hub.set_link(link, cx));
}

pub fn link_up(note: String) -> Link {
    Link::Up { note }
}

pub fn link_down(reason: impl Into<String>) -> Link {
    Link::Down { reason: reason.into() }
}

/// 일정한 간격(초)으로 읽는 값이 낡기까지의 시간: 세 번 빠질 만큼. 간격이 0 이면 묻지 않으므로 None.
pub fn fresh_for(interval: u64, timeout: u64) -> Option<u64> {
    (interval > 0).then(|| interval * 3 + timeout)
}

/// 길면 `max` 글자에서 자르고 … 를 붙인다.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { text.chars().take(max).collect::<String>() + "…" }
}

// serde 기본값.
pub fn yes() -> bool {
    true
}
pub fn five() -> u64 {
    5
}
pub fn ten() -> u64 {
    10
}
pub fn thirty() -> u64 {
    30
}
pub fn fifty() -> usize {
    50
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Point {
        id: String,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Device {
        #[serde(default)]
        host: String,
        #[serde(default)]
        port: u16,
        #[serde(default = "five")]
        wait: u64,
        #[serde(default)]
        points: Vec<Point>,
    }

    fn device() -> Device {
        Device { host: "10.0.0.5".into(), port: 5055, wait: 9, points: vec![Point { id: "power".into() }] }
    }

    fn with(key: &str, value: Json) -> Json {
        let mut config = serde_json::to_value(device()).unwrap();
        config[key] = value;
        config
    }

    #[test]
    fn a_wrong_field_keeps_its_value_and_the_others() {
        for wrong in [json!(70000), json!(-1), json!(50.5), json!("abc")] {
            assert_eq!(next_config(&with("port", wrong), &device()), device());
        }
        assert_eq!(next_config(&with("port", json!(80)), &device()), Device { port: 80, ..device() });
    }

    #[test]
    fn an_emptied_field_goes_back_to_its_default() {
        assert_eq!(next_config(&with("port", Json::Null), &device()), Device { port: 0, ..device() });
        assert_eq!(next_config(&with("wait", Json::Null), &device()), Device { wait: 5, ..device() });
    }

    #[test]
    fn a_wrong_file_loses_only_the_wrong_parts() {
        let config = with("points", json!([{ "id": "a" }, { "name": "id 가 없음" }, { "id": "b" }]));
        assert_eq!(first_config::<Device>(&config).points, vec![Point { id: "a".into() }, Point { id: "b".into() }]);
        assert_eq!(first_config::<Device>(&with("port", json!("abc"))), Device { port: 0, ..device() });
        assert_eq!(first_config::<Device>(&json!("설정이 아님")), Device { host: String::new(), port: 0, wait: 5, points: vec![] });
    }
}
