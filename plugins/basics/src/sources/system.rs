//! 시스템 지표 데이터소스 (C# 판 SystemMetrics). 재는 일은 SDK 의 `system::Sampler` 가 한다.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use corathing_sdk::Field;
use corathing_sdk::corathing_runtime::{Cx, Message, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, DataSourceFactory, PointInfo, ValueKind, Vetted, actions};
use corathing_sdk::system::{Sampler, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{first_config, next_config, strict_config};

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
    fn config_fields(&self) -> Vec<Field> {
        vec![
            Field::number("interval_ms", "재는 간격 (ms)").hint("250 ~ 60000"),
            Field::number("history", "그래프에 남길 개수").hint("10 ~ 600"),
        ]
    }
    fn example(&self) -> Json {
        self.default_config()
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (_, vetted) = strict_config::<SystemConfig>(config)?;
        // 디스크마다 값이 하나씩 더 생긴다.
        Ok(Vetted { more_points: true, ..vetted.points(fixed_points().into_iter().map(|p| p.id)) })
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(SystemSource { config: limited(first_config(config)), sampler: Arc::new(Mutex::new(Sampler::new())) })
    }
}

fn limited(mut c: SystemConfig) -> SystemConfig {
    c.interval_ms = c.interval_ms.clamp(250, 60_000);
    c.history = c.history.clamp(10, 600);
    c
}

struct SystemSource {
    config: SystemConfig,
    sampler: Arc<Mutex<Sampler>>,
}

/// 뒤에서 재는 일과 다음에 잴 때를 알리는 알람의 이름.
const SAMPLE: &str = "sample";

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

fn apply_snapshot(snapshot: Snapshot, cx: &mut Cx) {
    let mut points = fixed_points();
    points.extend(snapshot.disk_points);
    if cx.state().points().len() != points.len() {
        cx.state_mut().set_points(points);
    }
    cx.publish_results(snapshot.values.into_iter().map(|(point, value)| (point, Ok(value))));
}

impl Source for SystemSource {
    fn start(&mut self, cx: &mut Cx) {
        let state = cx.state_mut();
        state.set_points(fixed_points());
        state.set_history_capacity(self.config.history);
        state.clear_history();
        cx.cancel_timer(SAMPLE);
        cx.cancel_work(SAMPLE);
        self.timer(SAMPLE, cx);
    }

    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        let sampler = self.sampler.clone();
        cx.work(SAMPLE, move || sampler.lock().map(|mut s| s.sample()).ok());
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        if let Ok(snapshot) = message.downcast::<Option<Snapshot>>()
            && let Some(snapshot) = *snapshot
        {
            apply_snapshot(snapshot, cx);
        }
        cx.after(Duration::from_millis(self.config.interval_ms), SAMPLE);
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 재기", vec![])]
    }

    fn invoke(&mut self, action: &str, _args: &Args, cx: &mut Cx) -> Reply {
        if action != actions::REFRESH {
            return Reply::fail(format!("'{action}' 는 시스템 지표가 할 수 없는 일이에요"));
        }
        let snapshot = self.sampler.lock().map(|mut s| s.sample());
        match snapshot {
            Ok(snapshot) => {
                apply_snapshot(snapshot, cx);
                Reply::done()
            }
            Err(_) => Reply::fail("지금은 잴 수 없어요"),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        self.config = limited(next_config(config, &self.config));
        self.start(cx);
    }
}
