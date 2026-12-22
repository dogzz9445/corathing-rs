//! 소켓(TCP·UDP)과 시리얼 포트 데이터소스 (C# 판 `Sockets`, `SerialPorts`, 공통 `Links`).
//!
//! - 포인트: `connected` (참거짓, 바꿀 수 있음: 연결·끊기), `received` (마지막으로 받은 글자), `sent`, `status`,
//!   그리고 설정의 장치 포인트.
//! - 액션: `send` (value), `set` (point, value), `toggle` (point), `refresh` (장치 포인트의 query 를 지금 보냄).
//! - 연결은 스레드 두 개(읽기·쓰기)가 맡고, 받은 것은 채널로 화면 쪽 작업에 넘긴다.
//!   C# 판은 위젯이 보고 있을 때만 연결했지만 여기서는 `auto_connect` 면 처음부터 연결해 둔다.

use std::cell::RefCell;
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use corathing_sdk::corathing_core::link::{self, DevicePoint, DevicePoints, Format, Framer, LineEnding};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, CollectionInfo, ConfigField, DataSource, DataSourceFactory, FieldInfo, Hub, Item,
    PointInfo, Value, ValueKind, actions,
};
use corathing_sdk::net::{SerialPort, SerialSettings};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub const CONNECTED: &str = "connected";
pub const RECEIVED: &str = "received";
pub const SENT: &str = "sent";
pub const STATUS: &str = "status";
pub const SEND: &str = "send";
pub const RESERVED: [&str; 4] = [CONNECTED, RECEIVED, SENT, STATUS];
pub const POINTS: &str = "points";

fn arg<'a>(args: &'a Args, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

// ───────────────────────────── 장치 포인트 목록 고치기 (소켓·시리얼·HTTP 장치가 같이 씀) ─────────────────────────────

pub fn points_collection() -> CollectionInfo {
    CollectionInfo {
        id: POINTS.into(),
        name: "장치 포인트".into(),
        fields: link::POINT_FIELDS.iter().map(|(id, name, kind)| FieldInfo::new(id, name, *kind)).collect(),
        item_actions: vec![],
        editable: true,
    }
}

pub fn point_items(defs: &[DevicePoint]) -> Vec<Item> {
    defs.iter()
        .map(|d| Item {
            id: d.id.clone(),
            title: if d.name.is_empty() { d.id.clone() } else { d.name.clone() },
            subtitle: Some(d.describe()),
            fields: d.fields(),
            active: false,
        })
        .collect()
}

/// add / update / remove / duplicate 를 장치 포인트 목록에 한다. 다른 액션이면 None.
pub fn edit_points(defs: &mut Vec<DevicePoint>, action: &str, args: &Args) -> Option<Result<(), String>> {
    let collection = arg(args, actions::COLLECTION);
    let item = arg(args, actions::ITEM);
    let index = defs.iter().position(|d| d.id == item);
    let result = match action {
        actions::ADD if collection.is_empty() || collection == POINTS => {
            let id = link::next_point_id(defs.iter().map(|d| d.id.as_str()));
            let mut d = DevicePoint::new(&id);
            let mut fields = args.clone();
            fields.retain(|k, _| k != actions::COLLECTION && k != "text" && (k != "name" || args.get("name").is_some_and(|n| n != "새 항목")));
            fields.remove("id");
            d.apply_fields(&fields).map(|_| defs.push(d))
        }
        actions::UPDATE | actions::REMOVE | actions::DUPLICATE if index.is_none() => {
            if collection.is_empty() && item.is_empty() {
                return None;
            }
            Err(format!("장치 포인트 '{item}' 가 없어요"))
        }
        actions::UPDATE => {
            let i = index?;
            let mut d = defs[i].clone();
            let mut fields = args.clone();
            fields.remove(actions::ITEM);
            d.apply_fields(&fields).and_then(|_| {
                if defs.iter().enumerate().any(|(j, o)| j != i && o.id == d.id) || RESERVED.contains(&d.id.as_str()) {
                    Err(format!("포인트 id '{}' 는 이미 있어요", d.id))
                } else {
                    defs[i] = d;
                    Ok(())
                }
            })
        }
        actions::REMOVE => {
            defs.remove(index?);
            Ok(())
        }
        actions::DUPLICATE => {
            let mut d = defs[index?].clone();
            d.id = link::next_point_id(defs.iter().map(|d| d.id.as_str()));
            defs.push(d);
            Ok(())
        }
        _ => return None,
    };
    Some(result)
}

// ───────────────────────────── 연결 ─────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Transport {
    Tcp { host: String, port: u16 },
    Udp { host: String, port: u16, local_port: u16 },
    Serial(SerialSettingsKey),
}

/// SerialSettings 에 PartialEq 가 없어 비교용으로 따로 둔다.
#[derive(Debug, Clone, PartialEq)]
struct SerialSettingsKey {
    port: String,
    baud: u32,
    data_bits: u8,
    parity: String,
    stop_bits: u8,
    flow: String,
    dtr: bool,
    rts: bool,
}

impl Transport {
    fn describe(&self) -> String {
        match self {
            Transport::Tcp { host, port } => format!("TCP {host}:{port}"),
            Transport::Udp { host, port, .. } => format!("UDP {host}:{port}"),
            Transport::Serial(s) => format!("{} ({} bps)", s.port, s.baud),
        }
    }

    fn validate(&self) -> Option<String> {
        match self {
            Transport::Tcp { host, port } | Transport::Udp { host, port, .. } if host.trim().is_empty() || *port == 0 => {
                Some("주소와 포트를 정해 주세요".into())
            }
            Transport::Serial(s) if s.port.trim().is_empty() => Some("포트 이름을 정해 주세요 (예: COM3)".into()),
            _ => None,
        }
    }

    /// 스트림이면 줄 단위로 나눈다. UDP 는 받은 덩어리가 메시지 하나다.
    fn is_stream(&self) -> bool {
        !matches!(self, Transport::Udp { .. })
    }
}

/// 읽기·쓰기 양쪽.
enum Conn {
    Tcp(TcpStream),
    Udp(Arc<UdpSocket>),
    Serial(SerialPort),
}

impl Conn {
    fn open(t: &Transport, timeout: Duration) -> Result<(Conn, Conn), String> {
        let resolve = |host: &str, port: u16| {
            (host.trim(), port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or_else(|| format!("{host} 의 주소를 찾지 못했어요"))
        };
        match t {
            Transport::Tcp { host, port } => {
                let stream = TcpStream::connect_timeout(&resolve(host, *port)?, timeout).map_err(|e| e.to_string())?;
                stream.set_read_timeout(Some(Duration::from_millis(200))).ok();
                stream.set_nodelay(true).ok();
                let writer = stream.try_clone().map_err(|e| e.to_string())?;
                Ok((Conn::Tcp(stream), Conn::Tcp(writer)))
            }
            Transport::Udp { host, port, local_port } => {
                let socket = UdpSocket::bind(("0.0.0.0", *local_port)).map_err(|e| e.to_string())?;
                socket.connect(resolve(host, *port)?).map_err(|e| e.to_string())?;
                socket.set_read_timeout(Some(Duration::from_millis(200))).ok();
                let socket = Arc::new(socket);
                Ok((Conn::Udp(socket.clone()), Conn::Udp(socket)))
            }
            Transport::Serial(s) => {
                let port = SerialPort::open(&SerialSettings {
                    port: s.port.clone(),
                    baud: s.baud,
                    data_bits: s.data_bits,
                    parity: s.parity.clone(),
                    stop_bits: s.stop_bits,
                    flow: s.flow.clone(),
                    dtr: s.dtr,
                    rts: s.rts,
                })?;
                let writer = port.try_clone()?;
                Ok((Conn::Serial(port), Conn::Serial(writer)))
            }
        }
    }

    /// Ok(0) 은 잠깐 아무것도 없음. 닫혔으면 Err.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        use std::io::{ErrorKind, Read};
        let quiet = |e: &std::io::Error| matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted);
        match self {
            Conn::Tcp(s) => match s.read(buffer) {
                Ok(0) => Err("상대가 연결을 닫았어요".into()),
                Ok(n) => Ok(n),
                Err(e) if quiet(&e) => Ok(0),
                Err(e) => Err(e.to_string()),
            },
            Conn::Udp(s) => match s.recv(buffer) {
                Ok(n) => Ok(n),
                Err(e) if quiet(&e) => Ok(0),
                // 상대 포트가 닫혀 있으면 윈도우는 recv 에서 오류를 낸다. 연결이 끊긴 것은 아니다.
                Err(e) if e.kind() == ErrorKind::ConnectionReset || e.kind() == ErrorKind::ConnectionRefused => Ok(0),
                Err(e) => Err(e.to_string()),
            },
            Conn::Serial(p) => p.read(buffer),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        match self {
            Conn::Tcp(s) => s.write_all(bytes).map_err(|e| e.to_string()),
            Conn::Udp(s) => s.send(bytes).map(|_| ()).map_err(|e| e.to_string()),
            Conn::Serial(p) => p.write(bytes),
        }
    }

    fn shutdown(&self) {
        if let Conn::Tcp(s) = self {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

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

// ───────────────────────────── 설정 ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Common {
    #[serde(default)]
    format: Format,
    #[serde(default)]
    line_ending: LineEnding,
    #[serde(default = "yes")]
    auto_connect: bool,
    #[serde(default = "five")]
    reconnect_seconds: u64,
    #[serde(default = "five")]
    connect_timeout_seconds: u64,
    /// 장치 포인트 query 를 보내는 간격. 0 이면 보내지 않는다.
    #[serde(default)]
    poll_seconds: u64,
    #[serde(default = "fifty")]
    history: usize,
    #[serde(default)]
    points: Vec<DevicePoint>,
}

fn yes() -> bool {
    true
}
fn five() -> u64 {
    5
}
fn fifty() -> usize {
    50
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

fn common_fields() -> Vec<ConfigField> {
    vec![
        ConfigField::new("format", "주고받는 모양", ValueKind::Text).choices(FORMATS),
        ConfigField::new("line_ending", "줄 끝", ValueKind::Text).choices(ENDINGS),
        ConfigField::new("auto_connect", "처음부터 연결", ValueKind::Boolean),
        ConfigField::new("reconnect_seconds", "다시 연결 (초)", ValueKind::Number).hint("0 이면 다시 연결하지 않아요"),
        ConfigField::new("poll_seconds", "물어보는 간격 (초)", ValueKind::Number).hint("장치 포인트의 query, 0 이면 안 보냄"),
        ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number),
    ]
}

fn common_json() -> Json {
    serde_json::json!({ "format": "text", "line_ending": "lf", "auto_connect": true, "reconnect_seconds": 5, "poll_seconds": 0, "history": 50, "points": [] })
}

/// 설정 JSON 을 (연결, 공통 설정) 으로.
type Parse = fn(&Json) -> (Transport, Common, Json);

fn parse_socket(config: &Json) -> (Transport, Common, Json) {
    let c: SocketConfig = serde_json::from_value(config.clone()).unwrap_or_else(|_| serde_json::from_value(common_json()).map(|common| SocketConfig {
        protocol: Protocol::Tcp,
        host: String::new(),
        port: 0,
        local_port: 0,
        common,
    }).expect("기본 설정"));
    let t = match c.protocol {
        Protocol::Tcp => Transport::Tcp { host: c.host.clone(), port: c.port },
        Protocol::Udp => Transport::Udp { host: c.host.clone(), port: c.port, local_port: c.local_port },
    };
    let json = serde_json::to_value(&c).unwrap_or(Json::Null);
    (t, c.common, json)
}

fn parse_serial(config: &Json) -> (Transport, Common, Json) {
    let c: SerialConfig = serde_json::from_value(config.clone()).unwrap_or_else(|_| {
        serde_json::from_value(serde_json::json!({ "port": "" })).expect("기본 설정")
    });
    let t = Transport::Serial(SerialSettingsKey {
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

// ───────────────────────────── 데이터소스 ─────────────────────────────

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

fn publish_status(hub: &Entity<Hub>, connected: bool, status: &str, cx: &mut App) {
    let status = status.to_string();
    hub.update(cx, |hub, cx| {
        hub.state.status = (!connected).then(|| status.clone());
        hub.publish_all([(CONNECTED.to_string(), Value::Boolean(connected)), (STATUS.to_string(), Value::Text(status))], cx);
    });
}

impl LinkSource {
    fn new(parse: Parse, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Self {
        let (transport, common, config) = parse(config);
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
        publish_status(&hub, false, "연결 안 됨", cx);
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
        self.restart_poll(hub, cx);
    }

    fn connect(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.shared.borrow_mut().disconnect();
        self.shared.borrow_mut().wanted = true;
        if let Some(problem) = self.transport.validate() {
            publish_status(hub, false, &problem, cx);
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
                cx.update(|cx| publish_status(&hub_entity, false, &format!("{target} 에 연결하는 중"), cx));
                let t = transport.clone();
                let timeout = Duration::from_secs(common.connect_timeout_seconds.clamp(1, 60));
                let opened = cx.background_executor().spawn(async move { Conn::open(&t, timeout) }).await;
                match opened {
                    Err(e) => {
                        cx.update(|cx| publish_status(&hub_entity, false, &format!("{target}: {e}"), cx));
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
                        cx.update(|cx| publish_status(&hub_entity, true, &format!("{target} 에 연결됨"), cx));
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
                        cx.update(|cx| publish_status(&hub_entity, false, &format!("{target}: {reason}"), cx));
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
        publish_status(hub, false, "끊음", cx);
    }

    fn restart_poll(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        self.poll = None;
        let queries = self.devices.borrow().queries();
        if queries.is_empty() || self.common.poll_seconds == 0 {
            return;
        }
        let (shared, format, ending) = (self.shared.clone(), self.common.format, self.common.line_ending);
        let seconds = self.common.poll_seconds.clamp(1, 3600);
        let _ = hub;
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
        let Some(def) = self.devices.borrow().find(&point).cloned() else {
            let settable: Vec<String> =
                std::iter::once(CONNECTED.to_string()).chain(self.devices.borrow().definitions().filter(|d| !d.set.is_empty()).map(|d| d.id.clone())).collect();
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
        let (transport, common, config) = (self.parse)(config);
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
                publish_status(hub, false, "연결 안 됨", cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_device_points() {
        let mut defs = vec![];
        let add = corathing_sdk::live::args(&[(actions::COLLECTION, POINTS), ("name", "새 항목")]);
        edit_points(&mut defs, actions::ADD, &add).unwrap().unwrap();
        assert_eq!(defs[0].id, "point1");
        assert_eq!(defs[0].name, "");
        let up = corathing_sdk::live::args(&[(actions::ITEM, "point1"), ("id", "power"), ("set", "P {value}")]);
        edit_points(&mut defs, actions::UPDATE, &up).unwrap().unwrap();
        assert_eq!(defs[0].id, "power");
        let reserved = corathing_sdk::live::args(&[(actions::ITEM, "power"), ("id", "status")]);
        assert!(edit_points(&mut defs, actions::UPDATE, &reserved).unwrap().is_err());
        edit_points(&mut defs, actions::DUPLICATE, &corathing_sdk::live::args(&[(actions::ITEM, "power")])).unwrap().unwrap();
        assert_eq!(defs.len(), 2);
        assert!(edit_points(&mut defs, SEND, &Args::new()).is_none());
        assert!(edit_points(&mut defs, actions::SET, &Args::new()).is_none());
    }

    #[test]
    fn parses_configs() {
        let (t, c, _) = parse_socket(&serde_json::json!({ "protocol": "udp", "host": "h", "port": 9, "line_ending": "crlf" }));
        assert_eq!(t, Transport::Udp { host: "h".into(), port: 9, local_port: 0 });
        assert_eq!(c.line_ending, LineEnding::CrLf);
        assert!(c.auto_connect);
        let (t, _, _) = parse_serial(&serde_json::json!({ "port": "COM3" }));
        assert!(matches!(t, Transport::Serial(ref s) if s.baud == 9600 && s.port == "COM3"));
        assert!(Transport::Tcp { host: "".into(), port: 1 }.validate().is_some());
    }
}
