//! 데이터소스를 모두 들고, 시킨 일과 뒤에서 온 소식과 시계를 하나씩 처리한다.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use corathing_core::live::{ActionInfo, Link, LiveState};
use serde_json::Value as Json;

use crate::guard::catch;
use crate::source::{Body, Cx, Effect, Inputs, Mail, Post, Reply, Seen, Source, Work};
use crate::{Command, Event, JobId, Now, PointRef, Status, rules};

/// 값 하나가 바뀌어 잇달아 일어날 수 있는 단계. 서로 부르는 규칙이 앱을 멈추지 않게 한다.
const MAX_CHAIN: usize = 16;

/// 한 번에 처리할 소식. 쉬지 않고 보내는 장치가 있어도 화면이 그릴 틈을 준다. 남은 것은 곧 이어서 한다.
const MAX_MAILS: usize = 256;

struct Slot {
    /// 고장 나서 멈췄으면 None.
    source: Option<Box<dyn Source>>,
    state: Arc<LiveState>,
    /// 알람 이름 → 울릴 때 ([`Now::elapsed`]).
    timers: BTreeMap<String, Duration>,
    /// 일 이름 → 도는 중인 일.
    working: BTreeMap<String, Working>,
    /// 지켜보는 값을 마지막으로 알려 준 모습.
    seen: BTreeMap<PointRef, Seen>,
    born: u64,
}

/// 뒤에서 도는 일 하나와 그 뒤에 기다리는 일.
struct Working {
    round: u64,
    waiting: VecDeque<Work>,
}

/// 아직 끝나지 않은 일.
struct Running {
    source: String,
    /// 하는 동안 보일 글. 아직 시작하지 않았으면 None.
    note: Option<String>,
    /// 답을 기다리는 일이면 그 내용.
    asking: Option<Command>,
}

pub struct Runtime {
    slots: BTreeMap<String, Slot>,
    now: Now,
    last_born: u64,
    last_round: u64,
    last_job: JobId,
    jobs: HashMap<JobId, Running>,
    /// 데이터소스가 다른 데이터소스에 시킨 일: (시킨 쪽, 일).
    commands: Vec<(String, Command)>,
    changed: BTreeSet<String>,
    events: Vec<Event>,
    mails: Receiver<Mail>,
    post: Sender<Mail>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Runtime {
    /// `wake` 는 뒤에서 소식이 올 때 아무 스레드에서나 불린다. 곧 [`Runtime::pump`] 를 부르게 하면 된다.
    pub fn new(now: Now, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (post, mails) = channel();
        Runtime {
            slots: BTreeMap::new(),
            now,
            last_born: 0,
            last_round: 0,
            last_job: 0,
            jobs: HashMap::new(),
            commands: Vec::new(),
            changed: BTreeSet::new(),
            events: Vec::new(),
            mails,
            post,
            wake: Arc::new(wake),
        }
    }

    /// 데이터소스를 띄운다. 같은 id 가 있으면 바꿔 넣는다 (고장 난 것을 다시 켤 때도).
    /// 띄우는 차례는 상관없다. 지켜보는 데이터소스가 나중에 떠도 그때 알려 준다.
    pub fn add(&mut self, id: &str, source: Box<dyn Source>) {
        self.discard(id, "데이터소스를 다시 띄웠어요");
        self.last_born += 1;
        let slot = Slot {
            source: Some(source),
            state: Arc::new(LiveState::new()),
            timers: BTreeMap::new(),
            working: BTreeMap::new(),
            seen: BTreeMap::new(),
            born: self.last_born,
        };
        self.slots.insert(id.into(), slot);
        self.changed.insert(id.into());
        self.enter(id, None, |source, cx| source.start(cx));
        self.settle();
    }

    pub fn remove(&mut self, id: &str) {
        self.discard(id, "데이터소스를 지웠어요");
        self.changed.remove(id);
        self.settle();
    }

    fn discard(&mut self, id: &str, reason: &str) {
        let Some(slot) = self.slots.remove(id) else { return };
        self.fail_jobs(id, reason);
        // 버리면서 부르는 코드(Drop)도 플러그인의 것이다.
        let _ = catch(move || drop(slot));
    }

    /// 화면이 그릴 상태. 복사하지 않고 같이 들고, 다음에 바뀔 때만 복사된다.
    pub fn snapshot(&self, id: &str) -> Option<Arc<LiveState>> {
        self.slots.get(id).map(|s| s.state.clone())
    }

    /// 할 수 있는 일. 목록에서 만든 일까지. 없거나 멈춘 데이터소스는 비어 있다.
    pub fn actions(&self, id: &str) -> Vec<ActionInfo> {
        self.try_actions(id).unwrap_or_default()
    }

    fn try_actions(&self, id: &str) -> Result<Vec<ActionInfo>, String> {
        let Some(slot) = self.slots.get(id) else { return Ok(Vec::new()) };
        let Some(source) = &slot.source else { return Ok(Vec::new()) };
        Ok(rules::with_item_actions(catch(|| source.actions())?, &slot.state))
    }

    /// 저장할 설정. 멈췄거나 내지 못하면 None 이고, 부르는 쪽은 마지막으로 받은 것을 그대로 둔다.
    pub fn config(&self, id: &str) -> Option<Json> {
        let source = self.slots.get(id)?.source.as_ref()?;
        catch(|| source.config()).ok().flatten()
    }

    /// 오류로 멈췄는가. 없는 데이터소스는 아니다.
    pub fn is_stopped(&self, id: &str) -> bool {
        self.slots.get(id).is_some_and(|s| s.source.is_none())
    }

    pub fn reconfigure(&mut self, id: &str, config: &Json) -> Result<(), String> {
        match self.slots.get(id) {
            None => return Err(missing(id)),
            Some(slot) if slot.source.is_none() => return Err(STOPPED.into()),
            Some(_) => {}
        }
        let before = self.events.len();
        self.enter(id, None, |source, cx| source.reconfigure(config, cx));
        let broken = self.events[before..].iter().find_map(|e| match e {
            Event::Broken { source, error } if source == id => Some(error.clone()),
            _ => None,
        });
        self.settle();
        broken.map_or(Ok(()), Err)
    }

    /// 일을 시킨다. 바로 끝나는 일이면 끝난 상태를 돌려주고, 아니면 끝날 때 [`Event::Finished`] 가 온다.
    /// 시각은 마지막 [`Runtime::pump`] 때의 것을 쓴다. 쉬고 있었으면 먼저 [`Runtime::pump`] 를 부른다. 다른 함수도 같다.
    pub fn command(&mut self, command: Command) -> (JobId, Status) {
        let job = self.run(command);
        let status = self.status_of(job);
        self.settle();
        (job, status)
    }

    /// 물음([`Event::Ask`])에 답하고 그 일의 상태를 돌려준다. 이미 답했거나 없어진 물음이면 아무 일도 하지 않고 None.
    pub fn answer(&mut self, job: JobId, yes: bool) -> Option<Status> {
        let running = self.jobs.get_mut(&job)?;
        let command = running.asking.take()?;
        if yes {
            running.note = None;
            self.start(job, command);
        } else {
            self.finish(job, Status::Cancelled);
        }
        let status = self.status_of(job);
        self.settle();
        Some(status)
    }

    /// 뒤에서 온 소식과 울릴 때가 된 알람을 처리한다. 소식이 아주 많으면 일부만 하고 다시 깨워 달라고 한다.
    pub fn pump(&mut self, now: Now) {
        self.now = now;
        for count in 1.. {
            let Ok(mail) = self.mails.try_recv() else { break };
            self.open(mail);
            if count == MAX_MAILS {
                (self.wake)();
                break;
            }
        }
        for id in self.ids() {
            let Some(slot) = self.slots.get_mut(&id) else { continue };
            let due: Vec<String> = slot.timers.iter().filter(|(_, at)| **at <= now.elapsed).map(|(name, _)| name.clone()).collect();
            slot.timers.retain(|_, at| *at > now.elapsed);
            for name in due {
                self.enter(&id, None, |source, cx| source.timer(&name, cx));
            }
        }
        self.settle();
    }

    /// 다음 알람이 울릴 때 ([`Now::elapsed`]). 이때까지 소식이 없어도 [`Runtime::pump`] 를 불러야 한다.
    /// 시간이 지나 옛 값이 되는 것(`fresh_for`)은 알람이 아니라서, 알람이 없어도 몇 초에 한 번은 부른다.
    pub fn next_timer(&self) -> Option<Duration> {
        self.slots.values().flat_map(|s| s.timers.values()).min().copied()
    }

    /// 쌓인 소식을 꺼낸다. 상태가 바뀐 것을 먼저 줘서, 일이 끝났다고 보일 때는 값도 새것이다.
    pub fn take_events(&mut self) -> Vec<Event> {
        let changed = std::mem::take(&mut self.changed).into_iter().map(|source| Event::Changed { source });
        changed.chain(std::mem::take(&mut self.events)).collect()
    }

    fn ids(&self) -> Vec<String> {
        self.slots.keys().cloned().collect()
    }

    fn open(&mut self, mail: Mail) {
        let Some(slot) = self.slots.get_mut(&mail.source).filter(|s| s.born == mail.born) else { return };
        let message = match mail.body {
            Body::Message(message) => message,
            Body::Lost(job) => return self.finish(job, Status::Failed(LOST.into())),
            Body::Worked { name, round, result } => {
                let Some(working) = slot.working.get_mut(&name).filter(|w| w.round == round) else { return };
                match working.waiting.pop_front() {
                    Some(next) => work_behind(name, round, next, self.post_of(&mail.source, mail.born)),
                    None => drop(slot.working.remove(&name)),
                }
                match result {
                    Ok(message) => message,
                    Err(error) => return self.broke(&mail.source, error),
                }
            }
        };
        self.enter(&mail.source, None, |source, cx| source.received(message, cx));
    }

    fn run(&mut self, command: Command) -> JobId {
        self.last_job += 1;
        let job = self.last_job;
        self.jobs.insert(job, Running { source: command.source.clone(), note: None, asking: None });
        let info = match self.try_actions(&command.source) {
            Ok(all) => all.into_iter().find(|a| a.id == command.action),
            Err(error) => {
                self.broke(&command.source, error);
                return job;
            }
        };
        if let Some(problem) = info.as_ref().and_then(|info| rules::problem_in(&command.args, info)) {
            self.finish(job, Status::Failed(problem));
            return job;
        }
        let slot = self.slots.get(&command.source);
        let question = slot.and_then(|s| rules::question(&s.state, info.as_ref(), &command.action, &command.args));
        match question {
            Some(text) => {
                self.events.push(Event::Ask { job, source: command.source.clone(), text });
                let source = command.source.clone();
                self.jobs.insert(job, Running { source, note: Some("확인을 기다리는 중".into()), asking: Some(command) });
            }
            None => self.start(job, command),
        }
        job
    }

    fn start(&mut self, job: JobId, command: Command) {
        match self.slots.get(&command.source) {
            None => return self.finish(job, Status::Failed(missing(&command.source))),
            Some(slot) if slot.source.is_none() => {
                return self.finish(job, Status::Failed(STOPPED.into()));
            }
            Some(_) => {}
        }
        // None 이면 고장 난 것이고, 그때 하던 일은 이미 실패로 끝났다.
        let Some(reply) = self.enter(&command.source, Some(job), |source, cx| source.invoke(&command.action, &command.args, cx)) else { return };
        match reply {
            Reply::Done(message) => self.finish(job, Status::Done(message)),
            Reply::Failed(problem) => self.finish(job, Status::Failed(problem)),
            Reply::Started if self.jobs.get(&job).is_some_and(|j| j.note.is_none()) => self.finish(job, Status::Failed(LOST.into())),
            Reply::Started => {}
        }
    }

    fn status_of(&self, job: JobId) -> Status {
        if let Some(running) = self.jobs.get(&job) {
            return Status::Running(running.note.clone().unwrap_or_default());
        }
        let ended = self.events.iter().rev().find_map(|e| match e {
            Event::Finished { job: ended, status, .. } if *ended == job => Some(status.clone()),
            _ => None,
        });
        ended.unwrap_or(Status::Failed(LOST.into()))
    }

    /// 이미 끝난 일이면 아무 일도 하지 않는다.
    fn finish(&mut self, job: JobId, status: Status) {
        if let Some(running) = self.jobs.remove(&job) {
            self.events.push(Event::Finished { job, source: running.source, status });
        }
    }

    fn fail_jobs(&mut self, source: &str, reason: &str) {
        let mut jobs: Vec<JobId> = self.jobs.iter().filter(|(_, j)| j.source == source).map(|(id, _)| *id).collect();
        jobs.sort_unstable();
        for job in jobs {
            self.finish(job, Status::Failed(reason.into()));
        }
    }

    fn post_of(&self, source: &str, born: u64) -> Post {
        Post { source: source.into(), born, mails: self.post.clone(), wake: self.wake.clone() }
    }

    /// 데이터소스의 코드로 들어가는 문. 멈춘 것이거나 들어갔다가 고장 났으면 None.
    fn enter<R>(&mut self, id: &str, job: Option<JobId>, f: impl FnOnce(&mut dyn Source, &mut Cx) -> R) -> Option<R> {
        let post = self.post_of(id, self.slots.get(id)?.born);
        let slot = self.slots.get_mut(id)?;
        let source = slot.source.as_deref_mut()?;
        let mut cx = Cx { now: self.now, state: &mut slot.state, changed: false, job, effects: Vec::new(), post: post.clone() };
        let result = catch(|| f(source, &mut cx));
        let (changed, effects) = (cx.changed, cx.effects);
        if changed {
            self.changed.insert(id.into());
        }
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.broke(id, error);
                return None;
            }
        };
        for effect in effects {
            self.apply(id, effect, &post);
        }
        Some(result)
    }

    fn apply(&mut self, id: &str, effect: Effect, post: &Post) {
        match effect {
            Effect::Finish(job, status) => return self.finish(job, status),
            Effect::StartJob(job, note) => {
                if let Some(running) = self.jobs.get_mut(&job) {
                    running.note = Some(note);
                }
                return;
            }
            Effect::Command(command) => return self.commands.push((id.into(), command)),
            Effect::Timer(..) | Effect::CancelTimer(_) | Effect::Work(..) | Effect::CancelWork(_) => {}
        }
        let Some(slot) = self.slots.get_mut(id) else { return };
        match effect {
            Effect::Timer(name, delay) => drop(slot.timers.insert(name, self.now.elapsed + delay)),
            Effect::CancelTimer(name) => drop(slot.timers.remove(&name)),
            Effect::Work(name, work) => match slot.working.get_mut(&name) {
                Some(working) => working.waiting.push_back(work),
                None => {
                    self.last_round += 1;
                    slot.working.insert(name.clone(), Working { round: self.last_round, waiting: VecDeque::new() });
                    work_behind(name, self.last_round, work, post.clone());
                }
            },
            Effect::CancelWork(name) => drop(slot.working.remove(&name)),
            _ => {}
        }
    }

    /// 데이터소스 하나를 멈춘다. 버리면서 연결과 스레드도 끝나게 한다. 마지막 값은 옛 값으로 남는다.
    fn broke(&mut self, id: &str, error: String) {
        let Some(slot) = self.slots.get_mut(id) else { return };
        let Some(source) = slot.source.take() else { return };
        slot.timers.clear();
        slot.working.clear();
        Arc::make_mut(&mut slot.state).set_link(Link::Down { reason: format!("오류로 멈췄어요: {error}") }, self.now.utc);
        let _ = catch(move || drop(source));
        self.changed.insert(id.into());
        self.fail_jobs(id, &format!("플러그인 오류로 하지 못했어요: {error}"));
        self.events.push(Event::Broken { source: id.into(), error });
    }

    fn look(&self, point: &PointRef) -> Seen {
        let Some(slot) = self.slots.get(&point.source) else { return Seen::default() };
        Seen { reading: slot.state.reading(&point.point).cloned(), stale_since: slot.state.stale_since(&point.point, self.now.utc) }
    }

    /// 바뀐 값을 지켜보는 데이터소스에 알리고, 그들이 시킨 일을 한다. 잠잠해질 때까지 되풀이한다.
    fn settle(&mut self) {
        // 이번에 일을 시킨 적이 있는 데이터소스.
        let mut callers: BTreeSet<String> = BTreeSet::new();
        let mut step = 0;
        'settling: loop {
            let mut busy = false;
            for id in self.ids() {
                let Some(source) = self.slots.get(&id).and_then(|s| s.source.as_ref()) else { continue };
                let points = match catch(|| source.inputs()) {
                    Ok(points) => points,
                    Err(error) => {
                        self.broke(&id, error);
                        continue;
                    }
                };
                let now: BTreeMap<PointRef, Seen> = points.into_iter().map(|p| (p.clone(), self.look(&p))).collect();
                let Some(slot) = self.slots.get(&id) else { continue };
                let same = now.len() == slot.seen.len() && now.iter().zip(&slot.seen).all(|((a, x), (b, y))| a == b && x.same_as(y));
                let read_again = same && now.values().zip(slot.seen.values()).any(|(x, y)| x.read_at() != y.read_at());
                if same && !read_again {
                    continue;
                }
                busy = true;
                // 돌고 도는 계산을 먼저, 그다음 일을 시키는 쪽을 멈춘다. 나머지는 지켜보기만 했을 수 있어 더 기다린다.
                let patience = if step < MAX_CHAIN { usize::MAX } else if self.feeds_itself(&id) { MAX_CHAIN } else if callers.contains(&id) { MAX_CHAIN + 1 } else { MAX_CHAIN * 2 };
                if step >= patience {
                    self.broke(&id, "서로 부르는 일이 끝나지 않아요".into());
                    // 하나만 멈추면 나머지는 잠잠해질 수 있다. 처음부터 다시 본다.
                    step = 0;
                    continue 'settling;
                }
                if let Some(slot) = self.slots.get_mut(&id) {
                    slot.seen = now.clone();
                }
                self.enter(&id, None, |source, cx| match read_again {
                    true => source.inputs_read(&Inputs(now), cx),
                    false => source.inputs_changed(&Inputs(now), cx),
                });
            }
            for (caller, command) in std::mem::take(&mut self.commands) {
                busy = true;
                callers.insert(caller);
                self.run(command);
            }
            if !busy {
                return;
            }
            step += 1;
        }
    }

    /// 지켜보는 것을 따라가면 자기가 나오는가.
    fn feeds_itself(&self, id: &str) -> bool {
        let watched = |id: &str| self.slots.get(id).into_iter().flat_map(|s| s.seen.keys().map(|p| p.source.as_str()));
        let mut found: Vec<&str> = watched(id).collect();
        let mut next = 0;
        while let Some(source) = found.get(next).copied() {
            if source == id {
                return true;
            }
            for more in watched(source) {
                if !found.contains(&more) {
                    found.push(more);
                }
            }
            next += 1;
        }
        false
    }
}

const LOST: &str = "끝났는지 알 수 없어요";
const STOPPED: &str = "오류로 멈췄어요. 데이터소스 창에서 다시 켜 주세요";

fn missing(id: &str) -> String {
    format!("데이터소스 '{id}' 가 없어요")
}

fn work_behind(name: String, round: u64, work: Work, post: Post) {
    std::thread::spawn(move || {
        let result = catch(work);
        post.put(Body::Worked { name, round, result });
    });
}
