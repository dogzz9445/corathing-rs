//! 데이터소스 하나를 창 없이 돌려 보는 시험 도구.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use corathing_sdk::corathing_runtime::{Command, Event, JobId, Now, Runtime, Source, Status};
use corathing_sdk::live::{DataSourceFactory, LiveState, Value, args};
use serde_json::Value as Json;

/// 시계는 가짜이고, 뒤에서 하는 읽기는 진짜 스레드에서 돈다.
pub struct Bench(pub Runtime, pub Clock);

pub struct Clock {
    seconds: u64,
    pub woken: Receiver<()>,
    ended: Vec<(JobId, Status)>,
}

pub const START: i64 = 1_766_448_000;

impl Bench {
    pub fn new(factory: impl DataSourceFactory, config: Json) -> Self {
        Self::with(factory.source(&config).expect("런타임에서 도는 종류"))
    }

    pub fn with(source: Box<dyn Source>) -> Self {
        let (wake, woken) = channel();
        let wake = Mutex::new(wake);
        let mut runtime = Runtime::new(Now { utc: START, elapsed: Duration::ZERO }, move || {
            let _ = wake.lock().unwrap().send(());
        });
        runtime.add("ds1", source);
        Bench(runtime, Clock { seconds: 0, woken, ended: Vec::new() })
    }
    /// 이만큼 지난 것으로 하고 처리한다.
    pub fn pass(&mut self, seconds: u64) {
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
    pub fn wait(&mut self, until: impl Fn(&Bench) -> bool) {
        self.pass(0);
        while !until(self) {
            self.1.woken.recv_timeout(Duration::from_secs(20)).expect("기다리던 소식이 오지 않는다");
            self.pass(0);
        }
    }
    /// 오래 걸리는 일을 시키고 끝날 때까지 기다린다.
    pub fn finish(&mut self, action: &str, pairs: &[(&str, &str)]) -> Status {
        let (job, status) = self.start(action, pairs);
        assert!(status.is_running(), "{status:?}");
        self.wait(|b| b.ended(job).is_some());
        self.ended(job).unwrap()
    }
    pub fn start(&mut self, action: &str, pairs: &[(&str, &str)]) -> (JobId, Status) {
        self.0.command(Command::new("ds1", action, args(pairs)))
    }
    /// 끝났으면 어떻게 끝났는지.
    pub fn ended(&self, job: JobId) -> Option<Status> {
        self.1.ended.iter().find(|(j, _)| *j == job).map(|(_, status)| status.clone())
    }
    pub fn stale(&self, point: &str) -> bool {
        self.state().stale_since(point, START + self.1.seconds as i64).is_some()
    }
    pub fn text(&self, point: &str) -> String {
        self.value(point).map(|v| v.to_arg()).unwrap_or_default()
    }
    pub fn run(&mut self, action: &str, pairs: &[(&str, &str)]) -> Status {
        self.start(action, pairs).1
    }
    pub fn state(&self) -> Arc<LiveState> {
        self.0.snapshot("ds1").unwrap()
    }
    pub fn value(&self, point: &str) -> Option<Value> {
        self.state().latest(point).cloned()
    }
    pub fn titles(&self, collection: &str) -> Vec<String> {
        self.state().items(collection).iter().map(|i| i.title.clone()).collect()
    }
    pub fn actions(&self) -> Vec<String> {
        self.0.actions("ds1").into_iter().map(|a| a.id).collect()
    }
    pub fn config(&self) -> Json {
        self.0.config("ds1").unwrap()
    }
}

pub fn failed(status: Status) -> String {
    match status {
        Status::Failed(problem) => problem,
        other => panic!("실패해야 한다: {other:?}"),
    }
}
