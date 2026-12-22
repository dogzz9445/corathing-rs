//! 데이터소스들이 함께 쓰는 것: 인자 꺼내기, 설정 읽기와 기본값, 연결 상태 알리기.

use corathing_sdk::live::{Args, Hub, NEW_ITEM_NAME, Value, actions};
use gpui_kit::{App, Entity};
use serde::de::DeserializeOwned;
use serde_json::Value as Json;

/// 연결하는 데이터소스가 같이 쓰는 포인트.
pub const CONNECTED: &str = "connected";
pub const STATUS: &str = "status";
/// 글자나 요청 하나를 보내는 액션.
pub const SEND: &str = "send";

/// 인자 하나. 없으면 빈 글자.
pub fn arg<'a>(args: &'a Args, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

/// 새 항목을 더할 때 넘어온 필드들. 데이터소스 창이 채워 보내는 임시 이름과 목록 id 는 뺀다.
pub fn new_item_fields(args: &Args) -> Args {
    let mut fields = args.clone();
    fields.retain(|k, v| k != actions::COLLECTION && k != "text" && !(k == "name" && v == NEW_ITEM_NAME));
    fields
}

/// 설정 JSON 을 읽는다. 모양이 맞지 않으면 모두 기본값으로 둔다.
pub fn parse_or_default<T: DeserializeOwned>(config: &Json) -> T {
    serde_json::from_value(config.clone())
        .unwrap_or_else(|_| serde_json::from_value(serde_json::json!({})).expect("설정 칸마다 기본값이 있다"))
}

/// 연결 상태를 포인트로 내고, 끊겨 있으면 데이터소스 창의 상태 줄에도 보인다.
pub fn publish_connection(hub: &Entity<Hub>, connected: bool, status: &str, cx: &mut App) {
    let status = status.to_string();
    hub.update(cx, |hub, cx| {
        hub.state.status = (!connected).then(|| status.clone());
        hub.publish_all([(CONNECTED.to_string(), Value::Boolean(connected)), (STATUS.to_string(), Value::Text(status))], cx);
    });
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
