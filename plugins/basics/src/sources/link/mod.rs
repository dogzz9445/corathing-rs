//! 소켓(TCP·UDP)과 시리얼 포트 데이터소스 (C# 판 `Sockets`, `SerialPorts`, 공통 `Links`).
//!
//! - 포인트: `connected` (참거짓, 바꿀 수 있음: 연결·끊기), `received` (마지막으로 받은 글자), `sent`, `status`,
//!   그리고 설정의 장치 포인트.
//! - 액션: `send` (value), `set` (point, value), `toggle` (point), `refresh` (장치 포인트의 query 를 지금 보냄).
//! - 연결은 스레드 두 개(읽기·쓰기)가 맡고, 받은 것은 채널로 화면 쪽 작업에 넘긴다.
//!   C# 판은 위젯이 보고 있을 때만 연결했지만 여기서는 `auto_connect` 면 처음부터 연결해 둔다.

mod config;
mod transport;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use corathing_sdk::corathing_core::link::{self, DevicePoints, Format, Framer, LineEnding};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, ConfigField, DataSource, DataSourceFactory, Hub, PointInfo, Value, ValueKind, actions,
};
use gpui_kit::{App, Entity, Task};
use serde_json::Value as Json;

use self::config::{Common, Parse, common_fields, common_json, parse_serial, parse_socket};
use self::transport::{Conn, Transport};
use super::common::{CONNECTED, SEND, STATUS, arg, publish_connection};
use super::device_points::{POINTS, edit_points, point_items, points_collection, settable_value};

const RECEIVED: &str = "received";
const SENT: &str = "sent";
pub const RESERVED: [&str; 4] = [CONNECTED, RECEIVED, SENT, STATUS];

enum Event {
    Data(Vec<u8>),
    Lost(String),
}

/// 연결 하나의 지금 상태. 화면 쪽 스레드에서만 쓴다.
#[derive(Default)]
struct Shared {
    writer: Option<mpsc::Sender<Vec<u8>>>,
    stop: Option<Arc<AtomicBool>>,
    /// 사용자가 끊었으면 다시 연결하지 않는다.
    wanted: bool,
}

impl Shared {
    fn disconnect(&mut self) {
        self.writer = None;
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    fn connected(&self) -> bool {
        self.writer.is_some()
    }
}

pub struct SocketFactory;
pub struct SerialFactory;

impl DataSourceFactory for SocketFactory {
    fn key(&self) -> &'static str {
        "basics.socket"
    }
    fn display_name(&self) -> &'static str {
        "소켓 (TCP·UDP)"
    }
    fn description(&self) -> &'static str {
        "TCP·UDP 로 장치와 글자를 주고받아요. 받은 글자에서 장치 포인트 값을 읽어요."
    }
    fn default_name(&self) -> &'static str {
        "소켓"
    }
    fn default_config(&self) -> Json {
        let mut c = common_json();
        c["protocol"] = "tcp".into();
        c["host"] = "127.0.0.1".into();
        c["port"] = 5000.into();
        c["local_port"] = 0.into();
        c
    }
    fn config_fields(&self) -> Vec<ConfigField> {
        let mut f = vec![
            ConfigField::new("protocol", "방식", ValueKind::Text).choices(&["tcp", "udp"]),
            ConfigField::new("host", "주소", ValueKind::Text).hint("예: 192.168.0.20"),
            ConfigField::new("port", "포트", ValueKind::Number),
            ConfigField::new("local_port", "내 포트 (UDP)", ValueKind::Number).hint("0 이면 아무 포트"),
        ];
        f.extend(common_fields());
        f
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        Box::new(LinkSource::new(parse_socket, config, hub, cx))
    }
}

impl DataSourceFactory for SerialFactory {
    fn key(&self) -> &'static str {
        "basics.serial"
    }
    fn display_name(&self) -> &'static str {
        "시리얼 포트"
    }
    fn description(&self) -> &'static str {
        "COM 포트(시리얼)로 장치와 글자를 주고받아요. 받은 글자에서 장치 포인트 값을 읽어요."
    }
    fn default_name(&self) -> &'static str {
        "시리얼"
    }
    fn default_config(&self) -> Json {
        let mut c = common_json();
        c["port"] = corathing_sdk::net::serial_ports().into_iter().next().unwrap_or_default().into();
        c["baud"] = 9600.into();
        c["data_bits"] = 8.into();
        c["parity"] = "none".into();
        c["stop_bits"] = 1.into();
        c["flow"] = "none".into();
        c["dtr"] = false.into();
        c["rts"] = false.into();
        c
    }
    fn config_fields(&self) -> Vec<ConfigField> {
        let mut f = vec![
            ConfigField::new("port", "포트", ValueKind::Text).hint("예: COM3, /dev/ttyUSB0"),
            ConfigField::new("baud", "속도 (bps)", ValueKind::Number),
            ConfigField::new("data_bits", "데이터 비트", ValueKind::Number).hint("5 ~ 8"),
            ConfigField::new("parity", "패리티", ValueKind::Text).choices(&["none", "odd", "even"]),
            ConfigField::new("stop_bits", "정지 비트", ValueKind::Number).hint("1 또는 2"),
            ConfigField::new("flow", "흐름 제어", ValueKind::Text).choices(&["none", "software", "hardware"]),
            ConfigField::new("dtr", "DTR 켜기", ValueKind::Boolean),
            ConfigField::new("rts", "RTS 켜기", ValueKind::Boolean),
        ];
        f.extend(common_fields());
        f
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        Box::new(LinkSource::new(parse_serial, config, hub, cx))
    }
}

struct LinkSource {
    parse: Parse,
    config: Json,
    transport: Transport,
    common: Common,
    devices: Rc<RefCell<DevicePoints>>,
    shared: Rc<RefCell<Shared>>,
    task: Option<Task<()>>,
    poll: Option<Task<()>>,
}

fn base_points() -> Vec<PointInfo> {
    vec![
        PointInfo::new(CONNECTED, "연결됨", ValueKind::Boolean).writable(),
        PointInfo::new(RECEIVED, "받은 글자", ValueKind::Text),
        PointInfo::new(SENT, "보낸 글자", ValueKind::Text),
        PointInfo::new(STATUS, "상태", ValueKind::Text),
    ]
}

impl LinkSource {
    fn new(parse: Parse, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Self {
        let (transport, common, config) = parse(config, &Json::Null);
        let mut source = LinkSource {
            parse,
            config,
            transport,
            common,
            devices: Rc::new(RefCell::new(DevicePoints::default())),
            shared: Rc::new(RefCell::new(Shared { wanted: true, ..Default::default() })),
            task: None,
            poll: None,
        };
        source.apply_points(&hub, cx);
        publish_connection(&hub, false, "연결 안 됨", cx);
        if source.common.auto_connect {
            source.connect(&hub, cx);
        }
        source
    }

    fn apply_points(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let defs = if self.common.format == Format::Text { self.common.points.clone() } else { vec![] };
        let mut devices = DevicePoints::new(&defs, &RESERVED);
        if self.common.format != Format::Text && !self.common.points.is_empty() {
            devices.problems.push("장치 포인트는 '글자' 모양에서만 써요".into());
        }
        let mut points = base_points();
        points.extend(devices.points());
        let items = point_items(&self.common.points);
        let problems = devices.problems.clone();
        let history = self.common.history.clamp(2, 1000);
        hub.update(cx, |hub, cx| {
            hub.state.set_points(points);
            hub.state.set_history_capacity(history);
            hub.state.set_collections(vec![points_collection()]);
            hub.state.set_items(POINTS, items);
            if !problems.is_empty() {
                hub.state.status = Some(problems.join(" / "));
            }
            cx.notify();
        });
        *self.devices.borrow_mut() = devices;
        self.restart_poll(cx);
    }

    fn connect(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.shared.borrow_mut().disconnect();
        self.shared.borrow_mut().wanted = true;
        if let Some(problem) = self.transport.validate() {
            publish_connection(hub, false, &problem, cx);
            self.task = None;
            return;
        }
        let transport = self.transport.clone();
        let common = self.common.clone();
        let shared = self.shared.clone();
        let devices = self.devices.clone();
        let hub_entity = hub.clone();
        let task = cx.spawn(async move |cx| {
            loop {
                let target = transport.describe();
                if hub_entity.downgrade().update(cx, |_, _| ()).is_err() {
                    return;
                }
                cx.update(|cx| publish_connection(&hub_entity, false, &format!("{target} 에 연결하는 중"), cx));
                let t = transport.clone();
                let timeout = Duration::from_secs(common.connect_timeout_seconds.clamp(1, 60));
                let opened = cx.background_executor().spawn(async move { Conn::open(&t, timeout) }).await;
                match opened {
                    Err(e) => {
                        cx.update(|cx| publish_connection(&hub_entity, false, &format!("{target}: {e}"), cx));
                    }
                    Ok((mut reader, mut writer)) => {
                        let stop = Arc::new(AtomicBool::new(false));
                        let (events_tx, events) = async_channel::unbounded::<Event>();
                        let (write_tx, write_rx) = mpsc::channel::<Vec<u8>>();
                        let read_stop = stop.clone();
                        let read_events = events_tx.clone();
                        std::thread::spawn(move || {
                            let mut buffer = vec![0u8; 4096];
                            while !read_stop.load(Ordering::Relaxed) {
                                match reader.read(&mut buffer) {
                                    Ok(0) => {}
                                    Ok(n) => {
                                        if read_events.send_blocking(Event::Data(buffer[..n].to_vec())).is_err() {
                                            break;
                                        }
                                    }
                                    Err(e) => {
                                        let _ = read_events.send_blocking(Event::Lost(e));
                                        break;
                                    }
                                }
                            }
                            reader.shutdown();
                        });
                        std::thread::spawn(move || {
                            while let Ok(bytes) = write_rx.recv() {
                                if let Err(e) = writer.write(&bytes) {
                                    let _ = events_tx.send_blocking(Event::Lost(e));
                                    break;
                                }
                            }
                            writer.shutdown();
                        });
                        {
                            let mut s = shared.borrow_mut();
                            s.writer = Some(write_tx);
                            s.stop = Some(stop);
                        }
                        cx.update(|cx| publish_connection(&hub_entity, true, &format!("{target} 에 연결됨"), cx));
                        let ending = if transport.is_stream() && common.format == Format::Text { common.line_ending } else { LineEnding::None };
                        let mut framer = Framer::new(ending);
                        let reason = loop {
                            match events.recv().await {
                                Ok(Event::Data(bytes)) => {
                                    let mut updates = Vec::new();
                                    for message in framer.push(&bytes) {
                                        let text = link::decode(&message, common.format);
                                        updates.extend(devices.borrow().read(&text));
                                        updates.insert(0, (RECEIVED.to_string(), Value::Text(text)));
                                    }
                                    if !updates.is_empty() && hub_entity.downgrade().update(cx, |hub, cx| hub.publish_all(updates, cx)).is_err() {
                                        return;
                                    }
                                }
                                Ok(Event::Lost(e)) => break e,
                                Err(_) => break "연결이 끊겼어요".to_string(),
                            }
                        };
                        shared.borrow_mut().disconnect();
                        cx.update(|cx| publish_connection(&hub_entity, false, &format!("{target}: {reason}"), cx));
                    }
                }
                if !shared.borrow().wanted || common.reconnect_seconds == 0 {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(common.reconnect_seconds.clamp(1, 3600))).await;
                if !shared.borrow().wanted {
                    return;
                }
            }
        });
        self.task = Some(task);
    }

    fn disconnect(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        {
            let mut s = self.shared.borrow_mut();
            s.wanted = false;
            s.disconnect();
        }
        self.task = None;
        publish_connection(hub, false, "끊음", cx);
    }

    fn restart_poll(&mut self, cx: &mut App) {
        self.poll = None;
        let queries = self.devices.borrow().queries();
        if queries.is_empty() || self.common.poll_seconds == 0 {
            return;
        }
        let (shared, format, ending) = (self.shared.clone(), self.common.format, self.common.line_ending);
        let seconds = self.common.poll_seconds.clamp(1, 3600);
        self.poll = Some(cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                if let Some(writer) = shared.borrow().writer.clone() {
                    for q in &queries {
                        if let Ok(bytes) = link::encode(q, format, ending) {
                            let _ = writer.send(bytes);
                        }
                    }
                }
            }
        }));
    }

    fn send_text(&self, text: &str, publish: bool, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let bytes = match link::encode(text, self.common.format, self.common.line_ending) {
            Ok(b) => b,
            Err(e) => return ActionResult::fail(e),
        };
        let Some(writer) = self.shared.borrow().writer.clone() else {
            return ActionResult::fail(format!("{} 에 연결되어 있지 않아요", self.transport.describe()));
        };
        let n = bytes.len();
        if writer.send(bytes).is_err() {
            return ActionResult::fail("연결이 끊겼어요");
        }
        if publish {
            let text = text.to_string();
            hub.update(cx, |hub, cx| hub.publish_all([(SENT.to_string(), Value::Text(text))], cx));
        }
        ActionResult::ok_with(format!("{n} 바이트 보냄"))
    }

    fn set_point(&mut self, toggle: bool, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let point = arg(args, actions::POINT).trim().to_string();
        if point == CONNECTED {
            let wanted = if toggle {
                !self.shared.borrow().connected()
            } else {
                match link::parse_bool(arg(args, actions::VALUE)) {
                    Some(b) => b,
                    None => return ActionResult::fail(format!("'{}' 는 참거짓이 아니에요", arg(args, actions::VALUE))),
                }
            };
            if wanted {
                self.connect(hub, cx);
                return ActionResult::ok_with("연결하는 중");
            }
            self.disconnect(hub, cx);
            return ActionResult::ok_with("끊었어요");
        }
        let (def, value_text) = match settable_value(&self.devices.borrow(), &[CONNECTED], &point, toggle, args, hub, cx) {
            Ok(found) => found,
            Err(e) => return ActionResult::fail(e),
        };
        let (message, value) = match def.format_set(&value_text) {
            Ok(r) => r,
            Err(e) => return ActionResult::fail(e),
        };
        let result = self.send_text(&message, true, hub, cx);
        if !result.ok {
            return result;
        }
        if def.read.is_empty() {
            hub.update(cx, |hub, cx| hub.publish_all([(point.clone(), value)], cx));
        } else if !def.query.is_empty() {
            self.send_text(&def.query, false, hub, cx);
        }
        ActionResult::ok_with(format!("{point}: {message}"))
    }
}

impl DataSource for LinkSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(SEND, "보내기", &[actions::VALUE]),
            ActionInfo::new(actions::SET, "값 바꾸기", &[actions::POINT, actions::VALUE]),
            ActionInfo::new(actions::TOGGLE, "뒤집기", &[actions::POINT]),
            ActionInfo::new(actions::REFRESH, "지금 물어보기", &[]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if let Some(result) = edit_points(&mut self.common.points, action, args) {
            return match result {
                Ok(()) => {
                    self.config["points"] = serde_json::to_value(&self.common.points).unwrap_or(Json::Null);
                    self.apply_points(hub, cx);
                    ActionResult::ok()
                }
                Err(e) => ActionResult::fail(e),
            };
        }
        match action {
            SEND => self.send_text(arg(args, actions::VALUE), true, hub, cx),
            actions::SET => self.set_point(false, args, hub, cx),
            actions::TOGGLE => self.set_point(true, args, hub, cx),
            actions::REFRESH => {
                let queries = self.devices.borrow().queries();
                if queries.is_empty() {
                    return ActionResult::ok_with("query 가 있는 장치 포인트가 없어요");
                }
                for q in &queries {
                    let r = self.send_text(q, false, hub, cx);
                    if !r.ok {
                        return r;
                    }
                }
                ActionResult::ok_with(format!("물음 {}개를 보냈어요", queries.len()))
            }
            _ => ActionResult::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        Some(self.config.clone())
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        let (transport, common, config) = (self.parse)(config, &self.config);
        let reconnect = transport != self.transport
            || common.format != self.common.format
            || common.line_ending != self.common.line_ending
            || common.connect_timeout_seconds != self.common.connect_timeout_seconds
            || common.reconnect_seconds != self.common.reconnect_seconds
            || (common.auto_connect && !self.common.auto_connect && !self.shared.borrow().connected());
        self.transport = transport;
        self.common = common;
        self.config = config;
        self.apply_points(hub, cx);
        if reconnect {
            if self.shared.borrow().connected() || self.common.auto_connect {
                self.connect(hub, cx);
            } else {
                self.disconnect(hub, cx);
                publish_connection(hub, false, "연결 안 됨", cx);
            }
        }
    }
}
