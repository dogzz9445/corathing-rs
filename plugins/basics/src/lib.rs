//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기, 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록, 달력, 웹 열기.
//! 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱, 소켓, 시리얼 포트, HTTP 장치, 지표, OBS, 네트워크 프로필, 일정(iCal), 계산, 규칙.

mod sources;
mod widgets;

use corathing_sdk::{Plugin, Registry};

use crate::sources::{apps, calc, http_device, ical, link, metric, net_profiles, obs, rules, system, todos, variables};
use crate::widgets::{
    action, calendar, clipboard, color, item_list, memo, opener, qr, slider, system_monitor, text_input, timer, todo, toggle, value, web_query,
};

pub struct BasicsPlugin;

impl Plugin for BasicsPlugin {
    fn name(&self) -> &'static str {
        "basics"
    }

    fn register(&self, registry: &mut Registry) {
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
        registry.data_source(calc::CalcFactory);
        registry.data_source(rules::RulesFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);

#[cfg(test)]
mod tests {
    use corathing_sdk::{Field, FieldKind};
    use corathing_sdk::corathing_core::field::problems;
    use gpui_kit::TestAppContext;
    use serde_json::json;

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

    /// 카드 설정 창은 고른 적 없는 칸에 `default_state` 의 값을 보인다. 없으면 켜져 있어도 "아니요" 로 보인다.
    #[test]
    fn every_choice_says_how_it_starts() {
        for widget in registry().widgets() {
            let state = widget.default_state();
            for field in widget.options() {
                let choices = field.fixed_choices();
                let starts = state.get(&field.id).is_some_and(|now| choices.iter().any(|(value, _)| value == now));
                assert!(choices.is_empty() || starts, "{} {}", widget.key(), field.id);
            }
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

    /// 카드 설정이 바뀌면 새로 만들지 않고 고쳐 쓰되, 저장되는 것은 새로 만든 것과 같아야 한다.
    #[test]
    fn widgets_with_options_take_a_new_state_in_place() {
        let mut cx = TestAppContext::single();
        cx.update(gpui_kit::init);
        let registry = registry();
        let cx = cx.add_empty_window();
        for widget in registry.widgets().iter().filter(|w| !w.options().is_empty()) {
            let before = widget.default_state();
            let mut after = if before.is_object() { before.clone() } else { json!({}) };
            for (key, value) in [("label", json!("새 이름")), ("week_start", json!("mon")), ("urls", json!("a.test | b.test")), ("source", json!("ds1")), ("on", json!(true))] {
                after[key] = value;
            }
            let saved = cx.update(|window, cx| {
                let instance = widget.create(&before, window, cx);
                assert!(instance.update(&after, window, cx), "{} 는 새로 만들어야 한다", widget.key());
                [instance.save(cx), widget.create(&after, window, cx).save(cx)]
            });
            assert_eq!(saved[0], saved[1], "{}", widget.key());
        }
    }
}
