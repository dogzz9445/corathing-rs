//! 데이터소스. 파일 하나가 종류 하나이고, 연결이 복잡한 것(소켓·시리얼, OBS)은 폴더로 나눴다.

mod command;
mod common;
mod device_points;

pub mod apps;
pub mod http_device;
pub mod ical;
pub mod link;
pub mod metric;
pub mod net_profiles;
pub mod obs;
pub mod system;
pub mod todos;
pub mod variables;

/// 런타임에서 도는 데이터소스를 창 없이 띄워 시험한다.
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use corathing_sdk::corathing_runtime::{Command, Event, JobId, Now, Runtime, Status};
    use corathing_sdk::live::{DataSourceFactory, LiveState, NEW_ITEM_NAME, Value, actions, args};
    use serde_json::{Value as Json, json};

    /// 시계는 가짜이고, 뒤에서 하는 읽기는 진짜 스레드에서 돈다.
    struct Bench(Runtime, Clock);

    struct Clock {
        seconds: u64,
        woken: Receiver<()>,
        ended: Vec<(JobId, Status)>,
    }

    const START: i64 = 1_766_448_000;

    impl Bench {
        fn new(factory: impl DataSourceFactory, config: Json) -> Self {
            let (wake, woken) = channel();
            let wake = Mutex::new(wake);
            let mut runtime = Runtime::new(Now { utc: START, elapsed: Duration::ZERO }, move || {
                let _ = wake.lock().unwrap().send(());
            });
            runtime.add("ds1", factory.source(&config).expect("런타임에서 도는 종류"));
            Bench(runtime, Clock { seconds: 0, woken, ended: Vec::new() })
        }
        /// 이만큼 지난 것으로 하고 처리한다.
        fn pass(&mut self, seconds: u64) {
            self.1.seconds += seconds;
            self.0.pump(Now { utc: START + self.1.seconds as i64, elapsed: Duration::from_secs(self.1.seconds) });
            for event in self.0.take_events() {
                match event {
                    Event::Finished { job, status, .. } => self.1.ended.push((job, status)),
                    Event::Broken { error, .. } => panic!("데이터소스가 고장 났다: {error}"),
                    _ => {}
                }
            }
        }
        /// 시계는 그대로 두고 뒤에서 온 소식을 `until` 이 될 때까지 처리한다.
        fn wait(&mut self, until: impl Fn(&Bench) -> bool) {
            self.pass(0);
            while !until(self) {
                self.1.woken.recv_timeout(Duration::from_secs(20)).expect("기다리던 소식이 오지 않는다");
                self.pass(0);
            }
        }
        /// 오래 걸리는 일을 시키고 끝날 때까지 기다린다.
        fn finish(&mut self, action: &str, pairs: &[(&str, &str)]) -> Status {
            let (job, status) = self.0.command(Command::new("ds1", action, args(pairs)));
            assert!(status.is_running(), "{status:?}");
            self.wait(|b| b.1.ended.iter().any(|(j, _)| *j == job));
            self.1.ended.iter().find(|(j, _)| *j == job).unwrap().1.clone()
        }
        fn stale(&self, point: &str) -> bool {
            self.state().stale_since(point, START + self.1.seconds as i64).is_some()
        }
        fn text(&self, point: &str) -> String {
            self.value(point).map(|v| v.to_arg()).unwrap_or_default()
        }
        fn run(&mut self, action: &str, pairs: &[(&str, &str)]) -> Status {
            self.0.command(Command::new("ds1", action, args(pairs))).1
        }
        fn state(&self) -> Arc<LiveState> {
            self.0.snapshot("ds1").unwrap()
        }
        fn value(&self, point: &str) -> Option<Value> {
            self.state().latest(point).cloned()
        }
        fn titles(&self, collection: &str) -> Vec<String> {
            self.state().items(collection).iter().map(|i| i.title.clone()).collect()
        }
        fn actions(&self) -> Vec<String> {
            self.0.actions("ds1").into_iter().map(|a| a.id).collect()
        }
        fn config(&self) -> Json {
            self.0.config("ds1").unwrap()
        }
    }

    fn failed(status: Status) -> String {
        match status {
            Status::Failed(problem) => problem,
            other => panic!("실패해야 한다: {other:?}"),
        }
    }

    const DONE: Status = Status::Done(None);

    #[test]
    fn variables_change_and_save() {
        let config = json!({ "variables": [
            { "id": "lights", "kind": "boolean", "value": "false" },
            { "id": "level", "kind": "number", "value": "70", "min": 0.0, "max": 100.0 },
        ] });
        let mut b = Bench::new(super::variables::VariablesFactory, config);
        assert_eq!((b.value("lights"), b.value("level")), (Some(Value::Boolean(false)), Some(Value::Number(70.0))));
        assert_eq!(b.actions(), ["set", "toggle", "add", "update", "remove"]);
        assert_eq!(b.run(actions::SET, &[("point", "level"), ("value", "30")]), DONE);
        // 값 타일은 point 로, 항목 목록은 item 으로 뒤집는다.
        assert_eq!(b.run(actions::TOGGLE, &[("point", "lights")]), DONE);
        assert_eq!(b.value("lights"), Some(Value::Boolean(true)));
        assert_eq!(b.run(actions::TOGGLE, &[("item", "lights")]), DONE);
        assert_eq!((b.value("lights"), b.value("level")), (Some(Value::Boolean(false)), Some(Value::Number(30.0))));
        failed(b.run(actions::SET, &[("point", "level"), ("value", "밝게")]));
        assert_eq!(failed(b.run(actions::REMOVE, &[("item", "none")])), "그런 변수가 없어요");
        assert_eq!(failed(b.run("fly", &[])), "'fly' 는 변수가 할 수 없는 일이에요");
        assert_eq!(b.config()["variables"][1]["value"], "30");

        let Status::Done(Some(added)) = b.run(actions::ADD, &[("name", NEW_ITEM_NAME)]) else { panic!("더하지 못했다") };
        assert!(added.contains("더했어요"));
        assert_eq!(b.state().items("variables").len(), 3);
        assert_eq!(b.run(actions::REMOVE, &[("item", "lights")]), DONE);
        assert_eq!((b.value("lights"), b.state().items("variables").len()), (None, 2));

        // 설정을 통째로 바꿔도 맞지 않는 칸 때문에 지금 값을 잃지 않는다.
        b.0.reconfigure("ds1", &json!({ "variables": "틀림" })).unwrap();
        assert_eq!(b.value("level"), Some(Value::Number(30.0)));
    }

    #[test]
    fn todos_count_what_is_left() {
        let mut b = Bench::new(super::todos::TodosFactory, Json::Null);
        assert_eq!(b.actions(), ["toggle", "clear_done", "add", "update", "remove"]);
        for text in ["하나", "둘"] {
            assert_eq!(b.run(actions::ADD, &[("text", text)]), DONE);
        }
        let first = b.state().items("items").first().map(|i| i.id.clone()).unwrap();
        assert_eq!(b.run(actions::TOGGLE, &[("item", &first)]), DONE);
        assert_eq!((b.value("count"), b.value("remaining")), (Some(Value::Number(2.0)), Some(Value::Number(1.0))));
        assert_eq!(b.run("clear_done", &[]), Status::Done(Some("1개 지웠어요".into())));
        assert_eq!(b.titles("items"), ["둘"]);
        assert_eq!(failed(b.run(actions::REMOVE, &[("item", &first)])), "그런 할 일이 없어요");
        assert_eq!(b.config()["items"][0]["text"], "둘");
    }

    #[test]
    fn apps_are_edited_and_started() {
        let mut b = Bench::new(super::apps::AppsFactory, json!({ "apps": [{ "name": "없는 앱", "path": "/no/such/program" }] }));
        assert_eq!(b.actions(), ["run", "add", "update", "remove"]);
        assert!(failed(b.run(actions::RUN, &[("item", "0")])).starts_with("켜지 못했어요"));
        assert_eq!(failed(b.run(actions::RUN, &[("item", "7")])), "켤 앱을 찾지 못했어요");
        assert_eq!(failed(b.run(actions::ADD, &[("name", "빈 앱")])), "경로가 비었어요");
        let this = std::env::current_exe().unwrap().display().to_string();
        assert_eq!(b.run(actions::ADD, &[("name", "시험"), ("path", &this), ("args", "--list")]), DONE);
        assert_eq!((b.value("count"), b.titles("apps")), (Some(Value::Number(2.0)), vec!["없는 앱".to_string(), "시험".to_string()]));
        assert_eq!(b.run(actions::RUN, &[("item", "시험")]), Status::Done(Some("'시험' 를 켰어요".into())));
        assert_eq!(b.run(actions::REMOVE, &[("item", "0")]), DONE);
        assert_eq!(b.config()["apps"].as_array().unwrap().len(), 1);
    }

    /// 끄고 켤 수 있는 가짜 HTTP 장치. `/power` 는 지금 상태를, `/power/ON` 은 켠 뒤 상태를 돌려준다.
    /// `/late` 는 켜질 때까지 답을 미룬다.
    struct Device {
        address: SocketAddr,
        on: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Device {
        fn start() -> Self {
            Self::at("127.0.0.1:0".parse().unwrap())
        }
        fn at(address: SocketAddr) -> Self {
            let listener = TcpListener::bind(address).unwrap();
            let device = Device { address: listener.local_addr().unwrap(), on: Arc::default(), stop: Arc::default(), asked: Arc::default() };
            let (on, stop, asked) = (device.on.clone(), device.stop.clone(), device.asked.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let (on, asked) = (on.clone(), asked.clone());
                    std::thread::spawn(move || answer(stream.unwrap(), &on, &asked));
                }
            });
            device
        }
        fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.address)
        }
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.asked.lock().unwrap())
        }
        /// 끈다. 돌아왔을 때는 연결을 받지 않는다.
        fn stop(&self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect(self.address);
            while TcpStream::connect(self.address).is_ok() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect(self.address);
        }
    }

    fn answer(mut stream: TcpStream, on: &AtomicBool, asked: &Mutex<Vec<String>>) {
        let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
        let Some(request) = lines.next() else { return };
        lines.take_while(|l| !l.is_empty()).for_each(drop);
        let path = request.split(' ').nth(1).unwrap_or_default().to_string();
        asked.lock().unwrap().push(path.clone());
        let (status, body) = match path.as_str() {
            "/power/ON" | "/power/OFF" | "/power" => {
                if let Some(value) = path.strip_prefix("/power/") {
                    on.store(value == "ON", Ordering::Relaxed);
                }
                ("200 OK", if on.load(Ordering::Relaxed) { "POWER=ON" } else { "POWER=OFF" })
            }
            "/late" => {
                while !on.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                ("200 OK", "POWER=OFF late")
            }
            "/level/7" => ("200 OK", "set"),
            "/cpu" => ("200 OK", r#"{"cpu":[12,34.5]}"#),
            _ => ("404 Not Found", "no"),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }

    fn plug(device: &Device) -> Bench {
        let config = json!({ "base_url": device.url(""), "poll_seconds": 10, "timeout_seconds": 2, "points": [
            { "id": "power", "name": "전원", "kind": "boolean", "set": "/power/{value}", "query": "/power", "read": r"POWER=(\w+)", "on": "ON", "off": "OFF" },
            { "id": "level", "name": "밝기", "kind": "number", "set": "/level/{value}" },
        ] });
        Bench::new(super::http_device::HttpDeviceFactory, config)
    }

    #[test]
    fn an_http_device_fades_when_it_is_off_and_comes_back() {
        let device = Device::start();
        let mut b = plug(&device);
        b.wait(|b| b.value("power").is_some());
        assert_eq!((b.value("power"), b.value("online"), b.stale("power")), (Some(Value::Boolean(false)), Some(Value::Boolean(true)), false));

        device.stop();
        b.pass(10);
        b.wait(|b| b.value("online") == Some(Value::Boolean(false)));
        assert_eq!((b.value("power"), b.stale("power")), (Some(Value::Boolean(false)), true), "마지막 값이 옛 값으로 남는다");

        let again = Device::at(device.address);
        again.on.store(true, Ordering::Relaxed);
        b.pass(10);
        b.wait(|b| b.value("online") == Some(Value::Boolean(true)));
        assert_eq!((b.value("power"), b.stale("power")), (Some(Value::Boolean(true)), false));
    }

    #[test]
    fn an_http_device_is_changed_and_asked_again() {
        let device = Device::start();
        let mut b = plug(&device);
        b.wait(|b| b.value("power").is_some());
        assert_eq!(device.asked(), ["/power"]);
        // 읽을 수 있는 포인트는 보낸 뒤 다시 물어 확인하고, 읽을 수 없는 것은 보낸 값을 믿는다.
        assert_eq!(b.finish(actions::SET, &[("point", "power"), ("value", "true")]), Status::Done(Some("power: 200 OK".into())));
        assert_eq!((device.asked(), b.value("power")), (vec!["/power/ON".to_string(), "/power".to_string()], Some(Value::Boolean(true))));
        assert_eq!(b.finish(actions::TOGGLE, &[("point", "power")]), Status::Done(Some("power: 200 OK".into())));
        assert_eq!(b.value("power"), Some(Value::Boolean(false)));
        assert_eq!(b.finish(actions::SET, &[("point", "level"), ("value", "7")]), Status::Done(Some("level: 200 OK".into())));
        assert_eq!(b.value("level"), Some(Value::Number(7.0)));
        // 장치가 받지 않은 값은 내지 않는다.
        assert_eq!(b.finish(actions::SET, &[("point", "level"), ("value", "8")]), Status::Failed("HTTP 404".into()));
        assert_eq!(b.value("level"), Some(Value::Number(7.0)));

        assert_eq!(b.finish(actions::REFRESH, &[]), Status::Done(Some("1개를 물어봤어요".into())));
        assert_eq!(b.finish("send", &[("value", "GET /cpu")]), Status::Done(Some(format!("GET {}: 200 OK", device.url("/cpu")))));
        assert_eq!(b.text("response"), r#"{"cpu":[12,34.5]}"#);
        assert!(failed(b.run(actions::SET, &[("point", "none"), ("value", "1")])).contains("바꿀 수 없어요"));
        device.asked();

        // 묻는 말을 고치면 바로 새로 묻고, 앞의 간격은 이어지지 않는다.
        b.pass(4);
        assert_eq!(b.run(actions::UPDATE, &[("item", "power"), ("query", "/nothing")]), DONE);
        b.wait(|b| b.stale("power"));
        assert_eq!((b.text("status"), device.asked()), ("404 오류".into(), vec!["/nothing".to_string()]));
        b.pass(9);
        assert_eq!(b.finish(actions::REFRESH, &[]), Status::Failed("HTTP 404".into()));
        assert_eq!(device.asked(), ["/nothing"]);
        assert_eq!(b.config()["points"][0]["query"], "/nothing");
    }

    #[test]
    fn an_http_device_ignores_answers_to_old_questions() {
        let device = Device::start();
        let mut b = plug(&device);
        b.wait(|b| b.value("power").is_some());
        assert_eq!(b.run(actions::UPDATE, &[("item", "power"), ("query", "/late")]), DONE);
        // 답이 늦는 동안에도 시킨 일은 바로 한다.
        assert_eq!(b.finish(actions::SET, &[("point", "level"), ("value", "7")]), Status::Done(Some("level: 200 OK".into())));
        assert_eq!(b.run(actions::UPDATE, &[("item", "power"), ("query", "/cpu"), ("read", "cpu[0]")]), DONE);
        b.wait(|b| b.text("response").contains("cpu"));
        device.asked();
        device.on.store(true, Ordering::Relaxed);
        b.1.woken.recv_timeout(Duration::from_secs(20)).expect("늦은 답이 오지 않는다");
        b.pass(0);
        assert!(b.text("response").contains("cpu"), "예전 물음의 늦은 답이 새 값을 덮지 않는다");
        b.pass(10);
        b.1.woken.recv_timeout(Duration::from_secs(20)).expect("다시 묻지 않는다");
        assert_eq!(device.asked(), ["/cpu"], "예전 물음은 이어지지 않는다");
    }

    #[test]
    fn a_metric_is_read_again_and_again() {
        let device = Device::start();
        let config = json!({ "kind": "http", "url": device.url("/cpu"), "value_path": "cpu[1]", "unit": "%", "interval_seconds": 30, "timeout_seconds": 2 });
        let mut b = Bench::new(super::metric::MetricFactory, config);
        b.wait(|b| b.value("value").is_some());
        assert_eq!((b.value("value"), b.text("status")), (Some(Value::Number(34.5)), "읽음".into()));
        b.pass(29);
        assert_eq!(device.asked().len(), 1);
        b.pass(1);
        b.wait(|b| b.state().history("value").len() == 2);
        assert_eq!(device.asked().len(), 1);

        assert_eq!(b.finish(actions::REFRESH, &[]), Status::Done(Some("읽었어요".into())));
        device.stop();
        let Status::Failed(problem) = b.finish(actions::REFRESH, &[]) else { panic!("읽지 못해야 한다") };
        assert_eq!((b.value("value"), b.stale("value"), b.text("status")), (Some(Value::Number(34.5)), true, problem));
        // 다른 곳을 읽게 하면 다시 지금 값이 된다.
        let other = Device::start();
        let mut config = b.config();
        config["url"] = other.url("/cpu").into();
        config["value_path"] = "cpu[0]".into();
        b.0.reconfigure("ds1", &config).unwrap();
        b.wait(|b| !b.stale("value"));
        assert_eq!((b.value("value"), b.text("status")), (Some(Value::Number(12.0)), "읽음".into()));
    }

    #[test]
    fn the_system_is_measured_on_time() {
        let mut b = Bench::new(super::system::SystemFactory, json!({ "interval_ms": 2000, "history": 10 }));
        let count = |b: &Bench| b.state().history("memory.total").len();
        b.wait(|b| count(b) == 1);
        assert!(b.value("memory.total").unwrap().as_f64() > 0.0);
        b.pass(1);
        assert_eq!(b.run(actions::REFRESH, &[]), DONE);
        assert_eq!(count(&b), 2);
        b.pass(1);
        b.wait(|b| count(b) == 3);
        // 설정을 바꾸면 그래프를 비우고 바로 다시 잰다.
        b.0.reconfigure("ds1", &json!({ "interval_ms": 10, "history": 10 })).unwrap();
        b.wait(|b| count(b) == 1);
        assert_eq!(b.config(), json!({ "interval_ms": 250, "history": 10 }));
    }

    #[test]
    fn a_calendar_joins_subscriptions_and_own_events() {
        let day = |offset: i64| {
            let local = START + offset * 86_400 + i64::from(corathing_sdk::clock::local_offset());
            chrono::DateTime::from_timestamp(local, 0).unwrap().format("%Y-%m-%d").to_string()
        };
        let file = std::env::temp_dir().join(format!("corathing-ical-{}.ics", std::process::id()));
        let write = |title: &str| {
            let text = format!("BEGIN:VCALENDAR\r\nX-WR-CALNAME:팀\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;VALUE=DATE:{}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", day(2).replace('-', ""));
            std::fs::write(&file, text).unwrap();
        };
        write("출시");
        let config = json!({ "sources": [file.display().to_string()], "refresh_minutes": 30, "events": [{ "id": "e1", "title": "회의", "date": day(3) }] });
        let mut b = Bench::new(super::ical::IcalFactory, config);
        // 내가 적은 일정은 구독을 다 읽기 전에도 보인다.
        assert_eq!((b.titles("upcoming"), b.text("status")), (vec!["회의".to_string()], "읽는 중".into()));
        b.wait(|b| b.text("status") != "읽는 중");
        assert_eq!((b.titles("upcoming"), b.text("status"), b.text("next_title")), (vec!["출시".to_string(), "회의".to_string()], "팀: 1개".into(), "출시".into()));

        assert_eq!(b.run(actions::ADD, &[("title", "점검"), ("date", &day(1))]), DONE);
        assert_eq!((b.titles("upcoming"), b.text("next_title")), (vec!["점검".to_string(), "출시".to_string(), "회의".to_string()], "점검".into()), "적은 일정 때문에 구독을 잃지 않는다");
        assert!(failed(b.run(actions::ADD, &[("title", "틀림"), ("date", "내일")])).contains("날짜"));

        // 1분마다 남은 시간을 고치고, 30분마다 다시 읽는다.
        let left = b.value("next_in_minutes").unwrap().as_f64();
        b.pass(60);
        assert_eq!(b.value("next_in_minutes").unwrap().as_f64(), left - 1.0);
        write("출시 연기");
        b.pass(29 * 60);
        b.wait(|b| b.titles("upcoming").contains(&"출시 연기".to_string()));
        write("출시 확정");
        assert_eq!(b.finish(actions::REFRESH, &[]), Status::Done(Some("팀: 1개".into())));
        assert_eq!(b.titles("upcoming"), ["점검", "출시 확정", "회의"]);

        let out = file.with_extension("out.ics");
        let Status::Done(Some(message)) = b.run("export", &[("value", &out.display().to_string())]) else { panic!("내보내지 못했다") };
        assert!(message.starts_with("2개를"));
        assert!(std::fs::read_to_string(&out).unwrap().contains("점검"));
        b.0.reconfigure("ds1", &json!({ "sources": [], "events": [] })).unwrap();
        assert_eq!((b.text("status"), b.titles("upcoming")), ("구독 주소가 없어요".into(), vec!["점검".to_string(), "회의".to_string()]));
        for path in [file, out] {
            std::fs::remove_file(path).unwrap();
        }
    }
}
