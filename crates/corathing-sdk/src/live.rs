//! 데이터소스: 여러 위젯이 함께 쓰는 값과 일.
//!
//! - 플러그인은 [`DataSourceFactory`] 를 등록한다 (위젯과 같은 방식).
//! - 본체는 작업 공간의 데이터소스마다 [`Running`] 하나를 만들어 전역 [`Sources`] 에 둔다.
//! - 데이터소스는 값을 [`Hub`] 엔티티에 내고(`publish`), 위젯은 그 엔티티를 지켜보다가(`cx.observe`) 다시 그린다.
//! - 바꾸는 일은 모두 액션이다: [`invoke`]`(cx, 소스 id, "set", 인자)`.

use std::cell::RefCell;
use std::rc::Rc;

pub use corathing_core::live::*;
use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use serde_json::Value as Json;

use crate::{Field, clock, guard};
use corathing_core::field::SOURCE;

/// 데이터소스 하나의 지금 상태. 위젯이 지켜보는 엔티티다.
pub struct Hub {
    pub state: LiveState,
}

impl Hub {
    pub fn new(cx: &mut App) -> Entity<Hub> {
        cx.new(|_| Hub { state: LiveState::new() })
    }

    /// 여러 값을 한 번에 내고 지켜보는 위젯에 알린다.
    pub fn publish_all(&mut self, updates: impl IntoIterator<Item = (String, Value)>, cx: &mut Context<Self>) {
        self.publish_results(updates.into_iter().map(|(point, value)| (point, Ok(value))), cx);
    }

    /// [`Hub::publish_all`] 과 같고, 읽지 못한 것은 그 까닭을 준다. 그 값은 지워지지 않고 옛 값이 된다.
    pub fn publish_results(&mut self, updates: impl IntoIterator<Item = (String, Result<Value, String>)>, cx: &mut Context<Self>) {
        let now = clock::now_utc();
        for (point, result) in updates {
            match result {
                Ok(value) => self.state.publish(&point, value, now),
                Err(problem) => self.state.fail(&point, problem, now),
            }
        }
        cx.notify();
    }

    /// 장치와의 연결 상태를 바꾼다. 끊기면 모든 값이 옛 값으로 보이고, `connected`·`online`·`status` 포인트가 따라 바뀐다.
    pub fn set_link(&mut self, link: Link, cx: &mut Context<Self>) {
        self.state.set_link(link, clock::now_utc());
        cx.notify();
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
    /// 설정 모양의 버전. 저장된 설정을 그대로 읽을 수 없게 바꾸면 올리고 [`DataSourceFactory::migrate`] 에 옮기는 법을 적는다.
    fn config_version(&self) -> u32 {
        1
    }
    /// `from` 버전의 설정을 그다음 버전으로 바꾼다. 실패하면 데이터소스를 띄우지 않고 저장된 설정을 그대로 둔다.
    fn migrate(&self, from: u32, config: Json) -> Result<Json, String> {
        let _ = config;
        Err(format!("{from} 버전에서 옮기는 법이 없어요"))
    }
    /// 데이터소스를 띄운다. 값은 `hub` 에 낸다. `config` 의 비밀 값 칸은 채워져 있다.
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource>;
}

/// 띄운 데이터소스.
pub trait DataSource {
    fn actions(&self) -> Vec<ActionInfo> {
        Vec::new()
    }

    /// 일을 시킨다. 오래 걸리는 일은 안에서 `cx.spawn` 으로 돌리고 바로 돌아온다.
    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let _ = (args, hub, cx);
        ActionResult::fail(format!("'{action}' 는 할 수 없는 일이에요"))
    }

    /// 저장할 설정 (변수 값, 할 일처럼 바뀐 내용 포함). None 이면 원래 설정을 그대로 둔다.
    fn config(&self) -> Option<Json> {
        None
    }

    /// 설정 창에서 설정을 바꿨을 때.
    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        let _ = (config, hub, cx);
    }
}

/// 작업 공간에 있는 데이터소스 하나. 설정은 비밀 값이 들어 있어 본체만 갖고 있다.
pub struct Running {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub hub: Entity<Hub>,
    /// 종류를 모르는(플러그인이 없는) 데이터소스는 None. 설정은 파일에 그대로 둔다.
    pub source: Option<Rc<RefCell<Box<dyn DataSource>>>>,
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

/// 데이터소스가 할 수 있는 일.
pub fn actions_of(cx: &App, id: &str) -> Vec<ActionInfo> {
    let source = cx.try_global::<Sources>().and_then(|s| s.0.iter().find(|r| r.id == id)).and_then(|r| r.source.clone());
    source.and_then(|s| guard::catch(|| s.borrow().actions()).ok()).unwrap_or_default()
}

/// 데이터소스에 일을 시킨다.
pub fn invoke(cx: &mut App, id: &str, action: &str, args: &Args) -> ActionResult {
    let found = cx
        .try_global::<Sources>()
        .and_then(|s| s.0.iter().find(|r| r.id == id))
        .map(|r| (r.hub.clone(), r.source.clone()));
    match found {
        None => ActionResult::fail(format!("데이터소스 '{id}' 가 없어요")),
        Some((_, None)) => ActionResult::fail("이 데이터소스를 띄울 플러그인이 없어요"),
        Some((hub, Some(source))) => {
            let Ok(mut source) = source.try_borrow_mut() else {
                return ActionResult::fail("데이터소스가 다른 일을 하는 중이에요");
            };
            guard::run(cx, |cx| source.invoke(action, args, &hub, cx))
                .unwrap_or_else(|error| ActionResult::fail(format!("플러그인 오류로 하지 못했어요: {error}")))
        }
    }
}

/// 위젯이 붙을 때: 데이터소스 id 와 그 상태 엔티티. 없으면 `hub` 가 None.
#[derive(Clone)]
pub struct Binding {
    pub source: String,
    pub hub: Option<Entity<Hub>>,
}

impl Binding {
    /// 위젯 상태 JSON 의 `source` 를 읽는다. 비었으면 None.
    pub fn from_state(state: &Json, cx: &App) -> Option<Binding> {
        let source = state.get(SOURCE)?.as_str()?.trim().to_string();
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

    pub fn invoke(&self, action: &str, args: &Args, cx: &mut App) -> ActionResult {
        invoke(cx, &self.source, action, args)
    }

    /// `set` 액션으로 포인트 값을 바꾼다.
    pub fn set(&self, point: &str, value: &str, cx: &mut App) -> ActionResult {
        self.invoke(actions::SET, &args(&[(actions::POINT, point), (actions::VALUE, value)]), cx)
    }

    /// 데이터소스가 없을 때 보여 줄 말.
    pub fn missing_text(&self) -> String {
        format!("데이터소스 '{}' 가 없어요. 카드 설정에서 다시 골라 주세요.", self.source)
    }
}
