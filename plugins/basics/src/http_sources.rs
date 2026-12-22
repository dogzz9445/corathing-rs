//! HTTP 장치와 지표 데이터소스 (C# 판 `HttpDevices`, `Metrics`).
//!
//! - HTTP 장치: 집 안 IoT 기기처럼 HTTP 로 조작하는 장치 (Shelly, Tasmota, Home Assistant REST 등).
//!   장치 포인트는 소켓과 같은 정의를 쓰되 `set`·`query` 가 요청 줄이고 `read` 는 응답 본문에서 값을 찾는 정규식이다.
//!   포인트: `online`, `status`, `response` + 장치 포인트. 액션: `send` (value: 요청 줄), `set`, `toggle`, `refresh`.
//! - 지표: HTTP 주소나 명령의 출력에서 값 하나를 정해진 간격으로 읽는다. 포인트: `value`, `status`. 액션: `refresh`.
//!
//! 요청은 SDK 의 [`corathing_sdk::net::http`] 로, 백그라운드에서 보낸다.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::extract;
use corathing_sdk::corathing_core::http_line::{self, RequestLine};
use corathing_sdk::corathing_core::link::{DevicePoint, DevicePoints};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, ConfigField, DataSource, DataSourceFactory, Hub, PointInfo, Value, ValueKind, actions,
};
use gpui_kit::{App, AsyncApp, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::links::{POINTS, SEND, edit_points, point_items, points_collection};
use crate::sources::split_args;

pub const ONLINE: &str = "online";
pub const STATUS: &str = "status";
pub const RESPONSE: &str = "response";
pub const RESERVED: [&str; 3] = [ONLINE, STATUS, RESPONSE];
/// `response` 포인트에 남길 최대 글자 수.
const MAX_RESPONSE: usize = 4000;

fn arg<'a>(args: &'a Args, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { text.chars().take(max).collect::<String>() + "…" }
}

// ───────────────────────────── HTTP 장치 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct DeviceConfig {
    #[serde(default)]
    base_url: String,
    /// "이름: 값" 한 줄에 하나 (또는 ` | ` 로 나눔).
    #[serde(default)]
    headers: String,
    #[serde(default = "ten")]
    poll_seconds: u64,
    #[serde(default = "five")]
    timeout_seconds: u64,
    #[serde(default = "fifty")]
    history: usize,
    #[serde(default)]
    points: Vec<DevicePoint>,
}

fn ten() -> u64 {
    10
}
fn five() -> u64 {
    5
}
fn fifty() -> usize {
    50
}

pub struct HttpDeviceFactory;

impl DataSourceFactory for HttpDeviceFactory {
    fn key(&self) -> &'static str {
        "basics.http_device"
    }
    fn display_name(&self) -> &'static str {
        "HTTP 장치"
    }
    fn description(&self) -> &'static str {
        "HTTP 요청으로 장치를 읽고 조작해요 (스마트 플러그, 조명, Home Assistant)."
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "base_url": "", "headers": "", "poll_seconds": 10, "timeout_seconds": 5, "history": 50, "points": [] })
    }
    fn config_fields(&self) -> Vec<ConfigField> {
        vec![
            ConfigField::new("base_url", "기본 주소", ValueKind::Text).hint("예: http://192.168.0.30"),
            ConfigField::new("headers", "헤더", ValueKind::Text).hint("Authorization: Bearer … | X-Key: …"),
            ConfigField::new("poll_seconds", "물어보는 간격 (초)", ValueKind::Number).hint("0 이면 안 물어봐요"),
            ConfigField::new("timeout_seconds", "기다리는 시간 (초)", ValueKind::Number),
            ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = HttpDeviceSource { config: parse_device(config), devices: Rc::new(RefCell::new(DevicePoints::default())), poll: None };
        source.apply(&hub, cx);
        Box::new(source)
    }
}

fn parse_device(config: &Json) -> DeviceConfig {
    serde_json::from_value(config.clone()).unwrap_or_else(|_| serde_json::from_value(serde_json::json!({})).expect("기본 설정"))
}

struct HttpDeviceSource {
    config: DeviceConfig,
    devices: Rc<RefCell<DevicePoints>>,
    poll: Option<Task<()>>,
}

/// 요청 하나를 보내고 결과를 hub 에 낸다. `then` 은 성공했을 때 이어서 보낼 요청 줄.
fn send_request(
    line: RequestLine,
    config: &DeviceConfig,
    devices: Rc<RefCell<DevicePoints>>,
    hub: Entity<Hub>,
    then: Option<RequestLine>,
    cx: &mut AsyncApp,
) -> Task<()> {
    let url = line.resolve(&config.base_url);
    let (headers, _) = http_line::parse_headers(&config.headers);
    let timeout = Duration::from_secs(config.timeout_seconds.clamp(1, 120));
    let config = config.clone();
    cx.spawn(async move |cx| {
        let url = match url {
            Ok(u) => u,
            Err(e) => {
                let _ = hub.update(cx, |hub, cx| hub.publish_all([(STATUS.to_string(), Value::Text(e))], cx));
                return;
            }
        };
        let (method, body) = (line.method.clone(), line.body.clone());
        let result = cx
            .background_executor()
            .spawn(async move { corathing_sdk::net::http(&method, &url, &headers, body.as_deref(), timeout) })
            .await;
        let ok = matches!(&result, Ok(r) if r.status < 400);
        let mut updates = Vec::new();
        match result {
            Ok(r) => {
                updates.push((ONLINE.to_string(), Value::Boolean(true)));
                updates.push((STATUS.to_string(), Value::Text(format!("{} {}", r.status, if r.status < 400 { "OK" } else { "오류" }))));
                updates.push((RESPONSE.to_string(), Value::Text(truncate(&r.body, MAX_RESPONSE))));
                if r.status < 400 {
                    updates.extend(devices.borrow().read(&r.body));
                }
            }
            Err(e) => {
                updates.push((ONLINE.to_string(), Value::Boolean(false)));
                updates.push((STATUS.to_string(), Value::Text(e)));
            }
        }
        if hub.downgrade().update(cx, |hub, cx| hub.publish_all(updates, cx)).is_err() {
            return;
        }
        if ok && let Some(next) = then {
            send_request(next, &config, devices, hub, None, cx).await;
        }
    })
}

impl HttpDeviceSource {
    fn apply(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let devices = DevicePoints::new(&self.config.points, &RESERVED);
        let mut points = vec![
            PointInfo::new(ONLINE, "응답함", ValueKind::Boolean),
            PointInfo::new(STATUS, "상태", ValueKind::Text),
            PointInfo::new(RESPONSE, "마지막 응답", ValueKind::Text),
        ];
        points.extend(devices.points());
        let mut problems = devices.problems.clone();
        problems.extend(http_line::parse_headers(&self.config.headers).1);
        let items = point_items(&self.config.points);
        let history = self.config.history.clamp(2, 1000);
        hub.update(cx, |hub, cx| {
            hub.state.set_points(points);
            hub.state.set_history_capacity(history);
            hub.state.set_collections(vec![points_collection()]);
            hub.state.set_items(POINTS, items);
            hub.state.status = (!problems.is_empty()).then(|| problems.join(" / "));
            cx.notify();
        });
        *self.devices.borrow_mut() = devices;
        self.restart_poll(hub, cx);
    }

    fn restart_poll(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.poll = None;
        let queries = self.devices.borrow().queries();
        if queries.is_empty() || self.config.base_url.trim().is_empty() && !queries.iter().any(|q| q.contains("://")) {
            return;
        }
        let (config, devices, hub) = (self.config.clone(), self.devices.clone(), hub.clone());
        let seconds = config.poll_seconds;
        self.poll = Some(cx.spawn(async move |cx| {
            loop {
                for q in &queries {
                    if let Ok(line) = RequestLine::parse(q) {
                        send_request(line, &config, devices.clone(), hub.clone(), None, cx).await;
                    }
                }
                if seconds == 0 {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(seconds.clamp(1, 3600))).await;
            }
        }));
    }

    fn fire(&self, line: RequestLine, then: Option<RequestLine>, hub: &Entity<Hub>, cx: &mut App) {
        let (config, devices, hub) = (self.config.clone(), self.devices.clone(), hub.clone());
        cx.spawn(async move |cx| send_request(line, &config, devices, hub, then, cx).await).detach();
    }

    fn set_point(&self, toggle: bool, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let point = arg(args, actions::POINT).trim().to_string();
        let Some(def) = self.devices.borrow().find(&point).cloned() else {
            let settable: Vec<String> = self.devices.borrow().definitions().filter(|d| !d.set.is_empty()).map(|d| d.id.clone()).collect();
            return ActionResult::fail(format!("'{point}' 는 바꿀 수 없어요. 바꿀 수 있는 것: {}", settable.join(", ")));
        };
        let value_text = if toggle {
            if def.kind != ValueKind::Boolean {
                return ActionResult::fail(format!("'{point}' 는 참거짓 포인트가 아니라 뒤집을 수 없어요"));
            }
            match hub.read(cx).state.latest(&point).and_then(Value::as_bool) {
                Some(current) => (!current).to_string(),
                None => return ActionResult::fail(format!("'{point}' 의 지금 값을 아직 몰라요. set 으로 정해 주세요")),
            }
        } else {
            arg(args, actions::VALUE).to_string()
        };
        if def.set.is_empty() {
            return ActionResult::fail(format!("'{point}' 는 읽기만 하는 포인트예요"));
        }
        let (inserted, value) = match def.format_value(&value_text) {
            Ok(r) => r,
            Err(e) => return ActionResult::fail(e),
        };
        let line = match RequestLine::parse(&def.set) {
            Ok(l) => l.fill(&inserted),
            Err(e) => return ActionResult::fail(e),
        };
        if let Err(e) = line.resolve(&self.config.base_url) {
            return ActionResult::fail(e);
        }
        // read 가 없으면 보낸 값을 믿고, query 가 있으면 다시 물어 확인한다.
        let then = if def.read.is_empty() {
            hub.update(cx, |hub, cx| hub.publish_all([(point.clone(), value)], cx));
            None
        } else {
            RequestLine::parse(&def.query).ok()
        };
        let text = format!("{} {}", line.method, line.target);
        self.fire(line, then, hub, cx);
        ActionResult::ok_with(format!("{point}: {text}"))
    }
}

impl DataSource for HttpDeviceSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(SEND, "요청 보내기", &[actions::VALUE]),
            ActionInfo::new(actions::SET, "값 바꾸기", &[actions::POINT, actions::VALUE]),
            ActionInfo::new(actions::TOGGLE, "뒤집기", &[actions::POINT]),
            ActionInfo::new(actions::REFRESH, "지금 물어보기", &[]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if let Some(result) = edit_points(&mut self.config.points, action, args) {
            return match result {
                Ok(()) => {
                    self.apply(hub, cx);
                    ActionResult::ok()
                }
                Err(e) => ActionResult::fail(e),
            };
        }
        match action {
            SEND => match RequestLine::parse(arg(args, actions::VALUE)) {
                Ok(line) => match line.resolve(&self.config.base_url) {
                    Ok(url) => {
                        let text = format!("{} {url}", line.method);
                        self.fire(line, None, hub, cx);
                        ActionResult::ok_with(text)
                    }
                    Err(e) => ActionResult::fail(e),
                },
                Err(e) => ActionResult::fail(e),
            },
            actions::SET => self.set_point(false, args, hub, cx),
            actions::TOGGLE => self.set_point(true, args, hub, cx),
            actions::REFRESH => {
                let queries = self.devices.borrow().queries();
                if queries.is_empty() {
                    return ActionResult::ok_with("query 가 있는 장치 포인트가 없어요");
                }
                for q in &queries {
                    match RequestLine::parse(q) {
                        Ok(line) => self.fire(line, None, hub, cx),
                        Err(e) => return ActionResult::fail(e),
                    }
                }
                ActionResult::ok_with(format!("물음 {}개를 보냈어요", queries.len()))
            }
            _ => ActionResult::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = parse_device(config);
        self.apply(hub, cx);
    }
}

// ───────────────────────────── 지표 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MetricConfig {
    /// "http" 또는 "command"
    #[serde(default = "http_kind")]
    kind: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    arguments: String,
    /// 예: data.items[0].value. 비우면 출력 전체.
    #[serde(default)]
    value_path: String,
    #[serde(default)]
    unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    #[serde(default = "thirty")]
    interval_seconds: u64,
    #[serde(default = "ten")]
    timeout_seconds: u64,
    #[serde(default = "sixty")]
    history: usize,
}

fn http_kind() -> String {
    "http".into()
}
fn thirty() -> u64 {
    30
}
fn sixty() -> usize {
    60
}

pub struct MetricFactory;

impl DataSourceFactory for MetricFactory {
    fn key(&self) -> &'static str {
        "basics.metric"
    }
    fn display_name(&self) -> &'static str {
        "지표 (HTTP·명령)"
    }
    fn description(&self) -> &'static str {
        "HTTP 주소나 명령의 출력에서 값 하나를 정해진 간격으로 읽어요. JSON 이면 경로로 골라요."
    }
    fn default_name(&self) -> &'static str {
        "지표"
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "kind": "http", "url": "", "command": "", "arguments": "", "value_path": "", "unit": "", "interval_seconds": 30, "timeout_seconds": 10, "history": 60 })
    }
    fn config_fields(&self) -> Vec<ConfigField> {
        vec![
            ConfigField::new("kind", "읽는 곳", ValueKind::Text).choices(&["http", "command"]),
            ConfigField::new("url", "주소 (HTTP)", ValueKind::Text).hint("예: https://api.example.com/status"),
            ConfigField::new("headers", "헤더 (HTTP)", ValueKind::Text).hint("Authorization: Bearer …"),
            ConfigField::new("command", "명령 (command)", ValueKind::Text).hint("예: powershell"),
            ConfigField::new("arguments", "명령 인자", ValueKind::Text),
            ConfigField::new("value_path", "값 경로 (JSON)", ValueKind::Text).hint("예: data.items[0].value, 비우면 전체"),
            ConfigField::new("unit", "단위", ValueKind::Text).hint("%, B, ms, °C …"),
            ConfigField::new("min", "최소", ValueKind::Number),
            ConfigField::new("max", "최대", ValueKind::Number),
            ConfigField::new("interval_seconds", "읽는 간격 (초)", ValueKind::Number),
            ConfigField::new("timeout_seconds", "기다리는 시간 (초)", ValueKind::Number),
            ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = MetricSource { config: parse_metric(config), task: None };
        source.start(&hub, cx);
        Box::new(source)
    }
}

fn parse_metric(config: &Json) -> MetricConfig {
    serde_json::from_value(config.clone()).unwrap_or_else(|_| serde_json::from_value(serde_json::json!({})).expect("기본 설정"))
}

struct MetricSource {
    config: MetricConfig,
    task: Option<Task<()>>,
}

/// 명령을 돌려 표준 출력을 받는다. 시간이 넘으면 끝낸다.
pub fn run_command(command: &str, arguments: &str, timeout: Duration) -> Result<String, String> {
    run_with(command, Args2::Split(arguments), timeout)
}

/// 인자를 나누지 않고 명령줄 그대로 넘긴다 (윈도우). PowerShell 스크립트처럼 따옴표가 많은 인자에 쓴다.
pub fn run_command_raw(command: &str, arguments: &str, timeout: Duration) -> Result<String, String> {
    run_with(command, Args2::Raw(arguments), timeout)
}

enum Args2<'a> {
    Split(&'a str),
    Raw(&'a str),
}

fn run_with(command: &str, arguments: Args2, timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut c = Command::new(command.trim());
    match arguments {
        Args2::Split(a) => {
            c.args(split_args(a));
        }
        #[cfg(windows)]
        Args2::Raw(a) => {
            use std::os::windows::process::CommandExt as _;
            c.raw_arg(a);
        }
        #[cfg(not(windows))]
        Args2::Raw(a) => {
            c.args(split_args(a));
        }
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = c.spawn().map_err(|e| format!("'{}' 를 실행하지 못했어요: {e}", command.trim()))?;
    let mut stdout = child.stdout.take().ok_or("출력을 받지 못했어요")?;
    let mut stderr = child.stderr.take().ok_or("출력을 받지 못했어요")?;
    let out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} 초 안에 끝나지 않았어요", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if status.success() {
        Ok(out)
    } else {
        Err(format!("종료 코드 {}: {}", status.code().unwrap_or(-1), truncate(err.trim(), 200)))
    }
}

/// 한 번 읽는다 (백그라운드에서).
fn read_metric(config: &MetricConfig) -> (Value, String) {
    let timeout = Duration::from_secs(config.timeout_seconds.clamp(1, 300));
    let output = if config.kind == "command" {
        if config.command.trim().is_empty() {
            return (Value::Error("명령을 정해 주세요".into()), "명령을 정해 주세요".into());
        }
        run_command(&config.command, &config.arguments, timeout)
    } else {
        if config.url.trim().is_empty() {
            return (Value::Error("주소를 정해 주세요".into()), "주소를 정해 주세요".into());
        }
        let (headers, _) = http_line::parse_headers(&config.headers);
        corathing_sdk::net::http("GET", config.url.trim(), &headers, None, timeout).and_then(|r| {
            if r.status < 400 { Ok(r.body) } else { Err(format!("HTTP {}", r.status)) }
        })
    };
    match output {
        Err(e) => (Value::Error(e.clone()), e),
        Ok(text) => {
            let value = extract::extract(&text, &config.value_path);
            let status = match &value {
                Value::Error(e) => e.clone(),
                _ => "읽음".into(),
            };
            (value, status)
        }
    }
}

impl MetricSource {
    fn start(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let config = self.config.clone();
        let mut value = PointInfo::new("value", "값", ValueKind::Number).range(config.min, config.max);
        if !config.unit.is_empty() {
            value = value.unit(&config.unit);
        }
        hub.update(cx, |hub, _| {
            hub.state.set_points(vec![value, PointInfo::new(STATUS, "상태", ValueKind::Text)]);
            hub.state.set_history_capacity(config.history.clamp(2, 1000));
        });
        let hub = hub.clone();
        self.task = Some(cx.spawn(async move |cx| {
            loop {
                let c = config.clone();
                let (value, status) = cx.background_executor().spawn(async move { read_metric(&c) }).await;
                if hub
                    .downgrade()
                    .update(cx, |hub, cx| hub.publish_all([("value".to_string(), value), (STATUS.to_string(), Value::Text(status))], cx))
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(config.interval_seconds.clamp(1, 86_400))).await;
            }
        }));
    }
}

impl DataSource for MetricSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 읽기", &[])]
    }

    fn invoke(&mut self, action: &str, _args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if action != actions::REFRESH {
            return ActionResult::fail(format!("'{action}' 는 지표가 할 수 없는 일이에요"));
        }
        self.start(hub, cx);
        ActionResult::ok_with("읽는 중")
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = parse_metric(config);
        self.start(hub, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_command() {
        #[cfg(unix)]
        {
            assert_eq!(run_command("echo", "hello there", Duration::from_secs(5)).unwrap().trim(), "hello there");
            assert!(run_command("false", "", Duration::from_secs(5)).is_err());
            assert!(run_command("sleep", "5", Duration::from_secs(1)).is_err());
        }
        assert!(run_command("no-such-command-xyz", "", Duration::from_secs(1)).is_err());
    }

    #[test]
    fn reads_metric_from_command() {
        #[cfg(unix)]
        {
            let c = parse_metric(&serde_json::json!({ "kind": "command", "command": "printf", "arguments": "[1,2.5]", "value_path": "[1]" }));
            assert_eq!(read_metric(&c).0, Value::Number(2.5));
        }
    }
}
