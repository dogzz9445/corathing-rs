//! 작업 공간의 데이터소스를 띄우고, 저장할 때 다시 모은다.
//!
//! 띄운 데이터소스는 SDK 의 전역 `live::Sources` 에 들어가고, 위젯은 거기서 id 로 찾는다.
//! 종류를 모르는 데이터소스(플러그인이 빠짐)는 띄우지 않고 설정만 그대로 둔다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use corathing_sdk::{Field, Registry, guard};
use corathing_sdk::corathing_core::datasource::{self, DataSourceDef, SOURCE_PREFIX};
use corathing_sdk::corathing_core::secrets::Secrets;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live::{self, DataSource, Hub, Running, Sources};
use gpui_kit::{App, Entity, Global};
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

/// 데이터소스 하나의 저장할 설정. 비밀 값이 들어 있어서 플러그인이 볼 수 없게 본체 안에만 둔다.
struct Saved {
    version: u32,
    /// 띄운 데이터소스는 비밀 값까지 채운 설정, 띄우지 못한 것은 파일에 있던 그대로.
    config: Json,
}

#[derive(Default)]
struct SavedConfigs(HashMap<String, Saved>);
impl Global for SavedConfigs {}

struct SecretStore(Secrets);
impl Global for SecretStore {}

/// 비밀 값을 채우고 지금 모양으로 옮긴 설정으로 띄운다. 어느 하나라도 안 되면 파일에 있던 설정을 그대로 들고 있는다.
fn try_start(def: &DataSourceDef, registry: &Registry, hub: &Entity<Hub>, cx: &mut App) -> Result<(Box<dyn DataSource>, Saved), String> {
    let factory = registry.find_source(&def.kind).ok_or_else(|| format!("'{}' 종류를 띄울 플러그인이 없어요", def.kind))?;
    let filled = cx.global_mut::<SecretStore>().0.fill(&def.id, &def.config);
    let version = factory.config_version();
    let config = datasource::upgrade(def.version, version, filled, |from, config| guard::catch(|| factory.migrate(from, config))?)?;
    let source = guard::run(cx, |cx| factory.create(&config, hub.clone(), cx)).map_err(|_| "데이터소스를 띄우다 멈췄어요".to_string())?;
    Ok((source, Saved { version, config }))
}

fn start(def: &DataSourceDef, registry: &Registry, cx: &mut App) -> Running {
    let hub = Hub::new(cx);
    let (source, saved) = match try_start(def, registry, &hub, cx) {
        Ok((source, saved)) => (Some(Rc::new(RefCell::new(source))), saved),
        Err(problem) => {
            hub.update(cx, |h, _| h.state.status = Some(problem));
            (None, Saved { version: def.version, config: def.config.clone() })
        }
    };
    cx.default_global::<SavedConfigs>().0.insert(def.id.clone(), saved);
    Running { id: def.id.clone(), kind: def.kind.clone(), name: def.name.clone(), hub, source }
}

/// 처음 켤 때: 작업 공간의 데이터소스를 모두 띄운다.
pub fn start_all(ws: &Workspace, registry: Rc<Registry>, secrets: Secrets, cx: &mut App) {
    cx.set_global(LastNumber(ws.last_source_number()));
    cx.set_global(SecretStore(secrets));
    let running: Vec<Running> = ws.data_sources.iter().map(|d| start(d, &registry, cx)).collect();
    cx.set_global(Sources(running));
    cx.set_global(AppRegistry(registry));
    keep_ages_fresh(cx);
    live::bump_generation(cx);
}

/// 옛 값이 있는 데이터소스를 10초마다 다시 그리게 한다. 새 값이 오지 않아도 값이 낡고 "3분 전" 이 바뀐다.
fn keep_ages_fresh(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(10)).await;
            cx.update(|cx| {
                let now = corathing_sdk::clock::now_utc();
                let hubs: Vec<Entity<Hub>> = cx.try_global::<Sources>().map(|s| s.0.iter().map(|r| r.hub.clone()).collect()).unwrap_or_default();
                for hub in hubs.into_iter().filter(|h| h.read(cx).state.any_stale(now)).collect::<Vec<_>>() {
                    hub.update(cx, |_, cx| cx.notify());
                }
            });
        }
    })
    .detach();
}

/// 데이터소스가 내는 지금 설정(바뀐 값 포함). 내지 못하면 마지막으로 받은 것.
fn current_config(r: &Running, cx: &App) -> Json {
    let given = r.source.as_ref().and_then(|s| guard::catch(|| s.try_borrow().ok()?.config()).ok().flatten());
    given.unwrap_or_else(|| cx.try_global::<SavedConfigs>().and_then(|s| s.0.get(&r.id)).map_or(Json::Null, |s| s.config.clone()))
}

/// 저장할 목록. 비밀 값은 자리만 남기고 따로 저장한다. 비밀 값을 저장하지 못했으면 그 까닭도 준다.
pub fn collect(cx: &mut App) -> (Vec<DataSourceDef>, Result<(), String>) {
    let registry = registry(cx);
    let now: Vec<(String, String, String, Json)> = cx
        .try_global::<Sources>()
        .map(|s| s.0.iter().map(|r| (r.id.clone(), r.kind.clone(), r.name.clone(), current_config(r, cx))).collect())
        .unwrap_or_default();
    let mut defs = Vec::new();
    for (id, kind, name, mut config) in now {
        let saved = cx.default_global::<SavedConfigs>().0.entry(id.clone()).or_insert(Saved { version: 1, config: Json::Null });
        saved.config = config.clone();
        let version = saved.version;
        // 띄우지 못한 데이터소스의 설정에는 비밀 값의 자리가 그대로 있고, 자리는 건드리지 않는다.
        if let Some(factory) = registry.as_ref().and_then(|r| r.find_source(&kind)) {
            cx.global_mut::<SecretStore>().0.strip(&id, &factory.config_fields(), &mut config);
        }
        defs.push(DataSourceDef { id, kind, name, version, config });
    }
    let saved = cx.global_mut::<SecretStore>().0.save();
    (defs, saved)
}

/// 이 PC 에서 열지 못해 다시 적어야 하는 비밀 값의 수.
pub fn locked_secrets(cx: &App) -> usize {
    let Some(registry) = registry(cx) else { return 0 };
    let fields = |kind: &str| registry.find_source(kind).map(|f| f.config_fields()).unwrap_or_default();
    live::list(cx).iter().map(|(id, _, kind)| fields(kind).iter().filter(|f| is_locked(id, f, cx)).count()).sum()
}

pub fn is_locked(id: &str, field: &Field, cx: &App) -> bool {
    cx.try_global::<SecretStore>().is_some_and(|s| s.0.is_locked(id, &field.id))
}

/// 저장된 설정이 지금 모양이 아니면(옮기지 못했거나 더 새 버전이면) 칸을 고칠 수 없다. 그 까닭.
fn not_editable(id: &str, cx: &App) -> Option<String> {
    let kind = cx.try_global::<Sources>()?.0.iter().find(|r| r.id == id)?.kind.clone();
    let version = registry(cx)?.find_source(&kind)?.config_version();
    let saved = cx.try_global::<SavedConfigs>()?.0.get(id)?;
    (saved.version != version).then(|| "저장된 설정의 버전이 달라서 여기서는 고칠 수 없어요".to_string())
}

/// 비밀 값 한 칸을 바꾼다. 빈 값이면 지운다.
pub fn set_secret(id: &str, field: &Field, value: Json, cx: &mut App) -> Option<String> {
    if let Some(problem) = not_editable(id, cx) {
        return Some(problem);
    }
    if value.is_null() || value.as_array().is_some_and(Vec::is_empty) {
        cx.global_mut::<SecretStore>().0.forget(id, &field.id);
    }
    set_config_value(id, field, value, cx)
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
    let def = DataSourceDef { id: id.clone(), kind: kind.into(), name, version: factory.config_version(), config: factory.default_config() };
    let running = start(&def, &registry, cx);
    cx.default_global::<Sources>().0.push(running);
    live::bump_generation(cx);
    Some(id)
}

pub fn remove(id: &str, cx: &mut App) {
    cx.default_global::<Sources>().0.retain(|r| r.id != id);
    cx.default_global::<SavedConfigs>().0.remove(id);
    cx.global_mut::<SecretStore>().0.forget_owner(id);
    live::bump_generation(cx);
}

pub fn rename(id: &str, name: &str, cx: &mut App) {
    if let Some(r) = cx.default_global::<Sources>().0.iter_mut().find(|r| r.id == id) {
        r.name = name.to_string();
    }
}

/// 지금 설정 (데이터소스가 내는 것 우선).
pub fn config(id: &str, cx: &App) -> Json {
    cx.try_global::<Sources>().and_then(|s| s.0.iter().find(|r| r.id == id)).map(|r| current_config(r, cx)).unwrap_or(Json::Null)
}

/// 설정 창에 보일 칸들. 종류를 모르면(플러그인이 없으면) 비어 있다.
pub fn config_fields(id: &str, cx: &App) -> Vec<Field> {
    let kind = live::list(cx).into_iter().find(|(i, _, _)| i == id).map(|(_, _, kind)| kind);
    kind.and_then(|kind| registry(cx)?.find_source(&kind).map(|f| f.config_fields())).unwrap_or_default()
}

/// 설정 한 칸을 바꾸고 데이터소스에 알린다. 칸의 범위를 벗어났거나 데이터소스가 그 숫자를 받지 않았으면 그렇다고 알려 준다.
pub fn set_config_value(id: &str, field: &Field, value: Json, cx: &mut App) -> Option<String> {
    if let Some(problem) = not_editable(id, cx) {
        return Some(problem);
    }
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
        if let Some(saved) = cx.default_global::<SavedConfigs>().0.get_mut(id) {
            saved.config = config;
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
