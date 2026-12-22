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

use crate::guard;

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
        for (point, value) in updates {
            self.state.publish(&point, value);
        }
        cx.notify();
    }
}

/// 데이터소스 설정 창에서 보여 줄 입력칸. 값은 `config` JSON 의 같은 key 에 들어간다.
#[derive(Debug, Clone)]
pub struct ConfigField {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: ValueKind,
    pub hint: Option<&'static str>,
    /// 고를 수 있는 값 (비면 자유 입력). 설정 창은 칩으로 보여 준다.
    pub choices: &'static [&'static str],
}

impl ConfigField {
    pub const fn new(key: &'static str, label: &'static str, kind: ValueKind) -> Self {
        ConfigField { key, label, kind, hint: None, choices: &[] }
    }

    pub const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    pub const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }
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
    /// 설정 창의 입력칸 (항목 목록은 따로, [`CollectionInfo`] 로 고친다).
    fn config_fields(&self) -> Vec<ConfigField> {
        Vec::new()
    }
    /// 데이터소스를 띄운다. 값은 `hub` 에 낸다.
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

/// 작업 공간에 있는 데이터소스 하나.
pub struct Running {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub hub: Entity<Hub>,
    /// 종류를 모르는(플러그인이 없는) 데이터소스는 None. 설정은 파일에 그대로 둔다.
    pub source: Option<Rc<RefCell<Box<dyn DataSource>>>>,
    /// 처음 읽은 설정. `source` 가 None 이거나 설정을 내지 않으면 이걸 저장한다.
    pub config: Json,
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
        let source = state.get("source")?.as_str()?.trim().to_string();
        if source.is_empty() {
            return None;
        }
        let hub = hub(cx, &source);
        Some(Binding { source, hub })
    }

    pub fn latest(&self, point: &str, cx: &App) -> Option<Value> {
        self.hub.as_ref()?.read(cx).state.latest(point).cloned()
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
