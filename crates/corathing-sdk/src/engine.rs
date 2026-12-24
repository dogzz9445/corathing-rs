//! 데이터소스 런타임([`corathing_runtime`])을 화면에 잇는 곳.
//!
//! 런타임은 화면 스레드가 부른다. 무엇을 시키든 돌아오기 전에 바뀐 상태를 [`Hub`] 로 옮겨서, 부르고 나면 화면도 새 값을 본다.
//! 뒤에서 소식이 오거나 알람이 울릴 때도 화면 스레드를 깨워 같은 일을 한다.
//!
//! 띄우고 지우고 설정을 읽는 일은 [`Keeper`] 를 가진 쪽만 할 수 있다. 본체가 켤 때 하나 받아 저만 볼 수 있게 두므로,
//! 플러그인은 여기 있는 다른 데이터소스의 설정(비밀 값)을 읽을 수 없다.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use corathing_core::live::{ActionInfo, Args};
use corathing_runtime::{Command, Event, JobId, Now, Runtime, Source, Status};
use gpui_kit::{App, Entity, Global, Task};
use serde_json::Value as Json;

use crate::clock;
use crate::jobs::{Outcome, Progress};
use crate::live::{self, Hub, Snapshot};

/// 이 파일 밖에서는 이름을 부를 수 없어서 꺼낼 수도 없다.
struct Engine {
    runtime: Runtime,
    begin: Instant,
    hubs: HashMap<String, Entity<Hub>>,
    /// 끝나기를 기다리는 일. 시킨 쪽이 들고 있는 [`Outcome`] 이 같이 바뀐다.
    jobs: HashMap<JobId, (Progress, Entity<Hub>)>,
    /// 맞춰 둔 알람: 울릴 때와 기다리는 일.
    alarm: Option<(Duration, Task<()>)>,
}

impl Global for Engine {}

/// 데이터소스를 띄우고 지우고 설정을 읽는 권한.
pub struct Keeper(());

/// 런타임을 만든다. 앱을 켤 때 본체가 한 번만 부른다.
pub fn install(cx: &mut App) -> Keeper {
    assert!(!cx.has_global::<Engine>(), "런타임은 하나뿐이다");
    let begin = cx.background_executor().now();
    // 한 칸이면 된다. 깨우는 동안 온 소식은 한 번에 처리한다.
    let (wake, woken) = async_channel::bounded(1);
    let runtime = Runtime::new(Now { utc: clock::now_utc(), elapsed: Duration::ZERO }, move || {
        let _ = wake.try_send(());
    });
    cx.set_global(Engine { runtime, begin, hubs: HashMap::new(), jobs: HashMap::new(), alarm: None });
    cx.spawn(async move |cx| {
        while woken.recv().await.is_ok() {
            cx.update(pump);
        }
    })
    .detach();
    Keeper(())
}

impl Keeper {
    /// 띄운다. 같은 id 가 있으면 바꿔 넣는다. 값은 `hub` 로 간다.
    pub fn add(&self, id: &str, source: Box<dyn Source>, hub: Entity<Hub>, cx: &mut App) {
        cx.global_mut::<Engine>().hubs.insert(id.into(), hub);
        enter(cx, |runtime| runtime.add(id, source));
        deliver(cx);
    }

    pub fn remove(&self, id: &str, cx: &mut App) {
        enter(cx, |runtime| runtime.remove(id));
        deliver(cx);
        cx.global_mut::<Engine>().hubs.remove(id);
    }

    /// 저장할 설정. 여기 없거나 멈췄으면 None.
    pub fn config(&self, id: &str, cx: &App) -> Option<Json> {
        cx.global::<Engine>().runtime.config(id)
    }

    pub fn reconfigure(&self, id: &str, config: &Json, cx: &mut App) -> Result<(), String> {
        let result = enter(cx, |runtime| runtime.reconfigure(id, config));
        deliver(cx);
        result
    }

    /// 오류로 멈췄는가. 다시 [`Keeper::add`] 하면 살아난다.
    pub fn is_stopped(&self, id: &str, cx: &App) -> bool {
        cx.global::<Engine>().runtime.is_stopped(id)
    }
}

/// 런타임에서 도는(멈춘 것까지) 데이터소스인가.
pub fn runs(id: &str, cx: &App) -> bool {
    cx.try_global::<Engine>().is_some_and(|e| e.hubs.contains_key(id))
}

pub(crate) fn actions(cx: &App, id: &str) -> Vec<ActionInfo> {
    cx.global::<Engine>().runtime.actions(id)
}

pub(crate) fn invoke(cx: &mut App, id: &str, action: &str, args: &Args) -> Outcome {
    let (job, status) = enter(cx, |runtime| runtime.command(Command::new(id, action, args.clone())));
    let outcome = match status {
        Status::Done(message) => Outcome::Done(message),
        Status::Failed(problem) => Outcome::Failed(problem),
        Status::Running(note) => {
            let progress = Progress::new(note);
            let engine = cx.global_mut::<Engine>();
            engine.jobs.insert(job, (progress.clone(), engine.hubs[id].clone()));
            Outcome::Started(progress)
        }
        Status::Cancelled => Outcome::done(),
    };
    deliver_after(Some(job), cx);
    outcome
}

/// 물음에 답한다. 하겠다고 했으면 시킨 쪽에는 이제 하는 중으로 보인다.
pub(crate) fn answer(job: JobId, yes: bool, cx: &mut App) {
    if let Some(status @ Status::Running(_)) = enter(cx, |runtime| runtime.answer(job, yes)) {
        show(cx.global::<Engine>().jobs.get(&job).cloned(), status, cx);
    }
    deliver(cx);
}

/// 뒤에서 온 소식과 울릴 때가 된 알람을 처리한다. 시간이 지나 낡은 값도 이때 알아챈다.
pub fn pump(cx: &mut App) {
    if cx.has_global::<Engine>() {
        enter(cx, |_| ());
        deliver(cx);
    }
}

/// 런타임에 일을 시키기 전에 시계를 맞춘다. 끝나면 [`deliver`] 로 바뀐 것을 화면에 옮긴다.
fn enter<R>(cx: &mut App, f: impl FnOnce(&mut Runtime) -> R) -> R {
    let time = cx.background_executor().now();
    let engine = cx.global_mut::<Engine>();
    engine.runtime.pump(Now { utc: clock::now_utc(), elapsed: time.saturating_duration_since(engine.begin) });
    f(&mut engine.runtime)
}

fn deliver(cx: &mut App) {
    deliver_after(None, cx);
}

/// 런타임이 낸 소식을 화면에 옮긴다. 플러그인 코드는 이미 끝났으므로 여기서 부르는 것은 화면뿐이다.
/// `told` 는 방금 화면이 시켜서 결과를 이미 돌려받은 일이다.
fn deliver_after(told: Option<JobId>, cx: &mut App) {
    set_alarm(cx);
    for event in cx.global_mut::<Engine>().runtime.take_events() {
        match event {
            Event::Changed { source } => {
                let engine = cx.global::<Engine>();
                let (Some(hub), Some(state)) = (engine.hubs.get(&source).cloned(), engine.runtime.snapshot(&source)) else { continue };
                hub.update(cx, |hub, cx| {
                    hub.state = Snapshot::new(state);
                    cx.notify();
                });
            }
            // 화면이 시킨 일은 끝나기를 기다리는 목록에 있다. 없으면 다른 데이터소스가 시킨 것이다.
            Event::Ask { job, text, .. } => live::ask(text, job, !cx.global::<Engine>().jobs.contains_key(&job), cx),
            Event::Finished { job, status, source } => {
                // 답하기 전에 데이터소스가 없어지거나 멈췄으면 물음도 거둔다.
                live::withdraw(job, cx);
                let waiting = cx.global_mut::<Engine>().jobs.remove(&job);
                if let (None, Status::Failed(problem)) = (&waiting, &status)
                    && told != Some(job)
                {
                    cx.default_global::<live::Failures>().0.push((source, problem.clone()));
                }
                show(waiting, status, cx);
            }
            // 멈춘 까닭은 상태의 연결 자리에 있어서 화면에 보인다.
            Event::Broken { .. } => {}
        }
    }
}

/// 시킨 쪽이 들고 있는 상태를 바꾸고, 지켜보는 위젯이 다시 그리게 한다.
fn show(job: Option<(Progress, Entity<Hub>)>, status: Status, cx: &mut App) {
    if let Some((progress, hub)) = job {
        progress.set(status);
        hub.update(cx, |_, cx| cx.notify());
    }
}

/// 다음 알람에 맞춰 깨어나게 한다.
fn set_alarm(cx: &mut App) {
    let engine = cx.global::<Engine>();
    let next = engine.runtime.next_timer();
    if engine.alarm.as_ref().map(|(at, _)| *at) == next {
        return;
    }
    let passed = cx.background_executor().now().saturating_duration_since(engine.begin);
    let alarm = next.map(|at| {
        let task = cx.spawn(async move |cx| {
            cx.background_executor().timer(at.saturating_sub(passed)).await;
            cx.update(|cx| {
                // 조금 일찍 깼어도 다시 맞추도록 먼저 비운다. 지금 도는 일이 그 자신이라 버리지 않고 놓아 준다.
                if let Some((_, task)) = cx.global_mut::<Engine>().alarm.take() {
                    task.detach();
                }
                pump(cx);
            });
        });
        (at, task)
    });
    cx.global_mut::<Engine>().alarm = alarm;
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use corathing_core::live::{PointInfo, Value, ValueKind, actions};
    use corathing_runtime::{Cx, Message, Reply};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::live::{Running, Sources};

    /// 바로 끝나는 일, 묻고 뒤에서 하는 일, 알람, 고장을 하나씩 가진 데이터소스.
    #[derive(Default)]
    struct Lamp {
        level: f64,
        job: Option<corathing_runtime::Job>,
    }

    impl Source for Lamp {
        fn actions(&self) -> Vec<ActionInfo> {
            vec![ActionInfo::set("값 바꾸기"), ActionInfo::new("slow", "천천히", vec![]).confirm("할까요?")]
        }
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("level", "밝기", ValueKind::Number).writable()]);
            cx.publish("level", Value::Number(self.level));
        }
        fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
            match action {
                actions::SET => {
                    self.level = args[actions::VALUE].as_f64();
                    cx.publish("level", Value::Number(self.level));
                    Reply::done()
                }
                "later" => {
                    cx.after(Duration::from_secs(5), "off");
                    Reply::done()
                }
                "slow" => {
                    self.job = Some(cx.start_job("하는 중"));
                    cx.work("slow", || 50.0);
                    Reply::Started
                }
                _ => panic!("고장"),
            }
        }
        fn timer(&mut self, _name: &str, cx: &mut Cx) {
            cx.publish("level", Value::Number(0.0));
        }
        fn received(&mut self, message: Message, cx: &mut Cx) {
            cx.publish("level", Value::Number(*message.downcast::<f64>().unwrap()));
            self.job.take().unwrap().done("했어요", cx);
        }
        fn config(&self) -> Option<Json> {
            Some(json!({ "level": self.level }))
        }
    }

    fn set(value: f64) -> Args {
        [(actions::POINT.to_string(), Value::Text("level".into())), (actions::VALUE.to_string(), Value::Number(value))].into()
    }

    fn level(cx: &mut TestAppContext) -> f64 {
        cx.update(|cx| live::hub(cx, "ds1").unwrap().read(cx).state.latest("level").unwrap().as_f64())
    }

    /// 데이터소스 하나를 띄우고, 상태가 바뀔 때마다 세는 수를 같이 준다.
    fn lamp(cx: &mut TestAppContext) -> (Rc<Keeper>, Rc<Cell<usize>>) {
        let redraws = Rc::new(Cell::new(0));
        let count = redraws.clone();
        let keeper = cx.update(|cx| {
            let keeper = install(cx);
            let hub = Hub::new(cx);
            cx.observe(&hub, move |_, _| count.set(count.get() + 1)).detach();
            keeper.add("ds1", Box::new(Lamp::default()), hub.clone(), cx);
            cx.set_global(Sources(vec![Running { id: "ds1".into(), kind: "test.lamp".into(), name: "등".into(), hub }]));
            keeper
        });
        cx.run_until_parked();
        (Rc::new(keeper), redraws)
    }

    /// 뒤에서 하는 일은 진짜 스레드에서 돌아서, 끝날 때까지 기다린다.
    fn wait(outcome: &Outcome, cx: &mut TestAppContext) {
        for _ in 0..1000 {
            cx.run_until_parked();
            if !outcome.running() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("일이 끝나지 않는다");
    }

    #[test]
    fn a_quick_action_shows_before_the_call_returns() {
        let mut cx = TestAppContext::single();
        let (keeper, redraws) = lamp(&mut cx);
        let before = redraws.get();
        cx.update(|cx| {
            for value in [10.0, 20.0, 30.0] {
                assert_eq!(live::invoke(cx, "ds1", actions::SET, &set(value)).status(), Status::Done(None));
                assert_eq!(live::hub(cx, "ds1").unwrap().read(cx).state.latest("level"), Some(&Value::Number(value)));
            }
            assert_eq!(keeper.config("ds1", cx), Some(json!({ "level": 30.0 })));
            assert_eq!(live::actions_of(cx, "ds1").len(), 2);
        });
        assert!(redraws.get() > before);
    }

    #[test]
    fn a_question_holds_the_action_until_it_is_answered() {
        let mut cx = TestAppContext::single();
        lamp(&mut cx);
        let ask = |cx: &mut TestAppContext| cx.update(|cx| live::invoke(cx, "ds1", "slow", &Args::new()));
        let waiting = || Status::Running("확인을 기다리는 중".into());

        // 새로 물으면 앞의 것은 그만둔다.
        let (first, second) = (ask(&mut cx), ask(&mut cx));
        assert_eq!((first.status(), second.status()), (Status::Cancelled, waiting()));
        cx.update(|cx| {
            assert_eq!(live::pending_question(cx).unwrap().text, "할까요?");
            live::answer(false, cx);
            assert!(live::pending_question(cx).is_none());
        });
        assert_eq!((second.status(), level(&mut cx)), (Status::Cancelled, 0.0));

        let third = ask(&mut cx);
        cx.update(|cx| live::answer(true, cx));
        assert_eq!(third.status(), Status::Running("하는 중".into()));
        wait(&third, &mut cx);
        assert_eq!((third.status(), level(&mut cx)), (Status::Done(Some("했어요".into())), 50.0));
    }

    #[test]
    fn removing_a_source_takes_its_question_away() {
        let mut cx = TestAppContext::single();
        let (keeper, _) = lamp(&mut cx);
        let outcome = cx.update(|cx| live::invoke(cx, "ds1", "slow", &Args::new()));
        cx.update(|cx| {
            keeper.remove("ds1", cx);
            assert!(live::pending_question(cx).is_none());
            assert!(!runs("ds1", cx));
        });
        assert!(outcome.failed());
    }

    #[test]
    fn what_a_rule_asks_waits_in_line_and_its_failures_are_told() {
        /// 띄우자마자 등에 시킨다.
        struct Rule(Vec<&'static str>);
        impl Source for Rule {
            fn start(&mut self, cx: &mut Cx) {
                for action in &self.0 {
                    cx.command(Command::new("ds1", *action, Args::new()));
                }
            }
        }
        let mut cx = TestAppContext::single();
        let (keeper, _) = lamp(&mut cx);
        cx.update(|cx| {
            let hub = Hub::new(cx);
            keeper.add("ds2", Box::new(Rule(vec!["slow"])), hub.clone(), cx);
            assert!(live::pending_question(cx).unwrap().from_source);
            // 사람이 시킨 것을 먼저 묻고, 규칙의 물음은 남아 있다.
            let mine = live::invoke(cx, "ds1", "slow", &Args::new());
            assert!(!live::pending_question(cx).unwrap().from_source);
            live::answer(false, cx);
            assert_eq!(mine.status(), Status::Cancelled);
            assert!(live::pending_question(cx).unwrap().from_source);
            // 같은 물음은 겹쳐 묻지 않는다.
            keeper.add("ds2", Box::new(Rule(vec!["slow", "slow"])), hub.clone(), cx);
            live::answer(false, cx);
            assert!(live::pending_question(cx).is_none());

            assert!(live::invoke(cx, "ds7", "slow", &Args::new()).failed());
            assert!(cx.try_global::<live::Failures>().is_none(), "화면이 시킨 것은 그 자리에 보인다");
            keeper.add("ds2", Box::new(Rule(vec!["boom"])), hub, cx);
            let failures = &cx.global::<live::Failures>().0;
            assert_eq!(failures.len(), 1);
            assert!(failures[0].0 == "ds1" && failures[0].1.contains("고장"));
        });
    }

    #[test]
    fn timers_wake_the_screen() {
        let mut cx = TestAppContext::single();
        lamp(&mut cx);
        cx.update(|cx| {
            live::invoke(cx, "ds1", actions::SET, &set(30.0));
            live::invoke(cx, "ds1", "later", &Args::new());
        });
        cx.executor().advance_clock(Duration::from_millis(4900));
        cx.run_until_parked();
        assert_eq!(level(&mut cx), 30.0);
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(level(&mut cx), 0.0);
    }

    #[test]
    fn a_broken_source_keeps_its_value_and_can_be_started_again() {
        let mut cx = TestAppContext::single();
        let (keeper, _) = lamp(&mut cx);
        cx.update(|cx| {
            live::invoke(cx, "ds1", actions::SET, &set(30.0));
            assert!(live::invoke(cx, "ds1", "boom", &Args::new()).failed());
            assert!(keeper.is_stopped("ds1", cx) && keeper.config("ds1", cx).is_none());
            assert!(keeper.reconfigure("ds1", &Json::Null, cx).is_err());
            let hub = live::hub(cx, "ds1").unwrap();
            assert!(hub.read(cx).state.link().trouble().unwrap().contains("고장"));
            assert!(live::stale_note(&hub.read(cx).state, "level").is_some());
            keeper.add("ds1", Box::new(Lamp { level: 30.0, job: None }), hub.clone(), cx);
            assert!(!keeper.is_stopped("ds1", cx));
            assert_eq!((hub.read(cx).state.link().trouble(), live::stale_note(&hub.read(cx).state, "level")), (None, None));
        });
        assert_eq!(level(&mut cx), 30.0);
    }
}
