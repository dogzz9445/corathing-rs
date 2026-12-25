//! 네트워크 프로필 데이터소스: IP 설정 묶음을 저장해 두고 한 번에 바꾼다 (C# 판 `NetworkProfiles`, IPMate 와 비슷).
//!
//! - 항목 목록 `profiles`: 이름, 어댑터, DHCP, 주소, 마스크, 게이트웨이, DNS. 기본 동작은 `apply` (적용).
//! - 포인트: `active` (지금 설정과 맞는 프로필 이름), `address` (기본 어댑터의 IP), `adapter`, `adapters` (어댑터 이름들).
//! - 액션: `apply` (item), `capture` (지금 설정을 새 프로필로), `refresh`, `add`·`update`·`remove`·`duplicate`.
//! - 읽기는 PowerShell 의 `Get-NetIPConfiguration`, 바꾸기는 netsh 를 관리자 권한(UAC 창)으로 돌린다. 윈도우에서만 된다.

use std::collections::HashMap;
use std::time::Duration;

use corathing_sdk::corathing_core::netprofile::{self, Adapter, Profile};
use corathing_sdk::Field;
use corathing_sdk::corathing_runtime::{Cx, Job, Message, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, CollectionInfo, DataSourceFactory, Vetted, Item, PointInfo, Value, ValueKind, actions, texts};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::command::run_command_raw;
use super::common::{arg, first_config, new_item_fields, next_config, strict_config, unless};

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
    fn example(&self) -> Json {
        serde_json::json!({ "default_adapter": "이더넷", "profiles": [
            { "id": "p1", "name": "집", "dhcp": true, "dns_dhcp": true },
            { "id": "p2", "name": "실험실", "dhcp": false, "address": "192.168.10.20", "mask": "255.255.255.0", "gateway": "192.168.10.1", "dns_dhcp": false, "dns1": "192.168.10.1" },
        ] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (config, vetted) = strict_config::<Config>(config)?;
        let problems = config.profiles.iter().enumerate().filter_map(|(i, p)| Some(format!("profiles[{i}]: {}", netprofile::validate(p)?)));
        unless(problems.collect(), vetted.points(["active", "address", "adapter", "adapters"]))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(NetSource { config: first_config(config), adapters: Vec::new(), jobs: HashMap::new(), last_job: 0 })
    }
}

struct NetSource {
    config: Config,
    adapters: Vec<Adapter>,
    /// 시킨 일. 저마다 따로 돌아서 번호로 찾는다.
    jobs: HashMap<u64, Job>,
    last_job: u64,
}

/// 가끔 다시 읽는 일과 알람의 이름.
const WATCH: &str = "watch";

/// 뒤에서 다시 읽은 어댑터.
struct Read {
    adapters: Result<Vec<Adapter>, String>,
    /// 시킨 일이면 그 번호와 결과.
    asked: Option<(u64, Result<String, String>)>,
}

fn publish_state(config: &Config, adapters: &[Adapter], cx: &mut Cx) {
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
    let state = cx.state_mut();
    state.set_points(vec![
        PointInfo::new("active", "지금 프로필", ValueKind::Text),
        PointInfo::new("address", "IP 주소", ValueKind::Text),
        PointInfo::new("adapter", "기본 어댑터", ValueKind::Text),
        PointInfo::new("adapters", "어댑터 목록", ValueKind::Text),
    ]);
    state.set_collections(vec![CollectionInfo {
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
    state.set_items(PROFILES, items);
    cx.publish_results(updates.into_iter().map(|(point, value)| (point, Ok(value))));
}

impl NetSource {
    fn publish(&self, cx: &mut Cx) {
        publish_state(&self.config, &self.adapters, cx);
    }

    /// 지금, 그리고 15초마다 어댑터를 다시 읽는다 (다른 프로그램이 바꿨을 수 있다).
    fn watch(&self, cx: &mut Cx) {
        cx.cancel_timer(WATCH);
        cx.cancel_work(WATCH);
        cx.work(WATCH, || Read { adapters: read_adapters(), asked: None });
    }

    /// 시킨 일을 뒤에서 한다. `work` 는 다시 읽은 어댑터와 일의 결과를 돌려준다.
    fn ask(&mut self, note: String, work: impl FnOnce() -> (Result<Vec<Adapter>, String>, Result<String, String>) + Send + 'static, cx: &mut Cx) -> Reply {
        self.last_job += 1;
        let id = self.last_job;
        self.jobs.insert(id, cx.start_job(note));
        cx.work(&format!("job{id}"), move || {
            let (adapters, result) = work();
            Read { adapters, asked: Some((id, result)) }
        });
        Reply::Started
    }

    fn index(&self, args: &Args) -> Option<usize> {
        let item = arg(args, actions::ITEM);
        self.config.profiles.iter().position(|p| p.id == item).or_else(|| self.config.profiles.iter().position(|p| p.name == item))
    }

    fn apply_profile(&mut self, profile: &Profile, cx: &mut Cx) -> Reply {
        if let Some(e) = netprofile::validate(profile) {
            return Reply::fail(e);
        }
        if !cfg!(windows) {
            return Reply::fail("IP 설정은 윈도우에서만 바꿀 수 있어요");
        }
        let adapter = if profile.adapter.trim().is_empty() {
            netprofile::pick_adapter(&self.adapters, &self.config.default_adapter)
        } else {
            Some(profile.adapter.trim().to_string())
        };
        let Some(adapter) = adapter else { return Reply::fail("어댑터를 찾지 못했어요. 어댑터 이름을 정해 주세요") };
        let commands = match netprofile::build_commands(profile, &adapter) {
            Ok(c) => c,
            Err(e) => return Reply::fail(e),
        };
        let script = netprofile::elevate_script(&commands);
        let name = profile.name.clone();
        let note = format!("'{name}' 을 {adapter} 에 적용하는 중 (관리자 확인 창이 떠요)");
        let work = move || {
            let applied = match powershell(&script, Duration::from_secs(120)) {
                Ok(_) => Ok(format!("'{name}' 을 적용했어요")),
                Err(e) if e.contains("canceled") || e.contains("취소") => Err("관리자 확인 창을 닫았어요".into()),
                Err(e) => Err(format!("'{name}' 을 적용하지 못했어요: {e}")),
            };
            (read_adapters(), applied)
        };
        self.ask(note, work, cx)
    }
}

impl Source for NetSource {
    fn start(&mut self, cx: &mut Cx) {
        self.publish(cx);
        self.watch(cx);
    }

    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        self.watch(cx);
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        let Ok(read) = message.downcast::<Read>() else { return };
        let problem = match read.adapters {
            Ok(adapters) => {
                self.adapters = adapters;
                self.publish(cx);
                None
            }
            Err(e) => Some(e),
        };
        cx.state_mut().status = problem.clone();
        let Some((id, result)) = read.asked else {
            cx.after(Duration::from_secs(15), WATCH);
            return;
        };
        if let Some(job) = self.jobs.remove(&id) {
            job.finish_with(result, cx);
        }
    }
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::APPLY, "프로필 적용", vec![Field::item(actions::ITEM, "프로필", PROFILES)])
                .confirm("'{item}' 프로필을 적용할까요? 네트워크가 잠깐 끊길 수 있어요."),
            ActionInfo::new(CAPTURE, "지금 설정 저장", vec![Field::text("name", "프로필 이름")]),
            ActionInfo::new(actions::REFRESH, "다시 읽기", vec![]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        let ids = |c: &Config| c.profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let result = match action {
            actions::APPLY => {
                return match self.index(args) {
                    Some(i) => {
                        let p = self.config.profiles[i].clone();
                        self.apply_profile(&p, cx)
                    }
                    None => Reply::fail(format!("프로필 '{}' 이 없어요", arg(args, actions::ITEM))),
                };
            }
            actions::REFRESH => {
                let work = || {
                    let read = read_adapters();
                    let result = read.as_ref().map(|_| "다시 읽었어요".to_string()).map_err(Clone::clone);
                    (read, result)
                };
                return self.ask("다시 읽는 중".into(), work, cx);
            }
            CAPTURE => {
                let Some(name) = netprofile::pick_adapter(&self.adapters, &self.config.default_adapter) else {
                    return Reply::fail("읽은 어댑터가 없어요");
                };
                let Some(adapter) = self.adapters.iter().find(|a| a.name == name) else { return Reply::fail(format!("'{name}' 어댑터를 찾지 못했어요")) };
                let id = netprofile::next_id(ids(&self.config).iter().map(String::as_str));
                let label = if arg(args, "name").trim().is_empty() { format!("{name} 지금 설정") } else { arg(args, "name").trim().to_string() };
                let p = netprofile::from_adapter(adapter, &id, &label);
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
            _ => return Reply::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        };
        match result {
            Ok(()) => {
                self.publish(cx);
                self.watch(cx);
                Reply::done()
            }
            Err(e) => Reply::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        let mut next: Config = next_config(config, &self.config);
        if next.profiles.is_empty() {
            next.profiles = std::mem::take(&mut self.config.profiles);
        }
        self.config = next;
        self.publish(cx);
        self.watch(cx);
    }
}

#[cfg(test)]
mod tests {
    use corathing_sdk::corathing_runtime::Status;
    use serde_json::json;

    use super::super::bench::{Bench, failed};
    use super::*;

    fn office() -> Json {
        json!({ "id": "office", "name": "사무실", "address": "192.168.0.10", "mask": "255.255.255.0", "gateway": "192.168.0.1", "dns1": "8.8.8.8" })
    }

    #[test]
    fn profiles_are_edited() {
        let mut b = Bench::new(NetProfilesFactory, json!({ "profiles": [office()] }));
        assert_eq!(b.actions(), ["apply", "capture", "refresh", "add", "update", "remove"]);
        assert_eq!(b.run(actions::ADD, &[("name", "집")]), Status::Done(None));
        assert_eq!(b.run(actions::DUPLICATE, &[("item", "office")]), Status::Done(None));
        assert_eq!(b.titles(PROFILES), ["사무실", "집", "사무실 사본"]);
        assert_eq!(b.run(actions::UPDATE, &[("item", "집"), (netprofile::NAME, "우리 집")]), Status::Done(None));
        assert_eq!(b.run(actions::REMOVE, &[("item", "office")]), Status::Done(None));
        assert_eq!(b.titles(PROFILES), ["우리 집", "사무실 사본"]);
        assert!(failed(b.run(actions::REMOVE, &[("item", "office")])).contains("없어요"));
        assert_eq!(b.config()["profiles"][0]["name"], "우리 집");
        // 설정 창에서 어댑터만 고쳐도 프로필은 남는다.
        b.0.reconfigure("ds1", &json!({ "default_adapter": "Wi-Fi" })).unwrap();
        assert_eq!(b.titles(PROFILES).len(), 2);
    }

    /// 실제 PC 의 IP 를 바꾸지 않도록 윈도우에서는 돌리지 않는다.
    #[cfg(not(windows))]
    #[test]
    fn applying_waits_for_an_answer() {
        let mut b = Bench::new(NetProfilesFactory, json!({ "profiles": [office()] }));
        b.wait(|b| b.state().status.is_some());
        let (job, status) = b.start(actions::APPLY, &[("item", "office")]);
        assert!(status.is_running());
        assert_eq!(b.0.answer(job, true), Some(Status::Failed("IP 설정은 윈도우에서만 바꿀 수 있어요".into())));
        assert_eq!(failed(b.finish(actions::REFRESH, &[])), "IP 설정은 윈도우에서만 읽고 바꿀 수 있어요");
        // 15초마다 다시 읽는다.
        assert_eq!(b.0.next_timer(), Some(Duration::from_secs(15)));
    }
}
