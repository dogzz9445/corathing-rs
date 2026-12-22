//! 지표 데이터소스 (C# 판 `Metrics`): HTTP 주소나 명령의 출력에서 값 하나를 정해진 간격으로 읽는다.
//! 포인트: `value`, `status`. 액션: `refresh`.

use std::time::Duration;

use corathing_sdk::corathing_core::{extract, http_line};
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, ConfigField, DataSource, DataSourceFactory, Hub, PointInfo, Value, ValueKind, actions,
};
use gpui_kit::{App, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::command::run_command;
use super::common::{STATUS, first_config, next_config, ten, thirty};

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
    fn config_fields(&self) -> Vec<ConfigField> {
        vec![
            ConfigField::new("kind", "읽는 곳", ValueKind::Text).choices(&["http", "command"]),
            ConfigField::new("url", "주소 (HTTP)", ValueKind::Text).hint("예: https://api.example.com/status"),
            ConfigField::new("headers", "헤더 (HTTP)", ValueKind::Text).hint("Authorization: Bearer …"),
            ConfigField::new("command", "명령 (command)", ValueKind::Text).hint("예: powershell"),
            ConfigField::new("arguments", "명령 인자", ValueKind::Text),
            ConfigField::new("value_path", "값 경로 (JSON)", ValueKind::Text).hint("예: data.items[0].value, 비우면 전체"),
            ConfigField::new("unit", "단위", ValueKind::Text).hint("%, B, ms, °C …"),
            ConfigField::new("min", "최소", ValueKind::Number),
            ConfigField::new("max", "최대", ValueKind::Number),
            ConfigField::new("interval_seconds", "읽는 간격 (초)", ValueKind::Number),
            ConfigField::new("timeout_seconds", "기다리는 시간 (초)", ValueKind::Number),
            ConfigField::new("history", "그래프에 남길 개수", ValueKind::Number),
        ]
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let mut source = MetricSource { config: first_config(config), task: None };
        source.start(&hub, cx);
        Box::new(source)
    }
}

struct MetricSource {
    config: MetricConfig,
    task: Option<Task<()>>,
}

/// 한 번 읽는다 (백그라운드에서).
fn read_metric(config: &MetricConfig) -> (Value, String) {
    let timeout = Duration::from_secs(config.timeout_seconds.clamp(1, 300));
    let output = if config.kind == "command" {
        if config.command.trim().is_empty() {
            return (Value::Error("명령을 정해 주세요".into()), "명령을 정해 주세요".into());
        }
        run_command(&config.command, &config.arguments, timeout)
    } else {
        if config.url.trim().is_empty() {
            return (Value::Error("주소를 정해 주세요".into()), "주소를 정해 주세요".into());
        }
        let (headers, _) = http_line::parse_headers(&config.headers);
        corathing_sdk::net::http("GET", config.url.trim(), &headers, None, timeout).and_then(|r| {
            if r.status < 400 { Ok(r.body) } else { Err(format!("HTTP {}", r.status)) }
        })
    };
    match output {
        Err(e) => (Value::Error(e.clone()), e),
        Ok(text) => {
            let value = extract::extract(&text, &config.value_path);
            let status = match &value {
                Value::Error(e) => e.clone(),
                _ => "읽음".into(),
            };
            (value, status)
        }
    }
}

impl MetricSource {
    fn start(&mut self, hub: &Entity<Hub>, cx: &mut App) {
        let config = self.config.clone();
        let mut value = PointInfo::new(VALUE, "값", ValueKind::Number).range(config.min, config.max);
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
                let (value, status) = cx.background_executor().spawn(async move { read_metric(&c) }).await;
                if hub
                    .downgrade()
                    .update(cx, |hub, cx| hub.publish_all([(VALUE.to_string(), value), (STATUS.to_string(), Value::Text(status))], cx))
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(config.interval_seconds.clamp(1, 86_400))).await;
            }
        }));
    }
}

impl DataSource for MetricSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 읽기", &[])]
    }

    fn invoke(&mut self, action: &str, _args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        if action != actions::REFRESH {
            return ActionResult::fail(format!("'{action}' 는 지표가 할 수 없는 일이에요"));
        }
        self.start(hub, cx);
        ActionResult::ok_with("읽는 중")
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = next_config(config, &self.config);
        self.start(hub, cx);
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
            assert_eq!(read_metric(&c).0, Value::Number(2.5));
        }
    }
}
