//! 데이터소스 여러 개를 창 없이 돌려 본다. 시계는 가짜이고, 뒤에서 하는 일만 진짜 스레드에서 돈다.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use corathing_core::field::Field;
use corathing_core::live::*;
use corathing_runtime::{Command, Cx, Event, Inputs, Job, JobId, Message, Now, PointRef, Reply, Runtime, Source, Status};
use serde_json::{Value as Json, json};

/// 가짜 시계와, 뒤에서 소식이 올 때까지 기다리는 도구.
struct Bench {
    rt: Runtime,
    ms: u64,
    woken: Receiver<()>,
    events: Vec<Event>,
}

const START: i64 = 1_000_000;

impl Bench {
    fn new() -> Self {
        let (wake, woken) = channel();
        let wake = Mutex::new(wake);
        let rt = Runtime::new(now(0), move || {
            let _ = wake.lock().unwrap().send(());
        });
        Bench { rt, ms: 0, woken, events: Vec::new() }
    }

    /// `ms` 만큼 지난 것으로 하고 처리한다.
    fn pass(&mut self, ms: u64) {
        self.ms += ms;
        self.pump();
    }

    fn pump(&mut self) {
        self.rt.pump(now(self.ms));
        self.events.extend(self.rt.take_events());
    }

    /// 시계는 그대로 두고, 뒤에서 온 소식을 `until` 이 될 때까지 처리한다.
    fn wait(&mut self, until: impl Fn(&Bench) -> bool) {
        self.pump();
        while !until(self) {
            self.woken.recv_timeout(Duration::from_secs(10)).expect("기다리던 소식이 오지 않는다");
            self.pump();
        }
    }

    fn command(&mut self, source: &str, action: &str, pairs: &[(&str, &str)]) -> (JobId, Status) {
        let result = self.rt.command(Command::new(source, action, args(pairs)));
        self.events.extend(self.rt.take_events());
        result
    }

    fn set(&mut self, source: &str, point: &str, value: &str) -> Status {
        self.command(source, actions::SET, &[(actions::POINT, point), (actions::VALUE, value)]).1
    }

    fn value(&self, source: &str, point: &str) -> Value {
        self.rt.snapshot(source).and_then(|s| s.latest(point).cloned()).unwrap_or(Value::Empty)
    }

    fn stale(&self, source: &str, point: &str) -> Option<i64> {
        self.rt.snapshot(source).unwrap().stale_since(point, now(self.ms).utc)
    }

    fn ended(&self, job: JobId) -> Option<&Status> {
        self.events.iter().find_map(|e| match e {
            Event::Finished { job: j, status, .. } if *j == job => Some(status),
            _ => None,
        })
    }

    fn broken(&self) -> Vec<(&str, &str)> {
        self.events.iter().filter_map(|e| if let Event::Broken { source, error } = e { Some((source.as_str(), error.as_str())) } else { None }).collect()
    }
}

fn now(ms: u64) -> Now {
    Now { utc: START + (ms / 1000) as i64, elapsed: Duration::from_millis(ms) }
}

fn number(n: f64) -> Value {
    Value::Number(n)
}

/// 변수처럼 바로 끝나는 데이터소스.
struct Vars(Vec<(String, Value)>);

fn vars(pairs: &[(&str, Value)]) -> Box<Vars> {
    Box::new(Vars(pairs.iter().map(|(id, v)| (id.to_string(), v.clone())).collect()))
}

impl Source for Vars {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::set("값 바꾸기"), ActionInfo::new("level", "세기", vec![Field::number("n", "세기").range(0.0, 10.0)])]
    }
    fn start(&mut self, cx: &mut Cx) {
        let kind = |v: &Value| if matches!(v, Value::Boolean(_)) { ValueKind::Boolean } else { ValueKind::Number };
        let points = self.0.iter().map(|(id, v)| PointInfo::new(id, id, kind(v)).writable()).collect();
        cx.state_mut().set_points(points);
        for (id, value) in &self.0 {
            cx.publish(id, value.clone());
        }
    }
    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        match action {
            actions::SET => {
                let id = args[actions::POINT].to_arg();
                let Some((_, value)) = self.0.iter_mut().find(|(i, _)| *i == id) else { return Reply::fail("그런 변수가 없어요") };
                *value = Value::guess(&args[actions::VALUE].to_arg());
                cx.publish(&id, value.clone());
                Reply::done()
            }
            "level" => Reply::done_with("했어요"),
            other => Reply::fail(format!("'{other}' 는 할 수 없는 일이에요")),
        }
    }
    fn config(&self) -> Option<Json> {
        Some(self.0.iter().map(|(id, v)| (id.clone(), json!(v.to_arg()))).collect())
    }
    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        for (id, value) in config.as_object().expect("설정은 객체다") {
            self.0.retain(|(i, _)| i != id);
            self.0.push((id.clone(), Value::guess(value.as_str().unwrap())));
        }
        self.start(cx);
    }
}

/// 10초마다 뒤에서 읽는 데이터소스 (지표, HTTP 장치). 읽을 값은 시험이 하나씩 넣어 준다.
struct Meter {
    answers: Arc<Mutex<Receiver<Result<f64, String>>>>,
    job: Option<Job>,
}

fn meter() -> (Box<Meter>, Sender<Result<f64, String>>) {
    let (send, answers) = channel();
    (Box::new(Meter { answers: Arc::new(Mutex::new(answers)), job: None }), send)
}

impl Source for Meter {
    fn start(&mut self, cx: &mut Cx) {
        cx.state_mut().set_points(vec![PointInfo::new("temp", "온도", ValueKind::Number)]);
        self.timer("poll", cx);
    }
    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        let answers = self.answers.clone();
        cx.work("read", move || answers.lock().unwrap().recv().unwrap_or(Err("시험이 끝났다".into())));
    }
    fn invoke(&mut self, _action: &str, _args: &Args, cx: &mut Cx) -> Reply {
        self.job = Some(cx.start_job("읽는 중"));
        self.timer("poll", cx);
        Reply::Started
    }
    fn received(&mut self, message: Message, cx: &mut Cx) {
        let read = *message.downcast::<Result<f64, String>>().unwrap();
        if let Some(job) = self.job.take() {
            job.finish_with(read.clone().map(|_| "읽었어요".into()), cx);
        }
        cx.publish_results([("temp".to_string(), read.map(Value::Number))]);
        cx.after(Duration::from_secs(10), "poll");
    }
}

/// 다른 데이터소스의 값들로 계산하는 데이터소스.
struct Mean(Vec<PointRef>);

impl Source for Mean {
    fn inputs(&self) -> Vec<PointRef> {
        self.0.clone()
    }
    fn start(&mut self, cx: &mut Cx) {
        cx.state_mut().set_points(vec![PointInfo::new("value", "평균", ValueKind::Number)]);
    }
    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let read: Option<Vec<f64>> = self.0.iter().map(|p| inputs.fresh(p).map(Value::as_f64)).collect();
        let mean = read.map(|v| number(v.iter().sum::<f64>() / v.len() as f64)).ok_or("읽지 못한 값이 있어요".to_string());
        cx.publish_results([("value".to_string(), mean)]);
    }
}

/// 기준을 넘는 순간 한 번 시키는 규칙.
struct Rule {
    watch: PointRef,
    above: f64,
    then: Command,
    was: bool,
}

fn rule(watch: PointRef, above: f64, then: Command) -> Box<Rule> {
    Box::new(Rule { watch, above, then, was: false })
}

impl Source for Rule {
    fn inputs(&self) -> Vec<PointRef> {
        vec![self.watch.clone()]
    }
    fn start(&mut self, _cx: &mut Cx) {}
    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let Some(value) = inputs.fresh(&self.watch) else { return };
        let on = value.as_f64() > self.above;
        if on && !self.was {
            cx.command(self.then.clone());
        }
        self.was = on;
    }
}

fn turn_on(source: &str, point: &str) -> Command {
    Command::new(source, actions::SET, args(&[(actions::POINT, point), (actions::VALUE, "true")]))
}

#[test]
fn a_rule_and_a_calculation_join_two_sources() {
    let mut b = Bench::new();
    let (meter, answers) = meter();
    // 지켜보는 쪽을 먼저 띄운다.
    b.rt.add("ds4", rule(PointRef::new("ds3", "value"), 28.0, turn_on("ds1", "fan")));
    b.rt.add("ds3", Box::new(Mean(vec![PointRef::new("ds2", "temp"), PointRef::new("ds1", "other")])));
    b.rt.add("ds1", vars(&[("fan", Value::Boolean(false)), ("other", number(27.0))]));
    b.rt.add("ds2", meter);
    answers.send(Ok(27.0)).unwrap();
    b.wait(|b| b.value("ds3", "value") == number(27.0));
    assert_eq!(b.value("ds1", "fan"), Value::Boolean(false));

    b.pass(10_000);
    answers.send(Ok(31.0)).unwrap();
    b.wait(|b| b.value("ds3", "value") == number(29.0));
    assert_eq!(b.value("ds1", "fan"), Value::Boolean(true));

    // 넘어 있는 동안 다시 시키지 않는다.
    assert_eq!(b.set("ds1", "fan", "false"), Status::Done(None));
    b.pass(10_000);
    answers.send(Ok(33.0)).unwrap();
    b.wait(|b| b.value("ds3", "value") == number(30.0));
    assert_eq!(b.value("ds1", "fan"), Value::Boolean(false));

    // 한쪽을 읽지 못하면 계산한 값도 옛 값이 되고, 다시 읽으면 돌아온다.
    b.pass(10_000);
    answers.send(Err("응답 없음".into())).unwrap();
    b.wait(|b| b.stale("ds3", "value").is_some());
    assert_eq!(b.value("ds3", "value"), number(30.0));
    b.pass(10_000);
    answers.send(Ok(33.0)).unwrap();
    b.wait(|b| b.stale("ds3", "value").is_none());
}

#[test]
fn a_quick_action_is_over_when_the_call_returns() {
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("n", number(0.0))]));
    for n in 1..=20 {
        // 슬라이더를 끌 때, 부르고 나서 옛 값이 보이면 손잡이가 되돌아간다.
        assert_eq!(b.set("ds1", "n", &n.to_string()), Status::Done(None));
        assert_eq!(b.value("ds1", "n"), number(f64::from(n)));
    }
    assert_eq!(b.set("ds1", "x", "1"), Status::Failed("그런 변수가 없어요".into()));
    assert_eq!(b.command("ds9", "set", &[]).1, Status::Failed("데이터소스 'ds9' 가 없어요".into()));
    // 칸의 범위는 데이터소스까지 가기 전에 본다.
    assert_eq!(b.command("ds1", "level", &[("n", "11")]).1, Status::Failed("세기: 0 ~ 10 사이로 적어 주세요".into()));
    assert_eq!(b.command("ds1", "level", &[("n", "10")]).1, Status::Done(Some("했어요".into())));
}

#[test]
fn a_slow_action_reports_when_it_ends() {
    let mut b = Bench::new();
    let (meter, answers) = meter();
    b.rt.add("ds1", meter);
    answers.send(Ok(1.0)).unwrap();
    b.wait(|b| b.value("ds1", "temp") == number(1.0));
    let (job, status) = b.command("ds1", actions::REFRESH, &[]);
    assert_eq!(status, Status::Running("읽는 중".into()));
    answers.send(Err("응답 없음".into())).unwrap();
    b.wait(|b| b.ended(job).is_some());
    assert_eq!(b.ended(job), Some(&Status::Failed("응답 없음".into())));

    // 끝나기 전에 지우면 실패로 끝난다.
    let (job, _) = b.command("ds1", actions::REFRESH, &[]);
    b.rt.remove("ds1");
    b.pump();
    assert_eq!(b.ended(job), Some(&Status::Failed("데이터소스를 지웠어요".into())));
    assert!(b.rt.snapshot("ds1").is_none());
}

#[test]
fn a_job_that_never_reports_ends_as_a_failure() {
    struct Forgetful(Option<Job>);
    impl Source for Forgetful {
        fn start(&mut self, _cx: &mut Cx) {}
        fn invoke(&mut self, action: &str, _args: &Args, cx: &mut Cx) -> Reply {
            match action {
                "drop" => drop(cx.start_job("하는 중")),
                "keep" => self.0 = Some(cx.start_job("하는 중")),
                _ => {}
            }
            Reply::Started
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", Box::new(Forgetful(None)));
    let lost = Status::Failed("끝났는지 알 수 없어요".into());
    assert_eq!(b.command("ds1", "never", &[]).1, lost, "시작했다고 알리지도 않았다");
    let (dropped, _) = b.command("ds1", "drop", &[]);
    b.wait(|b| b.ended(dropped).is_some());
    assert_eq!(b.ended(dropped), Some(&lost));
    // 새로 시킨 일이 앞의 것을 밀어내면 앞의 것도 끝난다.
    let (first, _) = b.command("ds1", "keep", &[]);
    let (second, _) = b.command("ds1", "keep", &[]);
    b.wait(|b| b.ended(first).is_some());
    assert_eq!((b.ended(first), b.ended(second)), (Some(&lost), None));
}

#[test]
fn readings_come_back_in_the_order_they_were_asked() {
    struct Racer;
    impl Source for Racer {
        fn start(&mut self, cx: &mut Cx) {
            // 먼저 시킨 일이 훨씬 느리다.
            cx.work("read", || {
                std::thread::sleep(Duration::from_millis(50));
                1.0
            });
            cx.work("read", || 2.0);
            cx.work("read", || 3.0);
        }
        fn received(&mut self, message: Message, cx: &mut Cx) {
            cx.publish("n", Value::Number(*message.downcast::<f64>().unwrap()));
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", Box::new(Racer));
    b.wait(|b| b.rt.snapshot("ds1").unwrap().history("n").len() == 3);
    assert_eq!(b.rt.snapshot("ds1").unwrap().history("n"), [1.0, 2.0, 3.0]);
}

#[test]
fn cancelled_work_says_nothing_and_holds_nothing_up() {
    /// 읽을 곳을 바꾸면 앞의 읽기를 잊는다. 읽는 일은 시험이 답을 줄 때까지 막혀 있다.
    struct Moved(Vec<Option<Receiver<f64>>>);
    impl Moved {
        fn read(&mut self, place: usize, cx: &mut Cx) {
            let answer = self.0[place].take().unwrap();
            cx.cancel_work("read");
            cx.work("read", move || answer.recv().unwrap_or(-1.0));
        }
    }
    impl Source for Moved {
        fn start(&mut self, cx: &mut Cx) {
            self.read(0, cx);
            // 기다리던 일도 같이 잊는다.
            cx.work("read", || -2.0);
        }
        fn reconfigure(&mut self, _config: &Json, cx: &mut Cx) {
            self.read(1, cx);
        }
        fn received(&mut self, message: Message, cx: &mut Cx) {
            cx.publish("n", Value::Number(*message.downcast::<f64>().unwrap()));
        }
    }
    let mut b = Bench::new();
    let ((old, old_place), (new, new_place)) = (channel(), channel());
    b.rt.add("ds1", Box::new(Moved(vec![Some(old_place), Some(new_place)])));
    b.rt.reconfigure("ds1", &Json::Null).unwrap();
    // 앞의 읽기가 아직 막혀 있어도 새 읽기는 끝난다.
    new.send(2.0).unwrap();
    b.wait(|b| b.value("ds1", "n") == number(2.0));
    old.send(1.0).unwrap();
    b.woken.recv_timeout(Duration::from_secs(10)).unwrap();
    b.pump();
    assert_eq!(b.rt.snapshot("ds1").unwrap().history("n"), [2.0]);
}

/// 알람이 울릴 때마다 센다.
struct Ticker(Arc<AtomicUsize>);
impl Source for Ticker {
    fn start(&mut self, cx: &mut Cx) {
        cx.after(Duration::from_millis(250), "tick");
    }
    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        self.0.fetch_add(1, Ordering::Relaxed);
        cx.after(Duration::from_millis(250), "tick");
    }
    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        match config.as_u64() {
            Some(ms) => cx.after(Duration::from_millis(ms), "tick"),
            None => cx.cancel_timer("tick"),
        }
    }
}

#[test]
fn timers_follow_the_clock_and_can_be_moved() {
    let mut b = Bench::new();
    let count = Arc::new(AtomicUsize::new(0));
    b.rt.add("ds1", Box::new(Ticker(count.clone())));
    assert_eq!(b.rt.next_timer(), Some(Duration::from_millis(250)));
    b.pass(249);
    assert_eq!(count.load(Ordering::Relaxed), 0);
    b.pass(1);
    assert_eq!(count.load(Ordering::Relaxed), 1);
    // 이름이 같은 알람은 하나뿐이라, 다시 맞추면 앞의 것은 울리지 않는다.
    b.rt.reconfigure("ds1", &json!(1000)).unwrap();
    b.pass(999);
    assert_eq!(count.load(Ordering::Relaxed), 1);
    b.pass(1);
    assert_eq!(count.load(Ordering::Relaxed), 2);
    b.rt.reconfigure("ds1", &Json::Null).unwrap();
    assert_eq!(b.rt.next_timer(), None);
    b.pass(60_000);
    assert_eq!(count.load(Ordering::Relaxed), 2);
    // 값이 바뀌지 않았으면 화면을 다시 그리게 하지 않는다.
    assert_eq!(b.events, [Event::Changed { source: "ds1".into() }]);
}

#[test]
fn only_the_broken_source_stops() {
    /// 버려질 때 스레드를 멈추는지도 본다.
    struct Bad(Arc<AtomicBool>);
    impl Drop for Bad {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    impl Source for Bad {
        fn start(&mut self, cx: &mut Cx) {
            cx.publish("n", Value::Number(5.0));
        }
        fn invoke(&mut self, action: &str, _args: &Args, cx: &mut Cx) -> Reply {
            match action {
                "now" => panic!("누를 때 고장"),
                _ => {
                    std::mem::forget(cx.start_job("하는 중"));
                    cx.work("w", || -> i32 { panic!("뒤에서 고장") });
                    Reply::Started
                }
            }
        }
    }
    let mut b = Bench::new();
    let gone = Arc::new(AtomicBool::new(false));
    b.rt.add("ds1", vars(&[("a", number(1.0))]));
    b.rt.add("ds2", Box::new(Bad(gone.clone())));
    b.rt.add("ds3", Box::new(Bad(Arc::default())));
    assert_eq!(b.command("ds2", "now", &[]).1, Status::Failed("플러그인 오류로 하지 못했어요: 누를 때 고장".into()));
    assert!(gone.load(Ordering::Relaxed));
    let (job, _) = b.command("ds3", "later", &[]);
    b.wait(|b| b.ended(job).is_some());
    assert_eq!(b.ended(job), Some(&Status::Failed("플러그인 오류로 하지 못했어요: 뒤에서 고장".into())));
    assert_eq!(b.broken(), [("ds2", "누를 때 고장"), ("ds3", "뒤에서 고장")]);
    // 마지막 값은 옛 값으로 남고, 다른 데이터소스는 그대로 된다.
    assert_eq!((b.value("ds2", "n"), b.stale("ds2", "n")), (number(5.0), Some(START)));
    assert_eq!(b.command("ds2", "now", &[]).1, Status::Failed("오류로 멈췄어요. 데이터소스 창에서 다시 켜 주세요".into()));
    assert_eq!(b.rt.config("ds2"), None);
    assert_eq!(b.set("ds1", "a", "2"), Status::Done(None));
    // 같은 id 로 다시 띄우면 살아난다.
    b.rt.add("ds2", vars(&[("a", number(1.0))]));
    assert_eq!(b.set("ds2", "a", "2"), Status::Done(None));
}

#[test]
fn a_panic_while_describing_is_caught_too() {
    struct Mute(&'static str);
    impl Source for Mute {
        fn start(&mut self, _cx: &mut Cx) {}
        fn actions(&self) -> Vec<ActionInfo> {
            if self.0 == "actions" { panic!("일") } else { Vec::new() }
        }
        fn inputs(&self) -> Vec<PointRef> {
            if self.0 == "inputs" { panic!("입력") } else { Vec::new() }
        }
        fn config(&self) -> Option<Json> {
            if self.0 == "config" { panic!("설정") } else { None }
        }
        fn reconfigure(&mut self, _config: &Json, _cx: &mut Cx) {
            panic!("바꾸기")
        }
    }
    let mut b = Bench::new();
    for (id, what) in [("ds1", "actions"), ("ds2", "inputs"), ("ds3", "config")] {
        b.rt.add(id, Box::new(Mute(what)));
    }
    assert!(b.rt.actions("ds1").is_empty());
    assert_eq!(b.command("ds1", "x", &[]).1, Status::Failed("플러그인 오류로 하지 못했어요: 일".into()));
    assert_eq!(b.rt.config("ds3"), None);
    assert_eq!(b.rt.reconfigure("ds3", &Json::Null), Err("바꾸기".into()));
    b.pump();
    assert_eq!(b.broken(), [("ds2", "입력"), ("ds1", "일"), ("ds3", "바꾸기")]);
}

#[test]
fn a_guarded_action_waits_for_an_answer_whoever_asks() {
    struct Obs;
    impl Source for Obs {
        fn actions(&self) -> Vec<ActionInfo> {
            vec![ActionInfo::set("값 바꾸기")]
        }
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("streaming", "방송 중", ValueKind::Boolean).writable().confirm("시작할까요?", "끝낼까요?")]);
            cx.publish("streaming", Value::Boolean(false));
        }
        fn invoke(&mut self, _action: &str, args: &Args, cx: &mut Cx) -> Reply {
            cx.publish("streaming", Value::guess(&args[actions::VALUE].to_arg()));
            Reply::done()
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("t", number(0.0))]));
    b.rt.add("ds2", Box::new(Obs));
    b.rt.add("ds3", rule(PointRef::new("ds1", "t"), 1.0, turn_on("ds2", "streaming")));
    let asked = |b: &Bench| -> Vec<JobId> { b.events.iter().filter_map(|e| if let Event::Ask { job, text, .. } = e { (text == "시작할까요?").then_some(*job) } else { None }).collect() };

    // 버튼으로 시켰을 때.
    let (job, status) = b.command("ds2", actions::SET, &[(actions::POINT, "streaming"), (actions::VALUE, "true")]);
    assert_eq!(status, Status::Running("확인을 기다리는 중".into()));
    b.rt.answer(job, false);
    b.pump();
    assert_eq!((b.ended(job), b.value("ds2", "streaming")), (Some(&Status::Cancelled), Value::Boolean(false)));

    // 규칙이 시켰을 때도 똑같이 묻는다.
    b.set("ds1", "t", "2");
    let job = asked(&b)[1];
    assert_eq!(b.value("ds2", "streaming"), Value::Boolean(false));
    b.rt.answer(job, true);
    b.rt.answer(job, true);
    b.pump();
    assert_eq!((b.ended(job), b.value("ds2", "streaming")), (Some(&Status::Done(None)), Value::Boolean(true)));
    // 이미 켜져 있으면 묻지 않는다.
    assert_eq!(b.set("ds2", "streaming", "true"), Status::Done(None));
}

#[test]
fn a_calculation_gets_old_when_its_input_does() {
    /// 한 번 읽고 다시 읽지 않는다. 읽은 값은 5초 동안만 지금 값이다.
    struct Once;
    impl Source for Once {
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("n", "값", ValueKind::Number).fresh_for(Some(5))]);
            cx.publish("n", Value::Number(3.0));
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", Box::new(Once));
    b.rt.add("ds2", Box::new(Mean(vec![PointRef::new("ds1", "n")])));
    assert_eq!((b.value("ds2", "value"), b.stale("ds2", "value")), (number(3.0), None));
    b.pass(60_000);
    assert_eq!((b.value("ds2", "value"), b.stale("ds2", "value").is_some()), (number(3.0), true));
}

#[test]
fn a_value_that_is_not_a_number_settles() {
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("a", number(f64::NAN)), ("b", Value::List(vec![number(f64::NAN)]))]));
    b.rt.add("ds2", Box::new(Mean(vec![PointRef::new("ds1", "a"), PointRef::new("ds1", "b")])));
    b.pump();
    assert!(b.broken().is_empty());
    assert_eq!(b.set("ds1", "a", "1"), Status::Done(None));
}

#[test]
fn reading_the_same_value_again_is_not_a_change() {
    use std::sync::{Arc, Mutex};
    struct Watch(Vec<PointRef>, Arc<Mutex<Vec<&'static str>>>);
    impl Source for Watch {
        fn inputs(&self) -> Vec<PointRef> {
            self.0.clone()
        }
        fn start(&mut self, _cx: &mut Cx) {}
        fn inputs_changed(&mut self, _inputs: &Inputs, _cx: &mut Cx) {
            self.1.lock().unwrap().push("바뀜");
        }
        fn inputs_read(&mut self, _inputs: &Inputs, _cx: &mut Cx) {
            self.1.lock().unwrap().push("다시 읽음");
        }
    }
    let mut b = Bench::new();
    let heard = Arc::new(Mutex::new(Vec::new()));
    b.rt.add("ds1", vars(&[("a", number(1.0)), ("b", number(1.0))]));
    b.rt.add("ds2", Box::new(Watch(vec![PointRef::new("ds1", "a"), PointRef::new("ds1", "b")], heard.clone())));
    // 규칙은 다시 읽은 것을 듣지 않는다. 그래서 두 번 시키지 않는다.
    b.rt.add("ds3", rule(PointRef::new("ds1", "a"), 5.0, Command::new("ds1", actions::SET, args(&[(actions::POINT, "b"), (actions::VALUE, "7")]))));
    b.pump();
    let hear = |b: &mut Bench, a: &str| {
        b.pass(1000);
        b.set("ds1", "a", a);
        b.pump();
        std::mem::take(&mut *heard.lock().unwrap())
    };
    hear(&mut b, "1");
    assert_eq!(hear(&mut b, "1"), ["다시 읽음"]);
    assert_eq!(hear(&mut b, "2"), ["바뀜"], "한 번에 둘 다 부르지 않는다");
    hear(&mut b, "6");
    assert_eq!(b.value("ds1", "b"), number(7.0));
    b.set("ds1", "b", "0");
    hear(&mut b, "6");
    assert_eq!(b.value("ds1", "b"), number(0.0));
}

#[test]
fn an_endless_rule_stops_alone() {
    /// 지켜보는 값을 늘 뒤집는다.
    struct Flip(PointRef);
    impl Source for Flip {
        fn inputs(&self) -> Vec<PointRef> {
            vec![self.0.clone()]
        }
        fn start(&mut self, _cx: &mut Cx) {}
        fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
            if let Some(on) = inputs.fresh(&self.0).and_then(Value::as_bool) {
                let value = if on { "false" } else { "true" };
                cx.command(Command::new(&self.0.source, actions::SET, args(&[(actions::POINT, &self.0.point), (actions::VALUE, value)])));
            }
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("a", Value::Boolean(false))]));
    // 보기만 하는 쪽은 앞에 있어도 뒤에 있어도 남아야 한다.
    b.rt.add("ds0", Box::new(Mean(vec![PointRef::new("ds1", "a")])));
    b.rt.add("ds9", Box::new(Mean(vec![PointRef::new("ds1", "a")])));
    b.rt.add("ds2", Box::new(Flip(PointRef::new("ds1", "a"))));
    b.pump();
    assert_eq!(b.broken(), [("ds2", "서로 부르는 일이 끝나지 않아요")]);
    assert_eq!(b.set("ds1", "a", "true"), Status::Done(None));
    assert_eq!((b.value("ds0", "value"), b.value("ds9", "value")), (number(1.0), number(1.0)));
}

#[test]
fn one_stop_is_enough_for_calculations_that_feed_each_other() {
    /// 상대 값에 1을 더한다.
    struct Next(PointRef);
    impl Source for Next {
        fn inputs(&self) -> Vec<PointRef> {
            vec![self.0.clone()]
        }
        fn start(&mut self, cx: &mut Cx) {
            cx.publish("n", Value::Number(0.0));
        }
        fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
            if let Some(n) = inputs.fresh(&self.0) {
                cx.publish("n", Value::Number(n.as_f64() + 1.0));
            }
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", Box::new(Next(PointRef::new("ds2", "n"))));
    // 보기만 하는 쪽과 상관없는 쪽은 남아야 한다.
    b.rt.add("ds0", Box::new(Mean(vec![PointRef::new("ds1", "n")])));
    b.rt.add("ds9", Box::new(Mean(vec![PointRef::new("ds2", "n")])));
    b.rt.add("ds2", Box::new(Next(PointRef::new("ds1", "n"))));
    b.pump();
    assert_eq!(b.broken().len(), 1);
    assert!(b.stale("ds0", "value").is_some() || b.stale("ds9", "value").is_some(), "멈춘 쪽을 보던 값은 옛 값이 된다");
}

#[test]
fn a_device_that_never_pauses_leaves_room_for_the_screen() {
    struct Flood;
    impl Source for Flood {
        fn start(&mut self, cx: &mut Cx) {
            for n in 0..1000 {
                cx.outbox().send(n);
            }
        }
        fn received(&mut self, message: Message, cx: &mut Cx) {
            cx.publish("n", Value::Number(f64::from(*message.downcast::<i32>().unwrap())));
        }
    }
    let mut b = Bench::new();
    b.rt.add("ds1", Box::new(Flood));
    while b.woken.try_recv().is_ok() {}
    b.pump();
    assert_ne!(b.value("ds1", "n"), number(999.0), "한 번에 다 하지 않는다");
    b.wait(|b| b.value("ds1", "n") == number(999.0));
}

#[test]
fn settings_go_in_and_out() {
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("a", number(1.0))]));
    b.set("ds1", "a", "2");
    assert_eq!(b.rt.config("ds1"), Some(json!({ "a": "2" })));
    b.rt.reconfigure("ds1", &json!({ "a": "3", "b": "4" })).unwrap();
    assert_eq!((b.value("ds1", "a"), b.value("ds1", "b")), (number(3.0), number(4.0)));
    assert!(b.rt.config("ds7").is_none());
}

#[test]
fn news_from_a_removed_source_is_ignored() {
    let mut b = Bench::new();
    let (old, answers) = meter();
    b.rt.add("ds1", old);
    b.rt.remove("ds1");
    let (new, new_answers) = meter();
    b.rt.add("ds1", new);
    answers.send(Ok(5.0)).unwrap();
    b.woken.recv_timeout(Duration::from_secs(10)).unwrap();
    b.pump();
    assert_eq!(b.value("ds1", "temp"), Value::Empty);
    new_answers.send(Ok(7.0)).unwrap();
    b.wait(|b| b.value("ds1", "temp") != Value::Empty);
    assert_eq!(b.value("ds1", "temp"), number(7.0));
}

#[test]
fn a_snapshot_keeps_what_the_screen_saw() {
    let mut b = Bench::new();
    b.rt.add("ds1", vars(&[("a", number(1.0))]));
    let seen = b.rt.snapshot("ds1").unwrap();
    assert!(Arc::ptr_eq(&seen, &b.rt.snapshot("ds1").unwrap()), "바뀌지 않으면 복사하지 않는다");
    b.set("ds1", "a", "2");
    assert_eq!((seen.latest("a"), b.value("ds1", "a")), (Some(&number(1.0)), number(2.0)));
}

#[test]
fn messages_can_leave_the_process() {
    fn is_send<T: Send>(_: &T) {}
    is_send(&Runtime::new(now(0), || {}));

    let command = turn_on("ds1", "fan");
    let text = serde_json::to_string(&command).unwrap();
    assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), command);
    let events = [
        Event::Changed { source: "ds1".into() },
        Event::Ask { job: 1, source: "ds1".into(), text: "할까요?".into() },
        Event::Finished { job: 1, source: "ds1".into(), status: Status::Done(None) },
        Event::Finished { job: 2, source: "ds1".into(), status: Status::Failed("안 됨".into()) },
        Event::Finished { job: 3, source: "ds1".into(), status: Status::Cancelled },
        Event::Broken { source: "ds1".into(), error: "고장".into() },
    ];
    let text = serde_json::to_string(&events).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Event>>(&text).unwrap(), events, "{text}");
}

/// 다른 프로세스에서 도는 데이터소스. 글 한 줄씩만 주고받는다.
#[cfg(unix)]
mod outside {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, ChildStdin, Stdio};

    enum Line {
        Said(String),
        Gone,
    }

    struct Outside {
        script: &'static str,
        child: Option<(Child, ChildStdin)>,
    }

    impl Drop for Outside {
        fn drop(&mut self) {
            if let Some((mut child, _)) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Source for Outside {
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("temp", "온도", ValueKind::Number)]);
            let mut child = std::process::Command::new("sh").args(["-c", self.script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let (input, output, outbox) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), cx.outbox());
            self.child = Some((child, input));
            std::thread::spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    outbox.send(Line::Said(line));
                }
                outbox.send(Line::Gone);
            });
        }
        fn invoke(&mut self, action: &str, _args: &Args, _cx: &mut Cx) -> Reply {
            let (_, input) = self.child.as_mut().unwrap();
            writeln!(input, "{action}").map_or_else(|e| Reply::fail(e.to_string()), |()| Reply::done())
        }
        fn received(&mut self, message: Message, cx: &mut Cx) {
            match *message.downcast::<Line>().unwrap() {
                Line::Said(line) => {
                    let (point, value) = line.split_once('=').unwrap();
                    cx.set_link(Link::Up { note: String::new() });
                    cx.publish(point, Value::guess(value));
                }
                Line::Gone => cx.set_link(Link::Down { reason: "꺼졌어요".into() }),
            }
        }
    }

    #[test]
    fn a_source_in_another_process_can_drive_a_rule_and_die() {
        let mut b = Bench::new();
        b.rt.add("ds1", vars(&[("fan", Value::Boolean(false))]));
        b.rt.add("ds2", Box::new(Outside { script: "echo temp=20; read x; echo temp=31; read x; exit 1", child: None }));
        b.rt.add("ds3", rule(PointRef::new("ds2", "temp"), 28.0, turn_on("ds1", "fan")));
        b.wait(|b| b.value("ds2", "temp") == number(20.0));
        assert_eq!(b.command("ds2", "heat", &[]).1, Status::Done(None));
        b.wait(|b| b.value("ds1", "fan") == Value::Boolean(true));
        b.command("ds2", "exit", &[]);
        b.wait(|b| b.stale("ds2", "temp").is_some());
        assert_eq!(b.set("ds1", "fan", "false"), Status::Done(None));
    }
}
