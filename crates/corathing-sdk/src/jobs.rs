//! 시킨 일의 결과. 바로 끝나면 결과가 들어 있고, 오래 걸리면 끝날 때 바뀐다. 일을 하는 쪽은 `corathing_runtime::Job` 을 든다.

use std::cell::RefCell;
use std::rc::Rc;

pub use corathing_runtime::Status;

/// 일을 시킨 결과. 진행 중이면 나중에 [`Outcome::status`] 가 바뀌고, 그때 데이터소스의 [`crate::live::Hub`] 가 알린다.
#[derive(Clone)]
pub enum Outcome {
    Done(Option<String>),
    Failed(String),
    Started(Progress),
}

impl Outcome {
    pub fn done() -> Self {
        Outcome::Done(None)
    }

    pub fn done_with(message: impl Into<String>) -> Self {
        Outcome::Done(Some(message.into()))
    }

    pub fn fail(message: impl Into<String>) -> Self {
        Outcome::Failed(message.into())
    }

    pub fn status(&self) -> Status {
        match self {
            Outcome::Done(message) => Status::Done(message.clone()),
            Outcome::Failed(problem) => Status::Failed(problem.clone()),
            Outcome::Started(progress) => progress.0.borrow().clone(),
        }
    }

    pub fn failed(&self) -> bool {
        matches!(self.status(), Status::Failed(_))
    }

    /// 실패했으면 그 까닭.
    pub fn problem(&self) -> Option<String> {
        match self.status() {
            Status::Failed(problem) => Some(problem),
            _ => None,
        }
    }

    pub fn running(&self) -> bool {
        self.status().is_running()
    }
}

/// 진행 중인 일. 상태는 [`crate::engine`] 만 바꾼다.
#[derive(Clone)]
pub struct Progress(Rc<RefCell<Status>>);

impl Progress {
    pub(crate) fn new(note: String) -> Self {
        Progress(Rc::new(RefCell::new(Status::Running(note))))
    }

    pub(crate) fn set(&self, status: Status) {
        *self.0.borrow_mut() = status;
    }
}
