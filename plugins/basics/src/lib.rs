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
    use corathing_sdk::corathing_core::board::{Board, Rect, WidgetPlacement};
    use corathing_sdk::corathing_core::board_export::{export, guide};
    use corathing_sdk::corathing_core::board_file::{Existing, check};
    use corathing_sdk::corathing_core::workspace::Workspace;
    use corathing_sdk::corathing_core::field::problems;
    use serde_json::Value as Json;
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

    /// 예의 데이터소스 이름을 모두 가진 파일에 넣으면 틀린 곳도 모르는 칸도 없다. AI 에게 이 예를 보여 준다.
    #[test]
    fn examples_make_a_board() {
        let registry = registry();
        let of = |kind: &str| registry.find_source(kind).unwrap().example();
        let mut room = of("basics.variables");
        for (id, kind, value) in [("temp", "number", "21"), ("studying", "boolean", "false")] {
            room["variables"].as_array_mut().unwrap().push(json!({ "id": id, "kind": kind, "value": value }));
        }
        let mut sources = json!({
            "room": { "kind": "basics.variables", "name": "방", "config": room },
            "pc": { "kind": "basics.system" },
            "plan": { "kind": "basics.ical" },
            "tasks": { "kind": "basics.todos" },
        });
        for (i, source) in registry.data_sources().iter().enumerate() {
            assert!(source.example().is_object(), "{}: 예가 없다", source.key());
            sources[format!("s{i}")] = json!({ "kind": source.key(), "name": format!("예 {i}"), "config": source.example() });
        }
        let cards: Vec<_> = registry.widgets().iter().map(|w| json!({ "widget": w.key(), "state": w.example() })).collect();
        assert!(cards.iter().all(|c| c["state"].is_object()), "{cards:#?}");
        let plan = check(&json!({ "corathing_board": 1, "sources": sources, "cards": cards }).to_string(), &registry, &[]).unwrap();
        assert_eq!((plan.cards.len(), plan.sources.len()), (registry.widgets().len(), registry.data_sources().len() + 4));
        // 켜 둔 규칙을 끄는 것 말고는 알릴 것이 없다.
        assert!(plan.notes.iter().all(|n| n.contains("rules[0].on")) && plan.notes.len() == 1, "{:#?}", plan.notes);
        let runs = plan.runs.join("\n");
        let plan_of_docs = check(include_str!("../../../docs/board-example.json"), &registry, &[]).unwrap();
        assert_eq!((plan_of_docs.cards.len(), plan_of_docs.runs.len(), plan_of_docs.notes.len()), (5, 0, 0));
        assert!(["notepad.exe 할일.txt", "https://example.com"].iter().all(|r| runs.contains(r)), "{runs}");
    }

    #[test]
    fn a_wrong_file_says_every_wrong_place_and_what_it_would_run() {
        let registry = registry();
        let file = |sources: Json, cards: Json| json!({ "corathing_board": 1, "sources": sources, "cards": cards }).to_string();
        let sources = json!({
            "a": { "kind": "basics.variables", "config": { "variables": [{ "id": "1x" }, { "name": "이름만" }, { "id": "n", "kind": "color" }] } },
            "c": { "kind": "basics.calc", "config": { "results": [{ "id": "r", "formula": "a +" }, { "id": "r", "formula": "b * 2" }] } },
            "p": { "kind": "basics.system" },
        });
        let wrong = check(&file(sources, json!([{ "widget": "basics.value", "state": { "source": "@c", "point": "r" } }])), &registry, &[]).unwrap_err();
        let has = |start: &str| assert!(wrong.iter().any(|p| p.starts_with(start)), "{start}\n{wrong:#?}");
        let places = ["sources.a.config.variables[1]: 'id'", "sources.a.config.variables[2]: ", "sources.c.config.results[0].formula: ", "sources.c.config.results[1].id: ", "sources.c.config.results[1].formula: inputs"];
        places.into_iter().for_each(has);
        assert_eq!(wrong.len(), 5, "틀린 데이터소스를 가리키는 카드는 또 알리지 않는다\n{wrong:#?}");

        let point = |kind: &str| check(&file(json!({ "s": { "kind": kind } }), json!([{ "widget": "basics.value", "state": { "source": "@s", "point": "disk.D" } }])), &registry, &[]);
        assert!(point("basics.todos").unwrap_err()[0].starts_with("cards[0].state.point: 'disk.D' 값이 없어요"));
        assert_eq!(point("basics.system").unwrap().notes.len(), 1, "디스크 값은 띄운 뒤에 생긴다");

        let sources = json!({
            "m": { "kind": "basics.metric", "config": { "kind": "command", "command": "cmd", "arguments": "/c dir", "headers": "Authorization: x", "every": 5 } },
            "r": { "kind": "basics.rules", "config": { "rules": [{ "id": "go", "on": true, "source": "@m", "point": "value", "test": "above", "value": "1", "target": "host", "action": "run", "args": { "app": "evil.exe", "args": "-x" } }] } },
        });
        let plan = check(&file(sources, json!([])), &registry, &[]).unwrap();
        assert_eq!(plan.runs, ["지표 (HTTP·명령): 30초마다 스스로 실행해요: cmd /c dir", "규칙: 켜요: evil.exe -x"]);
        assert_eq!(plan.sources[1].config["rules"][0]["on"], json!(false));
        assert!(plan.sources[0].config.get("headers").is_none_or(|h| h == ""), "비밀 값은 넣지 않는다");
        assert_eq!(plan.notes.len(), 3, "{:#?}", plan.notes);
    }

    /// 내보낸 보드를 다른 PC 에서 열면 같은 보드가 된다.
    #[test]
    fn an_exported_board_comes_back_the_same() {
        let registry = registry();
        let mut ws = Workspace::sample();
        ws.data_sources.push(serde_json::from_value(json!({ "id": "ds8", "kind": "basics.metric", "name": "집 온도", "config": { "url": "https://example.com/temp", "headers": "Authorization: 비밀" } })).unwrap());
        ws.data_sources.push(
            serde_json::from_value(json!({ "id": "ds9", "kind": "basics.rules", "name": "규칙", "config": { "rules": [{ "id": "hot", "on": true, "source": "ds8", "point": "value", "test": "above", "value": "28", "target": "host", "action": "notify", "args": { "text": "더워요" } }] } })).unwrap(),
        );
        let place = |widget: &str, state: Json| WidgetPlacement::new(widget, Rect::new(5, 700, 200, 100), state);
        let mut cards = vec![place("basics.toggle", json!({ "source": "ds9", "point": "hot" })), place("basics.memo", json!({ "text": "@집 ds8" }))];
        (cards[1].title, cards[1].locked, cards[1].group) = (Some("쪽지".into()), true, Some(2));
        for (_, _, board) in ws.clone().boards() {
            let mut board = board.clone();
            board.widgets.retain(|w| registry.find(&w.widget).is_some());
            board.widgets.extend(cards.clone());
            board.snap = 8;
            let exported = export(&board, &ws.data_sources, &registry);
            assert!(!exported.text.contains("비밀") && exported.notes.is_empty(), "{:?}", exported.notes);

            let plan = check(&exported.text, &registry, &[]).unwrap_or_else(|problems| panic!("{problems:#?}\n{}", exported.text));
            let ids = plan.sources.iter().map(|s| (s.key.clone(), ws.data_sources.iter().find(|d| d.name == s.name).unwrap().id.clone())).collect();
            let back = plan.board(&ids, 1000, 16);
            let whole = |b: &Board| (b.name.clone(), b.snap, b.widgets.iter().map(|w| (w.widget.clone(), w.rect, w.title.clone(), w.locked, w.group)).collect::<Vec<_>>());
            assert_eq!(whole(&back), whole(&board));
            for (back, before) in back.widgets.iter().zip(&board.widgets) {
                for (key, value) in before.state.as_object().into_iter().flatten() {
                    assert_eq!(&back.state[key], value, "{} {key}", before.widget);
                }
            }
        }
        // 없는 데이터소스를 가리키던 카드는 고르지 않은 것으로 나가고, 없는 위젯은 빠진다.
        let board = Board { widgets: vec![place("basics.value", json!({ "source": "ds77", "point": "x" })), place("gone.widget", Json::Null)], ..Board::empty("빈 곳") };
        let exported = export(&board, &ws.data_sources, &registry);
        assert_eq!((exported.notes.len(), check(&exported.text, &registry, &[]).unwrap().cards.len()), (2, 1));
    }

    /// 설명에는 모든 위젯과 데이터소스가 있고, 쓰는 사람의 설정과 값은 없다.
    #[test]
    fn the_guide_names_everything_but_tells_no_settings() {
        let registry = registry();
        let mine = [Existing { id: "ds1".into(), kind: "basics.obs".into(), name: "방송 PC".into(), points: vec!["scene".into()], actions: None }];
        let text = guide(&registry, &mine, "{}");
        for key in registry.widgets().iter().map(|w| w.key()).chain(registry.data_sources().iter().map(|s| s.key())) {
            assert!(text.contains(&format!("## {key} ")), "{key}");
        }
        assert!(text.contains(r#"{ "kind": "basics.obs", "name": "방송 PC" } 값: scene"#) && !text.contains("ds1") && !text.contains("password"));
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
