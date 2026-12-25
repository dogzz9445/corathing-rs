//! 데이터소스들이 함께 쓰는 것: 인자 꺼내기, 설정 읽기와 기본값, 연결 상태.

use corathing_sdk::corathing_core::ids;
use corathing_sdk::live::{Args, Link, NEW_ITEM_NAME, Texts, Value, Vetted, actions, texts};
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

/// 남이 쓴 설정을 읽는다 ([`corathing_sdk::live::DataSourceFactory::vet`]). [`read_config`] 와 달리 맞지 않는 칸을 고치지 않고 모두 알린다.
/// 안쪽의 모르는 칸은 알아 둘 것으로 적는다 (맨 바깥 칸은 본체가 본다).
pub fn strict_config<T: DeserializeOwned + Serialize>(config: Json) -> Result<(T, Vetted), Vec<String>> {
    let mut given = config.as_object().cloned().unwrap_or_default();
    given.retain(|_, v| !v.is_null());
    let alone = |key: &str, value: Json| serde_json::from_value::<T>(serde_json::json!({ key: value })).err().map(|e| plain(&e));
    let mut problems = Vec::new();
    for (key, value) in &given {
        match value {
            // 목록 자체가 맞는 칸이면 항목마다 본다.
            Json::Array(items) if alone(key, Json::Array(Vec::new())).is_none() => {
                problems.extend(items.iter().enumerate().filter_map(|(i, item)| Some(format!("{key}[{i}]: {}", alone(key, vec![item.clone()].into())?))));
            }
            _ => problems.extend(alone(key, value.clone()).map(|e| format!("{key}: {e}"))),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let read: T = serde_json::from_value(Json::Object(given.clone())).map_err(|e| vec![format!("전체: {}", plain(&e))])?;
    let kept = serde_json::to_value(&read).unwrap_or_default();
    let mut vetted = Vetted::new(config);
    for (key, value) in &given {
        lost(key, value, &kept[key], &mut vetted.notes);
    }
    Ok((read, vetted))
}

fn plain(error: &serde_json::Error) -> String {
    let text = error.to_string();
    match text.strip_prefix("missing field `").and_then(|rest| rest.split('`').next()) {
        Some(field) => format!("'{field}' 칸이 있어야 해요"),
        None => format!("쓸 수 없는 값이에요 ({text})"),
    }
}

/// 읽고 나서 사라진 칸을 찾는다. 빈 값은 원래 적지 않는 것이라 세지 않는다.
fn lost(path: &str, given: &Json, kept: &Json, notes: &mut Vec<String>) {
    match (given, kept) {
        (Json::Object(given), Json::Object(kept)) => {
            for (key, value) in given {
                match kept.get(key) {
                    Some(kept) => lost(&format!("{path}.{key}"), value, kept, notes),
                    None if value.is_null() || value == "" || value == &Json::Bool(false) || value.as_array().is_some_and(Vec::is_empty) => {}
                    None => notes.push(format!("{path}.{key}: 모르는 칸이라 쓰지 않아요")),
                }
            }
        }
        (Json::Array(given), Json::Array(kept)) => given.iter().zip(kept).enumerate().for_each(|(i, (given, kept))| lost(&format!("{path}[{i}]"), given, kept, notes)),
        _ => {}
    }
}

/// 포인트의 이름이 되는 id 들이 쓸 수 있고 겹치지 않는지. 틀린 곳을 `list[0].id: 까닭` 으로 돌려준다.
pub fn wrong_ids<'a>(list: &str, given: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let check = |(i, id): (usize, &'a str)| {
        let problem = if !ids::valid(id) {
            "영문자로 시작하고 영문자·숫자·_ - . 만 써 주세요"
        } else if !seen.insert(id) {
            "같은 id 가 앞에 또 있어요"
        } else {
            return None;
        };
        Some(format!("{list}[{i}].id: {problem} (지금: '{id}')"))
    };
    given.into_iter().enumerate().filter_map(check).collect()
}

/// 틀린 곳이 없으면 그대로, 있으면 모두.
pub fn unless(problems: Vec<String>, vetted: Vetted) -> Result<Vetted, Vec<String>> {
    if problems.is_empty() { Ok(vetted) } else { Err(problems) }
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
