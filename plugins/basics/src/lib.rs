//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기, 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록, 달력, 웹 열기.
//! 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱, 소켓, 시리얼 포트, HTTP 장치, 지표, OBS, 네트워크 프로필, 일정(iCal).

mod sources;
mod widgets;

use corathing_sdk::{Field, Plugin, Registry};

use crate::sources::{apps, http_device, ical, link, metric, net_profiles, obs, system, todos, variables};
use crate::widgets::{
    action, calendar, clipboard, color, item_list, memo, opener, qr, slider, system_monitor, text_input, timer, todo, toggle, value, web_query,
};

pub struct BasicsPlugin;

impl Plugin for BasicsPlugin {
    fn name(&self) -> &'static str {
        "basics"
    }

    fn register(&self, registry: &mut Registry) {
        *corathing_sdk::poc::MAKE.lock().unwrap() = Some(|| Box::new(Probe::default()));
        println!("POC 플러그인 안에서: {:?}", in_plugin());
        registry.widget(memo::MemoFactory);
        registry.widget(todo::TodoFactory);
        registry.widget(timer::TimerFactory);
        registry.widget(opener::OpenerFactory);
        registry.widget(toggle::ToggleFactory);
        registry.widget(slider::SliderFactory);
        registry.widget(clipboard::ClipboardFactory);
        registry.widget(color::ColorFactory);
        registry.widget(qr::QrFactory);
        registry.widget(value::ValueFactory);
        registry.widget(text_input::TextInputFactory);
        registry.widget(action::ActionFactory);
        registry.widget(system_monitor::MonitorFactory);
        registry.widget(item_list::ItemListFactory);
        registry.widget(calendar::CalendarFactory);
        registry.widget(web_query::WebQueryFactory);
        registry.data_source(variables::VariablesFactory);
        registry.data_source(todos::TodosFactory);
        registry.data_source(system::SystemFactory);
        registry.data_source(apps::AppsFactory);
        registry.data_source(link::SocketFactory);
        registry.data_source(link::SerialFactory);
        registry.data_source(http_device::HttpDeviceFactory);
        registry.data_source(metric::MetricFactory);
        registry.data_source(obs::ObsFactory);
        registry.data_source(net_profiles::NetProfilesFactory);
        registry.data_source(ical::IcalFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);

use corathing_sdk::corathing_core::live::{ActionInfo, Args, PointInfo, Value, ValueKind};
use corathing_sdk::corathing_runtime::{Command, Cx, Inputs, Job, Message, Now, PointRef, Reply, Runtime, Source, guard};
use std::collections::HashMap;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

/// 새 방식의 데이터소스가 쓸 만한 것을 모두 한 번씩 써 본다.
#[derive(Default)]
struct Probe {
    ticks: f64,
    job: Option<Job>,
    seen: HashMap<String, i64>,
    stop: Arc<AtomicBool>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

enum News {
    Tick,
    Slow(Result<f64, String>),
}

impl Source for Probe {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new("slow", "느린 일", vec![Field::number("n", "수").range(0.0, 100.0)])]
    }
    fn start(&mut self, cx: &mut Cx) {
        cx.state_mut().set_points(vec![PointInfo::new("ticks", "횟수", ValueKind::Number)]);
        cx.after(Duration::from_millis(10), "tick");
        let (outbox, stop) = (cx.outbox(), self.stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) && outbox.send(News::Tick) {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    }
    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        if action == "boom" {
            panic!("일부러 낸 오류");
        }
        let n = args["n"].to_arg();
        self.job = Some(cx.start_job("하는 중"));
        cx.work("slow", move || News::Slow(n.parse::<f64>().map(|n| n + 1.0).map_err(|e| e.to_string())));
        Reply::Started
    }
    fn timer(&mut self, name: &str, cx: &mut Cx) {
        self.seen.insert(name.into(), cx.now());
        cx.after(Duration::from_millis(10), name);
    }
    fn received(&mut self, message: Message, cx: &mut Cx) {
        match *message.downcast::<News>().expect("다른 종류의 소식") {
            News::Tick => {
                if self.seen.contains_key("tick") {
                    self.ticks += 1.0;
                    cx.publish("ticks", Value::Number(self.ticks));
                }
            }
            News::Slow(result) => {
                if let Some(job) = self.job.take() {
                    job.finish_with(result.map(|n| n.to_string()), cx);
                }
            }
        }
    }
}

struct Double(PointRef);

impl Source for Double {
    fn inputs(&self) -> Vec<PointRef> {
        vec![self.0.clone()]
    }
    fn start(&mut self, _cx: &mut Cx) {}
    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let value = inputs.fresh(&self.0).map(|v| Value::Number(v.as_f64() * 2.0)).ok_or("없음".to_string());
        cx.publish_results([("value".to_string(), value)]);
    }
}

/// 런타임까지 플러그인 안에서 만든다. JSON 도 여기서 쓴다.
fn in_plugin() -> Result<String, String> {
    let now = Now { utc: 0, elapsed: Duration::ZERO };
    let mut rt = Runtime::new(now, || {});
    rt.add("ds1", Box::new(corathing_probe_source()));
    rt.add("ds2", Box::new(Double(PointRef::new("ds1", "n"))));
    let command = serde_json::to_string(&Command::new("ds1", "none", Args::new())).map_err(|e| e.to_string())?;
    let (_, status) = rt.command(serde_json::from_str(&command).map_err(|e| e.to_string())?);
    let doubled = rt.snapshot("ds2").and_then(|s| s.latest("value").cloned());
    let events = serde_json::to_string(&rt.take_events()).map_err(|e| e.to_string())?;
    let caught = guard::catch(|| -> i32 { panic!("잡힘") });
    let made = corathing_sdk::poc::exercise(Box::new(Probe::default()))?;
    Ok(format!("{status:?} {doubled:?} {events} {caught:?} / {made}"))
}

struct Fixed;
fn corathing_probe_source() -> Fixed {
    Fixed
}
impl Source for Fixed {
    fn start(&mut self, cx: &mut Cx) {
        cx.publish("n", Value::Number(21.0));
    }
}

#[cfg(test)]
mod tests {
    use corathing_sdk::FieldKind;
    use corathing_sdk::corathing_core::field::problems;

    use super::*;

    fn registry() -> Registry {
        let mut registry = Registry::default();
        BasicsPlugin.register(&mut registry);
        registry
    }

    #[test]
    fn fields_fit_together() {
        let registry = registry();
        let widgets = registry.widgets().iter().map(|w| (w.key(), w.options()));
        let sources = registry.data_sources().iter().map(|s| (s.key(), s.config_fields()));
        for (key, fields) in widgets.clone() {
            assert!(!fields.iter().any(|f| matches!(f.kind, FieldKind::Secret { .. })), "{key}: 위젯 상태는 파일에 그대로 저장된다");
        }
        for (key, fields) in widgets.chain(sources) {
            assert_eq!(problems(&fields), Vec::<String>::new(), "{key}");
        }
    }

    #[test]
    fn default_settings_pass_their_own_fields() {
        for source in registry().data_sources() {
            let config = source.default_config();
            for field in source.config_fields() {
                let Some(value) = config.get(&field.id).filter(|v| !v.is_null()) else { continue };
                assert_eq!(field.check(value), Ok(()), "{} {}", source.key(), field.id);
                let choices = field.fixed_choices();
                assert!(choices.is_empty() || choices.iter().any(|(v, _)| v == value), "{} {}: {value}", source.key(), field.id);
            }
        }
    }

    #[test]
    fn description_reads_back_as_fields() {
        let description = registry().describe();
        let port = description["data_sources"].as_array().unwrap().iter().find(|s| s["key"] == "basics.socket").unwrap()["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| serde_json::from_value::<Field>(f.clone()).unwrap())
            .find(|f| f.id == "port");
        assert_eq!(port, Some(Field::number("port", "포트").range(0.0, 65535.0)));
        assert_eq!(description["widgets"].as_array().unwrap().len(), registry().widgets().len());
    }
}
