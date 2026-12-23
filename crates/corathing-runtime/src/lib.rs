//! 데이터소스를 돌리는 층. 화면(GPUI)을 모른다.
//!
//! - 데이터소스는 [`Source`] 를 구현하고, 할 수 있는 것은 모두 [`Cx`] 로 한다: 값 내기, 시계, 뒤에서 할 일, 다른 데이터소스에 시키기.
//! - [`Runtime`] 이 데이터소스를 모두 들고 있다. 화면은 [`Command`] 로 시키고, [`Event`] 와 상태 사본([`Runtime::snapshot`])을 받는다.
//! - 플러그인 코드로 들어가는 길이 한 곳뿐이라, 데이터소스 하나가 고장 나도 그 하나만 멈춘다.
//!
//! 스스로 도는 스레드는 없다. 부르는 쪽이 신호를 받거나 [`Runtime::next_timer`] 가 되면 [`Runtime::pump`] 를 부른다.
//! 앱에서는 화면 스레드가 부른다. 그래서 바로 끝나는 일은 부르고 돌아왔을 때 이미 끝나 있다.
//!
//! 아직 앱은 이것을 쓰지 않는다. 옮기는 순서는 `docs/backlog.md` 의 "데이터소스 런타임 떼어 내기" 에 있다.

pub mod guard;
pub mod rules;
mod runtime;
mod source;

use serde::{Deserialize, Serialize};

use corathing_core::live::Args;

pub use runtime::Runtime;
pub use source::{Cx, Inputs, Job, Message, Outbox, Reply, Source};

/// 지금. 값을 읽은 때와 알람을 서로 다른 시계로 잰다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// UTC 초. 값에 붙는 때다. 사용자가 PC 시계를 고치면 뒤로 갈 수도 있다.
    pub utc: i64,
    /// 런타임을 만든 뒤 지난 시간. 뒤로 가지 않아서 [`Cx::after`] 는 이것으로 잰다.
    pub elapsed: std::time::Duration,
}

/// 어느 데이터소스의 어느 값. 설정에 저장할 수 있는 주소다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PointRef {
    pub source: String,
    pub point: String,
}

impl PointRef {
    pub fn new(source: impl Into<String>, point: impl Into<String>) -> Self {
        PointRef { source: source.into(), point: point.into() }
    }
}

/// 어느 데이터소스에 무슨 일을 시킬지. 버튼, 규칙, 단축키가 모두 이것을 낸다. 설정에 저장할 수 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    pub source: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Args::is_empty")]
    pub args: Args,
}

impl Command {
    pub fn new(source: impl Into<String>, action: impl Into<String>, args: Args) -> Self {
        Command { source: source.into(), action: action.into(), args }
    }
}

/// 시킨 일의 번호. 런타임 하나 안에서 다시 쓰지 않는다.
pub type JobId = u64;

/// 시킨 일의 지금 상태.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "text", rename_all = "lowercase")]
pub enum Status {
    Running(String),
    Done(Option<String>),
    Failed(String),
    /// 묻는 창에서 그만두었다. 아무것도 보이지 않는다.
    Cancelled,
}

impl Status {
    pub fn is_running(&self) -> bool {
        matches!(self, Status::Running(_))
    }
}

/// 런타임이 화면에 알리는 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    /// 상태가 바뀌었다. 새 사본을 받아 다시 그린다. 여러 번 바뀌어도 한 번만 알린다.
    Changed { source: String },
    /// 하기 전에 물어야 한다. [`Runtime::answer`] 로 답한다.
    Ask { job: JobId, source: String, text: String },
    /// 일이 끝났다. 바로 끝난 일도, 규칙이 시킨 일도 알린다.
    Finished { job: JobId, source: String, status: Status },
    /// 데이터소스가 고장 나서 멈췄다. 같은 id 로 다시 [`Runtime::add`] 하면 되살아난다.
    Broken { source: String, error: String },
}
