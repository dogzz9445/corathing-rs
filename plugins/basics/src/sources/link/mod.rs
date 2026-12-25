//! 소켓(TCP·UDP)과 시리얼 포트 데이터소스 (C# 판 `Sockets`, `SerialPorts`, 공통 `Links`).
//!
//! - 포인트: `connected` (참거짓, 바꿀 수 있음: 연결·끊기), `received` (마지막으로 받은 글자), `sent`, `status`,
//!   그리고 설정의 장치 포인트.
//! - 액션: `send` (value), `set` (point, value), `toggle` (point), `refresh` (장치 포인트의 query 를 지금 보냄).
//! - 연결은 스레드 두 개(읽기·쓰기)가 맡고, 받은 것은 번호를 붙여 [`Source::received`] 로 보낸다. 끊은 연결이 늦게 보낸 것은 번호로 가려낸다.
//!   C# 판은 위젯이 보고 있을 때만 연결했지만 여기서는 `auto_connect` 면 처음부터 연결해 둔다.

mod config;
mod transport;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use corathing_sdk::corathing_core::link::{self, DevicePoints, Format, Framer, LineEnding};
use corathing_sdk::{Choice, Field};
use corathing_sdk::corathing_runtime::{Cx, Job, Message, Outbox, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, CONNECTED, DataSourceFactory, Vetted, Link, PointInfo, STATUS, Value, ValueKind, actions};
use serde_json::Value as Json;

use self::config::{Common, SerialConfig, SocketConfig, Parse, common_fields, common_json, parse_serial, parse_socket};
use self::transport::{Conn, Transport};
use super::common::{SEND, arg, fresh_for, link_down, link_up, strict_config, unless};
use super::device_points::{POINTS, edit_points, point_items, points_collection, settable_value};

const RECEIVED: &str = "received";
const SENT: &str = "sent";
const RESERVED: [&str; 4] = [CONNECTED, RECEIVED, SENT, STATUS];

/// 여는 일, 읽는 일, 쓰는 일과 알람의 이름.
const OPEN: &str = "open";
const READ: &str = "read";
const WRITE: &str = "write";
const RECONNECT: &str = "reconnect";
const POLL: &str = "poll";

/// 연결에서 오는 소식.
enum Event {
    Opened(Result<(Conn, Conn), String>),
    Data(Vec<u8>),
    Lost(String),
}

/// 열려 있는 연결 하나. 버리면 두 스레드가 모두 끝난다.
struct Open {
    writer: mpsc::Sender<Vec<u8>>,
    stop: Arc<AtomicBool>,
    framer: Framer,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_all(mut reader: Conn, stop: &AtomicBool, number: u64, outbox: &Outbox) -> String {
    let mut buffer = vec![0u8; 4096];
    let reason = loop {
        if stop.load(Ordering::Relaxed) {
            break "끊음".to_string();
        }
        match reader.read(&mut buffer) {
            Ok(0) => {}
            Ok(n) => {
                outbox.send((number, Event::Data(buffer[..n].to_vec())));
            }
            Err(e) => break e,
        }
    };
    reader.shutdown();
    reason
}

/// 보낼 것이 더 없으면(연결을 버렸으면) 끝난다.
fn write_all(mut writer: Conn, waiting: &mpsc::Receiver<Vec<u8>>) -> String {
    let problem = waiting.iter().find_map(|bytes| writer.write(&bytes).err());
    writer.shutdown();
    problem.unwrap_or_else(|| "끊음".into())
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
    fn config_fields(&self) -> Vec<Field> {
        let mut f = vec![
            Field::choice_of("protocol", "방식", &["tcp", "udp"]),
            Field::text("host", "주소").hint("예: 192.168.0.20"),
            Field::number("port", "포트").range(0.0, 65535.0),
            Field::number("local_port", "내 포트 (UDP)").range(0.0, 65535.0).hint("0 이면 아무 포트"),
        ];
        f.extend(common_fields());
        f
    }
    fn example(&self) -> Json {
        let mut c = self.default_config();
        c["host"] = "192.168.0.20".into();
        c["points"] = example_points();
        c
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        vet_points(strict_config::<SocketConfig>(config)?, |c| &c.common)
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(LinkSource::new(parse_socket, config))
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
    fn config_fields(&self) -> Vec<Field> {
        let mut f = vec![
            Field::text("port", "포트").hint("예: COM3, /dev/ttyUSB0"),
            Field::number("baud", "속도 (bps)"),
            Field::number("data_bits", "데이터 비트").hint("5 ~ 8"),
            Field::choice_of("parity", "패리티", &["none", "odd", "even"]),
            Field::number("stop_bits", "정지 비트").hint("1 또는 2"),
            Field::choice_of("flow", "흐름 제어", &["none", "software", "hardware"]),
            Field::boolean("dtr", "DTR 켜기"),
            Field::boolean("rts", "RTS 켜기"),
        ];
        f.extend(common_fields());
        f
    }
    fn suggestions(&self, field: &str) -> Option<Vec<Choice>> {
        (field == "port").then(corathing_sdk::net::serial_port_choices)
    }
    fn example(&self) -> Json {
        let mut c = self.default_config();
        c["port"] = "COM3".into();
        c["points"] = example_points();
        c
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        vet_points(strict_config::<SerialConfig>(config)?, |c| &c.common)
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(LinkSource::new(parse_serial, config))
    }
}

fn example_points() -> Json {
    serde_json::json!([
        { "id": "relay", "name": "릴레이", "kind": "boolean", "set": "RELAY={value}", "query": "RELAY?", "read": "RELAY=([01])", "on": "1", "off": "0" },
        { "id": "temp", "name": "온도", "kind": "number", "unit": "°C", "query": "TEMP?", "read": "TEMP=([0-9.]+)" },
    ])
}

fn vet_points<T>((config, vetted): (T, Vetted), common: impl Fn(&T) -> &Common) -> Result<Vetted, Vec<String>> {
    let common = common(&config);
    let mut problems: Vec<String> = DevicePoints::new(&common.points, &RESERVED).problems.iter().map(|p| format!("{POINTS}: {p}")).collect();
    if common.format != Format::Text && !common.points.is_empty() {
        problems.push(format!("{POINTS}: 장치 포인트는 '글자' 모양에서만 써요"));
    }
    unless(problems, vetted.points(RESERVED.map(String::from).into_iter().chain(common.points.iter().map(|p| p.id.clone()))))
}

struct LinkSource {
    parse: Parse,
    config: Json,
    transport: Transport,
    common: Common,
    devices: DevicePoints,
    open: Option<Open>,
    /// 몇 번째 연결인가. 앞의 연결이 늦게 보낸 소식을 가려낸다.
    number: u64,
    /// 사용자가 끊었으면 다시 연결하지 않는다.
    wanted: bool,
    /// 첫 번째 연결의 결과를 기다리는 일.
    job: Option<Job>,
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
    fn new(parse: Parse, config: &Json) -> Self {
        let (transport, common, config) = parse(config, &Json::Null);
        LinkSource { parse, config, transport, common, devices: DevicePoints::default(), open: None, number: 0, wanted: true, job: None }
    }

    fn apply_points(&mut self, cx: &mut Cx) {
        let defs = if self.common.format == Format::Text { self.common.points.clone() } else { vec![] };
        let mut devices = DevicePoints::new(&defs, &RESERVED);
        if self.common.format != Format::Text && !self.common.points.is_empty() {
            devices.problems.push("장치 포인트는 '글자' 모양에서만 써요".into());
        }
        let mut points = base_points();
        points.extend(devices.points(fresh_for(self.common.poll_seconds, 0)));
        let state = cx.state_mut();
        state.set_points(points);
        state.set_history_capacity(self.common.history.clamp(2, 1000));
        state.set_collections(vec![points_collection()]);
        state.set_items(POINTS, point_items(&self.common.points));
        state.status = (!devices.problems.is_empty()).then(|| devices.problems.join(" / "));
        self.devices = devices;
        self.restart_poll(cx);
    }

    /// 지금 연결과 하던 연결을 그만둔다.
    fn close(&mut self, cx: &mut Cx) {
        self.open = None;
        self.number += 1;
        for work in [OPEN, READ, WRITE] {
            cx.cancel_work(work);
        }
        cx.cancel_timer(RECONNECT);
    }

    /// `job` 은 첫 번째 연결의 결과를 기다리는 일.
    fn connect(&mut self, job: Option<Job>, cx: &mut Cx) {
        self.close(cx);
        self.wanted = true;
        self.job = job;
        if let Some(problem) = self.transport.validate() {
            if let Some(job) = self.job.take() {
                job.fail(problem.clone(), cx);
            }
            cx.set_link(link_down(problem));
            return;
        }
        self.try_open(cx);
    }

    fn try_open(&self, cx: &mut Cx) {
        cx.set_link(Link::Connecting { note: format!("{} 에 연결하는 중", self.transport.describe()) });
        let (transport, number) = (self.transport.clone(), self.number);
        let timeout = Duration::from_secs(self.common.connect_timeout_seconds.clamp(1, 60));
        cx.work(OPEN, move || (number, Event::Opened(Conn::open(&transport, timeout))));
    }

    fn opened(&mut self, reader: Conn, writer: Conn, cx: &mut Cx) {
        let (stop, number, outbox) = (Arc::new(AtomicBool::new(false)), self.number, cx.outbox());
        let (tx, rx) = mpsc::channel();
        let reading = stop.clone();
        cx.work(READ, move || (number, Event::Lost(read_all(reader, &reading, number, &outbox))));
        cx.work(WRITE, move || (number, Event::Lost(write_all(writer, &rx))));
        let ending = if self.transport.is_stream() && self.common.format == Format::Text { self.common.line_ending } else { LineEnding::None };
        self.open = Some(Open { writer: tx, stop, framer: Framer::new(ending) });
        cx.set_link(link_up(format!("{} 에 연결됨", self.transport.describe())));
        if let Some(job) = self.job.take() {
            job.done("연결했어요", cx);
        }
    }

    fn take_in(&mut self, bytes: &[u8], cx: &mut Cx) {
        let Some(open) = &mut self.open else { return };
        let mut updates = Vec::new();
        for message in open.framer.push(bytes) {
            let text = link::decode(&message, self.common.format);
            let read = self.devices.read(&text);
            updates.push((RECEIVED.to_string(), Ok(Value::Text(text))));
            updates.extend(read);
        }
        cx.publish_results(updates);
    }

    /// 연결하지 못했거나 끊겼다. 다시 연결하기로 했으면 쉬었다가 한다.
    fn lost(&mut self, reason: String, cx: &mut Cx) {
        self.close(cx);
        cx.set_link(link_down(format!("{}: {reason}", self.transport.describe())));
        if let Some(job) = self.job.take() {
            job.fail(reason, cx);
        }
        if self.wanted && self.common.reconnect_seconds > 0 {
            cx.after(Duration::from_secs(self.common.reconnect_seconds.clamp(1, 3600)), RECONNECT);
        }
    }

    fn disconnect(&mut self, cx: &mut Cx) {
        self.close(cx);
        self.wanted = false;
        self.job = None;
        cx.set_link(link_down("끊음"));
    }

    fn restart_poll(&self, cx: &mut Cx) {
        cx.cancel_timer(POLL);
        if self.common.poll_seconds > 0 && !self.devices.queries().is_empty() {
            cx.after(Duration::from_secs(self.common.poll_seconds.clamp(1, 3600)), POLL);
        }
    }

    /// 보내고 바이트 수를 돌려준다.
    fn send_text(&self, text: &str) -> Result<usize, String> {
        let bytes = link::encode(text, self.common.format, self.common.line_ending)?;
        let open = self.open.as_ref().ok_or_else(|| format!("{} 에 연결되어 있지 않아요", self.transport.describe()))?;
        let n = bytes.len();
        open.writer.send(bytes).map_err(|_| "연결이 끊겼어요")?;
        Ok(n)
    }

    fn set_connected(&mut self, toggle: bool, args: &Args, cx: &mut Cx) -> Reply {
        let wanted = if toggle {
            self.open.is_none()
        } else {
            let value = arg(args, actions::VALUE);
            match link::parse_bool(&value) {
                Some(b) => b,
                None => return Reply::fail(format!("'{value}' 는 참거짓이 아니에요")),
            }
        };
        if wanted {
            let job = cx.start_job("연결하는 중");
            self.connect(Some(job), cx);
            return Reply::Started;
        }
        self.disconnect(cx);
        Reply::done_with("끊었어요")
    }

    fn set_point(&mut self, point: &str, toggle: bool, args: &Args, cx: &mut Cx) -> Result<Option<String>, String> {
        let (def, value_text) = settable_value(&self.devices, &[CONNECTED], point, toggle, args, cx.state())?;
        let (message, value) = def.format_set(&value_text)?;
        self.send_text(&message)?;
        cx.publish(SENT, Value::Text(message.clone()));
        if def.read.is_empty() {
            cx.publish(point, value);
        } else if !def.query.is_empty() {
            let _ = self.send_text(&def.query);
        }
        Ok(Some(format!("{point}: {message}")))
    }
}

impl Source for LinkSource {
    fn start(&mut self, cx: &mut Cx) {
        self.apply_points(cx);
        cx.set_link(link_down("연결 안 됨"));
        if self.common.auto_connect {
            self.connect(None, cx);
        }
    }

    fn timer(&mut self, name: &str, cx: &mut Cx) {
        match name {
            RECONNECT => self.try_open(cx),
            _ => {
                if self.open.is_some() {
                    for q in self.devices.queries() {
                        let _ = self.send_text(&q);
                    }
                }
                self.restart_poll(cx);
            }
        }
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        let Ok(message) = message.downcast::<(u64, Event)>() else { return };
        let (number, event) = *message;
        if number != self.number {
            return;
        }
        match event {
            Event::Opened(Ok((reader, writer))) => self.opened(reader, writer, cx),
            Event::Opened(Err(reason)) | Event::Lost(reason) => self.lost(reason, cx),
            Event::Data(bytes) => self.take_in(&bytes, cx),
        }
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(SEND, "보내기", vec![Field::text(actions::VALUE, "보낼 글자")]),
            ActionInfo::set("값 바꾸기"),
            ActionInfo::toggle("뒤집기"),
            ActionInfo::new(actions::REFRESH, "지금 물어보기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        if let Some(result) = edit_points(&mut self.common.points, &RESERVED, action, args) {
            if result.is_ok() {
                self.config["points"] = serde_json::to_value(&self.common.points).unwrap_or(Json::Null);
                self.apply_points(cx);
            }
            return result.map(|()| None).into();
        }
        match action {
            SEND => {
                let text = arg(args, actions::VALUE);
                let sent = self.send_text(&text);
                if sent.is_ok() {
                    cx.publish(SENT, Value::Text(text));
                }
                sent.map(|n| Some(format!("{n} 바이트 보냄"))).into()
            }
            actions::SET | actions::TOGGLE => {
                let (point, toggle) = (arg(args, actions::POINT).trim().to_string(), action == actions::TOGGLE);
                if point == CONNECTED {
                    return self.set_connected(toggle, args, cx);
                }
                self.set_point(&point, toggle, args, cx).into()
            }
            actions::REFRESH => {
                let queries = self.devices.queries();
                if queries.is_empty() {
                    return Reply::done_with("query 가 있는 장치 포인트가 없어요");
                }
                match queries.iter().try_for_each(|q| self.send_text(q).map(drop)) {
                    Ok(()) => Reply::done_with(format!("물음 {}개를 보냈어요", queries.len())),
                    Err(e) => Reply::Failed(e),
                }
            }
            _ => Reply::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        Some(self.config.clone())
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        let (transport, common, config) = (self.parse)(config, &self.config);
        let reconnect = transport != self.transport
            || common.format != self.common.format
            || common.line_ending != self.common.line_ending
            || common.connect_timeout_seconds != self.common.connect_timeout_seconds
            || common.reconnect_seconds != self.common.reconnect_seconds
            || (common.auto_connect && !self.common.auto_connect && self.open.is_none());
        self.transport = transport;
        self.common = common;
        self.config = config;
        self.apply_points(cx);
        if reconnect {
            if self.open.is_some() || self.common.auto_connect {
                self.connect(None, cx);
            } else {
                self.disconnect(cx);
                cx.set_link(link_down("연결 안 됨"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream, UdpSocket};
    use std::time::Instant;

    use corathing_sdk::corathing_runtime::Status;
    use serde_json::json;

    use super::super::bench::{Bench, failed};
    use super::*;

    const DONE: Status = Status::Done(None);

    /// 줄 단위로 이야기하는 장치와 이은 데이터소스. 전원은 다시 물어 확인하고, 밝기는 보낸 값을 믿는다.
    fn device(more: Json) -> (TcpListener, Bench) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = json!({ "host": "127.0.0.1", "port": listener.local_addr().unwrap().port(), "points": [
            { "id": "power", "name": "전원", "kind": "boolean", "set": "PWR {value}", "query": "PWR?", "read": r"PWR=(\w+)", "on": "ON", "off": "OFF" },
            { "id": "level", "name": "밝기", "kind": "number", "set": "LEVEL {value}" },
        ] });
        for (key, value) in more.as_object().unwrap() {
            config[key] = value.clone();
        }
        (listener, Bench::new(SocketFactory, config))
    }

    /// 장치 쪽 끝.
    struct Line(BufReader<TcpStream>);

    impl Line {
        fn accept(listener: &TcpListener) -> Self {
            listener.set_nonblocking(true).unwrap();
            let begin = Instant::now();
            let stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) => assert!(begin.elapsed() < Duration::from_secs(20), "연결해 오지 않는다: {e}"),
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            Line(BufReader::new(stream))
        }
        fn say(&mut self, text: &str) {
            self.0.get_mut().write_all(text.as_bytes()).unwrap();
        }
        /// 한 줄을 읽는다. 끊겼으면 빈 글자.
        fn hear(&mut self) -> String {
            let mut line = String::new();
            let _ = self.0.read_line(&mut line);
            line.trim().to_string()
        }
    }

    fn on(value: bool) -> Option<Value> {
        Some(Value::Boolean(value))
    }

    #[test]
    fn a_device_is_changed_and_asked_over_a_socket() {
        let (listener, mut b) = device(json!({ "poll_seconds": 3 }));
        let mut line = Line::accept(&listener);
        b.wait(|b| b.value(CONNECTED) == on(true));
        // 한 줄이 나뉘어 와도 하나로 읽는다.
        line.say("PWR=");
        line.say("OFF\n");
        b.wait(|b| b.value("power").is_some());
        assert_eq!((b.value("power"), b.text(RECEIVED)), (on(false), "PWR=OFF".into()));

        assert_eq!(b.run(actions::TOGGLE, &[("point", "power")]), Status::Done(Some("power: PWR ON".into())));
        assert_eq!((line.hear(), line.hear()), ("PWR ON".into(), "PWR?".into()));
        assert_eq!((b.value("power"), b.text(SENT)), (on(false), "PWR ON".into()), "답이 올 때까지는 바뀌지 않는다");
        line.say("PWR=ON\n");
        b.wait(|b| b.value("power") == on(true));
        assert_eq!(b.run(actions::SET, &[("point", "level"), ("value", "7")]), Status::Done(Some("level: LEVEL 7".into())));
        assert_eq!((line.hear(), b.value("level")), ("LEVEL 7".into(), Some(Value::Number(7.0))));
        assert_eq!(b.run(SEND, &[("value", "안녕")]), Status::Done(Some("7 바이트 보냄".into())));
        assert_eq!(line.hear(), "안녕");

        assert_eq!(b.run(actions::REFRESH, &[]), Status::Done(Some("물음 1개를 보냈어요".into())));
        assert_eq!(line.hear(), "PWR?");
        b.pass(3);
        b.pass(3);
        assert_eq!((line.hear(), line.hear()), ("PWR?".into(), "PWR?".into()));

        // 묻는 말만 고치면 연결은 그대로다.
        assert_eq!(b.run(actions::UPDATE, &[("item", "power"), ("query", "STATE?")]), DONE);
        assert_eq!(b.config()["points"][0]["query"], "STATE?");
        b.pass(3);
        assert_eq!((line.hear(), b.value(CONNECTED)), ("STATE?".into(), on(true)));
    }

    #[test]
    fn many_lines_at_once_leave_the_last_one() {
        let (listener, mut b) = device(json!({}));
        let mut line = Line::accept(&listener);
        b.wait(|b| b.value(CONNECTED) == on(true));
        line.say("PWR=ON\nTEMP=21\nPWR=OFF\nREADY\n");
        b.wait(|b| b.value("power") == on(false));
        assert_eq!(b.text(RECEIVED), "READY");
    }

    #[test]
    fn a_lost_device_is_connected_again() {
        let (listener, mut b) = device(json!({ "reconnect_seconds": 5 }));
        let mut line = Line::accept(&listener);
        line.say("PWR=ON\n");
        b.wait(|b| b.value("power").is_some());
        drop(line);
        b.wait(|b| b.value(CONNECTED) == on(false));
        assert_eq!((b.value("power"), b.stale("power")), (on(true), true));
        assert!(b.text(STATUS).contains("TCP 127.0.0.1:"), "{}", b.text(STATUS));
        assert!(failed(b.run(SEND, &[("value", "x")])).contains("연결되어 있지 않아요"));

        b.pass(4);
        assert_eq!(b.value(CONNECTED), on(false));
        b.pass(1);
        let mut line = Line::accept(&listener);
        line.say("PWR=OFF\n");
        b.wait(|b| b.value("power") == on(false));
        assert_eq!((b.value(CONNECTED), b.stale("power")), (on(true), false));

        // 다시 연결하기를 기다리는 동안 끊으라고 하면 그만둔다.
        drop(line);
        b.wait(|b| b.value(CONNECTED) == on(false));
        b.run(actions::SET, &[("point", CONNECTED), ("value", "false")]);
        b.pass(60);
        assert_eq!((b.text(STATUS), b.0.next_timer()), ("끊음".into(), None));
    }

    #[test]
    fn a_removed_source_lets_go_of_its_port() {
        let device = UdpSocket::bind("127.0.0.1:0").unwrap();
        device.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let (_, mut b) = self::device(json!({ "protocol": "udp", "port": device.local_addr().unwrap().port() }));
        b.wait(|b| b.value(CONNECTED) == on(true));
        assert_eq!(b.run(actions::REFRESH, &[]), Status::Done(Some("물음 1개를 보냈어요".into())));
        let mut buffer = [0; 64];
        let (n, port) = device.recv_from(&mut buffer).map(|(n, from)| (n, from.port())).unwrap();
        assert_eq!(&buffer[..n], b"PWR?\n");
        device.send_to(b"PWR=ON", ("127.0.0.1", port)).unwrap();
        b.wait(|b| b.value("power") == on(true));
        assert!(UdpSocket::bind(("0.0.0.0", port)).is_err());
        b.0.remove("ds1");
        let begin = Instant::now();
        while UdpSocket::bind(("0.0.0.0", port)).is_err() {
            assert!(begin.elapsed() < Duration::from_secs(20), "스레드가 남아 있다");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn it_connects_and_hangs_up_when_told_to() {
        let (listener, mut b) = device(json!({ "auto_connect": false }));
        assert_eq!((b.value(CONNECTED), b.text(STATUS)), (on(false), "연결 안 됨".into()));
        assert_eq!(b.finish(actions::TOGGLE, &[("point", CONNECTED)]), Status::Done(Some("연결했어요".into())));
        let mut line = Line::accept(&listener);
        assert_eq!(b.run(actions::SET, &[("point", CONNECTED), ("value", "false")]), Status::Done(Some("끊었어요".into())));
        assert_eq!(line.hear(), "", "장치 쪽에서도 끊긴다");
        b.pass(60);
        assert_eq!((b.value(CONNECTED), b.text(STATUS)), (on(false), "끊음".into()), "사용자가 끊었으면 다시 연결하지 않는다");

        // 다시 연결하면 앞의 연결은 버리고, 새 연결의 말만 듣는다.
        b.finish(actions::SET, &[("point", CONNECTED), ("value", "true")]);
        let mut old = Line::accept(&listener);
        b.finish(actions::SET, &[("point", CONNECTED), ("value", "true")]);
        let mut new = Line::accept(&listener);
        assert_eq!(old.hear(), "");
        new.say("PWR=ON\n");
        b.wait(|b| b.value("power") == on(true));
        assert_eq!(b.value(CONNECTED), on(true));

        // 지우면 스레드가 끝나고 연결도 닫힌다.
        let begin = Instant::now();
        b.0.remove("ds1");
        assert_eq!(new.hear(), "");
        assert!(begin.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_connection_that_fails_says_why() {
        // 아무도 듣지 않는 포트. 방금 닫은 포트는 다른 테스트가 가져갈 수 있어서 쓰지 않는다.
        let (_, mut b) = device(json!({ "port": 1, "auto_connect": false, "reconnect_seconds": 0 }));
        let problem = failed(b.finish(actions::TOGGLE, &[("point", CONNECTED)]));
        assert!(b.text(STATUS).ends_with(&problem), "{problem}");
        assert_eq!(b.0.next_timer(), None);
        b.0.reconfigure("ds1", &json!({ "host": "", "port": 0, "auto_connect": true })).unwrap();
        assert_eq!(b.text(STATUS), "주소와 포트를 정해 주세요");
        assert_eq!(failed(b.run(actions::TOGGLE, &[("point", CONNECTED)])), "주소와 포트를 정해 주세요");
    }
}
