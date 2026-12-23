//! 지표 데이터소스 (C# 판 `Metrics`): HTTP 주소나 명령의 출력에서 값 하나를 정해진 간격으로 읽는다.
//! 포인트: `value`, `status`. 액션: `refresh`.

use std::time::Duration;

use corathing_sdk::corathing_core::{extract, http_line};
use corathing_sdk::Field;
use corathing_sdk::live::{
    ActionInfo, Args, DataSource, DataSourceFactory, Hub, Job, Outcome, PointInfo, STATUS, Value, ValueKind, actions,
};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::command::run_command;
use super::common::{first_config, fresh_for, next_config, ten, thirty};

const VALUE: &str = "value";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MetricConfig {
    /// "http" 또는 "command"
    #[serde(default = "http_kind")]
    kind: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    arguments: String,
    /// 예: data.items[0].value. 비우면 출력 전체.
    #[serde(default)]
    value_path: String,
    #[serde(default)]
    unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    #[serde(default = "thirty")]
    interval_seconds: u64,
    #[serde(default = "ten")]
    timeout_seconds: u64,
    #[serde(default = "sixty")]
    history: usize,
}

fn http_kind() -> String {
    "http".into()
}
fn sixty() -> usize {
    60
}

pub struct MetricFactory;

impl DataSourceFactory for MetricFactory {
    fn key(&self) -> &'static str {
        "basics.metric"
    }
    fn display_name(&self) -> &'static str {
        "지표 (HTTP·명령)"
    }
    fn description(&self) -> &'static str {
        "HTTP 주소나 명령의 출력에서 값 하나를 정해진 간격으로 읽어요. JSON 이면 경로로 골라요."
    }
    fn default_name(&self) -> &'static str {
        "지표"
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "kind": "http", "url": "", "command": "", "arguments": "", "value_path": "", "unit": "", "interval_seconds": 30, "timeout_seconds": 10, "history": 60 })
    }
    fn config_fields(&self) -> Vec<Field> {
        vec![
            Field::choice_of("kind", "읽는 곳", &["http", "command"]),
            Field::text("url", "주소 (HTTP)").hint("예: https://api.example.com/status"),
            Field::secret_headers("headers", "헤더 (HTTP)").hint("Authorization: Bearer …"),
            Field::text("command", "명령 (command)").hint("예: powershell"),
            Field::text("arguments", "명령 인자"),
            Field::text("value_path", "값 경로 (JSON)").hint("예: data.items[0].value, 비우면 전체"),
            Field::text("unit", "단위").hint("%, B, ms, °C …"),
            Field::number("min", "최소"),
            Field::number("max", "최대"),
            Field::number("interval_seconds", "읽는 간격 (초)"),
            Field::number("timeout_seconds", "기다리는 시간 (초)"),
            Field::number("history", "그래프에 남길 개수"),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = MetricSource { config: first_config(config), task: None };
        source.start(None, &hub, cx);
        Box::new(source)
    }
}

struct MetricSource {
    config: MetricConfig,
    task: Option<Task<()>>,
}

/// 한 번 읽는다 (백그라운드에서).
fn read_metric(config: &MetricConfig) -> Result<Value, String> {
    let timeout = Duration::from_secs(config.timeout_seconds.clamp(1, 300));
    let output = if config.kind == "command" {
        if config.command.trim().is_empty() {
            return Err("명령을 정해 주세요".into());
        }
        run_command(&config.command, &config.arguments, timeout)
    } else {
        if config.url.trim().is_empty() {
            return Err("주소를 정해 주세요".into());
        }
        let (headers, _) = http_line::parse_headers(&config.headers);
        corathing_sdk::net::http("GET", config.url.trim(), &headers, None, timeout).and_then(|r| {
            if r.status < 400 { Ok(r.body) } else { Err(format!("HTTP {}", r.status)) }
        })
    };
    extract::extract(&output?, &config.value_path)
}

impl MetricSource {
    /// `job` 은 첫 번째 읽기의 결과를 기다리는 일.
    fn start(&mut self, mut job: Option<Job>, hub: &Entity<Hub>, cx: &mut App) {
        let config = self.config.clone();
        let mut value = PointInfo::new(VALUE, "값", ValueKind::Number).range(config.min, config.max).fresh_for(fresh_for(config.interval_seconds.max(1), config.timeout_seconds));
        if !config.unit.is_empty() {
            value = value.unit(&config.unit);
        }
        hub.update(cx, |hub, _| {
            hub.state.set_points(vec![value, PointInfo::new(STATUS, "상태", ValueKind::Text)]);
            hub.state.set_history_capacity(config.history.clamp(2, 1000));
        });
        let hub = hub.clone();
        self.task = Some(cx.spawn(async move |cx| {
            loop {
                let c = config.clone();
                let value = cx.background_executor().spawn(async move { read_metric(&c) }).await;
                let read = value.as_ref().map(|_| "읽었어요".to_string()).map_err(Clone::clone);
                let status = value.as_ref().err().cloned().unwrap_or_else(|| "읽음".into());
                if hub
                    .downgrade()
                    .update(cx, |hub, cx| hub.publish_results([(VALUE.to_string(), value), (STATUS.to_string(), Ok(Value::Text(status)))], cx))
                    .is_err()
                {
                    return;
                }
                if let Some(job) = job.take() {
                    job.finish_with(read, cx);
                }
                cx.background_executor().timer(Duration::from_secs(config.interval_seconds.clamp(1, 86_400))).await;
            }
        }));
    }
}

impl DataSource for MetricSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 읽기", vec![])]
    }

    fn invoke(&mut self, action: &str, _args: &Args, hub: &Entity<Hub>, cx: &mut App) -> Outcome {
        if action != actions::REFRESH {
            return Outcome::fail(format!("'{action}' 는 지표가 할 수 없는 일이에요"));
        }
        let job = hub.update(cx, |hub, cx| hub.start_job("읽는 중", cx));
        let outcome = job.outcome();
        self.start(Some(job), hub, cx);
        outcome
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = next_config(config, &self.config);
        self.start(None, hub, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_metric_from_command() {
        #[cfg(unix)]
        {
            let c: MetricConfig = first_config(&serde_json::json!({ "kind": "command", "command": "printf", "arguments": "[1,2.5]", "value_path": "[1]" }));
            assert_eq!(read_metric(&c), Ok(Value::Number(2.5)));
        }
    }
}
