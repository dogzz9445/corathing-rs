//! obs-websocket 5 (OBS 28 이상 내장) 메시지 (C# 판 `ObsProtocol`).

use base64::Engine as _;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

pub const SUB_PROTOCOL: &str = "obswebsocket.json";
pub const RPC_VERSION: i64 = 1;
pub const HELLO: i64 = 0;
pub const IDENTIFY: i64 = 1;
pub const IDENTIFIED: i64 = 2;
pub const EVENT: i64 = 5;
pub const REQUEST: i64 = 6;
pub const RESPONSE: i64 = 7;
/// General | Scenes | Outputs | Inputs
pub const EVENT_SUBSCRIPTIONS: i64 = 1 | 4 | 8 | 64;
pub const AUTH_FAILED_CLOSE: u16 = 4009;

pub fn authenticate(password: &str, salt: &str, challenge: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    b64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// Hello 의 d 를 받아 Identify 메시지를 만든다.
pub fn identify(hello: &Json, password: &str) -> Result<Json, String> {
    let mut d = json!({ "rpcVersion": RPC_VERSION, "eventSubscriptions": EVENT_SUBSCRIPTIONS });
    if let Some(auth) = hello.get("authentication").filter(|a| a.is_object()) {
        if password.is_empty() {
            return Err("OBS 가 비밀번호를 물어요 (도구 > WebSocket 서버 설정)".into());
        }
        let s = |k: &str| auth.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        d["authentication"] = Json::String(authenticate(password, &s("salt"), &s("challenge")));
    }
    Ok(json!({ "op": IDENTIFY, "d": d }))
}

pub fn request(request_type: &str, id: &str, data: Option<Json>) -> Json {
    let mut d = json!({ "requestType": request_type, "requestId": id });
    if let Some(data) = data {
        d["requestData"] = data;
    }
    json!({ "op": REQUEST, "d": d })
}

/// 받은 글자를 (op, d) 로.
pub fn parse(text: &str) -> Option<(i64, Json)> {
    let mut message: Json = serde_json::from_str(text).ok()?;
    let op = message.get("op")?.as_i64()?;
    let d = message.get_mut("d")?.take();
    d.is_object().then_some((op, d))
}

/// 응답이 성공했는지. 실패면 이유.
pub fn check(response: &Json) -> Result<(), String> {
    let status = response.get("requestStatus");
    if status.and_then(|s| s.get("result")).and_then(Json::as_bool) == Some(true) {
        return Ok(());
    }
    let kind = response.get("requestType").and_then(Json::as_str).unwrap_or("요청");
    let code = status.and_then(|s| s.get("code")).map(|c| format!(" ({c})")).unwrap_or_default();
    let comment = status.and_then(|s| s.get("comment")).and_then(Json::as_str).map(|c| format!(": {c}")).unwrap_or_default();
    Err(format!("{kind} 실패{code}{comment}"))
}

/// "01:02:03.456" → 3723초.
pub fn timecode(text: &str) -> Option<f64> {
    let whole = text.split('.').next()?;
    whole.split(':').try_fold(0.0, |total, part| Some(total * 60.0 + f64::from(part.trim().parse::<u32>().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_matches_the_obs_example() {
        // obs-websocket 문서의 예와 같은 방식 (base64(sha256(base64(sha256(pw+salt)) + challenge))).
        let a = authenticate("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=");
        assert_eq!(a, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
        let hello = json!({ "authentication": { "salt": "s", "challenge": "c" } });
        assert!(identify(&hello, "").is_err());
        assert!(identify(&hello, "pw").unwrap()["d"]["authentication"].is_string());
        assert!(identify(&json!({}), "").unwrap()["d"].get("authentication").is_none());
    }

    #[test]
    fn messages() {
        let (op, d) = parse(r#"{"op":7,"d":{"requestType":"X","requestStatus":{"result":false,"code":600,"comment":"no"}}}"#).unwrap();
        assert_eq!(op, RESPONSE);
        assert_eq!(check(&d).unwrap_err(), "X 실패 (600): no");
        assert!(parse("[]").is_none());
        assert_eq!(request("GetSceneList", "1", None)["d"]["requestType"], "GetSceneList");
        assert_eq!(timecode("01:02:03.456"), Some(3723.0));
        assert_eq!(timecode(""), None);
    }
}
