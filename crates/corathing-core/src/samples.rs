//! 처음 실행할 때 들어 있는 예제: 프로젝트와 보드 세 개, 데이터소스 네 개.

use serde_json::{Value, json};

use crate::board::{Board, Rect, WidgetPlacement};
use crate::datasource::DataSourceDef;
use crate::settings::Settings;
use crate::todos::Todos;
use crate::variables::Variables;
use crate::workspace::{Project, WORKSPACE_FORMAT, Workspace};

impl Workspace {
    pub fn sample() -> Self {
        let mut ws = Workspace {
            format: WORKSPACE_FORMAT,
            projects: vec![
                Project { name: "기본".into(), workflows: vec![Board::sample(), Board::tools(), Board::linked()], selected_workflow: 0 },
                Project {
                    name: "회사".into(),
                    workflows: vec![Board::empty("보드 1")],
                    selected_workflow: 0,
                },
            ],
            selected_project: 0,
            quick_buttons: Vec::new(),
            hotkeys: crate::quick::default_hotkeys(),
            settings: Settings::default(),
            data_sources: Self::sample_sources(),
        };
        ws.fix_selection();
        ws
    }

    /// 처음 실행할 때 들어 있는 데이터소스. `Board::linked` 가 이 id 를 쓴다.
    fn sample_sources() -> Vec<DataSourceDef> {
        let def = |id: &str, kind: &str, name: &str, config: Value| DataSourceDef {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            version: 1,
            config,
        };
        vec![
            def("ds1", "basics.variables", "내 변수", serde_json::to_value(Variables::sample()).unwrap_or_default()),
            def(
                "ds2",
                "basics.todos",
                "할 일 목록",
                serde_json::to_value(Todos::from_texts(&[
                    ("위젯 하나 추가해 보기", false),
                    ("데이터소스 창 열어 보기", false),
                    ("보드 둘러보기", true),
                ]))
                .unwrap_or_default(),
            ),
            def("ds3", "basics.system", "내 PC", json!({ "interval_ms": 1000, "history": 60 })),
            def(
                "ds4",
                "basics.apps",
                "실행 앱",
                json!({ "apps": [
                    { "name": "메모장", "path": if cfg!(windows) { "notepad.exe" } else { "xdg-open" }, "args": "" }
                ] }),
            ),
        ]
    }
}

impl Board {
    /// 처음 실행할 때 보이는 예제 보드.
    pub fn sample() -> Self {
        Board {
            id: String::new(),
            name: "일상".into(),
            snap: 1,
            widgets: vec![
                WidgetPlacement::new("basics.memo", Rect::new(0, 0, 360, 260), json!({ "text": "한글 입력을 시험해 보세요." })),
                WidgetPlacement::new("basics.todo", Rect::new(376, 0, 300, 260), json!({ "items": [
                    { "text": "위젯 하나 추가해 보기", "done": false },
                    { "text": "카드 끌어서 옮겨 보기", "done": false },
                    { "text": "보드 둘러보기", "done": true }
                ] })),
                WidgetPlacement::new("basics.timer", Rect::new(692, 0, 220, 124), json!({ "minutes": 25 })),
                WidgetPlacement::new("basics.toggle", Rect::new(692, 136, 220, 124), json!({ "label": "조명", "on": true })),
                WidgetPlacement::new("basics.slider", Rect::new(0, 276, 360, 110), json!({ "label": "밝기", "value": 70 })),
                WidgetPlacement::new("missing.widget", Rect::new(376, 276, 220, 110), Value::Null),
            ],
        }
    }

    /// 처음 실행할 때 들어 있는 두 번째 보드: 도구 위젯 모음.
    fn tools() -> Self {
        Board {
            id: String::new(),
            name: "도구".into(),
            snap: 1,
            widgets: vec![
                WidgetPlacement::new("basics.clipboard", Rect::new(0, 0, 320, 300), json!({ "keep": false })),
                WidgetPlacement::new("basics.color", Rect::new(336, 0, 300, 196), Value::Null),
                WidgetPlacement::new("basics.qr", Rect::new(652, 0, 248, 300), json!({ "text": "https://corathing.com" })),
                WidgetPlacement::new(
                    "basics.opener",
                    Rect::new(336, 212, 300, 188),
                    json!({ "entries": [
                        { "kind": "link", "target": "https://github.com/dogzz9445/corathing-rs" },
                        { "kind": "link", "target": "https://corathing.com" }
                    ] }),
                ),
                WidgetPlacement::new("basics.calendar", Rect::new(0, 316, 320, 250), Value::Null),
                WidgetPlacement::new(
                    "basics.web_query",
                    Rect::new(652, 316, 248, 150),
                    json!({ "urls": "https://www.google.com/search?q={query} | https://search.naver.com/search.naver?query={query}" }),
                ),
            ],
        }
    }

    /// 처음 실행할 때 들어 있는 세 번째 보드: 데이터소스에 붙은 위젯 모음 (`Workspace::sample_sources` 의 id 를 쓴다).
    fn linked() -> Self {
        Board {
            id: String::new(),
            name: "연결".into(),
            snap: 1,
            widgets: vec![
                WidgetPlacement::new("basics.system_monitor", Rect::new(0, 0, 360, 236), json!({ "source": "ds3" })),
                WidgetPlacement::new("basics.value", Rect::new(376, 0, 220, 110), json!({ "source": "ds3", "point": "cpu", "label": "CPU", "warn": 70, "critical": 90 })),
                WidgetPlacement::new("basics.value", Rect::new(612, 0, 220, 110), json!({ "source": "ds3", "point": "memory", "label": "메모리", "warn": 80, "critical": 95 })),
                WidgetPlacement::new("basics.toggle", Rect::new(376, 126, 220, 110), json!({ "source": "ds1", "point": "lights" })),
                WidgetPlacement::new("basics.slider", Rect::new(612, 126, 300, 110), json!({ "source": "ds1", "point": "brightness" })),
                WidgetPlacement::new("basics.item_list", Rect::new(0, 252, 360, 220), json!({ "source": "ds1", "collection": "variables" })),
                WidgetPlacement::new("basics.text_input", Rect::new(376, 252, 300, 150), json!({ "source": "ds1", "point": "message" })),
                WidgetPlacement::new("basics.action", Rect::new(692, 252, 220, 110), json!({ "source": "ds1", "action": "toggle", "label": "조명 켜고 끄기", "args": { "point": "lights" } })),
                WidgetPlacement::new("basics.todo", Rect::new(376, 418, 300, 240), json!({ "source": "ds2" })),
                WidgetPlacement::new("basics.item_list", Rect::new(692, 378, 220, 160), json!({ "source": "ds4", "collection": "apps" })),
            ],
        }
    }
}
