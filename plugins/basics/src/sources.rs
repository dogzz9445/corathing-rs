//! 기본 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱 (C# 판 Variables, ToDos, SystemMetrics, ExecutableApps).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use corathing_sdk::corathing_core::todos::{self, Todos};
use corathing_sdk::corathing_core::variables::{self, Variables};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, CollectionInfo, ConfigField, DataSource, DataSourceFactory, FieldInfo, Hub, Item,
    PointInfo, Value, ValueKind, actions,
};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

fn arg<'a>(args: &'a Args, key: &str) -> &'a str {
    args.get(key).map(String::as_str).unwrap_or("")
}

// ───────────────────────────── 변수 ─────────────────────────────

pub struct VariablesFactory;

impl DataSourceFactory for VariablesFactory {
    fn key(&self) -> &'static str {
        "basics.variables"
    }
    fn display_name(&self) -> &'static str {
        "변수"
    }
    fn description(&self) -> &'static str {
        "직접 정한 값(참거짓·숫자·글자). 토글·슬라이더·글 입력 위젯이 바꾸고, 값 타일이 보여 줘요."
    }
    fn default_name(&self) -> &'static str {
        "새 변수"
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(Variables::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let data: Variables = serde_json::from_value(config.clone()).unwrap_or_default();
        let source = VariablesSource { data };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct VariablesSource {
    data: Variables,
}

impl VariablesSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let mut problems = Vec::new();
        let valid: Vec<(String, Value)> =
            self.data.valid(&mut problems).into_iter().map(|v| (v.id.clone(), v.current())).collect();
        let points = self.data.points();
        let items = self.data.items();
        hub.update(cx, |hub, cx| {
            hub.state.set_points(points);
            hub.state.set_collections(vec![Variables::collection()]);
            hub.state.set_items(variables::COLLECTION, items);
            hub.state.status = (!problems.is_empty()).then(|| problems.join(" / "));
            hub.publish_all(valid, cx);
        });
    }
}

impl DataSource for VariablesSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::SET, "값 바꾸기", &[actions::POINT, actions::VALUE]),
            ActionInfo::new(actions::TOGGLE, "켜고 끄기", &[actions::POINT]),
            ActionInfo::new(actions::ADD, "변수 추가", &["id", "name", "kind", "value"]),
            ActionInfo::new(actions::UPDATE, "변수 고치기", &[actions::ITEM]),
            ActionInfo::new(actions::REMOVE, "변수 지우기", &[actions::ITEM]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        // 항목 목록의 기본 동작(toggle)은 item 인자로 온다.
        let point = if args.contains_key(actions::POINT) { arg(args, actions::POINT) } else { arg(args, actions::ITEM) };
        let result = match action {
            actions::SET => self.data.set(point, arg(args, actions::VALUE)).map(|_| None),
            actions::TOGGLE => self.data.toggle(point).map(|_| None),
            actions::ADD => self.data.add(args).map(|id| Some(format!("'{id}' 를 더했어요"))),
            actions::UPDATE => self.data.update(args).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(arg(args, actions::ITEM)) { Ok(None) } else { Err("그런 변수가 없어요".into()) }
            }
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 변수가 할 수 없는 일이에요")),
        };
        match result {
            Ok(message) => {
                self.publish(hub, cx);
                message.map(ActionResult::ok_with).unwrap_or_else(ActionResult::ok)
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.data).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        if let Ok(data) = serde_json::from_value(config.clone()) {
            self.data = data;
        }
        self.publish(hub, cx);
    }
}

// ───────────────────────────── 할 일 ─────────────────────────────

pub struct TodosFactory;

impl DataSourceFactory for TodosFactory {
    fn key(&self) -> &'static str {
        "basics.todos"
    }
    fn display_name(&self) -> &'static str {
        "할 일 목록"
    }
    fn description(&self) -> &'static str {
        "여러 할 일 위젯이 함께 보는 목록이에요."
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(Todos::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let data: Todos = serde_json::from_value(config.clone()).unwrap_or_default();
        let source = TodosSource { data };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct TodosSource {
    data: Todos,
}

impl TodosSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let values: Vec<(String, Value)> = self.data.values().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let items = self.data.items_view();
        hub.update(cx, |hub, cx| {
            hub.state.set_points(Todos::points());
            hub.state.set_collections(vec![Todos::collection()]);
            hub.state.set_items(todos::COLLECTION, items);
            hub.publish_all(values, cx);
        });
    }
}

impl DataSource for TodosSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::ADD, "할 일 추가", &["text"]),
            ActionInfo::new(actions::TOGGLE, "끝냄 표시 바꾸기", &[actions::ITEM]),
            ActionInfo::new(actions::UPDATE, "할 일 고치기", &[actions::ITEM, "text"]),
            ActionInfo::new(actions::REMOVE, "할 일 지우기", &[actions::ITEM]),
            ActionInfo::new("clear_done", "끝난 일 지우기", &[]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let item = arg(args, actions::ITEM);
        let result: Result<Option<String>, String> = match action {
            actions::ADD => self.data.add(args).map(|_| None),
            actions::TOGGLE => self.data.toggle(item).map(|_| None),
            actions::UPDATE => self.data.update(args).map(|_| None),
            actions::REMOVE => {
                if self.data.remove(item) { Ok(None) } else { Err("그런 할 일이 없어요".into()) }
            }
            "clear_done" => Ok(Some(format!("{}개 지웠어요", self.data.clear_done()))),
            actions::REFRESH => Ok(None),
            other => Err(format!("'{other}' 는 할 일 목록이 할 수 없는 일이에요")),
        };
        match result {
            Ok(message) => {
                self.publish(hub, cx);
                message.map(ActionResult::ok_with).unwrap_or_else(ActionResult::ok)
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.data).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        if let Ok(data) = serde_json::from_value(config.clone()) {
            self.data = data;
        }
        self.publish(hub, cx);
    }
}

// ───────────────────────────── 시스템 지표 ─────────────────────────────

pub struct SystemFactory;

#[derive(Serialize, Deserialize, Clone, Copy)]
struct SystemConfig {
    #[serde(default = "default_interval")]
    interval_ms: u64,
    #[serde(default = "default_history")]
    history: usize,
}

fn default_interval() -> u64 {
    1000
}
fn default_history() -> usize {
    60
}

impl DataSourceFactory for SystemFactory {
    fn key(&self) -> &'static str {
        "basics.system"
    }
    fn display_name(&self) -> &'static str {
        "시스템 지표"
    }
    fn description(&self) -> &'static str {
        "이 PC 의 CPU, 메모리, 디스크, 네트워크 사용량을 재요."
    }
    fn default_name(&self) -> &'static str {
        "내 PC"
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "interval_ms": 1000, "history": 60 })
    }
    fn config_fields(&self) -> Vec<ConfigField> {
        vec![
            ConfigField::new("interval_ms", "재는 간격 (ms)", ValueKind::Number).hint("250 ~ 60000"),
            ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number).hint("10 ~ 600"),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = SystemSource { config: parse_system(config), sampler: Arc::new(Mutex::new(Sampler::new())), task: None };
        source.start(&hub, cx);
        Box::new(source)
    }
}

fn parse_system(config: &Json) -> SystemConfig {
    let mut c: SystemConfig =
        serde_json::from_value(config.clone()).unwrap_or(SystemConfig { interval_ms: 1000, history: 60 });
    c.interval_ms = c.interval_ms.clamp(250, 60_000);
    c.history = c.history.clamp(10, 600);
    c
}

struct SystemSource {
    config: SystemConfig,
    sampler: Arc<Mutex<Sampler>>,
    task: Option<Task<()>>,
}

struct Sampler {
    system: Option<sysinfo::System>,
    networks: Option<sysinfo::Networks>,
    disks: Option<sysinfo::Disks>,
    last: Option<Instant>,
}

struct Snapshot {
    values: Vec<(String, Value)>,
    disk_points: Vec<PointInfo>,
}

/// 디스크 포인트 id: `C:\` → `disk.C`, `/` → `disk.root`, `/home` → `disk.home`.
pub fn disk_id(mount: &str) -> String {
    let cleaned: String = mount.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if cleaned.is_empty() { "disk.root".into() } else { format!("disk.{cleaned}") }
}

impl Sampler {
    fn new() -> Self {
        Sampler {
            system: sysinfo::System::new().ok(),
            networks: sysinfo::Networks::new_with_refreshed_list().ok(),
            disks: sysinfo::Disks::new_with_refreshed_list().ok(),
            last: None,
        }
    }

    fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let elapsed = self.last.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(0.0);
        self.last = Some(now);
        let mut values = Vec::new();
        if let Some(system) = &mut self.system {
            system.refresh_cpu_usage();
            system.refresh_memory();
            let total = system.total_memory() as f64;
            let used = system.used_memory() as f64;
            values.push(("cpu".into(), Value::Number(system.global_cpu_usage() as f64)));
            values.push(("memory".into(), if total > 0.0 { Value::Number(used / total * 100.0) } else { Value::Error("모름".into()) }));
            values.push(("memory.used".into(), Value::Number(used)));
            values.push(("memory.total".into(), Value::Number(total)));
        }
        if let Some(networks) = &mut self.networks {
            networks.refresh(true);
            let (rx, tx) = networks.iter().fold((0u64, 0u64), |(r, t), (_, n)| (r + n.received(), t + n.transmitted()));
            if elapsed > 0.0 {
                values.push(("net.rx".into(), Value::Number(rx as f64 / elapsed)));
                values.push(("net.tx".into(), Value::Number(tx as f64 / elapsed)));
            }
        }
        let mut disk_points = Vec::new();
        if let Some(disks) = &mut self.disks {
            disks.refresh(true);
            // 같은 장치를 여러 곳에 붙인 경우(바인드 마운트)는 가장 짧은 자리 하나만 쓴다.
            let mut picked: Vec<(String, String, f64, f64)> = Vec::new();
            for disk in disks.iter().filter(|d| !d.is_removable() && d.total_space() > 0) {
                let device = disk.name().to_string_lossy().to_string();
                let mount = disk.mount_point().to_string_lossy().to_string();
                let entry = (device.clone(), mount.clone(), disk.total_space() as f64, disk.available_space() as f64);
                match picked.iter_mut().find(|p| !device.is_empty() && p.0 == device) {
                    Some(existing) if mount.len() < existing.1.len() => *existing = entry,
                    Some(_) => {}
                    None => picked.push(entry),
                }
            }
            let mut seen = std::collections::HashSet::new();
            for (_, mount, total, free) in picked {
                let id = disk_id(&mount);
                if !seen.insert(id.clone()) {
                    continue;
                }
                values.push((id.clone(), Value::Number((total - free) / total * 100.0)));
                values.push((format!("{id}.free"), Value::Number(free)));
                values.push((format!("{id}.total"), Value::Number(total)));
                disk_points.push(PointInfo::new(id.clone(), format!("디스크 {mount}"), ValueKind::Number).unit("%").range(Some(0.0), Some(100.0)));
                disk_points.push(PointInfo::new(format!("{id}.free"), format!("디스크 {mount} 남은 공간"), ValueKind::Number).unit("B"));
                disk_points.push(PointInfo::new(format!("{id}.total"), format!("디스크 {mount} 전체"), ValueKind::Number).unit("B"));
            }
        }
        Snapshot { values, disk_points }
    }
}

fn fixed_points() -> Vec<PointInfo> {
    let pct = Some(0.0);
    vec![
        PointInfo::new("cpu", "CPU", ValueKind::Number).unit("%").range(pct, Some(100.0)),
        PointInfo::new("memory", "메모리", ValueKind::Number).unit("%").range(pct, Some(100.0)),
        PointInfo::new("memory.used", "사용 중인 메모리", ValueKind::Number).unit("B"),
        PointInfo::new("memory.total", "전체 메모리", ValueKind::Number).unit("B"),
        PointInfo::new("net.rx", "네트워크 받기", ValueKind::Number).unit("B/s"),
        PointInfo::new("net.tx", "네트워크 보내기", ValueKind::Number).unit("B/s"),
    ]
}

fn apply_snapshot(hub: &mut Hub, snapshot: Snapshot, cx: &mut gpui_kit::Context<Hub>) {
    let mut points = fixed_points();
    points.extend(snapshot.disk_points);
    if hub.state.points().len() != points.len() {
        hub.state.set_points(points);
    }
    hub.publish_all(snapshot.values, cx);
}

impl SystemSource {
    fn start(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let config = self.config;
        let sampler = self.sampler.clone();
        hub.update(cx, |hub, _| {
            hub.state.set_points(fixed_points());
            hub.state.set_history_capacity(config.history);
            hub.state.clear_history();
        });
        let task = hub.update(cx, |_, cx| {
            cx.spawn(async move |hub, cx| {
                loop {
                    let sampler = sampler.clone();
                    let snapshot = cx
                        .background_executor()
                        .spawn(async move { sampler.lock().map(|mut s| s.sample()).ok() })
                        .await;
                    if let Some(snapshot) = snapshot
                        && hub.update(cx, |hub, cx| apply_snapshot(hub, snapshot, cx)).is_err()
                    {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(config.interval_ms)).await;
                }
            })
        });
        self.task = Some(task);
    }
}

impl DataSource for SystemSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 재기", &[])]
    }

    fn invoke(&mut self, action: &str, _args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if action != actions::REFRESH {
            return ActionResult::fail(format!("'{action}' 는 시스템 지표가 할 수 없는 일이에요"));
        }
        let snapshot = self.sampler.lock().map(|mut s| s.sample());
        match snapshot {
            Ok(snapshot) => {
                hub.update(cx, |hub, cx| apply_snapshot(hub, snapshot, cx));
                ActionResult::ok()
            }
            Err(_) => ActionResult::fail("지금은 잴 수 없어요"),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = parse_system(config);
        self.task = None;
        self.start(hub, cx);
    }
}

// ───────────────────────────── 실행 앱 ─────────────────────────────

pub struct AppsFactory;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
struct AppEntry {
    name: String,
    path: String,
    #[serde(default)]
    args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    workdir: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct AppsConfig {
    #[serde(default)]
    apps: Vec<AppEntry>,
}

impl DataSourceFactory for AppsFactory {
    fn key(&self) -> &'static str {
        "basics.apps"
    }
    fn display_name(&self) -> &'static str {
        "실행 앱"
    }
    fn description(&self) -> &'static str {
        "프로그램 경로와 인자를 모아 두고, 항목 목록이나 실행 버튼으로 켜요."
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(AppsConfig::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let config: AppsConfig = serde_json::from_value(config.clone()).unwrap_or_default();
        let source = AppsSource { config };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct AppsSource {
    config: AppsConfig,
}

const APPS: &str = "apps";

/// 인자 글을 나눈다. 큰따옴표로 묶으면 띄어쓰기가 있어도 하나다.
pub fn split_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut current));
                    has = false;
                }
            }
            c => {
                current.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(current);
    }
    out
}

impl AppsSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let items: Vec<Item> = self
            .config
            .apps
            .iter()
            .enumerate()
            .map(|(i, a)| Item {
                id: i.to_string(),
                title: if a.name.trim().is_empty() { a.path.clone() } else { a.name.clone() },
                subtitle: Some(if a.args.is_empty() { a.path.clone() } else { format!("{} {}", a.path, a.args) }),
                fields: [
                    ("name".to_string(), a.name.clone()),
                    ("path".to_string(), a.path.clone()),
                    ("args".to_string(), a.args.clone()),
                    ("workdir".to_string(), a.workdir.clone()),
                ]
                .into(),
                active: false,
            })
            .collect();
        let count = self.config.apps.len() as f64;
        hub.update(cx, |hub, cx| {
            hub.state.set_points(vec![PointInfo::new("count", "앱 수", ValueKind::Number)]);
            hub.state.set_collections(vec![CollectionInfo {
                id: APPS.into(),
                name: "앱".into(),
                fields: vec![
                    FieldInfo::new("name", "이름", ValueKind::Text),
                    FieldInfo::new("path", "경로", ValueKind::Text),
                    FieldInfo::new("args", "인자", ValueKind::Text),
                    FieldInfo::new("workdir", "작업 폴더", ValueKind::Text),
                ],
                item_actions: vec![actions::RUN.into()],
                editable: true,
            }]);
            hub.state.set_items(APPS, items);
            hub.publish_all([("count".to_string(), Value::Number(count))], cx);
        });
    }

    fn entry_from(args: &Args, base: AppEntry) -> AppEntry {
        let pick = |key: &str, old: String| args.get(key).map(|v| v.trim().to_string()).unwrap_or(old);
        AppEntry {
            name: pick("name", base.name),
            path: pick("path", base.path),
            args: pick("args", base.args),
            workdir: pick("workdir", base.workdir),
        }
    }

    fn find(&self, args: &Args) -> Option<usize> {
        let item = arg(args, actions::ITEM);
        item.parse::<usize>()
            .ok()
            .filter(|i| *i < self.config.apps.len())
            .or_else(|| self.config.apps.iter().position(|a| a.name == item))
    }

    fn run(&self, entry: &AppEntry) -> ActionResult {
        if entry.path.trim().is_empty() {
            return ActionResult::fail("경로가 비었어요");
        }
        let mut command = std::process::Command::new(entry.path.trim());
        command.args(split_args(&entry.args));
        if !entry.workdir.trim().is_empty() {
            command.current_dir(entry.workdir.trim());
        }
        match command.spawn() {
            Ok(_) => ActionResult::ok_with(format!("'{}' 를 켰어요", if entry.name.is_empty() { &entry.path } else { &entry.name })),
            Err(e) => ActionResult::fail(format!("켜지 못했어요: {e}")),
        }
    }
}

impl DataSource for AppsSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::RUN, "켜기", &[actions::ITEM]),
            ActionInfo::new(actions::ADD, "앱 추가", &["name", "path", "args"]),
            ActionInfo::new(actions::UPDATE, "앱 고치기", &[actions::ITEM]),
            ActionInfo::new(actions::REMOVE, "앱 지우기", &[actions::ITEM]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let result = match action {
            actions::RUN | actions::APPLY => {
                return match self.find(args) {
                    Some(i) => self.run(&self.config.apps[i].clone()),
                    None => ActionResult::fail("켤 앱을 찾지 못했어요"),
                };
            }
            actions::ADD => {
                let entry = Self::entry_from(args, AppEntry::default());
                if entry.path.is_empty() {
                    Err("경로가 비었어요".to_string())
                } else {
                    self.config.apps.push(entry);
                    Ok(())
                }
            }
            actions::UPDATE => match self.find(args) {
                Some(i) => {
                    self.config.apps[i] = Self::entry_from(args, self.config.apps[i].clone());
                    Ok(())
                }
                None => Err("고칠 앱을 찾지 못했어요".into()),
            },
            actions::REMOVE => match self.find(args) {
                Some(i) => {
                    self.config.apps.remove(i);
                    Ok(())
                }
                None => Err("지울 앱을 찾지 못했어요".into()),
            },
            other => Err(format!("'{other}' 는 실행 앱이 할 수 없는 일이에요")),
        };
        match result {
            Ok(()) => {
                self.publish(hub, cx);
                ActionResult::ok()
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        if let Ok(c) = serde_json::from_value(config.clone()) {
            self.config = c;
        }
        self.publish(hub, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_keeps_quoted_parts() {
        assert_eq!(split_args(r#"-a "C:\My Files\x.txt"  b"#), ["-a", r"C:\My Files\x.txt", "b"]);
        assert_eq!(split_args(r#""""#), [""]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn disk_ids() {
        assert_eq!(disk_id("C:\\"), "disk.C");
        assert_eq!(disk_id("/"), "disk.root");
        assert_eq!(disk_id("/home"), "disk.home");
    }
}
