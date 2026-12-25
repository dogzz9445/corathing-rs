//! HTTP 장치 데이터소스 (C# 판 `HttpDevices`): 집 안 IoT 기기처럼 HTTP 로 조작하는 장치 (Shelly, Tasmota, Home Assistant REST 등).
//!
//! 장치 포인트는 소켓과 같은 정의를 쓰되 `set`·`query` 가 요청 줄이고 `read` 는 응답 본문에서 값을 찾는 정규식이다.
//! 포인트: `online`, `status`, `response` + 장치 포인트. 액션: `send` (value: 요청 줄), `set`, `toggle`, `refresh`.
//! 요청은 SDK 의 [`corathing_sdk::net::http`] 로, 백그라운드에서 보낸다.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use corathing_sdk::corathing_core::http_line::{self, RequestLine};
use corathing_sdk::corathing_core::link::{DevicePoint, DevicePoints};
use corathing_sdk::Field;
use corathing_sdk::corathing_runtime::{Cx, Job, Message, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, DataSourceFactory, Vetted, ONLINE, PointInfo, STATUS, Value, ValueKind, actions};
use corathing_sdk::net::HttpResponse;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{SEND, arg, fifty, five, first_config, fresh_for, link_down, link_up, next_config, strict_config, ten, truncate, unless};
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
    fn example(&self) -> Json {
        serde_json::json!({ "base_url": "http://192.168.0.30", "poll_seconds": 10, "timeout_seconds": 5, "history": 50, "points": [
            { "id": "light", "name": "전등", "kind": "boolean", "query": "GET /light", "read": "\"on\":(true|false)", "on": "true", "off": "false", "set": "POST /light?on={value}" },
            { "id": "temp", "name": "온도", "kind": "number", "unit": "°C", "query": "GET /temp", "read": "([0-9.]+)" },
        ] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (config, vetted) = strict_config::<DeviceConfig>(config)?;
        let devices = DevicePoints::new(&config.points, &RESERVED);
        let problems = devices.problems.iter().map(|p| format!("{POINTS}: {p}")).collect();
        unless(problems, vetted.points(RESERVED.map(String::from).into_iter().chain(config.points.into_iter().map(|p| p.id))))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(HttpDeviceSource { config: first_config(config), devices: DevicePoints::default(), talks: HashMap::new(), last_talk: 0, poll: None })
    }
}

struct HttpDeviceSource {
    config: DeviceConfig,
    devices: DevicePoints,
    /// 답을 기다리는 대화들. 버튼으로 시킨 것은 물어보는 차례를 기다리지 않고 바로 보낸다.
    talks: HashMap<u64, Talk>,
    last_talk: u64,
    /// 정해진 간격으로 물어보는 대화. 설정을 바꾸면 버리고 새로 시작한다.
    poll: Option<u64>,
}

/// 차례로 보내는 요청 묶음. 앞의 답을 받은 뒤에 다음 것을 보낸다.
struct Talk {
    /// 요청 줄(읽지 못했으면 그 까닭)과, 장치 포인트를 묻는 것이면 그 물음.
    waiting: VecDeque<Ask>,
    goal: Goal,
}

type Ask = (Result<RequestLine, String>, Option<String>);

enum Goal {
    /// 하나가 실패해도 나머지를 묻고, 쉬었다가 다시 묻는다.
    Poll,
    /// 하나라도 실패하면 그만두고 알린다.
    Refresh { count: usize, job: Job },
    /// 요청 하나. 성공하면 이어서 물을 수 있지만 결과는 첫 답으로 정한다.
    Fire { label: String, answer: Option<Result<String, String>>, assume: Option<(String, Value)>, job: Job },
}

/// 뒤에서 받은 답.
struct Answer {
    talk: u64,
    query: Option<String>,
    result: Result<HttpResponse, String>,
}

fn query(text: String) -> Ask {
    (RequestLine::parse(&text), Some(text))
}

const POLL: &str = "poll";

impl HttpDeviceSource {
    fn apply(&mut self, cx: &mut Cx) {
        let devices = DevicePoints::new(&self.config.points, &RESERVED);
        let mut points = vec![
            PointInfo::new(ONLINE, "응답함", ValueKind::Boolean),
            PointInfo::new(STATUS, "상태", ValueKind::Text),
            PointInfo::new(RESPONSE, "마지막 응답", ValueKind::Text),
        ];
        points.extend(devices.points(fresh_for(self.config.poll_seconds, self.config.timeout_seconds)));
        let mut problems = devices.problems.clone();
        problems.extend(http_line::parse_headers(&self.config.headers).1);
        let state = cx.state_mut();
        state.set_points(points);
        state.set_history_capacity(self.config.history.clamp(2, 1000));
        state.set_collections(vec![points_collection()]);
        state.set_items(POINTS, point_items(&self.config.points));
        state.status = (!problems.is_empty()).then(|| problems.join(" / "));
        self.devices = devices;
        self.restart_poll(cx);
    }

    fn restart_poll(&mut self, cx: &mut Cx) {
        cx.cancel_timer(POLL);
        if let Some(old) = self.poll.take() {
            self.talks.remove(&old);
        }
        let queries = self.devices.queries();
        if queries.is_empty() || self.config.base_url.trim().is_empty() && !queries.iter().any(|q| q.contains("://")) {
            return;
        }
        self.poll = Some(self.begin(queries.into_iter().map(query).collect(), Goal::Poll, cx));
    }

    fn begin(&mut self, waiting: VecDeque<Ask>, goal: Goal, cx: &mut Cx) -> u64 {
        self.last_talk += 1;
        let id = self.last_talk;
        self.go_on(id, Talk { waiting, goal }, cx);
        id
    }

    /// 다음 요청을 보낸다. 보낼 것이 없으면 대화를 끝낸다.
    fn go_on(&mut self, id: u64, mut talk: Talk, cx: &mut Cx) {
        while let Some((line, query)) = talk.waiting.pop_front() {
            match line.and_then(|line| self.send(id, line, query, cx)) {
                Ok(()) => {
                    self.talks.insert(id, talk);
                    return;
                }
                Err(problem) => match talk.heard(Err(problem), cx) {
                    Some(rest) => talk = rest,
                    None => return,
                },
            }
        }
        match talk.goal {
            Goal::Poll => {
                if self.config.poll_seconds > 0 {
                    cx.after(Duration::from_secs(self.config.poll_seconds.clamp(1, 3600)), POLL);
                }
            }
            Goal::Refresh { count, job } => job.done(format!("{count}개를 물어봤어요"), cx),
            Goal::Fire { label, answer, assume, job } => {
                if let Some((point, value)) = assume {
                    cx.publish(&point, value);
                }
                job.done(format!("{label}: {}", answer.and_then(Result::ok).unwrap_or_default()), cx);
            }
        }
    }

    /// 요청 하나를 뒤에서 보낸다. 주소를 만들 수 없으면 까닭을 상태에 남긴다.
    fn send(&self, talk: u64, line: RequestLine, query: Option<String>, cx: &mut Cx) -> Result<(), String> {
        let url = line.resolve(&self.config.base_url).inspect_err(|e| cx.publish(STATUS, Value::Text(e.clone())))?;
        let (headers, _) = http_line::parse_headers(&self.config.headers);
        let timeout = Duration::from_secs(self.config.timeout_seconds.clamp(1, 120));
        // 대화마다 이름이 달라서 느린 대화가 다른 대화를 막지 않는다.
        cx.work(&format!("talk{talk}"), move || {
            let result = corathing_sdk::net::http(&line.method, &url, &headers, line.body.as_deref(), timeout);
            Answer { talk, query, result }
        });
        Ok(())
    }

    /// 답을 값으로 낸다. 돌려주는 글은 "200 OK" 처럼 짧은 결과.
    fn publish(&self, query: Option<&str>, result: Result<HttpResponse, String>, cx: &mut Cx) -> Result<String, String> {
        let r = match result {
            Ok(r) => r,
            Err(e) => {
                cx.set_link(link_down(e.clone()));
                return Err(e);
            }
        };
        let mut updates = vec![(RESPONSE.to_string(), Ok(Value::Text(truncate(&r.body, MAX_RESPONSE))))];
        let answer = if r.status < 400 {
            updates.extend(self.devices.read(&r.body));
            Ok(format!("{} OK", r.status))
        } else {
            let asked = query.map(|q| self.devices.asked_by(q)).unwrap_or_default();
            updates.extend(asked.into_iter().map(|id| (id, Err(format!("HTTP {}", r.status)))));
            Err(format!("HTTP {}", r.status))
        };
        cx.set_link(link_up(format!("{} {}", r.status, if answer.is_ok() { "OK" } else { "오류" })));
        cx.publish_results(updates);
        answer
    }

    /// 요청을 보내고 응답을 받으면 알린다. `then` 은 성공했을 때 이어서 물을 것,
    /// `assume` 은 성공하면 값으로 낼 것 (장치가 값을 알려 주지 않을 때).
    fn fire(&mut self, line: RequestLine, then: Option<String>, assume: Option<(String, Value)>, label: String, cx: &mut Cx) -> Reply {
        let job = cx.start_job(format!("{label} 보내는 중"));
        let waiting = std::iter::once((Ok(line), None)).chain(then.map(query)).collect();
        self.begin(waiting, Goal::Fire { label, answer: None, assume, job }, cx);
        Reply::Started
    }

    fn set_point(&mut self, toggle: bool, args: &Args, cx: &mut Cx) -> Result<Reply, String> {
        let point = arg(args, actions::POINT).trim().to_string();
        let (def, value_text) = settable_value(&self.devices, &[], &point, toggle, args, cx.state())?;
        if def.set.is_empty() {
            return Err(format!("'{point}' 는 읽기만 하는 포인트예요"));
        }
        let (inserted, value) = def.format_value(&value_text)?;
        let line = RequestLine::parse(&def.set)?.fill(&inserted);
        line.resolve(&self.config.base_url)?;
        // read 가 없으면 보낸 값을 믿고, query 가 있으면 다시 물어 확인한다.
        let (then, assume) = if def.read.is_empty() {
            (None, Some((point.clone(), value)))
        } else {
            (Some(def.query.clone()).filter(|q| !q.is_empty()), None)
        };
        Ok(self.fire(line, then, assume, point, cx))
    }

    fn send_line(&mut self, text: &str, cx: &mut Cx) -> Result<Reply, String> {
        let line = RequestLine::parse(text)?;
        let label = format!("{} {}", line.method, line.resolve(&self.config.base_url)?);
        Ok(self.fire(line, None, None, label, cx))
    }
}

impl Talk {
    /// 답 하나를 받았다. 이걸로 대화가 끝났으면 None.
    fn heard(mut self, answer: Result<String, String>, cx: &mut Cx) -> Option<Talk> {
        match (self.goal, answer) {
            (Goal::Poll, _) => self.goal = Goal::Poll,
            (Goal::Refresh { job, .. }, Err(problem)) | (Goal::Fire { answer: None, job, .. }, Err(problem)) => {
                job.fail(problem, cx);
                return None;
            }
            (Goal::Fire { label, answer: None, assume, job }, first) => self.goal = Goal::Fire { label, answer: Some(first), assume, job },
            (goal, _) => self.goal = goal,
        }
        Some(self)
    }
}

impl Source for HttpDeviceSource {
    fn start(&mut self, cx: &mut Cx) {
        self.apply(cx);
    }

    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        self.restart_poll(cx);
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        let Ok(message) = message.downcast::<Answer>() else { return };
        // 버린 대화의 답은 예전 설정으로 물은 것이라 쓰지 않는다.
        let Some(talk) = self.talks.remove(&message.talk) else { return };
        let answer = self.publish(message.query.as_deref(), message.result, cx);
        if let Some(talk) = talk.heard(answer, cx) {
            self.go_on(message.talk, talk, cx);
        }
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(SEND, "요청 보내기", vec![Field::text(actions::VALUE, "요청 ([메서드] 경로 [본문])")]),
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("뒤집기"),
            ActionInfo::new(actions::REFRESH, "지금 물어보기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        if let Some(result) = edit_points(&mut self.config.points, &RESERVED, action, args) {
            if result.is_ok() {
                self.apply(cx);
            }
            return result.map(|()| None).into();
        }
        let started = match action {
            SEND => self.send_line(&arg(args, actions::VALUE), cx),
            actions::SET => self.set_point(false, args, cx),
            actions::TOGGLE => self.set_point(true, args, cx),
            actions::REFRESH => {
                let queries = self.devices.queries();
                if queries.is_empty() {
                    return Reply::done_with("query 가 있는 장치 포인트가 없어요");
                }
                let goal = Goal::Refresh { count: queries.len(), job: cx.start_job("물어보는 중") };
                self.begin(queries.into_iter().map(query).collect(), goal, cx);
                Ok(Reply::Started)
            }
            _ => Err(format!("'{action}' 는 할 수 없는 일이에요")),
        };
        started.unwrap_or_else(Reply::Failed)
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        self.config = next_config(config, &self.config);
        self.apply(cx);
    }
}
