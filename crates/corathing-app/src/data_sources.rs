//! 작업 공간의 데이터소스를 띄우고, 저장할 때 다시 모은다.
//!
//! 띄운 데이터소스는 SDK 의 전역 `live::Sources` 에 들어가고, 위젯은 거기서 id 로 찾는다.
//! 데이터소스는 런타임에서 돌고, 여기서는 [`Keeper`] 로 띄우고 지우고 설정을 읽는다.
//! 종류를 모르는 데이터소스(플러그인이 빠짐)는 띄우지 않고 설정만 그대로 둔다.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use corathing_sdk::corathing_runtime::Source;
use corathing_sdk::engine::{self, Keeper};
use corathing_sdk::{Choice, Field, Registry, clock, guard};
use corathing_sdk::corathing_core::board_file::{Existing, Plan, resolve};
use corathing_sdk::corathing_core::datasource::{self, DataSourceDef, SOURCE_PREFIX};
use corathing_sdk::corathing_core::secrets::Secrets;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live::{self, Hub, Running, Sources, host};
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

/// 치는 중이라 아직 데이터소스에 넣지 않은 설정 칸. 창이 닫히거나 앱이 끝나도 잃지 않게 창 밖에 둔다.
#[derive(Default)]
struct Waiting(Vec<(String, Field, Json)>);
impl Global for Waiting {}

struct SecretStore(Secrets);
impl Global for SecretStore {}

/// 런타임을 다루는 권한. 이것이 있으면 어느 데이터소스의 설정이든 읽을 수 있어서 이 파일 안에만 둔다.
struct Runtime(Rc<Keeper>);
impl Global for Runtime {}

fn keeper(cx: &App) -> Rc<Keeper> {
    cx.global::<Runtime>().0.clone()
}

/// 비밀 값을 채우고 지금 모양으로 옮긴 설정으로 만든다. 어느 하나라도 안 되면 파일에 있던 설정을 그대로 들고 있는다.
fn try_start(def: &DataSourceDef, registry: &Registry, cx: &mut App) -> Result<(Box<dyn Source>, Saved), String> {
    let factory = registry.find_source(&def.kind).ok_or_else(|| match crate::plugins::why_missing(&def.kind, cx) {
        Some(why) => format!("{why} 돌지 않아요. 설정은 그대로 있어요"),
        None => format!("'{}' 종류를 띄울 플러그인이 없어요", def.kind),
    })?;
    let filled = cx.global_mut::<SecretStore>().0.fill(&def.id, &def.config);
    let version = factory.config_version();
    let config = datasource::upgrade(def.version, version, filled, |from, config| guard::catch(|| factory.migrate(from, config))?)?;
    let source = guard::catch(|| factory.source(&config)).map_err(|_| "데이터소스를 띄우다 멈췄어요".to_string())?;
    Ok((source, Saved { version, config }))
}

fn start(def: &DataSourceDef, registry: &Registry, cx: &mut App) -> Running {
    let (hub, saved) = match try_start(def, registry, cx) {
        Ok((source, saved)) => {
            let hub = Hub::new(cx);
            keeper(cx).add(&def.id, source, hub.clone(), cx);
            (hub, saved)
        }
        Err(problem) => (Hub::unavailable(problem, cx), Saved { version: def.version, config: def.config.clone() }),
    };
    cx.default_global::<SavedConfigs>().0.insert(def.id.clone(), saved);
    Running { id: def.id.clone(), kind: def.kind.clone(), name: def.name.clone(), hub }
}

/// 처음 켤 때: 작업 공간의 데이터소스를 모두 띄운다.
pub fn start_all(ws: &Workspace, registry: Rc<Registry>, secrets: Secrets, cx: &mut App) {
    cx.set_global(LastNumber(ws.last_source_number()));
    cx.set_global(SecretStore(secrets));
    let installed = engine::install(cx);
    cx.set_global(Runtime(Rc::new(installed)));
    let mut running: Vec<Running> = ws.data_sources.iter().map(|d| start(d, &registry, cx)).collect();
    // 본체가 하는 일(열기, 알림 …)도 데이터소스처럼 시킨다. 저장하지 않고 데이터소스 창에도 보이지 않는다.
    if running.iter().all(|r| r.id != host::ID) {
        let hub = Hub::new(cx);
        let source = crate::host::source(cx);
        keeper(cx).add(host::ID, source, hub.clone(), cx);
        running.push(Running { id: host::ID.into(), kind: HOST_KIND.into(), name: "Corathing".into(), hub });
    }
    cx.set_global(Sources(running));
    cx.set_global(AppRegistry(registry));
    keep_ages_fresh(cx);
    live::bump_generation(cx);
}

/// 옛 값이 있는 데이터소스를 10초마다 다시 그리게 한다. 새 값이 오지 않아도 "3분 전" 은 바뀐다.
/// 다른 데이터소스의 값을 지켜보는 데이터소스에도 그 값이 낡았다고 알린다.
fn keep_ages_fresh(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(10)).await;
            cx.update(|cx| {
                engine::pump(cx);
                let hubs: Vec<Entity<Hub>> = cx.try_global::<Sources>().map(|s| s.0.iter().map(|r| r.hub.clone()).collect()).unwrap_or_default();
                let now = clock::now_utc();
                for hub in hubs.into_iter().filter(|h| h.read(cx).state.any_stale(now)).collect::<Vec<_>>() {
                    hub.update(cx, |_, cx| cx.notify());
                }
            });
        }
    })
    .detach();
}

/// 본체 자리의 종류. 저장 파일에서 온 것과 가린다.
const HOST_KIND: &str = "host";

/// 데이터소스가 내는 지금 설정(바뀐 값 포함). 내지 못하면 마지막으로 받은 것.
fn current_config(r: &Running, cx: &App) -> Json {
    keeper(cx).config(&r.id, cx).unwrap_or_else(|| cx.try_global::<SavedConfigs>().and_then(|s| s.0.get(&r.id)).map_or(Json::Null, |s| s.config.clone()))
}

/// 저장할 목록. 비밀 값은 자리만 남기고 따로 저장한다. 비밀 값을 저장하지 못했으면 그 까닭도 준다.
pub fn collect(cx: &mut App) -> (Vec<DataSourceDef>, Result<(), String>) {
    let registry = registry(cx);
    let now: Vec<(String, String, String, Json)> = cx
        .try_global::<Sources>()
        .map(|s| s.0.iter().filter(|r| r.kind != HOST_KIND).map(|r| (r.id.clone(), r.kind.clone(), r.name.clone(), current_config(r, cx))).collect())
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
    let id = new_id(cx);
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

/// 보드 파일이 이미 있는 것으로 볼 데이터소스들 (본체 포함).
pub fn existing(cx: &App) -> Vec<Existing> {
    let points = |id: &str| live::hub(cx, id).map(|h| h.read(cx).state.points().iter().map(|p| p.id.clone()).collect()).unwrap_or_default();
    let actions = |id: &str| Some(live::actions_of(cx, id).into_iter().map(|a| a.id).collect::<Vec<_>>()).filter(|a| !a.is_empty());
    live::list(cx).into_iter().map(|(id, name, kind)| Existing { points: points(&id), actions: actions(&id), id, kind, name }).collect()
}

/// 보드 파일의 새 데이터소스를 모두 띄운다. 파일 안의 이름 → 번호를 돌려준다 (이미 있던 것 포함).
pub fn add_from_file(plan: &Plan, cx: &mut App) -> BTreeMap<String, String> {
    let mut ids: BTreeMap<String, String> = plan.reused.iter().map(|r| (r.key.clone(), r.id.clone())).collect();
    let Some(registry) = registry(cx) else { return ids };
    // 서로 가리킬 수 있어서 번호부터 모두 정한다.
    for source in &plan.sources {
        ids.insert(source.key.clone(), new_id(cx));
    }
    for source in &plan.sources {
        let def = DataSourceDef { id: ids[&source.key].clone(), kind: source.kind.clone(), name: source.name.clone(), version: source.version, config: resolve(&source.config, &ids) };
        let running = start(&def, &registry, cx);
        cx.default_global::<Sources>().0.push(running);
    }
    live::bump_generation(cx);
    ids
}

fn new_id(cx: &mut App) -> String {
    let last = cx.default_global::<LastNumber>();
    last.0 += 1;
    format!("{SOURCE_PREFIX}{}", last.0)
}

/// 오류로 멈춰서 다시 켜야 하는가.
pub fn is_stopped(id: &str, cx: &App) -> bool {
    keeper(cx).is_stopped(id, cx)
}

/// 멈춘 데이터소스를 마지막으로 받은 설정으로 다시 켠다.
pub fn restart(id: &str, cx: &mut App) {
    let Some(config) = cx.default_global::<SavedConfigs>().0.get(id).map(|s| s.config.clone()) else { return };
    restart_with(id, &config, cx);
}

fn restart_with(id: &str, config: &Json, cx: &mut App) {
    let Some((kind, hub)) = cx.try_global::<Sources>().and_then(|s| s.0.iter().find(|r| r.id == id)).map(|r| (r.kind.clone(), r.hub.clone())) else { return };
    let source = registry(cx).and_then(|r| guard::catch(|| Some(r.find_source(&kind)?.source(config))).ok().flatten());
    if let Some(source) = source {
        keeper(cx).add(id, source, hub, cx);
    }
}

pub fn remove(id: &str, cx: &mut App) {
    cx.default_global::<Waiting>().0.retain(|(owner, _, _)| owner != id);
    keeper(cx).remove(id, cx);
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

/// 설정 칸에 함께 보일 고를 것. 목록이 없는 칸이면 None. 부를 때마다 새로 찾는다.
pub fn suggestions(id: &str, field: &Field, cx: &App) -> Option<Vec<Choice>> {
    let (_, _, kind) = live::list(cx).into_iter().find(|(i, _, _)| i == id)?;
    let registry = registry(cx)?;
    let factory = registry.find_source(&kind)?;
    // 목록을 찾다가 고장 나도 칸에 적을 수는 있다.
    guard::catch(|| factory.suggestions(&field.id)).unwrap_or_default()
}

/// 고친 칸을 적어 두기만 한다. [`apply_waiting`] 이 넣는다. 같은 칸은 마지막 값만 남는다.
pub fn put_off(id: &str, field: &Field, value: Json, cx: &mut App) {
    let waiting = &mut cx.default_global::<Waiting>().0;
    waiting.retain(|(owner, f, _)| owner != id || f.id != field.id);
    waiting.push((id.to_string(), field.clone(), value));
}

/// 적어 둔 칸을 고친 차례대로 모두 넣는다. 넣지 못한 것이 있으면 그 까닭.
pub fn apply_waiting(cx: &mut App) -> Option<String> {
    let waiting = std::mem::take(&mut cx.default_global::<Waiting>().0);
    let problems: Vec<String> = waiting.into_iter().filter_map(|(id, field, value)| set_config_value(&id, &field, value, cx)).collect();
    (!problems.is_empty()).then(|| problems.join(" / "))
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
    if live::hub(cx, id).is_some() {
        if is_stopped(id, cx) {
            // 잘못된 설정 때문에 멈췄을 수 있어서, 멈춘 것은 새 설정으로 다시 켠다.
            restart_with(id, &config, cx);
        } else if engine::runs(id, cx)
            && let Err(error) = keeper(cx).reconfigure(id, &config, cx)
        {
            return Some(format!("플러그인 오류로 설정을 바꾸지 못했어요: {error}"));
        }
        if let Some(saved) = cx.default_global::<SavedConfigs>().0.get_mut(id) {
            saved.config = config;
        }
    }
    let kept = self::config(id, cx).get(key).cloned().unwrap_or(Json::Null);
    (value.is_number() && value.as_f64() != kept.as_f64()).then(|| format!("여기에 쓸 수 없는 값이에요: {value} (지금 쓰는 값: {kept})"))
}

/// 데이터소스 창에 보일 (id, 이름, 종류 이름) — 종류 이름은 플러그인이 정한 한국어 이름.
pub fn described(cx: &App) -> Vec<(String, String, String)> {
    let registry = registry(cx);
    live::list(cx)
        .into_iter()
        .filter(|(_, _, kind)| kind != HOST_KIND)
        .map(|(id, name, kind)| {
            let kind_name = registry
                .as_ref()
                .and_then(|r| r.find_source(&kind).map(|f| f.display_name().to_string()))
                .unwrap_or(kind);
            (id, name, kind_name)
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use corathing_sdk::corathing_core::datasource::DataSourceDef;
    use corathing_sdk::corathing_runtime::{Cx, Reply};
    use corathing_sdk::live::{Args, DataSourceFactory, Value, actions, args_from_json};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;

    struct Boxes;

    struct Holder(Json);

    impl Holder {
        fn set(&mut self, args: &Args) -> Value {
            let value = args.get(actions::VALUE).cloned().unwrap_or(Value::Empty);
            self.0["n"] = json!(value.as_f64());
            value
        }
    }

    impl Source for Holder {
        fn start(&mut self, cx: &mut Cx) {
            cx.publish("n", Value::Number(self.0["n"].as_f64().expect("숫자가 아니다")));
        }
        fn invoke(&mut self, _action: &str, args: &Args, cx: &mut Cx) -> Reply {
            let value = self.set(args);
            cx.publish("n", value);
            Reply::done()
        }
        fn config(&self) -> Option<Json> {
            Some(self.0.clone())
        }
        fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
            self.0 = config.clone();
            self.start(cx);
        }
    }

    impl DataSourceFactory for Boxes {
        fn key(&self) -> &'static str {
            "test.box"
        }
        fn display_name(&self) -> &'static str {
            "상자"
        }
        fn default_config(&self) -> Json {
            json!({ "n": 1.0 })
        }
        fn config_fields(&self) -> Vec<Field> {
            vec![Field::number("n", "수"), Field::text("note", "메모"), Field::secret("key", "열쇠")]
        }
        fn suggestions(&self, field: &str) -> Option<Vec<Choice>> {
            match field {
                "note" => Some(vec![Choice { value: "하나".into(), name: "하나 · 첫째".into() }, Choice { value: "둘".into(), name: "둘".into() }]),
                "n" => panic!("찾다가 고장 났다"),
                _ => None,
            }
        }
        fn source(&self, config: &Json) -> Box<dyn Source> {
            Box::new(Holder(config.clone()))
        }
    }

    /// 잠그지 않는 비밀 값 저장소.
    pub(crate) struct Plain;
    impl corathing_sdk::corathing_core::secrets::Sealer for Plain {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.to_vec())
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            Ok(sealed.to_vec())
        }
    }

    /// 숫자·메모·열쇠 칸이 있는 ds1, ds2 와 종류를 모르는 ds3 을 띄운다.
    pub(crate) fn open(cx: &mut App) {
        let mut registry = Registry::default();
        registry.data_source(Boxes);
        let def = |id: &str, kind: &str| DataSourceDef { id: id.into(), kind: kind.into(), name: id.into(), version: 1, config: json!({ "n": 1.0 }) };
        let mut ws = Workspace::sample();
        ws.data_sources = vec![def("ds1", "test.box"), def("ds2", "test.box"), def("ds3", "no.plugin")];
        start_all(&ws, Rc::new(registry), Secrets::new(None, Box::new(Plain)), cx);
    }

    fn value(id: &str, cx: &App) -> Option<Value> {
        live::hub(cx, id)?.read(cx).state.latest("n").cloned()
    }

    #[test]
    fn sources_start_change_and_save() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            open(cx);
            let (number, secret) = (Field::number("n", "수"), Field::secret("key", "열쇠"));
            assert_eq!(value("ds1", cx), Some(Value::Number(1.0)));
            assert_eq!(live::invoke(cx, "ds1", actions::SET, &args_from_json(&json!({ "value": 2.0 }))).problem(), None);
            assert_eq!(config("ds1", cx)["n"], 2.0, "바뀐 값이 저장할 설정에 있다");
            assert_eq!(set_config_value("ds1", &number, json!(3.0), cx), None);
            assert_eq!((value("ds1", cx), value("ds2", cx)), (Some(Value::Number(3.0)), Some(Value::Number(1.0))));
            assert_eq!(set_secret("ds1", &secret, json!("pw"), cx), None);
            assert_eq!(config("ds1", cx)["key"], "pw");
            // 종류를 모르는 것은 하지 못한다고 알리고 설정은 그대로 둔다.
            assert_eq!(live::invoke(cx, "ds3", actions::SET, &Args::new()).problem().unwrap(), "이 데이터소스를 띄울 플러그인이 없어요");
            assert!(live::actions_of(cx, "ds3").is_empty());
            assert!(live::hub(cx, "ds3").unwrap().read(cx).state.status.as_ref().unwrap().contains("no.plugin"));
            let (defs, _) = collect(cx);
            assert_eq!(defs[0].config, json!({ "n": 3.0, "key": { "$secret": "ds1.key" } }), "비밀 값은 자리만 남는다");
            assert_eq!(defs[2].config, json!({ "n": 1.0 }));

            let id = &add("test.box", cx).unwrap();
            assert_eq!(value(id, cx), Some(Value::Number(1.0)));
            remove(id, cx);
            assert!(live::hub(cx, id).is_none());
            assert_eq!(live::invoke(cx, id, actions::SET, &Args::new()).problem().unwrap(), format!("데이터소스 '{id}' 가 없어요"));
        });
    }

    #[test]
    fn a_stopped_source_keeps_its_settings_and_starts_again() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            open(cx);
            let number = Field::number("n", "수");
            live::invoke(cx, "ds1", actions::SET, &args_from_json(&json!({ "value": 2.0 })));
            // 앱은 2초마다 저장하면서 마지막 설정을 받아 둔다.
            let _ = collect(cx);
            assert!(set_config_value("ds1", &number, Json::Null, cx).unwrap().contains("숫자가 아니다"));
            assert!(is_stopped("ds1", cx));
            assert_eq!(collect(cx).0[0].config["n"], 2.0, "멈춰도 설정은 남는다");
            restart("ds1", cx);
            assert!(!is_stopped("ds1", cx));
            assert_eq!(value("ds1", cx), Some(Value::Number(2.0)));

            // 멈춘 것은 설정을 고쳐도 다시 켜진다.
            set_config_value("ds1", &number, Json::Null, cx);
            assert!(is_stopped("ds1", cx));
            assert_eq!(set_config_value("ds1", &number, json!(5.0), cx), None);
            assert_eq!((is_stopped("ds1", cx), value("ds1", cx)), (false, Some(Value::Number(5.0))));
        });
    }
}
