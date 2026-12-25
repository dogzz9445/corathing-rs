//! 데이터소스를 만드는 쪽이 보는 것.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use corathing_core::live::{ActionInfo, Args, Link, LiveState, Reading, Value};
use serde_json::Value as Json;

use crate::{Command, JobId, Now, PointRef, Status};

/// 데이터소스 하나. 모든 함수는 한 번에 하나씩 불리고, 오래 막히면 안 된다. 오래 걸리는 일은 [`Cx::work`] 로 한다.
/// 어느 함수에서든 panic 이 나면 이 데이터소스만 멈춘다.
pub trait Source: Send {
    /// 할 수 있는 일. 고칠 수 있는 목록이 하나면 항목을 더하고 고치고 지우는 일은 런타임이 붙인다.
    fn actions(&self) -> Vec<ActionInfo> {
        Vec::new()
    }

    /// 지켜볼 다른 데이터소스의 값. 바뀌면 [`Source::inputs_changed`] 를 부른다. 설정에 따라 달라져도 된다.
    fn inputs(&self) -> Vec<PointRef> {
        Vec::new()
    }

    /// 띄운 뒤 한 번. 포인트와 목록을 알리고 첫 일을 시작한다.
    fn start(&mut self, cx: &mut Cx);

    /// 일을 시킨다. 오래 걸리면 [`Cx::start_job`] 으로 받은 것을 들고 있다가 끝날 때 알리고 [`Reply::Started`] 를 돌려준다.
    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        let _ = (args, cx);
        Reply::fail(format!("'{action}' 는 할 수 없는 일이에요"))
    }

    /// [`Cx::after`] 로 맞춘 때가 됐다.
    fn timer(&mut self, name: &str, cx: &mut Cx) {
        let _ = (name, cx);
    }

    /// [`Cx::work`] 가 돌려준 것이나 [`Outbox::send`] 로 보낸 것. `message.downcast::<T>()` 로 꺼낸다.
    fn received(&mut self, message: Message, cx: &mut Cx) {
        let _ = (message, cx);
    }

    /// 지켜보는 값이 바뀌었거나, 옛 값이 됐거나, 다시 지금 값이 됐다. 읽은 때만 바뀐 것은 [`Source::inputs_read`] 로 알린다.
    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let _ = (inputs, cx);
    }

    /// 지켜보는 값을 다시 읽었는데 값은 모두 그대로다. 하나라도 바뀌었으면 [`Source::inputs_changed`] 만 부른다.
    /// 읽은 때는 초 단위라서 많아야 1초에 한 번이다. 읽을 때마다 무엇을 하는 쪽(그래프)만 쓴다.
    fn inputs_read(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let _ = (inputs, cx);
    }

    /// 저장할 설정 (변수 값, 할 일처럼 바뀐 내용 포함). None 이면 원래 설정을 그대로 둔다.
    fn config(&self) -> Option<Json> {
        None
    }

    /// 설정을 바꿨다.
    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        let _ = (config, cx);
    }
}

/// 시킨 일에 대한 대답.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Done(Option<String>),
    Failed(String),
    /// [`Cx::start_job`] 으로 시작했고 나중에 끝을 알린다.
    Started,
}

impl Reply {
    pub fn done() -> Self {
        Reply::Done(None)
    }

    pub fn done_with(message: impl Into<String>) -> Self {
        Reply::Done(Some(message.into()))
    }

    pub fn fail(problem: impl Into<String>) -> Self {
        Reply::Failed(problem.into())
    }
}

impl From<Result<Option<String>, String>> for Reply {
    fn from(result: Result<Option<String>, String>) -> Self {
        result.map_or_else(Reply::Failed, Reply::Done)
    }
}

/// 뒤에서 온 소식. 종류는 데이터소스가 정한다.
pub type Message = Box<dyn Any + Send>;

pub(crate) type Work = Box<dyn FnOnce() -> Message + Send>;

/// 뒤에서 런타임으로 오는 우편.
pub(crate) struct Mail {
    pub source: String,
    /// 몇 번째로 띄운 데이터소스가 보냈는지. 지웠거나 다시 띄운 뒤에 온 옛 소식을 가려낸다.
    pub born: u64,
    pub body: Body,
}

pub(crate) enum Body {
    Message(Message),
    /// 이름 붙은 일이 끝났다. Err 는 panic. `round` 는 [`Cx::cancel_work`] 전에 시작한 것을 가려낸다.
    Worked { name: String, round: u64, result: Result<Message, String> },
    /// 끝을 알리지 않고 버려진 일.
    Lost(JobId),
}

/// 우편을 넣고 화면을 깨운다.
#[derive(Clone)]
pub(crate) struct Post {
    pub source: String,
    pub born: u64,
    pub mails: Sender<Mail>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl Post {
    pub fn put(&self, body: Body) -> bool {
        let sent = self.mails.send(Mail { source: self.source.clone(), born: self.born, body }).is_ok();
        if sent {
            (self.wake)();
        }
        sent
    }
}

/// 연결을 맡은 스레드가 들고 있다가 소식을 보내는 곳. 보낸 것은 [`Source::received`] 로 온다.
#[derive(Clone)]
pub struct Outbox(pub(crate) Post);

impl Outbox {
    /// 런타임이 없어졌으면 false. 데이터소스를 지운 것은 여기서 알 수 없으니, 스레드는 데이터소스가 버려질 때 멈추게 한다.
    pub fn send<T: Any + Send>(&self, message: T) -> bool {
        self.0.put(Body::Message(Box::new(message)))
    }
}

/// 끝을 알려야 하는 일. 알리지 않고 버리면 실패로 남는다.
pub struct Job {
    id: Option<JobId>,
    post: Post,
}

impl Job {
    pub fn done(self, message: impl Into<String>, cx: &mut Cx) {
        self.finish(Status::Done(Some(message.into())), cx);
    }

    pub fn fail(self, problem: impl Into<String>, cx: &mut Cx) {
        self.finish(Status::Failed(problem.into()), cx);
    }

    pub fn finish_with(self, result: Result<String, String>, cx: &mut Cx) {
        match result {
            Ok(message) => self.done(message, cx),
            Err(problem) => self.fail(problem, cx),
        }
    }

    fn finish(mut self, status: Status, cx: &mut Cx) {
        if let Some(id) = self.id.take() {
            cx.effects.push(Effect::Finish(id, status));
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.post.put(Body::Lost(id));
        }
    }
}

pub(crate) enum Effect {
    StartJob(JobId, String),
    Finish(JobId, Status),
    Timer(String, Duration),
    CancelTimer(String),
    Work(String, Work),
    CancelWork(String),
    Command(Command),
}

/// 데이터소스가 할 수 있는 것 전부.
pub struct Cx<'a> {
    pub(crate) now: Now,
    pub(crate) state: &'a mut Arc<LiveState>,
    pub(crate) changed: bool,
    pub(crate) job: Option<JobId>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) post: Post,
}

impl Cx<'_> {
    /// 지금 (UTC 초).
    pub fn now(&self) -> i64 {
        self.now.utc
    }

    pub fn state(&self) -> &LiveState {
        self.state
    }

    /// 포인트, 목록, 안내 글을 고친다. 화면에 바뀌었다고 알린다.
    pub fn state_mut(&mut self) -> &mut LiveState {
        self.changed = true;
        Arc::make_mut(self.state)
    }

    pub fn publish(&mut self, point: &str, value: Value) {
        let now = self.now.utc;
        self.state_mut().publish(point, value, now);
    }

    /// 읽은 것을 한 번에 낸다. 읽지 못한 것은 까닭을 준다. 그 값은 지워지지 않고 옛 값이 된다.
    pub fn publish_results(&mut self, updates: impl IntoIterator<Item = (String, Result<Value, String>)>) {
        let now = self.now.utc;
        for (point, result) in updates {
            match result {
                Ok(value) => self.state_mut().publish(&point, value, now),
                Err(problem) => self.state_mut().fail(&point, problem, now),
            }
        }
    }

    /// 장치와의 연결 상태를 바꾼다. 끊기면 모든 값이 옛 값으로 보인다.
    pub fn set_link(&mut self, link: Link) {
        let now = self.now.utc;
        self.state_mut().set_link(link, now);
    }

    /// 지금 시킨 일을 나중에 끝낸다. `note` 는 하는 동안 보일 글. [`Source::invoke`] 안에서만 뜻이 있다.
    pub fn start_job(&mut self, note: impl Into<String>) -> Job {
        let id = self.job.take();
        if let Some(id) = id {
            self.effects.push(Effect::StartJob(id, note.into()));
        }
        Job { id, post: self.post.clone() }
    }

    /// 이만큼 지나면 [`Source::timer`] 를 부른다. 이름이 같은 알람은 하나뿐이고, 다시 맞추면 앞의 것은 없어진다.
    pub fn after(&mut self, delay: Duration, name: &str) {
        self.effects.push(Effect::Timer(name.into(), delay));
    }

    pub fn cancel_timer(&mut self, name: &str) {
        self.effects.push(Effect::CancelTimer(name.into()));
    }

    /// 막히는 일을 뒤에서 하고, 돌려준 것을 [`Source::received`] 로 받는다.
    ///
    /// 이름이 같은 일은 시킨 차례대로 하나씩 한다. 먼저 시작해서 늦게 끝난 읽기가 새 값을 덮지 않게 하려는 것이다.
    /// 일정한 간격으로 읽을 때는 앞의 것을 받은 다음에 [`Cx::after`] 를 맞춰야 느린 장치에서 밀리지 않는다.
    pub fn work<T: Any + Send>(&mut self, name: &str, work: impl FnOnce() -> T + Send + 'static) {
        self.effects.push(Effect::Work(name.into(), Box::new(move || Box::new(work()))));
    }

    /// 이 이름으로 시킨 일을 모두 잊는다. 이미 도는 것은 끝까지 돌지만 그 소식은 오지 않고, 새로 시킨 일은 기다리지 않고 시작한다.
    /// 설정을 바꿔 다시 읽을 때 쓴다. 예전 주소에서 늦게 온 답이 새 값을 덮지 않는다.
    pub fn cancel_work(&mut self, name: &str) {
        self.effects.push(Effect::CancelWork(name.into()));
    }

    /// 직접 띄운 스레드가 소식을 보낼 곳.
    pub fn outbox(&self) -> Outbox {
        Outbox(self.post.clone())
    }

    /// 다른 데이터소스에 일을 시킨다. 지금 함수가 끝난 뒤에 한다. 먼저 물어야 하는 일은 여기서 시켜도 묻는다.
    pub fn command(&mut self, command: Command) {
        self.effects.push(Effect::Command(command));
    }
}

/// 지켜보는 값 하나의 모습.
#[derive(Debug, Clone, Default)]
pub(crate) struct Seen {
    pub reading: Option<Reading>,
    pub stale_since: Option<i64>,
}

impl Seen {
    /// 읽은 때만 다르면 같은 것으로 본다.
    pub fn same_as(&self, other: &Seen) -> bool {
        let same_reading = match (&self.reading, &other.reading) {
            (Some(a), Some(b)) => same_value(&a.value, &b.value) && a.problem == b.problem,
            (None, None) => true,
            _ => false,
        };
        same_reading && self.stale_since.is_some() == other.stale_since.is_some()
    }

    pub fn read_at(&self) -> Option<i64> {
        self.reading.as_ref().map(|r| r.at)
    }
}

/// NaN 은 자기와도 다르다고 나온다. 그대로 비교하면 늘 바뀐 값이라 지켜보는 쪽이 끝나지 않는다.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a == b || a.is_nan() && b.is_nan(),
        (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b)),
        _ => a == b,
    }
}

/// 지켜보는 값들의 지금 모습.
pub struct Inputs(pub(crate) BTreeMap<PointRef, Seen>);

impl Inputs {
    /// 마지막 읽기. 데이터소스나 포인트가 없으면 None.
    pub fn reading(&self, point: &PointRef) -> Option<&Reading> {
        self.0.get(point)?.reading.as_ref()
    }

    /// 옛 값이면 그 값을 읽은 때.
    pub fn stale_since(&self, point: &PointRef) -> Option<i64> {
        self.0.get(point)?.stale_since
    }

    /// 지금 믿을 수 있는 값. 옛 값이거나 값이 없으면 None.
    pub fn fresh(&self, point: &PointRef) -> Option<&Value> {
        let seen = self.0.get(point).filter(|s| s.stale_since.is_none())?;
        let reading = seen.reading.as_ref().filter(|r| r.problem.is_none())?;
        (reading.value != Value::Empty).then_some(&reading.value)
    }
}
