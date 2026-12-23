//! HTTP 장치 데이터소스 (C# 판 `HttpDevices`): 집 안 IoT 기기처럼 HTTP 로 조작하는 장치 (Shelly, Tasmota, Home Assistant REST 등).
//!
//! 장치 포인트는 소켓과 같은 정의를 쓰되 `set`·`query` 가 요청 줄이고 `read` 는 응답 본문에서 값을 찾는 정규식이다.
//! 포인트: `online`, `status`, `response` + 장치 포인트. 액션: `send` (value: 요청 줄), `set`, `toggle`, `refresh`.
//! 요청은 SDK 의 [`corathing_sdk::net::http`] 로, 백그라운드에서 보낸다.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::http_line::{self, RequestLine};
use corathing_sdk::corathing_core::link::{DevicePoint, DevicePoints};
use corathing_sdk::Field;
use corathing_sdk::live::{
    ActionInfo, Args, DataSource, DataSourceFactory, Hub, ONLINE, Outcome, PointInfo, STATUS, Value, ValueKind, actions, run_job,
};
use gpui_kit::{App, AsyncApp, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{SEND, arg, fifty, five, first_config, fresh_for, link_down, link_up, next_config, ten, truncate};
use super::device_points::{POINTS, edit_points, point_items, points_collection, settable_value};

const RESPONSE: &str = "response";
const RESERVED: [&str; 3] = [ONLINE, STATUS, RESPONSE];
/// `response` 포인트에 남길 최대 글자 수.
const MAX_RESPONSE: usize = 4000;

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
    fn config_fields(&self) -> Vec<Field> {
        vec![
            Field::text("base_url", "기본 주소").hint("예: http://192.168.0.30"),
            Field::secret_headers("headers", "헤더").hint("Authorization: Bearer … | X-Key: …"),
            Field::number("poll_seconds", "물어보는 간격 (초)").hint("0 이면 안 물어봐요"),
            Field::number("timeout_seconds", "기다리는 시간 (초)"),
            Field::number("history", "그래프에 남길 개수"),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = HttpDeviceSource { config: first_config(config), devices: Rc::new(RefCell::new(DevicePoints::default())), poll: None };
        source.apply(&hub, cx);
        Box::new(source)
    }
}

struct HttpDeviceSource {
    config: DeviceConfig,
    devices: Rc<RefCell<DevicePoints>>,
    poll: Option<Task<()>>,
}

/// 요청 하나를 보내고 결과를 hub 에 낸다. `query` 는 이 요청이 장치 포인트를 묻는 것이면 그 물음,
/// `then` 은 성공했을 때 이어서 물을 것. 돌려주는 글은 "200 OK" 처럼 짧은 결과.
fn send_request(
    line: RequestLine,
    query: Option<String>,
    config: &DeviceConfig,
    devices: Rc<RefCell<DevicePoints>>,
    hub: Entity<Hub>,
    then: Option<String>,
    cx: &mut AsyncApp,
) -> Task<Result<String, String>> {
    let url = line.resolve(&config.base_url);
    let (headers, _) = http_line::parse_headers(&config.headers);
    let timeout = Duration::from_secs(config.timeout_seconds.clamp(1, 120));
    let config = config.clone();
    cx.spawn(async move |cx| {
        let url = match url {
            Ok(u) => u,
            Err(e) => {
                hub.update(cx, |hub, cx| hub.publish_all([(STATUS.to_string(), Value::Text(e.clone()))], cx));
                return Err(e);
            }
        };
        let (method, body) = (line.method.clone(), line.body.clone());
        let result = cx
            .background_executor()
            .spawn(async move { corathing_sdk::net::http(&method, &url, &headers, body.as_deref(), timeout) })
            .await;
        let ok = matches!(&result, Ok(r) if r.status < 400);
        let answer = match &result {
            Ok(r) if ok => Ok(format!("{} OK", r.status)),
            Ok(r) => Err(format!("HTTP {}", r.status)),
            Err(e) => Err(e.clone()),
        };
        let mut updates = Vec::new();
        let link = match result {
            Ok(r) => {
                updates.push((RESPONSE.to_string(), Ok(Value::Text(truncate(&r.body, MAX_RESPONSE)))));
                if ok {
                    updates.extend(devices.borrow().read(&r.body));
                } else if let Some(query) = &query {
                    updates.extend(devices.borrow().asked_by(query).into_iter().map(|id| (id, Err(format!("HTTP {}", r.status)))));
                }
                link_up(format!("{} {}", r.status, if ok { "OK" } else { "오류" }))
            }
            Err(e) => link_down(e),
        };
        let published = hub.downgrade().update(cx, |hub, cx| {
            hub.set_link(link, cx);
            hub.publish_results(updates, cx);
        });
        if published.is_err() {
            return answer;
        }
        if ok && let Some(query) = then && let Ok(line) = RequestLine::parse(&query) {
            let _ = send_request(line, Some(query), &config, devices, hub, None, cx).await;
        }
        answer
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
        points.extend(devices.points(fresh_for(self.config.poll_seconds, self.config.timeout_seconds)));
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
                        let _ = send_request(line, Some(q.clone()), &config, devices.clone(), hub.clone(), None, cx).await;
                    }
                }
                if seconds == 0 {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(seconds.clamp(1, 3600))).await;
            }
        }));
    }

    /// 요청을 보내고 응답을 받으면 알린다. `assume` 은 성공하면 값으로 낼 것 (장치가 값을 알려 주지 않을 때).
    fn fire(&self, line: RequestLine, then: Option<String>, assume: Option<(String, Value)>, label: String, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        let (config, devices, hub) = (self.config.clone(), self.devices.clone(), hub.clone());
        run_job(&hub.clone(), format!("{label} 보내는 중"), cx, async move |cx| {
            let answer = send_request(line, None, &config, devices, hub.clone(), then, cx).await?;
            if let Some(value) = assume {
                hub.update(cx, |hub, cx| hub.publish_all([value], cx));
            }
            Ok(format!("{label}: {answer}"))
        })
    }

    fn set_point(&self, toggle: bool, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        let point = arg(args, actions::POINT).trim().to_string();
        let (def, value_text) = match settable_value(&self.devices.borrow(), &[], &point, toggle, args, hub, cx) {
            Ok(found) => found,
            Err(e) => return Outcome::fail(e),
        };
        if def.set.is_empty() {
            return Outcome::fail(format!("'{point}' 는 읽기만 하는 포인트예요"));
        }
        let (inserted, value) = match def.format_value(&value_text) {
            Ok(r) => r,
            Err(e) => return Outcome::fail(e),
        };
        let line = match RequestLine::parse(&def.set) {
            Ok(l) => l.fill(&inserted),
            Err(e) => return Outcome::fail(e),
        };
        if let Err(e) = line.resolve(&self.config.base_url) {
            return Outcome::fail(e);
        }
        // read 가 없으면 보낸 값을 믿고, query 가 있으면 다시 물어 확인한다.
        let (then, assume) = if def.read.is_empty() {
            (None, Some((point.clone(), value)))
        } else {
            (Some(def.query.clone()).filter(|q| !q.is_empty()), None)
        };
        self.fire(line, then, assume, point, hub, cx)
    }
}

impl DataSource for HttpDeviceSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(SEND, "요청 보내기", vec![Field::text(actions::VALUE, "요청 ([메서드] 경로 [본문])")]),
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("뒤집기"),
            ActionInfo::new(actions::REFRESH, "지금 물어보기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        if let Some(result) = edit_points(&mut self.config.points, action, args) {
            return match result {
                Ok(()) => {
                    self.apply(hub, cx);
                    Outcome::done()
                }
                Err(e) => Outcome::fail(e),
            };
        }
        match action {
            SEND => match RequestLine::parse(&arg(args, actions::VALUE)) {
                Ok(line) => match line.resolve(&self.config.base_url) {
                    Ok(url) => {
                        let label = format!("{} {url}", line.method);
                        self.fire(line, None, None, label, hub, cx)
                    }
                    Err(e) => Outcome::fail(e),
                },
                Err(e) => Outcome::fail(e),
            },
            actions::SET => self.set_point(false, args, hub, cx),
            actions::TOGGLE => self.set_point(true, args, hub, cx),
            actions::REFRESH => {
                let queries = self.devices.borrow().queries();
                if queries.is_empty() {
                    return Outcome::done_with("query 가 있는 장치 포인트가 없어요");
                }
                let (config, devices, hub) = (self.config.clone(), self.devices.clone(), hub.clone());
                run_job(&hub.clone(), "물어보는 중", cx, async move |cx| {
                    for q in &queries {
                        let line = RequestLine::parse(q)?;
                        send_request(line, Some(q.clone()), &config, devices.clone(), hub.clone(), None, cx).await?;
                    }
                    Ok(format!("{}개를 물어봤어요", queries.len()))
                })
            }
            _ => Outcome::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = next_config(config, &self.config);
        self.apply(hub, cx);
    }
}
