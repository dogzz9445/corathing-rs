//! 할 일의 결과. 바로 끝나면 결과를 돌려주고, 오래 걸리면 [`Job`] 을 들고 있다가 끝날 때 알린다.
//!
//! ```ignore
//! let job = hub.update(cx, |hub, cx| hub.start_job("적용하는 중", cx));
//! let outcome = job.outcome();
//! cx.spawn(async move |cx| match apply().await {
//!     Ok(()) => job.done("적용했어요", cx),
//!     Err(e) => job.fail(e, cx),
//! }).detach();
//! outcome
//! ```

use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use corathing_runtime::Status;
use gpui_kit::{App, AppContext, AsyncApp, Context, Entity, WeakEntity};

use crate::live::Hub;

/// 일을 시킨 결과. 진행 중이면 나중에 [`Outcome::status`] 가 바뀌고, 그때 데이터소스의 [`Hub`] 가 알린다.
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
            Outcome::Started(progress) => match &*progress.0.borrow() {
                State::Is(status) => status.clone(),
                State::Same(outcome) => outcome.status(),
            },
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
        matches!(self.status(), Status::Running(_))
    }
}

impl From<Result<Option<String>, String>> for Outcome {
    fn from(result: Result<Option<String>, String>) -> Self {
        match result {
            Ok(message) => Outcome::Done(message),
            Err(problem) => Outcome::Failed(problem),
        }
    }
}

enum State {
    Is(Status),
    /// 물어본 뒤 진짜로 시킨 일의 결과를 따른다.
    Same(Outcome),
}

/// 진행 중인 일을 지켜보는 쪽.
#[derive(Clone)]
pub struct Progress(Rc<RefCell<State>>);

/// 진행 중인 일을 하는 쪽. 끝나면 `done` 이나 `fail` 을 부른다. 부르지 않고 버리면 실패로 남는다.
pub struct Job {
    state: Rc<RefCell<State>>,
    hub: WeakEntity<Hub>,
    lost: Rc<Cell<bool>>,
}

impl Hub {
    /// 오래 걸리는 일을 시작한다. `note` 는 하는 동안 보일 글.
    pub fn start_job(&mut self, note: impl Into<String>, cx: &mut Context<Self>) -> Job {
        Job { state: Rc::new(RefCell::new(State::Is(Status::Running(note.into())))), hub: cx.weak_entity(), lost: self.lost.clone() }
    }
}

impl Job {
    /// 일을 시킨 쪽에 돌려줄 결과.
    pub fn outcome(&self) -> Outcome {
        Outcome::Started(Progress(self.state.clone()))
    }

    pub fn done<C: AppContext>(self, message: impl Into<String>, cx: &mut C) {
        self.finish(State::Is(Status::Done(Some(message.into()))), cx);
    }

    pub fn fail<C: AppContext>(self, problem: impl Into<String>, cx: &mut C) {
        self.finish(State::Is(Status::Failed(problem.into())), cx);
    }

    pub fn finish_with<C: AppContext>(self, result: Result<String, String>, cx: &mut C) {
        match result {
            Ok(message) => self.done(message, cx),
            Err(problem) => self.fail(problem, cx),
        }
    }

    pub fn cancel<C: AppContext>(self, cx: &mut C) {
        self.finish(State::Is(Status::Cancelled), cx);
    }

    /// 끝난 상태를 그대로 알린다.
    pub(crate) fn end<C: AppContext>(self, status: Status, cx: &mut C) {
        self.finish(State::Is(status), cx);
    }

    /// 하는 동안 보일 글을 바꾼다.
    pub(crate) fn renote<C: AppContext>(&self, note: String, cx: &mut C) {
        *self.state.borrow_mut() = State::Is(Status::Running(note));
        let _ = self.hub.update(cx, |_, cx| cx.notify());
    }

    /// 다른 일의 결과를 그대로 따른다.
    pub(crate) fn follow<C: AppContext>(self, outcome: Outcome, cx: &mut C) {
        self.finish(State::Same(outcome), cx);
    }

    fn finish<C: AppContext>(self, state: State, cx: &mut C) {
        *self.state.borrow_mut() = state;
        let _ = self.hub.update(cx, |_, cx| cx.notify());
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        if matches!(&*state, State::Is(Status::Running(_))) {
            *state = State::Is(Status::Failed("끝났는지 알 수 없어요".into()));
            // 여기서는 화면에 알릴 수 없어서 본체가 곧 확인하고 다시 그린다.
            self.lost.set(true);
        }
    }
}

/// 일을 뒤에서 돌리고, 끝난 결과를 일을 시킨 쪽에 알린다.
pub fn run_job(
    hub: &Entity<Hub>,
    note: impl Into<String>,
    cx: &mut App,
    work: impl AsyncFnOnce(&mut AsyncApp) -> Result<String, String> + 'static,
) -> Outcome {
    let job = hub.update(cx, |hub, cx| hub.start_job(note, cx));
    let outcome = job.outcome();
    cx.spawn(async move |cx| {
        let result = work(cx).await;
        job.finish_with(result, cx);
    })
    .detach();
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_never_reports_ends_as_a_failure() {
        let lost = Rc::new(Cell::new(false));
        let state = Rc::new(RefCell::new(State::Is(Status::Running("하는 중".into()))));
        let job = Job { state, hub: WeakEntity::new_invalid(), lost: lost.clone() };
        let outcome = job.outcome();
        assert!(outcome.running() && !outcome.failed());
        drop(job);
        assert_eq!(outcome.status(), Status::Failed("끝났는지 알 수 없어요".into()));
        assert!(lost.get(), "본체가 다시 그려야 한다");
    }
}
