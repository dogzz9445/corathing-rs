//! 작업 공간의 데이터소스를 띄우고, 저장할 때 다시 모은다.
//!
//! 띄운 데이터소스는 SDK 의 전역 `live::Sources` 에 들어가고, 위젯은 거기서 id 로 찾는다.
//! 새 방식의 데이터소스는 런타임에서 돌고, 여기서는 [`Keeper`] 로 띄우고 지우고 설정을 읽는다.
//! 종류를 모르는 데이터소스(플러그인이 빠짐)는 띄우지 않고 설정만 그대로 둔다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use corathing_sdk::corathing_runtime::Source;
use corathing_sdk::engine::{self, Keeper};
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

/// 런타임을 다루는 권한. 이것이 있으면 어느 데이터소스의 설정이든 읽을 수 있어서 이 파일 안에만 둔다.
struct Runtime(Rc<Keeper>);
impl Global for Runtime {}

fn keeper(cx: &App) -> Rc<Keeper> {
    cx.global::<Runtime>().0.clone()
}

/// 만든 데이터소스.
enum Made {
    /// 화면 안에서 도는 예전 방식.
    Here(Box<dyn DataSource>),
    ForRuntime(Box<dyn Source>),
}

/// 비밀 값을 채우고 지금 모양으로 옮긴 설정으로 띄운다. 어느 하나라도 안 되면 파일에 있던 설정을 그대로 들고 있는다.
fn try_start(def: &DataSourceDef, registry: &Registry, hub: &Entity<Hub>, cx: &mut App) -> Result<(Made, Saved), String> {
    let factory = registry.find_source(&def.kind).ok_or_else(|| format!("'{}' 종류를 띄울 플러그인이 없어요", def.kind))?;
    let filled = cx.global_mut::<SecretStore>().0.fill(&def.id, &def.config);
    let version = factory.config_version();
    let config = datasource::upgrade(def.version, version, filled, |from, config| guard::catch(|| factory.migrate(from, config))?)?;
    let made = match guard::catch(|| factory.source(&config)) {
        Ok(Some(source)) => Ok(Made::ForRuntime(source)),
        Ok(None) => guard::run(cx, |cx| factory.create(&config, hub.clone(), cx)).map(Made::Here),
        Err(error) => Err(error),
    };
    let made = made.map_err(|_| "데이터소스를 띄우다 멈췄어요".to_string())?;
    Ok((made, Saved { version, config }))
}

fn start(def: &DataSourceDef, registry: &Registry, cx: &mut App) -> Running {
    let hub = Hub::new(cx);
    let (source, saved) = match try_start(def, registry, &hub, cx) {
        Ok((Made::Here(source), saved)) => (Some(Rc::new(RefCell::new(source))), saved),
        Ok((Made::ForRuntime(source), saved)) => {
            keeper(cx).add(&def.id, source, hub.clone(), cx);
            (None, saved)
        }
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
    let keeper = engine::install(cx);
    cx.set_global(Runtime(Rc::new(keeper)));
    let running: Vec<Running> = ws.data_sources.iter().map(|d| start(d, &registry, cx)).collect();
    cx.set_global(Sources(running));
    cx.set_global(AppRegistry(registry));
    keep_ages_fresh(cx);
    live::bump_generation(cx);
}

/// 옛 값이 있거나 끝을 알리지 않은 일이 있는 데이터소스를 10초마다 다시 그리게 한다. 새 값이 오지 않아도 "3분 전" 은 바뀐다.
/// 다른 데이터소스의 값을 지켜보는 데이터소스에도 그 값이 낡았다고 알린다.
fn keep_ages_fresh(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(10)).await;
            cx.update(|cx| {
                engine::pump(cx);
                let hubs: Vec<Entity<Hub>> = cx.try_global::<Sources>().map(|s| s.0.iter().map(|r| r.hub.clone()).collect()).unwrap_or_default();
                for hub in hubs.into_iter().filter(|h| h.read(cx).needs_redraw()).collect::<Vec<_>>() {
                    hub.update(cx, |_, cx| cx.notify());
                }
            });
        }
    })
    .detach();
}

/// 데이터소스가 내는 지금 설정(바뀐 값 포함). 내지 못하면 마지막으로 받은 것.
fn current_config(r: &Running, cx: &App) -> Json {
    let given = match &r.source {
        Some(source) => guard::catch(|| source.try_borrow().ok()?.config()).ok().flatten(),
        None => keeper(cx).config(&r.id, cx),
    };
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
    let source = registry(cx).and_then(|r| guard::catch(|| r.find_source(&kind)?.source(config)).ok().flatten());
    if let Some(source) = source {
        keeper(cx).add(id, source, hub, cx);
    }
}

pub fn remove(id: &str, cx: &mut App) {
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
        let changed = match source {
            Some(source) => match source.try_borrow_mut() {
                Ok(mut s) => guard::run(cx, |cx| s.reconfigure(&config, &hub, cx)),
                Err(_) => Ok(()),
            },
            // 잘못된 설정 때문에 멈췄을 수 있어서, 멈춘 것은 새 설정으로 다시 켠다.
            None if is_stopped(id, cx) => {
                restart_with(id, &config, cx);
                Ok(())
            }
            None if engine::runs(id, cx) => keeper(cx).reconfigure(id, &config, cx),
            None => Ok(()),
        };
        if let Err(error) = changed {
            return Some(format!("플러그인 오류로 설정을 바꾸지 못했어요: {error}"));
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

#[cfg(test)]
mod tests {
    use corathing_sdk::corathing_core::datasource::DataSourceDef;
    use corathing_sdk::corathing_runtime::{Cx, Reply};
    use corathing_sdk::live::{Args, DataSourceFactory, Outcome, Value, actions, args_from_json};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;

    /// 같은 데이터소스를 새 방식과 예전 방식으로 하나씩. 어느 쪽이든 본체와 위젯에는 똑같이 보여야 한다.
    struct Boxes(bool);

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
            Source::start(self, cx);
        }
    }

    impl DataSource for Holder {
        fn invoke(&mut self, _action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
            let value = self.set(args);
            hub.update(cx, |hub, cx| hub.publish_all([("n".to_string(), value)], cx));
            Outcome::done()
        }
        fn config(&self) -> Option<Json> {
            Some(self.0.clone())
        }
        fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
            self.0 = config.clone();
            let value = Value::Number(self.0["n"].as_f64().expect("숫자가 아니다"));
            hub.update(cx, |hub, cx| hub.publish_all([("n".to_string(), value)], cx));
        }
    }

    impl DataSourceFactory for Boxes {
        fn key(&self) -> &'static str {
            if self.0 { "test.new" } else { "test.old" }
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
        fn source(&self, config: &Json) -> Option<Box<dyn Source>> {
            self.0.then(|| Box::new(Holder(config.clone())) as Box<dyn Source>)
        }
        fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
            let mut holder = Holder(config.clone());
            DataSource::reconfigure(&mut holder, config, &hub, cx);
            Box::new(holder)
        }
    }

    struct Plain;
    impl corathing_sdk::corathing_core::secrets::Sealer for Plain {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.to_vec())
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            Ok(sealed.to_vec())
        }
    }

    fn open(cx: &mut App) {
        let mut registry = Registry::default();
        registry.data_source(Boxes(true));
        registry.data_source(Boxes(false));
        let def = |id: &str, kind: &str| DataSourceDef { id: id.into(), kind: kind.into(), name: id.into(), version: 1, config: json!({ "n": 1.0 }) };
        let mut ws = Workspace::sample();
        ws.data_sources = vec![def("ds1", "test.new"), def("ds2", "test.old"), def("ds3", "no.plugin")];
        start_all(&ws, Rc::new(registry), Secrets::new(None, Box::new(Plain)), cx);
    }

    fn value(id: &str, cx: &App) -> Option<Value> {
        live::hub(cx, id)?.read(cx).state.latest("n").cloned()
    }

    #[test]
    fn both_kinds_of_sources_look_the_same() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            open(cx);
            let (number, secret) = (Field::number("n", "수"), Field::secret("key", "열쇠"));
            for id in ["ds1", "ds2"] {
                assert_eq!(value(id, cx), Some(Value::Number(1.0)), "{id}");
                assert_eq!(live::invoke(cx, id, actions::SET, &args_from_json(&json!({ "value": 2.0 }))).problem(), None);
                assert_eq!(config(id, cx)["n"], 2.0, "{id}: 바뀐 값이 저장할 설정에 있다");
                assert_eq!(set_config_value(id, &number, json!(3.0), cx), None);
                assert_eq!(value(id, cx), Some(Value::Number(3.0)), "{id}");
                assert_eq!(set_secret(id, &secret, json!("pw"), cx), None);
                assert_eq!(config(id, cx)["key"], "pw", "{id}");
                assert!(!is_stopped(id, cx));
            }
            // 종류를 모르는 것은 하지 못한다고 알리고 설정은 그대로 둔다.
            assert_eq!(live::invoke(cx, "ds3", actions::SET, &Args::new()).problem().unwrap(), "이 데이터소스를 띄울 플러그인이 없어요");
            let (defs, _) = collect(cx);
            for (def, slot) in defs.iter().zip(["ds1.key", "ds2.key"]) {
                assert_eq!(def.config, json!({ "n": 3.0, "key": { "$secret": slot } }), "비밀 값은 자리만 남는다");
            }
            assert_eq!(defs[2].config, json!({ "n": 1.0 }));

            for kind in ["test.new", "test.old"] {
                let id = &add(kind, cx).unwrap();
                assert_eq!(value(id, cx), Some(Value::Number(1.0)));
                remove(id, cx);
                assert!(live::hub(cx, id).is_none());
                assert_eq!(live::invoke(cx, id, actions::SET, &Args::new()).problem().unwrap(), format!("데이터소스 '{id}' 가 없어요"));
            }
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
