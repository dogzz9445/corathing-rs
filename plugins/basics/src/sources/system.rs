//! 시스템 지표 데이터소스 (C# 판 SystemMetrics). 재는 일은 SDK 의 `system::Sampler` 가 한다.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, ConfigField, DataSource, DataSourceFactory, Hub, PointInfo, ValueKind, actions,
};
use corathing_sdk::system::{Sampler, Snapshot};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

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
