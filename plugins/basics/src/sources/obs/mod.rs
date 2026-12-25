//! OBS Studio 데이터소스: obs-websocket 5 (OBS 28 이상 내장)로 장면 전환, 방송·녹화 시작/정지, 마이크 음소거 (C# 판 `Obs`).
//!
//! - 포인트: `connected` (바꿀 수 있음), `status`, `scene` (바꿀 수 있음: 장면 전환), `scenes` (목록),
//!   `streaming`·`recording` (바꿀 수 있음: 시작/정지), `streamTime`·`recordTime` (초),
//!   그리고 설정의 오디오 입력 id (참 = 음소거됨, 바꿀 수 있음).
//! - 액션: `set` (point, value), `toggle` (point), `refresh`, `request` (value: 요청 이름, data: JSON 객체).
//! - 웹소켓은 SDK 의 [`corathing_sdk::net::WebSocket`] 으로, 스레드 하나([`worker`])가 맡는다. 끊은 연결이 늦게 보낸 소식은 번호로 가려낸다.

mod worker;

use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use corathing_sdk::corathing_core::{ids, link, obs};
use corathing_sdk::{Choice, Field};
use corathing_sdk::corathing_runtime::{Cx, Job, Message, Reply, Source};
use corathing_sdk::live::{
    ActionInfo, Args, CollectionInfo, CONNECTED, DataSourceFactory, Vetted, DURATION, Item, Link, PointInfo, STATUS, Value, ValueKind, actions,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use self::worker::{Cmd, Event, worker};
use super::common::{arg, fifty, first_config, five, link_down, link_up, next_config, strict_config, unless, wrong_ids, yes};

const SCENE: &str = "scene";
const SCENES: &str = "scenes";
const STREAMING: &str = "streaming";
const RECORDING: &str = "recording";
const STREAM_TIME: &str = "streamTime";
const RECORD_TIME: &str = "recordTime";
const REQUEST: &str = "request";
const RESERVED: [&str; 8] = [CONNECTED, STATUS, SCENE, SCENES, STREAMING, RECORDING, STREAM_TIME, RECORD_TIME];
const INPUTS: &str = "inputs";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AudioInput {
    id: String,
    /// OBS 의 입력 이름 (예: "마이크/AUX").
    input: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ObsConfig {
    #[serde(default = "localhost")]
    host: String,
    #[serde(default = "port")]
    port: u16,
    #[serde(default)]
    password: String,
    #[serde(default = "yes")]
    auto_connect: bool,
    #[serde(default = "five")]
    reconnect_seconds: u64,
    #[serde(default = "five")]
    connect_timeout_seconds: u64,
    #[serde(default = "one")]
    poll_seconds: u64,
    #[serde(default = "fifty")]
    history: usize,
    #[serde(default)]
    audio_inputs: Vec<AudioInput>,
}

fn localhost() -> String {
    "127.0.0.1".into()
}
fn port() -> u16 {
    4455
}
fn one() -> u64 {
    1
}
pub struct ObsFactory;

impl DataSourceFactory for ObsFactory {
    fn key(&self) -> &'static str {
        "basics.obs"
    }
    fn display_name(&self) -> &'static str {
        "OBS"
    }
    fn description(&self) -> &'static str {
        "OBS Studio 를 obs-websocket 으로 다뤄요: 장면 전환, 방송·녹화 시작/정지, 마이크 음소거."
    }
    fn default_config(&self) -> Json {
        json!({ "host": "127.0.0.1", "port": 4455, "password": "", "auto_connect": true, "reconnect_seconds": 5, "poll_seconds": 1, "history": 50, "audio_inputs": [] })
    }
    fn config_fields(&self) -> Vec<Field> {
        vec![
            Field::text("host", "주소"),
            Field::number("port", "포트").range(0.0, 65535.0).hint("OBS 기본 4455"),
            Field::secret("password", "비밀번호").hint("OBS 의 도구 > WebSocket 서버 설정"),
            Field::boolean("auto_connect", "처음부터 연결"),
            Field::number("reconnect_seconds", "다시 연결 (초)").hint("0 이면 다시 연결하지 않아요"),
            Field::number("poll_seconds", "방송 시간 읽는 간격 (초)"),
        ]
    }
    fn example(&self) -> Json {
        json!({ "host": "127.0.0.1", "port": 4455, "auto_connect": true, "reconnect_seconds": 5, "poll_seconds": 1, "history": 50, "audio_inputs": [{ "id": "mic", "input": "마이크/AUX" }] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (config, vetted) = strict_config::<ObsConfig>(config)?;
        let problems = wrong_ids("audio_inputs", config.audio_inputs.iter().map(|i| i.id.as_str()));
        unless(problems, vetted.points(RESERVED.map(String::from).into_iter().chain(config.audio_inputs.into_iter().map(|i| i.id))))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(ObsSource::new(config, Arc::new(worker)))
    }
}

/// 연결 하나를 맡아 끝날 때까지 돌아오지 않는 함수. 테스트는 가짜 OBS 를 넣는다.
type Talk = Arc<dyn Fn(&ObsConfig, &mpsc::Receiver<Cmd>, &dyn Fn(Event)) -> Result<(), String> + Send + Sync>;

/// 연결을 맡은 일과 알람의 이름.
const CONNECTION: &str = "connection";
const RECONNECT: &str = "reconnect";
const POLL: &str = "poll";

/// 연결에서 오는 소식.
enum News {
    From(Event),
    /// 끊겼으면 그 까닭.
    Ended(Result<(), String>),
}

/// 응답을 기다리는 일.
struct Waiting {
    job: Job,
    /// 성공했을 때 보일 글과 낼 값.
    done: String,
    values: Vec<(String, Value)>,
}

struct ObsSource {
    config: ObsConfig,
    talk: Talk,
    /// 연결을 맡은 스레드로 가는 길. 버리면 그 스레드가 연결을 닫고 끝난다.
    commands: Option<mpsc::Sender<Cmd>>,
    /// 몇 번째 연결인가. 앞의 연결이 늦게 보낸 소식을 가려낸다.
    number: u64,
    /// 요청 번호 → 응답을 기다리는 일.
    waiting: HashMap<String, Waiting>,
    last_request: u64,
    /// 사용자가 끊었으면 다시 연결하지 않는다.
    wanted: bool,
    /// 첫 번째 연결의 결과를 기다리는 일.
    job: Option<Job>,
}

fn scene_names(data: &Json) -> Option<Value> {
    let scenes = data.get("scenes")?.as_array()?;
    // OBS 는 아래에서 위 순서로 준다. 화면의 장면 목록처럼 위에서부터 보여 준다.
    Some(Value::texts(scenes.iter().rev().filter_map(|s| s.get("sceneName")?.as_str())))
}

/// "지금 장면" 에 넣을 수 있는 값: 장면 목록에 있는 이름.
fn scene_choices(scenes: Option<&Value>) -> Vec<Choice> {
    let Some(Value::List(names)) = scenes else { return Vec::new() };
    names.iter().map(|n| Choice { value: n.to_arg(), name: n.to_arg() }).collect()
}

/// 읽은 값을 내고, 장면 목록이 바뀌었으면 고를 수 있는 장면도 맞춘다.
fn publish(updates: Vec<(String, Value)>, cx: &mut Cx) {
    if let Some((_, scenes)) = updates.iter().find(|(point, _)| point == SCENES) {
        cx.state_mut().set_choices(SCENE, scene_choices(Some(scenes)));
    }
    cx.publish_results(updates.into_iter().map(|(point, value)| (point, Ok(value))));
}

/// 응답과 이벤트를 포인트 값으로.
fn on_response(kind: &str, tag: &str, data: &Json, inputs: &[AudioInput]) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let flag = |key: &str| data.get(key).and_then(Json::as_bool);
    let text = |key: &str| data.get(key).and_then(Json::as_str).map(str::to_string);
    match kind {
        "GetSceneList" => {
            if let Some(names) = scene_names(data) {
                out.push((SCENES.to_string(), names));
            }
            if let Some(scene) = text("currentProgramSceneName") {
                out.push((SCENE.to_string(), Value::Text(scene)));
            }
        }
        "GetStreamStatus" | "ToggleStream" => {
            if let Some(b) = flag("outputActive") {
                out.push((STREAMING.to_string(), Value::Boolean(b)));
            }
            if let Some(t) = text("outputTimecode") {
                out.push((STREAM_TIME.to_string(), obs::timecode(&t).map_or(Value::Empty, Value::Number)));
            }
        }
        "GetRecordStatus" | "ToggleRecord" => {
            if let Some(b) = flag("outputActive") {
                out.push((RECORDING.to_string(), Value::Boolean(b)));
            }
            if let Some(t) = text("outputTimecode") {
                out.push((RECORD_TIME.to_string(), obs::timecode(&t).map_or(Value::Empty, Value::Number)));
            }
        }
        "GetInputMute" | "ToggleInputMute" if inputs.iter().any(|i| i.id == tag) => {
            if let Some(b) = flag("inputMuted") {
                out.push((tag.to_string(), Value::Boolean(b)));
            }
        }
        _ => {}
    }
    out
}

fn on_event(event: &Json, inputs: &[AudioInput]) -> Vec<(String, Value)> {
    let data = event.get("eventData").cloned().unwrap_or(Json::Null);
    let flag = |key: &str| data.get(key).and_then(Json::as_bool);
    match event.get("eventType").and_then(Json::as_str).unwrap_or("") {
        "CurrentProgramSceneChanged" => {
            data.get("sceneName").and_then(Json::as_str).map(|s| vec![(SCENE.to_string(), Value::Text(s.into()))]).unwrap_or_default()
        }
        "SceneListChanged" => scene_names(&data).map(|n| vec![(SCENES.to_string(), n)]).unwrap_or_default(),
        "StreamStateChanged" => flag("outputActive").map(|b| vec![(STREAMING.to_string(), Value::Boolean(b))]).unwrap_or_default(),
        "RecordStateChanged" => flag("outputActive").map(|b| vec![(RECORDING.to_string(), Value::Boolean(b))]).unwrap_or_default(),
        "InputMuteStateChanged" => {
            let name = data.get("inputName").and_then(Json::as_str).unwrap_or("");
            match flag("inputMuted") {
                Some(b) => inputs.iter().filter(|i| i.input == name).map(|i| (i.id.clone(), Value::Boolean(b))).collect(),
                None => vec![],
            }
        }
        _ => vec![],
    }
}

impl ObsSource {
    fn new(config: &Json, talk: Talk) -> Self {
        ObsSource { config: first_config(config), talk, commands: None, number: 0, waiting: HashMap::new(), last_request: 0, wanted: true, job: None }
    }

    fn apply(&mut self, cx: &mut Cx) {
        let mut points = vec![
            PointInfo::new(CONNECTED, "연결됨", ValueKind::Boolean).writable(),
            PointInfo::new(STATUS, "상태", ValueKind::Text),
            PointInfo::new(SCENE, "지금 장면", ValueKind::Text).writable(),
            PointInfo::new(SCENES, "장면 목록", ValueKind::List),
            PointInfo::new(STREAMING, "방송 중", ValueKind::Boolean).writable().confirm("방송을 시작할까요?", "방송을 끝낼까요?"),
            PointInfo::new(RECORDING, "녹화 중", ValueKind::Boolean).writable(),
            PointInfo::new(STREAM_TIME, "방송 시간", ValueKind::Number).unit(DURATION),
            PointInfo::new(RECORD_TIME, "녹화 시간", ValueKind::Number).unit(DURATION),
        ];
        let mut problems = Vec::new();
        let mut seen: Vec<&str> = RESERVED.to_vec();
        for i in &self.config.audio_inputs {
            if !ids::valid(&i.id) || seen.contains(&i.id.as_str()) {
                problems.push(format!("오디오 입력 id '{}' 는 쓸 수 없어요", i.id));
                continue;
            }
            seen.push(&i.id);
            points.push(PointInfo::new(i.id.clone(), format!("{} 음소거", i.input), ValueKind::Boolean).writable());
        }
        let items: Vec<Item> = self
            .config
            .audio_inputs
            .iter()
            .map(|i| Item {
                id: i.id.clone(),
                title: i.input.clone(),
                subtitle: Some(i.id.clone()),
                fields: [("id".to_string(), i.id.clone()), ("input".to_string(), i.input.clone())].into(),
                active: false,
            })
            .collect();
        let state = cx.state_mut();
        state.set_points(points);
        let choices = scene_choices(state.latest(SCENES));
        state.set_choices(SCENE, choices);
        state.set_history_capacity(self.config.history.clamp(2, 1000));
        state.set_collections(vec![CollectionInfo {
            id: INPUTS.into(),
            name: "오디오 입력".into(),
            fields: vec![Field::text("id", "포인트 id"), Field::text("input", "OBS 입력 이름")],
            item_actions: vec![],
            editable: true,
        }]);
        state.set_items(INPUTS, items);
        state.status = (!problems.is_empty()).then(|| problems.join(" / "));
    }

    fn target(&self) -> String {
        format!("{}:{}", self.config.host, self.config.port)
    }

    /// 지금 연결을 그만두고, 응답을 받을 수 없게 된 일들을 끝낸다.
    fn close(&mut self, reason: &str, cx: &mut Cx) {
        self.commands = None;
        self.number += 1;
        cx.cancel_work(CONNECTION);
        cx.cancel_timer(RECONNECT);
        for (_, w) in self.waiting.drain() {
            w.job.fail(reason, cx);
        }
    }

    /// `job` 은 첫 번째 연결의 결과를 기다리는 일.
    fn connect(&mut self, job: Option<Job>, cx: &mut Cx) {
        self.close("다시 연결해서 응답을 받지 못했어요", cx);
        self.wanted = true;
        self.job = job;
        self.open(cx);
        self.restart_poll(cx);
    }

    fn open(&mut self, cx: &mut Cx) {
        cx.set_link(Link::Connecting { note: format!("OBS ({}) 에 연결하는 중", self.target()) });
        let (tx, rx) = mpsc::channel();
        self.commands = Some(tx);
        let (config, talk, number, outbox) = (self.config.clone(), self.talk.clone(), self.number, cx.outbox());
        cx.work(CONNECTION, move || {
            let send = |event| {
                outbox.send((number, News::From(event)));
            };
            (number, News::Ended(talk(&config, &rx, &send)))
        });
    }

    fn restart_poll(&self, cx: &mut Cx) {
        cx.cancel_timer(POLL);
        if self.config.poll_seconds > 0 {
            cx.after(Duration::from_secs(self.config.poll_seconds.clamp(1, 3600)), POLL);
        }
    }

    fn disconnect(&mut self, cx: &mut Cx) {
        self.close("연결을 끊어서 응답을 받지 못했어요", cx);
        self.wanted = false;
        self.job = None;
        cx.cancel_timer(POLL);
        cx.set_link(link_down("끊음"));
    }

    fn heard(&mut self, event: Event, cx: &mut Cx) {
        match event {
            Event::Connected => {
                cx.set_link(link_up(format!("OBS ({}) 에 연결됨", self.target())));
                if let Some(job) = self.job.take() {
                    job.done("연결했어요", cx);
                }
                self.refresh_all();
            }
            Event::Event(e) => {
                if e.get("eventType").and_then(Json::as_str) == Some("ExitStarted") {
                    self.commands = None;
                }
                publish(on_event(&e, &self.config.audio_inputs), cx);
            }
            Event::Response { id, kind, tag, result } => {
                let asked = self.waiting.remove(&id);
                let mut updates = match &result {
                    Ok(data) => on_response(&kind, &tag, data, &self.config.audio_inputs),
                    Err(e) if asked.is_none() => vec![(STATUS.to_string(), Value::Text(e.clone()))],
                    Err(_) => Vec::new(),
                };
                if let Some(asked) = asked {
                    if result.is_ok() {
                        updates.extend(asked.values);
                    }
                    asked.job.finish_with(result.map(|_| asked.done), cx);
                }
                publish(updates, cx);
            }
        }
    }

    /// 연결하지 못했거나 끊겼다. 다시 연결하기로 했으면 쉬었다가 한다.
    fn lost(&mut self, reason: String, cx: &mut Cx) {
        self.close(&reason, cx);
        if let Some(job) = self.job.take() {
            job.fail(reason.clone(), cx);
        }
        cx.set_link(link_down(reason));
        if self.wanted && self.config.reconnect_seconds > 0 {
            cx.after(Duration::from_secs(self.config.reconnect_seconds.clamp(1, 3600)), RECONNECT);
        }
    }

    /// 요청을 보내고 그 번호를 돌려준다. 연결을 맡은 스레드가 없으면 None. 연결하는 중이면 연결된 뒤에 간다.
    fn request(&mut self, kind: &str, data: Option<Json>, tag: &str) -> Option<String> {
        let commands = self.commands.as_ref()?;
        self.last_request += 1;
        let id = self.last_request.to_string();
        commands.send(Cmd::Request { id: id.clone(), kind: kind.into(), data, tag: tag.into() }).ok().map(|()| id)
    }

    fn refresh_all(&mut self) {
        for kind in ["GetSceneList", "GetStreamStatus", "GetRecordStatus"] {
            self.request(kind, None, "");
        }
        for i in self.config.audio_inputs.clone() {
            self.request("GetInputMute", Some(json!({ "inputName": i.input })), &i.id);
        }
    }

    /// 요청을 보내고 응답을 받으면 알린다. `values` 는 성공했을 때 낼 값.
    fn send(&mut self, kind: &str, data: Option<Json>, tag: &str, done: String, values: Vec<(String, Value)>, cx: &mut Cx) -> Reply {
        let Some(id) = self.request(kind, data, tag) else {
            return Reply::fail("OBS 에 연결되어 있지 않아요");
        };
        let job = cx.start_job("OBS 의 답을 기다리는 중");
        self.waiting.insert(id, Waiting { job, done, values });
        Reply::Started
    }

    fn set_point(&mut self, toggle: bool, args: &Args, cx: &mut Cx) -> Result<Reply, String> {
        let point = arg(args, actions::POINT).trim().to_string();
        let value = &arg(args, actions::VALUE);
        let wanted = || link::parse_bool(value).ok_or_else(|| format!("'{value}' 는 참거짓이 아니에요"));
        let current = cx.state().latest(&point).and_then(Value::as_bool);
        Ok(match point.as_str() {
            CONNECTED => {
                let on = if toggle { !current.unwrap_or(false) } else { wanted()? };
                if on {
                    let job = cx.start_job("연결하는 중");
                    self.connect(Some(job), cx);
                    Reply::Started
                } else {
                    self.disconnect(cx);
                    Reply::done_with("끊었어요")
                }
            }
            SCENE => {
                if toggle {
                    return Err("장면은 뒤집을 수 없어요. set 으로 장면 이름을 주세요".into());
                }
                let scene = value.trim().to_string();
                if scene.is_empty() {
                    return Err("장면 이름을 주세요".into());
                }
                let values = vec![(SCENE.to_string(), Value::Text(scene.clone()))];
                self.send("SetCurrentProgramScene", Some(json!({ "sceneName": scene })), "", format!("장면: {scene}"), values, cx)
            }
            STREAMING | RECORDING => {
                let noun = if point == STREAMING { "Stream" } else { "Record" };
                if toggle {
                    return Ok(self.send(&format!("Toggle{noun}"), None, "", format!("{point}: 뒤집음"), vec![], cx));
                }
                let on = wanted()?;
                // 이미 그 상태면 OBS 가 오류로 답하므로 보내지 않는다.
                if current == Some(on) {
                    return Ok(Reply::done_with(format!("이미 {}", if on { "켜져 있어요" } else { "꺼져 있어요" })));
                }
                let (verb, done) = if on { ("Start", "시작") } else { ("Stop", "정지") };
                self.send(&format!("{verb}{noun}"), None, "", format!("{point}: {done}"), vec![(point, Value::Boolean(on))], cx)
            }
            _ => {
                let Some(input) = self.config.audio_inputs.iter().find(|i| i.id == point).cloned() else {
                    let settable: Vec<String> =
                        [SCENE, STREAMING, RECORDING, CONNECTED].iter().map(|s| s.to_string()).chain(self.config.audio_inputs.iter().map(|i| i.id.clone())).collect();
                    return Err(format!("'{point}' 는 바꿀 수 없어요. 바꿀 수 있는 것: {}", settable.join(", ")));
                };
                if toggle {
                    let done = format!("{}: 뒤집음", input.id);
                    return Ok(self.send("ToggleInputMute", Some(json!({ "inputName": input.input })), &input.id, done, vec![], cx));
                }
                let on = wanted()?;
                let done = format!("{}: {}", input.id, if on { "음소거" } else { "음소거 풀기" });
                let data = json!({ "inputName": input.input, "inputMuted": on });
                self.send("SetInputMute", Some(data), &input.id, done, vec![(input.id.clone(), Value::Boolean(on))], cx)
            }
        })
    }

    fn edit_inputs(&mut self, action: &str, args: &Args) -> Option<Result<(), String>> {
        let item = arg(args, actions::ITEM);
        let index = self.config.audio_inputs.iter().position(|i| i.id == item);
        let inputs = &mut self.config.audio_inputs;
        Some(match action {
            actions::ADD => {
                let id = ids::next("mic", inputs.iter().map(|i| i.id.as_str()));
                inputs.push(AudioInput { id, input: args.get("input").map(Value::to_arg).unwrap_or_else(|| "마이크/AUX".into()) });
                Ok(())
            }
            actions::UPDATE => {
                let i = index?;
                if let Some(id) = args.get("id").map(|s| s.to_arg().trim().to_string()) {
                    if !ids::valid(&id) || RESERVED.contains(&id.as_str()) || inputs.iter().enumerate().any(|(j, o)| j != i && o.id == id) {
                        return Some(Err(format!("포인트 id '{id}' 는 쓸 수 없어요")));
                    }
                    inputs[i].id = id;
                }
                if let Some(input) = args.get("input") {
                    inputs[i].input = input.to_arg().trim().to_string();
                }
                Ok(())
            }
            actions::REMOVE => {
                inputs.remove(index?);
                Ok(())
            }
            _ => return None,
        })
    }
}

impl Source for ObsSource {
    fn start(&mut self, cx: &mut Cx) {
        self.apply(cx);
        cx.set_link(link_down("연결 안 됨"));
        if self.config.auto_connect {
            self.connect(None, cx);
        }
    }

    fn timer(&mut self, name: &str, cx: &mut Cx) {
        match name {
            RECONNECT => self.open(cx),
            _ => {
                self.request("GetStreamStatus", None, "");
                self.request("GetRecordStatus", None, "");
                self.restart_poll(cx);
            }
        }
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        let Ok(message) = message.downcast::<(u64, News)>() else { return };
        let (number, news) = *message;
        if number != self.number {
            return;
        }
        match news {
            News::From(event) => self.heard(event, cx),
            News::Ended(result) => self.lost(result.err().unwrap_or_else(|| "연결이 끊겼어요".into()), cx),
        }
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("뒤집기"),
            ActionInfo::new(actions::REFRESH, "지금 읽기", vec![]),
            ActionInfo::new(REQUEST, "요청 보내기", vec![Field::text(actions::VALUE, "요청 이름"), Field::text("data", "data (JSON)")]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        if let Some(result) = self.edit_inputs(action, args) {
            if result.is_ok() {
                self.apply(cx);
                self.refresh_all();
            }
            return result.map(|()| None).into();
        }
        match action {
            actions::SET => self.set_point(false, args, cx).unwrap_or_else(Reply::Failed),
            actions::TOGGLE => self.set_point(true, args, cx).unwrap_or_else(Reply::Failed),
            actions::REFRESH => {
                self.refresh_all();
                self.send("GetSceneList", None, "", "읽었어요".into(), vec![], cx)
            }
            REQUEST => {
                let kind = arg(args, actions::VALUE);
                let kind = kind.trim();
                if kind.is_empty() {
                    return Reply::fail("요청 이름을 주세요 (예: SaveReplayBuffer)");
                }
                let data = match arg(args, "data").trim() {
                    "" => None,
                    text => match serde_json::from_str::<Json>(text) {
                        Ok(d @ Json::Object(_)) => Some(d),
                        _ => return Reply::fail("data 는 JSON 객체여야 해요 (예: {\"sceneName\":\"장면 1\"})"),
                    },
                };
                self.send(kind, data, "", format!("{kind} 했어요"), vec![], cx)
            }
            _ => Reply::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        let next: ObsConfig = next_config(config, &self.config);
        let reconnect = (next.host.clone(), next.port, next.password.clone(), next.poll_seconds, next.reconnect_seconds)
            != (self.config.host.clone(), self.config.port, self.config.password.clone(), self.config.poll_seconds, self.config.reconnect_seconds);
        let was = self.commands.is_some() || self.config.auto_connect;
        self.config = next;
        self.apply(cx);
        if reconnect && (was || self.config.auto_connect) {
            self.connect(None, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use corathing_sdk::corathing_runtime::Status;

    use super::super::bench::{Bench, failed};
    use super::*;

    #[test]
    fn maps_responses_and_events() {
        let inputs = vec![AudioInput { id: "mic".into(), input: "마이크".into() }];
        let scenes = json!({ "currentProgramSceneName": "B", "scenes": [{ "sceneName": "B" }, { "sceneName": "A" }] });
        assert_eq!(
            on_response("GetSceneList", "", &scenes, &inputs),
            vec![(SCENES.into(), Value::texts(["A", "B"])), (SCENE.into(), Value::Text("B".into()))]
        );
        let stream = json!({ "outputActive": true, "outputTimecode": "00:01:02.300" });
        assert_eq!(on_response("GetStreamStatus", "", &stream, &inputs)[1], (STREAM_TIME.into(), Value::Number(62.0)));
        let names: Vec<String> = scene_choices(scene_names(&scenes).as_ref()).into_iter().map(|c| c.value).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(on_response("GetInputMute", "mic", &json!({ "inputMuted": true }), &inputs), vec![("mic".into(), Value::Boolean(true))]);
        let event = json!({ "eventType": "InputMuteStateChanged", "eventData": { "inputName": "마이크", "inputMuted": false } });
        assert_eq!(on_event(&event, &inputs), vec![("mic".into(), Value::Boolean(false))]);
    }

    /// 끄고 켤 수 있는 가짜 OBS. 받은 요청을 적어 둔다.
    #[derive(Default)]
    struct Studio {
        on: AtomicBool,
        asked: Mutex<Vec<String>>,
    }

    impl Studio {
        fn talk(&self, cmds: &mpsc::Receiver<Cmd>, send: &dyn Fn(Event)) -> Result<(), String> {
            if !self.on.load(Ordering::Relaxed) {
                return Err("꺼져 있음".into());
            }
            send(Event::Connected);
            loop {
                match cmds.recv_timeout(Duration::from_millis(5)) {
                    Ok(Cmd::Request { id, kind, data, tag }) => {
                        self.asked.lock().unwrap().push(kind.clone());
                        let result = match kind.as_str() {
                            "GetSceneList" => Ok(json!({ "currentProgramSceneName": "B", "scenes": [{ "sceneName": "B" }, { "sceneName": "A" }] })),
                            "GetInputMute" => Ok(json!({ "inputMuted": true })),
                            "GetStreamStatus" | "GetRecordStatus" => Ok(json!({ "outputActive": false })),
                            "SetCurrentProgramScene" if data.as_ref().is_some_and(|d| d["sceneName"] == "없음") => Err("그런 장면이 없음".into()),
                            // 답하지 않는 요청.
                            "Slow" => continue,
                            _ => Ok(json!({})),
                        };
                        send(Event::Response { id, kind, tag, result });
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(mpsc::RecvTimeoutError::Timeout) if self.on.load(Ordering::Relaxed) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => return Err("꺼짐".into()),
                }
            }
        }
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.asked.lock().unwrap())
        }
    }

    fn studio(config: Json) -> (Arc<Studio>, Bench) {
        let studio = Arc::new(Studio { on: true.into(), ..Default::default() });
        let own = studio.clone();
        let talk: Talk = Arc::new(move |_, cmds, send| own.talk(cmds, send));
        (studio, Bench::with(Box::new(ObsSource::new(&config, talk))))
    }

    fn on(value: bool) -> Option<Value> {
        Some(Value::Boolean(value))
    }

    #[test]
    fn it_reconnects_when_obs_comes_back() {
        let (studio, mut b) = studio(json!({ "poll_seconds": 0, "audio_inputs": [{ "id": "mic", "input": "마이크" }] }));
        b.wait(|b| b.value("mic").is_some());
        assert_eq!((b.value(CONNECTED), b.text(SCENE), b.text(STATUS)), (on(true), "B".into(), "OBS (127.0.0.1:4455) 에 연결됨".into()));
        assert_eq!(studio.asked(), ["GetSceneList", "GetStreamStatus", "GetRecordStatus", "GetInputMute"]);
        assert_eq!(b.finish(actions::SET, &[("point", SCENE), ("value", "A")]), Status::Done(Some("장면: A".into())));
        assert_eq!(b.text(SCENE), "A");
        assert!(failed(b.finish(actions::SET, &[("point", SCENE), ("value", "없음")])).contains("없음"));
        assert_eq!(b.text(SCENE), "A");

        // 답을 기다리는 동안 꺼지면 그 일은 실패로 끝나고 값은 옛 값이 된다.
        let (slow, status) = b.start(REQUEST, &[("value", "Slow")]);
        assert!(status.is_running());
        studio.on.store(false, Ordering::Relaxed);
        b.wait(|b| b.value(CONNECTED) == on(false));
        assert_eq!((b.ended(slow), b.stale(SCENE), b.text(STATUS)), (Some(Status::Failed("꺼짐".into())), true, "꺼짐".into()));
        assert_eq!(failed(b.run(REQUEST, &[("value", "Slow")])), "OBS 에 연결되어 있지 않아요");

        studio.on.store(true, Ordering::Relaxed);
        b.pass(4);
        assert_eq!(b.value(CONNECTED), on(false));
        b.pass(1);
        b.wait(|b| b.text(SCENE) == "B");
        assert_eq!((b.value(CONNECTED), b.stale(SCENE)), (on(true), false));

        // 끊기 전에 온 답을 끊은 뒤에 열어 보면 버린다.
        b.finish(actions::SET, &[("point", SCENE), ("value", "A")]);
        while b.1.woken.try_recv().is_ok() {}
        assert!(b.start(REQUEST, &[("value", "GetSceneList")]).1.is_running());
        b.1.woken.recv_timeout(Duration::from_secs(20)).unwrap();
        b.run(actions::SET, &[("point", CONNECTED), ("value", "false")]);
        b.pass(60);
        assert_eq!((b.text(SCENE), b.text(STATUS)), ("A".into(), "끊음".into()));
    }

    #[test]
    fn it_stays_apart_after_it_was_told_to() {
        let (studio, mut b) = studio(json!({ "poll_seconds": 2 }));
        b.wait(|b| b.value(RECORDING).is_some());
        studio.asked();
        b.pass(2);
        b.wait(|_| studio.asked.lock().unwrap().len() == 2);
        assert_eq!(studio.asked(), ["GetStreamStatus", "GetRecordStatus"]);

        assert_eq!(b.run(actions::TOGGLE, &[("point", CONNECTED)]), Status::Done(Some("끊었어요".into())));
        b.pass(60);
        assert_eq!((b.value(CONNECTED), b.text(STATUS), studio.asked()), (on(false), "끊음".into(), Vec::<String>::new()));
        assert_eq!(b.0.next_timer(), None);
        assert_eq!(b.finish(actions::SET, &[("point", CONNECTED), ("value", "true")]), Status::Done(Some("연결했어요".into())));
        assert_eq!(b.value(CONNECTED), on(true));

        // 오디오 입력을 더하면 연결은 그대로 두고 그 값만 묻는다.
        studio.asked();
        assert_eq!(b.run(actions::ADD, &[("input", "마이크")]), Status::Done(None));
        b.wait(|b| b.value("mic1").is_some());
        assert_eq!((b.text(STATUS), b.value("mic1")), ("OBS (127.0.0.1:4455) 에 연결됨".into(), on(true)));

        // 비밀번호를 고치면 다시 연결한다. 켜져 있지 않으면 시킨 쪽에 까닭을 알린다.
        studio.on.store(false, Ordering::Relaxed);
        assert_eq!(b.finish(actions::SET, &[("point", CONNECTED), ("value", "true")]), Status::Failed("꺼져 있음".into()));
    }
}
