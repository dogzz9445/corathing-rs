//! 소켓·시리얼 설정: 작업 공간 파일의 JSON 을 연결할 곳과 공통 설정으로 읽는다.

use corathing_sdk::corathing_core::link::{DevicePoint, Format, LineEnding};
use corathing_sdk::live::{ConfigField, ValueKind};
use corathing_sdk::net::SerialSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::super::common::{fifty, five, read_config, yes};
use super::transport::Transport;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Common {
    #[serde(default)]
    pub(super) format: Format,
    #[serde(default)]
    pub(super) line_ending: LineEnding,
    #[serde(default = "yes")]
    pub(super) auto_connect: bool,
    #[serde(default = "five")]
    pub(super) reconnect_seconds: u64,
    #[serde(default = "five")]
    pub(super) connect_timeout_seconds: u64,
    /// 장치 포인트 query 를 보내는 간격. 0 이면 보내지 않는다.
    #[serde(default)]
    pub(super) poll_seconds: u64,
    #[serde(default = "fifty")]
    pub(super) history: usize,
    #[serde(default)]
    pub(super) points: Vec<DevicePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Protocol {
    #[default]
    Tcp,
    Udp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SocketConfig {
    #[serde(default)]
    protocol: Protocol,
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    local_port: u16,
    #[serde(flatten)]
    common: Common,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SerialConfig {
    #[serde(default)]
    port: String,
    #[serde(default = "baud")]
    baud: u32,
    #[serde(default = "eight")]
    data_bits: u8,
    #[serde(default = "none")]
    parity: String,
    #[serde(default = "one")]
    stop_bits: u8,
    #[serde(default = "none")]
    flow: String,
    #[serde(default)]
    dtr: bool,
    #[serde(default)]
    rts: bool,
    #[serde(flatten)]
    common: Common,
}

fn baud() -> u32 {
    9600
}
fn eight() -> u8 {
    8
}
fn one() -> u8 {
    1
}
fn none() -> String {
    "none".into()
}

const FORMATS: &[&str] = &["text", "hex"];
const ENDINGS: &[&str] = &["lf", "crlf", "cr", "none"];

pub(super) fn common_fields() -> Vec<ConfigField> {
    vec![
        ConfigField::new("format", "주고받는 모양", ValueKind::Text).choices(FORMATS),
        ConfigField::new("line_ending", "줄 끝", ValueKind::Text).choices(ENDINGS),
        ConfigField::new("auto_connect", "처음부터 연결", ValueKind::Boolean),
        ConfigField::new("reconnect_seconds", "다시 연결 (초)", ValueKind::Number).hint("0 이면 다시 연결하지 않아요"),
        ConfigField::new("poll_seconds", "물어보는 간격 (초)", ValueKind::Number).hint("장치 포인트의 query, 0 이면 안 보냄"),
        ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number),
    ]
}

pub(super) fn common_json() -> Json {
    serde_json::json!({ "format": "text", "line_ending": "lf", "auto_connect": true, "reconnect_seconds": 5, "poll_seconds": 0, "history": 50, "points": [] })
}

/// 설정 JSON 을 (연결, 공통 설정) 으로. 맞지 않는 칸은 두 번째 인자(지금 설정)의 값을 쓴다.
pub(super) type Parse = fn(&Json, &Json) -> (Transport, Common, Json);

pub(super) fn parse_socket(config: &Json, previous: &Json) -> (Transport, Common, Json) {
    let c: SocketConfig = read_config(config, previous);
    let t = match c.protocol {
        Protocol::Tcp => Transport::Tcp { host: c.host.clone(), port: c.port },
        Protocol::Udp => Transport::Udp { host: c.host.clone(), port: c.port, local_port: c.local_port },
    };
    let json = serde_json::to_value(&c).unwrap_or(Json::Null);
    (t, c.common, json)
}

pub(super) fn parse_serial(config: &Json, previous: &Json) -> (Transport, Common, Json) {
    let c: SerialConfig = read_config(config, previous);
    let t = Transport::Serial(SerialSettings {
        port: c.port.clone(),
        baud: c.baud,
        data_bits: c.data_bits,
        parity: c.parity.clone(),
        stop_bits: c.stop_bits,
        flow: c.flow.clone(),
        dtr: c.dtr,
        rts: c.rts,
    });
    let json = serde_json::to_value(&c).unwrap_or(Json::Null);
    (t, c.common, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_configs() {
        let (t, c, _) = parse_socket(&serde_json::json!({ "protocol": "udp", "host": "h", "port": 9, "line_ending": "crlf" }), &Json::Null);
        assert_eq!(t, Transport::Udp { host: "h".into(), port: 9, local_port: 0 });
        assert_eq!(c.line_ending, LineEnding::CrLf);
        assert!(c.auto_connect);
        let (t, _, _) = parse_serial(&serde_json::json!({ "port": "COM3" }), &Json::Null);
        assert!(matches!(t, Transport::Serial(ref s) if s.baud == 9600 && s.port == "COM3"));
        assert!(Transport::Tcp { host: "".into(), port: 1 }.validate().is_some());
    }
}
