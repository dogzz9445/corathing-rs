//! OBS Studio 데이터소스: obs-websocket 5 (OBS 28 이상 내장)로 장면 전환, 방송·녹화 시작/정지, 마이크 음소거 (C# 판 `Obs`).
//!
//! - 포인트: `connected` (바꿀 수 있음), `status`, `scene` (바꿀 수 있음: 장면 전환), `scenes` (목록),
//!   `streaming`·`recording` (바꿀 수 있음: 시작/정지), `streamTime`·`recordTime` (초),
//!   그리고 설정의 오디오 입력 id (참 = 음소거됨, 바꿀 수 있음).
//! - 액션: `set` (point, value), `toggle` (point), `refresh`, `request` (value: 요청 이름, data: JSON 객체).
//! - 웹소켓은 SDK 의 [`corathing_sdk::net::WebSocket`] 으로, 스레드 하나([`worker`])가 맡는다.

mod worker;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use corathing_sdk::corathing_core::{ids, link, obs};
use corathing_sdk::{Choice, Field};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, CONNECTED, CollectionInfo, DURATION, DataSource, DataSourceFactory, Hub, Item, Link,
    PointInfo, STATUS, Value, ValueKind, actions,
};
use gpui_kit::{App, Context, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use self::worker::{Cmd, Event, worker};
use super::common::{arg, fifty, first_config, five, link_down, link_up, next_config, set_link, yes};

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
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = ObsSource {
            config: first_config(config),
            inputs: Rc::default(),
            commands: Rc::new(RefCell::new(None)),
            wanted: Rc::new(Cell::new(true)),
            next_id: Rc::new(Cell::new(1)),
            task: None,
            poll: None,
        };
        source.apply(&hub, cx);
        set_link(&hub, link_down("연결 안 됨"), cx);
        if source.config.auto_connect {
            source.connect(&hub, cx);
        }
        Box::new(source)
    }
}

type Commands = Rc<RefCell<Option<mpsc::Sender<Cmd>>>>;

struct ObsSource {
    config: ObsConfig,
    /// 연결 작업이 보는 지금의 오디오 입력. 연결 중에 더하거나 고친 것도 바로 알아본다 ([`ObsSource::apply`] 가 맞춘다).
    inputs: Rc<RefCell<Vec<AudioInput>>>,
    commands: Commands,
    wanted: Rc<Cell<bool>>,
    next_id: Rc<Cell<u64>>,
    task: Option<Task<()>>,
    poll: Option<Task<()>>,
}

fn request(commands: &Commands, next_id: &Cell<u64>, kind: &str, data: Option<Json>, tag: &str) -> bool {
    let Some(tx) = commands.borrow().clone() else { return false };
    let id = next_id.get();
    next_id.set(id + 1);
    tx.send(Cmd::Request { id: id.to_string(), kind: kind.into(), data, tag: tag.into() }).is_ok()
}

fn refresh_all(commands: &Commands, next_id: &Cell<u64>, inputs: &[AudioInput]) {
    for kind in ["GetSceneList", "GetStreamStatus", "GetRecordStatus"] {
        request(commands, next_id, kind, None, "");
    }
    for i in inputs {
        request(commands, next_id, "GetInputMute", Some(json!({ "inputName": i.input })), &i.id);
    }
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
fn publish(hub: &mut Hub, updates: Vec<(String, Value)>, cx: &mut Context<Hub>) {
    if let Some((_, scenes)) = updates.iter().find(|(point, _)| point == SCENES) {
        hub.state.set_choices(SCENE, scene_choices(Some(scenes)));
    }
    hub.publish_all(updates, cx);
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
    fn apply(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.inputs.replace(self.config.audio_inputs.clone());
        let mut points = vec![
            PointInfo::new(CONNECTED, "연결됨", ValueKind::Boolean).writable(),
            PointInfo::new(STATUS, "상태", ValueKind::Text),
            PointInfo::new(SCENE, "지금 장면", ValueKind::Text).writable(),
            PointInfo::new(SCENES, "장면 목록", ValueKind::List),
            PointInfo::new(STREAMING, "방송 중", ValueKind::Boolean).writable(),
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
        let history = self.config.history.clamp(2, 1000);
        hub.update(cx, |hub, cx| {
            hub.state.set_points(points);
            hub.state.set_choices(SCENE, scene_choices(hub.state.latest(SCENES)));
            hub.state.set_history_capacity(history);
            hub.state.set_collections(vec![CollectionInfo {
                id: INPUTS.into(),
                name: "오디오 입력".into(),
                fields: vec![Field::text("id", "포인트 id"), Field::text("input", "OBS 입력 이름")],
                item_actions: vec![],
                editable: true,
            }]);
            hub.state.set_items(INPUTS, items);
            hub.state.status = (!problems.is_empty()).then(|| problems.join(" / "));
            cx.notify();
        });
    }

    fn connect(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        *self.commands.borrow_mut() = None;
        self.wanted.set(true);
        let (config, inputs, commands, wanted, next_id, hub_entity) =
            (self.config.clone(), self.inputs.clone(), self.commands.clone(), self.wanted.clone(), self.next_id.clone(), hub.clone());
        self.task = Some(cx.spawn(async move |cx| {
            loop {
                let target = format!("{}:{}", config.host, config.port);
                cx.update(|cx| set_link(&hub_entity, Link::Connecting { note: format!("OBS ({target}) 에 연결하는 중") }, cx));
                let (tx, rx) = mpsc::channel();
                let (events_tx, events) = async_channel::unbounded();
                let c = config.clone();
                std::thread::spawn(move || worker(c, rx, events_tx));
                *commands.borrow_mut() = Some(tx);
                let reason = loop {
                    match events.recv().await {
                        Ok(Event::Connected) => {
                            cx.update(|cx| set_link(&hub_entity, link_up(format!("OBS ({target}) 에 연결됨")), cx));
                            refresh_all(&commands, &next_id, &inputs.borrow());
                        }
                        Ok(Event::Event(e)) => {
                            let updates = on_event(&e, &inputs.borrow());
                            if e.get("eventType").and_then(Json::as_str) == Some("ExitStarted") {
                                *commands.borrow_mut() = None;
                            }
                            if !updates.is_empty() {
                                hub_entity.update(cx, |hub, cx| publish(hub, updates, cx));
                            }
                        }
                        Ok(Event::Response { kind, tag, result }) => {
                            let updates = match result {
                                Ok(data) => on_response(&kind, &tag, &data, &inputs.borrow()),
                                Err(e) => vec![(STATUS.to_string(), Value::Text(e))],
                            };
                            if !updates.is_empty() {
                                hub_entity.update(cx, |hub, cx| publish(hub, updates, cx));
                            }
                        }
                        Ok(Event::Failed(e)) => break e,
                        Err(_) => break "연결이 끊겼어요".to_string(),
                    }
                };
                *commands.borrow_mut() = None;
                cx.update(|cx| set_link(&hub_entity, link_down(reason), cx));
                if !wanted.get() || config.reconnect_seconds == 0 {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(config.reconnect_seconds.clamp(1, 3600))).await;
                if !wanted.get() {
                    return;
                }
            }
        }));
        let (commands, next_id) = (self.commands.clone(), self.next_id.clone());
        let seconds = self.config.poll_seconds;
        self.poll = (seconds > 0).then(|| {
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(seconds.clamp(1, 3600))).await;
                    request(&commands, &next_id, "GetStreamStatus", None, "");
                    request(&commands, &next_id, "GetRecordStatus", None, "");
                }
            })
        });
    }

    fn disconnect(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.wanted.set(false);
        *self.commands.borrow_mut() = None;
        self.task = None;
        self.poll = None;
        set_link(hub, link_down("끊음"), cx);
    }

    fn send(&self, kind: &str, data: Option<Json>, tag: &str) -> Result<(), ActionResult> {
        if request(&self.commands, &self.next_id, kind, data, tag) {
            Ok(())
        } else {
            Err(ActionResult::fail("OBS 에 연결되어 있지 않아요"))
        }
    }

    fn set_point(&mut self, toggle: bool, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let point = arg(args, actions::POINT).trim().to_string();
        let value = arg(args, actions::VALUE);
        let wanted = || link::parse_bool(value).ok_or_else(|| ActionResult::fail(format!("'{value}' 는 참거짓이 아니에요")));
        let current = |cx: &App| hub.read(cx).state.latest(&point).and_then(Value::as_bool);
        match point.as_str() {
            CONNECTED => {
                let on = if toggle {
                    !hub.read(cx).state.latest(CONNECTED).and_then(Value::as_bool).unwrap_or(false)
                } else {
                    match wanted() {
                        Ok(b) => b,
                        Err(e) => return e,
                    }
                };
                if on {
                    self.connect(hub, cx);
                    ActionResult::ok_with("연결하는 중")
                } else {
                    self.disconnect(hub, cx);
                    ActionResult::ok_with("끊었어요")
                }
            }
            SCENE => {
                if toggle {
                    return ActionResult::fail("장면은 뒤집을 수 없어요. set 으로 장면 이름을 주세요");
                }
                let scene = value.trim().to_string();
                if scene.is_empty() {
                    return ActionResult::fail("장면 이름을 주세요");
                }
                if let Err(e) = self.send("SetCurrentProgramScene", Some(json!({ "sceneName": scene })), "") {
                    return e;
                }
                hub.update(cx, |hub, cx| hub.publish_all([(SCENE.to_string(), Value::Text(scene.clone()))], cx));
                ActionResult::ok_with(format!("장면: {scene}"))
            }
            STREAMING | RECORDING => {
                let noun = if point == STREAMING { "Stream" } else { "Record" };
                if toggle {
                    return match self.send(&format!("Toggle{noun}"), None, "") {
                        Ok(()) => ActionResult::ok_with(format!("{point}: 뒤집음")),
                        Err(e) => e,
                    };
                }
                let on = match wanted() {
                    Ok(b) => b,
                    Err(e) => return e,
                };
                // 이미 그 상태면 OBS 가 오류로 답하므로 보내지 않는다.
                if current(cx) == Some(on) {
                    return ActionResult::ok_with(format!("이미 {}", if on { "켜져 있어요" } else { "꺼져 있어요" }));
                }
                if let Err(e) = self.send(&format!("{}{noun}", if on { "Start" } else { "Stop" }), None, "") {
                    return e;
                }
                hub.update(cx, |hub, cx| hub.publish_all([(point.clone(), Value::Boolean(on))], cx));
                ActionResult::ok_with(format!("{point}: {}", if on { "시작" } else { "정지" }))
            }
            _ => {
                let Some(input) = self.config.audio_inputs.iter().find(|i| i.id == point).cloned() else {
                    let settable: Vec<String> =
                        [SCENE, STREAMING, RECORDING, CONNECTED].iter().map(|s| s.to_string()).chain(self.config.audio_inputs.iter().map(|i| i.id.clone())).collect();
                    return ActionResult::fail(format!("'{point}' 는 바꿀 수 없어요. 바꿀 수 있는 것: {}", settable.join(", ")));
                };
                if toggle {
                    return match self.send("ToggleInputMute", Some(json!({ "inputName": input.input })), &input.id) {
                        Ok(()) => ActionResult::ok_with(format!("{}: 뒤집음", input.id)),
                        Err(e) => e,
                    };
                }
                let on = match wanted() {
                    Ok(b) => b,
                    Err(e) => return e,
                };
                if let Err(e) = self.send("SetInputMute", Some(json!({ "inputName": input.input, "inputMuted": on })), &input.id) {
                    return e;
                }
                hub.update(cx, |hub, cx| hub.publish_all([(input.id.clone(), Value::Boolean(on))], cx));
                ActionResult::ok_with(format!("{}: {}", input.id, if on { "음소거" } else { "음소거 풀기" }))
            }
        }
    }

    fn edit_inputs(&mut self, action: &str, args: &Args) -> Option<Result<(), String>> {
        let item = arg(args, actions::ITEM);
        let index = self.config.audio_inputs.iter().position(|i| i.id == item);
        let inputs = &mut self.config.audio_inputs;
        Some(match action {
            actions::ADD => {
                let id = ids::next("mic", inputs.iter().map(|i| i.id.as_str()));
                inputs.push(AudioInput { id, input: args.get("input").cloned().unwrap_or_else(|| "마이크/AUX".into()) });
                Ok(())
            }
            actions::UPDATE => {
                let i = index?;
                if let Some(id) = args.get("id").map(|s| s.trim().to_string()) {
                    if !ids::valid(&id) || RESERVED.contains(&id.as_str()) || inputs.iter().enumerate().any(|(j, o)| j != i && o.id == id) {
                        return Some(Err(format!("포인트 id '{id}' 는 쓸 수 없어요")));
                    }
                    inputs[i].id = id;
                }
                if let Some(input) = args.get("input") {
                    inputs[i].input = input.trim().to_string();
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

impl DataSource for ObsSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("뒤집기"),
            ActionInfo::new(actions::REFRESH, "지금 읽기", vec![]),
            ActionInfo::new(REQUEST, "요청 보내기", vec![Field::text(actions::VALUE, "요청 이름"), Field::text("data", "data (JSON)")]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if let Some(result) = self.edit_inputs(action, args) {
            return match result {
                Ok(()) => {
                    self.apply(hub, cx);
                    refresh_all(&self.commands, &self.next_id, &self.config.audio_inputs);
                    ActionResult::ok()
                }
                Err(e) => ActionResult::fail(e),
            };
        }
        match action {
            actions::SET => self.set_point(false, args, hub, cx),
            actions::TOGGLE => self.set_point(true, args, hub, cx),
            actions::REFRESH => {
                if self.commands.borrow().is_none() {
                    return ActionResult::fail("OBS 에 연결되어 있지 않아요");
                }
                refresh_all(&self.commands, &self.next_id, &self.config.audio_inputs);
                ActionResult::ok_with("읽는 중")
            }
            REQUEST => {
                let kind = arg(args, actions::VALUE).trim();
                if kind.is_empty() {
                    return ActionResult::fail("요청 이름을 주세요 (예: SaveReplayBuffer)");
                }
                let data = match arg(args, "data").trim() {
                    "" => None,
                    text => match serde_json::from_str::<Json>(text) {
                        Ok(d @ Json::Object(_)) => Some(d),
                        _ => return ActionResult::fail("data 는 JSON 객체여야 해요 (예: {\"sceneName\":\"장면 1\"})"),
                    },
                };
                match self.send(kind, data, "") {
                    Ok(()) => ActionResult::ok_with(format!("{kind} 보냄")),
                    Err(e) => e,
                }
            }
            _ => ActionResult::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        let next: ObsConfig = next_config(config, &self.config);
        let reconnect = (next.host.clone(), next.port, next.password.clone(), next.poll_seconds, next.reconnect_seconds)
            != (self.config.host.clone(), self.config.port, self.config.password.clone(), self.config.poll_seconds, self.config.reconnect_seconds);
        let was = self.commands.borrow().is_some() || self.config.auto_connect;
        self.config = next;
        self.apply(hub, cx);
        if reconnect && (was || self.config.auto_connect) {
            self.connect(hub, cx);
        }
    }
}

#[cfg(test)]
mod tests {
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
}
