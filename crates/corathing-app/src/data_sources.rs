//! 작업 공간의 데이터소스를 띄우고, 저장할 때 다시 모은다.
//!
//! 띄운 데이터소스는 SDK 의 전역 `live::Sources` 에 들어가고, 위젯은 거기서 id 로 찾는다.
//! 종류를 모르는 데이터소스(플러그인이 빠짐)는 띄우지 않고 설정만 그대로 둔다.

use std::cell::RefCell;
use std::rc::Rc;

use corathing_sdk::{Field, Registry, guard};
use corathing_sdk::corathing_core::datasource::{DataSourceDef, SOURCE_PREFIX};
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live::{self, Hub, Running, Sources};
use gpui_kit::{App, Global};
use serde_json::Value as Json;

/// 본체가 불러온 플러그인 목록. 데이터소스 창이 종류를 고를 때 쓴다.
pub struct AppRegistry(pub Rc<Registry>);
impl Global for AppRegistry {}

/// 마지막으로 쓴 데이터소스 번호. 지운 번호를 다시 쓰면 옛 카드가 새 데이터소스에 붙으므로 늘 늘어나기만 한다.
#[derive(Default)]
struct LastNumber(u64);
impl Global for LastNumber {}

pub fn registry(cx: &App) -> Option<Rc<Registry>> {
    cx.try_global::<AppRegistry>().map(|r| r.0.clone())
}

fn start(def: &DataSourceDef, registry: &Registry, cx: &mut App) -> Running {
    let hub = Hub::new(cx);
    let source = registry.find_source(&def.kind).map(|factory| {
        guard::run(cx, |cx| factory.create(&def.config, hub.clone(), cx)).ok()
    });
    let source = match source {
        Some(Some(s)) => Some(Rc::new(RefCell::new(s))),
        Some(None) => {
            hub.update(cx, |h, _| h.state.status = Some("데이터소스를 띄우다 멈췄어요".into()));
            None
        }
        None => {
            hub.update(cx, |h, _| h.state.status = Some(format!("'{}' 종류를 띄울 플러그인이 없어요", def.kind)));
            None
        }
    };
    Running { id: def.id.clone(), kind: def.kind.clone(), name: def.name.clone(), hub, source, config: def.config.clone() }
}

/// 처음 켤 때: 작업 공간의 데이터소스를 모두 띄운다.
pub fn start_all(ws: &Workspace, registry: Rc<Registry>, cx: &mut App) {
    cx.set_global(LastNumber(ws.last_source_number()));
    let running: Vec<Running> = ws.data_sources.iter().map(|d| start(d, &registry, cx)).collect();
    cx.set_global(Sources(running));
    cx.set_global(AppRegistry(registry));
    live::bump_generation(cx);
}

/// 데이터소스가 내는 지금 설정(바뀐 값 포함). 내지 못하면 마지막으로 받은 것.
fn current_config(r: &Running) -> Json {
    let given = r.source.as_ref().and_then(|s| guard::catch(|| s.try_borrow().ok()?.config()).ok().flatten());
    given.unwrap_or_else(|| r.config.clone())
}

/// 저장할 목록.
pub fn collect(cx: &mut App) -> Vec<DataSourceDef> {
    let sources = &mut cx.default_global::<Sources>().0;
    sources
        .iter_mut()
        .map(|r| {
            r.config = current_config(r);
            DataSourceDef { id: r.id.clone(), kind: r.kind.clone(), name: r.name.clone(), config: r.config.clone() }
        })
        .collect()
}

/// 새 데이터소스를 만든다. 새 id 를 돌려준다.
pub fn add(kind: &str, cx: &mut App) -> Option<String> {
    let registry = registry(cx)?;
    let factory = registry.find_source(kind)?;
    let last = cx.default_global::<LastNumber>();
    last.0 += 1;
    let id = format!("{SOURCE_PREFIX}{}", last.0);
    let names = cx.try_global::<Sources>().map(|s| s.0.iter().map(|r| r.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
    let base = factory.default_name();
    let name = std::iter::once(base.to_string())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|n| !names.contains(n))
        .unwrap_or_else(|| base.to_string());
    let def = DataSourceDef { id: id.clone(), kind: kind.into(), name, config: factory.default_config() };
    let running = start(&def, &registry, cx);
    cx.default_global::<Sources>().0.push(running);
    live::bump_generation(cx);
    Some(id)
}

pub fn remove(id: &str, cx: &mut App) {
    cx.default_global::<Sources>().0.retain(|r| r.id != id);
    live::bump_generation(cx);
}

pub fn rename(id: &str, name: &str, cx: &mut App) {
    if let Some(r) = cx.default_global::<Sources>().0.iter_mut().find(|r| r.id == id) {
        r.name = name.to_string();
    }
}

/// 지금 설정 (데이터소스가 내는 것 우선).
pub fn config(id: &str, cx: &App) -> Json {
    cx.try_global::<Sources>().and_then(|s| s.0.iter().find(|r| r.id == id)).map(current_config).unwrap_or(Json::Null)
}

/// 설정 창에 보일 칸들. 종류를 모르면(플러그인이 없으면) 비어 있다.
pub fn config_fields(id: &str, cx: &App) -> Vec<Field> {
    let kind = live::list(cx).into_iter().find(|(i, _, _)| i == id).map(|(_, _, kind)| kind);
    kind.and_then(|kind| registry(cx)?.find_source(&kind).map(|f| f.config_fields())).unwrap_or_default()
}

/// 설정 한 칸을 바꾸고 데이터소스에 알린다. 칸의 범위를 벗어났거나 데이터소스가 그 숫자를 받지 않았으면 그렇다고 알려 준다.
pub fn set_config_value(id: &str, field: &Field, value: Json, cx: &mut App) -> Option<String> {
    let key = field.id.as_str();
    let mut config = config(id, cx);
    if let Err(problem) = field.check(&value) {
        let now = config.get(key).cloned().unwrap_or(Json::Null);
        return Some(format!("{problem} (지금 쓰는 값: {now})"));
    }
    if !config.is_object() {
        config = Json::Object(Default::default());
    }
    config[key] = value.clone();
    let found = cx
        .try_global::<Sources>()
        .and_then(|s| s.0.iter().find(|r| r.id == id))
        .map(|r| (r.hub.clone(), r.source.clone()));
    if let Some((hub, source)) = found {
        if let Some(source) = source {
            if let Ok(mut s) = source.try_borrow_mut() {
                if let Err(error) = guard::run(cx, |cx| s.reconfigure(&config, &hub, cx)) {
                    return Some(format!("플러그인 오류로 설정을 바꾸지 못했어요: {error}"));
                }
            }
        }
        if let Some(r) = cx.default_global::<Sources>().0.iter_mut().find(|r| r.id == id) {
            r.config = config;
        }
    }
    let kept = self::config(id, cx).get(key).cloned().unwrap_or(Json::Null);
    (value.is_number() && value.as_f64() != kept.as_f64()).then(|| format!("여기에 쓸 수 없는 값이에요: {value} (지금 쓰는 값: {kept})"))
}

/// (id, 이름, 종류 이름) — 종류 이름은 플러그인이 정한 한국어 이름.
pub fn described(cx: &App) -> Vec<(String, String, String)> {
    let registry = registry(cx);
    live::list(cx)
        .into_iter()
        .map(|(id, name, kind)| {
            let kind_name = registry
                .as_ref()
                .and_then(|r| r.find_source(&kind).map(|f| f.display_name().to_string()))
                .unwrap_or(kind);
            (id, name, kind_name)
        })
        .collect()
}
