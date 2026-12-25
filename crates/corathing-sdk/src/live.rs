//! 데이터소스: 여러 위젯이 함께 쓰는 값과 일.
//!
//! - 플러그인은 [`DataSourceFactory`] 를 등록한다 (위젯과 같은 방식).
//! - 본체는 작업 공간의 데이터소스마다 [`Running`] 하나를 만들어 전역 [`Sources`] 에 둔다.
//! - 데이터소스는 화면을 모르는 런타임([`crate::engine`])에서 돈다. 바뀐 상태는 본체가 [`Hub`] 엔티티로 옮기고, 위젯은 그 엔티티를 지켜보다가(`cx.observe`) 다시 그린다.
//! - 바꾸는 일은 모두 액션이다: [`invoke`]`(cx, 소스 id, "set", 인자)`.

use std::collections::VecDeque;
use std::ops::Deref;
use std::sync::Arc;

pub use corathing_core::datasource::Vetted;
pub use corathing_core::live::*;
pub use crate::jobs::{Outcome, Progress, Status};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Global};
use serde_json::Value as Json;

use crate::{Choice, Field, clock, engine};
use corathing_core::field::SOURCE;
use corathing_runtime::{JobId, Source};

/// 데이터소스의 상태 사본. 런타임과 복사하지 않고 같이 든다. 읽기만 할 수 있다.
#[derive(Clone)]
pub struct Snapshot(Arc<LiveState>);

impl Snapshot {
    pub(crate) fn new(state: Arc<LiveState>) -> Self {
        Snapshot(state)
    }
}

impl Deref for Snapshot {
    type Target = LiveState;
    fn deref(&self) -> &LiveState {
        &self.0
    }
}

/// 데이터소스 하나의 지금 상태. 위젯이 지켜보는 엔티티다.
pub struct Hub {
    pub state: Snapshot,
}

impl Hub {
    pub fn new(cx: &mut App) -> Entity<Hub> {
        Self::with(LiveState::new(), cx)
    }

    /// 띄우지 못한 데이터소스의 자리. 까닭만 보인다.
    pub fn unavailable(problem: String, cx: &mut App) -> Entity<Hub> {
        let mut state = LiveState::new();
        state.status = Some(problem);
        Self::with(state, cx)
    }

    fn with(state: LiveState, cx: &mut App) -> Entity<Hub> {
        cx.new(|_| Hub { state: Snapshot::new(Arc::new(state)) })
    }
}

/// 값을 단위에 맞게 짧게 쓴다. 시각은 이 PC 의 지역 시각으로 쓴다.
pub fn format(value: Option<&Value>, unit: Option<&str>, decimals: Option<usize>) -> String {
    let (now, offset) = if matches!(value, Some(Value::Time(_) | Value::List(_))) { (clock::now_utc(), clock::local_offset()) } else { (0, 0) };
    format_at(value, unit, decimals, now, offset)
}

/// 옛 값이면 언제 것인지: "3분 전". 지금 값이면 None.
pub fn stale_note(state: &LiveState, point: &str) -> Option<String> {
    let now = clock::now_utc();
    state.stale_since(point, now).map(|at| ago(now - at))
}

/// 데이터소스 종류 하나.
pub trait DataSourceFactory: 'static {
    /// 바뀌지 않는 key (예: `basics.variables`).
    fn key(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn description(&self) -> &'static str {
        ""
    }
    /// 새로 만들 때의 이름.
    fn default_name(&self) -> &'static str {
        self.display_name()
    }
    fn default_config(&self) -> Json {
        Json::Null
    }
    /// 설정 창의 입력칸. 값은 `config` JSON 의 같은 id 에 들어간다 (항목 목록은 따로, [`CollectionInfo`] 로 고친다).
    fn config_fields(&self) -> Vec<Field> {
        Vec::new()
    }
    /// 설정의 글 칸이나 숫자 칸 `field` 에 함께 보일 고를 것 (꽂혀 있는 포트 등). 목록에 없는 값도 적을 수 있다. 목록이 없는 칸이면 None.
    /// 설정 창을 열 때와 "다시 찾기" 를 누를 때만 부르므로 그때 찾아도 된다. 화면을 그리는 스레드에서 부르니 오래 걸리면 안 된다.
    fn suggestions(&self, field: &str) -> Option<Vec<Choice>> {
        let _ = field;
        None
    }
    /// 값을 채운 설정의 예. `corathing --describe` 와 AI 에게 줄 설명에 나온다. 다른 데이터소스는 `"@이름"` 으로 적는다.
    /// 여기와 [`DataSourceFactory::config_fields`] 에 없는 칸이 보드 파일에 있으면 본체가 알린다.
    fn example(&self) -> Json {
        Json::Null
    }
    /// 남이 쓴 설정을 띄우기 전에 살핀다. 여기서 연결하거나 실행하면 안 된다. 스스로 일을 시키는 것은 꺼 두고, 실행할 프로그램이 있으면
    /// [`Vetted::runs`] 에 글자 그대로 적는다. 틀린 곳은 설정 안의 자리부터 모두 적어 돌려준다 (`variables[1].id: 까닭`).
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        Ok(Vetted::new(config))
    }
    /// 설정 모양의 버전. 저장된 설정을 그대로 읽을 수 없게 바꾸면 올리고 [`DataSourceFactory::migrate`] 에 옮기는 법을 적는다.
    fn config_version(&self) -> u32 {
        1
    }
    /// `from` 버전의 설정을 그다음 버전으로 바꾼다. 실패하면 데이터소스를 띄우지 않고 저장된 설정을 그대로 둔다.
    fn migrate(&self, from: u32, config: Json) -> Result<Json, String> {
        let _ = config;
        Err(format!("{from} 버전에서 옮기는 법이 없어요"))
    }
    /// 데이터소스를 만든다. 띄우는 것은 본체가 한다. `config` 의 비밀 값 칸은 채워져 있다.
    fn source(&self, config: &Json) -> Box<dyn Source>;
}

/// 작업 공간에 있는 데이터소스 하나. 설정은 비밀 값이 들어 있어 본체만 갖고 있다.
pub struct Running {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub hub: Entity<Hub>,
}

/// 띄운 데이터소스 모두. 본체가 만든다.
#[derive(Default)]
pub struct Sources(pub Vec<Running>);

impl Global for Sources {}

/// 데이터소스 목록이 바뀌었는지 알리는 번호 (추가·삭제·이름 변경). 옵션 창이 지켜본다.
pub fn generation(cx: &App) -> u64 {
    cx.try_global::<SourcesGeneration>().map(|g| g.0).unwrap_or(0)
}

#[derive(Default)]
pub struct SourcesGeneration(pub u64);

impl Global for SourcesGeneration {}

pub fn bump_generation(cx: &mut App) {
    let next = generation(cx) + 1;
    cx.set_global(SourcesGeneration(next));
}

/// id 로 데이터소스의 상태 엔티티를 찾는다.
pub fn hub(cx: &App, id: &str) -> Option<Entity<Hub>> {
    cx.try_global::<Sources>()?.0.iter().find(|r| r.id == id).map(|r| r.hub.clone())
}

/// 데이터소스 이름.
pub fn name(cx: &App, id: &str) -> Option<String> {
    cx.try_global::<Sources>()?.0.iter().find(|r| r.id == id).map(|r| r.name.clone())
}

/// (id, 이름, 종류) 목록.
pub fn list(cx: &App) -> Vec<(String, String, String)> {
    cx.try_global::<Sources>()
        .map(|s| s.0.iter().map(|r| (r.id.clone(), r.name.clone(), r.kind.clone())).collect())
        .unwrap_or_default()
}

/// 데이터소스가 할 수 있는 일. 고칠 수 있는 목록이 하나면 항목을 더하고 고치고 지우는 일을 목록의 칸 설명에서 만들어 붙인다.
/// 고칠 수 있는 목록이 여러 개인 데이터소스는 어느 목록인지 알 수 있게 직접 적어야 한다.
pub fn actions_of(cx: &App, id: &str) -> Vec<ActionInfo> {
    if engine::runs(id, cx) { engine::actions(cx, id) } else { Vec::new() }
}

/// 데이터소스에 일을 시킨다. 묻고 해야 하는 일이면 본체가 묻는 동안 진행 중으로 두고, 답한 뒤에 한다.
pub fn invoke(cx: &mut App, id: &str, action: &str, args: &Args) -> Outcome {
    if engine::runs(id, cx) {
        return engine::invoke(cx, id, action, args);
    }
    match hub(cx, id) {
        Some(_) => Outcome::fail("이 데이터소스를 띄울 플러그인이 없어요"),
        None => Outcome::fail(format!("데이터소스 '{id}' 가 없어요")),
    }
}

/// 하기 전에 물어보는 중인 일. 본체가 창에 띄운다.
pub struct Question {
    pub text: String,
    /// 일을 시킨 창. 모르면 None.
    pub window: Option<AnyWindowHandle>,
    /// 사람이 누른 것이 아니라 다른 데이터소스(규칙)가 시켰다.
    pub from_source: bool,
    job: JobId,
}

/// 물어보는 중인 일들. 앞의 것부터 하나씩 묻는다.
#[derive(Default)]
pub struct Questions(VecDeque<Question>);

impl Global for Questions {}

/// 사람이 새로 시킨 것은 먼저 묻고, 전에 사람이 시킨 것은 그만둔다. 규칙이 시킨 것은 차례를 기다리고, 같은 물음이 있으면 겹쳐 묻지 않는다.
pub(crate) fn ask(text: String, job: JobId, from_source: bool, cx: &mut App) {
    let window = if from_source { None } else { cx.active_window() };
    let waiting = &mut cx.default_global::<Questions>().0;
    let dropped = if !from_source {
        let old = waiting.iter().position(|q| !q.from_source).and_then(|i| waiting.remove(i));
        waiting.push_front(Question { text, window, from_source, job });
        old.map(|q| q.job)
    } else if waiting.iter().any(|q| q.text == text) {
        Some(job)
    } else {
        waiting.push_back(Question { text, window, from_source, job });
        None
    };
    if let Some(job) = dropped {
        engine::answer(job, false, cx);
    }
}

/// 답이 필요 없어진 물음을 거둔다.
pub(crate) fn withdraw(job: JobId, cx: &mut App) {
    if cx.try_global::<Questions>().is_some_and(|q| q.0.iter().any(|q| q.job == job)) {
        cx.default_global::<Questions>().0.retain(|q| q.job != job);
    }
}

pub fn pending_question(cx: &App) -> Option<&Question> {
    cx.try_global::<Questions>()?.0.front()
}

/// 물음에 답한다. 하겠다고 하면 이제 시킨다.
pub fn answer(yes: bool, cx: &mut App) {
    if let Some(q) = cx.default_global::<Questions>().0.pop_front() {
        engine::answer(q.job, yes, cx);
    }
}

/// 규칙처럼 지켜보는 사람 없이 시킨 일이 실패한 것: (시킨 데이터소스 id, 까닭). 본체가 꺼내서 알린다.
#[derive(Default)]
pub struct Failures(pub Vec<(String, String)>);

impl Global for Failures {}

/// 위젯이 붙을 때: 데이터소스 id 와 그 상태 엔티티. 없으면 `hub` 가 None.
#[derive(Clone)]
pub struct Binding {
    pub source: String,
    pub hub: Option<Entity<Hub>>,
}

impl Binding {
    /// 위젯 상태 JSON 의 `source` 를 읽는다. 비었으면 None.
    pub fn from_state(state: &Json, cx: &App) -> Option<Binding> {
        Self::from_field(state, SOURCE, cx)
    }

    /// 카드 설정의 데이터소스 칸 `field` 를 읽는다. 데이터소스를 여럿 보는 위젯이 칸마다 부른다. 비었으면 None.
    pub fn from_field(state: &Json, field: &str, cx: &App) -> Option<Binding> {
        let source = state.get(field)?.as_str()?.trim().to_string();
        if source.is_empty() {
            return None;
        }
        let hub = hub(cx, &source);
        Some(Binding { source, hub })
    }

    pub fn latest(&self, point: &str, cx: &App) -> Option<Value> {
        self.hub.as_ref()?.read(cx).state.latest(point).cloned()
    }

    /// 읽은 때와, 읽지 못했으면 그 까닭까지.
    pub fn reading(&self, point: &str, cx: &App) -> Option<Reading> {
        self.hub.as_ref()?.read(cx).state.reading(point).cloned()
    }

    /// 옛 값이면 언제 것인지 ("3분 전"). 위젯은 옛 값을 흐리게 그리고 이 글을 붙인다.
    pub fn stale_note(&self, point: &str, cx: &App) -> Option<String> {
        stale_note(&self.hub.as_ref()?.read(cx).state, point)
    }

    pub fn point(&self, point: &str, cx: &App) -> Option<PointInfo> {
        self.hub.as_ref()?.read(cx).state.point(point).cloned()
    }

    pub fn invoke(&self, action: &str, args: &Args, cx: &mut App) -> Outcome {
        invoke(cx, &self.source, action, args)
    }

    /// `set` 액션으로 포인트 값을 바꾼다.
    pub fn set(&self, point: &str, value: Value, cx: &mut App) -> Outcome {
        let args = [(actions::POINT.to_string(), Value::Text(point.into())), (actions::VALUE.to_string(), value)].into();
        self.invoke(actions::SET, &args, cx)
    }

    /// 데이터소스가 없을 때 보여 줄 말.
    pub fn missing_text(&self) -> String {
        format!("데이터소스 '{}' 가 없어요. 카드 설정에서 다시 골라 주세요.", self.source)
    }
}
