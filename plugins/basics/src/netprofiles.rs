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
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, CollectionInfo, ConfigField, DataSource, DataSourceFactory, FieldInfo, Hub, Item,
    PointInfo, Value, ValueKind, actions,
};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

const PROFILES: &str = "profiles";
const CAPTURE: &str = "capture";

fn arg<'a>(args: &'a Args, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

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
    crate::http_sources::run_command_raw("powershell", &args, timeout)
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
    fn config_fields(&self) -> Vec<ConfigField> {
        vec![ConfigField::new("default_adapter", "기본 어댑터", ValueKind::Text).hint("예: 이더넷, Wi-Fi. 비우면 인터넷에 연결된 어댑터")]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let config: Config = serde_json::from_value(config.clone()).unwrap_or_default();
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
                FieldInfo::new(netprofile::NAME, "이름", ValueKind::Text),
                FieldInfo::new(netprofile::ADAPTER, "어댑터", ValueKind::Text),
                FieldInfo::new(netprofile::DHCP, "IP 자동", ValueKind::Boolean),
                FieldInfo::new(netprofile::ADDRESS, "주소", ValueKind::Text),
                FieldInfo::new(netprofile::MASK, "마스크", ValueKind::Text),
                FieldInfo::new(netprofile::GATEWAY, "게이트웨이", ValueKind::Text),
                FieldInfo::new(netprofile::DNS_DHCP, "DNS 자동", ValueKind::Boolean),
                FieldInfo::new(netprofile::DNS1, "DNS 1", ValueKind::Text),
                FieldInfo::new(netprofile::DNS2, "DNS 2", ValueKind::Text),
            ],
            item_actions: vec![actions::APPLY.into()],
            editable: true,
        }]);
        hub.state.set_items(PROFILES, items);
        hub.publish_all(updates, cx);
    });
}

/// 어댑터를 다시 읽어 낸다 (백그라운드).
fn reload(config: Config, adapters: Rc<RefCell<Vec<Adapter>>>, hub: Entity<Hub>, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let read = cx.background_executor().spawn(async { read_adapters() }).await;
        cx.update(|cx| match read {
            Ok(list) => {
                *adapters.borrow_mut() = list;
                hub.update(cx, |hub, _| hub.state.status = None);
                publish_state(&config, &adapters.borrow(), &hub, cx);
            }
            Err(e) => hub.update(cx, |hub, cx| {
                hub.state.status = Some(e);
                cx.notify();
            }),
        });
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
                task.await;
                cx.background_executor().timer(Duration::from_secs(15)).await;
            }
        }));
    }

    fn index(&self, args: &Args) -> Option<usize> {
        let item = arg(args, actions::ITEM);
        self.config.profiles.iter().position(|p| p.id == item).or_else(|| self.config.profiles.iter().position(|p| p.name == item))
    }

    fn apply_profile(&self, profile: &Profile, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if let Some(e) = netprofile::validate(profile) {
            return ActionResult::fail(e);
        }
        if !cfg!(windows) {
            return ActionResult::fail("IP 설정은 윈도우에서만 바꿀 수 있어요");
        }
        let adapter = if profile.adapter.trim().is_empty() {
            netprofile::pick_adapter(&self.adapters.borrow(), &self.config.default_adapter)
        } else {
            Some(profile.adapter.trim().to_string())
        };
        let Some(adapter) = adapter else { return ActionResult::fail("어댑터를 찾지 못했어요. 어댑터 이름을 정해 주세요") };
        let commands = match netprofile::build_commands(profile, &adapter) {
            Ok(c) => c,
            Err(e) => return ActionResult::fail(e),
        };
        let script = netprofile::elevate_script(&commands);
        let (config, adapters, hub) = (self.config.clone(), self.adapters.clone(), hub.clone());
        let name = profile.name.clone();
        cx.spawn(async move |cx| {
            let result = cx.background_executor().spawn(async move { powershell(&script, Duration::from_secs(120)) }).await;
            let message = match result {
                Ok(_) => format!("'{name}' 을 적용했어요"),
                Err(e) if e.contains("canceled") || e.contains("취소") => "관리자 확인 창을 닫았어요".to_string(),
                Err(e) => format!("'{name}' 을 적용하지 못했어요: {e}"),
            };
            hub.update(cx, |hub, cx| {
                hub.state.status = Some(message);
                cx.notify();
            });
            let task = cx.update(|cx| reload(config, adapters, hub.clone(), cx));
            task.await;
        })
        .detach();
        ActionResult::ok_with(format!("'{}' 을 {adapter} 에 적용하는 중 (관리자 확인 창이 떠요)", profile.name))
    }
}

impl DataSource for NetSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::APPLY, "프로필 적용", &[actions::ITEM]),
            ActionInfo::new(CAPTURE, "지금 설정 저장", &["name"]),
            ActionInfo::new(actions::REFRESH, "다시 읽기", &[]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let ids = |c: &Config| c.profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let result = match action {
            actions::APPLY => {
                return match self.index(args) {
                    Some(i) => {
                        let p = self.config.profiles[i].clone();
                        self.apply_profile(&p, hub, cx)
                    }
                    None => ActionResult::fail(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
                };
            }
            actions::REFRESH => {
                reload(self.config.clone(), self.adapters.clone(), hub.clone(), cx).detach();
                return ActionResult::ok_with("다시 읽는 중");
            }
            CAPTURE => {
                let adapters = self.adapters.borrow();
                let Some(name) = netprofile::pick_adapter(&adapters, &self.config.default_adapter) else {
                    return ActionResult::fail("읽은 어댑터가 없어요");
                };
                let Some(adapter) = adapters.iter().find(|a| a.name == name) else { return ActionResult::fail(format!("'{name}' 어댑터를 찾지 못했어요")) };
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
                let mut fields = args.clone();
                fields.retain(|k, v| k != actions::COLLECTION && k != "text" && !(k == "name" && v == "새 항목"));
                netprofile::apply_fields(&mut p, &fields).map(|_| self.config.profiles.push(p))
            }
            actions::UPDATE => match self.index(args) {
                Some(i) => {
                    let mut p = self.config.profiles[i].clone();
                    netprofile::apply_fields(&mut p, args).map(|_| self.config.profiles[i] = p)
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
            _ => return ActionResult::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        };
        match result {
            Ok(()) => {
                self.publish(hub, cx);
                self.watch(hub, cx);
                ActionResult::ok()
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        let profiles = std::mem::take(&mut self.config.profiles);
        self.config = serde_json::from_value(config.clone()).unwrap_or_default();
        if self.config.profiles.is_empty() {
            self.config.profiles = profiles;
        }
        self.publish(hub, cx);
        self.watch(hub, cx);
    }
}
