//! 네트워크 프로필 데이터소스: IP 설정 묶음을 저장해 두고 한 번에 바꾼다 (C# 판 `NetworkProfiles`, IPMate 와 비슷).
//!
//! - 항목 목록 `profiles`: 이름, 어댑터, DHCP, 주소, 마스크, 게이트웨이, DNS. 기본 동작은 `apply` (적용).
//! - 포인트: `active` (지금 설정과 맞는 프로필 이름), `address` (기본 어댑터의 IP), `adapter`, `adapters` (어댑터 이름들).
//! - 액션: `apply` (item), `capture` (지금 설정을 새 프로필로), `refresh`, `add`·`update`·`remove`·`duplicate`.
//! - 읽기는 PowerShell 의 `Get-NetIPConfiguration`, 바꾸기는 netsh 를 관리자 권한(UAC 창)으로 돌린다. 윈도우에서만 된다.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use corathing_sdk::corathing_core::netprofile::{self, Adapter, Profile};
use corathing_sdk::Field;
use corathing_sdk::live::{
    ActionInfo, Args, CollectionInfo, DataSource, DataSourceFactory, Hub, Item, Outcome, PointInfo, Value, ValueKind, actions, run_job, texts,
};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::command::run_command_raw;
use super::common::{arg, first_config, new_item_fields, next_config};

const PROFILES: &str = "profiles";
const CAPTURE: &str = "capture";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
struct Config {
    #[serde(default)]
    default_adapter: String,
    #[serde(default)]
    profiles: Vec<Profile>,
}

/// PowerShell 을 창 없이 돌려 표준 출력을 받는다.
fn powershell(script: &str, timeout: Duration) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("IP 설정은 윈도우에서만 읽고 바꿀 수 있어요".into());
    }
    let args = format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command \"{}\"", script.replace('"', "\\\""));
    run_command_raw("powershell", &args, timeout)
}

fn read_adapters() -> Result<Vec<Adapter>, String> {
    netprofile::parse_adapters(&powershell(netprofile::READ_SCRIPT, Duration::from_secs(20))?)
}

pub struct NetProfilesFactory;

impl DataSourceFactory for NetProfilesFactory {
    fn key(&self) -> &'static str {
        "basics.net_profiles"
    }
    fn display_name(&self) -> &'static str {
        "네트워크 프로필"
    }
    fn description(&self) -> &'static str {
        "IP 설정(고정 IP·DHCP·DNS)을 저장해 두고 한 번에 바꿔요. 윈도우에서 관리자 확인 창이 떠요."
    }
    fn default_name(&self) -> &'static str {
        "IP 프로필"
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "default_adapter": "", "profiles": [] })
    }
    fn config_fields(&self) -> Vec<Field> {
        vec![Field::text("default_adapter", "기본 어댑터").hint("예: 이더넷, Wi-Fi. 비우면 인터넷에 연결된 어댑터")]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let config: Config = first_config(config);
        let mut source = NetSource { config, adapters: Rc::new(RefCell::new(Vec::new())), watch: None };
        source.publish(&hub, cx);
        source.watch(&hub, cx);
        Box::new(source)
    }
}

struct NetSource {
    config: Config,
    adapters: Rc<RefCell<Vec<Adapter>>>,
    watch: Option<Task<()>>,
}

fn publish_state(config: &Config, adapters: &[Adapter], hub: &Entity<Hub>, cx: &mut App) {
    let default = netprofile::pick_adapter(adapters, &config.default_adapter);
    let adapter_of = |p: &Profile| if p.adapter.trim().is_empty() { default.clone() } else { Some(p.adapter.clone()) };
    let active: Vec<&Profile> = config
        .profiles
        .iter()
        .filter(|p| adapter_of(p).and_then(|a| adapters.iter().find(|x| x.name.eq_ignore_ascii_case(&a))).is_some_and(|a| netprofile::matches(p, a)))
        .collect();
    let items: Vec<Item> = config
        .profiles
        .iter()
        .map(|p| Item {
            id: p.id.clone(),
            title: p.name.clone(),
            subtitle: Some(netprofile::describe(p)),
            fields: netprofile::to_fields(p),
            active: active.iter().any(|a| a.id == p.id),
        })
        .collect();
    let address = default
        .as_ref()
        .and_then(|d| adapters.iter().find(|a| &a.name == d))
        .and_then(|a| a.addresses.first())
        .map(|a| a.0.clone())
        .unwrap_or_default();
    let updates = vec![
        ("active".to_string(), Value::Text(active.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))),
        ("address".to_string(), Value::Text(address)),
        ("adapter".to_string(), Value::Text(default.unwrap_or_default())),
        ("adapters".to_string(), Value::Text(adapters.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "))),
    ];
    hub.update(cx, |hub, cx| {
        hub.state.set_points(vec![
            PointInfo::new("active", "지금 프로필", ValueKind::Text),
            PointInfo::new("address", "IP 주소", ValueKind::Text),
            PointInfo::new("adapter", "기본 어댑터", ValueKind::Text),
            PointInfo::new("adapters", "어댑터 목록", ValueKind::Text),
        ]);
        hub.state.set_collections(vec![CollectionInfo {
            id: PROFILES.into(),
            name: "프로필".into(),
            fields: vec![
                Field::text(netprofile::NAME, "이름"),
                Field::text(netprofile::ADAPTER, "어댑터"),
                Field::boolean(netprofile::DHCP, "IP 자동"),
                Field::text(netprofile::ADDRESS, "주소"),
                Field::text(netprofile::MASK, "마스크"),
                Field::text(netprofile::GATEWAY, "게이트웨이"),
                Field::boolean(netprofile::DNS_DHCP, "DNS 자동"),
                Field::text(netprofile::DNS1, "DNS 1"),
                Field::text(netprofile::DNS2, "DNS 2"),
            ],
            item_actions: vec![actions::APPLY.into()],
            editable: true,
        }]);
        hub.state.set_items(PROFILES, items);
        hub.publish_all(updates, cx);
    });
}

/// 어댑터를 다시 읽어 낸다 (백그라운드).
fn reload(config: Config, adapters: Rc<RefCell<Vec<Adapter>>>, hub: Entity<Hub>, cx: &mut App) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let read = cx.background_executor().spawn(async { read_adapters() }).await;
        cx.update(|cx| match read {
            Ok(list) => {
                *adapters.borrow_mut() = list;
                hub.update(cx, |hub, _| hub.state.status = None);
                publish_state(&config, &adapters.borrow(), &hub, cx);
                Ok(())
            }
            Err(e) => {
                hub.update(cx, |hub, cx| {
                    hub.state.status = Some(e.clone());
                    cx.notify();
                });
                Err(e)
            }
        })
    })
}

impl NetSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        publish_state(&self.config, &self.adapters.borrow(), hub, cx);
    }

    /// 처음, 그리고 15초마다 어댑터를 다시 읽는다 (다른 프로그램이 바꿨을 수 있다).
    fn watch(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let (config, adapters, hub) = (self.config.clone(), self.adapters.clone(), hub.clone());
        self.watch = Some(cx.spawn(async move |cx| {
            loop {
                let task = cx.update(|cx| reload(config.clone(), adapters.clone(), hub.clone(), cx));
                let _ = task.await;
                cx.background_executor().timer(Duration::from_secs(15)).await;
            }
        }));
    }

    fn index(&self, args: &Args) -> Option<usize> {
        let item = arg(args, actions::ITEM);
        self.config.profiles.iter().position(|p| p.id == item).or_else(|| self.config.profiles.iter().position(|p| p.name == item))
    }

    fn apply_profile(&self, profile: &Profile, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        if let Some(e) = netprofile::validate(profile) {
            return Outcome::fail(e);
        }
        if !cfg!(windows) {
            return Outcome::fail("IP 설정은 윈도우에서만 바꿀 수 있어요");
        }
        let adapter = if profile.adapter.trim().is_empty() {
            netprofile::pick_adapter(&self.adapters.borrow(), &self.config.default_adapter)
        } else {
            Some(profile.adapter.trim().to_string())
        };
        let Some(adapter) = adapter else { return Outcome::fail("어댑터를 찾지 못했어요. 어댑터 이름을 정해 주세요") };
        let commands = match netprofile::build_commands(profile, &adapter) {
            Ok(c) => c,
            Err(e) => return Outcome::fail(e),
        };
        let script = netprofile::elevate_script(&commands);
        let (config, adapters, hub) = (self.config.clone(), self.adapters.clone(), hub.clone());
        let name = profile.name.clone();
        let note = format!("'{name}' 을 {adapter} 에 적용하는 중 (관리자 확인 창이 떠요)");
        run_job(&hub.clone(), note, cx, async move |cx| {
            let applied = cx.background_executor().spawn(async move { powershell(&script, Duration::from_secs(120)) }).await;
            let _ = cx.update(|cx| reload(config, adapters, hub, cx)).await;
            match applied {
                Ok(_) => Ok(format!("'{name}' 을 적용했어요")),
                Err(e) if e.contains("canceled") || e.contains("취소") => Err("관리자 확인 창을 닫았어요".into()),
                Err(e) => Err(format!("'{name}' 을 적용하지 못했어요: {e}")),
            }
        })
    }
}

impl DataSource for NetSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::APPLY, "프로필 적용", vec![Field::item(actions::ITEM, "프로필", PROFILES)])
                .confirm("'{item}' 프로필을 적용할까요? 네트워크가 잠깐 끊길 수 있어요."),
            ActionInfo::new(CAPTURE, "지금 설정 저장", vec![Field::text("name", "프로필 이름")]),
            ActionInfo::new(actions::REFRESH, "다시 읽기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        let ids = |c: &Config| c.profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let result = match action {
            actions::APPLY => {
                return match self.index(args) {
                    Some(i) => {
                        let p = self.config.profiles[i].clone();
                        self.apply_profile(&p, hub, cx)
                    }
                    None => Outcome::fail(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
                };
            }
            actions::REFRESH => {
                let reading = reload(self.config.clone(), self.adapters.clone(), hub.clone(), cx);
                return run_job(hub, "다시 읽는 중", cx, async move |_| reading.await.map(|()| "다시 읽었어요".into()));
            }
            CAPTURE => {
                let adapters = self.adapters.borrow();
                let Some(name) = netprofile::pick_adapter(&adapters, &self.config.default_adapter) else {
                    return Outcome::fail("읽은 어댑터가 없어요");
                };
                let Some(adapter) = adapters.iter().find(|a| a.name == name) else { return Outcome::fail(format!("'{name}' 어댑터를 찾지 못했어요")) };
                let id = netprofile::next_id(ids(&self.config).iter().map(String::as_str));
                let label = if arg(args, "name").trim().is_empty() { format!("{name} 지금 설정") } else { arg(args, "name").trim().to_string() };
                let p = netprofile::from_adapter(adapter, &id, &label);
                drop(adapters);
                self.config.profiles.push(p);
                Ok(())
            }
            actions::ADD => {
                let id = netprofile::next_id(ids(&self.config).iter().map(String::as_str));
                let mut p = Profile { id, name: "새 프로필".into(), dhcp: true, dns_dhcp: true, ..Default::default() };
                netprofile::apply_fields(&mut p, &new_item_fields(args)).map(|_| self.config.profiles.push(p))
            }
            actions::UPDATE => match self.index(args) {
                Some(i) => {
                    let mut p = self.config.profiles[i].clone();
                    netprofile::apply_fields(&mut p, &texts(args)).map(|_| self.config.profiles[i] = p)
                }
                None => Err(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
            },
            actions::REMOVE => match self.index(args) {
                Some(i) => {
                    self.config.profiles.remove(i);
                    Ok(())
                }
                None => Err(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
            },
            actions::DUPLICATE => match self.index(args) {
                Some(i) => {
                    let mut p = self.config.profiles[i].clone();
                    p.id = netprofile::next_id(ids(&self.config).iter().map(String::as_str));
                    p.name = format!("{} 사본", p.name);
                    self.config.profiles.push(p);
                    Ok(())
                }
                None => Err(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
            },
            _ => return Outcome::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        };
        match result {
            Ok(()) => {
                self.publish(hub, cx);
                self.watch(hub, cx);
                Outcome::done()
            }
            Err(e) => Outcome::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        let mut next: Config = next_config(config, &self.config);
        if next.profiles.is_empty() {
            next.profiles = std::mem::take(&mut self.config.profiles);
        }
        self.config = next;
        self.publish(hub, cx);
        self.watch(hub, cx);
    }
}
